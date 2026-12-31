//! Dragging something from Start or the stash into another program. Windows runs such a drag in a loop of its
//! own until the button is let go. That happens on another thread, so that ours goes on living and
//! can move the picture: Windows itself draws one only over programs that ask for it.
use crate::jobs::{Link, Msg};
use smooth_platform::util::{cursor, thread};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Com::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MK_LBUTTON, MK_MBUTTON, MK_RBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};

/// What is being dragged.
pub enum Load {
    Files(Vec<String>),
    Text(String),
    Shortcut { id: String, name: String },
}

/// One of ours is under way, so our own windows do not want it.
pub static OURS: AtomicBool = AtomicBool::new(false);

#[implement(IDropSource)]
struct Source;
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, esc: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        // With the buttons swapped, these are swapped too.
        if esc.as_bool() || keys.contains(MK_RBUTTON) || keys.contains(MK_MBUTTON) {
            DRAGDROP_S_CANCEL
        } else if !keys.contains(MK_LBUTTON) {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Begin while the button is down. Only a stash drag needs pointer updates and Msg::Taken.
pub fn start(link: &Link, load: Load) -> bool {
    if OURS.swap(true, Relaxed) {
        return false;
    }
    let stash = !matches!(load, Load::Shortcut { .. });
    let link = link.clone();
    let ui = unsafe { GetCurrentThreadId() };
    let eyes = link.clone();
    let run = move || unsafe {
        let ole = OleInitialize(None);
        let initialized = ole.is_ok();
        let me = GetCurrentThreadId();
        // The button went down in one of our windows. Sharing the state of the input with that
        // thread lets this one take over the pointer.
        let shared = AttachThreadInput(me, ui, true).as_bool();
        let done = ole.and_then(|_| drag(&load));
        if shared {
            let _ = AttachThreadInput(me, ui, false);
        }
        OURS.store(false, Relaxed);
        if let Load::Shortcut { name, .. } = load {
            if done.is_err() {
                link.send(Msg::NotOpened(name));
            }
        } else {
            link.send(Msg::Taken(done.unwrap_or(false)));
        }
        if initialized {
            OleUninitialize();
        }
    };
    let ok = std::thread::Builder::new().name("drag".into()).spawn(run).is_ok();
    if !ok {
        OURS.store(false, Relaxed);
    } else if stash {
        thread("pointer", move || watch(&eyes));
    }
    ok
}

/// Tell about the pointer once in every picture on the screen, for as long as something is dragged.
/// The loop of Windows speaks up only over programs that take such things.
fn watch(link: &Link) {
    let mut was = None;
    while OURS.load(Relaxed) {
        if unsafe { DwmFlush() }.is_err() {
            std::thread::sleep(Duration::from_millis(8));
        }
        let at = Some(cursor());
        if at != was {
            was = at;
            link.send(Msg::Dragged);
        }
    }
}

unsafe fn payload(load: &Load) -> Result<(IDataObject, DROPEFFECT)> {
    unsafe {
        // Only Explorer decides the destination, position and collision policy.
        // Start never offers MOVE or COPY, even when modifier keys are held.
        Ok(match load {
            Load::Shortcut { id, .. } => (smooth_platform::apps::shortcut_drag(id)?, DROPEFFECT_LINK),
            Load::Files(f) => (files(f)?, DROPEFFECT_COPY),
            Load::Text(t) => (text(t)?, DROPEFFECT_COPY),
        })
    }
}

unsafe fn drag(load: &Load) -> Result<bool> {
    unsafe {
        let (data, allowed) = payload(load)?;
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        if GetAsyncKeyState(button.0 as i32) >= 0 {
            return Ok(false);
        }
        let source: IDropSource = Source.into();
        let mut effect = DROPEFFECT_NONE;
        let r = DoDragDrop(&data, &source, allowed, &mut effect);
        r.ok()?;
        Ok(r == DRAGDROP_S_DROP && effect != DROPEFFECT_NONE)
    }
}

#[test]
#[ignore = "Requires the interactive Windows shell"]
fn desktop_accepts_a_start_app_as_a_link_without_dropping_it() {
    unsafe {
        OleInitialize(None).unwrap();
        {
            let desktop: IShellItem = SHGetKnownFolderItem(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).unwrap();
            let target: IDropTarget = desktop.BindToHandler(None, &BHID_SFUIObject).unwrap();
            let app = Load::Shortcut { id: smooth_core::tasks::EXPLORER.into(), name: "Explorer".into() };
            let (data, mut effect) = payload(&app).unwrap();
            assert_eq!(effect, DROPEFFECT_LINK);
            target.DragEnter(&data, MK_LBUTTON, POINTL::default(), &mut effect).unwrap();
            target.DragLeave().unwrap();
            assert_eq!(effect, DROPEFFECT_LINK);
            assert_eq!(payload(&Load::Text("example".into())).unwrap().1, DROPEFFECT_COPY);
        }
        OleUninitialize();
    }
}

/// The same object Explorer would drag, so that every program knows what to do with it.
pub(crate) unsafe fn files(f: &[String]) -> Result<IDataObject> {
    unsafe {
        // The shell takes no path with slashes the other way round.
        let id = |p: &String| ILCreateFromPathW(&HSTRING::from(p.replace('/', "\\"))) as *const Common::ITEMIDLIST;
        let ids: Vec<_> = f.iter().map(id).filter(|p| !p.is_null()).collect();
        if ids.is_empty() {
            return Err(E_FAIL.into());
        }
        let all = SHCreateShellItemArrayFromIDLists(&ids);
        ids.iter().for_each(|p| ILFree(Some(*p)));
        all?.BindToHandler(None, &BHID_DataObject)
    }
}
unsafe fn text(t: &str) -> Result<IDataObject> {
    unsafe {
        let data: IDataObject = SHCreateDataObject(None, None, None)?;
        let b: Vec<u16> = t.encode_utf16().chain([0]).collect();
        let g = GlobalAlloc(GMEM_MOVEABLE, b.len() * 2)?;
        let p = GlobalLock(g) as *mut u16;
        if p.is_null() {
            let _ = GlobalFree(Some(g));
            return Err(E_OUTOFMEMORY.into());
        }
        std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
        let _ = GlobalUnlock(g);
        let format = FORMATETC { cfFormat: CF_UNICODETEXT.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let medium = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: g }, ..Default::default() };
        // The object owns the memory from here on, unless it refuses.
        data.SetData(&format, &medium, true).inspect_err(|_| {
            let _ = GlobalFree(Some(g));
        })?;
        Ok(data)
    }
}
