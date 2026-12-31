//! The little window in which Windows shows brightness or volume. Some keys never reach a program, so it
//! cannot be kept from opening, and once it is open it has been seen. So it is kept transparent, and only
//! becomes visible when it turns out to show something else, such as flight mode.
use crate::wins::{class, ISLAND};
use crate::Post;
use smooth_core::bubble::brightness;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The layer above everything, even the lock screen. Of the windows of this class only these indicators are there.
const LAYER: u32 = 18;
/// Windows may tell of the change a little after it opened the window.
const DOUBT: u32 = 150;
/// Something is different: the brightness, the setting, or Explorer.
const LOOK: u32 = WM_APP + 1;

static THREAD: AtomicU32 = AtomicU32::new(0);
static VEIL: AtomicBool = AtomicBool::new(false);
static BRIGHT: AtomicBool = AtomicBool::new(false);
static LEVEL: AtomicU8 = AtomicU8::new(50);
static VOLUME_ENDS: AtomicBool = AtomicBool::new(false);
static TOLD: Mutex<Option<Instant>> = Mutex::new(None);
static KEY: Mutex<Option<Instant>> = Mutex::new(None);
thread_local! {
    static POST: RefCell<Option<Post<u8>>> = const { RefCell::new(None) };
    static TIMER: Cell<usize> = const { Cell::new(0) };
    /// When the pill last said it.
    static TAKEN: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The hook, and the Explorer it listens to.
    static HOOK: Cell<Option<(HWINEVENTHOOK, u32)>> = const { Cell::new(None) };
}

/// Not documented. Without it these windows cannot be told from others, and stay as they are.
fn layer(h: HWND) -> Option<u32> {
    type Band = unsafe extern "system" fn(HWND, *mut u32) -> BOOL;
    static GET: OnceLock<Option<Band>> = OnceLock::new();
    let get = GET.get_or_init(|| unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("user32.dll")).ok()?, s!("GetWindowBand"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Band>(f))
    });
    let mut band = 0;
    unsafe { get.as_ref()?(h, &mut band).as_bool().then_some(band) }
}
fn ours(h: HWND) -> bool {
    class(h) == ISLAND && layer(h) == Some(LAYER)
}

// The older flyout also hosts volume and media controls. Never leave a
// transparent window here. Identify the visible Explorer host before hiding it.
fn legacy(h: HWND) -> bool {
    crate::util::build() < 22621
        && class(h) == "NativeHWNDHost"
        && layer(h) == Some(LAYER)
        && unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && FindWindowExW(Some(h), None, w!("DirectUIHWND"), None).is_ok() }
}

fn recent(t: Option<Instant>, now: Instant) -> bool {
    t.is_some_and(|t| now.saturating_duration_since(t) <= Duration::from_millis(400))
}

fn last_change_or_key() -> Option<Instant> {
    let changed = *TOLD.lock().unwrap();
    changed.max(*KEY.lock().unwrap())
}

fn take_legacy(h: HWND, now: Instant) -> bool {
    if !legacy(h) || !recent(last_change_or_key(), now) {
        return false;
    }
    let _ = unsafe { ShowWindowAsync(h, SW_HIDE) };
    take(None);
    true
}

fn all() -> Vec<HWND> {
    let (name, mut v, mut last) = (HSTRING::from(ISLAND), vec![], None);
    while let Ok(h) = unsafe { FindWindowExW(None, last, &name, None) } {
        if ours(h) {
            v.push(h);
        }
        last = Some(h);
    }
    v
}
fn open() -> Vec<HWND> {
    all().into_iter().filter(|h| unsafe { IsWindowVisible(*h).as_bool() }).collect()
}
/// How much of a window of Explorer can be seen. Waits for Explorer.
fn alpha(h: HWND, a: u8) {
    unsafe {
        let ex = GetWindowLongW(h, GWL_EXSTYLE);
        if ex & WS_EX_LAYERED.0 as i32 == 0 {
            if a == 255 {
                return;
            }
            SetWindowLongW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as i32);
        }
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), a, LWA_ALPHA);
    }
}
/// As Windows made it. Safe to call at any time, from any process.
pub fn restore() {
    for h in all() {
        unsafe {
            let ex = GetWindowLongW(h, GWL_EXSTYLE);
            if ex & WS_EX_LAYERED.0 as i32 != 0 {
                alpha(h, 255);
                SetWindowLongW(h, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as i32));
            }
        }
    }
}

/// Look again: Explorer may be another one.
pub fn wake() {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        let _ = unsafe { PostThreadMessageW(t, LOOK, WPARAM(0), LPARAM(0)) };
    }
}
/// Volume changes arrive separately via wins::watch. Only brightness uses `post`.
/// The first time it starts a thread, which costs nothing while nothing happens.
pub fn replace(light: bool, volume: bool, post: impl FnOnce() -> Post<u8>) {
    let on = light || volume;
    let same_light = BRIGHT.swap(light, Relaxed) == light;
    if VEIL.swap(on, Relaxed) == on && same_light {
        return;
    }
    if on && THREAD.load(Relaxed) == 0 {
        let post = post();
        let (tx, rx) = std::sync::mpsc::channel();
        crate::util::thread("indicator", move || {
            POST.set(Some(post));
            // PostThreadMessage can otherwise lose the very first LOOK.
            let _ = unsafe { PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE) };
            THREAD.store(unsafe { GetCurrentThreadId() }, Relaxed);
            let _ = tx.send(());
            run();
        });
        let _ = rx.recv();
    }
    wake();
}
/// Windows shows it itself again.
pub fn stop() {
    BRIGHT.store(false, Relaxed);
    VEIL.store(false, Relaxed);
    wake();
}
/// The shell reports a key even at 0% or 100%, when no new level arrives.
pub fn pressed() {
    if BRIGHT.load(Relaxed) {
        *KEY.lock().unwrap() = Some(Instant::now());
        wake();
    }
}
/// The brightness is now `level` percent; `changed` unless this is just how it was at the start.
pub fn told(level: u8, changed: bool) {
    LEVEL.store(level.min(100), Relaxed);
    if changed && BRIGHT.load(Relaxed) {
        *TOLD.lock().unwrap() = Some(Instant::now());
        wake();
    }
}
/// The volume can go no further. Then a window with a slider and no change may as well be about that.
pub fn volume_ends(yes: bool) {
    VOLUME_ENDS.store(yes, Relaxed);
}

fn size(h: HWND) -> (f32, f32) {
    let mut r = RECT::default();
    let k = unsafe {
        let _ = GetWindowRect(h, &mut r);
        GetDpiForWindow(h).max(96) as f32 / 96.0
    };
    ((r.right - r.left) as f32 / k, (r.bottom - r.top) as f32 / k)
}

fn endpoint(external_only: bool, at_limit: bool, (w, h): (f32, f32)) -> bool {
    external_only && at_limit && (160.0..=245.0).contains(&w) && (55.0..=67.0).contains(&h)
}

/// No new audio event at a limit. On a laptop the same slider could
/// still be brightness, even when Windows handles brightness itself.
pub fn volume_end(window: isize) -> bool {
    let h = crate::util::hwnd(window);
    ours(h) && endpoint(crate::power::external_only(), VOLUME_ENDS.load(Relaxed), size(h))
}

fn about(h: HWND) -> bool {
    if !BRIGHT.load(Relaxed) {
        return false;
    }
    let ago = |t: Option<Instant>| t.map(|t| t.elapsed());
    let ends = !crate::power::external_only() && matches!(LEVEL.load(Relaxed), 0 | 100) && !VOLUME_ENDS.load(Relaxed);
    brightness(ago(last_change_or_key()), ago(TAKEN.get()), ends, size(h))
}
/// The pill says it. Closed, the window opens anew with the next key, and that can be heard.
fn take(h: Option<HWND>) {
    if let Some(h) = h {
        alpha(h, 0);
        let _ = unsafe { ShowWindowAsync(h, SW_HIDE) };
    }
    TAKEN.set(Some(Instant::now()));
    POST.with_borrow(|p| {
        if let Some(p) = p {
            p(LEVEL.load(Relaxed));
        }
    });
}

unsafe extern "system" fn hook(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if obj != OBJID_WINDOW.0 || child != 0 || !VEIL.load(Relaxed) {
        return;
    }
    if !ours(h) {
        if ev == EVENT_OBJECT_SHOW && BRIGHT.load(Relaxed) {
            take_legacy(h, Instant::now());
        }
        return;
    }
    // Also when it closes, for the next time.
    alpha(h, 0);
    if ev == EVENT_OBJECT_SHOW {
        if about(h) {
            take(Some(h));
        } else {
            TIMER.set(unsafe { SetTimer(None, TIMER.get(), DOUBT, None) });
            if TIMER.get() == 0 {
                alpha(h, 255);
            }
        }
    }
}
/// Listen to the Explorer that is there now, and to nobody else.
fn listen(on: bool) {
    unsafe {
        // The first Shell_TrayWnd is usually Smooth itself while replacing the bar.
        let pid = if on { crate::wins::pid(GetShellWindow()) } else { 0 };
        if HOOK.get().map_or(0, |h| h.1) == pid {
            return;
        }
        if let Some((h, _)) = HOOK.take() {
            let _ = UnhookWinEvent(h);
        }
        if pid != 0 {
            let handle = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE, None, Some(hook), pid, 0, WINEVENT_OUTOFCONTEXT);
            if !handle.is_invalid() {
                HOOK.set(Some((handle, pid)));
            }
        }
    }
}
fn key_pending(key: Option<Instant>, taken: Option<Instant>, now: Instant) -> bool {
    key > taken && recent(key, now)
}

#[test]
#[ignore = "needs a running Explorer desktop"]
fn brightness_hook_tracks_the_desktop_not_the_tray_replacement() {
    listen(true);
    let owner = HOOK.get().map(|(_, pid)| pid);
    listen(false);
    assert!(HOOK.get().is_none());
    let owner = owner.unwrap();
    assert_ne!(owner, 0);
    assert_ne!(owner, std::process::id());
    assert!(crate::wins::is_shell(owner));
}

fn look() {
    let on = VEIL.load(Relaxed);
    listen(on);
    let light = BRIGHT.load(Relaxed);
    if !light {
        *KEY.lock().unwrap() = None;
        *TOLD.lock().unwrap() = None;
        TAKEN.set(None);
    }
    if !on || HOOK.get().is_none() {
        if light && key_pending(*KEY.lock().unwrap(), TAKEN.get(), Instant::now()) {
            take(None);
        }
        return restore();
    }
    let now = Instant::now();
    // The old window may already have opened before the change arrived.
    if light && crate::util::build() < 22621 {
        if let Ok(h) = unsafe { FindWindowW(w!("NativeHWNDHost"), None) } {
            if HOOK.get().is_some_and(|(_, pid)| pid == crate::wins::pid(h)) && take_legacy(h, now) {
                return;
            }
        }
    }
    let open = open();
    if let Some(h) = open.iter().find(|h| about(**h)) {
        return take(Some(*h));
    }
    all().into_iter().filter(|h| !open.contains(h)).for_each(|h| alpha(h, 0));
    if !light {
        return;
    }
    // While a key is held down it may get brighter and brighter without another window.
    let since = |t: Option<Instant>| t.is_some_and(|t| t.elapsed() < smooth_core::bubble::GOES_ON);
    let key = *KEY.lock().unwrap();
    if key_pending(key, TAKEN.get(), now) || open.is_empty() && *TOLD.lock().unwrap() > TAKEN.get() && since(TAKEN.get()) {
        take(None);
    }
}

#[test]
fn a_silent_endpoint_requires_an_unambiguous_volume_slider() {
    let slider = (292.0 / 1.25, 77.0 / 1.25);
    assert!(endpoint(true, true, slider));
    assert!(endpoint(true, true, (192.0, 61.0)));
    assert!(!endpoint(false, true, slider));
    assert!(!endpoint(true, false, slider));
    assert!(!endpoint(true, true, (260.0, 61.0)));
    assert!(!endpoint(true, true, (192.0, 92.0)));
}

#[test]
fn brightness_keys_can_report_without_a_flyout_but_do_not_replay() {
    let now = Instant::now();
    assert!(!key_pending(None, None, now));
    assert!(key_pending(Some(now), None, now));
    assert!(key_pending(Some(now), None, now + Duration::from_millis(400)));
    assert!(!key_pending(Some(now), None, now + Duration::from_millis(401)));
    assert!(!key_pending(Some(now), Some(now), now));
    assert!(key_pending(Some(now + Duration::from_millis(5)), Some(now), now + Duration::from_millis(10)));
}
fn run() {
    let mut m = MSG::default();
    while unsafe { GetMessageW(&mut m, None, 0, 0) }.as_bool() {
        match m.message {
            LOOK => look(),
            WM_TIMER if m.hwnd.is_invalid() => {
                let _ = unsafe { KillTimer(None, m.wParam.0) };
                TIMER.set(0);
                for h in open() {
                    if VEIL.load(Relaxed) && about(h) {
                        take(Some(h));
                    } else {
                        alpha(h, 255);
                    }
                }
            }
            _ => unsafe {
                DispatchMessageW(&m);
            },
        }
    }
}
