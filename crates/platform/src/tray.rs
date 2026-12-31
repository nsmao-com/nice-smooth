//! Notification-area icons. Programs send them to whatever window is called `Shell_TrayWnd`;
//! this one stands in front of Explorer's, keeps a copy, and passes every message on.
use crate::image::{self, Pixels};
use crate::util::{hwnd, id, text};
use crate::Post;
use smooth_core::config::tray_key;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::UI::Controls::{WM_MOUSEHOVER, WM_MOUSELEAVE};
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Icon {
    pub hwnd: isize,
    pub uid: u32,
    guid: u128,
    /// Window handles, list positions and tooltips can all change during a session.
    pub pin_key: String,
    /// Full path of the callback owner, read at registration rather than on every repaint.
    pub owner_exe: String,
    pub tip: String,
    pub image: Option<std::sync::Arc<Pixels>>,
    pub hidden: bool,
    pub blank: bool,
    /// Restore a blink whose second half never arrived.
    blink: Option<(Instant, Arc<Pixels>)>,
    /// A real HICON was supplied, but its first picture could not be copied.
    missing_picture: bool,
    callback: u32,
    version: u32,
    show_tip: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconId {
    Guid(u128),
    Window(isize, u32),
}

impl Icon {
    fn finish_blink(&mut self, now: Instant) -> bool {
        if self.blink.as_ref().is_some_and(|(end, _)| *end <= now) {
            self.image = self.blink.take().map(|(_, p)| p);
            self.blank = false;
            return true;
        }
        false
    }

    pub fn id(&self) -> IconId {
        if self.guid != 0 {
            IconId::Guid(self.guid)
        } else {
            IconId::Window(self.hwnd, self.uid)
        }
    }

    pub fn available(&self) -> bool {
        !self.hidden && !self.of_windows() && self.image.is_some()
    }

    /// System indicators, including the mic already reported by the privacy monitor.
    pub fn of_windows(&self) -> bool {
        // A third-party icon can share Data1. Check the rest of the GUID in wire order.
        const SHELL: u128 = 0x9C5B_7DB6_1CE4_C182_4229_23E3;
        self.guid >> 32 == SHELL && matches!(self.guid as u32, 0x7820_AE73..=0x7820_AE76 | 0x7820_AE82)
    }

    fn matches(&self, guid: u128, hwnd: isize, uid: u32) -> bool {
        if guid != 0 {
            self.guid == guid
        } else {
            self.guid == 0 && self.hwnd == hwnd && self.uid == uid
        }
    }
}

// An icon number belongs to a callback window, not the entire executable.
// Keep the original key for the first registration. Never renumber survivors
// when another window changes its tooltip, disappears, or comes back.
fn free_pin_key(base: String, others: &[Icon]) -> String {
    let free = |key: &str| !others.iter().any(|i| i.pin_key == key);
    if free(&base) {
        return base;
    }
    let mut n = 2;
    let mut key = format!("slot:{n}:{base}");
    while !free(&key) {
        n += 1;
        key = format!("slot:{n}:{base}");
    }
    key
}

fn pin_key(r: &Request, by_guid: bool, path: &str) -> String {
    if by_guid {
        return format!("guid:{:032x}", r.guid);
    }
    let h = hwnd(r.hwnd);
    if !path.is_empty() {
        return tray_key(&format!("app:{}", crate::util::file_stem(path).to_lowercase()), r.uid);
    }
    // A higher-integrity process may not allow a query for its executable.
    let mut name = [0u16; 256];
    let len = unsafe { GetClassNameW(h, &mut name) };
    tray_key(&format!("class:{}", String::from_utf16_lossy(&name[..len as usize])), r.uid)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Icons(Vec<Icon>),
    /// The small pictures programs put on their taskbar buttons, most often a number.
    Badges(Badges),
    /// How far they are with something, by window.
    Progress(HashMap<isize, Progress>),
    /// An old-style balloon: icon owner, title, text.
    Balloon {
        hwnd: isize,
        title: String,
        body: String,
        /// Unknown when it was there before us.
        icon: Option<Icon>,
    },
}

/// By window.
pub type Badges = HashMap<isize, Arc<Pixels>>;

/// How far a program is, such as with copying files, as it tells its taskbar button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    pub percent: u8,
    pub pace: Pace,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    Going,
    Paused,
    Failed,
}

/// One request to add, change or remove an icon, as it travels between processes.
#[derive(Clone, Debug, PartialEq)]
struct Request {
    what: u32,
    hwnd: isize,
    uid: u32,
    flags: u32,
    callback: u32,
    hicon: isize,
    tip: String,
    state: u32,
    mask: u32,
    info: String,
    version: u32,
    title: String,
    guid: u128,
}
impl Request {
    fn has_balloon(&self) -> bool {
        self.what <= MODIFY && self.flags & NIF_INFO.0 != 0 && !self.info.is_empty() && (self.hwnd != 0 || self.named() != 0)
    }
    /// The GUID, if it says that it names its icon by one.
    fn named(&self) -> u128 {
        if self.flags & NIF_GUID.0 != 0 {
            self.guid
        } else {
            0
        }
    }
}
fn parse(b: &[u8]) -> Option<Request> {
    let u = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    let s = |at: usize, n: usize| b.get(at..at + n * 2).map(|x| text(&x.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())).unwrap_or_default();
    if u(0)? != 0x3475_3423 {
        return None;
    }
    const N: usize = 8;
    Some(Request {
        what: u(4)?,
        // Handles travel as 32 bits and are sign-extended.
        hwnd: u(N + 4)? as i32 as isize,
        uid: u(N + 8)?,
        flags: u(N + 12)?,
        callback: u(N + 16)?,
        hicon: u(N + 20)? as i32 as isize,
        tip: s(N + 24, 128),
        state: u(N + 280).unwrap_or(0),
        mask: u(N + 284).unwrap_or(0),
        info: s(N + 288, 256),
        version: u(N + 800).unwrap_or(0),
        title: s(N + 804, 64),
        guid: b.get(N + 936..N + 952).map_or(0, |x| u128::from_le_bytes(x.try_into().unwrap())),
    })
}

/// An icon and its place on screen.
#[derive(Clone, Copy)]
struct Located {
    hwnd: isize,
    uid: u32,
    id: IconId,
    place: RECT,
}
impl Located {
    fn new(i: &Icon, place: RECT) -> Self {
        Self { hwnd: i.hwnd, uid: i.uid, id: i.id(), place }
    }
}

/// Owners can query before the pointer arrives, or after the grid has closed.
/// Keep physical rectangles only, never the pictures or the changing list indices.
#[derive(Default)]
struct Places {
    hovered: Option<Located>,
    clicked: Option<Located>,
    recent: Vec<Located>,
}

impl Places {
    const LIMIT: usize = 256;

    fn remember(&mut self, item: Located) {
        if let Some(at) = self.recent.iter().position(|old| old.id == item.id) {
            self.recent.remove(at);
        } else if self.recent.len() == Self::LIMIT {
            self.recent.remove(0);
        }
        self.recent.push(item);
    }

    fn forget(&mut self, id: IconId) {
        self.recent.retain(|i| i.id != id);
        self.hovered = self.hovered.filter(|i| i.id != id);
        self.clicked = self.clicked.filter(|i| i.id != id);
    }

    fn find(&self, guid: u128, hwnd: isize, uid: u32) -> Option<&Located> {
        let all = || self.hovered.iter().chain(&self.clicked).chain(self.recent.iter().rev());
        if guid != 0 {
            return all().find(|i| i.id == IconId::Guid(guid));
        }
        // A GUID owner can omit it in a later query. A numbered registration
        // with the same window and number still takes precedence.
        all().find(|i| i.id == IconId::Window(hwnd, uid)).or_else(|| all().find(|i| (i.hwnd, i.uid) == (hwnd, uid)))
    }
}

static PLACES: Mutex<Places> = Mutex::new(Places { hovered: None, clicked: None, recent: vec![] });

pub fn place_icons<'a>(icons: impl Iterator<Item = (&'a Icon, RECT)>) {
    let mut places = PLACES.lock().unwrap();
    for (icon, r) in icons {
        if r.left < r.right && r.top < r.bottom {
            places.remember(Located::new(icon, r));
        }
    }
}

pub fn menu_closed() {
    PLACES.lock().unwrap().clicked = None;
}

pub fn clear_places() {
    *PLACES.lock().unwrap() = Places::default();
}

/// A program asks where its icon is (`Shell_NotifyIconGetRect`), often to put a menu there. It asks
/// twice, for the corner and for the size. Explorer would name a place on its hidden taskbar.
/// Questions about icons we have never seen still go to Explorer.
fn whereabouts(b: &[u8], places: &Places) -> Option<isize> {
    let u = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    if u(0)? != 0x3475_3423 {
        return None;
    }
    let guid = u128::from_le_bytes(b.get(24..40)?.try_into().unwrap());
    let icon = places.find(guid, u(16)? as i32 as isize, u(20)?)?;
    let (x, y) = match u(4)? {
        1 => (icon.place.left, icon.place.top),
        2 => (icon.place.right - icon.place.left, icon.place.bottom - icon.place.top),
        _ => return None,
    };
    Some(((y as i16 as i32) << 16 | x as u16 as i32) as isize)
}

const ADD: u32 = 0;
const MODIFY: u32 = 1;
const DELETE: u32 = 2;
const SETVERSION: u32 = 4;

/// Apply a request. Returns whether the list changed, or `None` if there was no such icon.
fn apply(list: &mut Vec<Icon>, r: &Request, image: impl Fn(isize) -> Option<Pixels>, removed: impl FnOnce(Icon)) -> Option<bool> {
    let guid = r.named();
    // A program may have an icon named by GUID and one by number, with the same number in both. Only when a change fits none
    // of them is it for the one whose GUID was left out this time.
    let same = |i: &Icon| guid == 0 && r.what != ADD && (i.hwnd, i.uid) == (r.hwnd, r.uid);
    let at = list.iter().position(|i| i.matches(guid, r.hwnd, r.uid)).or_else(|| list.iter().position(same));
    match r.what {
        DELETE => at.map(|i| {
            removed(list.remove(i));
            true
        }),
        SETVERSION => at.map(|i| {
            // Clicks are sent from a copy of the list, which has to learn it too.
            std::mem::replace(&mut list[i].version, r.version) != r.version
        }),
        ADD | MODIFY => {
            if r.what == MODIFY && at.is_none() {
                return None;
            }
            let i = at.unwrap_or_else(|| {
                list.push(Icon { hwnd: r.hwnd, uid: r.uid, guid, ..Default::default() });
                list.len() - 1
            });
            let before = list[i].clone();
            let (older, rest) = list.split_at_mut(i);
            let o = &mut rest[0];
            // A program that names its icon by GUID may leave its window out of later requests.
            // Keep the one we know, or the icon is taken for dead and removed.
            if r.hwnd != 0 {
                (o.hwnd, o.uid) = (r.hwnd, r.uid);
            }
            if r.what == ADD || before.hwnd != o.hwnd {
                o.owner_exe = crate::util::process_path(owner_pid(o)).unwrap_or_default();
                if at.is_none() {
                    o.pin_key = free_pin_key(pin_key(r, guid != 0, &o.owner_exe), older);
                }
            }
            if r.flags & NIF_MESSAGE.0 != 0 {
                // Only application messages can serve as icon callbacks. A bad
                // replacement must also disarm the old callback.
                o.callback = if (WM_USER..=0xbfff).contains(&r.callback) { r.callback } else { 0 };
            }
            if r.flags & NIF_TIP.0 != 0 {
                o.tip = r.tip.clone();
            }
            if r.what == ADD || r.flags & (NIF_TIP.0 | NIF_SHOWTIP.0) != 0 {
                o.show_tip = r.flags & NIF_SHOWTIP.0 != 0;
            }
            if r.flags & NIF_ICON.0 != 0 {
                // A chat client may alternate real and empty pictures indefinitely.
                // Dim the last picture instead of leaving a hole in the tray.
                let pixels = (r.hicon != 0).then(|| image(r.hicon)).flatten();
                if r.hicon == 0 || pixels.as_ref().is_some_and(|p| p.bgra.as_chunks::<4>().0.iter().all(|px| px[3] == 0)) {
                    if let Some(p) = o.image.as_mut().filter(|_| !o.blank) {
                        o.blink = Some((Instant::now() + Duration::from_secs(2), p.clone()));
                        o.blank = true;
                        // BGRA is premultiplied: fade colour and alpha together.
                        for ch in &mut Arc::make_mut(p).bgra {
                            *ch = ((*ch as u16 * 3 + 2) / 5) as u8;
                        }
                    }
                } else if let Some(p) = pixels {
                    o.blank = false;
                    o.blink = None;
                    if o.image.as_deref() != Some(&p) {
                        o.image = Some(p.into());
                    }
                }
                o.missing_picture = r.hicon != 0 && o.image.is_none();
            }
            if r.flags & NIF_STATE.0 != 0 && r.mask & NIS_HIDDEN.0 != 0 {
                o.hidden = r.state & NIS_HIDDEN.0 != 0;
            }
            Some(before != list[i] || at.is_none())
        }
        _ => Some(false),
    }
}

/// Some clients remove and add the same icon around a message. Recover
/// its picture and pin slot, never the old callback, version or tooltip.
#[derive(Default)]
struct RecentPictures(Vec<RecentPicture>);

struct RecentPicture {
    until: Instant,
    owner: u32,
    id: IconId,
    picture: Arc<Pixels>,
    pin_key: String,
}

impl RecentPictures {
    fn prune(&mut self, now: Instant) {
        self.0.retain(|i| i.until > now);
    }

    fn remember(&mut self, icon: Icon, pid: u32, now: Instant) {
        if pid == 0 || icon.of_windows() {
            return;
        }
        let key = icon.id();
        let Some(p) = icon.blink.map(|(_, p)| p).or(icon.image) else { return };
        if p.bgra.len() > 256 * 256 * 4 {
            return;
        }
        self.0.retain(|i| (i.owner, i.id) != (pid, key));
        if self.0.len() == 32 {
            self.0.remove(0);
        }
        self.0.push(RecentPicture { until: now + Duration::from_secs(5), owner: pid, id: key, picture: p, pin_key: icon.pin_key });
    }

    fn restore(&mut self, icon: &mut Icon, others: &[Icon], pid: u32, now: Instant) {
        self.prune(now);
        if let Some(at) = self.0.iter().position(|i| (i.owner, i.id) == (pid, icon.id())) {
            let old = self.0.remove(at);
            icon.image.get_or_insert(old.picture);
            if !others.iter().any(|i| i.pin_key == old.pin_key) {
                icon.pin_key = old.pin_key;
            }
        }
    }
}

/// Explorer may have received ADD before us. Later changes can carry the
/// picture and the callback separately. Never keep a borrowed icon handle.
#[derive(Default)]
struct Fragments(Vec<(u32, Icon)>);

impl Fragments {
    fn remove(&mut self, r: &Request) -> Option<(u32, Icon)> {
        let at = self.0.iter().position(|(_, i)| i.matches(r.named(), r.hwnd, r.uid))?;
        Some(self.0.remove(at))
    }

    /// Only for requests Explorer accepted. Do not display an incomplete
    /// entry or let it suppress further attempts to ask the program.
    fn adopt(&mut self, r: &Request, pid: u32, image: impl Fn(isize) -> Option<Pixels>) -> Option<Icon> {
        let previous = self.remove(r);
        if pid == 0 || r.hwnd == 0 || !matches!(r.what, MODIFY | SETVERSION) {
            return None;
        }
        let mut parts = vec![];
        if let Some((owner, i)) = previous {
            if owner == pid && i.hwnd == r.hwnd {
                parts.push(i);
            }
        }
        if parts.is_empty() {
            parts.push(Icon { hwnd: r.hwnd, uid: r.uid, guid: r.named(), ..Default::default() });
        }
        apply(&mut parts, r, image, drop)?;
        let mut icon = parts.pop()?;
        let all = NIF_MESSAGE.0 | NIF_ICON.0;
        let complete = r.what == MODIFY && r.flags & all == all;
        if complete || icon.callback != 0 && icon.image.is_some() {
            icon.owner_exe = crate::util::process_path(pid).unwrap_or_default();
            icon.pin_key = pin_key(r, icon.guid != 0, &icon.owner_exe);
            return Some(icon);
        }
        if icon.image.as_ref().is_none_or(|p| p.bgra.len() <= 256 * 256 * 4) {
            if self.0.len() == 64 {
                self.0.remove(0);
            }
            self.0.push((pid, icon));
        }
        None
    }
}

/// On TaskbarCreated some programs (e.g. Proton VPN) delete their icon before adding it
/// again. The delete can come to us and the add go to Explorer's new window.
#[derive(Default)]
struct Restart {
    bar: isize,
    wait: u8,
    removed: Vec<Removed>,
    displaced: bool,
    refreshed: Option<Instant>,
}
struct Removed {
    guid: u128,
    hwnd: isize,
    uid: u32,
    pid: u32,
}
impl Restart {
    /// A change sent to Explorer while we were behind it never reaches our copy.
    /// Collapse repeated races, but keep the last refresh pending until we win.
    fn recovered(&mut self, behind: bool, front: bool, now: Instant) -> bool {
        self.displaced |= behind;
        if !front || !self.displaced || self.refreshed.is_some_and(|t| now.duration_since(t) < Duration::from_secs(30)) {
            return false;
        }
        self.displaced = false;
        self.refreshed = Some(now);
        true
    }

    fn remember(&mut self, i: &Icon, owner: impl Fn(isize) -> u32) {
        // A delete can precede the first tick of a restart. Ignore ordinary deletes
        // while the taskbar from the last tick is still alive.
        if !i.available() || (self.wait == 0 && owner(self.bar) != 0) {
            return;
        }
        let pid = owner(i.hwnd);
        if pid != 0 && pid != std::process::id() && !self.removed.iter().any(|r| r.pid == pid && r.hwnd == i.hwnd && i.matches(r.guid, r.hwnd, r.uid)) {
            self.removed.push(Removed { guid: i.guid, hwnd: i.hwnd, uid: i.uid, pid });
        }
    }

    /// Once the new taskbar has settled, ask only owners whose icons never came back.
    fn tick(&mut self, bar: isize, in_front: bool, icons: &[Icon], pid: impl Fn(isize) -> u32) -> Vec<isize> {
        if bar != self.bar {
            self.bar = bar;
            self.wait = 2;
            return vec![];
        }
        self.wait = self.wait.saturating_sub(1);
        // Explorer may take longer than two timer ticks to return. A request
        // made before we are in front would go straight back to Explorer.
        self.removed.retain(|r| pid(r.hwnd) == r.pid && !icons.iter().any(|i| i.matches(r.guid, r.hwnd, r.uid)));
        if self.wait > 0 || bar == 0 || !in_front {
            return vec![];
        }
        let mut ask = vec![];
        for r in self.removed.drain(..) {
            if !ask.contains(&r.hwnd) {
                ask.push(r.hwnd);
            }
        }
        ask
    }
}

/// How often each window was asked for its icon. Most programs never had one, so there has to be an end to it. What is new
/// since is asked like any other.
#[derive(Default)]
struct Asked(HashMap<isize, Attempts>);
#[derive(Default)]
struct Attempts {
    owner: u32,
    discovery: u8,
    picture: u8,
}
const TRIES: u8 = 8;
impl Asked {
    /// A new process can inherit an old handle between two passes, but not its retry count.
    fn again(&mut self, w: isize, pid: u32, missing_picture: bool) -> bool {
        if w == 0 || pid == 0 || pid == std::process::id() {
            return false;
        }
        let attempts = self.0.entry(w).or_default();
        if attempts.owner != pid {
            *attempts = Attempts { owner: pid, ..Default::default() };
        }
        // Late registration is progress, even if startup spent every discovery attempt.
        // Never reset the picture allowance on a repeated incomplete ADD.
        let n = if missing_picture { &mut attempts.picture } else { &mut attempts.discovery };
        let more = *n < TRIES;
        *n += more as u8;
        more
    }
    #[cfg(test)]
    fn missing(&mut self, windows: Vec<isize>, icons: &[Icon], pid: impl Fn(isize) -> u32) -> Vec<isize> {
        self.unanswered(Owners { windows, messages: HashSet::new(), shell: None }, icons, pid)
    }
    /// On an explicit refresh or after regaining the tray, include existing icon
    /// owners once, without spending their missing-icon retry budget.
    fn refresh(&mut self, owners: Owners, icons: &[Icon], pid: impl Fn(isize) -> u32) -> Vec<isize> {
        let shell = owners.shell;
        let mut ask = self.unanswered(owners, icons, &pid);
        let mut seen: HashSet<_> = ask.iter().copied().collect();
        // A registration with no picture is still a tray owner. Re-query it on
        // an explicit refresh as well; startup races otherwise leave apps such
        // as Focusrite Notifier invisible until they are restarted.
        for icon in icons.iter().filter(|i| !i.hidden && !i.of_windows() && (i.available() || i.image.is_none())) {
            if icon.hwnd == 0 || !seen.insert(icon.hwnd) {
                continue;
            }
            let owner = pid(icon.hwnd);
            if owner != 0 && owner != std::process::id() && Some(owner) != shell {
                ask.push(icon.hwnd);
            }
        }
        ask
    }
    /// Message-only windows miss broadcasts. Explorer also hosts unrelated
    /// senders: a volume icon is not an answer from the Bluetooth window.
    fn unanswered(&mut self, Owners { mut windows, messages, shell }: Owners, icons: &[Icon], pid: impl Fn(isize) -> u32) -> Vec<isize> {
        // Don't make healthy programs delete and re-add their icons. When only the image
        // failed, ask just the registered window, not every window in its process.
        let known: HashSet<_> = icons.iter().map(|i| pid(i.hwnd)).collect();
        let registered: HashSet<_> = icons.iter().map(|i| i.hwnd).collect();
        // ADD may register just the callback. If the first picture went to
        // Explorer, neither the startup pass nor Refresh would ask again.
        // A blink keeps its image, and explicitly hidden icons stay hidden.
        let retry: HashSet<_> =
            icons.iter().filter(|i| i.image.is_none() && (i.missing_picture || i.callback != 0 || i.version >= 3 && !i.tip.is_empty()) && !i.hidden && !i.of_windows()).map(|i| i.hwnd).collect();
        // An icon can belong to a child window, absent from both top-level enumerations.
        let mut there: HashSet<_> = windows.iter().copied().collect();
        windows.extend(retry.iter().copied().filter(|w| there.insert(*w)));
        self.0.retain(|w, _| there.contains(w));
        windows
            .into_iter()
            .filter(|w| {
                let owner = pid(*w);
                let missed = (messages.contains(w) || Some(owner) == shell) && !registered.contains(w);
                let missing = retry.contains(w);
                (!known.contains(&owner) || missed || missing) && self.again(*w, owner, missing)
            })
            .collect()
    }

    /// Explorer accepted the original ADD. SETVERSION can be the only follow-up
    /// a silent startup sends to our window; it has no picture to adopt.
    fn missed_add(&mut self, r: &Request, accepted: bool, pid: impl Fn(isize) -> u32) -> bool {
        accepted && matches!(r.what, MODIFY | SETVERSION) && self.again(r.hwnd, pid(r.hwnd), false)
    }
}

/// Keep the badge of a window, or take it away. Says whether anything changed.
fn put_badge(all: &mut Badges, window: isize, image: Option<Pixels>) -> bool {
    match image {
        Some(p) if all.get(&window).is_some_and(|old| **old == p) => false,
        Some(p) => {
            all.insert(window, p.into());
            true
        }
        None => all.remove(&window).is_some(),
    }
}

/// Keep what a window says about its progress. Says whether anything changed that can be seen.
fn put_progress(all: &mut HashMap<isize, Progress>, window: isize, m: u32, l: isize) -> bool {
    let was = all.get(&window).copied();
    let now = match (m, TBPFLAG(l as i32)) {
        // A number alone starts it, too.
        (DONE, _) => Some(Progress { percent: (l.clamp(0, WHOLE) * 100 / WHOLE) as u8, pace: was.map_or(Pace::Going, |p| p.pace) }),
        (_, TBPF_NORMAL) => Some(Progress { percent: was.map_or(0, |p| p.percent), pace: Pace::Going }),
        (_, TBPF_PAUSED) => Some(Progress { percent: was.map_or(100, |p| p.percent), pace: Pace::Paused }),
        (_, TBPF_ERROR) => Some(Progress { percent: was.map_or(100, |p| p.percent), pace: Pace::Failed }),
        // Finished, or at work without knowing for how long.
        _ => None,
    };
    match now {
        Some(p) => all.insert(window, p),
        None => all.remove(&window),
    };
    was != now
}

struct Host {
    icons: Vec<Icon>,
    pictures: RecentPictures,
    fragments: Fragments,
    badges: Badges,
    progress: HashMap<isize, Progress>,
    post: Post<Event>,
    restart: Restart,
    asked: Asked,
    /// How many of `CALLS` are over.
    calls: usize,
}
thread_local!(static HOST: RefCell<Option<Host>> = const { RefCell::new(None) });
static WINDOW: AtomicIsize = AtomicIsize::new(0);

fn explorer() -> Option<HWND> {
    crate::taskbar::explorer_bars().into_iter().next()
}
/// Explorer sends this to whichever window is called `Shell_TrayWnd` while it starts its taskbar.
/// Forwarded with `SendMessage`, Explorer runs the startup inside our synchronous send and
/// aborts; posted, Explorer handles it in its own loop, as it expects.
const START_TASKBAR: u32 = 0x574;
fn forward(m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(h) = explorer() else { return LRESULT(0) };
    if m == START_TASKBAR {
        let _ = unsafe { PostMessageW(Some(h), m, w, l) };
        return LRESULT(0);
    }
    pass(h, m, w, l)
}
fn pass(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let mut out = 0usize;
    unsafe {
        SendMessageTimeoutW(h, m, w, l, SMTO_ABORTIFHUNG | SMTO_NOTIMEOUTIFNOTHUNG, 1500, Some(&mut out));
    }
    LRESULT(out as isize)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AppBarDataV2 {
    size: u32,
    hwnd: u32,
    callback: u32,
    edge: u32,
    rect: RECT,
    param: i64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AppBarMsg {
    data: AppBarDataV2,
    message: u32,
    _pad0: u32,
    shared: i64,
    source_pid: u32,
    _pad1: u32,
}

type FarProc = unsafe extern "system" fn() -> isize;
type ShAllocSharedFn = unsafe extern "system" fn(*const c_void, u32, u32) -> *mut c_void;
type ShLockSharedFn = unsafe extern "system" fn(*mut c_void, u32) -> *mut c_void;
type ShUnlockSharedFn = unsafe extern "system" fn(*mut c_void) -> BOOL;
type ShFreeSharedFn = unsafe extern "system" fn(*mut c_void, u32) -> BOOL;

struct ShShared {
    alloc: ShAllocSharedFn,
    lock: ShLockSharedFn,
    unlock: ShUnlockSharedFn,
    free: ShFreeSharedFn,
}

fn sh_shared() -> Option<&'static ShShared> {
    static API: OnceLock<Option<ShShared>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let m = LoadLibraryExW(w!("shlwapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let alloc = std::mem::transmute::<FarProc, ShAllocSharedFn>(GetProcAddress(m, s!("SHAllocShared"))?);
        let lock = std::mem::transmute::<FarProc, ShLockSharedFn>(GetProcAddress(m, s!("SHLockShared"))?);
        let unlock = std::mem::transmute::<FarProc, ShUnlockSharedFn>(GetProcAddress(m, s!("SHUnlockShared"))?);
        let free = std::mem::transmute::<FarProc, ShFreeSharedFn>(GetProcAddress(m, s!("SHFreeShared"))?);
        Some(ShShared { alloc, lock, unlock, free })
    })
    .as_ref()
}

fn appbar_needs_remarshal(cb_data: u32, msg: &AppBarMsg) -> bool {
    cb_data as usize == size_of::<AppBarMsg>() && msg.data.size as usize == size_of::<AppBarDataV2>() && msg.shared != 0 && msg.source_pid != 0
}

// Explorer is transparent while replaced. A window leaving a reveal strip for
// it would show two pixels of the desktop, even with no reserved work area.
fn edge_reply(msg: &AppBarMsg, answer: LRESULT, replacing: bool, bars: impl Fn() -> Vec<HWND>) -> LRESULT {
    if !replacing || answer.0 == 0 || msg.data.size as usize != size_of::<AppBarDataV2>() {
        return answer;
    }
    match msg.message {
        ABM_GETSTATE if msg.data.param != crate::taskbar::STATE_QUERY as i64 => LRESULT(answer.0 & !(ABS_AUTOHIDE as isize)),
        // A returned HWND may be truncated to 32 bits. Preserve third-party appbars.
        ABM_GETAUTOHIDEBAR | ABM_GETAUTOHIDEBAREX if bars().iter().any(|h| id(*h) as u32 == answer.0 as u32) => LRESULT(0),
        _ => answer,
    }
}

/// `SHAppBarMessage` allocates its shared `APPBARDATA` block for whichever process owns the
/// topmost `Shell_TrayWnd` (us). Re-allocate it for Explorer's process before forwarding so
/// in-process, elevated, and third-party AppBar calls (`ABM_QUERYPOS`, `ABM_SETPOS`, etc.) all
/// succeed and receive Explorer's updated rectangle back.
unsafe fn forward_appbar(w: WPARAM, c: &COPYDATASTRUCT) -> LRESULT {
    if c.lpData.is_null() || c.cbData as usize != size_of::<AppBarMsg>() {
        return forward(WM_COPYDATA, w, LPARAM(c as *const _ as isize));
    }
    let msg = unsafe { std::ptr::read_unaligned(c.lpData as *const AppBarMsg) };
    let reply = unsafe { relay_appbar(w, c, msg) };
    edge_reply(&msg, reply, crate::taskbar::replacing(), crate::taskbar::explorer_bars)
}
unsafe fn relay_appbar(w: WPARAM, c: &COPYDATASTRUCT, mut msg: AppBarMsg) -> LRESULT {
    let raw = || forward(WM_COPYDATA, w, LPARAM(c as *const _ as isize));
    if !appbar_needs_remarshal(c.cbData, &msg) {
        return raw();
    }
    let (Some(eh), Some(sh)) = (explorer(), sh_shared()) else {
        return raw();
    };
    let mut explorer_pid = 0u32;
    unsafe { GetWindowThreadProcessId(eh, Some(&mut explorer_pid)) };
    if explorer_pid == 0 {
        return raw();
    }
    let old = unsafe { (sh.lock)(msg.shared as *mut c_void, msg.source_pid) };
    if old.is_null() {
        return raw();
    }
    let new_h = unsafe { (sh.alloc)(old, size_of::<AppBarDataV2>() as u32, explorer_pid) };
    if new_h.is_null() {
        unsafe {
            let _ = (sh.unlock)(old);
        }
        return raw();
    }
    msg.shared = new_h as isize as i64;
    msg.source_pid = explorer_pid;
    let fwd = COPYDATASTRUCT { dwData: c.dwData, cbData: size_of::<AppBarMsg>() as u32, lpData: &mut msg as *mut _ as *mut c_void };
    let mut out = 0usize;
    let sent = unsafe { SendMessageTimeoutW(eh, WM_COPYDATA, w, LPARAM(&fwd as *const _ as isize), SMTO_ABORTIFHUNG | SMTO_NOTIMEOUTIFNOTHUNG, 1500, Some(&mut out)) };
    if sent.0 != 0 {
        let back = unsafe { (sh.lock)(new_h, explorer_pid) };
        if !back.is_null() {
            unsafe {
                std::ptr::copy_nonoverlapping(back as *const u8, old as *mut u8, size_of::<AppBarDataV2>());
                let _ = (sh.unlock)(back);
            }
        }
    }
    unsafe {
        let _ = (sh.free)(new_h, explorer_pid);
        let _ = (sh.unlock)(old);
    }
    LRESULT(out as isize)
}

/// Programs look on the first taskbar for the window that keeps the list of tasks. Without it `ITaskbarList` refuses to
/// work at all, which some programs do not survive.
const TASKS: PCWSTR = w!("TaskbandHWND");
/// Where the one of Explorer is noted on its taskbar while ours takes its place.
const REAL: PCWSTR = w!("Smooth.Tasks");
/// The class of ours, and the window itself.
const OURS: &str = "SmoothTasks";
static LIST: AtomicIsize = AtomicIsize::new(0);
/// `ITaskbarList3::SetOverlayIcon`: a window and its icon. Like the icons themselves, not documented.
const OVERLAY: u32 = WM_USER + 79;
/// How far it is, out of `WHOLE`, and how it is going (`SetProgressValue`, `SetProgressState`).
const DONE: u32 = WM_USER + 64;
const PACE: u32 = WM_USER + 65;
const WHOLE: isize = 65534;

/// A list of tasks that is there and not ours, nor that of a copy before.
unsafe fn foreign(h: HANDLE) -> Option<HWND> {
    let h = HWND(h.0);
    (unsafe { IsWindow(Some(h)) }.as_bool() && crate::wins::class(h) != OURS).then_some(h)
}
unsafe fn noted(bar: HWND) -> Option<HWND> {
    unsafe { foreign(GetPropW(bar, REAL)) }
}
/// Explorer's own list of tasks. It has a new one whenever it starts again.
fn real_tasks() -> Option<HWND> {
    thread_local!(static KNOWN: Cell<isize> = const { Cell::new(0) });
    let known = hwnd(KNOWN.get());
    unsafe {
        if IsWindow(Some(known)).as_bool() {
            return Some(known);
        }
        let bar = explorer()?;
        let real = noted(bar).or_else(|| foreign(GetPropW(bar, TASKS)))?;
        KNOWN.set(id(real));
        Some(real)
    }
}
/// Explorer can lift its taskbar to where no other program may follow, and then it is the first one that programs find.
/// So it names our list of tasks as well. What it had is noted beside it, for whoever has to put it back.
unsafe fn stand_in(ours: isize) {
    unsafe {
        let Some(bar) = explorer().filter(|_| ours != 0) else { return };
        let now = GetPropW(bar, TASKS);
        if now.0 as isize == ours {
            return;
        }
        if let Some(real) = foreign(now) {
            let _ = SetPropW(bar, REAL, Some(HANDLE(real.0)));
        }
        if noted(bar).is_some() {
            let _ = SetPropW(bar, TASKS, Some(HANDLE(ours as _)));
        }
    }
}
/// Give Explorer its own list of tasks back. Safe to call at any time, from any process.
pub fn return_tasks() {
    unsafe {
        let Some(bar) = explorer() else { return };
        if let Some(real) = noted(bar).filter(|_| foreign(GetPropW(bar, TASKS)).is_none()) {
            let _ = SetPropW(bar, TASKS, Some(HANDLE(real.0)));
        }
        let _ = RemovePropW(bar, REAL);
    }
}

/// Stands in for Explorer's list of tasks: looks at the badges and passes everything on, so Explorer has them too.
unsafe extern "system" fn tasks_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m < WM_USER {
        return unsafe { DefWindowProcW(h, m, w, l) };
    }
    if let DONE | PACE = m {
        progress(|all| put_progress(all, w.0 as isize, m, l.0));
    }
    if m == OVERLAY {
        // The icon belongs to the program and may be gone once it has its answer.
        // An app need not resend this when the badge preference changes.
        // Remember its latest overlay; the shell applies the display policy.
        let image = if l.0 != 0 { image::from_hicon(HICON(l.0 as _)) } else { None };
        badges(|all| put_badge(all, w.0 as isize, image));
    }
    real_tasks().map_or(LRESULT(0), |real| pass(real, m, w, l))
}
/// Keep the UI snapshot in sync even when a window closes without reporting completion.
fn progress(change: impl FnOnce(&mut HashMap<isize, Progress>) -> bool) {
    let news = HOST.with_borrow_mut(|host| {
        let host = host.as_mut()?;
        change(&mut host.progress).then(|| (host.post.clone(), host.progress.clone()))
    });
    if let Some((post, all)) = news {
        post(Event::Progress(all));
    }
}
/// Change them, and tell if anything did.
fn badges(change: impl FnOnce(&mut Badges) -> bool) {
    let news = HOST.with_borrow_mut(|host| {
        let host = host.as_mut()?;
        change(&mut host.badges).then(|| (host.post.clone(), host.badges.clone()))
    });
    if let Some((post, all)) = news {
        post(Event::Badges(all));
    }
}
/// "Show badges on taskbar apps" in the settings of Windows.
pub fn badges_wanted() -> bool {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    crate::util::reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "TaskbarBadges") != Some(0)
}

const RAISE: usize = 1;
const CALL: usize = 2;
const LOOK: usize = 3;
/// Not every program hears the first call, above all while Windows is still starting. Seconds between the ones after it.
const CALLS: [u32; 3] = [3, 12, 40];

/// Windows of other programs that may have an icon. Many keep it in a window that only takes messages, which no broadcast
/// reaches. Exclude Explorer's taskbars, not its other windows.
struct Owners {
    windows: Vec<isize>,
    messages: HashSet<isize>,
    shell: Option<u32>,
}
fn owners() -> Owners {
    let mut all = crate::wins::all();
    let mut messages = HashSet::new();
    let mut last = None;
    while let Ok(h) = unsafe { FindWindowExW(Some(HWND_MESSAGE), last, None, None) } {
        if !messages.insert(id(h)) {
            break;
        }
        all.push(h);
        last = Some(h);
        // The order can change while we walk through it.
        if all.len() > 20_000 {
            break;
        }
    }
    let bars = crate::taskbar::explorer_bars();
    let shell = bars.first().copied().map(crate::wins::pid);
    let windows = all.into_iter().filter(|h| !bars.contains(h)).map(id).collect();
    Owners { windows, messages, shell }
}
/// Ask programs to add their icon again. Posted, so one that hangs cannot hold us up.
fn call(owners: Vec<isize>) {
    let created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    for w in owners {
        let _ = unsafe { PostMessageW(Some(hwnd(w)), created, WPARAM(0), LPARAM(0)) };
    }
}

/// One user-requested pass, separate from the automatic startup retry budget.
pub fn refresh(icons: Vec<Icon>) -> bool {
    let host = WINDOW.load(Relaxed);
    if host == 0 {
        return false;
    }
    crate::util::thread("tray-refresh", move || {
        let ask = Asked::default().refresh(owners(), &icons, window_pid);
        if WINDOW.load(Relaxed) == host {
            call(ask);
        }
    });
    true
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_COPYDATA if l.0 == 0 => LRESULT(0),
            WM_COPYDATA => {
                let c = &*(l.0 as *const COPYDATASTRUCT);
                if c.dwData == 3 && !c.lpData.is_null() {
                    let bytes = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize);
                    if let Some(at) = whereabouts(bytes, &PLACES.lock().unwrap()) {
                        return LRESULT(at);
                    }
                }
                let through = if c.dwData == 0 { forward_appbar(w, c) } else { forward(m, w, l) };
                if c.dwData != 1 || c.lpData.is_null() {
                    return through;
                }
                let bytes = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize);
                let Some(r) = parse(bytes) else { return through };
                let mut ok = through;
                let mut events = vec![];
                let mut ask = vec![];
                HOST.with_borrow_mut(|host| {
                    let Some(host) = host else { return };
                    let image = |i| image::from_hicon(HICON(i as _));
                    if matches!(r.what, ADD | DELETE) {
                        host.fragments.remove(&r);
                    }
                    let previous_len = host.icons.len();
                    match apply(&mut host.icons, &r, image, |i| {
                        PLACES.lock().unwrap().forget(i.id());
                        host.restart.remember(&i, window_pid);
                        let pid = window_pid(i.hwnd);
                        host.pictures.remember(i, pid, Instant::now());
                    }) {
                        Some(changed) => {
                            ok = LRESULT(1);
                            if changed {
                                if host.icons.len() > previous_len && !host.pictures.0.is_empty() {
                                    if let Some((icon, others)) = host.icons.split_last_mut() {
                                        host.pictures.restore(icon, others, window_pid(icon.hwnd), Instant::now());
                                    }
                                }
                                events.push((host.post.clone(), Event::Icons(host.icons.clone())));
                            }
                        }
                        // Explorer knows this icon, so it is a real one that we missed. Its program hears that there is none, and
                        // may add it in the proper way, with all we cannot learn from a change.
                        None => {
                            let mut adopted = false;
                            if matches!(r.what, MODIFY | SETVERSION) && through.0 != 0 {
                                let pid = window_pid(r.hwnd);
                                if let Some(mut icon) = host.fragments.adopt(&r, pid, image) {
                                    icon.pin_key = free_pin_key(icon.pin_key, &host.icons);
                                    host.pictures.restore(&mut icon, &host.icons, pid, Instant::now());
                                    adopted = icon.image.is_some() && icon.callback != 0;
                                    host.icons.push(icon);
                                    events.push((host.post.clone(), Event::Icons(host.icons.clone())));
                                }
                                if !adopted && r.what == MODIFY {
                                    ok = LRESULT(0);
                                }
                            }
                            if !adopted && host.asked.missed_add(&r, through.0 != 0, window_pid) {
                                ask.push(r.hwnd);
                            }
                        }
                    }
                    if r.has_balloon() {
                        let icon = host.icons.iter().find(|i| i.matches(r.named(), r.hwnd, r.uid)).cloned();
                        // Without a window, it is the one that came with the icon.
                        let hwnd = if r.hwnd != 0 { r.hwnd } else { icon.as_ref().map_or(0, |i| i.hwnd) };
                        events.push((host.post.clone(), Event::Balloon { hwnd, title: r.title.clone(), body: r.info.clone(), icon }));
                    }
                });
                for (p, e) in events {
                    p(e);
                }
                call(ask);
                ok
            }
            WM_TIMER if w.0 == CALL => {
                let windows = owners();
                let ask = HOST.with_borrow_mut(|host| {
                    let host = host.as_mut()?;
                    host.calls += 1;
                    let _ = match CALLS.get(host.calls) {
                        Some(s) => SetTimer(Some(h), CALL, s * 1000, None) != 0,
                        None => KillTimer(Some(h), CALL).is_ok(),
                    };
                    Some(host.asked.unanswered(windows, &host.icons, window_pid))
                });
                call(ask.unwrap_or_default());
                LRESULT(0)
            }
            WM_TIMER if w.0 == LOOK => {
                let windows = owners();
                let ask = HOST.with_borrow_mut(|host| host.as_mut().map(|host| host.asked.unanswered(windows, &host.icons, window_pid)).unwrap_or_default());
                call(ask);
                LRESULT(0)
            }
            WM_TIMER => {
                let bar = explorer().map_or(0, id);
                // A new Explorer has a new list.
                stand_in(LIST.load(Relaxed));
                badges(|all| {
                    let n = all.len();
                    all.retain(|w, _| crate::wins::exists(*w));
                    n != all.len()
                });
                progress(|all| {
                    let n = all.len();
                    all.retain(|w, _| crate::wins::exists(*w));
                    n != all.len()
                });
                // Explorer raises its own window now and then; whoever is in front gets the icons.
                let mut first = FindWindowW(w!("Shell_TrayWnd"), None).ok();
                let behind = first.is_some_and(|f| f != h);
                if behind {
                    let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    first = FindWindowW(w!("Shell_TrayWnd"), None).ok();
                }
                let mut ask = vec![];
                let dead = HOST.with_borrow_mut(|host| {
                    let host = host.as_mut()?;
                    let n = host.icons.len();
                    host.icons.retain(|i| {
                        let live = IsWindow(Some(hwnd(i.hwnd))).as_bool();
                        if !live {
                            PLACES.lock().unwrap().forget(i.id());
                        }
                        live
                    });
                    if bar != host.restart.bar {
                        host.asked = Asked::default();
                        host.fragments.0.clear();
                    } else {
                        host.fragments.0.retain(|(pid, i)| window_pid(i.hwnd) == *pid);
                    }
                    ask = host.restart.tick(bar, first == Some(h), &host.icons, window_pid);
                    let now = Instant::now();
                    if host.restart.recovered(behind, first == Some(h), now) {
                        crate::taskbar::tray_in_front();
                        let more = host.asked.refresh(owners(), &host.icons, window_pid);
                        ask.extend(more.into_iter().filter(|w| !ask.contains(w)).collect::<Vec<_>>());
                    }
                    host.pictures.prune(now);
                    let mut changed = n != host.icons.len();
                    for icon in &mut host.icons {
                        changed |= icon.finish_blink(now);
                    }
                    changed.then(|| (host.post.clone(), host.icons.clone()))
                });
                if let Some((p, i)) = dead {
                    p(Event::Icons(i));
                }
                call(ask);
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            WM_DESTROY => {
                return_tasks();
                let _ = RemovePropW(h, TASKS);
                PostQuitMessage(0);
                LRESULT(0)
            }
            // Everything else that programs ask of the taskbar goes to the real one.
            _ if m >= WM_USER => forward(m, w, l),
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

/// Start collecting icons. Programs are asked to send theirs again.
pub fn start(post: Post<Event>) {
    if WINDOW.load(Relaxed) != 0 {
        return;
    }
    crate::util::thread("tray", move || unsafe {
        let Ok(hi) = GetModuleHandleW(None) else { return };
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: w!("Shell_TrayWnd"), ..Default::default() };
        RegisterClassW(&wc);
        HOST.set(Some(Host {
            icons: vec![],
            pictures: RecentPictures::default(),
            fragments: Fragments::default(),
            badges: Badges::new(),
            progress: HashMap::new(),
            post,
            restart: Restart::default(),
            asked: Asked::default(),
            calls: 0,
        }));
        let Ok(h) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Shell_TrayWnd"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None) else { return };
        // Programs look for the notification area inside.
        let _ = CreateWindowExW(Default::default(), w!("Static"), None, WS_CHILD, 0, 0, 0, 0, Some(h), None, Some(hi.into()), None);
        // Programs running as administrator are allowed to talk to us, and so are the ones below. If it is us who run as
        // administrator, the one below is Explorer, with what it tells its own taskbar.
        let open = |h| {
            for m in [WM_COPYDATA].into_iter().chain(WM_USER..WM_USER + 1024) {
                let _ = ChangeWindowMessageFilterEx(h, m, MSGFLT_ALLOW, None);
            }
        };
        open(h);
        let class = HSTRING::from(OURS);
        let wc = WNDCLASSW { lpfnWndProc: Some(tasks_proc), hInstance: hi.into(), lpszClassName: PCWSTR(class.as_ptr()), ..Default::default() };
        RegisterClassW(&wc);
        let tasks = CreateWindowExW(Default::default(), &class, None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hi.into()), None).ok();
        if let Some(t) = tasks {
            open(t);
            LIST.store(id(t), Relaxed);
            stand_in(id(t));
        }
        if let Some(t) = tasks.or_else(real_tasks) {
            let _ = SetPropW(h, TASKS, Some(HANDLE(t.0)));
        }
        let bar = explorer().map_or(0, id);
        HOST.with_borrow_mut(|host| {
            if let Some(host) = host {
                host.restart.bar = bar;
            }
        });
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        WINDOW.store(id(h), Relaxed);
        crate::taskbar::tray_in_front();
        SetTimer(Some(h), RAISE, 2000, None);
        let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
        // And for their badges. Some set them again when they hear of a new button, others wait until theirs changes.
        let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarButtonCreated")), WPARAM(0), LPARAM(0));
        SetTimer(Some(h), CALL, CALLS[0] * 1000, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        if let Some(t) = tasks {
            LIST.store(0, Relaxed);
            let _ = DestroyWindow(t);
        }
        let _ = UnregisterClassW(&class, Some(hi.into()));
        clear_places();
        WINDOW.store(0, Relaxed);
        let _ = UnregisterClassW(w!("Shell_TrayWnd"), Some(hi.into()));
    });
}
pub fn stop() {
    let h = WINDOW.load(Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        for _ in 0..100 {
            if WINDOW.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

/// Re-request icons that were unavailable during startup when the user opens
/// a tray panel, without resetting the normal retry budget.
pub fn ask_again() {
    let h = WINDOW.load(Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(hwnd(h)), WM_TIMER, WPARAM(LOOK), LPARAM(0));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Click {
    Left,
    /// The second click; the first was already sent.
    Double,
    Right,
    Middle,
}

/// How the icon's owner is told what happened to it, which depends on the version it asked for.
fn wording(i: &Icon, msg: u32, x: i32, y: i32) -> (WPARAM, LPARAM) {
    if i.version >= 4 {
        (WPARAM(((y as u16 as usize) << 16) | x as u16 as usize), LPARAM(((i.uid << 16) | msg) as isize))
    } else {
        (WPARAM(i.uid as usize), LPARAM(msg as isize))
    }
}
fn tell(i: &Icon, msg: u32, x: i32, y: i32) {
    let (w, l) = wording(i, msg, x, y);
    // Legacy callbacks carry an id instead of a point. Queue the whole sequence
    // so GetMessagePos sees this event rather than the owner's previous input.
    if i.version < 4 {
        let _ = unsafe { PostMessageW(Some(hwnd(i.hwnd)), i.callback, w, l) };
    } else {
        let _ = unsafe { SendNotifyMessageW(hwnd(i.hwnd), i.callback, w, l) };
    }
}
pub fn reachable(i: &Icon) -> bool {
    i.callback != 0 && crate::wins::exists(i.hwnd)
}
/// Tell the icon's owner that its message was clicked. False if there is nobody to tell.
pub fn balloon_clicked(i: &Icon) -> bool {
    let there = reachable(i);
    if there {
        let (x, y) = crate::util::cursor();
        let _ = unsafe { AllowSetForegroundWindow(owner_pid(i)) };
        tell(i, NIN_BALLOONUSERCLICK, x, y);
    }
    there
}

/// The icon under the pointer. Some programs show more than a tooltip then, and look only at that moment how things are.
#[derive(Default)]
pub struct Hover {
    /// With the place of the pointer, and whether it has rested there.
    over: Option<(Icon, (i32, i32), bool)>,
}
impl Hover {
    /// A repaint may put a new owner under an unmoving pointer. Text and
    /// picture updates alone must not restart a live popup's hover timer.
    pub fn changed(&self, next: Option<&Icon>) -> bool {
        let key = |i: &Icon| (i.hwnd, i.uid, i.guid, i.callback, i.version, i.show_tip);
        self.over.as_ref().is_some_and(|(old, ..)| next.map(key) != Some(key(old)))
    }

    pub fn to(&mut self, i: &Icon, x: i32, y: i32, place: RECT) {
        if self.over.is_none() || self.changed(Some(i)) {
            self.end();
            if !reachable(i) {
                return;
            }
            self.over = Some((i.clone(), (i32::MIN, 0), false));
        }
        let Some((_, at, _)) = &mut self.over else { return };
        // Known before the owner hears of the pointer, since it may ask at once.
        {
            let mut places = PLACES.lock().unwrap();
            let here = Located::new(i, place);
            places.hovered = Some(here);
            places.remember(here);
        }
        if std::mem::replace(at, (x, y)) != (x, y) {
            tell(i, WM_MOUSEMOVE, x, y);
        }
    }
    /// Version 4 owners supply their own popup unless they request NIF_SHOWTIP.
    /// Return whether the shell should leave the text bubble out.
    pub fn rest(&mut self) -> bool {
        if let Some((i, (x, y), rested @ false)) = &mut self.over {
            *rested = true;
            tell(i, WM_MOUSEHOVER, *x, *y);
            if i.version >= 4 && !i.show_tip {
                tell(i, NIN_POPUPOPEN, *x, *y);
            }
        }
        self.over.as_ref().is_some_and(|(i, ..)| i.version >= 4 && !i.show_tip && reachable(i))
    }
    pub fn end(&mut self) {
        let Some((i, (x, y), rested)) = self.over.take() else { return };
        PLACES.lock().unwrap().hovered = None;
        tell(&i, WM_MOUSELEAVE, x, y);
        if rested && i.version >= 4 && !i.show_tip {
            tell(&i, NIN_POPUPCLOSE, x, y);
        }
    }
}

/// Tell the icon's owner it was clicked at a point on screen. `place`: where the icon itself is.
pub fn click(i: &Icon, c: Click, x: i32, y: i32, place: RECT) {
    unsafe {
        if !reachable(i) {
            return;
        }
        {
            let mut places = PLACES.lock().unwrap();
            let here = Located::new(i, place);
            places.clicked = Some(here);
            places.remember(here);
        }
        let _ = AllowSetForegroundWindow(owner_pid(i));
        let send = |msg| tell(i, msg, x, y);
        send(WM_MOUSEMOVE);
        match c {
            Click::Left => {
                send(WM_LBUTTONDOWN);
                send(WM_LBUTTONUP);
                if i.version >= 3 {
                    send(NIN_SELECT);
                }
            }
            Click::Double => {
                send(WM_LBUTTONDBLCLK);
                send(WM_LBUTTONUP);
            }
            Click::Right => {
                send(WM_RBUTTONDOWN);
                send(WM_RBUTTONUP);
                if i.version >= 3 {
                    send(WM_CONTEXTMENU);
                }
            }
            Click::Middle => {
                send(WM_MBUTTONDOWN);
                send(WM_MBUTTONUP);
            }
        }
    }
}
pub fn window_pid(w: isize) -> u32 {
    crate::wins::pid(hwnd(w))
}
pub fn owner_pid(i: &Icon) -> u32 {
    window_pid(i.hwnd)
}
pub fn double_click_time() -> std::time::Duration {
    std::time::Duration::from_millis(unsafe { GetDoubleClickTime() } as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wire(what: u32, uid: u32, flags: u32, tip: &str) -> Vec<u8> {
        let mut b = vec![0u8; 8 + 956];
        let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0, 0x3475_3423);
        put(4, what);
        put(8 + 4, 0xFFFF_FF00);
        put(8 + 8, uid);
        put(8 + 12, flags);
        put(8 + 16, 1234);
        for (i, u) in tip.encode_utf16().enumerate() {
            b[8 + 24 + i * 2..][..2].copy_from_slice(&u.to_le_bytes());
        }
        b
    }
    #[test]
    fn malformed_tray_data_does_not_install_a_system_callback() {
        assert_eq!(unsafe { proc(HWND::default(), WM_COPYDATA, WPARAM(0), LPARAM(0)) }, LRESULT(0));
        let mut icons = vec![];
        let mut request = parse(&wire(ADD, 7, NIF_MESSAGE.0 | NIF_TIP.0, "Mail")).unwrap();
        for (number, kept) in [(WM_USER, WM_USER), (WM_CLOSE, 0), (WM_APP + 8, WM_APP + 8), (0xbfff, 0xbfff), (0xc000, 0), (u32::MAX, 0)] {
            request.callback = number;
            apply(&mut icons, &request, |_| None, drop);
            assert_eq!(icons[0].callback, kept);
            assert_eq!(icons[0].tip, "Mail");
            request.what = MODIFY;
        }
    }
    #[test]
    fn tray_numbers_reused_by_different_windows_have_independent_pins() {
        let mut icons = vec![];
        let mut r = parse(&wire(ADD, 7, NIF_TIP.0 | NIF_ICON.0, "Temperature")).unwrap();
        r.hicon = 1;
        let picture = |_| Some(Pixels { w: 1, h: 1, bgra: vec![255; 4] });
        for window in [-256, -257, -258] {
            r.hwnd = window;
            apply(&mut icons, &r, picture, drop);
        }
        let base = icons[0].pin_key.clone();
        assert_eq!(icons[1].pin_key, format!("slot:2:{base}"));
        assert_eq!(icons[2].pin_key, format!("slot:3:{base}"));
        let saved = icons[1].pin_key.clone();
        let mut bar = smooth_core::config::Bar::default();
        bar.toggle_tray_pin(&saved);
        let pinned = |icons: &[Icon]| icons.iter().filter(|i| bar.tray_pins.contains(&i.pin_key)).map(Icon::id).collect::<Vec<_>>();
        let expected = [icons[1].id()];
        assert_eq!(pinned(&icons), expected);
        r.hwnd = -257;
        r.what = MODIFY;
        r.tip = "55 °C".into();
        apply(&mut icons, &r, picture, drop);
        assert_eq!(pinned(&icons), expected);
        let now = Instant::now();
        let mut recent = RecentPictures::default();
        r.what = DELETE;
        for window in [-256, -257] {
            r.hwnd = window;
            apply(&mut icons, &r, picture, |icon| recent.remember(icon, 42, now));
        }
        assert_eq!(icons[0].pin_key, format!("slot:3:{base}"));
        r.what = ADD;
        for window in [-257, -256] {
            r.hwnd = window;
            apply(&mut icons, &r, picture, drop);
            let (icon, others) = icons.split_last_mut().unwrap();
            recent.restore(icon, others, 42, now);
        }
        assert_eq!(pinned(&icons), expected);
        assert_eq!(icons.last().unwrap().pin_key, base);
    }
    #[test]
    fn life_of_an_icon() {
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, b: Vec<u8>| apply(l, &parse(&b).unwrap(), |_| None, drop);
        assert_eq!(go(&mut l, wire(MODIFY, 7, 5, "x")), None, "changing an unknown icon fails");
        assert_eq!(go(&mut l, wire(ADD, 7, 5, "Zażółć")), Some(true));
        assert_eq!((l[0].tip.as_str(), l[0].hwnd, l[0].callback), ("Zażółć", -256, 1234));
        assert_eq!(go(&mut l, wire(MODIFY, 7, 4, "Zażółć")), Some(false), "same tip, nothing to redraw");
        let mut version = wire(SETVERSION, 7, 0, "");
        version[8 + 800] = 4;
        assert_eq!(go(&mut l, version.clone()), Some(true), "clicks are sent differently now");
        assert_eq!((l[0].version, go(&mut l, version)), (4, Some(false)));
        assert_eq!(go(&mut l, wire(DELETE, 7, 0, "")), Some(true));
        assert!(l.is_empty());
    }
    /// Its program was there before us, and only ever changes it.
    #[test]
    fn a_change_that_says_everything_brings_the_icon() {
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, flags| {
            let icon = Fragments::default().adopt(&parse(&wire(MODIFY, 7, flags, "x")).unwrap(), 42, |_| None);
            let added = icon.is_some();
            l.extend(icon);
            added
        };
        assert!(!go(&mut l, NIF_TIP.0 | NIF_MESSAGE.0), "no picture");
        assert!(!go(&mut l, NIF_TIP.0 | NIF_ICON.0), "nobody to tell about clicks");
        assert!(l.is_empty());
        assert!(go(&mut l, 7));
        assert_eq!((l[0].uid, l[0].callback, l[0].tip.as_str()), (7, 1234, "x"));
        assert_eq!(apply(&mut l, &parse(&wire(ADD, 7, 7, "x")).unwrap(), |_| None, drop), Some(false), "added properly later, it stays one icon");
    }
    #[test]
    fn separate_tray_updates_recover_clicks_version_and_picture_for_the_same_owner_only() {
        let mut pending = Fragments::default();
        let mut version = parse(&wire(SETVERSION, 7, 0, "")).unwrap();
        version.version = 4;
        let callback = parse(&wire(MODIFY, 7, NIF_TIP.0 | NIF_MESSAGE.0, "Inbox")).unwrap();
        let mut picture = parse(&wire(MODIFY, 7, NIF_ICON.0, "")).unwrap();
        picture.hicon = 42;
        let image = |h| (h == 42).then(|| Pixels { w: 1, h: 1, bgra: vec![255; 4] });
        for (first, second) in [(&callback, &picture), (&picture, &callback)] {
            assert!(pending.adopt(&version, 99, image).is_none());
            assert!(pending.adopt(first, 99, image).is_none());
            let icon = pending.adopt(second, 99, image).unwrap();
            assert_eq!((icon.tip.as_str(), icon.callback, icon.version), ("Inbox", 1234, 4));
            assert!(icon.available() && pending.0.is_empty());
        }
        assert!(pending.adopt(&picture, 99, image).is_none());
        assert!(pending.adopt(&callback, 100, image).is_none());
        pending.remove(&callback);
        assert!(pending.adopt(&picture, 100, image).is_none());
        for uid in 1..=80 {
            picture.uid = uid;
            assert!(pending.adopt(&picture, 100, image).is_none());
        }
        assert_eq!(pending.0.len(), 64);
    }
    #[test]
    fn a_click_is_told_in_the_way_that_was_asked_for() {
        let icon = |version| Icon { uid: 7, version, ..Default::default() };
        assert_eq!(icon(4).id(), Icon { tip: "updated".into(), ..icon(4) }.id());
        assert_ne!(icon(4).id(), Icon { uid: 8, ..icon(4) }.id());
        assert_ne!(icon(4).id(), Icon { guid: 1, ..icon(4) }.id());
        assert_eq!(wording(&icon(3), NIN_BALLOONUSERCLICK, 5, 6), (WPARAM(7), LPARAM(0x405)));
        assert_eq!(wording(&icon(4), NIN_BALLOONUSERCLICK, 5, -1), (WPARAM(0xFFFF_0005), LPARAM(0x7_0405)));
    }
    /// As Proton VPN does it: the window comes with the icon and is left out afterwards.
    #[test]
    fn an_icon_named_by_guid_keeps_its_window() {
        let named = |what: u32, window: u32, state: u32| {
            let mut b = wire(what, 0, NIF_GUID.0 | NIF_STATE.0, "");
            let mut put = |at: usize, v: u32| b[8 + at..][..4].copy_from_slice(&v.to_le_bytes());
            put(4, window);
            put(280, state);
            put(284, NIS_HIDDEN.0);
            put(936, 0x5048_7227);
            b
        };
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, b: Vec<u8>| apply(l, &parse(&b).unwrap(), |_| None, drop);
        assert_eq!(go(&mut l, named(ADD, 67296, NIS_HIDDEN.0)), Some(true));
        let key = l[0].pin_key.clone();
        assert_eq!(go(&mut l, named(MODIFY, 0, 0)), Some(true), "it comes out of hiding");
        assert_eq!((l.len(), l[0].hwnd, l[0].hidden), (1, 67296, false));
        go(&mut l, named(DELETE, 67296, 0));
        go(&mut l, named(ADD, 72951, 0));
        assert_eq!(l[0].pin_key, key);
    }
    #[test]
    fn an_icon_by_number_leaves_the_one_by_guid_alone() {
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, what: u32, guid: u128, tip: &str| {
            let flags = NIF_TIP.0 | if guid != 0 { NIF_GUID.0 } else { 0 };
            apply(l, &Request { guid, ..parse(&wire(what, 7, flags, tip)).unwrap() }, |_| None, drop)
        };
        go(&mut l, ADD, 5, "Named");
        go(&mut l, MODIFY, 0, "Renamed");
        assert_eq!((l.len(), l[0].tip.as_str()), (1, "Renamed"), "it left out the GUID");
        go(&mut l, ADD, 0, "Numbered");
        assert_eq!(l.len(), 2);
        go(&mut l, DELETE, 0, "");
        assert_eq!((l.len(), l[0].tip.as_str()), (1, "Renamed"));
    }
    #[test]
    fn ask_once_for_an_icon_that_went_to_explorer() {
        let mut restart = Restart { bar: 10, ..Default::default() };
        let owner = |h| if h == 42 { 7 } else { 0 };
        let icon = Icon { hwnd: 42, guid: 123, image: Some(Pixels { w: 1, h: 1, bgra: vec![0; 4] }.into()), ..Default::default() };
        let mut list = vec![icon.clone()];
        let mut delete = parse(&wire(DELETE, 0, NIF_GUID.0, "")).unwrap();
        delete.hwnd = 0;
        delete.guid = 123;
        // The old bar is gone, but we haven't had a timer tick yet.
        assert_eq!(apply(&mut list, &delete, |_| None, |i| restart.remember(&i, owner)), Some(true));
        assert!(list.is_empty());
        assert_eq!(restart.removed.len(), 1);
        assert!(restart.tick(0, true, &list, owner).is_empty());
        assert!(restart.tick(0, true, &list, owner).is_empty());
        assert!(restart.tick(11, false, &list, owner).is_empty());
        restart.remember(&Icon { guid: 456, ..icon }, owner);
        assert!(restart.tick(12, false, &list, owner).is_empty());
        assert!(restart.tick(12, true, &list, owner).is_empty());
        assert_eq!(restart.tick(12, true, &list, owner), [42], "one message even for two icons");
        assert!(restart.tick(12, true, &list, owner).is_empty());
    }
    #[test]
    fn a_slow_explorer_restart_waits_for_the_listener_to_be_in_front() {
        let mut restart = Restart { bar: 10, ..Default::default() };
        let icon = Icon { hwnd: 42, guid: 123, image: Some(Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into()), ..Default::default() };
        let owner = |w| if w == 42 { 7 } else { 0 };
        restart.remember(&icon, owner);
        restart.remember(&icon, owner);
        for _ in 0..8 {
            assert!(restart.tick(0, true, &[], owner).is_empty());
        }
        assert_eq!(restart.removed.len(), 1);
        for _ in 0..5 {
            assert!(restart.tick(11, false, &[], owner).is_empty());
        }
        assert_eq!(restart.tick(11, true, &[], owner), [42]);
        assert!(restart.tick(11, true, &[], owner).is_empty());
    }
    #[test]
    fn stale_icons_are_requeried_once_after_regaining_the_tray() {
        let mut restart = Restart::default();
        let now = Instant::now();
        assert!(!restart.recovered(false, true, now));
        assert!(!restart.recovered(true, false, now));
        assert!(restart.recovered(false, true, now));
        assert!(!restart.recovered(true, true, now + Duration::from_secs(4)));
        assert!(restart.recovered(false, true, now + Duration::from_secs(30)));
        assert!(!restart.recovered(false, true, now + Duration::from_secs(70)));
        let icon = Icon { hwnd: 2, image: Some(Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into()), ..Default::default() };
        let icons = [
            icon.clone(),
            Icon { uid: 1, ..icon.clone() },
            Icon { hwnd: 3, hidden: true, ..icon.clone() },
            Icon { hwnd: 4, ..icon.clone() },
            Icon { hwnd: 5, ..icon.clone() },
            Icon { hwnd: 6, ..icon },
        ];
        let pid = |w| match w {
            1..=3 => 1_000_001,
            4 => 0,
            5 => std::process::id(),
            6 => 1_000_002,
            _ => 1_000_003,
        };
        let candidates = || Owners { windows: (1..=7).collect(), messages: HashSet::new(), shell: Some(pid(6)) };
        let mut asked = Asked::default();
        assert_eq!(asked.unanswered(candidates(), &icons, pid), [7]);
        assert_eq!(asked.refresh(candidates(), &icons, pid), [7, 2]);
        assert!(!asked.0.contains_key(&2));
    }
    #[test]
    fn refresh_requeries_a_registered_owner_without_a_picture() {
        let icons = [Icon { hwnd: 8, image: None, ..Default::default() }];
        let owners = Owners { windows: vec![8], messages: HashSet::new(), shell: None };
        let pid = |w: isize| (w == 8).then_some(1_000_008).unwrap_or(0);
        assert_eq!(Asked::default().refresh(owners, &icons, pid), [8]);
    }
    #[test]
    fn a_balloon_needs_an_owner_or_an_explicit_guid() {
        let mut request = parse(&wire(MODIFY, 42, NIF_INFO.0, "")).unwrap();
        request.hwnd = 0;
        request.info = "b".into();
        request.guid = 123;
        assert!(!request.has_balloon());
        request.flags |= NIF_GUID.0;
        assert!(request.has_balloon());
        request.guid = 0;
        assert!(!request.has_balloon());
        request.hwnd = 42;
        assert!(request.has_balloon());
    }
    #[test]
    fn ask_again_only_who_has_no_icon() {
        // Two windows each of a program whose icon came and one whose icon did not, and one of our own.
        let owner = |h| match h {
            1 | 2 => 7,
            3 | 4 => 8,
            _ => std::process::id(),
        };
        let icon = Icon { hwnd: 2, ..Default::default() };
        let mut asked = Asked::default();
        assert_eq!(asked.missing((1..=5).collect(), &[icon], owner), [3, 4]);
        assert_eq!(asked.missing((1..=5).collect(), &[], owner), [1, 2, 3, 4]);
    }
    #[test]
    fn a_message_window_needs_its_own_invitation() {
        let candidates = || Owners { windows: vec![1, 2, 3, 4], messages: HashSet::from([3, 4]), shell: None };
        let mut icons = vec![Icon { hwnd: 1, ..Default::default() }, Icon { hwnd: 4, hidden: true, ..Default::default() }];
        let mut asked = Asked::default();
        let ask = |asked: &mut Asked, icons: &[Icon]| asked.unanswered(candidates(), icons, |_| 1_000_001);
        assert_eq!(ask(&mut asked, &icons), [3]);
        icons.push(Icon { hwnd: 3, ..Default::default() });
        assert!(ask(&mut asked, &icons).is_empty());
        icons.pop();
        for _ in 1..TRIES {
            assert_eq!(ask(&mut asked, &icons), [3]);
        }
        assert!(ask(&mut asked, &icons).is_empty());
    }
    #[test]
    fn only_shell_status_icons_are_filtered_from_the_tray() {
        for (id, shell) in [(0x73, true), (0x76, true), (0x78, false), (0x82, true)] {
            let mut data = wire(ADD, 101, NIF_GUID.0 | NIF_ICON.0, "");
            data[8 + 20..8 + 24].copy_from_slice(&1u32.to_le_bytes());
            data[944..960].copy_from_slice(&[id, 0xae, 0x20, 0x78, 0xe3, 0x23, 0x29, 0x42, 0x82, 0xc1, 0xe4, 0x1c, 0xb6, 0x7d, 0x5b, 0x9c]);
            let mut list = vec![];
            apply(&mut list, &parse(&data).unwrap(), |_| Some(Pixels { w: 1, h: 1, bgra: vec![255; 4] }), drop);
            assert_eq!(list[0].available(), !shell);
            list[0].guid ^= 1 << 64;
            assert!(list[0].available());
        }
    }
    #[test]
    fn explorer_volume_does_not_answer_for_bluetooth() {
        let owner = |w| if w <= 3 { 1_000_001 } else { 1_000_002 };
        let candidates = || Owners { windows: vec![1, 2, 3, 4, 5], messages: HashSet::new(), shell: Some(owner(1)) };
        let volume = Icon { hwnd: 1, guid: 0x9C5B_7DB6_1CE4_C182_4229_23E3_7820_AE73, ..Default::default() };
        let mut icons = vec![volume, Icon { hwnd: 3, hidden: true, ..Default::default() }, Icon { hwnd: 4, ..Default::default() }];
        let mut asked = Asked::default();
        assert_eq!(asked.unanswered(candidates(), &icons, owner), [2]);
        icons.push(Icon { hwnd: 2, ..Default::default() });
        assert!(asked.unanswered(candidates(), &icons, owner).is_empty());
        icons.pop();
        for _ in 1..TRIES {
            assert_eq!(asked.unanswered(candidates(), &icons, owner), [2]);
        }
        assert!(asked.unanswered(candidates(), &icons, owner).is_empty());
    }
    #[test]
    fn a_late_registration_still_gets_a_bounded_chance_to_supply_its_picture() {
        let mut asked = Asked::default();
        let pid = |_| 1_000_001;
        for _ in 0..TRIES {
            assert_eq!(asked.missing(vec![2], &[], pid), [2]);
        }
        assert!(asked.missing(vec![2], &[], pid).is_empty());
        let mut icons = vec![];
        let mut req = parse(&wire(ADD, 7, NIF_TIP.0, "Notifier")).unwrap();
        req.hwnd = 2;
        apply(&mut icons, &req, |_| None, drop);
        assert!(asked.missing(vec![2], &icons, pid).is_empty());
        req.what = SETVERSION;
        req.version = 4;
        apply(&mut icons, &req, |_| None, drop);
        for _ in 0..TRIES {
            assert_eq!(asked.missing(vec![2], &icons, pid), [2]);
        }
        assert!(asked.missing(vec![2], &icons, pid).is_empty());
        assert_eq!(Asked::default().refresh(Owners { windows: vec![2], messages: HashSet::new(), shell: None }, &icons, pid), [2]);
    }
    #[test]
    fn retry_the_actual_callback_child_even_when_only_its_parent_is_enumerated() {
        let mut icons = vec![Icon { hwnd: 2, callback: 1234, ..Default::default() }];
        icons.push(Icon { uid: 1, ..icons[0].clone() });
        let mut asked = Asked::default();
        let pid = |_| 1_000_001;
        assert_eq!(asked.missing(vec![1], &icons, pid), [2]);
        assert_eq!(asked.missing(vec![1, 2], &icons, pid), [2]);
        assert!(asked.missing(vec![1], &icons, |_| 0).is_empty());
        for icon in &mut icons {
            icon.hidden = true;
        }
        assert!(asked.missing(vec![1], &icons, pid).is_empty());
    }
    #[test]
    fn retry_a_callback_registered_before_its_first_picture() {
        let mut icons = vec![];
        let owner = |_| 1_000_001;
        let candidates = || Owners { windows: vec![1, 2, 3], messages: HashSet::new(), shell: None };
        let mut req = parse(&wire(ADD, 7, NIF_MESSAGE.0 | NIF_TIP.0, "Chat")).unwrap();
        req.hwnd = 2;
        apply(&mut icons, &req, |_| None, drop);
        let mut asked = Asked::default();
        for _ in 0..TRIES {
            assert_eq!(asked.unanswered(candidates(), &icons, owner), [2]);
        }
        assert!(asked.unanswered(candidates(), &icons, owner).is_empty());
        assert_eq!(Asked::default().refresh(candidates(), &icons, owner), [2]);
        req.what = MODIFY;
        req.flags = NIF_ICON.0;
        req.hicon = 123;
        apply(&mut icons, &req, |_| Some(Pixels { w: 1, h: 1, bgra: vec![255; 4] }), drop);
        assert!(icons[0].available());
        assert!(Asked::default().unanswered(candidates(), &icons, owner).is_empty());
        assert_eq!(icons[0].callback, 1234);
    }

    #[test]
    fn retry_failed_picture_only_until_it_arrives() {
        let mut asked = Asked::default();
        let mut list = vec![];
        let mut req = parse(&wire(ADD, 7, NIF_ICON.0, "")).unwrap();
        req.hwnd = 2;
        req.hicon = 123;
        let retry = |asked: &mut Asked, icons: &[Icon]| asked.missing(vec![1, 2], icons, |_| 1_000_001);
        apply(&mut list, &req, |_| None, drop);
        assert_eq!(retry(&mut asked, &list), [2]);
        list[0].hidden = true;
        assert!(retry(&mut asked, &list).is_empty());
        list[0].hidden = false;
        apply(&mut list, &req, |_| Some(Pixels { w: 1, h: 1, bgra: vec![255; 4] }), drop);
        assert_eq!(list.len(), 1);
        assert!(list[0].available() && retry(&mut asked, &list).is_empty());
        req.what = MODIFY;
        req.hicon = 0;
        apply(&mut list, &req, |_| None, drop);
        assert!(list[0].blank && retry(&mut asked, &list).is_empty());
    }
    #[test]
    fn version_after_a_missed_add_targets_only_a_live_owner() {
        let mut asked = Asked::default();
        let mut req = parse(&wire(SETVERSION, 7, 0, "")).unwrap();
        let owner = |_| 1_000_001;
        assert!(!asked.missed_add(&req, false, owner));
        assert!(!asked.missed_add(&req, true, |_| 0));
        assert!(!asked.missed_add(&req, true, |_| std::process::id()));
        for _ in 0..TRIES {
            assert!(asked.missed_add(&req, true, owner));
        }
        assert!(!asked.missed_add(&req, true, owner));
        assert_eq!(asked.missing(vec![req.hwnd], &[], |_| 1_000_002), [req.hwnd]);
        req.what = DELETE;
        assert!(!asked.missed_add(&req, true, owner));
        req.what = MODIFY;
        req.hwnd = 0;
        assert!(!asked.missed_add(&req, true, owner));
    }
    #[test]
    fn nobody_is_asked_for_an_icon_forever() {
        let mut asked = Asked::default();
        let owner = |h| h as u32 + 1_000_000;
        for _ in 0..TRIES {
            assert_eq!(asked.missing(vec![1, 2], &[], owner), [1, 2]);
        }
        assert!(asked.missing(vec![1, 2], &[], owner).is_empty());
        assert_eq!(asked.missing(vec![2, 3], &[], owner), [3], "a program that has just started");
        assert_eq!(asked.missing(vec![1, 2], &[], owner), [1], "another window by the same name");
    }
    #[test]
    fn skip_normal_deletes_returned_icons_and_reused_windows() {
        let mut restart = Restart { bar: 10, ..Default::default() };
        let icon = Icon { hwnd: 42, guid: 123, image: Some(Pixels { w: 1, h: 1, bgra: vec![0; 4] }.into()), ..Default::default() };
        restart.remember(&icon, |_| 7);
        assert!(restart.removed.is_empty(), "old taskbar still alive");
        let owner = |h| if h == 10 { 0 } else { 7 };
        restart.remember(&icon, owner);
        restart.remember(&Icon { hwnd: 43, guid: 0, ..icon.clone() }, owner);
        assert_eq!(restart.removed.len(), 2);
        let list = [Icon { hwnd: 44, ..icon }];
        for _ in 0..3 {
            assert!(restart.tick(11, true, &list, |h| if h == 43 { 8 } else { 7 }).is_empty());
        }
        assert!(restart.removed.is_empty());
    }
    fn ask(what: u32, window: u32, uid: u32, guid: u128) -> Vec<u8> {
        let mut b: Vec<u8> = [0x3475_3423, what, 40, 0, window, uid].iter().flat_map(|v: &u32| v.to_le_bytes()).collect();
        b.extend(guid.to_le_bytes());
        b
    }
    #[test]
    fn a_program_learns_where_its_icon_was_clicked() {
        // On a screen to the left of the main one.
        let icon = Icon { hwnd: -256, uid: 7, ..Default::default() };
        let here = Located::new(&icon, RECT { left: -300, top: 1030, right: -268, bottom: 1062 });
        let mut i = Places { clicked: Some(here), ..Default::default() };
        let pair = |v: Option<isize>| v.map(|v| (v as i16, (v >> 16) as i16));
        assert_eq!(pair(whereabouts(&ask(1, 0xFFFF_FF00, 7, 0), &i)), Some((-300, 1030)));
        assert_eq!(pair(whereabouts(&ask(2, 0xFFFF_FF00, 7, 0), &i)), Some((32, 32)), "the size and not the other corner");
        assert_eq!(whereabouts(&ask(1, 0xFFFF_FF00, 8, 0), &i), None, "another icon");
        assert_eq!(whereabouts(&ask(1, 0, 0, 5), &i), None);
        i.clicked = Some(Located::new(&Icon { guid: 5, ..icon }, here.place));
        assert_eq!(pair(whereabouts(&ask(1, 0, 0, 5), &i)), Some((-300, 1030)));
        assert_eq!(whereabouts(&ask(1, 0, 0, 5)[..30], &i), None);
        assert_eq!(whereabouts(&[], &i), None);
    }
    #[test]
    fn a_grid_icon_can_be_queried_before_and_after_hover() {
        let mut places = Places::default();
        let chat = Icon { hwnd: 0x20980, uid: 0, ..Default::default() };
        let other = Icon { guid: 9, ..chat.clone() };
        let grid = RECT { left: 1907, top: 1282, right: 1964, bottom: 1339 };
        let bar = RECT { left: -50, top: 1024, right: -18, bottom: 1056 };
        let query = ask(1, chat.hwnd as u32, 0, 0);
        places.remember(Located::new(&chat, grid));
        places.remember(Located::new(&other, bar));
        assert_eq!(whereabouts(&query, &places), Some(1282 << 16 | 1907));
        assert_eq!(whereabouts(&ask(2, chat.hwnd as u32, 0, 0), &places), Some(57 << 16 | 57));
        places.hovered = Some(Located::new(&chat, bar));
        places.clicked = Some(Located::new(&chat, grid));
        assert_eq!(whereabouts(&query, &places).unwrap() as i16, -50);
        places.hovered = None;
        places.remember(Located::new(&chat, bar));
        assert_eq!(whereabouts(&query, &places), Some(1282 << 16 | 1907));
        places.clicked = None;
        assert_eq!(whereabouts(&query, &places).unwrap() as i16, -50);
        assert_eq!(places.recent.len(), 2);
        places.hovered = Some(Located::new(&other, grid));
        places.forget(other.id());
        assert_eq!(whereabouts(&ask(1, 0, 0, 9), &places), None);
        places.clicked = Some(Located::new(&chat, grid));
        places.forget(chat.id());
        assert_eq!(whereabouts(&query, &places), None);
        for uid in 0..=Places::LIMIT as u32 {
            places.remember(Located::new(&Icon { uid, ..chat.clone() }, grid));
        }
        assert_eq!(places.recent.len(), Places::LIMIT);
        assert_eq!(whereabouts(&query, &places), None);
    }
    #[test]
    fn a_missing_second_blink_and_a_brief_readd_recover_the_picture_not_the_callback() {
        let mut icons = vec![];
        let mut r = parse(&wire(ADD, 7, NIF_ICON.0 | NIF_MESSAGE.0, "")).unwrap();
        let image = |n| Some(Pixels { w: 1, h: 1, bgra: vec![n as u8; 4] });
        r.hicon = 255;
        apply(&mut icons, &r, image, drop);
        r.what = MODIFY;
        r.hicon = 0;
        apply(&mut icons, &r, image, drop);
        let now = Instant::now();
        assert!(!icons[0].finish_blink(now));
        assert!(icons[0].finish_blink(now + Duration::from_secs(3)));
        assert!(!icons[0].blank);
        assert_eq!(icons[0].image.as_ref().unwrap().bgra[3], 255);
        r.hicon = 256; // A transparent bitmap rather than a null HICON.
        apply(&mut icons, &r, image, drop);
        assert!(icons[0].blank);
        assert_eq!(icons[0].image.as_ref().unwrap().bgra, [153; 4]);
        let mut pictures = RecentPictures::default();
        r.what = DELETE;
        apply(&mut icons, &r, image, |i| pictures.remember(i, 3, now));
        assert!(icons.is_empty());
        r.what = ADD;
        r.flags = NIF_TIP.0;
        apply(&mut icons, &r, image, drop);
        pictures.restore(&mut icons[0], &[], 4, now);
        assert!(!icons[0].available());
        pictures.restore(&mut icons[0], &[], 3, now);
        assert_eq!(icons[0].image.as_ref().unwrap().bgra[3], 255);
        assert_eq!(icons[0].callback, 0);
        pictures.remember(icons[0].clone(), 3, now);
        icons[0].image = None;
        pictures.restore(&mut icons[0], &[], 3, now + Duration::from_secs(6));
        assert!(!icons[0].available());
    }
    #[test]
    fn a_blinking_icon_keeps_its_place() {
        let mut l = vec![];
        let mut go = |what, hicon| {
            let r = Request { hicon, ..parse(&wire(what, 7, NIF_ICON.0, "")).unwrap() };
            apply(&mut l, &r, |i| (i != 0).then(|| Pixels { w: 1, h: 1, bgra: vec![255; 4] }), drop);
            (l[0].available(), l[0].image.as_ref().map(|p| p.bgra[0]))
        };
        assert_eq!(go(ADD, 0), (false, None));
        assert_eq!(go(MODIFY, 1), (true, Some(255)));
        assert_eq!(go(MODIFY, 0), (true, Some(153)));
        assert_eq!(go(MODIFY, 0), (true, Some(153)), "a second blank must not dim the picture again");
        assert_eq!(go(MODIFY, 1), (true, Some(255)));
    }
    #[test]
    fn an_icon_hears_of_the_pointer() {
        const CALLBACK: u32 = WM_APP + 8;
        thread_local!(static GOT: RefCell<Vec<(usize, isize)>> = const { RefCell::new(vec![]) });
        unsafe extern "system" fn hear(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if m == CALLBACK {
                GOT.with_borrow_mut(|v| v.push((w.0, l.0 & 0xFFFF)));
            }
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        let h = unsafe {
            let wc = WNDCLASSW { lpfnWndProc: Some(hear), lpszClassName: w!("SmoothTrayTest"), ..Default::default() };
            RegisterClassW(&wc);
            CreateWindowExW(Default::default(), wc.lpszClassName, None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap()
        };
        let mut request = parse(&wire(ADD, 3, NIF_MESSAGE.0, "Example")).unwrap();
        request.hwnd = id(h);
        request.callback = CALLBACK;
        let mut list = vec![];
        apply(&mut list, &request, |_| None, drop).unwrap();
        let mut i = list.pop().unwrap();
        assert_eq!(i.owner_exe, crate::util::process_path(owner_pid(&i)).unwrap());
        assert!(reachable(&i));
        i.version = 4;
        let mut hover = Hover::default();
        let place = RECT { left: -40, ..Default::default() };
        hover.to(&i, -30, 20, place);
        assert_eq!(PLACES.lock().unwrap().hovered.map(|l| l.place), Some(place));
        i.tip = "new".into();
        assert!(!hover.changed(Some(&i)));
        let mut updated = i.clone();
        updated.callback += 1;
        assert!(hover.changed(Some(&updated)));
        updated = i.clone();
        updated.uid += 1;
        assert!(hover.changed(Some(&updated)));
        assert!(hover.changed(None));
        hover.to(&i, -30, 20, place);
        assert!(hover.rest());
        assert!(hover.rest());
        hover.end();
        hover.end();
        assert!(PLACES.lock().unwrap().hovered.is_none());
        assert_eq!(PLACES.lock().unwrap().find(0, i.hwnd, i.uid).unwrap().place, place);
        let mut icons = vec![i.clone()];
        request.what = MODIFY;
        request.flags = NIF_TIP.0 | NIF_SHOWTIP.0;
        apply(&mut icons, &request, |_| None, drop).unwrap();
        request.flags = NIF_ICON.0;
        apply(&mut icons, &request, |_| None, drop).unwrap();
        hover.to(&icons[0], 5, 6, place);
        assert!(!hover.rest());
        hover.end();
        i.version = 0;
        hover.to(&i, 5, 6, place);
        assert!(!hover.rest());
        hover.end();
        i.version = 3;
        click(&i, Click::Right, -30, 20, place);
        assert_eq!(GOT.with_borrow(Vec::len), 8);
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, Some(h), CALLBACK, CALLBACK, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        i.version = 4;
        click(&i, Click::Right, 5, 6, place);
        let _ = unsafe { DestroyWindow(h) };
        assert!(!reachable(&i));
        let got = GOT.take();
        assert_eq!(got[0], (0x0014_FFE2, WM_MOUSEMOVE as isize));
        let said: Vec<u32> = got.iter().map(|g| g.1 as u32).collect();
        assert_eq!(
            said,
            [
                WM_MOUSEMOVE,
                WM_MOUSEHOVER,
                NIN_POPUPOPEN,
                WM_MOUSELEAVE,
                NIN_POPUPCLOSE,
                WM_MOUSEMOVE,
                WM_MOUSEHOVER,
                WM_MOUSELEAVE,
                WM_MOUSEMOVE,
                WM_MOUSEHOVER,
                WM_MOUSELEAVE,
                WM_MOUSEMOVE,
                WM_RBUTTONDOWN,
                WM_RBUTTONUP,
                WM_CONTEXTMENU,
                WM_MOUSEMOVE,
                WM_RBUTTONDOWN,
                WM_RBUTTONUP,
                WM_CONTEXTMENU
            ]
        );
        // Both v4 hover modes carry coordinates. Legacy hover and clicks carry the id.
        assert!(got[5..8].iter().all(|g| g.0 == 0x0006_0005));
        assert!(got[8..15].iter().all(|g| g.0 == 3));
        assert!(got[15..].iter().all(|g| g.0 == 0x0006_0005));
    }
    #[test]
    fn badges_come_change_and_go() {
        let mut all = Badges::new();
        let number = |n: u8| Some(Pixels { w: 1, h: 1, bgra: vec![n; 4] });
        assert!(!put_badge(&mut all, 7, None), "there was none");
        assert!(put_badge(&mut all, 7, number(1)));
        assert!(!put_badge(&mut all, 7, number(1)), "the same one again, nothing to draw");
        assert!(put_badge(&mut all, 7, number(2)) && all[&7].bgra[0] == 2);
        assert!(put_badge(&mut all, 7, None) && all.is_empty());
    }
    #[test]
    fn progress_grows_pauses_and_ends() {
        let mut all = HashMap::new();
        let mut go = |m, l| (put_progress(&mut all, 7, m, l), all.get(&7).map(|p| (p.percent, p.pace)));
        assert_eq!(go(PACE, TBPF_INDETERMINATE.0 as isize), (false, None), "no number to show");
        assert_eq!(go(DONE, WHOLE / 2), (true, Some((50, Pace::Going))));
        assert_eq!(go(DONE, WHOLE / 2 + 1), (false, Some((50, Pace::Going))), "less than one per cent more");
        assert_eq!(go(PACE, TBPF_PAUSED.0 as isize), (true, Some((50, Pace::Paused))));
        assert_eq!(go(DONE, WHOLE * 9), (true, Some((100, Pace::Paused))));
        assert_eq!(go(PACE, 0), (true, None));
    }
    #[test]
    fn rubbish_is_refused() {
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&[1; 40]), None);
        assert!(parse(&wire(ADD, 1, 0, "a")[..40]).is_some_and(|r| r.tip.is_empty()));
    }
    #[test]
    fn appbar_wire_layout_matches_windows() {
        assert_eq!(size_of::<AppBarDataV2>(), 40);
        assert_eq!(size_of::<AppBarMsg>(), 64);
        assert_eq!(std::mem::offset_of!(AppBarDataV2, rect), 16);
        assert_eq!(std::mem::offset_of!(AppBarMsg, message), 40);
        assert_eq!(std::mem::offset_of!(AppBarMsg, shared), 48);
        assert_eq!(std::mem::offset_of!(AppBarMsg, source_pid), 56);
        let mut msg =
            AppBarMsg { data: AppBarDataV2 { size: 40, hwnd: 1, callback: 0, edge: 3, rect: RECT::default(), param: 0 }, message: ABM_SETPOS, _pad0: 0, shared: 0x1234, source_pid: 42, _pad1: 0 };
        assert!(appbar_needs_remarshal(64, &msg));
        assert!(!appbar_needs_remarshal(32, &msg));
        msg.shared = 0;
        assert!(!appbar_needs_remarshal(64, &msg));
        msg.shared = 0x1234;
        msg.data.size = 48;
        assert!(!appbar_needs_remarshal(64, &msg));
        let flags = LRESULT((ABS_AUTOHIDE | ABS_ALWAYSONTOP) as isize);
        let state = |m: &AppBarMsg, active| edge_reply(m, flags, active, || panic!("not asking which bar"));
        msg.message = ABM_GETSTATE;
        assert_eq!(state(&msg, true), flags);
        msg.data.size = 40;
        assert_eq!(state(&msg, false), flags);
        assert_eq!(state(&msg, true), LRESULT(ABS_ALWAYSONTOP as isize));
        msg.data.param = crate::taskbar::STATE_QUERY as i64;
        assert_eq!(state(&msg, true), flags);
        for name in [ABM_GETAUTOHIDEBAR, ABM_GETAUTOHIDEBAREX] {
            msg.message = name;
            let bars = || vec![hwnd(15), hwnd(-123)];
            assert_eq!(edge_reply(&msg, LRESULT(15), true, bars), LRESULT(0));
            assert_eq!(edge_reply(&msg, LRESULT(-123i32 as u32 as isize), true, bars), LRESULT(0));
            assert_eq!(edge_reply(&msg, LRESULT(2), true, bars), LRESULT(2));
            assert_eq!(edge_reply(&msg, LRESULT(15), false, bars), LRESULT(15));
        }
    }
}
