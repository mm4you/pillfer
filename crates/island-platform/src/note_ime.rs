//! Render the IME composition in the island, without a floating composition window.
use std::cell::Cell;
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Controls::{EM_GETSEL, EM_REPLACESEL},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
use windows_sys::Win32::UI::Input::Ime::*;

#[derive(Default)]
pub struct InlineIme {
    pub composing: Cell<bool>,
    pub changed: Cell<bool>,
    pub preview: Cell<Option<(String, u32)>>,
}

impl InlineIme {
    pub fn install(hwnd: HWND) -> windows::core::Result<Box<Self>> {
        let state = Box::<Self>::default();
        unsafe {
            SetWindowSubclass(hwnd, Some(edit_proc), 1, &*state as *const Self as usize).ok()?;
        }
        Ok(state)
    }

    pub fn uninstall(&self, hwnd: HWND) {
        unsafe {
            let _ = RemoveWindowSubclass(hwnd, Some(edit_proc), 1);
        }
    }

    fn clear(&self) {
        self.preview.set(None);
        self.composing.set(false);
        self.changed.set(true);
    }

    fn show(&self, hwnd: HWND, text: &[u16], offset: usize) {
        let mut buf = [0u16; 481];
        let len = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
        let sel = unsafe { SendMessageW(hwnd, EM_GETSEL, None, None) }.0 as usize;
        let start = (sel & 0xffff).min(len);
        let end = (sel >> 16).clamp(start, len);
        let mut line = Vec::from(&buf[..start]);
        line.extend_from_slice(text);
        line.extend_from_slice(&buf[end..len]);
        self.preview.set(Some((
            String::from_utf16_lossy(&line),
            (start + offset.min(text.len())) as u32,
        )));
        self.composing.set(true);
        self.changed.set(true);
    }

    fn commit(&self, hwnd: HWND, text: &[u16]) {
        self.clear();
        if !text.is_empty() {
            let mut terminated = text.to_vec();
            terminated.push(0);
            unsafe {
                SendMessageW(
                    hwnd,
                    EM_REPLACESEL,
                    Some(WPARAM(1)),
                    Some(LPARAM(terminated.as_ptr() as isize)),
                );
            }
        }
    }

    pub fn finish(&self, hwnd: HWND) {
        if !self.composing.get() {
            return;
        }
        unsafe {
            let ctx = ImmGetContext(hwnd.0);
            if !ctx.is_null() {
                ImmNotifyIME(ctx, NI_COMPOSITIONSTR, CPS_COMPLETE, 0);
                ImmReleaseContext(hwnd.0, ctx);
            }
        }
    }
}

// Installed on one EDIT for its lifetime. The boxed state stays at a stable
// address and is detached before NoteInput drops. Never borrow across SendMessage.
unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    ptr: usize,
) -> LRESULT {
    let state = unsafe { &*(ptr as *const InlineIme) };
    match msg {
        WM_IME_SETCONTEXT => {
            let flags = lp.0 & !(ISC_SHOWUICOMPOSITIONWINDOW as isize);
            return unsafe { DefSubclassProc(hwnd, msg, wp, LPARAM(flags)) };
        }
        WM_IME_STARTCOMPOSITION => {
            state.composing.set(true);
            return LRESULT(0);
        }
        WM_IME_ENDCOMPOSITION => {
            state.clear();
            return LRESULT(0);
        }
        WM_IME_COMPOSITION => unsafe {
            let flags = lp.0 as u32;
            let ctx = ImmGetContext(hwnd.0);
            if !ctx.is_null() {
                let read = |kind| {
                    let bytes = ImmGetCompositionStringW(ctx, kind, std::ptr::null_mut(), 0);
                    if !(0..=65536).contains(&bytes) {
                        return None;
                    }
                    let mut value = vec![0u16; bytes as usize / 2];
                    if bytes > 0
                        && ImmGetCompositionStringW(
                            ctx,
                            kind,
                            value.as_mut_ptr().cast(),
                            (value.len() * 2) as u32,
                        ) != bytes
                    {
                        return None;
                    }
                    Some(value)
                };
                let result = (flags & GCS_RESULTSTR != 0)
                    .then(|| read(GCS_RESULTSTR))
                    .flatten();
                let pending = (flags & (GCS_COMPSTR | GCS_CURSORPOS) != 0)
                    .then(|| read(GCS_COMPSTR))
                    .flatten();
                let offset = ImmGetCompositionStringW(ctx, GCS_CURSORPOS, std::ptr::null_mut(), 0);
                ImmReleaseContext(hwnd.0, ctx);
                if flags & GCS_RESULTSTR != 0 && result.is_none() {
                    state.clear();
                    return DefSubclassProc(hwnd, msg, wp, lp);
                }
                if let Some(text) = result {
                    state.commit(hwnd, &text);
                }
                if let Some(text) = pending {
                    if text.is_empty() {
                        state.clear();
                    } else {
                        state.show(hwnd, &text, offset as usize);
                    }
                }
                if flags == 0 {
                    state.clear();
                }
                return LRESULT(0);
            }
        },
        WM_NCDESTROY => state.uninstall(hwnd),
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[cfg(test)]
#[test]
fn compose_vietnamese_inline_only_commit_final_word() -> windows::core::Result<()> {
    use windows::core::w;
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            w!("Gọi mẹ"),
            WS_POPUP,
            0,
            0,
            200,
            24,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )?
    };
    let ime = InlineIme::install(hwnd)?;
    unsafe {
        SendMessageW(
            hwnd,
            windows::Win32::UI::Controls::EM_SETSEL,
            Some(WPARAM(4)),
            Some(LPARAM(6)),
        );
        SendMessageW(hwnd, WM_IME_STARTCOMPOSITION, None, None);
    }
    assert!(ime.composing.get());
    for word in ["b", "bô", "bố"] {
        let units: Vec<u16> = word.encode_utf16().collect();
        ime.show(hwnd, &units, units.len());
        let (line, _) = ime.preview.take().unwrap();
        assert_eq!(line, format!("Gọi {word}"));
        let mut buf = [0u16; 20];
        let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
        assert_eq!(String::from_utf16_lossy(&buf[..len as usize]), "Gọi mẹ");
    }
    ime.commit(hwnd, &"bố".encode_utf16().collect::<Vec<_>>());
    unsafe {
        SendMessageW(hwnd, WM_IME_ENDCOMPOSITION, None, None);
    }
    assert!(!ime.composing.get());
    let mut buf = [0u16; 20];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    assert_eq!(String::from_utf16_lossy(&buf[..len as usize]), "Gọi bố");
    unsafe {
        DestroyWindow(hwnd)?;
    }
    Ok(())
}
