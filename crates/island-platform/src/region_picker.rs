use crossbeam_channel::Sender;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, FrameRect, GetStockObject,
    HBRUSH, InvalidateRect, PAINTSTRUCT, WHITE_BRUSH,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
    GetSystemMetrics, IDC_CROSS, LWA_ALPHA, LoadCursorW, MSG, PostQuitMessage, RegisterClassW,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOW,
    SetLayeredWindowAttributes, SetWindowLongPtrW, ShowWindow, TranslateMessage, WM_DESTROY,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows_core::w;

struct PickerState {
    v_left: i32,
    v_top: i32,
    dragging: bool,
    start_x: i32,
    start_y: i32,
    cur_x: i32,
    cur_y: i32,
    tx: Sender<(i32, i32, i32, i32)>,
}

pub fn spawn_region_picker(tx: Sender<(i32, i32, i32, i32)>) {
    std::thread::Builder::new()
        .name("pillfer-region-picker".into())
        .spawn(move || run_picker(tx))
        .ok();
}

fn run_picker(tx: Sender<(i32, i32, i32, i32)>) {
    let Ok(hinst) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let hinst: HINSTANCE = hinst.into();
    let cls = w!("PillferRegionPickerClass");
    let bg = unsafe { CreateSolidBrush(COLORREF(0x0010_0C0A)) };
    let cursor = unsafe { LoadCursorW(None, IDC_CROSS) }.unwrap_or_default();

    let wc = WNDCLASSW {
        lpfnWndProc: Some(picker_proc),
        hInstance: hinst,
        hCursor: cursor,
        hbrBackground: bg,
        lpszClassName: cls,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(800);
    let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }.max(600);

    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            cls,
            w!("Pillfer OCR Picker"),
            WS_POPUP,
            vx,
            vy,
            vw,
            vh,
            None,
            None,
            Some(hinst),
            None,
        )
    }) else {
        let _ = unsafe { DeleteObject(bg.into()) };
        return;
    };

    let mut state = Box::new(PickerState {
        v_left: vx,
        v_top: vy,
        dragging: false,
        start_x: 0,
        start_y: 0,
        cur_x: 0,
        cur_y: 0,
        tx,
    });

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *state as *mut PickerState) as isize);
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 105, LWA_ALPHA);
        let _ = ShowWindow(hwnd, SW_SHOW);
    }

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DeleteObject(bg.into());
    }
}

unsafe extern "system" fn picker_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA) }
        as *mut PickerState;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *ptr };

    match msg {
        WM_LBUTTONDOWN => {
            st.dragging = true;
            st.start_x = (lparam.0 as i32 & 0xFFFF) as i16 as i32;
            st.start_y = ((lparam.0 as i32 >> 16) & 0xFFFF) as i16 as i32;
            st.cur_x = st.start_x;
            st.cur_y = st.start_y;
            unsafe {
                SetCapture(hwnd);
                let _ = InvalidateRect(Some(hwnd), None, true);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if st.dragging {
                st.cur_x = (lparam.0 as i32 & 0xFFFF) as i16 as i32;
                st.cur_y = ((lparam.0 as i32 >> 16) & 0xFFFF) as i16 as i32;
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, true);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if st.dragging {
                st.dragging = false;
                st.cur_x = (lparam.0 as i32 & 0xFFFF) as i16 as i32;
                st.cur_y = ((lparam.0 as i32 >> 16) & 0xFFFF) as i16 as i32;
                let x = st.v_left + st.start_x.min(st.cur_x);
                let y = st.v_top + st.start_y.min(st.cur_y);
                let w = (st.cur_x - st.start_x).abs();
                let h = (st.cur_y - st.start_y).abs();
                let _ = unsafe { ReleaseCapture() };
                let _ = unsafe { DestroyWindow(hwnd) };
                if w >= 8 && h >= 8 {
                    let _ = st.tx.send((x, y, w, h));
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                let _ = unsafe { DestroyWindow(hwnd) };
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let bg = unsafe { CreateSolidBrush(COLORREF(0x0010_0C0A)) };
            unsafe {
                FillRect(hdc, &ps.rcPaint, bg);
                let _ = DeleteObject(bg.into());
            }
            if st.dragging {
                let r = RECT {
                    left: st.start_x.min(st.cur_x),
                    top: st.start_y.min(st.cur_y),
                    right: st.start_x.max(st.cur_x),
                    bottom: st.start_y.max(st.cur_y),
                };
                let fill = unsafe { CreateSolidBrush(COLORREF(0x0050_3A24)) };
                let white = HBRUSH(unsafe { GetStockObject(WHITE_BRUSH) }.0);
                unsafe {
                    FillRect(hdc, &r, fill);
                    FrameRect(hdc, &r, white);
                    let _ = DeleteObject(fill.into());
                }
            }
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
