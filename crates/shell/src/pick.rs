//! Picking a file, and picking a colour from the screen.
use crate::jobs::{Link, Msg};
use smooth_core::color::Color;
use smooth_core::i18n::tr;
use std::sync::atomic::{AtomicI64, AtomicU8, Ordering::SeqCst};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn in_apartment<T>(pick: impl FnOnce() -> Option<T>) -> Option<T> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()? };
    let _apartment = Apartment;
    pick()
}

/// Blocks, so call it on its own STA thread.
fn ask(kind: &GUID, name: &str, pattern: PCWSTR, suggest: PCWSTR) -> Option<String> {
    unsafe {
        let d: IFileDialog = CoCreateInstance(kind, None, CLSCTX_ALL).ok()?;
        let name = HSTRING::from(name);
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: pattern }]).ok()?;
        if !suggest.is_null() {
            d.SetFileName(suggest).ok()?;
            d.SetDefaultExtension(w!("toml")).ok()?;
        }
        d.Show(None).ok()?;
        d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok().map(smooth_platform::util::take)
    }
}
pub fn picture() -> Option<String> {
    ask(&FileOpenDialog, tr("Picture"), w!("*.png;*.ico;*.jpg;*.jpeg;*.webp;*.bmp"), PCWSTR::null())
}
pub fn wallpaper() -> Option<String> {
    ask(&FileOpenDialog, tr("Import wallpaper"), w!("*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.gif;*.tif;*.tiff;*.jxl"), PCWSTR::null())
}
pub fn wallpaper_folder(folder: &str) -> Option<String> {
    unsafe {
        let d: IFileDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        d.SetTitle(&HSTRING::from(tr("Wallpaper folder"))).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR).ok()?;
        if !folder.is_empty() {
            let item: Result<IShellItem> = SHCreateItemFromParsingName(&HSTRING::from(folder), None);
            if let Ok(item) = item {
                let _ = d.SetFolder(&item);
            }
        }
        d.Show(None).ok()?;
        d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok().map(smooth_platform::util::take)
    }
}
pub fn timer_sound() -> Option<String> {
    ask(&FileOpenDialog, tr("Timer sound"), w!("*.wav"), PCWSTR::null())
}
pub fn program() -> Option<String> {
    ask(&FileOpenDialog, tr("Programs"), w!("*.exe"), PCWSTR::null())
}
/// A file with settings, to write into or to read from.
pub fn settings(save: bool) -> Option<String> {
    let (kind, suggest) = if save { (&FileSaveDialog, w!("Smooth.toml")) } else { (&FileOpenDialog, PCWSTR::null()) };
    ask(kind, tr("Settings"), w!("*.toml"), suggest)
}

/// Where the pointer is while a colour is being picked: x above, y below.
static AT: AtomicI64 = AtomicI64::new(0);
static STATE: AtomicU8 = AtomicU8::new(IDLE);
const IDLE: u8 = 0;
const LOOKING: u8 = 1;
const TAKEN: u8 = 2;
const DROPPED: u8 = 3;

fn sample(c: u32) -> Option<Color> {
    // CLR_INVALID has all 32 bits set; white has just the low 24.
    (c != u32::MAX).then(|| smooth_core::color::rgb((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff)))
}
fn under(x: i32, y: i32) -> Option<Color> {
    unsafe {
        let dc = GetDC(None);
        if dc.is_invalid() {
            return None;
        }
        let c = GetPixel(dc, x, y).0;
        ReleaseDC(None, dc);
        sample(c)
    }
}
fn finish(state: u8) -> LRESULT {
    STATE.store(state, SeqCst);
    unsafe { PostQuitMessage(0) };
    LRESULT(1)
}
// Reading a pixel can take a whole frame, and every movement of the mouse waits for this
// function. So it only writes down where the pointer is.
unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && STATE.load(SeqCst) == LOOKING {
            let p = (*(l.0 as *const MSLLHOOKSTRUCT)).pt;
            AT.store((p.x as i64) << 32 | p.y as u32 as i64, SeqCst);
            match w.0 as u32 {
                // Both the press and the release are ours, so nothing under the pointer is clicked.
                WM_LBUTTONDOWN | WM_RBUTTONDOWN => return LRESULT(1),
                WM_LBUTTONUP => return finish(TAKEN),
                WM_RBUTTONUP => return finish(DROPPED),
                _ => {}
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}
unsafe extern "system" fn keys(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && (*(l.0 as *const KBDLLHOOKSTRUCT)).vkCode == VK_ESCAPE.0 as u32 {
            return finish(DROPPED);
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// Follow the pointer until a click, Esc or the right button.
pub fn colour(link: &Link) {
    if STATE.compare_exchange(IDLE, LOOKING, SeqCst, SeqCst).is_err() {
        return;
    }
    let (x, y) = smooth_platform::util::cursor();
    AT.store((x as i64) << 32 | y as u32 as i64, SeqCst);
    smooth_platform::util::thread("colour hook", || unsafe {
        let hooks = [SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0), SetWindowsHookExW(WH_KEYBOARD_LL, Some(keys), None, 0)];
        if hooks.iter().all(|h| h.is_ok()) {
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {}
        } else {
            STATE.store(DROPPED, SeqCst);
        }
        for h in hooks.into_iter().flatten() {
            let _ = UnhookWindowsHookEx(h);
        }
    });
    let link = link.clone();
    smooth_platform::util::thread("colour", move || {
        let mut last = None;
        loop {
            let state = STATE.load(SeqCst);
            let at = AT.load(SeqCst);
            let (x, y) = ((at >> 32) as i32, at as i32);
            if state == DROPPED {
                link.send(Msg::Picked(None));
                break;
            }
            // What is under a resting pointer may change as well.
            let now = under(x, y).map(|c| (c, x, y, state == TAKEN));
            if last != now || state == TAKEN {
                last = now;
                link.send(Msg::Picked(last));
            }
            if state == TAKEN {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        STATE.store(IDLE, SeqCst);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_samples_are_not_white() {
        assert_eq!(sample(u32::MAX), None);
        assert_eq!(sample(0xffffff), Some(smooth_core::color::rgb(0xffffff)));
        assert_eq!(sample(0x332211), Some(smooth_core::color::rgb(0x112233)));
    }

    #[test]
    fn cancellation_releases_the_apartment_on_the_dialog_thread() {
        std::thread::spawn(|| {
            assert_eq!(in_apartment(|| in_apartment(|| None::<()>)), None);
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
                assert_eq!(in_apartment(|| Some(1)), None);
                CoUninitialize();
            }
        })
        .join()
        .unwrap();
    }
}
