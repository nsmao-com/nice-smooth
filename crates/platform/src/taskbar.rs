//! Hiding the Windows taskbar, and always being able to bring it back.
//!
//! Before anything is hidden the original state is written to a file. As long as that file
//! exists the taskbar is ours to restore: on exit, by the guard process, or on the next start.
use crate::util::data_dir;
use smooth_core::config::Edge;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn note() -> PathBuf {
    data_dir().join("taskbar.txt")
}

/// Window order can change during the walk, even back to a handle just visited.
fn bar_handles(mut next: impl FnMut(Option<HWND>) -> Option<HWND>) -> Vec<HWND> {
    let mut seen = Vec::new();
    while seen.len() < 128 {
        let Some(h) = next(seen.last().copied()) else { break };
        if seen.contains(&h) {
            break;
        }
        seen.push(h);
    }
    seen
}

/// Explorer's taskbars. The tray host of this app has the same class name and must not be touched.
pub fn explorer_bars() -> Vec<HWND> {
    let mut out = vec![];
    unsafe {
        for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            for h in bar_handles(|after| FindWindowExW(None, after, class, None).ok()) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != GetCurrentProcessId() && crate::util::process_path(pid).is_some_and(|p| p.to_lowercase().ends_with("\\explorer.exe")) {
                    out.push(h);
                }
            }
        }
    }
    out
}

// Commands of Explorer's taskbar. Microsoft does not document the numbers. The official ways look for the first taskbar and may find
// ours, or end in a message that no program can open this.
const RUN: usize = 401;
const SHOW_DESKTOP: usize = 407;

fn command(bar: HWND, id: usize) -> bool {
    unsafe { PostMessageW(Some(bar), WM_COMMAND, WPARAM(id), LPARAM(0)).is_ok() }
}
/// Hide all windows, or bring back those that were hidden. Explorer keeps track of them.
pub fn toggle_desktop() -> bool {
    explorer_bars().first().is_some_and(|b| command(*b, SHOW_DESKTOP))
}

/// Remember only windows we put away, in front-to-back order. The process
/// id guards against recycled handles. App groups use a separate instance.
#[derive(Default)]
pub struct Desktop(Vec<(isize, u32)>);

impl Desktop {
    pub fn toggle(&mut self) -> bool {
        if toggle_desktop() {
            self.0.clear();
            return true;
        }
        if !explorer_bars().is_empty() {
            return false;
        }
        use crate::wins;
        let here: Vec<_> = wins::all()
            .into_iter()
            .filter_map(|window| {
                let h = window.0 as isize;
                if !wins::stays(h) || wins::title(h).is_empty() {
                    return None;
                }
                let pid = wins::pid(window);
                (pid != 0 && pid != unsafe { GetCurrentProcessId() }).then_some(((h, pid), wins::minimized(h)))
            })
            .collect();
        self.0.retain(|&(h, owner)| wins::pid(crate::util::hwnd(h)) == owner);
        self.apply(&here, |(h, owner), hide| {
            let window = crate::util::hwnd(h);
            if wins::pid(window) != owner || !wins::stays(h) {
                return false;
            }
            unsafe { ShowWindowAsync(window, if hide { SW_MINIMIZE } else { SW_RESTORE }).as_bool() }
        })
    }

    pub fn retain_group_windows(&mut self, live: &[(isize, u32)]) {
        self.0.retain(|id| live.contains(id));
    }

    /// None means the ordinary click should bring a single window forward.
    pub fn group(&mut self, windows: &[&crate::wins::Win], hide: bool) -> Option<bool> {
        let here: Vec<_> = windows.iter().filter(|w| !crate::wins::elsewhere(w.hwnd)).map(|w| ((w.hwnd, w.pid), crate::wins::minimized(w.hwnd))).collect();
        self.apply_group(&here, hide, |(h, owner), hide| crate::wins::show_group_member(h, owner, hide))
    }

    fn apply_group(&mut self, here: &[((isize, u32), bool)], hide: bool, show: impl FnMut((isize, u32), bool) -> bool) -> Option<bool> {
        let visible = here.iter().any(|(_, minimized)| !minimized);
        if visible != hide || !hide && !here.iter().any(|(id, _)| self.0.contains(id)) {
            return None;
        }
        if hide {
            // Replace this group's previous snapshot, not another app's.
            self.0.retain(|old| !here.iter().any(|(id, _)| id == old));
        }
        Some(self.apply(here, show))
    }

    fn apply(&mut self, here: &[((isize, u32), bool)], mut show: impl FnMut((isize, u32), bool) -> bool) -> bool {
        let mut ok = true;
        if here.iter().any(|(_, minimized)| !minimized) {
            let mut added = vec![];
            for &(id, minimized) in here {
                if !minimized {
                    self.0.retain(|old| *old != id);
                    if show(id, true) {
                        added.push(id);
                    } else {
                        ok = false;
                    }
                }
            }
            added.append(&mut self.0);
            self.0 = added;
        } else {
            // Restore back to front. Leave other virtual desktops untouched.
            for i in (0..self.0.len()).rev() {
                let id = self.0[i];
                if here.contains(&(id, true)) {
                    if show(id, false) {
                        self.0.remove(i);
                    } else {
                        ok = false;
                    }
                }
            }
        }
        ok
    }
}
/// Close the Start menu of Windows. The same would open it, so only for when it is open.
pub fn close_start() {
    if let Some(b) = explorer_bars().first() {
        let _ = unsafe { PostMessageW(Some(*b), WM_SYSCOMMAND, WPARAM(SC_TASKLIST as usize), LPARAM(0)) };
    }
}
/// Open the Start menu of Windows. A hidden taskbar may be deaf to the command, so the keys come first. Never both: the second
/// would close it again.
pub fn open_start() {
    if !crate::keys::busy() && crate::keys::ctrl_esc() {
        return;
    }
    if let Some(b) = explorer_bars().first() {
        let mut explorer = 0;
        unsafe { GetWindowThreadProcessId(*b, Some(&mut explorer)) };
        let _ = unsafe { AllowSetForegroundWindow(explorer) };
        close_start();
    }
}
/// Open the window that runs a command, and bring it to the front. Waits for it, so not for the interface.
pub fn run_dialog() -> bool {
    let Some(bar) = explorer_bars().first().copied() else { return false };
    let mut explorer = 0;
    unsafe { GetWindowThreadProcessId(bar, Some(&mut explorer)) };
    let dialogs = || {
        let (mut out, mut after) = (vec![], None);
        while let Ok(h) = unsafe { FindWindowExW(None, after, w!("#32770"), None) } {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
            if pid == explorer && unsafe { IsWindowVisible(h) }.as_bool() {
                out.push(h);
            }
            after = Some(h);
        }
        out
    };
    let before = dialogs();
    if !command(bar, RUN) {
        return false;
    }
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(20));
        if let Some(h) = dialogs().into_iter().find(|h| !before.contains(h)) {
            crate::util::foreground(h);
            crate::keyboard::run_input(h);
            return true;
        }
    }
    false
}

fn data(h: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
}
// ABM_GETSTATE ignores lParam. Mark our own bookkeeping reads so they see
// Explorer's real setting even when the tray host already has precedence.
pub(crate) const STATE_QUERY: isize = 0x534D_5354;
fn state() -> u32 {
    let mut d = data(HWND::default());
    d.lParam = LPARAM(STATE_QUERY);
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut d) as u32 }
}

pub(crate) fn replacing() -> bool {
    !RETURNED.load(SeqCst)
}

// A maximised app can have cached the previous edge while Explorer was in
// front. Only ask for a frame recalculation, never change bounds or focus.
fn refresh_frames() {
    let flags = SWP_ASYNCWINDOWPOS | SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE;
    for h in crate::wins::all() {
        unsafe {
            if IsWindowVisible(h).as_bool() && IsZoomed(h).as_bool() && !IsIconic(h).as_bool() {
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, flags);
            }
        }
    }
}

pub(crate) fn tray_in_front() {
    // Queue behind hide even if Explorer did not answer during startup.
    ask(|| {
        if replacing() && !NATIVE_EDGE.load(SeqCst) {
            refresh_frames();
        }
    });
}
fn set_state(state: u32) {
    if let Some(h) = explorer_bars().first() {
        let mut d = data(*h);
        d.lParam = LPARAM(state as isize);
        unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
    }
}

/// Whoever asks Explorer for something waits for its answer, and on some computers that takes very long. So a thread
/// of its own does the asking, one thing after the other, and the interface never stands still for it.
fn ask(what: impl FnOnce() + Send + 'static) {
    type Job = Box<dyn FnOnce() + Send>;
    static ASKER: OnceLock<Sender<Job>> = OnceLock::new();
    let asker = ASKER.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        crate::util::thread("taskbar", move || rx.into_iter().for_each(|job| job()));
        tx
    });
    let _ = asker.send(Box::new(what));
}
/// Wait until all that was asked so far is done, but not for longer than that.
pub fn finish(time: Duration) -> bool {
    let (tx, rx) = channel();
    ask(move || {
        let _ = tx.send(());
    });
    let since = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(()) => return true,
            Err(RecvTimeoutError::Timeout) if since.elapsed() < time => unsafe {
                // Explorer may be waiting for one of our windows itself. This lets them answer, and nothing else.
                let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
            },
            Err(_) => return false,
        }
    }
}

/// Kept on a taskbar that was made clear, so whoever puts it back knows, also another process. The value says what
/// it was like.
const CLEAR: PCWSTR = w!("Smooth.Clear");
const WAS_PLAIN: isize = 1;
const WAS_LAYERED: isize = 2;

/// Out of sight: a window that is entirely see-through also lets the mouse through. To Windows it stays a window that is shown, and it has to.
/// Programs that change the keyboard layout stop working without a taskbar, and Explorer has nothing to show again.
/// Waits for Explorer.
/// Only a newly transparent taskbar needs showing once for keyboard layouts.
fn clear(h: HWND) -> bool {
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let layered = style & WS_EX_LAYERED.0 as isize != 0;
        if GetPropW(h, CLEAR).is_invalid() {
            let was = if layered { WAS_LAYERED } else { WAS_PLAIN };
            // Without the note nobody would make it solid again.
            if SetPropW(h, CLEAR, Some(HANDLE(was as _))).is_err() {
                return false;
            }
        } else if layered && alpha(h) == Some(0) {
            return false;
        }
        if !layered {
            SetWindowLongPtrW(h, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
        }
        if SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA).is_err() {
            solid(h);
            return false;
        }
        is_clear(h)
    }
}
pub(crate) fn is_clear(h: HWND) -> bool {
    alpha(h) == Some(0)
}
/// Every taskbar that can be seen goes: at once, and see-through as soon as Explorer has answered. One that cannot be made so stays hidden.
fn clear_all() {
    clear_bars(&explorer_bars());
}
fn clear_bars(bars: &[HWND]) {
    for &h in bars {
        cover_one(h);
        // Reopening an auto-hidden bar on every pass makes other appbars renegotiate the work area.
        if clear(h) && !unsafe { IsWindowVisible(h) }.as_bool() {
            let _ = unsafe { ShowWindowAsync(h, SW_SHOWNA) };
        }
    }
}
/// Not waiting: if Explorer hangs, the bar must not hang with it.
fn cover_one(h: HWND) -> bool {
    let seen = !is_clear(h) && unsafe { IsWindowVisible(h) }.as_bool();
    if seen {
        let _ = unsafe { ShowWindowAsync(h, SW_HIDE) };
    }
    seen
}
fn alpha(h: HWND) -> Option<u8> {
    let (mut a, mut how) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    unsafe { GetLayeredWindowAttributes(h, None, Some(&mut a), Some(&mut how)) }.ok()?;
    how.contains(LWA_ALPHA).then_some(a)
}
/// Undo `clear`. What can be seen comes first and needs no answer.
fn solid(h: HWND) {
    unsafe {
        let was = GetPropW(h, CLEAR).0 as isize;
        if was == 0 {
            return;
        }
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        if was == WAS_PLAIN {
            SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) & !(WS_EX_LAYERED.0 as isize));
        }
        let _ = RemovePropW(h, CLEAR);
    }
}

/// It is not ours, or is being given back, so nobody may hide it again. A copy that never took it leaves it alone, even
/// if there is a note of another one.
static RETURNED: AtomicBool = AtomicBool::new(true);
static NATIVE_EDGE: AtomicBool = AtomicBool::new(false);

fn edge_state(native: bool) -> u32 {
    if native {
        ABS_ALWAYSONTOP
    } else {
        ABS_AUTOHIDE
    }
}

pub fn hidden() -> bool {
    note().exists()
}
pub fn hide() {
    hide_with_edge(false);
}
pub fn hide_with_edge(native: bool) {
    NATIVE_EDGE.store(native, SeqCst);
    ask(|| {
        let state = (!hidden()).then(state);
        if state.is_some_and(|s| smooth_core::store::write_atomic(&note(), s.to_string().as_bytes()).is_err()) {
            return;
        }
        RETURNED.store(false, SeqCst);
        // Out of sight first: that needs no answer.
        for h in explorer_bars() {
            cover_one(h);
        }
        clear_all();
        set_state(edge_state(NATIVE_EDGE.load(SeqCst)));
        clear_all();
    });
}
/// Reuse the saved pre-takeover state, including when the user has auto-hide
/// enabled in Windows. Only restore that state when returning the taskbar.
pub fn update_edge(native: bool) {
    if NATIVE_EDGE.swap(native, SeqCst) != native {
        cover_again();
    }
}
/// Hide what Explorer has made anew, such as the taskbar of another screen.
pub fn cover() {
    if RETURNED.load(SeqCst) || !hidden() {
        return;
    }
    if explorer_bars().into_iter().filter(|h| cover_one(*h)).count() > 0 {
        check_cover();
    }
}
/// Auto-hide can slide an existing taskbar back without a SHOW event. Never
/// enumerate processes on the pointer thread or queue up behind a slow Explorer.
pub fn check_cover() {
    check_cover_with_space(None);
}

/// Pixels still occupied by Explorer even though its taskbar is transparent.
pub struct Kept {
    pub monitor: isize,
    pub edge: Edge,
    pub pixels: i32,
}

fn kept_depth(screen: RECT, work: RECT, bar: RECT) -> Option<(Edge, i32)> {
    // Exclude vertical bars, and don't paint over another appbar's reservation.
    let width = bar.right.min(screen.right) - bar.left.max(screen.left);
    if width <= bar.bottom - bar.top || bar.bottom <= bar.top {
        return None;
    }
    let (edge, pixels) = if bar.top <= screen.top && bar.bottom < screen.bottom {
        (Edge::Top, bar.bottom.min(work.top) - screen.top)
    } else if bar.bottom >= screen.bottom && bar.top > screen.top {
        (Edge::Bottom, screen.bottom - bar.top.max(work.bottom))
    } else {
        return None;
    };
    (pixels > 0 && pixels * 2 < screen.bottom - screen.top).then_some((edge, pixels))
}

fn kept(h: HWND) -> Option<Kept> {
    if !is_clear(h) {
        return None;
    }
    let mut bar = RECT::default();
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let monitor = unsafe {
        GetWindowRect(h, &mut bar).ok()?;
        let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info).ok().ok()?;
        monitor.0 as isize
    };
    let (edge, pixels) = kept_depth(info.rcMonitor, info.rcWork, bar)?;
    Some(Kept { monitor, edge, pixels })
}

/// Share the cover pass: no extra enumeration or synchronous Explorer calls on the UI thread.
pub fn check_cover_with_space(post: Option<crate::Post<Vec<Kept>>>) {
    static PENDING: AtomicBool = AtomicBool::new(false);
    if RETURNED.load(SeqCst) || PENDING.swap(true, SeqCst) {
        return;
    }
    ask(move || {
        if !RETURNED.load(SeqCst) && hidden() {
            let bars = explorer_bars();
            clear_bars(&bars);
            if let Some(post) = post {
                post(bars.into_iter().filter_map(kept).collect());
            }
        }
        PENDING.store(false, SeqCst);
    });
}
/// After Explorer restarted: its new taskbar knows nothing of the old one.
pub fn cover_again() {
    cover();
    ask(|| {
        if !RETURNED.load(SeqCst) && hidden() {
            clear_all();
            // Being told makes Explorer arrange its taskbars anew, and it may show one of them again over that.
            let wanted = edge_state(NATIVE_EDGE.load(SeqCst));
            if (state() ^ wanted) & ABS_AUTOHIDE != 0 {
                set_state(wanted);
                clear_all();
            }
        }
    });
}
/// Put everything back, without waiting for Explorer longer than that. The guard does what is not done by then.
pub fn give_back(time: Duration) {
    RETURNED.store(true, SeqCst);
    ask(restore);
    if !time.is_zero() {
        finish(time);
    }
}
/// Put everything back. Safe to call at any time, from any process, but it waits for Explorer.
pub fn restore() {
    RETURNED.store(true, SeqCst);
    crate::tray::return_tasks();
    let Ok(t) = std::fs::read_to_string(note()) else { return };
    let bars = explorer_bars();
    if bars.is_empty() {
        // Explorer is not running; it will start with a visible taskbar and the note stays for later.
        return;
    }
    let show = || {
        for h in &bars {
            unsafe {
                let _ = ShowWindowAsync(*h, SW_SHOWNA);
            }
        }
    };
    show();
    bars.iter().for_each(|h| solid(*h));
    let saved = t.trim().parse().unwrap_or(ABS_ALWAYSONTOP);
    set_state(saved);
    // Not before Explorer has answered. If it never does, there still is something for the guard to go by.
    let _ = std::fs::remove_file(note());
    if saved & ABS_AUTOHIDE != 0 {
        refresh_frames();
    }
    // Another copy that is still running may have hidden it in the meantime.
    show();
}

/// A taskbar that hides itself can come back stuck in view, until the pointer passes over it.
/// Called once things have calmed down after `restore`.
pub fn settle() {
    let stuck = || unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        explorer_bars().into_iter().any(|h| {
            let mut r = RECT::default();
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let ok = IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool();
            let s = m.rcMonitor;
            let inside = (r.right.min(s.right) - r.left.max(s.left)).max(0) * (r.bottom.min(s.bottom) - r.top.max(s.top)).max(0);
            // In use, or meant to be there: not stuck.
            ok && inside * 2 > (r.right - r.left) * (r.bottom - r.top) && !PtInRect(&r, p).as_bool()
        })
    };
    let state = state();
    if state & ABS_AUTOHIDE != 0 && !hidden() && stuck() {
        set_state(ABS_ALWAYSONTOP);
        set_state(state);
    }
}

/// The screen-edge rectangle a strip reserves on `m`.
pub fn strip_rect(m: &crate::util::Monitor, top: bool, height: i32) -> RECT {
    let h = height.max(0);
    let (from, to) = if top { (m.y, m.y + h) } else { (m.y + m.h - h, m.y + m.h) };
    RECT { left: m.x, top: from, right: m.x + m.w, bottom: to }
}

/// Whether `work` (`left, top, right, bottom`) still overlaps the reserved edge strip.
pub fn strip_uncovered(work: (i32, i32, i32, i32), m: &crate::util::Monitor, top: bool, height: i32) -> bool {
    if height <= 0 {
        return false;
    }
    if top {
        work.1 < m.y + height
    } else {
        work.3 > m.y + m.h - height
    }
}

/// Current work area of `monitor` as `(left, top, right, bottom)`.
pub fn work_area(monitor: isize) -> Option<(i32, i32, i32, i32)> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(HMONITOR(monitor as _), &mut info).as_bool() }.then(|| {
        let r = info.rcWork;
        (r.left, r.top, r.right, r.bottom)
    })
}

/// Reserves a strip along the screen edge, so maximised windows do not go under the bar.
pub struct Strip {
    hwnd: isize,
}
impl Strip {
    pub fn new(hwnd: isize, message: u32) -> Strip {
        ask(move || {
            let mut d = data(crate::util::hwnd(hwnd));
            d.uCallbackMessage = message;
            unsafe { SHAppBarMessage(ABM_NEW, &mut d) };
        });
        Strip { hwnd }
    }
    pub fn set(&self, m: &crate::util::Monitor, top: bool, height: i32) {
        let rc = strip_rect(m, top, height);
        let edge = if top { ABE_TOP } else { ABE_BOTTOM };
        let hwnd = self.hwnd;
        ask(move || {
            let mut d = data(crate::util::hwnd(hwnd));
            d.uEdge = edge;
            d.rc = rc;
            // No ABM_QUERYPOS: the bar's place is fixed, only the reservation matters.
            unsafe { SHAppBarMessage(ABM_SETPOS, &mut d) };
        });
    }
}
impl Drop for Strip {
    fn drop(&mut self) {
        let h = self.hwnd;
        ask(move || {
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(crate::util::hwnd(h))) };
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_edge_disables_only_the_auto_hide_request() {
        assert_eq!(edge_state(false), ABS_AUTOHIDE);
        assert_eq!(edge_state(true) & ABS_AUTOHIDE, 0);
        assert_eq!(edge_state(true), ABS_ALWAYSONTOP);
    }
    #[test]
    fn transparent_bar_only_counts_where_it_overlaps_the_reserved_edge() {
        let screen = RECT { left: -1920, top: -200, right: 0, bottom: 880 };
        let top = RECT { bottom: -140, ..screen };
        let bottom = RECT { top: 820, ..screen };
        let work = RECT { top: -110, bottom: 836, ..screen };
        assert_eq!(kept_depth(screen, work, top), Some((Edge::Top, 60)));
        assert_eq!(kept_depth(screen, work, bottom), Some((Edge::Bottom, 44)));
        assert_eq!(kept_depth(screen, screen, top), None);
        assert_eq!(kept_depth(screen, RECT { bottom: 820, ..screen }, top), None);
        assert_eq!(kept_depth(screen, work, RECT { right: -1860, ..screen }), None);
        assert_eq!(kept_depth(screen, work, RECT { top: 880, bottom: 940, ..screen }), None);
    }

    #[test]
    fn group_click_only_restores_its_own_minimised_windows() {
        let mut group = Desktop::default();
        let (a, b, c, old, other) = ((1, 10), (2, 20), (3, 30), (4, 40), (5, 50));
        let visible = [(a, false), (old, true), (b, false), (c, false)];
        assert_eq!(group.apply_group(&visible, false, |_, _| panic!()), None);
        assert_eq!(group.apply_group(&visible, true, |id, hide| hide && id != old), Some(true));
        assert_eq!(group.apply_group(&[(other, false)], true, |_, hide| hide), Some(true));
        group.retain_group_windows(&[a, b, (3, 31), old, other]);
        let hidden = [(old, true), ((3, 31), true), (a, true), (b, true)];
        let mut restored = vec![];
        assert_eq!(
            group.apply_group(&hidden, false, |id, hide| {
                restored.push(id);
                !hide
            }),
            Some(true)
        );
        assert_eq!(restored, [b, a]);
        assert_eq!(group.0, [other]);
        assert_eq!(group.apply_group(&hidden, false, |_, _| panic!()), None);
        assert_eq!(group.apply_group(&visible, true, |id, _| id != b), Some(false));
        assert!(!group.0.contains(&b));
    }

    #[test]
    fn without_explorer_only_restore_our_windows_on_this_desktop() {
        let mut desktop = Desktop::default();
        let (a, b, c, old, other) = ((1, 10), (2, 20), (3, 30), (4, 40), (5, 50));
        assert!(desktop.apply(&[(other, false)], |_, hide| hide));
        assert!(desktop.apply(&[(a, false), (old, true), (b, false)], |_, hide| hide));
        assert!(desktop.apply(&[(c, false), (b, true), (a, true)], |_, hide| hide));
        let mut order = vec![];
        assert!(desktop.apply(&[(old, true), (c, true), (a, true), (b, true)], |id, hide| {
            order.push(id);
            !hide
        }));
        assert_eq!(order, [b, a, c]);
        assert_eq!(desktop.0, [other]);
        assert!(!desktop.apply(&[(a, false)], |_, _| false));
        assert_eq!(desktop.0, [other]);
    }

    #[test]
    fn taskbar_walk_stops_on_cycles_and_continuous_replacement() {
        let (a, b) = (crate::util::hwnd(10), crate::util::hwnd(20));
        let found = bar_handles(|last| Some(if last == Some(a) { b } else { a }));
        assert_eq!(found, [a, b]);
        let mut i = 0;
        let found = bar_handles(|_| {
            i += 1;
            Some(crate::util::hwnd(i))
        });
        assert_eq!(found.len(), 128);
    }
    #[test]
    #[ignore = "shows the real desktop twice, run with Smooth replacing the taskbar"]
    fn show_desktop_minimizes_and_restores_a_window() {
        unsafe {
            let h = CreateWindowExW(WS_EX_APPWINDOW, w!("STATIC"), w!("Smooth test"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 80, 80, 240, 100, None, None, None, None).unwrap();
            let settle = || {
                let until = Instant::now() + Duration::from_millis(800);
                while Instant::now() < until {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            };
            settle();
            for minimized in [true, false] {
                assert!(toggle_desktop());
                settle();
                assert_eq!(IsIconic(h).as_bool(), minimized);
            }
            DestroyWindow(h).unwrap();
        }
    }

    #[test]
    fn a_window_made_clear_can_be_put_back() {
        unsafe {
            for ex in [WS_EX_TOOLWINDOW, WS_EX_TOOLWINDOW | WS_EX_LAYERED] {
                let h = CreateWindowExW(ex, w!("STATIC"), None, WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
                let before = GetWindowLongPtrW(h, GWL_EXSTYLE);
                // Twice changes nothing, and does not forget what it was like.
                for first in [true, false] {
                    assert_eq!(clear(h), first);
                    assert_eq!(alpha(h), Some(0));
                }
                // An auto-hide animation may restore opacity or replace the
                // layered style without ever hiding and showing the window.
                SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA).unwrap();
                assert!(clear(h) && is_clear(h));
                SetWindowLongPtrW(h, GWL_EXSTYLE, before & !(WS_EX_LAYERED.0 as isize));
                assert!(clear(h) && is_clear(h));
                solid(h);
                assert_eq!(GetWindowLongPtrW(h, GWL_EXSTYLE), before);
                assert!(alpha(h).is_none_or(|a| a == 255) && GetPropW(h, CLEAR).is_invalid());
                DestroyWindow(h).unwrap();
            }
        }
    }
    #[test]
    fn strip_rect_and_work_area_check_top_and_bottom() {
        let m = crate::util::Monitor { id: 1, name: String::new(), x: -1920, y: 120, w: 1920, h: 1200, scale: 1.0, primary: false };
        let bottom = strip_rect(&m, false, 60);
        assert_eq!((bottom.left, bottom.top, bottom.right, bottom.bottom), (-1920, 1260, 0, 1320));
        let top = strip_rect(&m, true, 60);
        assert_eq!((top.left, top.top, top.right, top.bottom), (-1920, 120, 0, 180));

        // Full monitor work area leaves the strip uncovered.
        assert!(strip_uncovered((-1920, 120, 0, 1320), &m, false, 60));
        assert!(strip_uncovered((-1920, 120, 0, 1320), &m, true, 60));
        // Exact reservation or extra space reserved by another bar is covered.
        assert!(!strip_uncovered((-1920, 120, 0, 1260), &m, false, 60));
        assert!(!strip_uncovered((-1920, 120, 0, 1200), &m, false, 60));
        assert!(!strip_uncovered((-1920, 180, 0, 1320), &m, true, 60));
        assert!(!strip_uncovered((-1920, 220, 0, 1320), &m, true, 60));
        assert!(!strip_uncovered((-1920, 120, 0, 1320), &m, false, 0));
    }
    #[test]
    #[ignore = "opens a window of Windows for a moment"]
    fn the_run_window_comes_to_the_front() {
        assert!(run_dialog());
        std::thread::sleep(Duration::from_millis(200));
        unsafe {
            let h = GetForegroundWindow();
            let mut name = [0; 20];
            let n = GetClassNameW(h, &mut name) as usize;
            assert_eq!(String::from_utf16_lossy(&name[..n]), "#32770");
            PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        }
    }
    #[test]
    fn nobody_waits_for_an_explorer_that_does_not_answer() {
        let (tx, rx) = channel::<()>();
        let (done, order) = channel();
        let first = done.clone();
        ask(move || {
            let _ = rx.recv();
            let _ = first.send(1);
        });
        ask(move || {
            let _ = done.send(2);
        });
        assert!(!finish(Duration::from_millis(30)), "it is still busy, and we go on");
        drop(tx);
        assert!(finish(Duration::from_secs(5)));
        assert_eq!(order.iter().collect::<Vec<_>>(), [1, 2]);
    }
}
