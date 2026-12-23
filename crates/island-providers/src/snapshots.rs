//! Keep only the newest state of each continuously updated source. A slow
//! renderer must not retain every old clipboard history or cover image.
use crossbeam_channel::Sender;
use island_core::IslandEvent;
use std::sync::{Arc, Mutex, Weak};

type Pending = Mutex<Vec<IslandEvent>>;

pub struct Snapshots(Arc<Pending>);

#[derive(Clone)]
pub struct Publisher {
    pending: Weak<Pending>,
    ordered: Sender<IslandEvent>,
}

pub(crate) fn channel(ordered: Sender<IslandEvent>) -> (Publisher, Snapshots) {
    let pending = Arc::new(Mutex::new(Vec::with_capacity(5)));
    let publisher = Publisher {
        pending: Arc::downgrade(&pending),
        ordered,
    };
    (publisher, Snapshots(pending))
}

impl Publisher {
    pub(crate) fn send(&self, event: IslandEvent) -> Result<(), ()> {
        use IslandEvent::*;
        if !matches!(
            event,
            ClipboardUpdated(_)
                | SpectrumUpdated(_)
                | MediaUpdated(_)
                | AudioSessionsUpdated(..)
                | MasterAudioUpdated { .. }
        ) {
            return self.ordered.send(event).map_err(|_| ());
        }
        let shared = self.pending.upgrade().ok_or(())?;
        let mut pending = shared.lock().unwrap_or_else(|err| err.into_inner());
        let kind = std::mem::discriminant(&event);
        // Move replacements to the end: a mixer snapshot also includes the
        // master volume, which must not overwrite a more recent volume update.
        let old = pending
            .iter()
            .position(|e| std::mem::discriminant(e) == kind)
            .map(|i| pending.remove(i));
        pending.push(event);
        drop(pending);
        drop(old);
        Ok(())
    }
}

impl Snapshots {
    pub fn take_into(&self, buffer: &mut Vec<IslandEvent>) {
        debug_assert!(buffer.is_empty());
        // Rendering should never wait on a producer. Busy updates remain
        // available for the next iteration, even if there is no new event.
        if let Ok(mut pending) = self.0.try_lock() {
            std::mem::swap(buffer, &mut pending);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::{ClipEntry, ClipImage, IslandEvent::*, MediaState};

    #[test]
    fn stalled_consumer_keeps_one_update_per_source_and_ordered_replies() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let (publisher, snapshots) = channel(tx);
        for i in 0..10_000 {
            publisher.send(SpectrumUpdated([i as f32; 24])).unwrap();
            publisher
                .send(MasterAudioUpdated {
                    route: 1,
                    feedback: true,
                    volume: 0.1,
                    muted: true,
                })
                .unwrap();
            publisher
                .send(AudioSessionsUpdated(1, Default::default()))
                .unwrap();
            publisher
                .send(MasterAudioUpdated {
                    route: 1,
                    feedback: true,
                    volume: 0.9,
                    muted: false,
                })
                .unwrap();
        }
        publisher.send(ClipboardWritten(false)).unwrap();
        publisher.send(ClipboardWritten(true)).unwrap();
        assert!(matches!(rx.try_recv(), Ok(ClipboardWritten(false))));
        assert!(matches!(rx.try_recv(), Ok(ClipboardWritten(true))));
        assert!(rx.is_empty());
        let mut batch = Vec::new();
        snapshots.take_into(&mut batch);
        assert_eq!(batch.len(), 3);
        assert!(matches!(&batch[0], SpectrumUpdated(v) if v[0] == 9999.));
        assert!(matches!(batch[1], AudioSessionsUpdated(..)));
        assert!(matches!(batch[2], MasterAudioUpdated { muted: false, .. }));
        batch.clear();
        snapshots.take_into(&mut batch);
        assert!(batch.is_empty());
        drop(snapshots);
        assert!(publisher.send(ClipboardUpdated(Vec::new())).is_err());
    }

    #[test]
    fn old_images_release_before_the_next_frame() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let (publisher, snapshots) = channel(tx);
        let image = Arc::new(ClipImage {
            pixels: island_core::ClipPixels::Raw(vec![1; 128]),
            digest: [0; 32],
            thumbnail: vec![2; 4],
            width: 1,
            height: 1,
            v5: false,
        });
        let cover: Arc<[u8]> = Arc::from([0u8; 4]);
        let weak_image = Arc::downgrade(&image);
        let weak_cover = Arc::downgrade(&cover);
        publisher
            .send(ClipboardUpdated(vec![ClipEntry {
                id: 1,
                image: Some(image),
                preview: String::new(),
                full_text: String::new(),
            }]))
            .unwrap();
        publisher
            .send(MediaUpdated(MediaState {
                artwork_rgba: Some(cover),
                ..Default::default()
            }))
            .unwrap();
        publisher.send(ClipboardUpdated(Vec::new())).unwrap();
        publisher.send(MediaUpdated(MediaState::default())).unwrap();
        assert!(weak_image.upgrade().is_none() && weak_cover.upgrade().is_none());
        let mut batch = Vec::new();
        let guard = snapshots.0.lock().unwrap();
        snapshots.take_into(&mut batch);
        assert!(batch.is_empty());
        drop(guard);
        snapshots.take_into(&mut batch);
        assert_eq!(batch.len(), 2);
    }
}
