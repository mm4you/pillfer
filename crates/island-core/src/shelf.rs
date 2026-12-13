use crate::{Config, ShelfItem, Spring};
use std::{fs, path::Path};

pub const CAPACITY: usize = 12;

#[derive(Default)]
pub struct Shelf {
    pub items: Vec<ShelfItem>,
    pub selected: Vec<u64>,
    next_id: u64,
}

impl Shelf {
    pub fn restore(enabled: bool) -> Self {
        Self::restore_from(&Config::app_dir(), enabled)
    }

    fn restore_from(dir: &Path, enabled: bool) -> Self {
        let mut shelf = Self::default();
        if enabled {
            if let Ok(data) = fs::read(dir.join("shelf.json")) {
                if let Ok(paths) = serde_json::from_slice::<Vec<String>>(&data) {
                    shelf.add(paths);
                }
            }
        }
        shelf
    }

    pub fn persist(&self, enabled: bool) -> anyhow::Result<()> {
        self.persist_to(&Config::app_dir(), enabled)
    }

    fn persist_to(&self, dir: &Path, enabled: bool) -> anyhow::Result<()> {
        let file = dir.join("shelf.json");
        if enabled && !self.items.is_empty() {
            fs::create_dir_all(dir)?;
            let paths: Vec<_> = self.items.iter().map(|item| &item.path).collect();
            let temp = file.with_extension("json.tmp");
            fs::write(&temp, serde_json::to_vec(&paths)?)?;
            fs::rename(temp, file)?;
        } else if file.exists() {
            fs::remove_file(file)?;
        }
        Ok(())
    }

    pub fn add(&mut self, paths: Vec<String>) -> usize {
        let mut added = 0;
        for path in paths.into_iter().take(CAPACITY) {
            if self
                .items
                .iter()
                .any(|item| item.path.eq_ignore_ascii_case(&path))
            {
                continue;
            }
            let p = Path::new(&path);
            if !p.is_absolute() {
                continue;
            }
            let Ok(meta) = p.metadata() else { continue };
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&path)
                .to_owned();
            self.next_id += 1;
            self.items.insert(
                added,
                ShelfItem {
                    id: self.next_id,
                    path,
                    name,
                    size_bytes: meta.len(),
                },
            );
            added += 1;
        }
        self.items.truncate(CAPACITY);
        self.selected
            .retain(|id| self.items.iter().any(|item| item.id == *id));
        added
    }

    pub fn toggle(&mut self, id: u64) {
        if self.selected.contains(&id) {
            self.selected.retain(|v| *v != id);
        } else {
            self.selected.push(id);
        }
    }

    pub fn selected_paths(&self) -> Vec<String> {
        self.items.iter().filter(|item| self.selected.contains(&item.id))
            .map(|item| item.path.clone()).collect()
    }

    pub fn selected_path_text(&self) -> Option<String> {
        let paths: Vec<_> = self.items.iter()
            .filter(|item| self.selected.contains(&item.id))
            .map(|item| item.path.as_str())
            .collect();
        (!paths.is_empty()).then(|| paths.join("\r\n"))
    }

    pub fn selected_parent_folder(&self) -> Option<std::path::PathBuf> {
        let &[id] = self.selected.as_slice() else { return None };
        let item = self.items.iter().find(|item| item.id == id)?;
        let parent = std::path::Path::new(&item.path).parent()?;
        parent.is_absolute().then(|| parent.to_path_buf())
    }

    pub fn paths_for(&self, id: u64) -> Vec<String> {
        let batch = self.selected.contains(&id);
        self.items
            .iter()
            .filter(|item| item.id == id || (batch && self.selected.contains(&item.id)))
            .map(|item| item.path.clone())
            .collect()
    }
}

#[derive(Clone, Copy)]
pub struct SuctionAnimState {
    pub origin: [f32; 2],
    pub count: usize,
    pub t: f32,
    pub spring: Spring,
}

impl SuctionAnimState {
    pub fn new(origin: [f32; 2], count: usize) -> Self {
        let mut spring = Spring::new(0.0, 320.0, 19.0);
        spring.set_target(1.0);
        Self {
            origin,
            count,
            t: 0.0,
            spring,
        }
    }

    pub fn step(&mut self, dt: f32) -> bool {
        self.t = (self.t + dt / 0.58).min(1.0);
        self.spring.step(dt) || self.t < 1.0
    }

    pub fn squash(&self) -> f32 {
        let v = self.spring.value;
        0.32 * v * (1.0 - v)
    }

    pub fn card(&self, i: usize, center: [f32; 2]) -> [f32; 3] {
        let u = ((self.t - i as f32 * 0.045) / 0.60).clamp(0.0, 1.0);
        let angle = i as f32 * 2.4 + u * 4.6;
        let radius = 4.0 * u * (1.0 - u) * (22.0 + i as f32 * 3.0);
        [
            self.origin[0] + (center[0] - self.origin[0]) * u + angle.cos() * radius,
            self.origin[1] + (center[1] - self.origin[1]) * u + angle.sin() * radius * 0.55,
            1.0 - u * u,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistence_is_optional_and_never_deletes_source_files() -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "pillfer-shelf-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&dir)?;
        let a = dir.join("ghi chú.txt");
        let b = dir.join("deleted.txt");
        fs::write(&a, "a")?;
        fs::write(&b, "b")?;
        let mut shelf = Shelf::default();
        shelf.add(vec![a.display().to_string(), b.display().to_string()]);
        shelf.persist_to(&dir, true)?;
        assert!(Shelf::restore_from(&dir, false).items.is_empty());
        fs::remove_file(b)?;
        let restored = Shelf::restore_from(&dir, true);
        assert_eq!(restored.items.len(), 1);
        assert_eq!(restored.items[0].name, "ghi chú.txt");
        restored.persist_to(&dir, true)?;
        restored.persist_to(&dir, false)?;
        assert!(!dir.join("shelf.json").exists());
        assert_eq!(fs::read_to_string(&a)?, "a");
        fs::remove_file(a)?;
        fs::remove_dir(dir)?;
        Ok(())
    }

    #[test]
    fn suction_starts_at_drop_and_settles_at_center() {
        let mut anim = SuctionAnimState::new([5.0, 32.0], 6);
        let center = [102.0, 12.0];
        assert_eq!(anim.card(0, center), [5.0, 32.0, 1.0]);
        let mut rebound = false;
        for _ in 0..144 {
            anim.step(1.0 / 120.0);
            rebound |= anim.squash() < 0.0;
        }
        assert!(rebound);
        assert!(!anim.step(0.016));
        assert_eq!(anim.card(5, center), [102.0, 12.0, 0.0]);
        assert_eq!(anim.squash(), 0.0);
    }

    #[test]
    fn shelf_filters_missing_paths_and_exports_only_the_requested_selection() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = ["Cargo.toml", "src/lib.rs", "src/shelf.rs"]
            .map(|x| root.join(x).display().to_string());
        let mut shelf = Shelf::default();
        let mut paths = files.to_vec();
        paths.push(files[0].clone());
        paths.push(root.join("missing.zzzz").display().to_string());
        assert_eq!(shelf.add(paths), 3);
        assert!(shelf.selected_path_text().is_none());
        assert!(shelf.selected_parent_folder().is_none());
        shelf.toggle(1);
        assert_eq!(shelf.selected_parent_folder().as_deref(), Some(root));
        shelf.toggle(2);
        assert!(shelf.selected_parent_folder().is_none());
        assert_eq!(shelf.selected_path_text(), Some(files[..2].join("\r\n")));
        assert_eq!(shelf.paths_for(2), files[..2]);
        assert_eq!(shelf.paths_for(3), files[2..]);
    }
}
