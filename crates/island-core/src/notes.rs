use crate::ToolPage;
use anyhow::{Result, ensure};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub text: String,
    pub done: Option<bool>,
    pub pinned: bool,
}

#[derive(Default)]
pub struct Notes {
    pub rows: Vec<Note>,
    pub page: ToolPage,
    pub draft: String,
    pub todo: bool,
    pub editing: Option<usize>,
    pub save_error: bool,
    cursor: usize,
    removed: Option<(usize, Note)>,
    path: PathBuf,
    original: Option<String>,
    dirty: bool,
}

const HEADER: &str = "# Pillfer Notes";
const PIN: &str = "<!-- pinned --> ";
pub const MAX_CHARS: usize = 240;

fn existing(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

impl Notes {
    pub fn load(path: PathBuf) -> Self {
        let mut notes = Self {
            path,
            ..Default::default()
        };
        if notes.read().is_err() {
            notes.save_error = true;
        }
        notes
    }

    fn read(&mut self) -> Result<()> {
        let Some(source) = existing(&self.path)? else {
            return Ok(());
        };
        let mut lines = source.lines();
        ensure!(lines.next() == Some(HEADER), "Unexpected notes format");
        let mut rows = Vec::new();
        for line in lines.filter(|l| !l.trim().is_empty()) {
            let (done, body) = if let Some(s) = line.strip_prefix("- [ ] ") {
                (Some(false), s)
            } else if let Some(s) = line.strip_prefix("- [x] ") {
                (Some(true), s)
            } else if let Some(s) = line.strip_prefix("- ") {
                (None, s)
            } else {
                anyhow::bail!("Unexpected note")
            };
            let pinned = body.starts_with(PIN);
            let text = body.strip_prefix(PIN).unwrap_or(body);
            let text = text.strip_prefix('\\').unwrap_or(text);
            rows.push(Note {
                text: text.into(),
                done,
                pinned,
            });
        }
        self.rows = rows;
        self.original = Some(source);
        Ok(())
    }

    fn save(&mut self) -> Result<()> {
        let mut out = format!("{HEADER}\n\n");
        for row in &self.rows {
            out.push_str(match row.done {
                Some(true) => "- [x] ",
                Some(false) => "- [ ] ",
                None => "- ",
            });
            if row.pinned {
                out.push_str(PIN);
            }
            if row.text.starts_with(['[', '<', '\\']) {
                out.push('\\');
            }
            out.push_str(&row.text);
            out.push('\n');
        }
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        ensure!(
            existing(&self.path)? == self.original,
            "Notes changed externally"
        );
        let tmp = self.path.with_extension("md.tmp");
        fs::write(&tmp, &out)?;
        fs::rename(tmp, &self.path)?;
        self.original = Some(out);
        self.dirty = false;
        Ok(())
    }

    pub fn flush(&mut self) {
        if self.dirty {
            self.save_error = self.save().is_err();
            self.dirty = false;
        }
    }

    pub fn pinned(&self) -> Option<&Note> {
        self.rows.iter().find(|n| n.pinned)
    }
    pub fn can_undo(&self) -> bool {
        self.removed.is_some()
    }
    pub fn at_limit(&self) -> bool {
        self.draft.chars().count() >= MAX_CHARS
    }
    pub fn insert(&mut self, ch: char) {
        if !self.at_limit() && !ch.is_control() {
            self.draft.insert(self.cursor, ch);
            self.cursor += ch.len_utf8();
        }
    }
    pub fn left(&mut self) {
        self.cursor = self.draft[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
    }
    pub fn right(&mut self) {
        if let Some(c) = self.draft[self.cursor..].chars().next() {
            self.cursor += c.len_utf8();
        }
    }
    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.left();
            self.draft.remove(self.cursor);
        }
    }
    pub fn delete_char(&mut self) {
        if self.cursor < self.draft.len() {
            self.draft.remove(self.cursor);
        }
    }
    pub fn set_input(&mut self, text: String, caret: usize) {
        self.cursor = caret.min(text.len());
        while !text.is_char_boundary(self.cursor) { self.cursor -= 1; }
        self.draft = text;
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn cancel(&mut self) {
        self.editing = None;
        self.draft.clear();
        self.cursor = 0;
        self.todo = false;
    }
    pub fn commit(&mut self) {
        let text = self.draft.trim().to_owned();
        if !text.is_empty() {
            if let Some(i) = self.editing {
                let row = &mut self.rows[i];
                row.text = text;
                row.done = self.todo.then_some(row.done.unwrap_or(false));
            } else {
                self.rows.insert(
                    0,
                    Note {
                        text,
                        done: self.todo.then_some(false),
                        pinned: false,
                    },
                );
                self.page = ToolPage::default();
            }
            self.dirty = true;
        }
        self.cancel();
    }

    pub fn edit(&mut self, i: usize) {
        if i >= self.rows.len() || self.editing == Some(i) {
            return;
        }
        let shift = self.editing.is_none() && !self.draft.trim().is_empty();
        self.commit();
        let index = i + usize::from(shift);
        let note = &self.rows[index];
        self.draft.clone_from(&note.text);
        self.cursor = self.draft.len();
        self.todo = note.done.is_some();
        self.editing = Some(index);
    }

    pub fn check(&mut self, i: usize) {
        if let Some(note) = self.rows.get_mut(i) {
            let done = !note.done.unwrap_or(false);
            note.done = Some(done);
            if done {
                note.pinned = false;
            }
            if self.editing == Some(i) {
                self.todo = true;
            }
            self.dirty = true;
        }
    }
    pub fn pin(&mut self, i: usize) {
        if i >= self.rows.len() {
            return;
        }
        let enable = !self.rows[i].pinned;
        for (idx, note) in self.rows.iter_mut().enumerate() {
            note.pinned = enable && i == idx;
        }
        self.dirty = true;
    }
    pub fn remove(&mut self, i: usize) {
        if i >= self.rows.len() {
            return;
        }
        if self.editing == Some(i) {
            self.commit();
        }
        self.editing = self.editing.map(|e| if e > i { e - 1 } else { e });
        self.removed = Some((i, self.rows.remove(i)));
        self.page.advance(0, self.rows.len());
        self.dirty = true;
    }
    pub fn undo(&mut self) {
        if let Some((i, mut note)) = self.removed.take() {
            if self.pinned().is_some() {
                note.pinned = false;
            }
            self.editing = self.editing.map(|e| if e >= i { e + 1 } else { e });
            self.rows.insert(i, note);
            self.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn add(notes: &mut Notes, s: &str) {
        for c in s.chars() {
            notes.insert(c);
        }
        notes.commit();
    }
    #[test]
    fn markdown_roundtrip_and_external_edit_protection() {
        let path = std::env::temp_dir().join(format!(
            "pillfer-notes-{}-{}.md",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut notes = Notes::load(path.clone());
        notes.todo = true;
        add(&mut notes, "Gọi mẹ");
        add(&mut notes, "[x] literal");
        add(&mut notes, "<!-- pinned --> literal");
        notes.pin(1);
        notes.check(2);
        notes.flush();
        assert!(!notes.save_error);
        let mut loaded = Notes::load(path.clone());
        assert_eq!(notes.rows, loaded.rows);
        assert_eq!(loaded.pinned().unwrap().text, "[x] literal");
        loaded.edit(1);
        loaded.left();
        loaded.backspace();
        loaded.insert('é');
        loaded.right();
        loaded.commit();
        loaded.flush();
        assert_eq!(Notes::load(path.clone()).rows[1].text, "[x] literél");
        fs::write(&path, "external").unwrap();
        loaded.remove(0);
        loaded.flush();
        assert!(loaded.save_error);
        assert_eq!(fs::read_to_string(&path).unwrap(), "external");
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn editor_moves_by_unicode_scalar_and_keeps_the_edited_row() {
        let mut n = Notes::default();
        add(&mut n, "Mẹ");
        add(&mut n, "B");
        n.edit(1);
        n.backspace();
        n.insert('á');
        n.remove(0);
        n.undo();
        n.commit();
        assert_eq!(n.rows[1].text, "Má");
        n.pin(0);
        n.pin(1);
        n.check(1);
        assert!(n.pinned().is_none());
        n.edit(0);
        n.insert('a');
        n.cancel();
        assert_eq!(n.rows[0].text, "B");
    }
}
