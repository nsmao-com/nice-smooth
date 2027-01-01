//! The program: one thread that waits, hears what happened, changes the state and repaints
//! what the change touched. Between events it sleeps.
use crate::icons::FACE;
use crate::jobs::{self, Link, Loader, Msg};
use crate::overlay::{floats, in_the_middle, Overlay, Panel, Scene, Shown, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke, LEAP};
use crate::update::Answer;
use crate::views::{self, topic};
use crate::win::{self, Call, Ev};
use smooth_compose::{Bitmap, Gfx};
use smooth_core::agents::{Agent, Phase};
use smooth_core::config::{
    Agents, AppsAs, Backing, BackingStyle, Config, Corner, DiskShows, Edge, Glass, GpuShows, Hide, Island, MotionSpeed, MotionStyle, Scrolling, Seat, Shows, StartButton, Symbol, TellOn, Tile,
};
use smooth_core::config::{BatteryPlace, DeviceAlerts, HotAction, Tool};
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::lyrics::{self, Song};
use smooth_core::release::{Memory, News, Version};
use smooth_core::stash::StashKind;
use smooth_core::store::{self, KeptTimer};
use smooth_core::tray_menu::{self, Foreground, MenuFocus};
use smooth_core::usage::{self, Turn};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Speed, Style};
use smooth_platform as os;
use smooth_platform::{audio, badges, keyboard, keys, media, net, notify, power, stats, taskbar, tray, util, wins};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn next_minute(local: i64, millis: u32) -> u64 {
    (60 - local.rem_euclid(60)) as u64 * 1000 - u64::from(millis) + 20
}

/// Sample only on the existing minute wakeup. Ignore sleep and don't count
/// repeated wakeups from a wall-clock or time zone change as whole minutes.
#[derive(Default)]
struct WaterReminder {
    last: Option<Instant>,
    active: Duration,
}
impl WaterReminder {
    fn due(&mut self, now: Instant, minutes: u8, active: bool, free: bool) -> bool {
        let Some(last) = self.last.replace(now) else { return false };
        let elapsed = now.saturating_duration_since(last);
        if minutes == 0 || !active || elapsed > Duration::from_secs(90) {
            return false;
        }
        self.active += elapsed;
        if !free || self.active < Duration::from_secs(u64::from(minutes) * 60) {
            return false;
        }
        self.active = Duration::ZERO;
        true
    }
}

fn live_meter(panel: Option<&What>, paused: bool) -> Option<&What> {
    panel.filter(|w| !paused || **w != What::Processes)
}

fn reading_meter(visible: bool, panel: Option<&What>) -> bool {
    visible && (matches!(panel, Some(What::Meters | What::Processes)) || matches!(panel, Some(What::Widget(i)) if i.meter()))
}

fn ranking(panel: Option<&What>) -> Option<stats::By> {
    match panel {
        Some(What::Processes | What::Widget(Island::Memory)) => Some(stats::By::Memory),
        Some(What::Widget(Island::Cpu)) => Some(stats::By::Cpu),
        Some(What::Widget(Island::Gpu)) => Some(stats::By::Gpu),
        _ => None,
    }
}

/// Milliseconds until the computer is measured again; `None` when nobody would see it. `looks`: how often it was since somebody could see it.
fn measure_every(on_bar: bool, opened: bool, game: bool, looks: u32) -> Option<u64> {
    match () {
        _ if !on_bar && !opened => None,
        // What is there may be old. The processor's load needs two looks.
        _ if looks == 0 => Some(0),
        _ if looks == 1 => Some(250),
        _ if opened => Some(1000),
        // A game needs the computer more than the bar does.
        _ if game => Some(5000),
        _ => Some(2000),
    }
}

// Never scale a new connection against peaks recorded on the previous one.
fn traffic_sample(history: &mut std::collections::VecDeque<(f32, f32)>, last: &stats::Stats, next: &mut stats::Stats, current: bool) {
    if !current {
        next.counters = None;
        next.link_bps = None;
        next.adapter.clear();
    }
    if !next.counters.zip(last.counters).is_some_and(|(now, was)| now.follows(was)) {
        history.clear();
        (next.down, next.up) = (0., 0.);
    }
    if next.counters.is_some() {
        history.push_back((next.down as f32, next.up as f32));
        if history.len() > 60 {
            history.pop_front();
        }
    }
}

/// A sample for another meter says nothing about drives. A completed scan with
/// no drives, on the other hand, must forget a drive that has been removed.
fn apply_sample(last: &mut stats::Stats, mut next: stats::Stats, disks_scanned: bool) {
    if !disks_scanned {
        next.disks = std::mem::take(&mut last.disks);
    }
    if next.mem_total == 0 {
        (next.mem_used, next.mem_total) = (last.mem_used, last.mem_total);
    }
    *last = next;
}

/// Corner coordinates are physical desktop pixels. Do not clamp a gap between monitors
/// onto the nearest screen. The right and bottom edges are exclusive.
fn corner_at(m: &util::Monitor, (x, y): (i32, i32), radius: i32) -> Option<usize> {
    let (dx, dy) = (x - m.x, y - m.y);
    if !(0..m.w).contains(&dx) || !(0..m.h).contains(&dy) {
        return None;
    }
    let r = (m.scale * radius as f32).round().max(1.0) as i32;
    let right = dx >= m.w - r;
    let bottom = dy >= m.h - r;
    ((dx < r || right) && (dy < r || bottom)).then_some(2 * bottom as usize + right as usize)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CornerVisit {
    target: (isize, usize, HotAction),
    since: Instant,
    spent: bool,
}
impl CornerVisit {
    /// A drag ending here, a menu closing or a game giving up the screen is not a new visit.
    fn fire(visit: &mut Option<Self>, target: (isize, usize, HotAction), now: Instant, delay: u16, blocked: bool) -> bool {
        if visit.is_none_or(|v| v.target != target) {
            *visit = Some(Self { target, since: now, spent: false });
        }
        let v = visit.as_mut().unwrap();
        v.spent |= blocked;
        if v.spent || now.duration_since(v.since) < Duration::from_millis(delay.into()) {
            return false;
        }
        v.spent = true;
        true
    }
}

/// The full-screen app owns every pixel until the pointer deliberately visits
/// the outer edge. In particular a seek drag ending there must not call the bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum FullscreenEdge {
    #[default]
    WaitForExit,
    Ready,
    Hover(isize, Instant),
}
impl FullscreenEdge {
    fn visit(&mut self, monitor: Option<isize>, blocked: bool, now: Instant) -> Option<isize> {
        let Some(id) = monitor else {
            *self = Self::Ready;
            return None;
        };
        if blocked {
            *self = Self::WaitForExit;
        }
        match *self {
            Self::WaitForExit => {}
            Self::Hover(m, since) if m == id => {
                if now.duration_since(since) >= Duration::from_millis(400) {
                    *self = Self::WaitForExit;
                    return Some(id);
                }
            }
            _ => *self = Self::Hover(id, now),
        }
        None
    }
}

fn on_fullscreen_edge(m: &util::Monitor, edge: Edge, (x, y): (i32, i32)) -> bool {
    let depth = if edge == Edge::Bottom { m.y + m.h - 1 - y } else { y - m.y };
    (m.x..m.x + m.w).contains(&x) && (0..(2.0 * m.scale).round().max(2.0) as i32).contains(&depth)
}

/// Win+T overrides only those displays whose normal policy would do the opposite.
#[derive(Default)]
struct BarToggle {
    hidden: Vec<isize>,
    peeking: HashMap<isize, Instant>,
}

impl BarToggle {
    /// Explorer's auto-hide flag is global. Never leave a Windows strip on
    /// an unserved display or one where Smooth needs to give the space back.
    fn native_edge(&self, st: &State, reserve: bool) -> bool {
        let bar = &st.cfg.bar;
        reserve
            && bar.native_edge
            // Split mode fixes both bars even when the saved single bar auto-hides.
            && (bar.split || bar.hide == Hide::Never)
            && !st.displays.is_empty()
            && st.displays.iter().all(|d| {
                let id = d.monitor;
                st.bars.contains(&id) && !self.hidden.contains(&id) && st.hide_on(id) == Hide::Never && st.edges_on(id).any(|edge| edge == Edge::Bottom)
            })
    }

    fn request(&mut self, id: isize, show: bool, normally_hidden: bool, now: Instant) {
        if show && normally_hidden {
            self.peeking.insert(id, now + Duration::from_secs(3));
        } else if !show && !normally_hidden {
            self.hidden.push(id);
        }
    }
    fn away(&self, id: isize, normally_hidden: bool) -> bool {
        self.hidden.contains(&id) || normally_hidden && !self.peeking.contains_key(&id)
    }
    fn expire(&mut self, now: Instant, busy: impl Fn(isize) -> bool) -> Option<Instant> {
        self.peeking.retain(|&id, until| {
            if busy(id) {
                *until = (*until).max(now + Duration::from_millis(800));
            }
            *until > now
        });
        self.peeking.values().copied().min()
    }
}

/// Repaints cannot postpone a hide. Returning to the bar or entering full screen cancels it.
fn hide_deadline(since: &mut Option<Instant>, leaving: bool, ms: u16, now: Instant) -> Option<Instant> {
    if leaving && ms != 0 {
        let due = *since.get_or_insert(now) + Duration::from_millis(ms.into());
        if now < due {
            return Some(due);
        }
    }
    *since = None;
    None
}

/// Things that happen at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Band,
    HotCorner,
    FullscreenEdge,
    DeskKey,
    Minute,
    TrayBlink,
    TrayRefresh,
    Second,
    /// The next second on the clock of the bar.
    Clock,
    Stats,
    MeterAlerts,
    /// Something the pill shows has run out.
    Pill,
    /// The pause was more than the gap between two songs.
    Song,
    Windows,
    /// Is anything covering a screen?
    Look,
    Cover,
    CoverAfterDrop,
    CheckCover,
    /// The pointer has rested on the preview of a window.
    Peek,
    Tip,
    PowerMenu,
    /// The pointer has rested on the music in the pill.
    Keys,
    /// The next line of the song.
    Line,
    /// Ask for the words of what has been playing for a moment.
    Lyrics,
    /// A player may fill in its duration without a TimelinePropertiesChanged event.
    LyricTimeline,
    /// A shortcut has rested over another shortcut.
    StartGroup,
    /// The pointer left a preview.
    Unhover,
    /// Cross the gap from a More apps button to its window cards.
    LeaveMorePreview,
    /// Nothing has come of what was started.
    Passing,
    /// Put what was chosen where the user was writing.
    Paste,
    /// The picture of a screenshot reaches the pill.
    Land,
    /// Does a banner that was put away have to come back?
    Banner,
    /// What is being dragged hangs straight again.
    Level,
    /// What was plugged in has had time to get its letter.
    Drives,
    Reveal(isize),
    /// A finger has rested long enough to mean the right button.
    Hold,
    /// Is the window on the pointer still wanted there?
    Haul,
    /// Icons of what is being started hop again.
    Hop,
    Switcher,
    CheckChoice,
    Apps,
    RetryIcons,
    Files,
    Towns,
    Rescan,
    /// Switch night light, once the clicks have stopped.
    Night,
    /// Read the batteries of the devices with a ring.
    Devices,
    BatteryHub,
    Weather,
    Calendars,
    Github,
    Limits,
    Live,
    Agents,
    /// Has somebody else changed the settings file?
    Reread,
    /// Is there a new version?
    Update,
    /// What an update has left behind can go.
    Clean,
    Save,
    StopRing,
    ReadLight,
    Restyle,
    /// The sliders for the place and the size of the bar are at rest.
    Settled,
    Display,
    /// A separate trailing check, not swallowed by the first DPI or settings event.
    WakeDisplay,
    /// Repair late compositor transforms without recreating windows a second time.
    SettleDisplay,
    Trim,
    /// The second click of a double click on a tray icon did not come.
    TrayClick,
    /// Give a tray app time to take focus or finish exiting.
    TrayMenu,
    /// The Start menu of Windows is there although the key is ours.
    Start,
    /// Has a program done something about the click on its message?
    Answer,
}

struct TrayMenu {
    window: isize,
    pid: u32,
    input: isize,
    focus: MenuFocus,
}

/// How often painting is tried again after it failed, with twice the time in between each time: a minute in all. After
/// that it waits for something that has everything painted.
const PAINT_AGAIN: u32 = 8;
/// After this many failures the taskbar comes back while we keep trying.
const GIVE_BACK: u32 = 3;
/// Delays for additional catalogue scans, popped from the end.
const APP_RESCANS: [u64; 2] = [10_000, 4000];

/// A display change or config reload can arrive before the resume broadcast.
/// In that interval Explorer must remain in charge, including on a second sleep.
#[derive(Default)]
enum SleepHandoff {
    #[default]
    Idle,
    Asleep,
    Waking(Instant),
}

impl SleepHandoff {
    fn suspend(&mut self, enabled: bool) -> bool {
        let release = matches!(self, Self::Idle) && enabled;
        if release || matches!(self, Self::Waking(_)) {
            *self = Self::Asleep;
        }
        release
    }

    fn wake(&mut self, now: Instant) {
        if matches!(self, Self::Asleep) {
            *self = Self::Waking(now + Duration::from_secs(5));
        }
    }

    fn ready(&mut self, now: Instant) -> bool {
        if matches!(self, Self::Waking(until) if now >= *until) {
            *self = Self::Idle;
        }
        matches!(self, Self::Idle)
    }
}

/// How long a login code is offered.
const CODE: Duration = Duration::from_secs(45);
/// How often to look for a new version, in milliseconds.
const LOOK: u64 = 6 * 60 * 60_000;

const CONFIG: &str = "config.toml";
const TODOS: &str = "todos.json";
const OWN: &str = "events.json";
const STASH: &str = "stash.json";
const SCREEN: &str = "screen.json";
const HABITS: &str = "habits.json";
const RECENT_TIMERS: &str = "recent-timers.json";
const USAGE: &str = "data-usage.json";
const LIMIT_HISTORY: &str = "limit-history.json";

/// What must be written to disk.
#[derive(Default)]
pub struct Unsaved {
    pub config: bool,
    pub todos: bool,
    pub own: bool,
    pub stash: bool,
    pub screen: bool,
    pub habits: bool,
    pub recent_timers: bool,
    pub usage: bool,
    pub limit_history: bool,
}

struct Placement {
    id: String,
    exe: Option<String>,
    extended: bool,
    monitor: isize,
    known: Vec<(isize, u32)>,
    since: Instant,
    launched: bool,
}

fn placement_exe(path: &str) -> bool {
    let p = Path::new(path);
    p.is_absolute()
        && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        && p.file_name().is_some_and(|name| !["update.exe", "consent.exe", "rundll32.exe", "applicationframehost.exe"].iter().any(|s| name.eq_ignore_ascii_case(s)))
}

impl Placement {
    fn fresh(&self, now: Instant) -> bool {
        now.duration_since(self.since) < Duration::from_secs(if self.extended { 12 } else { 8 })
    }
    fn matches(&self, id: &str, exe: &str) -> bool {
        if !self.id.is_empty() && self.id == id {
            return true;
        }
        self.extended && (smooth_core::tasks::is_profile(id, &self.id) || self.exe.as_ref().is_some_and(|hint| hint.eq_ignore_ascii_case(exe)))
    }
}

/// Something is being started. Until its window comes, the keyboard stays where it was, and that may be
/// with us. Windows lets the new window have it only sometimes: not after the next key, and that is
/// already the release of Enter; and not if a program hands the work to a copy that is running, as browsers do.
struct Passing {
    /// Who had the keyboard at the start, and who gets it back if nothing comes.
    holder: isize,
    before: isize,
    /// The windows that were open then.
    known: Vec<isize>,
}

#[derive(Debug, PartialEq, Eq)]
enum Handoff {
    Leave,
    Activate,
    Choose,
    Observe,
}

impl Passing {
    /// A flash can also come from an unrelated, already open app. Only check
    /// stacking for a newly visible task, not for every request for attention.
    fn handoff(&self, h: isize, front: isize, new_task: bool) -> Handoff {
        if h == 0 || h == self.holder {
            return Handoff::Leave;
        }
        match (front == self.holder, new_task) {
            (true, true) => Handoff::Choose,
            (true, false) => Handoff::Activate,
            (false, true) if front == h => Handoff::Observe,
            _ => Handoff::Leave,
        }
    }
}

/// Replace the pictures of the screens. Returns whether any of them changed.
fn replace_pictures(have: &mut HashMap<isize, Rc<Bitmap>>, new: Vec<(isize, os::image::Pixels)>) -> bool {
    let same = new.len() == have.len() && new.iter().all(|(id, p)| have.get(id).is_some_and(|b| (b.w, b.h) == (p.w, p.h) && b.bgra == p.bgra));
    if !same {
        *have = new.into_iter().map(|(id, p)| (id, Bitmap::new(p.w, p.h, p.bgra))).collect();
    }
    !same
}

/// About the batteries of Bluetooth devices.
struct Devices {
    low: smooth_core::bluetooth::LowBatteries,
    changed: Option<Instant>,
    /// Whether Windows tells about those that come and go.
    watched: bool,
    /// One has come since they were read.
    fresh: bool,
    /// When to read them again.
    next: Instant,
}

pub struct Services {
    pub audio: Sender<audio::Cmd>,
    pub media: Sender<media::Cmd>,
    pub net: Sender<net::Cmd>,
    /// While something needs them.
    pub notes: Option<Sender<notify::Cmd>>,
    /// The same for the numbers on the icons.
    pub badges: Option<Sender<notify::Cmd>>,
    pub keyboard: Option<Sender<keyboard::Ask>>,
    pub desks: Option<os::desks::Watch>,
    privacy: Option<std::sync::Arc<os::privacy::Sessions>>,
    pub light: Sender<power::Cmd>,
    pub power: Sender<power::Pick>,
    pub stats: Sender<Option<stats::Ask>>,
    exclusive: Sender<isize>,
    pub clips: Sender<Vec<String>>,
    pub loader: Loader,
    picture_pending: bool,
}
impl Services {
    pub fn notes(&self, c: notify::Cmd) {
        if let Some(to) = &self.notes {
            let _ = to.send(c);
        }
    }
}

/// How it was started.
#[derive(Clone, Copy, Default)]
pub struct Run {
    /// Beside the Windows taskbar: no keys taken, nothing hidden.
    pub trial: bool,
    /// Never take the keyboard; for automatic checks.
    pub hands_off: bool,
    /// Only on these screens: the first is bit 0. None of them means whatever the settings say.
    pub screens: u32,
}

#[derive(Clone, Copy)]
pub struct SettingsPlace {
    page: Page,
    group: usize,
    monitor: isize,
    scroll: f32,
    turn: u64,
}

impl SettingsPlace {
    fn still_current(&self, turn: u64, shown: &Shown) -> bool {
        self.turn == turn && shown.panel.is_none() && shown.menu.is_none() && shown.parked.is_none()
    }

    fn destination(&self, bars: &[isize], game: bool, covered: &[isize]) -> Option<isize> {
        if game {
            return None;
        }
        if bars.contains(&self.monitor) {
            (!covered.contains(&self.monitor)).then_some(self.monitor)
        } else {
            bars.iter().find(|m| !covered.contains(m)).copied()
        }
    }
}

/// One shell query in flight at most, even across displays and move events.
#[derive(Default)]
struct Exclusive {
    pending: bool,
    answer: Option<(isize, bool, Instant)>,
}

impl Exclusive {
    fn check(&mut self, front: isize, now: Instant, to: &Sender<isize>) -> bool {
        let cached = self.answer.filter(|a| a.0 == front);
        if !self.pending && cached.is_none_or(|a| now.duration_since(a.2) >= Duration::from_millis(500)) {
            self.pending = to.send(front).is_ok();
        }
        cached.is_some_and(|a| a.1)
    }
    fn finish(&mut self, front: isize, on: bool, current: isize, now: Instant) -> bool {
        self.pending = false;
        if front != current {
            self.answer = None;
            return true;
        }
        let was = self.answer.is_some_and(|a| a.0 == front && a.1);
        self.answer = Some((front, on, now));
        was != on
    }
}

pub struct App {
    pub gfx: Rc<Gfx>,
    pub st: State,
    pub motion: Motion,
    pub run: Run,
    pub link: Link,
    rx: Receiver<Msg>,
    host: isize,
    pub to: Services,
    pub screens: Vec<Overlay>,
    pub shown: Shown,
    /// Don't resurrect settings over a panel the user opened while choosing a file.
    pub(crate) panel_turn: u64,
    pub dirty: u32,
    /// How many times something of the network was switched on or off.
    pub switched: u32,
    /// Whether the audio thread keeps an eye on the microphones.
    microphones: bool,
    /// What the network thread keeps an eye on.
    watched: net::Watch,
    timers: Vec<(Tick, Instant)>,
    /// What to show if no other song follows.
    next_track: Option<media::Track>,
    pub unsaved: Unsaved,
    writer: store::Writer,
    lister: wins::Lister,
    pub desktop: taskbar::Desktop,
    pub minimized_groups: taskbar::Desktop,
    walls: HashMap<isize, Rc<Bitmap>>,
    sampler: crate::band::Sampler,
    /// How full each limit was at the last look: account, limit, length.
    used_up: HashMap<(String, String, i64), f32>,
    /// When T3 Code last wrote something.
    agents_at: Option<(u64, std::time::SystemTime)>,
    /// The app whose message was clicked, and the window that was in front then.
    pub unanswered: Option<(String, isize)>,
    // The pointer and the keyboard.
    pub hover: Option<(isize, Slot, Option<Place>)>,
    /// This hover has not yet had a chance to show its app's windows.
    pub deferred_preview: bool,
    /// Another program's file or text hangs on it, over our windows.
    pub dropping: bool,
    /// A file resting on a preview arrow turns just one page until it leaves.
    pub drag_pager: Option<(isize, Rect)>,
    /// The list whose edge it is at.
    pub edge: Option<(isize, Slot, crate::surface::ScrollList)>,
    /// The window that is shown whole while pointing at its preview, or 0 for the desktop.
    pub peeked: Option<isize>,
    /// The monitor and corner currently holding a temporary desktop preview.
    pub corner_peek: Option<(isize, usize)>,
    /// Where it is, on which input window.
    pub pointer: Option<(isize, f32, f32)>,
    /// Where the last event had it, on the desktop.
    pub last: (i32, i32),
    /// Position at the last keyboard or wheel choice; hover waits until the pointer moves.
    pub switch_cursor: Option<(i32, i32)>,
    /// A swipe belongs to one switcher session, never to the bar underneath.
    pub switch_steps: smooth_core::wheel::Steps,
    /// Where and when a click opened the panel.
    pub opened: Option<((i32, i32), Instant)>,
    /// The screen the windows to choose from were gathered for.
    pub switch_on: isize,
    /// A grid opened without an Alt chord receives ordinary focused key events.
    pub switch_button: bool,
    choice: Option<wins::Activation>,
    /// The finger on a touch screen.
    pub finger: Option<crate::input::Touching>,
    pub pen: Option<crate::input::Stroke>,
    /// Where it was last, and when. The pointer stays behind while a finger is used.
    pub touched: Option<((i32, i32), Instant)>,
    /// The window for which the keyboard on the screen was called.
    pub keyboard: Option<isize>,
    /// Parts of a wheel step not used yet.
    pub turned: i32,
    pub app_turn: crate::input::AppTurn,
    pub window_turn: i32,
    /// The wheel where a whole swipe is one step.
    pub steps: smooth_core::wheel::Steps,
    /// The window the wheel went to last, and when.
    pub flipped: Option<(isize, Instant)>,
    pub grab: crate::input::Grab,
    pub focus_tray: bool,
    pub focus_preview: Option<isize>,
    pub focus: Option<(isize, Slot, Place)>,
    /// What the place with the focus is called.
    pub focus_name: String,
    /// The last key pressed what has the focus, so the letter it makes is not for the field.
    pub key_used: bool,
    /// The panel was opened by pointing, so it leaves with the pointer and never takes the keyboard.
    pub soft: bool,
    /// Start is waiting for the first character: input window, previous focus, button.
    pub start_hover: Option<(isize, isize, Rect)>,
    /// Whose keyboard it was before a panel took it.
    pub before: isize,
    active: bool,
    tray_menu: Option<TrayMenu>,
    passing: Option<Passing>,
    placements: Vec<Placement>,
    // The world outside.
    /// Screens covered by something that is full screen, and those where a window reaches the bar.
    pub covered: Vec<isize>,
    reached: Vec<isize>,
    last_cover_check: Instant,
    /// The screen where the pointer called the bar back.
    pub revealed: Option<isize>,
    bar_toggle: BarToggle,
    fullscreen_edge: FullscreenEdge,
    corner: Option<CornerVisit>,
    pub desk_key: Option<(usize, Instant)>,
    pub game: bool,
    /// A full-screen game, even if the user wants the bar shortcuts to stay active.
    pub(crate) fullscreen_game: bool,
    /// Windows is in Xbox mode, which has no place for a taskbar.
    xbox: bool,
    exclusive: Exclusive,
    visible: bool,
    session_locked: bool,
    /// Only the minute tick advances this, not a clock refresh or an open panel.
    minute_day: i64,
    water: WaterReminder,
    /// How often the computer was measured since the numbers came into view.
    looks: u32,
    /// The player whose sound moves the bars.
    listening: Option<String>,
    /// Whether the volume of single programs can be seen.
    mixing: bool,
    /// Songs whose words were asked for, `None` until there is an answer.
    songs: HashMap<String, Option<Vec<Song>>>,
    lyric_display: media::LyricDisplay,
    /// The song to ask for next.
    wish: String,
    /// Whether somebody can see the words.
    sings: bool,
    used: (String, i64),
    /// The last notification shown, and when.
    said: Option<RecentNotice>,
    /// How many times in a row the screens could not be set up.
    failed: u32,
    sleep_handoff: SleepHandoff,
    charge_cycle: ChargeCycle,
    /// How often in a row not everything could be painted.
    unpainted: u32,
    pub tray_click: Option<(tray::IconId, Instant)>,
    /// A successful first click, consumed on the next press. Windows times the pair.
    pub launch_click: Option<(isize, String)>,
    pub tray_hover: tray::Hover,
    /// Apps being started, how many windows each had before, and how many hops are left.
    starting: Vec<(String, usize, u32)>,
    pub switch_all: Vec<isize>,
    /// The windows by when they were used, the last one first. Also those that are in no list right now, because they
    /// are on another virtual desktop.
    pub recent: Vec<isize>,
    // What was copied; see `clips`.
    pub pasting: Option<crate::clips::Pasting>,
    pub flight: Option<crate::clips::Flight>,
    pub shots: smooth_core::stash::ShotOffers,
    /// The Start menu of Windows; see `start`.
    pub theirs: crate::start::Theirs,
    /// What Windows shows the volume in, and whether the pill does it instead.
    bubble: (isize, smooth_core::bubble::Bubble),
    /// Where the sound went when it was last heard of.
    output: String,
    banner: smooth_core::banner::Banner,
    /// The last version of a screenshot that is being drawn on.
    pub sketch: Option<u64>,
    /// What is being dragged into another program.
    pub taking: Option<crate::clips::Taking>,
    /// Bring what is selected into view after the next painting.
    pub reveal: bool,
    /// One of our own events that was just written down, to scroll to.
    pub written: Option<usize>,
    apps_at: Option<Instant>,
    missing_icons: crate::icons::Missing,
    bin_busy: bool,
    /// How long to wait before each further look at them, the next one last.
    apps_again: Vec<u64>,
    /// When the settings file was written that we know.
    config_at: Option<SystemTime>,
    devices: Devices,
    /// About updates, from one run to the next.
    memory: Memory,
    /// The pins the order of the apps was made for.
    pins_were: Vec<String>,
    quit: bool,
}

pub fn file(name: &str) -> PathBuf {
    util::data_dir().join(name)
}

fn written(path: &Path) -> Option<SystemTime> {
    path.metadata().ok()?.modified().ok()
}

#[derive(Default)]
struct ChargeCycle {
    reached_full: bool,
    resumed: Option<Instant>,
}

impl ChargeCycle {
    fn update(&mut self, previous: Option<BatteryNews>, before: Option<power::Battery>, after: Option<power::Battery>) -> Option<BatteryNews> {
        let next = BatteryNews::updated(previous, before, after);
        let b = after?;
        // A maintenance top-up is not a second charge. Missing samples do not
        // reset the latch; only an actual unplug starts another cycle.
        let already_full = self.reached_full;
        self.reached_full = b.plugged && (already_full || b.percent == 100);
        next.filter(|n| n.change != BatteryChange::Full || !already_full || Some(*n) == previous)
    }
    fn quiet_after_wake(&self, now: Instant) -> bool {
        self.resumed.is_some_and(|t| now.duration_since(t) < Duration::from_secs(4))
    }
}

fn power_source_changed(before: Option<power::Battery>, after: Option<power::Battery>) -> bool {
    before.map(|b| (b.plugged, b.saver)) != after.map(|b| (b.plugged, b.saver))
}
fn keep_seek(key: u64, held: &media::Track, update: &mut media::Track) {
    if held.seekable(key) && update.seekable(key) {
        (update.position, update.at) = (held.position, Instant::now());
    }
}

/// What a song is remembered by.
fn song_key(t: &media::Track) -> String {
    // A short preview and the full recording can have identical credits. A
    // negative lookup for one must not block the other, even while in flight.
    let seconds = if lyrics::searchable(&t.title, t.matching_artist(), t.duration) { t.duration.round() as u32 } else { 0 };
    format!("{}\n{}\n{seconds}", t.title, t.matching_artist())
}

/// The names of the apps that share a program with others, for `tasks::match_window`.
fn shared(apps: &[os::apps::App]) -> Vec<&str> {
    apps.iter().map(|a| if a.shared { a.name.as_str() } else { "" }).collect()
}

impl App {
    pub fn new(run: Run, keep_taskbar: bool) -> Result<App> {
        let _ = std::fs::create_dir_all(util::data_dir());
        let config_at = written(&file(CONFIG));
        let cfg = Config::load(&file(CONFIG));
        let look = util::system_look();
        win::register()?;
        let host = win::host()?;
        win::accept_sessions(host, cfg.alerts.local_agents != Agents::Off);
        let (link, rx) = Link::new(host);
        let gfx = initial_graphics(Gfx::new, std::thread::sleep)?;
        gfx.shared.set_family(&cfg.look.font);
        let mut st = State::new(cfg, look);
        st.keep_taskbar = keep_taskbar;
        jobs::user_name(&link, util::user_name);
        st.todos = store::load(&file(TODOS));
        st.own = store::load(&file(OWN));
        st.stash = store::load(&file(STASH));
        st.stash.most = Some(st.cfg.feeds.remember);
        st.screen = store::load(&file(SCREEN));
        st.habits = store::load(&file(HABITS));
        if st.cfg.ai.history {
            st.limit_history = store::load(&file(LIMIT_HISTORY));
        }
        if st.cfg.bar.data_usage {
            st.usage = store::load(&file(USAGE));
        }
        if st.cfg.home.timer_history {
            st.recent_timers = timer_history(store::load::<Vec<i64>>(&file(RECENT_TIMERS)));
        }
        st.contrast = util::contrast();
        st.cleartype = util::cleartype();
        st.battery = power::battery();
        st.claude_ready = crate::install::claude_ready();
        st.autostart = crate::install::autostart();
        st.windows_badges = tray::badges_wanted();
        st.installed = crate::install::installed();
        media::filter(&st.cfg.pill);
        let to = Services {
            audio: audio::start(link.post(Msg::Sound)),
            media: media::start(link.post(Msg::Track), link.post(Msg::Players)),
            net: net::start(link.post(Msg::Net), link.post(|()| Msg::Device)),
            notes: st.cfg.reads_notifications().then(|| notify::start(link.post(Msg::Notes))),
            badges: st.show_badges().then(|| badges::start(link.post(Msg::Numbers))),
            keyboard: None,
            desks: None,
            privacy: None,
            light: power::brightness(link.post(Msg::Screens)),
            power: power::schemes(link.post(Msg::Schemes)),
            stats: jobs::stats(&link),
            exclusive: jobs::exclusive(&link),
            clips: jobs::clips(&link),
            loader: Loader::new(&link),
            picture_pending: false,
        };
        let writer = {
            let link = link.clone();
            store::Writer::new(move |p| link.send(Msg::NotSaved(p.to_path_buf())))
        };
        let mut a = App {
            gfx,
            minute_day: st.now.div_euclid(86_400),
            water: WaterReminder::default(),
            st,
            motion: Motion::default(),
            run,
            link,
            rx,
            host,
            to,
            screens: vec![],
            shown: Shown::default(),
            panel_turn: 0,
            dirty: topic::ALL,
            switched: 0,
            microphones: false,
            watched: Default::default(),
            timers: vec![],
            next_track: None,
            unsaved: Unsaved::default(),
            writer,
            lister: wins::Lister::default(),
            desktop: taskbar::Desktop::default(),
            minimized_groups: taskbar::Desktop::default(),
            walls: HashMap::new(),
            sampler: Default::default(),
            used_up: HashMap::new(),
            agents_at: None,
            unanswered: None,
            hover: None,
            deferred_preview: false,
            edge: None,
            dropping: false,
            drag_pager: None,
            peeked: None,
            corner_peek: None,
            pointer: None,
            last: (0, 0),
            switch_cursor: None,
            switch_steps: Default::default(),
            opened: None,
            switch_on: 0,
            switch_button: false,
            choice: None,
            finger: None,
            pen: None,
            touched: None,
            keyboard: None,
            key_used: false,
            turned: 0,
            app_turn: Default::default(),
            window_turn: 0,
            steps: Default::default(),
            flipped: None,
            grab: crate::input::Grab::None,
            focus_tray: false,
            focus_preview: None,
            focus: None,
            focus_name: String::new(),
            soft: false,
            start_hover: None,
            before: 0,
            passing: None,
            placements: vec![],
            active: false,
            tray_menu: None,
            covered: vec![],
            reached: vec![],
            last_cover_check: Instant::now(),
            revealed: None,
            bar_toggle: BarToggle::default(),
            fullscreen_edge: FullscreenEdge::default(),
            corner: None,
            desk_key: None,
            game: false,
            fullscreen_game: false,
            xbox: false,
            exclusive: Exclusive::default(),
            visible: true,
            session_locked: false,
            looks: 0,
            listening: None,
            mixing: false,
            songs: HashMap::new(),
            lyric_display: Default::default(),
            wish: String::new(),
            sings: false,
            used: (String::new(), util::now()),
            said: None,
            failed: 0,
            sleep_handoff: SleepHandoff::default(),
            charge_cycle: ChargeCycle::default(),
            unpainted: 0,
            tray_click: None,
            launch_click: None,
            tray_hover: Default::default(),
            starting: vec![],
            switch_all: vec![],
            recent: vec![],
            pasting: None,
            flight: None,
            shots: Default::default(),
            theirs: Default::default(),
            bubble: Default::default(),
            output: String::new(),
            banner: Default::default(),
            sketch: None,
            taking: None,
            reveal: false,
            written: None,
            apps_at: None,
            missing_icons: Default::default(),
            bin_busy: false,
            apps_again: vec![],
            config_at,
            devices: Devices { watched: false, fresh: false, next: Instant::now(), low: Default::default(), changed: None },
            memory: store::load(&crate::update::memory_file()),
            pins_were: vec![],
            quit: false,
        };
        a.tidy();
        if a.st.screen.trim_visits(&a.st.cfg.search) {
            a.unsaved.screen = true;
            a.after(Tick::Save, 1000);
        }
        if a.st.stash.forget_codes() {
            a.unsaved.stash = true;
            a.after(Tick::Save, 1000);
        }
        crate::clips::sweep(&a.st.stash);
        a.look();
        a.windows();
        if a.build().is_ok() {
            // Reserve space only after asking Explorer to hide its bar.
            a.take_over();
        } else {
            // At sign-in Windows may not yet have a display. Leave Explorer in
            // charge and reuse the normal recovery path, without restarting workers.
            a.failed = GIVE_BACK;
            a.after(Tick::Display, 1000);
        }
        // Everything else arrives while the bar is already there.
        a.banners();
        wins::watch(a.link.post(Msg::Windows));
        wins::watch_xbox(a.link.post(Msg::Xbox));
        a.to.privacy = os::privacy::watch_with_sessions(a.link.post(Msg::InUse), a.st.cfg.feeds.mic_sessions);
        if a.st.cfg.alerts.downloads {
            os::downloads::watch(a.link.post(Msg::Downloaded));
        }
        os::apps::watch(a.link.post(|()| Msg::AppsChanged));
        os::files::watch(&util::data_dir(), a.link.post(|()| Msg::DataChanged));
        a.refresh_apps();
        a.refresh_pin_links();
        os::wallpaper::watch(a.link.post(|()| Msg::DesktopChanged));
        a.wallpaper();
        a.power();
        let now = Instant::now();
        for t in [Tick::Minute, Tick::Weather, Tick::Calendars, Tick::Github, Tick::Limits, Tick::Agents, Tick::Look] {
            a.at(t, now);
        }
        a.look_at_keyboard();
        a.look_for_drives();
        a.arrived();
        a.welcome();
        Ok(a)
    }

    fn welcome(&mut self) {
        if !self.screens.is_empty() && !self.st.cfg.general.welcomed && !self.run.hands_off {
            self.open(What::Welcome(0), None, None);
        }
    }

    // Time.

    /// Do this at `when`; an earlier appointment is kept.
    pub fn at(&mut self, t: Tick, when: Instant) {
        match self.timers.iter_mut().find(|x| x.0 == t) {
            Some(x) => x.1 = x.1.min(when),
            None => self.timers.push((t, when)),
        }
    }
    pub fn after(&mut self, t: Tick, ms: u64) {
        self.at(t, Instant::now() + Duration::from_millis(ms));
    }
    /// Do this `ms` from now, however often it was asked for before.
    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.after(t, ms);
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    pub fn waiting(&self, t: Tick) -> bool {
        self.timers.iter().any(|x| x.0 == t)
    }

    pub fn main_loop(&mut self) {
        while !self.quit {
            let next = self.settle();
            // The compositor sends what was changed from inside `GetMessageW`. Waiting in any
            // other way, however similar, leaves its changes lying around until something else happens.
            unsafe {
                let mut m = MSG::default();
                let due = next.is_some_and(|t| t <= Instant::now());
                if !due {
                    let ms = next.map_or(60_000, |t| t.saturating_duration_since(Instant::now()).as_millis().min(60_000) as u32 + 1);
                    SetTimer(Some(util::hwnd(self.host)), 1, ms, None);
                    if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                        self.quit = true;
                    }
                    // Without this the key that wakes us up types nothing.
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                self.event(e);
            }
            self.link.awake();
            while let Ok(m) = self.rx.try_recv() {
                self.message(m);
            }
            let now = Instant::now();
            // A zero-delay callback must not starve the next Windows message.
            for _ in 0..self.timers.len() {
                let Some(t) = pop_due(&mut self.timers, now) else { break };
                self.tick(t);
            }
        }
        self.leave();
    }

    /// Repaint what changed and find out when something happens next.
    fn settle(&mut self) -> Option<Instant> {
        self.restore_settings();
        if self.dirty != 0 {
            // Both expiry and dismissal reach here before the next paint.
            if self.visible && self.st.waiting() && self.st.toast.is_none() && self.st.code.is_none() {
                let quiet = self.quiet();
                if let Some(n) = self.st.next_notice(Instant::now(), quiet) {
                    self.present_notice(n);
                }
            }
            if self.st.cfg.alerts.local_agents != Agents::Off && (self.st.sessions.waiting() || matches!(&self.st.toast, Some(Toast { to: To::LocalSession(_), .. }))) {
                self.local_notices();
            }
            if self.devices.changed.is_some() {
                self.device_notices();
            }
            if self.dirty & topic::TRAY != 0 {
                self.check_tray();
            }
            self.aside();
            let dirty = std::mem::take(&mut self.dirty);
            self.refresh(dirty);
            if self.renew_tip() {
                self.refresh(topic::VIEW);
            }
        }
        if self.peeked.is_some_and(|h| !self.looks_at(h)) {
            self.end_peek();
        }
        let now = Instant::now();
        let mut next = None::<Instant>;
        for s in &mut self.screens {
            if let Some(t) = s.tick(now) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        // Scrolling paints on its own, without a refresh.
        self.fetch();
        self.timers.iter().map(|t| t.1).chain(next).chain(smooth_compose::glass::settle_springs(now)).min()
    }

    fn measure_previews(&mut self) -> bool {
        let Some((id, monitor, _)) = self.shown.window_preview(&self.st) else {
            self.st.preview_aspects.clear();
            return false;
        };
        let Some(screen) = self.screen(monitor) else { return false };
        let list = self.st.previews_on(id, monitor);
        if self.st.more_preview.is_some() && (list.is_empty() || !self.st.previewed(id, monitor)) {
            self.close_more_preview();
            return true;
        }
        let (page, _, count) = views::widgets::preview_range_for(&self.st, screen.ctx, id, list.len());
        let mut aspects = HashMap::new();
        if !self.st.cfg.bar.preview_list && !self.st.private_previews(monitor) {
            for w in list.into_iter().skip(page * count).take(count) {
                if let Some(ratio) = wins::preview_aspect(w) {
                    aspects.insert(w.hwnd, ratio);
                }
            }
        }
        self.st.preview_page = page;
        if aspects == self.st.preview_aspects {
            return false;
        }
        self.st.preview_aspects = aspects;
        true
    }

    fn refresh(&mut self, mut dirty: u32) {
        let preview = self.preview_controls();
        // Remember the page actually drawn when closing the last window on a page.
        if dirty & (topic::APPS | topic::PLAYERS | topic::VIEW) != 0 && self.measure_previews() {
            dirty |= topic::APPS;
        }
        let mut failed = false;
        let mut whole = dirty == topic::ALL;
        for s in &mut self.screens {
            failed |= s.refresh(&self.st, self.motion, &self.shown, dirty).is_err();
        }
        // The graphics device can be taken away at any time: a driver update, a crash, sleep.
        if failed && self.gfx.recover() {
            for s in &mut self.screens {
                s.recover_thumbs();
            }
            self.restyle();
            (failed, whole) = (false, true);
            for s in &mut self.screens {
                failed |= s.refresh(&self.st, self.motion, &self.shown, topic::ALL).is_err();
            }
        }
        if !failed {
            self.st.settings_scroll = None;
            self.st.reveal_section = None;
            // Others may have been painted while the one that failed was not asked.
            if whole {
                self.unpainted = 0;
            }
        } else if self.unpainted < PAINT_AGAIN {
            // What has changed is forgotten by now, and a page may be half done, so everything starts over.
            self.after(Tick::Restyle, 250 << self.unpainted);
            self.unpainted += 1;
        }
        self.take_off();
        if std::mem::take(&mut self.reveal) {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.reveal(cx, &what)
                });
            }
        }
        if let Some(i) = self.written.take().and_then(|k| self.st.agenda(self.st.day).iter().position(|e| e.4 == Some(k))) {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.reveal_event(cx, &what, i)
                });
            }
        }
        if !failed && !self.run.hands_off && !self.st.tray.is_empty() {
            // The main bar wins among mirrors; an open grid wins over any bar.
            let bars = self.screens.iter().rev().flat_map(|s| s.tray_places(&self.st, false));
            let panel = self.shown.panel.as_ref().and_then(|p| self.screen(p.monitor));
            tray::place_icons(bars.chain(panel.into_iter().flat_map(|s| s.tray_places(&self.st, true))));
        }
        self.check_focus(preview);
        // A replacement can arrive under a stationary pointer.
        self.transient_hover();
        self.desktop_buttons();
        self.demand();
        self.aim();
        crate::uia::publish(self);
    }

    fn schedule_icons(&mut self) {
        self.cancel(Tick::RetryIcons);
        if let Some(when) = self.missing_icons.next() {
            self.at(Tick::RetryIcons, when);
        }
    }

    /// Load the pictures that were missing while painting.
    fn fetch(&mut self) {
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        if !wanted.is_empty() {
            self.thin_out();
        }
        for k in wanted {
            // Remember that it is on its way, or it would be asked for with every repaint.
            if let std::collections::hash_map::Entry::Vacant(slot) = self.st.icons.borrow_mut().entry(k.clone()) {
                slot.insert(None);
                let window = if let Some((pid, hwnd, _)) = crate::icons::window_source(&k) {
                    let source = crate::icons::Window { pid, hwnd };
                    self.st.owns_icon(&k, source).then_some(source)
                } else {
                    self.st
                        .tasks
                        .iter()
                        .find(|t| t.id == k)
                        .and_then(|t| t.windows.first())
                        .and_then(|h| self.st.wins.iter().find(|w| w.hwnd == *h))
                        .filter(|w| !State::console_host(&w.exe) && !State::console_host(&k))
                        .map(Into::into)
                };
                self.to.loader.load(k, window);
            }
        }
    }

    /// Can one of these islands be seen on some screen? One that found no room there cannot. Next to a game it can, on
    /// another screen.
    fn shows(&self, which: impl Fn(Island) -> bool) -> bool {
        self.visible
            && self
                .screens
                .iter()
                .any(|s| s.bar.iter().any(|b| s.side.shows(b.0) && (which(b.0) || self.st.cfg.bar.combined() && b.0.meter() && self.st.visible_islands(s.m.id).any(|i| i.meter() && which(i)))))
    }
    fn watches(&self, meter: Island) -> bool {
        let bar = &self.st.cfg.bar;
        let enabled = match meter {
            Island::Memory => bar.memory_alert,
            Island::Cpu => bar.cpu_alert,
            _ => false,
        };
        self.visible && enabled && bar.zone(meter).is_some() && self.screens.iter().any(|s| bar.is_on(meter, self.st.key(s.m.id)))
    }

    fn meter_sample(&mut self, meter: Island, used: u64, total: u64) {
        let relevant = |i: Island| i == meter || self.st.cfg.bar.combined() && i.meter();
        let held = self.panel() == Some(&What::Meters) || matches!(self.hover, Some((_, Slot::Bar(i), _)) if relevant(i)) || matches!(self.panel(), Some(What::Widget(i)) if relevant(*i));
        let alert = if meter == Island::Cpu { &mut self.st.cpu_alert } else { &mut self.st.memory_alert };
        if alert.observe(used, total, held, Instant::now()) {
            self.dirty |= topic::VIEW | topic::STATS;
        }
    }

    fn schedule_stats(&mut self) {
        let reading = reading_meter(self.visible, live_meter(self.panel(), self.st.process_list.paused));
        if let Some(ms) = measure_every(self.shows(Island::meter), reading, self.game, self.looks) {
            self.cancel(Tick::MeterAlerts);
            if !self.waiting(Tick::Stats) {
                self.after(Tick::Stats, ms);
            }
        } else {
            self.cancel(Tick::Stats);
            let cpu = self.watches(Island::Cpu);
            if cpu || self.watches(Island::Memory) {
                if cpu && !self.waiting(Tick::MeterAlerts) {
                    self.st.stats.cpu_ticks = stats::cpu_times();
                }
                self.after(Tick::MeterAlerts, 5000);
            } else {
                self.cancel(Tick::MeterAlerts);
            }
            if std::mem::take(&mut self.looks) > 0 {
                self.st.usage.observe(self.st.today(), None);
                self.st.reset_traffic();
                let _ = self.to.stats.send(None);
            }
        }
    }

    /// Start and stop whatever costs something, depending on what is on show.
    fn demand(&mut self) {
        self.media_keys();
        if self.st.cfg.ai.magpie && self.st.cfg.ai.live && !self.game && self.shows(|i| i == Island::Pill) {
            if !self.st.live_loading && !self.waiting(Tick::Live) {
                self.after(Tick::Live, 0);
            }
        } else {
            self.cancel(Tick::Live);
            if std::mem::take(&mut self.st.live_loading) {
                jobs::LIVE.next();
            }
            if self.st.live.take().is_some() {
                self.dirty |= topic::PILL;
            }
        }
        self.schedule_stats();
        let playful = self.st.cfg.pill.playful && !self.game && self.st.moves() && !self.st.saving() && self.shows(|i| i == Island::Pill);
        let seconds = self.st.cfg.status.seconds
            && self.st.cfg.status.shows(Symbol::Clock)
            && (self.shows(|i| matches!(i, Island::Status | Island::Clock)) || self.visible && self.screens.iter().any(|s| s.side == Side::Clock));
        if !(playful || seconds) {
            self.cancel(Tick::Clock);
        } else if !self.waiting(Tick::Clock) {
            self.after(Tick::Clock, 0);
        }
        self.look_at_devices();
        if self.hub_visible() && !self.st.hub.busy {
            self.at(Tick::BatteryHub, self.st.hub.checked.map_or_else(Instant::now, |t| t + Duration::from_secs(60)));
        } else {
            self.cancel(Tick::BatteryHub);
        }
        let microphones = self.shows(|i| i == Island::Microphone) || matches!(self.panel(), Some(What::Quick(Quick::Main))) && self.st.cfg.quick.tiles.contains(&Tile::Microphones);
        if std::mem::replace(&mut self.microphones, microphones) != microphones {
            let _ = self.to.audio.send(audio::Cmd::WatchMicrophones(microphones));
        }
        let mixing = match self.panel() {
            Some(What::Quick(Quick::Sound)) => true,
            Some(What::Quick(Quick::Main)) => self.st.mixer,
            Some(What::Home) => self.st.cfg.home.media && self.st.track.is_some(),
            Some(What::Player) => true,
            _ => false,
        };
        if mixing != std::mem::replace(&mut self.mixing, mixing) {
            let _ = self.to.audio.send(audio::Cmd::Watch(mixing));
        }
        let sings = self.sings();
        if sings && !self.sings {
            self.later(Tick::Line, 0);
        } else if let Some(ms) = self.st.next_line().filter(|_| sings) {
            self.later(Tick::Line, ms);
        } else {
            self.cancel(Tick::Line);
        }
        self.sings = sings;
        let mut corners = false;
        let mut desk_actions = false;
        for s in &self.screens {
            let actions = self.st.cfg.bar.corners_on(self.st.key(s.m.id));
            corners |= actions.iter().any(|a| *a != HotAction::Off);
            desk_actions |= actions.iter().any(|a| matches!(a, HotAction::Previous | HotAction::Next));
        }
        if corners && self.visible && !self.run.hands_off && !self.run.trial {
            self.after(Tick::HotCorner, 100);
        } else {
            self.cancel(Tick::HotCorner);
            self.corner = None;
        }
        let desk_menu = [Island::Desktops, Island::TaskView].iter().any(|i| self.st.cfg.bar.zone(*i).is_some());
        if !desk_actions && !self.st.cfg.general.desk_keys && !desk_menu && self.st.cfg.bar.scrolling != Scrolling::Desktops {
            self.to.desks = None;
        } else if self.to.desks.is_none() {
            self.to.desks = os::desks::watch(self.link.post(Msg::Desks));
        }
        // The second hand: a running timer, or a song that is being looked at.
        let card = self.music_card();
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing && t.duration > 0.);
        if self.waiting_for_timeline() {
            if !self.waiting(Tick::LyricTimeline) {
                self.after(Tick::LyricTimeline, 15_000);
            }
        } else {
            self.cancel(Tick::LyricTimeline);
        }
        let running = self.st.timer.as_ref().filter(|t| t.paused.is_none()).map(|t| t.left());
        if let Some(left) = running {
            let ms = left.subsec_millis() as u64;
            let up = self.st.timer.as_ref().is_some_and(|t| t.counts_up());
            self.after(
                Tick::Second,
                if up {
                    1002 - ms
                } else if ms > 988 || left.is_zero() {
                    1
                } else {
                    ms + 2
                },
            );
        } else if (card || self.progress()) && playing {
            self.after(Tick::Second, 1000);
        }
        let light = self.tells_brightness();
        let volume = self.tells_volume();
        if !volume && self.bubble.0 != 0 {
            self.bubble = Default::default();
        }
        smooth_platform::indicator::replace(light, volume, || self.link.post(Msg::Brightness));
        // When does what the pill shows run out?
        let now = Instant::now();
        let st = &self.st;
        let ends = [
            st.volume_until,
            st.player_wheel.map(|w| w.until),
            self.shown.level.as_ref().map(|v| v.until),
            st.keyboard_until,
            st.song_until,
            st.light.map(|l| l.1),
            st.hint.as_ref().map(|h| h.until),
            st.battery_news.and_then(|n| n.shown.map(|(_, end)| end)),
            st.toast.as_ref().and_then(Toast::deadline),
            st.code.as_ref().map(|c| c.until),
            st.shot.map(|s| s.until),
            st.copy_notice.map(|(until, _)| until),
            st.gives_way(),
        ];
        // A slow repaint can cross a deadline. Run expiry once instead of
        // stranding the queue behind a toast that is no longer visible.
        if st.waiting() && (st.toast.as_ref().is_some_and(|t| !t.active(now)) || st.code.as_ref().is_some_and(|c| c.until <= now)) {
            self.at(Tick::Pill, now);
        } else if let Some(t) = ends.into_iter().flatten().filter(|t| *t > now).min() {
            self.cancel(Tick::Pill);
            self.at(Tick::Pill, t);
        }
        // No audio capture when the last visible wave gives way to controls or a fullscreen app.
        let wave = self.st.cfg.pill.waveform && self.screens.iter().any(|s| s.has_wave());
        let dance = self.visible && playing && !self.motion.reduced && !self.st.saving() && wave;
        let player = self.st.track.as_ref().filter(|_| dance).map(|t| t.app.clone());
        if player != self.listening {
            self.listening = player.clone();
            if let Some(app) = player {
                audio::listen(app, self.link.post(Msg::Levels));
            } else {
                audio::stop_listening();
                self.st.levels = [0.0; os::audio::BANDS];
                let time = if self.motion.reduced { Duration::from_millis(1) } else { Duration::from_millis(250) };
                for s in &self.screens {
                    s.levels(&[0.0; 5], time);
                }
            }
        }
    }

    pub fn transient_hover(&mut self) {
        if self.st.toast.is_none() && self.st.volume_until.is_none() && self.st.light.is_none() {
            return;
        }
        let held = self.hover.and_then(|(win, slot, _)| {
            let screen = self.screens.iter().find(|s| s.input == win)?;
            if !self.visible || matches!(slot, Slot::Bar(i) if !screen.side.shows(i)) {
                return None;
            }
            let surface = screen.surface(slot)?;
            Some((&surface.what, &surface.page.out))
        });
        let now = Instant::now();
        let dragging = self.st.level_held && matches!(self.grab, crate::input::Grab::Slide(Slide::Volume | Slide::Brightness(_), ..));
        let over = matches!(held, Some((What::Island(Island::Pill), _)));
        let release = self.st.hold_level(over || dragging, now);
        let toast = self.st.toast.as_mut().and_then(|t| t.hold(points_at_notice(t, held), now));
        for until in [release, toast].into_iter().flatten() {
            self.at(Tick::Pill, until);
        }
    }

    fn tick(&mut self, t: Tick) {
        match t {
            Tick::FullscreenEdge => self.watch_fullscreen_edge(),
            Tick::HotCorner => {
                if self.visible && !self.run.hands_off && !self.run.trial {
                    self.after(Tick::HotCorner, 100);
                    self.hot_corner();
                }
            }
            Tick::DeskKey => {
                // Windows will not accept the navigation shortcut until both modifiers are up.
                if let Some((n, at)) = self.desk_key.take() {
                    if self.visible && !self.game && !self.run.trial && !self.run.hands_off && self.st.cfg.general.desk_keys && at.elapsed() < Duration::from_secs(2) {
                        if keys::modifiers_held() {
                            self.desk_key = Some((n, at));
                            self.after(Tick::DeskKey, 40);
                        } else if n < self.st.desks.all.len() {
                            self.next_desk(n as isize - self.st.desks.shown as isize);
                        }
                    }
                }
            }
            Tick::StartGroup => self.arm_start_group(),
            Tick::Minute => {
                let now = SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
                if self.st.sessions.expire(now.as_secs() as i64) {
                    self.dirty |= topic::LIMITS;
                }
                self.st.now = util::to_local(now.as_secs() as i64);
                self.after(Tick::Minute, next_minute(self.st.now, now.subsec_millis()));
                // Reuse the clock wakeup. Never move a target under the pointer or during a drag.
                if self.hover.is_none() && !self.interacting() {
                    self.st.pixel_step = (now.as_secs() / 180 % 8) as u8;
                }
                if self.st.cfg.look.auto_accent && self.st.contrast.is_none() {
                    let previous = self.st.pal.accent;
                    self.st.colour();
                    if self.st.pal.accent != previous {
                        self.restyle();
                    }
                }
                let was_day = std::mem::replace(&mut self.minute_day, self.st.now.div_euclid(86_400));
                self.remind(self.st.now, now.as_secs() as i64);
                let minutes = self.st.cfg.home.water_minutes;
                if minutes != 0 {
                    let active = self.visible && !self.game && !self.fullscreen_game && util::idle_seconds() < 180;
                    let free = active && self.st.toast.is_none() && self.st.code.is_none() && !self.st.waiting() && !self.quiet();
                    if self.water.due(Instant::now(), minutes, active, free) {
                        self.say(tr("Water reminder"), tr("Time to drink some water"));
                    }
                }
                self.dirty |= topic::CLOCK | topic::AGENDA;
                if self.st.now.div_euclid(86_400) != was_day {
                    self.dirty |= topic::GITHUB;
                    if !self.st.cfg.feeds.github.is_empty() {
                        self.later(Tick::Github, 0);
                    }
                }
                self.power();
                self.look_at_keyboard();
                self.screen_time();
                self.expire_clips();
                self.refresh_bin();
            }
            Tick::Clock => {
                self.st.now = util::local_now();
                self.dirty |= topic::SECOND;
                if self.st.cfg.pill.playful && !self.game {
                    self.dirty |= topic::PILL;
                }
                // Right when the second changes, or the clock would now and then skip one.
                let into = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_millis());
                self.after(Tick::Clock, 1005 - into as u64);
            }
            Tick::Second => {
                if self.st.timer.as_ref().is_some_and(|t| t.over()) {
                    self.timer_done();
                }
                let song = self.progress() || self.music_card();
                self.dirty |= topic::TIMER | if song { topic::MEDIA } else { 0 };
            }
            Tick::MeterAlerts => {
                let (cpu, memory) = (self.watches(Island::Cpu), self.watches(Island::Memory));
                if memory {
                    let (used, total) = stats::memory().unwrap_or_default();
                    if total > 0 {
                        (self.st.stats.mem_used, self.st.stats.mem_total) = (used, total);
                    }
                    self.meter_sample(Island::Memory, used, total);
                }
                if cpu {
                    let ticks = stats::cpu_times();
                    let (busy, total) = cpu_interval(self.st.stats.cpu_ticks, ticks);
                    self.st.stats.cpu_ticks = ticks;
                    if total > 0 {
                        self.st.stats.cpu = busy as f32 / total as f32;
                    }
                    self.meter_sample(Island::Cpu, busy, total);
                }
                if cpu || memory {
                    self.after(Tick::MeterAlerts, 5000);
                }
            }
            Tick::Stats => {
                if !self.visible {
                    return;
                }
                self.looks = self.looks.saturating_add(1);
                let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
                    Some(What::Widget(i)) => Some(*i),
                    _ => None,
                };
                let (disk, gpu) = (self.shows(|i| i == Island::Disk), self.shows(|i| i == Island::Gpu));
                let (disks, card) = (widget == Some(Island::Disk), widget == Some(Island::Gpu));
                let ask = stats::Ask {
                    performance: matches!(widget, Some(Island::Cpu | Island::Memory)),
                    disks: disks || disk,
                    disk_activity: disks || disk && self.st.cfg.bar.disk == DiskShows::Activity,
                    disk_speed: disks || disk && self.st.cfg.bar.disk == DiskShows::Speed,
                    disk_temperature: disks || disk && self.st.cfg.bar.disk == DiskShows::Temperature,
                    remote_space: if disks {
                        smooth_core::config::Bar::ALL_DRIVES.into()
                    } else if disk && self.st.cfg.bar.disk == DiskShows::Free {
                        self.st.cfg.bar.drive.clone()
                    } else {
                        String::new()
                    },
                    adapter: self.st.cfg.bar.adapter.clone(),
                    graphics_card: self.st.cfg.bar.graphics_card.clone(),
                    gpu: card || gpu,
                    celsius: card || gpu && matches!(self.st.cfg.bar.gpu, GpuShows::Temperature | GpuShows::All),
                    top: ranking(live_meter(self.panel(), self.st.process_list.paused)).map(|by| (by, self.st.wins.iter().map(|w| w.pid).collect())),
                };
                let _ = self.to.stats.send(Some(ask));
            }
            Tick::Song => {
                let t = self.next_track.take();
                self.track(t);
            }
            Tick::Pill => {
                let now = Instant::now();
                if !self.st.level_held {
                    self.st.volume_until.take_if(|until| *until <= now);
                    if self.st.light.take_if(|l| l.1 <= now).is_some() {
                        self.st.light_monitor = None;
                    }
                }
                self.st.player_wheel.take_if(|w| w.until <= now);
                if self.shown.level.as_ref().is_some_and(|v| v.until <= now) {
                    self.shown.level = None;
                }
                self.st.toast.take_if(|t| !t.active(now));
                if self.st.code.as_ref().is_some_and(|c| c.until <= now) {
                    self.st.code = None;
                    if self.soft && self.panel() == Some(&What::Code) {
                        self.close(false);
                    }
                }
                self.shot_expires();
                self.dirty |= topic::PILL | topic::NOTES;
            }
            Tick::Paste => self.go_on_pasting(),
            Tick::Land => self.land(),
            Tick::Banner => {
                if self.banner.missed() {
                    wins::let_banner();
                }
            }
            Tick::Level => self.level(),
            Tick::Windows => {
                self.windows();
                self.follow_active();
                if self.dirty & topic::APPS == 0 && self.measure_previews() {
                    self.dirty |= topic::APPS;
                }
                for s in &mut self.screens {
                    s.check_thumbs();
                }
                self.look_around();
            }
            Tick::Passing => {
                if let Some(p) = self.passing.take() {
                    let ours = self.screens.iter().any(|s| s.input == p.holder);
                    if ours && wins::foreground() == p.holder && self.shown.panel.is_none() && wins::exists(p.before) {
                        wins::activate(p.before);
                    }
                }
            }
            Tick::Haul => self.haul(),
            Tick::Band => {
                // Recheck privacy, visibility and geometry immediately before dispatch.
                self.look_around();
                self.sampler.start(&self.link);
                self.schedule_band();
            }
            Tick::Look => {
                if self.last_cover_check.elapsed() >= Duration::from_secs(2) && !self.waiting(Tick::CheckCover) {
                    self.check_taskbar(self.dropping);
                }
                self.follow_active();
                // Win+Shift+Arrow moves a window to another screen without a word.
                let own = self.screens.iter().any(|s| self.st.own_only(s.m.id));
                if own && self.st.wins.iter().any(|w| wins::monitor_of(w.hwnd) != w.monitor) {
                    self.windows();
                }
                self.look_around();
                // Explorer does not always say so when a strip is gone.
                for s in &mut self.screens {
                    s.check_strip(&self.st);
                }
                if self.to.keyboard.is_some() {
                    // Over a program that runs as administrator no keys are heard.
                    self.look_at_keyboard();
                }
                self.after(Tick::Look, self.pause());
            }
            Tick::Cover | Tick::CoverAfterDrop => {
                if self.replacing() {
                    taskbar::cover_again();
                }
            }
            Tick::CheckCover => self.check_taskbar(self.dropping),
            Tick::Tip => self.show_tip(),
            Tick::LeaveMorePreview => {
                if !matches!(self.grab, crate::input::Grab::None) {
                    self.after(Tick::LeaveMorePreview, 260);
                } else if !self.pointer_in_more_preview() {
                    self.close_more_preview();
                }
            }
            Tick::PowerMenu => self.power_menu_due(),
            Tick::Peek => self.peek_now(),
            Tick::TrayBlink => {
                self.st.tray_blink = None;
                self.dirty |= topic::TRAY;
            }
            Tick::TrayRefresh => {
                self.st.tray_refreshing = false;
                self.dirty |= topic::TRAY | topic::VIEW;
            }
            Tick::Line => self.dirty |= topic::MEDIA,
            Tick::Lyrics => self.ask_lyrics(),
            Tick::LyricTimeline => {
                if self.waiting_for_timeline() {
                    let _ = self.to.media.send(media::Cmd::Timeline);
                    self.after(Tick::LyricTimeline, 15_000);
                }
            }
            // Nothing may change between press and release.
            Tick::Keys if !matches!(self.grab, crate::input::Grab::None) => self.after(Tick::Keys, 140),
            Tick::Keys => {
                if let Some((monitor, width)) = self.over_music() {
                    self.st.keys = Some(Keys { monitor, width, hold: false });
                    self.dirty |= topic::PILL;
                }
            }
            Tick::Unhover => {
                if self.soft {
                    if keep_hover(self.shown.menu.is_some() || self.in_tray_menu(), &self.grab) {
                        // The menu or a captured slider can take the pointer outside
                        // the panel. Recheck after release, even without another move.
                        self.after(Tick::Unhover, 260);
                    } else if !self.pointer_in_hover_panel() {
                        self.close(false);
                    }
                }
            }
            Tick::Reveal(id) => {
                // A window may have come into the corner by now.
                self.look_around();
                if self.screen(id).is_some_and(|s| s.side != Side::Here && !self.covered.contains(&id) && self.at_edge(s)) {
                    self.revealed = Some(id);
                    self.look_around();
                }
            }
            Tick::Hold => self.finger_held(),
            Tick::Hop => self.hop(),
            Tick::Switcher => self.open_switcher(),
            Tick::CheckChoice => {
                if let Some(choice) = self.choice.take().filter(|_| self.switch_all.is_empty()) {
                    choice.check();
                }
            }
            Tick::RetryIcons => {
                let st = &self.st;
                self.missing_icons.retain(|key| st.task_icon_source(key));
                self.missing_icons.due(Instant::now(), |key| {
                    let mut cache = st.icons.borrow_mut();
                    if matches!(cache.get(key), Some(None)) {
                        cache.remove(key);
                        self.dirty |= topic::ICONS;
                    }
                });
                self.schedule_icons();
            }
            Tick::Apps => {
                // Refresh once after the burst of writes, not for each file
                // event while the shortcut is still being replaced.
                if self.apps_again.len() == APP_RESCANS.len() && self.st.invalidate_app_icons() {
                    self.dirty |= topic::ICONS;
                }
                self.apps_at = None;
                self.refresh_apps();
                if let Some(ms) = self.apps_again.pop() {
                    self.after(Tick::Apps, ms);
                }
            }
            Tick::Files => {
                let q = self.st.draft(Field::Search).trim().to_string();
                let look_up = match os::files::address(&q) {
                    Some(os::files::Address::Local(_)) => true,
                    Some(_) => false,
                    None => self.st.cfg.search.files && q.chars().count() >= 2,
                };
                if look_up {
                    let search = &self.st.cfg.search;
                    jobs::files(&self.link, q, search.everything.then_some(search.file_order));
                }
            }
            Tick::Towns => {
                let q = self.st.draft(Field::Town).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::towns(&self.link, &q);
                }
            }
            Tick::Rescan => {
                let cmd = match self.panel() {
                    Some(What::Quick(Quick::Wifi)) => net::Cmd::Scan,
                    Some(What::Quick(Quick::Bluetooth)) => net::Cmd::Devices,
                    _ => return,
                };
                let _ = self.to.net.send(cmd);
                self.after(Tick::Rescan, 10_000);
            }
            Tick::Night => {
                if let Some(on) = self.st.night {
                    os::night::switch(on);
                }
                self.st.night = os::night::get();
                self.dirty |= topic::POWER;
            }
            Tick::BatteryHub => {
                if self.hub_visible() {
                    self.refresh_hub();
                }
            }
            Tick::Devices => {
                let _ = self.to.net.send(net::Cmd::Devices);
                // A headset only tells its battery some time after it has connected.
                let secs = if std::mem::take(&mut self.devices.fresh) { 15 } else { 600 };
                self.devices.next = Instant::now() + Duration::from_secs(secs);
                self.look_at_devices();
            }
            Tick::Weather => {
                if let Some(t) = &self.st.cfg.weather.town {
                    jobs::weather(&self.link, t, self.st.cfg.weather.air, self.st.cfg.weather.model);
                    self.after(Tick::Weather, 30 * 60_000);
                }
            }
            Tick::Calendars => {
                let urls = self.st.cfg.feeds.calendars.clone();
                if !urls.is_empty() {
                    self.st.refreshing_calendars = true;
                    self.dirty |= topic::VIEW;
                    jobs::calendars(&self.link, urls);
                    let minutes = if self.st.cfg.home.remind_minutes > 0 { 10 } else { 30 };
                    self.after(Tick::Calendars, minutes * 60_000);
                }
            }
            Tick::Github => {
                if !self.st.cfg.feeds.github.is_empty() {
                    jobs::github(&self.link, &self.st.cfg.feeds.github);
                    // On the bar it is looked at all the time.
                    let minutes = if self.st.cfg.bar.zone(Island::Github).is_some() { 15 } else { 60 };
                    self.after(Tick::Github, minutes * 60_000);
                }
            }
            Tick::Live => {
                self.st.live_loading = true;
                jobs::live(&self.link);
            }
            Tick::Limits => {
                self.refresh_limits(false);
                self.after(Tick::Limits, if self.st.cfg.bar.zone(Island::Ai).is_some() { 60_000 } else { 600_000 });
            }
            Tick::Agents if self.st.cfg.alerts.agents != Agents::Off => {
                let now = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::stamp(&r));
                if now != self.agents_at {
                    self.agents_at = now;
                    jobs::agents(&self.link);
                }
                self.after(Tick::Agents, self.pause());
            }
            Tick::Agents => {
                (self.agents_at, self.st.agents) = (None, None);
                self.dirty |= topic::APPS | topic::PILL;
            }
            Tick::Update => {
                if self.st.cfg.general.updates {
                    if !self.st.update.busy() {
                        crate::update::look(&self.link);
                    }
                    self.after(Tick::Update, LOOK);
                }
            }
            Tick::Clean if self.st.update.busy() => {}
            Tick::Clean => crate::update::clean(),
            Tick::Save => self.save(),
            Tick::StopRing => audio::silence_ring(),
            Tick::ReadLight => {
                if matches!(self.grab, crate::input::Grab::Slide(Slide::Brightness(_) | Slide::Display(_), ..)) {
                    self.after(Tick::ReadLight, 400);
                } else {
                    let _ = self.to.light.send(power::Cmd::Refresh);
                }
            }
            Tick::Reread => self.reread(),
            Tick::Restyle => self.restyle(),
            // Everything is built anew for another size, which would pull a slider from under the pointer.
            Tick::Settled if matches!(self.grab, crate::input::Grab::Slide(..)) => self.after(Tick::Settled, 300),
            Tick::Settled => {
                if let Some(size) = self.st.size.take() {
                    self.set(|c| c.general.size = size);
                }
                self.reserve();
                self.look_around();
            }
            Tick::Display | Tick::WakeDisplay => self.rebuild(t == Tick::WakeDisplay || self.waiting(Tick::WakeDisplay)),
            Tick::SettleDisplay => {
                if self.visible && self.failed == 0 && !self.waiting(Tick::WakeDisplay) {
                    for s in &self.screens {
                        if s.restore_geometry() {
                            self.dirty = topic::ALL;
                        }
                        s.settle(true);
                    }
                }
            }
            Tick::Drives => self.look_for_drives(),
            Tick::Trim => {
                if self.shown.panel.is_none() {
                    self.thin_out();
                    self.gfx.trim();
                    util::give_back();
                }
            }
            Tick::TrayClick => {
                self.tray_click = None;
                let ours = self.screens.iter().any(|s| s.input == wins::foreground());
                if !ours && !self.soft && self.tray_menu.is_none() && self.panel().is_some_and(|p| matches!(p, What::Quick(_) | What::Widget(Island::Tray))) {
                    self.close(false);
                }
            }
            Tick::TrayMenu => self.tray_foreground(true),
            Tick::Start => self.replace_start(),
            Tick::Answer => {
                if let Some((id, _)) = self.unanswered.take().filter(|u| u.1 == wins::foreground()) {
                    self.show(&id);
                }
            }
        }
    }

    // What the system says.

    fn event(&mut self, e: Ev) {
        match e {
            Ev::Active(h, on) => {
                if !self.screens.iter().any(|s| s.input == h) {
                    return;
                }
                // WM_ACTIVATE is queued. A Win press can hand focus back to
                // us before the native launcher's deactivation is processed.
                if !on && (self.panel() == Some(&What::Start) || self.switch_button) && wins::foreground() == h {
                    return;
                }
                self.active = on;
                if !on && self.start_hover.is_some_and(|(input, _, _)| input == h && wins::foreground() != h) {
                    self.start_hover = None;
                }
                if self.tray_menu.is_some() {
                    self.tray_foreground(false);
                    return;
                }
                // The first click on an icon may bring its program forward; the second one still needs the icon.
                if !on && self.tray_click.is_some() {
                    return;
                }
                // Clicking anywhere else closes what is open. If it is on another screen, the keyboard has only gone there.
                let here = |p: &Option<Panel>| p.as_ref().is_some_and(|p| self.screen(p.monitor).is_none_or(|s| s.input == h));
                // What is in the middle of the screen is a window of its own, and stays next to the others.
                if !on && !self.soft && here(&self.shown.panel) && (self.switch_button || !self.panel().is_some_and(in_the_middle)) {
                    self.close(false);
                } else if !on {
                    if here(&self.shown.menu) {
                        self.close_menu();
                    }
                    if matches!(self.panel(), Some(What::Settings(_) | What::Welcome(_))) {
                        // What is typed now goes elsewhere.
                        self.set_field(None);
                    }
                }
            }
            Ev::Shell(code, h) => self.shell(code, h),
            Ev::Clipboard => {
                if self.st.cfg.feeds.clipboard {
                    let _ = self.to.clips.send(self.st.cfg.feeds.clipboard_exclusions.clone());
                }
            }
            Ev::Settings(what) => {
                self.sync_badges();
                // SPI_SETDESKWALLPAPER
                if what == 0x14 {
                    self.wallpaper();
                }
                let dark = util::all_dark();
                if std::mem::replace(&mut self.st.all_dark, dark) != dark {
                    self.dirty |= topic::POWER;
                }
                let (look, contrast, cleartype) = (util::system_look(), util::contrast(), util::cleartype());
                let hide_user = util::hide_user_info();
                if std::mem::replace(&mut self.st.hide_user, hide_user) != hide_user {
                    self.dirty |= topic::VIEW;
                }
                if (look, contrast, cleartype) != (self.st.look, self.st.contrast, self.st.cleartype) {
                    (self.st.look, self.st.contrast, self.st.cleartype) = (look, contrast, cleartype);
                    self.look();
                    self.restyle();
                    self.wallpaper();
                }
                self.look_at_keyboard();
                self.after(Tick::Display, 400);
            }
            Ev::Display => self.after(Tick::Display, 400),
            Ev::TimeChange => {
                self.later(Tick::Minute, 0);
                if self.waiting(Tick::Clock) {
                    self.later(Tick::Clock, 0);
                }
                self.later(Tick::Calendars, 250);
            }
            Ev::Suspend => {
                self.reset_shortcuts();
                self.cancel(Tick::SettleDisplay);
                let enabled = self.st.cfg.general.release_on_sleep && self.replacing() && !self.run.hands_off && !util::win11();
                if self.sleep_handoff.suspend(enabled) {
                    self.release_for_sleep();
                } else if self.power() {
                    self.refresh_power();
                }
            }
            Ev::Plugged => self.after(Tick::Drives, 500),
            Ev::Resumed => {
                self.reset_shortcuts();
                self.charge_cycle.resumed = Some(Instant::now());
                self.sleep_handoff.wake(Instant::now());
                self.after(Tick::Display, 800);
                self.later(Tick::WakeDisplay, 5000);
                self.after(Tick::Minute, 0);
                for t in [Tick::Weather, Tick::Calendars, Tick::Github] {
                    self.later(t, 8000);
                }
                let _ = self.to.net.send(net::Cmd::Refresh);
                self.device_came(3000);
                self.power();
                self.refresh_power();
            }
            Ev::Locked(locked) => {
                self.session_locked = locked;
                self.reset_shortcuts();
                self.event(Ev::Visible(!locked));
            }
            Ev::Visible(on) => {
                if on && self.session_locked {
                    return;
                }
                let returning = on && !self.visible;
                self.screen_time();
                self.visible = on;
                if !on {
                    self.update_band(&[]);
                }
                self.look_at_keyboard();
                self.dirty |= topic::CLOCK;
                if on {
                    if returning {
                        self.to.notes(notify::Cmd::Look);
                        let now = Instant::now();
                        self.charge_cycle.resumed = Some(now);
                        if self.st.resume_notices(now) && !self.quiet() {
                            // Windows may only show its matching banner now.
                            self.banner.told(now);
                        }
                    }
                    // Registration and dimming can both report "on" without
                    // the display ever going off. Keep open panels in that case.
                    if returning || matches!(self.sleep_handoff, SleepHandoff::Asleep) {
                        self.sleep_handoff.wake(Instant::now());
                        self.after(Tick::Display, 1500);
                        self.later(Tick::WakeDisplay, 5000);
                    }
                    // Do not replay a queued warning if AC was restored while asleep.
                    self.power();
                    self.after(Tick::Look, 0);
                    if self.st.cfg.alerts.agents != Agents::Off {
                        self.after(Tick::Agents, 0);
                    }
                }
            }
            Ev::Power => {
                if self.power() {
                    self.refresh_power();
                }
            }
            Ev::Saver(bit, on) => {
                let was = self.st.saving();
                let initial = self.st.saver_sources & bit == 0;
                self.st.saver_sources |= bit;
                self.st.saver = self.st.saver & !bit | if on { bit } else { 0 };
                self.power();
                // Registering a power signal reports its initial value, not a change.
                if initial && self.st.battery_news.is_some_and(|n| matches!(n.change, BatteryChange::Saver(_)) && n.shown.is_none()) {
                    self.st.battery_news = None;
                }
                self.dirty |= topic::POWER | topic::VIEW;
                if self.st.saving() != was {
                    self.look();
                    self.restyle();
                    self.wallpaper();
                }
            }
            Ev::Plan => {
                let _ = self.to.power.send(power::Pick::Refresh);
            }
            Ev::Brightness(v) => {
                if v > 100 {
                    return;
                }
                let was = self.st.bright.replace(v);
                smooth_platform::indicator::told(v, was.is_some_and(|b| b != v));
                let dragging = match &self.grab {
                    crate::input::Grab::Slide(s, ..) => Some(s),
                    _ => None,
                };
                if self.st.panel_brightness(v, dragging) {
                    self.dirty |= topic::SOUND;
                }
                // Verify once after the last key, not once per key across every DDC bus.
                if matches!(self.panel(), Some(What::Quick(_))) || self.shows(|i| i == Island::Brightness) {
                    self.later(Tick::ReadLight, 400);
                }
                if was.is_none() {
                    self.dirty |= topic::VIEW;
                }
            }
            Ev::Explorer => {
                if !self.st.kept.is_empty() {
                    self.st.kept.clear();
                    self.dirty |= topic::VIEW;
                }
                smooth_platform::indicator::wake();
                // A new taskbar knows nothing about the old one, nor about our strips.
                if self.replacing() {
                    taskbar::cover_again();
                    self.after(Tick::Cover, 1500);
                }
                for s in &mut self.screens {
                    s.forget_strip();
                }
                self.reserve();
            }
            Ev::Strip => {
                for s in &mut self.screens {
                    s.check_strip(&self.st);
                }
            }
            Ev::Ending => {
                self.save_timer_on_exit();
                self.screen_time();
                self.save_now();
            }
            Ev::LocalSession(e) => {
                self.st.sessions.update(*e, self.st.cfg.alerts.local_agents, util::now());
                self.dirty |= topic::LIMITS;
            }
            Ev::Call(Call::Quit) => self.quit(),
            Ev::Call(Call::Show) => self.open(What::Settings(Page::General), None, None),
            Ev::Drop(h, load, at, files, text) => self.dropped(h, load, at, files, text),
            Ev::Drag(h, load, at) => self.dragged(h, load, at),
            Ev::Ask(h, n, a) => self.asked(h, n, a),
            e => self.input(e),
        }
    }

    fn glow_edge(&mut self, windows: &[isize]) {
        if windows.is_empty() || !self.st.cfg.bar.edge_glow_apps || !self.visible || self.motion.reduced || self.game || self.quiet() {
            return;
        }
        // The window list can arrive before the next fullscreen check.
        let full = wins::fullscreen(wins::foreground());
        let time = Duration::from_secs(self.st.cfg.bar.edge_glow_seconds.into());
        for s in &mut self.screens {
            if full != Some(s.m.id) && !self.covered.contains(&s.m.id) && self.st.glow_on(s.m.id, windows) {
                s.touched_for(&self.st, s.ctx.w * 0.5, time);
            }
        }
    }

    fn shell(&mut self, code: u32, h: isize) {
        const ACTIVATED: [u32; 2] = [4, 0x8004];
        /// The title or the icon of a window is another one.
        const REDRAW: u32 = 6;
        const FLASH: u32 = 0x8006;
        const LANGUAGE: u32 = 8;
        // Undocumented shell hook notification sent for display brightness keys.
        const BRIGHTNESS_KEY: u32 = 55;
        if code == BRIGHTNESS_KEY {
            if self.tells_brightness() {
                smooth_platform::indicator::pressed();
            }
            return;
        }
        if code == LANGUAGE {
            return self.check_keyboard(true);
        }
        if code == FLASH && self.pass_to(h, false) {
            return;
        }
        if code == FLASH {
            // Modal dialogs can flash either themselves or their parent
            // before we see the corresponding activation message.
            let front = wins::foreground();
            if foreground_flash(h, front, wins::root_owner) {
                return;
            }
            // Remember early flashes, but a hidden helper with no icon has
            // nothing to repaint. Listing a new window already paints the bar.
            if self.st.flash_started(h, Instant::now()) {
                if let Some(id) = self.st.owner.get(&h).cloned() {
                    self.dirty |= topic::APPS;
                    // Keep the mark for the particular window, but do not
                    // announce the app the user is already looking at.
                    if same_front_app(&self.st, &id, front, wins::foreground_app_pid) {
                        return;
                    }
                    self.glow_edge(&[h]);
                    self.poke(&self.st.icon_of(&id, h), Poke::Hop(LEAP));
                    let alerts = &self.st.cfg.alerts;
                    if alerts.wechat_flash && alerts.in_pill && self.st.wins.iter().any(|w| w.hwnd == h && crate::acts::wechat(&w.exe)) {
                        if self.st.new_chat_flash(&id, Instant::now()) {
                            self.flashes(id);
                        }
                    } else if alerts.flashing {
                        self.flashes(id);
                    }
                }
            }
            return;
        }
        if ACTIVATED.contains(&code) {
            self.activated();
            // Nothing of ours goes above what has just taken the whole screen: a game may lose it again over that.
            let full = wins::fullscreen(wins::foreground());
            for s in self.screens.iter().filter(|s| full != Some(s.m.id)) {
                // A tray app's own popup must be free to appear over Quick settings.
                if !self.tray_menu.as_ref().is_some_and(|menu| menu.input == s.input) {
                    s.raise();
                }
            }
        }
        // Some programs count in their title, many times a second. A window that is not known yet cannot wait: it may have
        // had no title until now.
        let only_words = code == REDRAW && self.st.owner.contains_key(&h);
        self.after(Tick::Windows, if only_words { 500 } else { 40 });
    }
    /// How long until the next look at something that does not say when it changes. While nobody can see the screen that
    /// is seldom, but not never.
    fn pause(&self) -> u64 {
        if self.visible {
            2000
        } else {
            30_000
        }
    }
    /// Defer a low-device warning briefly rather than replacing a code or notification.
    fn device_notices(&mut self) {
        let cfg = &self.st.cfg;
        let enabled = cfg.status.warn_devices(cfg.bar.zone(Island::Batteries).is_some());
        let expired = self.devices.changed.is_some_and(|at| at.elapsed() >= Duration::from_secs(30));
        if !expired && enabled && (self.st.toast.is_some() || self.st.code.is_some() || self.st.waiting()) {
            return;
        }
        self.devices.changed = None;
        if !enabled {
            return;
        }
        let hub = if self.st.hub_enabled() { &self.st.hub.devices[..] } else { &[] };
        let low = self.devices.low.observe_all(&self.st.net.devices, hub, &cfg.status.muted_devices);
        if expired || low.is_empty() || !self.visible || self.game || self.quiet() {
            return;
        }
        let body = low.into_iter().map(|(name, value)| format!("{name} {}", smooth_core::i18n::percent(value))).collect::<Vec<_>>().join(" · ");
        self.say(tr("Low battery"), &body);
        if let Some(t) = &mut self.st.toast {
            t.to = To::DeviceBattery;
        }
    }

    /// One has connected or left, or may have. See to it after `ms`.
    fn device_came(&mut self, ms: u64) {
        (self.devices.next, self.devices.fresh) = (Instant::now() + Duration::from_millis(ms), true);
        self.cancel(Tick::Devices);
        self.look_at_devices();
    }
    fn hub_visible(&self) -> bool {
        self.st.hub_enabled()
            && self.visible
            && !self.game
            && !self.run.trial
            && !self.run.hands_off
            && (self.st.cfg.status.device_alerts == DeviceAlerts::On
                || self.shows(|i| matches!(i, Island::Status | Island::Batteries))
                || matches!(self.panel(), Some(What::Quick(Quick::Bluetooth) | What::Settings(Page::Islands))))
    }
    pub fn refresh_hub(&mut self) {
        if !self.hub_visible() || self.st.hub.busy {
            return;
        }
        if let Some(path) = self.st.cfg.tools.chosen(Tool::BatteryHub) {
            self.st.hub.busy = true;
            jobs::battery_hub(&self.link, path.into());
            self.dirty |= topic::NET;
        }
    }
    /// Explicit warnings also need fresh readings when the rings are hidden.
    fn look_at_devices(&mut self) {
        let on = self.st.cfg.status.watch_batteries(self.st.cfg.bar.zone(Island::Batteries).is_some()) && self.visible;
        if on != self.devices.watched {
            (self.devices.watched, self.devices.next) = (on, Instant::now());
            let _ = self.to.net.send(net::Cmd::WatchDevices(on));
        }
        if on && (self.st.cfg.status.device_alerts == DeviceAlerts::On || self.shows(|i| matches!(i, Island::Status | Island::Batteries))) && !self.game {
            self.at(Tick::Devices, self.devices.next);
        } else {
            self.cancel(Tick::Devices);
        }
    }
    /// See what is plugged in, if anybody wants to know.
    fn look_for_drives(&self) {
        if self.st.cfg.quick.drives {
            jobs::drives(&self.link);
        }
    }
    /// See what the window in front is typed into with, if anybody can see the answer.
    pub fn look_at_keyboard(&mut self) {
        self.check_keyboard(false);
    }
    pub fn check_keyboard(&mut self, mode_key: bool) {
        // A single HKL can have several enabled text services. Decide auto visibility
        // on the worker after it has expanded them, not from GetKeyboardLayoutList.
        let on = self.st.cfg.status.keyboard != Shows::Never;
        let seen = on && self.visible && !self.game;
        let two_ways = self.st.keyboard.layouts.iter().any(|l| smooth_core::keyboard::writes_two_ways(l.id));
        keys::LANGUAGE.store(seen as u8 + (seen && two_ways) as u8, Relaxed);
        if !on {
            if self.to.keyboard.take().is_some() {
                self.st.keyboard = Default::default();
                self.dirty |= topic::KEYBOARD;
            }
            return;
        }
        if seen {
            // Our menu has the keyboard only for a moment, and is about the window behind it.
            let window = if self.shown.menu.is_some() && self.before != 0 { self.before } else { wins::foreground() };
            let case = self.st.cfg.status.keyboard_case;
            if case && std::mem::replace(&mut self.st.caps_lock, win::caps_lock()) != self.st.caps_lock {
                self.dirty |= topic::KEYBOARD;
            }
            if mode_key && window != 0 && self.st.keyboard.window == window {
                self.ask_keyboard(keyboard::Ask::Mode(window));
            } else {
                self.ask_keyboard(keyboard::Ask::Look { window, automatic: self.st.cfg.status.keyboard == Shows::Auto, case });
            }
        }
    }
    fn ask_keyboard(&mut self, a: keyboard::Ask) {
        let to = self.to.keyboard.get_or_insert_with(|| keyboard::start(self.link.post(Msg::Keyboard)));
        let _ = to.send(a);
    }
    /// Let a window type with another layout.
    pub fn type_with(&mut self, window: isize, choice: smooth_core::keyboard::Choice) {
        self.ask_keyboard(keyboard::Ask::Choose(window, choice));
    }
    /// The next one for the window in front, or the one before.
    pub fn next_layout(&mut self, by: i32) {
        self.ask_keyboard(keyboard::Ask::Next(wins::foreground(), by));
    }
    fn typed_with(&mut self, now: keyboard::Now) {
        if let Some(name) = self.st.update_keyboard(now, self.visible && !self.game) {
            crate::uia::announce(self, &name);
        }
        if self.st.keyboard.refused {
            self.say(tr("Keyboard language"), tr("That did not work"));
        }
        self.dirty |= topic::KEYBOARD;
    }
    /// Something is about to be started: its window is to have the keyboard.
    pub fn expect(&mut self) {
        let known = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let holder = wins::foreground();
        self.passing = Some(Passing { holder, before: self.before, known });
        // Started from the bar, the keyboard is with another program, where somebody may go on typing.
        let ours = self.screens.iter().any(|s| s.input == holder);
        self.later(Tick::Passing, if ours { 15_000 } else { 5000 });
        wins::let_forward();
    }
    pub fn expect_on(&mut self, id: &str, monitor: isize, bar: bool) -> Option<Instant> {
        let extended = self.st.route_launch(id, monitor);
        if self.run.hands_off || !(extended || bar && self.st.launch_here(id, monitor)) {
            return None;
        }
        let exe = if extended && self.st.profile(id).is_none() {
            let target = self.st.app(id).filter(|a| !a.shared).map_or(id, |a| a.target.as_str());
            placement_exe(target).then(|| target.to_owned())
        } else {
            None
        };
        let since = Instant::now();
        let known = self.st.wins.iter().map(|w| (w.hwnd, w.pid)).collect();
        self.placements.retain(|p| p.fresh(since));
        self.placements.push(Placement { id: id.into(), exe, extended, monitor, known, since, launched: false });
        Some(since)
    }
    fn place_launches(&mut self) {
        if self.placements.is_empty() {
            return;
        }
        let now = Instant::now();
        let st = &self.st;
        self.placements.retain(|p| {
            // A single bar can follow focus to a different monitor during startup.
            let enabled = if p.extended { st.cfg.bar.open_on_screen != smooth_core::config::OpenOnScreen::Off } else { st.launch_here(&p.id, p.monitor) };
            p.fresh(now) && enabled
        });
        for w in st.wins.iter().rev() {
            if self.placements.is_empty() {
                break;
            }
            let Some(id) = st.owner.get(&w.hwnd) else { continue };
            if st.away.contains(&w.hwnd) || w.minimized && wins::is_consent(w.hwnd) {
                continue;
            }
            let Some(monitor) = take_placement(&mut self.placements, id, &w.exe, (w.hwnd, w.pid)) else { continue };
            if w.monitor == monitor || w.minimized || self.run.hands_off {
                continue;
            }
            if let Some(s) = self.screen(monitor) {
                wins::move_to_monitor(w, &s.m);
            } else if let Some(target) = util::monitors().iter().find(|m| m.id == monitor) {
                wins::move_to_monitor(w, target);
            }
        }
    }
    /// This is the window that was started, or one that wants to come forward and may not.
    fn pass_to(&mut self, h: isize, new_task: bool) -> bool {
        let Some(p) = self.passing.take() else { return false };
        self.cancel(Tick::Passing);
        if self.run.hands_off {
            return false;
        }
        match p.handoff(h, wins::foreground(), new_task) {
            Handoff::Leave => return false,
            Handoff::Observe => {
                self.check_choice_later(wins::Activation::observe(h));
                return false;
            }
            Handoff::Activate => wins::activate(h),
            Handoff::Choose => self.check_choice_later(wins::Activation::choose(h)),
        }
        true
    }
    /// Tell Windows where the icons of the windows are, so that they go there when they are minimised.
    fn aim(&self) {
        let ours = self.replacing() && self.visible && !self.game;
        let at = |w: &wins::Win| {
            let monitor = if self.st.cfg.bar.all_screens { w.monitor } else { self.st.main };
            let icon = self.screens.iter().find(|s| s.m.id == monitor)?.icon(&self.st.stands_in(self.st.owner.get(&w.hwnd)?))?;
            Some((w.hwnd, icon))
        };
        win::aim(self.st.wins.iter().filter(|_| ours).filter_map(at).collect());
    }
    /// Let the icon of an app feel something, wherever it can be seen.
    pub fn poke(&mut self, id: &str, p: Poke) {
        // It was pressed, so at least it has to come back.
        let p = if self.st.cfg.bar.hop { p } else { Poke::Up };
        let id = self.st.stands_in(id);
        for s in self.screens.iter_mut().filter(|s| s.side.shows(Island::Apps)) {
            let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| s.page.poke(cx, &id, p));
        }
    }
    /// The icon hops until the app has a new window, or it takes too long.
    pub fn starts(&mut self, id: &str) {
        let had = self.open_windows(id);
        self.starting.retain(|s| s.0 != id);
        // An app that is open already may only come to the front.
        self.starting.push((id.into(), had, if had > 0 { 2 } else { 8 }));
        self.later(Tick::Hop, 0);
    }
    fn open_windows(&self, id: &str) -> usize {
        self.st.tasks.iter().find(|t| t.id == id).map_or(0, |t| t.windows.len())
    }
    fn hop(&mut self) {
        let mut list = std::mem::take(&mut self.starting);
        list.retain_mut(|(id, had, left)| {
            let on = *left > 0 && self.open_windows(id) <= *had;
            if on {
                *left -= 1;
                self.poke(id, Poke::Hop(LEAP));
            }
            on
        });
        self.starting = list;
        let time = self.motion.hop();
        if !self.starting.is_empty() && !time.is_zero() {
            self.after(Tick::Hop, time.as_millis() as u64 + 40);
        }
    }
    /// Another window came to the front.
    fn activated(&mut self) {
        let front = wins::foreground();
        if let Some(choice) = &mut self.choice {
            choice.foreground_changed(front);
        }
        let h = wins::root_owner(front);
        if self.screens.iter().any(|s| s.input == h) || h == 0 {
            return;
        }
        // A window can belong to another one and still have a place of its own in the list.
        let own = self.st.wins.iter().any(|w| w.hwnd == front);
        smooth_core::tasks::used(&mut self.recent, if own { front } else { h });
        for target in [front, h] {
            if self.st.attention.remove(&target).is_some() {
                self.dirty |= topic::APPS;
            }
        }
        if self.st.active != h {
            self.screen_time();
            self.st.active = h;
            self.dirty |= topic::APPS;
        }
        // The time goes to the browser, not to a profile that may be gone tomorrow.
        self.used.0 = self.st.owner.get(&h).map(|id| self.st.profile(id).map_or(id, |p| &p.app).clone()).unwrap_or_default();
        // A brief foreground visit counts even if it lasted less than a second.
        // The window list can also refresh without an activation; don't rewrite it then.
        let id = &self.used.0;
        let search = &self.st.cfg.search;
        if self.visible
            && search.remember_apps()
            && !id.is_empty()
            && self.st.screen.recent_apps.first() != Some(id)
            && !search.hidden.contains(id)
            && self.st.apps.iter().any(|a| a.id == *id && !a.uninstall_only)
            && self.st.screen.visit(id)
        {
            self.st.screen.trim_visits(search);
            self.unsaved.screen = true;
            self.after(Tick::Save, 60_000);
            self.dirty |= topic::APPS;
        }
    }

    fn track(&mut self, mut t: Option<media::Track>) {
        let st = &mut self.st;
        if let (crate::input::Grab::Slide(Slide::Seek(key), _), Some(held), Some(update)) = (&self.grab, &st.track, &mut t) {
            keep_seek(*key, held, update);
        }
        match t.as_ref().and_then(|t| t.cover.as_ref()) {
            Some(p) if st.cover.as_ref().is_some_and(|c| std::sync::Arc::ptr_eq(&c.0, p)) => {}
            Some(p) => {
                let tint = smooth_core::color::accent(&p.rgba());
                st.cover = Some((p.clone(), Bitmap::new(p.w, p.h, p.bgra.clone()), tint));
            }
            None => st.cover = None,
        }
        if st.announce_song(t.as_ref(), Instant::now()) {
            for s in &self.screens {
                s.land(Island::Pill, self.motion);
            }
        }
        st.silent = t.as_ref().filter(|t| !t.playing).map(|_| st.silent.unwrap_or_else(Instant::now));
        st.track = t;
        self.dirty |= topic::MEDIA;
        self.lyrics();
        if self.st.track.is_none() && self.panel() == Some(&What::Player) {
            self.close(false);
        }
    }

    pub fn message(&mut self, m: Msg) {
        let st = &mut self.st;
        match m {
            Msg::Key(_) if self.session_locked => {}
            Msg::Key(k) => self.key(k),
            Msg::Players(players) => {
                st.players = players;
                self.dirty |= topic::PLAYERS;
            }
            Msg::Track(t) => {
                if st.between_songs(t.as_ref(), self.shown.panel.is_some() || st.keys.is_some()) {
                    self.next_track = t;
                    self.after(Tick::Song, 350);
                } else {
                    self.cancel(Tick::Song);
                    self.track(t);
                }
            }
            Msg::Songs(key, found) => {
                if found.is_some() {
                    self.songs.insert(key, found);
                } else {
                    self.songs.remove(&key);
                    if self.st.music().is_some_and(|t| song_key(t) == key) {
                        // Not at once, or a server in trouble would hear from us all the time.
                        self.st.lyrics_pending = false;
                        self.st.lyrics_failed = true;
                        self.dirty |= topic::MEDIA;
                        self.wish = key;
                        self.later(Tick::Lyrics, 60_000);
                    }
                }
                self.lyrics();
            }
            Msg::Levels(v) => {
                let playing = st.track.as_ref().is_some_and(|t| t.playing);
                let Some(v) = active_levels(self.listening.is_some(), playing, v) else { return };
                st.levels = v;
                let flat = v == [0.0; os::audio::BANDS];
                for s in self.screens.iter().filter(|s| flat || s.has_wave()) {
                    s.levels(&v, Duration::from_millis(60));
                }
            }
            Msg::Sound(mut s) => {
                smooth_platform::indicator::volume_ends(!s.device.is_empty() && (s.volume <= 0.0 || s.volume >= 1.0));
                let preset = s.preset.take();
                if let Some((gesture, level)) = s.player_level.take() {
                    st.confirm_player(gesture, level);
                    self.dirty |= topic::PILL;
                }
                if let Some((exe, value)) = s.stepped.take() {
                    if let Some(target) = self.shown.level.as_mut().filter(|v| audio::same_program(&v.exe, &exe)) {
                        target.level = Some(value);
                        self.dirty |= topic::SOUND;
                    }
                }
                // While a slider is being dragged it knows better.
                let mine = matches!(&self.grab, crate::input::Grab::Slide(Slide::Volume | Slide::App(_), ..));
                if preset.is_none() && mine && st.sound.device == s.device {
                    if st.sound.quiet != s.quiet {
                        st.sound.quiet = s.quiet;
                        self.dirty |= topic::SOUND;
                    }
                    if st.sound.devices != s.devices || self.output != s.device {
                        st.sound.devices = s.devices;
                        st.output_changed(&self.output, Instant::now());
                        self.output.clone_from(&st.sound.device);
                        self.dirty |= topic::VIEW | topic::SOUND;
                    }
                } else if st.sound != s || self.output != s.device {
                    let turned = st.sound.device == s.device && (st.sound.volume, st.sound.muted) != (s.volume, s.muted);
                    if st.sound.devices != s.devices || st.sound.device != s.device {
                        self.dirty |= topic::VIEW;
                    }
                    st.sound = s;
                    self.dirty |= topic::SOUND;
                    st.output_changed(&self.output, Instant::now());
                    self.output.clone_from(&st.sound.device);
                    if turned && self.tells_volume() && self.bubble.1.volume(Instant::now()) {
                        self.instead_of_bubble();
                    }
                }
                if let Some((name, result)) = preset {
                    use smooth_platform::audio::PresetResult::*;
                    let error = match result {
                        Applied => None,
                        Unavailable => Some(tr("Not available")),
                        Output => Some(tr("Could not confirm audio output")),
                        Volume => Some(tr("Could not confirm volume")),
                        Microphone => Some(tr("Microphone mute not confirmed")),
                    };
                    if self.panel() == Some(&What::Quick(Quick::Sound)) && self.st.preset_draft.is_none() {
                        self.st.preset_error = error;
                        self.dirty |= topic::VIEW;
                    }
                    self.say(&name, error.unwrap_or(tr("Preset applied")));
                }
            }
            // One connection is reported many times.
            Msg::Device => self.device_came(1500),
            Msg::Brightness(v) => {
                if self.tells_brightness() && !matches!(self.grab, crate::input::Grab::Slide(Slide::Brightness(_) | Slide::Display(_), ..)) {
                    self.brightness_shown(v);
                }
            }
            Msg::Unpaired(id, ok) => {
                if st.removing_device == Some(id) {
                    st.removing_device = None;
                    if ok {
                        st.net.devices.retain(|d| d.container != id);
                        self.devices.low.forget(id);
                    }
                    let _ = self.to.net.send(net::Cmd::Devices);
                    self.dirty |= topic::NET;
                    if !ok {
                        self.say("Bluetooth", tr("Could not remove device"));
                    }
                }
            }
            Msg::BatteryHub(path, result) => {
                if st.cfg.tools.chosen(Tool::BatteryHub) == Some(path.as_str()) {
                    if result.as_ref().is_ok_and(|readings| readings != &st.hub.devices) {
                        self.devices.changed = Some(Instant::now());
                    }
                    st.hub.finish(result);
                } else {
                    st.hub.busy = false;
                }
                self.dirty |= topic::NET;
                if matches!(self.panel(), Some(What::Settings(Page::Islands))) {
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::Net(mut n) => {
                if n.switched != self.switched {
                    n.keep_switches(&st.net);
                }
                if st.net != n {
                    let changed_list = st.net.blocked != n.blocked;
                    st.sync_wifi_actions(&n);
                    if st.net.devices != n.devices {
                        self.devices.changed = Some(Instant::now());
                    }
                    st.net = n;
                    if st.forget_device.is_some_and(|id| !st.can_forget_device(id)) {
                        st.forget_device = None;
                    }
                    if changed_list {
                        if st.field == Some(Field::WifiPassword) {
                            self.set_field(None);
                        }
                        self.forget_password();
                        self.dirty |= topic::VIEW;
                    }
                    self.dirty |= topic::NET;
                }
            }
            Msg::Screens(v) => {
                if !self.waiting(Tick::ReadLight) && !matches!(&self.grab, crate::input::Grab::Slide(Slide::Brightness(_) | Slide::Display(_), ..)) {
                    self.st.screens = v;
                    if let Some(m) = self.st.light_target() {
                        if let (Some((level, _)), Some(screen)) = (&mut self.st.light, self.st.screens.iter().find(|s| s.monitor == m)) {
                            *level = screen.level;
                        }
                    }
                    self.dirty |= topic::SOUND;
                    if self.panel() == Some(&What::Quick(Quick::Displays)) && self.st.screens.is_empty() {
                        self.open(What::Quick(Quick::Main), None, None);
                    }
                }
            }
            Msg::Schemes((mode, plans)) => {
                if (st.mode, &st.plans) != (mode, &plans) {
                    (st.mode, st.plans) = (mode, plans);
                    self.dirty |= topic::POWER;
                }
            }
            Msg::InUse(v) => {
                st.in_use = v;
                self.dirty |= topic::PRIVACY;
            }
            Msg::Exclusive(front, on) => {
                if self.exclusive.finish(front, on, wins::foreground(), Instant::now()) {
                    self.after(Tick::Look, 0);
                }
            }
            Msg::Xbox(on) => {
                if self.xbox != on {
                    self.xbox = on;
                    self.reserve();
                    self.look_around();
                }
            }
            // It may still be on its way when nobody wants to know any more.
            Msg::Keyboard(now) if self.to.keyboard.is_some() => self.typed_with(now),
            Msg::Keyboard(_) => {}
            Msg::TouchKeyboardFailed => self.say(tr("Touch keyboard"), tr("Windows did not allow it")),
            Msg::RunFinished(epoch, Some(line)) => {
                self.st.run_history.remember(epoch, line);
                self.dirty |= topic::EDIT;
            }
            Msg::RunFinished(_, None) => self.say(tr("Run"), tr("That did not work")),
            Msg::Desks(d) => {
                self.st.desks = d;
                self.dirty |= topic::APPS;
            }
            Msg::Notes(e) => self.notes(e),
            Msg::Band(sample) => {
                if let Some((id, tones)) = self.sampler.finish(sample, Instant::now()) {
                    if let Some(s) = self.screens.iter_mut().find(|s| s.m.id == id && s.tones != tones) {
                        s.tones = tones;
                        self.dirty |= topic::VIEW;
                    }
                }
                self.schedule_band();
            }
            Msg::Tray(e) => self.tray(e),
            Msg::TaskbarSpace(bars) => {
                // Explorer may recreate its native bar while an OLE file drag is
                // hovering over Smooth.  Do not adopt that transient work area:
                // immediately cover the bar again and let the post-drop check
                // settle the real state.  Without this guard, dropping a file on
                // an app can leave the Windows taskbar visible until restart.
                if Self::recover_taskbar_after_drag(self.dropping, !self.run.trial && st.replaces_taskbar()) {
                    taskbar::cover_again();
                    self.after(Tick::CoverAfterDrop, 250);
                    return;
                }
                if st.replaces_taskbar() && !self.run.trial && st.cfg.bar.effective_backing() != Backing::Off {
                    let kept = bars
                        .into_iter()
                        .filter_map(|b| {
                            let s = self.screens.iter().find(|s| s.m.id == b.monitor)?;
                            Some((b.monitor, crate::layout::Measured { edge: b.edge, pixels: b.pixels, scale: s.scale }))
                        })
                        .collect();
                    if st.kept != kept {
                        st.kept = kept;
                        self.dirty |= topic::VIEW;
                        if st.cfg.bar.effective_style().samples() {
                            self.after(Tick::Look, 0);
                        }
                    }
                }
            }
            Msg::Numbers(n) => {
                if st.show_badges() {
                    st.numbers = n;
                    self.dirty |= topic::APPS;
                }
            }
            Msg::NotSaved(p) => self.not_saved(&p),
            Msg::Windows(wins::Change::List) => self.after(Tick::Windows, 40),
            Msg::Windows(wins::Change::Capture(h)) => {
                for s in &self.screens {
                    if wins::capture_on(h, &s.m) {
                        win::behind_capture(s.show, h);
                        win::behind_capture(s.input, h);
                    }
                }
            }
            Msg::Windows(wins::Change::Foreground) => {
                self.yield_to_switcher();
                self.tray_foreground(false);
                self.replace_start();
                self.look_at_keyboard();
                if self.st.cfg.bar.effective_style().samples() {
                    self.after(Tick::Look, 0);
                } else if self.st.cfg.bar.follows_active() {
                    self.after(Tick::Look, 80);
                }
                if self.game {
                    self.after(Tick::Windows, 40);
                }
            }
            Msg::Windows(wins::Change::Moved) => {
                let delay = if st.cfg.bar.effective_style().samples() { 0 } else { 60 };
                self.after(Tick::Look, delay);
            }
            Msg::Windows(wins::Change::Banner) => {
                self.to.notes(notify::Cmd::Look);
                if self.banner.shown(Instant::now()) {
                    wins::let_banner();
                }
                self.later(Tick::Banner, 2500);
            }
            Msg::Windows(wins::Change::Bubble(h)) => {
                if !self.tells_volume() {
                    return;
                }
                self.bubble.0 = h;
                if self.bubble.1.window(Instant::now()) || smooth_platform::indicator::volume_end(h) {
                    self.instead_of_bubble();
                }
            }
            Msg::Windows(wins::Change::Taskbar) => {
                if self.replacing() {
                    // The WinEvent thread has already hidden any opaque bars.
                    self.after(Tick::Cover, 300);
                }
            }
            Msg::Stats { .. } if !self.visible => {}
            Msg::Stats { sample: mut s, requested_adapter, disks_scanned, top } => {
                if self.watches(Island::Memory) {
                    self.meter_sample(Island::Memory, s.mem_used, s.mem_total);
                }
                if self.watches(Island::Cpu) {
                    let (busy, total) = cpu_interval(self.st.stats.cpu_ticks, s.cpu_ticks);
                    self.meter_sample(Island::Cpu, busy, total);
                }
                let st = &mut self.st;
                let was = views::bar::meters(st);
                traffic_sample(&mut st.traffic, &st.stats, &mut s, self.looks > 0 && requested_adapter == st.cfg.bar.adapter);
                let changed = st.cfg.bar.data_usage && st.cfg.bar.zone(Island::Network).is_some() && self.looks > 0 && st.usage.observe(st.today(), s.counters);
                st.cpu.push_back(s.cpu);
                if st.stats.gpus.first().map(|g| &g.name) != s.gpus.first().map(|g| &g.name) {
                    st.gpu.clear();
                }
                if st.stats.gpus.iter().map(|g| (&g.name, g.celsius.is_some())).ne(s.gpus.iter().map(|g| (&g.name, g.celsius.is_some()))) {
                    self.dirty |= topic::VIEW;
                }
                if st.stats.performance.map(|p| p.limit > 0) != s.performance.map(|p| p.limit > 0) || st.stats.link_bps.is_some() != s.link_bps.is_some() {
                    self.dirty |= topic::VIEW;
                }
                let disk_layout = |d: &stats::Disk| (d.letter, d.physical, d.network, d.heat.is_some());
                if disks_scanned && st.stats.disks.iter().map(disk_layout).ne(s.disks.iter().map(disk_layout)) {
                    self.dirty |= topic::VIEW;
                }
                match s.gpus.first() {
                    Some(g) => st.gpu.push_back(g.load),
                    None => st.gpu.clear(),
                }
                for load in [&mut st.cpu, &mut st.gpu] {
                    while load.len() > 60 {
                        load.pop_front();
                    }
                }
                apply_sample(&mut st.stats, s, disks_scanned);
                let panel = live_meter(self.shown.panel.as_ref().map(|p| &p.what), st.process_list.paused);
                if let Some((_, t)) = top.filter(|(by, _)| Some(*by) == ranking(panel)) {
                    st.top = t;
                }
                // A curve always moves on, and a panel shows more than the bar.
                self.dirty |= if st.cfg.bar.combined() || matches!(panel, Some(What::Widget(_) | What::Meters | What::Processes)) {
                    topic::STATS
                } else {
                    views::bar::meters(st).iter().zip(&was).filter(|(now, was)| now != was).fold(views::bar::curves(st), |all, (m, _)| all | m.0)
                };
                if changed && !self.unsaved.usage {
                    self.unsaved.usage = true;
                    self.after(Tick::Save, 60_000);
                }
                // Identical compact readings skip refresh(), which normally
                // schedules the next sample. Do not force a paint just to poll.
                if self.dirty == 0 {
                    self.schedule_stats();
                }
            }
            Msg::Copied(c, from) => {
                if !smooth_core::config::clipboard_excluded(&from, &st.cfg.feeds.clipboard_exclusions) {
                    self.copied(c);
                }
            }
            Msg::Downloaded(d) => self.downloaded(d),
            Msg::Dragged => self.drag_on(),
            Msg::Taken(yes) => self.taken(yes),
            Msg::NotOpened(name) => self.say(tr("That did not work"), &name),
            Msg::LaunchResult(request, opened, program) => {
                if let Some(i) = self.placements.iter().position(|p| p.since == request) {
                    if opened {
                        self.placements[i].launched = true;
                        if let Some(exe) = program.filter(|path| placement_exe(path)) {
                            self.placements[i].exe = Some(exe);
                        }
                    } else {
                        self.placements.remove(i);
                    }
                }
                // Some apps have already reported their new window by the time the shell returns.
                self.place_launches();
            }
            Msg::Dropped(all, after, screen) => self.pin_dropped(&all, after.as_deref(), screen.as_deref()),
            Msg::Icon(k, window, p) => {
                if window.is_some_and(|w| !st.owns_icon(&k, w)) {
                    // The profile may have changed while a slow icon query was outstanding.
                    // Retry a pending entry only. A newer successful picture always wins.
                    let mut cache = st.icons.borrow_mut();
                    if cache.get(&k).is_some_and(Option::is_none) {
                        cache.remove(&k);
                        self.dirty |= topic::ICONS;
                    }
                    return;
                }
                if let Some(path) = k.strip_prefix("wall:") {
                    if !st.gallery.as_ref().is_some_and(|g| g.visible(st.wall_page).iter().any(|p| p == path)) {
                        return;
                    }
                }
                if p.is_none() && st.icons.borrow().get(&k).is_some_and(Option::is_some) {
                    // A slower failed load must not replace a good picture.
                    return;
                }
                self.missing_icons.result(&k, p.is_none() && st.task_icon_source(&k), Instant::now());
                // Whatever is still in use will be asked for again.
                if st.icons.borrow().len() > 500 {
                    st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
                }
                st.icons.borrow_mut().insert(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                self.dirty |= topic::ICONS;
                self.schedule_icons();
            }
            Msg::StartPins(v) => {
                let v = v.unwrap_or_default();
                if v.is_empty() {
                    return self.say(tr("That did not work"), tr("Windows does not tell what is pinned there"));
                }
                let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
                let shared = shared(&st.apps);
                let ids = smooth_core::tasks::start_ids(&v, &apps, &shared);
                // The pins of the bar, which Start shows until it has its own, are on the bar anyway.
                self.set(|c| {
                    let pins = c.bar.start_pins.get_or_insert_default();
                    ids.iter().for_each(|id| pins.set_pin(id, true));
                });
                self.say(tr("The pins are in Start now"), "");
            }
            Msg::UserName(name) => {
                if st.user != name {
                    st.user = name;
                    self.dirty |= topic::PILL | topic::VIEW;
                }
            }
            Msg::UserPicture(path) => {
                self.to.picture_pending = false;
                if st.user_picture != path {
                    st.user_picture = path;
                    self.dirty |= topic::ICONS;
                }
            }
            Msg::Apps(v) => {
                if st.apps == v {
                    return;
                }
                let gone = st.apps.iter().filter(|a| !v.iter().any(|b| b.id == a.id));
                // Before Windows knew a new app there was at best the icon of its window to be had. The first list
                // is no news, though: only what could not be found comes again.
                let first = st.apps.is_empty();
                let new = v.iter().filter(|a| !st.apps.iter().any(|b| b.id == a.id));
                let new = new.filter(|a| !first || matches!(st.icons.borrow().get(&a.id), Some(None)));
                let other: Vec<String> = gone.chain(new).map(|a| a.id.clone()).collect();
                if !other.is_empty() {
                    st.icons.borrow_mut().retain(|k, _| !other.contains(k));
                    self.dirty |= topic::ICONS;
                }
                st.apps = v;
                if !st.cfg.alerts.muted.is_empty() {
                    st.prune_notices(&[]);
                    self.dirty |= topic::NOTES;
                }
                self.mend_pins();
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH;
            }
            // Whoever writes may not be done yet.
            Msg::DataChanged => self.after(Tick::Reread, 300),
            Msg::AppsChanged => self.apps_changed(1200),
            Msg::Uninstalled(_, name, Err(e)) => self.say(&format!("{}: {name}", tr("That did not work")), &e),
            Msg::Uninstalled(id, name, Ok(())) => {
                st.apps.retain(|a| a.id != id);
                st.icons.borrow_mut().remove(&id);
                let bar = st.pins().contains(&id).then(|| st.pins().to_vec());
                if st.cfg.bar.start_pins.as_ref().is_some_and(|v| v.contains(&id)) || bar.is_some() || st.cfg.bar.screen_pins.values().any(|pins| pins.contains(&id)) {
                    self.set(|c| {
                        for pins in c.bar.screen_pins.values_mut() {
                            pins.retain(|p| *p != id);
                        }
                        if let Some(start) = &mut c.bar.start_pins {
                            start.set_pin(&id, false);
                        }
                        if let Some(mut pins) = bar {
                            pins.retain(|p| *p != id);
                            c.bar.pins = Some(pins);
                        }
                    });
                }
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH | topic::ICONS;
                // Its shortcut may go a moment later, so rescan once it has settled.
                self.apps_changed(2000);
                self.say(&tr("{} is uninstalled").replace("{}", &name), "");
            }
            Msg::Pins(v) => {
                st.taskbar_pins = smooth_core::tasks::taskbar_ids(&v);
                st.shortcuts = v;
                self.mend_pins();
                self.windows();
            }
            Msg::PinLinks(links) => {
                let pins = st.cfg.bar.pins.iter().chain(st.cfg.bar.screen_pins.values()).flatten();
                for link in links {
                    if pins.clone().any(|p| *p == link.file) && !st.pin_links.iter().any(|s| s.file == link.file) {
                        st.pin_links.push(link);
                    }
                }
                self.windows();
            }
            Msg::Name(exe, name) => {
                st.names.insert(exe, name);
                self.dirty |= topic::APPS | topic::STATS;
            }
            Msg::Recent(v) => {
                st.recent = v;
                self.dirty |= topic::SEARCH;
            }
            Msg::WindowsSettings(items) => {
                st.windows_settings = items;
                if st.cfg.search.windows_settings {
                    self.refresh_search();
                    self.dirty |= topic::SEARCH;
                }
            }
            Msg::Files(q, v) => {
                if st.draft(Field::Search).trim() == q {
                    let prior = st.results.get(st.selected).cloned();
                    st.results.retain(|h| !matches!(h.icon, IconRef::File(_)));
                    st.results.extend(v.iter().map(crate::search::file_hit));
                    crate::search::sort(&mut st.results, st.cfg.search.everything);
                    let selected = crate::search::reselect(&st.results, st.selected, prior.as_ref());
                    self.reveal |= selected != st.selected;
                    st.selected = selected;
                    self.dirty |= topic::SEARCH;
                }
            }
            Msg::Reads(yes) => {
                st.reads = Some(yes);
                self.dirty |= topic::LISTS;
            }
            Msg::Words(found) => self.words(found),
            Msg::Qr(turn, result) => {
                if let Some(scan) = st.qr.as_mut().filter(|s| s.turn == turn) {
                    scan.result = Some(result);
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::Weather(turn, _) if !jobs::WEATHER.counts(turn) => {}
            Msg::Towns(turn, _) if !jobs::TOWNS.counts(turn) => {}
            Msg::Events(turn, ..) if !jobs::CALENDARS.counts(turn) => {}
            Msg::Github(turn, _) if !jobs::GITHUB.counts(turn) => {}
            Msg::Weather(_, w) => match w {
                Some(w) => {
                    st.weather = Some(w);
                    self.dirty |= topic::WEATHER;
                }
                // Perhaps there is no network yet.
                None => self.later(Tick::Weather, 60_000),
            },
            Msg::Towns(_, v) => {
                st.towns = v;
                self.dirty |= topic::VIEW;
            }
            Msg::Events(_, v, status) => {
                st.events = v;
                st.calendar_status = status;
                st.refreshing_calendars = false;
                st.refresh_year();
                self.check_reminders();
                self.dirty |= topic::AGENDA | topic::VIEW;
            }
            Msg::Github(_, v) => {
                if st.github != v {
                    st.github = v;
                    self.dirty |= topic::GITHUB;
                }
            }
            Msg::Live(turn, active) => {
                if jobs::LIVE.counts(turn) {
                    st.live_loading = false;
                    // The gateway reports elapsed time in flight, not live token counts.
                    // Reuse its daily provider speed; never fetch a full report each tick.
                    let label = active.map(|a| {
                        if !st.reporting && st.reported.is_none_or(|t| t.elapsed() >= Duration::from_secs(300)) {
                            st.reporting = true;
                            jobs::report(&self.link);
                        }
                        match st.report.as_ref().and_then(|r| r.totals[0].get(&a.provider)?.speed()) {
                            Some(rate) => format!("{} · {} Ø{rate:.0} tok/s", a.label, tr("Today")),
                            None => a.label,
                        }
                    });
                    if st.live != label {
                        st.live = label;
                        self.dirty |= topic::PILL;
                    }
                    self.after(Tick::Live, 1000);
                }
            }
            Msg::Applied(turn, ok) => {
                if jobs::ROUTES.counts(turn) && st.cfg.ai.magpie {
                    jobs::routes(&self.link);
                    self.say("Magpie", if ok { tr("Routing updated") } else { tr("Routing change failed") });
                }
            }
            Msg::Report(turn, report) => {
                if jobs::REPORT.counts(turn) && st.cfg.ai.magpie {
                    st.reporting = false;
                    st.report_failed = report.is_none();
                    st.reported = Some(Instant::now());
                    if st.period == usage::magpie::FORTNIGHT && report.as_ref().is_none_or(|r| r.costs.is_empty()) {
                        st.period = 0;
                    }
                    st.report = report;
                    self.dirty |= topic::LIMITS;
                }
            }
            Msg::Routes(turn, rows) => {
                if jobs::ROUTES.counts(turn) && st.cfg.ai.magpie {
                    st.routing = false;
                    st.routes = Some(rows);
                    self.dirty |= topic::LIMITS;
                }
            }
            Msg::PanelFailed => self.say("Magpie", tr("Magpie unavailable")),
            Msg::CliLimits(cli, turn, result) => {
                if cli.turn.counts(turn) && st.cfg.tools.chosen(cli.tool).is_some() {
                    let check = st.cli_limits.entry(cli.tool).or_default();
                    check.busy = false;
                    st.accounts.retain(|p| !p.id.starts_with(cli.prefix));
                    match result {
                        Ok(plan) => {
                            check.error = None;
                            let order = jobs::limit_order(cli.prefix);
                            let at = st.accounts.iter().position(|p| jobs::limit_order(&p.id) > order).unwrap_or(st.accounts.len());
                            st.accounts.insert(at, plan);
                        }
                        Err(error) => check.error = Some(error),
                    }
                    self.dirty |= topic::LIMITS;
                    self.limits();
                }
            }
            Msg::Magpie(turn, reading) => {
                if jobs::MAGPIE.counts(turn) && st.cfg.ai.magpie {
                    st.refreshing_magpie = false;
                    st.accounts.retain(|p| !p.id.starts_with("magpie:"));
                    st.magpie_total = reading.as_ref().map(|r| r.total);
                    st.last_provider = reading.and_then(|r| {
                        st.accounts.extend(r.plans);
                        r.last
                    });
                    self.dirty |= topic::LIMITS;
                    self.limits();
                }
            }
            Msg::Limits(turn, result) => {
                st.reading_limits = false;
                self.dirty |= topic::LIMITS;
                let Some((mut accounts, found)) = result.filter(|_| jobs::LIMITS.counts(turn)) else {
                    self.after(Tick::Limits, 0);
                    return;
                };
                accounts.extend(st.accounts.iter().filter(|p| jobs::limit_order(&p.id) > 0).cloned());
                if st.found.codex_since != found.codex_since {
                    // A new account's lower usage is not a reset of the previous plan.
                    self.used_up.retain(|(id, _, _), _| id != "codex");
                }
                (st.accounts, st.found) = (accounts, found);
                self.limits();
            }
            Msg::Release(a) => self.newest(a),
            Msg::Fetched(v) => {
                if st.update.busy() {
                    st.update.stage = Stage::Fetching(v);
                    self.dirty |= topic::UPDATE;
                }
            }
            Msg::Updated(Ok(())) => {
                st.update.stage = Stage::Ready;
                self.dirty |= topic::UPDATE;
                self.quit();
            }
            Msg::Updated(Err(e)) => {
                if self.panel() != Some(&What::Update) {
                    self.say(tr("That did not work"), &e);
                }
                self.st.update.stage = Stage::Failed(e);
                self.dirty |= topic::UPDATE;
            }
            Msg::Agents(now) => {
                if now != st.agents {
                    self.agents(now);
                }
            }
            Msg::Wallpaper(small, accent, blurred) => {
                let other = replace_pictures(&mut st.desktops, small);
                let glass = replace_pictures(&mut self.walls, blurred);
                let accent = accent.unwrap_or(smooth_core::color::rgb(0x7aa2f7));
                if accent != st.accent || glass {
                    st.accent = accent;
                    self.look();
                    self.restyle();
                }
                if other {
                    self.dirty |= topic::WALL;
                }
            }
            Msg::DesktopChanged => self.wallpaper(),
            Msg::Wallpapers(request, gallery) => {
                if request != st.wall_request {
                    return;
                }
                st.wall_page = gallery.page_of(st.wall_reveal.take().as_deref().unwrap_or(&gallery.current));
                st.gallery = Some(gallery);
                self.dirty |= topic::WALL;
            }
            Msg::WallpaperApplied(request, path, ok) => {
                if request == st.wall_request {
                    st.wall_applying = false;
                    if ok {
                        if let Some(g) = &mut st.gallery {
                            g.current = path;
                        }
                        self.dirty |= topic::WALL;
                    }
                }
                if !ok {
                    self.say(tr("That did not work"), tr("Wallpaper"));
                }
            }
            Msg::WallpaperDialog { turn, monitor, import, result } => {
                let mut reveal = None;
                match result {
                    Ok(Some(path)) if import => reveal = Some(path),
                    Ok(Some(folder)) => self.set(|cfg| cfg.look.wallpaper_folder = folder),
                    Ok(None) => {}
                    Err(e) => self.say(tr("That did not work"), &e),
                }
                if self.panel_turn == turn && self.shown.panel.is_none() && self.shown.menu.is_none() && !self.game && !self.covered.contains(&monitor) && self.screen(monitor).is_some() {
                    self.open_panel(What::Widget(Island::Wallpaper), Some(monitor), None, false);
                    self.st.wall_reveal = reveal;
                }
            }
            Msg::FileClosed(place) => {
                if place.still_current(self.panel_turn, &self.shown) {
                    self.resume_settings(place, false);
                }
            }
            Msg::ChosenIcon(id, path) => self.set(move |c| {
                c.bar.icons.insert(id.clone(), path.clone());
                if id == crate::views::bar::START {
                    c.bar.start_button = StartButton::Picture;
                }
            }),
            Msg::ChosenTool(Tool::Muse, path) if !os::agents::muse_cli(&path) => self.say("Muse Code", tr("Choose muse.exe to query your limits")),
            Msg::ChosenTool(Tool::OpenCodeGo, path) if !os::agents::opencode_cli(&path) => self.say("OpenCode Go", tr("Choose opencode.exe or opencode-cli.exe to query your limits")),
            Msg::ChosenTool(Tool::BatteryHub, path) if !os::agents::battery_reader(&path) => self.say("BatteryHub", tr("Choose batteryhub-json.exe for 2.4 GHz devices")),
            Msg::ChosenTool(t, path) => self.set(move |c| *c.tools.slot(t) = path.clone()),
            Msg::ClipboardExclusion(path) => self.set(move |c| c.feeds.exclude_clipboard_app(&path)),
            Msg::ChosenTimerSound(path) => {
                if audio::timer_file(&path) {
                    self.set(move |c| c.home.timer_sound = path);
                } else {
                    self.say(tr("Timer sound"), tr("That did not work"));
                }
            }
            Msg::Kept(Ok(())) => self.say(tr("The settings are saved"), ""),
            Msg::Kept(Err(e)) => self.say(tr("That did not work"), &e),
            Msg::Loaded(None) => self.say(tr("That did not work"), tr("This file does not hold settings of Smooth")),
            Msg::Loaded(Some(new)) => {
                // Which programs start is not for a file to say that may come from somebody else.
                self.set(|c| {
                    let general = smooth_core::config::General { welcomed: c.general.welcomed, ..new.general.clone() };
                    *c = Config { general, tools: std::mem::take(&mut c.tools), ..*new };
                });
                self.say(tr("The settings are loaded"), "");
            }
            Msg::Picked(p) => self.picked(p),
            Msg::Drives(d) => {
                if self.st.drives != d {
                    self.st.drives = d;
                    self.dirty |= topic::POWER;
                }
            }
            Msg::Ejected(d, done) => {
                self.st.ejecting.retain(|n| *n != d.number);
                self.dirty |= topic::POWER;
                if done {
                    self.st.drives.retain(|x| x.number != d.number);
                    self.say(tr("Safe to remove"), &d.name());
                } else {
                    self.say(tr("Could not be ejected"), &tr("Something on {} may still be open").replace("{}", &d.name()));
                }
                self.after(Tick::Drives, 500);
            }
            Msg::Recycled(what) => {
                self.refresh_bin();
                self.say(tr("Moved to the Recycle Bin"), &what);
            }
            Msg::BinChanged => self.refresh_bin(),
            Msg::BinTotals(totals) => {
                self.bin_busy = false;
                if st.cfg.bar.has_bin() && st.bin != totals {
                    st.bin = totals;
                    self.dirty |= topic::APPS;
                }
            }
        }
    }

    // The desktop around.

    /// Everything about how it looks: language, colours, motion.
    pub fn look(&mut self) {
        let (cfg, sys) = (&self.st.cfg, self.st.look);
        let previous = smooth_core::i18n::tag();
        smooth_core::i18n::set_language(smooth_core::i18n::resolve(&cfg.general.language, sys.language));
        if previous != smooth_core::i18n::tag() {
            if let Some(worker) = &self.to.keyboard {
                let _ = worker.send(keyboard::Ask::Refresh);
            }
        }
        smooth_core::i18n::set_typed(&util::typed_languages());
        self.gfx.shared.set_locale(smooth_core::i18n::tag());
        self.motion = Motion {
            style: if cfg.look.style == MotionStyle::Calm || self.st.saving() { Style::Calm } else { Style::Springy },
            speed: match cfg.look.speed {
                MotionSpeed::Relaxed => Speed::Relaxed,
                MotionSpeed::Normal => Speed::Normal,
                MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: !self.st.moves() || self.game,
        };
        let round = cfg.bar.round_icons;
        self.st.colour();
        let dark = self.st.pal.dark;
        if (crate::icons::LIGHT.swap(!dark, Relaxed) == dark) | (crate::icons::ROUND.swap(round, Relaxed) != round) {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
        }
        self.st.tray_pictures(&[]);
        if previous != smooth_core::i18n::tag() {
            self.lyrics();
        }
    }
    /// Without transparency in Windows there is nothing to blur, and a contrast theme wants a plain background.
    fn solid(&self) -> bool {
        self.st.solid_glass()
    }
    fn wallpaper_glass(&self) -> bool {
        self.st.cfg.look.glass == Glass::Wallpaper || (self.st.cfg.look.glass == Glass::Live && (!util::live_glass() || self.st.saving()))
    }
    pub fn restyle(&mut self) {
        let solid = self.solid();
        let use_wall = self.wallpaper_glass();
        for s in &mut self.screens {
            let wall = self.walls.get(&s.m.id).filter(|_| use_wall);
            s.band_wall = self.walls.get(&s.m.id).filter(|_| self.st.cfg.bar.effective_style() == BackingStyle::Frost).cloned();
            let _ = s.restyle(&self.st, self.motion, solid, wall);
        }
        self.dirty = topic::ALL;
    }
    pub fn wallpaper(&self) {
        let glass = self.wallpaper_glass() || self.st.cfg.bar.effective_style() == BackingStyle::Frost;
        // The accent colour needs the main screen only.
        let count = if glass || self.st.cfg.bar.zone(Island::Wallpaper).is_some() { usize::MAX } else { 1 };
        let area = |m: &util::Monitor| (m.id, m.x, m.y, m.w, m.h);
        // Cache the backgrounds once, rather than decoding them on every Alt+Tab.
        let v = if self.st.cfg.bar.follows_active() && self.run.screens == 0 {
            util::monitors().iter().take(count).map(area).collect()
        } else {
            self.screens.iter().take(count).map(|s| area(&s.m)).collect()
        };
        jobs::wallpaper(&self.link, v, glass);
    }

    /// The screens that get a bar. Notes on the way which ones there are to choose from.
    fn monitors(&mut self) -> Vec<util::Monitor> {
        let all = util::monitors();
        let displays = Display::list(&all, &util::monitor_names());
        if self.st.displays != displays {
            let private = self.st.private_previews(self.st.monitor);
            self.st.displays = displays;
            self.sync_preview_privacy(private);
            self.dirty = topic::ALL;
        }
        match self.run.screens {
            0 => self.st.bar_screens(&self.st.cfg).into_iter().map(|n| all[n].clone()).collect(),
            bits => all.into_iter().enumerate().filter(|(n, _)| bits >> n & 1 == 1).map(|m| m.1).collect(),
        }
    }
    /// Move just the single overlay. Never reinitialise the tray, keys or device
    /// workers on a focus change. Finish interacting with an open panel first.
    fn follow_active(&mut self) {
        if !self.st.cfg.bar.follows_active() || self.run.screens != 0 || self.run.hands_off || self.screens.len() != 1 || self.st.displays.len() < 2 {
            return;
        }
        let front = wins::foreground();
        let id = wins::monitor_of(front);
        if id == self.st.main || !self.st.follow_target(front, wins::root_owner(front), id) {
            return;
        }
        // Focus often changes on mouse-down, before the button comes up. Retry
        // promptly rather than waiting for the next two-second display check.
        if keys::mouse_down() || keys::modifiers_held() {
            self.after(Tick::Look, 160);
            return;
        }
        if self.interacting()
            || self.shown.parked.is_some()
            || self.shown.picker.is_some()
            || self.shown.cargo.is_some()
            || self.taking.is_some()
            || self.tray_click.is_some()
            || self.passing.is_some()
        {
            return;
        }
        let Some(m) = util::monitors().into_iter().find(|m| m.id == id) else { return };
        // Make the destination before giving up a working bar and its reserved space.
        let Ok(next) = Overlay::new(&self.gfx, &self.st, &m, wins::fullscreen(front) == Some(id), false) else { return };
        if wins::foreground() != front || wins::monitor_of(front) != id {
            return;
        }
        self.end_peek();
        self.hide_tip();
        self.tray_hover.end();
        (self.hover, self.pointer, self.edge, self.focus, self.revealed, self.corner) = Default::default();
        self.shown.level = None;
        self.st.keys = None;
        self.st.held_music = None;
        self.screens[0] = next;
        self.bind_bars();
        self.reserve();
    }
    fn build(&mut self) -> Result<()> {
        smooth_compose::glass::clear_springs();
        self.screens.clear();
        self.update_band(&[]);
        // A game that changes the resolution brings us here while it has the screen.
        let full = wins::fullscreen(wins::foreground());
        let mut screens = Vec::new();
        for m in self.monitors() {
            let game = self.game && taken(full.as_slice(), m.id);
            screens.push(Overlay::new(&self.gfx, &self.st, &m, full == Some(m.id), game)?);
        }
        if screens.is_empty() {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        self.screens = screens;
        self.bind_bars();
        // Both take a while to answer, and the panel that shows them should open complete.
        let _ = self.to.light.send(power::Cmd::Refresh);
        let _ = self.to.power.send(power::Pick::Refresh);
        Ok(())
    }
    fn bind_bars(&mut self) {
        tray::clear_places();
        self.st.kept.clear();
        self.st.filled.clear();
        for s in &self.screens {
            crate::drop::accept(s.input);
        }
        self.st.monitor = self.screens.first().map_or(0, |s| s.m.id);
        self.st.main = self.st.monitor;
        self.st.bars = self.screens.iter().map(|s| s.m.id).collect();
        if !self.st.cfg.bar.screen_pins.is_empty() {
            self.later(Tick::Windows, 0);
        }
        // A display change must not turn a single-screen notice into a broadcast.
        if self.st.told_on.is_some_and(|id| !self.st.bars.contains(&id)) || self.st.cfg.alerts.screen == TellOn::Main {
            self.st.told_on = self.teller();
        }
        let px = if self.screens.iter().any(|s| s.scale > 1.55) || self.st.cfg.bar.follows_active() && crate::icons::SIZE.load(Relaxed) == 96 { 96 } else { 64 };
        if crate::icons::SIZE.swap(px, Relaxed) != px {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
        }
        self.restyle();
    }
    /// Screens came, went or changed size.
    fn rebuild(&mut self, waking: bool) {
        let same = {
            let now = self.monitors();
            !now.is_empty() && now.len() == self.screens.len() && now.iter().zip(&self.screens).all(|(a, b)| *a == b.m)
        };
        // Windows may restore the monitor geometry while the session is locked but leave the
        // bar surfaces and hit regions at the compact scale they used on the lock screen. A
        // wake rebuild must therefore recreate the surfaces even when the monitor list looks
        // unchanged; merely moving the old HWNDs back leaves drawing and clicks out of sync.
        if same && !waking {
            for s in &self.screens {
                if s.restore_geometry() {
                    self.dirty = topic::ALL;
                }
            }
            if self.gfx.recover() {
                for s in &mut self.screens {
                    s.recover_thumbs();
                }
                self.restyle();
            } else {
                for s in &mut self.screens {
                    s.check_thumbs();
                }
            }
            for s in &mut self.screens {
                s.check_strip(&self.st);
                s.settle(false);
            }
            return;
        }
        self.start_over();
        // The early pass already recreated all surfaces. Do not close a
        // newly opened panel on every geometry check until the wake deadline.
        if waking && self.visible && self.failed == 0 {
            self.cancel(Tick::WakeDisplay);
            // A second display can resume composition after the first repaint.
            // Let the geometry check below finish before landing its sprites.
            self.later(Tick::SettleDisplay, 3500);
        }
        // The screens may still be waking up.
        self.after(Tick::Display, 2000);
    }
    fn release_for_sleep(&mut self) {
        self.close(false);
        self.shown = Shown::default();
        self.active = false;
        self.tray_hover.end();
        keys::stop();
        tray::stop();
        self.st.tray.clear();
        self.st.badges.clear();
        self.st.progress.clear();
        self.screens.clear();
        self.st.bars.clear();
        self.banners();
        // Keep the message host alive. Reuse the no-display recovery path so
        // hooks and the replacement tray only return after a successful build.
        self.failed = GIVE_BACK;
        taskbar::give_back(Duration::from_millis(300));
    }
    fn start_over(&mut self) {
        if !self.sleep_handoff.ready(Instant::now()) {
            return;
        }
        self.leave_start_hover();
        self.placements.clear();
        self.bar_toggle = BarToggle::default();
        if self.switch_button {
            self.clear_switch();
        }
        let settings = self.settings_place(self.shown.settings());
        let focused = settings.is_some_and(|p| self.screen(p.monitor).is_some_and(|s| wins::foreground() == s.input));
        self.end_peek();
        (self.shown, self.hover, self.edge, self.pointer, self.focus, self.switch_cursor) = (Shown::default(), None, None, None, None, None);
        self.st.keys = None;
        self.st.held_music = None;
        self.grab = crate::input::Grab::None;
        self.st.screen_scale = None;
        self.st.pin_drag = None;
        if let Some(drag) = self.st.app_drag.take() {
            self.st.order = drag.order;
        }
        self.st.group_onto = None;
        self.st.start_folder = None;
        self.cancel(Tick::StartGroup);
        self.st.tray_drag = None;
        self.gfx.recover();
        if self.build().is_ok() {
            if self.failed >= GIVE_BACK {
                self.take_over();
                self.banners();
                self.welcome();
            } else {
                self.reserve();
            }
            self.failed = 0;
        } else {
            self.after(Tick::Display, 2000);
            self.failed += 1;
            if self.failed == GIVE_BACK && !self.run.trial {
                // Nothing to show, so nobody should have to do without the real one.
                keys::stop();
                tray::stop();
                taskbar::give_back(Duration::ZERO);
                self.banners();
            }
        }
        self.wallpaper();
        self.look_around();
        if let Some(place) = settings.filter(|_| self.failed == 0) {
            self.resume_settings(place, focused);
        }
    }

    /// The words that go with what is playing, as far as they are known. Who skips through a list wants none of them, so
    /// nobody is asked before a song has played for a moment.
    fn lyrics(&mut self) {
        let song = self.st.music().filter(|t| self.st.cfg.pill.lyrics && t.duration > 0.0);
        let found = song.and_then(|t| Some((self.songs.get(&song_key(t))?, t)));
        let lines = found.and_then(|(all, t)| {
            let chosen = lyrics::pick_for(all.as_ref()?, t.duration, smooth_core::i18n::language_code());
            Some(chosen.map_or_else(|| [].into(), |s| self.lyric_display.lines(smooth_core::i18n::language_code(), &t.title, t.matching_artist(), &s.lines)))
        });
        let wish = song.filter(|t| found.is_none() && t.playing && !self.run.hands_off).map(song_key).unwrap_or_default();
        // The same queued title can be a delayed retry. Keep that wait compact
        // until its request actually starts. A missing cache value means in flight.
        let pending = match found {
            Some((cached, _)) => cached.is_none(),
            None if !wish.is_empty() && wish != self.wish => song.is_some_and(|t| lyrics::searchable(&t.title, t.matching_artist(), t.duration)),
            None => !wish.is_empty() && self.st.lyrics_pending,
        };
        if wish != self.wish {
            self.st.lyrics_failed = false;
            self.cancel(Tick::Lyrics);
            if !wish.is_empty() {
                self.after(Tick::Lyrics, 1200);
            }
            self.wish = wish;
        }
        if lines != self.st.lyrics || pending != self.st.lyrics_pending {
            self.st.lyrics_pending = pending;
            self.st.lyrics = lines;
            self.dirty |= topic::MEDIA;
        }
    }
    fn waiting_for_timeline(&self) -> bool {
        !self.run.hands_off && self.visible && self.music_card() && self.st.needs_lyric_time()
    }
    pub fn retry_lyrics(&mut self) {
        if self.st.lyrics_failed && !self.wish.is_empty() {
            self.cancel(Tick::Lyrics);
            self.ask_lyrics();
        }
    }
    /// Once for each song.
    fn ask_lyrics(&mut self) {
        let key = std::mem::take(&mut self.wish);
        self.st.lyrics_failed = false;
        let Some(t) = self.st.music().filter(|t| self.st.cfg.pill.lyrics && t.duration > 0. && song_key(t) == key) else { return };
        let url = lyrics::address(&t.title, t.matching_artist(), t.duration);
        let fallback = lyrics::first_credit(&t.title, t.matching_artist(), t.duration);
        let duration = t.duration;
        if self.songs.len() > 200 {
            self.songs.clear();
        }
        self.songs.insert(key.clone(), if url.is_some() { None } else { Some(vec![]) });
        if let Some(url) = url {
            jobs::songs(&self.link, key, url, fallback, duration);
        }
        self.lyrics();
    }
    /// Whether a panel with the music card is open.
    pub fn music_card(&self) -> bool {
        matches!(self.panel(), Some(What::Home | What::Player))
    }
    fn sings(&self) -> bool {
        let read = self.music_card() && self.st.tab == Tab::Lyrics;
        let shown = self.sees_music() && crate::views::singing(&self.st);
        (read || shown) && self.st.music().is_some_and(|t| t.playing)
    }
    /// Can music be seen in the pill of some screen? Next to a game it can, on another one.
    fn sees_music(&self) -> bool {
        self.visible && self.screens.iter().any(|s| s.side.shows(Island::Pill) && self.st.pill(s.m.id) == Pill::Media && !self.st.folded_cover(s.m.id))
    }
    /// Whether somebody can see in the pill how far the song is.
    fn progress(&self) -> bool {
        self.st.cfg.pill.progress && self.sees_music()
    }
    /// The screen where the pointer is on music in the pill, and how wide that is.
    fn over_music(&self) -> Option<(isize, f32)> {
        let (win, slot @ Slot::Bar(Island::Pill), _) = self.hover? else { return None };
        let s = self.screens.iter().find(|s| s.input == win)?;
        let f = s.surface(slot).filter(|f| f.what == What::Island(Island::Pill))?;
        let pill = &self.st.cfg.pill;
        ((pill.cover_only || pill.keys && !pill.compact) && self.st.pill(s.m.id) == Pill::Media).then_some((s.m.id, f.rect.w))
    }
    fn pointed_music_width(&self) -> Option<(isize, f32)> {
        let (win, slot @ Slot::Bar(_), _) = self.hover? else { return None };
        let screen = self.screens.iter().find(|s| s.input == win)?;
        screen.pointed_music_width(&self.st, slot)
    }
    /// Its keys come when the pointer rests there, not when it passes by, and go with it.
    pub fn media_keys(&mut self) {
        let held = self.pointed_music_width();
        if self.st.held_music != held {
            if self.st.held_music.is_some() {
                self.dirty |= topic::PILL;
            }
            self.st.held_music = held;
        }
        match (self.over_music(), self.st.keys) {
            (Some(o), Some(k)) if o.0 == k.monitor => {}
            (None, None) => self.cancel(Tick::Keys),
            (_, Some(_)) => {
                self.st.keys = None;
                self.dirty |= topic::PILL;
            }
            (Some(_), None) if !self.waiting(Tick::Keys) => self.after(Tick::Keys, 140),
            _ => {}
        }
    }
    /// Show for a moment that something small has changed.
    pub fn hint(&mut self, glyph: char, what: &str, how: &'static str) {
        if self.st.cfg.pill.changes {
            self.st.hush();
            self.st.hint = Some(Hint { glyph, what: what.into(), how, until: Instant::now() + Duration::from_millis(1800), restore: None });
            self.dirty |= topic::PILL;
        }
    }
    /// Whether the pill shows the brightness, and not Windows. That needs a bar that can be seen: on the lock screen there is none.
    fn tells_brightness(&self) -> bool {
        self.st.cfg.pill.visible && self.st.cfg.pill.brightness && self.st.bright.is_some() && self.visible && !self.game && !self.run.trial && !self.screens.is_empty()
    }
    fn tells_volume(&self) -> bool {
        keys::VOLUME.load(Relaxed) && self.st.cfg.pill.visible && self.visible && !self.game && !self.run.trial && !self.screens.is_empty()
    }
    /// Something other than the keys has changed the volume, and Windows is about to say so.
    fn instead_of_bubble(&mut self) {
        wins::hide_bubble(self.bubble.0);
        self.volume_shown();
    }
    fn take_keys(&self) {
        if self.screens.is_empty() {
            return;
        }
        let g = &self.st.cfg.general;
        let on = !self.run.trial && !self.game;
        let win_only = !self.run.trial && self.game && self.st.cfg.takes_start_key();
        keys::WIN_ONLY.store(win_only, Relaxed);
        keys::WIN.store(on && g.win_key, Relaxed);
        keys::PASS_THROUGH.store(g.pass_through.iter().fold(0, |bits, key| bits | key.bit()), Relaxed);
        keys::DESK_KEYS.store(on && g.desk_keys, Relaxed);
        let profile = if on { keys::profile_vk(g.profile_key) } else { 0 };
        keys::PROFILE_KEY.store(profile, Relaxed);
        keys::THEIR_START.store(!self.st.cfg.takes_start_key(), Relaxed);
        let alt_tab = !self.run.trial && g.alt_tab;
        keys::ALT_TAB.store(alt_tab, Relaxed);
        keys::SAME_APP.store(alt_tab && self.st.cfg.switcher.same_app, Relaxed);
        let volume = g.media_keys && self.st.cfg.pill.visible;
        keys::VOLUME.store(on && volume, Relaxed);
        // The list of Windows does the job when ours has nothing to show.
        let clips = g.clips_key && self.st.cfg.feeds.clipboard;
        keys::CLIPS.store(on && clips, Relaxed);
        keys::BAR.store(on && g.bar_key, Relaxed);
        keys::RUN.store(on && g.run_key, Relaxed);
        keys::SEARCH.store(g.search_key, Relaxed);
        keys::NOTES.store(on && self.st.cfg.home.notifications, Relaxed);
        let locks = self.st.cfg.pill.changes && self.st.cfg.pill.visible;
        keys::LOCKS.store(on && locks, Relaxed);
        if win_only || alt_tab || profile != 0 || on && (g.win_key || g.desk_keys || volume || clips || g.bar_key || g.run_key || locks) {
            keys::start(self.link.post(Msg::Key));
        } else {
            keys::stop();
        }
    }
    pub fn replacing(&self) -> bool {
        !self.run.trial && self.st.replaces_taskbar()
    }
    /// A native taskbar reported during an OLE drag is transient and must be
    /// covered rather than adopted as Smooth's new work area.
    fn recover_taskbar_after_drag(dropping: bool, replacing: bool) -> bool {
        dropping && replacing
    }
    /// Explorer can bring its bar forward during an OLE drag without sending
    /// a SHOW event. Keep checking while the pointer rests over a drop target.
    pub fn check_taskbar(&mut self, again: bool) {
        if self.visible && !self.game && self.replacing() {
            self.last_cover_check = Instant::now();
            let post = (self.st.cfg.bar.effective_backing() != Backing::Off).then(|| self.link.post(Msg::TaskbarSpace));
            taskbar::check_cover_with_space(post);
            if again {
                self.after(Tick::CheckCover, 250);
            }
        }
    }
    /// Hide the taskbar, take the keys: whatever the settings say.
    pub fn take_over(&mut self) {
        if self.screens.is_empty() {
            return;
        }
        self.take_keys();
        if self.replacing() {
            taskbar::hide_with_edge(self.bar_toggle.native_edge(&self.st, self.st.cfg.bar.reserve_space && !self.xbox));
            self.after(Tick::Cover, 500);
            // Better before there is a tray host of ours in between, but not at any price.
            taskbar::finish(Duration::from_millis(300));
            tray::start(self.link.post(Msg::Tray));
        } else if !self.run.trial {
            tray::stop();
            self.tray_hover.end();
            taskbar::give_back(Duration::ZERO);
            self.st.tray.clear();
            self.st.badges.clear();
            self.st.progress.clear();
        }
        self.reserve();
        if self.st.cfg.bar.effective_backing() == Backing::Off || !self.replacing() {
            self.st.kept.clear();
        } else {
            self.check_taskbar(false);
        }
    }
    /// Keep maximised windows off the bar, or keep an eye on whether they reach it.
    fn reserve(&mut self) {
        let c = &self.st.cfg;
        // Nothing else tells that a window was maximised by its button. A hidden bar at the top has to know it too, to
        // leave the window in front its buttons.
        let follow = |id| match self.st.hide_on(id) {
            Hide::Covered | Hide::Active => true,
            Hide::Always => self.st.edge_for(id, Island::Apps) == Edge::Top,
            Hide::Never => self.bar_toggle.hidden.contains(&id) && self.st.edge_for(id, Island::Apps) == Edge::Top,
        };
        wins::FOLLOW.store(c.bar.follows_active() || c.bar.effective_backing() == Backing::Filled || c.bar.effective_style().samples() || self.screens.iter().any(|s| follow(s.m.id)), Relaxed);
        let on = c.bar.reserve_space && self.replacing() && !self.xbox;
        if self.replacing() {
            taskbar::update_edge(self.bar_toggle.native_edge(&self.st, on));
        }
        for s in &mut self.screens {
            s.reserve(&self.st, on && !self.bar_toggle.hidden.contains(&s.m.id) && self.st.hide_on(s.m.id) == Hide::Never);
        }
    }

    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_none_or(|t| t.elapsed().as_secs() > 600) {
            self.apps_at = Some(Instant::now());
            let search = &self.st.cfg.search;
            jobs::apps(&self.link, search.folders && search.apps_as == AppsAs::List);
        }
    }
    /// Look at the apps again in `ms`, and twice more: Windows takes some seconds to put a new shortcut into its own
    /// list, or to drop one, and does not say when it has.
    fn apps_changed(&mut self, ms: u64) {
        self.apps_at = None;
        self.apps_again = APP_RESCANS.to_vec();
        self.later(Tick::Apps, ms);
    }
    fn refresh_search(&mut self) {
        if self.panel() != Some(&What::Start) {
            return;
        }
        let q = self.st.draft(Field::Search).to_string();
        if q.trim().is_empty() {
            return;
        }
        let results = crate::search::refresh(&self.st, &q, &self.st.results);
        let selected = crate::search::reselect(&results, self.st.selected, self.st.results.get(self.st.selected));
        self.reveal |= selected != self.st.selected;
        (self.st.results, self.st.selected) = (results, selected);
    }

    /// Exchange pins that cannot be started for the apps they stand for.
    fn mend_pins(&mut self) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let shared = shared(&st.apps);
        let mend = |v: &[String]| smooth_core::tasks::mend(v, &st.shortcuts, &apps, &shared);
        let bar = st.cfg.bar.pins.as_deref().map(mend);
        let screens = st.cfg.bar.screen_pins.iter().map(|(k, v)| (k.clone(), mend(v))).collect();
        let mut start = st.cfg.bar.start_pins.clone();
        let mut folders = st.cfg.bar.folders.clone();
        for a in folders.iter_mut().flat_map(|f| &mut f.apps) {
            *a = smooth_core::tasks::mend_pin(a, &st.shortcuts, &apps, &shared);
        }
        if let Some(pins) = &mut start {
            pins.mend(|id| smooth_core::tasks::mend_pin(id, &st.shortcuts, &apps, &shared));
        }
        st.taskbar_pins = mend(&st.taskbar_pins);
        self.set(|c| (c.bar.pins, c.bar.screen_pins, c.bar.start_pins, c.bar.folders) = (bar, screens, start, folders));
    }

    /// A link dropped from the desktop may never be in Explorer's taskbar
    /// list. Recover its identity after restart without blocking the UI.
    fn refresh_pin_links(&mut self) {
        let bar = &self.st.cfg.bar;
        let pins = smooth_core::tasks::together(bar.pins.iter().chain(bar.screen_pins.values()).map(Vec::as_slice));
        self.st.pin_links.retain(|s| pins.contains(&s.file));
        let missing: Vec<_> = pins.iter().filter(|p| smooth_core::tasks::link_path(p) && !self.st.pin_links.iter().any(|s| s.file == **p)).cloned().collect();
        if !missing.is_empty() {
            let link = self.link.clone();
            util::thread("pin-links", move || {
                let links = missing
                    .into_iter()
                    .map(|file| {
                        let mut shortcut = os::apps::shortcut(&file);
                        shortcut.file = file;
                        shortcut
                    })
                    .collect();
                link.send(Msg::PinLinks(links));
            });
        }
    }
    /// Pin what was dropped between the apps to that place.
    fn pin_dropped(&mut self, all: &[smooth_core::tasks::Shortcut], after: Option<&str>, screen: Option<&str>) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let shared = shared(&st.apps);
        let mut ids: Vec<String> = vec![];
        for id in all.iter().map(|s| smooth_core::tasks::stands_for(s, &apps, &shared)) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let mut pins = match screen {
            Some(key) => st.cfg.bar.screen_pins.get(key).cloned().unwrap_or_default(),
            None => st.pins().to_vec(),
        };
        let after = match after {
            Some(id) if st.cfg.bar.separate_pins && !pins.iter().any(|p| p == id) => pins.last().cloned(),
            _ => after.map(str::to_owned),
        };
        smooth_core::tasks::put(&mut st.order, &ids, after.as_deref());
        for link in all.iter().filter(|s| smooth_core::tasks::link_path(&s.file) && ids.contains(&s.file)) {
            st.pin_links.retain(|s| s.file != link.file);
            st.pin_links.push(link.clone());
        }
        // Resolve the destination before the shortcut job starts. A monitor
        // disconnect must not redirect a pending drop to the primary screen.
        smooth_core::tasks::put(&mut pins, &ids, after.as_deref());
        pins.sort_by_key(|p| st.order.iter().position(|o| o == p).unwrap_or(usize::MAX));
        self.set(|c| {
            c.bar.set_pins(screen, pins);
            c.bar.hidden_apps.retain(|h| !ids.contains(h));
        });
    }

    /// Read the list of windows and match them with apps.
    pub fn windows(&mut self) {
        let (on_bar, in_switcher) = wins::all_desktops();
        let system_all = on_bar || in_switcher;
        let switcher_all = self.st.cfg.general.alt_tab && self.st.cfg.switcher.desktops.includes_other_desktops(in_switcher);
        let all = self.lister.list(system_all || switcher_all);
        let st = &mut self.st;
        st.switcher_only = !system_all && switcher_all;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let shared = shared(&st.apps);
        let pins = st.all_pins();
        st.browser_buttons = st.single_browser_profiles(&pins, all.iter().filter(|(_, aside)| aside.is_none()).map(|(w, _)| (w.aumid.as_str(), w.exe.as_str())));
        let mut owner = HashMap::new();
        for (w, _) in &all {
            let own = smooth_core::tasks::exact_pin(&w.aumid, &pins, st.shortcuts.iter().chain(&st.pin_links))
                .or_else(|| smooth_core::tasks::own_shortcut(&w.aumid, &st.shortcuts, &apps))
                .or_else(|| if w.aumid.is_empty() { smooth_core::tasks::updated_pin(&w.exe, &pins, st.shortcuts.iter().chain(&st.pin_links)) } else { None })
                .map(str::to_string);
            let id = if let Some(id) = own {
                id
            } else {
                let borrowed = st.browser_buttons.get(&w.aumid);
                let matched = if borrowed.is_none() { smooth_core::tasks::match_window(&w.aumid, &w.exe, &w.title, st.previous_owner(w), &apps, &shared) } else { None };
                let browser = smooth_core::tasks::browser_id(&w.aumid, &w.exe).or_else(|| matched.map(|i| apps[i].0));
                if let Some(app) = browser.filter(|app| smooth_core::tasks::is_profile(&w.aumid, app) && !st.profiles.contains_key(&w.aumid)) {
                    st.profiles.extend(wins::profile(w.hwnd, app).map(|p| (w.aumid.clone(), p)));
                }
                // Keep relaunch data on the profile, but display the original pin.
                // Without metadata, fall through to a launchable app or executable.
                if let Some(pin) = borrowed {
                    pin.clone()
                } else if st.profile(&w.aumid).is_some() {
                    w.aumid.clone()
                } else {
                    let app = match matched {
                        Some(i) => apps[i].0,
                        // A pinned program that is not in the app list goes by its path.
                        None if !w.exe.is_empty() => &w.exe,
                        None => &w.aumid,
                    };
                    smooth_core::tasks::pinned_as(app, &pins, st.shortcuts.iter().chain(&st.pin_links)).to_string()
                }
            };
            owner.insert(w.hwnd, id);
        }
        let left_out = smooth_core::tasks::left_out(all.iter().map(|(w, aside)| (owner[&w.hwnd].as_str(), *aside)));
        for id in owner.values() {
            if id.contains(":\\") && !st.apps.iter().any(|a| a.id == *id) && !st.names.contains_key(id) {
                st.names.insert(id.clone(), util::file_stem(id));
                jobs::describe(&self.link, id.clone());
            }
        }
        let list: Vec<wins::Win> = all.into_iter().filter(|(w, aside)| smooth_core::tasks::shown(&owner[&w.hwnd], *aside, &st.cfg.bar.always_show)).map(|w| w.0).collect();
        // From here on the others do not exist.
        owner.retain(|h, _| list.iter().any(|w| w.hwnd == *h));
        st.away = list.iter().map(|w| w.hwnd).filter(|h| !on_bar && wins::elsewhere(*h)).collect();
        let pairs: Vec<(isize, String)> = list.iter().filter(|w| !st.away.contains(&w.hwnd)).map(|w| (w.hwnd, owner[&w.hwnd].clone())).collect();
        if st.cfg.bar.pins.is_none() && self.pins_were != pins {
            // The taskbar's pins arrive after the first look at the windows, and again with better ids. An arrangement
            // of one's own is in the settings.
            smooth_core::tasks::pins_first(&mut st.order, &pins);
            self.pins_were.clone_from(&pins);
        }
        let mut tasks = smooth_core::tasks::arrange(&mut st.order, &pins, &pairs, &st.cfg.bar.hidden_apps);
        if st.cfg.bar.recent > 0 {
            for t in smooth_core::tasks::opened(&tasks, &st.tasks) {
                st.closed.retain(|c| *c != t.id);
                st.closed.insert(0, t.id.clone());
            }
            let known = |id: &&str| st.apps.iter().any(|a| a.id == **id) && !st.cfg.bar.hidden_apps.iter().any(|h| h == *id);
            let lately = st.closed.iter().map(String::as_str).chain(st.screen.lately()).filter(known);
            tasks.extend(smooth_core::tasks::recent(&tasks, lately, st.cfg.bar.recent.into()));
        }
        let mut glow = vec![];
        for t in smooth_core::tasks::opened(&st.tasks, &tasks) {
            if st.cfg.bar.edge_glow_apps && !self.screens.is_empty() {
                // Remapping a known window to a better app ID is not a launch.
                glow.extend(t.windows.iter().copied().filter(|h| !st.owner.contains_key(h)));
            }
            let cache = st.icons.borrow();
            let Some(icon) = cache.get(&t.id) else { continue };
            if icon.is_some() && !t.id.contains(":\\") {
                continue;
            }
            // Its picture was looked for while there was no window to ask.
            let window = t.windows.first().and_then(|h| list.iter().find(|w| w.hwnd == *h)).map(Into::into);
            self.to.loader.load(t.id.clone(), window);
        }
        let changed = tasks != st.tasks || list != st.wins;
        if changed {
            let stacked: Vec<_> = list.iter().map(|w| (w.hwnd, w.pid)).collect();
            self.minimized_groups.retain_group_windows(&stacked);
            st.icons.borrow_mut().retain(|key, _| crate::icons::window_source(key).is_none_or(|(pid, hwnd, id)| stacked.contains(&(hwnd, pid)) && owner.get(&hwnd).is_some_and(|app| app == id)));
            smooth_core::tasks::track_opening(&mut st.opening_order, &stacked);
            self.dirty |= topic::APPS;
        }
        if left_out != st.left_out {
            // The settings list them.
            st.left_out = left_out;
            self.dirty |= topic::VIEW;
        }
        st.attention.retain(|h, _| owner.contains_key(h));
        st.opened.retain(|h| owner.contains_key(h));
        // Older windows are at the back.
        let new: Vec<isize> = list.iter().rev().map(|w| w.hwnd).filter(|h| !st.opened.contains(h)).collect();
        st.opened.extend(new);
        (st.wins, st.owner, st.tasks) = (list, owner, tasks);
        if changed {
            self.missing_icons.retain(|key| st.task_icon_source(key));
            self.schedule_icons();
        }
        self.place_launches();
        self.glow_edge(&glow);
        self.recent.retain(|h| wins::exists(*h));
        for h in self.switch_all.clone() {
            if !self.st.wins.iter().any(|w| w.hwnd == h) {
                self.unlist(h);
            }
        }
        self.activated();
        // The last window of the app that is being looked at is gone, so there is nothing to look at.
        if self.shown.panel.as_ref().is_some_and(|p| matches!(&p.what, What::Windows(id) if self.st.previews_on(id,p.monitor).is_empty())) {
            self.close(!self.soft);
        }
        if matches!(self.panel(), Some(What::BarFolder(id)) if self.st.in_folder(*id, self.st.monitor).is_empty()) {
            self.close(!self.soft);
        }
        // Nor is there anything left when all apps have room on the bar again.
        if self.panel() == Some(&What::Widget(Island::Apps)) {
            let sh = &self.gfx.shared;
            if self.screens.iter().any(|s| s.m.id == self.st.monitor && !crate::layout::more_apps(&self.st, sh, s.ctx)) {
                self.close(!self.soft);
            }
        }
        if let Some(p) = &self.passing {
            // The question of Windows about an administrator belongs to what was started, and may wait minimized.
            let asks = |w: &&wins::Win| if w.minimized { wins::is_consent(w.hwnd) } else { !p.known.contains(&w.hwnd) };
            let front = wins::foreground();
            let focused = self.st.wins.iter().find(|w| w.hwnd == front && asks(w));
            if let Some(w) = focused.or_else(|| self.st.wins.iter().find(asks)) {
                self.pass_to(w.hwnd, !w.minimized);
            }
        }
    }

    fn known_game(&self, hwnd: isize) -> bool {
        let exe = self.st.wins.iter().find(|w| w.hwnd == hwnd).map(|w| w.exe.to_lowercase()).unwrap_or_default();
        exe.contains("\\steamapps\\common\\") || self.st.cfg.games.exes.iter().any(|e| exe.ends_with(&e.to_lowercase())) || wins::listed_game(&exe)
    }

    /// Step aside on screens where something covers everything; respect the Start and switcher preferences in games.
    pub fn look_around(&mut self) {
        let foreground = wins::foreground();
        // Start takes focus from the game. Keep checking the window it will return to.
        let front = if self.game && self.panel().is_some() && self.before != 0 && self.screens.iter().any(|s| s.input == foreground) { self.before } else { foreground };
        let mut covered: Vec<isize> = vec![];
        let behind = wins::behind_desktop();
        let scaled = wins::scaled();
        let now = Instant::now();
        let mut exclusive = || self.exclusive.check(foreground, now, &self.to.exclusive);
        let front_full = wins::fullscreen_with(front, &mut exclusive);
        // Independent of "Step aside in games". A video on another screen
        // must not affect Win combinations in the foreground editor.
        let probe = !self.run.trial && !self.run.hands_off && front_full.is_some() && !behind.contains(&front);
        keys::FULLSCREEN.store(if probe { front } else { 0 }, Relaxed);
        // Opening a panel shouldn't change which app the bar is avoiding.
        let active = if self.screens.iter().any(|s| s.input == front) {
            self.st.active
        } else if self.st.owner.contains_key(&front) {
            front
        } else {
            wins::root_owner(front)
        };
        self.reached.clear();
        for s in &self.screens {
            let mode = self.st.hide_on(s.m.id);
            if avoids_window(mode, active, in_sight(&self.st.wins, &behind).map(|w| w.hwnd), |h| wins::reaches(h, s.m.id, s.area(&self.st))) {
                self.reached.push(s.m.id);
            }
            // What is in front on that screen decides, not only what has the keyboard.
            let top = in_sight(&self.st.wins, &behind).find(|w| w.monitor == s.m.id).map(|w| w.hwnd);
            if self.xbox
                || scaled.contains(&s.m.id)
                || (!behind.contains(&front) && front_full == Some(s.m.id))
                || top.filter(|h| *h != front).and_then(|h| wins::fullscreen_with(h, &mut exclusive)) == Some(s.m.id)
            {
                covered.push(s.m.id);
            }
        }
        for s in &self.screens {
            // What is full screen has no bar next to it.
            let filled = self.st.cfg.bar.effective_backing() == Backing::Filled && !covered.contains(&s.m.id) && above_desktop(&self.st.wins, &behind).any(|w| wins::fills(w.hwnd, s.m.id));
            let changed = if filled { self.st.filled.insert(s.m.id) } else { self.st.filled.remove(&s.m.id) };
            if changed {
                self.dirty |= topic::VIEW;
            }
        }
        let system_game = !covered.is_empty() && (self.xbox || exclusive());
        let front_is_game = system_game || !covered.is_empty() && (front_full.is_some() || scaled.contains(&wins::monitor_of(front))) && self.known_game(front);
        self.fullscreen_game = front_is_game;
        let front_is_shell_overlay = self.game && !front_is_game && wins::shell_overlay(front);
        let game = step_aside_game(self.st.cfg.games.step_aside, self.game, !covered.is_empty(), front_is_game, front_is_shell_overlay);
        let changed = game != self.game;
        if changed {
            self.game = game;
            self.motion.reduced = game || !self.st.moves();
            if game {
                if self.shown.parked.take().is_some() {
                    self.st.only = None;
                    self.dirty |= topic::VIEW;
                }
                self.close(false);
                self.take_keys();
            } else {
                self.take_over();
            }
            self.dirty |= topic::CLOCK;
        }
        let grabbed = !matches!(self.grab, crate::input::Grab::None);
        let tray_screen = self.tray_menu.as_ref().filter(|_| self.in_tray_menu()).and_then(|menu| self.screens.iter().find(|s| s.input == menu.input)).map(|s| s.m.id);
        if !self.bar_toggle.peeking.is_empty() || !self.bar_toggle.hidden.is_empty() {
            let hovered = match self.hover {
                Some((input, Slot::Bar(_), _)) => self.screens.iter().find(|s| s.input == input && self.near(s)).map(|s| s.m.id),
                _ => None,
            };
            self.bar_toggle.peeking.retain(|id, _| !covered.contains(id) && (self.st.hide_on(*id) == Hide::Always || self.reached.contains(id)));
            let quiet = self.quiet();
            self.bar_toggle.hidden.retain(|id| {
                let normally_hidden = self.st.hide_on(*id) == Hide::Always || self.reached.contains(id);
                !normally_hidden || self.st.alert_on(*id) && !quiet
            });
            if let Some(until) = self.bar_toggle.expire(now, |id| grabbed || tray_screen == Some(id) || hovered == Some(id) || self.shown.uses_bar(id)) {
                self.at(Tick::Look, until);
            }
        }
        for s in &mut self.screens {
            let top = self.st.edge_for(s.m.id, Island::Apps) == Edge::Top && (self.st.hide_on(s.m.id) != Hide::Never || self.bar_toggle.hidden.contains(&s.m.id));
            let on = top && above_desktop(&self.st.wins, &behind).any(|w| wins::reaches(w.hwnd, s.m.id, s.corner()));
            s.spare(&self.st, on);
        }
        let watch = self.st.cfg.bar.fullscreen_edge && self.visible && !self.run.hands_off && !self.run.trial && !game && !front_is_game && !covered.is_empty();
        if !watch || self.covered != covered {
            self.fullscreen_edge = FullscreenEdge::default();
        }
        if watch {
            self.after(Tick::FullscreenEdge, 100);
        } else {
            self.cancel(Tick::FullscreenEdge);
        }
        if let Some(m) = self.revealed {
            // Shown by the pointer at the edge; hidden again once the pointer is elsewhere.
            let near = (!covered.contains(&m) || watch && self.covered.contains(&m)) && self.screens.iter().any(|s| s.m.id == m && self.near(s));
            let busy = grabbed || tray_screen == Some(m) || self.shown.uses_bar(m);
            if !near && !busy {
                self.revealed = None;
            } else {
                self.after(Tick::Look, 400);
            }
        }
        let moved = std::mem::replace(&mut self.covered, covered) != self.covered;
        if self.game || changed || moved {
            self.leave_to_game();
        }
        // The settings stay open next to other windows, but not on top of a video.
        if self.shown.settings().is_some_and(|p| front_full == Some(p.monitor)) {
            if self.shown.parked.take().is_some() {
                self.st.only = None;
                self.dirty |= topic::VIEW;
            } else {
                self.close(false);
            }
        }
        self.aside();
        if self.st.cfg.bar.effective_style().samples() {
            self.update_band(&behind);
        }
    }
    fn schedule_band(&mut self) {
        self.cancel(Tick::Band);
        if let Some(when) = self.sampler.next() {
            self.at(Tick::Band, when);
        }
    }
    fn update_band(&mut self, behind: &[isize]) {
        let enabled = self.st.cfg.bar.effective_style().samples() && self.visible && !self.game && !self.fullscreen_game && !self.run.hands_off && !self.solid() && !wins::front_is_locked();
        let mut requests = Vec::new();
        for s in &mut self.screens {
            if enabled && !self.covered.contains(&s.m.id) {
                let windows = in_sight(&self.st.wins, behind).map(|w| w.hwnd);
                if let Some(request) = s.edge_request(&self.st, windows) {
                    requests.push((s.m.id, request));
                    continue;
                }
            }
            if s.tones != Default::default() {
                s.tones = Default::default();
                self.dirty |= topic::VIEW;
            }
        }
        self.sampler.update(requests, Instant::now());
        self.schedule_band();
    }
    fn normally_hidden(&self, id: isize) -> bool {
        self.st.hide_on(id) == Hide::Always || self.reached.contains(&id)
    }
    /// Follow the screen under the pointer. Never put the bar on top of a full-screen app.
    pub fn flip_bar(&mut self) {
        if !self.st.cfg.general.bar_key || self.game || self.run.trial {
            return;
        }
        let here = self.here();
        let mut free = self.screens.iter().filter(|s| !self.covered.contains(&s.m.id));
        let Some(current) = free.clone().find(|s| s.m.id == here).or_else(|| free.next()) else { return };
        let show = current.side != Side::Here;
        let mut toggle = BarToggle::default();
        let now = Instant::now();
        for s in &self.screens {
            let id = s.m.id;
            if !self.covered.contains(&id) {
                let alert = self.st.alert_on(id) && !self.quiet();
                toggle.request(id, show, self.normally_hidden(id) && !alert, now);
            }
        }
        self.bar_toggle = toggle;
        if !show {
            if self.shown.menu.is_some() || self.panel().is_some_and(|p| !in_the_middle(p)) {
                self.close(!self.soft);
            }
            self.revealed = None;
            self.timers.retain(|(t, _)| !matches!(t, Tick::Reveal(_)));
        }
        self.show_sides(true);
        self.reserve();
        self.look_around();
    }
    /// Show as much of the bar on each screen as is wanted there.
    pub fn aside(&mut self) {
        self.show_sides(false);
    }
    fn show_sides(&mut self, explicit: bool) {
        self.present_battery();
        for n in 0..self.screens.len() {
            let id = self.screens[n].m.id;
            let full = if self.game { taken(&self.covered, id) } else { self.covered.contains(&id) };
            if self.screens[n].keep_off(&self.st, full) {
                self.dirty |= topic::CLOCK;
            }
            let s = &self.screens[n];
            let forced = self.bar_toggle.hidden.contains(&id);
            let away = full || self.bar_toggle.away(id, self.normally_hidden(id));
            // It does not leave from under the pointer, except for something that is full screen.
            if !explicit && !forced && away && !full && s.side == Side::Here && self.revealed.is_none() && self.near(s) {
                self.revealed = Some(id);
                self.after(Tick::Look, 400);
            }
            let s = &self.screens[n];
            let panel = self.shown.panel.as_ref().filter(|p| p.monitor == id).map(|p| in_the_middle(&p.what));
            let cargo = self.shown.cargo.as_ref().is_some_and(|c| s.concerns(c)) || self.taking.as_ref().is_some_and(|t| s.touches(t.size, t.at));
            // A screenshot preview can float above the pill while the other islands stay hidden.
            let shot = panel.is_some() && self.panel() == Some(&What::Shot);
            // Nor does the pill, while it is pointed at.
            let pointed = s.side != Side::Here && s.side.shows(Island::Pill) && matches!(self.hover, Some((w, Slot::Bar(Island::Pill), _)) if w == s.input);
            // Hovering a persistent pill must not reveal an incoming message
            // when notifications are disabled over full-screen apps.
            let pointed = pointed && !(full && !self.st.cfg.alerts.over_full && matches!(self.st.pill(id), Pill::Toast | Pill::Code));
            let keep_pill = full && self.st.keep_fullscreen_pill(id, self.game || self.fullscreen_game);
            let side = Side::of(Scene {
                away,
                revealed: self.revealed == Some(id) || !forced && away && !full && !self.game && self.st.alert_on(id) && !self.quiet(),
                used: self.shown.uses_bar(id),
                middle: panel == Some(true)
                    || self.shown.parked.as_ref().is_some_and(|p| p.monitor == id)
                    || cargo
                    || s.card(&self.st).is_some()
                    || self.shown.picker.as_ref().is_some_and(|p| p.monitor == id),
                news: pointed || shot || self.news(id, full) || keep_pill,
                kept: if away && !full && !self.game { Side::kept(&self.st, id) } else { 0 },
                clock: !full && !self.game && self.st.cfg.bar.keep_clock && self.st.cfg.status.shows(Symbol::Clock) && self.st.cfg.bar.is_on(Island::Clock, self.st.key(id)),
            });
            let side = side.with_levels(&self.st, id, full);
            let ms = self.st.cfg.bar.delays(Some(self.st.key(id))).0;
            let leaving = !explicit && !full && s.side == Side::Here && side != Side::Here;
            if let Some(due) = hide_deadline(&mut self.screens[n].hiding_since, leaving, ms, Instant::now()) {
                self.at(Tick::Look, due);
                continue;
            }
            if self.screens[n].side != side {
                let from = self.along(&self.screens[n]);
                self.screens[n].step_aside(&self.st, self.motion, side, from);
                self.dirty |= topic::CLOCK;
            }
            if pointed {
                self.after(Tick::Look, 400);
            }
        }
    }
    /// Has the pill something to say that is worth coming out for? Over a video only the volume and the brightness are,
    /// unless notifications are wanted there too.
    fn news(&self, monitor: isize, full: bool) -> bool {
        if !self.st.cfg.pill.visible {
            return false;
        }
        let (st, now) = (&self.st, Instant::now());
        let secs = Duration::from_secs(st.cfg.alerts.seconds as u64);
        // A code is offered for longer than anyone wants the pill in the way.
        let code = st.code.as_ref().is_some_and(|c| c.until > now && (c.copied || c.until - now + secs > CODE));
        let shot = st.shot.is_some_and(|s| s.until > now && !st.private_previews(monitor)) || st.hint.as_ref().is_some_and(|h| h.until > now);
        let copied = st.copy_notice.is_some_and(|(until, _)| until > now) && st.pill(monitor) == Pill::Copied;
        let song = st.music().is_some() && st.song_until.is_some_and(|t| t > now);
        let typing = st.keyboard_until.is_some_and(|t| t > now);
        let level = st.level_held || [st.volume_until, st.light.map(|l| l.1)].into_iter().flatten().any(|t| t > now);
        let toast = st.notice_corner() == Corner::Off && st.toast.as_ref().is_some_and(|t| t.active(now));
        let told = st.tells(monitor) && (code || toast);
        level || st.battery_change(monitor, true).is_some() || (!full || st.cfg.alerts.over_full) && told || !full && (shot || song || typing || copied)
    }
    // Observe instead of adding a hit region over the player's controls.
    fn watch_fullscreen_edge(&mut self) {
        if !self.visible || !self.st.cfg.bar.fullscreen_edge || self.game || self.xbox || self.covered.is_empty() {
            self.fullscreen_edge = FullscreenEdge::default();
            return;
        }
        self.after(Tick::FullscreenEdge, 100);
        let Some(pos) = util::try_cursor() else {
            self.fullscreen_edge = FullscreenEdge::default();
            return;
        };
        let screen = self.screens.iter().find(|s| self.covered.contains(&s.m.id) && self.st.edges_on(s.m.id).any(|edge| on_fullscreen_edge(&s.m, edge, pos)));
        let blocked = screen.is_some_and(|s| s.side == Side::Here || self.gesture_blocked() || win::cursor_confined());
        if let Some(id) = self.fullscreen_edge.visit(screen.map(|s| s.m.id), blocked, Instant::now()) {
            // Refresh game detection before raising anything. A game may have
            // taken the same monitor during the dwell.
            self.look_around();
            if !self.waiting(Tick::FullscreenEdge) || !self.covered.contains(&id) || self.gesture_blocked() || win::cursor_confined() || wins::front_is_locked() {
                return;
            }
            // A game on this monitor may not own the keyboard.
            if in_sight(&self.st.wins, &wins::behind_desktop()).find(|w| w.monitor == id).is_some_and(|w| self.known_game(w.hwnd)) {
                return;
            }
            if self.screen(id).is_some_and(|s| util::try_cursor().is_some_and(|p| self.st.edges_on(id).any(|edge| on_fullscreen_edge(&s.m, edge, p)))) {
                self.revealed = Some(id);
                self.aside();
                self.after(Tick::Look, 400);
            }
        }
    }
    fn corner_blocked(&self, id: isize) -> bool {
        self.covered.contains(&id) || self.gesture_blocked()
    }
    fn gesture_blocked(&self) -> bool {
        self.interacting() || keys::mouse_down() || keys::modifiers_held()
    }
    fn interacting(&self) -> bool {
        !self.visible
            || self.game
            || self.xbox
            || self.shown.panel.is_some()
            || self.shown.menu.is_some()
            || self.in_tray_menu()
            || !matches!(self.grab, crate::input::Grab::None)
            || self.dropping
            || self.finger.is_some()
            || self.touched.is_some_and(|(_, at)| at.elapsed() < crate::input::RESTS)
    }
    /// A corner preview follows the real cursor, even outside the bar's input window.
    pub fn corner_preview(&self) -> Option<(isize, isize)> {
        let (id, n) = self.corner_peek?;
        let s = self.screen(id)?;
        (corner_at(&s.m, util::try_cursor()?, 4) == Some(n) && self.st.cfg.bar.corners_on(self.st.key(id))[n] == HotAction::Peek && !self.corner_blocked(id)).then_some((0, s.show))
    }
    fn hot_corner(&mut self) {
        let Some(pos) = util::try_cursor() else {
            self.corner = None;
            return;
        };
        // Leave a wider margin after firing, so slight mouse jitter cannot undo Show Desktop.
        if self.corner.is_some_and(|v| v.spent && self.screen(v.target.0).is_some_and(|s| corner_at(&s.m, pos, if v.target.2 == HotAction::Peek { 4 } else { 12 }) == Some(v.target.1))) {
            return;
        }
        let Some((id, n)) = self.screens.iter().find_map(|s| corner_at(&s.m, pos, 4).map(|n| (s.m.id, n))) else {
            self.corner = None;
            return;
        };
        let action = self.st.cfg.bar.corners_on(self.st.key(id))[n];
        let blocked = action == HotAction::Off || self.corner_blocked(id);
        if !CornerVisit::fire(&mut self.corner, (id, n, action), Instant::now(), self.st.cfg.bar.corner_delay, blocked) {
            return;
        }
        self.look_around();
        if self.game || self.covered.contains(&id) || wins::front_is_locked() || util::try_cursor().and_then(|p| self.screen(id).and_then(|s| corner_at(&s.m, p, 4))) != Some(n) {
            return;
        }
        self.end_peek();
        match action {
            HotAction::Off => {}
            HotAction::Desktop => self.show_desktop(),
            HotAction::Peek => {
                self.corner_peek = Some((id, n));
                self.peek_now();
            }
            HotAction::Start => self.key(keys::Key::Search),
            HotAction::Notes => self.key(keys::Key::Notifications),
            HotAction::Quick => self.key(keys::Key::Quick),
            HotAction::TaskView => self.act(Act::TaskView, self.keyboard()),
            HotAction::Previous => self.next_desk(-1),
            HotAction::Next => self.next_desk(1),
        }
    }
    pub fn is_hot_corner(&self, s: &Overlay) -> bool {
        !self.run.trial && !self.run.hands_off && corner_at(&s.m, self.pointer(), 4).is_some_and(|n| self.st.cfg.bar.corners_on(self.st.key(s.m.id))[n] != HotAction::Off)
    }
    /// Where the pointer is on the desktop, or where a finger was a moment ago. Automatic checks only pretend to have one.
    pub fn pointer(&self) -> (i32, i32) {
        match self.touched {
            _ if self.run.hands_off => self.last,
            Some((at, when)) if when.elapsed() < crate::input::RESTS => at,
            _ => util::cursor(),
        }
    }
    /// How far the pointer is from the edge the bar is at, if it is on that screen.
    pub fn depth(&self, s: &Overlay) -> Option<i32> {
        self.nearest_edge(s).map(|(_, d)| d)
    }
    fn nearest_edge(&self, s: &Overlay) -> Option<(Edge, i32)> {
        let (x, y) = self.pointer();
        if util::monitor_at(x, y) != s.m.id {
            return None;
        }
        self.st.edges_on(s.m.id).map(|edge| (edge, if edge == Edge::Bottom { s.m.y + s.m.h - y } else { y - s.m.y })).min_by_key(|&(_, d)| d)
    }
    /// Where along the bar the pointer is, if it is on that screen.
    fn along(&self, s: &Overlay) -> Option<f32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then(|| s.point(x - s.m.x, 0).0)
    }
    pub fn at_edge(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) <= (6.0 * s.scale).max(4.0)) && !s.spares(self.pointer().0) && !self.is_hot_corner(s)
    }
    fn near(&self, s: &Overlay) -> bool {
        self.nearest_edge(s).is_some_and(|(edge, d)| {
            let extra = crate::layout::band(&self.st, s.m.id, edge) - crate::layout::strip_on(&self.st, edge);
            (d as f32) < (72.0 + self.st.cfg.bar.clearance() + extra) * s.scale
        })
    }

    fn present_battery(&mut self) {
        let Some(news) = self.st.battery_news else { return };
        let status = &self.st.cfg.status;
        let now = Instant::now();
        let disabled = !status.battery_news
            || self.st.battery.is_none()
            || match status.battery_place {
                BatteryPlace::Pill => !self.st.cfg.pill.visible,
                _ => !status.shows(Symbol::Battery),
            };
        let next = if disabled || !news.change.low() && self.charge_cycle.quiet_after_wake(now) {
            None
        } else {
            let spot = self.battery_spot(news);
            news.present(now, spot, status.battery_seconds)
        };
        if next != Some(news) {
            self.st.battery_news = next;
            self.dirty |= topic::POWER | topic::PILL;
        }
    }
    fn battery_spot(&self, news: BatteryNews) -> Option<BatterySpot> {
        if !self.visible || self.game || self.fullscreen_game || self.xbox || self.shown.panel.is_some() || self.shown.menu.is_some() {
            return None;
        }
        let st = &self.st;
        let screen = self.screen(st.main).or_else(|| self.screens.first())?;
        let id = screen.m.id;
        let full = self.covered.contains(&id);
        if !news.change.low() && (full || news.shown.is_none() && self.quiet()) {
            return None;
        }
        let away = full || self.bar_toggle.away(id, self.normally_hidden(id)) && self.revealed != Some(id);
        let place = st.cfg.status.battery_place;
        if place != BatteryPlace::Pill && !away && screen.island(Island::Status).is_some() {
            return Some(BatterySpot::Status(id));
        }
        if place == BatteryPlace::Status {
            return None;
        }
        // Leave volume, brightness and other direct input feedback in place.
        let busy = matches!(st.pill(id), Pill::Volume | Pill::Light | Pill::Hint | Pill::Keyboard);
        (st.cfg.pill.visible && st.cfg.bar.is_on(Island::Pill, st.key(id)) && !busy).then_some(BatterySpot::Pill(id))
    }
    fn power(&mut self) -> bool {
        let before = self.st.battery;
        let mut b = power::battery();
        if self.st.saver_sources != 0 {
            if let Some(battery) = &mut b {
                battery.saver = self.st.saver_status().unwrap_or(battery.saver);
            }
        }
        if b != before {
            self.st.battery_news = self.charge_cycle.update(self.st.battery_news, before, b);
            self.st.battery = b;
            self.dirty |= topic::POWER | topic::PILL;
        }
        power_source_changed(before, b)
    }
    fn refresh_power(&mut self) {
        let _ = self.to.power.send(power::Pick::Refresh);
        let _ = self.to.light.send(power::Cmd::Refresh);
    }
    /// Give the time since the last look to the app that was in front, unless nobody was there.
    fn screen_time(&mut self) {
        let now = util::now();
        let secs = now - self.used.1;
        self.used.1 = now;
        if self.visible && (1..=300).contains(&secs) && util::idle_seconds() < 180 && !self.used.0.is_empty() {
            let id = self.used.0.clone();
            self.st.screen.add(self.st.today(), &id, secs);
            self.st.session.add(smooth_core::date::Date::of(0), &id, secs);
            self.unsaved.screen = true;
            self.after(Tick::Save, 60_000);
            self.dirty |= topic::SCREEN;
        }
    }

    // Panels.

    pub fn panel(&self) -> Option<&What> {
        self.shown.panel.as_ref().map(|p| &p.what)
    }
    pub(crate) fn close_more_preview(&mut self) {
        if self.st.more_preview.take().is_some() {
            self.cancel(Tick::LeaveMorePreview);
            self.end_peek();
            self.st.preview_one = None;
            self.st.preview_page = 0;
            self.st.preview_aspects.clear();
            if matches!(self.focus, Some((_, Slot::Sheet, _))) {
                self.show_focus(None);
            }
            self.dirty |= topic::VIEW;
        }
    }
    /// The screen to open something on when nobody said which.
    pub fn here(&self) -> isize {
        let (x, y) = util::cursor();
        let m = util::monitor_at(x, y);
        if self.screens.iter().any(|s| s.m.id == m) {
            m
        } else {
            self.st.monitor
        }
    }
    pub fn screen(&self, id: isize) -> Option<&Overlay> {
        self.screens.iter().find(|s| s.m.id == id)
    }

    pub fn park_settings(&mut self) {
        if matches!(self.panel(), Some(What::Settings(_))) {
            self.set_field(None);
            self.show_focus(None);
            self.shown.park_settings();
            self.dirty |= topic::VIEW;
        }
    }

    pub fn restore_settings(&mut self) {
        if let Some(monitor) = self.shown.restore_settings() {
            self.st.monitor = monitor;
            self.dirty |= topic::VIEW;
        }
    }

    fn settings_place(&self, panel: Option<&Panel>) -> Option<SettingsPlace> {
        let Panel { what: What::Settings(page), monitor, .. } = panel? else { return None };
        let scroll = self.st.settings_scroll.unwrap_or_else(|| self.screen(*monitor).and_then(|s| s.surface(Slot::Settings)).map_or(0.0, |s| s.page.body_scroll()));
        Some(SettingsPlace { page: *page, group: self.st.settings_group, monitor: *monitor, scroll, turn: self.panel_turn })
    }

    // File pickers run on another thread, below the topmost overlay. Leave room for
    // them and return even on Cancel. An app's context menu has no settings to resume.
    pub fn file_dialog(&mut self) -> jobs::FileDialog {
        let back = self.settings_place(self.shown.panel.as_ref());
        self.close(false);
        jobs::FileDialog { link: self.link.clone(), back }
    }

    fn resume_settings(&mut self, place: SettingsPlace, focus: bool) {
        let Some(monitor) = place.destination(&self.st.bars, self.game, &self.covered) else { return };
        // Refresh fields from the possibly imported configuration, not the search query.
        let find = self.st.drafts.remove(&Field::Find);
        self.open_panel(What::Settings(place.page), Some(monitor), None, focus);
        self.st.settings_group = place.group;
        if let Some(query) = find {
            self.st.drafts.insert(Field::Find, query);
        }
        self.st.settings_scroll = Some(place.scroll);
    }

    /// Open a panel. `from`: what it belongs to; found out when not given.
    pub fn open(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>) {
        self.open_panel(what, monitor, from, true);
    }

    fn open_panel(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>, focus: bool) {
        if self.switch_button && what != What::Switcher {
            self.clear_switch();
        }
        self.close_more_preview();
        if matches!(what, What::Settings(_) | What::Welcome(_)) {
            self.shown.parked = None;
            self.st.settings_scroll = None;
            self.st.settings_island = None;
            self.st.settings_group = 0;
        } else {
            self.park_settings();
        }
        self.panel_turn += 1;
        self.st.qr = None;
        if matches!(self.grab, crate::input::Grab::Start { .. }) {
            win::capture(None);
            self.let_go();
        }
        if what != What::Start {
            self.leave_start_hover();
            self.st.start_folder = None;
        }
        self.clear_tray_menu();
        self.close_menu();
        self.cancel(Tick::Unhover);
        // A screen that has just lost its bar cannot show anything.
        let monitor = monitor.filter(|m| self.screen(*m).is_some()).unwrap_or_else(|| match &self.shown.panel {
            Some(p) => p.monitor,
            None => self.here(),
        });
        let island = match &what {
            What::Meters | What::Processes => self.st.islands_on(monitor).find(|i| i.meter()).unwrap_or(Island::Status),
            What::Quick(_) | What::Widget(Island::Tray) => crate::overlay::quick_origin(&self.st, monitor, &what),
            What::Widget(i) => *i,
            What::Calendar if self.st.islands_on(monitor).any(|i| i == Island::Clock) => Island::Clock,
            What::Clips if self.st.islands_on(monitor).any(|i| i == Island::Clipboard) => Island::Clipboard,
            What::Weather | What::Calendar => Island::Status,
            What::Start => crate::overlay::grows_from(&self.st, &what, monitor).unwrap_or(if self.st.separate_start(monitor) { Island::Start } else { Island::Apps }),
            What::Windows(_) | What::BarFolder(_) => Island::Apps,
            _ => Island::Pill,
        };
        let button = if let What::BarFolder(id) = &what { self.folder_button(*id, monitor) } else { None };
        // A click on Status or the tray arrow must not pull a panel away
        // from the pill when its keyboard shortcut would open it there.
        let at_pill = matches!(what, What::Quick(_) | What::Widget(Island::Tray)) && island == Island::Pill;
        let from = from.filter(|_| !at_pill).or(button).or_else(|| {
            let s = self.screen(monitor)?;
            if at_pill || !floats(&self.st, &what) {
                return Some(s.island(island).unwrap_or_else(|| s.anchor(&self.st)));
            }
            // Keyboard shortcuts and deeper Quick settings pages use the same button as a click.
            let target = if matches!(what, What::Quick(_)) { &What::Quick(Quick::Main) } else { &what };
            let Some(bar) = s.surface(Slot::Bar(island)).or_else(|| s.surface(Slot::Bar(Island::Pill))) else { return Some(s.anchor(&self.st)) };
            let button = bar.page.out.spots.iter().find(|b| matches!(&b.act, Act::Toggle(w) if w == target));
            Some(button.map_or(bar.rect, |b| b.r.offset(bar.rect.x, bar.rect.y)))
        });
        let fresh = self.panel() != Some(&what) || (matches!(what, What::Start | What::Widget(Island::Wallpaper)) && self.st.monitor != monitor);
        if fresh && self.panel() == Some(&What::Run) {
            self.st.drafts.remove(&Field::Run);
            self.st.run_history.reset();
        }
        if fresh && self.panel() == Some(&What::Widget(Island::Wallpaper)) {
            self.clear_gallery();
        }
        // Clicking to keep a hover preview open should keep the page under the pointer.
        if !matches!(what, What::Windows(_)) || !self.is_open(&what, monitor) || self.st.preview_one.is_some() {
            self.st.preview_page = 0;
        }
        if matches!(what, What::Windows(_)) {
            self.dirty |= topic::APPS;
        }
        self.st.preview_one = None;
        let was = std::mem::take(&mut self.soft);
        self.shown.panel = Some(Panel { what: what.clone(), monitor, from: from.unwrap_or(rect(0.0, 0.0, 0.0, 0.0)) });
        self.cover();
        // Before the keyboard: a hidden window cannot have it.
        self.leave_to_game();
        self.passing = None;
        self.shown.tip = None;
        self.st.monitor = monitor;
        self.show_focus(None);
        self.set_field(None);
        if fresh {
            if what == What::Start {
                self.theirs.opened();
            }
            self.switch_cursor = matches!(what, What::Switcher).then(|| self.pointer());
        }
        // Choosing the page that is there already ends a search for a setting.
        if fresh || was || matches!(what, What::Settings(_)) {
            self.prepare(&what);
        }
        self.dirty |= topic::VIEW;
        // A game can keep recentering the pointer until it loses foreground focus.
        let switcher = what == What::Switcher;
        if focus && !self.run.hands_off && (!switcher || self.switch_button || self.game || wins::fullscreen(wins::foreground()).is_some() || win::cursor_confined()) {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                let front = wins::foreground();
                if front != h {
                    if !self.screens.iter().any(|s| s.input == front) {
                        self.before = front;
                    }
                    win::focus(h);
                }
                if switcher && !self.switch_button && wins::foreground() == h {
                    win::release_cursor();
                    self.switch_cursor = Some(self.pointer());
                }
            }
        }
    }
    /// Where a folder of the bar is. One that was just made is not painted yet, but its apps are where it will be, and one
    /// without room is behind the button for more.
    fn folder_button(&self, id: u32, monitor: isize) -> Option<Rect> {
        let bar = self.screen(monitor)?.surface(Slot::Bar(Island::Apps))?;
        let apps = &self.st.bar_folder(id)?.apps;
        let find = |which: &dyn Fn(&Act) -> bool| bar.page.out.spots.iter().find(|s| which(&s.act)).map(|s| s.r.offset(bar.rect.x, bar.rect.y));
        find(&|a| matches!(a, Act::Toggle(What::BarFolder(f)) if *f == id))
            .or_else(|| find(&|a| a.app().is_some_and(|a| apps.contains(a))))
            .or_else(|| find(&|a| matches!(a, Act::Toggle(What::Widget(Island::Apps)))))
    }
    /// Open by pointing: no keyboard, and it leaves with the pointer.
    pub fn open_soft(&mut self, what: What, monitor: isize, from: Rect) {
        self.close_more_preview();
        self.cancel(Tick::Unhover);
        if what == What::Quick(Quick::Main) {
            // Use the same refresh and device watches as a click, without focus.
            self.open_panel(what, Some(monitor), Some(from), false);
            self.soft = true;
            return;
        }
        if matches!(self.panel(), Some(What::Quick(_))) {
            self.watch(None);
        }
        self.park_settings();
        self.st.qr = None;
        self.st.preview_one = None;
        self.st.preview_page = 0;
        self.shown.panel = Some(Panel { what, monitor, from });
        self.shown.tip = None;
        self.soft = true;
        self.dirty |= topic::VIEW;
    }
    /// Say which of the tiles are being looked at. Nobody reads anything for the others.
    fn watch(&mut self, panel: Option<&What>) {
        let main = matches!(panel, Some(What::Quick(Quick::Main)));
        let has = |t| main && self.st.cfg.quick.tiles.contains(&t);
        let net = net::Watch { hotspot: has(Tile::Hotspot), vpn: has(Tile::Vpn) || matches!(panel, Some(What::Quick(Quick::Vpn))) };
        if std::mem::replace(&mut self.watched, net) != net {
            let _ = self.to.net.send(net::Cmd::Watch(net));
        }
    }
    fn clear_gallery(&mut self) {
        self.st.wall_request += 1;
        self.st.gallery = None;
        self.st.wall_reveal = None;
        self.st.wall_applying = false;
        self.st.wall_page = 0;
        self.st.icons.borrow_mut().retain(|k, _| !k.starts_with("wall:"));
    }

    fn load_gallery(&mut self) {
        self.clear_gallery();
        if let Some(s) = self.screen(self.st.monitor) {
            jobs::wallpapers(&self.link, self.st.wall_request, self.st.cfg.look.wallpaper_folder.clone(), s.m.x + s.m.w / 2, s.m.y + s.m.h / 2);
        }
    }

    pub fn wall_page(&mut self, page: usize) {
        if self.st.wall_page != page && self.st.gallery.as_ref().is_some_and(|g| page < g.pages()) {
            self.hide_tip();
            self.show_focus(None);
            self.st.wall_page = page;
            self.st.icons.borrow_mut().retain(|k, _| !k.starts_with("wall:"));
            self.dirty |= topic::WALL;
        }
    }

    /// Have ready what a panel is going to show.
    fn prepare(&mut self, w: &What) {
        self.st.picks.clear();
        self.st.edit_app = None;
        self.st.drafts.remove(&Field::AppName);
        self.st.edit_section = None;
        self.st.drafts.remove(&Field::SectionName);
        self.st.cancel_preset();
        self.st.forget_device = None;
        self.watch(Some(w));
        self.st.mixer = false;
        if self.st.reads.is_none() && matches!(w, What::Clips | What::Shot | What::Home) && !self.st.private_previews(self.st.monitor) {
            jobs::reads(&self.link);
        }
        if matches!(w, What::Quick(Quick::Main | Quick::Tray) | What::Widget(Island::Tray)) {
            tray::ask_again();
        }
        match w {
            What::Start => {
                self.st.start_folder = None;
                self.st.drafts.insert(Field::Search, TextBox::default());
                (self.st.results, self.st.selected) = (vec![], 0);
                self.st.can_hibernate = util::session::can_hibernate();
                self.st.open_folders.clear();
                self.st.hide_user = util::hide_user_info();
                if !self.st.hide_user && !self.to.picture_pending {
                    self.to.picture_pending = true;
                    jobs::user_picture(&self.link);
                }
                if let Some((_, before, _)) = self.start_hover.take() {
                    // Reinitializing IME here would cancel the first composition.
                    self.before = before;
                    self.st.field = Some(Field::Search);
                } else {
                    self.set_field(Some(Field::Search));
                }
                self.refresh_apps();
                if self.st.cfg.search.windows_settings {
                    jobs::windows_settings(&self.link);
                }
                if self.st.cfg.search.recent && !self.st.private_previews(self.st.monitor) {
                    jobs::recent(&self.link);
                }
            }
            What::Run => {
                self.st.run_history.reset();
                self.st.drafts.insert(Field::Run, TextBox::default());
                self.set_field(Some(Field::Run));
            }
            What::Clips if !self.st.private_previews(self.st.monitor) => self.open_clips(),
            What::Home | What::Calendar => {
                // Without the music card there would be no button to leave them.
                if !self.st.cfg.home.media && self.st.tab == Tab::Lyrics {
                    self.st.tab = Tab::Stash;
                }
                self.st.now = util::local_now();
                self.st.day = self.st.today();
                self.st.year = None;
                self.st.unfolded.clear();
                self.st.reading_id = None;
                self.st.read_todo(None);
            }
            What::Quick(q) => {
                let _ = self.to.power.send(power::Pick::Refresh);
                let _ = self.to.light.send(power::Cmd::Refresh);
                match q {
                    Quick::Wifi | Quick::Bluetooth => {
                        self.forget_password();
                        self.after(Tick::Rescan, 0);
                    }
                    Quick::Main => {
                        self.look_for_drives();
                        self.st.all_dark = util::all_dark();
                        // Until it is written down, our own change is the newer one.
                        if !self.waiting(Tick::Night) {
                            self.st.night = os::night::get();
                        }
                        let _ = self.to.net.send(net::Cmd::Refresh);
                        // The tile names the one that is connected.
                        let _ = self.to.net.send(net::Cmd::Devices);
                    }
                    _ => {}
                }
            }
            What::Update if self.st.update.release.is_none() => self.look_for_update(),
            What::Weather => self.st.forecast = 0,
            What::Widget(Island::Wallpaper) => self.load_gallery(),
            What::Widget(Island::Ai) => self.after(Tick::Limits, 0),
            What::Meters | What::Processes => {
                if *w == What::Processes {
                    self.st.top.clear();
                    self.st.process_list.paused = false;
                }
                self.looks = 0;
                self.later(Tick::Stats, 0);
            }
            What::Widget(Island::Notifications | Island::Todos) => {
                self.st.reading_id = None;
                self.st.read_todo(None);
                self.st.unfolded.clear();
            }
            What::Widget(Island::ScreenTime) => {
                self.st.screen_day = 0;
                self.screen_time();
            }
            What::Widget(i) if i.meter() => {
                self.st.top.clear();
                self.looks = 0;
                self.later(Tick::Stats, 0);
            }
            What::Settings(_) => {
                self.st.edit_limit = None;
                self.st.drafts.remove(&Field::LimitOpen);
                self.st.drafts.remove(&Field::Find);
                self.st.sync_accent();
                let c = &self.st.cfg;
                for (f, t) in [(Field::Name, &c.general.name), (Field::Words, &c.pill.words), (Field::Engine, &c.search.own), (Field::Github, &c.feeds.github)] {
                    self.st.drafts.insert(f, TextBox::new(t));
                }
                self.st.autostart = crate::install::autostart();
                self.st.claude_ready = crate::install::claude_ready();
            }
            _ => {}
        }
    }
    /// Finish Peek first, but hand the keyboard to the chosen window before
    /// hiding our input window. Otherwise Windows briefly reactivates the game.
    pub(crate) fn activate_choice(&mut self, h: isize) {
        self.activate_window(h, false);
    }

    /// Activate the exact preview card that was clicked. This differs from an
    /// app-button choice: the latter may follow a modal child, while a preview
    /// card must never fall back to the group's manager window.
    pub(crate) fn activate_preview(&mut self, h: isize) {
        self.activate_window(h, true);
    }

    fn activate_window(&mut self, h: isize, exact: bool) {
        self.end_peek();
        if !self.run.hands_off {
            // A quick Alt+Tab may finish before the switcher panel is drawn.
            let native = self.st.cfg.switcher.native_activation && self.st.switch.contains(&h);
            let choice = if exact {
                wins::Activation::select_exact(h, self.st.cfg.bar.native_restore)
            } else {
                wins::Activation::select_with(h, self.st.cfg.bar.native_restore, native)
            };
            if let Some(choice) = choice {
                self.check_choice_later(choice);
            } else {
                self.choice = None;
                self.cancel(Tick::CheckChoice);
            }
        }
    }

    fn check_choice_later(&mut self, choice: wins::Activation) {
        self.choice = Some(choice);
        self.later(Tick::CheckChoice, 100);
    }

    /// Close what is open. `back`: return the keyboard to whoever had it.
    pub fn close(&mut self, back: bool) {
        self.st.picks.clear();
        self.leave_start_hover();
        self.close_more_preview();
        self.st.qr = None;
        self.st.preview_one = None;
        self.st.preview_page = 0;
        self.end_peek();
        if matches!(self.grab, crate::input::Grab::Start { .. }) {
            win::capture(None);
            self.let_go();
        }
        self.clear_tray_menu();
        self.close_menu();
        self.shown.tip = None;
        let Some(p) = self.shown.panel.take() else { return };
        self.cover();
        match p.what {
            What::Home | What::Widget(Island::Todos) => self.st.read_todo(None),
            What::Switcher => self.clear_switch(),
            What::Processes => self.st.top.clear(),
            What::Widget(Island::Wallpaper) => self.clear_gallery(),
            What::Start => self.theirs.closed(),
            What::Run => {
                self.st.drafts.remove(&Field::Run);
                self.st.run_history.reset();
            }
            _ => {}
        }
        self.commit_field();
        self.set_field(None);
        self.st.start_folder = None;
        self.forget_password();
        self.st.edit_app = None;
        self.st.drafts.remove(&Field::AppName);
        self.st.forget_device = None;
        self.st.edit_section = None;
        self.st.drafts.remove(&Field::SectionName);
        self.st.cancel_preset();
        if self.shown.parked.is_none() {
            self.st.only = None;
        }
        if matches!(p.what, What::Welcome(_)) && !self.st.cfg.general.welcomed {
            self.set(|c| c.general.welcomed = true);
        }
        self.watch(None);
        self.show_focus(None);
        self.soft = false;
        self.switch_cursor = None;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        if back {
            self.hand_back();
        }
        if self.shown.parked.is_none() {
            self.before = 0;
        }
        self.leave_to_game();
    }
    /// While the switcher is open a click anywhere is about it, on every screen. It has no focus to lose that would tell of
    /// a click beside it.
    fn cover(&mut self) {
        let on = self.panel() == Some(&What::Switcher);
        for s in &mut self.screens {
            s.cover(&self.st, on);
        }
    }
    /// On the screen of a game nothing of ours takes clicks, unless it was called there. The bar on another screen
    /// still does: a click that went through it would hit whatever is behind, and take the game's screen for nothing.
    fn leave_to_game(&self) {
        for s in &self.screens {
            let called = !self.soft && self.shown.panel.as_ref().is_some_and(|p| p.monitor == s.m.id);
            s.vanish(self.game && !called && taken(&self.covered, s.m.id));
        }
    }
    /// Return the keyboard to whoever had it, if it is still with us.
    fn hand_back(&mut self) {
        let mine = wins::foreground();
        if self.before != 0 && self.screens.iter().any(|s| s.input == mine) {
            // The window that was in front may be the one that was just closed.
            let next = Some(self.before).filter(|w| wins::exists(*w)).or_else(|| self.st.wins.iter().find(|w| !w.minimized && wins::exists(w.hwnd) && !wins::elsewhere(w.hwnd)).map(|w| w.hwnd));
            if let Some(w) = next {
                wins::activate(w);
            }
        }
        self.before = 0;
    }
    pub fn forget_password(&mut self) {
        (self.st.wifi_ask, self.st.wifi_open, self.st.wifi_forget) = (None, None, None);
        self.st.wifi_show = false;
        self.st.drafts.remove(&Field::WifiPassword);
    }
    pub fn close_menu(&mut self) {
        self.close_flyout();
        if self.font_menu() {
            self.set_field(None);
            self.st.drafts.remove(&Field::Font);
        }
        if self.shown.menu.take().is_some() {
            if matches!(self.hover, Some((_, Slot::Menu, _))) {
                self.hide_tip();
            }
            self.st.jumps.clear();
            self.st.app_menu_tray = None;
            self.st.app_menu_target = None;
            self.show_focus(None);
            self.dirty |= topic::VIEW;
        }
    }
    /// Close the menu when nothing comes after it that would have the keyboard.
    pub fn leave_menu(&mut self) {
        self.close_menu();
        // An open panel goes on using it. One that opened by itself never had it.
        if self.shown.panel.is_none() || self.soft {
            self.hand_back();
        }
    }
    pub fn font_menu(&self) -> bool {
        self.shown.menu.as_ref().is_some_and(|m| m.what == What::Menu(Menu::Fonts))
    }
    pub fn reload_fonts(&mut self) {
        self.st.fonts = self.gfx.shared.families();
        self.show_focus(None);
        self.set_field(Some(Field::Font));
        self.dirty |= topic::VIEW;
    }
    pub fn open_menu(&mut self, what: What, monitor: isize, x: f32, y: f32) {
        self.leave_start_hover();
        self.close_more_preview();
        self.close_flyout();
        self.panel_turn += 1;
        if self.font_menu() {
            self.close_menu();
        }
        self.clear_tray_menu();
        if let What::Menu(Menu::App(id) | Menu::One(id, _)) = &what {
            let one = if let What::Menu(Menu::One(_, h)) = &what { Some(*h) } else { None };
            self.st.app_menu_target = self.st.end_window(id, monitor, one).and_then(|w| stats::TaskTarget::identify(w.hwnd, w.pid, &w.exe)).map(|target| (target, one.is_some()));
            self.st.app_menu_tray = self.st.app_tray_menu(id);
            self.st.jumps = if self.st.cfg.bar.jumps && !self.st.private_previews(monitor) { smooth_platform::jumps::read(self.st.bar_action_id(id)) } else { vec![] };
        } else if let What::Menu(Menu::Program(p)) = &what {
            self.st.app_menu_tray = self.program_tray(p, None).map(|i| self.st.tray[i].id());
        }
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.show_focus(None);
        match what {
            What::Menu(Menu::Fonts) => self.reload_fonts(),
            What::Menu(Menu::Keyboard) => self.ask_keyboard(keyboard::Ask::Refresh),
            What::Menu(Menu::Power | Menu::PowerKeys) => self.st.can_hibernate = util::session::can_hibernate(),
            What::Menu(Menu::Adapter) => self.st.adapters = stats::adapters(),
            _ => {}
        }
        self.shown.menu = Some(Panel { what, monitor, from: rect(x, y, 0.0, 0.0) });
        self.dirty |= topic::VIEW;
        if !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                let front = wins::foreground();
                if front != h {
                    if !self.screens.iter().any(|s| s.input == front) {
                        self.before = front;
                    }
                    win::focus(h);
                }
            }
        }
    }
    /// Whether this is already open, in any of its variants.
    pub fn is_open(&self, w: &What, monitor: isize) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor && (p.what == *w || matches!((&p.what, w), (What::Quick(_), What::Quick(_)))))
    }

    // Things that happen to the user.

    fn notes(&mut self, e: notify::Event) {
        if self.to.notes.is_none() {
            // Read before they were switched off.
            return;
        }
        let was_denied = self.st.notes_denied;
        match e {
            notify::Event::Denied => {
                self.st.notes_denied = true;
                self.st.prune_notices(&[]);
            }
            notify::Event::All(v, new) => {
                self.st.notes_denied = false;
                self.st.set_windows_notes(v);
                if !new.is_empty() {
                    self.st.prune_notices(&new);
                }
                if self.st.reading().is_none() {
                    self.st.reading_id = None;
                }
                if !new.is_empty() {
                    self.banner.told(Instant::now());
                }
                // Even from an app that is muted. The banner may be a moment behind.
                if self.st.notes.iter().any(|n| n.asks && new.contains(&n.id)) && !wins::let_banner() {
                    self.banner.asked(Instant::now());
                }
                // Pictures of people go when their messages do.
                let notes = &self.st.notes;
                self.st.icons.borrow_mut().retain(|k, _| k.strip_prefix(FACE).is_none_or(|p| notes.iter().any(|n| n.face.as_ref().is_some_and(|f| f.path == p))));
                let fresh: Vec<_> = self.st.notes.iter().filter(|n| new.contains(&n.id)).cloned().collect();
                for n in fresh.into_iter().rev() {
                    self.toast(n);
                }
            }
        }
        self.banners();
        if was_denied != self.st.notes_denied {
            self.dirty |= topic::VIEW;
        }
        self.dirty |= topic::NOTES;
    }
    /// What we show needs no banner of Windows. While we may not read it, there is only the banner.
    fn banners(&self) {
        let off = !self.screens.is_empty() && self.st.cfg.hides_banners() && !self.st.notes_denied && !self.run.trial && !self.run.hands_off;
        if wins::NO_BANNERS.swap(off, Relaxed) && !off {
            wins::let_banner();
        }
    }
    /// Do others see the screen? Asked when there is something to tell, so nobody has to watch for it.
    fn shared(&self) -> bool {
        self.st.cfg.alerts.quiet_shared && os::privacy::shared()
    }
    pub fn quiet(&self) -> bool {
        self.st.quiet_mode() || self.shared()
    }
    /// Let the pill say something.
    pub fn toast(&mut self, n: notify::Note) {
        if self.st.sender_muted(&n.aumid) {
            return;
        }
        // The same thing said twice: by a program and by the phone, or as a balloon that Windows
        // turns into a notification.
        let now = Instant::now();
        if self.st.toast.as_ref().is_some_and(|t| weaker_phone_mirror(t, &n, now)) {
            return;
        }
        let notice = RecentNotice::new(&self.st, &n, now);
        let again = self.said.as_ref().is_some_and(|last| last.repeated(&notice));
        if again && n.tray.is_some() && self.st.toast.as_ref().is_some_and(|t| self.st.same_message(&n, &t.note)) {
            // Windows was faster, but only the program itself says who wants to know about a click.
            self.st.toast.as_mut().unwrap().note.tray = n.tray.clone();
        }
        self.said = Some(notice);
        if again || self.told_by_shot(&n.aumid) {
            return;
        }
        // The agents of T3 Code are told about by `agents`, which knows the thread.
        if self.st.cfg.alerts.agents != Agents::Off && self.st.t3().is_some_and(|a| a.id == self.st.sender(&n)) {
            return;
        }
        if self.st.cfg.alerts.codes {
            if let Some(d) = smooth_core::codes::find(&format!("{}\n{}", n.title, n.body)) {
                let from = if n.title.is_empty() { n.app.clone() } else { n.title.clone() };
                self.keep(StashKind::Code { code: d.clone(), from: from.clone() });
                if self.quiet() {
                    return;
                }
                self.st.end_preview();
                self.st.code = Some(Code { digits: d, from, copied: false, until: Instant::now() + CODE });
                self.st.told_on = self.teller();
                self.notice_sound(false);
                self.dirty |= topic::PILL | topic::NOTES;
                return;
            }
        }
        if self.st.cfg.alerts.in_pill && !self.quiet() {
            // A preview must never put a real notification in the waiting queue.
            self.st.end_preview();
            if n.windows_id().is_some() && (!self.visible || self.st.toast.is_some() || self.st.code.is_some() || self.st.waiting()) {
                self.st.wait_for_notice(n.id, now, self.visible);
            } else {
                self.present_notice(n);
            }
        }
    }
    fn present_notice(&mut self, n: notify::Note) {
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64);
        self.st.toast = Some(Toast::new(n, Instant::now() + secs, To::Sender));
        self.st.told_on = self.teller();
        self.notice_sound(false);
        self.dirty |= topic::NOTES;
    }
    /// Real messages passed the quiet checks on arrival or when dequeued.
    /// Only an explicit settings preview may bypass those checks.
    pub(crate) fn notice_sound(&self, preview: bool) {
        let alerts = &self.st.cfg.alerts;
        if !alerts.sound || !alerts.in_pill || self.run.hands_off {
            return;
        }
        if preview || self.visible && self.st.bars.iter().any(|&m| self.st.tells(m)) {
            let _ = self.to.audio.send(audio::Cmd::Notice);
        }
    }
    /// Whoever only flashes says nothing, but can be named.
    fn flashes(&mut self, id: String) {
        let told = self.st.toast.as_ref().is_some_and(|t| self.st.sender(&t.note) == id);
        if !told && !self.st.sender_muted(&id) {
            let app = self.st.app_name(&id);
            let body = tr("Wants your attention").into();
            self.toast(notify::Note { id: 0, app: app.clone(), aumid: id, title: app, body, at: util::now(), face: None, link: None, source: None, tray: None, asks: false });
        }
    }
    /// The screen that tells about what has just come; none if all of them do.
    fn teller(&self) -> Option<isize> {
        notice_target(
            self.st.cfg.alerts.screen,
            &self.st.bars,
            || {
                // What is in front may be the desktop, which is on all of them.
                let front = wins::foreground();
                let window = self.st.wins.iter().any(|w| w.hwnd == front) || self.screens.iter().any(|s| s.input == front);
                window.then(|| wins::monitor_of(front))
            },
            || {
                let (x, y) = self.pointer();
                util::monitor_at(x, y)
            },
        )
    }
    pub(crate) fn confirm_copy(&mut self) {
        if self.st.cfg.feeds.copy_hint && self.st.cfg.pill.visible && self.visible && !self.game && !self.quiet() {
            self.st.copy_notice = Some((Instant::now() + Duration::from_millis(1800), self.teller()));
            self.dirty |= topic::PILL;
        }
    }
    /// A message of our own.
    pub fn say(&mut self, title: &str, body: &str) {
        let n = notify::Note {
            id: 0,
            app: smooth_core::APP.into(),
            aumid: String::new(),
            title: title.into(),
            body: body.into(),
            at: util::now(),
            face: None,
            link: None,
            source: None,
            tray: None,
            asks: false,
        };
        self.st.toast = Some(Toast::new(n, Instant::now() + Duration::from_secs(self.st.cfg.alerts.seconds as u64), To::Sender));
        self.st.told_on = self.teller();
        if !self.st.private_previews(self.st.monitor) {
            crate::uia::announce(self, &format!("{title} {body}"));
        }
        self.dirty |= topic::NOTES;
    }
    /// Whether the tray icons are shown in a panel, which has the keyboard. On the bar they leave it where it is.
    fn tray_in_panel(&self) -> bool {
        matches!(self.panel(), Some(What::Quick(Quick::Main) | What::Widget(Island::Tray)))
    }
    /// A tray app can only take focus for its menu if the foreground app grants it. Until the menu is gone the bar stays
    /// below it.
    pub fn begin_tray_menu(&mut self, input: isize, window: isize, pid: u32, context_menu: bool) {
        self.clear_tray_menu();
        if pid == 0 || self.run.hands_off {
            return;
        }
        let panel = self.tray_in_panel();
        if (panel || context_menu) && wins::foreground() != input {
            win::focus(input);
        }
        self.tray_menu = Some(TrayMenu { window, pid, input, focus: MenuFocus::Waiting });
        // A slow app may not have taken focus by the end of the double-click interval.
        self.later(Tick::TrayMenu, if panel { 1500 } else { 3000 });
        // If the owner is already active, no foreground change need follow the click.
        if wins::pid(util::hwnd(wins::foreground())) == pid {
            self.tray_foreground(false);
        }
    }

    pub fn resume_tray_input(&mut self, input: isize) {
        if !self.run.hands_off && self.tray_in_panel() && self.tray_menu.as_ref().is_some_and(|menu| menu.input == input) && wins::foreground() != input {
            win::focus(input);
        }
    }

    /// Is the menu of a tray icon open, or about to be? The bar does not leave from under it.
    pub(crate) fn in_tray_menu(&self) -> bool {
        self.tray_menu.as_ref().is_some_and(|m| matches!(m.focus, MenuFocus::Waiting) || wins::menu_of(m.pid, |h| self.st.wins.iter().any(|w| w.hwnd == h)))
    }
    fn clear_tray_menu(&mut self) {
        if self.tray_menu.take().is_some() {
            tray::menu_closed();
        }
        self.cancel(Tick::TrayMenu);
        self.make_way(0);
    }
    /// What a tray icon opens may lie where the bar is, and not all of it stays on top by itself. The bar goes below it, but
    /// not below a window that is there to stay.
    fn make_way(&mut self, front: isize) {
        let menu = self.tray_menu.as_ref().filter(|m| m.focus == MenuFocus::App);
        for s in &mut self.screens {
            s.make_way(if menu.is_some_and(|m| m.input == s.input) { front } else { 0 });
        }
    }

    fn tray_foreground(&mut self, settled: bool) {
        let Some(menu) = &mut self.tray_menu else { return };
        let front = wins::foreground();
        let foreground = if front == menu.input {
            Foreground::Panel
        } else if wins::pid(util::hwnd(front)) == menu.pid {
            Foreground::Owner
        } else {
            Foreground::Elsewhere
        };
        match menu.focus.change(foreground, settled, wins::exists(menu.window)) {
            tray_menu::Action::KeepWaiting => {}
            tray_menu::Action::TrackOwner => {
                menu.focus = MenuFocus::App;
                let regular = wins::stays(front);
                // For a regular window, require an actual menu loop, even before
                // the new window has made it into the next task list.
                let hosted = regular && wins::menu_of(menu.pid, |_| true);
                self.cancel(Tick::TrayMenu);
                match tray_menu::owner(regular, hosted, settled, self.tray_click.is_some()) {
                    tray_menu::Owner::Popup => self.make_way(front),
                    tray_menu::Owner::HostedMenu => {
                        self.make_way(front);
                        self.after(Tick::TrayMenu, 200);
                    }
                    tray_menu::Owner::Pending => {
                        self.make_way(0);
                        self.after(Tick::TrayMenu, 350);
                    }
                    tray_menu::Owner::Activated if self.tray_in_panel() => self.close(false),
                    tray_menu::Owner::Activated => self.clear_tray_menu(),
                }
            }
            tray_menu::Action::WaitForExit => self.later(Tick::TrayMenu, 120),
            tray_menu::Action::Clear => self.clear_tray_menu(),
            tray_menu::Action::Close => self.close(false),
            tray_menu::Action::Restore => {
                let input = menu.input;
                self.clear_tray_menu();
                if self.tray_in_panel() {
                    win::focus(input);
                }
            }
        }
    }

    fn tray(&mut self, e: tray::Event) {
        match e {
            tray::Event::Icons(mut v) => {
                let mut reveal = self.st.cfg.bar.reveal_alerts;
                let chat = self.st.cfg.alerts.wechat_flash && self.st.cfg.alerts.in_pill;
                if (reveal || chat) && !self.game {
                    for icon in v.iter().filter(|i| i.blank && i.available()) {
                        if self.st.cfg.bar.tray_hidden.contains(&icon.pin_key) || !self.st.tray.iter().any(|old| old.id() == icon.id() && !old.blank && old.available()) {
                            continue;
                        }
                        if self.quiet() {
                            break;
                        }
                        let process = tray::owner_pid(icon);
                        let exe = util::process_path(process).unwrap_or_default();
                        let wechat = chat && crate::acts::wechat(&exe);
                        if !wechat && !reveal {
                            continue;
                        }
                        let id = self.st.app_of(exe);
                        if reveal && !self.st.sender_muted(&id) {
                            self.st.tray_blink = Some(id.clone());
                            self.after(Tick::TrayBlink, 3200);
                            reveal = false;
                        }
                        if wechat && self.st.new_chat_flash(&id, Instant::now()) {
                            let front = wins::foreground();
                            if wins::foreground_app_pid(front) != process && !same_front_app(&self.st, &id, front, wins::foreground_app_pid) {
                                self.flashes(id);
                            }
                        }
                        if !reveal && !chat {
                            break;
                        }
                    }
                }
                // Without words of its own, an icon goes by the name of its program.
                for i in v.iter_mut().filter(|i| i.available() && i.tip.trim().is_empty()) {
                    let id = self.st.app_of(util::process_path(tray::owner_pid(i)).unwrap_or_default());
                    i.tip = self.st.app_name(&id);
                }
                if self.st.tray == v {
                    return;
                }
                let old = std::mem::replace(&mut self.st.tray, v);
                let was = self.st.teams_tray(&old).map(|i| &old[i]);
                let now = self.st.teams_tray(&self.st.tray).map(|i| &self.st.tray[i]);
                if was.map(|t| (&t.owner_exe, &t.image)) != now.map(|t| (&t.owner_exe, &t.image)) {
                    self.dirty |= topic::APPS;
                }
                self.st.tray_pictures(&old);
                self.dirty |= topic::TRAY;
            }
            tray::Event::Badges(all) => {
                self.st.badges = all.into_iter().map(|(w, p)| (w, Bitmap::new(p.w, p.h, p.bgra.clone()))).collect();
                self.dirty |= topic::APPS;
            }
            tray::Event::Progress(all) => {
                self.st.progress = all;
                self.dirty |= topic::APPS;
            }
            tray::Event::Balloon { hwnd, title, body, icon } => {
                // Its icon may be one from before we started, which nobody told us about.
                let aumid = util::process_path(tray::window_pid(hwnd)).unwrap_or_default();
                let app = self.st.app_name(&self.st.app_of(aumid.clone()));
                self.toast(notify::Note { id: 0, app, aumid, title, body, at: util::now(), face: None, link: None, source: None, tray: icon, asks: false });
            }
        }
    }
    pub fn refresh_limits(&mut self, manual: bool) {
        if manual && self.st.limits_busy() {
            return;
        }
        if !self.st.reading_limits {
            self.st.reading_limits = jobs::limits(&self.link, &self.st.cfg.ai, manual);
        }
        if self.st.cfg.ai.magpie && !self.st.refreshing_magpie {
            self.st.refreshing_magpie = jobs::magpie(&self.link);
        }
        for cli in &jobs::LIMIT_CLIS {
            let Some(path) = self.st.cfg.tools.chosen(cli.tool) else { continue };
            let check = self.st.cli_limits.entry(cli.tool).or_default();
            if !check.busy && (manual || check.checked.is_none_or(|at| at.elapsed() >= Duration::from_secs(300))) {
                check.busy = true;
                check.checked = Some(Instant::now());
                jobs::cli_limits(&self.link, cli, path.into());
            }
        }
        self.dirty |= topic::LIMITS;
    }

    /// Say when a limit is nearly used up, and when it is back.
    fn limits(&mut self) {
        let now = util::now();
        let mut changed = self.st.limit_history.expire(now);
        let seats = usage::seats(&self.st.cfg.ai, &self.st.accounts);
        let mut news = vec![];
        for (p, seat) in self.st.accounts.iter().zip(seats) {
            if seat != Seat::Hidden {
                changed |= self.st.limit_history.observe(p, now, self.st.found.codex_since);
            }
            for w in p.windows.iter().filter(|w| p.available(w, now)) {
                let is = w.current(now);
                let was = self.used_up.insert((p.id.clone(), w.label.clone(), w.length), is.used);
                if let Some(t) = was.and_then(|was| usage::turn(was, is.used)).filter(|_| seat != Seat::Hidden) {
                    if self.st.cfg.ai.warn || matches!(t, Turn::Fresh) && self.st.cfg.ai.recover.contains(&p.id) {
                        news.push((p.name.clone(), t, is));
                    }
                }
            }
        }
        if changed {
            if self.st.cfg.ai.history {
                self.unsaved.limit_history = true;
                self.after(Tick::Save, 5000);
            }
            if self.st.trend.is_some() {
                self.dirty |= topic::LIMITS;
            }
        }
        if !news.is_empty() && !self.quiet() {
            for (name, t, w) in news {
                let what = views::widgets::window_name(&w);
                let limit = |used| views::bar::limit(&self.st.cfg.ai, used);
                match t {
                    Turn::NearlyOut if w.resets_at > now => self.say(
                        &format!("{name}: {}", tr("limit nearly used up")),
                        &format!("{what}: {}, {}", limit(w.used), tr("resets in {}").replace("{}", &smooth_core::i18n::span(w.resets_at - now))),
                    ),
                    Turn::NearlyOut => self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}", limit(w.used))),
                    Turn::Fresh => self.say(&format!("{name}: {}", tr("limit is back")), &what),
                }
            }
        }
    }
    /// Agents have moved on. What matters most is told, unless the user is looking at T3 Code anyway.
    fn agents(&mut self, now: Option<Vec<Agent>>) {
        let was = std::mem::replace(&mut self.st.agents, now);
        self.dirty |= topic::APPS | topic::PILL;
        let (Some(was), Some(now)) = (was, &self.st.agents) else { return };
        let mut news = smooth_core::agents::news(&was, now);
        news.retain(|a| a.phase.wanted(self.st.cfg.alerts.agents));
        let Some(a) = news.into_iter().max_by_key(|a| (a.phase.waits(), a.phase == Phase::Failed)).cloned() else { return };
        let app = self.st.t3().map_or(String::new(), |a| a.id.clone());
        let looking = !app.is_empty() && self.st.owner.get(&self.st.active) == Some(&app);
        if looking || self.quiet() {
            return;
        }
        let body = [views::bar::doing(a.phase), a.project.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        self.say(&a.title, &body);
        if let Some(t) = &mut self.st.toast {
            (t.note.app, t.note.aumid, t.to) = ("T3 Code".into(), app, To::Thread(a.id));
        }
    }
    fn local_notices(&mut self) {
        if self.st.toast.take_if(|t| matches!(t.to, To::LocalSession(id) if self.st.sessions.get(id).is_none())).is_some() {
            self.dirty |= topic::NOTES;
        }
        let busy = self.st.toast.is_some() || self.st.code.is_some() || self.st.waiting();
        let quiet = self.st.quiet_mode();
        if quiet || !self.visible || self.game && !self.st.cfg.alerts.over_full || !busy && self.shared() {
            self.st.sessions.silence();
            if self.st.toast.take_if(|t| matches!(t.to, To::LocalSession(_))).is_some() {
                self.dirty |= topic::NOTES;
            }
            return;
        }
        if busy {
            return;
        }
        let now = util::now();
        let Some(e) = self.st.sessions.next_alert(self.st.cfg.alerts.local_agents, now) else { return };
        self.st.toast = Some(Toast::local(e, self.st.cfg.alerts.seconds, now));
        self.st.told_on = self.teller();
        self.dirty |= topic::NOTES;
    }

    // New versions.

    /// The first moments of this copy. If it is an update, or one that had to be taken back, that is worth a word.
    fn arrived(&mut self) {
        let kept = file("timer.json");
        if kept.exists() {
            let t: KeptTimer = store::load(&kept);
            if let Some(t) = t.resume(util::now()) {
                let left = Duration::from_millis(t.left as u64);
                let mut timer = Timer { total: t.total, paused: Some(left), focus: t.focus, rounds: t.rounds, single_break: t.single_break, ..Timer::up(Duration::ZERO) };
                if !t.paused {
                    timer.go_on();
                }
                self.st.timer = Some(timer);
            } else {
                let _ = std::fs::remove_file(kept);
            }
        }
        self.restore_bar_after_focus();
        let was = self.memory.clone();
        let own = Version::own();
        let news = self.memory.begin(own);
        if self.memory != was {
            crate::install::refresh();
            let _ = store::save(&crate::update::memory_file(), &self.memory);
        }
        // Whoever has just updated may ask at once what is new. Otherwise there is no hurry, and maybe no network yet.
        self.after(Tick::Update, if news == Some(News::Updated) { 1000 } else { 40_000 });
        // By then the old copy has seen that this one is well.
        self.after(Tick::Clean, 40_000);
        let own = own.to_string();
        match news {
            Some(News::Updated) => self.say_update(&tr("Smooth is now {}").replace("{}", &own), tr("Click to see what is new")),
            Some(News::Failed(v)) => self.say_update(&tr("Smooth {} did not start").replace("{}", &v), &tr("So this is {} again").replace("{}", &own)),
            None => {}
        }
    }
    /// A word about a version; a click on it shows more.
    fn say_update(&mut self, title: &str, body: &str) {
        self.say(title, body);
        if let Some(t) = &mut self.st.toast {
            t.to = To::Update;
            t.until += Duration::from_secs(6);
        }
    }
    pub fn look_for_update(&mut self) {
        if !self.st.update.busy() {
            self.st.update.stage = Stage::Looking;
            self.dirty |= topic::UPDATE;
            crate::update::look(&self.link);
        }
        if self.st.cfg.general.updates {
            // The only start there is when this was switched on after the program had started.
            self.later(Tick::Update, LOOK);
        }
    }
    fn newest(&mut self, a: Answer) {
        let u = &mut self.st.update;
        if u.busy() {
            return;
        }
        let asked = u.stage == Stage::Looking;
        u.stage = Stage::Rest;
        match a {
            Answer::Newest(r) => (u.release, u.looked) = (Some(r), Some(util::local_now())),
            Answer::Nothing => u.looked = Some(util::local_now()),
            Answer::Silence => {
                if asked {
                    u.stage = Stage::Failed(tr("GitHub does not answer").into());
                }
                self.later(Tick::Update, 30 * 60_000);
            }
        }
        self.dirty |= topic::UPDATE;
        // Told once for each version, and not while somebody wants quiet. A later look tells it then.
        let Some(v) = self.st.update.newer().map(|r| r.version) else { return };
        let looking = asked || matches!(self.panel(), Some(What::Update));
        if (looking || !self.quiet() && !self.game) && self.memory.tell(v) {
            let _ = store::save(&crate::update::memory_file(), &self.memory);
            if looking {
                return;
            }
            self.say_update(&tr("Smooth {} is here").replace("{}", &v.to_string()), tr("Click to see what is new"));
        }
    }
    /// Written down at once, so that it goes on after an update, a restart of Windows or a crash.
    fn restore_bar_after_focus(&mut self) {
        // Keep the layout during pauses and breaks between work rounds.
        if self.st.cfg.bar.restore_layout && !self.st.timer.as_ref().is_some_and(|t| t.focus || t.rounds.is_some()) {
            self.set(|c| c.bar.finish_focus_layout());
        }
    }
    pub fn timer_changed(&mut self) {
        self.restore_bar_after_focus();
        if self.st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none()) {
            self.st.prune_notices(&[]);
            self.drop_shot();
            self.dirty |= topic::NOTES | topic::PILL;
        }
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
        let kept = file("timer.json");
        if let Some(t) = &self.st.timer {
            let _ = store::save(&kept, &t.snapshot(util::now(), false));
        } else {
            let _ = std::fs::remove_file(kept);
        }
    }

    // A Windows shutdown request can be cancelled. Leave the live timer alone.
    fn save_timer_on_exit(&self) {
        if self.st.cfg.home.pause_on_exit {
            if let Some(timer) = &self.st.timer {
                let _ = store::save(&file("timer.json"), &timer.snapshot(util::now(), true));
            }
        }
    }

    /// Tell about what will begin, for whoever wants that.
    pub fn check_reminders(&mut self) {
        let utc = util::now();
        self.remind(util::to_local(utc), utc);
    }
    fn remind(&mut self, now: i64, utc: i64) {
        let Some(note) = self.st.file_reminders(now, utc) else { return };
        self.dirty |= topic::NOTES;
        if self.shared() {
            return;
        }
        let _ = unsafe { windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK) };
        self.say_long(&note.title, &note.body, To::Event(note.link.clone()));
        if let Some(t) = &mut self.st.toast {
            t.note = note;
        }
    }
    /// Say something that somebody who has just left the desk should still find.
    fn say_long(&mut self, title: &str, body: &str, to: To) {
        self.say(title, body);
        if let Some(t) = &mut self.st.toast {
            (t.to, t.until) = (to, t.until.max(Instant::now() + Duration::from_secs(20)));
        }
    }
    fn timer_done(&mut self) {
        let Some(t) = self.st.timer.take() else { return };
        if self.st.cfg.home.ring {
            let path = &self.st.cfg.home.timer_sound;
            if !audio::ring(path) && !path.is_empty() {
                audio::ring("");
            }
            self.later(Tick::StopRing, 20_000);
        } else {
            let _ = unsafe { windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK) };
        }
        self.st.timer = t.next(self.st.cfg.home.break_minutes);
        let mut body = smooth_core::i18n::exact(t.total);
        if let Some(next) = &self.st.timer {
            let label = next.round_label().unwrap_or_else(|| tr("Break").into());
            body = format!("{label}: {}", smooth_core::i18n::exact(next.total));
        }
        // Nothing was said of them while they came.
        let since = util::now() - t.total;
        let missed = self.st.notes.iter().filter(|n| t.focus && n.at >= since && !self.st.sender_muted(&n.aumid));
        let missed = smooth_core::toast::callers(&missed.map(|n| n.app.as_str()).collect::<Vec<_>>());
        if !missed.is_empty() {
            body = tr("Meanwhile: {}").replace("{}", &missed);
            if self.st.todo_detail().is_none() {
                self.st.tab = Tab::Notes;
            }
        }
        if t.finished_break() {
            self.say_long(tr("Time is up"), &format!("{} · {body}", tr("Break")), To::BreakDone);
        } else {
            self.say_long(if t.focus { tr("Focus is over") } else { tr("Time is up") }, &body, To::Timer(t.focus, t.rounds));
        }
        self.timer_changed();
    }

    pub fn refresh_bin(&mut self) {
        if !self.st.cfg.bar.has_bin() {
            self.st.bin = None;
        } else if !self.bin_busy {
            self.bin_busy = true;
            let link = self.link.clone();
            util::thread("bin totals", move || link.send(Msg::BinTotals(util::bin_totals())));
        }
    }

    // Settings and files.

    fn sync_badges(&mut self) {
        let system = tray::badges_wanted();
        if self.st.windows_badges != system {
            self.st.windows_badges = system;
            self.dirty |= topic::VIEW;
        }
        let on = self.st.show_badges();
        if self.to.badges.is_some() != on {
            if let Some(old) = self.to.badges.take() {
                let _ = old.send(notify::Cmd::Stop);
            }
            self.st.numbers.clear();
            self.to.badges = on.then(|| badges::start(self.link.post(Msg::Numbers)));
            self.dirty |= topic::APPS;
        }
    }

    /// Mirroring can change privacy even when the logical monitor has not moved.
    fn sync_preview_privacy(&mut self, was_private: bool) {
        if self.shown.tip.as_ref().is_some_and(|p| self.st.private_previews(p.monitor)) {
            self.hide_tip();
        }
        let private = self.st.private_previews(self.st.monitor);
        if private == was_private {
            return;
        }
        if self.panel() == Some(&What::Clips) {
            if private {
                self.set_field(None);
                self.show_focus(None);
            } else if self.st.qr.is_none() {
                self.open_clips();
            }
        }
        self.refresh_search();
    }

    /// Change the settings and do whatever follows from the change.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.st.cfg.clone();
        let private = self.st.private_previews(self.st.monitor);
        f(&mut self.st.cfg);
        self.changed(was, private);
    }

    /// Apply the side effects shared by every settings mutation without making
    /// each caller capture another copy of the complete configuration.
    fn changed(&mut self, was: Config, private: bool) {
        self.st.cfg.repair();
        let now = self.st.cfg.clone();
        if was == now {
            return;
        }
        self.unsaved.config = true;
        self.after(Tick::Save, 400);
        if was.bar.screens != now.bar.screens {
            self.sync_preview_privacy(private);
        }
        if was.bar.open_on_screen != now.bar.open_on_screen || was.bar.open_here != now.bar.open_here {
            self.placements.clear();
        }
        if was.bar.several != now.bar.several {
            self.minimized_groups = taskbar::Desktop::default();
        }
        // Also update the work area after resetting the page or reloading a hand-edited gap.
        if was.bar.backing == now.bar.backing && was.bar.clearance() != now.bar.clearance() {
            self.later(Tick::Settled, 300);
        }
        if was.bar.has_bin() != now.bar.has_bin() {
            self.refresh_bin();
        }
        if was.bar.memory_alert != now.bar.memory_alert || now.bar.zone(Island::Memory).is_none() {
            self.st.memory_alert = Default::default();
        }
        if was.bar.cpu_alert != now.bar.cpu_alert || now.bar.zone(Island::Cpu).is_none() {
            self.st.cpu_alert = Default::default();
        }
        if was.home.timer_history && !now.home.timer_history {
            self.st.recent_timers.clear();
            self.unsaved.recent_timers = true;
            self.dirty |= topic::TIMER;
        }
        if was.look.accent != now.look.accent || was.look.border_colour != now.look.border_colour || was.look.shadow_colour != now.look.shadow_colour || was.pill.lyric_colour != now.pill.lyric_colour
        {
            self.st.sync_accent();
        }
        let style_changed = was.bar.effective_style() != now.bar.effective_style();
        if style_changed || was.look != now.look || was.general.language != now.general.language || was.bar.round_icons != now.bar.round_icons || was.bar.styles != now.bar.styles {
            if was.look.font != now.look.font {
                self.gfx.shared.set_family(&now.look.font);
            }
            self.look();
            if (was.look.glass, was.look.saving, was.bar.effective_style() == BackingStyle::Frost) != (now.look.glass, now.look.saving, now.bar.effective_style() == BackingStyle::Frost) {
                self.wallpaper();
            }
            self.after(Tick::Restyle, 25);
        }
        let scales = |cfg: &Config| self.st.displays.iter().map(|d| cfg.bar.screens.get(&d.key).map_or(0, |s| s.size)).collect::<Vec<_>>();
        let edges_changed = was.bar.split != now.bar.split
            || was.pill.detached() != now.pill.detached()
            || was.pill.alone() != now.pill.alone()
            || was.bar.dock() != now.bar.dock()
            || was.bar.edge != now.bar.edge
            || self.st.displays.iter().any(|d| was.bar.edges_on(&d.key).ne(now.bar.edges_on(&d.key)));
        if was.general.size != now.general.size || scales(&was) != scales(&now) || edges_changed || self.st.bar_screens(&was) != self.st.bar_screens(&now) {
            let open = self.shown.panel.clone().filter(|p| !matches!(p.what, What::Settings(_)));
            self.start_over();
            // Settings already resumed at the old scroll offset.
            if let Some(p) = open {
                self.open(p.what, Some(p.monitor), None);
            }
        } else if was.bar.follows_active() != now.bar.follows_active() {
            self.reserve();
            self.wallpaper();
            self.after(Tick::Look, 0);
        }
        if !now.search.start_on_hover || now.search.windows_start {
            self.leave_start_hover();
        }
        if was.tools.battery_hub != now.tools.battery_hub {
            // The old query can finish, but must not fill the new list or run in parallel.
            self.st.hub = BatteryHub { busy: self.st.hub.busy, ..Default::default() };
            self.cancel(Tick::BatteryHub);
        }
        let alerts = |c: &Config| c.status.warn_devices(c.bar.zone(Island::Batteries).is_some());
        if alerts(&now) && (!alerts(&was) || now.status.muted_devices != was.status.muted_devices) {
            self.devices.changed = Some(Instant::now());
        }
        if was.general.run_key && !now.general.run_key {
            self.st.run_history.clear();
        }
        let g = |c: &Config| {
            let g = &c.general;
            let hides: Vec<Hide> = self.st.displays.iter().map(|d| c.bar.hide_on(&d.key)).collect();
            let keys = (g.win_key, g.desk_keys, c.search.windows_start, g.alt_tab, g.media_keys, g.clips_key && c.feeds.clipboard, g.search_key, g.bar_key, g.run_key);
            (hides, !self.st.keep_taskbar && c.replaces_taskbar(), keys, c.home.notifications, c.bar.reserve_space, c.bar.hide, c.bar.backing)
        };
        if g(&was) != g(&now) {
            self.bar_toggle = BarToggle::default();
            self.take_over();
            self.look_around();
        } else {
            if style_changed {
                self.reserve();
            }
            if was.bar.fullscreen_edge != now.bar.fullscreen_edge || self.st.displays.iter().any(|d| was.bar.kept_on(&d.key) != now.bar.kept_on(&d.key)) {
                self.look_around();
            }
            if was.pill.equal != now.pill.equal || was.bar.flush != now.bar.flush || was.bar.window_gap != now.bar.window_gap || was.bar.native_edge != now.bar.native_edge {
                self.reserve();
            }
            if was.pill.changes != now.pill.changes
                || was.pill.visible != now.pill.visible
                || was.general.profile_key != now.general.profile_key
                || was.general.pass_through != now.general.pass_through
            {
                self.take_keys();
            }
        }
        if style_changed || now.bar.effective_style().samples() && (was.bar.screens != now.bar.screens || was.look.glass != now.look.glass) {
            if now.bar.effective_style().samples() {
                self.look_around();
            } else {
                self.update_band(&[]);
            }
        }
        if let Some(privacy) = &self.to.privacy {
            privacy.set(now.feeds.mic_sessions);
        }
        if !now.alerts.shots || !now.feeds.clipboard || now.alerts.do_not_disturb {
            self.drop_shot();
        }
        if !now.feeds.clipboard || !now.feeds.copy_hint || !now.pill.visible || now.alerts.do_not_disturb {
            self.st.copy_notice = None;
        }
        if was.pill.return_from != now.pill.return_from {
            self.st.cancel_restore();
        }
        if !now.pill.player_wheel || !now.pill.music || was.bar.scrolling != now.bar.scrolling {
            self.st.player_wheel = None;
        }
        if was.pill.quiet != now.pill.quiet || was.pill.only_selected != now.pill.only_selected || was.pill.selected != now.pill.selected || was.pill.pinned_player != now.pill.pinned_player {
            media::filter(&now.pill);
            let _ = self.to.media.send(media::Cmd::Sessions);
        }
        if was.alerts.downloads != now.alerts.downloads {
            os::downloads::stop();
            if now.alerts.downloads {
                os::downloads::watch(self.link.post(Msg::Downloaded));
            }
        }
        if was.pill != now.pill {
            if was.pill.brief != now.pill.brief || (now.pill.brief && was.pill.music != now.pill.music) {
                self.st.song_until = self.st.music().filter(|t| now.pill.brief && t.playing).map(|_| Instant::now() + Duration::from_secs(now.alerts.seconds.into()));
            }
            self.lyrics();
        }
        self.st.stash.most = Some(now.feeds.remember);
        if was.weather.town != now.weather.town {
            self.st.weather = None;
            self.st.towns.clear();
            // What is still on its way is about the town before.
            jobs::WEATHER.next();
            jobs::TOWNS.next();
            self.later(Tick::Weather, 0);
        }
        if was.weather.air != now.weather.air || was.weather.model != now.weather.model {
            jobs::WEATHER.next();
            self.later(Tick::Weather, 0);
        }
        if was.feeds.calendars != now.feeds.calendars {
            self.st.events.clear();
            self.st.calendar_status.clear();
            self.st.refreshing_calendars = false;
            self.st.refresh_year();
            if now.feeds.calendars.is_empty() {
                jobs::calendars(&self.link, vec![]);
            } else {
                jobs::CALENDARS.next();
                self.later(Tick::Calendars, 0);
            }
        }
        if was.home.water_minutes != now.home.water_minutes {
            self.water = WaterReminder { last: Some(Instant::now()), ..Default::default() };
        }
        if was.home.remind_minutes != now.home.remind_minutes && now.home.remind_minutes > 0 {
            self.check_reminders();
            self.after(Tick::Calendars, 10 * 60_000);
        }
        if was.alerts != now.alerts {
            if !was.alerts.sound && now.alerts.sound && self.panel() == Some(&What::Settings(Page::Alerts)) {
                self.notice_sound(true);
            }
            if was.alerts.screen != now.alerts.screen || was.alerts.display != now.alerts.display {
                self.st.told_on = self.teller();
                self.st.copy_notice = None;
            }
            if was.alerts.local_agents != now.alerts.local_agents {
                let enabled = now.alerts.local_agents != Agents::Off;
                win::accept_sessions(self.host, enabled);
                self.st.toast.take_if(|t| matches!(t.to, To::LocalSession(_)));
                if !enabled {
                    self.st.sessions = Default::default();
                }
                self.dirty |= topic::LIMITS | topic::NOTES;
            }
            if was.alerts.card != now.alerts.card || !now.alerts.in_pill {
                self.st.end_preview();
            }
            self.st.prune_notices(&[]);
        }
        if now.reads_notifications() != self.to.notes.is_some() {
            self.to.notes(notify::Cmd::Stop);
            self.to.notes = now.reads_notifications().then(|| notify::start(self.link.post(Msg::Notes)));
            self.st.set_windows_notes(vec![]);
            self.st.reading_id = None;
            self.st.notes_denied = false;
        }
        self.banners();
        if was.bar.badges != now.bar.badges || was.bar.follow_badges != now.bar.follow_badges {
            self.sync_badges();
        }
        if !now.status.keyboard_pill || now.status.keyboard == Shows::Never {
            self.st.keyboard_until = None;
        }
        if was.status.keyboard != now.status.keyboard || was.status.keyboard_case != now.status.keyboard_case {
            self.look_at_keyboard();
        }
        if was.search != now.search && self.st.screen.trim_visits(&now.search) {
            self.unsaved.screen = true;
        }
        if (was.search.folders, was.search.apps_as) != (now.search.folders, now.search.apps_as) {
            self.apps_at = None;
            self.refresh_apps();
        }
        if was.alerts.agents != now.alerts.agents {
            self.after(Tick::Agents, 0);
        }
        for cli in &jobs::LIMIT_CLIS {
            if was.tools.chosen(cli.tool) == now.tools.chosen(cli.tool) {
                continue;
            }
            cli.turn.next();
            self.st.cli_limits.remove(&cli.tool);
            self.st.accounts.retain(|p| !p.id.starts_with(cli.prefix));
            self.used_up.retain(|(id, _, _), _| !id.starts_with(cli.prefix));
            self.dirty |= topic::LIMITS;
            if now.tools.chosen(cli.tool).is_some() {
                self.after(Tick::Limits, 0);
            }
        }
        if was.ai.history != now.ai.history {
            if !now.ai.history {
                self.st.limit_history = Default::default();
                self.st.trend = None;
            }
            self.unsaved.limit_history = true;
        }
        if was.ai.refresh_needed(&now.ai) {
            jobs::LIMITS.next();
            if was.ai.sources != now.ai.sources {
                jobs::forget_limit_pages(&now.ai.sources);
                let removed = self.st.found.remove_sources(&now.ai.sources);
                self.st.accounts.retain(|p| !removed.contains(&p.id));
                self.used_up.retain(|(id, _, _), _| !removed.contains(id));
                self.dirty |= topic::LIMITS;
            }
            for (disabled, prefix) in [(was.ai.gemini && !now.ai.gemini, "gemini:"), (was.ai.opencode && !now.ai.opencode, "opencode:")] {
                if disabled {
                    self.st.accounts.retain(|p| !p.id.starts_with(prefix));
                    self.used_up.retain(|(id, _, _), _| !id.starts_with(prefix));
                    self.dirty |= topic::LIMITS;
                }
            }
            if was.ai.magpie && !now.ai.magpie {
                jobs::MAGPIE.next();
                jobs::ROUTES.next();
                jobs::REPORT.next();
                self.st.reporting = false;
                self.st.reported = None;
                self.st.report = None;
                self.st.report_failed = false;
                self.st.routes = None;
                self.st.routing = false;
                self.st.refreshing_magpie = false;
                self.st.last_provider = None;
                self.st.magpie_total = None;
                self.st.accounts.retain(|p| !p.id.starts_with("magpie:"));
                self.used_up.retain(|(id, _, _), _| !id.starts_with("magpie:"));
                self.dirty |= topic::LIMITS;
            }
            self.after(Tick::Limits, 0);
        }
        if now.general.updates && !was.general.updates {
            self.look_for_update();
        }
        if was.feeds.github != now.feeds.github {
            self.st.github.clear();
            jobs::GITHUB.next();
            self.later(Tick::Github, 0);
        }
        let pins_changed = was.bar.pins != now.bar.pins || was.bar.screen_pins != now.bar.screen_pins;
        let scope_changed =
            was.bar.apps_on != now.bar.apps_on || self.st.displays.iter().any(|d| was.bar.screens.get(&d.key).and_then(|s| s.own_apps) != now.bar.screens.get(&d.key).and_then(|s| s.own_apps));
        if pins_changed {
            self.refresh_pin_links();
        }
        if was.bar.folders != now.bar.folders {
            self.dirty |= topic::APPS;
        }
        if pins_changed
            || scope_changed
            || was.bar.folders != now.bar.folders
            || was.bar.hidden_apps != now.bar.hidden_apps
            || was.bar.always_show != now.bar.always_show
            || was.bar.recent != now.bar.recent
            || was.switcher.desktops != now.switcher.desktops
            || was.general.alt_tab != now.general.alt_tab
        {
            self.windows();
        }
        if pins_changed || scope_changed || was.bar.start_pins != now.bar.start_pins || was.search.bar_pins != now.search.bar_pins {
            crate::search::pins_changed(&mut self.st);
        }
        if was.search.aliases != now.search.aliases {
            self.refresh_search();
        }
        if was.bar.data_usage && !now.bar.data_usage {
            self.st.usage = Default::default();
            self.unsaved.usage = true;
        }
        if was.bar.adapter != now.bar.adapter || was.bar.data_usage != now.bar.data_usage || was.bar.zone(Island::Network).is_some() != now.bar.zone(Island::Network).is_some() {
            self.st.usage.observe(self.st.today(), None);
            self.st.reset_traffic();
            self.later(Tick::Stats, 0);
        }
        let shows = |c: &Config, i| c.bar.zone(i).map(|_| (c.bar.disk, c.bar.gpu));
        if was.bar.graphics_card != now.bar.graphics_card || [Island::Disk, Island::Gpu].into_iter().any(|i| shows(&now, i).is_some() && shows(&now, i) != shows(&was, i)) {
            self.looks = 0;
            self.later(Tick::Stats, 0);
        }
        if was.bar.icons != now.bar.icons
            || was.bar.start_button != now.bar.start_button
            || was.bar.magnify != now.bar.magnify
            || was.bar.single_magnify != now.bar.single_magnify
            || was.bar.growth != now.bar.growth
            || was.bar.icon_size != now.bar.icon_size
            || was.bar.icon_spacing != now.bar.icon_spacing
        {
            self.after(Tick::Restyle, 0);
        }
        if now.bar.zone(Island::Wallpaper).is_some() && was.bar.zone(Island::Wallpaper).is_none() {
            self.wallpaper();
        }
        if was.look.wallpaper_folder != now.look.wallpaper_folder && self.panel() == Some(&What::Widget(Island::Wallpaper)) {
            self.load_gallery();
        }
        self.dirty = topic::ALL;
    }

    /// Take over what somebody else wrote into the settings file, and leave the file as it is. What was changed in the program
    /// and is not written yet comes first.
    fn reread(&mut self) {
        let path = file(CONFIG);
        if self.unsaved.config || written(&path) == self.config_at {
            return;
        }
        // Not what is about to be replaced by our own newer one.
        self.writer.finish();
        let at = written(&path);
        if at.is_none() {
            return;
        }
        let Ok(bytes) = std::fs::read(&path) else { return self.after(Tick::Reread, 1000) };
        // Retry busy files, not a broken encoding. Keep the active settings
        // until the editor writes complete text again.
        self.config_at = at;
        let Ok(text) = store::text(&bytes) else { return };
        if let Some(c) = Config::changed(&text) {
            self.set(|now| *now = c);
            self.unsaved.config = false;
        }
    }

    pub fn save(&mut self) {
        let u = std::mem::take(&mut self.unsaved);
        let (st, to) = (&self.st, &self.writer);
        let mut ok = true;
        if u.config {
            ok &= st.cfg.text().and_then(|t| to.write(file(CONFIG), t.into_bytes())).is_ok();
        }
        if u.todos {
            ok &= to.save(file(TODOS), &st.todos).is_ok();
        }
        if u.own {
            ok &= to.save(file(OWN), &st.own).is_ok();
        }
        if u.stash {
            ok &= to.save(file(STASH), &st.stash).is_ok();
        }
        if u.screen {
            ok &= to.save(file(SCREEN), &st.screen).is_ok();
        }
        if u.habits {
            ok &= to.save(file(HABITS), &st.habits).is_ok();
        }
        if u.recent_timers {
            ok &= to.save(file(RECENT_TIMERS), &st.recent_timers).is_ok();
        }
        if u.usage {
            ok &= to.save(file(USAGE), &st.usage).is_ok();
        }
        if u.limit_history {
            // Turning persistence off clears the saved copy, even when new
            // in-memory observations have arrived before the write.
            ok &= if st.cfg.ai.history { to.save(file(LIMIT_HISTORY), &st.limit_history).is_ok() } else { to.write(file(LIMIT_HISTORY), b"{}".to_vec()).is_ok() };
        }
        if !ok {
            // The disk may be full or busy; what is not written yet is not forgotten.
            self.unsaved = u;
            self.later(Tick::Save, 30_000);
        }
    }
    /// The same for a file that could not be written on the other thread.
    fn not_saved(&mut self, path: &Path) {
        let u = &mut self.unsaved;
        match path.file_name().and_then(|n| n.to_str()) {
            Some(CONFIG) => u.config = true,
            Some(TODOS) => u.todos = true,
            Some(OWN) => u.own = true,
            Some(STASH) => u.stash = true,
            Some(SCREEN) => u.screen = true,
            Some(HABITS) => u.habits = true,
            Some(RECENT_TIMERS) => u.recent_timers = true,
            Some(USAGE) => u.usage = true,
            Some(LIMIT_HISTORY) => u.limit_history = true,
            _ => return,
        }
        self.after(Tick::Save, 30_000);
    }
    /// Save, and wait for the disk: the program or the computer may be gone in a moment.
    pub fn save_now(&mut self) {
        self.save();
        self.writer.finish();
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }
    fn leave(&mut self) {
        self.save_timer_on_exit();
        self.end_peek();
        wins::let_banner();
        // From now on nobody is told that this copy is running, so another one can take its place.
        win::destroy(self.host);
        self.screen_time();
        self.save_now();
        audio::stop_listening();
        keys::stop();
        tray::stop();
        smooth_platform::indicator::stop();
        self.tray_hover.end();
        smooth_compose::glass::clear_springs();
        self.screens.clear();
        if !self.run.trial {
            taskbar::give_back(Duration::from_secs(2));
        }
    }

    // For the parts of the program that live in other files.

    pub fn link_host(&self) -> isize {
        self.host
    }
    /// Whose keyboard it was before a panel took it, or 0.
    pub fn before(&self) -> isize {
        self.before
    }
}

/// Whether Smooth should step aside for a game.
/// While already stepped aside, keep hands off as long as a native Windows shell overlay (Start
/// menu, Search, Task View) holds foreground focus so a second `Win` press closes the native menu
/// instead of opening Smooth's bar and Start menu underneath it.
fn step_aside_game(enabled: bool, was_game: bool, covered: bool, front_is_game: bool, front_is_shell_overlay: bool) -> bool {
    enabled && (covered && front_is_game || was_game && front_is_shell_overlay)
}

/// Does a game have this screen? One that is not seen on any may have them all.
fn taken(covered: &[isize], screen: isize) -> bool {
    covered.is_empty() || covered.contains(&screen)
}

// Before the first compositor there is no display tick to retry on. Retry only
// the device, never the input hooks, app windows, or worker threads.
fn initial_graphics<T>(mut make: impl FnMut() -> Result<T>, mut wait: impl FnMut(Duration)) -> Result<T> {
    for ms in [150, 350, 750, 1500] {
        if let Ok(gfx) = make() {
            return Ok(gfx);
        }
        wait(Duration::from_millis(ms));
    }
    make()
}

/// Start the interface and stay in it until the end.
pub fn start(run: Run, keep_taskbar: bool) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    // Animations need it for as long as the thread runs.
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    // For dragging things onto the bar.
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    App::new(run, keep_taskbar)?.main_loop();
    Ok(())
}

/// A reused or restored existing window is not a new launch. Two rapid
/// launches must not both claim the same window on successive refreshes.
fn take_placement(requests: &mut Vec<Placement>, id: &str, exe: &str, key: (isize, u32)) -> Option<isize> {
    if Path::new(exe).file_name().is_some_and(|name| name.eq_ignore_ascii_case("consent.exe")) {
        return None;
    }
    let i = requests.iter().enumerate().filter(|(_, p)| !p.known.contains(&key) && p.matches(id, exe)).min_by_key(|(_, p)| p.id != id)?.0;
    if !requests[i].launched {
        return None;
    }
    let monitor = requests.remove(i).monitor;
    for p in requests {
        p.known.push(key);
    }
    Some(monitor)
}

/// A missing or reset counter is a break in coverage, never a period of idle time.
fn cpu_interval((idle, total): (u64, u64), (next_idle, next_total): (u64, u64)) -> (u64, u64) {
    let elapsed = next_total.saturating_sub(total);
    match next_idle.checked_sub(idle) {
        Some(delta) if total > 0 && delta <= elapsed => (elapsed - delta, elapsed),
        _ => (0, 0),
    }
}

/// Choose once when showing a notice. Only All should broadcast when a
/// window or the pointer is on a monitor without a bar.
fn notice_target(mode: TellOn, bars: &[isize], focused: impl FnOnce() -> Option<isize>, pointer: impl FnOnce() -> isize) -> Option<isize> {
    let target = match mode {
        TellOn::All => return None,
        TellOn::Main => return bars.first().copied(),
        TellOn::Used => focused().unwrap_or_else(pointer),
        TellOn::Pointer => pointer(),
    };
    bars.contains(&target).then_some(target).or_else(|| bars.first().copied())
}

fn avoids_window(mode: Hide, active: isize, mut visible: impl Iterator<Item = isize>, reaches: impl Fn(isize) -> bool) -> bool {
    match mode {
        Hide::Covered => visible.any(reaches),
        Hide::Active => visible.any(|h| h == active && reaches(h)),
        Hide::Never | Hide::Always => false,
    }
}

/// The windows that can cover something. `behind`: those the desktop was raised over.
fn above_desktop<'a>(wins: &'a [wins::Win], behind: &'a [isize]) -> impl Iterator<Item = &'a wins::Win> {
    wins.iter().filter(|w| !w.minimized && !behind.contains(&w.hwnd))
}

// Geometry queries (fills, reaches) already exclude cloaked windows.
fn in_sight<'a>(wins: &'a [wins::Win], behind: &'a [isize]) -> impl Iterator<Item = &'a wins::Win> {
    above_desktop(wins, behind).filter(|w| !wins::elsewhere(w.hwnd))
}

fn same_front_app(st: &State, id: &str, front: isize, pid: impl FnOnce(isize) -> u32) -> bool {
    if front == 0 || id.is_empty() {
        return false;
    }
    if let Some(active) = st.owner.get(&front) {
        return active == id;
    }
    // An unlisted warning window can share a PID with several distinct
    // apps (e.g. browser profiles). Only silence an unambiguous match.
    let process = pid(front);
    if process == 0 {
        return false;
    }
    let mut apps = st.wins.iter().filter(|w| w.pid == process).filter_map(|w| st.owner.get(&w.hwnd));
    apps.next().is_some_and(|a| a == id) && apps.all(|a| a == id)
}

fn foreground_flash(window: isize, front: isize, root: impl Fn(isize) -> isize) -> bool {
    if window == front || window == 0 {
        return true;
    }
    let owner = root(window);
    front != 0 && owner != 0 && owner == root(front)
}

/// A callback may cancel another due timer or move its deadline into the
/// future. Take only the next one, preserving insertion order for ties.
fn pop_due(timers: &mut Vec<(Tick, Instant)>, now: Instant) -> Option<Tick> {
    let i = timers.iter().position(|t| t.1 <= now)?;
    Some(timers.remove(i).0)
}

fn keep_hover(menu: bool, grab: &crate::input::Grab) -> bool {
    menu || !matches!(grab, crate::input::Grab::None)
}

fn weaker_phone_mirror(active: &Toast, next: &notify::Note, now: Instant) -> bool {
    let first = &active.note;
    let title = next.title.trim();
    next.phone_link()
        && next.body.trim().is_empty()
        && !next.asks
        && active.to == To::Sender
        && active.active(now)
        && !first.phone_link()
        && !first.body.trim().is_empty()
        && first.source == next.source
        && !next.app.trim().is_empty()
        && next.app.trim().eq_ignore_ascii_case(first.app.trim())
        && (title.is_empty() || title == first.title.trim() || title.eq_ignore_ascii_case(next.app.trim()))
}

struct RecentNotice {
    at: Instant,
    title: String,
    body: String,
    sender: String,
    source: Option<String>,
    phone: bool,
}
impl RecentNotice {
    fn new(st: &State, n: &notify::Note, at: Instant) -> Self {
        let phone = n.phone_link();
        let sender = if phone {
            format!("{}\n{}", n.aumid, n.app)
        } else if n.aumid.is_empty() {
            n.app.clone()
        } else {
            st.sender(n)
        };
        Self { at, title: n.title.clone(), body: n.body.clone(), sender, source: n.source.clone(), phone }
    }
    fn repeated(&self, next: &Self) -> bool {
        // Phone Link can mirror a local notification. Two local apps or two
        // sites in the same browser may legitimately send identical words.
        next.at.duration_since(self.at) < Duration::from_secs(4)
            && self.title == next.title
            && self.body == next.body
            && (self.phone != next.phone || self.sender == next.sender && self.source == next.source)
    }
}

fn points_at_notice(t: &Toast, held: Option<(&What, &crate::ui::Out)>) -> bool {
    match held {
        Some((What::Note, _)) => true,
        Some((What::Island(Island::Pill), out)) => out.spots.iter().any(|spot| matches!(spot.act, Act::NoteDismiss(id) if id == t.note.id)),
        _ => false,
    }
}

fn active_levels(listening: bool, playing: bool, incoming: [f32; os::audio::BANDS]) -> Option<[f32; os::audio::BANDS]> {
    (listening && playing).then_some(incoming)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_taskbar_is_recovered_only_during_a_replacing_file_drag() {
        assert!(!App::recover_taskbar_after_drag(false, false));
        assert!(!App::recover_taskbar_after_drag(false, true));
        assert!(!App::recover_taskbar_after_drag(true, false));
        assert!(App::recover_taskbar_after_drag(true, true));
    }

    #[test]
    fn sleep_handoff_waits_through_early_display_changes_and_repeated_sleep() {
        assert!(!Config::default().general.release_on_sleep);
        let cfg = Config::parse("[general]\nrelease_on_sleep = true");
        let mut sleep = SleepHandoff::default();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        assert!(!sleep.suspend(false));
        assert!(sleep.ready(at(0)));
        assert!(sleep.suspend(cfg.general.release_on_sleep));
        assert!(!sleep.suspend(true));
        assert!(!sleep.ready(at(60)));
        sleep.wake(at(60));
        assert!(!sleep.ready(at(61)));
        assert!(!sleep.suspend(false));
        assert!(!sleep.ready(at(65)));
        sleep.wake(at(70));
        sleep.wake(at(72));
        assert!(!sleep.ready(at(74)));
        assert!(sleep.ready(at(75)));
        assert!(sleep.ready(at(76)));
    }

    #[test]
    fn launches_check_stacking_without_reclaiming_focus() {
        let p = Passing { holder: 1, before: 0, known: vec![1, 2] };
        assert_eq!(p.handoff(3, 1, true), Handoff::Choose);
        assert_eq!(p.handoff(3, 3, true), Handoff::Observe);
        assert_eq!(p.handoff(3, 2, true), Handoff::Leave);
        assert_eq!(p.handoff(1, 1, true), Handoff::Leave);
        assert_eq!(p.handoff(0, 1, true), Handoff::Leave);
        assert_eq!(p.handoff(2, 1, false), Handoff::Activate);
        assert_eq!(p.handoff(2, 2, false), Handoff::Leave);
    }

    #[test]
    fn background_overlap_only_counts_when_avoiding_all_windows() {
        let hides = |mode, active| avoids_window(mode, active, [10, 11].into_iter(), |h| h == 11);
        assert!(hides(Hide::Covered, 10));
        assert!(!hides(Hide::Active, 10));
        assert!(hides(Hide::Active, 11));
        assert!(!hides(Hide::Active, 12));
        assert!(!avoids_window(Hide::Active, 11, [10].into_iter(), |_| true));
    }
    #[test]
    fn clicked_screen_matches_the_intended_launch_once() {
        let now = Instant::now();
        let request = |id: &str, monitor| Placement { id: id.into(), exe: None, extended: true, monitor, known: vec![(1, 9)], since: now, launched: true };
        let mut browser = request("Browser", 2);
        assert!(browser.fresh(now + Duration::from_secs(11)));
        assert!(!browser.fresh(now + Duration::from_secs(12)));
        assert!(browser.matches("Browser.Work", ""));
        assert!(!browser.matches("BrowserOther", ""));
        let exe = r"C:\Apps\Browser.exe";
        assert!(placement_exe(exe));
        for unsafe_hint in ["Browser.exe", r"C:\Installer\Update.exe", r"C:\Windows\System32\consent.exe", r"C:\Docs\test.txt"] {
            assert!(!placement_exe(unsafe_hint));
        }
        browser.exe = Some(exe.into());
        let mut pending = vec![browser, request("Browser.Work", 1)];
        assert_eq!(take_placement(&mut pending, "Browser.Work", exe, (1, 9)), None);
        assert_eq!(take_placement(&mut pending, "Browser.Work", r"C:\Windows\System32\Consent.exe", (2, 9)), None);
        assert_eq!(take_placement(&mut pending, "Browser.Work", exe, (2, 9)), Some(1));
        assert_eq!(take_placement(&mut pending, "Browser.Work", exe, (2, 9)), None);
        assert_eq!(take_placement(&mut pending, "alias", r"D:\Apps\Browser.exe", (3, 9)), None);
        assert_eq!(take_placement(&mut pending, "alias", r"c:\apps\BROWSER.EXE", (3, 9)), Some(2));
    }
    #[test]
    fn only_new_windows_can_fulfil_launch_requests() {
        let mut pending = vec![];
        for monitor in [2, 1] {
            pending.push(Placement { id: "editor".into(), exe: None, extended: false, monitor, known: vec![(1, 9)], since: Instant::now(), launched: monitor == 1 });
        }
        assert_eq!(take_placement(&mut pending, "other", "", (2, 9)), None);
        assert_eq!(take_placement(&mut pending, "editor", "", (1, 9)), None);
        assert_eq!(take_placement(&mut pending, "editor", "", (2, 9)), None);
        pending[0].launched = true;
        assert_eq!(take_placement(&mut pending, "editor", "", (2, 9)), Some(2));
        assert_eq!(take_placement(&mut pending, "editor", "", (2, 9)), None);
        assert_eq!(take_placement(&mut pending, "editor", "", (1, 10)), Some(1));
        assert!(pending.is_empty());
    }
    #[test]
    fn a_short_preview_does_not_cache_a_miss_for_a_full_song() {
        let mut t = crate::state::tests::track("Player", true);
        t.artist = "Artist".into();
        t.title = "Song".into();
        t.duration = 30.;
        let short = song_key(&t);
        t.duration = 180.;
        let full = song_key(&t);
        assert_ne!(full, short);
        t.duration += 0.01;
        assert_eq!(full, song_key(&t));
        t.duration = 219.;
        assert_ne!(full, song_key(&t));
    }
    #[test]
    fn scrubbing_survives_a_player_tick_but_never_carries_over_to_another_song() {
        let mut held = crate::state::tests::track("Player", true);
        let mut tick = held.clone();
        held.position = 120.;
        tick.position = 12.;
        tick.playing = false;
        keep_seek(held.revision, &held, &mut tick);
        assert_eq!(tick.position, 120.);
        assert!(!tick.playing);
        tick.position = 0.;
        tick.revision += 1;
        keep_seek(held.revision, &held, &mut tick);
        assert_eq!(tick.position, 0.);
    }
    #[test]
    fn unowned_warnings_silence_only_the_foreground_app() {
        let mut st = crate::ui::tests::state();
        st.wins.clear();
        st.owner.clear();
        let window = |hwnd| wins::Win { hwnd, title: String::new(), aumid: String::new(), exe: String::new(), pid: 77, topmost: false, minimized: false, monitor: 1 };
        st.wins.push(window(10));
        st.owner.insert(10, "a".into());
        assert!(same_front_app(&st, "a", 10, |_| unreachable!()));
        assert!(!same_front_app(&st, "b", 10, |_| unreachable!()));
        assert!(same_front_app(&st, "a", 11, |_| 77));
        assert!(!same_front_app(&st, "a", 12, |_| 0));
        assert!(!same_front_app(&st, "a", 12, |_| 78));
        st.wins.push(window(20));
        st.owner.insert(20, "b".into());
        assert!(!same_front_app(&st, "a", 11, |_| 77));
    }
    #[test]
    fn a_chat_flash_does_not_repeat_while_the_icon_keeps_blinking() {
        let mut st = crate::ui::tests::state();
        let now = Instant::now();
        assert!(!st.cfg.alerts.wechat_flash);
        assert!(st.new_chat_flash("chat", now));
        for seconds in 1..10 {
            assert!(!st.new_chat_flash("chat", now + Duration::from_secs(seconds)));
        }
        assert!(st.new_chat_flash("chat", now + Duration::from_secs(13)));
        st.cfg.alerts.muted.push("chat".into());
        assert!(!st.new_chat_flash("chat", now + Duration::from_secs(20)));
    }
    #[test]
    fn a_modal_flash_stays_quiet_but_a_separate_window_can_still_alert() {
        let root = |h| match h {
            10..=12 => 10,
            20 => 20,
            _ => 0,
        };
        assert!(foreground_flash(10, 11, root));
        assert!(foreground_flash(11, 10, root));
        assert!(foreground_flash(12, 11, root));
        assert!(foreground_flash(11, 11, root));
        assert!(!foreground_flash(20, 11, root));
        assert!(!foreground_flash(11, 20, root));
        assert!(!foreground_flash(42, 43, root));
        assert!(!foreground_flash(20, 0, root));
    }
    #[test]
    fn a_due_callback_can_cancel_or_postpone_the_next_one() {
        let now = Instant::now();
        let later = now + Duration::from_secs(1);
        let mut timers = vec![(Tick::Clock, later), (Tick::Look, now), (Tick::Peek, now), (Tick::Tip, now), (Tick::Minute, now)];
        assert_eq!(pop_due(&mut timers, now), Some(Tick::Look));
        timers.retain(|t| !matches!(t.0, Tick::Tip | Tick::Peek));
        timers.push((Tick::Peek, later));
        assert_eq!(pop_due(&mut timers, now), Some(Tick::Minute));
        assert_eq!(pop_due(&mut timers, now), None);
        assert_eq!(pop_due(&mut timers, later), Some(Tick::Clock));
        assert_eq!(pop_due(&mut timers, later), Some(Tick::Peek));
        assert!(timers.is_empty());
    }
    #[test]
    fn exclusive_checks_coalesce_and_do_not_follow_a_new_foreground_window() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut check = Exclusive::default();
        let now = Instant::now();
        assert!(!check.check(1, now, &tx));
        assert!(!check.check(1, now, &tx));
        assert!(!check.check(2, now, &tx));
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [1]);
        assert!(check.finish(1, true, 2, now));
        assert!(!check.check(2, now, &tx));
        assert_eq!(rx.try_recv(), Ok(2));
        assert!(check.finish(2, true, 2, now));
        assert!(check.check(2, now, &tx));
        assert!(rx.try_recv().is_err());
        let later = now + Duration::from_secs(1);
        assert!(check.check(2, later, &tx));
        assert_eq!(rx.try_recv(), Ok(2));
        assert!(check.finish(2, false, 2, later));
        assert!(!check.check(2, later, &tx));
    }
    #[test]
    fn a_hover_panel_waits_for_menus_and_captured_sliders() {
        use crate::input::Grab;
        assert!(keep_hover(true, &Grab::None));
        assert!(keep_hover(false, &Grab::Slide(Slide::Volume, rect(0., 0., 100., 10.))));
        assert!(!keep_hover(false, &Grab::None));
    }
    #[test]
    fn identical_notices_from_different_apps_or_sites_are_not_duplicates() {
        let st = crate::ui::tests::state();
        let now = Instant::now();
        let sent = |id: &str, app: &str, site: Option<&str>, delay| {
            let note = notify::Note {
                id: 0,
                app: app.into(),
                aumid: id.into(),
                title: "Done".into(),
                body: "100%".into(),
                at: 0,
                face: None,
                link: None,
                source: site.map(str::to_owned),
                tray: None,
                asks: false,
            };
            RecentNotice::new(&st, &note, now + Duration::from_secs(delay))
        };
        let first = sent("a", "Browser", Some("example.org"), 0);
        assert!(first.repeated(&sent("a", "Browser", Some("example.org"), 3)));
        assert!(!first.repeated(&sent("a", "Browser", Some("example.org"), 4)));
        assert!(!first.repeated(&sent("b", "Chat", Some("example.org"), 1)));
        assert!(!first.repeated(&sent("a", "Browser", Some("example.net"), 1)));
        let phone = "Microsoft.YourPhone_8wekyb3d8bbwe!App";
        let mirror = sent(phone, "Browser", None, 1);
        assert!(first.repeated(&mirror));
        assert!(!mirror.repeated(&sent(phone, "Mail", None, 2)));
    }
    #[test]
    fn phone_stub_does_not_interrupt_the_same_desktop_message() {
        let now = Instant::now();
        let note =
            notify::Note { id: 8, app: "Mail".into(), aumid: "Desktop".into(), title: "News".into(), body: "Hello".into(), at: 0, face: None, link: None, source: None, tray: None, asks: false };
        let t = Toast::new(note, now + Duration::from_secs(1), To::Sender);
        let mut n = notify::Note { aumid: "Microsoft.YourPhone_8wekyb3d8bbwe!App".into(), body: String::new(), ..t.note.clone() };
        assert!(weaker_phone_mirror(&t, &n, now));
        assert!(!weaker_phone_mirror(&t, &n, t.until));
        n.title = "Mail".into();
        assert!(weaker_phone_mirror(&t, &n, now));
        for other in [
            notify::Note { title: "Other".into(), ..n.clone() },
            notify::Note { body: "New".into(), ..n.clone() },
            notify::Note { app: "Chat".into(), ..n.clone() },
            notify::Note { source: Some("site".into()), ..n.clone() },
            notify::Note { asks: true, ..n },
        ] {
            assert!(!weaker_phone_mirror(&t, &other, now));
        }
    }
    #[test]
    fn only_the_pill_showing_this_notification_can_hold_it_open() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let pill = What::Island(Island::Pill);
        let draw = |st: &State| easel.draw(st, screen(1024.), (360., 62.), |ui| views::draw(ui, &pill));
        let idle = draw(&st);
        let note = notify::Note { id: 8, app: "Mail".into(), aumid: String::new(), title: "News".into(), body: String::new(), at: 0, face: None, link: None, source: None, tray: None, asks: false };
        let end = Instant::now() + Duration::from_secs(60);
        st.toast = Some(Toast::new(note, end, To::Sender));
        let visible = draw(&st);
        let t = st.toast.as_mut().unwrap();
        assert!(!points_at_notice(t, Some((&pill, &idle))));
        assert!(points_at_notice(t, Some((&pill, &visible))));
        let remaining = Duration::from_secs(4);
        let leave = end + Duration::from_secs(30);
        t.hold(true, end - remaining);
        t.hold(true, end);
        assert!(t.active(leave) && t.deadline().is_none());
        assert_eq!(t.hold(false, leave), Some(leave + remaining));
        assert_eq!(t.hold(false, leave), None);
        assert_eq!(t.deadline(), Some(leave + remaining));
        assert!(!t.active(leave + remaining));
        t.hold(true, leave + remaining);
        assert!(!t.active(leave + remaining), "a late hover cannot resurrect a toast");
        t.note.id += 1;
        assert!(!points_at_notice(t, Some((&pill, &visible))));
    }
    #[test]
    fn win_t_respects_each_screen_and_expires_after_interaction() {
        let now = Instant::now();
        let mut toggle = BarToggle::default();
        toggle.request(1, false, false, now);
        toggle.request(2, false, true, now);
        assert!(toggle.away(1, false) && toggle.away(2, true));
        assert!(!toggle.away(2, false));
        let mut toggle = BarToggle::default();
        toggle.request(1, true, false, now);
        toggle.request(2, true, true, now);
        assert!(!toggle.away(1, false) && !toggle.away(2, true));
        let end = now + Duration::from_secs(3);
        assert_eq!(toggle.expire(now, |_| false), Some(end));
        assert_eq!(toggle.expire(end, |_| true), Some(end + Duration::from_millis(800)));
        assert_eq!(toggle.expire(end + Duration::from_secs(1), |_| false), None);
        assert!(toggle.away(2, true));
    }
    #[test]
    fn another_screens_panel_cannot_hold_an_auto_hidden_bar_open() {
        let now = Instant::now();
        let mut toggle = BarToggle::default();
        for id in [1, 2] {
            toggle.request(id, true, true, now);
        }
        let panel = |what| Panel { what, monitor: 2, from: Rect::default() };
        let mut shown = Shown { panel: Some(panel(What::Start)), ..Default::default() };
        assert!(!shown.uses_bar(1) && shown.uses_bar(2));
        let end = now + Duration::from_secs(3);
        assert_eq!(toggle.expire(end, |id| shown.uses_bar(id)), Some(end + Duration::from_millis(800)));
        assert!(toggle.away(1, true) && !toggle.away(2, true));
        shown.menu = shown.panel.take();
        assert!(!shown.uses_bar(1) && shown.uses_bar(2));
        shown.menu = None;
        for what in [What::Settings(Page::Look), What::Switcher, What::Run, What::Shot] {
            shown.panel = Some(panel(what));
            assert!(!shown.uses_bar(1) && !shown.uses_bar(2));
        }
        assert_eq!(toggle.expire(end + Duration::from_secs(1), |id| shown.uses_bar(id)), None);
        assert!(toggle.away(2, true));
    }
    #[test]
    fn hiding_waits_once_and_a_return_cancels_the_deadline() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut since = None;
        assert_eq!(hide_deadline(&mut since, true, 0, start), None);
        assert_eq!(hide_deadline(&mut since, true, 500, start), Some(at(500)));
        assert_eq!(hide_deadline(&mut since, true, 500, at(300)), Some(at(500)));
        assert_eq!(hide_deadline(&mut since, false, 500, at(400)), None);
        assert_eq!(hide_deadline(&mut since, true, 500, at(450)), Some(at(950)));
        assert_eq!(hide_deadline(&mut since, true, 500, at(950)), None);
        assert!(since.is_none());
    }

    #[test]
    fn a_late_graphics_device_is_retried_but_not_forever() {
        let mut tries = 0;
        let result = initial_graphics(
            || {
                tries += 1;
                if tries < 3 {
                    Err(windows::Win32::Foundation::E_FAIL.into())
                } else {
                    Ok(tries)
                }
            },
            |_| {},
        );
        assert_eq!(result.unwrap(), 3);
        let mut waits = 0;
        assert!(initial_graphics::<()>(|| Err(windows::Win32::Foundation::E_FAIL.into()), |_| waits += 1).is_err());
        assert_eq!(waits, 4);
    }

    #[test]
    fn water_waits_for_active_time_and_a_free_notification_slot() {
        let mut water = WaterReminder::default();
        let start = Instant::now();
        let mut due = |s, active, free| water.due(start + Duration::from_secs(s), 30, active, free);
        for minute in 0..30 {
            assert!(!due(minute * 60, true, true));
        }
        assert!(!due(1740, true, true));
        assert!(!due(1800, false, true));
        assert!(!due(9000, true, true));
        assert!(!due(9060, true, false));
        assert!(due(9120, true, true));
        assert!(!due(9180, true, true));
    }
    #[test]
    fn minute_checks_do_not_drift_by_the_subsecond_remainder() {
        assert_eq!(next_minute(3599, 999), 21);
        assert_eq!(next_minute(3600, 20), 60_000);
        assert_eq!(next_minute(3612, 700), 47_320);
    }

    #[test]
    fn notices_can_follow_the_pointer_without_a_focus_change() {
        let bars = &[10, 20, 30];
        assert_eq!(notice_target(TellOn::Pointer, bars, || unreachable!(), || 20), Some(20));
        assert_eq!(notice_target(TellOn::Used, bars, || Some(30), || unreachable!()), Some(30));
        assert_eq!(notice_target(TellOn::Used, bars, || None, || 20), Some(20));
        for mode in [TellOn::Used, TellOn::Pointer, TellOn::Main] {
            assert_eq!(notice_target(mode, bars, || Some(40), || 40), Some(10));
        }
        assert_eq!(notice_target(TellOn::All, bars, || unreachable!(), || unreachable!()), None);
    }
    #[test]
    fn cpu_alert_uses_only_valid_intervals() {
        assert_eq!(cpu_interval((0, 0), (1, 100)), (0, 0));
        assert_eq!(cpu_interval((10, 120), (0, 0)), (0, 0));
        assert_eq!(cpu_interval((10, 120), (9, 200)), (0, 0));
        assert_eq!(cpu_interval((10, 120), (60, 140)), (0, 0));
        assert_eq!(cpu_interval((10, 120), (19, 220)), (91, 100));
        assert_eq!(cpu_interval((10, 120), (110, 220)), (0, 100));
    }
    #[test]
    fn traffic_peaks_belong_to_one_continuous_connection() {
        let sample = |adapter, down| stats::Stats { counters: Some(smooth_core::flow::Count { adapter, down, up: 12 }), down: 60., up: 3., ..Default::default() };
        let mut history = Default::default();
        let mut last = sample(1, 10);
        for i in 11..80 {
            let mut next = sample(1, i);
            traffic_sample(&mut history, &last, &mut next, true);
            last = next;
        }
        assert_eq!(history.len(), 60);
        for mut next in [sample(2, 180), sample(2, 5)] {
            traffic_sample(&mut history, &last, &mut next, true);
            assert_eq!(history, [(0., 0.)]);
            last = next;
        }
        let mut offline = stats::Stats::default();
        traffic_sample(&mut history, &last, &mut offline, true);
        assert!(history.is_empty());
        traffic_sample(&mut history, &offline, &mut last, true);
        assert_eq!(history, [(0., 0.)]);
        let mut late = sample(2, 8);
        late.link_bps = Some([1_000_000, 1_000_000]);
        traffic_sample(&mut history, &last, &mut late, false);
        assert!(history.is_empty() && late.counters.is_none() && late.link_bps.is_none());
    }
    #[test]
    fn skipped_disk_scan_preserves_the_reading_but_an_empty_scan_clears_it() {
        let mut last = stats::Stats::default();
        let disk = stats::Disk { letter: 'D', total: 500 << 30, free: 60 << 30, ..Default::default() };
        apply_sample(&mut last, stats::Stats { disks: vec![disk.clone()], ..Default::default() }, true);
        apply_sample(&mut last, stats::Stats { cpu: 0.5, ..Default::default() }, false);
        assert_eq!(last.disks, [disk]);
        assert_eq!(last.cpu, 0.5);
        apply_sample(&mut last, stats::Stats::default(), true);
        assert!(last.disks.is_empty());
    }

    #[test]
    fn settings_resume_only_on_an_available_bar_without_replacing_newer_panels() {
        let back = SettingsPlace { page: Page::Look, group: 2, monitor: 2, scroll: 320.0, turn: 8 };
        assert_eq!(back.destination(&[1, 2], false, &[]), Some(2));
        assert_eq!(back.destination(&[1, 3], false, &[1]), Some(3));
        assert_eq!(back.destination(&[], false, &[]), None);
        assert_eq!(back.destination(&[1, 2], false, &[2]), None);
        assert_eq!(back.destination(&[1, 2], true, &[]), None);
        let mut shown = Shown::default();
        assert!(back.still_current(8, &shown));
        assert!(!back.still_current(9, &shown));
        shown.panel = Some(Panel { what: What::Start, monitor: 1, from: Rect::default() });
        assert!(!back.still_current(8, &shown));
        shown.menu = shown.panel.take();
        assert!(!back.still_current(8, &shown));
        shown.menu = None;
        let settings = Panel { what: What::Settings(Page::Look), monitor: 2, from: Rect::default() };
        shown.panel = Some(settings.clone());
        shown.park_settings();
        assert_eq!(shown.settings(), Some(&settings));
        assert!(!back.still_current(8, &shown));
        shown.panel = Some(Panel { what: What::Start, monitor: 1, from: Rect::default() });
        shown.park_settings();
        assert_eq!(shown.restore_settings(), None);
        shown.menu = shown.panel.take();
        assert_eq!(shown.restore_settings(), None);
        shown.menu = None;
        assert_eq!(shown.restore_settings(), Some(2));
        assert_eq!(shown.panel.take(), Some(settings));
        assert_eq!(shown.restore_settings(), None);
    }

    #[test]
    fn settings_file_dialog_returns_on_cancel_and_after_the_result() {
        let (link, rx) = Link::new(0);
        let place = SettingsPlace { page: Page::General, group: 0, monitor: 1, scroll: 128.0, turn: 3 };
        let dialog = |back| jobs::FileDialog { link: link.clone(), back };
        dialog(Some(place)).finish(None);
        assert!(matches!(rx.try_recv(), Ok(Msg::FileClosed(p)) if p.page == place.page && p.scroll == place.scroll));
        dialog(Some(place)).finish(Some(Msg::Loaded(None)));
        assert!(matches!(rx.try_recv(), Ok(Msg::Loaded(None))));
        assert!(matches!(rx.try_recv(), Ok(Msg::FileClosed(_))));
        dialog(None).finish(None);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn adjacent_screens_do_not_share_a_corner() {
        let left = util::Monitor { id: 1, name: String::new(), x: -1920, y: -200, w: 1920, h: 1080, scale: 1.5, primary: false };
        let right = util::Monitor { id: 2, x: 0, scale: 1.0, ..left.clone() };
        for (p, index) in [((-1920, -200), 0), ((-1, -200), 1), ((-1920, 879), 2), ((-1, 879), 3)] {
            assert_eq!(corner_at(&left, p, 4), Some(index));
            assert_eq!(corner_at(&right, p, 4), None);
        }
        assert_eq!(corner_at(&left, (0, 879), 4), None);
        assert_eq!(corner_at(&right, (0, 879), 4), Some(2));
        assert_eq!(corner_at(&left, (-6, 874), 4), Some(3));
        assert_eq!(corner_at(&left, (-7, 874), 4), None);
        assert_eq!(corner_at(&left, (-7, 874), 12), Some(3));
        assert_eq!(corner_at(&left, (-1, 880), 4), None);
    }

    #[test]
    fn native_edge_releases_the_desktop_when_any_screen_needs_it() {
        let mut st = crate::ui::tests::state();
        let mut toggle = BarToggle::default();
        st.displays = [(1, "desk"), (2, "side")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.bars = vec![1, 2];
        st.cfg.bar.all_screens = true;
        st.cfg.bar.hide = Hide::Never;
        st.cfg.bar.edge = Edge::Bottom;
        assert!(!toggle.native_edge(&st, true));
        st.cfg.bar.native_edge = true;
        assert!(toggle.native_edge(&st, true));
        assert!(!toggle.native_edge(&st, false));
        toggle.hidden.push(1);
        assert!(!toggle.native_edge(&st, true));
        toggle.hidden.clear();
        st.cfg.bar.on_screen("side", |s| s.edge = Some(Edge::Top));
        assert!(!toggle.native_edge(&st, true));
        st.cfg.bar.on_screen("side", |s| {
            s.edge = None;
            s.hide = Some(Hide::Covered);
        });
        assert!(!toggle.native_edge(&st, true));
        st.cfg.bar.screens.clear();
        st.bars.pop();
        assert!(!toggle.native_edge(&st, true));
        st.displays.pop();
        assert!(toggle.native_edge(&st, true));
    }
    #[test]
    fn split_bars_can_keep_explorers_edge_only_with_a_bottom_row_on_every_screen() {
        let mut st = crate::ui::tests::state();
        let mut toggle = BarToggle::default();
        st.displays = [(1, "desk"), (2, "side")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.bars = vec![1, 2];
        st.cfg.bar.all_screens = true;
        st.cfg.bar.native_edge = true;
        st.cfg.bar.hide = Hide::Always;
        st.cfg.bar.order = vec![Island::Apps, Island::Status];
        st.cfg.bar.split = true;
        for classic in [false, true] {
            st.cfg.bar.classic_split = classic;
            assert!(toggle.native_edge(&st, true));
            assert!(!toggle.native_edge(&st, false));
            toggle.hidden.push(2);
            assert!(!toggle.native_edge(&st, true));
            toggle.hidden.clear();
            st.cfg.bar.on_screen("side", |s| s.without = vec![Island::Apps]);
            assert!(!toggle.native_edge(&st, true));
            st.cfg.bar.on_screen("side", |s| s.without = vec![Island::Status]);
            assert!(toggle.native_edge(&st, true));
            st.cfg.bar.screens.clear();
        }
        st.cfg.bar.split = false;
        assert!(!toggle.native_edge(&st, true));
    }
    #[test]
    fn fullscreen_edge_needs_a_fresh_visit_without_a_drag() {
        let start = Instant::now();
        let mut state = FullscreenEdge::default();
        let mut sample = |id, drag, ms| state.visit(id, drag, start + Duration::from_millis(ms));
        assert_eq!(sample(Some(1), false, 500), None, "cursor already parked when full screen started");
        sample(None, false, 600);
        sample(Some(1), false, 700);
        sample(Some(1), true, 900);
        assert_eq!(sample(Some(1), false, 1500), None);
        sample(None, false, 1600);
        sample(Some(1), false, 1700);
        assert_eq!(sample(Some(2), false, 2100), None);
        assert_eq!(sample(Some(2), false, 2499), None);
        assert_eq!(sample(Some(2), false, 2500), Some(2));
        assert_eq!(sample(Some(2), false, 3100), None);
    }
    #[test]
    fn fullscreen_edge_follows_the_bar_on_a_scaled_screen() {
        let m = util::Monitor { id: 1, name: String::new(), x: -1920, y: -200, w: 1920, h: 1080, scale: 1.5, primary: false };
        assert!(on_fullscreen_edge(&m, Edge::Top, (-1920, -198)));
        assert!(!on_fullscreen_edge(&m, Edge::Top, (-1920, -197)));
        assert!(on_fullscreen_edge(&m, Edge::Bottom, (-1, 877)));
        assert!(!on_fullscreen_edge(&m, Edge::Bottom, (-1, 880)));
        assert!(!on_fullscreen_edge(&m, Edge::Bottom, (0, 879)));
    }
    #[test]
    fn corner_dwell_restarts_between_screens_and_latches_after_a_drag() {
        let start = Instant::now();
        let mut state = None;
        let mut fire = |monitor, ms, blocked| CornerVisit::fire(&mut state, (monitor, 3, HotAction::Desktop), start + Duration::from_millis(ms), 500, blocked);
        assert!(!fire(1, 0, false));
        assert!(!fire(2, 490, false));
        assert!(!fire(2, 989, false));
        assert!(fire(2, 990, false));
        assert!(!fire(2, 2000, false));
        assert!(!fire(1, 2100, true));
        assert!(!fire(1, 2800, false));
    }

    #[test]
    fn open_meters_stop_when_the_display_sleeps_and_restart_with_two_samples() {
        for panel in [What::Meters, What::Processes, What::Widget(Island::Cpu), What::Widget(Island::Memory), What::Widget(Island::Disk)] {
            let delay = |visible, looks| measure_every(false, reading_meter(visible, Some(&panel)), false, looks);
            assert_eq!(delay(false, 12), None);
            assert_eq!([0, 1, 2].map(|n| delay(true, n)), [Some(0), Some(250), Some(1000)]);
        }
        assert!(!reading_meter(true, Some(&What::Widget(Island::Ai))));
        assert_eq!(ranking(Some(&What::Widget(Island::Cpu))), Some(stats::By::Cpu));
        assert_eq!(ranking(Some(&What::Meters)), None);
        assert_eq!(ranking(live_meter(Some(&What::Processes), false)), Some(stats::By::Memory));
        assert_eq!(ranking(live_meter(Some(&What::Processes), true)), None);
        assert_eq!(ranking(live_meter(Some(&What::Widget(Island::Cpu)), true)), Some(stats::By::Cpu));
    }

    #[test]
    fn a_bar_next_to_a_game_is_still_measured() {
        assert_eq!(measure_every(true, false, true, 30), Some(5000));
        assert_eq!(measure_every(true, false, false, 30), Some(2000));
        assert_eq!(measure_every(false, true, true, 30), Some(1000));
        assert_eq!(measure_every(false, false, true, 30), None);
    }
    /// Such as when Win brings the bar back over a game.
    #[test]
    fn old_numbers_are_replaced_at_once() {
        assert_eq!(measure_every(true, false, true, 0), Some(0));
        assert_eq!(measure_every(true, false, true, 1), Some(250));
        assert_eq!(measure_every(true, false, true, 2), Some(5000));
    }

    #[test]
    fn every_screen_has_its_own_wallpaper() {
        let picture = |c: u8| os::image::Pixels { w: 1, h: 1, bgra: vec![c, c, c, 255] };
        let mut have = HashMap::new();
        assert!(replace_pictures(&mut have, vec![(1, picture(10)), (2, picture(20))]));
        assert_eq!((have[&1].bgra[0], have[&2].bgra[0]), (10, 20));
        assert!(!replace_pictures(&mut have, vec![(1, picture(10)), (2, picture(20))]), "nothing to draw again");
        // A slideshow changes one of them, then a screen is unplugged.
        assert!(replace_pictures(&mut have, vec![(1, picture(10)), (2, picture(30))]));
        assert_eq!((have[&1].bgra[0], have[&2].bgra[0]), (10, 30));
        assert!(replace_pictures(&mut have, vec![(1, picture(10))]) && !have.contains_key(&2));
    }

    #[test]
    fn a_game_behind_the_desktop_covers_nothing() {
        let win = |hwnd, minimized| wins::Win { hwnd, title: String::new(), aumid: String::new(), exe: String::new(), pid: 1, topmost: false, minimized, monitor: 1 };
        let all = [win(1, true), win(2, false), win(3, false)];
        let seen = |behind: &[isize]| in_sight(&all, behind).map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!((seen(&[]), seen(&[2])), (vec![2, 3], vec![3]));
        let maximised = |behind: &[isize]| above_desktop(&all, behind).any(|w| w.hwnd == 2);
        assert!(maximised(&[]));
        assert!(!maximised(&[2]), "Win+D leaves no visible maximised window to colour the bar");
    }

    #[test]
    fn step_aside_survives_native_start_menu_until_focus_leaves() {
        // Enter game mode when a fullscreen game covers a screen.
        assert!(step_aside_game(true, false, true, true, false));
        // Native Start opens over a borderless fullscreen game (still covered) -> stay stepped aside.
        assert!(step_aside_game(true, true, true, false, true));
        // Native Start opens after an exclusive fullscreen game minimizes (not covered) -> stay stepped aside.
        assert!(step_aside_game(true, true, false, false, true));
        // Focus leaves native Start for the desktop or a regular app -> exit game mode.
        assert!(!step_aside_game(true, true, false, false, false));
        assert!(!step_aside_game(true, true, true, false, false));
        // Native Start opened outside a game (or over a non-game fullscreen video) -> never enter game mode.
        assert!(!step_aside_game(true, false, false, false, true));
        assert!(!step_aside_game(true, false, true, false, true));
        // Disabling the setting exits game mode immediately even while native Start is open.
        assert!(!step_aside_game(false, true, true, true, false));
        assert!(!step_aside_game(false, true, true, false, true));
    }
    #[test]
    fn a_game_has_only_the_screens_it_covers() {
        assert!(taken(&[1], 1) && !taken(&[1], 2));
        assert!(taken(&[], 1) && taken(&[], 2));
    }
    #[test]
    fn stale_levels_after_pause_are_ignored() {
        let live = [0.7, 0.5, 0.9, 0.4, 0.6];
        assert_eq!(active_levels(true, true, live), Some(live));
        assert_eq!(active_levels(false, false, live), None);
        assert_eq!(active_levels(true, false, live), None);
        assert_eq!(active_levels(false, true, live), None);
    }
    fn bat(percent: u8, charging: bool, plugged: bool, saver: bool, minutes: Option<u32>) -> power::Battery {
        power::Battery { percent, charging, plugged, saver, minutes }
    }

    #[test]
    fn maintenance_top_ups_and_wake_do_not_repeat_charge_notices() {
        let ac = |n| Some(bat(n, n < 100, true, false, None));
        let dc = Some(bat(99, false, false, false, None));
        let mut cycle = ChargeCycle::default();
        let full = cycle.update(None, ac(99), ac(100));
        assert_eq!(full.unwrap().change, BatteryChange::Full);
        assert_eq!(cycle.update(full, ac(100), ac(100)), full);
        assert!(cycle.update(full, ac(100), ac(99)).is_none());
        assert!(cycle.update(None, ac(99), None).is_none());
        assert!(cycle.update(None, ac(99), ac(100)).is_none());
        assert_eq!(cycle.update(None, ac(100), dc).unwrap().change, BatteryChange::Unplugged);
        assert_eq!(cycle.update(None, dc, ac(99)).unwrap().change, BatteryChange::Plugged);
        assert_eq!(cycle.update(None, ac(99), ac(100)), full);
        let t = Instant::now();
        assert!(!cycle.quiet_after_wake(t));
        cycle.resumed = Some(t);
        assert!(cycle.quiet_after_wake(t + Duration::from_millis(3999)));
        assert!(!cycle.quiet_after_wake(t + Duration::from_secs(4)));
    }

    #[test]
    fn battery_news_tracks_crossings_not_every_percentage_point() {
        use BatteryChange::*;
        let dc = |n| Some(bat(n, false, false, false, None));
        let ac = |n| Some(bat(n, n < 100, true, false, None));
        let saver = Some(bat(70, false, false, true, None));
        let change = |a, b| BatteryNews::updated(None, a, b).map(|n| n.change);
        assert_eq!(change(None, dc(6)), None);
        assert_eq!(change(dc(55), None), None);
        assert_eq!(change(dc(71), dc(70)), None);
        assert_eq!(change(dc(70), ac(70)), Some(Plugged));
        assert_eq!(change(ac(70), dc(70)), Some(Unplugged));
        assert_eq!(change(dc(70), saver), Some(Saver(true)));
        assert_eq!(change(saver, dc(70)), Some(Saver(false)));
        assert_eq!(change(ac(99), ac(100)), Some(Full));
        assert_eq!(change(dc(21), dc(20)), Some(Low));
        assert_eq!(change(dc(18), dc(17)), None);
        assert_eq!(change(dc(11), dc(10)), Some(Critical));
        assert_eq!(change(dc(9), dc(11)), None);
        assert_eq!(change(ac(8), dc(8)), Some(Critical));
    }
    #[test]
    fn only_low_battery_waits_and_only_while_it_still_matters() {
        let t = Instant::now();
        let ac = Some(bat(19, true, true, false, None));
        let low = Some(bat(19, false, false, false, None));
        let saver = Some(bat(19, false, false, true, None));
        let plug = BatteryNews::updated(None, low, ac).unwrap();
        assert_eq!(plug.present(t, None, 0), None);
        let bar = Some(BatterySpot::Status(1));
        let pill = Some(BatterySpot::Pill(1));
        let quick = plug.present(t, bar, 0).unwrap();
        assert_eq!(quick.present(t + Duration::from_millis(2500), bar, 0), None);
        for seconds in [4, 6, 10, 20] {
            let end = t + Duration::from_secs(seconds.into());
            let shown = plug.present(t, pill, seconds).unwrap();
            assert_eq!(shown.shown, Some((BatterySpot::Pill(1), end)));
            assert_eq!(shown.present(end, bar, seconds), None);
        }
        let pending = BatteryNews::updated(None, ac, low).unwrap();
        assert_eq!(pending.present(t, None, 0), Some(pending));
        assert_eq!(BatteryNews::updated(Some(pending), low, ac), Some(plug));
        assert_eq!(BatteryNews::updated(Some(pending), low, saver), Some(pending));
        assert_eq!(BatteryNews::updated(Some(pending), low, None), None);
        let wake = t + Duration::from_secs(45);
        let shown = pending.present(wake, pill, 0).unwrap();
        assert_eq!(shown.present(wake + Duration::from_secs(5), bar, 0).unwrap().shown, Some((BatterySpot::Status(1), wake + Duration::from_secs(6))));
        assert_eq!(shown.present(wake + Duration::from_secs(6), pill, 0), None);
    }

    #[test]
    fn power_source_changed_tracks_ac_saver_and_presence() {
        let dc = Some(bat(80, false, false, false, Some(240)));
        let ac = Some(bat(80, false, true, false, Some(240)));
        assert!(power_source_changed(dc, ac));
        assert!(power_source_changed(ac, dc));

        let dc_saver = Some(bat(80, false, false, true, Some(240)));
        assert!(power_source_changed(dc, dc_saver));
        assert!(power_source_changed(dc_saver, dc));

        assert!(power_source_changed(None, dc));
        assert!(power_source_changed(dc, None));
    }

    #[test]
    fn power_source_changed_ignores_level_charging_or_none() {
        let base = Some(bat(80, false, false, false, Some(240)));
        assert!(!power_source_changed(base, Some(bat(79, false, false, false, Some(240)))));
        assert!(!power_source_changed(base, Some(bat(80, false, false, false, Some(230)))));
        assert!(!power_source_changed(base, Some(bat(80, true, false, false, Some(240)))));
        assert!(!power_source_changed(base, Some(bat(81, true, false, false, None))));
        assert!(!power_source_changed(None, None));
    }
}
