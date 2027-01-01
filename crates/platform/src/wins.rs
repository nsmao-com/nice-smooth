//! Open windows: which there are, whose they are, and what can be done with them.
use crate::image::{self, Pixels};
use crate::util::{file_stem, hwnd, id, process_path, reg_keys, reg_text, reg_u32, text};
use crate::Post;
use smooth_core::config::Profile;
use smooth_core::layout::{half_at, land};
use smooth_core::tasks::Aside;
use smooth_core::{rect, Rect};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    /// The app's own id if it has one.
    pub aumid: String,
    pub exe: String,
    pub pid: u32,
    pub topmost: bool,
    pub minimized: bool,
    pub monitor: isize,
}

struct Owner {
    process_id: String,
    window_id: String,
    exe: String,
    pid: u32,
}

impl Owner {
    fn refresh_id(&mut self, read: Option<String>) -> String {
        // A successful empty property removes the override. A failed read doesn't.
        if let Some(id) = read {
            self.window_id = id;
        }
        if self.window_id.is_empty() {
            self.process_id.clone()
        } else {
            self.window_id.clone()
        }
    }
}

/// Remembers who owns which window, so listing them is cheap.
#[derive(Default)]
pub struct Lister {
    owners: RefCell<HashMap<isize, Owner>>,
    /// Those found on other virtual desktops.
    away: RefCell<HashSet<isize>>,
    desktops: OnceCell<Option<IVirtualDesktopManager>>,
}

pub fn class(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
fn cloaked(h: HWND) -> bool {
    cloak(h) != 0
}
/// Why a window that says it is visible cannot be seen, or 0.
fn cloak(h: HWND) -> u32 {
    let mut v = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut _ as _, 4);
    }
    v
}
/// Is a window of the list on another virtual desktop?
pub fn elsewhere(h: isize) -> bool {
    cloaked(hwnd(h)) && !set_aside(hwnd(h))
}
/// Whether the taskbar and Alt+Tab are to show the windows of all virtual desktops, as set in Windows under Multitasking.
pub fn all_desktops() -> (bool, bool) {
    let all = |name| reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", name) == Some(0);
    (all("VirtualDesktopTaskbarFilter"), all("VirtualDesktopAltTabFilter"))
}
pub fn title(h: isize) -> String {
    let h = hwnd(h);
    let mut b = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut b) }.max(0) as usize;
    // Only pay for a length query when the stack buffer may have filled.
    // Use the actual second read: a tab can be renamed between calls.
    if n + 1 == b.len() {
        let length = unsafe { GetWindowTextLengthW(h) }.clamp(0, 32_767) as usize;
        if length > n {
            let mut full = vec![0u16; length + 1];
            let copied = unsafe { GetWindowTextW(h, &mut full) }.max(0) as usize;
            return String::from_utf16_lossy(&full[..copied]);
        }
    }
    String::from_utf16_lossy(&b[..n])
}

/// A transparent window that lets clicks through.
fn click_through(ex: WINDOW_EX_STYLE) -> bool {
    ex.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED)
}
/// Overlays that never take focus or clicks do not count as full-screen apps, nor do see-through tools that keep off the
/// taskbar. Such a tool may well be in front, when the program before it was minimised.
fn overlay_style(ex: WINDOW_EX_STYLE) -> bool {
    click_through(ex) || ex.contains(WS_EX_NOACTIVATE) || ex.contains(WS_EX_TOOLWINDOW | WS_EX_LAYERED) && !ex.contains(WS_EX_APPWINDOW)
}

/// A Store app in full screen, or a small one that stays on top.
fn store_app_above(h: HWND) -> bool {
    WINDOW_EX_STYLE(unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32).contains(WS_EX_TOPMOST) && class(h) == "ApplicationFrameWindow"
}
/// Windows lets no other program take the place of a Store app in full screen; only its own Alt+Tab can.
pub fn front_is_locked() -> bool {
    let h = foreground();
    switcher_in_front(h) || store_app_above(hwnd(h)) && fullscreen(h).is_some()
}
/// Only Task View / Alt+Tab, not every Explorer flyout hosted in a XAML island.
pub fn switcher_in_front(h: isize) -> bool {
    h != 0 && switcher_class(&class(hwnd(h)), || class(hwnd(root_owner(h))))
}
fn switcher_class(name: &str, root: impl FnOnce() -> String) -> bool {
    let switcher = |c: &str| matches!(c, "MultitaskingViewFrame" | "TaskSwitcherWnd");
    switcher(name) || name == ISLAND && switcher(&root())
}
/// Windows hides a Store app in full screen while another window is in use, just as it hides those of other desktops and what
/// is left of some that were closed. Only the first can be gone back to from here, and it stays above all others.
fn set_aside(h: HWND) -> bool {
    let ask = || unsafe { CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_INPROC_SERVER).and_then(|m| m.IsWindowOnCurrentVirtualDesktop(h)) };
    store_app_above(h) && ask().is_ok_and(|here| here.as_bool())
}

/// A window that is there to stay, and not a menu or the like?
pub fn stays(h: isize) -> bool {
    on_taskbar(hwnd(h), || false) == Some(None)
}
/// Would the taskbar show it? `None` for what is no window of an app at all, otherwise whether something speaks against it.
/// `away`: whether a hidden one counts nevertheless.
fn on_taskbar(h: HWND, away: impl FnOnce() -> bool) -> Option<Option<Aside>> {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return None;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        let forced = ex.contains(WS_EX_APPWINDOW);
        if !forced && (ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid())) {
            return None;
        }
        // The last one is what Windows leaves behind of a file dialog, without any size and with the icon of nothing.
        let theirs = matches!(class(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Shell_SystemDialogProxy");
        if theirs || cloaked(h) && !set_aside(h) && !away() {
            return None;
        }
        // Apps may ask the taskbar to leave a window out (`ITaskbarList::DeleteTab`), and the mark for it may stay behind.
        let asked = !GetPropW(h, w!("ITaskList_Deleted")).is_invalid();
        Some(if asked { Some(Aside::Asked) } else { click_through(ex).then_some(Aside::ClickThrough) })
    }
}

// Some main windows (including Flutter runners) never set a native caption.
// A titleless helper must not acquire a button just because it is visible.
fn untitled_main(style: WINDOW_STYLE, ex: WINDOW_EX_STYLE, minimized: bool, client: impl FnOnce() -> Option<RECT>) -> bool {
    !ex.contains(WS_EX_TOOLWINDOW)
        && !ex.contains(WS_EX_NOACTIVATE)
        && !click_through(ex)
        && (ex.contains(WS_EX_APPWINDOW) || style.contains(WS_CAPTION | WS_SYSMENU))
        && (minimized || client().is_some_and(|r| r.right > r.left && r.bottom > r.top))
}

fn window_aumid(h: HWND) -> Option<String> {
    unsafe {
        let s: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        let v = s.GetValue(&PKEY_AppUserModel_ID).ok()?;
        Some(v.to_string())
    }
}
/// What a window of the browser `app` says about its profile: it tells the taskbar how to start its like again.
pub fn profile(h: isize, app: &str) -> Option<Profile> {
    unsafe {
        let s: IPropertyStore = SHGetPropertyStoreForWindow(hwnd(h)).ok()?;
        let get = |k: &PROPERTYKEY| s.GetValue(k).map(|v| v.to_string()).unwrap_or_default();
        let (name, command) = (get(&PKEY_AppUserModel_RelaunchDisplayNameResource), get(&PKEY_AppUserModel_RelaunchCommand));
        let icon = get(&PKEY_AppUserModel_RelaunchIconResource);
        let icon = Some(smooth_core::tasks::icon_file(&icon)).filter(|f| f.ends_with(".ico") && std::path::Path::new(f).is_file());
        // A name can also be a reference to a text in some file.
        let whole = !command.is_empty() && !name.is_empty() && !name.starts_with('@');
        whole.then(|| Profile { app: app.into(), name, icon: icon.unwrap_or_default().into(), command })
    }
}
fn process_aumid(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 256], 256u32);
        let r = GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr())));
        let _ = CloseHandle(p);
        r.is_ok().then(|| text(&b))
    }
}
// Never take a shared Store app host for the app inside it.
fn window_pid(h: HWND, class: &str) -> u32 {
    if class == "ApplicationFrameWindow" {
        unsafe { FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) }.map_or(0, pid)
    } else {
        pid(h)
    }
}
/// A new dialog may not be listed yet. Desktop focus must not silence File Explorer.
pub fn foreground_app_pid(front: isize) -> u32 {
    let h = hwnd(front);
    let name = class(h);
    match name.as_str() {
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Shell_SystemDialogProxy" => 0,
        _ => window_pid(h, &name),
    }
}

/// Refresh the window property on each listing. It can publish a profile ID after
/// its first appearance, change profiles, or remove its override entirely.
fn owner_of(h: HWND, owners: &mut HashMap<isize, Owner>) -> (&Owner, String) {
    let pid = window_pid(h, &class(h));
    let load = || Owner { process_id: process_aumid(pid).unwrap_or_default(), window_id: String::new(), exe: process_path(pid).unwrap_or_default(), pid };
    let o = owners.entry(id(h)).or_insert_with(load);
    if o.pid != pid {
        *o = load();
    }
    let app = o.refresh_id(window_aumid(h));
    (o, app)
}

impl Lister {
    /// Windows hides the windows of other virtual desktops, but also those of store apps it has put to sleep.
    fn away(&self, h: HWND) -> bool {
        if cloak(h) & DWM_CLOAKED_SHELL == 0 {
            return false;
        }
        if self.away.borrow().contains(&id(h)) {
            return true;
        }
        let ask = || unsafe {
            let d = self.desktops.get_or_init(|| CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_INPROC_SERVER).ok()).as_ref()?;
            let here = d.IsWindowOnCurrentVirtualDesktop(h).ok()?.as_bool();
            Some(!here && d.GetWindowDesktopId(h).ok()? != GUID::zeroed())
        };
        let away = ask().unwrap_or(false);
        if away {
            self.away.borrow_mut().insert(id(h));
        }
        away
    }
    /// Front to back, with those that are to be left out and why. `all_desktops`: also the windows on other virtual desktops.
    pub fn list(&self, all_desktops: bool) -> Vec<(Win, Option<Aside>)> {
        let mut owners = self.owners.borrow_mut();
        self.away.borrow_mut().retain(|h| elsewhere(*h));
        let out: Vec<(Win, Option<Aside>)> = all()
            .into_iter()
            .filter_map(|h| Some((h, on_taskbar(h, || all_desktops && self.away(h))?)))
            .filter_map(|(h, aside)| {
                let t = title(id(h));
                let blank = t.trim().is_empty();
                let minimized = minimized(id(h));
                let ex = WINDOW_EX_STYLE(unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32);
                if blank {
                    let style = WINDOW_STYLE(unsafe { GetWindowLongW(h, GWL_STYLE) } as u32);
                    if !untitled_main(style, ex, minimized, || {
                        let mut r = RECT::default();
                        unsafe { GetClientRect(h, &mut r) }.ok()?;
                        Some(r)
                    }) {
                        return None;
                    }
                }
                let (o, aumid) = owner_of(h, &mut owners);
                if blank && (o.pid == 0 || o.exe.is_empty() && aumid.trim().is_empty()) {
                    return None;
                }
                let monitor = monitor_of(id(h));
                let topmost = ex.contains(WS_EX_TOPMOST);
                Some((Win { hwnd: id(h), title: t, aumid, exe: o.exe.clone(), pid: o.pid, topmost, minimized, monitor }, aside))
            })
            .collect();
        let live: std::collections::HashSet<isize> = out.iter().map(|w| w.0.hwnd).collect();
        // Without a process it was out of sight, so ask again.
        owners.retain(|h, o| live.contains(h) && o.pid != 0);
        out
    }
}

/// The icon a window shows for itself. It may have to answer first, so not for the thread of the interface.
pub fn icon(h: isize) -> Option<Pixels> {
    let w = hwnd(h);
    let asked = |kind: u32| unsafe {
        let mut out = 0usize;
        SendMessageTimeoutW(w, WM_GETICON, WPARAM(kind as usize), LPARAM(0), SMTO_ABORTIFHUNG, 300, Some(&mut out));
        out
    };
    let of_class = |i| unsafe { GetClassLongPtrW(w, i) };
    // These belong to the window and are not ours to destroy.
    let read = |i: usize| (i != 0).then(|| image::from_hicon(HICON(i as _))).flatten();
    let own = [ICON_BIG, ICON_SMALL2, ICON_SMALL].into_iter().find_map(|k| read(asked(k)));
    own.or_else(|| [GCLP_HICON, GCLP_HICONSM].into_iter().find_map(|i| read(of_class(i)))).map(image::trim)
}

pub fn monitor_of(h: isize) -> isize {
    id_of(unsafe { MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST) })
}
pub fn foreground() -> isize {
    unsafe { id(GetForegroundWindow()) }
}
/// Does the program in front show a menu? `known` are the windows on the taskbar, which are none.
pub fn menu_of(process: u32, known: impl Fn(isize) -> bool) -> bool {
    let h = foreground();
    if process == 0 || pid(hwnd(h)) != process {
        return false;
    }
    unsafe {
        // An ordinary menu belongs to a window that stays hidden, others are a window themselves.
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let open = GetGUIThreadInfo(GetWindowThreadProcessId(hwnd(h), None), &mut i).is_ok() && (i.flags & (GUI_INMENUMODE | GUI_POPUPMENUMODE)).0 != 0;
        open || !known(h) && IsWindowVisible(hwnd(h)).as_bool() && !IsIconic(hwnd(h)).as_bool()
    }
}
/// The window itself, or the main one if it is a dialog of it.
pub fn root_owner(h: isize) -> isize {
    unsafe { id(GetAncestor(hwnd(h), GA_ROOTOWNER)) }
}
/// Every top-level window, seen or not.
pub fn all() -> Vec<HWND> {
    unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
        unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
        true.into()
    }
    let mut all: Vec<HWND> = Vec::with_capacity(256);
    unsafe {
        let _ = EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize));
    }
    // Windows puts a Store app in full screen, such as a game, into a layer above the others and does not list it.
    let mut above: Vec<HWND> = vec![];
    while let Ok(h) = unsafe { FindWindowExW(None, above.last().copied(), w!("ApplicationFrameWindow"), None) } {
        // The order can change while we walk through it.
        if above.contains(&h) {
            break;
        }
        above.push(h);
    }
    above.retain(|h| !all.contains(h));
    above.append(&mut all);
    above
}
pub fn pid(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}
pub fn exists(h: isize) -> bool {
    unsafe { IsWindow(Some(hwnd(h))).as_bool() }
}
/// A preview can outlive its window. Recheck the owner, including Store app frames.
fn preview_matches(h: isize, owner: u32) -> bool {
    owner != 0 && exists(h) && !elsewhere(h) && window_pid(hwnd(h), &class(hwnd(h))) == owner
}
pub(crate) fn show_group_member(h: isize, owner: u32, hide: bool) -> bool {
    if !preview_matches(h, owner) || minimized(h) == hide {
        return false;
    }
    unsafe { ShowWindowAsync(hwnd(h), if hide { SW_MINIMIZE } else { SW_RESTORE }).as_bool() }
}
/// Use the window's own command, so apps that minimize to their tray can do so.
pub fn minimize_preview(h: isize, owner: u32) -> bool {
    if !preview_matches(h, owner) || minimized(h) {
        return false;
    }
    unsafe { PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0)) }.is_ok()
}
pub fn set_topmost(h: isize, owner: u32, above: bool) -> bool {
    let w = hwnd(h);
    if !preview_matches(h, owner) {
        return false;
    }
    let after = if above { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe { SetWindowPos(w, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | SWP_NOOWNERZORDER) }.is_ok()
}
/// Out of sight, although it is still open.
pub fn minimized(h: isize) -> bool {
    unsafe { IsIconic(hwnd(h)).as_bool() || cloaked(hwnd(h)) && set_aside(hwnd(h)) }
}
/// Is it the question of Windows whether a program may run as administrator? Asked for in the background it waits minimized.
pub fn is_consent(h: isize) -> bool {
    minimized(h) && class(hwnd(h)) == "Credential Dialog Xaml Host"
}
pub fn activate(h: isize) {
    unsafe {
        let w = hwnd(h);
        // Windows refuses this for programs that run as administrator, but lets us switch to them,
        // which brings them back as well. The question of Windows about an administrator takes neither, only the
        // command of its own menu.
        if IsIconic(w).as_bool() && !ShowWindowAsync(w, SW_RESTORE).as_bool() {
            let _ = PostMessageW(Some(w), WM_SYSCOMMAND, WPARAM(SC_RESTORE as usize), LPARAM(0));
            crate::util::foreground(w);
            SwitchToThisWindow(w, true);
        }
    }
    front(h);
}
fn open_with(name: &str) -> bool {
    name == "ImmersiveOpenWithFlyout"
}

fn usable_popup(ex: WINDOW_EX_STYLE, modal: bool, picker: bool) -> bool {
    !ex.contains(WS_EX_NOACTIVATE) && !click_through(ex) && (modal || picker || (ex & (WS_EX_TOOLWINDOW | WS_EX_APPWINDOW)).0 == 0)
}

fn activation_target(main: HWND) -> HWND {
    use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    unsafe {
        let popup = GetLastActivePopup(main);
        if popup.is_invalid() || popup == main || !IsWindowVisible(popup).as_bool() || !IsWindowEnabled(popup).as_bool() || cloaked(popup) {
            return main;
        }
        // Open With can be an app window of its own even though it needs
        // an answer. Never follow an unrelated top-level window.
        let picker = open_with(&class(popup));
        if !picker && IsIconic(popup).as_bool() {
            return main;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(popup, GWL_EXSTYLE) as u32);
        if usable_popup(ex, !IsWindowEnabled(main).as_bool(), picker) && GetAncestor(popup, GA_ROOTOWNER) == GetAncestor(main, GA_ROOTOWNER) {
            popup
        } else {
            main
        }
    }
}

/// The active task button can represent a disabled owner, not the dialog
/// with the keyboard. A second click should reveal the question, not hide it.
pub fn needs_answer(h: isize) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    let main = hwnd(h);
    let target = activation_target(main);
    open_with(&class(target)) || (target != main && !unsafe { IsWindowEnabled(main) }.as_bool())
}

/// Give it the keyboard, whatever state it is in.
pub fn front(h: isize) {
    crate::util::foreground(activation_target(hwnd(h)));
}

/// Keyboard focus can arrive a little before the window is raised. Keep
/// only the identity of the user's last choice, never a foreground lock.
pub struct Activation {
    window: isize,
    process: u32,
    pending: Option<PendingSwitch>,
    /// A restored window may receive activation before its child editor or
    /// WebView has finished taking keyboard focus. Re-raise it once after the
    /// activation queue settles so IME composition stays anchored to the caret.
    restore_focus: bool,
}

struct PendingSwitch {
    previous: isize,
    pid: u32,
    input: u32,
    since: Instant,
}

impl PendingSwitch {
    fn unchanged(&self, front: isize, pid: u32, input: Option<u32>, now: Instant) -> bool {
        self.previous == front && self.pid != 0 && self.pid == pid && input == Some(self.input) && now.duration_since(self.since) < Duration::from_millis(350)
    }
}

fn ordinary(ex: WINDOW_EX_STYLE) -> bool {
    (ex & (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)).0 == 0 && !click_through(ex)
}

fn native_switch(name: &str, restore: bool, main: bool, iconic: impl FnOnce() -> bool) -> bool {
    // The UAC prompt needs its own system command; never bypass that path.
    open_with(name) || restore && main && name != "Credential Dialog Xaml Host" && iconic()
}

/// A switcher choice may be a modal dialog. Follow that target rather than
/// raising its owner. Leave credential prompts on their existing path.
fn switcher_target(main: &str, target: &str) -> bool {
    ![main, target].contains(&"Credential Dialog Xaml Host")
}

impl Activation {
    /// Only for an explicit window selection, not a background launch.
    pub fn select(window: isize, native_restore: bool) -> Option<Self> {
        Self::select_with(window, native_restore, false)
    }

    pub fn select_with(window: isize, native_restore: bool, via_windows: bool) -> Option<Self> {
        let main = hwnd(window);
        let target = activation_target(main);
        let name = class(target);
        if via_windows && switcher_target(&class(main), &name) || native_switch(&name, native_restore, target == main, || unsafe { IsIconic(main).as_bool() }) {
            // One Windows switch, including restore, with no synthetic mouse
            // input or subsequent attempt to raise the owner over its picker.
            unsafe { SwitchToThisWindow(target, true) };
            return None;
        }
        if target != main || minimized(window) || name == "Credential Dialog Xaml Host" {
            return Some(Self::choose(window));
        }
        let mut choice = Self::observe(window);
        if let Some(previous) = crate::util::request_foreground(main).filter(|w| unsafe { IsZoomed(*w).as_bool() }) {
            choice.pending = crate::util::last_input().map(|input| PendingSwitch { previous: id(previous), pid: pid(previous), input, since: Instant::now() });
        }
        Some(choice)
    }

    /// Select a preview card's exact HWND. Unlike an app-button selection,
    /// this must not replace a child remote-desktop window with its manager's
    /// last-active popup (Sunlogin and similar clients use both in one group).
    pub fn select_exact(window: isize, native_restore: bool) -> Option<Self> {
        let target = hwnd(window);
        let name = class(target);
        if native_switch(&name, native_restore, true, || unsafe { IsIconic(target).as_bool() }) {
            unsafe { SwitchToThisWindow(target, true) };
            return None;
        }
        if minimized(window) || name == "Credential Dialog Xaml Host" {
            return Some(Self::choose(window));
        }
        let mut choice = Self::observe(window);
        if let Some(previous) = crate::util::request_foreground(target).filter(|w| unsafe { IsZoomed(*w).as_bool() }) {
            choice.pending = crate::util::last_input().map(|input| PendingSwitch { previous: id(previous), pid: pid(previous), input, since: Instant::now() });
        }
        Some(choice)
    }

    /// Remember an app that took focus on its own, without asking for it a second time.
    pub fn observe(window: isize) -> Self {
        Self { window, process: pid(hwnd(window)), pending: None, restore_focus: false }
    }

    pub fn choose(window: isize) -> Self {
        let restore_focus = unsafe { IsIconic(hwnd(window)).as_bool() };
        let choice = Self { restore_focus, ..Self::observe(window) };
        activate(window);
        choice
    }

    fn still_chosen(&self, front: isize, process: u32) -> bool {
        self.window == front && self.process != 0 && self.process == process
    }

    pub fn foreground_changed(&mut self, front: isize) {
        if self.pending.as_ref().is_some_and(|p| p.previous != front) {
            self.pending = None;
        }
    }

    /// One check after a switch or launch. Only an explicit choice can have an
    /// unfinished handoff; never take focus back from a new choice or a dialog.
    pub fn check(self) {
        let w = hwnd(self.window);
        let style = |h| WINDOW_EX_STYLE(unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32);
        if let Some(p) = &self.pending {
            let previous = hwnd(p.previous);
            if foreground() == p.previous
                && self.process != 0
                && self.process == pid(w)
                && ordinary(style(w))
                && ordinary(style(previous))
                && stays(self.window)
                && stays(p.previous)
                && !minimized(self.window)
                && activation_target(w) == w
                && activation_target(previous) == previous
                && root_owner(self.window) != root_owner(p.previous)
                && unsafe { IsZoomed(previous).as_bool() }
                && p.unchanged(foreground(), pid(previous), crate::util::last_input(), Instant::now())
            {
                unsafe { SwitchToThisWindow(w, true) };
                return;
            }
        }
        if !self.still_chosen(foreground(), pid(w)) || !ordinary(style(w)) || !stays(self.window) || minimized(self.window) || activation_target(w) != w {
            return;
        }
        if self.restore_focus {
            // The first foreground request restored the top-level window, but
            // WebView2/Tauri hosts can hand focus to their child only after the
            // activation message returns. This second, guarded raise happens
            // only for the window the user just chose and cannot steal a newer
            // foreground choice.
            front(self.window);
        }
        let Some(r) = seen(w) else { return };
        let monitor = monitor_of(self.window);
        let mut above = w;
        // Bound the walk even if windows move while we are looking.
        for _ in 0..64 {
            let Ok(other) = (unsafe { GetWindow(above, GW_HWNDPREV) }) else { return };
            let ex = style(other);
            if other == w || ex.contains(WS_EX_TOPMOST) {
                return;
            }
            above = other;
            if !ordinary(ex) || !stays(id(other)) || minimized(id(other)) || !reaches(id(other), monitor, (r.left, r.top, r.right, r.bottom)) {
                continue;
            }
            if root_owner(id(other)) == root_owner(self.window) || !self.still_chosen(foreground(), pid(w)) {
                return;
            }
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS | SWP_NOSENDCHANGING;
            let _ = unsafe { SetWindowPos(w, Some(HWND_TOP), 0, 0, 0, 0, flags) };
            return;
        }
    }
}

/// Let whoever wants to come to the front, as far as this is ours to give.
pub fn let_forward() {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// Where a window ends up when it is dropped somewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    pub monitor: isize,
    /// What will be seen of it, on the desktop.
    pub seen: Rect,
    /// Its real place, which includes the invisible edges that are there to be grabbed.
    place: Rect,
    maximized: bool,
}
fn from(r: RECT) -> Rect {
    rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
}

/// WINDOWPLACEMENT uses workspace coordinates for ordinary top-level windows;
/// SetWindowPos and preview ordering use screen coordinates.
fn workspace_offset(w: HWND) -> (i32, i32) {
    unsafe {
        if WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32).contains(WS_EX_TOOLWINDOW) {
            return (0, 0);
        }
        let primary = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTONEAREST);
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(primary, &mut m).as_bool() {
            return (0, 0);
        }
        (m.rcWork.left - m.rcMonitor.left, m.rcWork.top - m.rcMonitor.top)
    }
}

fn workspace_rect(r: Rect, (x, y): (i32, i32)) -> RECT {
    RECT { left: r.x as i32 - x, top: r.y as i32 - y, right: r.right() as i32 - x, bottom: r.bottom() as i32 - y }
}

/// An explicit app click is not a drag: leave fullscreen windows alone and
/// never reposition an app already on the requested screen.
pub fn move_to_monitor(window: &Win, target: &crate::util::Monitor) -> bool {
    let h = window.hwnd;
    if h == 0 || pid(hwnd(h)) != window.pid || monitor_of(h) == target.id || is_consent(h) || fullscreen(h).is_some() {
        return false;
    }
    let Some(to) = landing(h, target.x + target.w / 2, target.y + target.h / 2) else { return false };
    to.monitor == target.id && move_to(h, &to)
}

/// Where window `h` goes when it is dropped at that point of the desktop. A maximised one stays
/// maximised and a full-screen one full-screen, so on the screen they are on they go nowhere.
/// Others keep their size unless dropped at the left or right edge to take half the work area.
pub fn landing(h: isize, x: i32, y: i32) -> Option<Landing> {
    unsafe {
        let w = hwnd(h);
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(w, &mut p).ok()?;
        let info = |m: HMONITOR| {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(m, &mut i).as_bool().then_some(i)
        };
        let dpi = |m: HMONITOR| {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            x as f32
        };
        let (was, to) = (MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST));
        let (old, new) = (info(was)?, info(to)?);
        let hidden = IsIconic(w).as_bool();
        let maximized = IsZoomed(w).as_bool() || hidden && p.flags.contains(WPF_RESTORETOMAXIMIZED);
        if maximized && !hidden && was == to {
            return None;
        }
        let mut place = from(p.rcNormalPosition);
        let mut edges = [0.0; 4];
        if !hidden && !maximized {
            let mut r = RECT::default();
            GetWindowRect(w, &mut r).ok()?;
            place = from(r);
            if r == old.rcMonitor {
                let all = from(new.rcMonitor);
                return (was != to).then_some(Landing { monitor: id_of(to), seen: all, place: all, maximized });
            }
            let mut q = RECT::default();
            if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_ok() {
                edges = [q.left - r.left, q.top - r.top, r.right - q.right, r.bottom - q.bottom].map(|e| e.max(0) as f32);
            }
        }
        let k = dpi(to) / dpi(was);
        let [l, t, r, b] = edges;
        let work = from(new.rcWork);
        let (x, y) = (x as f32, y as f32);
        let seen = half_at(from(new.rcMonitor), work, x, y)
            .filter(|_| !maximized && GetWindowLongW(w, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0)
            .unwrap_or_else(|| land(((place.w - l - r) * k, (place.h - t - b) * k), (x, y), work));
        let place = rect(seen.x - l * k, seen.y - t * k, seen.w + (l + r) * k, seen.h + (t + b) * k);
        Some(Landing { monitor: id_of(to), seen: if maximized { from(new.rcWork) } else { seen }, place, maximized })
    }
}
/// Move it there. `false` when Windows does not allow it, because the program
/// runs as administrator. A program that hangs moves when it is back.
pub fn move_to(h: isize, l: &Landing) -> bool {
    unsafe {
        let (w, r) = (hwnd(h), l.place);
        if IsIconic(w).as_bool() || IsZoomed(w).as_bool() {
            let p = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                flags: WPF_ASYNCWINDOWPLACEMENT,
                showCmd: SW_SHOWNOACTIVATE.0 as u32,
                rcNormalPosition: workspace_rect(r, workspace_offset(w)),
                ..Default::default()
            };
            if SetWindowPlacement(w, &p).is_err() {
                return false;
            }
        }
        // On a screen with another scale it changes its size by itself, so it is told twice.
        for _ in 0..2 {
            if SetWindowPos(w, None, r.x as i32, r.y as i32, r.w as i32, r.h as i32, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS).is_err() {
                return false;
            }
        }
        if l.maximized {
            let _ = ShowWindowAsync(w, SW_MAXIMIZE);
        }
        true
    }
}
fn id_of(m: HMONITOR) -> isize {
    m.0 as isize
}
/// Show one window as it is and the others as glass, without touching any of them. `target`: the
/// window, or 0 for the desktop, and ours that stays above it; `None` ends it. Windows gives this away only by its number.
pub fn peek(target: Option<(isize, isize)>) -> bool {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    type Preview = unsafe extern "system" fn(BOOL, HWND, HWND, u32, *const RECT) -> HRESULT;
    let (window, above) = target.unwrap_or_default();
    unsafe {
        // DwmpActivateLivePreview
        let Some(entry) = GetModuleHandleW(w!("dwmapi.dll")).ok().and_then(|m| GetProcAddress(m, PCSTR(113 as _))) else { return false };
        let preview = std::mem::transmute::<unsafe extern "system" fn() -> isize, Preview>(entry);
        preview(target.is_some().into(), hwnd(window), hwnd(above), if window == 0 { 1 } else { 3 }, std::ptr::null()).is_ok()
    }
}

pub fn minimize(h: isize) {
    unsafe {
        // A program that runs as administrator does not take this from us, but it does take the command of its own menu.
        if !ShowWindowAsync(hwnd(h), SW_MINIMIZE).as_bool() {
            let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
        }
    }
}
/// Win+Up and Win+Down, for a window that has the buttons for it.
pub fn resize(h: isize, up: bool) {
    unsafe {
        let w = hwnd(h);
        let style = GetWindowLongW(w, GWL_STYLE) as u32;
        let (needs, to) = match (up, IsZoomed(w).as_bool()) {
            (true, _) => (WS_MAXIMIZEBOX, SW_MAXIMIZE),
            (false, true) => (WS_MAXIMIZEBOX, SW_RESTORE),
            (false, false) => (WS_MINIMIZEBOX, SW_MINIMIZE),
        };
        if style & needs.0 != 0 {
            let _ = ShowWindowAsync(w, to);
        }
    }
}
/// Win+Left and Win+Right: over one half of its screen. Waits for the window, so not for the interface.
pub fn halve(h: isize, right: bool) {
    unsafe {
        let w = hwnd(h);
        if GetWindowLongW(w, GWL_STYLE) as u32 & WS_THICKFRAME.0 == 0 || hung(h) || fullscreen(h).is_some() {
            return;
        }
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut i).as_bool() {
            return;
        }
        if IsZoomed(w).as_bool() {
            let _ = ShowWindow(w, SW_RESTORE);
        }
        let mut r = RECT::default();
        if let (Ok(_), Some(q)) = (GetWindowRect(w, &mut r), seen(w)) {
            let (work, middle) = (i.rcWork, (i.rcWork.left + i.rcWork.right) / 2);
            let (left, end) = if right { (middle, work.right) } else { (work.left, middle) };
            // With its invisible edges around that.
            let (x, y) = (left - (q.left - r.left), work.top - (q.top - r.top));
            let _ = SetWindowPos(w, None, x, y, end + r.right - q.right - x, work.bottom + r.bottom - q.bottom - y, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}
/// Win+Shift+Left and Win+Shift+Right: to the next screen on that side, and after the last to the first.
pub fn next_screen(h: isize, right: bool) {
    let all = crate::util::monitors();
    if let Some(l) = beside(&all, monitor_of(h), right).and_then(|m| landing(h, m.x + m.w / 2, m.y + m.h / 2)) {
        move_to(h, &l);
    }
}
fn beside(all: &[crate::util::Monitor], from: isize, right: bool) -> Option<&crate::util::Monitor> {
    let mut all: Vec<_> = all.iter().collect();
    all.sort_by_key(|m| (m.x, m.y));
    let at = all.iter().position(|m| m.id == from)?;
    (all.len() > 1).then(|| all[(at + if right { 1 } else { all.len() - 1 }) % all.len()])
}
pub fn close(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
    }
}
pub fn hung(h: isize) -> bool {
    unsafe { IsHungAppWindow(hwnd(h)).as_bool() }
}
/// The process that draws the desktop.
pub fn is_shell(pid: u32) -> bool {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut p)) };
    pid == 0 || pid == p
}
pub fn end(pid: u32) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) else { return false };
        let r = TerminateProcess(p, 1).is_ok();
        let _ = CloseHandle(p);
        r
    }
}
pub fn elevated(pid: u32) -> bool {
    use windows::Win32::Security::*;
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return true };
        let mut t = HANDLE::default();
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0;
        let ok = OpenProcessToken(p, TOKEN_QUERY, &mut t).is_ok() && GetTokenInformation(t, TokenElevation, Some(&mut e as *mut _ as _), size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok();
        let _ = CloseHandle(t);
        let _ = CloseHandle(p);
        !ok || e.TokenIsElevated != 0
    }
}

/// `exclusive`: Windows says that this window has the screen to itself. Asked only when the frame says otherwise.
fn is_fullscreen_window(class: &str, style: WINDOW_STYLE, zoomed: bool, r: RECT, q: RECT, exclusive: impl FnOnce() -> bool) -> bool {
    if matches!(
        class,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "XamlExplorerHostIslandWindow"
            | "IslandWindow"
            | "Windows.UI.Core.CoreWindow"
            | "ForegroundStaging"
            | "MultitaskingViewFrame"
    ) {
        return false;
    }
    if !covers(r, q) {
        return false;
    }
    // Programs that draw their own title bar clear `WS_CAPTION`, or resize to `rcWork` without
    // `WS_MAXIMIZE`, and while the taskbar is hidden `rcWork` is the whole screen.
    // Being maximised alone says nothing: a browser that was maximised still is while it plays a video in full
    // screen, but it has taken its frame off.
    let resizable = style.contains(WS_THICKFRAME);
    let maximised = zoomed || style.contains(WS_MAXIMIZE);
    let framed = maximised && (resizable || style.contains(WS_CAPTION)) || resizable && !style.contains(WS_POPUP);
    // The D3D notification state belongs to the desktop, not the foreground
    // HWND. It can outlive an Alt+Tab to a maximised browser. Real browser
    // fullscreen drops the frame; games such as Unity can keep theirs.
    !framed || !matches!(class, "Chrome_WidgetWin_1" | "MozillaWindowClass") && exclusive()
}

/// Windows behind the desktop. There are none, until Win+D raises it over a game that does not let itself be minimised.
pub fn behind_desktop() -> Vec<isize> {
    let below = |h: &HWND| unsafe { GetWindow(*h, GW_HWNDNEXT).ok() };
    let desktop = Some(unsafe { GetShellWindow() }).filter(|h| !h.is_invalid());
    std::iter::successors(desktop, below).skip(1).take(1000).map(id).collect()
}

/// The region is relative to GetWindowRect, not the client or DWM frame. No region
/// is the ordinary case. An explicitly empty one must not fall back to that frame.
fn clip_bounds(frame: RECT, origin: RECT, region: RECT) -> Option<RECT> {
    let r = RECT {
        left: frame.left.max(origin.left.saturating_add(region.left)),
        top: frame.top.max(origin.top.saturating_add(region.top)),
        right: frame.right.min(origin.left.saturating_add(region.right)),
        bottom: frame.bottom.min(origin.top.saturating_add(region.bottom)),
    };
    (r.left < r.right && r.top < r.bottom).then_some(r)
}

fn visible_bounds(w: HWND, frame: RECT, window: Option<RECT>, ex: WINDOW_EX_STYLE) -> Option<RECT> {
    if ex.contains(WS_EX_LAYERED) && crate::taskbar::is_clear(w) {
        return None;
    }
    let mut region = RECT::default();
    unsafe {
        match GetWindowRgnBox(w, &mut region) {
            NULLREGION => None,
            SIMPLEREGION | COMPLEXREGION => {
                let mut origin = window.unwrap_or_default();
                if window.is_none() {
                    GetWindowRect(w, &mut origin).ok()?;
                }
                clip_bounds(frame, origin, region)
            }
            _ => Some(frame),
        }
    }
}

/// A snip may have one frozen picture per monitor. Only one has focus;
/// the others can be layered tool windows that fullscreen() intentionally ignores.
pub fn capture_above(show: isize, m: &crate::util::Monitor) -> bool {
    if show == 0 {
        return false;
    }
    let above = |w: &HWND| unsafe { GetWindow(*w, GW_HWNDPREV).ok() };
    // Bound the walk in case the Z order changes underneath us.
    std::iter::successors(Some(hwnd(show)), above).skip(1).take(128).any(|w| capture_on(id(w), m))
}

fn capture_style(ex: WINDOW_EX_STYLE) -> bool {
    ex.contains(WS_EX_TOPMOST) && !ex.contains(WS_EX_TRANSPARENT)
}

/// A capture tool can reuse an existing topmost window below Smooth.
/// Recheck the actual frame, visibility and owner after dispatch.
pub fn capture_on(h: isize, m: &crate::util::Monitor) -> bool {
    let w = hwnd(h);
    let screen = RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h };
    unsafe {
        let ex = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32);
        if !capture_style(ex) || !IsWindowVisible(w).as_bool() || IsIconic(w).as_bool() {
            return false;
        }
        let mut frame = RECT::default();
        if GetWindowRect(w, &mut frame).is_err() || !covers(frame, screen) {
            return false;
        }
        let owner = pid(w);
        if owner == 0 || owner == GetCurrentProcessId() || cloaked(w) {
            return false;
        }
        capture_covers(screen, visible_bounds(w, frame, Some(frame), ex), || process_path(owner))
    }
}

fn capture_covers(screen: RECT, visible: Option<RECT>, program: impl FnOnce() -> Option<String>) -> bool {
    visible.is_some_and(|r| covers(r, screen)) && program().is_some_and(|p| smooth_core::stash::is_shot(&p, None))
}

/// The monitor a window covers completely, taskbar area included.
pub fn fullscreen(h: isize) -> Option<isize> {
    fullscreen_with(h, game_running)
}
/// A caller checking many windows can share a background answer to the
/// shell's exclusive-game query. Frame and monitor checks stay live.
pub fn fullscreen_with(h: isize, exclusive: impl FnOnce() -> bool) -> Option<isize> {
    unsafe {
        let w = hwnd(h);
        // The property is how a window says itself that it is not one in full screen.
        if h == 0 || !IsWindowVisible(w).as_bool() || IsIconic(w).as_bool() || cloaked(w) || !GetPropW(w, w!("NonRudeHWND")).is_invalid() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return None;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32);
        if overlay_style(ex) {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        let m = MonitorFromWindow(w, MONITOR_DEFAULTTONULL);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut i).as_bool() {
            return None;
        }
        let style = WINDOW_STYLE(GetWindowLongW(w, GWL_STYLE) as u32);
        if !covers(r, i.rcMonitor) {
            return None;
        }
        let visible = visible_bounds(w, r, Some(r), ex)?;
        is_fullscreen_window(&class(w), style, IsZoomed(w).as_bool(), visible, i.rcMonitor, || GetForegroundWindow() == w && exclusive()).then_some(m.0 as isize)
    }
}

/// Lossless Scaling presents a smaller game in a topmost, click-through window
/// that otherwise looks like an overlay. Treat a monitor it fills as covered.
pub fn scaled() -> Vec<isize> {
    let on = |w: HWND| unsafe {
        let ex = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32);
        if !ex.contains(WS_EX_TOPMOST) || !IsWindowVisible(w).as_bool() || cloaked(w) {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        let m = MonitorFromWindow(w, MONITOR_DEFAULTTONULL);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let there = GetMonitorInfoW(m, &mut i).as_bool() && is_fullscreen_window(&class(w), WINDOW_STYLE(GetWindowLongW(w, GWL_STYLE) as u32), IsZoomed(w).as_bool(), r, i.rcMonitor, || false);
        (there && process_path(pid(w)).is_some_and(|exe| is_scaler(&exe))).then_some(m.0 as isize)
    };
    all().into_iter().filter_map(on).collect()
}
fn is_scaler(exe: &str) -> bool {
    file_stem(exe).eq_ignore_ascii_case("LosslessScaling")
}
/// Does what is visible of a window reach into this part of a monitor (`left, top, right, bottom`)?
pub fn reaches(h: isize, monitor: isize, (l, t, r, b): (i32, i32, i32, i32)) -> bool {
    unsafe {
        let w = hwnd(h);
        if IsIconic(w).as_bool() || cloaked(w) {
            return false;
        }
        // A maximised window hangs a little over the edges, into the next monitor.
        if IsZoomed(w).as_bool() && MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST).0 as isize != monitor {
            return false;
        }
        let overlaps = |q: RECT| q.left < r && q.right > l && q.top < b && q.bottom > t;
        let Some(frame) = seen(w).filter(|q| overlaps(*q)) else { return false };
        visible_bounds(w, frame, None, WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32)).is_some_and(overlaps)
    }
}
/// Ignore minimised windows even while the cached window list is catching up.
pub fn visible_frame(id: isize) -> Option<RECT> {
    let w = hwnd(id);
    if unsafe { IsIconic(w).as_bool() || !IsWindowVisible(w).as_bool() } {
        return None;
    }
    seen(w)
}
/// Where a window is, without the invisible edges that are there to be grabbed.
fn seen(w: HWND) -> Option<RECT> {
    let mut q = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_err() {
            GetWindowRect(w, &mut q).ok()?;
        }
    }
    Some(q)
}
/// Sort by screen, then by the visible top-left corner. Iconic windows have
/// off-desktop coordinates, so use their restored position instead.
pub fn preview_position(window: &Win) -> Option<(i32, i32, i32)> {
    preview_location(window).map(|(left, _, x, y)| (left, x, y))
}

/// Screen left and top, then window left and top, in desktop pixels.
pub type PreviewLocation = (i32, i32, i32, i32);

/// Stacked displays can have the same left edge. Keep each display's windows
/// together even if a lower display's window is farther to the left.
pub fn preview_location(window: &Win) -> Option<PreviewLocation> {
    let w = hwnd(window.hwnd);
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut m).as_bool().then_some(())?;
        let (x, y) = if !IsIconic(w).as_bool() {
            let r = seen(w)?;
            (r.left, r.top)
        } else {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            GetWindowPlacement(w, &mut p).ok()?;
            let r = p.rcNormalPosition;
            if p.flags.contains(WPF_RESTORETOMAXIMIZED) {
                (m.rcWork.left, m.rcWork.top)
            } else {
                let (dx, dy) = workspace_offset(w);
                (r.left + dx, r.top + dy)
            }
        };
        Some((m.rcMonitor.left, m.rcMonitor.top, x, y))
    }
}

/// Aspect of the visible frame, excluding the invisible resize borders.
pub fn preview_aspect(window: &Win) -> Option<f32> {
    if window.minimized {
        return None;
    }
    let frame = seen(hwnd(window.hwnd))?;
    let w = frame.right.checked_sub(frame.left)?;
    let h = frame.bottom.checked_sub(frame.top)?;
    (w > 0 && h > 0).then_some(w as f32 / h as f32)
}

fn covers(r: RECT, q: RECT) -> bool {
    r.left <= q.left && r.top <= q.top && r.right >= q.right && r.bottom >= q.bottom
}
/// Does a window take all the room there is for windows on a monitor? Most are maximised then, but some that draw their own
/// title bar only make themselves that large.
pub fn fills(h: isize, monitor: isize) -> bool {
    unsafe {
        let w = hwnd(h);
        let m = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
        if m.0 as isize != monitor || !IsWindowVisible(w).as_bool() || IsIconic(w).as_bool() || cloaked(w) {
            return false;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32);
        if ex.contains(WS_EX_LAYERED) && crate::taskbar::is_clear(w) {
            return false;
        }
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        IsZoomed(w).as_bool() || GetMonitorInfoW(m, &mut i).as_bool() && seen(w).is_some_and(|r| covers(r, i.rcWork))
    }
}
fn is_shell_overlay(class: &str, exe: &str) -> bool {
    if matches!(class, "MultitaskingViewFrame" | "XamlExplorerHostIslandWindow" | "ForegroundStaging") {
        return true;
    }
    is_start_host(exe) || file_stem(exe).eq_ignore_ascii_case("ShellExperienceHost")
}
fn is_start_host(exe: &str) -> bool {
    ["StartMenuExperienceHost", "SearchHost", "SearchApp", "SearchUI"].iter().any(|n| file_stem(exe).eq_ignore_ascii_case(n))
}
/// Does this window belong to the Start menu of Windows, or to its search? While Start is open, the search has the keyboard.
pub fn start_host(h: isize) -> bool {
    h != 0 && process_path(pid(hwnd(h))).is_some_and(|p| is_start_host(&p))
}
/// Is the Start menu of Windows open?
pub fn start_open() -> bool {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    unsafe { CoCreateInstance::<_, IAppVisibility>(&AppVisibility, None, CLSCTX_ALL).and_then(|v| v.IsLauncherVisible()) }.is_ok_and(|v| v.as_bool())
}

/// Whether `h` belongs to a native Windows shell overlay (Start menu, Search, Task View, etc.).
pub fn shell_overlay(h: isize) -> bool {
    if h == 0 {
        return false;
    }
    unsafe {
        let w = hwnd(h);
        let mut p = 0;
        GetWindowThreadProcessId(w, Some(&mut p));
        if p == 0 || p == GetCurrentProcessId() {
            return false;
        }
        let c = class(w);
        if c == "ApplicationFrameWindow" {
            if let Ok(inner) = FindWindowExW(Some(w), None, w!("Windows.UI.Core.CoreWindow"), None) {
                GetWindowThreadProcessId(inner, Some(&mut p));
            }
        }
        let exe = process_path(p).unwrap_or_default();
        is_shell_overlay(&c, &exe)
    }
}

/// Windows itself says a full-screen game is running.
pub fn game_running() -> bool {
    unsafe { SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN) }
}
/// Did somebody tell Windows that this is a presentation?
pub fn presenting() -> bool {
    unsafe { SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_PRESENTATION_MODE) }
}
/// Says whether Windows is in Xbox mode, the full screen experience for games: now, and whenever that changes.
/// Says nothing on a Windows that does not have it.
pub fn watch_xbox(post: Post<bool>) {
    type Active = unsafe extern "system" fn() -> BOOL;
    type Changed = unsafe extern "system" fn(*const Watch);
    type Register = unsafe extern "system" fn(Changed, *const Watch, *mut isize) -> HRESULT;
    struct Watch(Active, Post<bool>);
    unsafe extern "system" fn changed(w: *const Watch) {
        let w = unsafe { &*w };
        (w.1)(unsafe { (w.0)() }.as_bool());
    }
    unsafe {
        // Older versions of Windows have no such library, so it cannot be linked.
        let Ok(m) = LoadLibraryExW(w!("api-ms-win-gaming-experience-l1-1-0.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let Some(active) = GetProcAddress(m, s!("IsGamingFullScreenExperienceActive")) else { return };
        let Some(register) = GetProcAddress(m, s!("RegisterGamingFullScreenExperienceChangeNotification")) else { return };
        let active = std::mem::transmute::<unsafe extern "system" fn() -> isize, Active>(active);
        let register = std::mem::transmute::<unsafe extern "system" fn() -> isize, Register>(register);
        // Watched until the program ends, so it is never given back.
        let watch: *const Watch = Box::leak(Box::new(Watch(active, post)));
        let mut registration = 0;
        let _ = register(changed, watch, &mut registration);
        changed(watch);
    }
}
/// Windows keeps a list of the games it has seen, for its Game Bar and Game Mode. It knows those that come from no shop
/// and those that fill the screen with an ordinary window. `exe` is a full path in small letters.
pub fn listed_game(exe: &str) -> bool {
    const LIST: &str = r"System\GameConfigStore\Children";
    /// A game started for the first time may join the list a moment later, so a no is asked about again.
    const AGAIN: Duration = Duration::from_secs(5);
    thread_local!(static LAST: RefCell<(String, bool, Option<Instant>)> = const { RefCell::new((String::new(), false, None)) });
    if exe.is_empty() {
        return false;
    }
    LAST.with_borrow_mut(|last| {
        if last.0 != exe || !last.1 && last.2.is_none_or(|t| t.elapsed() > AGAIN) {
            let yes = reg_keys(HKEY_CURRENT_USER, LIST).iter().any(|k| reg_text(HKEY_CURRENT_USER, &format!("{LIST}\\{k}"), "MatchedExeFullPath").is_some_and(|p| p.to_lowercase() == exe));
            *last = (exe.into(), yes, Some(Instant::now()));
        }
        last.1
    })
}

/// What Explorer puts its own surfaces in: the bubbles for volume and brightness, but also Alt+Tab and Task View.
pub(crate) const ISLAND: &str = "XamlExplorerHostIslandWindow";
/// Small enough for a bubble. The others cover the screen, or most of it.
fn bubble_size(r: RECT, screen: RECT) -> bool {
    let size = |r: RECT| (r.right - r.left, r.bottom - r.top);
    let ((w, h), (sw, sh)) = (size(r), size(screen));
    w > 0 && h > 0 && w * 3 < sw && h * 6 < sh
}
fn is_bubble(h: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() && bubble_size(r, m.rcMonitor)
    }
}
/// Hide it, if it is still what it was. Explorer shows it again by itself the next time, whether we are there or not.
pub fn hide_bubble(h: isize) {
    let h = hwnd(h);
    unsafe {
        if IsWindowVisible(h).as_bool() && class(h) == ISLAND && is_bubble(h) {
            // Not waiting: if Explorer hangs, the bar must not hang with it.
            let _ = ShowWindowAsync(h, SW_HIDE);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// A topmost window was shown, possibly a reused snipping overlay.
    Capture(isize),
    /// Something appeared, disappeared, moved between desktops, was dropped somewhere or minimised.
    List,
    /// Another process took the foreground.
    Foreground,
    /// The window in front moved or changed size; only with `FOLLOW`.
    Moved,
    /// A taskbar window of Explorer was shown.
    Taskbar,
    /// A banner of Windows was put away.
    Banner,
    /// A window like the one Windows shows the volume in; which one.
    Bubble(isize),
}

/// Keep the banners of Windows off the screen, because we show what they say.
pub static NO_BANNERS: AtomicBool = AtomicBool::new(false);
/// A window, and where it stood.
type Stood = (isize, i32, i32);
/// The banner that was put away with the place it had, and the one that was needed and stays until it goes.
static BANNER: Mutex<(Option<Stood>, isize)> = Mutex::new((None, 0));
/// Below every screen.
const BELOW: i32 = 30000;

/// The window all banners share. Its name depends on the language, and the notification centre belongs to the same
/// program, but is narrower.
fn is_banner(h: HWND) -> bool {
    unsafe {
        let (mut r, mut p) = (RECT::default(), 0);
        if class(h) != "Windows.UI.Core.CoreWindow" || GetWindowRect(h, &mut r).is_err() || !banner_wide(r.right - r.left, GetDpiForWindow(h)) {
            return false;
        }
        GetWindowThreadProcessId(h, Some(&mut p));
        process_path(p).is_some_and(|e| file_stem(&e).eq_ignore_ascii_case("ShellExperienceHost"))
    }
}
fn banner_wide(w: i32, dpi: u32) -> bool {
    (w * 96 - 396 * dpi as i32).abs() <= 2 * 96
}
/// ShellExperienceHost can either show a hidden window or uncloak one that
/// already exists. A hide from another window must not release our banner.
fn banner_visibility(event: u32, watching: Option<isize>, window: isize, enabled: bool, matches: impl FnOnce() -> bool) -> Option<bool> {
    match event {
        EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED if watching == Some(window) => Some(false),
        EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED if enabled => matches().then_some(true),
        _ => None,
    }
}
fn put(h: HWND, x: i32, y: i32) {
    let _ = unsafe { SetWindowPos(h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
}
/// Windows gives a banner its place again each time, so nothing has to be put back when we end, however that happens.
/// Returns whether one has just been put away.
fn put_away(h: HWND) -> bool {
    let mut r = RECT::default();
    let mut b = BANNER.lock().unwrap();
    if b.1 == id(h) || cloaked(h) || unsafe { GetWindowRect(h, &mut r) }.is_err() || r.top >= BELOW {
        return false;
    }
    put(h, r.left, BELOW);
    b.0.replace((id(h), r.left, r.top)).is_none()
}
/// Bring back the banner that was just put away. `false` if there is none.
pub fn let_banner() -> bool {
    let mut b = BANNER.lock().unwrap();
    let Some((h, x, y)) = b.0.take().filter(|b| !cloaked(hwnd(b.0))) else { return false };
    b.1 = h;
    put(hwnd(h), x, y);
    true
}

/// Report `Change::Moved` as well.
pub static FOLLOW: AtomicBool = AtomicBool::new(false);
/// While a window is dragged it moves with every step of the mouse; this often is enough.
const MOVES: Duration = Duration::from_millis(50);

thread_local! {
    static POST: RefCell<Option<Post<Change>>> = const { RefCell::new(None) };
    static FOLLOWED: Cell<Option<HWINEVENTHOOK>> = const { Cell::new(None) };
    /// Listens to the thread of the banner that is there.
    static BANNERS: Cell<Option<(isize, HWINEVENTHOOK)>> = const { Cell::new(None) };
    static MOVED: Cell<Option<Instant>> = const { Cell::new(None) };
    static SHOWN: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Watch for what the shell hook does not report. Runs on its own thread; costs nothing while nothing happens.
pub fn watch(post: Post<Change>) {
    unsafe extern "system" fn hook(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
        if obj != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
            return;
        }
        if let Some(there) = banner_visibility(ev, BANNERS.get().map(|b| b.0), id(h), NO_BANNERS.load(Relaxed), || is_banner(h)) {
            return banner(h, there);
        }
        let what = match ev {
            EVENT_OBJECT_HIDE => return,
            EVENT_SYSTEM_FOREGROUND => {
                follow(h);
                Change::Foreground
            }
            // It may be on another screen now, which changes the list.
            EVENT_SYSTEM_MOVESIZEEND => Change::List,
            EVENT_OBJECT_LOCATIONCHANGE => {
                let now = Instant::now();
                if unsafe { GetAncestor(h, GA_ROOT) } != h || MOVED.get().is_some_and(|t| now - t < MOVES) {
                    return;
                }
                MOVED.set(Some(now));
                Change::Moved
            }
            EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED => {
                match class(h).as_str() {
                    "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" => {}
                    _ if ev == EVENT_OBJECT_UNCLOAKED => return tell(Change::List),
                    ISLAND if is_bubble(h) => return tell(Change::Bubble(id(h))),
                    _ if capture_style(WINDOW_EX_STYLE(unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32)) && unsafe { GetAncestor(h, GA_ROOT) } == h => return tell(Change::Capture(id(h))),
                    _ => return,
                }
                // Explorer may show it as often as we hide it. Whoever hears of it looks again a little later.
                let now = Instant::now();
                if SHOWN.get().is_some_and(|t| now - t < MOVES) {
                    return;
                }
                SHOWN.set(Some(now));
                // Here already: the interface may be busy with the same change of windows.
                crate::taskbar::cover();
                Change::Taskbar
            }
            _ => Change::List,
        };
        tell(what);
    }
    fn tell(what: Change) {
        POST.with_borrow(|p| {
            if let Some(p) = p {
                p(what)
            }
        });
    }
    /// It gets its place, and another for each that joins it, after it is there.
    unsafe extern "system" fn moved(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
        if obj == OBJID_WINDOW.0 && child == 0 && NO_BANNERS.load(Relaxed) && BANNERS.get().is_some_and(|b| b.0 == id(h)) && is_banner(h) && put_away(h) {
            tell(Change::Banner);
        }
    }
    fn banner(h: HWND, there: bool) {
        let active = there && NO_BANNERS.load(Relaxed);
        if !active || BANNERS.get().is_none_or(|b| b.0 != id(h)) {
            if let Some((_, old)) = BANNERS.take() {
                let _ = unsafe { UnhookWinEvent(old) };
            }
            *BANNER.lock().unwrap() = (None, 0);
            if !active {
                return;
            }
            let e = EVENT_OBJECT_LOCATIONCHANGE;
            BANNERS.set(Some((id(h), unsafe { SetWinEventHook(e, e, None, Some(moved), 0, GetWindowThreadProcessId(h, None), WINEVENT_OUTOFCONTEXT) })));
        }
        if put_away(h) {
            tell(Change::Banner);
        }
    }
    /// Places are reported for everything that moves, the pointer included, so listen to one thread only.
    fn follow(h: HWND) {
        unsafe {
            if let Some(old) = FOLLOWED.take() {
                let _ = UnhookWinEvent(old);
            }
            if FOLLOW.load(Relaxed) {
                let thread = GetWindowThreadProcessId(h, None);
                if thread != 0 {
                    let e = EVENT_OBJECT_LOCATIONCHANGE;
                    FOLLOWED.set(Some(SetWinEventHook(e, e, None, Some(hook), 0, thread, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)));
                }
            }
        }
    }
    crate::util::thread("windows", move || unsafe {
        POST.set(Some(post));
        for (a, b) in [
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE),
        ] {
            SetWinEventHook(a, b, None, Some(hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
        follow(GetForegroundWindow());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    });
}

/// A readable name for a program without one: its file description, else the file name.
pub fn describe(exe: &str) -> String {
    use windows::Win32::Storage::FileSystem::*;
    let read = || unsafe {
        let p = HSTRING::from(exe);
        let n = GetFileVersionInfoSizeW(&p, None);
        if n == 0 {
            return None;
        }
        let mut b = vec![0u8; n as usize];
        GetFileVersionInfoW(&p, None, n, b.as_mut_ptr() as _).ok()?;
        let (mut q, mut len) = (std::ptr::null_mut(), 0u32);
        if !VerQueryValueW(b.as_ptr() as _, w!(r"\VarFileInfo\Translation"), &mut q, &mut len).as_bool() || len < 4 {
            return None;
        }
        let t = std::slice::from_raw_parts(q as *const u16, 2);
        let key = HSTRING::from(format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", t[0], t[1]));
        if !VerQueryValueW(b.as_ptr() as _, &key, &mut q, &mut len).as_bool() || len < 2 {
            return None;
        }
        let s = text(std::slice::from_raw_parts(q as *const u16, len as usize));
        (!s.trim().is_empty()).then(|| s.trim().to_string())
    };
    read().unwrap_or_else(|| file_stem(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicked_screen_moves_only_our_hidden_window_to_a_different_display() {
        let screens = crate::util::monitors();
        let Some(first) = screens.first() else { return };
        let w = unsafe { CreateWindowExW(WS_EX_NOACTIVATE, w!("STATIC"), None, WS_POPUP, first.x + 50, first.y + 50, 150, 100, None, None, None, None) }.unwrap();
        let mut win = Win { hwnd: id(w), title: String::new(), aumid: String::new(), exe: String::new(), pid: pid(w), topmost: false, minimized: false, monitor: first.id };
        let same = move_to_monitor(&win, first);
        let other = screens.get(1).map(|target| {
            win.pid = 0;
            let stale = move_to_monitor(&win, target);
            win.pid = pid(w);
            let moved = move_to_monitor(&win, target);
            (stale, moved, monitor_of(win.hwnd) == target.id)
        });
        unsafe { DestroyWindow(w) }.unwrap();
        assert!(!same);
        if let Some(result) = other {
            assert_eq!(result, (false, true, true));
        }
    }
    #[test]
    fn restore_rect_on_another_screen_accounts_for_the_primary_bar_once() {
        let r = rect(-1200., -60., 800., 600.);
        for (dx, dy) in [(0, 0), (0, 60), (48, 0)] {
            let work = workspace_rect(r, (dx, dy));
            assert_eq!(from(work).offset(dx as f32, dy as f32), r);
        }
    }

    #[test]
    fn untitled_main_windows_need_a_real_frame_or_explicit_taskbar_style() {
        let (style, ex) = (WINDOW_STYLE(0x14cf0000), WINDOW_EX_STYLE(0x100));
        let client = || Some(RECT { right: 800, bottom: 600, ..Default::default() });
        assert!(untitled_main(style, ex, false, client));
        assert!(untitled_main(style, ex, true, || None));
        assert!(untitled_main(WS_POPUP, WS_EX_APPWINDOW, false, client));
        assert!(!untitled_main(WS_POPUP, ex, false, client));
        assert!(!untitled_main(WS_CAPTION, ex, false, client));
        assert!(!untitled_main(style, ex, false, || Some(RECT::default())));
        assert!(!untitled_main(style, ex, false, || None));
        for helper in [WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE, WS_EX_LAYERED | WS_EX_TRANSPARENT] {
            assert!(!untitled_main(style, WS_EX_APPWINDOW | helper, false, client));
        }
    }
    #[test]
    fn a_later_choice_and_topmost_windows_are_left_alone() {
        let chosen = Activation { window: 1, process: 32, pending: None, restore_focus: false };
        assert!(chosen.still_chosen(1, 32));
        assert!(!chosen.still_chosen(2, 32));
        assert!(!chosen.still_chosen(1, 33));
        assert!(!Activation { window: 1, process: 0, pending: None, restore_focus: false }.still_chosen(1, 0));
        assert!(ordinary(WS_EX_APPWINDOW));
        for style in [WS_EX_TOPMOST, WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE, WS_EX_LAYERED | WS_EX_TRANSPARENT] {
            assert!(!ordinary(style | WS_EX_APPWINDOW));
        }
    }
    #[test]
    fn a_delayed_handoff_expires_on_any_new_input_or_window_change() {
        let since = Instant::now();
        let p = PendingSwitch { previous: 12, pid: 23, input: u32::MAX, since };
        let now = since + Duration::from_millis(100);
        assert!(p.unchanged(12, 23, Some(u32::MAX), now));
        assert!(!p.unchanged(12, 23, Some(0), now));
        assert!(!p.unchanged(12, 23, None, now));
        assert!(!p.unchanged(14, 23, Some(u32::MAX), now));
        assert!(!p.unchanged(12, 24, Some(u32::MAX), now));
        assert!(!p.unchanged(12, 23, Some(u32::MAX), now + Duration::from_secs(1)));
        let mut choice = Activation { window: 13, process: 24, pending: Some(p), restore_focus: false };
        choice.foreground_changed(12);
        assert!(choice.pending.is_some());
        choice.foreground_changed(13);
        choice.foreground_changed(12);
        assert!(choice.pending.is_none());
    }
    #[test]
    fn native_restore_only_switches_an_iconic_main_window() {
        assert!(switcher_target("WeChat", "WeChat"));
        assert!(switcher_target("WeChat", "Dialog"));
        assert!(!switcher_target("WeChat", "Credential Dialog Xaml Host"));
        assert!(!switcher_target("Credential Dialog Xaml Host", "Dialog"));
        let remote = "RedWindowDuiFrame_101";
        assert!(native_switch(remote, true, true, || true));
        assert!(!native_switch(remote, true, true, || false));
        assert!(!native_switch(remote, false, true, || panic!()));
        assert!(!native_switch(remote, true, false, || panic!()));
        assert!(!native_switch("Credential Dialog Xaml Host", true, true, || panic!()));
        assert!(native_switch("ImmersiveOpenWithFlyout", false, false, || panic!()));
    }
    #[test]
    fn only_a_usable_dialog_can_take_a_window_choice() {
        assert!(usable_popup(WINDOW_EX_STYLE(0), false, false));
        assert!(open_with("ImmersiveOpenWithFlyout"));
        assert!(!open_with("Shell_SystemDialogProxy"));
        for style in [WS_EX_TOOLWINDOW, WS_EX_APPWINDOW] {
            assert!(!usable_popup(style, false, false));
            assert!(usable_popup(style, true, false));
            assert!(usable_popup(style, false, true));
        }
        for style in [WS_EX_NOACTIVATE, WS_EX_LAYERED | WS_EX_TRANSPARENT] {
            assert!(!usable_popup(style, false, false) && !usable_popup(style, true, false));
            assert!(!usable_popup(style, true, true));
        }
    }

    #[test]
    fn banner_show_and_cloak_events_follow_only_the_banner_window() {
        for (shown, hidden) in [(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE), (EVENT_OBJECT_UNCLOAKED, EVENT_OBJECT_CLOAKED)] {
            assert_eq!(banner_visibility(shown, None, 7, false, || panic!()), None);
            assert_eq!(banner_visibility(shown, None, 7, true, || false), None);
            assert_eq!(banner_visibility(shown, None, 7, true, || true), Some(true));
            assert_eq!(banner_visibility(hidden, Some(7), 8, true, || panic!()), None);
            assert_eq!(banner_visibility(hidden, Some(7), 7, false, || panic!()), Some(false));
        }
    }
    #[test]
    fn a_banner_is_wider_than_the_notification_centre() {
        // As measured at 175 %.
        assert!(banner_wide(693, 168) && !banner_wide(630, 168) && !banner_wide(1, 168));
        assert!(banner_wide(396, 96) && banner_wide(495, 120) && !banner_wide(360, 96));
    }
    #[test]
    fn the_next_screen_goes_round() {
        let at = |id: isize, x: i32| crate::util::Monitor { id, name: String::new(), x, y: 0, w: 1920, h: 1080, scale: 1.0, primary: x == 0 };
        // The one on the left was plugged in last.
        let all = [at(1, 0), at(2, 1920), at(3, -1920)];
        let to = |from, right| beside(&all, from, right).map(|m| m.id);
        assert_eq!([to(3, true), to(1, true), to(2, true)], [Some(1), Some(2), Some(3)]);
        assert_eq!([to(3, false), to(1, false), to(9, false)], [Some(2), Some(3), None]);
        assert_eq!(beside(&all[..1], 1, true), None, "nowhere to go");
    }
    #[test]
    fn failed_profile_reads_keep_the_last_known_group() {
        let mut owner = Owner { process_id: "Browser".into(), window_id: String::new(), exe: String::new(), pid: 1 };
        assert_eq!(owner.refresh_id(None), "Browser");
        assert_eq!(owner.refresh_id(Some("Work".into())), "Work");
        assert_eq!(owner.refresh_id(None), "Work");
        assert_eq!(owner.refresh_id(Some(String::new())), "Browser");
        assert_eq!(owner.refresh_id(None), "Browser");
    }
    #[test]
    fn long_window_titles_keep_their_distinguishing_suffix() {
        for label in [String::new(), "文".repeat(511), format!("{}📂 — 项目乙", "文".repeat(510))] {
            let caption = HSTRING::from(&label);
            let w = unsafe { CreateWindowExW(WS_EX_NOACTIVATE, w!("STATIC"), &caption, WS_POPUP, 0, 0, 10, 10, None, None, None, None) }.unwrap();
            let actual = title(id(w));
            unsafe { DestroyWindow(w) }.unwrap();
            assert_eq!(actual, label);
        }
    }
    #[test]
    fn a_cached_window_can_acquire_change_and_drop_its_profile_id() {
        use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
        unsafe {
            let w = CreateWindowExW(WS_EX_NOACTIVATE, w!("STATIC"), w!("profile"), WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
            let mut owners = HashMap::new();
            let (_, original) = owner_of(w, &mut owners);
            let store: IPropertyStore = SHGetPropertyStoreForWindow(w).unwrap();
            for name in ["Example.Work", "Example.Other"] {
                store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(name)).unwrap();
                assert_eq!(owner_of(w, &mut owners).1, name);
            }
            store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::default()).unwrap();
            assert_eq!(owner_of(w, &mut owners).1, original);
            assert_eq!(owners.len(), 1);
            drop(store);
            DestroyWindow(w).unwrap();
        }
    }
    #[test]
    fn a_window_shows_the_icon_it_was_given() {
        unsafe {
            let w = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("icon"), WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
            assert!(icon(id(w)).is_none());
            let i = LoadIconW(None, IDI_WARNING).unwrap();
            SendMessageW(w, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(i.0 as isize)));
            assert!(icon(id(w)).is_some_and(|p| p.w > 0 && p.bgra.iter().any(|b| *b != 0)));
            DestroyWindow(w).unwrap();
            assert!(icon(id(w)).is_none(), "gone");
        }
    }
    #[test]
    fn a_window_left_out_says_why() {
        unsafe {
            let window = |ex| CreateWindowExW(ex, w!("STATIC"), w!("aside"), WS_POPUP | WS_VISIBLE, -9000, -9000, 10, 10, None, None, None, None).unwrap();
            let mark = w!("ITaskList_Deleted");
            let plain = window(WS_EX_NOACTIVATE | WS_EX_APPWINDOW);
            assert_eq!(on_taskbar(plain, || false), Some(None));
            SetPropW(plain, mark, Some(HANDLE(1 as _))).unwrap();
            assert_eq!(on_taskbar(plain, || false), Some(Some(Aside::Asked)));
            RemovePropW(plain, mark).unwrap();
            assert_eq!(on_taskbar(plain, || false), Some(None));
            let glass = window(WS_EX_APPWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT);
            assert_eq!(on_taskbar(glass, || false), Some(Some(Aside::ClickThrough)));
            let tool = window(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
            SetPropW(tool, mark, Some(HANDLE(1 as _))).unwrap();
            assert_eq!(on_taskbar(tool, || false), None, "a helper, and nobody is asked about it");
            RemovePropW(tool, mark).unwrap();
            for w in [plain, glass, tool] {
                DestroyWindow(w).unwrap();
            }
        }
    }
    #[test]
    fn a_program_windows_never_saw_as_a_game_is_not_listed() {
        assert!(!listed_game(""));
        assert!(!listed_game(r"c:\windows\explorer.exe"));
    }
    #[test]
    #[ignore = "needs a computer that has played something"]
    fn games_windows_has_seen_are_listed() {
        let list = r"System\GameConfigStore\Children";
        let all: Vec<_> = reg_keys(HKEY_CURRENT_USER, list).iter().filter_map(|k| reg_text(HKEY_CURRENT_USER, &format!("{list}\\{k}"), "MatchedExeFullPath")).collect();
        assert!(!all.is_empty());
        for p in all {
            assert!(listed_game(&p.to_lowercase()), "{p}");
        }
    }
    #[test]
    fn only_the_fully_transparent_part_of_a_fade_is_ignored() {
        unsafe {
            let w = CreateWindowExW(WS_EX_LAYERED, w!("STATIC"), None, WS_POPUP, 0, 0, 100, 100, None, None, None, None).unwrap();
            let mut frame = RECT::default();
            GetWindowRect(w, &mut frame).unwrap();
            for alpha in [255, 0, 1, 255] {
                SetLayeredWindowAttributes(w, COLORREF(0), alpha, LWA_ALPHA).unwrap();
                assert_eq!(visible_bounds(w, frame, Some(frame), WS_EX_LAYERED), (alpha > 0).then_some(frame));
            }
            DestroyWindow(w).unwrap();
        }
    }
    #[test]
    fn only_a_capture_covering_this_display_blocks_a_raise() {
        let left = RECT { left: -1920, top: -180, right: 0, bottom: 900 };
        let main = RECT { left: 0, top: 0, right: 2560, bottom: 1440 };
        let snip = || Some(r"C:\Windows\System32\SnippingTool.exe".into());
        assert!(capture_covers(left, Some(left), snip));
        assert!(capture_covers(main, Some(main), || Some("snow_shot.exe".into())));
        let tool = WS_EX_TOOLWINDOW | WS_EX_LAYERED;
        assert!(capture_style(tool | WS_EX_TOPMOST));
        assert!(!capture_style(tool | WS_EX_TOPMOST | WS_EX_TRANSPARENT));
        assert!(!capture_style(tool));
        assert!(capture_covers(main, Some(RECT { left: -1920, top: -180, ..main }), || Some("ScreenClippingHost.exe".into())));
        for other in [Some(main), None, Some(RECT { top: 0, ..left })] {
            assert!(!capture_covers(left, other, || panic!("no process lookup for a partial picture")));
        }
        for app in ["game.exe", "explorer.exe", "ShellExperienceHost.exe", "smooth.exe"] {
            assert!(!capture_covers(left, Some(left), || Some(app.into())));
        }
    }
    #[test]
    fn window_regions_follow_the_outer_origin_on_a_secondary_display() {
        let screen = RECT { left: -1920, top: -180, right: 0, bottom: 900 };
        let outer = RECT { left: -1928, top: -188, right: 8, bottom: 908 };
        let region = RECT { left: 8, top: 8, right: 1928, bottom: 1088 };
        let clipped = |r| clip_bounds(screen, outer, r);
        assert_eq!(clipped(region), Some(screen));
        assert_eq!(clipped(RECT::default()), None);
        let sliver = clipped(RECT { bottom: 9, ..region }).unwrap();
        assert_eq!(sliver.bottom, -179);
        assert!(!is_fullscreen_window("Game", WS_POPUP, false, sliver, screen, || true));
        assert!(is_fullscreen_window("Game", WS_POPUP, false, clipped(region).unwrap(), screen, || false));
        assert_eq!(clipped(RECT { left: 0, top: 0, right: 8, bottom: 8 }), None);
    }
    #[test]
    fn borderless_maximised_windows_are_not_full_screen() {
        let screen = RECT { left: 0, top: 0, right: 2560, bottom: 1600 };
        let over = RECT { left: -7, top: -7, right: 2567, bottom: 1607 };
        assert!(is_fullscreen_window("Chrome_WidgetWin_1", WS_POPUP, false, screen, screen, || false));
        assert!(is_fullscreen_window("UnityWndClass", WINDOW_STYLE(0), false, screen, screen, || false));
        assert!(is_fullscreen_window("Chrome_WidgetWin_1", WS_MAXIMIZE | WS_SYSMENU, true, screen, screen, || false), "a video in a browser that was maximised");
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZE, true, over, screen, || false));
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_POPUP | WS_THICKFRAME | WS_MAXIMIZE, true, screen, screen, || false));
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_THICKFRAME, false, screen, screen, || false));
        assert!(!is_fullscreen_window("IslandWindow", WS_POPUP, false, screen, screen, || false));
        assert!(!is_fullscreen_window("Windows.UI.Core.CoreWindow", WS_POPUP, false, screen, screen, || false));
    }
    #[test]
    fn a_minimised_games_d3d_flag_does_not_take_the_edge_from_a_maximised_browser() {
        let screen = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        for class in ["Chrome_WidgetWin_1", "MozillaWindowClass"] {
            let framed = WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZE;
            assert!(!is_fullscreen_window(class, framed, true, screen, screen, || true));
            assert!(is_fullscreen_window(class, WS_POPUP, false, screen, screen, || false));
        }
    }
    #[test]
    fn a_game_that_keeps_its_frame_is_full_screen_when_windows_says_so() {
        let screen = RECT { left: 0, top: 0, right: 2304, bottom: 1440 };
        let part = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        for (style, zoomed) in [(WS_CAPTION | WS_THICKFRAME, false), (WS_CAPTION | WS_MAXIMIZE, true), (WS_POPUP | WS_THICKFRAME | WS_MAXIMIZE, true)] {
            assert!(is_fullscreen_window("UnityWndClass", style, zoomed, screen, screen, || true));
            assert!(!is_fullscreen_window("UnityWndClass", style, zoomed, screen, screen, || false));
            assert!(!is_fullscreen_window("UnityWndClass", style, zoomed, part, screen, || true), "a window next to the game");
        }
        assert!(!is_fullscreen_window("WorkerW", WS_POPUP, false, screen, screen, || true), "the desktop");
    }
    #[test]
    fn a_bubble_is_small() {
        let screen = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
        assert!(bubble_size(RECT { left: 2734, top: 960, right: 3026, bottom: 1037 }, screen));
        assert!(!bubble_size(screen, screen), "Task View");
        assert!(!bubble_size(RECT { left: 2200, top: 300, right: 3500, bottom: 700 }, screen), "Alt+Tab");
        assert!(!bubble_size(RECT::default(), screen));
    }
    #[test]
    fn click_through_and_overlay_styles() {
        assert!(click_through(WS_EX_TRANSPARENT | WS_EX_LAYERED));
        assert!(click_through(WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST));
        assert!(!click_through(WS_EX_TRANSPARENT));
        assert!(!click_through(WS_EX_LAYERED));
        assert!(!click_through(WINDOW_EX_STYLE(0)));
        assert!(overlay_style(WS_EX_TRANSPARENT | WS_EX_LAYERED));
        assert!(overlay_style(WS_EX_NOACTIVATE));
        assert!(overlay_style(WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST));
        assert!(!overlay_style(WS_EX_TOOLWINDOW | WS_EX_TOPMOST), "some players show a film in one");
        assert!(!overlay_style(WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_APPWINDOW));
        assert!(!overlay_style(WS_EX_TOPMOST));
    }
    #[test]
    fn a_native_switcher_does_not_include_unrelated_shell_flyouts() {
        assert!(switcher_class("MultitaskingViewFrame", || unreachable!()));
        assert!(switcher_class("TaskSwitcherWnd", || unreachable!()));
        assert!(switcher_class(ISLAND, || "MultitaskingViewFrame".into()));
        assert!(!switcher_class(ISLAND, || "Shell_TrayWnd".into()));
        assert!(!switcher_class("Chrome_WidgetWin_1", || unreachable!()));
    }
    #[test]
    fn shell_overlay_identifies_windows_start_and_excludes_desktop_and_apps() {
        // Notifications are no Start, nor is a folder.
        assert!(is_start_host(r"C:\Windows\SystemApps\MicrosoftWindows.Client.CBS_cw5n1h2txyewy\searchhost.exe"));
        assert!(!is_start_host(r"C:\Windows\SystemApps\ShellExperienceHost_cw5n1h2txyewy\ShellExperienceHost.exe") && !is_start_host(r"C:\Windows\explorer.exe"));
        assert!(is_shell_overlay("Windows.UI.Core.CoreWindow", r"C:\Windows\SystemApps\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\StartMenuExperienceHost.exe"));
        assert!(is_shell_overlay("Windows.UI.Core.CoreWindow", r"C:\Windows\SystemApps\MicrosoftWindows.Client.CBS_cw5n1h2txyewy\SearchHost.exe"));
        assert!(is_shell_overlay("Windows.UI.Core.CoreWindow", r"C:\Windows\SystemApps\ShellExperienceHost_cw5n1h2txyewy\ShellExperienceHost.exe"));
        assert!(is_shell_overlay("MultitaskingViewFrame", r"C:\Windows\explorer.exe"));
        assert!(is_shell_overlay("XamlExplorerHostIslandWindow", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("Progman", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("WorkerW", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("CabinetWClass", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("Chrome_WidgetWin_1", r"C:\Program Files\Google\Chrome\Application\chrome.exe"));
        assert!(!is_shell_overlay("GLFW30", r"C:\Program Files\Java\bin\javaw.exe"));
    }
    #[test]
    fn only_lossless_scaling_is_treated_as_a_scaled_game() {
        assert!(is_scaler(r"C:\Lossless Scaling\LosslessScaling.exe"));
        assert!(is_scaler(r"d:\losslessscaling.EXE"));
        assert!(!is_scaler(r"C:\Games\FakeLosslessScaling.exe"));
        assert!(!is_scaler(r"C:\Discord\Discord.exe"));
    }
}
