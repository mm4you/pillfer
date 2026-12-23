use island_core::{HitZone, notes::Notes};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::{
            Controls::{EM_GETSEL, EM_LIMITTEXT, EM_SETSEL},
            Input::KeyboardAndMouse::{GetFocus, SetFocus},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, Result, w},
};

const QUERY_LIMIT: usize = 480;
// Leave room for UTF-16 surrogate pairs and one extra character so the model
// can reject a partial paste without cutting off an existing suffix.
const EDIT_UNITS: usize = 2 * (QUERY_LIMIT + 1);

pub(super) fn append_query(query: &mut String, input: &str) -> bool {
    let remaining = QUERY_LIMIT.saturating_sub(query.chars().count());
    let before = query.len();
    query.extend(input.chars().filter(|c| !c.is_control()).take(remaining));
    before != query.len()
}

pub(super) fn edit_units(hwnd: HWND) -> Vec<u16> {
    // Existing Markdown rows can be longer than the interactive input limit.
    let len = unsafe { GetWindowTextLengthW(hwnd) }.max(0) as usize;
    let mut units = vec![0; len + 1];
    let used = unsafe { GetWindowTextW(hwnd, &mut units) } as usize;
    units.truncate(used);
    units
}

pub(super) fn edit_selection(hwnd: HWND) -> (u32, u32) {
    // The packed return value of EM_GETSEL is limited to 16 bits per endpoint.
    let (mut start, mut end) = (0u32, 0u32);
    unsafe {
        SendMessageW(hwnd, EM_GETSEL, Some(WPARAM(std::ptr::addr_of_mut!(start) as usize)),
            Some(LPARAM(std::ptr::addr_of_mut!(end) as isize)));
    }
    (start, end)
}

// Byte offsets are internal. The native control and DirectWrite use UTF-16.
fn fit_edit(
    previous: &str, range: (u32, u32), mut value: String, mut caret: usize, limit: usize,
) -> (String, usize) {
    if value == previous { return (value, caret); }
    caret -= value[..caret].chars().filter(|c| c.is_control()).map(char::len_utf8).sum::<usize>();
    value.retain(|c| !c.is_control());
    let count = value.chars().count();
    if count <= limit { return (value, caret); }

    // Allow shortening a long imported note without silently discarding its tail.
    let excess = count.saturating_sub(limit.max(previous.chars().count()));
    if excess == 0 { return (value, caret); }
    // A paste followed by End may be observed in a single message batch.
    // First check the old selection's surroundings, even for repeated letters.
    let offset = |units: u32| {
        let mut left = units as usize;
        previous.char_indices().find_map(|(i, ch)| {
            if left < ch.len_utf16() { return Some(i); }
            left -= ch.len_utf16();
            None
        }).unwrap_or(previous.len())
    };
    let prefix = &previous[..offset(range.0)];
    let suffix = &previous[offset(range.1)..];
    let end = if value.starts_with(prefix) && value.ends_with(suffix) {
        value.len() - suffix.len()
    } else if caret < value.len() && previous.ends_with(&value[caret..]) {
        caret
    } else {
        // Selection can move again before a batched change is pulled.
        let suffix: usize = previous.chars().rev().zip(value.chars().rev())
            .take_while(|(old, new)| old == new).map(|(ch, _)| ch.len_utf8()).sum();
        value.len() - suffix
    };
    let start = value[..end].char_indices().rev().nth(excess - 1).unwrap().0;
    caret -= caret.min(end).saturating_sub(start);
    value.replace_range(start..end, "");
    (value, caret)
}

pub trait EditTarget {
    fn text(&self) -> &str;
    fn update(&mut self, value: String, caret: usize) -> bool;
    fn limit(&self) -> usize { QUERY_LIMIT }
}

impl EditTarget for Notes {
    fn text(&self) -> &str { &self.draft }
    fn limit(&self) -> usize { island_core::notes::MAX_CHARS }
    fn update(&mut self, value: String, caret: usize) -> bool {
        if self.draft == value && self.cursor() == caret { return false; }
        self.set_input(value, caret);
        true
    }
}

impl EditTarget for String {
    fn text(&self) -> &str { self }
    fn update(&mut self, value: String, _: usize) -> bool {
        if *self == value { return false; }
        *self = value;
        true
    }
}

// Place the native editor directly under the DirectComposition text layer.
// The same physical rectangle receives mouse, keyboard, IME and accessibility input.
pub struct NoteInput {
    pub hwnd: HWND,
    owner: HWND,
    pub active: bool,
    pub ime: Box<crate::note_ime::InlineIme>,
    pub preview: Option<(String, u32)>,
    mirrored: String,
    pub selection: (u32, u32),
    endpoint: u32,
    bounds: Option<[i32; 4]>,
}

impl Drop for NoteInput {
    fn drop(&mut self) {
        self.ime.uninstall(self.hwnd);
    }
}

impl NoteInput {
    pub fn new(owner: HWND) -> Result<Self> {
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                None,
                WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                0,
                0,
                Some(owner),
                None,
                None,
                None,
            )?
        };
        unsafe {
            SendMessageW(hwnd, EM_LIMITTEXT, Some(WPARAM(EDIT_UNITS)), None);
        }
        Ok(Self {
            hwnd,
            owner,
            active: false,
            ime: crate::note_ime::InlineIme::install(hwnd)?,
            preview: None,
            mirrored: String::new(),
            selection: (0, 0),
            endpoint: 0,
            bounds: None,
        })
    }
    pub fn place(&mut self, zone: Option<&HitZone>, dpi: f32) {
        let next =
            zone.map(|z| [z.left, z.top, z.right, z.bottom].map(|v| (v * dpi).round() as i32));
        if next == self.bounds {
            return;
        }
        if let Some([x, y, right, bottom]) = next {
            unsafe {
                if SetWindowPos(
                    self.hwnd,
                    None,
                    x,
                    y,
                    right - x,
                    bottom - y,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
                )
                .is_err()
                {
                    return;
                }
            }
            if self.bounds.is_none()
                && self.active
                && unsafe { GetForegroundWindow() } == self.owner
            {
                unsafe {
                    let _ = SetFocus(Some(self.hwnd));
                }
            }
        } else {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.bounds = next;
    }

    // Use DirectWrite's glyph positions for the mouse, including scrolled text.
    pub fn route_pointer(&self, msg: &mut MSG) {
        let Some([x, y, _, _]) = self.bounds else {
            return;
        };
        if !matches!(
            msg.message,
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_MOUSEMOVE
        ) {
            return;
        }
        if matches!(msg.message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
            self.focus();
            msg.message = WM_LBUTTONDOWN;
        }
        let px = (msg.lParam.0 as i16 as i32 + x) as u16;
        let py = ((msg.lParam.0 >> 16) as i16 as i32 + y) as u16;
        msg.lParam = LPARAM(px as isize | ((py as isize) << 16));
        msg.hwnd = self.owner;
    }

    pub fn focus(&self) {
        unsafe {
            if GetForegroundWindow() != self.owner {
                let _ = SetForegroundWindow(self.owner);
            }
            if GetForegroundWindow() == self.owner {
                let _ = SetFocus(Some(self.hwnd));
            }
        }
    }
    pub fn focused(&self) -> bool {
        unsafe { GetFocus() == self.hwnd }
    }

    fn replace_text(&mut self, target: &str, at: usize) {
        unsafe {
            if SetWindowTextW(self.hwnd, &HSTRING::from(target)).is_ok() {
                SendMessageW(self.hwnd, EM_SETSEL, Some(WPARAM(at)), Some(LPARAM(at as isize)));
                self.selection = (at as u32, at as u32);
                self.endpoint = at as u32;
                self.mirrored = target.into();
            }
        }
    }

    pub fn sync(&mut self, open: bool, request_focus: bool, notes: &dyn EditTarget) {
        if !open && !self.active {
            return;
        }
        let target = if open { notes.text() } else { "" };
        if self.mirrored != target {
            self.replace_text(target, target.encode_utf16().count());
        }
        if open && (request_focus || !self.active) {
            self.focus();
        }
        if !open && self.focused() {
            unsafe {
                let _ = SetFocus(Some(self.owner));
            }
        }
        self.active = open;
        if !open {
            self.place(None, 1.);
        }
    }

    pub fn select(&mut self, anchor: u32, end: u32, notes: &mut dyn EditTarget) {
        unsafe {
            SendMessageW(
                self.hwnd,
                EM_SETSEL,
                Some(WPARAM(anchor as usize)),
                Some(LPARAM(end as isize)),
            );
        }
        self.pull_at(notes, Some(end));
    }

    pub fn pull(&mut self, notes: &mut dyn EditTarget) -> bool {
        self.pull_at(notes, None)
    }

    fn pull_at(&mut self, notes: &mut dyn EditTarget, end: Option<u32>) -> bool {
        if !self.active {
            return false;
        }
        let buf = edit_units(self.hwnd);
        let len = buf.len();
        let range = edit_selection(self.hwnd);
        let previous_range = self.selection;
        let selection_changed = previous_range != range;
        // EM_GETSEL returns sorted endpoints, even when dragging backwards.
        if let Some(end) = end {
            self.endpoint = end.clamp(range.0, range.1);
        } else if selection_changed {
            self.endpoint = if self.selection.1 == range.1 {
                range.0
            } else {
                range.1
            };
        }
        self.selection = range;
        let mut pos = (self.endpoint as usize).min(len);
        if pos > 0 && pos < len && (0xd800..=0xdbff).contains(&buf[pos - 1])
            && (0xdc00..=0xdfff).contains(&buf[pos]) {
            pos -= 1;
        }
        let raw = String::from_utf16_lossy(&buf);
        let caret = char::decode_utf16(buf[..pos].iter().copied())
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER).len_utf8()).sum();
        let (text, caret) = fit_edit(&self.mirrored, previous_range, raw.clone(), caret, notes.limit());
        let corrected = raw != text;
        if corrected {
            self.replace_text(&text, text[..caret].encode_utf16().count());
        } else {
            self.mirrored = raw;
        }
        notes.update(text, caret) || selection_changed || corrected
    }
}

#[test]
fn replacement_limits_apply_only_to_inserted_characters() {
    let old = "a📷bộ📷a";
    let limit = old.chars().count();
    for start in 0..=limit {
        for end in start..=limit {
            let prefix: String = old.chars().take(start).collect();
            let suffix: String = old.chars().skip(end).collect();
            let range = (prefix.encode_utf16().count() as u32,
                (old.encode_utf16().count() - suffix.encode_utf16().count()) as u32);
            for inserted in ["bộ📷bộ📷a", "a📷bộ📷a+", "độ sáng", "📷📷📷📷📷📷📷"] {
                let accepted: String = inserted.chars().take(end - start).collect();
                let value = format!("{prefix}{inserted}{suffix}");
                let expected = format!("{prefix}{accepted}{suffix}");
                for (caret, expected_at) in [(0, 0), (prefix.len() + inserted.len(), prefix.len() + accepted.len()),
                    (value.len(), expected.len())] {
                    let (actual, at) = fit_edit(old, range, value.clone(), caret, limit);
                    assert_eq!(actual, expected);
                    assert_eq!(at, expected_at);
                }
            }
        }
    }
}

#[test]
fn overflowing_edits_preserve_the_existing_tail_and_unicode_caret() {
    for (old, left, right, limit, expected, at) in [
        ("abc", "az", "abc", 4, "aabc", "a"),
        ("abc", "axyb", "c", 3, "axc", "ax"),
        ("mẹ", "📷độ", "mẹ", 3, "📷mẹ", "📷"),
        ("mẹ", "📷độ", "mẹ", 2, "mẹ", ""),
        ("mẹ", "a\tb", "mẹ", 4, "abmẹ", "ab"),
        ("dòng cũ", "d", " cũ", 3, "d cũ", "d"),
    ] {
        let last = old.encode_utf16().count() as u32;
        let (text, caret) = fit_edit(old, (last, last), format!("{left}{right}"), left.len(), limit);
        assert_eq!(text, expected);
        assert_eq!(&text[..caret], at);
    }
    let mut query = "📷".repeat(QUERY_LIMIT - 1);
    assert!(append_query(&mut query, "\nđộ sáng"));
    assert!(query.ends_with('đ'));
    assert!(!append_query(&mut query, "x"));
}

#[cfg(test)]
#[test]
fn native_edit_unicode_save_and_reload() -> anyhow::Result<()> {
    let owner = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            None,
            WS_POPUP,
            0,
            0,
            1,
            1,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )?
    };
    let path = std::env::temp_dir().join(format!(
        "pillfer-native-{}-{}.md",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    let mut notes = Notes::load(path.clone());
    let mut input = NoteInput::new(owner)?;
    input.active = true;
    let field = HitZone {
        id: island_core::HitZoneId::NoteInput,
        left: 120.,
        top: 80.,
        right: 320.,
        bottom: 104.,
    };
    input.place(Some(&field), 1.25);
    let mut rect = windows::Win32::Foundation::RECT::default();
    unsafe {
        GetClientRect(input.hwnd, &mut rect)?;
    }
    assert_eq!((rect.right, rect.bottom), (250, 30));
    let mut drag = MSG {
        hwnd: input.hwnd,
        message: WM_MOUSEMOVE,
        lParam: LPARAM(25 | (15 << 16)),
        ..Default::default()
    };
    input.route_pointer(&mut drag);
    assert_eq!(drag.hwnd, owner);
    assert_eq!(drag.lParam.0, 175 | (115 << 16));
    // Message-only owner keeps this test off the user's desktop.
    unsafe {
        let _ = SetFocus(Some(input.hwnd));
    }
    assert!(input.focused());
    // Exercise the same keyboard translation path as the overlay pump.
    unsafe {
        let key = MSG {
            hwnd: GetFocus(),
            message: WM_KEYDOWN,
            wParam: WPARAM(b'A' as usize),
            lParam: LPARAM(1),
            ..Default::default()
        };
        assert!(TranslateMessage(&key).as_bool());
        DispatchMessageW(&key);
        let mut typed = MSG::default();
        assert!(PeekMessageW(&mut typed, Some(input.hwnd), WM_CHAR, WM_CHAR, PM_REMOVE).as_bool());
        DispatchMessageW(&typed);
        assert!(input.pull(&mut notes));
        assert_eq!(notes.draft.chars().count(), 1);
        SendMessageW(input.hwnd, WM_CHAR, Some(WPARAM(8)), Some(LPARAM(1)));
        assert!(input.pull(&mut notes));
        assert!(notes.draft.is_empty());
    }
    for unit in "Nhắc gọi mẹ".encode_utf16() {
        unsafe {
            SendMessageW(
                input.hwnd,
                WM_CHAR,
                Some(WPARAM(unit as usize)),
                Some(LPARAM(1)),
            );
        }
    }
    assert!(input.pull(&mut notes));
    assert_eq!(notes.draft, "Nhắc gọi mẹ");
    unsafe {
        SendMessageW(input.hwnd, EM_SETSEL, Some(WPARAM(4)), Some(LPARAM(4)));
    }
    assert!(input.pull(&mut notes));
    assert_eq!(&notes.draft[..notes.cursor()], "Nhắc");
    input.select(11, 9, &mut notes);
    assert_eq!(input.selection, (9, 11));
    assert_eq!(&notes.draft[..notes.cursor()], "Nhắc gọi ");
    for unit in "bố".encode_utf16() {
        unsafe {
            SendMessageW(
                input.hwnd,
                WM_CHAR,
                Some(WPARAM(unit as usize)),
                Some(LPARAM(1)),
            );
        }
    }
    assert!(input.pull(&mut notes));
    assert_eq!(notes.draft, "Nhắc gọi bố");
    notes.commit();
    input.sync(true, false, &notes);
    assert!(!input.pull(&mut notes));
    input.sync(false, false, &notes);
    assert!(!input.focused());
    let mut query = String::from("Mở ảnh mới");
    input.sync(true, false, &query);
    input.select(3, 6, &mut query);
    for unit in "nhạc".encode_utf16() {
        unsafe { SendMessageW(input.hwnd, WM_CHAR, Some(WPARAM(unit as usize)), Some(LPARAM(1))); }
    }
    assert!(input.pull(&mut query));
    assert_eq!(query, "Mở nhạc mới");
    assert_eq!(input.selection, (7, 7));
    input.sync(false, false, &query);
    // Replace the selection through Win32, without opening the clipboard.
    let insert = |hwnd: HWND, value: &str| {
        let units: Vec<_> = value.encode_utf16().chain([0]).collect();
        unsafe {
            SendMessageW(hwnd, windows::Win32::UI::Controls::EM_REPLACESEL,
                Some(WPARAM(1)), Some(LPARAM(units.as_ptr() as isize)));
        }
    };
    let tail = "đ".repeat(238);
    notes.set_input(format!("ab{tail}"), 0);
    input.sync(true, false, &notes);
    input.select(2, 1, &mut notes);
    insert(input.hwnd, "📷abc");
    assert!(input.pull(&mut notes));
    assert_eq!(notes.draft, format!("a📷{tail}"));
    assert_eq!(&notes.draft[..notes.cursor()], "a📷");
    assert_eq!(input.selection, (3, 3));
    input.sync(true, false, &notes);
    assert!(!input.pull(&mut notes));
    input.select(1, 3, &mut notes);
    insert(input.hwnd, "mới");
    unsafe {
        SendMessageW(input.hwnd, EM_SETSEL, Some(WPARAM(242)), Some(LPARAM(242)));
    }
    assert!(input.pull(&mut notes));
    assert_eq!(notes.draft, format!("am{tail}"));
    assert_eq!(notes.cursor(), notes.draft.len());
    assert_eq!(input.selection, (240, 240));
    notes.cancel();
    input.sync(false, false, &notes);
    query = "📷".repeat(QUERY_LIMIT - 1);
    input.sync(true, false, &query);
    input.select(2, 2, &mut query);
    insert(input.hwnd, "độ sáng");
    assert!(input.pull(&mut query));
    assert_eq!(query, format!("📷đ{}", "📷".repeat(QUERY_LIMIT - 2)));
    assert_eq!(input.selection, (3, 3));
    assert_eq!(String::from_utf16(&edit_units(input.hwnd))?, query);
    input.sync(false, false, &query);
    let locale = island_core::i18n::Locale::load("vi", 0);
    let index = island_core::PaletteIndex::builtins(&locale);
    let mut palette = island_core::PaletteState::default();
    for (term, addr) in [
        ("độ sáng", island_core::quick::Tool::Audio),
        ("phần cứng", island_core::quick::Tool::Hardware),
        ("chụp ảnh", island_core::quick::Tool::Camera),
    ] {
        palette.reopen(&index, &locale);
        input.sync(true, false, &palette.query);
        assert!(palette.query.is_empty());
        assert_eq!(palette.selected, 0);
        palette.move_selection(1);
        assert_eq!(palette.selected, 1);
        for unit in term.encode_utf16() {
            unsafe { SendMessageW(input.hwnd, WM_CHAR, Some(WPARAM(unit as usize)), Some(LPARAM(1))); }
        }
        assert!(input.pull(&mut palette.query));
        assert_eq!(palette.query, term);
        palette.refresh(&index, &locale);
        assert_eq!(palette.selected, 0);
        assert!(matches!(palette.results[palette.selected].action,
            island_core::PaletteAction::Builtin(island_core::BuiltinCmd::OpenTool(tool)) if tool == addr));
        palette.move_selection(20);
        assert_eq!(palette.selected, palette.results.len() - 1);
        input.sync(false, false, &palette.query);
        assert!(!input.focused());
    }
    assert!(notes.draft.is_empty());
    notes.flush();
    let stored = Notes::load(path.clone());
    assert_eq!(stored.rows[0].text, "Nhắc gọi bố");
    std::fs::remove_file(path)?;
    unsafe {
        DestroyWindow(owner)?;
    }
    Ok(())
}
