//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
use crate::stash::Stash;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top });
choice!(OpenOnScreen { Off, New, All });
choice!(LevelAt { Pill, Top, Bottom, Left, Right });
choice!(PillPlace { Bar, Top, Only });
choice!(PillWidth { Auto, Medium, Wide });
choice!(ProfileKey { Off, F9, F10, F11 });
choice!(WinShortcut { Start, App, NewWindow, AppMenu, Admin, Quick, Tray, System, Notifications, Sound });
impl WinShortcut {
    /// Only the hook uses a mask. Settings store the names, not the bit positions.
    pub fn bit(self) -> u32 {
        1 << self as u32
    }
}
choice!(HotAction { Off, Desktop, Peek, Start, Notes, Quick, TaskView, Previous, Next });
choice!(DeskScope { System, Current, All });
impl DeskScope {
    pub fn includes_other_desktops(self, system: bool) -> bool {
        match self {
            Self::System => system,
            Self::Current => false,
            Self::All => true,
        }
    }
}

const CORNERS: [&str; 4] = ["top-left", "top-right", "bottom-left", "bottom-right"];

choice!(
    /// How the cards in an app's window picker are arranged.
    PreviewOrder { Front, Oldest, Newest, Position }
);
choice!(
    /// Which open apps the bar of a screen shows, when there is one on every screen. `MainAndOwn`: all of them on the
    /// main one, elsewhere those with a window there. `Own`: on each those with a window there; pins stay on the main one.
    AppsOn { Everywhere, MainAndOwn, Own }
);
choice!(
    /// A grouped click cycles, opens previews, or minimises the active group. Apart gives each window its own icon.
    Several { Next, Show, Minimize, Apart }
);
choice!(
    /// Which apps show their windows while somebody points at them.
    Previews { Always, Several, Never }
);
choice!(
    /// What is under the icon of an open app. Without marks there is still one when the app wants attention.
    Marks { Dots, Lines, None }
);
choice!(
    /// What the wheel does over an app of the bar: nothing, go through its windows, or change how loud it is.
    Wheel { Nothing, Windows, Volume }
);
choice!(
    /// Where on the bar an island is: in the row in the middle of the screen, or in one of those at its ends.
    Zone { Middle, Left, Right }
);
choice!(
    /// Ready-made places for the islands: all in the middle, or Start and the apps on the left and the clock on the right.
    Layout { Middle, Windows }
);
choice!(
    /// Whether the bar lies on one strip of glass from side to side: never, while a window fills the screen, or always.
    Backing { Off, Filled, Always }
);
choice!(BackingStyle { Original, Match, Fade, Frost, Dock });
impl BackingStyle {
    pub fn samples(self) -> bool {
        matches!(self, Self::Match | Self::Fade | Self::Dock)
    }
}
choice!(
    /// Where Alt+Tab opens.
    SwitcherAt { Middle, Bar }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always, Active }
);
choice!(
    /// Used follows the foreground window; Pointer follows the mouse even without a click.
    TellOn { All, Main, Used, Pointer }
);
choice!(
    /// Placement of a notification separate from the bar. Off uses the bar's pill.
    Corner { Off, TopLeft, TopRight, BottomLeft, BottomRight, TopIsland, TopCenter, BottomCenter }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names, Icons, Balance, Both }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(
    /// Free space, active time, logical read and write rates or physical drive temperature.
    DiskShows { Free, Activity, Speed, Temperature }
);
choice!(
    /// What the island of the graphics card tells.
    GpuShows { Load, Memory, Temperature, All }
);
choice!(
    /// Together shows rings and Single shows one button for the same overview.
    Meters { Full, Tight, Compact, Number, Icons, Together, Single }
);
choice!(
    /// What the pill shows while nothing is going on. `Weather` is the date until there is a forecast. `Nothing`: the pill is not on
    /// the bar until there is something to say.
    AtRest { Greeting, Date, Weather, Words, Dot, Nothing }
);
choice!(
    /// How the virtual desktops look on their island.
    Desks { Dots, Numbers }
);
choice!(
    /// What the wheel does over the bar: change the volume, over the pill and the status, or go to another virtual desktop.
    Scrolling { Volume, Desktops }
);
choice!(
    /// When the status island names the language of the keyboard. `Auto`: when there is something to choose from.
    Shows { Auto, Always, Never }
);
choice!(
    /// What the status island shows, unless it is hidden. The microphone and the camera only while they are in use.
    Symbol { Clock, Weather, Network, Sound, Battery, Microphone, Camera }
);
choice!(
    /// When the battery has its percentage next to it.
    Percentage { Always, Low, Never }
);
choice!(BatteryIcon { Classic, Capsule, Segmented, Upright });
choice!(BatteryPlace { Auto, Status, Pill });
choice!(DeviceAlerts { Auto, On, Off });
choice!(
    /// Date on the bar, independent of the calendars shown in the flyout.
    DateShows { Day, Windows, Full, Lunar, Hijri, Bangla, Off }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(
    /// The thin line around the glass.
    Border { Normal, Clear, Off, Colour }
);
choice!(Theme { Dark, Light, Auto });
choice!(
    /// Whether things move: as Windows is told to, in any case, or not at all.
    Animations { Windows, On, Off }
);
choice!(MotionStyle { Springy, Calm });
choice!(
    /// Whether to go easy on the battery: while Windows does, in any case, or never.
    Saving { Windows, Always, Never }
);
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(WeatherModel { Auto, Cma, Ecmwf, Gfs });
impl WeatherModel {
    pub fn forecast_id(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::Cma => Some("cma_grapes_global"),
            Self::Ecmwf => Some("ecmwf_ifs025"),
            Self::Gfs => Some("gfs_global"),
        }
    }
}
choice!(
    /// How Start shows all apps: tiles, a list under letters, or grouped tiles.
    AppsAs { Grid, List, Categories }
);
choice!(
    /// Pill and Apps expand in place. Bottom stays at the screen bottom even with a top bar.
    StartAt { Pill, Middle, Button, Apps, Dock, Bottom }
);
choice!(
    /// What the Start button looks like. `Picture`: the one chosen for it under `icons`.
    StartButton { Smooth, Squares, Picture, Hidden }
);
choice!(StartSize { Small, Normal, Large });
choice!(HomeHeight { Compact, Normal, Tall });
choice!(FileOrder { Modified, Runs, Name, Path, Size, Created, Accessed, LastRun });
choice!(Engine { Google, DuckDuckGo, Bing, Brave, Qwant, Startpage, Ecosia, Kagi, Baidu, Sogou, So, Own });

impl Engine {
    /// Those with an address of their own.
    pub const KNOWN: [(Engine, &str, &str); 11] = [
        (Engine::Google, "Google", "https://www.google.com/search?q=%s"),
        (Engine::DuckDuckGo, "DuckDuckGo", "https://duckduckgo.com/?q=%s"),
        (Engine::Bing, "Bing", "https://www.bing.com/search?q=%s"),
        (Engine::Baidu, "百度", "https://www.baidu.com/s?wd=%s"),
        (Engine::Sogou, "搜狗", "https://www.sogou.com/web?query=%s"),
        (Engine::So, "360 搜索", "https://www.so.com/s?q=%s"),
        (Engine::Brave, "Brave", "https://search.brave.com/search?q=%s"),
        (Engine::Qwant, "Qwant", "https://www.qwant.com/?q=%s"),
        (Engine::Startpage, "Startpage", "https://www.startpage.com/do/search?q=%s"),
        (Engine::Ecosia, "Ecosia", "https://www.ecosia.org/search?q=%s"),
        (Engine::Kagi, "Kagi", "https://kagi.com/search?q=%s"),
    ];
}

/// The site of an address to search with, which has `%s` where the words go.
pub fn site(address: &str) -> Option<&str> {
    let rest = address.strip_prefix("https://").or_else(|| address.strip_prefix("http://"))?;
    let (host, path) = rest.split_at(rest.find(['/', '?', '#'])?);
    let plain = |s: &str| !s.contains(|c: char| c.is_whitespace() || c.is_control());
    (!host.is_empty() && !host.contains(['%', '@']) && path.contains("%s") && plain(rest)).then(|| host.strip_prefix("www.").unwrap_or(host))
}

impl SearchCfg {
    /// The first slider stop keeps the original content-driven size. The rest
    /// select 40–100% of the room on this display in five-point steps.
    pub fn height_at(fraction: f32) -> u8 {
        match (fraction.clamp(0., 1.) * 13.).round() as u8 {
            0 => 0,
            step => 35 + 5 * step,
        }
    }
    pub fn height_fraction(&self) -> f32 {
        f32::from(self.start_height.saturating_sub(35)) / 65.
    }
    /// A floating panel cannot replace a bar island. Preserve the original
    /// choice so it can take effect again when floating panels are disabled.
    pub fn start_position(&self, bar: &Bar) -> StartAt {
        match self.start_at {
            StartAt::Pill | StartAt::Apps if bar.panels_float() => StartAt::Dock,
            StartAt::Pill if bar.split => StartAt::Button,
            at => at,
        }
    }
    pub fn recent_grid(&self) -> bool {
        self.all_apps && self.apps_as == AppsAs::Grid && self.recent_first
    }
    pub fn remember_apps(&self) -> bool {
        self.recent_apps || self.recent_grid()
    }
    /// A display name in Smooth, never the Windows shortcut or its launch identity.
    pub fn name_for<'a>(&'a self, id: &str, original: &'a str) -> &'a str {
        self.aliases.get(id).map(String::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(original)
    }
    pub fn rename(&mut self, id: &str, original: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() || name == original {
            self.aliases.remove(id);
        } else {
            self.aliases.insert(id.to_owned(), name.to_owned());
        }
    }
    /// What searches the web, and its address for `q`. Without a usable address of one's own it is the first of the known ones.
    pub fn web(&self, q: &str) -> (&str, String) {
        let known = Engine::KNOWN.iter().find(|k| k.0 == self.engine).map(|k| (k.1, k.2));
        let own = || site(&self.own).map(|name| (name, self.own.as_str()));
        let (name, address) = known.or_else(own).unwrap_or((Engine::KNOWN[0].1, Engine::KNOWN[0].2));
        (name, address.replace("%s", &crate::search::encode(q)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    /// A built-in part of the menu bar, never stored in a user's island order.
    #[serde(skip)]
    AppMenu,
    Status,
    Clock,
    Brightness,
    Clipboard,
    Notifications,
    Todos,
    Music,
    Batteries,
    Pill,
    Apps,
    Memory,
    Cpu,
    Gpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Progress,
    Wallpaper,
    Tray,
    Desktops,
    TaskView,
    Switcher,
    ShowDesktop,
    RecycleBin,
    Microphone,
    TouchKeyboard,
    Start,
    SearchButton,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Clock,
        Island::Brightness,
        Island::Microphone,
        Island::TouchKeyboard,
        Island::Clipboard,
        Island::Notifications,
        Island::Todos,
        Island::Music,
        Island::Batteries,
        Island::Pill,
        Island::Start,
        Island::SearchButton,
        Island::TaskView,
        Island::Switcher,
        Island::Apps,
        Island::Memory,
        Island::Cpu,
        Island::Gpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::Github,
        Island::ScreenTime,
        Island::Progress,
        Island::Wallpaper,
        Island::Tray,
        Island::Desktops,
        Island::RecycleBin,
        Island::ShowDesktop,
    ];
    /// Those that measure the computer.
    pub fn meter(self) -> bool {
        matches!(self, Island::Memory | Island::Cpu | Island::Gpu | Island::Disk | Island::Network)
    }
    /// The pill, the apps and the clock are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
}

/// A tile of quick settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tile {
    Network,
    Bluetooth,
    Sound,
    Power,
    Vpn,
    Quiet,
    Focus,
    Theme,
    Screenshot,
    ColourPicker,
    NightLight,
    DarkMode,
    Airplane,
    Hotspot,
    BatterySaver,
    Microphones,
    Cast,
    Accessibility,
    Project,
    Keyboard,
}

impl Tile {
    pub const ALL: &'static [Tile] = &[
        Tile::Network,
        Tile::Bluetooth,
        Tile::Sound,
        Tile::Power,
        Tile::Vpn,
        Tile::Quiet,
        Tile::Focus,
        Tile::Theme,
        Tile::Screenshot,
        Tile::ColourPicker,
        Tile::NightLight,
        Tile::DarkMode,
        Tile::Airplane,
        Tile::Hotspot,
        Tile::BatterySaver,
        Tile::Microphones,
        Tile::Cast,
        Tile::Accessibility,
        Tile::Project,
        Tile::Keyboard,
    ];
    /// The wide ones come first, and also say how things stand.
    pub fn wide(self) -> bool {
        matches!(self, Tile::Network | Tile::Bluetooth | Tile::Sound | Tile::Power | Tile::Vpn)
    }
}

/// A list without the names that this version does not know. They come from a newer one, or are typos.
fn known<'a, D: Deserializer<'a>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(Vec::<toml::Value>::deserialize(d)?.into_iter().filter_map(|v| v.try_into().ok()).collect())
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub switcher: Switcher,
    pub quick: QuickCfg,
    pub status: Status,
    pub pill: PillCfg,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
    pub tools: Tools,
}

/// Something of Windows another program can stand in for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    TaskManager,
    Files,
    Settings,
    Search,
    BatteryHub,
    OpenCodeGo,
    Muse,
}
/// Those programs. Empty is the one of Windows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tools {
    pub task_manager: String,
    pub file_manager: String,
    /// Launcher for the optional Search button, independent of Win+S.
    pub search: String,
    /// Gets the address of the page, such as `ms-settings:display`.
    pub settings: String,
    /// Optional, explicitly selected one-shot peripheral reader. Never searched for on PATH.
    pub battery_hub: String,
    /// Opt-in CLI. Imported settings may not select an executable.
    pub opencode_go: String,
    pub muse: String,
}
impl Tools {
    pub fn slot(&mut self, t: Tool) -> &mut String {
        match t {
            Tool::TaskManager => &mut self.task_manager,
            Tool::Files => &mut self.file_manager,
            Tool::Search => &mut self.search,
            Tool::Settings => &mut self.settings,
            Tool::BatteryHub => &mut self.battery_hub,
            Tool::OpenCodeGo => &mut self.opencode_go,
            Tool::Muse => &mut self.muse,
        }
    }
    /// The path of the program that was chosen. "Copy as path" puts quotes around it.
    pub fn chosen(&self, t: Tool) -> Option<&str> {
        let p = match t {
            Tool::TaskManager => &self.task_manager,
            Tool::Files => &self.file_manager,
            Tool::Search => &self.search,
            Tool::Settings => &self.settings,
            Tool::BatteryHub => &self.battery_hub,
            Tool::OpenCodeGo => &self.opencode_go,
            Tool::Muse => &self.muse,
        };
        Some(p.trim().trim_matches('"').trim()).filter(|p| !p.is_empty())
    }
}
impl Tool {
    /// Settings links can come from another app's notification. They must
    /// remain a single argument when a custom settings tool is selected.
    pub(crate) fn settings_address(target: &str) -> bool {
        !target.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"')
    }
    /// Whose work it is to open this, and the words the program gets for it.
    pub fn of(target: &str, folder: bool) -> Option<(Tool, String)> {
        let low = target.to_lowercase();
        if low.starts_with("ms-settings:") {
            return Self::settings_address(target).then(|| (Tool::Settings, target.to_owned()));
        }
        match low.rsplit('\\').next() {
            Some("taskmgr.exe") => Some((Tool::TaskManager, String::new())),
            Some("explorer.exe") => Some((Tool::Files, String::new())),
            // After a single backslash the quote would belong to the path, as in "D:\".
            _ if folder => Some((Tool::Files, format!("\"{target}{}\"", if target.ends_with('\\') { "\\" } else { "" }))),
            _ => None,
        }
    }
}

/// Up to 0.6 there were four sizes, and they had names.
fn percent<'a, D: serde::Deserializer<'a>>(d: D) -> Result<f32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Size {
        Number(f32),
        Name(String),
    }
    Ok(match Size::deserialize(d)? {
        Size::Number(n) => n,
        Size::Name(n) if n == "small" => 88.0,
        Size::Name(n) if n == "large" => 114.0,
        Size::Name(n) if n == "larger" => 130.0,
        Size::Name(_) => 100.0,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// `auto`, or the code of one of the languages in `i18n`.
    pub language: String,
    pub name: String,
    /// Of everything Smooth shows, in per cent.
    #[serde(deserialize_with = "percent")]
    pub size: f32,
    pub replace_taskbar: bool,
    /// Windows 10 S3 workaround: let Explorer own the bar across sleep.
    pub release_on_sleep: bool,
    pub win_key: bool,
    /// Exceptions to the Windows key group, kept even while the group is off.
    pub pass_through: Vec<WinShortcut>,
    pub desk_keys: bool,
    /// With Ctrl+Win, switch between the standard and focus bar profiles.
    pub profile_key: ProfileKey,
    /// Take over Win+T to show or hide the bar without changing its settings.
    pub bar_key: bool,
    /// Win+R opens the local Run panel instead of the Windows dialog.
    pub run_key: bool,
    pub alt_tab: bool,
    pub switch_close: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    /// Win+S opens our search, not that of Windows.
    pub search_key: bool,
    pub clock: Clock,
    pub week_starts_monday: bool,
    pub welcomed: bool,
    /// Ask GitHub for new versions.
    pub updates: bool,
}

/// Alt+Tab, unless it is left to Windows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Switcher {
    pub place: SwitcherAt,
    /// Independent of which desktops the taskbar shows.
    pub desktops: DeskScope,
    /// Pointing at a window does not choose it.
    pub by_click: bool,
    /// Keep the Smooth switcher but leave its final activation to Windows.
    pub native_activation: bool,
    /// Leave out the windows on other screens.
    pub this_screen: bool,
    /// Alt and the key above Tab goes through the windows of the app in front.
    pub same_app: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// Empty uses the current screen's pictures and Windows backgrounds.
    pub wallpaper_folder: String,
    pub theme: Theme,
    pub glass: Glass,
    /// 0.1 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// How dark the shadows are, in per cent. At 0 there are none.
    pub shadows: f32,
    /// Multiplier for the fall-off distance, independent of glass blur.
    pub shadow_size: f32,
    /// Logical pixels towards the bar edge. Negative moves into the screen.
    pub shadow_offset: i8,
    /// Empty keeps the default black shadow.
    pub shadow_colour: String,
    /// How round the corners of islands and panels are, in per cent. At 0 they are square.
    pub corners: f32,
    pub border: Border,
    /// Physical pixels, drawn inside the edge.
    pub border_width: u8,
    /// In coloured mode an empty value follows the accent.
    pub border_colour: String,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    /// Rotate the accent once a minute without overwriting the manual choice.
    pub auto_accent: bool,
    /// How far the accent spreads to the bar and panel surfaces, in per cent.
    pub colour: u8,
    pub font: String,
    pub animations: Animations,
    /// Move the hover highlight between neighbours instead of placing it directly.
    pub slide_hover: bool,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    pub marquee: bool,
    /// Leave a draggable mark wherever more of a list is out of sight.
    pub scrollbars: bool,
    pub saving: Saving,
    pub album_colour: bool,
}

/// The other arrangement remembers positions, not which islands are enabled.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedLayout {
    layout: Layout,
    rows: [Vec<Island>; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedPlace {
    zone: Zone,
    before: Vec<Island>,
}

/// Only the inactive profile is stored separately. Existing config keys
/// always describe the live bar, including when edited outside Smooth.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BarProfile {
    rows: [Vec<Island>; 3],
    #[serde(default)]
    opposite: Vec<Island>,
    middle_align: Zone,
    center_pill: bool,
    wide: bool,
    alternate: Option<SavedLayout>,
    taken_off: BTreeMap<Island, SavedPlace>,
    desktop_by_apps: bool,
    recycle_bin: bool,
    start_button: StartButton,
    without: BTreeMap<String, Vec<Island>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    /// Separate the apps from status islands without overwriting the single-bar settings.
    pub split: bool,
    /// Keep the original full-width lower strip instead of a floating dock.
    pub classic_split: bool,
    /// Islands that should be rendered on the opposite edge of the bar.
    /// Empty by default so existing layouts keep their position.
    pub opposite: Vec<Island>,
    /// The islands in the middle, and those at the two ends of the screen, each from left to right. None is there twice.
    pub order: Vec<Island>,
    pub left: Vec<Island>,
    pub right: Vec<Island>,
    /// Where the middle group sits between the two ends. Does not move islands between groups.
    pub middle_align: Zone,
    /// Anchor the middle group to the pill while the whole group fits.
    pub center_pill: bool,
    /// Stretch the apps island into available row space, without stretching buttons.
    pub wide: bool,
    pub alternate: Option<SavedLayout>,
    pub focus_layout: bool,
    pub auto_focus_layout: bool,
    pub restore_layout: bool,
    pub other_layout: Option<Box<BarProfile>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub taken_off: BTreeMap<Island, SavedPlace>,
    /// Keep Show desktop immediately after the apps, including when the layout changes.
    pub desktop_by_apps: bool,
    /// Keep the hit target even when the button is transparent.
    pub desktop_on_hover: bool,
    /// Leave the target active without revealing it even on pointer entry.
    pub desktop_invisible: bool,
    pub mic_label: bool,
    /// Neither islands nor apps can be dragged to another place.
    pub locked: bool,
    pub all_screens: bool,
    /// In single-bar mode, move it to the screen of the focused application.
    pub follow_active: bool,
    /// What is different on single screens, by a name that stays the same when the computer starts again.
    pub screens: BTreeMap<String, OnScreen>,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    /// Prefer a new window on the clicked bar over switching to another screen.
    pub open_here: bool,
    /// Where launches and explicit window selections should land.
    pub open_on_screen: OpenOnScreen,
    /// Open panels beside the bar without moving its islands.
    pub floating_panels: bool,
    pub hide: Hide,
    pub hide_delay: u16,
    pub show_delay: u16,
    pub reveal_alerts: bool,
    /// The edge lights up under the pointer that calls the bar.
    pub edge_glow: bool,
    pub edge_glow_apps: bool,
    pub edge_glow_seconds: u8,
    /// Require a click rather than incidental mouse travel. Touch and drag keep their gestures.
    pub click_edge: bool,
    /// Dwell at the edge to call the bar over full-screen apps without intercepting clicks.
    pub fullscreen_edge: bool,
    pub keep_clock: bool,
    pub keep_visible: Vec<Island>,
    /// Background only, while the rest of the bar is hidden.
    pub kept_opacity: u8,
    /// A thin line stays at the edge while the bar is hidden.
    pub line: bool,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// Keep Explorer transparent without reporting an auto-hide edge to maximised apps.
    pub native_edge: bool,
    /// Align floating islands to the inner edge of the reserved work area.
    pub flush: bool,
    /// Inner gap on a fixed floating bar. Zero follows the edge distance up
    /// to 4 px; flush overrides both automatic and explicit gaps.
    pub window_gap: u8,
    /// Move the islands a little every few minutes on idle OLED displays.
    pub pixel_shift: bool,
    /// How far the bar is from the edge of the screen, in units of the interface.
    pub distance: f32,
    /// Space between neighbouring islands, independent of the screen edges.
    pub island_gap: u8,
    /// Vertical gap with the background visible. Until adjusted, follow the normal gap.
    pub strip_distance: Option<f32>,
    pub backing: Backing,
    pub backing_style: BackingStyle,
    /// Percentage of the theme's normal island shadow.
    pub shadow: u8,
    pub preview_order: PreviewOrder,
    /// Use one title row per window instead of live thumbnails on the bar.
    pub preview_list: bool,
    pub preview_names: bool,
    pub tight_previews: bool,
    /// Milliseconds before opening previews by pointing, not by clicking or dragging a file.
    pub preview_delay: u16,
    /// Maximum thumbnail card dimensions as a percentage of 230 × 170.
    pub preview_size: u16,
    /// Scale taskbar text independently of icon size and display scale.
    pub text_size: u8,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    /// Centre-to-centre distance for app buttons without titles, in logical pixels.
    pub icon_spacing: f32,
    /// Keep pinned buttons together before other open apps.
    pub separate_pins: bool,
    /// Highlight the app button under the pointer, independently of magnification.
    pub hover_background: bool,
    pub hover_opacity: u8,
    pub magnify: bool,
    /// Grow just the icon in the pointed-at slot, without a moving lens.
    pub single_magnify: bool,
    /// How many times its size an icon has under the pointer.
    pub growth: f32,
    /// Icons hop on a click, while an app starts and when it wants attention.
    pub hop: bool,
    /// Icons that are full squares, such as those of many games, get round corners.
    pub round_icons: bool,
    /// Behind the apps.
    pub recycle_bin: bool,
    pub middle_click_closes: bool,
    /// Wait for a mouse double-click before starting a closed app from the bar.
    pub double_click_launch: bool,
    pub several: Several,
    pub wheel: Wheel,
    pub marks: Marks,
    /// So many apps that were used lately stay at the end.
    pub recent: u8,
    /// Their titles next to the icons, when each window has its own.
    pub titles: bool,
    pub labels: bool,
    /// The menu of an app has what the app offers there: recent folders, things to do.
    pub jumps: bool,
    /// Prefer the app's native tray menu on a taskbar right-click.
    pub right_click_tray: bool,
    /// The numbers and small pictures programs put on their icons, such as unread messages.
    pub badges: bool,
    /// App-reported progress on task buttons, separate from unread badges and the progress island.
    pub progress_marks: bool,
    /// Preserve the system preference unless explicitly overridden here.
    pub follow_badges: bool,
    pub window_counts: bool,
    /// Let Windows switch to a minimised window in one operation on explicit selection.
    pub native_restore: bool,
    pub screen_session: bool,
    pub hide_screen_icons: bool,
    pub combine: bool,
    pub memory_alert: bool,
    pub cpu_alert: bool,
    pub hide_empty_notifications: bool,
    pub styles: BTreeMap<Island, IslandStyle>,
    pub previews: Previews,
    /// Show a window whole while pointing at its preview.
    pub peek: bool,
    pub meters: Meters,
    pub disk: DiskShows,
    /// Offer the Windows storage settings shortcut beneath the drives.
    pub storage_button: bool,
    /// Which drive the disk island is about, by its letter. Empty is the first one, `all` all of them together.
    pub drive: String,
    /// A local drive letter, or "all" for the hottest physical disk.
    pub temperature_drive: String,
    /// The id of the network adapter to measure. Empty is the one that leads to the internet.
    pub adapter: String,
    pub data_usage: bool,
    /// Prefer this graphics card when connected. Empty chooses by activity.
    pub graphics_card: String,
    /// Speeds as those who sell connections tell them, in bits.
    pub bits: bool,
    pub desktops: Desks,
    pub scrolling: Scrolling,
    pub wrap_desks: bool,
    pub hot_corners: [HotAction; 4],
    pub corner_delay: u16,
    pub gpu: GpuShows,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    /// Additional bars with their own windows, keyed like the display overrides.
    pub screen_pins: BTreeMap<String, Vec<String>>,
    /// Which of the pins are behind one icon.
    pub folders: Vec<crate::start::Folder>,
    pub hidden_apps: Vec<String>,
    /// Apps whose windows are shown even if they ask to be left out.
    pub always_show: Vec<String>,
    pub icons: BTreeMap<String, String>,
    /// The profiles of browsers among the pins and `hidden_apps`, for when they have no window to ask.
    pub profiles: BTreeMap<String, Profile>,
    /// Start follows the bar until its first edit.
    pub start_button: StartButton,
    pub start_pins: Option<crate::start::StartPins>,
    /// Persistent notification icon identities, in the order they were pinned.
    pub tray_pins: Vec<String>,
    /// Icon identities only. Live tooltip contents stay in memory.
    pub tray_text: Vec<String>,
    /// The others the way somebody has put them. New ones come last.
    pub tray_order: Vec<String>,
    /// Those that nobody wants to see.
    pub tray_hidden: Vec<String>,
    /// An arrow next to the pinned ones opens the others, instead of the quick settings.
    pub tray_arrow: bool,
    /// Append unpinned tray icons in panel order, with smaller cells.
    pub tray_all: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IslandStyle {
    pub opacity: u8,
    pub corners: Option<u8>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ScreenLayout {
    #[default]
    Follow,
    Center,
    Edges,
}

/// Where a screen differs from the others. What is not said here follows the settings for all of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnScreen {
    /// Mask window previews and recent files on this output, independently of bar layout.
    pub private_previews: bool,
    /// Absence follows the global action; Off explicitly disables it here.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub hot_corners: BTreeMap<String, HotAction>,
    pub size: u8,
    pub layout: ScreenLayout,
    /// There is no bar on it.
    pub off: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge: Option<Edge>,
    /// None inherits the global list; an empty list hides every island.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_visible: Option<Vec<Island>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide: Option<Hide>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_delay: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_delay: Option<u16>,
    /// None follows the global open-app policy, including "All on main".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own_apps: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pixel_shift: Option<bool>,
    /// Islands that are left out there.
    pub without: Vec<Island>,
}

impl Bar {
    pub const ALL_DRIVES: &'static str = "all";
    pub fn hover_strength(&self) -> u8 {
        if self.hover_background {
            self.hover_opacity.min(100)
        } else {
            0
        }
    }
    pub fn set_hover_strength(&mut self, strength: u8) {
        self.hover_background = strength > 0;
        if self.hover_background {
            self.hover_opacity = strength.min(100);
        }
    }
    pub fn show_desktop_icon(&self, pointed: bool) -> bool {
        !self.desktop_invisible && (!self.desktop_on_hover || pointed)
    }
    /// The original combined text strip has separate click targets. Its
    /// saved setting takes precedence, leaving the individual style intact.
    pub fn meter_mode(&self) -> Option<Meters> {
        (!self.combine).then_some(self.meters)
    }
    pub fn combined(&self) -> bool {
        self.combine || matches!(self.meters, Meters::Together | Meters::Single)
    }
    pub fn corner_setting(&self, screen: Option<&str>, n: usize) -> Option<HotAction> {
        match screen {
            None => Some(self.hot_corners[n]),
            Some(k) => self.screens.get(k)?.hot_corners.get(CORNERS[n]).copied(),
        }
    }
    pub fn set_corner(&mut self, screen: Option<&str>, n: usize, action: Option<HotAction>) {
        if let Some(k) = screen {
            self.on_screen(k, |s| {
                if let Some(a) = action {
                    s.hot_corners.insert(CORNERS[n].into(), a);
                } else {
                    s.hot_corners.remove(CORNERS[n]);
                }
            });
        } else {
            self.hot_corners[n] = action.unwrap_or_default();
        }
    }
    pub fn corners_on(&self, screen: &str) -> [HotAction; 4] {
        if screen.is_empty() || !self.screens.contains_key(screen) {
            return self.hot_corners;
        }
        std::array::from_fn(|n| self.corner_setting(Some(screen), n).unwrap_or(self.hot_corners[n]))
    }
    /// The drives the disk island is about. One that is not there may come back; until then it is the first.
    pub fn drives<'a, T>(&self, all: &'a [T], letter: impl Fn(&T) -> char) -> &'a [T] {
        let one = |d: &T| self.drive.len() == 1 && self.drive.starts_with(letter(d));
        match all.iter().find(|d| one(d)) {
            Some(d) => std::slice::from_ref(d),
            None if self.drive == Self::ALL_DRIVES => all,
            None => &all[..all.len().min(1)],
        }
    }
    /// Which of the screens have a bar, by their place in the list; the main one comes first in it. There is always a
    /// bar, for without any nobody could get to the settings, and which screens are connected changes.
    pub fn bars(&self, all: &[&str]) -> Vec<usize> {
        let on = |k: &str| self.all_screens && self.screens.get(k).is_none_or(|s| !s.off);
        let v: Vec<usize> = (0..all.len()).filter(|n| on(all[*n])).collect();
        if v.is_empty() {
            (0..all.len().min(1)).collect()
        } else {
            v
        }
    }
    pub fn follows_active(&self) -> bool {
        !self.all_screens && self.follow_active
    }
    /// Give a screen a bar or take it away. The last one stays.
    pub fn toggle_screen(&mut self, screen: &str, all: &[&str]) {
        let on = self.bars(all);
        // One that only stood in for the others has a bar of its own from here on.
        for n in &on {
            self.on_screen(all[*n], |s| s.off = false);
        }
        let has = on.iter().any(|n| all[*n] == screen);
        self.on_screen(screen, |s| s.off = has && on.len() > 1);
    }
    /// Change what is different on one screen. Nothing is kept of a screen that is like all the others.
    pub fn on_screen(&mut self, screen: &str, f: impl FnOnce(&mut OnScreen)) {
        let mut s = self.screens.remove(screen).unwrap_or_default();
        f(&mut s);
        if s != OnScreen::default() {
            self.screens.insert(screen.to_owned(), s);
        }
    }
    pub fn set_pins(&mut self, screen: Option<&str>, pins: Vec<String>) {
        match screen {
            None => self.pins = Some(pins),
            Some(key) if pins.is_empty() => drop(self.screen_pins.remove(key)),
            Some(key) => drop(self.screen_pins.insert(key.to_owned(), pins)),
        }
    }
    pub fn hide_on(&self, screen: &str) -> Hide {
        if self.split {
            return Hide::Never;
        }
        self.screens.get(screen).and_then(|s| s.hide).unwrap_or(self.hide)
    }
    /// Milliseconds before hiding and before showing at the edge, respectively.
    pub fn delays(&self, screen: Option<&str>) -> (u16, u16) {
        let s = screen.and_then(|key| self.screens.get(key));
        (s.and_then(|s| s.hide_delay).unwrap_or(self.hide_delay), s.and_then(|s| s.show_delay).unwrap_or(self.show_delay))
    }
    pub fn set_hide_delay(&mut self, screen: Option<&str>, ms: u16) {
        let ms = ms.min(Self::HIDE_DELAY_MAX);
        let local = (ms != self.hide_delay).then_some(ms);
        match screen {
            Some(key) => self.on_screen(key, |s| s.hide_delay = local),
            None => self.hide_delay = ms,
        }
    }
    pub fn set_show_delay(&mut self, screen: Option<&str>, ms: u16) {
        let ms = ms.min(Self::SHOW_DELAY_MAX);
        let local = (ms != self.show_delay).then_some(ms);
        match screen {
            Some(key) => self.on_screen(key, |s| s.show_delay = local),
            None => self.show_delay = ms,
        }
    }
    pub fn dock(&self) -> bool {
        self.split && !self.classic_split
    }
    pub fn panels_float(&self) -> bool {
        self.floating_panels || self.dock()
    }
    pub fn opposite_edge(&self) -> Edge {
        match self.edge {
            Edge::Bottom => Edge::Top,
            Edge::Top => Edge::Bottom,
        }
    }
    pub fn on_opposite(&self, island: Island) -> bool {
        self.opposite.contains(&island)
    }
    pub fn toggle_opposite(&mut self, island: Island) {
        if self.on_opposite(island) {
            self.opposite.retain(|i| *i != island);
        } else if Island::ALL.contains(&island) {
            self.opposite.push(island);
        }
    }
    pub fn edge_for(&self, island: Island) -> Edge {
        let edge = if !self.split {
            self.edge
        } else {
            match island {
                Island::Apps | Island::Start | Island::SearchButton | Island::TaskView | Island::Switcher | Island::Desktops | Island::ShowDesktop | Island::RecycleBin => Edge::Bottom,
                _ => Edge::Top,
            }
        };
        if self.on_opposite(island) {
            match edge {
                Edge::Bottom => Edge::Top,
                Edge::Top => Edge::Bottom,
            }
        } else {
            edge
        }
    }
    pub fn edge_on(&self, screen: &str, island: Island) -> Edge {
        let edge = if self.split {
            self.edge_for(island)
        } else {
            self.screens.get(screen).and_then(|s| s.edge).unwrap_or(self.edge)
        };
        if self.split || !self.on_opposite(island) {
            edge
        } else {
            match edge {
                Edge::Bottom => Edge::Top,
                Edge::Top => Edge::Bottom,
            }
        }
    }
    /// Keep reservations stable even when islands temporarily disappear.
    pub fn edges_on(&self, screen: &str) -> impl Iterator<Item = Edge> {
        // Keep a selected island's edge reserved even while that island is
        // temporarily not present in a row (for example the separate clock
        // while the status island is collapsed). This prevents the bar from
        // jumping back to one edge when the island returns.
        let islands: Vec<_> = self
            .islands()
            .chain(self.opposite.iter().copied())
            .filter(|&i| self.is_on(i, screen))
            .collect();
        let mut edges = vec![self.edge_on(screen, Island::Apps)];
        for island in islands.iter().copied() {
            let edge = self.edge_on(screen, island);
            if !edges.contains(&edge) {
                edges.push(edge);
            }
        }
        if self.split {
            edges.retain(|edge| islands.iter().any(|&island| self.edge_on(screen, island) == *edge));
        }
        edges.into_iter()
    }
    pub fn effective_style(&self) -> BackingStyle {
        if self.split || self.backing == Backing::Off {
            BackingStyle::Original
        } else {
            self.backing_style
        }
    }
    pub fn effective_backing(&self) -> Backing {
        if self.split {
            Backing::Always
        } else {
            self.backing
        }
    }
    /// Whether an island that is on the bar is on that of this screen too.
    pub fn is_on(&self, i: Island, screen: &str) -> bool {
        self.screens.get(screen).is_none_or(|s| !s.without.contains(&i))
    }
    /// The rows of the bar, in the order in which they are on the screen.
    pub const ZONES: [Zone; 3] = [Zone::Left, Zone::Middle, Zone::Right];
    pub fn row(&self, z: Zone) -> &Vec<Island> {
        match z {
            Zone::Left => &self.left,
            Zone::Middle => &self.order,
            Zone::Right => &self.right,
        }
    }
    fn row_mut(&mut self, z: Zone) -> &mut Vec<Island> {
        match z {
            Zone::Left => &mut self.left,
            Zone::Middle => &mut self.order,
            Zone::Right => &mut self.right,
        }
    }
    /// Every island that is switched on, from left to right.
    pub fn islands(&self) -> impl Iterator<Item = Island> + '_ {
        Self::ZONES.into_iter().flat_map(|z| self.row(z).iter().copied())
    }
    pub fn kept_on(&self, screen: &str) -> &[Island] {
        self.screens.get(screen).and_then(|s| s.keep_visible.as_deref()).unwrap_or(&self.keep_visible)
    }
    pub fn toggle_keep_on(&mut self, screen: Option<&str>, island: Island) {
        let mut kept = screen.map_or(&self.keep_visible[..], |k| self.kept_on(k)).to_vec();
        if kept.contains(&island) {
            kept.retain(|i| *i != island);
        } else {
            kept.push(island);
        }
        if let Some(key) = screen {
            self.on_screen(key, |s| s.keep_visible = Some(kept));
        } else {
            self.keep_visible = kept;
        }
    }
    pub fn toggle_keep(&mut self, island: Island) {
        self.toggle_keep_on(None, island);
    }
    /// Which row an island is in, if it is on the bar at all.
    pub fn zone(&self, i: Island) -> Option<Zone> {
        Self::ZONES.into_iter().find(|z| self.row(*z).contains(&i))
    }
    /// Display group before any per-screen layout override. The Dock collects bottom
    /// buttons in the centre; automatic menu items flank the notification pill.
    pub fn display_zone(&self, i: Island, saved: Zone) -> Zone {
        if !self.dock() {
            return saved;
        }
        if self.edge_for(i) == Edge::Bottom {
            return Zone::Middle;
        }
        if saved != Zone::Middle {
            return saved;
        }
        match i {
            Island::Pill => Zone::Middle,
            Island::Status | Island::Clock | Island::Tray | Island::Notifications | Island::Batteries | Island::TouchKeyboard | Island::Ai => Zone::Right,
            _ => Zone::Left,
        }
    }
    pub fn lane(&self, edge: Edge, zone: Zone) -> impl Iterator<Item = Island> + '_ {
        Self::ZONES.into_iter().flat_map(move |saved| self.row(saved).iter().copied().filter(move |&i| self.edge_for(i) == edge && self.display_zone(i, saved) == zone))
    }
    /// A visibility switch, unlike the row selector, does not request a move.
    pub fn set_visible(&mut self, i: Island, show: bool) {
        if self.zone(i).is_some() == show {
            return;
        }
        let to = show.then(|| match self.taken_off.get(&i) {
            Some(place) => place.zone,
            None if self.layout() == Some(Layout::Windows) => Zone::Right,
            None => Zone::Middle,
        });
        self.put(i, to);
    }
    /// Show an island in that row, or take it off the bar. A new one joins on the side of the middle, so that
    /// whatever is in the corner stays there. Only the button for the desktop belongs into the corner itself.
    pub fn put(&mut self, i: Island, to: Option<Zone>) {
        if i == Island::Start && to.is_some() && self.start_button == StartButton::Hidden {
            self.start_button = StartButton::Smooth;
        }
        if i == Island::RecycleBin {
            self.recycle_bin = false;
        }
        let detach = i == Island::ShowDesktop && self.desktop_by_apps;
        let from = self.zone(i);
        if !detach && from == to {
            return;
        }
        if detach {
            self.desktop_by_apps = false;
        }
        if let (Some(zone), None) = (from, to) {
            let before = self.row(zone).iter().copied().take_while(|x| *x != i).collect();
            self.taken_off.insert(i, SavedPlace { zone, before });
        }
        for z in Self::ZONES {
            self.row_mut(z).retain(|x| *x != i);
        }
        let Some(z) = to else { return };
        if let Some(place) = self.taken_off.remove(&i).filter(|p| p.zone == z) {
            let after = place.before.into_iter().rev().find(|x| self.row(z).contains(x));
            self.place_after(i, z, after);
            return;
        }
        let row = self.row_mut(z);
        let at = match (z, i) {
            (Zone::Right, Island::RecycleBin) => row.iter().position(|&x| x == Island::ShowDesktop).unwrap_or(row.len()),
            (Zone::Right, k) if k != Island::ShowDesktop => 0,
            _ => row.len(),
        };
        row.insert(at, i);
    }
    pub fn bin_by_apps(&mut self, on: bool) {
        if on {
            self.put(Island::RecycleBin, None);
        }
        self.recycle_bin = on;
    }
    pub fn has_bin(&self) -> bool {
        self.recycle_bin || self.zone(Island::RecycleBin).is_some()
    }
    // A desktop button coupled to Apps moves with it, not as a separate step.
    fn neighbor(&self, i: Island, right: bool) -> Option<Island> {
        let zone = self.display_zone(i, self.zone(i)?);
        let mut row = self.lane(self.edge_for(i), zone).filter(|&x| !self.desktop_by_apps || x != Island::ShowDesktop);
        let mut prev = None;
        while let Some(x) = row.next() {
            if x == i {
                return if right { row.next() } else { prev };
            }
            prev = Some(x);
        }
        None
    }
    pub fn can_shift(&self, i: Island, right: bool) -> bool {
        self.neighbor(i, right).is_some()
    }
    pub fn shift(&mut self, i: Island, right: bool) {
        let Some(other) = self.neighbor(i, right) else { return };
        let z = self.zone(i).unwrap();
        let target = self.zone(other).unwrap();
        let from = self.row(z).iter().position(|&x| x == i).unwrap();
        let to = self.row(target).iter().position(|&x| x == other).unwrap();
        if self.display_zone(i, target) == self.display_zone(other, z) {
            self.row_mut(z)[from] = other;
            self.row_mut(target)[to] = i;
        } else {
            // Swapping slots would send one automatic item to the other side of the
            // menu. Move it into the explicit group instead, next to its neighbour.
            let (auto, fixed, at, after) = if z == Zone::Middle { (i, target, to, right) } else { (other, z, from, !right) };
            self.row_mut(Zone::Middle).retain(|&x| x != auto);
            self.row_mut(fixed).insert(at + usize::from(after), auto);
        }
        if self.desktop_by_apps {
            if let Some(zone) = self.zone(Island::Apps) {
                self.place_after(Island::ShowDesktop, zone, Some(Island::Apps));
            }
        }
    }
    /// Move an island into a row, behind another one there, or to its beginning.
    pub fn move_to(&mut self, i: Island, to: Zone, after: Option<Island>) {
        if i == Island::RecycleBin {
            self.recycle_bin = false;
        }
        if i == Island::ShowDesktop {
            self.desktop_by_apps = false;
        }
        self.place_after(i, to, after);
    }
    fn place_after(&mut self, i: Island, to: Zone, after: Option<Island>) {
        self.taken_off.remove(&i);
        for z in Self::ZONES {
            self.row_mut(z).retain(|x| *x != i);
        }
        let row = self.row_mut(to);
        let at = after.and_then(|a| row.iter().position(|x| *x == a)).map_or(0, |n| n + 1);
        row.insert(at, i);
    }
    /// Which of the ready-made layouts this is, in whatever order the islands are.
    pub fn layout(&self) -> Option<Layout> {
        if self.left.is_empty() && self.right.iter().all(|i| matches!(i, Island::RecycleBin | Island::ShowDesktop)) {
            return Some(Layout::Middle);
        }
        let at = [Island::Apps, Island::Pill, Island::Status].map(|i| self.zone(i));
        (at == [Some(Zone::Left), Some(Zone::Middle), Some(Zone::Right)]).then_some(Layout::Windows)
    }
    pub fn select_layout(&mut self, focus: bool) {
        self.restore_layout = false;
        if self.focus_layout == focus {
            return;
        }
        self.focus_layout = focus;
        let current = BarProfile {
            rows: Self::ZONES.map(|z| self.row(z).clone()),
            opposite: self.opposite.clone(),
            middle_align: self.middle_align,
            center_pill: self.center_pill,
            wide: self.wide,
            alternate: self.alternate.clone(),
            taken_off: self.taken_off.clone(),
            desktop_by_apps: self.desktop_by_apps,
            recycle_bin: self.recycle_bin,
            start_button: self.start_button,
            without: self.screens.iter().filter(|(_, s)| !s.without.is_empty()).map(|(k, s)| (k.clone(), s.without.clone())).collect(),
        };
        // On first use, edit a copy rather than starting with empty rows.
        if let Some(other) = self.other_layout.replace(Box::new(current)) {
            for (z, row) in Self::ZONES.into_iter().zip(other.rows) {
                *self.row_mut(z) = row;
            }
            self.opposite = other.opposite;
            self.middle_align = other.middle_align;
            self.center_pill = other.center_pill;
            self.wide = other.wide;
            self.alternate = other.alternate;
            self.taken_off = other.taken_off;
            self.desktop_by_apps = other.desktop_by_apps;
            self.recycle_bin = other.recycle_bin;
            self.start_button = other.start_button;
            for screen in self.screens.values_mut() {
                screen.without.clear();
            }
            for (key, hidden) in other.without {
                self.screens.entry(key).or_default().without = hidden;
            }
            self.place_tray();
            self.repair();
        }
    }
    pub fn start_focus_layout(&mut self) {
        if self.auto_focus_layout && !self.focus_layout {
            self.select_layout(true);
            self.restore_layout = true;
        }
    }
    pub fn finish_focus_layout(&mut self) {
        if self.restore_layout {
            self.select_layout(false);
        }
    }
    /// Put the islands that are there into the places of a ready-made layout. Nothing changes if it is this one already.
    pub fn arrange(&mut self, to: Layout) {
        if self.layout() == Some(to) {
            return;
        }
        self.taken_off.clear();
        use Island::*;
        let saved = self.alternate.take();
        // A custom arrangement has no preset name. Keep it under the other
        // button so the first switch is reversible too.
        let other = match to {
            Layout::Middle => Layout::Windows,
            Layout::Windows => Layout::Middle,
        };
        let before = SavedLayout { layout: other, rows: Self::ZONES.map(|z| self.row(z).clone()) };
        let is = |i: &Island| self.zone(*i).is_some();
        let widgets = || self.islands().filter(|i| !i.fixed() && !matches!(i, Tray | Start | SearchButton | TaskView | Switcher | RecycleBin | ShowDesktop));
        let apps = [Start, SearchButton, TaskView, Switcher, Apps].into_iter().filter(is);
        let status = [Tray, Status].into_iter().filter(is);
        let corner = [RecycleBin, ShowDesktop].into_iter().filter(is);
        (self.left, self.order, self.right) = match to {
            Layout::Middle => {
                // As at the beginning: the limits come after the apps, all the others before the clock.
                let row = widgets().filter(|i| *i != Ai).chain(status).chain([Pill]).chain(apps).chain(widgets().filter(|i| *i == Ai));
                (vec![], row.collect(), corner.collect())
            }
            Layout::Windows => (apps.collect(), vec![Pill], widgets().chain(status).chain(corner).collect()),
        };
        self.alternate = Some(before);
        if let Some(mut prior) = saved {
            if prior.layout == to {
                // Discard hidden islands and duplicates even in a hand-edited file.
                let mut new: std::collections::HashSet<_> = self.islands().collect();
                for row in &mut prior.rows {
                    row.retain(|i| new.remove(i));
                }
                // Newly enabled islands keep their preset neighbours wherever possible.
                for (zone, mut row) in Self::ZONES.into_iter().zip(prior.rows) {
                    let preset = self.row(zone);
                    for (at, i) in preset.iter().enumerate().rev().filter(|(_, i)| new.contains(*i)) {
                        let next = preset[at + 1..].iter().find_map(|x| row.iter().position(|p| p == x));
                        row.insert(next.unwrap_or(row.len()), *i);
                    }
                    *self.row_mut(zone) = row;
                }
            } else {
                // Reapplying a preset to a customised version of itself.
                self.alternate = Some(prior);
            }
        }
        if self.desktop_by_apps {
            self.place_after(ShowDesktop, self.zone(Apps).unwrap_or_default(), Some(Apps));
        }
    }
    /// The islands of the beginning in their places. What was pinned to the bar stays pinned.
    pub fn reset_layout(&mut self) {
        let new = Bar::default();
        self.middle_align = new.middle_align;
        self.center_pill = new.center_pill;
        self.wide = new.wide;
        self.opposite.clear();
        self.alternate = None;
        self.taken_off.clear();
        self.desktop_by_apps = false;
        (self.left, self.order, self.right) = (new.left, new.order, new.right);
        self.place_tray();
        for s in self.screens.values_mut() {
            s.without.clear();
        }
    }
    /// Whether there is something for the island of the tray.
    pub fn has_tray(&self) -> bool {
        self.tray_arrow || self.tray_all || !self.tray_pins.is_empty()
    }
    /// What is pinned needs an island. It starts next to the clock, wherever that is.
    pub fn place_tray(&mut self) {
        if self.zone(Island::Tray).is_none() && self.has_tray() {
            let row = self.row_mut(self.zone(Island::Status).unwrap_or_default());
            let at = row.iter().position(|i| *i == Island::Status).unwrap_or(0);
            row.insert(at, Island::Tray);
        }
    }
    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else {
            self.drop_tray(key, &TrayDrop::Pin(None));
        }
    }
    pub fn toggle_tray_text(&mut self, key: &str) {
        if self.tray_text.iter().any(|k| k == key) {
            self.tray_text.retain(|k| k != key);
        } else if !key.is_empty() && self.tray_pins.iter().any(|k| k == key) {
            self.tray_text.push(key.to_owned());
        }
    }
    pub fn toggle_tray_hidden(&mut self, key: &str) {
        if self.tray_hidden.iter().any(|k| k == key) {
            self.tray_hidden.retain(|k| k != key);
        } else {
            self.drop_tray(key, &TrayDrop::Hide);
        }
    }
    /// What letting go of a dragged tray icon does to the pins. The order in the panels is up to `tray_order`.
    pub fn drop_tray(&mut self, key: &str, to: &TrayDrop) {
        match to {
            TrayDrop::Keep | TrayDrop::Among(_) => return,
            TrayDrop::Swap(other) => {
                let Some(slot) = self.tray_pins.iter().position(|k| k == other) else { return };
                if let Some(source) = self.tray_pins.iter().position(|k| k == key) {
                    // Pinned but behind the overflow count: keep both pins.
                    self.tray_pins.swap(source, slot);
                } else {
                    self.tray_pins[slot] = key.to_owned();
                    self.tray_hidden.retain(|k| k != key);
                }
                return;
            }
            TrayDrop::Pin(Some(before)) if before == key => return,
            _ => self.tray_pins.retain(|k| k != key),
        }
        if *to == TrayDrop::Hide && !key.is_empty() && !self.tray_hidden.iter().any(|k| k == key) {
            self.tray_hidden.push(key.to_owned());
        } else if let TrayDrop::Pin(before) = to {
            let at = before.as_ref().and_then(|b| self.tray_pins.iter().position(|k| k == b)).unwrap_or(self.tray_pins.len());
            self.tray_pins.insert(at, key.to_owned());
            self.tray_hidden.retain(|k| k != key);
            self.place_tray();
        }
    }
    fn repair(&mut self) {
        self.keep_visible.sort_unstable();
        self.keep_visible.dedup();
        let mut seen = std::collections::HashSet::new();
        // Who puts an island at one end by hand need not take it out of the middle.
        for z in [Zone::Left, Zone::Right, Zone::Middle] {
            self.row_mut(z).retain(|i| seen.insert(*i));
        }
        self.opposite.retain(|i| Island::ALL.contains(i));
        self.opposite.sort_unstable();
        self.opposite.dedup();
        if seen.contains(&Island::RecycleBin) {
            self.recycle_bin = false;
        }
        if seen.contains(&Island::Start) && self.start_button == StartButton::Hidden {
            self.start_button = StartButton::Smooth;
        }
        self.taken_off.retain(|i, _| !i.fixed() && !seen.contains(i));
        for (must, at) in [(Island::Pill, self.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !seen.contains(&must) {
                self.order.insert(at.min(self.order.len()), must);
            }
        }
        for s in self.screens.values_mut() {
            // The pill is what comes out when the rest of the bar is hidden.
            s.without.retain(|i| *i != Island::Pill);
            if let Some(kept) = &mut s.keep_visible {
                kept.sort_unstable();
                kept.dedup();
            }
            s.hide_delay = s.hide_delay.map(|ms| ms.min(Self::HIDE_DELAY_MAX));
            s.show_delay = s.show_delay.map(|ms| ms.min(Self::SHOW_DELAY_MAX));
        }
        self.screens.retain(|_, s| *s != OnScreen::default());
        if self.desktop_by_apps {
            let zone = self.zone(Island::Apps).unwrap_or(Zone::Middle);
            self.place_after(Island::ShowDesktop, zone, Some(Island::Apps));
        }
        self.shadow = self.shadow.min(100);
        self.hover_opacity = self.hover_opacity.min(100);
        self.kept_opacity = self.kept_opacity.min(100);
        self.island_gap = self.island_gap.min(Self::ISLAND_GAP_MAX);
        self.window_gap = self.window_gap.min(4);
        if !matches!(self.edge_glow_seconds, 1 | 2 | 3 | 5) {
            self.edge_glow_seconds = 2;
        }
        if !matches!(self.corner_delay, 300 | 500 | 800 | 1200) {
            self.corner_delay = 500;
        }
        self.preview_delay = self.preview_delay.min(Self::PREVIEW_DELAY_MAX);
        self.preview_size = self.preview_size.clamp(50, 300);
        self.hide_delay = self.hide_delay.min(Self::HIDE_DELAY_MAX);
        self.show_delay = self.show_delay.min(Self::SHOW_DELAY_MAX);
        self.screen_pins.retain(|key, pins| {
            let mut seen = std::collections::HashSet::new();
            pins.retain(|p| !p.is_empty() && seen.insert(p.clone()));
            !key.is_empty() && !pins.is_empty()
        });
        // A disconnected display must keep its pins, folder membership and browser profiles.
        let pins = self.pins.iter().chain(self.screen_pins.values()).flatten();
        if !self.folders.is_empty() {
            crate::folders::repair(&mut self.folders, &pins.clone().cloned().collect::<Vec<_>>());
        }
        self.profiles.retain(|id, _| pins.clone().chain(&self.hidden_apps).any(|p| p == id) || self.start_pins.as_ref().is_some_and(|s| s.contains(id)));
        self.distance = if self.distance.is_finite() { self.distance.clamp(0.0, Bar::DISTANCE_MAX).round() } else { 8.0 };
        self.strip_distance = self.strip_distance.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, Self::DISTANCE_MAX).round());
        self.growth = if self.growth.is_finite() { self.growth.clamp(Bar::GROWTH_MIN, Bar::GROWTH_MAX) } else { 1.4 };
        self.recent = self.recent.min(Bar::RECENT_MAX);
        self.text_size = self.text_size.clamp(Self::TEXT_MIN, Self::TEXT_MAX);
        self.icon_size = if self.icon_size.is_finite() { self.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        self.icon_spacing = if self.icon_spacing.is_finite() { self.icon_spacing.clamp(Bar::SPACING_MIN, Bar::SPACING_MAX).round() } else { Bar::SPACING_DEFAULT };
    }
}

/// Numeric tray ids above 16 bits are commonly window handles or addresses,
/// which change every time the owner restarts. Match those icons by owner only.
pub fn tray_key(owner: &str, number: u32) -> String {
    if number > 0xFFFF {
        format!("{owner}:any")
    } else {
        format!("{owner}:{number}")
    }
}
fn migrate_tray_key(key: &mut String) {
    let base = key.strip_prefix("slot:").and_then(|s| s.split_once(':')).map_or(key.as_str(), |(_, base)| base);
    if !base.starts_with("app:") && !base.starts_with("class:") {
        return;
    }
    if let Some((owner, number)) = key.rsplit_once(':') {
        if number.parse::<u32>().is_ok_and(|id| id > 0xFFFF) {
            key.truncate(owner.len() + 1);
            key.push_str("any");
        }
    }
}

/// Where a tray icon on the pointer would go.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum TrayDrop {
    /// Letting go changes nothing.
    #[default]
    Keep,
    /// Onto the bar, before that pin or last.
    Pin(Option<String>),
    /// From overflow onto the middle of a visible pin.
    Swap(String),
    /// Off the bar.
    Out,
    /// Out of the overflow panel as well, until restored in Pin icons.
    Hide,
    /// In a panel, to the place of that one.
    Among(String),
}

/// A browser as one of its profiles, in the words of the windows of that profile.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// The browser.
    pub app: String,
    pub name: String,
    /// The file of its icon, if it has one.
    pub icon: String,
    /// The command line that opens a window of this profile.
    pub command: String,
}

impl Profile {
    /// The program that opens it, and what to tell it.
    pub fn start(&self) -> (String, String) {
        crate::removal::split(&self.command, |p| Path::new(p).is_file())
    }
}

impl Bar {
    pub fn strip_gap(&self) -> f32 {
        self.strip_distance.unwrap_or(self.distance)
    }
    /// Keep the Windows work area stable when maximising a window changes the background.
    pub fn clearance(&self) -> f32 {
        match self.effective_backing() {
            Backing::Off => self.distance,
            Backing::Always => self.strip_gap(),
            Backing::Filled => self.distance.max(self.strip_gap()),
        }
    }
    pub const DISTANCE_MAX: f32 = 24.0;
    pub const ISLAND_GAP_MAX: u8 = 24;
    pub const PREVIEW_DELAY_MAX: u16 = 1000;
    pub const HIDE_DELAY_MAX: u16 = 5000;
    pub const SHOW_DELAY_MAX: u16 = 1000;
    pub const TEXT_MIN: u8 = 80;
    pub const TEXT_MAX: u8 = 125;

    pub fn text_scale(&self) -> f32 {
        self.text_size as f32 / 100.0
    }

    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
    pub const SPACING_MIN: f32 = 38.0;
    pub const SPACING_DEFAULT: f32 = 42.0;
    pub const SPACING_MAX: f32 = 62.0;
    pub const GROWTH_MIN: f32 = 1.1;
    pub const GROWTH_MAX: f32 = 1.8;
    pub const RECENT_MAX: u8 = 5;

    /// How far an icon really grows: big ones have less room before they lie on their neighbours.
    pub fn grows(&self) -> f32 {
        self.growth.min(47.0 / self.icon_size)
    }
}

/// What the island with the clock shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    pub world: [String; 3],
    pub seconds: bool,
    pub date: DateShows,
    /// The date goes below the time.
    pub two_lines: bool,
    pub reverse_date: bool,
    /// A click on the clock opens the calendar, and not all that the pill has.
    pub calendar: bool,
    pub hidden: Vec<Symbol>,
    pub battery_percent: Percentage,
    pub battery_icon: BatteryIcon,
    pub monochrome_battery: bool,
    pub battery_news: bool,
    pub battery_place: BatteryPlace,
    /// Zero keeps short power updates and longer low-battery warnings.
    pub battery_seconds: u8,
    pub device_alerts: DeviceAlerts,
    pub muted_devices: Vec<String>,
    /// A ring for the battery of each Bluetooth device that is connected.
    pub devices: bool,
    pub keyboard: Shows,
    pub compact_language: bool,
    pub compact_icons: bool,
    pub keyboard_name: bool,
    pub keyboard_case: bool,
    /// Briefly name a change of keyboard language or input mode in the pill.
    pub keyboard_pill: bool,
}
impl Status {
    /// With so much left a battery is low.
    pub const LOW: u8 = 20;
    pub fn toggle_device_alert(&mut self, key: &str) {
        if self.muted_devices.iter().any(|d| d == key) {
            self.muted_devices.retain(|d| d != key);
        } else {
            self.muted_devices.push(key.into());
        }
    }
    pub fn watch_batteries(&self, standalone: bool) -> bool {
        self.devices || standalone || self.device_alerts == DeviceAlerts::On
    }
    pub fn warn_devices(&self, standalone: bool) -> bool {
        match self.device_alerts {
            DeviceAlerts::Auto => self.battery_news && (self.devices || standalone),
            DeviceAlerts::On => true,
            DeviceAlerts::Off => false,
        }
    }
    pub fn shows(&self, s: Symbol) -> bool {
        !self.hidden.contains(&s)
    }
    pub fn show(&mut self, s: Symbol, on: bool) {
        self.hidden.retain(|x| *x != s);
        if !on {
            self.hidden.push(s);
        }
    }
    /// Is the language of the keyboard worth a place, with these layouts to choose from? One that writes in two ways is
    /// enough.
    pub fn names_keyboard(&self, layouts: &[isize]) -> bool {
        match self.keyboard {
            Shows::Auto => layouts.len() > 1 || layouts.iter().any(|l| crate::keyboard::show_single(*l, self.keyboard_case)),
            Shows::Always => true,
            Shows::Never => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PillCfg {
    pub visible: bool,
    pub position: PillPlace,
    pub width: PillWidth,
    /// Keep a detached pill over full-screen apps, not games or hidden alerts.
    pub over_full: bool,
    pub equal: bool,
    pub reserve_width: bool,
    pub compact: bool,
    pub cover_only: bool,
    pub brief: bool,
    pub source: bool,
    pub only_selected: bool,
    pub selected: Vec<String>,
    /// Prefer this Windows app ID while it plays, unless the user chose a session.
    pub pinned_player: String,
    pub playful: bool,
    pub at_rest: AtRest,
    /// For `AtRest::Words`. Empty: the greeting.
    pub words: String,
    /// Show the brightness, and not the bubble of Windows.
    pub brightness: bool,
    /// Where to show volume and brightness when the bar is behind a full-screen app.
    pub levels: LevelAt,
    /// Caps Lock, Num Lock and another sound output show for a moment.
    pub changes: bool,
    /// Playback endpoint on which to offer a return to the previous one. Empty disables the rule.
    pub return_from: String,
    pub music: bool,
    /// Route the volume wheel on a music pill to its player rather than the system.
    pub player_wheel: bool,
    pub small_text: bool,
    /// Players whose music it leaves out, by the names Windows has for them.
    pub quiet: Vec<String>,
    /// Keys for the music while it is pointed at.
    pub keys: bool,
    /// Keep controls beside the title rather than replacing it on hover.
    pub always_keys: bool,
    /// Animate the five audio bands on the full music pill.
    pub waveform: bool,
    /// Show playback progress. Older configurations draw the thin line.
    pub progress: bool,
    pub progress_fill: bool,
    /// A click on the music opens the player alone, not all of Home.
    pub player: bool,
    /// The words of the song, line by line. They come from the internet.
    pub lyrics: bool,
    pub pill_lyrics: bool,
    pub lyric_colour: String,
    /// Milliseconds of display lead, in addition to the player's correction.
    pub lyric_offset: i16,
}

/// A deliberate switch, not a rule to run when an endpoint reconnects.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundPreset {
    pub name: String,
    pub output: String,
    pub output_name: String,
    pub volume: Option<u8>,
    #[serde(default)]
    pub mute_mic: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickCfg {
    /// Anchor Quick settings and its subpages to the pill rather than the status icons.
    pub at_pill: bool,
    /// Pointing at the status icons can open the panel without taking focus.
    pub hover: bool,
    /// Those that are shown, in their order.
    #[serde(deserialize_with = "known")]
    pub tiles: Vec<Tile>,
    /// Tiles whose size differs from the default. Retain this when hidden.
    #[serde(deserialize_with = "known")]
    pub resized: Vec<Tile>,
    pub shortcuts: Vec<String>,
    #[serde(deserialize_with = "known")]
    pub sound_presets: Vec<SoundPreset>,
    /// Write on the sliders how far they are.
    pub percent: bool,
    /// The brightness slider sets every screen, and not only the one it is on.
    pub all_screens: bool,
    /// Play the sound of Windows when the volume slider is let go.
    pub chime: bool,
    /// What can be pulled out, while there is something.
    pub drives: bool,
}

impl QuickCfg {
    pub fn wide(&self, t: Tile) -> bool {
        t.wide() != self.resized.contains(&t)
    }
    /// Join the end of the destination group without disturbing either order.
    pub fn resize(&mut self, t: Tile) {
        if self.resized.contains(&t) {
            self.resized.retain(|x| *x != t);
        } else {
            self.resized.push(t);
        }
        if self.tiles.contains(&t) {
            self.tiles.retain(|x| *x != t);
            self.tiles.push(t);
        }
    }
    pub fn sound_preset(&self, name: &str) -> Option<&SoundPreset> {
        self.sound_presets.iter().find(|p| p.name.eq_ignore_ascii_case(name.trim()))
    }

    pub fn toggle(&mut self, t: Tile) {
        if self.tiles.contains(&t) {
            self.tiles.retain(|x| *x != t);
        } else {
            self.tiles.push(t);
        }
    }
    /// Change places with the one before or after it. Wide ones and small ones stand apart.
    pub fn step(&mut self, t: Tile, back: bool) {
        self.step_visible(t, back, |_| true);
    }
    pub fn step_visible(&mut self, t: Tile, back: bool, visible: impl Fn(Tile) -> bool) {
        let alike: Vec<usize> = (0..self.tiles.len()).filter(|i| self.wide(self.tiles[*i]) == self.wide(t) && visible(self.tiles[*i])).collect();
        let Some(n) = alike.iter().position(|i| self.tiles[*i] == t) else { return };
        if let Some(to) = if back { n.checked_sub(1) } else { Some(n + 1) }.and_then(|m| alike.get(m)) {
            self.tiles.swap(alike[n], *to);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub height: HomeHeight,
    pub greeting: bool,
    /// Local hour when the home panel and the resting pill switch greetings.
    pub evening: i64,
    pub media: bool,
    /// The pill shows a new song for a moment, whatever else it has to say.
    pub new_songs: bool,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub lunar: bool,
    pub hijri: bool,
    pub bangla: bool,
    pub focus_minutes: i64,
    pub focus_rounds: u8,
    /// Active minutes between water reminders. Zero disables them.
    pub water_minutes: u8,
    /// The break that starts by itself afterwards; 0 for none.
    pub break_minutes: i64,
    /// Minutes on the two buttons for a timer.
    pub timers: [i64; 2],
    /// So many minutes before an event the pill tells; 0 for never.
    pub remind_minutes: i64,
    /// Ring when a timer ends, instead of a short sound.
    pub ring: bool,
    pub pause_on_exit: bool,
    pub timer_history: bool,
    /// Empty selects the Windows alarm sound.
    pub timer_sound: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
    pub model: WeatherModel,
    /// How clean the air is, too.
    pub air: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    /// The address of a search of one's own, with `%s` in it.
    pub own: String,
    pub files: bool,
    /// Include localized pages from the installed Windows Settings catalog.
    pub windows_settings: bool,
    /// Ask the program Everything for them while it is running.
    pub everything: bool,
    pub file_order: FileOrder,
    /// The Windows key and the button open the Start menu of Windows.
    pub windows_start: bool,
    pub start_on_hover: bool,
    pub start_at: StartAt,
    /// Signed percentage of the space above or below the centred Start panel.
    pub start_y: i8,
    pub start_size: StartSize,
    /// Percentage of usable height, or zero to follow the size preset.
    pub start_height: u8,
    /// Keep the panel bounds independent of the query and the number of results.
    pub fixed_start: bool,
    /// Scale shortcut art without changing the grid or the button on the taskbar.
    pub icon_size: StartSize,
    pub pinned: bool,
    /// Until Start has its own layout, use taskbar pins as its initial set.
    pub bar_pins: bool,
    pub recent: bool,
    pub recent_apps: bool,
    /// Buttons for the user's own folders at the bottom of Start.
    pub places: bool,
    pub this_pc: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
    pub apps_as: AppsAs,
    /// Locally remember the order of foreground apps for the All apps grid.
    pub recent_first: bool,
    /// The list has the folders of the Start menu of Windows.
    pub folders: bool,
    /// App ids that are not among them; the search still finds those.
    pub hidden: Vec<String>,
    pub aliases: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    /// Quiet while others can see the screen.
    pub quiet_shared: bool,
    /// New ones show by themselves.
    pub in_pill: bool,
    /// On a card there instead of in the pill.
    pub card: Corner,
    /// Keep the banners of Windows off the screen meanwhile.
    pub only_ours: bool,
    /// Tell about a window that flashes, too.
    pub flashing: bool,
    /// WeChat can signal a message only by blinking its tray icon.
    pub wechat_flash: bool,
    pub message_first: bool,
    /// Outline the sender on the bar for the lifetime of its notification.
    pub highlight_sender: bool,
    /// Briefly outline a new standalone card.
    pub pulse: bool,
    /// Preview the next two queued messages under the top island.
    pub stack: bool,
    /// Use the Windows notification sound when a message is presented.
    pub sound: bool,
    /// Where, while the bar is on every screen.
    pub screen: TellOn,
    /// When nonempty, show notices only on this saved display, never a substitute.
    pub display: String,
    pub codes: bool,
    /// Also over a video or a game.
    pub over_full: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Local CLI and hook events are ignored until explicitly enabled.
    pub local_agents: Agents,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    /// So do files that were downloaded.
    pub downloads: bool,
    pub muted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub calendar_colours: BTreeMap<String, String>,
    pub china_holidays: bool,
    /// Opt in to opening input sessions instead of reading Windows activity records.
    pub mic_sessions: bool,
    pub clipboard: bool,
    /// Executable names only; do not export private installation paths.
    pub clipboard_exclusions: Vec<String>,
    /// Acknowledgement only. Never put the contents of a copy in the pill.
    pub copy_hint: bool,
    /// Leave out what looks like a key, a token or a private key.
    pub skip_secrets: bool,
    /// Days after which it is forgotten, except for what is kept; 0 for never.
    pub forget_days: u32,
    /// How many texts and files are remembered; pictures are fewer, see `Stash::pictures`.
    pub remember: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    /// Read what the Claude app and Claude Code tell.
    pub claude: bool,
    pub codex: bool,
    /// Read the active Antigravity Tools account's local quota cache.
    pub gemini: bool,
    /// Pair OpenCode Quota's custom definitions with its local readings.
    pub opencode: bool,
    /// Read only the cached limits from the running local Magpie gateway.
    pub magpie: bool,
    /// Keep quota samples across restarts. Otherwise only this session.
    pub history: bool,
    pub live: bool,
    pub recover: Vec<String>,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
    /// Presentation only; never changes the order in which providers are queried.
    pub order: Vec<String>,
    /// Only user-configured destinations, never supplied by a usage report.
    pub open: BTreeMap<String, String>,
}

impl General {
    pub fn toggle_pass_through(&mut self, key: WinShortcut) {
        if self.pass_through.contains(&key) {
            self.pass_through.retain(|&item| item != key);
        } else {
            self.pass_through.push(key);
        }
    }

    pub const SIZE_MIN: f32 = 70.0;
    pub const SIZE_MAX: f32 = 150.0;
    /// The size for a place on the slider. It moves in steps, so that a whole number is easy to hit.
    pub fn size_at(v: f32) -> f32 {
        ((Self::SIZE_MIN + (Self::SIZE_MAX - Self::SIZE_MIN) * v) / 5.0).round() * 5.0
    }
}
impl Default for General {
    fn default() -> Self {
        Self {
            language: crate::i18n::AUTO.into(),
            name: String::new(),
            size: 100.0,
            replace_taskbar: true,
            release_on_sleep: false,
            win_key: true,
            pass_through: vec![],
            desk_keys: false,
            profile_key: ProfileKey::Off,
            bar_key: false,
            run_key: false,
            alt_tab: true,
            switch_close: false,
            media_keys: true,
            clips_key: true,
            search_key: true,
            clock: Clock::Auto,
            week_starts_monday: true,
            welcomed: false,
            updates: true,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            wallpaper_folder: String::new(),
            theme: Theme::Auto,
            glass: Glass::Live,
            tint: 0.62,
            shadows: 100.0,
            shadow_size: 1.0,
            shadow_offset: 6,
            shadow_colour: String::new(),
            corners: 100.0,
            border: Border::Normal,
            border_width: 1,
            border_colour: String::new(),
            accent: String::new(),
            auto_accent: false,
            colour: 0,
            font: String::new(),
            animations: Animations::Windows,
            slide_hover: true,
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            saving: Saving::Windows,
            marquee: true,
            scrollbars: false,
            album_colour: true,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            split: false,
            classic_split: false,
            opposite: vec![],
            order: vec![Disk, Memory, Cpu, Status, Pill, TaskView, Apps, Ai],
            left: vec![],
            right: vec![],
            middle_align: Zone::Middle,
            center_pill: false,
            wide: false,
            alternate: None,
            focus_layout: false,
            auto_focus_layout: false,
            restore_layout: false,
            other_layout: None,
            taken_off: BTreeMap::new(),
            desktop_by_apps: false,
            desktop_on_hover: false,
            desktop_invisible: false,
            mic_label: false,
            locked: false,
            all_screens: true,
            follow_active: false,
            screens: BTreeMap::new(),
            apps_on: AppsOn::Everywhere,
            open_here: false,
            open_on_screen: OpenOnScreen::Off,
            floating_panels: false,
            hide: Hide::Never,
            hide_delay: 0,
            show_delay: 30,
            reveal_alerts: false,
            edge_glow: true,
            edge_glow_apps: false,
            edge_glow_seconds: 2,
            click_edge: false,
            fullscreen_edge: false,
            keep_clock: false,
            keep_visible: Vec::new(),
            kept_opacity: 100,
            line: false,
            reserve_space: true,
            native_edge: false,
            flush: false,
            window_gap: 0,
            pixel_shift: false,
            distance: 8.0,
            island_gap: 8,
            strip_distance: None,
            backing: Backing::Off,
            backing_style: BackingStyle::Original,
            shadow: 100,
            preview_order: PreviewOrder::Front,
            preview_list: false,
            preview_names: true,
            tight_previews: false,
            preview_delay: 250,
            preview_size: 100,
            text_size: 100,
            icon_size: 26.0,
            icon_spacing: Bar::SPACING_DEFAULT,
            separate_pins: false,
            hover_background: true,
            hover_opacity: 100,
            magnify: true,
            single_magnify: false,
            growth: 1.4,
            hop: true,
            round_icons: false,
            recycle_bin: false,
            middle_click_closes: false,
            double_click_launch: false,
            several: Several::Next,
            wheel: Wheel::Nothing,
            marks: Marks::Dots,
            recent: 0,
            titles: false,
            labels: true,
            jumps: true,
            right_click_tray: false,
            badges: true,
            progress_marks: true,
            follow_badges: true,
            window_counts: false,
            native_restore: false,
            screen_session: false,
            hide_screen_icons: false,
            combine: false,
            memory_alert: false,
            cpu_alert: false,
            hide_empty_notifications: false,
            styles: BTreeMap::new(),
            previews: Previews::Always,
            peek: false,
            meters: Meters::Full,
            disk: DiskShows::Free,
            storage_button: true,
            drive: String::new(),
            temperature_drive: Self::ALL_DRIVES.into(),
            adapter: String::new(),
            data_usage: false,
            graphics_card: String::new(),
            bits: false,
            desktops: Desks::Dots,
            scrolling: Scrolling::Volume,
            wrap_desks: false,
            hot_corners: [HotAction::Off; 4],
            corner_delay: 500,
            gpu: GpuShows::Load,
            pins: None,
            screen_pins: BTreeMap::new(),
            folders: vec![],
            hidden_apps: vec![],
            always_show: vec![],
            icons: BTreeMap::new(),
            start_button: StartButton::Smooth,
            profiles: BTreeMap::new(),
            start_pins: None,
            tray_pins: vec![],
            tray_text: vec![],
            tray_order: vec![],
            tray_hidden: vec![],
            tray_arrow: false,
            tray_all: false,
        }
    }
}
impl Default for QuickCfg {
    fn default() -> Self {
        use Tile::*;
        Self {
            hover: false,
            at_pill: false,
            shortcuts: vec![],
            sound_presets: vec![],
            tiles: vec![Network, Bluetooth, Sound, Power, Quiet, Focus, Theme, Screenshot, ColourPicker, NightLight, Cast, Accessibility],
            resized: vec![],
            percent: false,
            all_screens: false,
            chime: false,
            drives: true,
        }
    }
}
impl Default for Status {
    fn default() -> Self {
        Self {
            world: Default::default(),
            seconds: false,
            date: DateShows::Day,
            two_lines: false,
            reverse_date: false,
            calendar: false,
            hidden: vec![],
            battery_percent: Percentage::Always,
            battery_icon: BatteryIcon::Classic,
            battery_news: true,
            battery_place: BatteryPlace::Auto,
            battery_seconds: 0,
            device_alerts: DeviceAlerts::Auto,
            muted_devices: vec![],
            devices: false,
            keyboard: Shows::Auto,
            keyboard_case: false,
            compact_language: false,
            compact_icons: false,
            monochrome_battery: false,
            keyboard_name: false,
            keyboard_pill: true,
        }
    }
}
impl PillCfg {
    pub fn detached(&self) -> bool {
        self.visible && self.position != PillPlace::Bar
    }
    pub fn alone(&self) -> bool {
        self.visible && self.position == PillPlace::Only
    }

    pub fn persistent_keys(&self) -> bool {
        self.keys && self.always_keys && !self.cover_only && !self.compact
    }
}
impl Default for PillCfg {
    fn default() -> Self {
        Self {
            visible: true,
            position: PillPlace::Bar,
            width: PillWidth::Auto,
            over_full: false,
            playful: false,
            equal: false,
            reserve_width: false,
            compact: false,
            cover_only: false,
            brief: false,
            source: false,
            only_selected: false,
            selected: vec![],
            pinned_player: String::new(),
            at_rest: AtRest::Greeting,
            words: String::new(),
            brightness: true,
            levels: LevelAt::Pill,
            changes: false,
            return_from: String::new(),
            music: true,
            player_wheel: false,
            small_text: false,
            quiet: vec![],
            keys: true,
            always_keys: false,
            waveform: true,
            progress: false,
            progress_fill: false,
            player: false,
            lyrics: false,
            pill_lyrics: true,
            lyric_colour: String::new(),
            lyric_offset: 0,
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self {
            height: HomeHeight::Normal,
            greeting: true,
            evening: 18,
            media: true,
            new_songs: false,
            timer: true,
            stash: true,
            todo: true,
            notifications: true,
            calendar: true,
            lunar: false,
            hijri: false,
            bangla: false,
            focus_minutes: 25,
            focus_rounds: 1,
            water_minutes: 0,
            break_minutes: 0,
            timers: [5, 15],
            remind_minutes: 0,
            ring: false,
            pause_on_exit: false,
            timer_history: true,
            timer_sound: String::new(),
        }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius, model: WeatherModel::Auto, air: false }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self {
            engine: Engine::Google,
            own: String::new(),
            files: true,
            windows_settings: false,
            everything: false,
            file_order: FileOrder::Modified,
            windows_start: false,
            start_on_hover: false,
            start_at: StartAt::Pill,
            start_y: 0,
            start_size: StartSize::Normal,
            start_height: 0,
            fixed_start: false,
            icon_size: StartSize::Normal,
            pinned: true,
            bar_pins: true,
            recent: true,
            recent_apps: false,
            places: false,
            this_pc: true,
            all_apps: true,
            apps_as: AppsAs::Grid,
            recent_first: false,
            folders: false,
            hidden: vec![],
            aliases: BTreeMap::new(),
        }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self {
            do_not_disturb: false,
            quiet_shared: true,
            in_pill: true,
            card: Corner::Off,
            only_ours: false,
            flashing: false,
            wechat_flash: false,
            message_first: false,
            highlight_sender: false,
            pulse: false,
            stack: false,
            sound: false,
            screen: TellOn::All,
            display: String::new(),
            codes: true,
            over_full: false,
            seconds: 6,
            agents: Agents::Off,
            local_agents: Agents::Off,
            shots: true,
            downloads: false,
            muted: vec![],
        }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
/// Never ask Illustrator to render delayed formats. With exclusions enabled,
/// an unidentified clipboard owner cannot safely be included either.
pub fn clipboard_excluded(program: &str, excluded: &[String]) -> bool {
    let name = program.rsplit(['\\', '/']).next().unwrap_or_default();
    if name.eq_ignore_ascii_case("Illustrator.exe") {
        return true;
    }
    if excluded.is_empty() {
        return false;
    }
    let key = name.to_lowercase();
    key.is_empty() || excluded.iter().any(|e| e.to_lowercase() == key)
}

impl Default for Feeds {
    fn default() -> Self {
        Self {
            github: String::new(),
            calendars: vec![],
            calendar_colours: BTreeMap::new(),
            china_holidays: false,
            mic_sessions: false,
            clipboard: true,
            clipboard_exclusions: vec![],
            copy_hint: false,
            skip_secrets: true,
            forget_days: 0,
            remember: Stash::OTHERS,
        }
    }
}

impl Feeds {
    pub fn exclude_clipboard_app(&mut self, path: &str) {
        let name = path.rsplit(['\\', '/']).next().unwrap_or_default().trim();
        if name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case("exe")) && !clipboard_excluded(name, &self.clipboard_exclusions) {
            self.clipboard_exclusions.push(name.to_owned());
        }
    }

    pub fn calendar_colour(&self, index: usize) -> &str {
        if self.calendar_colours.is_empty() {
            return "";
        }
        self.calendars.get(index).and_then(|u| self.calendar_colours.get(&crate::feeds::calendar_key(u))).map_or("", String::as_str)
    }

    pub fn colour_calendar(&mut self, index: usize, hex: &str) {
        let Some(url) = self.calendars.get(index) else { return };
        let key = crate::feeds::calendar_key(url);
        if let Some(colour) = Color::parse(hex) {
            self.calendar_colours.insert(key, colour.hex());
        } else if hex.is_empty() {
            self.calendar_colours.remove(&key);
        }
    }

    pub fn subscribe(&mut self, url: String, hex: &str) {
        if !self.calendars.contains(&url) {
            self.calendars.push(url);
            self.colour_calendar(self.calendars.len() - 1, hex);
        }
    }

    pub fn unsubscribe(&mut self, index: usize) {
        if index < self.calendars.len() {
            let url = self.calendars.remove(index);
            if !self.calendars.contains(&url) {
                self.calendar_colours.remove(&crate::feeds::calendar_key(&url));
            }
        }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self {
            t3: true,
            claude: true,
            codex: true,
            gemini: false,
            opencode: false,
            magpie: false,
            history: false,
            live: false,
            recover: vec![],
            sources: vec![],
            number: Number::Fullest,
            count: Count::Left,
            detail: Detail::Rings,
            warn: true,
            accounts: BTreeMap::new(),
            order: vec![],
            open: BTreeMap::new(),
        }
    }
}
impl Ai {
    /// Changing how existing samples are displayed must not cancel a provider
    /// read or start another network request.
    pub fn refresh_needed(&self, next: &Self) -> bool {
        self.t3 != next.t3
            || self.claude != next.claude
            || self.codex != next.codex
            || self.gemini != next.gemini
            || self.opencode != next.opencode
            || self.magpie != next.magpie
            || self.live != next.live
            || self.sources != next.sources
            || self.warn != next.warn
            || self.recover != next.recover
    }

    /// Keep unavailable accounts in their saved slots when a provider is offline.
    pub fn move_account(&mut self, visible: &[String], i: usize, up: bool) {
        let Some(j) = i.checked_add_signed(if up { -1 } else { 1 }) else { return };
        let (Some(a), Some(b)) = (visible.get(i), visible.get(j)) else { return };
        let mut order = Vec::new();
        for id in self.order.iter().chain(visible) {
            if !order.contains(id) {
                order.push(id.clone());
            }
        }
        let pos = |id| order.iter().position(|k| k == id).unwrap();
        let pair = (pos(a), pos(b));
        order.swap(pair.0, pair.1);
        self.order = order;
    }

    /// A percentage, not a fraction. Reserve 0 and 100 for actual endpoints.
    pub fn limit_number(&self, used: f32) -> String {
        let used = used.clamp(0.0, 100.0);
        if used > 0.0 && used < 100.0 && !(1.0..=99.0).contains(&used) {
            let tenths = (used * 10.0).round().clamp(1.0, 999.0) as u32;
            let shown = if self.count == Count::Left { 1000 - tenths } else { tenths };
            return format!("{}.{}", shown / 10, shown % 10);
        }
        ((self.shown(used / 100.0) * 100.0).round() as u32).to_string()
    }

    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
impl Config {
    pub fn takes_start_key(&self) -> bool {
        self.general.win_key && !self.search.windows_start && !self.general.pass_through.contains(&WinShortcut::Start)
    }

    /// Pill-only mode temporarily hands the bar back without changing the saved preference.
    pub fn replaces_taskbar(&self) -> bool {
        self.general.replace_taskbar && !self.pill.alone()
    }

    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest. A list only loses the entries that do not.
            let one = |k: &str, v: &toml::Value| toml::Value::Table(toml::Table::from_iter([(k.to_string(), v.clone())]));
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let fits = |v: &toml::Value| one(key, v).try_into::<T>().is_ok();
                let mut val = val.clone();
                if !fits(&val) {
                    match &mut val {
                        toml::Value::Array(a) => a.retain(|x| fits(&toml::Value::Array(vec![x.clone()]))),
                        toml::Value::Table(t) => t.retain(|k, x| fits(&one(k, x))),
                        _ => continue,
                    }
                    // With nothing left it says nothing.
                    if val.as_array().is_some_and(|a| a.is_empty()) || !fits(&val) {
                        continue;
                    }
                }
                good.insert(key.clone(), val);
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            switcher: section(&t, "switcher"),
            quick: section(&t, "quick"),
            status: section(&t, "status"),
            pill: section(&t, "pill"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
            tools: section(&t, "tools"),
        };
        // Nice Smooth 0.6.3–0.6.5 had separate switches for these choices.
        if let Some(b) = t.get("bar") {
            if let Some(size) = b.get("preview_size").and_then(|v| v.as_str()) {
                c.bar.preview_size = match size {
                    "large" => 140,
                    "extra-large" => 180,
                    _ => 100,
                };
            }
            if b.get("previews").is_none() {
                c.bar.previews = match b.get("hover_previews").and_then(|v| v.as_str()) {
                    Some("multiple") => Previews::Several,
                    Some("off") => Previews::Never,
                    _ => Previews::Always,
                };
            }
            if b.get("several").is_none() && b.get("click_previews").and_then(|v| v.as_bool()) == Some(true) {
                c.bar.several = Several::Show;
            }
            if b.get("wheel").is_none() && b.get("wheel_windows").and_then(|v| v.as_bool()) == Some(true) {
                c.bar.wheel = Wheel::Windows;
            }
        }
        // Up to 0.6 there was one row, and at its end the button for the desktop went to the corner by itself.
        if !c.bar.desktop_by_apps && t.get("bar").is_some_and(|b| b.get("right").is_none()) && c.bar.order.last() == Some(&Island::ShowDesktop) {
            c.bar.put(Island::ShowDesktop, Some(Zone::Right));
        }
        c.repair();
        c
    }
    /// Without ours, those of Windows are all there is.
    pub fn hides_banners(&self) -> bool {
        self.alerts.in_pill && self.alerts.only_ours
    }
    /// Does anything need the notifications of other programs? If not, nobody reads them.
    pub fn reads_notifications(&self) -> bool {
        self.home.notifications || self.bar.zone(Island::Notifications).is_some() || self.alerts.in_pill || self.alerts.codes
    }
    pub fn repair(&mut self) {
        // A language this version does not have, from a newer one or a typo, follows the system.
        if crate::i18n::find(&self.general.language).is_none() {
            self.general.language = crate::i18n::AUTO.into();
        }
        let size = &mut self.general.size;
        self.quick.shortcuts.truncate(4);
        *size = if size.is_finite() { size.clamp(General::SIZE_MIN, General::SIZE_MAX).round() } else { 100.0 };
        self.bar.repair();
        if !(16..=19).contains(&self.home.evening) {
            self.home.evening = 18;
        }
        // Migrate labels along with their pins, before deduplicating each list.
        for keys in [&mut self.bar.tray_pins, &mut self.bar.tray_order, &mut self.bar.tray_hidden, &mut self.bar.tray_text] {
            keys.iter_mut().for_each(migrate_tray_key);
        }
        // Only a migrated handle can introduce a new conflict between these lists.
        self.bar.tray_hidden.retain(|k| !k.ends_with(":any") || !self.bar.tray_pins.contains(k));
        // Keep the first position of each identity, independently for each list.
        for ids in [&mut self.bar.hidden_apps, &mut self.bar.always_show, &mut self.alerts.muted, &mut self.bar.tray_pins, &mut self.bar.tray_order, &mut self.bar.tray_hidden, &mut self.bar.tray_text]
        {
            let mut seen = std::collections::HashSet::new();
            ids.retain(|id| seen.insert(id.clone()));
        }
        let mut seen = std::collections::HashSet::new();
        self.quick.tiles.retain(|t| seen.insert(*t));
        seen.clear();
        self.quick.resized.retain(|t| seen.insert(*t));
        let mut names = std::collections::HashSet::new();
        self.quick.sound_presets.retain(|p| {
            !p.name.trim().is_empty()
                && p.name.trim() == p.name
                && !p.output.trim().is_empty()
                && !p.output.contains('\0')
                && p.volume.is_none_or(|v| v <= 100)
                && names.insert(p.name.to_ascii_lowercase())
        });
        if let Some(pins) = &mut self.bar.start_pins {
            pins.repair();
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.1, 0.95) } else { 0.62 };
        self.look.border_width = self.look.border_width.clamp(1, 4);
        self.look.shadow_size = if self.look.shadow_size.is_finite() { self.look.shadow_size.clamp(0.5, 2.0) } else { 1.0 };
        self.look.shadow_offset = self.look.shadow_offset.clamp(-12, 12);
        if Color::parse(&self.look.shadow_colour).is_none() {
            self.look.shadow_colour.clear();
        }
        if Color::parse(&self.look.border_colour).is_none() {
            self.look.border_colour.clear();
        }
        self.look.colour = self.look.colour.min(100);
        for part in [&mut self.look.shadows, &mut self.look.corners] {
            *part = if part.is_finite() { part.clamp(0.0, 100.0).round() } else { 100.0 };
        }
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        if !matches!(self.status.battery_seconds, 0 | 4 | 6 | 10 | 20) {
            self.status.battery_seconds = 0;
        }
        self.pill.lyric_offset = self.pill.lyric_offset.clamp(-3000, 3000);
        self.search.start_y = self.search.start_y.clamp(-100, 100);
        if self.search.start_height != 0 {
            self.search.start_height = self.search.start_height.clamp(40, 100);
        }
        if Color::parse(&self.pill.lyric_colour).is_none() {
            self.pill.lyric_colour.clear();
        }
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
        self.home.focus_rounds = self.home.focus_rounds.clamp(1, 6);
        if !matches!(self.home.water_minutes, 0 | 30 | 45 | 60 | 90) {
            self.home.water_minutes = 0;
        }
        self.home.break_minutes = self.home.break_minutes.clamp(0, 60);
        self.home.remind_minutes = self.home.remind_minutes.clamp(0, 24 * 60);
        self.home.timers = self.home.timers.map(|m| m.clamp(1, 180));
        self.feeds.remember = self.feeds.remember.clamp(10, 1000);
        for path in std::mem::take(&mut self.feeds.clipboard_exclusions) {
            self.feeds.exclude_clipboard_app(&path);
        }
    }
    /// The settings after somebody else changed the file. `None` while it is not whole: an editor may be halfway through, and a slip
    /// must not throw away what is in use.
    pub fn changed(text: &str) -> Option<Config> {
        let t = text.trim_start_matches('\u{feff}');
        (!t.trim().is_empty() && t.parse::<toml::Table>().is_ok()).then(|| Config::parse(t))
    }
    /// Settings from a file that the user picked. `None` if there are none in it, so that a wrong file does not reset everything.
    pub fn given(text: &str) -> Option<Config> {
        let t: toml::Table = text.trim_start_matches('\u{feff}').parse().ok()?;
        let ours = toml::Table::try_from(Config::default()).ok()?;
        t.iter().any(|(k, v)| v.is_table() && ours.contains_key(k)).then(|| Config::parse(text.trim_start_matches('\u{feff}')))
    }
    /// The same with one thing changed, written like `status.date="full"`.
    pub fn with(&self, change: &str) -> Option<Config> {
        let mut t = toml::Table::try_from(self).ok()?;
        let new = change.parse::<toml::Table>().ok()?;
        for (section, keys) in new {
            t.get_mut(&section)?.as_table_mut()?.extend(keys.try_into::<toml::Table>().ok()?);
        }
        Some(Config::parse(&t.to_string()))
    }
    /// The same with these keys as they are at first. They are written like `bar.hide`.
    pub fn reset(&self, keys: &[&str]) -> Config {
        let (Ok(mut t), Ok(first)) = (toml::Table::try_from(self), toml::Table::try_from(Config::default())) else { return self.clone() };
        for (section, key) in keys.iter().filter_map(|k| k.split_once('.')) {
            let Some(part) = t.get_mut(section).and_then(|s| s.as_table_mut()) else { continue };
            match first.get(section).and_then(|s| s.get(key)) {
                Some(v) => part.insert(key.into(), v.clone()),
                None => part.remove(key),
            };
        }
        let mut c = Config::parse(&t.to_string());
        if keys.contains(&"bar.order") {
            c.bar.alternate = None;
            c.bar.taken_off.clear();
            // What is pinned stays, and has to be somewhere.
            c.bar.place_tray();
        }
        c
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    /// What the settings file says.
    pub fn text(&self) -> std::io::Result<String> {
        toml::to_string_pretty(self).map_err(std::io::Error::other)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        crate::store::write_atomic(path, self.text()?.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn microphone_sessions_require_a_saved_choice() {
        for text in ["", "[feeds]\nclipboard = false", "[feeds]\nmic_sessions = 'yes'", "[feeds]\nmic_sessions = false"] {
            assert!(!Config::parse(text).feeds.mic_sessions);
        }
        let config = Config::parse("[feeds]\nmic_sessions = true\nclipboard = false");
        let saved = Config::parse(&config.text().unwrap());
        assert!(saved.feeds.mic_sessions);
        assert!(!saved.feeds.clipboard);
    }

    #[test]
    fn sound_presets_keep_the_endpoint_and_never_coerce_bad_volume() {
        let mut c = Config::parse("[quick]\npercent = true");
        assert!(c.quick.sound_presets.is_empty());
        let desk = SoundPreset { name: "Desk".into(), output: "usb-1".into(), output_name: "Speakers".into(), ..Default::default() };
        let call = SoundPreset { name: "会议".into(), output: "usb-2".into(), volume: Some(25), mute_mic: true, ..desk.clone() };
        c.quick.sound_presets = vec![desk.clone(), call.clone(), SoundPreset { name: "desk".into(), ..call.clone() }, SoundPreset { name: "bad".into(), volume: Some(120), ..desk.clone() }];
        let saved = Config::parse(&c.text().unwrap());
        assert!(saved.quick.percent);
        assert_eq!(saved.quick.sound_presets, [desk, call]);
        assert_eq!(saved.quick.sound_preset(" DESK ").unwrap().volume, None);
        assert_eq!(saved.quick.sound_preset("会议").unwrap().output, "usb-2");
    }
    #[test]
    fn clipboard_exclusions_travel_by_program_name_not_install_path() {
        let mut c = Config::parse("[feeds]\nclipboard_exclusions=['C:\\Private\\Notes.exe','notes.EXE','Illustrator.exe','note.txt']");
        c.feeds.exclude_clipboard_app("D:/Tools/绘图.EXE");
        let text = c.text().unwrap();
        assert!(!text.contains("Private"));
        let list = Config::parse(&text).feeds.clipboard_exclusions;
        assert_eq!(list, ["Notes.exe", "绘图.EXE"]);
        assert!(clipboard_excluded(r"D:\Other\NOTES.EXE", &list));
        assert!(clipboard_excluded("绘图.exe", &list));
        assert!(!clipboard_excluded("MyNotes.exe", &list));
        assert!(!clipboard_excluded(r"C:\Notes.exe\app.exe", &list));
        assert!(clipboard_excluded("", &list));
    }
    #[test]
    fn calendar_colours_follow_subscriptions_not_their_position() {
        let mut c = Config::parse("[feeds]\ncalendars=['https://example.org/one?token=private']");
        assert_eq!(c.feeds.calendar_colour(0), "");
        c.feeds.colour_calendar(0, "#fb7185");
        c.feeds.subscribe("https://example.org/two".into(), "#4ade80");
        c.feeds.subscribe("https://example.org/two".into(), "");
        c.feeds.calendars.reverse();
        let text = c.text().unwrap();
        assert_eq!(text.matches("token=private").count(), 1);
        let mut f = Config::parse(&text).feeds;
        assert_eq!(f.calendar_colour(0), "#4ade80");
        assert_eq!(f.calendar_colour(1), "#fb7185");
        f.unsubscribe(0);
        assert_eq!(f.calendar_colour(0), "#fb7185");
        f.colour_calendar(0, "");
        assert!(f.calendar_colours.is_empty());
    }
    #[test]
    fn app_spacing_is_independent_and_bounded() {
        assert_eq!(Config::parse("").bar.icon_spacing, 42.);
        for (spacing, expected) in [("nan", 42.), ("20.0", 38.), ("50.8", 51.), ("90.0", 62.)] {
            let c = Config::parse(&format!("[bar]\nicon_size = 29.0\nicon_spacing = {spacing}"));
            assert_eq!((c.bar.icon_size, c.bar.icon_spacing), (29., expected));
            assert_eq!(Config::parse(&c.text().unwrap()).bar.icon_spacing, expected);
            assert_eq!(c.reset(&["bar.icon_spacing"]).bar.icon_spacing, 42.);
        }
    }
    #[test]
    fn a_reset_touches_only_what_it_names() {
        let mut c = Config::default();
        c.bar.pins = Some(vec!["a".into()]);
        c.bar.tray_pins = vec!["vpn".into()];
        (c.bar.hide, c.bar.icon_size, c.look.tint) = (Hide::Always, 30.0, 0.9);
        let new = c.reset(&["bar.hide", "look.tint"]);
        assert_eq!(new, Config { look: Look { tint: Look::default().tint, ..c.look.clone() }, bar: Bar { hide: Bar::default().hide, ..c.bar.clone() }, ..c.clone() });
        assert_eq!(c.reset(&["bar.pins", "bar.none", "none.at_all"]).bar.pins, None);
        assert_eq!((c.bar.zone(Island::Tray), c.reset(&["bar.order"]).bar.zone(Island::Tray)), (None, Some(Zone::Middle)));
    }
    #[test]
    fn timers_of_ones_own_stay_sensible() {
        let c = Config::parse("[home]\nbreak_minutes = 999\ntimers = [0, 45]\n");
        assert_eq!((c.home.break_minutes, c.home.timers, c.home.focus_minutes), (60, [1, 45], 25));
        assert!(!c.home.pause_on_exit && c.home.timer_history && c.home.timer_sound.is_empty());
        let c = Config::parse("[home]\nring = true\ntimer_sound = 'D:\\alarm.wav'\npause_on_exit = true\ntimer_history = false");
        assert!(c.home.ring && c.home.pause_on_exit && !c.home.timer_history);
        assert_eq!(c.home.timer_sound, r"D:\alarm.wav");
        assert_eq!(Config::parse(&c.text().unwrap()).home, c.home);
    }
    #[test]
    fn tiles_from_another_version_do_not_take_the_others_along() {
        use Tile::*;
        let c = Config::parse("[quick]\ntiles = [\"sound\", \"teleport\", \"night-light\", 7, \"sound\"]");
        assert_eq!(c.quick.tiles, [Sound, NightLight]);
        assert_eq!(Config::parse("[quick]\ntiles = []").quick.tiles, []);
        assert_eq!(Config::parse("[quick]\ntiles = 3").quick, QuickCfg::default());
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn resized_tiles_remember_their_group_order_even_when_hidden() {
        use Tile::*;
        let mut c = Config::parse(
            r#"[quick]
tiles = ["sound","quiet","network","hotspot"]
resized = ["hotspot","unknown","hotspot"]"#,
        );
        assert_eq!(c.quick.resized, [Hotspot]);
        assert!(c.quick.wide(Hotspot));
        c.quick.step(Hotspot, true);
        assert_eq!(c.quick.tiles, [Sound, Quiet, Hotspot, Network]);
        c.quick.resize(Sound);
        c.quick.resize(Bluetooth);
        assert_eq!(c.quick.tiles, [Quiet, Hotspot, Network, Sound]);
        c.quick.step(Sound, true);
        assert_eq!(c.quick.tiles, [Sound, Hotspot, Network, Quiet]);
        let mut loaded = Config::parse(&c.text().unwrap());
        assert_eq!(loaded.quick, c.quick);
        loaded.quick.toggle(Bluetooth);
        assert!(!loaded.quick.wide(Bluetooth));
        loaded.quick.resize(Hotspot);
        assert!(!loaded.quick.wide(Hotspot));
        assert_eq!(loaded.quick.tiles.last(), Some(&Hotspot));
        assert_eq!(loaded.reset(&["quick.tiles", "quick.resized"]).quick, QuickCfg::default());
    }
    #[test]
    fn a_tile_changes_places_only_with_its_like() {
        use Tile::*;
        let mut q = QuickCfg { tiles: vec![Network, Quiet, Sound, Focus], ..Default::default() };
        q.step(Sound, true);
        assert_eq!(q.tiles, [Sound, Quiet, Network, Focus]);
        q.step(Quiet, false);
        assert_eq!(q.tiles, [Sound, Focus, Network, Quiet]);
        // The first and the last have nobody there, and one that is not shown has no place.
        for (t, back) in [(Sound, true), (Network, false), (Quiet, false), (Cast, true)] {
            q.step(t, back);
            assert_eq!(q.tiles, [Sound, Focus, Network, Quiet]);
        }
        q.toggle(Focus);
        q.toggle(Cast);
        assert_eq!(q.tiles, [Sound, Network, Quiet, Cast]);
    }
    #[test]
    fn a_drive_that_is_gone_can_come_back() {
        let shown = |bar: &str, all: &'static str| {
            let bar = Config::parse(&format!("[bar]\ndrive = '{bar}'")).bar;
            bar.drives(&all.chars().collect::<Vec<_>>(), |d| *d).iter().collect::<String>()
        };
        assert_eq!([shown("", "ACD"), shown("D", "ACD"), shown("all", "ACD")], ["A", "D", "ACD"]);
        assert_eq!([shown("X", "ACD"), shown("Data", "CD"), shown("D", ""), shown("", "")], ["A", "C", "", ""]);
    }
    #[test]
    fn a_program_stands_in_for_one_of_windows() {
        let all = [Tool::TaskManager, Tool::Files, Tool::Settings];
        assert!(all.iter().all(|t| Config::default().tools.chosen(*t).is_none()));
        let mut c = Config::parse("[tools]\ntask_manager = ' \"C:\\Tools\\Tasks.exe\" '\nfile_manager = '\"\"'\nsettings = 5");
        assert_eq!(all.map(|t| c.tools.chosen(t)), [Some(r"C:\Tools\Tasks.exe"), None, None]);
        *c.tools.slot(Tool::Settings) = r"D:\Set.exe".into();
        assert_eq!(c.tools.chosen(Tool::Search), None);
        assert_eq!(c.tools.chosen(Tool::OpenCodeGo), None);
        assert_eq!(c.tools.chosen(Tool::Muse), None);
        *c.tools.slot(Tool::Muse) = r"C:\Tools\muse.exe".into();
        assert_eq!(c.tools.chosen(Tool::Muse), Some(r"C:\Tools\muse.exe"));
        *c.tools.slot(Tool::OpenCodeGo) = r"C:\Tools\opencode.exe".into();
        assert_eq!(c.tools.chosen(Tool::OpenCodeGo), Some(r"C:\Tools\opencode.exe"));
        assert_eq!(c.bar.zone(Island::SearchButton), None);
        c.bar.move_to(Island::SearchButton, Zone::Middle, Some(Island::TaskView));
        *c.tools.slot(Tool::Search) = r"D:\Flow Launcher\Flow.Launcher.exe".into();
        assert_eq!(c.tools.chosen(Tool::Search), Some(r"D:\Flow Launcher\Flow.Launcher.exe"));
        assert_eq!(c.tools.chosen(Tool::Settings), Some(r"D:\Set.exe"));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn knows_what_a_program_can_stand_in_for() {
        let of = |t, folder| Tool::of(t, folder).unzip();
        assert_eq!(of("ms-settings:display", false), (Some(Tool::Settings), Some("ms-settings:display".into())));
        let page = "MS-SETTINGS:appsfeatures-app?App%20Name";
        assert_eq!(Tool::of(page, false), Some((Tool::Settings, page.into())));
        for separator in [" ", "\t", "\r", "\n", "\0", "\"", "\u{2003}"] {
            assert_eq!(Tool::of(&format!("ms-settings:display{separator}extra"), false), None);
        }
        assert_eq!(of(r"C:\Windows\System32\Taskmgr.exe", false), (Some(Tool::TaskManager), Some(String::new())));
        assert_eq!(of(r"C:\Windows\explorer.exe", false), (Some(Tool::Files), Some(String::new())));
        assert_eq!(of(r"C:\My things", true).1.as_deref(), Some(r#""C:\My things""#));
        assert_eq!(of(r"D:\", true).1.as_deref(), Some(r#""D:\\""#));
        for other in ["https://example.org/explorer.exe?", "ms-settings-connectabledevices:devicediscovery", r"C:\a.txt", "ms-gamebar:"] {
            assert_eq!(Tool::of(other, false), None, "{other}");
        }
    }
    #[test]
    fn device_alerts_can_run_without_rings_and_survive_a_restart() {
        let mut cfg = Config::parse("[status]\ndevices = false\nbattery_seconds = 255");
        let s = &mut cfg.status;
        assert_eq!(s.battery_seconds, 0);
        assert!(!s.watch_batteries(false) && !s.warn_devices(false));
        assert!(s.watch_batteries(true) && s.warn_devices(true));
        s.battery_news = false;
        assert!(!s.warn_devices(true));
        s.device_alerts = DeviceAlerts::On;
        s.battery_icon = BatteryIcon::Segmented;
        s.battery_seconds = 10;
        s.battery_place = BatteryPlace::Pill;
        s.toggle_device_alert("hub:pad");
        assert!(s.watch_batteries(false) && s.warn_devices(false));
        let mut saved = Config::parse(&cfg.text().unwrap()).status;
        assert_eq!(saved, cfg.status);
        saved.toggle_device_alert("hub:pad");
        assert!(saved.muted_devices.is_empty());
        saved.device_alerts = DeviceAlerts::Off;
        saved.devices = true;
        assert!(saved.watch_batteries(false) && !saved.warn_devices(false));
    }

    #[test]
    fn one_thing_is_changed_and_the_rest_stays() {
        let c = Config::default().with("status.date = \"full\"").unwrap();
        assert_eq!(c.status, Status { date: DateShows::Full, ..Default::default() });
        assert_eq!((c.bar, c.general), Default::default());
        assert!(Config::default().with("nothing.date = 1").is_none() && Config::default().with("full").is_none());
    }
    #[test]
    fn symbols_stay_until_they_are_hidden() {
        let mut c = Config::parse("[status]\nseconds = true");
        assert!(Symbol::ALL.iter().all(|s| c.status.shows(*s)));
        c.status.show(Symbol::Sound, false);
        c.status.show(Symbol::Clock, false);
        c.status.show(Symbol::Clock, true);
        let c = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!((c.status.hidden, c.status.seconds), (vec![Symbol::Sound], true));
        assert_eq!(Config::parse("[status]\nhidden = [\"toaster\"]\nseconds = true").status, Status { seconds: true, ..Default::default() });
    }
    #[test]
    fn app_buttons_keep_the_old_defaults_and_remember_the_choices() {
        let mut c = Config::parse("[bar]\nmagnify = false");
        assert!(!c.bar.middle_click_closes);
        assert!(!c.bar.right_click_tray);
        c.bar.right_click_tray = true;
        assert!(!c.bar.double_click_launch && c.bar.hover_background);
        assert_eq!(c.bar.hover_strength(), 100);
        assert_eq!(Config::parse("[bar]\nhover_background = false").bar.hover_strength(), 0);
        assert_eq!(Config::parse("[bar]\nhover_opacity = 200").bar.hover_opacity, 100);
        c.bar.middle_click_closes = true;
        c.bar.double_click_launch = true;
        c.bar.set_hover_strength(35);
        assert_eq!(c.bar.hover_strength(), 35);
        c.bar.set_hover_strength(0);
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.middle_click_closes);
        assert!(saved.bar.right_click_tray);
        assert!(saved.bar.double_click_launch && !saved.bar.hover_background);
        assert_eq!(saved.bar.hover_strength(), 0);
        assert_eq!(saved.bar.hover_opacity, 35);
        assert!(!saved.bar.magnify);
    }

    #[test]
    fn a_file_that_is_not_whole_changes_nothing() {
        for t in ["", " \n", "[bar", "[bar]\nhide = "] {
            assert_eq!(Config::changed(t), None, "{t:?}");
        }
        assert_eq!(Config::changed("\u{feff}[bar]\nhide = \"always\"").unwrap().bar.hide, Hide::Always);
        let c = Config::default();
        assert_eq!(Config::changed(&toml::to_string_pretty(&c).unwrap()), Some(c));
    }

    #[test]
    fn a_file_of_another_program_holds_no_settings() {
        for t in ["", "[package]\nname = \"smooth\"", "bar = 3", "[bar"] {
            assert_eq!(Config::given(t), None, "{t:?}");
        }
        assert_eq!(Config::given("[bar]\nhide = \"always\"").unwrap().bar.hide, Hide::Always);
    }

    #[test]
    fn repeated_app_and_tray_rules_keep_their_first_position() {
        let mut c = Config::default();
        for ids in [&mut c.bar.hidden_apps, &mut c.bar.always_show, &mut c.alerts.muted, &mut c.bar.tray_order, &mut c.bar.tray_pins, &mut c.bar.tray_hidden, &mut c.bar.tray_text] {
            *ids = ["b", "a", "b", "c", "a"].map(String::from).to_vec();
        }
        c.repair();
        for ids in [&c.bar.hidden_apps, &c.bar.always_show, &c.alerts.muted, &c.bar.tray_order, &c.bar.tray_pins, &c.bar.tray_hidden, &c.bar.tray_text] {
            assert_eq!(ids.as_slice(), ["b", "a", "c"]);
        }
    }
    #[test]
    fn bar_folders_round_trip_without_replacing_start_or_losing_pins() {
        let mut c = Config::default();
        let mut pins = vec!["a".to_string(), "b".into(), "c".into()];
        let start = crate::start::StartPins::from_bar(&pins);
        c.bar.start_pins = Some(start.clone());
        crate::folders::group(&mut c.bar.folders, &mut pins, "c", &crate::start::Tile::App("a".into()), "工作");
        c.bar.pins = Some(pins);
        let mut saved = Config::parse(&c.text().unwrap());
        assert_eq!(saved, c);
        saved.bar.pins.as_mut().unwrap().retain(|a| a != "c");
        saved.repair();
        assert!(saved.bar.folders.is_empty());
        assert_eq!(saved.bar.pins.unwrap(), ["a", "b"]);
        assert_eq!(saved.bar.start_pins.unwrap(), start);
    }
    #[test]
    fn clicked_screen_policy_is_opt_in_and_independent_of_open_here() {
        let old = Config::parse("[bar]\nopen_here = true");
        assert_eq!(old.bar.open_on_screen, OpenOnScreen::Off);
        for (name, policy) in [("off", OpenOnScreen::Off), ("new", OpenOnScreen::New), ("all", OpenOnScreen::All)] {
            let c = old.with(&format!("bar.open_on_screen='{name}'")).unwrap();
            assert_eq!(c.bar.open_on_screen, policy);
            assert!(c.bar.open_here);
            assert_eq!(Config::parse(&toml::to_string(&c).unwrap()), c);
            assert_eq!(c.reset(&["bar.open_on_screen"]), old);
        }
    }
    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        c.bar.always_show.push("chat".into());
        c.bar.profiles.insert("a".into(), Profile { name: "Work".into(), command: "\"C:\\b.exe\" --profile=2".into(), ..Default::default() });
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert!(!c.bar.order.contains(&Island::ShowDesktop));
        c.bar.order.push(Island::ShowDesktop);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.pins = Some(vec![]);
        assert!(Config::parse(&toml::to_string_pretty(&c).unwrap()).bar.profiles.is_empty(), "nobody needs it any more");
    }

    #[test]
    fn independent_pill_keeps_bar_and_replacement_preferences() {
        let mut c = Config::parse("[general]\nreplace_taskbar=true\n[bar]\nsplit=true\n[pill]\nposition='only'");
        let bar = c.bar.clone();
        assert!(c.pill.detached() && c.pill.alone() && !c.replaces_taskbar());
        assert!(!c.pill.over_full);
        c.pill.over_full = true;
        c = Config::parse(&c.text().unwrap());
        assert!(c.pill.over_full && !c.alerts.over_full);
        assert!(c.general.replace_taskbar && c.pill.alone());
        c.pill.visible = false;
        assert!(!c.pill.detached() && c.replaces_taskbar());
        c.pill.visible = true;
        c.pill.position = PillPlace::Top;
        assert!(c.pill.detached() && c.replaces_taskbar());
        c.general.replace_taskbar = false;
        assert!(!c.replaces_taskbar());
        assert_eq!(c.bar, bar);
        assert_eq!(Config::parse("[pill]\nvisible=true").pill.position, PillPlace::Bar);
    }
    #[test]
    fn the_pill_greets_unless_told_otherwise() {
        assert!(Config::parse("[pill]\nmusic = false").pill.visible);
        assert_eq!(Config::parse("[pill]\nlevels = \"right\"").pill.levels, LevelAt::Right);
        assert_eq!(Config::parse("[pill]\nlevels = \"unknown\"").pill.levels, LevelAt::Pill);
        assert_eq!(Config::parse("[pill]\nat_rest = \"fireworks\"").pill.at_rest, AtRest::Greeting);
        let mut c = Config::default();
        (c.pill.at_rest, c.pill.words) = (AtRest::Words, "Back at two".into());
        c.pill.pinned_player = "Player.exe".into();
        c.pill.visible = false;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn swapping_a_tray_icon_keeps_the_slot_and_offline_pins() {
        let mut b = Config::default().bar;
        b.tray_pins = ["a", "offline", "b", "c"].map(String::from).to_vec();
        b.tray_hidden = vec!["other".into()];
        let swap = TrayDrop::Swap("b".into());
        b.drop_tray("c", &swap);
        assert_eq!(b.tray_pins, ["a", "offline", "c", "b"]);
        b.drop_tray("x", &swap);
        b.drop_tray("a", &swap);
        assert_eq!(b.tray_pins, ["a", "offline", "c", "x"]);
        assert_eq!(b.tray_hidden, ["other"]);
    }
    #[test]
    fn tray_icons_stay_where_they_are_dropped() {
        let mut b = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]").bar;
        let before = |k: &str| TrayDrop::Pin(Some(k.into()));
        b.drop_tray("a", &TrayDrop::Pin(None));
        assert!(b.tray_pins == ["a"] && b.zone(Island::Tray).is_some());
        b.drop_tray("b", &before("a"));
        b.drop_tray("c", &before("a"));
        b.drop_tray("a", &before("b"));
        assert_eq!(b.tray_pins, ["a", "b", "c"], "a pin moves");
        for nothing in [TrayDrop::Keep, before("c"), TrayDrop::Among("a".into())] {
            b.drop_tray("c", &nothing);
        }
        b.drop_tray("x", &TrayDrop::Out);
        assert_eq!(b.tray_pins, ["a", "b", "c"]);
        b.drop_tray("a", &TrayDrop::Out);
        assert_eq!(b.tray_pins, ["b", "c"]);
        for key in ["c", "x", "c", ""] {
            b.drop_tray(key, &TrayDrop::Hide);
        }
        assert_eq!(b.tray_pins, ["b"]);
        assert_eq!(b.tray_hidden, ["c", "x"]);
        b.drop_tray("c", &TrayDrop::Pin(None));
        assert_eq!(b.tray_hidden, ["x"]);
        assert_eq!(b.tray_pins, ["b", "c"]);
    }
    #[test]
    fn a_tray_icon_is_pinned_or_hidden() {
        let mut b = Config::default().bar;
        b.toggle_tray_pin("a");
        b.toggle_tray_pin("b");
        b.toggle_tray_hidden("a");
        assert!(b.tray_pins == ["b"] && b.tray_hidden == ["a"]);
        b.toggle_tray_pin("a");
        assert!(b.tray_pins == ["b", "a"] && b.tray_hidden.is_empty(), "whoever pins it wants to see it");
    }
    #[test]
    fn tray_pins_keep_their_order_and_their_place_on_the_bar() {
        let mut c = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(c.bar.tray_pins.is_empty() && !c.bar.order.contains(&Island::Tray));
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert!(c.bar.order.windows(2).any(|pair| pair == [Island::Tray, Island::Status]));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
        c.bar.order.rotate_left(1);
        c.bar.toggle_tray_pin("guid:2222");
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.order.last(), Some(&Island::Tray));
        assert_eq!(c.bar.order.iter().filter(|i| **i == Island::Tray).count(), 1);
    }
    #[test]
    fn shifting_uses_the_displayed_lane_not_adjacent_saved_slots() {
        use Island::*;
        let mut b = Bar {
            split: true,
            classic_split: false,
            desktop_by_apps: true,
            left: vec![Clock, SearchButton],
            order: vec![Cpu, Apps, ShowDesktop, Pill, Status, Memory],
            right: vec![TaskView],
            ..Bar::default()
        };
        let lane = |b: &Bar, edge, zone| b.lane(edge, zone).collect::<Vec<_>>();
        assert_eq!(lane(&b, Edge::Top, Zone::Left), [Clock, Cpu, Memory]);
        assert!(!b.can_shift(Pill, true) && !b.can_shift(Pill, false));
        assert!(!b.can_shift(Status, false));
        b.shift(Clock, true);
        assert_eq!(lane(&b, Edge::Top, Zone::Left), [Cpu, Clock, Memory]);
        assert_eq!(lane(&b, Edge::Top, Zone::Right), [Status]);
        b.shift(Apps, true);
        assert_eq!(lane(&b, Edge::Bottom, Zone::Middle), [SearchButton, TaskView, Apps, ShowDesktop]);
        b.shift(Apps, false);
        b.shift(SearchButton, true);
        assert_eq!(lane(&b, Edge::Bottom, Zone::Middle), [Apps, ShowDesktop, SearchButton, TaskView]);
        assert!(!b.can_shift(ShowDesktop, false));
        assert_eq!(lane(&b, Edge::Top, Zone::Left), [Cpu, Clock, Memory]);
        b.classic_split = true;
        assert!(!b.can_shift(Apps, true));
        b.shift(Pill, true);
        assert_eq!(lane(&b, Edge::Top, Zone::Middle), [Status, Pill, Memory]);
        assert_eq!(lane(&b, Edge::Bottom, Zone::Middle), [SearchButton]);
    }
    #[test]
    fn moving_a_component_keeps_the_desktop_button_attached() {
        use Island::*;
        let mut b = Bar { order: vec![Status, Apps, ShowDesktop, Pill], left: vec![], right: vec![], desktop_by_apps: true, ..Bar::default() };
        assert!(!b.can_shift(ShowDesktop, true));
        b.shift(Apps, true);
        assert_eq!(b.order, [Status, Pill, Apps, ShowDesktop]);
        assert!(!b.can_shift(Apps, true));
        b.shift(Pill, true);
        assert_eq!(b.order, [Status, Apps, ShowDesktop, Pill]);
        b.shift(Status, false);
        assert_eq!(b.order[0], Status);
    }
    #[test]
    fn selected_search_site_is_used_after_reloading_settings() {
        for (id, base) in [("baidu", "https://www.baidu.com/s?wd="), ("sogou", "https://www.sogou.com/web?query="), ("so", "https://www.so.com/s?q=")] {
            let c = Config::parse(&format!("[search]\nengine = '{id}'"));
            let (_, url) = c.search.web("中文&");
            assert_eq!(url, format!("{base}{}", crate::search::encode("中文&")));
        }
    }
    #[test]
    fn an_island_is_in_one_row_only() {
        use Island::*;
        let mut c = Config::parse("[bar]\nleft = ['disk', 'disk', 'tray']\nright = ['tray', 'status']\norder = ['disk', 'pill', 'status', 'apps', 'cpu']").bar;
        assert_eq!((&c.left[..], &c.order[..], &c.right[..]), (&[Disk, Tray][..], &[Pill, Apps, Cpu][..], &[Status][..]));
        assert_eq!(c.islands().collect::<Vec<_>>(), [Disk, Tray, Pill, Apps, Cpu, Status]);
        c.put(Github, Some(Zone::Right));
        c.put(ShowDesktop, Some(Zone::Right));
        c.put(Memory, Some(Zone::Right));
        assert_eq!(c.right, [Memory, Github, Status, ShowDesktop], "the corner keeps what is in it");
        c.put(Disk, Some(Zone::Middle));
        c.put(Disk, Some(Zone::Middle));
        c.put(Cpu, None);
        assert_eq!((&c.left[..], &c.order[..], c.zone(Cpu)), (&[Tray][..], &[Pill, Apps, Disk][..], None));
        c.move_to(Pill, Zone::Left, None);
        c.move_to(Apps, Zone::Left, Some(Tray));
        assert_eq!((&c.left[..], &c.order[..]), (&[Pill, Tray, Apps][..], &[Disk][..]));
        // What the bar cannot do without comes back into the middle.
        c.left.clear();
        c.repair();
        assert_eq!(c.order, [Pill, Disk, Apps]);
        let all = Config { bar: c, ..Default::default() };
        assert_eq!(Config::parse(&toml::to_string_pretty(&all).unwrap()), all);
    }
    #[test]
    fn the_bin_can_move_from_apps_to_the_corner_without_a_duplicate() {
        use Island::*;
        let mut b = Config::parse("[bar]\nrecycle_bin = true\nright = ['status', 'show-desktop']").bar;
        assert!(b.recycle_bin && b.zone(RecycleBin).is_none());
        b.put(RecycleBin, Some(Zone::Right));
        assert!(!b.recycle_bin);
        assert_eq!(b.right, [Status, RecycleBin, ShowDesktop]);
        b.arrange(Layout::Windows);
        assert!(b.right.ends_with(&[RecycleBin, ShowDesktop]));
        b.bin_by_apps(true);
        assert!(b.recycle_bin && b.zone(RecycleBin).is_none());
        b.put(RecycleBin, None);
        assert!(!b.has_bin());
        let b = Config::parse("[bar]\nrecycle_bin = true\nleft = ['recycle-bin']").bar;
        assert!(!b.recycle_bin && b.zone(RecycleBin) == Some(Zone::Left));
    }
    #[test]
    fn the_button_for_the_desktop_keeps_its_corner() {
        use Island::*;
        let old = Config::parse("[bar]\norder = ['status', 'pill', 'apps', 'show-desktop']").bar;
        assert_eq!((&old.order[..], &old.right[..]), (&[Status, Pill, Apps][..], &[ShowDesktop][..]));
        // Elsewhere it was one of the row, and so it is wherever somebody has put it since.
        let old = Config::parse("[bar]\norder = ['show-desktop', 'status', 'pill', 'apps']").bar;
        assert_eq!((old.order[0], old.right.len()), (ShowDesktop, 0));
        assert_eq!(Config::parse("[bar]\nright = []\norder = ['status', 'pill', 'apps', 'show-desktop']").bar.order[3], ShowDesktop);
    }
    #[test]
    fn preview_controls_are_independent_and_keep_old_defaults() {
        let b = Config::parse("[bar]\nedge_glow_seconds = 0").bar;
        assert!(!b.edge_glow_apps && b.edge_glow_seconds == 2);
        let b = Config::parse("[bar]\nedge_glow = false\nedge_glow_apps = true\nedge_glow_seconds = 5").bar;
        assert!(b.edge_glow_apps && !b.edge_glow && !b.line && b.edge_glow_seconds == 5);
        let c = Config::parse("[bar]\npreview_order = 'oldest'");
        assert_eq!((c.bar.previews, c.bar.preview_delay), (Previews::Always, 250));
        assert_eq!((c.bar.several, c.bar.wheel, c.general.switch_close), (Several::Next, Wheel::Nothing, false));
        assert!(!c.bar.native_restore);
        let native = Config::parse("[bar]\nnative_restore = true\n[general]\nalt_tab = false");
        assert!(native.bar.native_restore && !native.general.alt_tab);
        assert_eq!(Config::parse(&native.text().unwrap()), native);
        let group = Config::parse("[bar]\nseveral = 'minimize'");
        assert_eq!(group.bar.several, Several::Minimize);
        assert_eq!(Config::parse(&group.text().unwrap()), group);
        let c = Config::parse("[general]\nswitch_close = true\n[bar]\nhover_previews = 'multiple'\npreview_delay = 2000\nclick_previews = true\nwheel_windows = true");
        assert_eq!(c.bar.preview_delay, 1000);
        assert_eq!((c.bar.several, c.bar.wheel, c.general.switch_close), (Several::Show, Wheel::Windows, true));
        assert_eq!(c.bar.previews, Previews::Several);
        assert_eq!(Config::parse("[bar]\nhover_previews = 'off'").bar.previews, Previews::Never);
        assert_eq!(Config::parse(&c.text().unwrap()), c);
        assert_eq!(c.with("bar.preview_delay = 0").unwrap().bar.preview_delay, 0);
        for (v, size) in [("'default'", 100), ("'large'", 140), ("'extra-large'", 180), ("1", 50), ("157", 157), ("400", 300)] {
            let cfg = Config::parse(&format!("[bar]\npreview_size = {v}\npreview_delay = 150"));
            assert_eq!((cfg.bar.preview_size, cfg.bar.preview_delay), (size, 150));
        }
    }
    #[test]
    fn focus_layout_round_trip_keeps_shared_settings_and_manual_choices() {
        use Island::*;
        let mut c = Config::parse("[bar]\ndesktop_by_apps = true\nauto_focus_layout = true\n[bar.screens.tv]\nwithout = ['cpu']");
        let original = c.bar.order.clone();
        c.bar.start_focus_layout();
        assert!(c.bar.focus_layout && c.bar.restore_layout);
        assert_eq!(c.bar.order, original);
        c.bar.put(Cpu, None);
        c.bar.arrange(Layout::Windows);
        c.bar.on_screen("tv", |s| {
            s.without = vec![Disk];
            s.size = 80;
        });
        c = Config::parse(&toml::to_string_pretty(&c).unwrap());
        c.bar.finish_focus_layout();
        assert_eq!(c.bar.order, original);
        assert_eq!(c.bar.screens["tv"].without, [Cpu]);
        assert_eq!(c.bar.screens["tv"].size, 80);
        c.bar.start_focus_layout();
        assert!(c.bar.zone(Cpu).is_none());
        assert_eq!(c.bar.screens["tv"].without, [Disk]);
        c.bar.select_layout(false);
        c.bar.select_layout(true);
        c.bar.finish_focus_layout();
        assert!(c.bar.focus_layout && !c.bar.restore_layout);
    }
    #[test]
    fn disconnected_screens_keep_pins_profiles_and_folders() {
        let mut c = Config::default();
        c.bar.set_pins(Some("tv"), vec!["work".into(), "editor".into(), "work".into()]);
        c.bar.profiles.insert("work".into(), Profile { name: "Work".into(), ..Default::default() });
        c.bar.folders.push(crate::start::Folder { id: 1, name: "Window".into(), apps: vec!["work".into(), "editor".into()] });
        let mut c = Config::parse(&c.text().unwrap());
        assert_eq!(c.bar.screen_pins["tv"], ["work", "editor"]);
        assert!(c.bar.profiles.contains_key("work") && c.bar.pins.is_none() && c.bar.folders.len() == 1);
        c.bar.set_pins(Some("tv"), vec![]);
        c.repair();
        assert!(c.bar.screen_pins.is_empty() && c.bar.profiles.is_empty() && c.bar.folders.is_empty());
    }
    #[test]
    fn bar_text_is_independent_of_display_and_icon_size() {
        assert_eq!(Bar::default().text_scale(), 1.);
        for (input, expected) in [(0, 80), (115, 115), (200, 125)] {
            let cfg = Config::parse(&format!("[general]\nsize = 75\n[bar]\ntext_size = {input}\nicon_size = 19"));
            assert_eq!((cfg.general.size, cfg.bar.text_size, cfg.bar.icon_size), (75., expected, 19.));
            assert_eq!(Config::parse(&cfg.text().unwrap()).bar.text_size, expected);
        }
    }
    #[test]
    fn desktop_follows_apps_until_placed_by_hand() {
        use Island::*;
        assert!(!Bar::default().desktop_on_hover);
        let mut c = Config::parse("[bar]\ndesktop_by_apps = true\nshadow = 0\npreview_order = 'oldest'\nright = ['show-desktop']");
        c.bar.desktop_on_hover = true;
        assert!(c.bar.order.windows(2).any(|pair| pair == [Apps, ShowDesktop]));
        assert!(c.bar.right.is_empty());
        assert_eq!((c.bar.shadow, c.bar.preview_order), (0, PreviewOrder::Oldest));
        c.bar.arrange(Layout::Windows);
        c.repair();
        assert_eq!(c.bar.left, [TaskView, Apps, ShowDesktop]);
        assert_eq!(c.bar.islands().filter(|i| *i == ShowDesktop).count(), 1);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.put(ShowDesktop, Some(Zone::Left));
        c.bar.put(Apps, Some(Zone::Middle));
        c.repair();
        assert_eq!(c.bar.left, [TaskView, ShowDesktop]);
        c.bar.desktop_by_apps = true;
        c.repair();
        c.bar.move_to(ShowDesktop, Zone::Right, None);
        c.repair();
        assert!(!c.bar.desktop_by_apps);
        assert!(c.bar.desktop_on_hover);
        assert_eq!(c.bar.right[0], ShowDesktop);
        let b = Config::parse("[bar]\nshadow = 130\npreview_order = 'unknown'").bar;
        assert_eq!((b.shadow, b.preview_order, b.desktop_by_apps), (100, PreviewOrder::Front, false));
    }
    #[test]
    fn start_height_and_switch_activation_are_independent_opt_ins() {
        let mut c = Config::default();
        assert_eq!(c.search.start_height, 0);
        assert!(!c.switcher.native_activation);
        c.switcher.native_activation = true;
        for value in std::iter::once(0).chain((40..=100).step_by(5)) {
            c.search.start_height = value;
            assert_eq!(SearchCfg::height_at(c.search.height_fraction()), value);
        }
        let saved = Config::parse(&c.text().unwrap());
        assert_eq!(saved.search.start_height, 100);
        assert!(saved.switcher.native_activation && !saved.bar.native_restore);
        assert_eq!(Config::parse("[search]\nstart_height = 3").search.start_height, 40);
        assert_eq!(Config::parse("[search]\nstart_height = 150").search.start_height, 100);
    }
    #[test]
    fn start_is_embedded_by_default_and_keeps_its_own_position_when_detached() {
        let mut c = Config::default();
        assert_eq!(c.bar.zone(Island::Start), None);
        c.bar.start_button = StartButton::Hidden;
        c.bar.put(Island::Start, Some(Zone::Right));
        assert_eq!(c.bar.start_button, StartButton::Smooth);
        let mut saved = Config::parse(&c.text().unwrap());
        assert_eq!(saved.bar.zone(Island::Start), Some(Zone::Right));
        saved.bar.arrange(Layout::Windows);
        assert_eq!(saved.bar.left.first(), Some(&Island::Start));
        assert_eq!(saved.bar.islands().filter(|&i| i == Island::Start).count(), 1);
        saved.bar.reset_layout();
        assert_eq!(saved.bar.zone(Island::Start), None);
    }
    #[test]
    fn task_view_is_optional_and_preserves_saved_orders() {
        use Island::*;
        let mut c = Config::parse("[bar]\norder = ['status','apps','pill']");
        assert_eq!(c.bar.order, [Status, Apps, Pill]);
        c.bar.arrange(Layout::Windows);
        assert_eq!(c.bar.left, [Apps]);
        c.bar.reset_layout();
        assert!(c.bar.order.windows(2).any(|p| p == [TaskView, Apps]));
        c.bar.split = true;
        assert_eq!(c.bar.edge_for(TaskView), Edge::Bottom);
        c.bar.move_to(TaskView, Zone::Right, None);
        let mut c = Config::parse(&c.text().unwrap());
        assert_eq!(c.bar.zone(TaskView), Some(Zone::Right));
        c.bar.put(TaskView, None);
        assert_eq!(Config::parse(&c.text().unwrap()).bar.zone(TaskView), None);
    }
    #[test]
    fn a_ready_made_layout_moves_what_is_there() {
        use Island::*;
        let mut b = Bar::default();
        assert_eq!(b.layout(), Some(Layout::Middle));
        b.put(Github, Some(Zone::Middle));
        b.toggle_tray_pin("app:chat:1");
        let middle = b.order.clone();
        b.arrange(Layout::Windows);
        assert_eq!((&b.left[..], &b.order[..], &b.right[..]), (&[TaskView, Apps][..], &[Pill][..], &[Disk, Memory, Cpu, Ai, Github, Tray, Status][..]));
        // Choosing it again leaves alone what was moved since.
        b.right.swap(0, 1);
        b.arrange(Layout::Windows);
        assert_eq!((b.layout(), b.right[0]), (Some(Layout::Windows), Memory));
        b.arrange(Layout::Middle);
        assert_eq!(b.order, middle);
        assert!(b.left.is_empty() && b.right.is_empty());
        b.put(Status, Some(Zone::Right));
        assert_eq!(b.layout(), None);
        b.reset_layout();
        assert!(b.alternate.is_none());
        assert_eq!((&b.left[..], &b.order[..], &b.right[..]), (&[][..], &[Disk, Memory, Cpu, Tray, Status, Pill, TaskView, Apps, Ai][..], &[][..]));
    }
    #[test]
    fn islands_return_to_their_neighbours_until_moved_or_reset() {
        use Island::*;
        let mut c = Config::default();
        c.bar.arrange(Layout::Windows);
        let original = c.bar.right.clone();
        c.bar.set_visible(Ai, false);
        let mut c = Config::parse(&c.text().unwrap());
        c.bar.set_visible(Ai, true);
        assert_eq!(c.bar.right, original);
        c.bar.set_visible(Ai, false);
        c.bar.move_to(Cpu, Zone::Left, None);
        c.bar.put(Memory, None);
        c.bar.set_visible(Ai, true);
        assert_eq!(c.bar.right, [Disk, Ai, Status]);
        c.bar.put(Memory, Some(Zone::Left));
        assert_eq!(c.bar.left.last(), Some(&Memory));
        c.bar.set_visible(Ai, false);
        c.bar.move_to(Ai, Zone::Left, Some(Cpu));
        assert!(c.bar.taken_off.is_empty());
        c.bar.set_visible(Ai, false);
        assert!(c.reset(&["bar.order", "bar.left", "bar.right"]).bar.taken_off.is_empty());
        c.bar.arrange(Layout::Middle);
        c.bar.set_visible(Ai, true);
        assert_eq!(c.bar.zone(Ai), Some(Zone::Middle));
        c.bar.set_visible(Ai, false);
        c.bar.arrange(Layout::Windows);
        c.bar.set_visible(Ai, true);
        assert_eq!(c.bar.zone(Ai), Some(Zone::Right));
        c.bar.put(Disk, None);
        c.bar.reset_layout();
        assert!(c.bar.taken_off.is_empty());
    }
    #[test]
    fn middle_alignment_is_saved_and_reset_independently_of_group_membership() {
        assert_eq!(Config::default().bar.middle_align, Zone::Middle);
        let mut c = Config::parse("[bar]\nmiddle_align = 'right'\ncenter_pill = true\nwide = true");
        c.bar.arrange(Layout::Windows);
        let mut saved = Config::parse(&c.text().unwrap());
        assert_eq!(saved.bar.middle_align, Zone::Right);
        assert!(saved.bar.center_pill);
        assert!(saved.bar.wide);
        assert_eq!(saved.bar.zone(Island::Pill), Some(Zone::Middle));
        saved.bar.reset_layout();
        assert_eq!(saved.bar.middle_align, Zone::Middle);
        assert!(!saved.bar.center_pill);
        assert!(!saved.bar.wide);
    }
    #[test]
    fn switching_presets_keeps_positions_but_shares_visibility_even_after_a_restart() {
        use Island::*;
        let mut c = Config::default();
        c.bar.put(Cpu, None);
        c.bar.move_to(Ai, Zone::Left, None);
        c.bar.move_to(Memory, Zone::Right, None);
        let rows = |b: &Bar| Bar::ZONES.map(|z| b.row(z).clone());
        let custom = rows(&c.bar);
        c.bar.arrange(Layout::Windows);
        assert_eq!(c.bar.zone(ShowDesktop), None);
        assert_eq!(c.bar.zone(Cpu), None);
        c.bar.move_to(Ai, Zone::Right, Some(Status));
        let windows = rows(&c.bar);
        let mut c = Config::parse(&c.text().unwrap());
        c.bar.arrange(Layout::Middle);
        assert_eq!(rows(&c.bar), custom);
        c.bar.arrange(Layout::Windows);
        assert_eq!(rows(&c.bar), windows);
        c.bar.put(Memory, None);
        c.bar.put(Network, Some(Zone::Right));
        c.bar.arrange(Layout::Middle);
        assert_eq!(c.bar.left, [Ai]);
        assert_eq!(c.bar.zone(Memory), None);
        assert_eq!(c.bar.zone(Network), Some(Zone::Middle));
        assert_eq!(c.bar.islands().filter(|i| *i == Network).count(), 1);
        assert!(c.reset(&["bar.order", "bar.left", "bar.right"]).bar.alternate.is_none());
        c.bar.arrange(Layout::Windows);
        assert_eq!(c.bar.zone(Network), Some(Zone::Right));
        assert_eq!(c.bar.zone(Memory), None);
    }
    #[test]
    fn a_bar_on_some_screens() {
        let all = ["main", "left", "strip"];
        let mut b = Config::parse("[bar]\nmagnify = false").bar;
        assert_eq!(b.bars(&all), [0, 1, 2], "as before there was a choice");
        b.toggle_screen("strip", &all);
        assert_eq!((b.bars(&all), b.bars(&["main", "strip", "new"])), (vec![0, 1], vec![0, 2]));
        b.toggle_screen("main", &all);
        b.toggle_screen("left", &all);
        assert_eq!(b.bars(&all), [1], "the last one stays");
        // The only one with a bar is unplugged, so the main one stands in, until another is chosen beside it.
        assert_eq!(b.bars(&["main", "strip"]), [0]);
        b.toggle_screen("strip", &["main", "strip"]);
        assert_eq!((b.bars(&["main", "strip"]), b.screens.len()), (vec![0, 1], 0));
        b.all_screens = false;
        assert_eq!(b.bars(&all), [0]);
        assert!(b.bars(&[]).is_empty());
        assert!(!b.follows_active());
        b.follow_active = true;
        assert!(b.follows_active());
        b.all_screens = true;
        assert!(!b.follows_active());
        assert_eq!(b.bars(&all), [0, 1, 2]);
    }
    #[test]
    fn desktop_scope_is_local_to_the_switcher_and_follows_windows_by_default() {
        let original = Config::parse("");
        assert!(!original.bar.click_edge && !original.bar.keep_clock);
        assert_eq!(original.bar.kept_opacity, 100);
        assert_eq!(Config::parse("[bar]\nkept_opacity = 125").bar.kept_opacity, 100);
        assert_eq!(Config::parse("[bar]\nkept_opacity = 0").bar.kept_opacity, 0);
        for system in [true, false] {
            assert_eq!(original.switcher.desktops.includes_other_desktops(system), system);
            assert!(!DeskScope::Current.includes_other_desktops(system));
            assert!(DeskScope::All.includes_other_desktops(system));
        }
        let cfg = Config::parse("[switcher]\ndesktops = 'all'\n[bar]\nkeep_clock = true\nclick_edge = true\nhot_corners = ['off','off','desktop','peek']");
        assert!(cfg.bar.click_edge && cfg.bar.keep_clock);
        assert_eq!(cfg.bar.hot_corners[3], HotAction::Peek);
        assert_eq!(cfg.switcher.desktops, DeskScope::All);
    }
    #[test]
    fn fullscreen_edge_is_independent_of_normal_auto_hide() {
        assert!(!Config::parse("").bar.fullscreen_edge);
        let bar = Config::parse("[bar]\nfullscreen_edge = true").bar;
        assert!(bar.fullscreen_edge);
        assert_eq!(bar.hide, Hide::Never);
        assert!(!bar.click_edge);
    }
    #[test]
    fn hot_corner_overrides_survive_saving() {
        let mut c = Config::parse("[bar]\ncorner_delay = 1");
        assert_eq!(c.bar.corner_delay, 500);
        assert_eq!(c.bar.hot_corners, [HotAction::Off; 4]);
        c.bar.set_corner(None, 0, Some(HotAction::Next));
        c.bar.set_corner(Some("tv"), 0, Some(HotAction::Off));
        c.bar.set_corner(Some("tv"), 1, Some(HotAction::Previous));
        let c = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!(c.bar.corners_on("tv"), [HotAction::Off, HotAction::Previous, HotAction::Off, HotAction::Off]);
        assert_eq!(c.bar.corners_on("main")[0], HotAction::Next);
    }
    #[test]
    fn hide_and_show_delays_follow_the_shared_settings_independently() {
        let mut cfg = Config::default();
        let bar = &mut cfg.bar;
        assert_eq!(bar.delays(Some("desk")), (0, 30));
        bar.set_hide_delay(Some("desk"), 800);
        bar.set_show_delay(None, 120);
        assert_eq!(bar.delays(Some("desk")), (800, 120));
        bar.set_show_delay(Some("tv"), 500);
        bar.set_hide_delay(None, 150);
        assert_eq!(bar.delays(Some("tv")), (150, 500));
        bar.set_hide_delay(Some("desk"), 150);
        assert!(!bar.screens.contains_key("desk"));
        let saved = Config::parse(&toml::to_string_pretty(&cfg).unwrap());
        assert_eq!(saved.bar.delays(Some("tv")), (150, 500));
        let cfg = Config::parse("[bar]\nhide_delay=5200\nshow_delay=2000\n[bar.screens.tv]\nhide_delay=6000\nshow_delay=3000");
        assert_eq!(cfg.bar.delays(None), (5000, 1000));
        assert_eq!(cfg.bar.delays(Some("tv")), (5000, 1000));
    }
    #[test]
    fn screen_edges_and_explicit_empty_keep_lists_survive_a_restart() {
        let mut c = Config::default();
        c.bar.edge = Edge::Bottom;
        c.bar.keep_visible = vec![Island::Status];
        c.bar.on_screen("tv", |s| s.edge = Some(Edge::Top));
        c.bar.toggle_keep_on(Some("tv"), Island::Status);
        c.bar.on_screen("desk", |s| s.keep_visible = Some(vec![Island::Apps; 2]));
        let mut c = Config::parse(&c.text().unwrap());
        assert_eq!(c.bar.edges_on("tv").collect::<Vec<_>>(), [Edge::Top]);
        assert_eq!(c.bar.edges_on("desk").collect::<Vec<_>>(), [Edge::Bottom]);
        assert!(c.bar.kept_on("tv").is_empty());
        assert_eq!(c.bar.kept_on("desk"), [Island::Apps]);
        assert_eq!(c.bar.kept_on("new"), [Island::Status]);
        c.bar.split = true;
        assert_eq!(c.bar.edges_on("tv").collect::<Vec<_>>(), [Edge::Bottom, Edge::Top]);
        c.bar.split = false;
        assert_eq!(c.bar.edge_on("tv", Island::Apps), Edge::Top);
        c.bar.on_screen("tv", |s| (s.edge, s.keep_visible) = (None, None));
        assert!(!c.bar.screens.contains_key("tv"));
        assert_eq!(c.bar.kept_on("tv"), [Island::Status]);
    }
    #[test]
    fn a_screen_differs_only_where_it_was_told_to() {
        let mut c = Config::parse("[bar]\nhide = 'covered'");
        c.bar.on_screen("tv", |s| s.hide = Some(Hide::Always));
        c.bar.on_screen("desk", |s| s.own_apps = Some(false));
        c.bar.on_screen("desk", |s| s.without = vec![Island::Disk, Island::Pill]);
        c.repair();
        let mut c = Config::parse(&toml::to_string_pretty(&c).unwrap());
        c.bar.hide = Hide::Never;
        assert_eq!(c.bar.screens["desk"].own_apps, Some(false));
        c.bar.on_screen("desk", |s| s.own_apps = None);
        assert_eq!((c.bar.hide_on("tv"), c.bar.hide_on("desk"), c.bar.hide_on("new")), (Hide::Always, Hide::Never, Hide::Never));
        assert_eq!((c.bar.is_on(Island::Disk, "desk"), c.bar.is_on(Island::Pill, "desk"), c.bar.is_on(Island::Disk, "tv")), (false, true, true));
        c.bar.on_screen("tv", |s| s.hide = None);
        assert!(!c.bar.screens.contains_key("tv"));
        c.bar.reset_layout();
        c.repair();
        assert!(c.bar.screens.is_empty());
        // One value of a newer version does not lose the others.
        assert!(Config::parse("[bar]\nedge = 'top'\n[bar.screens.tv]\nhide = 'later'").bar.edge == Edge::Top);
    }
    #[test]
    fn selected_islands_can_follow_the_opposite_screen_edge() {
        let mut c = Config::parse("[bar]\nedge = 'bottom'\nopposite = ['clock', 'memory']");
        assert_eq!(c.bar.edge_for(Island::Clock), Edge::Top);
        assert_eq!(c.bar.edge_for(Island::Memory), Edge::Top);
        assert_eq!(c.bar.edge_for(Island::Apps), Edge::Bottom);
        assert_eq!(c.bar.edges_on("desk").collect::<Vec<_>>(), [Edge::Bottom, Edge::Top]);
        c.bar.on_screen("tv", |s| s.edge = Some(Edge::Top));
        assert_eq!(c.bar.edge_on("tv", Island::Apps), Edge::Top);
        assert_eq!(c.bar.edge_on("tv", Island::Memory), Edge::Bottom);
        assert_eq!(c.bar.edges_on("tv").collect::<Vec<_>>(), [Edge::Top, Edge::Bottom]);
        c.bar.toggle_opposite(Island::Clock);
        assert!(!c.bar.on_opposite(Island::Clock));
        let mut saved = Config::parse(&c.text().unwrap());
        assert_eq!(saved.bar.edge_for(Island::Memory), Edge::Top);
        saved.bar.reset_layout();
        assert!(saved.bar.opposite.is_empty());
    }
    #[test]
    fn a_size_with_a_name_is_understood() {
        for (raw, is) in
            [("'small'", 88.0), ("'normal'", 100.0), ("'large'", 114.0), ("'larger'", 130.0), ("'huge'", 100.0), ("85", 85.0), ("92.4", 92.0), ("7", 70.0), ("900", 150.0), ("true", 100.0)]
        {
            assert_eq!(Config::parse(&format!("[general]\nsize = {raw}")).general.size, is, "size = {raw}");
        }
        assert_eq!([0.0, 0.374, 0.38, 1.0].map(General::size_at), [70.0, 100.0, 100.0, 150.0]);
    }
    #[test]
    fn automatic_window_gap_preserves_explicit_choices_and_survives_flush() {
        assert_eq!(Config::default().bar.window_gap, 0);
        for (raw, gap) in [(0, 0), (1, 1), (2, 2), (3, 3), (4, 4), (255, 4)] {
            let c = Config::parse(&format!("[bar]\nwindow_gap = {raw}\nflush = true"));
            assert!(c.bar.flush);
            assert_eq!(c.bar.window_gap, gap);
            assert_eq!(c.reset(&["bar.window_gap"]).bar.window_gap, 0);
        }
    }
    #[test]
    fn the_background_follows_the_normal_gap_until_adjusted() {
        let mut c = Config::parse("[bar]\ndistance = 0\nbacking = 'always'");
        assert_eq!(c.bar.strip_gap(), 0.);
        c.bar.distance = 17.;
        assert_eq!(c.bar.strip_gap(), 17.);
        c.bar.strip_distance = Some(2.);
        let mut saved = Config::parse(&c.text().unwrap());
        assert_eq!((saved.bar.distance, saved.bar.strip_gap(), saved.bar.clearance()), (17., 2., 2.));
        saved.bar.backing = Backing::Off;
        assert_eq!(saved.bar.clearance(), 17.);
        saved.bar.backing = Backing::Filled;
        assert_eq!(saved.bar.clearance(), 17.);
        saved.bar.strip_distance = Some(23.);
        assert_eq!(saved.bar.clearance(), 23.);
        assert_eq!(saved.reset(&["bar.strip_distance"]).bar.strip_gap(), 17.);
        for (raw, gap) in [("88", 24.), ("-3", 0.), ("nan", 7.), ("2.6", 3.)] {
            assert_eq!(Config::parse(&format!("[bar]\ndistance = 7\nstrip_distance = {raw}")).bar.strip_gap(), gap);
        }
    }

    #[test]
    fn the_distance_stays_sane() {
        for (raw, is) in [("20", 20.0), ("-4.0", 0.0), ("90.0", 24.0), ("7.6", 8.0), ("nan", 8.0), ("'lots'", 8.0)] {
            assert_eq!(Config::parse(&format!("[bar]\ndistance = {raw}")).bar.distance, is, "distance = {raw}");
        }
    }
    #[test]
    fn the_tray_starts_next_to_the_clock() {
        use Island::*;
        let mut b = Config::parse("[bar]\nright = ['cpu', 'status', 'show-desktop']").bar;
        b.toggle_tray_pin("app:chat:1");
        assert_eq!(b.right, [Cpu, Tray, Status, ShowDesktop]);
        b.put(Tray, Some(Zone::Left));
        b.toggle_tray_pin("app:mail:1");
        assert_eq!(b.zone(Tray), Some(Zone::Left), "moved away later, it stays there");
    }
    #[test]
    fn the_language_of_the_keyboard_is_named_when_there_is_a_choice() {
        let status = |s: &str| Config::parse(s).status;
        let (pl, en, zh) = (0x0415_0415, 0x0409_0409, 0x0804_0804);
        let auto = status("");
        assert_eq!([auto.names_keyboard(&[pl]), auto.names_keyboard(&[pl, en]), auto.names_keyboard(&[zh])], [false, true, true]);
        let case = status("[status]\nkeyboard_case = true");
        assert!(case.names_keyboard(&[en]) && !case.names_keyboard(&[pl]) && !auto.names_keyboard(&[en]));
        assert!(status("[status]\nkeyboard = \"always\"").names_keyboard(&[pl]));
        let never = status("[status]\nkeyboard = \"never\"\nkeyboard_pill = 7");
        assert!(!never.names_keyboard(&[pl, en]) && never.keyboard_pill);
    }
    #[test]
    fn languages_round_trip() {
        for lang in ["auto", "en", "pl", "ru"] {
            let c = Config::parse(&format!("[general]\nlanguage = \"{lang}\"\n"));
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
            assert_eq!(c.general.language, lang);
        }
        assert_eq!(Config::parse("[general]\nlanguage = \"unknown\"\n").general.language, "auto");
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", 100.0));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn one_unknown_entry_does_not_cost_the_list() {
        // An island of a newer version, after going back to this one.
        let c = Config::parse("[bar]\norder = [\"tray\", \"status\", \"from-tomorrow\", \"apps\", \"pill\"]\npins = [\"a\", 7, \"b\"]\n");
        assert_eq!(c.bar.order, [Island::Tray, Island::Status, Island::Apps, Island::Pill]);
        assert_eq!(c.bar.pins, Some(vec!["a".into(), "b".into()]));
        let c = Config::parse("[ai.accounts]\nclaude = \"hidden\"\ncodex = \"somewhere\"\n");
        assert_eq!(c.ai.accounts, BTreeMap::from([("claude".into(), Seat::Hidden)]));
        // Nothing in it makes sense, or it is only whole with all its parts.
        assert_eq!(Config::parse("[bar]\norder = [\"x\", 1]\n").bar.order, Bar::default().order);
        assert_eq!(Config::parse("[weather.town]\nname = \"Rome\"\nregion = \"\"\nlat = \"x\"\nlon = 1.0\n").weather.town, None);
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        let inputs = [0.0, 0.000001, 0.2, 1.0, 38.0, 99.0, 99.8, 99.999, 100.0];
        let left = ai("");
        let used = Ai { count: Count::Used, ..Default::default() };
        assert_eq!(inputs.map(|v| used.limit_number(v)), ["0", "0.1", "0.2", "1", "38", "99", "99.8", "99.9", "100"]);
        assert_eq!(inputs.map(|v| left.limit_number(v)), ["100", "99.9", "99.8", "99", "62", "1", "0.2", "0.1", "0"]);
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn the_web_is_searched_with_what_was_chosen() {
        assert_eq!(SearchCfg::default().web("a b"), ("Google", "https://www.google.com/search?q=a%20b".into()));
        let own = |address: &str| SearchCfg { engine: Engine::Own, own: address.into(), ..Default::default() };
        assert_eq!(own("https://www.find.example/s?q=%s&l=en").web("50%s"), ("find.example", "https://www.find.example/s?q=50%25s&l=en".into()));
        for wrong in ["", "find.example/?q=%s", "https://find.example/", "https://%s/", "javascript:alert('%s')", "file:///c:/%s", "https://find.example/? %s", "https://me@find.example/?%s"] {
            assert_eq!(own(wrong).web("x").0, "Google", "{wrong}");
        }
        assert!(Engine::KNOWN.iter().all(|k| site(k.2).is_some()));
        assert_eq!(Engine::KNOWN.len() + 1, Engine::ALL.len());
    }
    #[test]
    fn values_are_clamped() {
        for (size, offset, expected) in [("nan", 6, (1.0, 6)), ("0.1", -50, (0.5, -12)), ("10.0", 50, (2.0, 12)), ("1.35", -3, (1.35, -3))] {
            let look = Config::parse(&format!("[look]\nshadow_size = {size}\nshadow_offset = {offset}")).look;
            assert_eq!((look.shadow_size, look.shadow_offset), expected);
        }
        let c = Config::parse("[look]\ntint = 0.01\nborder_width = 8\nborder_colour = 'invalid'\n[bar]\nisland_gap = 255");
        assert_eq!((c.look.tint, c.look.border_width, c.look.border_colour.as_str(), c.bar.island_gap), (0.1, 4, "", 24));
        assert_eq!(Config::parse("[look]\nborder_width = 0").look.border_width, 1);
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        for (key, part) in [("shadows", (|l| l.shadows) as fn(&Look) -> f32), ("corners", |l| l.corners)] {
            let of = |v: &str| part(&Config::parse(&format!("[look]\n{key} = {v}")).look);
            assert_eq!(["0", "35.4", "-3", "1000.0", "nan", "\"dark\""].map(of), [0.0, 35.0, 0.0, 100.0, 100.0, 100.0]);
        }
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
        assert_eq!(c.look.colour, 0);
        assert_eq!(Config::parse("[look]\ncolour = 150\n").look.colour, 100);
    }
    #[test]
    fn unstable_tray_numbers_collapse_to_a_restart_safe_key() {
        assert_eq!(tray_key("app:chat", 1), "app:chat:1");
        assert_eq!(tray_key("app:chat", 0x1_0000), "app:chat:any");
        let c = Config::parse("[bar]\ntray_pins=['app:chat:70000','guid:abc']\ntray_hidden=['app:chat:70000','app:old:2']\ntray_text=['app:chat:71000','app:chat:70000','slot:2:class:X:99999']");
        assert_eq!(c.bar.tray_text, ["app:chat:any", "slot:2:class:X:any"]);
        assert_eq!(Config::parse(&c.text().unwrap()), c);
        assert_eq!(c.bar.tray_pins, ["app:chat:any", "guid:abc"]);
        assert_eq!(c.bar.tray_hidden, ["app:old:2"]);
        let c = Config::parse("[bar]\ntray_pins=['class:Some:Window:token']");
        assert_eq!(c.bar.tray_pins, ["class:Some:Window:token"]);
    }
}
