//! Everything the interface can show, and everything it can ask for.
use crate::ui::Badge;
use smooth_compose::Bitmap;
use smooth_core::agents::{Agent, Phase, SessionId};
use smooth_core::color::{Color, Contrast, Palette};
use smooth_core::config::SoundPreset;
use smooth_core::config::{Agents, Animations, AppsOn, AtRest, Border, Config, Corner, DateShows, Hide, Island, PreviewOrder, Previews, Profile, Saving, Several, Tool, TrayDrop};
use smooth_core::date::{countdown, Date};
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Town, Weather};
use smooth_core::folders;
use smooth_core::habits::Habits;
use smooth_core::i18n::tr;
use smooth_core::ics::{Event, Holiday};
use smooth_core::jumps::Group;
use smooth_core::lyrics::{self, Line};
use smooth_core::release::{Release, Version};
use smooth_core::start::{Folder, StartPins, Tile};
use smooth_core::stash::{Sort, Stash};
use smooth_core::store::{FocusRounds, OwnEvent, ScreenTime, Todo};
use smooth_core::tasks::{Aside, Task};
use smooth_core::usage::Plan;
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Island(Island),
    Home,
    /// The music card of Home on its own.
    Player,
    /// The whole month, which the clock can open.
    Calendar,
    Start,
    Run,
    StartFolder(u32),
    /// The apps in a folder of the bar.
    BarFolder(u32),
    Code,
    /// What was copied, to choose from.
    Clips,
    /// The screenshot that was just taken.
    Shot,
    /// A new version, and what is new in it.
    Update,
    Switcher,
    Quick(Quick),
    Widget(Island),
    Meters,
    Processes,
    Weather,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Menu(Menu),
    Tip(String),
    /// Passive full-screen feedback, on the same click-through layer as tips.
    Level {
        light: bool,
    },
    /// A notification on a card in a corner of the screen.
    Note,
    Settings(Page),
    Welcome(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Displays,
    Tray,
    Wifi,
    Bluetooth,
    Vpn,
    Sound,
    Power,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    Timers,
    App(String),
    /// An app with an icon for each window, and this one.
    One(String, isize),
    PinTo(String),
    StartApp(String),
    StartFolder(u32),
    StartSections(Tile),
    BarFolder(u32),
    HiddenApps,
    /// The letters all apps begin with.
    Letters,
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    File(String),
    Bar,
    BarIsland(Island),
    KeepVisible(Option<String>),
    Notice(String),
    /// The tools of Windows, as under Win+X.
    System,
    Power,
    /// Only an explicit U in the system menu enables power access keys.
    PowerKeys,
    /// The languages to choose from.
    Language,
    /// The typefaces to choose from.
    Fonts,
    HotCorner(Option<String>, usize),
    /// The screens to change the settings for.
    Screens,
    AlertScreen,
    /// The ways to show the date.
    Date,
    WorldClock(usize),
    /// The layouts of the keyboard to choose from.
    Keyboard,
    /// What the pill can show at rest.
    AtRest,
    /// What the web is searched with.
    Engine,
    FileOrder,
    StartAt,
    StartSize,
    PreviewOrder,
    OutputRule,
    /// The drives the disk island can be about.
    Drive,
    /// The network adapters to measure.
    Adapter,
    GraphicsCard,
    StyleIsland,
    Meters,
    AiDetail,
    Route(String),
    ConfirmRoute(String, String),
    RecycleBin,
    /// The question before a page of the settings starts over, or with About all of them.
    Reset(Page),
    Stash(u64),
    /// A program that may have nothing but its icon in the notification area.
    Tray(Option<(os::tray::IconId, os::stats::TaskTarget)>, String),
    /// The virtual desktops.
    Desktops,
    /// One from the list of those that take the most, and the question before it is ended. The list may look different by then.
    Program(os::stats::Process),
    End(os::stats::Process),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Bar,
    /// What the islands are and show.
    Islands,
    /// Their icons on the bar, their windows and the switching between them.
    Apps,
    Home,
    Quick,
    Search,
    Alerts,
    Keys,
    Ai,
    Feeds,
    Privacy,
    About,
}
impl Page {
    pub const ALL: [Page; 14] =
        [Page::General, Page::Look, Page::Bar, Page::Islands, Page::Apps, Page::Home, Page::Quick, Page::Search, Page::Alerts, Page::Keys, Page::Ai, Page::Feeds, Page::Privacy, Page::About];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stash,
    Todo,
    Notes,
    /// The words of the song.
    Lyrics,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    PresetName,
    PresetVolume,
    Search,
    Run,
    FolderName,
    AppName,
    SectionName,
    Todo,
    TodoEdit,
    Agenda,
    Timer,
    WifiPassword,
    Town,
    Github,
    Calendar,
    /// A file or address with limits.
    Limits,
    LimitOpen,
    Name,
    /// What the pill says at rest.
    Words,
    Accent,
    BorderColour,
    ShadowColour,
    LyricColour,
    /// The address of a search engine of one's own.
    Engine,
    Filter,
    /// The search in what was copied.
    Clips,
    Emoji,
    /// The search in the settings.
    Find,
    /// An independent query in the typeface menu.
    Font,
    Shortcut,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    Brightness(isize),
    /// A named display always stays independent of the master slider.
    Display(isize),
    App(String),
    Seek(u64),
    Tint,
    IslandGap,
    BorderWidth,
    Colour,
    BarShadow,
    HoverStrength,
    KeptOpacity,
    PreviewDelay,
    PreviewSize,
    ScreenSize(String),
    HideDelay(Option<String>),
    ShowDelay(Option<String>),
    Shadows,
    ShadowSize,
    ShadowOffset,
    LyricOffset,
    StartY,
    StartHeight,
    Corners,
    IconSize,
    BarText,
    IconSpacing,
    Growth,
    Recent,
    Distance,
    StripGap,
    Size,
}

impl Slide {
    pub fn changes_display(&self, monitor: isize, linked: bool) -> bool {
        match self {
            Self::Brightness(m) => linked || *m == monitor,
            Self::Display(m) => *m == monitor,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    Hibernate,
    SignOut,
    Restart,
    ShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// Which programs of Claude tell its limits. Claude Code has to be connected; the app is read as well then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Claude {
    Off,
    App,
    Code,
}

impl Act {
    /// The app that an icon stands for.
    pub fn app(&self) -> Option<&String> {
        match self {
            Act::App(id) | Act::One(id, _) => Some(id),
            _ => None,
        }
    }
    /// What a button of the bar is in the arrangement: an app, or a folder with its key.
    pub fn button(&self) -> Option<String> {
        match self {
            Act::Toggle(What::BarFolder(id)) => Some(folders::key(*id)),
            _ => self.app().cloned(),
        }
    }
}

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    None,
    Open(What),
    Configure(Island),
    OpenSettingsGroup(Page, usize),
    SettingsPage(Page),
    SettingsGroup(usize),
    Toggle(What),
    Close,
    App(String),
    /// Go to that second of the song.
    Seek(u64, f64),
    /// The window of that app with the song that plays.
    MusicSource,
    Playing(String),
    /// One window of an app that has an icon for each.
    One(String, isize),
    Windows(String),
    Launch(String),
    Admin(String),
    /// Something the app itself offers in its menu: a program and what it is given.
    Jump(String, String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    MovePin(String, isize, isize),
    StartPin(String, bool),
    StartTile(Tile),
    RenameApp(String),
    CancelAppName,
    ResetName(String),
    ShortcutProperties(String),
    EditSection(u32),
    CancelSection,
    ShiftSection(u32, isize),
    RemoveSection(u32),
    PlaceSection(Tile, u32),
    EditFolder(u32),
    Ungroup(u32),
    /// Put an app into a folder, or into a new one together with another.
    Group(String, Tile),
    /// Take over what is pinned in the Start menu of Windows.
    TakePins,
    /// Open or close a folder in the list of all apps.
    AppFolder(String),
    /// Go to a letter in all apps.
    Letter(char),
    MoveOut(u32, String),
    /// The same for the folders of the bar: put an app into one or together with another, take it out again, give the
    /// folder a name, take it apart.
    BarGroup(String, Tile),
    BarOut(String),
    NameBarFolder(u32),
    BarUngroup(u32),
    Uninstall(String),
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    CloseApp(String),
    EndTask(String, os::stats::TaskTarget, bool),
    EndProcess(os::tray::IconId, os::stats::TaskTarget),
    EndProgram(os::stats::Process),
    SwitchProgram(os::stats::Process),
    ProgramTray(os::stats::Process, os::tray::IconId),
    PauseProcesses,
    ProcessFilter(bool),
    SortProcesses(ProcessSort),
    Window(isize),
    ShowDesktop,
    ToggleDesktopIcons,
    /// Go to that virtual desktop, or look at the windows of all of them when it is on show already.
    Desktop(usize),
    NewDesktop,
    CloseDesktop,
    TaskView,
    SearchButton,
    SwitchWindows,
    TouchKeyboard,
    EmptyRecycleBin,
    /// Let go of the drive with that number, so that it can be pulled out.
    Eject(u32),
    CloseWindow(isize),
    Minimize(isize, u32),
    Topmost(isize, u32, bool),
    PreviewPage(usize),
    Media(os::media::Cmd),
    RetryLyrics,
    Timer(i64),
    Focus,
    TimerPause,
    TimerStop,
    RestartTimer,
    ClearTimers,
    ChooseTimerSound,
    PreviewTimerSound,
    Stopwatch,
    /// Go on for five more minutes with what is over.
    Snooze,
    /// Go to a video call.
    Join(String),
    Tab(Tab),
    /// Change the settings for this screen, or for all.
    Only(Option<String>),
    /// Copy it and put it where the user was writing.
    Paste(u64),
    PastePicks,
    CopyPicks,
    ClearPicks,
    StashCopy(u64),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    WindowsClips,
    /// Copy the words in a picture.
    Words(String),
    ReadQr(u64),
    QrBack,
    QrCopy,
    QrOpen,
    /// Look at what is selected in the list with all the room there is, or go back to the list.
    Peek,
    Sort(Sort),
    EmojiGroup(usize),
    InsertEmoji(usize),
    /// Draw on a picture.
    Edit(String),
    TodoDone(usize),
    TodoDelete(usize),
    ReadTodo(Option<usize>),
    EditTodo(bool),
    CopyTodo,
    NoteOpen(u64),
    PreviewNotice,
    EndPreview,
    ReadNote(Option<u64>),
    CopyNote(u64),
    /// Show a thread of T3 Code.
    Agent(String),
    LocalSession(SessionId),
    CloseSessionNotice(SessionId),
    ReadSession(SessionId),
    ReadSessions(Vec<SessionId>),
    CopySession(SessionId),
    OpenSessions,
    NoteDismiss(u64),
    NotesDismiss(Vec<u64>),
    /// Show all notifications of a sender, or only the newest again.
    Unfold(String),
    NotesClear,
    UnfoldAll(bool),
    CopyCode,
    Day(Date),
    Year(i32),
    Forecast(usize),
    Month,
    EventDelete(usize),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    Result(usize),
    Session(Session),
    Wifi(bool),
    RefreshWifi,
    RefreshBluetooth,
    Bluetooth(bool),
    Airplane(bool),
    Hotspot(bool),
    /// Connect a VPN, or let it go.
    Vpn(String, bool),
    Night(bool),
    /// Windows and the apps, not our own theme.
    AllDark(bool),
    /// Connect a paired device, or let it go.
    Device(u128, bool),
    AskUnpair(Option<u128>),
    Unpair(u128),
    Connect(String, bool),
    /// Shows what can be done with a saved or connected network.
    Network(String),
    Disconnect(String, String),
    /// Shows the password that is being typed, or hides it again.
    ShowPassword,
    /// Asks whether to forget this network, or stops asking.
    AskForget(Option<String>),
    Forget(String),
    Output(String),
    NewPreset,
    CancelPreset,
    PresetMute,
    UsePreset(String),
    AskPresetRemoval(Option<String>),
    RemovePreset(String),
    RestoreOutput(Instant),
    Mixer,
    Mute,
    MuteApp(String, bool),
    /// Mute all microphones, or none.
    Quiet(bool),
    /// Type with this layout.
    Keyboard(smooth_core::keyboard::Choice),
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    RefreshTray,
    TrayHideTarget,
    TrayMenu(usize),
    AppTrayMenu(String, os::tray::IconId),
    Wallpaper(String),
    WallpaperPage(usize),
    ChooseWallpaperFolder,
    ResetWallpaperFolder,
    ImportWallpaper,
    ScreenDay(i64),
    RunDialog,
    EarlierRun,
    ForgetRun,
    ClearRuns,
    /// As administrator?
    Terminal(bool),
    Url(String),
    Reveal(String),
    /// Take a file off the list of those opened last. The file itself stays.
    Unlist(String),
    Copy(String),
    Town(Town),
    CalendarColour(&'static str),
    RefreshCalendars,
    Set(Change),
    Autostart(bool),
    /// Copy this program to the user's programs and go on from there.
    Install,
    /// Write the settings into a file of the user's choice, or take them from one.
    ChooseTool(Tool),
    ChooseClipboardExclusion,
    KeepSettings,
    LoadSettings,
    Claude(Claude),
    RefreshLimits,
    RefreshFonts,
    StyleIsland(Island),
    MagpiePanel,
    EditLimit(Option<String>),
    OpenLimit(String),
    MagpieRoutes,
    ApplyRoute(String, String),
    Usage,
    ResetTraffic,
    Period(usize),
    FoldPlans(String),
    Trend(u64, bool),
    /// Ask for a new version now.
    LookForUpdate,
    Update,
    ColorPicker,
    Quit,
    RestartExplorer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    Task(Task),
    File(String),
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
    pub fallback: bool,
}

/// Most recent first, whether read from disk or updated after a new countdown.
pub fn timer_history(durations: impl IntoIterator<Item = i64>) -> Vec<i64> {
    let mut recent = Vec::new();
    for secs in durations {
        if (1..=86_400).contains(&secs) && !recent.contains(&secs) {
            recent.push(secs);
            if recent.len() == 6 {
                break;
            }
        }
    }
    recent
}

#[derive(Clone, Debug)]
pub struct Timer {
    /// In seconds; 0 for a stopwatch.
    pub total: i64,
    /// When it ends, or for a stopwatch when it began.
    pub ends: Instant,
    /// Time already clocked before this stopwatch run, possibly before Windows restarted.
    pub elapsed: Duration,
    pub paused: Option<Duration>,
    pub focus: bool,
    pub rounds: Option<FocusRounds>,
    pub single_break: bool,
}
impl Timer {
    pub fn finished_break(&self) -> bool {
        !self.focus && self.total > 0 && self.rounds.map_or(self.single_break, |r| r.round == r.count)
    }
    pub fn round_label(&self) -> Option<String> {
        let r = self.rounds?;
        let phase = if self.paused.is_some() {
            tr("Paused")
        } else if self.focus {
            tr("Focus")
        } else {
            tr("Break")
        };
        Some(format!("{}/{} · {}", r.round, r.count, phase))
    }
    pub fn focus(home: &smooth_core::config::Home) -> Timer {
        let work = home.focus_minutes * 60;
        let rounds = (home.focus_rounds > 1).then_some(FocusRounds { round: 1, count: home.focus_rounds, work, rest: home.break_minutes * 60 });
        Timer { rounds, ..Self::new(work, true) }
    }
    pub fn next(&self, break_minutes: i64) -> Option<Timer> {
        if let Some(plan) = self.rounds {
            let (rounds, focus, seconds) = plan.next(self.focus)?;
            return Some(Timer { rounds: Some(rounds), ..Self::new(seconds, focus) });
        }
        (self.focus && break_minutes > 0).then(|| Timer { single_break: true, ..Self::new(break_minutes * 60, false) })
    }
    pub fn new(secs: i64, focus: bool) -> Timer {
        Timer { total: secs, ends: Instant::now() + Duration::from_secs(secs.max(1) as u64), paused: None, elapsed: Duration::ZERO, focus, rounds: None, single_break: false }
    }
    /// A stopwatch that has been going for so long.
    pub fn up(gone: Duration) -> Timer {
        Timer { total: 0, ends: Instant::now(), elapsed: gone, paused: None, focus: false, rounds: None, single_break: false }
    }
    pub fn restart(&mut self) {
        let paused = self.paused.is_some();
        *self = if self.counts_up() { Self::up(Duration::ZERO) } else { Timer { rounds: self.rounds, single_break: self.single_break, ..Self::new(self.total, self.focus) } };
        if paused {
            self.paused = Some(Duration::from_secs(self.total as u64));
        }
    }
    pub fn snapshot(&self, at: i64, pause: bool) -> smooth_core::store::KeptTimer {
        smooth_core::store::KeptTimer {
            total: self.total,
            left: self.left().as_millis() as i64,
            at,
            paused: pause || self.paused.is_some(),
            focus: self.focus,
            rounds: self.rounds,
            single_break: self.single_break,
        }
    }
    pub fn counts_up(&self) -> bool {
        self.total == 0
    }
    /// What is left, or what has passed on a stopwatch.
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| if self.counts_up() { self.elapsed + self.ends.elapsed() } else { self.ends.saturating_duration_since(Instant::now()) })
    }
    pub fn over(&self) -> bool {
        !self.counts_up() && self.paused.is_none() && self.left().is_zero()
    }
    /// The time to show, and how much of the ring is full.
    pub fn shown(&self) -> (String, f32) {
        let left = self.left().as_secs_f32();
        if self.counts_up() {
            (countdown(left as i64), left % 60.0 / 60.0)
        } else {
            (countdown(left.ceil() as i64), left / self.total as f32)
        }
    }
    pub fn go_on(&mut self) {
        if let Some(t) = self.paused.take() {
            if self.counts_up() {
                *self = Timer::up(t);
            } else {
                self.ends = Instant::now() + t;
            }
        }
    }
}

/// Something the pill says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub note: os::notify::Note,
    pub until: Instant,
    held_since: Option<Instant>,
    /// Where a click leads.
    pub to: To,
}
impl Toast {
    pub fn new(note: os::notify::Note, until: Instant, to: To) -> Self {
        Self { note, until, to, held_since: None }
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.held_since.is_none().then_some(self.until)
    }
    pub fn active(&self, now: Instant) -> bool {
        self.held_since.is_some() || self.until > now
    }
    /// Only leaving a held notification needs a new appointment.
    pub fn hold(&mut self, pointing: bool, now: Instant) -> Option<Instant> {
        match (pointing, self.held_since) {
            (true, None) if self.until > now => self.held_since = Some(now),
            (false, Some(start)) => {
                self.held_since = None;
                self.until += now.saturating_duration_since(start);
                return Some(self.until);
            }
            _ => {}
        }
        None
    }
    pub fn local(session: &smooth_core::agents::Session, seconds: u32, now: i64) -> Self {
        let e = &session.event;
        let note = os::notify::Note {
            id: 0,
            app: smooth_core::i18n::tr("Local AI sessions").into(),
            aumid: String::new(),
            title: crate::views::bar::doing(e.status).into(),
            body: e.heading(),
            at: now,
            face: None,
            link: None,
            source: None,
            tray: None,
            asks: false,
        };
        Self::new(note, Instant::now() + Duration::from_secs(seconds.into()), To::LocalSession(session.id))
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// A local sample shown on request, never added to notification history.
    Preview,
    /// Whoever sent it.
    Sender,
    /// A thread of T3 Code.
    Thread(String),
    DeviceBattery,
    LocalSession(SessionId),
    /// A file that was downloaded.
    File(String),
    Update,
    /// A timer that is over; whether it was one to focus.
    Timer(bool, Option<FocusRounds>),
    BreakDone,
    /// Something in the calendar, with the address if it is a video call.
    Event(Option<String>),
}

/// What is known about new versions.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The newest one, which may be the one that is running.
    pub release: Option<Release>,
    pub stage: Stage,
    /// When GitHub answered last, in local time.
    pub looked: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Rest,
    Looking,
    Fetching(f32),
    /// In place; this copy is about to end.
    Ready,
    Failed(String),
}
impl Update {
    /// A version newer than this one.
    pub fn newer(&self) -> Option<&Release> {
        self.release.as_ref().filter(|r| r.version > Version::own())
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Fetching(_) | Stage::Ready)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// Only the open panel owns the result; a late answer cannot replace another image.
pub struct QrScan {
    pub source: u64,
    pub turn: u64,
    pub result: Option<smooth_core::qr::Scan>,
    pub copied: Option<bool>,
}
impl QrScan {
    pub fn text(&self) -> Option<&str> {
        match &self.result {
            Some(smooth_core::qr::Scan::Text(t)) => Some(t),
            _ => None,
        }
    }
    pub fn web(&self) -> Option<&str> {
        self.result.as_ref()?.web()
    }
    pub fn message(&self) -> &'static str {
        use smooth_core::qr::Scan;
        match &self.result {
            None => tr("Reading QR code…"),
            Some(Scan::Missing) => tr("No QR code found"),
            Some(Scan::Hidden) => tr("Private code hidden"),
            Some(Scan::Unreadable) => tr("Windows could not read this picture"),
            Some(Scan::Text(_)) => "",
        }
    }
    pub fn copy_label(&self) -> &'static str {
        match self.copied {
            Some(true) => tr("Copied"),
            Some(false) => tr("That did not work"),
            None => tr("Copy"),
        }
    }
}

/// A screenshot the pill has on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// The pill of one screen is pointed at while it shows music, and has keys for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keys {
    pub monitor: isize,
    /// How wide it was. It stays that way, or the keys would run away from the pointer with the next song.
    pub width: f32,
    /// Paused with them: the music stays, whatever else there is to show, so that it can go on.
    pub hold: bool,
}

/// A short burst of wheel input belongs to one player on one display.
#[derive(Clone, Copy)]
pub struct PlayerWheel {
    gesture: Instant,
    revision: u64,
    monitor: isize,
    remainder: i32,
    pub until: Instant,
    /// Pending, unavailable, or the confirmed session volume.
    level: Option<Option<f32>>,
}

/// Something small that has just changed: a sign, what it is, and how it is now.
#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    pub glyph: char,
    pub what: String,
    pub how: &'static str,
    pub until: Instant,
    pub restore: Option<os::audio::Restore>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryChange {
    Plugged,
    Unplugged,
    Full,
    Low,
    Critical,
    Saver(bool),
}

impl BatteryChange {
    pub fn low(self) -> bool {
        matches!(self, Self::Low | Self::Critical)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Plugged => tr("Plugged in"),
            Self::Unplugged => tr("On battery"),
            Self::Full => tr("Battery full"),
            Self::Low => tr("Low battery"),
            Self::Critical => tr("Very low battery"),
            Self::Saver(true) => tr("Battery saver on"),
            Self::Saver(false) => tr("Battery saver off"),
        }
    }
    fn warning(b: os::power::Battery) -> Option<Self> {
        if b.plugged {
            None
        } else if b.percent <= 10 {
            Some(Self::Critical)
        } else if b.percent <= smooth_core::config::Status::LOW {
            Some(Self::Low)
        } else {
            None
        }
    }
    fn between(before: os::power::Battery, after: os::power::Battery) -> Option<Self> {
        if let Some(next) = Self::warning(after) {
            let previous = Self::warning(before);
            if previous.is_none() || next == Self::Critical && previous != Some(next) {
                return Some(next);
            }
        }
        if before.plugged != after.plugged {
            Some(if after.plugged { Self::Plugged } else { Self::Unplugged })
        } else if after.plugged && before.percent < 100 && after.percent == 100 {
            Some(Self::Full)
        } else if before.saver != after.saver {
            Some(Self::Saver(after.saver))
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatterySpot {
    Status(isize),
    Pill(isize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatteryNews {
    pub change: BatteryChange,
    /// The deadline starts when the message can actually appear.
    pub shown: Option<(BatterySpot, Instant)>,
}
impl BatteryNews {
    pub fn updated(previous: Option<Self>, before: Option<os::power::Battery>, after: Option<os::power::Battery>) -> Option<Self> {
        let (before, after) = (before?, after?);
        // Windows can enable the saver immediately after a low reading.
        if previous.is_some_and(|n| n.change.low() && Some(n.change) == BatteryChange::warning(after)) {
            return previous;
        }
        if let Some(change) = BatteryChange::between(before, after) {
            return Some(Self { change, shown: None });
        }
        previous.filter(|n| !n.change.low() && (n.change != BatteryChange::Full || after.percent == 100))
    }
    pub fn present(self, now: Instant, spot: Option<BatterySpot>, seconds: u8) -> Option<Self> {
        if self.shown.is_some_and(|(_, end)| end <= now) {
            return None;
        }
        let Some(spot) = spot else {
            return (self.change.low() && self.shown.is_none()).then_some(self);
        };
        let duration = match seconds {
            0 if self.change.low() => Duration::from_secs(6),
            0 => Duration::from_millis(2500),
            n => Duration::from_secs(n.into()),
        };
        let until = self.shown.map_or(now + duration, |(_, end)| end);
        Some(Self { change: self.change, shown: Some((spot, until)) })
    }
}

/// How long paused music stays in the pill, where one can go on with it.
const SILENCE: Duration = Duration::from_secs(300);

/// What the pill is showing while closed; the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// Agents that wait or work, when there is nothing else to tell.
    Agents,
    Volume,
    Live,
    /// The language the keyboard has changed to.
    Keyboard,
    Light,
    /// Something small that has just changed.
    Hint,
    Battery,
    Toast,
    Shot,
    Copied,
    Code,
    Timer,
    Media,
    /// When it starts, and its title.
    Next(i64, String),
    Idle,
}

pub fn calendar_ink(pal: Palette, hex: &str) -> Option<Color> {
    let colour = Color::parse(hex)?;
    Some(if colour.contrast(pal.solid) < 2.5 { colour.mix(pal.text, 0.35) } else { colour })
}

/// Start, end, title, place, number of an own event, video call, calendar colour.
pub type Entry = (i64, i64, String, String, Option<usize>, Option<String>, Option<Color>);

/// A tray icon on the pointer. The settings change when it is let go.
pub struct TrayDrag {
    pub key: String,
    /// Taken from a pinned slot on the bar, not an automatic slot or a panel.
    pub pinned: bool,
    /// Quick settings may also list icons that were already visible.
    pub overflow: bool,
    pub to: TrayDrop,
}
impl TrayDrag {
    /// At the centre of a background icon, exchange its place with ours.
    /// A gap or another visible pin keeps the usual panel reorder behaviour.
    pub fn over_panel(&self, bar: &smooth_core::config::Bar, target: &str, centre: bool) -> TrayDrop {
        // A preview paints the dragged icon's placeholder over the target.
        // Moving from the edge into its centre must still allow the exchange.
        let target = if target == self.key {
            match &self.to {
                TrayDrop::Among(k) | TrayDrop::Swap(k) if self.pinned => k.as_str(),
                TrayDrop::Hide => return TrayDrop::Keep,
                _ => return self.to.clone(),
            }
        } else {
            target
        };
        if self.pinned && centre && !bar.tray_pins.iter().any(|k| k == target) {
            TrayDrop::Swap(target.into())
        } else {
            TrayDrop::Among(target.into())
        }
    }
    /// The pins after letting go. From the bar into a panel is off the bar as well.
    pub fn pins(&self, bar: &mut smooth_core::config::Bar) {
        if let TrayDrop::Swap(other) = &self.to {
            if self.pinned {
                // Bar::drop_tray takes the incoming icon first in either direction.
                return bar.drop_tray(other, &TrayDrop::Swap(self.key.clone()));
            }
        }
        let off = self.pinned && matches!(self.to, TrayDrop::Among(_));
        bar.drop_tray(&self.key, if off { &TrayDrop::Out } else { &self.to });
    }
}

/// One physical reading drives every screen. A break in sampling (for
/// example, sleep) cannot turn one high or low reading into a sustained one.
#[derive(Default)]
pub struct MeterAlert {
    active: bool,
    run: Option<(Instant, Instant)>,
}

impl MeterAlert {
    pub fn observe(&mut self, used: u64, total: u64, held: bool, now: Instant) -> bool {
        let percent = u128::from(used) * 100;
        let crossing = if self.active { percent < u128::from(total) * 75 } else { percent > u128::from(total) * 85 };
        if !crossing || total == 0 || used > total {
            self.run = None;
            return false;
        }
        let start = self.run.filter(|(_, last)| now.duration_since(*last) <= Duration::from_secs(8)).map_or(now, |(start, _)| start);
        self.run = Some((start, now));
        if self.active && held || now.duration_since(start) < Duration::from_secs(if self.active { 30 } else { 10 }) {
            return false;
        }
        self.active = !self.active;
        self.run = None;
        true
    }
}

/// A preview above the open More apps grid. The grid, not the preview, owns the panel.
pub struct MorePreview {
    pub app: String,
    pub x: f32,
}

/// The source order is restored if an app leaves its bar but isn't dropped onto another.
pub struct AppDrag {
    pub id: String,
    pub from: isize,
    pub to: Option<isize>,
    pub away: bool,
    pub order: Vec<String>,
}

/// A session-only history, never part of settings, search or a sync export.
#[derive(Default)]
pub struct RunHistory {
    entries: VecDeque<String>,
    cursor: Option<(String, usize)>,
    pub epoch: u64,
}
impl RunHistory {
    pub fn clear(&mut self) {
        self.entries.clear();
        self.reset();
        self.epoch += 1;
    }
    pub fn reset(&mut self) {
        self.cursor = None;
    }
    pub fn remember(&mut self, epoch: u64, line: String) {
        if epoch != self.epoch {
            return;
        }
        self.entries.retain(|s| *s != line);
        self.entries.push_front(line);
        self.entries.truncate(16);
        self.reset();
    }
    pub fn visible(&self, monitor: isize, st: &State) -> bool {
        !self.entries.is_empty() && !st.private_previews(monitor)
    }
    pub fn recalled(&self, draft: &str) -> bool {
        self.cursor.as_ref().is_some_and(|(_, i)| self.entries.get(*i).is_some_and(|s| s == draft))
    }
    pub fn forget(&mut self, draft: &str) -> Option<String> {
        if !self.recalled(draft) {
            return None;
        }
        let (prefix, index) = self.cursor.take()?;
        self.entries.remove(index);
        self.epoch += 1;
        Some(prefix)
    }
    /// Both arrows can start a lookup. Up from the newest match and
    /// Down past the oldest restore the exact draft, including its case.
    pub fn recall(&mut self, draft: &str, older: bool) -> Option<String> {
        let (prefix, current) = self.cursor.take().map_or_else(|| (draft.to_owned(), None), |(s, i)| (s, Some(i)));
        let query = prefix.to_lowercase();
        let mut entry = self.entries.iter().enumerate().filter(|(_, s)| s.to_lowercase().starts_with(&query));
        let found = match current {
            Some(i) if !older => entry.rev().find(|(n, _)| *n < i),
            _ => entry.find(|(n, _)| current.is_none_or(|i| *n > i)),
        };
        if let Some((i, line)) = found {
            self.cursor = Some((prefix, i));
            Some(line.clone())
        } else {
            current.map(|_| prefix)
        }
    }
}

#[derive(Default)]
pub struct BatteryHub {
    pub devices: Vec<smooth_core::bluetooth::Receiver>,
    pub busy: bool,
    pub error: Option<&'static str>,
    pub checked: Option<Instant>,
}

impl BatteryHub {
    pub fn height(&self) -> f32 {
        28.0 + 48.0 * self.devices.len() as f32
    }

    pub fn finish(&mut self, result: Result<Vec<smooth_core::bluetooth::Receiver>, &'static str>) {
        self.busy = false;
        self.checked = Some(Instant::now());
        self.error = result.as_ref().err().copied();
        self.devices = result.unwrap_or_default();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ProcessSort {
    Name,
    Cpu,
    #[default]
    Memory,
}

#[derive(Default)]
pub struct ProcessList {
    pub paused: bool,
    pub apps_only: bool,
    pub sort: ProcessSort,
}

#[derive(Default)]
pub struct CliCheck {
    pub busy: bool,
    pub checked: Option<Instant>,
    pub error: Option<&'static str>,
}

pub struct State {
    pub cfg: Config,
    /// Session policy, independent of configuration reloads and saved preferences.
    pub keep_taskbar: bool,
    pub look: os::util::SystemLook,
    /// While a contrast theme is on in Windows, its colours are the ones to use.
    pub contrast: Option<Contrast>,
    pub cleartype: bool,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub pixel_step: u8,
    pub user: String,
    pub hide_user: bool,
    /// The typefaces there are, as of when the list was opened.
    pub fonts: Vec<smooth_compose::painter::FontFamily>,
    /// The file of the picture of the account.
    pub user_picture: Option<String>,

    pub apps: Vec<os::apps::App>,
    pub wins: Vec<os::wins::Win>,
    pub opening_order: Vec<(isize, u32)>,
    pub preview_one: Option<isize>,
    pub preview_page: usize,
    pub more_preview: Option<MorePreview>,
    /// Only the windows on the current preview page, measured outside paint.
    pub preview_aspects: HashMap<isize, f32>,
    pub style_island: Island,
    /// Windows on other virtual desktops not shown on this taskbar.
    pub away: Vec<isize>,
    /// When both Windows lists are local, extra titles requested by Alt+Tab stay out of Start.
    pub switcher_only: bool,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    /// Apps with windows that ask to be left out, and why. Those that are shown all the same are among them.
    pub left_out: Vec<(String, Aside)>,
    pub names: HashMap<String, String>,
    /// The profiles of browsers that have had a window, by the id of their button.
    pub profiles: HashMap<String, Profile>,
    /// Live profile ID → browser pin. Never persist the association or
    /// substitute it for a direct Start/search launch.
    pub browser_buttons: HashMap<String, String>,
    pub active: isize,
    pub attention: HashMap<isize, Instant>,
    /// Apps that were closed, the last one first.
    pub closed: Vec<String>,
    /// The windows in the order they came.
    pub opened: Vec<isize>,
    /// What programs put on their taskbar buttons, by window.
    pub badges: HashMap<isize, Rc<Bitmap>>,
    pub windows_badges: bool,
    /// How far programs are with something, by window.
    pub progress: HashMap<isize, os::tray::Progress>,
    /// The numbers of apps from the Store.
    pub numbers: os::badges::Numbers,
    pub tasks: Vec<Task>,
    /// What the app whose menu is open offers in it.
    pub jumps: Vec<Group>,
    /// Keep the row in place while the menu is open. Recheck the owner on click.
    pub app_menu_tray: Option<os::tray::IconId>,
    pub app_menu_target: Option<(os::stats::TaskTarget, bool)>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<smooth_core::tasks::Shortcut>,
    /// Only used to group windows, never to redirect app launches.
    pub pin_links: Vec<smooth_core::tasks::Shortcut>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,

    pub track: Option<os::media::Track>,
    /// Since when it has been silent.
    pub silent: Option<Instant>,
    pub players: Vec<os::media::Player>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    pub preset_draft: Option<SoundPreset>,
    pub remove_preset: Option<String>,
    pub preset_error: Option<&'static str>,
    pub mixer: bool,
    pub net: os::net::Net,
    pub hub: BatteryHub,
    pub device_request: u32,
    pub battery: Option<os::power::Battery>,
    pub battery_news: Option<BatteryNews>,
    /// Not 0 while Windows saves energy, see `Ev::Saver`.
    pub saver: u8,
    pub saver_sources: u8,
    pub can_hibernate: bool,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    /// Whether Windows and the apps are dark.
    pub all_dark: bool,
    /// Whether night light is on, if we can tell.
    pub night: Option<bool>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,
    /// The drives that can be pulled out, and the numbers of those that somebody wants to.
    pub drives: Vec<os::drives::Drive>,
    pub ejecting: Vec<u32>,
    /// What the keyboard types; without any layouts while nobody wants to know.
    pub keyboard: os::keyboard::Now,
    pub caps_lock: bool,
    pub keyboard_until: Option<Instant>,

    pub stats: os::stats::Stats,
    pub memory_alert: MeterAlert,
    pub cpu_alert: MeterAlert,
    pub bin: Option<(u64, u64)>,
    pub cpu: VecDeque<f32>,
    /// The load of the graphics card that is shown.
    pub gpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub usage: smooth_core::flow::Usage,
    /// Those to choose from, as they were when somebody last wanted to.
    pub adapters: Vec<os::stats::Adapter>,
    pub top: Vec<os::stats::Process>,
    pub process_list: ProcessList,

    pub notes: Vec<os::notify::Note>,
    last_local_note: u64,
    reminded: HashSet<(i64, Option<usize>, String)>,
    pub notes_denied: bool,
    /// The sender whose notifications are all listed.
    pub unfolded: HashSet<String>,
    /// A notification being read in Home. Do not retain its text after it is removed.
    pub reading_id: Option<u64>,
    pub toast: Option<Toast>,
    /// Only IDs, so a waiting message cannot outlive its text in the listener.
    pending_notes: VecDeque<(u64, Option<Instant>)>,
    /// The threads of T3 Code, once they are known.
    pub agents: Option<Vec<Agent>>,
    pub sessions: smooth_core::agents::Sessions,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    /// Expiry and destination, independent of any pending notification.
    pub copy_notice: Option<(Instant, Option<isize>)>,
    pub volume_until: Option<Instant>,
    pub level_held: bool,
    pub player_wheel: Option<PlayerWheel>,
    /// A new song, or one that was stopped or went on, is shown until then.
    pub song_until: Option<Instant>,
    /// The words of the song that plays. None of them can be known, too; `None` means nobody has said yet.
    pub lyrics: Option<Arc<[Line]>>,
    /// The initial delay or the lookup itself, not the backoff after a failure.
    pub lyrics_pending: bool,
    pub lyrics_failed: bool,
    /// The brightness, 0–1, after its keys were pressed, and until when the pill shows it.
    pub light: Option<(f32, Instant)>,
    /// A wheel gesture targets its own screen. Hardware keys always refer to the panel.
    pub light_monitor: Option<isize>,
    pub hint: Option<Hint>,
    pub keys: Option<Keys>,
    /// Hold the music pill steady while any island on its screen is pointed at.
    pub held_music: Option<(isize, f32)>,
    /// How bright the panel is in percent, if Windows tells.
    pub bright: Option<u8>,
    pub tray: Vec<os::tray::Icon>,
    pub tray_blink: Option<String>,
    chat_pulse: Option<(String, Instant)>,
    pub tray_refreshing: bool,
    pub tray_drag: Option<TrayDrag>,

    pub weather: Option<Weather>,
    /// The day whose hours the weather shows.
    pub forecast: usize,
    pub towns: Vec<Town>,
    pub events: Vec<Event>,
    pub calendar_status: Vec<crate::jobs::CalendarStatus>,
    pub refreshing_calendars: bool,
    pub calendar_colour: &'static str,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    pub reading_todo: Option<usize>,
    pub stash: Stash,
    pub screen: ScreenTime,
    /// Kept in memory only. One bucket even when this run crosses midnight.
    pub session: ScreenTime,
    pub habits: Habits,
    pub accounts: Vec<Plan>,
    pub edit_limit: Option<String>,
    pub limit_history: smooth_core::usage::history::History,
    pub trend: Option<(u64, bool)>,
    pub found: crate::jobs::Found,
    pub magpie_total: Option<usize>,
    pub last_provider: Option<String>,
    pub refreshing_magpie: bool,
    pub cli_limits: HashMap<Tool, CliCheck>,
    pub reading_limits: bool,
    pub routes: Option<Vec<smooth_core::usage::magpie::Route>>,
    pub live: Option<String>,
    pub live_loading: bool,
    pub report: Option<smooth_core::usage::magpie::Report>,
    pub period: usize,
    pub reporting: bool,
    pub reported: Option<Instant>,
    pub report_failed: bool,
    pub folded: HashSet<String>,
    pub routing: bool,
    pub github: Vec<(Date, u8, u32)>,
    pub update: Update,
    /// A small picture of the desktop of each screen.
    pub desktops: std::collections::HashMap<isize, Rc<Bitmap>>,
    /// The virtual desktops, known while the bar has something to do with them.
    pub desks: os::desks::Desks,
    pub gallery: Option<os::wallpaper::Gallery>,
    pub wall_page: usize,
    pub wall_request: u64,
    pub wall_reveal: Option<String>,
    pub wall_applying: bool,
    pub recent: Vec<(String, String)>,
    pub timer: Option<Timer>,
    pub recent_timers: Vec<i64>,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub month: bool,
    /// Browsing another year does not change the selected day or its agenda.
    pub year: Option<i32>,
    pub year_marks: [u32; 12],
    pub drafts: BTreeMap<Field, TextBox>,
    pub run_history: RunHistory,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    pub windows_settings: Vec<os::settings::Setting>,
    pub start_folder: Option<u32>,
    pub edit_app: Option<String>,
    /// Zero creates a new section; other values rename an existing heading.
    pub edit_section: Option<u32>,
    /// After creating or moving a group, show its heading once the grid has reflowed.
    pub reveal_section: Option<u32>,
    /// The folders that are open in the list of all apps.
    pub open_folders: std::collections::BTreeSet<String>,
    pub pin_drag: Option<smooth_core::start::Drag>,
    /// The button of the bar that an icon is held over, and whether letting go makes the two a folder.
    pub group_onto: Option<(String, bool)>,
    pub app_drag: Option<AppDrag>,
    /// The folder of the bar whose name is being typed.
    pub naming: Option<u32>,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub picks: crate::clips::Picks,
    pub sort: Sort,
    pub emoji: smooth_core::emoji::Picker,
    /// Which of them, in search and in that list.
    pub selected: usize,
    /// What is selected in that list has all the room.
    pub peek: bool,
    /// Whether Windows can read words in pictures; asked when it first matters.
    pub reads: Option<bool>,
    pub qr: Option<QrScan>,
    pub screen_day: i64,
    /// The network whose password is asked for.
    pub wifi_ask: Option<String>,
    /// Whether that password can be read while it is typed.
    pub wifi_show: bool,
    /// The saved or connected network with its actions expanded.
    pub wifi_open: Option<String>,
    /// The network that is forgotten if somebody says yes.
    pub wifi_forget: Option<String>,
    pub forget_device: Option<u128>,
    pub removing_device: Option<u128>,
    pub switch: Vec<isize>,
    /// Search and clipboard updates can arrive while Alt is held.
    pub switch_selected: usize,
    /// The window under the pointer in the switcher.
    pub pointed: Option<isize>,
    pub monitor: isize,
    /// The main one of the screens with a bar.
    pub main: isize,
    /// All screens with a bar.
    pub bars: Vec<isize>,
    /// Explorer can remain transparent but still own part of a screen edge.
    pub kept: HashMap<isize, crate::layout::Measured>,
    /// Screens with a maximised window but no full-screen one.
    pub filled: HashSet<isize>,
    /// All that are connected, the main one first, with a bar or without.
    pub displays: Vec<Display>,
    /// The one the settings are changed for, if not for all of them.
    pub only: Option<String>,
    /// Where the slider for the size is, until everything is that large.
    pub size: Option<f32>,
    /// Pending display override, committed on release so the slider doesn't move during a drag.
    pub screen_scale: Option<(String, u8)>,
    /// The only screen that tells about the newest notification or code; none if all of them do.
    pub told_on: Option<isize>,
    pub claude_ready: bool,
    pub autostart: bool,
    /// This is the copy that `--install` made.
    pub installed: bool,
    /// How far the settings were moved from the middle of the screen.
    pub settings_at: (f32, f32),
    /// Logical offset for the first frame after replacing the settings surface.
    pub settings_scroll: Option<f32>,
    /// A shortcut from the bar directly to the island's placement controls.
    pub settings_island: Option<Island>,
    /// Zero shows the entire settings page; the other entries follow the visible navigation.
    pub settings_group: usize,
    /// Last subpage chosen in each category, just for this session.
    settings_groups: [usize; Page::ALL.len()],
}

/// A screen, as the settings list it.
#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub monitor: isize,
    pub mirrors: Vec<String>,
    /// Stays the same when the computer or the screen starts again.
    pub key: String,
    pub name: String,
}
impl Display {
    pub fn outputs(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.key.as_str()).chain(self.mirrors.iter().map(String::as_str))
    }
    /// Two of the same make get a number, from left to right.
    pub fn list(all: &[os::util::Monitor], names: &HashMap<String, os::util::MonitorName>) -> Vec<Display> {
        let name = |m: &os::util::Monitor| match names.get(&m.name) {
            Some(n) if !n.label.is_empty() => n.label.clone(),
            _ => tr("Screen {}").replace("{}", m.name.trim_start_matches(|c: char| !c.is_ascii_digit())),
        };
        let path = |m: &os::util::Monitor| names.get(&m.name).map(|n| &n.path);
        let display = |m: &os::util::Monitor| {
            let label = name(m);
            let same = || all.iter().filter(|o| name(o) == label);
            let before = same().filter(|o| (o.x, o.y) < (m.x, m.y)).count();
            Display {
                monitor: m.id,
                mirrors: names.get(&m.name).map(|n| n.mirrors.clone()).unwrap_or_default(),
                // Some virtual screens share one path. Their names in Windows are different.
                key: path(m).filter(|p| all.iter().filter(|o| path(o) == Some(*p)).count() == 1).unwrap_or(&m.name).clone(),
                name: if same().count() > 1 { format!("{label} ({})", before + 1) } else { label },
            }
        };
        all.iter().map(display).collect()
    }
}

/// A row in the list of notifications.
pub struct NoteRow {
    /// Which one it is.
    pub i: usize,
    /// The older ones of the same sender.
    pub behind: Vec<u64>,
    /// What unfolds them, on the newest one.
    pub group: Option<String>,
    /// All of that sender are listed.
    pub open: bool,
}
impl State {
    pub fn reset_traffic(&mut self) {
        self.traffic.clear();
        self.stats.counters = None;
        self.stats.link_bps = None;
        self.stats.adapter.clear();
        (self.stats.down, self.stats.up) = (0., 0.);
    }

    /// Expand a failed saved network once. Subsequent scans must respect a
    /// manual collapse and never transfer a confirmation to another profile.
    pub fn sync_wifi_actions(&mut self, next: &os::net::Net) {
        if let Some(ssid) = &self.wifi_open {
            let same = self
                .net
                .networks
                .iter()
                .find(|w| &w.ssid == ssid)
                .is_some_and(|old| next.networks.iter().any(|w| &w.ssid == ssid && (w.known || w.connected) && w.known == old.known && w.profile == old.profile));
            if !same {
                (self.wifi_open, self.wifi_forget) = (None, None);
            }
        }
        if !next.blocked && self.net.failed != next.failed && self.wifi_ask.is_none() && self.wifi_open.is_none() {
            self.wifi_open = next.failed.clone().filter(|id| next.networks.iter().any(|w| w.known && !w.connected && &w.ssid == id));
        }
    }

    pub fn limits_busy(&self) -> bool {
        self.reading_limits || self.refreshing_magpie || self.cli_limits.values().any(|check| check.busy)
    }

    pub fn replaces_taskbar(&self) -> bool {
        !self.keep_taskbar && self.cfg.replaces_taskbar()
    }

    pub fn palette(&self) -> Palette {
        use smooth_core::color::{readable, rgb};
        use smooth_core::config::Theme;
        let look = &self.cfg.look;
        let dark = match look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => self.look.dark,
        };
        let accent = match look.accent.as_str() {
            _ if look.auto_accent => {
                let hue = self.now.div_euclid(60).rem_euclid(12) as f32 * 30.;
                let c = Color::from_hsl(hue, 0.72, 0.60);
                Some(if dark { readable(c) } else { c })
            }
            "windows" => self.look.accent.map(|c| readable(rgb(c))),
            c => Color::parse(c).map(|c| if dark { readable(c) } else { c }),
        };
        Palette::new(dark, accent.unwrap_or(self.accent), look.tint).themed(look.colour)
    }

    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = smooth_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            pal: Palette::new(true, accent, cfg.look.tint),
            cfg,
            keep_taskbar: false,
            look,
            contrast: None,
            cleartype: false,
            accent,
            now,
            pixel_step: 0,
            user: String::new(),
            hide_user: false,
            fonts: vec![],
            user_picture: None,
            apps: vec![],
            wins: vec![],
            opening_order: vec![],
            preview_one: None,
            preview_page: 0,
            more_preview: None,
            preview_aspects: HashMap::new(),
            style_island: Island::Apps,
            away: vec![],
            switcher_only: false,
            owner: Default::default(),
            left_out: vec![],
            names: Default::default(),
            profiles: Default::default(),
            browser_buttons: Default::default(),
            active: 0,
            attention: Default::default(),
            closed: vec![],
            opened: vec![],
            badges: Default::default(),
            windows_badges: true,
            progress: Default::default(),
            numbers: Default::default(),
            agents: None,
            sessions: Default::default(),
            tasks: vec![],
            jumps: vec![],
            app_menu_tray: None,
            app_menu_target: None,
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            pin_links: vec![],
            icons: Default::default(),
            wanted: Default::default(),
            track: None,
            silent: None,
            players: vec![],
            cover: None,
            levels: Default::default(),
            sound: Default::default(),
            preset_draft: None,
            remove_preset: None,
            preset_error: None,
            mixer: false,
            net: Default::default(),
            hub: Default::default(),
            device_request: 0,
            battery: None,
            battery_news: None,
            saver: 0,
            saver_sources: 0,
            can_hibernate: false,
            screens: vec![],
            mode: None,
            all_dark: false,
            night: None,
            plans: vec![],
            drives: vec![],
            ejecting: vec![],
            in_use: Default::default(),
            keyboard: Default::default(),
            caps_lock: false,
            keyboard_until: None,
            stats: Default::default(),
            memory_alert: Default::default(),
            cpu_alert: Default::default(),
            bin: None,
            cpu: Default::default(),
            gpu: Default::default(),
            traffic: Default::default(),
            usage: Default::default(),
            adapters: vec![],
            top: vec![],
            process_list: ProcessList::default(),
            notes: vec![],
            last_local_note: u32::MAX.into(),
            reminded: HashSet::new(),
            notes_denied: false,
            unfolded: HashSet::new(),
            reading_id: None,
            toast: None,
            pending_notes: VecDeque::new(),
            code: None,
            shot: None,
            copy_notice: None,
            volume_until: None,
            level_held: false,
            player_wheel: None,
            song_until: None,
            lyrics: None,
            lyrics_pending: false,
            lyrics_failed: false,
            light: None,
            light_monitor: None,
            hint: None,
            keys: None,
            held_music: None,
            bright: None,
            tray: vec![],
            tray_blink: None,
            chat_pulse: None,
            tray_refreshing: false,
            tray_drag: None,
            weather: None,
            forecast: 0,
            towns: vec![],
            events: vec![],
            calendar_status: vec![],
            refreshing_calendars: false,
            calendar_colour: "",
            own: vec![],
            todos: vec![],
            reading_todo: None,
            stash: Default::default(),
            screen: Default::default(),
            session: Default::default(),
            habits: Default::default(),
            accounts: vec![],
            edit_limit: None,
            limit_history: Default::default(),
            trend: None,
            found: Default::default(),
            magpie_total: None,
            last_provider: None,
            refreshing_magpie: false,
            reading_limits: false,
            cli_limits: HashMap::new(),
            routes: None,
            live: None,
            live_loading: false,
            report: None,
            period: 0,
            reporting: false,
            reported: None,
            report_failed: false,
            folded: HashSet::new(),
            routing: false,
            github: vec![],
            update: Update::default(),
            desktops: Default::default(),
            desks: Default::default(),
            gallery: None,
            wall_page: 0,
            wall_request: 0,
            wall_reveal: None,
            wall_applying: false,
            recent: vec![],
            timer: None,
            recent_timers: Vec::new(),
            tab: Tab::Stash,
            day: Date::of(now),
            month: false,
            year: None,
            year_marks: [0; 12],
            drafts: Default::default(),
            run_history: RunHistory::default(),
            field: None,
            results: vec![],
            windows_settings: vec![],
            start_folder: None,
            edit_app: None,
            edit_section: None,
            reveal_section: None,
            open_folders: Default::default(),
            pin_drag: None,
            group_onto: None,
            app_drag: None,
            naming: None,
            clips: vec![],
            picks: Default::default(),
            sort: Sort::All,
            emoji: Default::default(),
            selected: 0,
            peek: false,
            reads: None,
            qr: None,
            screen_day: 0,
            wifi_ask: None,
            wifi_show: false,
            wifi_open: None,
            wifi_forget: None,
            forget_device: None,
            removing_device: None,
            switch: vec![],
            switch_selected: 0,
            pointed: None,
            monitor: 0,
            main: 0,
            bars: vec![],
            kept: HashMap::new(),
            filled: HashSet::new(),
            displays: vec![],
            only: None,
            size: None,
            screen_scale: None,
            told_on: None,
            claude_ready: false,
            autostart: false,
            installed: false,
            settings_at: (0.0, 0.0),
            settings_scroll: None,
            settings_island: None,
            settings_group: 0,
            settings_groups: [1; Page::ALL.len()],
        }
    }
    pub fn last_group(&self, page: Page) -> usize {
        if page == Page::About {
            0
        } else {
            self.settings_groups[page as usize]
        }
    }
    pub fn choose_group(&mut self, page: Page, group: usize) {
        self.settings_groups[page as usize] = group;
        self.settings_group = group;
        self.settings_island = None;
    }
    pub fn usage_totals(&self) -> [(u64, u64); 3] {
        self.usage.totals(self.today(), self.cfg.general.week_starts_monday)
    }
    pub fn light_target(&self) -> Option<isize> {
        self.screens.iter().find(|s| self.light_monitor.map_or(s.panel, |m| m == s.monitor)).map(|s| s.monitor)
    }
    /// Windows reports the built-in panel, never external DDC/CI displays.
    pub fn panel_brightness(&mut self, value: u8, dragging: Option<&Slide>) -> bool {
        let Some(panel) = self.screens.iter_mut().find(|s| s.panel) else { return false };
        if dragging.is_some_and(|s| s.changes_display(panel.monitor, self.cfg.quick.all_screens)) {
            return false;
        }
        panel.level = value.min(100) as f32 / 100.0;
        true
    }
    /// The newer Energy Saver notification also works on battery-free desktops.
    /// Efficiency mode and Smooth's own reduced motion setting are independent.
    pub fn saver_status(&self) -> Option<bool> {
        if self.saver_sources & 2 != 0 {
            Some(self.saver & 2 != 0)
        } else {
            self.battery.map(|b| if self.saver_sources & 1 != 0 { self.saver & 1 != 0 } else { b.saver })
        }
    }
    /// Whether things move, or are where they belong at once.
    pub fn moves(&self) -> bool {
        match self.cfg.look.animations {
            Animations::Windows => self.look.animations,
            Animations::On => true,
            Animations::Off => false,
        }
    }
    /// Whether to go easy on the battery: calm, with the wallpaper as glass, and nothing that keeps moving.
    pub fn saving(&self) -> bool {
        match self.cfg.look.saving {
            Saving::Windows => self.saver != 0,
            Saving::Always => true,
            Saving::Never => false,
        }
    }
    /// The colours for everything.
    pub fn colour(&mut self) {
        if let Some(c) = self.contrast {
            self.pal = Palette::contrast(c);
            return;
        }
        self.pal = self.palette();
        self.pal.rim_width = self.cfg.look.border_width as f32;
        let dark = self.pal.dark;
        let line = match self.cfg.look.border {
            Border::Normal => return,
            Border::Clear if dark => Color::WHITE.alpha(0.45),
            Border::Clear => Color::BLACK.alpha(0.30),
            Border::Colour => Color::parse(&self.cfg.look.border_colour).unwrap_or(self.pal.accent).alpha(0.85),
            Border::Off => Color::WHITE.alpha(0.0),
        };
        self.pal.rim = (line, line.alpha(line.a * 0.6));
    }
    pub fn screen_usage(&self) -> (&ScreenTime, Date) {
        if self.cfg.bar.screen_session {
            (&self.session, Date::of(0))
        } else {
            (&self.screen, self.today())
        }
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn h24(&self) -> bool {
        use smooth_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    pub fn clock(&self, minutes: i64) -> String {
        smooth_core::date::clock(minutes, self.h24())
    }
    /// Whether dots stand for what is typed here.
    pub fn masked(&self, f: Field) -> bool {
        f == Field::WifiPassword && !self.wifi_show
    }
    /// The time at `secs` as the bar shows it.
    pub fn bar_clock(&self, secs: i64) -> String {
        if self.cfg.status.seconds {
            smooth_core::date::clock_seconds(secs, self.h24())
        } else {
            self.clock(smooth_core::date::minutes(secs))
        }
    }
    /// Today as the bar would show it.
    pub fn bar_date(&self, how: DateShows) -> String {
        let (day, d) = (self.today(), smooth_core::i18n::weekday_short(self.today().weekday()));
        match how {
            DateShows::Day => format!("{d} {}", day.d),
            DateShows::Windows => os::util::short_date(day),
            DateShows::Full => format!("{d} {}", os::util::short_date(day)),
            DateShows::Lunar => day.lunar(false).unwrap_or_default(),
            DateShows::Hijri => day.civil_hijri().unwrap_or_default(),
            DateShows::Bangla => day.bangla().unwrap_or_default(),
            DateShows::Off => String::new(),
        }
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    pub fn cancel_preset(&mut self) {
        self.preset_draft = None;
        self.remove_preset = None;
        self.preset_error = None;
        self.drafts.remove(&Field::PresetName);
        self.drafts.remove(&Field::PresetVolume);
    }
    pub fn begin_preset(&mut self) -> bool {
        self.cancel_preset();
        let Some(d) = self.sound.output(&self.sound.device) else { return false };
        self.preset_draft = Some(SoundPreset { output: d.id.clone(), output_name: d.name.clone(), ..Default::default() });
        true
    }
    pub fn preset_from_draft(&self) -> Result<SoundPreset, &'static str> {
        let mut p = self.preset_draft.clone().ok_or(tr("No output"))?;
        if self.sound.output(&p.output).is_none() {
            return Err(tr("Not available"));
        }
        p.name = self.draft(Field::PresetName).trim().to_owned();
        if p.name.is_empty() {
            return Err(tr("Preset name"));
        }
        if self.cfg.quick.sound_preset(&p.name).is_some() {
            return Err(tr("Name already in use"));
        }
        let volume = self.draft(Field::PresetVolume).trim();
        if !volume.is_empty() {
            let v = volume.parse::<u8>().ok().filter(|v| *v <= 100 && volume.bytes().all(|b| b.is_ascii_digit()));
            p.volume = Some(v.ok_or(tr("Enter a number from 0 to 100"))?);
        }
        Ok(p)
    }
    pub fn sync_accent(&mut self) {
        for (field, value) in [
            (Field::Accent, &self.cfg.look.accent),
            (Field::BorderColour, &self.cfg.look.border_colour),
            (Field::ShadowColour, &self.cfg.look.shadow_colour),
            (Field::LyricColour, &self.cfg.pill.lyric_colour),
        ] {
            let hex = Color::parse(value).map(Color::hex).unwrap_or_default();
            self.drafts.insert(field, TextBox::new(&hex));
        }
    }
    pub fn clip_field(&self) -> Field {
        if self.sort == Sort::Emoji {
            Field::Emoji
        } else {
            Field::Clips
        }
    }
    pub fn find_emoji(&mut self) {
        let query = self.draft(Field::Emoji).to_owned();
        self.emoji.search(&query);
        self.selected = 0;
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let key = self.profile(key).map_or(key, |p| if p.icon.is_empty() { &p.app } else { &p.icon });
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// The picture for an app: the one chosen for it, or its own as long as that one is not there.
    pub fn app_icon(&self, id: &str) -> Option<Rc<Bitmap>> {
        let custom = self.cfg.bar.icons.get(id).or_else(|| self.cfg.bar.icons.iter().find(|(key, _)| key.eq_ignore_ascii_case(id)).map(|(_, path)| path));
        custom
            .and_then(|p| self.icon(p))
            .or_else(|| self.icon(id))
            // Start can expose a .lnk as the app identity while the icon
            // cache is keyed by the shortcut file. Prefer that real shell
            // item before falling back to a generic letter.
            .or_else(|| self.shortcuts.iter().find(|s| s.id.eq_ignore_ascii_case(id) && !s.file.is_empty()).and_then(|s| self.icon(&s.file)))
    }

    /// Only an unambiguous executable can stand in for a tray icon. Names and
    /// tooltips are not identities, especially for profiles of a shared host.
    pub fn app_tray_index(&self, id: &str) -> Option<usize> {
        if self.profile(id).is_some() {
            return None;
        }
        let path = match self.app(id) {
            Some(a) if a.shared => return None,
            Some(a) if !a.target.is_empty() => &a.target,
            _ => id,
        };
        if !std::path::Path::new(path).is_absolute() {
            return None;
        }
        let mut found = self.tray.iter().enumerate().filter(|(_, t)| t.available() && t.owner_exe.eq_ignore_ascii_case(path));
        let (index, icon) = found.next()?;
        (found.next().is_none() && !self.cfg.bar.tray_hidden.contains(&icon.pin_key)).then_some(index)
    }

    pub fn app_tray_menu(&self, id: &str) -> Option<os::tray::IconId> {
        let icon = &self.tray[self.app_tray_index(id)?];
        os::tray::reachable(icon).then(|| icon.id())
    }

    /// The availability badge is already part of Teams' own tray picture.
    pub fn teams_tray(&self, tray: &[os::tray::Icon]) -> Option<usize> {
        let mut found = tray.iter().enumerate().filter(|(_, t)| {
            let name = t.owner_exe.rsplit(['\\', '/']).next().unwrap_or_default();
            (name.eq_ignore_ascii_case("Teams.exe") || name.eq_ignore_ascii_case("ms-teams.exe")) && t.available() && !self.cfg.bar.tray_hidden.contains(&t.pin_key)
        });
        let (index, icon) = found.next()?;
        (!icon.blank && found.next().is_none()).then_some(index)
    }

    pub fn teams_button(&self) -> Option<(usize, Option<&str>)> {
        let index = self.teams_tray(&self.tray)?;
        let shortcut = self.notification_app(&self.tray[index].owner_exe).map(|a| a.id.as_str());
        Some((index, shortcut))
    }

    pub fn teams_picture(&self, task: &Task, (index, shortcut): (usize, Option<&str>)) -> Option<Rc<Bitmap>> {
        let id = &task.id;
        if self.cfg.bar.icons.contains_key(id) || self.profile(id).is_some() {
            return None;
        }
        let exe = &self.tray.get(index)?.owner_exe;
        let classic = exe.rsplit(['\\', '/']).next().is_some_and(|n| n.eq_ignore_ascii_case("Teams.exe"));
        let known = if classic {
            id.eq_ignore_ascii_case("com.squirrel.Teams.Teams")
        } else {
            id.eq_ignore_ascii_case("MSTeams_8wekyb3d8bbwe!MSTeams") || id.eq_ignore_ascii_case("MicrosoftTeams_8wekyb3d8bbwe!MicrosoftTeams")
        };
        if known || id.eq_ignore_ascii_case(exe) || shortcut == Some(id.as_str()) {
            return self.icons.borrow().get(&format!("tray:{index}")).cloned().flatten();
        }
        None
    }
    pub fn owns_icon(&self, key: &str, window: crate::icons::Window) -> bool {
        let id = if let Some((pid, hwnd, id)) = crate::icons::window_source(key) {
            if (pid, hwnd) != (window.pid, window.hwnd) {
                return false;
            }
            id
        } else {
            key
        };
        self.owner.get(&window.hwnd).is_some_and(|o| o == id) && self.wins.iter().any(|w| w.hwnd == window.hwnd && w.pid == window.pid)
    }
    /// Reuse a shared launcher's last title match only for the original process.
    pub fn previous_owner(&self, w: &os::wins::Win) -> &str {
        self.owner.get(&w.hwnd).filter(|_| w.pid != 0 && self.opening_order.contains(&(w.hwnd, w.pid))).map_or("", String::as_str)
    }
    /// Retry only sources used by bar tasks, never old search or clipboard pictures.
    pub fn task_icon_source(&self, key: &str) -> bool {
        if let Some((pid, h, id)) = crate::icons::window_source(key) {
            return self.tasks.iter().any(|t| t.id == id && t.windows.contains(&h)) && self.wins.iter().any(|w| w.hwnd == h && w.pid == pid);
        }
        self.tasks.iter().any(|t| {
            t.id == key
                || self.cfg.bar.icons.get(&t.id).is_some_and(|k| k == key)
                || self.pin_file(&t.id) == Some(key)
                || self.profile(&t.id).is_some_and(|p| if p.icon.is_empty() { p.app == key } else { p.icon == key })
        })
    }
    /// A console shortcut can give just one session a game's icon. Never
    /// cache that picture under the shared executable or the Start app ID.
    pub fn console_host(path: &str) -> bool {
        let file = path.rsplit('\\').next().unwrap_or_default();
        ["cmd.exe", "powershell.exe", "pwsh.exe", "conhost.exe", "mmc.exe"].iter().any(|name| file.eq_ignore_ascii_case(name))
    }
    pub fn preview_icon(&self, monitor: isize, id: &str, hwnd: isize) -> IconRef {
        if self.private_previews(monitor) {
            return IconRef::App(id.into());
        }
        IconRef::Task(Task { id: id.into(), windows: vec![hwnd], pinned: false })
    }
    /// The bar may have a more specific source than Start: a parameterized
    /// shortcut, or a window owned by an executable that hosts other apps.
    pub fn task_icon(&self, task: &Task) -> Option<Rc<Bitmap>> {
        let id = &task.id;
        if let Some(chosen) = self.cfg.bar.icons.get(id).and_then(|p| self.icon(p)) {
            return Some(chosen);
        }
        if let Some(file) = self.pin_file(id) {
            return self.icon(file).or_else(|| self.icon(id));
        }
        let app = self.app(id);
        let console = Self::console_host(id) || app.is_some_and(|a| Self::console_host(&a.target));
        if console && task.windows.len() > 1 {
            return self.icon(id);
        }
        let host = || console || id.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("exe")) || app.is_some_and(|a| a.shared);
        let win = task.windows.first().filter(|_| self.profile(id).is_none() && host()).and_then(|h| self.wins.iter().find(|w| w.hwnd == *h && w.pid != 0));
        let Some(win) = win else { return self.icon(id) };
        // The worker already reads the program picture for comparison. Use
        // a cached one while waiting, without queueing a second read.
        self.icon(&crate::icons::window_key(win, id)).or_else(|| self.icons.borrow().get(id).cloned().flatten())
    }
    /// A path alone cannot choose between shortcuts that share a launcher.
    fn notification_app(&self, path: &str) -> Option<&os::apps::App> {
        let mut found = self.apps.iter().filter(|a| a.target.eq_ignore_ascii_case(path));
        let app = found.next()?;
        (!app.shared && !app.id.is_empty() && found.next().is_none()).then_some(app)
    }
    fn same_sender(&self, a: &str, b: &str) -> bool {
        if a.eq_ignore_ascii_case(b) {
            return true;
        }
        match (os::apps::notification_path(a), os::apps::notification_path(b)) {
            (Some(x), Some(y)) => x.eq_ignore_ascii_case(&y),
            (Some(path), None) => self.notification_app(&path).is_some_and(|app| app.id.eq_ignore_ascii_case(b)),
            (None, Some(path)) => self.notification_app(&path).is_some_and(|app| app.id.eq_ignore_ascii_case(a)),
            _ => false,
        }
    }
    pub fn sender_muted(&self, id: &str) -> bool {
        !id.is_empty() && self.cfg.alerts.muted.iter().any(|m| self.same_sender(m, id))
    }
    pub fn toggle_mute(&self, id: &str) -> Act {
        let aliases: Vec<_> = self.cfg.alerts.muted.iter().filter(|m| self.same_sender(m, id)).cloned().collect();
        let id = id.to_owned();
        Act::Set(Rc::new(move |c| {
            if !aliases.is_empty() {
                c.alerts.muted.retain(|m| !aliases.contains(m));
            } else if !id.is_empty() && !c.alerts.muted.contains(&id) {
                c.alerts.muted.push(id.clone());
            }
        }))
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        let (id, name) = (&n.aumid, n.app.trim());
        // A mirrored display name is not the identity of a local application.
        if n.phone_link() || !id.is_empty() && self.app(id).is_some() {
            return id.clone();
        }
        if let Some(path) = os::apps::notification_path(id) {
            return self.notification_app(&path).map_or_else(|| id.clone(), |a| a.id.clone());
        }
        let apps = self.apps.iter().filter(|a| !a.id.is_empty());
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        if let Some(a) = apps.clone().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()) {
            return a.id.clone();
        }
        if !name.is_empty() {
            // Never take a click to an arbitrary app with the same display name.
            let mut matches = apps.clone().filter(|a| a.name == name);
            if let Some(a) = matches.next() {
                return if matches.next().is_none() { a.id.clone() } else { id.clone() };
            }
            let folded = name.to_lowercase();
            let mut matches = apps.filter(|a| a.name.to_lowercase() == folded);
            if let Some(a) = matches.next() {
                if matches.next().is_none() {
                    return a.id.clone();
                }
            }
        }
        id.clone()
    }
    /// The list of notifications: the newest of each sender with the others behind it. With one sender there is nothing
    /// to keep apart.
    pub fn note_rows(&self) -> Vec<NoteRow> {
        let from: Vec<_> = self.notes.iter().map(|n| format!("{}\n{}\n{}", self.sender(n), n.app, n.source.as_deref().unwrap_or(""))).collect();
        let groups = smooth_core::toast::groups(&from);
        let row = |i| NoteRow { i, behind: vec![], group: None, open: false };
        if groups.len() < 2 {
            return (0..from.len()).map(row).collect();
        }
        let mut out = vec![];
        for g in groups {
            let key = &from[g[0]];
            let open = g.len() > 1 && self.unfolded.contains(key);
            let behind = g[1..].iter().map(|i| self.notes[*i].id).collect();
            out.push(NoteRow { behind, group: (g.len() > 1).then(|| key.clone()), open, ..row(g[0]) });
            if open {
                out.extend(g[1..].iter().map(|i| NoteRow { open, ..row(*i) }));
            }
        }
        out
    }
    pub fn unfold_all(&mut self, open: bool) {
        self.unfolded.clear();
        if open {
            self.unfolded = self.note_rows().into_iter().filter_map(|r| r.group).collect();
        }
    }
    /// Is `filed` what Windows made of `balloon`, a message that came with a tray icon? Another app with the same words
    /// is not meant; a sender that is no app has no name to borrow.
    pub fn same_message(&self, balloon: &os::notify::Note, filed: &os::notify::Note) -> bool {
        let from = self.sender(filed);
        (&balloon.title, &balloon.body) == (&filed.title, &filed.body) && (balloon.at - filed.at).abs() <= 5 && (from == self.sender(balloon) || self.app(&from).is_none())
    }
    pub fn hub_enabled(&self) -> bool {
        self.cfg.tools.chosen(Tool::BatteryHub).is_some()
    }
    pub fn battery_alert_rows(&self) -> Vec<(String, String, String)> {
        let mut rows = Vec::new();
        for d in &self.net.devices {
            let Some(percent) = d.battery.filter(|v| *v <= 100) else { continue };
            rows.push((d.alert_key(), d.name.clone(), format!("Bluetooth · {}", smooth_core::i18n::percent(percent))));
        }
        if self.hub_enabled() {
            for d in &self.hub.devices {
                rows.push((d.alert_key.clone(), d.name.clone(), format!("BatteryHub · {}", smooth_core::i18n::percent(d.percent))));
            }
        }
        rows
    }
    pub fn battery_rings(&self, standalone: bool) -> Vec<smooth_core::bluetooth::Charge<'_>> {
        let native = if standalone || self.cfg.status.devices { &self.net.devices[..] } else { &[] };
        let hub = if self.hub_enabled() { &self.hub.devices[..] } else { &[] };
        smooth_core::bluetooth::combined(native, hub)
    }
    pub fn refreshing_devices(&self) -> bool {
        self.device_request != self.net.device_refresh
    }
    pub fn can_forget_device(&self, id: u128) -> bool {
        if id == 0 || self.net.bluetooth != Some(true) || self.removing_device.is_some() {
            return false;
        }
        let mut matches = self.net.devices.iter().filter(|d| d.container == id);
        matches.next().is_some_and(|d| self.net.asked(d).is_none_or(|a| a.failed)) && matches.next().is_none()
    }
    pub fn confirm_unpair(&mut self, id: u128) -> bool {
        if self.forget_device != Some(id) || !self.can_forget_device(id) {
            return false;
        }
        self.removing_device = self.forget_device.take();
        true
    }
    /// Prefer the active window, then the frontmost remaining window.
    /// Validate the live handle only on click, not while painting the ranking.
    pub fn program_window(&self, p: &os::stats::Process, current: impl Fn(&os::wins::Win) -> bool) -> Option<isize> {
        let matches = |w: &&os::wins::Win| !self.away.contains(&w.hwnd) && w.exe.eq_ignore_ascii_case(&p.exe) && p.all.iter().any(|i| i.pid == w.pid && i.started != 0);
        let mut windows = self.wins.iter().filter(matches);
        windows.clone().find(|w| w.hwnd == self.active && current(w)).or_else(|| windows.find(|w| w.hwnd != self.active && current(w))).map(|w| w.hwnd)
    }

    pub fn process_rows(&self) -> Vec<&os::stats::Process> {
        let mut rows: Vec<_> = self.top.iter().filter(|p| !self.process_list.apps_only || p.window).collect();
        // The worker already orders the full snapshot by memory and path. Retain those tie breaks.
        match self.process_list.sort {
            ProcessSort::Memory => {}
            ProcessSort::Cpu => rows.sort_by(|a, b| b.cpu.total_cmp(&a.cpu)),
            ProcessSort::Name => rows.sort_by_cached_key(|p| self.app_name(&p.exe).to_lowercase()),
        }
        rows
    }
    /// The app a program is part of, or else the program itself.
    pub fn app_of(&self, exe: String) -> String {
        let apps: Vec<(&str, &str)> = self.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        smooth_core::tasks::match_app("", &exe, &apps).map_or(exe, |i| self.apps[i].id.clone())
    }
    pub fn start_name(&self, id: &str) -> String {
        self.cfg.search.aliases.get(id).filter(|s| !s.trim().is_empty()).cloned().unwrap_or_else(|| self.app_name(id))
    }
    pub fn app_name(&self, id: &str) -> String {
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        if let Some(p) = self.profile(id) {
            return p.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    /// The profile of a browser that a button stands for, if it is one without a shortcut on the taskbar.
    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.get(id).or_else(|| self.cfg.bar.profiles.get(id))
    }
    pub fn single_browser_profiles<'a>(&self, pins: &[String], windows: impl Iterator<Item = (&'a str, &'a str)>) -> HashMap<String, String> {
        use smooth_core::tasks::{browser_id, exact_pin, window_pin};
        let mut open = HashMap::new();
        for (id, exe) in windows {
            let Some(browser) = browser_id(id, exe) else { continue };
            let only = open.entry(browser).or_insert(Some((id, exe)));
            if only.is_some_and(|(other, path)| !id.eq_ignore_ascii_case(other) || !exe.eq_ignore_ascii_case(path)) {
                *only = None;
            }
        }
        let links = self.shortcuts.iter().chain(&self.pin_links);
        let bar = &self.cfg.bar;
        open.into_iter()
            .filter_map(|(browser, only)| {
                let (id, exe) = only?;
                if id.eq_ignore_ascii_case(browser)
                    || exact_pin(id, pins, links.clone()).is_some()
                    || self.shortcuts.iter().any(|s| s.id.eq_ignore_ascii_case(id))
                    || bar.always_show.iter().any(|a| a.eq_ignore_ascii_case(id))
                {
                    return None;
                }
                let pin = window_pin(id, exe, pins, links.clone())?;
                if bar.hidden_apps.iter().any(|h| [id, pin, browser, exe].iter().any(|s| s.eq_ignore_ascii_case(h))) {
                    return None;
                }
                Some((id.to_owned(), pin.to_owned()))
            })
            .collect()
    }
    pub fn bar_profile(&self, id: &str) -> Option<&Profile> {
        let action = self.bar_action_id(id);
        if action == id {
            return self.profile(id);
        }
        // A borrowed pin must not run another program's relaunch command.
        let profile = self.profiles.get(action)?;
        let window = self.wins.iter().find(|w| w.aumid == action && self.owner.get(&w.hwnd).is_some_and(|owner| owner == id))?;
        let same = |program: &str| window.exe.eq_ignore_ascii_case(program);
        let (program, _) = smooth_core::removal::split(&profile.command, same);
        same(&program).then_some(profile)
    }
    pub fn bar_action_id<'a>(&'a self, id: &'a str) -> &'a str {
        self.browser_buttons.iter().find_map(|(profile, pin)| (pin == id).then_some(profile.as_str())).unwrap_or(id)
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    /// The main bar and bars showing every app share the original pins.
    pub fn pins_of(&self, monitor: isize) -> Option<&str> {
        (monitor != self.main && self.own_only(monitor)).then(|| self.key(monitor))
    }
    pub fn pins_on(&self, monitor: isize) -> &[String] {
        match self.pins_of(monitor) {
            Some(key) => self.cfg.bar.screen_pins.get(key).map_or(&[], |v| v),
            None => self.pins(),
        }
    }
    pub fn pin_screens(&self) -> Vec<&Display> {
        let screens: Vec<_> = self.choice().iter().filter(|d| self.bars.contains(&d.monitor) && (d.monitor == self.main || self.pins_of(d.monitor).is_some())).collect();
        if screens.len() > 1 {
            screens
        } else {
            vec![]
        }
    }
    pub fn all_pins(&self) -> Vec<String> {
        if self.cfg.bar.screen_pins.is_empty() {
            return self.pins().to_vec();
        }
        let extra = self.bars.iter().filter_map(|m| self.cfg.bar.screen_pins.get(self.pins_of(*m)?).map(Vec::as_slice));
        smooth_core::tasks::together(std::iter::once(self.pins()).chain(extra))
    }
    pub fn pins_moved(&self, monitor: isize, id: &str, from: isize, to: isize) -> Vec<String> {
        let mut pins = self.pins_on(monitor).to_vec();
        let key = self.pins_of(monitor);
        if key == self.pins_of(from) {
            pins.retain(|p| p != id);
        } else if key == self.pins_of(to) {
            if !pins.iter().any(|p| p == id) {
                pins.push(id.to_string());
            }
            pins.sort_by_key(|p| self.order.iter().position(|o| o == p).unwrap_or(usize::MAX));
        }
        pins
    }
    /// Keep the app id for animation and window grouping. Only its bar
    /// actions need the launch file, never a search hit or an admin request.
    pub fn pin_file(&self, id: &str) -> Option<&str> {
        if self.shortcuts.is_empty() || self.profile(id).is_some() {
            return None;
        }
        let pinned = |pins: &[String]| pins.iter().any(|p| p == id);
        if !pinned(self.pins()) && !self.bars.iter().any(|m| pinned(self.pins_on(*m))) {
            return None;
        }
        smooth_core::tasks::pin_file(id, &self.shortcuts)
    }
    pub fn bar_folder(&self, id: u32) -> Option<&Folder> {
        self.cfg.bar.folders.iter().find(|f| f.id == id)
    }
    /// An app and all its window-specific sprite keys point to the same folder.
    pub fn stands_in(&self, key: &str) -> String {
        let within = |id: &str| folders::holding(&self.cfg.bar.folders, id).map(|f| folders::key(f.id));
        within(key).or_else(|| within(key.rsplit_once('#')?.0)).unwrap_or_else(|| key.to_string())
    }
    /// Before splitting windows, a folder counts once for numbered shortcuts.
    pub fn buttons_on(&self, monitor: isize) -> Vec<Task> {
        folders::gather(self.apps_on(monitor), &self.cfg.bar.folders)
    }
    pub fn in_folder(&self, id: u32, monitor: isize) -> Vec<Task> {
        let Some(folder) = self.bar_folder(id) else { return vec![] };
        let tasks = self.apps_on(monitor);
        folder.apps.iter().filter_map(|a| tasks.iter().find(|t| t.id == *a).cloned()).collect()
    }
    pub fn initial_start_pins(&self) -> &[String] {
        if self.cfg.search.bar_pins {
            self.pins()
        } else {
            &[]
        }
    }
    pub fn start_pins(&self) -> StartPins {
        self.cfg.bar.start_pins.clone().unwrap_or_else(|| StartPins::from_bar(self.initial_start_pins()))
    }
    pub fn start_folder(&self) -> Option<&Folder> {
        self.cfg.bar.start_pins.as_ref()?.folder(self.start_folder?)
    }
    /// Whether the bar of a screen leaves out what is on the others.
    pub fn own_only(&self, monitor: isize) -> bool {
        let on = self.cfg.bar.apps_on;
        let default = on == AppsOn::Own || on == AppsOn::MainAndOwn && monitor != self.main;
        self.bars.len() > 1 && self.cfg.bar.screens.get(self.key(monitor)).and_then(|s| s.own_apps).unwrap_or(default)
    }
    /// Whether a window counts as being on a screen. Those on a screen without a bar are with the main one, or no bar had them.
    fn belongs(&self, w: &os::wins::Win, monitor: isize) -> bool {
        w.monitor == monitor || monitor == self.main && !self.bars.contains(&w.monitor)
    }
    fn can_alert(&self, w: &os::wins::Win, monitor: isize) -> bool {
        self.belongs(w, monitor) && !self.away.contains(&w.hwnd) && self.owner.get(&w.hwnd).is_some_and(|id| !self.sender_muted(id))
    }
    /// Windows may send many flashes for one message. Reset the gap on every pulse.
    pub fn flash_started(&mut self, h: isize, now: Instant) -> bool {
        h != self.active && self.attention.insert(h, now).is_none_or(|last| now.duration_since(last) >= Duration::from_millis(2500))
    }
    /// A single message may pulse both a window and its tray icon repeatedly.
    pub fn new_chat_flash(&mut self, id: &str, now: Instant) -> bool {
        let repeat = self.chat_pulse.as_ref().is_some_and(|(last, at)| last == id && now.duration_since(*at) < Duration::from_millis(3200));
        self.chat_pulse = Some((id.to_owned(), now));
        !repeat && self.toast.is_none() && self.code.is_none() && !self.waiting() && !self.sender_muted(id)
    }
    pub fn glow_on(&self, monitor: isize, windows: &[isize]) -> bool {
        self.cfg.bar.edge_glow_apps && self.wins.iter().any(|w| windows.contains(&w.hwnd) && self.can_alert(w, monitor))
    }
    pub fn alert_on(&self, monitor: isize) -> bool {
        if self.cfg.bar.reveal_alerts && monitor == self.main && self.tray_blink.as_ref().is_some_and(|id| !self.sender_muted(id) && self.owner.get(&self.active) != Some(id)) {
            return true;
        }
        self.cfg.bar.reveal_alerts && !self.attention.is_empty() && self.wins.iter().any(|w| self.attention.contains_key(&w.hwnd) && self.can_alert(w, monitor))
    }
    /// A work area change may arrive immediately after moving the bar. Keep the
    /// chosen screen across that refresh, but fall back if it was unplugged.
    pub fn bar_screens(&self, cfg: &Config) -> Vec<usize> {
        if cfg.bar.follows_active() {
            let current = self.bars.first().copied().or_else(|| self.wins.iter().find(|w| w.hwnd == self.active && !w.minimized).map(|w| w.monitor));
            if let Some(n) = self.displays.iter().position(|d| Some(d.monitor) == current) {
                return vec![n];
            }
        }
        cfg.bar.bars(&self.displays.iter().map(|d| d.key.as_str()).collect::<Vec<_>>())
    }
    /// Ignore the desktop, transient system windows and our own popovers.
    /// The live monitor can differ from the last window list after Win+Shift+Arrow.
    pub fn follow_target(&self, front: isize, owner: isize, monitor: isize) -> bool {
        self.cfg.bar.follows_active()
            && self.bars.len() == 1
            && self.main != monitor
            && self.displays.iter().any(|d| d.monitor == monitor)
            && self.wins.iter().any(|w| !w.minimized && (w.hwnd == front || w.hwnd == owner))
    }
    /// The screens that can differ from each other. One alone follows the settings for all of them.
    pub fn choice(&self) -> &[Display] {
        if self.cfg.bar.all_screens && self.displays.len() > 1 {
            &self.displays
        } else {
            &[]
        }
    }
    pub fn only(&self) -> Option<&Display> {
        self.choice().iter().find(|d| Some(&d.key) == self.only.as_ref())
    }
    /// What the settings call a screen.
    pub fn key(&self, monitor: isize) -> &str {
        self.choice().iter().find(|d| d.monitor == monitor).map_or("", |d| &d.key)
    }
    /// Unlike layout overrides, this also applies to the only remaining screen.
    /// A cloned desktop has one compositor surface: honour every physical target.
    pub fn private_previews(&self, monitor: isize) -> bool {
        self.displays.iter().find(|d| d.monitor == monitor).is_some_and(|d| d.outputs().any(|key| self.cfg.bar.screens.get(key).is_some_and(|s| s.private_previews)))
    }
    /// Label the destination before drawing or exposing a spot to accessibility.
    /// Stacking order changes with focus; the number must not.
    pub fn window_label<'a>(&self, monitor: isize, w: &'a os::wins::Win) -> std::borrow::Cow<'a, str> {
        let private = self.private_previews(monitor);
        if !private && !w.title.trim().is_empty() {
            return (&w.title).into();
        }
        let id = self.owner.get(&w.hwnd);
        let app = id.map(|id| self.app_name(id)).filter(|name| !name.trim().is_empty()).unwrap_or_else(|| tr("Open window").into());
        if !private {
            return app.into();
        }
        let same = |h: isize| self.owner.get(&h) == id;
        let n = self
            .opening_order
            .iter()
            .filter(|p| same(p.0))
            .position(|p| *p == (w.hwnd, w.pid))
            .or_else(|| self.wins.iter().filter(|x| same(x.hwnd)).position(|x| x.hwnd == w.hwnd))
            .unwrap_or_default();
        format!("{app} · {}", n + 1).into()
    }
    pub fn hide_on(&self, monitor: isize) -> Hide {
        self.cfg.bar.hide_on(self.key(monitor))
    }
    pub fn edge_for(&self, monitor: isize, island: Island) -> smooth_core::config::Edge {
        if island == Island::Pill && self.cfg.pill.detached() {
            return smooth_core::config::Edge::Top;
        }
        self.cfg.bar.edge_on(self.key(monitor), island)
    }
    /// Horizontal displacement and distance towards the screen edge. One
    /// small step at a time, always relative to the unshifted layout.
    pub fn pixel_shift(&self, monitor: isize) -> (f32, f32) {
        let bar = &self.cfg.bar;
        if !bar.screens.get(self.key(monitor)).and_then(|s| s.pixel_shift).unwrap_or(bar.pixel_shift) {
            return (0., 0.);
        }
        const STEPS: [(f32, f32); 8] = [(0., 0.), (1., 0.), (2., 1.), (1., 2.), (0., 2.), (-1., 2.), (-2., 1.), (-1., 0.)];
        STEPS[self.pixel_step as usize % STEPS.len()]
    }
    pub fn screen_size(&self, monitor: isize) -> f32 {
        self.scale_override(self.key(monitor)).map_or(self.cfg.general.size, f32::from)
    }
    pub fn scale_override(&self, key: &str) -> Option<u8> {
        self.cfg.bar.screens.get(key).map(|s| s.size).filter(|v| (70..=150).contains(v))
    }
    pub fn scale_draft(&self, key: &str) -> Option<u8> {
        self.screen_scale.as_ref().filter(|(k, _)| k == key).map(|(_, v)| *v).or_else(|| self.scale_override(key))
    }
    pub fn zone_on(&self, monitor: isize, i: Island) -> Option<smooth_core::config::Zone> {
        use smooth_core::config::{ScreenLayout, Zone};
        if i == Island::AppMenu {
            return Some(Zone::Left);
        }
        let zone = self.cfg.bar.zone(i)?;
        if self.cfg.bar.dock() {
            return Some(self.cfg.bar.display_zone(i, zone));
        }
        Some(match self.cfg.bar.screens.get(self.key(monitor)).map(|s| s.layout).unwrap_or_default() {
            ScreenLayout::Follow => zone,
            ScreenLayout::Center => Zone::Middle,
            ScreenLayout::Edges => match i {
                Island::Start | Island::SearchButton | Island::Apps | Island::TaskView | Island::Switcher => Zone::Left,
                Island::ShowDesktop if self.cfg.bar.desktop_by_apps => Zone::Left,
                Island::Pill => Zone::Middle,
                _ => Zone::Right,
            },
        })
    }
    pub fn separate_start(&self, monitor: isize) -> bool {
        let bar = &self.cfg.bar;
        bar.zone(Island::Start).is_some() && bar.is_on(Island::Start, self.key(monitor))
    }
    pub fn visible_islands(&self, monitor: isize) -> impl Iterator<Item = Island> + '_ {
        let key = self.key(monitor);
        let memory = !self.cfg.bar.memory_alert || self.memory_alert.active;
        let cpu = !self.cfg.bar.cpu_alert || self.cpu_alert.active;
        self.cfg.bar.islands().filter(move |i| (*i != Island::Memory || memory) && (*i != Island::Cpu || cpu) && self.cfg.bar.is_on(*i, key))
    }
    pub fn islands_on(&self, monitor: isize) -> impl Iterator<Item = Island> + '_ {
        let mut seen = false;
        self.visible_islands(monitor).filter(|i| !self.cfg.pill.alone() || *i == Island::Pill).filter(move |i| !self.cfg.bar.combined() || !i.meter() || !std::mem::replace(&mut seen, true))
    }
    /// Do not reserve an empty apps strip on a secondary screen. Use configuration,
    /// not dynamic visibility, so closing the last app cannot resize the workspace.
    pub fn edges_on(&self, monitor: isize) -> impl Iterator<Item = smooth_core::config::Edge> + '_ {
        let only = self.cfg.pill.alone();
        self.cfg.bar.edges_on(self.key(monitor)).filter(move |_| !only).chain(only.then_some(smooth_core::config::Edge::Top))
    }
    pub fn solid_glass(&self) -> bool {
        !self.look.transparency || self.contrast.is_some() || self.cfg.look.glass == smooth_core::config::Glass::Solid
    }
    pub fn use_cleartype(&self) -> bool {
        self.cleartype && self.solid_glass()
    }
    pub fn glass_shadow(&self) -> smooth_compose::glass::Shadow {
        let look = &self.cfg.look;
        let strength = if self.pal.edge.is_some() { 0.0 } else { look.shadows / 100.0 } * if self.pal.dark { 1.0 } else { 0.55 };
        smooth_compose::glass::Shadow {
            strength,
            round: look.corners / 100.0,
            size: look.shadow_size,
            offset: look.shadow_offset as f32,
            colour: Color::parse(&look.shadow_colour).unwrap_or(Color::BLACK),
        }
    }
    pub fn glass_palette(&self, w: &What) -> Palette {
        let mut p = self.pal;
        if matches!(w, What::Note) && self.notice_corner() == Corner::TopIsland && p.edge.is_none() {
            return Palette::new(true, p.accent, 0.90);
        }
        if let What::Island(i) = w {
            if let Some(s) = self.cfg.bar.styles.get(i).filter(|s| s.opacity > 0 && p.edge.is_none()) {
                let alpha = s.opacity.clamp(10, 100) as f32 / 100.0;
                p.tint = (p.tint.0.alpha(alpha), p.tint.1.alpha(alpha));
            }
        }
        p
    }
    /// The app buttons of one screen. A folder is one of them, whatever the windows of its apps do.
    pub fn tasks_on(&self, monitor: isize) -> Vec<Task> {
        let all = self.apps_on(monitor);
        let all = if self.cfg.bar.several == Several::Apart { smooth_core::tasks::apart(all, &self.opened) } else { all };
        folders::gather(all, &self.cfg.bar.folders)
    }
    /// The window that a button stands for, if each has its own.
    pub fn one(&self, t: &Task) -> Option<&os::wins::Win> {
        let w = t.windows.first().filter(|_| self.cfg.bar.several == Several::Apart && folders::of_key(&t.id).is_none())?;
        self.wins.iter().find(|x| x.hwnd == *w)
    }
    /// The picture on the bar that a window of an app has: that of the app, or one of its own.
    pub fn icon_of(&self, id: &str, window: isize) -> String {
        if self.cfg.bar.several == Several::Apart {
            format!("{id}#{window}")
        } else {
            id.to_string()
        }
    }
    /// Preserve GPU bitmaps across tooltip changes, blinks and reordering.
    /// A palette change passes no old icons, forcing the contrast adjustment again.
    pub fn tray_pictures(&self, old: &[os::tray::Icon]) {
        let mut icons = self.icons.borrow_mut();
        let mut cached = HashMap::new();
        for (index, t) in old.iter().enumerate() {
            if let (Some(p), Some(Some(bitmap))) = (&t.image, icons.remove(&format!("tray:{index}"))) {
                cached.insert(std::sync::Arc::as_ptr(p), bitmap);
            }
        }
        icons.retain(|k, _| !k.starts_with("tray:"));
        for (i, t) in self.tray.iter().enumerate() {
            let b = t.image.as_ref().map(|p| {
                if let Some(b) = cached.get(&std::sync::Arc::as_ptr(p)) {
                    return b.clone();
                }
                let lit = if self.pal.dark { os::image::for_dark(p) } else { os::image::for_light(p) };
                Bitmap::new(p.w, p.h, lit.map_or_else(|| p.bgra.clone(), |l| l.bgra))
            });
            icons.insert(format!("tray:{i}"), b);
        }
    }

    /// Drop cached pictures for installed apps before a shortcut/icon rescan.
    /// Windows can change an executable's icon resource without changing its
    /// AppUserModelId, so keeping the old bitmap here makes the bar look stale
    /// until Smooth is restarted. Tray, notification and clipboard pictures do
    /// not belong to the app catalogue and stay cached.
    pub fn invalidate_app_icons(&self) -> bool {
        let ids: HashSet<&str> = self.apps.iter().map(|a| a.id.as_str()).collect();
        let mut icons = self.icons.borrow_mut();
        let before = icons.len();
        icons.retain(|key, _| {
            let app = crate::icons::window_source(key).map(|(_, _, id)| id).or_else(|| key.strip_prefix("preview:")).unwrap_or(key);
            !ids.contains(app) && !smooth_core::tasks::link_path(app)
        });
        before != icons.len()
    }
    /// The pinned tray icons, as they would be if the one on the pointer were let go now.
    pub fn tray_pins(&self) -> Vec<usize> {
        let mut bar = std::borrow::Cow::Borrowed(&self.cfg.bar);
        // Hiding is committed on release; resizing the overflow grid would move the drop target.
        if let Some(d) = self.tray_drag.as_ref().filter(|d| !matches!(d.to, TrayDrop::Keep | TrayDrop::Hide)) {
            d.pins(bar.to_mut());
        }
        let of = |key: &String| (0..self.tray.len()).filter(|i| self.tray[*i].available() && self.tray[*i].pin_key == *key && !bar.tray_hidden.contains(key)).collect::<Vec<_>>();
        bar.tray_pins.iter().flat_map(of).collect()
    }
    /// All tray icons somebody wants to see, in their order for the panels.
    pub fn tray_icons(&self) -> Vec<usize> {
        let bar = &self.cfg.bar;
        let mut all: Vec<usize> = (0..self.tray.len()).filter(|i| self.tray[*i].available() && !bar.tray_hidden.contains(&self.tray[*i].pin_key)).collect();
        all.sort_by_key(|i| bar.tray_order.iter().position(|k| *k == self.tray[*i].pin_key).unwrap_or(usize::MAX));
        if let Some(TrayDrag { key, to: to @ (TrayDrop::Among(there) | TrayDrop::Swap(there)), .. }) = &self.tray_drag {
            let at = |k: &String| all.iter().position(|i| self.tray[*i].pin_key == *k);
            if let (Some(from), Some(dest)) = (at(key), at(there)) {
                if matches!(to, TrayDrop::Swap(_)) {
                    all.swap(from, dest);
                } else {
                    smooth_core::layout::move_item(&mut all, from, dest);
                }
            }
        }
        all
    }
    /// The apps of one screen.
    pub fn apps_on(&self, monitor: isize) -> Vec<Task> {
        let own = self.own_only(monitor);
        let moved = self.app_drag.as_ref().and_then(|d| Some(self.pins_moved(monitor, &d.id, d.from, d.to?)));
        let scoped = moved.is_some() || self.pins_of(monitor).is_some() || !self.cfg.bar.screen_pins.is_empty();
        let pins = moved.as_deref().unwrap_or_else(|| self.pins_on(monitor));
        let mut apps = self.tasks.clone();
        apps.retain_mut(|t| {
            let recent = !t.pinned && t.windows.is_empty();
            if scoped {
                t.pinned = pins.contains(&t.id);
            }
            if own {
                t.windows.retain(|h| self.wins.iter().any(|w| w.hwnd == *h && self.belongs(w, monitor)));
            }
            t.pinned || !t.windows.is_empty() || !own && recent
        });
        // Keep the user's interleaved order intact for when the option is off.
        // Numbered shortcuts use this same list, before splitting off windows.
        if self.cfg.bar.separate_pins {
            apps.sort_by_key(|t| (!t.pinned, !t.pinned && t.windows.is_empty()));
        }
        apps
    }
    pub fn more_target(&self, act: &Act) -> bool {
        self.more_preview.as_ref().is_some_and(|p| match act {
            Act::App(id) => *id == p.app && self.preview_one.is_none(),
            Act::One(id, h) => *id == p.app && self.preview_one == Some(*h),
            _ => false,
        })
    }
    pub fn preview_target<'a>(&self, act: &'a Act, monitor: isize) -> Option<(&'a str, Option<isize>)> {
        match act {
            Act::App(id) if self.previewed(id, monitor) => Some((id, None)),
            Act::One(id, h) if self.previewed(id, monitor) && self.windows_on(id, monitor).iter().any(|w| w.hwnd == *h) => Some((id, Some(*h))),
            _ => None,
        }
    }
    /// Whether somebody who points at this app gets to see its windows.
    pub fn previewed(&self, id: &str, monitor: isize) -> bool {
        let n = self.windows_on(id, monitor).len();
        match self.cfg.bar.previews {
            Previews::Always => n > 0,
            Previews::Several => n > 1,
            Previews::Never => false,
        }
    }
    /// Unlike open_here, placing windows works with a single bar on a multi-screen desktop.
    pub fn route_launch(&self, id: &str, monitor: isize) -> bool {
        self.cfg.bar.open_on_screen != smooth_core::config::OpenOnScreen::Off && self.displays.len() > 1 && self.bars.contains(&monitor) && !smooth_core::tasks::launcher_link(id)
    }
    pub fn launch_here(&self, id: &str, monitor: isize) -> bool {
        self.cfg.bar.open_here && self.bars.len() > 1 && self.bars.contains(&monitor) && !smooth_core::tasks::launcher_link(id)
    }
    pub fn opens_here(&self, id: &str, monitor: isize) -> bool {
        if !self.launch_here(id, monitor) || self.cfg.bar.open_on_screen == smooth_core::config::OpenOnScreen::All {
            return false;
        }
        let windows = self.windows_on(id, monitor);
        !windows.is_empty() && !windows.iter().any(|w| self.belongs(w, monitor))
    }
    pub fn windows_on(&self, id: &str, monitor: isize) -> Vec<&os::wins::Win> {
        let all: Vec<_> = self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id) && !self.away.contains(&w.hwnd)).collect();
        let own: Vec<_> = all.iter().copied().filter(|w| self.belongs(w, monitor)).collect();
        if own.is_empty() || !self.own_only(monitor) {
            all
        } else {
            own
        }
    }
    /// A display group is not a process tree. An individual button can identify one
    /// process, but a grouped button must never fan out to several processes.
    pub fn end_window(&self, id: &str, monitor: isize, one: Option<isize>) -> Option<&os::wins::Win> {
        if id.is_empty() || id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
            return None;
        }
        let windows = self.windows_on(id, monitor);
        let w = windows.iter().copied().filter(|w| one.is_none_or(|h| h == w.hwnd)).min_by_key(|w| w.hwnd)?;
        if w.pid == 0 || w.exe.is_empty() || one.is_none() && windows.iter().any(|other| other.pid != w.pid) {
            return None;
        }
        if self.app(id).is_some_and(|a| a.shared || !a.target.is_empty() && !a.target.eq_ignore_ascii_case(&w.exe) && !id.eq_ignore_ascii_case(&w.aumid)) {
            return None;
        }
        // A shared host can contain unrelated apps, even when the image paths agree.
        if self
            .wins
            .iter()
            .any(|other| other.pid == w.pid && (self.owner.get(&other.hwnd).is_none_or(|owner| owner != id) || !other.exe.eq_ignore_ascii_case(&w.exe) || !other.aumid.eq_ignore_ascii_case(&w.aumid)))
        {
            return None;
        }
        Some(w)
    }
    /// Only the preview cards change order, not the window chosen by a click or by Alt+Tab.
    pub fn previews_on(&self, id: &str, monitor: isize) -> Vec<&os::wins::Win> {
        let mut list = self.ordered_windows(id, monitor, self.cfg.bar.preview_order);
        if let Some(h) = self.preview_one {
            list.retain(|w| w.hwnd == h);
        }
        list
    }
    fn ordered_windows(&self, id: &str, monitor: isize, order: PreviewOrder) -> Vec<&os::wins::Win> {
        self.ordered_by(id, monitor, order, os::wins::preview_location)
    }
    fn ordered_by(&self, id: &str, monitor: isize, order: PreviewOrder, position: impl Fn(&os::wins::Win) -> Option<os::wins::PreviewLocation>) -> Vec<&os::wins::Win> {
        let mut windows = self.windows_on(id, monitor);
        if order == PreviewOrder::Front && windows.len() > 1 {
            // The task list can briefly arrive in creation order after a
            // foreground event. Make "Front first" mean the window that was
            // actually clicked, not whichever order that snapshot happened to
            // use, while preserving the existing order for the remaining cards.
            if let Some(at) = windows.iter().position(|w| w.hwnd == self.active) {
                windows[..=at].rotate_right(1);
            }
        } else if order != PreviewOrder::Front && windows.len() > 1 {
            // Read each position once per list. Equal positions (e.g. maximized
            // windows) stay in opening order even when activation changes z-order.
            windows.sort_by_cached_key(|w| {
                let place = if order == PreviewOrder::Position { position(w) } else { None };
                (place.is_none(), place, self.opening_order.iter().position(|key| *key == (w.hwnd, w.pid)).unwrap_or(usize::MAX))
            });
            if order == PreviewOrder::Newest {
                // Unknown windows have no reliable creation timestamp. Keep
                // them at the end instead of letting a blanket reverse put
                // them before every known window.
                let known = windows.iter().position(|w| !self.opening_order.iter().any(|key| *key == (w.hwnd, w.pid))).unwrap_or(windows.len());
                windows[..known].reverse();
            }
        }
        windows
    }
    /// Activating a window changes stacking order, so use a stable order even under "Front first".
    pub fn wheel_target(&self, id: &str, monitor: isize, steps: i32) -> Option<isize> {
        self.wheel_from(id, monitor, steps, self.active)
    }
    pub fn wheel_from(&self, id: &str, monitor: isize, steps: i32, current: isize) -> Option<isize> {
        let order = match self.cfg.bar.preview_order {
            PreviewOrder::Front => PreviewOrder::Oldest,
            order => order,
        };
        let windows = self.ordered_windows(id, monitor, order);
        if windows.len() < 2 || steps == 0 {
            return None;
        }
        let at = windows.iter().position(|w| w.hwnd == current);
        let start = at.map_or(if steps > 0 { 0 } else { -1 }, |i| i as i32);
        let next = (start - steps).rem_euclid(windows.len() as i32) as usize;
        (at != Some(next)).then_some(windows[next].hwnd)
    }
    /// Of the small things that change the pill says only the last one.
    pub fn hush(&mut self) {
        self.level_held = false;
        self.light_monitor = None;
        self.player_wheel = None;
        self.copy_notice = None;
        (self.volume_until, self.light, self.hint, self.keyboard_until) = (None, None, None, None);
    }

    pub fn cancel_restore(&mut self) {
        if self.hint.as_ref().is_some_and(|h| h.restore.is_some()) {
            self.hint = None;
        }
    }

    /// Only a change of the confirmed endpoint can start an offer. Repeated volume
    /// and device notifications can invalidate it but must never extend its life.
    pub fn output_changed(&mut self, previous: &str, now: Instant) {
        use crate::ui::g;
        if self.hint.as_ref().and_then(|h| h.restore.as_ref()).is_some_and(|r| !r.valid(&self.sound.device, &self.sound.devices, now)) {
            self.cancel_restore();
        }
        if previous.is_empty() || previous == self.sound.device || self.sound.device.is_empty() {
            return;
        }
        let Some(current) = self.sound.devices.iter().find(|d| d.id == self.sound.device) else { return };
        let old = self.sound.devices.iter().find(|d| d.id == previous && current.id == self.cfg.pill.return_from);
        let (device, what, until, restore) = if let Some(old) = old {
            let until = now + Duration::from_secs(self.cfg.alerts.seconds.into());
            let restore = os::audio::Restore { from: current.id.clone(), to: old.id.clone(), until };
            (old, tr("Switch back to {}").replace("{}", &old.name), until, Some(restore))
        } else if self.cfg.pill.changes {
            (current, current.name.clone(), now + Duration::from_millis(1800), None)
        } else {
            return;
        };
        let glyph = if device.headphones { g::HEADPHONES } else { g::SPEAKER };
        self.hush();
        self.hint = Some(Hint { glyph, what, how: "", until, restore });
    }

    /// Two screens may still have the same button painted. Only the first click wins.
    pub fn take_restore(&mut self, until: Instant, now: Instant) -> Option<os::audio::Restore> {
        let hint = self.hint.as_ref().filter(|h| h.until == until)?;
        let back = hint.restore.clone()?;
        self.hint = None;
        (back.from == self.cfg.pill.return_from && back.valid(&self.sound.device, &self.sound.devices, now)).then_some(back)
    }
    /// Switching 中/英 in a single input method leaves the layout and profile unchanged.
    /// A different foreground window, or recovering from a missing IME reply, isn't a switch.
    pub fn update_keyboard(&mut self, now: os::keyboard::Now, visible: bool) -> Option<String> {
        let was = std::mem::replace(&mut self.keyboard, now);
        let now = &self.keyboard;
        if !visible || !self.cfg.status.keyboard_pill || was.window != now.window || now.window == 0 || was.current.id == 0 || now.layout().is_none() {
            self.keyboard_until = None;
            return None;
        }
        let mode_changed = matches!((was.sign, now.sign), (Some(a), Some(b)) if a != b);
        if was.current == now.current && !mode_changed || now.refused {
            return None;
        }
        let layout = now.layout()?;
        let name = match now.sign {
            Some(mode) => format!("{} · {mode}", layout.name),
            None => layout.name.clone(),
        };
        self.hush();
        self.keyboard_until = Some(Instant::now() + Duration::from_millis(1500));
        Some(name)
    }
    /// The music, if the pill is to show it.
    pub fn music(&self) -> Option<&os::media::Track> {
        self.track.as_ref().filter(|t| self.heard(t))
    }
    pub fn needs_lyric_time(&self) -> bool {
        self.cfg.pill.lyrics && self.tab == Tab::Lyrics && self.music().is_some_and(|t| t.playing && t.duration <= 0.)
    }
    pub fn music_width(&self, monitor: isize) -> Option<f32> {
        self.held_music.filter(|&(id, _)| id == monitor).map(|(_, width)| width)
    }
    pub fn player_programs(&self, source: &str) -> (impl Iterator<Item = (&str, &str)> + Clone, &str) {
        let app = self.apps.iter().find(|a| a.id.eq_ignore_ascii_case(source));
        let windows = self.wins.iter().flat_map(|w| [w.aumid.as_str(), self.owner.get(&w.hwnd).map_or("", String::as_str)].map(|id| (id, w.exe.as_str())));
        let programs = windows.chain(app.map(|a| (a.id.as_str(), a.target.as_str())));
        (programs, app.map_or("", |a| a.place.trim_end_matches('\\')))
    }
    pub fn turn_player(&mut self, monitor: isize, delta: i32, now: Instant) -> Option<os::audio::Cmd> {
        let t = self.track.as_ref()?;
        let until = now + Duration::from_millis(1100);
        let mut wheel = self.player_wheel.filter(|w| w.until > now && w.monitor == monitor && w.revision == t.revision).unwrap_or(PlayerWheel {
            gesture: now,
            revision: t.revision,
            monitor,
            remainder: 0,
            until,
            level: None,
        });
        wheel.until = until;
        let delta = wheel.remainder.saturating_add(delta);
        wheel.remainder = delta % 60;
        self.player_wheel = Some(wheel);
        let by = delta / 60;
        if by == 0 {
            return None;
        }
        let (programs, place) = self.player_programs(&t.app);
        let paths = programs.filter(|(id, path)| !path.is_empty() && id.eq_ignore_ascii_case(&t.app)).map(|(_, path)| path.into()).collect();
        let player = os::audio::Player { gesture: wheel.gesture, source: t.app.clone(), paths, place: place.into() };
        Some(os::audio::Cmd::PlayerStep(player, by))
    }
    pub fn confirm_player(&mut self, gesture: Instant, level: Option<f32>) {
        if let Some(w) = self.player_wheel.as_mut().filter(|w| w.gesture == gesture) {
            w.level = Some(level);
        }
    }
    pub fn player_level(&self, monitor: isize) -> Option<Option<f32>> {
        let w = self.player_wheel?;
        if self.cfg.pill.player_wheel && w.monitor == monitor && w.until > Instant::now() && w.revision == self.track.as_ref()?.revision {
            w.level
        } else {
            None
        }
    }
    pub fn music_panel(&self) -> What {
        if self.cfg.pill.player || self.cfg.pill.compact {
            What::Player
        } else {
            What::Home
        }
    }
    fn heard(&self, t: &os::media::Track) -> bool {
        let pill = &self.cfg.pill;
        pill.music && if pill.only_selected { pill.selected.contains(&t.app) } else { !pill.quiet.contains(&t.app) }
    }
    fn lyric_time(&self) -> Option<f64> {
        Some(self.music()?.lyric_time() + f64::from(self.cfg.pill.lyric_offset) / 1000.)
    }
    pub fn lyric_ink(&self, pal: Palette) -> Color {
        if let Some(mut ink) = Color::parse(&self.cfg.pill.lyric_colour).filter(|_| pal.edge.is_none()) {
            for _ in 0..10 {
                if ink.contrast(pal.solid) >= 4.5 {
                    return ink;
                }
                ink = ink.mix(pal.text, 0.15);
            }
        }
        pal.text
    }
    /// The number of the line that is being sung.
    pub fn line(&self) -> Option<usize> {
        lyrics::line_at(self.lyrics.as_ref()?, self.lyric_time()?)
    }
    /// Wake just after the next displayed lyric boundary.
    pub fn next_line(&self) -> Option<u64> {
        let lines = self.lyrics.as_ref()?;
        let now = self.lyric_time()?;
        let next = lines.get(lines.partition_point(|l| l.at <= now))?;
        Some((((next.at - now) * 1000.0 / self.music()?.rate) as u64).saturating_add(5))
    }
    pub fn notice_choices(&self) -> Vec<(String, bool, Act)> {
        use smooth_core::config::TellOn;
        let alerts = &self.cfg.alerts;
        let mut items = Vec::new();
        for (mode, label) in [(TellOn::All, tr("All screens")), (TellOn::Main, tr("Main screen")), (TellOn::Used, tr("Follow the active window")), (TellOn::Pointer, tr("The one the pointer is on"))] {
            let act = Act::Set(Rc::new(move |c| {
                c.alerts.display.clear();
                c.alerts.screen = mode;
            }));
            items.push((label.to_string(), alerts.display.is_empty() && alerts.screen == mode, act));
        }
        for d in self.displays.iter().filter(|d| self.bars.contains(&d.monitor) && !d.key.is_empty()) {
            let selected = !alerts.display.is_empty() && d.outputs().any(|k| k == alerts.display);
            let key = d.key.clone();
            let act = Act::Set(Rc::new(move |c| c.alerts.display.clone_from(&key)));
            items.push((d.name.clone(), selected, act));
        }
        items
    }

    /// Resolve a named screen at draw time: monitor handles change on hotplug.
    fn notice_on(&self, monitor: isize, selected: Option<isize>) -> bool {
        let key = &self.cfg.alerts.display;
        if key.is_empty() {
            selected.is_none_or(|m| m == monitor)
        } else {
            self.bars.contains(&monitor) && self.displays.iter().any(|d| d.monitor == monitor && d.outputs().any(|k| k == key))
        }
    }

    /// Is this a screen that tells about what is new?
    pub fn tells(&self, monitor: isize) -> bool {
        self.notice_on(monitor, self.told_on) && !self.private_previews(monitor)
    }
    /// Reuse the actual notice, including its screen choice and expiry. Do
    /// not identify senders on private screens or for local timer/preview cards.
    pub fn highlighted_sender(&self, monitor: isize) -> Option<String> {
        let alerts = &self.cfg.alerts;
        if !alerts.highlight_sender || !alerts.in_pill || alerts.do_not_disturb || self.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none()) {
            return None;
        }
        let t = self.toast.as_ref().filter(|t| t.to == To::Sender && t.active(Instant::now()) && self.tells(monitor))?;
        let id = self.sender(&t.note);
        (!id.is_empty() && !self.sender_muted(&id) && !self.sender_muted(&t.note.aumid)).then_some(id)
    }
    pub fn session_counts(&self, monitor: isize) -> impl Iterator<Item = (Phase, usize)> + '_ {
        let by = if self.private_previews(monitor) { Agents::Off } else { self.cfg.alerts.local_agents };
        self.sessions.attention(by)
    }
    pub fn read_sessions(&mut self, ids: &[SessionId]) {
        for &id in ids {
            if self.sessions.mark_read(id) {
                self.toast.take_if(|t| t.to == To::LocalSession(id));
            }
        }
    }
    pub fn session_target(&self, e: &smooth_core::agents::SessionEvent) -> Option<Act> {
        if let Some(link) = e.codex_thread() {
            return self.app("OpenAI.Codex_2p2nqsd0c76g0!App").map(|_| Act::Url(link));
        }
        let pid = e.window_pid?;
        let mut choices = self.wins.iter().filter(|w| w.pid == pid && e.window_handle.is_none_or(|h| h == w.hwnd));
        let h = choices.next()?.hwnd;
        (choices.next().is_none() && os::wins::pid(os::util::hwnd(h)) == pid).then_some(Act::Window(h))
    }
    pub fn notice_corner(&self) -> Corner {
        if matches!(self.toast.as_ref().map(|t| &t.to), Some(To::LocalSession(_))) {
            Corner::TopIsland
        } else {
            self.cfg.alerts.card
        }
    }
    /// Where this screen shows a separate notification while it is active.
    pub fn card(&self, monitor: isize) -> Option<Corner> {
        let there = self.tells(monitor) && self.toast.as_ref().is_some_and(|t| t.active(Instant::now()));
        let corner = match self.notice_corner() {
            Corner::Off if !self.cfg.pill.visible => Corner::BottomRight,
            c => c,
        };
        Some(corner).filter(|c| there && *c != Corner::Off)
    }
    pub fn battery_change(&self, monitor: isize, pill: bool) -> Option<BatteryChange> {
        let news = self.battery_news?;
        let (spot, until) = news.shown?;
        let here = if pill { BatterySpot::Pill(monitor) } else { BatterySpot::Status(monitor) };
        (spot == here && until > Instant::now()).then_some(news.change)
    }
    /// Don't revive a level that expired before the pointer arrived. Give the
    /// user a full interval to return after releasing the slider or leaving.
    pub fn hold_level(&mut self, hold: bool, now: Instant) -> Option<Instant> {
        if self.level_held == hold {
            return None;
        }
        let until = self.volume_until.as_mut().or_else(|| self.light.as_mut().map(|l| &mut l.1))?;
        if hold && *until <= now {
            return None;
        }
        self.level_held = hold;
        if hold {
            return None;
        }
        *until = now + crate::input::LEVEL;
        Some(*until)
    }
    /// What the pill of that screen shows.
    pub fn pill(&self, monitor: isize) -> Pill {
        if !self.cfg.pill.visible {
            return Pill::Idle;
        }
        let now = Instant::now();
        if self.volume_until.is_some_and(|t| self.level_held || t > now) {
            Pill::Volume
        } else if self.light.is_some_and(|l| self.level_held || l.1 > now) {
            Pill::Light
        } else if self.keyboard_until.is_some_and(|t| t > now) && self.keyboard.layout().is_some() {
            Pill::Keyboard
        } else if self.hint.as_ref().is_some_and(|h| h.until > now) {
            Pill::Hint
        } else if self.battery_change(monitor, true).is_some() {
            Pill::Battery
        } else {
            let below = self.pill_below(monitor);
            if self.copy_notice.is_some_and(|(until, screen)| until > now && self.notice_on(monitor, screen))
                && self.cfg.feeds.copy_hint
                && self.cfg.feeds.clipboard
                && !self.private_previews(monitor)
                && self.keys.is_none()
                && !matches!(below, Pill::Shot | Pill::Toast | Pill::Code)
            {
                Pill::Copied
            } else {
                below
            }
        }
    }
    pub fn folded_cover(&self, monitor: isize) -> bool {
        self.cfg.pill.cover_only && self.keys.is_none_or(|k| k.monitor != monitor) && self.song_until.is_none_or(|end| end <= Instant::now())
    }
    /// What it shows when that moment is over.
    pub fn pill_below(&self, monitor: isize) -> Pill {
        let now = Instant::now();
        let music = self.music().filter(|t| !self.cfg.pill.brief || (t.playing && self.song_until.is_some_and(|end| end > now)));
        let toast = self.toast.as_ref().filter(|t| t.active(now) && self.tells(monitor) && self.notice_corner() == Corner::Off).map(|t| t.until);
        let shot = self.shot.map(|s| s.until).filter(|t| *t > now && !self.private_previews(monitor));
        if shot.is_some() && shot > toast {
            // Of these two whichever came last.
            Pill::Shot
        } else if toast.is_some() {
            Pill::Toast
        } else if self.tells(monitor) && self.code.as_ref().is_some_and(|c| c.until > now) {
            Pill::Code
        } else if self.live.is_some() {
            Pill::Live
        } else if music.is_some() && self.song_until.is_some_and(|t| t > now) {
            Pill::Media
        } else if self.timer.is_some() {
            Pill::Timer
        } else if music.is_some_and(|t| t.playing || self.keys.is_some_and(|k| k.hold)) {
            Pill::Media
        } else if let Some((start, title)) = self.next_event() {
            Pill::Next(start, title.into())
        } else if !self.busy_agents().is_empty() {
            Pill::Agents
        } else if music.is_some() && self.gives_way().is_none_or(|t| t > now) {
            Pill::Media
        } else {
            Pill::Idle
        }
    }
    /// Between two songs Windows reports a pause, or nothing at all, for a moment. Whether that is worth waiting for: the
    /// pill would show something else in between. `open`: somebody is looking at the button, which must answer at once.
    pub fn between_songs(&self, next: Option<&os::media::Track>, open: bool) -> bool {
        let Some(now) = &self.track else { return false };
        let Some(next) = next else { return true };
        !self.cfg.pill.brief
            && !open
            && now.playing
            && !next.playing
            && now.app == next.app
            && ((self.cfg.home.new_songs && self.heard(now)) || self.next_event().is_some() || !self.busy_agents().is_empty())
    }
    /// How long the pill shows what has become of the music, if that is news.
    pub fn song_news(&self, next: Option<&os::media::Track>) -> Option<Duration> {
        let is = next.filter(|t| self.heard(t))?;
        let brief = self.cfg.pill.brief;
        let timeout = Duration::from_secs(self.cfg.alerts.seconds.into());
        let Some(was) = self.track.as_ref() else {
            return (brief && is.playing).then_some(timeout);
        };
        let live = was.duration <= 0.0 && is.duration <= 0.0;
        let changed = was.app != is.app || (!live && (&was.title, &was.artist) != (&is.title, &is.artist));
        if brief {
            (is.playing && (!was.playing || changed)).then_some(timeout)
        } else if !self.cfg.home.new_songs {
            None
        } else if changed {
            is.playing.then_some(Duration::from_millis(2500))
        } else {
            (was.playing != is.playing && (live || !was.jumped(is))).then_some(Duration::from_millis(1500))
        }
    }
    pub fn announce_song(&mut self, next: Option<&os::media::Track>, now: Instant) -> bool {
        if self.cfg.pill.brief && !next.is_some_and(|t| t.playing && self.heard(t)) {
            self.song_until = None;
            self.keys = None;
            return false;
        }
        // In brief mode the deadline still applies while pointing at playback controls.
        if let Some(d) = self.song_news(next).filter(|_| self.cfg.pill.brief || self.keys.is_none()) {
            self.song_until = Some(now + d);
            return self.keys.is_none();
        }
        false
    }
    /// When silent music leaves the pill to what the user has chosen to see there. The greeting has always waited for its end.
    pub fn gives_way(&self) -> Option<Instant> {
        self.silent.filter(|_| self.cfg.pill.at_rest != AtRest::Greeting).map(|t| t + SILENCE)
    }
    /// Whether the pill stays off the bar, as it has nothing to say.
    pub fn pill_away(&self, monitor: isize) -> bool {
        !self.cfg.pill.visible || self.cfg.pill.at_rest == AtRest::Nothing && self.pill(monitor) == Pill::Idle
    }
    /// Temporary messages still need their own permission to interrupt full screen.
    pub fn keep_fullscreen_pill(&self, monitor: isize, game: bool) -> bool {
        if game || !self.cfg.pill.over_full || !self.cfg.pill.detached() || self.private_previews(monitor) {
            return false;
        }
        match self.pill(monitor) {
            Pill::Idle => self.cfg.pill.at_rest != AtRest::Nothing,
            Pill::Media | Pill::Timer | Pill::Live | Pill::Next(..) | Pill::Agents => true,
            _ => false,
        }
    }
    /// T3 Code, if it is installed.
    pub fn t3(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.name.starts_with("T3 Code"))
    }
    /// The agents that wait for the user, or else those at work, if that is of interest.
    pub fn busy_agents(&self) -> Vec<&Agent> {
        let all = || self.agents.iter().flatten();
        let waiting: Vec<_> = all().filter(|a| a.phase.waits()).collect();
        if waiting.is_empty() && self.cfg.alerts.agents == Agents::All {
            all().filter(|a| a.phase == Phase::Working).collect()
        } else {
            waiting
        }
    }
    pub fn show_badges(&self) -> bool {
        self.cfg.bar.badges && (!self.cfg.bar.follow_badges || self.windows_badges)
    }
    /// What an app wears on its icon: the picture of its first window that has one, or else its number.
    pub fn badge(&self, t: &Task) -> Option<Badge> {
        let count = || (self.cfg.bar.window_counts && t.windows.len() > 1).then(|| Badge::Number(t.windows.len().to_string()));
        if !self.show_badges() {
            return count();
        }
        if let Some(f) = folders::of_key(&t.id).and_then(|id| self.bar_folder(id)) {
            // A window count is a fallback, never add it to unread messages.
            let mut sum = None;
            for id in &f.apps {
                let Some(member) = self.tasks.iter().find(|a| a.id == *id) else { continue };
                let task = Task { id: id.clone(), pinned: true, windows: member.windows.iter().copied().filter(|h| t.windows.contains(h)).collect() };
                if let Some(badge) = self.app_badge(&task) {
                    let Badge::Number(text) = badge else { return Some(Badge::Number(String::new())) };
                    let Ok(n) = text.parse::<u32>() else { return Some(Badge::Number(String::new())) };
                    sum = Some(n.saturating_add(sum.unwrap_or(0)));
                }
            }
            return sum.map(|n| Badge::Number(if n > 99 { "99+".into() } else { n.to_string() })).or_else(count);
        }
        self.app_badge(t).or_else(count)
    }
    fn app_badge(&self, t: &Task) -> Option<Badge> {
        let number = |id: &str| self.numbers.get(&id.to_lowercase()).cloned();
        let of_window = || self.wins.iter().filter(|w| t.windows.contains(&w.hwnd)).find_map(|w| number(&w.aumid));
        let picture = t.windows.iter().find_map(|w| self.badges.get(w)).cloned();
        picture.map(Badge::Picture).or_else(|| number(&t.id).or_else(of_window).map(Badge::Number))
    }
    /// A normal zero is often an idle window. Don't let it mask a sibling's
    /// download or generate a row forever. Paused and failed zeroes matter.
    fn task_progress(&self, h: &isize) -> Option<os::tray::Progress> {
        self.progress.get(h).copied().filter(|p| p.percent > 0 || p.pace != os::tray::Pace::Going)
    }
    /// How far an app is with something; of several windows the one that will take longest.
    pub fn progress(&self, t: &Task) -> Option<os::tray::Progress> {
        if !self.cfg.bar.badges || !self.cfg.bar.progress_marks {
            return None;
        }
        t.windows.iter().filter_map(|w| self.task_progress(w)).min_by_key(|p| p.percent)
    }
    /// Reports belong to windows, not apps. Follow taskbar order rather than
    /// sorting by percent: a row must not move underneath an incoming click.
    pub fn progress_rows(&self, monitor: isize) -> Vec<(&os::wins::Win, &str, os::tray::Progress)> {
        if self.progress.is_empty() || !self.replaces_taskbar() {
            return Vec::new();
        }
        let own = self.own_only(monitor);
        let mut rows = Vec::new();
        for task in &self.tasks {
            for h in &task.windows {
                let Some(p) = self.task_progress(h) else { continue };
                if self.away.contains(h) {
                    continue;
                }
                if let Some(w) = self.wins.iter().find(|w| w.hwnd == *h && (!own || self.belongs(w, monitor))) {
                    rows.push((w, task.id.as_str(), p));
                }
            }
        }
        rows
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains_key(w))
            || !t.windows.is_empty() && self.t3().is_some_and(|a| self.stands_in(&a.id) == t.id) && self.agents.iter().flatten().any(|a| a.phase.waits())
    }
    /// The first event starting within the hour, own ones included.
    fn next_event(&self) -> Option<(i64, &str)> {
        let events = self.events.iter().filter(|e| !e.all_day).map(|e| (e.start, e.title.as_str()));
        let own = self.own.iter().filter(|e| !e.is_all_day()).map(|e| (e.start, e.title.as_str()));
        events.chain(own).filter(|e| (self.now - 300..=self.now + 3600).contains(&e.0)).min_by_key(|e| e.0)
    }
    /// The address of the video call that starts then, once it is time to go there.
    pub fn call(&self, start: i64) -> Option<&String> {
        self.events.iter().filter(|e| e.start == start && start - self.now <= 600).find_map(|e| e.link.as_ref())
    }
    /// What there is on one day: events of the calendars, and own ones with their numbers.
    fn planned(&self, day: Date) -> (impl Iterator<Item = &Event>, impl Iterator<Item = (usize, &OwnEvent)>) {
        let (a, b) = (day.at(0), day.add(1).at(0));
        (self.events.iter().filter(move |e| e.start < b && e.end.max(e.start + 1) > a), self.own.iter().enumerate().filter(move |(_, e)| e.start >= a && e.start < b))
    }
    fn event_colour(&self, event: &Event) -> Option<Color> {
        if self.pal.edge.is_some() {
            return None;
        }
        if self.cfg.feeds.china_holidays {
            match event.china_holiday() {
                Some(Holiday::Work) => return Some(self.pal.warn),
                Some(Holiday::Off) => return Some(self.pal.good),
                None => {}
            }
        }
        calendar_ink(self.pal, self.cfg.feeds.calendar_colour(event.calendar?))
    }
    /// A make-up day takes precedence over a longer holiday from another calendar.
    pub fn holiday(&self, day: Date) -> Option<(Holiday, &str)> {
        if !self.cfg.feeds.china_holidays {
            return None;
        }
        let mut off = None;
        for e in self.planned(day).0 {
            match e.china_holiday() {
                Some(Holiday::Work) => return Some((Holiday::Work, &e.title)),
                Some(Holiday::Off) => off = Some((Holiday::Off, e.title.as_str())),
                None => {}
            }
        }
        off
    }
    pub fn month_in(&self, year: i32, month: u8) -> Date {
        self.day.add_months((year - self.day.y) * 12 + i32::from(month) - i32::from(self.day.m))
    }
    /// One bit per day. Build only when entering or paging the overview, or when events change.
    pub fn refresh_year(&mut self) {
        let Some(year) = self.year else { return };
        let first = Date::new(year, 1, 1).days();
        let end = Date::new(year + 1, 1, 1).days();
        let mut marks = [0; 12];
        let mut mark = |d: Date| marks[d.m as usize - 1] |= 1u32 << (d.d - 1);
        for e in &self.events {
            let from = Date::of(e.start).days().max(first);
            let until = (Date::of(e.end.saturating_sub(1).max(e.start)).days() + 1).min(end);
            for day in from..until {
                mark(Date::from_days(day));
            }
        }
        for d in self.own.iter().map(|e| Date::of(e.start)).filter(|d| d.y == year) {
            mark(d);
        }
        self.year_marks = marks;
    }
    /// The day view and month grid use the same source, even for recurring or multi-day events.
    pub fn marks(&self, day: Date) -> impl Iterator<Item = Option<Color>> + '_ {
        let (events, own) = self.planned(day);
        events.map(|e| self.event_colour(e)).chain(own.map(|_| None))
    }
    /// Events of one day, own ones included, in order.
    pub fn agenda(&self, day: Date) -> Vec<Entry> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let (events, own) = self.planned(day);
        let mut v: Vec<_> =
            events.map(|e| (if e.all_day { a } else { e.start }, if e.all_day { b } else { e.end }, e.title.clone(), e.place.clone(), None, e.link.clone(), self.event_colour(e))).collect();
        v.extend(own.map(|(i, e)| {
            let (start, end) = if e.is_all_day() { (a, b) } else { (e.start, e.start) };
            (start, end, e.title.clone(), String::new(), Some(i), None, None)
        }));
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v
    }
    /// The day so many leaves of the calendar further: months when a `whole` one is open, otherwise weeks.
    pub fn leaf(&self, n: i64, whole: bool) -> Date {
        if whole {
            self.day.add_months(n as i32)
        } else {
            self.day.add(n * 7)
        }
    }
    /// The Windows listener replaces its own snapshot, not local reminders.
    pub fn set_windows_notes(&mut self, mut incoming: Vec<os::notify::Note>) {
        incoming.extend(self.notes.drain(..).filter(|n| n.id > u64::from(u32::MAX)));
        incoming.sort_by_key(|n| std::cmp::Reverse(n.at));
        self.notes = incoming;
        self.prune_notices(&[]);
    }
    pub fn quiet_mode(&self) -> bool {
        self.cfg.alerts.do_not_disturb || self.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none())
    }
    /// A replacement must pass the arrival filters (including code extraction)
    /// again. Never show the old text or keep its click target alive.
    pub fn prune_notices(&mut self, replaced: &[u64]) {
        let alerts = &self.cfg.alerts;
        let quiet = self.quiet_mode();
        if quiet || !alerts.codes {
            self.code = None;
        }
        let enabled = !self.notes_denied && alerts.in_pill && !quiet;
        let keep = |id| enabled && !replaced.contains(&id) && self.notes.iter().any(|n| n.id == id && !self.sender_muted(&n.aumid));
        let pending = self.pending_notes.iter().copied().filter(|(id, _)| keep(*id)).collect();
        if self.toast.as_ref().is_some_and(|t| t.note.windows_id().is_some() && !keep(t.note.id) || t.to == To::Sender && self.sender_muted(&t.note.aumid)) {
            self.toast = None;
        }
        self.pending_notes = pending;
    }
    pub fn end_preview(&mut self) {
        self.toast.take_if(|t| t.to == To::Preview);
    }
    pub fn waiting(&self) -> bool {
        !self.pending_notes.is_empty()
    }
    /// The screenshot card replaces the Snipping Tool banner, not its history.
    pub fn replace_snip_banner(&mut self) {
        let snip = |n: &os::notify::Note| n.aumid.starts_with(crate::clips::SNIPPING);
        self.toast.take_if(|t| snip(&t.note));
        self.pending_notes.retain(|(id, _)| !self.notes.iter().any(|n| n.id == *id && snip(n)));
    }
    pub fn wait_for_notice(&mut self, id: u64, now: Instant, visible: bool) {
        self.pending_notes.retain(|(other, end)| *other != id && end.is_none_or(|t| t > now));
        if self.pending_notes.len() == 6 {
            self.pending_notes.pop_front();
        }
        self.pending_notes.push_back((id, visible.then(|| now + Duration::from_secs(30))));
    }
    /// Start the queue timeout only for messages received while away. Never
    /// renew older, already visible messages or suppress an interactive banner.
    pub fn resume_notices(&mut self, now: Instant) -> bool {
        let mut ordinary = false;
        let mut interactive = false;
        for (id, end) in &mut self.pending_notes {
            if end.is_none() {
                *end = Some(now + Duration::from_secs(30));
                if let Some(n) = self.notes.iter().find(|n| n.id == *id) {
                    ordinary |= !n.asks;
                    interactive |= n.asks;
                }
            }
        }
        ordinary && !interactive
    }
    fn queued_note(&self, id: u64, end: Option<Instant>, now: Instant) -> Option<&os::notify::Note> {
        if end? <= now {
            return None;
        }
        let n = self.notes.iter().find(|n| n.id == id && !self.sender_muted(&n.aumid))?;
        // An update may have acquired sensitive text in place.
        if self.cfg.alerts.codes && smooth_core::codes::find(&format!("{}\n{}", n.title, n.body)).is_some() {
            return None;
        }
        Some(n)
    }
    /// The queue still advances one message at a time. Only borrow current
    /// Windows text, never pin a stale copy for an expanded stack.
    pub fn stacked_notes(&self, now: Instant) -> impl Iterator<Item = &os::notify::Note> {
        let alerts = &self.cfg.alerts;
        let show = alerts.stack
            && alerts.in_pill
            && alerts.card == Corner::TopIsland
            && !self.notes_denied
            && !alerts.do_not_disturb
            && self.code.is_none()
            && !self.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none())
            && self.toast.as_ref().is_some_and(|t| t.to == To::Sender && t.note.windows_id().is_some());
        self.pending_notes.iter().filter_map(move |&(id, end)| self.queued_note(id, end, now)).take(if show { 2 } else { 0 })
    }
    /// Reading a queued message must not dismiss the one above it.
    pub fn read_banner(&mut self, id: u64) -> bool {
        if self.toast.take_if(|t| t.note.id == id && t.to == To::Sender).is_some() {
            return true;
        }
        if !self.stacked_notes(Instant::now()).any(|n| n.id == id) {
            return false;
        }
        self.pending_notes.retain(|(other, _)| *other != id);
        true
    }
    pub fn next_notice(&mut self, now: Instant, quiet: bool) -> Option<os::notify::Note> {
        if quiet || self.notes_denied || !self.cfg.alerts.in_pill {
            self.pending_notes.clear();
            return None;
        }
        while let Some((id, end)) = self.pending_notes.pop_front() {
            if let Some(n) = self.queued_note(id, end, now) {
                return Some(n.clone());
            }
        }
        None
    }
    pub fn remove_note(&mut self, id: u64) -> Option<u32> {
        let windows = self.note(id).and_then(os::notify::Note::windows_id);
        self.pending_notes.retain(|(other, _)| *other != id);
        self.notes.retain(|n| n.id != id);
        windows
    }
    /// Check the entire lead window rather than the last displayed clock
    /// value. Opening Home, a delayed feed and the seconds hand can all race
    /// the minute tick. Dismissal must not make a reminder eligible again.
    pub fn file_reminders(&mut self, now: i64, utc: i64) -> Option<os::notify::Note> {
        let before = self.cfg.home.remind_minutes * 60;
        self.reminded.retain(|(start, _, _)| *start >= now - 86_400);
        if before == 0 {
            return None;
        }
        let calendar = self.events.iter().filter(|e| !e.all_day).map(|e| (e.start, e.calendar, &e.title, e.place.as_str(), e.link.as_ref()));
        let own = self.own.iter().filter(|e| !e.is_all_day()).map(|e| (e.start, None, &e.title, "", None));
        let mut due: Vec<_> = calendar.chain(own).filter(|e| smooth_core::date::reminder_window(e.0, before, now)).collect();
        due.sort_by_key(|e| e.0);
        let mut batch = vec![];
        for (start, source, title, place, link) in due {
            if !self.reminded.insert((start, source, title.clone())) {
                continue;
            }
            self.last_local_note += 1;
            let when = self.clock(smooth_core::date::minutes(start));
            batch.push(os::notify::Note {
                id: self.last_local_note,
                app: smooth_core::APP.into(),
                aumid: String::new(),
                title: title.clone(),
                body: if place.is_empty() { when } else { format!("{when}  {place}") },
                at: utc,
                face: None,
                link: link.cloned(),
                source: None,
                tray: None,
                asks: false,
            });
        }
        let first = batch.first()?.clone();
        self.notes.splice(0..0, batch);
        // Bound the session history without trimming Windows notifications.
        let mut local = 0;
        self.notes.retain(|n| {
            if n.id <= u64::from(u32::MAX) {
                return true;
            }
            local += 1;
            local <= 128
        });
        Some(first)
    }
    /// The one on show first: it may know about a tray icon.
    pub fn note(&self, id: u64) -> Option<&os::notify::Note> {
        self.toast.iter().map(|t| &t.note).chain(&self.notes).find(|n| n.id == id)
    }
    pub fn read_todo(&mut self, index: Option<usize>) {
        self.drafts.remove(&Field::TodoEdit);
        self.reading_todo = index.filter(|&i| i < self.todos.len());
    }
    pub fn editing_todo(&self) -> bool {
        self.drafts.contains_key(&Field::TodoEdit)
    }
    pub fn todo_detail(&self) -> Option<&str> {
        let todo = self.todos.get(self.reading_todo?)?;
        Some(if self.editing_todo() { self.draft(Field::TodoEdit) } else { &todo.text })
    }
    pub fn edit_todo(&mut self, edit: bool) {
        self.drafts.remove(&Field::TodoEdit);
        if let Some(text) = self.todo_detail().filter(|_| edit) {
            self.drafts.insert(Field::TodoEdit, TextBox::new(text));
        }
    }
    pub fn save_todo(&mut self) -> bool {
        let Some(todo) = self.reading_todo.and_then(|i| self.todos.get_mut(i)) else { return false };
        let Some(draft) = self.drafts.get(&Field::TodoEdit) else { return false };
        if draft.composing() || draft.text.trim().is_empty() {
            return false;
        }
        // An edit is literal, even when it starts with a date or time.
        todo.text = draft.text.trim().to_string();
        self.edit_todo(false);
        true
    }
    pub fn delete_todo(&mut self, index: usize) {
        if index < self.todos.len() {
            self.todos.remove(index);
            match self.reading_todo {
                Some(i) if i == index => self.read_todo(None),
                Some(i) if i > index => self.reading_todo = Some(i - 1),
                _ => {}
            }
        }
    }
    pub fn reading(&self) -> Option<&os::notify::Note> {
        let id = self.reading_id.filter(|_| self.tab == Tab::Notes && (self.cfg.home.notifications || self.cfg.bar.zone(Island::Notifications).is_some()))?;
        self.notes.iter().find(|n| n.id == id)
    }
    pub fn unread(&self) -> usize {
        self.notes.len()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    #[test]
    fn keyboard_pill_announces_only_confirmed_changes_in_the_same_window() {
        let mut st = with(vec![]);
        let layout = smooth_core::keyboard::Layout { id: 0x804, language: "zh".into(), name: "拼音".into(), ..Default::default() };
        let mut now = os::keyboard::Now { window: 1, current: layout.choice(), layouts: vec![layout], sign: Some("中"), refused: false };
        assert_eq!(st.update_keyboard(now.clone(), true), None);
        now.sign = Some("英");
        assert_eq!(st.update_keyboard(now.clone(), true).as_deref(), Some("拼音 · 英"));
        let end = st.keyboard_until;
        assert!(matches!(st.pill(1), Pill::Keyboard));
        assert_eq!(st.update_keyboard(now.clone(), true), None);
        assert_eq!(st.keyboard_until, end);
        now.window = 2;
        now.sign = Some("中");
        assert_eq!(st.update_keyboard(now.clone(), true), None);
        assert!(st.keyboard_until.is_none());
        for mode in [None, Some("英")] {
            now.sign = mode;
            assert_eq!(st.update_keyboard(now.clone(), true), None);
        }
        now.sign = Some("中");
        assert_eq!(st.update_keyboard(now.clone(), false), None);
        st.cfg.status.keyboard_pill = false;
        now.sign = Some("英");
        assert_eq!(st.update_keyboard(now.clone(), true), None);
        st.cfg.status.keyboard_pill = true;
        now.layouts[0] = smooth_core::keyboard::Layout { id: 0x409, name: "English".into(), ..Default::default() };
        now.current = now.layouts[0].choice();
        now.sign = None;
        assert_eq!(st.update_keyboard(now, true).as_deref(), Some("English"));
    }

    fn with(apps: Vec<os::apps::App>) -> State {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.apps = apps;
        st
    }
    #[test]
    fn run_history_completes_a_prefix_restores_the_draft_and_forgets_in_flight_launches() {
        let mut history = RunHistory::default();
        for entry in ["notepad", "calc", "Notepad notes.txt", "calc"] {
            history.remember(0, entry.into());
        }
        assert_eq!(history.entries.len(), 3);
        assert_eq!(history.recall("NO", true).as_deref(), Some("Notepad notes.txt"));
        assert_eq!(history.recall("Notepad notes.txt", true).as_deref(), Some("notepad"));
        assert_eq!(history.recall("notepad", false).as_deref(), Some("Notepad notes.txt"));
        assert_eq!(history.recall("Notepad notes.txt", false).as_deref(), Some("NO"));
        assert_eq!(history.forget("NO"), None);
        assert_eq!(history.recall("NO", true).as_deref(), Some("Notepad notes.txt"));
        assert_eq!(history.forget("edited"), None);
        assert_eq!(history.forget("Notepad notes.txt").as_deref(), Some("NO"));
        history.remember(0, "Notepad notes.txt".into());
        assert_eq!(history.recall("NO", true).as_deref(), Some("notepad"));
        assert_eq!(history.recall("notepad", false).as_deref(), Some("NO"));
        assert_eq!(history.recall("", false).as_deref(), Some("calc"));
        history.clear();
        history.remember(0, "old".into());
        assert!(history.recall("", true).is_none());
    }
    #[test]
    fn movement_and_saving_follow_windows_unless_told_otherwise() {
        let mut st = with(vec![]);
        for windows in [true, false] {
            (st.look.animations, st.saver) = (windows, if windows { 2 } else { 0 });
            let mut now = |a, s| {
                (st.cfg.look.animations, st.cfg.look.saving) = (a, s);
                (st.moves(), st.saving())
            };
            assert_eq!(now(Animations::Windows, Saving::Windows), (windows, windows));
            assert_eq!(now(Animations::On, Saving::Always), (true, true));
            assert_eq!(now(Animations::Off, Saving::Never), (false, false));
        }
    }
    #[test]
    fn accent_cycle_follows_the_minute_and_preserves_the_manual_colour() {
        let mut st = with(vec![]);
        assert!(!st.cfg.look.auto_accent);
        st.cfg.look.accent = "#309883".into();
        let original = st.palette().accent;
        st.cfg.look.auto_accent = true;
        for dark in [false, true] {
            st.cfg.look.theme = if dark { smooth_core::config::Theme::Dark } else { smooth_core::config::Theme::Light };
            let mut seen = vec![];
            for minute in 0..12 {
                st.now = 60 * minute;
                let p = st.palette();
                assert!(p.accent.contrast(p.solid) > 3.);
                assert!(!seen.contains(&p.accent));
                seen.push(p.accent);
                st.now += 59;
                assert_eq!(p.accent, st.palette().accent);
            }
            st.now = 720;
            assert_eq!(st.palette().accent, seen[0]);
        }
        st.cfg.look.auto_accent = false;
        st.cfg.look.theme = smooth_core::config::Theme::Auto;
        assert_eq!(st.palette().accent, original);
    }
    #[test]
    fn overflow_swap_previews_both_places_and_cancels_without_saving() {
        let mut st = with(vec![]);
        for key in ["a", "b", "c"] {
            let mut icon = os::tray::Icon::default();
            icon.pin_key = key.into();
            icon.image = Some(std::sync::Arc::new(os::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }));
            st.tray.push(icon);
        }
        st.cfg.bar.tray_pins = vec!["a".into()];
        st.tray_drag = Some(TrayDrag { key: "c".into(), pinned: false, overflow: true, to: TrayDrop::Swap("a".into()) });
        assert_eq!(st.tray_pins(), [2]);
        assert_eq!(st.tray_icons(), [2, 1, 0]);
        st.tray_drag = None;
        assert_eq!(st.tray_pins(), [0]);
        assert_eq!(st.tray_icons(), [0, 1, 2]);
        let mut drag = TrayDrag { key: "a".into(), pinned: true, overflow: false, to: TrayDrop::Keep };
        assert_eq!(drag.over_panel(&st.cfg.bar, "a", true), TrayDrop::Keep);
        assert_eq!(drag.over_panel(&st.cfg.bar, "c", false), TrayDrop::Among("c".into()));
        drag.to = drag.over_panel(&st.cfg.bar, "c", false);
        drag.to = drag.over_panel(&st.cfg.bar, "a", true);
        assert_eq!(drag.to, TrayDrop::Swap("c".into()));
        assert_eq!(drag.over_panel(&st.cfg.bar, "a", false), TrayDrop::Among("c".into()));
        assert_eq!(drag.over_panel(&st.cfg.bar, "a", true), drag.to, "keep the preview under the pointer");
        st.tray_drag = Some(drag);
        assert_eq!(st.tray_pins(), [2]);
        assert_eq!(st.tray_icons(), [2, 1, 0]);
        st.tray_drag.take().unwrap().pins(&mut st.cfg.bar);
        assert_eq!(st.cfg.bar.tray_pins, ["c"]);
        st.tray_drag = Some(TrayDrag { key: "c".into(), pinned: true, overflow: false, to: TrayDrop::Hide });
        assert_eq!(st.tray_pins(), [2]);
        assert_eq!(st.tray_drag.as_ref().unwrap().over_panel(&st.cfg.bar, "c", false), TrayDrop::Keep);
        st.tray_drag = None;
        assert!(st.cfg.bar.tray_hidden.is_empty());
        assert_eq!(st.tray_pins(), [2]);
    }
    #[test]
    fn missing_bar_icons_are_requested_again_only_after_the_deadline() {
        let mut st = with(vec![]);
        st.tasks.push(Task { id: "notes".into(), windows: vec![], pinned: true });
        let mut missing = crate::icons::Missing::default();
        let now = Instant::now();
        for key in ["notes", "preview:old", "face:user"] {
            st.icons.borrow_mut().insert(key.into(), None);
            missing.result(key, st.task_icon_source(key), now);
        }
        assert!(st.task_icon(&st.tasks[0]).is_none());
        assert!(st.wanted.borrow().is_empty());
        missing.due(now + Duration::from_secs(2), |k| {
            st.icons.borrow_mut().remove(k);
        });
        assert!(st.task_icon(&st.tasks[0]).is_none());
        assert!(st.wanted.borrow().contains("notes"));
        assert_eq!(st.icons.borrow().len(), 2);
        st.icons.borrow_mut().insert("notes".into(), Some(Bitmap::new(1, 1, vec![255; 4])));
        assert!(st.task_icon(&st.tasks[0]).is_some());
    }
    #[test]
    fn program_window_ignores_names_helpers_away_and_reused_handles() {
        let mut st = with(vec![]);
        let exe = r"C:\Tools\Editor.exe";
        let p = os::stats::Process { exe: exe.into(), all: [1, 2, 3].map(|pid| os::stats::Instance { pid, started: 77 }).into(), window: true, ..Default::default() };
        st.wins = [(7, 1, r"D:\Tools\Editor.exe"), (8, 3, r"C:\Tools\Helper.exe"), (9, 4, exe), (10, 1, exe), (11, 2, exe)]
            .map(|(hwnd, pid, path)| os::wins::Win { hwnd, pid, exe: path.to_lowercase(), monitor: 1, minimized: hwnd == 11, topmost: false, title: "Editor".into(), aumid: String::new() })
            .into();
        st.active = 11;
        assert_eq!(st.program_window(&p, |_| true), Some(11));
        assert_eq!(st.program_window(&p, |w| w.hwnd != 11), Some(10));
        st.active = 9;
        assert_eq!(st.program_window(&p, |_| true), Some(10));
        st.away.push(10);
        assert_eq!(st.program_window(&p, |_| true), Some(11));
        assert_eq!(st.program_window(&p, |_| false), None);
    }
    #[test]
    fn app_tray_match_tracks_reordering_and_rejects_ambiguous_owners() {
        let path = r"C:\Apps\Steam.exe";
        let mut st = with(vec![os::apps::App { id: "Steam".into(), target: path.into(), ..Default::default() }]);
        let mut icon = os::tray::Icon::default();
        icon.owner_exe = path.to_lowercase();
        icon.pin_key = "steam".into();
        icon.image = Some(std::sync::Arc::new(os::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }));
        st.tray.push(icon.clone());
        assert_eq!(st.app_tray_index("Steam"), Some(0));
        assert!(st.app_tray_menu("Steam").is_none(), "no callback");
        let mut other = icon.clone();
        other.owner_exe = r"D:\Apps\Steam.exe".into();
        st.tray.insert(0, other);
        assert_eq!(st.app_tray_index(path), Some(1));
        assert_eq!(st.app_tray_index("Steam.exe"), None);
        st.apps[0].shared = true;
        assert_eq!(st.app_tray_index("Steam"), None);
        st.cfg.bar.toggle_tray_hidden("steam");
        assert_eq!(st.app_tray_index(path), None);
        st.cfg.bar.toggle_tray_hidden("steam");
        icon.uid = 2;
        st.tray.push(icon);
        assert_eq!(st.app_tray_index(path), None);
        st.tray[2].hidden = true;
        assert_eq!(st.app_tray_index(path), Some(1));
    }
    #[test]
    fn teams_button_reuses_only_a_unique_visible_picture() {
        let path = r"C:\Apps\MS-Teams.exe";
        let mut st = with(vec![os::apps::App { id: "Shortcut".into(), target: path.into(), ..Default::default() }]);
        let mut icon = os::tray::Icon::default();
        icon.owner_exe = path.into();
        icon.pin_key = "teams".into();
        icon.image = Some(std::sync::Arc::new(os::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }));
        st.tray.push(icon.clone());
        st.tray_pictures(&[]);
        let picture = |st: &State, id: &str| st.teams_picture(&Task { id: id.into(), pinned: true, windows: vec![] }, st.teams_button()?);
        let packaged = "MSTeams_8wekyb3d8bbwe!MSTeams";
        for id in [path, "Shortcut", packaged] {
            assert!(Rc::ptr_eq(&picture(&st, id).unwrap(), &st.icon("tray:0").unwrap()));
        }
        assert!(picture(&st, r"D:\Other\MS-Teams.exe").is_none());
        st.cfg.bar.icons.insert("Shortcut".into(), "chosen.png".into());
        assert!(picture(&st, "Shortcut").is_none());
        st.cfg.bar.toggle_tray_hidden("teams");
        assert!(st.teams_button().is_none());
        st.cfg.bar.toggle_tray_hidden("teams");
        icon.uid = 2;
        icon.owner_exe = r"C:\Classic\Teams.exe".into();
        st.tray.push(icon);
        assert!(st.teams_button().is_none());
        st.tray[1].blank = true;
        assert!(st.teams_button().is_none());
        st.tray[1].blank = false;
        st.tray.remove(0);
        st.tray_pictures(&[]);
        assert!(picture(&st, packaged).is_none());
        assert!(picture(&st, "com.squirrel.Teams.Teams").is_some());
        st.tray.clear();
        assert!(st.teams_button().is_none());
    }
    #[test]
    fn tray_reuses_only_unchanged_bitmaps_and_invalidates_on_theme_change() {
        let mut st = with(vec![]);
        let mut icon = os::tray::Icon::default();
        icon.image = Some(std::sync::Arc::new(os::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }));
        st.tray.push(icon);
        st.tray_pictures(&[]);
        let first = st.icon("tray:0").unwrap();
        let old = st.tray.clone();
        st.tray[0].tip = "Updated".into();
        st.tray.insert(0, os::tray::Icon::default());
        st.tray_pictures(&old);
        assert!(Rc::ptr_eq(&first, &st.icon("tray:1").unwrap()));
        assert!(st.icon("tray:0").is_none());
        st.tray_pictures(&[]);
        assert!(!Rc::ptr_eq(&first, &st.icon("tray:1").unwrap()));
        let old = std::mem::take(&mut st.tray);
        st.tray_pictures(&old);
        assert!(!st.icons.borrow().contains_key("tray:1"));
    }
    #[test]
    fn only_a_pinned_app_uses_its_windows_shortcut() {
        let mut st = with(vec![]);
        let file = r"C:\Pinned\Hyper-V.lnk";
        st.shortcuts.push(smooth_core::tasks::Shortcut { id: "Console".into(), file: file.into(), with_args: true, ..Default::default() });
        st.taskbar_pins = smooth_core::tasks::taskbar_ids(&st.shortcuts);
        assert_eq!(st.pin_file("Console"), Some(file));
        st.cfg.bar.pins = Some(vec![]);
        assert_eq!(st.pin_file("Console"), None);
    }
    #[test]
    fn end_task_rejects_mixed_groups_and_shared_hosts_but_respects_a_single_button() {
        let mut st = with(vec![]);
        let window = |hwnd, pid, name: &str| os::wins::Win { hwnd, pid, exe: format!(r"C:\{name}.exe"), aumid: name.into(), title: name.into(), topmost: false, minimized: false, monitor: 1 };
        st.wins = vec![window(10, 1, "ChatGPT"), window(20, 2, "Orca")];
        st.owner.extend([(10, "Group".into()), (20, "Group".into())]);
        assert!(st.end_window("Group", 1, None).is_none());
        assert_eq!(st.end_window("Group", 1, Some(20)).unwrap().pid, 2);
        assert!(st.end_window("Group", 1, Some(30)).is_none());
        st.owner.insert(20, "Orca".into());
        assert_eq!(st.end_window("Group", 1, None).unwrap().pid, 1);
        st.wins[1].pid = 1;
        assert!(st.end_window("Group", 1, Some(10)).is_none());
        st.owner.insert(20, "Group".into());
        assert!(st.end_window("Group", 1, None).is_none());
        st.wins[1] = window(20, 1, "ChatGPT");
        assert_eq!(st.end_window("Group", 1, None).unwrap().pid, 1);
        st.wins.reverse();
        assert_eq!(st.end_window("Group", 1, None).unwrap().hwnd, 10);
    }
    #[test]
    fn late_pictures_and_previous_owners_do_not_cross_window_reuse() {
        let mut st = with(vec![]);
        let mut w = os::wins::Win { hwnd: 9, pid: 8, exe: String::new(), aumid: String::new(), title: String::new(), topmost: false, minimized: false, monitor: 1 };
        let source = crate::icons::Window::from(&w);
        st.owner.insert(9, "Travel".into());
        st.wins.push(w.clone());
        st.opening_order.push((9, 8));
        assert_eq!(st.previous_owner(&w), "Travel");
        assert!(st.owns_icon("Travel", source));
        assert!(st.owns_icon("window:8:9:Travel", source));
        w.pid = 11;
        assert_eq!(st.previous_owner(&w), "");
        st.wins[0] = w;
        assert!(!st.owns_icon("Travel", source));
        st.wins[0].pid = 8;
        st.owner.insert(9, "Game".into());
        assert!(!st.owns_icon("window:8:9:Travel", source));
        assert!(!st.owns_icon("Travel", source));
        assert!(st.owns_icon("Game", source));
    }
    #[test]
    fn a_console_shortcut_cannot_rebrand_the_whole_group() {
        let id = "Microsoft.Windows.CommandPrompt";
        let target = r"C:\Windows\System32\CMD.exe";
        let mut st = with(vec![os::apps::App { id: id.into(), target: target.into(), ..Default::default() }]);
        let ordinary = Bitmap::new(1, 1, vec![255; 4]);
        let game = Bitmap::new(1, 1, vec![0, 0, 255, 255]);
        st.icons.borrow_mut().insert(id.into(), Some(ordinary.clone()));
        for (hwnd, icon) in [(1, &game), (2, &ordinary)] {
            let win = os::wins::Win { hwnd, title: String::new(), aumid: id.into(), exe: target.into(), pid: 9, topmost: false, minimized: false, monitor: 1 };
            st.icons.borrow_mut().insert(crate::icons::window_key(&win, id), Some(icon.clone()));
            st.wins.push(win);
            let IconRef::Task(task) = st.preview_icon(1, id, hwnd) else { panic!() };
            assert!(Rc::ptr_eq(&st.task_icon(&task).unwrap(), icon));
        }
        let group = Task { id: id.into(), windows: vec![1, 2], pinned: false };
        assert!(Rc::ptr_eq(&st.task_icon(&group).unwrap(), &ordinary));
        assert!(!State::console_host(r"C:\Tools\mycmd.exe"));
    }
    #[test]
    fn hosted_windows_keep_separate_icons_and_respect_explicit_pictures() {
        let mut st = with(vec![]);
        let id = r"C:\Windows\System32\mmc.exe";
        let task = |h| Task { id: id.into(), windows: vec![h], pinned: true };
        let (a, b) = (Bitmap::new(1, 1, vec![0; 4]), Bitmap::new(1, 1, vec![255; 4]));
        for (hwnd, icon) in [(7, &a), (8, &b)] {
            let win = os::wins::Win { hwnd, title: String::new(), aumid: String::new(), exe: id.into(), pid: 99, topmost: false, minimized: false, monitor: 1 };
            let key = crate::icons::window_key(&win, id);
            assert_eq!(crate::icons::window_source(&key), Some((99, hwnd, id)));
            st.icons.borrow_mut().insert(key, Some(icon.clone()));
            st.wins.push(win);
            assert!(Rc::ptr_eq(&st.task_icon(&task(hwnd)).unwrap(), icon));
        }
        st.wins[0].pid += 1;
        assert!(st.task_icon(&task(7)).is_none());
        st.taskbar_pins = vec![id.into()];
        st.shortcuts.push(smooth_core::tasks::Shortcut { id: id.into(), file: r"C:\Pinned\Hyper-V.lnk".into(), with_args: true, ..Default::default() });
        st.icons.borrow_mut().insert(r"C:\Pinned\Hyper-V.lnk".into(), Some(a.clone()));
        assert!(Rc::ptr_eq(&st.task_icon(&task(8)).unwrap(), &a));
        assert!(Rc::ptr_eq(&st.task_icon(&Task { id: id.into(), ..Default::default() }).unwrap(), &a));
        st.cfg.bar.icons.insert(id.into(), "chosen.png".into());
        st.icons.borrow_mut().insert("chosen.png".into(), Some(b.clone()));
        assert!(Rc::ptr_eq(&st.task_icon(&task(8)).unwrap(), &b));
    }
    #[test]
    fn an_app_keeps_its_own_icon_until_the_chosen_one_is_there() {
        let mut st = with(vec![]);
        st.cfg.bar.icons.insert("app".into(), "chosen.png".into());
        let (own, chosen) = (Bitmap::new(1, 1, vec![0; 4]), Bitmap::new(1, 1, vec![255; 4]));
        st.icons.borrow_mut().insert("app".into(), Some(own.clone()));
        assert!(Rc::ptr_eq(&st.app_icon("app").unwrap(), &own));
        assert!(st.wanted.borrow().contains("chosen.png"));
        for (file, seen) in [(None, &own), (Some(chosen.clone()), &chosen)] {
            st.icons.borrow_mut().insert("chosen.png".into(), file);
            assert!(Rc::ptr_eq(&st.app_icon("app").unwrap(), seen));
        }
    }
    #[test]
    fn custom_app_icons_match_case_insensitive_task_ids() {
        let mut st = with(vec![]);
        st.cfg.bar.icons.insert("MSEdge".into(), "edge.png".into());
        let edge = Bitmap::new(1, 1, vec![255; 4]);
        st.icons.borrow_mut().insert("edge.png".into(), Some(edge.clone()));
        assert!(Rc::ptr_eq(&st.app_icon("msedge").unwrap(), &edge));
    }
    #[test]
    fn app_rescan_invalidates_stale_catalogue_icons_but_keeps_tray_pictures() {
        let st = with(vec![os::apps::App { id: "editor".into(), ..Default::default() }]);
        st.icons.borrow_mut().insert("editor".into(), Some(Bitmap::new(1, 1, vec![1; 4])));
        st.icons.borrow_mut().insert("window:7:11:editor".into(), Some(Bitmap::new(1, 1, vec![2; 4])));
        st.icons.borrow_mut().insert("tray:0".into(), Some(Bitmap::new(1, 1, vec![3; 4])));
        for key in [r"C:\Start\Work.LNK", r"preview:C:\Start\Work.lnk", r"window:7:11:C:\Start\Work.lnk"] {
            st.icons.borrow_mut().insert(key.into(), None);
        }
        assert!(st.invalidate_app_icons());
        assert_eq!(st.icons.borrow().len(), 1);
        assert!(!st.icons.borrow().contains_key("editor"));
        assert!(!st.icons.borrow().contains_key("window:7:11:editor"));
        assert!(st.icons.borrow().contains_key("tray:0"));
        assert!(!st.invalidate_app_icons());
    }
    #[test]
    fn a_program_is_not_taken_for_an_app_without_one() {
        let app = |id: &str, target: &str| os::apps::App { id: id.into(), target: target.into(), ..Default::default() };
        let st = with(vec![app("Store!App", ""), app("Maker.Game", r"C:\Game\GameLauncher.exe")]);
        for (exe, id) in [("", ""), (r"C:\Game\Bin\Game.exe", "Maker.Game"), (r"C:\Other\o.exe", r"C:\Other\o.exe")] {
            assert_eq!(st.app_of(exe.into()), id);
        }
    }
    #[test]
    fn notification_mutes_follow_only_unique_executables_after_indexing() {
        let exe = r"C:\Tools\One\agent.exe";
        let other = r"C:\Tools\Two\agent.exe";
        let app = |id: &str, path: &str| os::apps::App { id: id.into(), name: "Agent".into(), target: path.into(), ..Default::default() };
        let mut st = with(vec![]);
        let toggle = |st: &mut State, id| {
            let Act::Set(change) = st.toggle_mute(id) else { panic!() };
            change(&mut st.cfg);
        };
        toggle(&mut st, exe);
        assert!(!st.sender_muted("One"));
        st.apps = vec![app("One", exe), app("Two", other)];
        assert!(st.sender_muted("One"));
        assert!(!st.sender_muted(other) && !st.sender_muted("Two"));
        st.cfg.alerts.muted.push("One".into());
        toggle(&mut st, "One");
        assert!(st.cfg.alerts.muted.is_empty());
        toggle(&mut st, "One");
        assert!(st.sender_muted(&exe.to_lowercase()));
        st.apps[0].shared = true;
        assert!(!st.sender_muted(exe));
        st.apps[0].shared = false;
        st.apps.push(app("Profile", exe));
        assert!(!st.sender_muted(exe) && !st.sender_muted("Profile"));
    }
    #[test]
    fn notification_mutes_clear_current_and_waiting_aliases_but_keep_history() {
        let exe = r"C:\Tools\Chat.exe";
        let mut st = with(vec![os::apps::App { id: "Chat".into(), target: exe.into(), ..Default::default() }]);
        let now = Instant::now();
        let mut note =
            os::notify::Note { id: 1, app: "Chat".into(), aumid: "Chat".into(), title: String::new(), body: String::new(), at: 0, face: None, link: None, source: None, tray: None, asks: false };
        st.notes.push(note.clone());
        st.wait_for_notice(1, now, true);
        note.aumid = exe.into();
        note.id = 0;
        st.toast = Some(Toast::new(note, now + Duration::from_secs(10), To::Sender));
        st.cfg.alerts.muted.push("Chat".into());
        st.prune_notices(&[]);
        assert!(!st.waiting() && st.toast.is_none() && st.notes.len() == 1);
    }
    #[test]
    fn sender_prefers_an_id_to_a_unique_display_name() {
        let app = |id: &str, name: &str| os::apps::App { id: id.into(), name: name.into(), ..Default::default() };
        let mut st = with(vec![app("Music", "limusic"), app("Browser", "Web"), app("Browser.Work", "Work")]);
        let mut n = os::notify::Note {
            id: 1,
            app: "Limusic".into(),
            aumid: "com.limusic.native".into(),
            title: String::new(),
            body: String::new(),
            at: 0,
            face: None,
            link: None,
            source: None,
            tray: None,
            asks: false,
        };
        assert_eq!(st.sender(&n), "Music");
        st.apps.push(app("Player", "limusic"));
        assert_eq!(st.sender(&n), n.aumid);
        n.aumid = "Browser.Work.Site".into();
        assert_eq!(st.sender(&n), "Browser.Work");
        n.aumid = "Browser".into();
        assert_eq!(st.sender(&n), "Browser");
    }
    #[test]
    fn a_message_is_known_again_by_its_words_and_its_sender() {
        let st = with(["Mail", "Chat"].map(|id| os::apps::App { id: id.into(), name: id.into(), ..Default::default() }).into());
        let note = |id, aumid: &str, body: &str, at| os::notify::Note {
            id,
            app: String::new(),
            aumid: aumid.into(),
            title: "Hi".into(),
            body: body.into(),
            at,
            face: None,
            link: None,
            source: None,
            asks: false,
            tray: None,
        };
        let balloon = note(0, "Mail", "there", 100);
        let filed = [note(1, "Mail", "there", 101), note(2, "Some.Program", "there", 100), note(3, "Chat", "there", 100), note(4, "Mail", "you", 100), note(5, "Mail", "there", 90)];
        assert_eq!(filed.map(|n| st.same_message(&balloon, &n)), [true, true, false, false, false]);
    }
    #[test]
    fn one_bar_follows_apps_without_losing_the_other_modes() {
        let mut st = with(vec![]);
        st.displays = [(1, "one"), (2, "two")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.wins.push(os::wins::Win { hwnd: 17, title: "A".into(), aumid: "a".into(), exe: String::new(), pid: 1, topmost: false, minimized: false, monitor: 2 });
        st.active = 17;
        st.cfg.bar.all_screens = false;
        assert_eq!(st.bar_screens(&st.cfg), [0]);
        st.cfg.bar.follow_active = true;
        assert_eq!(st.bar_screens(&st.cfg), [1], "start where the active app is");
        (st.main, st.bars) = (2, vec![2]);
        assert!(!st.follow_target(17, 17, 2));
        assert!(!st.follow_target(40, 40, 1), "shell surface");
        assert!(st.follow_target(17, 17, 1), "the active app moved");
        assert!(st.follow_target(23, 17, 1), "its owned window");
        st.wins[0].minimized = true;
        assert!(!st.follow_target(17, 17, 1));
        assert_eq!(st.bar_screens(&st.cfg), [1], "keep the last screen when the desktop has focus");
        st.cfg.bar.all_screens = true;
        assert_eq!(st.bar_screens(&st.cfg), [0, 1]);
        st.cfg.bar.all_screens = false;
        st.displays.pop();
        assert_eq!(st.bar_screens(&st.cfg), [0], "the last screen is gone");
    }
    #[test]
    fn preview_order_does_not_change_the_click_target() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let update = |st: &mut State, stacked: &[(isize, u32)]| {
            smooth_core::tasks::track_opening(&mut st.opening_order, stacked);
            st.wins.clear();
            for &(hwnd, pid) in stacked {
                st.wins.push(os::wins::Win { hwnd, title: "x".into(), aumid: "a".into(), exe: String::new(), pid, topmost: false, minimized: false, monitor: if hwnd == 2 { 2 } else { 1 } });
                st.owner.insert(hwnd, "a".into());
            }
        };
        let previews = |st: &State| st.previews_on("a", 1).iter().map(|w| w.hwnd).collect::<Vec<_>>();
        update(&mut st, &[(2, 1), (1, 1)]);
        update(&mut st, &[(3, 1), (2, 1), (1, 1)]);
        update(&mut st, &[(2, 1), (3, 1), (1, 1)]);
        assert_eq!(previews(&st), [2, 3, 1]);
        st.active = 3;
        assert_eq!(previews(&st), [3, 2, 1], "unfocused cards keep their relative order");
        st.active = 1;
        assert_eq!(previews(&st), [1, 2, 3], "front-first follows the foreground window");
        let one = Act::One("a".into(), 3);
        assert_eq!(st.preview_target(&one, 1), Some(("a", Some(3))));
        st.preview_one = Some(3);
        assert_eq!(previews(&st), [3]);
        st.preview_one = None;
        st.cfg.bar.preview_order = PreviewOrder::Oldest;
        assert_eq!(previews(&st), [1, 2, 3]);
        st.cfg.bar.preview_order = PreviewOrder::Newest;
        assert_eq!(previews(&st), [3, 2, 1]);
        st.opening_order.retain(|key| key.0 != 3);
        assert_eq!(previews(&st), [2, 1, 3], "a window without opening metadata stays after known windows");
        let spatial = |st: &State, point: fn(isize) -> Option<os::wins::PreviewLocation>| st.ordered_by("a", 1, PreviewOrder::Position, |w| point(w.hwnd)).iter().map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!(spatial(&st, |h| Some(if h == 3 { (-1920, 0, -100, 0) } else { (0, 0, 0, 0) })), [3, 1, 2]);
        assert_eq!(spatial(&st, |h| (h != 1).then_some((0, 0, 20, -(h as i32)))), [3, 2, 1]);
        assert_eq!(
            spatial(&st, |h| Some(match h {
                1 => (0, 0, 50, 20),
                2 => (0, -1080, 600, -900),
                _ => (0, -1080, 300, -800),
            })),
            [3, 2, 1]
        );
        assert_eq!(st.windows_on("a", 1)[0].hwnd, 2);
        (st.main, st.bars, st.cfg.bar.apps_on) = (1, vec![1, 2], AppsOn::Own);
        assert_eq!(previews(&st), [3, 1]);
        update(&mut st, &[(1, 4), (3, 1)]);
        assert_eq!(previews(&st), [1, 3]);
        assert_eq!(st.opening_order.len(), 2);
    }
    #[test]
    fn wheel_wraps_in_a_stable_order_and_respects_the_screen() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        for hwnd in [3, 2, 1] {
            st.wins.push(os::wins::Win { hwnd, title: String::new(), aumid: "a".into(), exe: String::new(), pid: 1, topmost: false, minimized: hwnd == 3, monitor: if hwnd == 2 { 2 } else { 1 } });
            st.owner.insert(hwnd, "a".into());
        }
        st.opening_order = vec![(1, 1), (2, 1), (3, 1)];
        assert_eq!(st.wheel_target("a", 1, -1), Some(1));
        assert_eq!(st.wheel_target("a", 1, 1), Some(3));
        st.active = 1;
        assert_eq!(st.wheel_target("a", 1, 1), Some(3));
        assert_eq!(st.wheel_target("a", 1, -1), Some(2));
        st.wins.swap(0, 1);
        st.active = 2;
        assert_eq!(st.wheel_target("a", 1, -1), Some(3));
        assert_eq!(st.wheel_target("a", 1, -3), None);
        st.cfg.bar.preview_order = PreviewOrder::Newest;
        assert_eq!(st.wheel_target("a", 1, -1), Some(1));
        // Separate buttons show one preview, but the wheel still traverses the app.
        st.preview_one = Some(2);
        assert_eq!(st.wheel_from("a", 1, -1, 1), Some(3));
        assert_eq!(st.wheel_from("a", 1, -2, 1), Some(2));
        assert_eq!(st.wheel_from("a", 1, 1, 2), Some(3));
        assert_eq!(st.wheel_from("a", 1, 3, 2), None);
        (st.main, st.bars, st.cfg.bar.apps_on) = (1, vec![1, 2], AppsOn::Own);
        assert_eq!(st.wheel_target("a", 2, 1), None);
        assert_eq!(st.wheel_target("a", 1, -1), Some(3));
        assert_eq!(st.wheel_target("b", 1, 1), None);
    }
    #[test]
    fn per_screen_pins_preview_a_drag_and_restore_when_cancelled() {
        let mut st = crate::ui::tests::state();
        (st.main, st.bars, st.cfg.bar.all_screens) = (1, vec![1, 2], true);
        st.displays = [(1, "desk"), (2, "tv")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.cfg.bar.apps_on = AppsOn::MainAndOwn;
        st.cfg.bar.set_pins(None, vec!["a".into(), "b".into()]);
        st.cfg.bar.set_pins(Some("tv"), vec!["b".into(), "c".into()]);
        let pins = st.all_pins();
        assert_eq!(pins, ["a", "b", "c"]);
        st.tasks = smooth_core::tasks::arrange(&mut st.order, &pins, &[(10, "d".into())], &[]);
        st.wins.push(os::wins::Win { hwnd: 10, title: "d".into(), aumid: "d".into(), exe: String::new(), pid: 1, topmost: false, minimized: false, monitor: 1 });
        let shown = |st: &State, m| st.buttons_on(m).into_iter().map(|t| t.id).collect::<Vec<_>>().join("");
        assert_eq!(shown(&st, 1), "abd");
        assert_eq!(shown(&st, 2), "bc");
        for id in ["a", "d"] {
            st.app_drag = Some(AppDrag { id: id.into(), from: 1, to: Some(2), away: true, order: st.order.clone() });
            assert!(st.apps_on(2).iter().any(|t| t.id == id && t.pinned && t.windows.is_empty()));
            assert!(!st.apps_on(1).iter().any(|t| t.id == id && t.pinned));
            st.app_drag = None;
            assert_eq!(shown(&st, 1), "abd");
            assert_eq!(shown(&st, 2), "bc");
        }
        st.cfg.bar.apps_on = AppsOn::Everywhere;
        assert_eq!(shown(&st, 2), "abd");
        st.cfg.bar.on_screen("tv", |s| s.own_apps = Some(true));
        assert_eq!(shown(&st, 2), "bc");
        assert_eq!(st.pins_moved(2, "b", 1, 2), ["b", "c"]);
        assert_eq!(st.pins_moved(1, "b", 1, 2), ["a"]);
    }
    #[test]
    fn a_second_screen_shows_what_is_on_it() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        (st.main, st.bars) = (1, vec![1, 2]);
        for (hwnd, id, monitor) in [(10, "a", 1), (11, "a", 2), (12, "b", 1)] {
            st.wins.push(os::wins::Win { hwnd, title: "x".into(), aumid: id.into(), exe: String::new(), pid: 1, topmost: false, minimized: false, monitor });
            st.owner.insert(hwnd, id.into());
        }
        let now = Instant::now();
        assert!(!st.flash_started(st.active, now));
        assert!(st.attention.is_empty());
        assert!(st.flash_started(11, now));
        assert!(!st.flash_started(11, now + Duration::from_millis(2000)));
        assert!(!st.flash_started(11, now + Duration::from_millis(4499)));
        assert!(st.flash_started(11, now + Duration::from_millis(6999)));
        assert!(!st.glow_on(2, &[11]));
        st.cfg.bar.edge_glow_apps = true;
        assert!(st.glow_on(2, &[11]) && !st.glow_on(1, &[11]));
        st.away.push(11);
        assert!(!st.glow_on(2, &[11]));
        st.away.clear();
        assert!(!st.alert_on(2));
        st.cfg.bar.reveal_alerts = true;
        assert!(!st.alert_on(1) && st.alert_on(2));
        st.cfg.alerts.muted.push("a".into());
        assert!(!st.glow_on(2, &[11]));
        assert!(!st.alert_on(2));
        st.cfg.alerts.muted.clear();
        st.attention.clear();
        assert!(!st.alert_on(2));
        let task = |id: &str, windows: &[isize], pinned| Task { id: id.into(), windows: windows.to_vec(), pinned };
        st.taskbar_pins = vec!["pin".into()];
        st.tasks = vec![task("pin", &[], true), task("a", &[10, 11], false), task("b", &[12], false)];
        let shown = |st: &State, m| st.tasks_on(m).iter().map(|t| format!("{}{}", t.id, t.windows.len())).collect::<Vec<_>>().join(" ");
        let windows = |st: &State, id, m| st.windows_on(id, m).iter().map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "pin0 a2 b1".into()));
        st.cfg.bar.all_screens = true;
        st.displays = [(1, "one"), (2, "two")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.cfg.bar.on_screen("one", |s| s.own_apps = Some(true));
        st.cfg.bar.on_screen("two", |s| s.own_apps = Some(false));
        st.cfg.bar.apps_on = AppsOn::MainAndOwn;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a1 b1".into(), "pin0 a2 b1".into()));
        assert_eq!((st.previews_on("a", 1).len(), st.previews_on("a", 2).len()), (1, 2));
        st.cfg.bar.on_screen("one", |s| s.own_apps = None);
        st.cfg.bar.on_screen("two", |s| s.own_apps = None);
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "a1".into()));
        assert_eq!((windows(&st, "a", 1), windows(&st, "a", 2)), (vec![10, 11], vec![11]));
        assert_eq!(windows(&st, "b", 2), [12], "better the one elsewhere than a second one");
        assert!(!st.opens_here("b", 2));
        st.cfg.bar.open_here = true;
        assert!(st.opens_here("b", 2));
        assert!(!st.opens_here("a", 2) && !st.opens_here("b", 1));
        assert!(!st.launch_here("steam:1", 2) && !st.launch_here("b", 3));
        use smooth_core::config::OpenOnScreen;
        assert!(!st.route_launch("b", 2));
        st.cfg.bar.open_on_screen = OpenOnScreen::New;
        assert!(st.route_launch("b", 2) && st.opens_here("b", 2));
        st.cfg.bar.open_on_screen = OpenOnScreen::All;
        assert!(st.route_launch("b", 2) && !st.opens_here("b", 2));
        assert!(!st.route_launch("steam:1", 2) && !st.route_launch("b", 3));
        st.cfg.bar.open_on_screen = OpenOnScreen::Off;
        st.away.push(12);
        assert!(!st.opens_here("b", 2));
        st.away.clear();
        st.cfg.bar.apps_on = AppsOn::Own;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a1 b1".into(), "a1".into()));
        // Nor may a window on a screen without a bar go missing.
        st.wins.push(os::wins::Win { hwnd: 13, title: "x".into(), aumid: "c".into(), exe: String::new(), pid: 1, topmost: false, minimized: false, monitor: 3 });
        st.owner.insert(13, "c".into());
        st.tasks.push(task("c", &[13], false));
        assert!(!st.opens_here("c", 1) && st.opens_here("c", 2));
        assert_eq!((shown(&st, 1), shown(&st, 2), windows(&st, "c", 1)), ("pin0 a1 b1 c1".into(), "a1".into(), vec![13]));
        // With a single bar nothing is left out.
        st.bars = vec![1];
        assert!(!st.launch_here("b", 1));
        assert_eq!(shown(&st, 1), "pin0 a2 b1 c1");
        st.cfg.bar.several = Several::Apart;
        st.opened = vec![11, 10];
        assert_eq!(shown(&st, 1), "pin0 a1 a1 b1 c1");
        assert_eq!(st.tasks_on(1).iter().filter_map(|t| st.one(t)).map(|w| w.hwnd).collect::<Vec<_>>(), [11, 10, 12, 13]);
    }
    #[test]
    fn a_folder_is_one_button_that_tells_what_its_apps_do() {
        let mut st = crate::ui::tests::state();
        (st.main, st.bars) = (1, vec![1]);
        for (hwnd, id) in [(10, "a"), (11, "c"), (12, "c")] {
            st.wins.push(os::wins::Win { hwnd, title: "x".into(), aumid: id.into(), exe: String::new(), pid: 1, topmost: false, minimized: false, monitor: 1 });
            st.owner.insert(hwnd, id.into());
        }
        let task = |id: &str, windows: &[isize]| Task { id: id.into(), windows: windows.to_vec(), pinned: true };
        st.tasks = vec![task("a", &[10]), task("b", &[]), task("c", &[11, 12])];
        st.cfg.bar.folders = vec![Folder { id: 4, name: "Work".into(), apps: vec!["c".into(), "b".into()] }];
        let shown = |st: &State| st.tasks_on(1).iter().map(|t| format!("{}{}", t.id, t.windows.len())).collect::<Vec<_>>().join(" ");
        assert_eq!(shown(&st), "a1 folder:42");
        assert_eq!(st.in_folder(4, 1), [task("c", &[11, 12]), task("b", &[])]);
        st.cfg.bar.several = Several::Apart;
        assert_eq!(shown(&st), "a1 folder:42");
        let all = st.tasks_on(1);
        assert!(st.one(&all[1]).is_none() && !st.alert(&all[1]) && st.badge(&all[1]).is_none());
        assert_eq!(["a", "b", "c#11", "a#10"].map(|k| st.stands_in(k)), ["a", "folder:4", "folder:4", "a#10"]);
        // What an app says can be seen on its folder.
        st.numbers.extend([("b".into(), "3".into()), ("c".into(), "98".into())]);
        st.attention.insert(12, Instant::now());
        assert!(st.alert(&all[1]) && !st.alert(&all[0]));
        assert!(matches!(st.badge(&all[1]), Some(Badge::Number(n)) if n == "99+"));
        st.numbers.insert("b".into(), String::new());
        assert!(matches!(st.badge(&all[1]), Some(Badge::Number(n)) if n.is_empty()));
        st.cfg.bar.window_counts = true;
        st.numbers.clear();
        st.numbers.insert("b".into(), "4".into());
        assert!(matches!(st.badge(&all[1]), Some(Badge::Number(n)) if n == "4"));
        st.cfg.bar.apps_on = AppsOn::Own;
        st.bars.push(2);
        st.wins[2].monitor = 2;
        assert_eq!(st.in_folder(4, 2), [Task { pinned: false, ..task("c", &[12]) }]);
        assert_eq!(st.buttons_on(2), st.tasks_on(2));
        assert_eq!(st.buttons_on(2)[0].windows, [12]);
        assert!(st.alert(&st.buttons_on(2)[0]));
        assert!(!st.alert(&st.buttons_on(1)[1]));
    }
    #[test]
    fn screens_are_told_apart() {
        let m = |id, n: u8, x| os::util::Monitor { id, name: format!(r"\\.\DISPLAY{n}"), x, y: 0, w: 1920, h: 1080, scale: 1.0, primary: id == 1 };
        let all = [m(1, 1, 0), m(2, 2, -1920), m(3, 3, 1920), m(4, 4, 3840), m(5, 5, 5760)];
        let name = |n: u8, path: &str, label: &str| (format!(r"\\.\DISPLAY{n}"), os::util::MonitorName { path: path.into(), label: label.into(), mirrors: vec![] });
        let names = HashMap::from([name(1, "p1", "Desk"), name(2, "p2", "Desk"), name(3, "p3", ""), name(4, "twin", "Glasses"), name(5, "twin", "Remote")]);
        let v = Display::list(&all, &names);
        assert_eq!(v.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Desk (2)", "Desk (1)", "Screen 3", "Glasses", "Remote"]);
        assert_eq!(v.iter().map(|d| d.key.as_str()).collect::<Vec<_>>(), ["p1", "p2", "p3", r"\\.\DISPLAY4", r"\\.\DISPLAY5"]);
    }
    #[test]
    fn what_is_said_of_one_screen_counts_beside_others() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let display = |monitor, key: &str| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] };
        st.displays = vec![display(1, "desk"), display(2, "tv")];
        st.cfg.bar.on_screen("tv", |s| (s.hide, s.without) = (Some(Hide::Always), vec![Island::Status]));
        st.only = Some("tv".into());
        assert_eq!((st.hide_on(1), st.hide_on(2), st.only().map(|d| d.monitor)), (Hide::Never, Hide::Always, Some(2)));
        let main = st.islands_on(1).collect::<Vec<_>>();
        assert!(main.contains(&Island::Status) && main.contains(&Island::TaskView));
        assert!(st.islands_on(2).eq(main.iter().copied().filter(|i| *i != Island::Status)));
        // Alone, a screen without a clock would be the only one there is.
        st.displays.remove(0);
        assert_eq!((st.hide_on(2), st.only()), (Hide::Never, None));
        assert!(st.islands_on(2).eq(main));
    }
    #[test]
    fn year_overview_keeps_the_day_and_matches_the_agenda() {
        let mut st = with(vec![]);
        let day = Date::new(2025, 1, 31);
        st.day = day;
        st.year = Some(2024);
        let first = Date::new(2024, 1, 1);
        let leap = st.month_in(2024, 2);
        assert_eq!(leap, Date::new(2024, 2, 29));
        assert_eq!(st.month_in(2025, 2).d, 28);
        st.events = vec![Event { calendar: None, title: "Holiday".into(), place: String::new(), start: first.add(-2).at(0), end: first.add(2).at(0), all_day: true, link: None }];
        st.own = vec![OwnEvent { title: "Call".into(), start: leap.at(720), all_day: None }];
        st.refresh_year();
        for i in 0..366 {
            let d = first.add(i);
            assert_eq!(st.year_marks[d.m as usize - 1] & (1 << (d.d - 1)) != 0, st.marks(d).next().is_some());
        }
        assert_eq!(st.day, day);
        st.events.clear();
        st.refresh_year();
        assert_eq!(st.year_marks[0], 0);
    }
    #[test]
    fn the_calendar_turns_by_what_it_shows() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.day = Date::new(2026, 1, 31);
        assert_eq!(st.leaf(-1, false), Date::new(2026, 1, 24));
        assert_eq!([st.leaf(1, true), st.leaf(-2, true)], [Date::new(2026, 2, 28), Date::new(2025, 11, 30)]);
    }
    #[test]
    fn a_burst_keeps_six_recent_ids_and_reads_the_current_text() {
        let mut st = with(vec![]);
        st.cfg.alerts.in_pill = true;
        let now = Instant::now();
        for id in 1..=8 {
            st.notes.push(os::notify::Note {
                id,
                app: String::new(),
                aumid: id.to_string(),
                title: String::new(),
                body: "First".into(),
                at: 0,
                face: None,
                link: None,
                source: None,
                tray: None,
                asks: false,
            });
            st.wait_for_notice(id, now, true);
        }
        st.wait_for_notice(8, now, true);
        st.notes[2].body = "Latest".into();
        let next = st.next_notice(now, false).unwrap();
        assert_eq!((next.id, next.body.as_str()), (3, "Latest"));
        st.remove_note(4);
        st.cfg.alerts.muted.push("5".into());
        st.prune_notices(&[6]);
        assert_eq!(st.next_notice(now, false).unwrap().id, 7);
        assert!(st.next_notice(now + Duration::from_secs(30), false).is_none());
        st.wait_for_notice(8, now, true);
        assert!(st.next_notice(now, true).is_none());
        assert!(!st.waiting());
        st.wait_for_notice(3, now, true);
        st.wait_for_notice(7, now, false);
        st.wait_for_notice(8, now, false);
        st.remove_note(8);
        let back = now + Duration::from_secs(90);
        assert!(st.resume_notices(back));
        assert!(!st.resume_notices(back), "a second wake does not extend the timeout");
        assert_eq!(st.next_notice(back, false).unwrap().id, 7);
        assert!(!st.waiting());
        st.notes[0].asks = true;
        st.wait_for_notice(1, now, false);
        assert!(!st.resume_notices(back), "leave interactive banners to Windows");
        st.wait_for_notice(7, now, true);
        st.set_windows_notes(vec![]);
        assert!(!st.waiting());
    }
    #[test]
    fn screenshot_replaces_a_queued_banner_but_keeps_history_and_other_senders() {
        let mut st = with(vec![]);
        st.cfg.alerts.in_pill = true;
        let now = Instant::now();
        let note = |id, app: &str| os::notify::Note {
            id,
            app: app.into(),
            aumid: app.into(),
            title: String::new(),
            body: String::new(),
            at: 0,
            face: None,
            link: None,
            source: None,
            tray: None,
            asks: false,
        };
        st.notes = vec![note(1, "Microsoft.ScreenSketch_8wekyb3d8bbwe!App"), note(2, "Mail")];
        st.toast = Some(Toast::new(note(3, "Chat"), now, To::Sender));
        st.wait_for_notice(1, now, true);
        st.wait_for_notice(2, now, true);
        st.replace_snip_banner();
        assert_eq!(st.toast.take().unwrap().note.id, 3);
        assert_eq!(st.next_notice(now, false).unwrap().id, 2);
        assert!(!st.waiting());
        st.toast = Some(Toast::new(st.notes[0].clone(), now, To::Sender));
        st.replace_snip_banner();
        assert!(st.toast.is_none());
        assert_eq!(st.notes.len(), 2);
    }
    #[test]
    fn a_stale_notification_click_cannot_open_a_different_toast() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let note =
            |id| os::notify::Note { id, app: String::new(), aumid: String::new(), title: String::new(), body: String::new(), at: 0, face: None, link: None, source: None, tray: None, asks: false };
        st.notes.push(note(1));
        st.toast = Some(Toast::new(note(2), Instant::now(), To::Sender));
        assert_eq!(st.note(1), Some(&note(1)));
        assert_eq!(st.note(2), Some(&note(2)));
        st.notes.clear();
        assert_eq!(st.note(1), None);
    }
    #[test]
    fn a_sender_highlight_stays_with_its_notice() {
        let mut st = crate::ui::tests::state();
        let note =
            os::notify::Note { id: 5, app: "Mail".into(), aumid: "mail".into(), title: String::new(), body: String::new(), at: 0, face: None, link: None, source: None, tray: None, asks: false };
        st.toast = Some(Toast::new(note, Instant::now() + Duration::from_secs(60), To::Sender));
        st.told_on = Some(1);
        assert_eq!(st.highlighted_sender(1), None);
        st.cfg.alerts.highlight_sender = true;
        assert_eq!(st.highlighted_sender(1).as_deref(), Some("mail"));
        assert_eq!(st.highlighted_sender(2), None);
        st.cfg.alerts.muted.push("mail".into());
        assert_eq!(st.highlighted_sender(1), None);
        st.cfg.alerts.muted.clear();
        st.cfg.alerts.do_not_disturb = true;
        assert_eq!(st.highlighted_sender(1), None);
        st.cfg.alerts.do_not_disturb = false;
        st.toast.as_mut().unwrap().to = To::Preview;
        assert_eq!(st.highlighted_sender(1), None);
        st.toast.as_mut().unwrap().to = To::Sender;
        st.toast.as_mut().unwrap().until = Instant::now();
        assert_eq!(st.highlighted_sender(1), None);
    }
    #[test]
    fn quiet_modes_retire_codes_without_replaying_them_on_resume() {
        let mut st = crate::ui::tests::state();
        let code = || Some(Code { digits: "482913".into(), from: "Bank".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
        st.cfg.alerts.codes = true;
        st.cfg.alerts.in_pill = false;
        st.code = code();
        st.prune_notices(&[]);
        assert!(st.code.is_some());
        st.cfg.alerts.do_not_disturb = true;
        st.prune_notices(&[]);
        assert!(st.code.is_none());
        st.cfg.alerts.do_not_disturb = false;
        st.timer = Some(Timer::focus(&st.cfg.home));
        st.code = code();
        assert!(st.quiet_mode());
        st.prune_notices(&[]);
        st.timer.as_mut().unwrap().paused = Some(Duration::from_secs(90));
        assert!(!st.quiet_mode());
        assert!(st.code.is_none());
        st.cfg.alerts.codes = false;
        st.code = code();
        st.prune_notices(&[]);
        assert!(st.code.is_none());
    }
    #[test]
    fn named_notices_stay_off_other_screens_after_hotplug_and_respect_privacy() {
        let mut st = crate::ui::tests::state();
        st.cfg.alerts.display = "desk".into();
        st.displays = [(1, "main"), (2, "desk")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.bars = vec![1, 2];
        let until = Instant::now() + Duration::from_secs(60);
        st.code = Some(Code { digits: "482913".into(), from: "Bank".into(), copied: false, until });
        st.told_on = Some(1);
        assert_eq!([st.pill(1), st.pill(2)], [Pill::Idle, Pill::Code]);
        st.code = None;
        let note =
            os::notify::Note { id: 4, app: "Mail".into(), aumid: "mail".into(), title: String::new(), body: String::new(), at: 0, face: None, link: None, source: None, tray: None, asks: false };
        st.toast = Some(Toast::new(note, until, To::Sender));
        st.cfg.alerts.card = Corner::TopIsland;
        assert_eq!([st.card(1), st.card(2)], [None, Some(Corner::TopIsland)]);
        st.displays.pop();
        st.bars = vec![1];
        st.told_on = None;
        assert_eq!(st.card(1), None);
        st.displays.push(Display { monitor: 7, key: "desk".into(), name: "Screen".into(), mirrors: vec!["projector".into()] });
        assert_eq!(st.card(7), None);
        st.bars.push(7);
        assert_eq!(st.card(7), Some(Corner::TopIsland));
        st.cfg.bar.on_screen("projector", |s| s.private_previews = true);
        assert_eq!(st.card(7), None);
        assert_eq!(st.card(1), None);
    }
    #[test]
    fn level_hold_never_revives_old_values_or_guesses_a_display() {
        let mut st = crate::ui::tests::state();
        let now = Instant::now();
        st.volume_until = Some(now);
        st.hold_level(true, now);
        assert!(!st.level_held);
        st.volume_until = Some(now + Duration::from_secs(1));
        st.hold_level(true, now);
        st.volume_until = Some(now);
        assert_eq!(st.pill(1), Pill::Volume);
        assert_eq!(st.hold_level(false, now), Some(now + crate::input::LEVEL));
        st.hush();
        st.screens = vec![os::power::Screen { monitor: 1, level: 0.3, panel: false }];
        st.light = Some((0.8, now + Duration::from_secs(1)));
        assert_eq!(st.light_target(), None);
        st.screens.push(os::power::Screen { monitor: 2, level: 0.8, panel: true });
        assert_eq!(st.light_target(), Some(2));
        st.light_monitor = Some(1);
        assert_eq!(st.light_target(), Some(1));
        st.screens.remove(0);
        assert_eq!(st.light_target(), None);
        st.hold_level(true, now);
        st.light = Some((0.8, now));
        assert_eq!(st.pill(1), Pill::Light);
        st.hush();
        assert!(!st.level_held && st.light_monitor.is_none() && st.light.is_none());
    }
    #[test]
    fn news_is_told_on_one_screen_or_on_all() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let until = Instant::now() + Duration::from_secs(60);
        st.code = Some(Code { digits: "482913".into(), from: "Bank".into(), copied: false, until });
        assert_eq!([st.pill(1), st.pill(2)], [Pill::Code, Pill::Code]);
        st.told_on = Some(2);
        assert_eq!([st.pill(1), st.pill(2)], [Pill::Idle, Pill::Code]);
        // The volume belongs to whoever turns it, wherever they look.
        st.volume_until = Some(until);
        assert_eq!([st.pill(1), st.pill(2)], [Pill::Volume, Pill::Volume]);
    }
    #[test]
    fn recent_countdowns_keep_six_distinct_valid_durations() {
        let history = timer_history([0, 72, 86401, -1, 86400, 72, 3, 4, 5, 6, 7]);
        assert_eq!(history, [72, 86400, 3, 4, 5, 6]);
        assert_eq!(timer_history(std::iter::once(5).chain(history)), [5, 72, 86400, 3, 4, 6]);
    }
    #[test]
    fn focus_rounds_keep_their_plan_and_stop_after_the_last_break() {
        let mut home = Config::default().home;
        home.break_minutes = 5;
        let mut single = Timer::focus(&home).next(5).unwrap();
        single.restart();
        assert!(single.finished_break() && single.next(5).is_none());
        let kept = single.snapshot(100, false);
        assert!(kept.resume(105).unwrap().single_break);
        assert!(!Timer::new(300, false).finished_break());
        home.focus_rounds = 3;
        let mut t = Timer::focus(&home);
        for round in 1..=3 {
            assert_eq!((t.focus, t.total, t.rounds.unwrap().round), (true, 1500, round));
            t.paused = Some(t.left());
            t.restart();
            t.go_on();
            let extension = Timer { rounds: t.rounds, ..Timer::new(300, true) };
            let rest = extension.next(0).unwrap();
            assert_eq!(rest.finished_break(), round == 3);
            assert_eq!((rest.focus, rest.total, rest.rounds.unwrap().round), (false, 300, round));
            if round == 3 {
                assert!(rest.next(0).is_none());
            } else {
                t = rest.next(0).unwrap();
            }
        }
        home.break_minutes = 0;
        let t = Timer::focus(&home).next(5).unwrap().next(5).unwrap();
        assert_eq!((t.focus, t.rounds.unwrap().round), (true, 3));
        assert!(t.next(5).is_none());
    }
    #[test]
    fn focus_rounds_survive_a_restart_between_stages() {
        let mut home = Config::default().home;
        home.focus_rounds = 2;
        home.break_minutes = 5;
        let mut kept = Timer::focus(&home).snapshot(100, false);
        kept.left = 10000;
        let json = serde_json::to_string(&kept).unwrap();
        let saved: smooth_core::store::KeptTimer = serde_json::from_str(&json).unwrap();
        let rest = saved.resume(110).unwrap();
        assert!(!rest.focus && rest.left == 300000);
        let work = rest.resume(415).unwrap();
        assert_eq!((work.rounds.unwrap().round, work.left), (2, 1495000));
        assert!(work.resume(2210).is_none());
        kept.paused = true;
        assert_eq!(kept.resume(5000).unwrap().left, 10000);
    }
    #[test]
    fn a_shutdown_snapshot_does_not_pause_the_live_clock() {
        let mut t = Timer::new(120, true);
        let frozen = t.snapshot(100, true);
        assert!(frozen.focus && t.paused.is_none());
        assert_eq!(frozen.now(10000), Some(frozen.left));
        assert_eq!(t.snapshot(100, false).now(10000), None);
        t.paused = Some(Duration::from_millis(2751));
        assert_eq!(t.snapshot(100, false).now(10000), Some(2751));
        t.restart();
        assert!(t.focus);
        assert_eq!(t.paused, Some(Duration::from_secs(120)));
        t.go_on();
        t.restart();
        assert!(t.paused.is_none() && t.left() > Duration::from_secs(115));
    }
    #[test]
    fn stopwatch_time_survives_reboot_and_reset_preserves_pause() {
        let prior = Duration::from_secs(365 * 86400);
        let mut t = Timer::up(prior);
        t.paused = Some(prior);
        t.go_on();
        assert!(t.left() >= prior);
        t.paused = Some(prior);
        t.restart();
        assert_eq!(t.paused, Some(Duration::ZERO));
        assert_eq!(t.snapshot(100, false).now(300), Some(0));
        t.go_on();
        t.restart();
        assert!(t.counts_up() && t.paused.is_none() && t.left() < Duration::from_secs(1));
    }
    #[test]
    fn a_stopwatch_counts_up_and_never_ends() {
        let mut t = Timer::up(Duration::from_secs(75));
        assert_eq!((t.shown().0.as_str(), t.over()), ("1:15", false));
        t.paused = Some(Duration::from_secs(90));
        t.go_on();
        assert_eq!((t.shown().0.as_str(), t.paused), ("1:30", None));
        assert!(Timer { ends: Instant::now(), ..Timer::new(60, false) }.over());
    }
    #[test]
    fn memory_alert_requires_continuous_samples_and_defers_dismissal() {
        let mut st = with(vec![]);
        st.cfg.bar.put(Island::Memory, Some(smooth_core::config::Zone::Right));
        let shown = |st: &State, monitor| st.visible_islands(monitor).any(|i| i == Island::Memory);
        assert!(shown(&st, 1));
        st.cfg.bar.memory_alert = true;
        st.cfg.bar.combine = true;
        st.cfg.bar.all_screens = true;
        st.displays = [(1, "one"), (2, "two")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.cfg.bar.on_screen("two", |s| s.without.push(Island::Memory));
        assert!(!shown(&st, 1));
        let base = Instant::now();
        let read = |st: &mut State, secs, used, held| st.memory_alert.observe(used, if used == 0 { 0 } else { 100 }, held, base + Duration::from_secs(secs));
        for (secs, used) in [(0, 90), (2, 85), (7, 90), (12, 95), (52, 95), (57, 99)] {
            assert!(!read(&mut st, secs, used, false));
        }
        assert!(read(&mut st, 62, 90, false));
        assert!(shown(&st, 1) && !shown(&st, 2));
        for (secs, used) in [(65, 40), (70, 75), (75, 50), (80, 50), (85, 0)] {
            assert!(!read(&mut st, secs, used, false));
        }
        for secs in (90..120).step_by(5) {
            assert!(!read(&mut st, secs, 60, false));
        }
        assert!(!read(&mut st, 120, 60, true));
        assert!(shown(&st, 1));
        assert!(read(&mut st, 122, 60, false));
        assert!(!shown(&st, 1));
        st.cfg.bar.memory_alert = false;
        assert!(shown(&st, 1) && !shown(&st, 2));
    }

    #[test]
    fn local_sessions_do_not_move_other_messages_or_use_private_screens() {
        let mut st = with(vec![]);
        st.cfg.alerts.card = Corner::Off;
        let e = smooth_core::agents::SessionEvent::parse(br#"{"agent":"tool","session_id":"1","status":"failed","message":"private"}"#, "", 50).unwrap();
        st.sessions.update(e, Agents::All, 50);
        st.toast = Some(Toast::local(st.sessions.next_alert(Agents::All, 50).unwrap(), 60, 50));
        assert_eq!(st.card(1), Some(Corner::TopIsland));
        assert!(st.pill(1) != Pill::Toast);
        st.displays = vec![Display { monitor: 1, key: "one".into(), name: String::new(), mirrors: vec![] }];
        st.cfg.bar.on_screen("one", |s| s.private_previews = true);
        assert_eq!(st.card(1), None);
        let toast = st.toast.as_mut().unwrap();
        assert!(!toast.note.body.contains("private"));
        assert!(toast.note.link.is_none());
        toast.to = To::Sender;
        assert_eq!(st.notice_corner(), Corner::Off);
    }
    #[test]
    fn top_island_only_shows_active_news_on_allowed_screens() {
        let mut st = with(vec![]);
        st.cfg.alerts.card = Corner::TopIsland;
        assert_eq!(st.card(1), None);
        let note =
            os::notify::Note { id: 0, app: "Smooth".into(), aumid: String::new(), title: "Preview".into(), body: String::new(), at: 0, face: None, link: None, source: None, tray: None, asks: false };
        let preview = Toast::new(note, Instant::now() + Duration::from_secs(60), To::Preview);
        st.toast = Some(preview.clone());
        assert_eq!(st.card(1), Some(Corner::TopIsland));
        assert!(st.pill(1) == Pill::Idle);
        st.end_preview();
        assert!(st.card(1).is_none() && st.notes.is_empty());
        st.toast = Some(Toast { to: To::Sender, ..preview });
        st.end_preview();
        st.cfg.pill.visible = false;
        st.told_on = Some(2);
        assert_eq!([st.card(1), st.card(2)], [None, Some(Corner::TopIsland)]);
        st.displays.push(Display { monitor: 2, key: "tv".into(), name: "tv".into(), mirrors: vec![] });
        st.cfg.bar.on_screen("tv", |s| s.private_previews = true);
        st.told_on = None;
        assert_eq!([st.card(1), st.card(2)], [Some(Corner::TopIsland), None]);
        st.toast.as_mut().unwrap().until = Instant::now();
        assert!(st.card(1).is_none());
    }
    #[test]
    fn news_is_in_the_pill_or_on_a_card() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let note = os::notify::Note { id: 1, app: "a".into(), aumid: String::new(), title: "b".into(), body: String::new(), at: 0, face: None, link: None, source: None, tray: None, asks: false };
        st.toast = Some(Toast::new(note, Instant::now() + Duration::from_secs(60), To::Sender));
        assert!(st.pill(1) == Pill::Toast && st.card(1).is_none());
        st.cfg.pill.visible = false;
        assert!(st.pill_away(1) && st.card(1) == Some(Corner::BottomRight));
        assert_eq!(st.cfg.alerts.card, Corner::Off);
        st.cfg.pill.visible = true;
        assert!(st.pill(1) == Pill::Toast && st.card(1).is_none());
        st.cfg.alerts.card = Corner::TopRight;
        assert!(st.pill(1) == Pill::Idle && st.card(1) == Some(Corner::TopRight));
        st.told_on = Some(2);
        assert_eq!([st.card(1), st.card(2)], [None, Some(Corner::TopRight)]);
        st.displays.push(Display { monitor: 2, key: "tv".into(), name: "tv".into(), mirrors: vec![] });
        st.cfg.bar.on_screen("tv", |s| s.private_previews = true);
        st.told_on = None;
        assert_eq!([st.card(1), st.card(2)], [Some(Corner::TopRight), None]);
        st.cfg.alerts.card = Corner::Off;
        assert!(st.pill(1) == Pill::Toast && st.pill(2) == Pill::Idle);
        st.shot = Some(Shot { id: 2, until: Instant::now() + Duration::from_secs(120), away: false });
        assert!(st.pill(1) == Pill::Shot && st.pill(2) == Pill::Idle);
        st.cfg.bar.on_screen("tv", |s| s.private_previews = false);
        assert!(st.pill(2) == Pill::Shot);
    }
    pub fn track(app: &str, playing: bool) -> os::media::Track {
        let (title, artist) = ("Northern Lights".into(), "The Quiet Hours".into());
        os::media::Track {
            revision: 1,
            app: app.into(),
            title,
            artist,
            cover: None,
            playing,
            rate: 1.,
            position: 0.0,
            duration: 200.0,
            at: Instant::now(),
            can_next: true,
            can_prev: true,
            can_seek: true,
            shuffle: None,
            repeat: None,
            source: Some(0),
            sources: 1,
        }
    }
    #[test]
    fn media_seek_targets_the_recording_even_after_a_refresh() {
        let mut playing = track("Player", true);
        let selected = playing.revision;
        playing.position += 3.0;
        playing.source = Some(2);
        assert!(playing.seekable(selected));
        let mut next = playing.clone();
        next.revision += 1;
        assert_ne!(playing, next);
        assert!(!next.seekable(selected));
        playing.can_seek = false;
        assert!(!playing.seekable(selected));
    }
    #[test]
    fn lyric_adjustments_affect_only_the_display_and_its_next_wakeup() {
        let mut st = crate::ui::tests::state();
        let mut song = track("AppleMusic.exe", false);
        song.position = 2.;
        st.track = Some(song);
        st.lyrics = Some([3., 5.].map(|at| Line { at, text: String::new() }).into());
        for (ms, line, next) in [(-250, None, 255), (0, Some(0), 2005), (500, Some(0), 1505)] {
            st.cfg.pill.lyric_offset = ms;
            assert_eq!((st.line(), st.next_line()), (line, Some(next)));
            assert_eq!(st.music().unwrap().now(), 2.);
        }
        st.track.as_mut().unwrap().rate = 2.;
        assert_eq!(st.next_line(), Some(755));
        st.cfg.pill.lyric_colour = st.pal.solid.hex();
        st.cfg.pill.lyric_offset = 9000;
        st.cfg = Config::parse(&st.cfg.text().unwrap());
        assert_eq!(st.cfg.pill.lyric_offset, 3000);
        st.sync_accent();
        assert_eq!(st.draft(Field::LyricColour), st.pal.solid.hex());
        assert!(st.lyric_ink(st.pal).contrast(st.pal.solid) >= 4.5);
    }
    #[test]
    fn apple_music_highlight_and_timer_share_a_lead_without_moving_the_track() {
        let mut st = crate::ui::tests::state();
        st.lyrics = Some([2., 5.].map(|at| Line { at, text: String::new() }).into());
        for (app, lead) in [("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App", 1.), ("AppleMusic.exe", 1.), ("Other", 0.)] {
            for (position, line, delay) in [(1.75, None, Some(255)), (2., Some(0), Some(3005)), (5., Some(1), None)] {
                let mut t = track(app, false);
                t.position = position - lead;
                st.track = Some(t);
                assert_eq!((st.line(), st.next_line()), (line, delay));
                assert_eq!(st.music().unwrap().now(), position - lead);
                assert_eq!(st.lyrics.as_ref().unwrap()[0].at, 2.);
            }
        }
    }
    #[test]
    fn only_apple_music_metadata_can_have_an_album_after_the_artist() {
        let mut t = track("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App", true);
        t.artist = "Artist — Album (Live)".into();
        assert_eq!(t.matching_artist(), "Artist");
        assert_eq!(t.artist, "Artist — Album (Live)");
        t.app = "AppleMusic.exe".into();
        assert_eq!(t.matching_artist(), "Artist");
        t.app = "Other".into();
        assert_eq!(t.matching_artist(), t.artist);
        t.app = "AppleMusic.exe".into();
        for name in ["Artist—Artist", "Artist - Guest", " — Album", "Artist — "] {
            t.artist = name.into();
            assert_eq!(t.matching_artist(), name);
        }
    }
    #[test]
    fn the_pill_keeps_the_song_until_the_next_one() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        assert!(!st.between_songs(None, false));
        st.track = Some(track("a", true));
        let (paused, other) = (track("a", false), track("b", false));
        assert!(st.between_songs(None, false) && !st.between_songs(Some(&track("a", true)), false));
        assert!(!st.between_songs(Some(&paused), false), "the song stays in the pill anyway");
        st.now = Date::new(2026, 12, 24).at(14 * 60 + 30);
        st.own = vec![OwnEvent { title: "Dentist".into(), start: st.now + 600, all_day: None }];
        assert!(st.between_songs(Some(&paused), false));
        assert!(!st.between_songs(Some(&paused), true) && !st.between_songs(Some(&other), false));
    }
    #[test]
    fn seeking_does_not_announce_a_pause_or_resume_but_normal_controls_do() {
        let mut st = with(vec![]);
        st.cfg.home.new_songs = true;
        let current = track("Player", true);
        let mut pause = current.clone();
        pause.at += Duration::from_secs(20);
        pause.position = 20.;
        pause.playing = false;
        st.track = Some(current);
        assert!(st.between_songs(Some(&pause), false));
        assert!(!st.between_songs(Some(&pause), true));
        assert!(st.song_news(Some(&pause)).is_some());
        pause.position += 1.5;
        assert!(st.song_news(Some(&pause)).is_none());
        st.track = Some(pause.clone());
        let mut resumed = pause;
        resumed.playing = true;
        assert!(st.song_news(Some(&resumed)).is_some());
        resumed.position = 4.;
        assert!(st.song_news(Some(&resumed)).is_none());
        resumed.title = "Next".into();
        assert!(st.song_news(Some(&resumed)).is_some());
    }
    #[test]
    fn a_new_song_is_shown_for_a_moment_if_that_is_wanted() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let song = |title: &str, playing| os::media::Track { title: title.into(), ..track("a", playing) };
        let (a, b) = (song("One", true), song("Two", true));
        assert!(st.song_news(Some(&a)).is_none(), "it was already playing when Smooth began");
        st.track = Some(a.clone());
        assert!(st.song_news(Some(&b)).is_none(), "nobody asked for it");
        st.cfg.home.new_songs = true;
        assert!(st.song_news(Some(&b)).is_some() && st.song_news(Some(&song("One", false))).is_some());
        assert!(st.song_news(Some(&a)).is_none() && st.song_news(None).is_none());
        st.cfg.pill.quiet = vec!["a".into()];
        assert!(st.song_news(Some(&b)).is_none(), "the pill leaves this player out");
        st.cfg.pill.quiet.clear();
        st.timer = Some(Timer { ends: Instant::now(), ..Timer::new(60, false) });
        assert!(st.pill(0) == Pill::Timer);
        st.song_until = Some(Instant::now() + Duration::from_secs(9));
        assert!(st.pill(0) == Pill::Media);
    }
    #[test]
    fn player_wheel_keeps_fine_steps_and_feedback_on_the_original_player() {
        let mut st = with(vec![]);
        st.cfg.pill.player_wheel = true;
        st.track = Some(track("Music!Main", true));
        st.apps = vec![os::apps::App { id: "music!main".into(), target: r"D:\music.exe".into(), ..Default::default() }];
        let first = Instant::now();
        assert!(st.turn_player(1, 30, first).is_none());
        let Some(os::audio::Cmd::PlayerStep(p, 1)) = st.turn_player(1, 30, first + Duration::from_millis(10)) else { panic!() };
        assert_eq!(p.paths, [r"D:\music.exe"]);
        st.confirm_player(p.gesture, Some(0.42));
        assert_eq!(st.player_level(1), Some(Some(0.42)));
        assert_eq!(st.player_level(2), None);
        assert_eq!(st.pill(1), Pill::Media);
        assert!(st.volume_until.is_none());
        let second = first + Duration::from_millis(100);
        let Some(os::audio::Cmd::PlayerStep(_, -2)) = st.turn_player(2, -120, second) else { panic!() };
        st.confirm_player(first, Some(0.1));
        assert_eq!(st.player_level(2), None);
        st.confirm_player(second, None);
        assert_eq!(st.player_level(2), Some(None));
        st.track.as_mut().unwrap().revision += 1;
        assert_eq!(st.player_level(2), None);
        assert!(st.turn_player(2, 30, second).is_none());
        assert!(st.turn_player(2, 30, second + Duration::from_secs(2)).is_none());
    }
    #[test]
    fn brief_music_yields_while_audio_continues_and_reappears_on_resume() {
        let mut st = with(vec![]);
        st.cfg.pill.brief = true;
        st.cfg.alerts.seconds = 5;
        st.timer = Some(Timer::new(60, false));
        let now = Instant::now();
        let mut song = track("a", true);
        assert!(st.announce_song(Some(&song), now));
        st.track = Some(song.clone());
        assert!(st.pill(0) == Pill::Media);
        song.position = 4.0;
        assert!(!st.announce_song(Some(&song), now + Duration::from_secs(4)));
        assert_eq!(st.song_until, Some(now + Duration::from_secs(5)));
        st.song_until = Some(now);
        assert!(st.pill(0) == Pill::Timer && st.music().unwrap().playing);
        song.title = "Another".into();
        assert!(st.announce_song(Some(&song), now));
        st.track = Some(song.clone());
        song.playing = false;
        assert!(!st.between_songs(Some(&song), false));
        assert!(!st.announce_song(Some(&song), now));
        st.track = Some(song.clone());
        assert!(st.song_until.is_none() && st.pill(0) == Pill::Timer);
        song.playing = true;
        assert!(st.announce_song(Some(&song), now));
        st.cfg.pill.quiet.push("a".into());
        assert!(!st.announce_song(Some(&song), now));
        assert!(st.song_until.is_none());
        st.cfg.pill.quiet.clear();
        song.duration = 0.0;
        st.track = Some(song.clone());
        song.title = "Live: 01".into();
        assert!(!st.announce_song(Some(&song), now));
        st.timer = None;
        assert!(st.pill(0) != Pill::Media);
        st.cfg.pill.brief = false;
        assert!(st.pill(0) == Pill::Media);
    }
    #[test]
    fn a_selected_player_is_independent_of_the_exclusion_list() {
        let mut st = with(vec![]);
        st.cfg.pill.only_selected = true;
        st.cfg.pill.selected.push("Music".into());
        st.cfg.pill.quiet.push("Music".into());
        assert!(st.heard(&track("Music", true)));
        assert!(!st.heard(&track("Unknown", true)));
        st.cfg.pill.only_selected = false;
        assert!(!st.heard(&track("Music", true)));
    }
    #[test]
    fn music_that_is_left_out_is_not_in_the_pill() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.track = Some(track("video", true));
        assert_eq!(st.pill(0), Pill::Media);
        st.cfg.pill.quiet = vec!["video".into()];
        assert_eq!(st.pill(0), Pill::Idle);
        st.track = Some(track("songs", false));
        assert_eq!(st.pill(0), Pill::Media);
        st.cfg.pill.music = false;
        assert_eq!(st.pill(0), Pill::Idle);
    }
    #[test]
    fn music_paused_in_the_pill_stays_there() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.track = Some(track("player", false));
        st.events = vec![Event { calendar: None, title: "Dentist".into(), place: String::new(), start: st.now + 600, end: st.now + 1200, all_day: false, link: None }];
        assert!(matches!(st.pill(0), Pill::Next(..)));
        st.keys = Some(Keys { monitor: 1, width: 200.0, hold: true });
        assert_eq!(st.pill(0), Pill::Media);
        st.track = None;
        assert!(matches!(st.pill(0), Pill::Next(..)));
    }
    #[test]
    fn fullscreen_pill_respects_games_private_displays_empty_state_and_private_messages() {
        use smooth_core::config::PillPlace;
        let mut st = with(vec![]);
        st.cfg.pill.position = PillPlace::Top;
        st.cfg.pill.at_rest = AtRest::Greeting;
        assert!(!st.keep_fullscreen_pill(1, false));
        st.cfg.pill.over_full = true;
        assert!(st.keep_fullscreen_pill(1, false));
        assert!(!st.keep_fullscreen_pill(1, true));
        st.cfg.pill.at_rest = AtRest::Nothing;
        assert!(!st.keep_fullscreen_pill(1, false));
        st.track = Some(track("player", true));
        assert!(st.keep_fullscreen_pill(1, false));
        st.cfg.pill.position = PillPlace::Bar;
        assert!(!st.keep_fullscreen_pill(1, false));
        st.cfg.pill.position = PillPlace::Only;
        assert!(st.keep_fullscreen_pill(1, false));
        st.displays.push(Display { monitor: 2, key: "tv".into(), name: "tv".into(), mirrors: vec![] });
        st.cfg.bar.on_screen("tv", |s| s.private_previews = true);
        assert!(st.keep_fullscreen_pill(1, false));
        assert!(!st.keep_fullscreen_pill(2, false));
        let note = os::notify::Note { id: 1, app: "a".into(), aumid: String::new(), title: "b".into(), body: String::new(), at: 0, face: None, link: None, source: None, tray: None, asks: false };
        st.toast = Some(Toast::new(note, Instant::now() + Duration::from_secs(60), To::Sender));
        assert_eq!(st.pill(1), Pill::Toast);
        assert!(!st.keep_fullscreen_pill(1, false));
    }
    #[test]
    fn silent_music_gives_way_to_what_was_chosen() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.track = Some(track("player", false));
        let ago = |s| Instant::now().checked_sub(Duration::from_secs(s));
        st.silent = ago(400);
        assert_eq!(st.pill(0), Pill::Media);
        st.cfg.pill.at_rest = AtRest::Nothing;
        assert!(st.pill_away(0));
        st.silent = ago(20);
        assert_eq!((st.pill(0), st.pill_away(0)), (Pill::Media, false));
        st.track = None;
        assert!(st.pill_away(0));
        st.volume_until = Some(Instant::now() + Duration::from_secs(60));
        assert!(!st.pill_away(0));
    }
    #[test]
    fn blank_window_labels_follow_the_resolved_app_without_changing_its_title() {
        let mut st = with(vec![]);
        let mut w = os::wins::Win { hwnd: 1, title: "  ".into(), aumid: String::new(), exe: "dln_inc.exe".into(), pid: 1, topmost: false, minimized: false, monitor: 1 };
        st.owner.insert(w.hwnd, w.exe.clone());
        st.names.insert(w.exe.clone(), "Digilink Neo".into());
        assert_eq!(st.window_label(1, &w), "Digilink Neo");
        assert_eq!(st.window_label(2, &w), "Digilink Neo");
        assert_eq!(w.title, "  ");
        w.title = "Meeting".into();
        assert_eq!(st.window_label(1, &w), "Meeting");
    }
    #[test]
    fn previews_can_be_kept_for_apps_with_several_windows() {
        let mut st = with(vec![]);
        for (hwnd, app) in [(1, "one"), (2, "two"), (3, "two")] {
            st.owner.insert(hwnd, app.into());
            st.wins.push(os::wins::Win { hwnd, title: String::new(), aumid: String::new(), exe: String::new(), pid: 1, topmost: false, minimized: false, monitor: 1 });
        }
        let mut shown = |p| {
            st.cfg.bar.previews = p;
            ["none", "one", "two"].map(|id| st.previewed(id, 1))
        };
        assert_eq!(shown(Previews::Always), [false, true, true]);
        assert_eq!(shown(Previews::Several), [false, false, true]);
        assert_eq!(shown(Previews::Never), [false; 3]);
    }
    #[test]
    fn an_app_wears_the_badge_of_one_of_its_windows() {
        let mut st = with(vec![]);
        let task = |id: &str, windows: &[isize]| Task { id: id.into(), windows: windows.to_vec(), pinned: true };
        let b = Bitmap::new(1, 1, vec![255; 4]);
        st.badges.insert(11, b.clone());
        assert!(st.badge(&task("a", &[10, 11])) == Some(Badge::Picture(b)));
        assert!(st.badge(&task("a", &[10])).is_none() && st.badge(&task("a", &[])).is_none());
        // An app from the Store has a number instead, also without a window.
        st.numbers.insert("shop.chat_x!app".into(), "3".into());
        assert!(st.badge(&task("Shop.Chat_x!App", &[])) == Some(Badge::Number("3".into())));
        st.windows_badges = false;
        assert!(st.badge(&task("Shop.Chat_x!App", &[])).is_none() && st.badge(&task("a", &[11])).is_none());
        st.cfg = st.cfg.with("bar.follow_badges=false").unwrap();
        assert!(matches!(st.badge(&task("a", &[11])), Some(Badge::Picture(_))));
        assert!(st.badge(&task("Shop.Chat_x!App", &[])) == Some(Badge::Number("3".into())));
        st.cfg = st.cfg.reset(&crate::views::settings::reset(Page::Apps).1);
        assert!(!st.show_badges());
        st.windows_badges = true;
        assert!(st.show_badges());
        st.cfg.bar.follow_badges = false;
        st.cfg.bar.badges = false;
        assert!(st.badge(&task("Shop.Chat_x!App", &[])).is_none() && st.badge(&task("a", &[11])).is_none(), "switched off");
        st.cfg.bar.window_counts = true;
        assert!(st.badge(&task("a", &[10, 11])) == Some(Badge::Number("2".into())));
    }
    #[test]
    fn an_app_shows_the_work_that_will_take_longest() {
        let mut st = with(vec![]);
        let at = |percent| os::tray::Progress { percent, pace: os::tray::Pace::Going };
        st.progress = [(1, at(0)), (2, at(98)), (3, at(12)), (9, at(5))].into();
        let mut of = |windows: &[isize], on| {
            st.cfg.bar.badges = on;
            st.progress(&Task { id: "a".into(), windows: windows.to_vec(), pinned: false }).map(|p| p.percent)
        };
        assert_eq!((of(&[1, 2, 3], true), of(&[1, 2], true), of(&[1], true), of(&[2], false)), (Some(12), Some(98), None, None));
        st.cfg.bar.badges = true;
        for pace in [os::tray::Pace::Paused, os::tray::Pace::Failed] {
            st.progress.insert(1, os::tray::Progress { percent: 0, pace });
            assert_eq!(st.progress(&Task { id: "a".into(), windows: vec![1, 2], pinned: false }).unwrap().pace, pace);
        }
    }
    #[test]
    fn browser_buttons_track_the_only_open_profile_not_the_front_window() {
        let mut st = with(vec![]);
        let pins = vec!["Chrome".to_string(), "MSEdge".to_string()];
        let chrome = ("Chrome.UserData.Profile36", r"C:\Chrome\chrome.exe");
        let edge = ("MSEdge.UserData.Profile1", r"C:\Edge\msedge.exe");
        let site = ("Chrome.UserData.Profile36.site", chrome.1);
        let second = ("Chrome.UserData.Profile2", chrome.1);
        let plain = ("Chrome", chrome.1);
        let both = st.single_browser_profiles(&pins, [chrome, chrome, site, edge].into_iter());
        assert_eq!(both.get(chrome.0), Some(&pins[0]));
        assert_eq!(both.get(edge.0), Some(&pins[1]));
        st.browser_buttons = both;
        assert_eq!(st.bar_action_id("Chrome"), chrome.0);
        assert_eq!(st.bar_action_id("MSEdge"), edge.0);
        st.owner.insert(42, "Chrome".into());
        st.wins.push(os::wins::Win { hwnd: 42, pid: 3, title: "Article".into(), aumid: chrome.0.into(), exe: chrome.1.into(), monitor: 1, topmost: false, minimized: false });
        let profile = Profile { app: "Chrome".into(), name: "Work".into(), icon: "Work.ico".into(), command: format!(r#""{}" --profile-directory="Profile 36""#, chrome.1) };
        st.profiles.insert(chrome.0.into(), profile);
        let (program, args) = st.bar_profile("Chrome").unwrap().start();
        assert_eq!(program, chrome.1);
        assert_eq!(args, r#"--profile-directory="Profile 36""#);
        assert!(st.profile("Chrome").is_none());
        assert_ne!(st.app_name("Chrome"), "Work");
        st.profiles.get_mut(chrome.0).unwrap().command = r"C:\Other\other.exe".into();
        assert!(st.bar_profile("Chrome").is_none());
        for other in [plain, second, (chrome.0, r"D:\Chrome\chrome.exe")] {
            st.browser_buttons = st.single_browser_profiles(&pins, [other, chrome].into_iter());
            assert_eq!(st.bar_action_id("Chrome"), "Chrome");
        }
        let single = |st: &State| st.single_browser_profiles(&pins, [chrome].into_iter());
        for hidden in [chrome.0, "Chrome"] {
            st.cfg.bar.hidden_apps = vec![hidden.into()];
            assert!(single(&st).is_empty());
        }
        st.cfg.bar.hidden_apps.clear();
        st.cfg.bar.always_show.push(chrome.0.into());
        assert!(single(&st).is_empty());
        st.cfg.bar.always_show.clear();
        assert!(st.single_browser_profiles(&["Chrome".into(), chrome.0.into()], [chrome].into_iter()).is_empty());
        st.shortcuts.push(smooth_core::tasks::Shortcut { id: chrome.0.into(), file: "Work.lnk".into(), ..Default::default() });
        assert!(single(&st).is_empty());
    }

    #[test]
    fn a_pinned_profile_is_known_without_a_window() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let p = |name: &str, icon: &str| Profile { app: "B".into(), name: name.into(), icon: icon.into(), command: "b.exe".into() };
        st.cfg.bar.profiles.insert("B.2".into(), p("Work", r"C:\2.ico"));
        assert_eq!(st.app_name("B.2"), "Work");
        assert!(st.icon("B.2").is_none() && st.wanted.borrow().contains(r"C:\2.ico"), "its own picture is asked for");
        // An open window knows better.
        st.profiles.insert("B.2".into(), p("Renamed", ""));
        assert_eq!(st.app_name("B.2"), "Renamed");
        assert!(st.icon("B.2").is_none() && st.wanted.borrow().contains("B"));
    }
    #[test]
    fn holiday_badges_require_explicit_schedules() {
        let mut st = with(vec![]);
        let day = Date::new(2026, 9, 30);
        let event = |title: &str, all_day| Event { calendar: Some(0), title: title.into(), start: day.at(0), end: day.add(2).at(0), place: String::new(), link: None, all_day };
        st.events = vec![event("国庆节 假期 第1天/共7天", false), event("国庆节 放假 申请", true), event("上班", true), event("国庆节", true)];
        for e in &st.events {
            assert_eq!(e.china_holiday(), None);
        }
        let holiday = "中秋节、国庆节 假期 第1天/共8天";
        st.events.push(event(holiday, true));
        assert_eq!(st.holiday(day), None);
        st.cfg.feeds.china_holidays = true;
        assert_eq!(st.holiday(day.add(1)), Some((Holiday::Off, holiday)));
        assert_eq!(st.holiday(day.add(2)), None);
        assert_eq!(st.marks(day).last(), Some(Some(st.pal.good)));
        let work = "国庆节 补班 第1天/共2天";
        st.events.push(Event { start: day.at(540), end: day.at(1080), ..event(work, false) });
        assert_eq!(st.holiday(day), Some((Holiday::Work, work)));
        assert!(st.agenda(day).iter().any(|e| e.6 == Some(st.pal.warn)));
    }
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let d = Date::new(2026, 12, 24);
        assert_eq!(st.marks(d).count(), 0);
        st.cfg.feeds.subscribe("https://example.org/calendar".into(), "#4ade80");
        st.events = vec![Event { calendar: Some(0), title: "Holiday".into(), place: String::new(), start: d.at(0), end: d.add(2).at(0), all_day: true, link: None }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].0, v[0].1), (1, day.at(0), day.add(1).at(0)));
            assert_eq!(v[0].6, Color::parse("#4ade80"));
            assert_eq!(st.marks(day).next(), Some(v[0].6));
        }
        assert!(st.agenda(d.add(2)).is_empty());
        st.own = (0..5).map(|h| OwnEvent { title: "x".into(), start: d.at(h * 60), all_day: None }).collect();
        assert_eq!([st.marks(d).take(3).count(), st.marks(d).count(), st.marks(d.add(1)).count(), st.marks(d.add(2)).count()], [3, 6, 1, 0]);
        assert!(st.marks(d).skip(1).all(|colour| colour.is_none()));
        st.cfg.feeds.colour_calendar(0, "");
        assert!(st.agenda(d).iter().all(|e| e.6.is_none()));
    }
    #[test]
    fn reminders_survive_clock_refresh_and_calendar_sync_without_repeating() {
        let mut st = with(vec![]);
        let start = Date::new(2026, 12, 24).at(0);
        let event = |title: &str, start, all_day| OwnEvent { title: title.into(), start, all_day };
        st.own = vec![event("Legacy", start, None), event("Night train", start, Some(false)), event("Birthday", start, Some(true))];
        st.now = start - 600;
        st.cfg.home.remind_minutes = 0;
        assert!(st.file_reminders(st.now, 1).is_none());
        st.cfg.home.remind_minutes = 10;
        assert!(st.file_reminders(start - 601, 2).is_none());
        let first = st.file_reminders(st.now, 3).unwrap();
        assert_eq!(first.title, "Night train");
        assert_eq!(st.notes.len(), 1);
        assert_eq!(first.windows_id(), None);
        assert_eq!(st.remove_note(first.id), None);
        assert!(st.file_reminders(start - 3600, 4).is_none());
        assert!(st.file_reminders(start - 600, 5).is_none());
        assert!(st.notes.is_empty());

        // Two appointments arrive after the lead boundary, with an expired
        // event and a recurring all-day entry in the same calendar snapshot.
        let link = "https://meet.google.com/abc-defg-hij";
        let meeting = |title: &str, start, all_day| Event { calendar: Some(0), title: title.into(), place: "Studio".into(), start, end: start + 3600, all_day, link: Some(link.into()) };
        st.events = vec![meeting("Later", start + 60, false), meeting("Earlier", start, false), meeting("Old", start - 600, false), meeting("Holiday", start, true)];
        let n = st.file_reminders(start - 300, 6).unwrap();
        assert_eq!(n.title, "Earlier");
        assert_eq!(n.link.as_deref(), Some(link));
        assert!(n.body.ends_with("Studio"));
        assert_eq!(st.notes.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["Earlier", "Later"]);
        assert!(st.file_reminders(start, 7).is_none());
        let win = os::notify::Note { id: u64::from(u32::MAX), at: 8, ..n.clone() };
        st.set_windows_notes(vec![win.clone()]);
        assert_eq!(st.notes[0], win);
        assert_eq!(st.remove_note(n.id), None);
        assert_eq!(st.remove_note(win.id), Some(u32::MAX));
        st.set_windows_notes(vec![]);
        assert_eq!(st.notes.len(), 1);
        assert_eq!(st.notes[0].title, "Later");
        st.notes.clear();
        st.set_windows_notes(vec![]);
        assert!(st.file_reminders(start + 10, 9).is_none() && st.notes.is_empty());
    }
    #[test]
    fn the_pill_shows_events_of_your_own() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let d = Date::new(2026, 12, 24);
        let own = |title: &str, start| OwnEvent { title: title.into(), start, all_day: None };
        st.now = d.at(14 * 60 + 30);
        st.own = vec![own("Later", d.at(16 * 60)), own("Dentist", d.at(15 * 60))];
        assert_eq!(st.pill(0), Pill::Next(d.at(15 * 60), "Dentist".into()));
        st.events = vec![Event { calendar: None, title: "Call".into(), place: String::new(), start: d.at(14 * 60 + 45), end: d.at(15 * 60), all_day: false, link: None }];
        assert_eq!(st.pill(0), Pill::Next(d.at(14 * 60 + 45), "Call".into()));
        // One without a time is kept at midnight, and does not start then.
        st.now = d.at(23 * 60 + 30);
        st.own = vec![own("Birthday", d.add(1).at(0))];
        assert_eq!(st.next_event(), None);
        let tomorrow = d.add(1);
        let part = |st: &State| {
            let e = &st.agenda(tomorrow)[0];
            smooth_core::date::part(e.0, e.1, tomorrow)
        };
        assert_eq!(part(&st), smooth_core::date::Part::Whole);
        st.own[0].all_day = Some(false);
        assert_eq!(part(&st), smooth_core::date::Part::From(0));
        assert_eq!(st.next_event(), Some((tomorrow.at(0), "Birthday")));
    }
}
