use crossbeam_channel::{Receiver, Sender};
use std::cell::Cell;
use std::rc::Rc;
use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, POINTL, S_OK,
};
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, DoDragDrop, IDropSource,
    IDropSource_Impl, IDropTarget, IDropTarget_Impl, OleInitialize, OleUninitialize,
    RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP, SHCreateDataObject};
use windows_core::{BOOL, HRESULT, Ref, Result, implement};

pub struct Apartment;
impl Apartment {
    pub fn init() -> Result<Self> {
        unsafe { OleInitialize(None)? };
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { OleUninitialize() };
    }
}

#[derive(Default, Copy, Clone)]
pub struct Preview {
    pub count: u32,
    pub screen: [i32; 2],
}

pub struct Batch {
    pub paths: Vec<String>,
    pub screen: [i32; 2],
}

#[derive(Default)]
struct State {
    preview: Cell<Preview>,
    incoming_count: Cell<u32>,
    rejected: Cell<bool>,
    exporting: Cell<bool>,
}

pub struct Registration {
    hwnd: HWND,
    state: Rc<State>,
    pub drops: Receiver<Batch>,
}

impl Registration {
    pub fn new(hwnd: HWND) -> Result<Self> {
        let (tx, drops) = crossbeam_channel::unbounded();
        let state = Rc::new(State::default());
        let target: IDropTarget = FileTarget {
            tx,
            state: state.clone(),
        }
        .into();
        unsafe { RegisterDragDrop(hwnd, &target)? };
        Ok(Self { hwnd, state, drops })
    }

    pub fn preview(&self) -> Preview {
        self.state.preview.get()
    }

    pub fn can_probe(&self, pressed: bool) -> bool {
        if !pressed {
            self.state.rejected.set(false);
        }
        pressed && !self.state.rejected.get()
    }

    pub fn export(&self, paths: &[String]) -> Result<()> {
        let data = shell_data(paths)?;
        let source: IDropSource = CopySource.into();
        self.state.exporting.set(true);
        let mut effect = DROPEFFECT_NONE;
        let result = unsafe { DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect) };
        self.state.exporting.set(false);
        result.ok()
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        unsafe {
            let _ = RevokeDragDrop(self.hwnd);
        }
    }
}

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

fn with_files<T>(data: &IDataObject, f: impl FnOnce(HDROP) -> T) -> Option<T> {
    unsafe {
        let mut medium = data.GetData(&hdrop_format()).ok()?;
        let value = if medium.tymed == TYMED_HGLOBAL.0 as u32 && !medium.u.hGlobal.0.is_null() {
            Some(f(HDROP(medium.u.hGlobal.0)))
        } else {
            None
        };
        ReleaseStgMedium(&mut medium);
        value
    }
}

pub fn read_paths(drop: HDROP) -> Vec<String> {
    let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
    (0..count.min(island_core::shelf::CAPACITY as u32))
        .filter_map(|i| unsafe {
            let len = DragQueryFileW(drop, i, None);
            if !(1..=32767).contains(&len) {
                return None;
            }
            let mut buf = vec![0; len as usize + 1];
            let got = DragQueryFileW(drop, i, Some(&mut buf));
            if got != len {
                return None;
            }
            String::from_utf16(&buf[..got as usize]).ok()
        })
        .collect()
}

#[implement(IDropTarget)]
struct FileTarget {
    tx: Sender<Batch>,
    state: Rc<State>,
}

fn respond(effect: *mut DROPEFFECT, accepted: bool) -> bool {
    let Some(effect) = (unsafe { effect.as_mut() }) else {
        return false;
    };
    let copy = accepted && effect.0 & DROPEFFECT_COPY.0 != 0;
    *effect = if copy {
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_NONE
    };
    copy
}

impl IDropTarget_Impl for FileTarget_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let count = data
            .as_ref()
            .filter(|obj| {
                !self.state.exporting.get() && unsafe { obj.QueryGetData(&hdrop_format()) == S_OK }
            })
            .and_then(|obj| with_files(obj, |h| unsafe { DragQueryFileW(h, u32::MAX, None) }))
            .unwrap_or(0)
            .min(island_core::shelf::CAPACITY as u32);
        self.state.incoming_count.set(count);
        self.state.rejected.set(count == 0);
        self.DragOver(keys, pt, effect)
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let count = self.state.incoming_count.get();
        let accept = respond(effect, count > 0);
        self.state.preview.set(Preview {
            count: if accept { count } else { 0 },
            screen: [pt.x, pt.y],
        });
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.state.preview.set(Preview::default());
        self.state.incoming_count.set(0);
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.state.preview.set(Preview::default());
        let count = self.state.incoming_count.take();
        if respond(effect, count > 0) {
            let paths = data
                .as_ref()
                .and_then(|obj| with_files(obj, read_paths))
                .unwrap_or_default();
            if paths.is_empty()
                || self
                    .tx
                    .send(Batch {
                        paths,
                        screen: [pt.x, pt.y],
                    })
                    .is_err()
            {
                respond(effect, false);
            }
        }
        Ok(())
    }
}

// Use a Shell data object with an explicit Unicode file list. A single
// parent-relative PIDL array cannot represent all multi-directory selections.
fn shell_data(paths: &[String]) -> Result<IDataObject> {
    use windows::Win32::Foundation::{E_INVALIDARG, GlobalFree};
    use windows::Win32::System::Memory::{
        GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
    };

    if paths.is_empty() || paths.iter().any(|s| s.is_empty() || s.contains('\0')) {
        return Err(E_INVALIDARG.into());
    }
    let mut names: Vec<u16> = Vec::new();
    for path in paths {
        names.extend(path.encode_utf16());
        names.push(0);
    }
    names.push(0);
    let header = DROPFILES {
        pFiles: size_of::<DROPFILES>() as u32,
        fWide: true.into(),
        ..Default::default()
    };
    unsafe {
        let data: IDataObject = SHCreateDataObject(None, None, None)?;
        let mem = GlobalAlloc(
            GMEM_MOVEABLE | GMEM_ZEROINIT,
            size_of::<DROPFILES>() + names.len() * 2,
        )?;
        let ptr = GlobalLock(mem).cast::<u8>();
        if ptr.is_null() {
            let error = windows_core::Error::from_thread();
            let _ = GlobalFree(Some(mem));
            return Err(error);
        }
        ptr.cast::<DROPFILES>().write_unaligned(header);
        std::ptr::copy_nonoverlapping(
            names.as_ptr(),
            ptr.add(size_of::<DROPFILES>()).cast(),
            names.len(),
        );
        let _ = GlobalUnlock(mem);
        let mut medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: mem },
            ..Default::default()
        };
        if let Err(error) = data.SetData(&hdrop_format(), &medium, true) {
            ReleaseStgMedium(&mut medium);
            return Err(error);
        }
        Ok(data)
    }
}

#[implement(IDropSource)]
struct CopySource;

impl IDropSource_Impl for CopySource_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if keys.0 & MK_LBUTTON.0 == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Ole::DROPEFFECT_MOVE;

    #[test]
    fn registered_window_can_revoke_and_register_again() -> Result<()> {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};
        let _ole = Apartment::init()?;
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                windows_core::w!("STATIC"),
                None,
                WS_POPUP,
                0,
                0,
                40,
                40,
                None,
                None,
                None,
                None,
            )?
        };
        for _ in 0..2 {
            let registration = Registration::new(hwnd)?;
            assert!(registration.can_probe(true));
            assert!(!registration.can_probe(false));
        }
        unsafe {
            DestroyWindow(hwnd)?;
        }
        Ok(())
    }

    #[test]
    fn shell_export_keeps_both_paths_when_file_names_match() -> Result<()> {
        let _ole = Apartment::init()?;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let paths = ["island-core", "island-platform"]
            .map(|dir| root.join(dir).join("Cargo.toml").display().to_string());
        let mut shelf = island_core::shelf::Shelf::default();
        assert_eq!(shelf.add(paths.to_vec()), 2);
        shelf.toggle(shelf.items[0].id);
        shelf.toggle(shelf.items[1].id);
        let data = shell_data(&shelf.paths_for(shelf.items[1].id))?;
        assert_eq!(with_files(&data, read_paths).unwrap(), paths);
        Ok(())
    }

    #[test]
    fn shell_multi_file_drop_is_copy_only_and_cancellable() -> Result<()> {
        let _ole = Apartment::init()?;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let paths = ["Cargo.toml", "src/lib.rs"].map(|p| root.join(p).display().to_string());
        let data = shell_data(&paths)?;
        let (tx, rx) = crossbeam_channel::unbounded();
        let state = Rc::new(State::default());
        let target: IDropTarget = FileTarget {
            tx,
            state: state.clone(),
        }
        .into();
        let pt = POINTL { x: -103, y: 21 };
        unsafe {
            let mut effect = DROPEFFECT_MOVE;
            target.DragEnter(&data, MK_LBUTTON, pt, &mut effect)?;
            assert_eq!(effect, DROPEFFECT_NONE);
            assert_eq!(state.preview.get().count, 0);
            target.DragLeave()?;

            effect = DROPEFFECT_COPY;
            target.DragEnter(&data, MK_LBUTTON, pt, &mut effect)?;
            assert_eq!(state.preview.get().count, 2);
            effect = DROPEFFECT_MOVE;
            target.DragOver(MK_LBUTTON, pt, &mut effect)?;
            assert_eq!(effect, DROPEFFECT_NONE);
            assert_eq!(state.preview.get().count, 0);
            effect = DROPEFFECT_COPY;
            target.DragOver(MK_LBUTTON, pt, &mut effect)?;
            assert_eq!(effect, DROPEFFECT_COPY);
            assert_eq!(state.preview.get().count, 2);
            target.DragLeave()?;
            assert_eq!(state.preview.get().count, 0);
            assert!(rx.try_recv().is_err());
            target.Drop(&data, MODIFIERKEYS_FLAGS(0), pt, &mut effect)?;
            assert_eq!(effect, DROPEFFECT_NONE);
            assert!(rx.try_recv().is_err());

            effect = DROPEFFECT_COPY;
            target.DragEnter(&data, MK_LBUTTON, pt, &mut effect)?;
            target.DragOver(MK_LBUTTON, pt, &mut effect)?;
            target.Drop(&data, MODIFIERKEYS_FLAGS(0), pt, &mut effect)?;
            assert_eq!(effect, DROPEFFECT_COPY);
            let batch = rx.try_recv().unwrap();
            assert_eq!(batch.screen, [-103, 21]);
            assert_eq!(batch.paths, paths);
            assert_eq!(state.preview.get().count, 0);

            let source: IDropSource = CopySource.into();
            assert_eq!(
                source.QueryContinueDrag(true, MK_LBUTTON),
                DRAGDROP_S_CANCEL
            );
            assert_eq!(source.QueryContinueDrag(false, MK_LBUTTON), S_OK);
            assert_eq!(
                source.QueryContinueDrag(false, MODIFIERKEYS_FLAGS(0)),
                DRAGDROP_S_DROP
            );
        }
        Ok(())
    }

    #[test]
    fn shell_preview_uses_the_same_file_limit_as_the_drop() -> Result<()> {
        use island_core::shelf::CAPACITY;

        let _ole = Apartment::init()?;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let paths: Vec<_> = (0..CAPACITY + 2)
            .map(|index| root.join(format!("Ảnh thử {index}.png")).display().to_string())
            .collect();
        let data = shell_data(&paths)?;
        let state = Rc::new(State::default());
        let (tx, rx) = crossbeam_channel::unbounded();
        let target: IDropTarget = FileTarget { tx, state: state.clone() }.into();
        let pt = POINTL { x: -150, y: 30 };
        let mut effect = DROPEFFECT_COPY;
        unsafe {
            target.DragEnter(&data, MK_LBUTTON, pt, &mut effect)?;
            assert_eq!(state.preview.get().count as usize, CAPACITY);
            target.Drop(&data, MODIFIERKEYS_FLAGS(0), pt, &mut effect)?;
        }
        assert_eq!(effect, DROPEFFECT_COPY);
        assert_eq!(rx.try_recv().unwrap().paths, paths[..CAPACITY]);
        assert_eq!(state.preview.get().count, 0);
        Ok(())
    }
}
