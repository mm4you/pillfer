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

pub trait EditTarget {
    fn text(&self) -> &str;
    fn update(&mut self, value: String, caret: usize) -> bool;
    fn limit(&self) -> usize { 480 }
}

impl EditTarget for Notes {
    fn text(&self) -> &str { &self.draft }
    fn limit(&self) -> usize { 240 }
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
            SendMessageW(hwnd, EM_LIMITTEXT, Some(WPARAM(480)), None);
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

    pub fn sync(&mut self, open: bool, request_focus: bool, notes: &dyn EditTarget) {
        if !open && !self.active {
            return;
        }
        let target = if open { notes.text() } else { "" };
        if self.mirrored != target {
            unsafe {
                if SetWindowTextW(self.hwnd, &HSTRING::from(target)).is_ok() {
                    let at = target.encode_utf16().count();
                    SendMessageW(
                        self.hwnd,
                        EM_SETSEL,
                        Some(WPARAM(at)),
                        Some(LPARAM(at as isize)),
                    );
                    self.selection = (at as u32, at as u32);
                    self.endpoint = at as u32;
                    self.mirrored = target.into();
                }
            }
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
        let mut buf = [0u16; 481];
        let len = unsafe { GetWindowTextW(self.hwnd, &mut buf) } as usize;
        let sel = unsafe { SendMessageW(self.hwnd, EM_GETSEL, None, None) }.0 as usize;
        let range = ((sel & 0xffff) as u32, (sel >> 16) as u32);
        let selection_changed = self.selection != range;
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
        let pos = (self.endpoint as usize).min(len);
        let raw = String::from_utf16_lossy(&buf[..len]);
        let text: String = raw.chars().filter(|c| !c.is_control()).take(notes.limit()).collect();
        let caret = String::from_utf16_lossy(&buf[..pos]).len().min(text.len());
        self.mirrored = raw;
        notes.update(text, caret) || selection_changed
    }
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
