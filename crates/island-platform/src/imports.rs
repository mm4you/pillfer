//! Validate shelf paths away from the window thread. Each batch is independent
//! so an offline drive cannot block a subsequent local drop.
use crossbeam_channel::{Receiver, TryRecvError, bounded};
use island_core::shelf::{CAPACITY, Shelf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Source {
    Restore,
    Drop(Option<[f32; 2]>),
    Export,
}

struct Batch {
    base: u64,
    source: Option<Source>,
    started: Instant,
    excluded: Vec<String>,
    rx: Receiver<Shelf>,
}

#[derive(Default)]
pub(crate) struct Imports(Vec<Batch>);

impl Imports {
    pub fn submit(&mut self, shelf: &mut Shelf, source: Source, mut paths: Vec<String>) -> bool {
        paths.truncate(CAPACITY);
        self.start(shelf, source, move || {
            if source == Source::Restore {
                Shelf::restore(true)
            } else {
                let mut batch = Shelf::default();
                batch.add(paths);
                batch
            }
        })
    }

    fn start(
        &mut self,
        shelf: &mut Shelf,
        source: Source,
        load: impl FnOnce() -> Shelf + Send + 'static,
    ) -> bool {
        if self.0.len() >= CAPACITY {
            return false;
        }
        let (tx, rx) = bounded(1);
        if std::thread::Builder::new()
            .name("pillfer-file-info".into())
            .spawn(move || {
                let _ = tx.send(load());
            })
            .is_err()
        {
            return false;
        }
        self.0.push(Batch {
            base: shelf.reserve_batch(),
            source: Some(source),
            started: Instant::now(),
            excluded: Vec::new(),
            rx,
        });
        true
    }

    pub fn restoring(&self) -> Option<&[String]> {
        self.0
            .iter()
            .find(|b| b.source == Some(Source::Restore))
            .map(|b| b.excluded.as_slice())
    }

    pub fn clear(&mut self) {
        for batch in &mut self.0 {
            batch.source = None;
        }
    }

    pub fn remove(&mut self, path: &str) {
        for batch in &mut self.0 {
            if batch.excluded.len() < CAPACITY {
                batch.excluded.push(path.to_owned());
            } else {
                batch.source = None;
            }
        }
    }

    pub fn poll(&mut self, shelf: &mut Shelf, mut applied: impl FnMut(Source, usize, bool)) {
        self.0.retain(|batch| {
            let mut rows = match batch.rx.try_recv() {
                Ok(rows) => rows,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            };
            if let Some(source) = batch.source {
                rows.items.retain(|row| {
                    !batch
                        .excluded
                        .iter()
                        .any(|p| row.path.eq_ignore_ascii_case(p))
                });
                let added = shelf.merge_batch(batch.base, rows);
                if added > 0 {
                    applied(
                        source,
                        added,
                        batch.started.elapsed() < Duration::from_secs(1),
                    );
                }
            }
            false
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(imports: &Imports, n: usize) {
        let mut select = crossbeam_channel::Select::new();
        select.recv(&imports.0[n].rx);
        select.ready_timeout(Duration::from_secs(3)).unwrap();
    }

    #[test]
    fn slow_restore_merges_behind_recent_drops_and_respects_removal() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let paths = ["Cargo.toml", "src/lib.rs", "src/window.rs"]
            .map(|f| root.join(f).display().to_string());
        let mut shelf = Shelf::default();
        let mut imports = Imports::default();
        let (tx, rx) = bounded(1);
        let old = paths.to_vec();
        assert!(imports.start(&mut shelf, Source::Restore, move || {
            rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let mut rows = Shelf::default();
            rows.add(old);
            rows
        }));
        assert!(imports.submit(&mut shelf, Source::Drop(None), vec![paths[2].clone()]));
        ready(&imports, 1);
        imports.poll(&mut shelf, |source, n, _| {
            assert_eq!((source, n), (Source::Drop(None), 1))
        });
        let id = shelf.items[0].id;
        shelf.toggle(id);
        imports.remove(&paths[1]);
        tx.send(()).unwrap();
        ready(&imports, 0);
        imports.poll(&mut shelf, |source, n, _| {
            assert_eq!((source, n), (Source::Restore, 1))
        });
        assert!(imports.restoring().is_none());
        assert_eq!(shelf.items.len(), 2);
        assert_eq!(shelf.items[0].path, paths[2]);
        assert_eq!(shelf.items[1].path, paths[0]);
        assert_eq!(shelf.selected_paths(), vec![paths[2].clone()]);
        assert!(imports.submit(&mut shelf, Source::Export, vec![paths[1].clone()]));
        imports.clear();
        ready(&imports, 0);
        imports.poll(&mut shelf, |_, _, _| panic!("cleared batch reappeared"));
        assert_eq!(shelf.items.len(), 2);
    }
}
