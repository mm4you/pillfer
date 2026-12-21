use crate::{Config, ShelfItem, Spring};
use std::{fs, path::Path};

pub const CAPACITY: usize = 12;

#[derive(Default)]
pub struct Shelf {
    pub items: Vec<ShelfItem>,
    pub selected: Vec<u64>,
    next_id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ImageAction {
    Png,
    Jpeg,
    WebP,
    HalfSize,
}

pub fn selected_image<'a>(items: &'a [ShelfItem], selected: &[u64]) -> Option<&'a str> {
    let [id] = selected else { return None };
    let path = &items.iter().find(|item| item.id == *id)?.path;
    let ext = Path::new(path).extension()?.to_str()?;
    ["png", "jpg", "jpeg", "webp"].iter()
        .any(|suffix| ext.eq_ignore_ascii_case(suffix))
        .then_some(path)
}

impl ShelfItem {
    /// Keep a bare filename unless another shelf entry would look identical.
    /// Compare the entire shelf, including rows on other pages.
    pub fn display_path(&self, shelf: &[Self]) -> &str {
        let mut shared = 0;
        for other in shelf {
            if self.id != other.id && self.name.eq_ignore_ascii_case(&other.name) {
                let common = self.path.rsplit(['/', '\\'])
                    .zip(other.path.rsplit(['/', '\\']))
                    .take_while(|(a, b)| a.eq_ignore_ascii_case(b))
                    .count();
                shared = shared.max(common);
            }
        }
        if shared == 0 {
            return &self.name;
        }
        match self.path.rmatch_indices(['/', '\\']).nth(shared) {
            Some((i, _)) => &self.path[i + 1..],
            None => &self.path,
        }
    }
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

    pub fn persist(&self, enabled: bool, restoring: Option<&[String]>) -> anyhow::Result<()> {
        self.persist_to(&Config::app_dir(), enabled, restoring)
    }

    fn persist_to(&self, dir: &Path, enabled: bool, restoring: Option<&[String]>) -> anyhow::Result<()> {
        let file = dir.join("shelf.json");
        let mut paths: Vec<_> = self.items.iter().map(|item| item.path.clone()).collect();
        // Keep remembered rows until their metadata is known. Never wait for a
        // network drive just to save a local drop or quit the application.
        if enabled && let Some(excluded) = restoring {
            match fs::read(&file) {
                Ok(data) => {
                    for old in serde_json::from_slice::<Vec<String>>(&data)? {
                        if paths.len() == CAPACITY { break; }
                        if !paths.iter().chain(excluded).any(|p| p.eq_ignore_ascii_case(&old)) {
                            paths.push(old);
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        if enabled && !paths.is_empty() {
            fs::create_dir_all(dir)?;
            let mut temp = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer(&mut temp, &paths)?;
            temp.persist(file).map_err(|e| e.error)?;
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

    // Reserve stable row IDs in request order. Metadata for an older drive can
    // arrive after a newer local drop, which must stay at the front.
    pub fn reserve_batch(&mut self) -> u64 {
        let base = self.next_id;
        self.next_id += CAPACITY as u64;
        base
    }

    pub fn merge_batch(&mut self, base: u64, batch: Shelf) -> usize {
        let index = self.items.iter().take_while(|row| row.id > base).count();
        let mut added = 0;
        for mut item in batch.items {
            if index + added >= CAPACITY { break; }
            if self.items.iter().any(|row| row.path.eq_ignore_ascii_case(&item.path)) { continue; }
            added += 1;
            item.id = base + added as u64;
            self.items.insert(index + added - 1, item);
        }
        self.items.truncate(CAPACITY);
        self.selected.retain(|id| self.items.iter().any(|row| row.id == *id));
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
    origin: [f32; 2],
    cards: usize,
    elapsed: f32,
    spring: Spring,
}

impl SuctionAnimState {
    const FLIGHT: f32 = 0.28;
    const STAGGER: f32 = 0.028;
    const IMPACT: f32 = 0.235;
    const RIPPLE: f32 = 0.34;

    pub fn new(origin: [f32; 2], count: usize) -> Self {
        Self {
            origin,
            cards: count.clamp(1, 6),
            elapsed: 0.0,
            // Work in percent so the spring's settling tolerance stays subpixel.
            spring: Spring::new(0.0, 520.0, 21.0),
        }
    }

    pub fn cards(&self) -> usize {
        self.cards
    }

    pub fn receiving(&self) -> bool {
        self.elapsed < Self::FLIGHT + (self.cards - 1) as f32 * Self::STAGGER
    }

    pub fn step(&mut self, dt: f32) -> bool {
        let end = self.elapsed + dt.clamp(0.0, 0.05);
        // Split at contact times so a slow frame cannot skip or duplicate a hit.
        for i in 0..self.cards {
            let hit = Self::IMPACT + i as f32 * Self::STAGGER;
            if self.elapsed < hit && hit <= end {
                self.spring.step(hit - self.elapsed);
                self.elapsed = hit;
                self.spring.velocity += if i == 0 { 310.0 } else { 75.0 };
            }
        }
        let moving = self.spring.step(end - self.elapsed);
        self.elapsed = end;
        moving || self.elapsed < Self::IMPACT + Self::RIPPLE
    }

    pub fn squash(&self) -> f32 {
        (self.spring.value * 0.01).clamp(-0.05, 0.12)
    }

    pub fn ripple(&self) -> f32 {
        if self.elapsed < Self::IMPACT {
            1.0 // shader's inactive value
        } else {
            ((self.elapsed - Self::IMPACT) / Self::RIPPLE).min(1.0)
        }
    }

    pub fn card(&self, i: usize, center: [f32; 2]) -> [f32; 3] {
        let u = ((self.elapsed - i as f32 * Self::STAGGER) / Self::FLIGHT).clamp(0.0, 1.0);
        if u >= 1.0 {
            return [center[0], center[1], 0.0];
        }
        // Lift away from the pointer, fan out, then accelerate into the throat.
        let side = if self.origin[0] <= center[0] { -1.0 } else { 1.0 };
        let fan = if i % 2 == 0 { side } else { -side };
        let arc = 4.0 * u * (1.0 - u);
        let pull = u * u;
        let dx = center[0] - self.origin[0];
        let dy = center[1] - self.origin[1];
        [
            self.origin[0] + dx * pull + fan * arc * (14.0 + i as f32 * 3.0),
            self.origin[1] + dy * pull + arc * (12.0 + i as f32 * 2.0),
            (1.0 - pull * u) * (1.0 + 0.09 * arc),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelf_shows_only_enough_parent_folders_to_distinguish_names() {
        let mut files = [
            r"C:\Nhạc\Bản A\Mix\demo.wav",
            r"C:\Nhạc\Bản B\Mix\DEMO.wav",
            r"C:\Nhạc\Gốc\demo.wav",
            r"C:\Nhạc\Gốc\ảnh.png",
        ].map(|path| ShelfItem {
            id: 0, path: path.into(), name: path.rsplit('\\').next().unwrap().into(), size_bytes: 0,
        });
        for (i, item) in files.iter_mut().enumerate() { item.id = i as u64; }
        assert_eq!(files[0].display_path(&files), r"Bản A\Mix\demo.wav");
        assert_eq!(files[1].display_path(&files), r"Bản B\Mix\DEMO.wav");
        assert_eq!(files[2].display_path(&files), r"Gốc\demo.wav");
        assert_eq!(files[3].display_path(&files), "ảnh.png");
        assert_eq!(files[0].display_path(&files[..1]), "demo.wav");
    }

    #[test]
    fn drop_during_slow_restore_preserves_unresolved_paths_on_disk() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = ["first", "second", "new"].map(|f| dir.path().join(f).display().to_string());
        for file in &paths { fs::write(file, "sample")?; }
        let mut previous = Shelf::default();
        previous.add(paths[..2].to_vec());
        previous.persist_to(dir.path(), true, None)?;
        let mut shelf = Shelf::default();
        shelf.add(vec![paths[2].clone()]);
        shelf.persist_to(dir.path(), true, Some(&paths[..1]))?;
        let restored = Shelf::restore_from(dir.path(), true);
        assert_eq!(restored.items.len(), 2);
        assert_eq!(restored.items[0].path, paths[2]);
        assert_eq!(restored.items[1].path, paths[1]);
        Ok(())
    }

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
        shelf.persist_to(&dir, true, None)?;
        assert!(Shelf::restore_from(&dir, false).items.is_empty());
        fs::remove_file(b)?;
        let restored = Shelf::restore_from(&dir, true);
        assert_eq!(restored.items.len(), 1);
        assert_eq!(restored.items[0].name, "ghi chú.txt");
        restored.persist_to(&dir, true, None)?;
        restored.persist_to(&dir, false, None)?;
        assert!(!dir.join("shelf.json").exists());
        assert_eq!(fs::read_to_string(&a)?, "a");
        fs::remove_file(a)?;
        fs::remove_dir(dir)?;
        Ok(())
    }

    #[test]
    fn suction_holds_the_tray_until_contact_and_bounds_batched_impacts() {
        for hz in [24, 60, 120, 144] {
            for count in [1, 2, 6, 500] {
                let mut anim = SuctionAnimState::new([192., 1.], count);
                assert_eq!(anim.cards(), count.min(6));
                let mut peak = 0.0f32;
                let mut seen_wave = false;
                for _ in 0..hz {
                    anim.step(1.0 / hz as f32);
                    if anim.elapsed < SuctionAnimState::IMPACT {
                        assert_eq!(anim.squash(), 0.0);
                        assert_eq!(anim.ripple(), 1.0);
                    }
                    let last = anim.card(anim.cards() - 1, [100., 23.]);
                    assert_eq!(anim.receiving(), last[2] > 0.0);
                    peak = peak.max(anim.squash());
                    seen_wave |= anim.ripple() < 1.0;
                }
                assert!(seen_wave && (0.06..=0.12).contains(&peak));
                assert!(!anim.receiving());
                assert!(!anim.step(0.016));
            }
        }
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
