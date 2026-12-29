//! Work done away from the interface: files, network, pictures. Each job sends its result back.
use smooth_core::agents::Agent;
use smooth_core::color::Color;
use smooth_core::config::{Config, Tool};
use smooth_core::date::{self, Date};
use smooth_core::feeds::{self, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::{self, Event};
use smooth_core::lyrics::{self, Song};
use smooth_core::removal::Remove;
use smooth_core::stash::{is_shot, read_text, Picture, StashKind};
use smooth_core::usage::{self, Plan};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use smooth_platform::util::{data_dir, hwnd, thread, to_local};
use smooth_platform::Post;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Which of several answers to the same question counts. A slow one may arrive after a newer one, or after what it is
/// about was removed from the settings. Each answer carries the number of its question.
pub struct Turn(AtomicU64);
impl Turn {
    /// Another question: answers to the ones before no longer count.
    pub fn next(&self) -> u64 {
        self.0.fetch_add(1, SeqCst) + 1
    }
    pub fn counts(&self, turn: u64) -> bool {
        self.0.load(SeqCst) == turn
    }
}
pub static WEATHER: Turn = Turn(AtomicU64::new(0));
pub static TOWNS: Turn = Turn(AtomicU64::new(0));
pub static CALENDARS: Turn = Turn(AtomicU64::new(0));
pub static GITHUB: Turn = Turn(AtomicU64::new(0));
pub static MAGPIE: Turn = Turn(AtomicU64::new(0));
pub struct LimitCli {
    pub tool: Tool,
    pub prefix: &'static str,
    pub turn: Turn,
    name: &'static str,
    query: fn(&str) -> Result<Plan, &'static str>,
}
pub static LIMIT_CLIS: [LimitCli; 2] = [
    LimitCli { tool: Tool::OpenCodeGo, prefix: "opencode-go:", turn: Turn(AtomicU64::new(0)), name: "OpenCode Go", query: os::agents::opencode_go },
    LimitCli { tool: Tool::Muse, prefix: "muse:", turn: Turn(AtomicU64::new(0)), name: "Muse Code", query: os::agents::muse },
];

/// Keep CLI accounts after file readings and before Magpie, regardless of arrival order.
pub fn limit_order(id: &str) -> usize {
    if id.starts_with("magpie:") {
        return LIMIT_CLIS.len() + 1;
    }
    LIMIT_CLIS.iter().position(|cli| id.starts_with(cli.prefix)).map_or(0, |i| i + 1)
}
pub static LIMITS: Turn = Turn(AtomicU64::new(0));
pub static ROUTES: Turn = Turn(AtomicU64::new(0));
pub static LIVE: Turn = Turn(AtomicU64::new(0));
pub static REPORT: Turn = Turn(AtomicU64::new(0));
static QR: Turn = Turn(AtomicU64::new(0));

/// Everything that arrives from other threads. A number in front is the turn it belongs to.
pub enum Msg {
    Band(crate::band::Sample),
    /// What is pinned in the Start menu of Windows, if it tells.
    StartPins(Option<Vec<smooth_core::tasks::Shortcut>>),
    Key(os::keys::Key),
    Track(Option<os::media::Track>),
    Players(Vec<os::media::Player>),
    /// Recordings of the song with that key; `None` if nobody answered.
    Songs(String, Option<Vec<Song>>),
    Levels([f32; os::audio::BANDS]),
    Sound(os::audio::Sound),
    /// A key has changed the brightness, or could do no more.
    Brightness(u8),
    Net(os::net::Net),
    BatteryHub(String, Result<Vec<smooth_core::bluetooth::Receiver>, &'static str>),
    Unpaired(u128, bool),
    /// A Bluetooth device has connected or left.
    Device,
    Screens(Vec<os::power::Screen>),
    TaskbarSpace(Vec<os::taskbar::Kept>),
    Schemes((Option<os::power::Mode>, Vec<os::power::Plan>)),
    InUse(os::privacy::InUse),
    /// Windows is in Xbox mode, or no longer.
    Xbox(bool),
    Exclusive(isize, bool),
    Keyboard(os::keyboard::Now),
    TouchKeyboardFailed,
    RunFinished(u64, Option<String>),
    Desks(os::desks::Desks),
    Notes(os::notify::Event),
    Tray(os::tray::Event),
    Numbers(os::badges::Numbers),
    Windows(os::wins::Change),
    Stats {
        sample: os::stats::Stats,
        requested_adapter: String,
        disks_scanned: bool,
        top: Option<(os::stats::By, Vec<os::stats::Process>)>,
    },
    Copied(Copied, String),
    Downloaded(os::downloads::Download),
    /// Can Windows read words in pictures?
    Reads(bool),
    /// The words in a picture, or what went wrong.
    Words(Result<String, String>),
    Qr(u64, smooth_core::qr::Scan),
    /// The pointer moves with something dragged out of the stash.
    Dragged,
    /// It has been let go; `true` when somebody took it.
    Taken(bool),
    /// An app with that name could not open what was dropped on it.
    NotOpened(String),
    LaunchResult(Instant, bool, Option<String>),
    /// To be pinned to the bar behind that app, or first of all.
    Dropped(Vec<smooth_core::tasks::Shortcut>, Option<String>, Option<String>),
    /// A file that could not be written.
    NotSaved(PathBuf),
    Icon(String, Option<crate::icons::Window>, Option<Pixels>),
    /// The id and the name of an app that is gone, or what went wrong.
    Uninstalled(String, String, Result<(), String>),
    Apps(Vec<os::apps::App>),
    UserName(String),
    UserPicture(Option<String>),
    /// Installed apps changed on this computer.
    AppsChanged,
    /// Something was written in our own folder, by us or by somebody else.
    DataChanged,
    /// What is pinned to the Windows taskbar.
    Pins(Vec<smooth_core::tasks::Shortcut>),
    /// App identities of shortcuts pinned directly to Smooth.
    PinLinks(Vec<smooth_core::tasks::Shortcut>),
    Name(String, String),
    Recent(Vec<(String, String)>),
    Files(String, Vec<os::files::Hit>),
    WindowsSettings(Vec<os::settings::Setting>),
    Weather(u64, Option<Weather>),
    Towns(u64, Vec<Town>),
    Events(u64, Vec<Event>, Vec<CalendarStatus>),
    Github(u64, Vec<(Date, u8, u32)>),
    Limits(u64, Option<(Vec<Plan>, Found)>),
    Magpie(u64, Option<usage::magpie::Reading>),
    CliLimits(&'static LimitCli, u64, Result<Plan, &'static str>),
    Routes(u64, Vec<usage::magpie::Route>),
    Applied(u64, bool),
    Live(u64, Option<usage::magpie::Activity>),
    Report(u64, Option<usage::magpie::Report>),
    PanelFailed,
    Release(crate::update::Answer),
    /// How much of the new version is here, 0–1.
    Fetched(f32),
    /// It is in place, or what went wrong.
    Updated(Result<(), String>),
    /// The threads of T3 Code, if they could be read.
    Agents(Option<Vec<Agent>>),
    /// The desktop picture of every screen, the accent colour of the main one, and blurred pictures for the glass.
    Wallpaper(Vec<(isize, Pixels)>, Option<Color>, Vec<(isize, Pixels)>),
    /// The wallpaper may have changed.
    DesktopChanged,
    Wallpapers(u64, os::wallpaper::Gallery),
    WallpaperDialog {
        turn: u64,
        monitor: isize,
        import: bool,
        result: Result<Option<String>, String>,
    },
    WallpaperApplied(u64, String, bool),
    FileClosed(crate::app::SettingsPlace),
    ChosenIcon(String, String),
    /// The drives that can be pulled out.
    Drives(Vec<os::drives::Drive>),
    /// Whether that one may be pulled out now.
    Ejected(os::drives::Drive, bool),
    /// What is in the recycle bin now.
    Recycled(String),
    BinChanged,
    BinTotals(Option<(u64, u64)>),
    ChosenTool(Tool, String),
    ClipboardExclusion(String),
    ChosenTimerSound(String),
    /// The settings are in the file the user chose, or what went wrong.
    Kept(Result<(), String>),
    /// Settings from such a file; `None` if there are none in it.
    Loaded(Option<Box<Config>>),
    /// Colour under the pointer while picking; `true` when it was clicked.
    Picked(Option<(Color, i32, i32, bool)>),
}

/// A way back to the interface's thread, which it wakes up.
#[derive(Clone)]
pub struct Link {
    tx: Sender<Msg>,
    host: isize,
    woken: Arc<AtomicBool>,
}
impl Link {
    pub fn new(host: isize) -> (Link, Receiver<Msg>) {
        let (tx, rx) = channel();
        (Link { tx, host, woken: Default::default() }, rx)
    }
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        // One wake-up is enough for any number of messages.
        if !self.woken.swap(true, SeqCst) {
            unsafe {
                let _ = PostMessageW(Some(hwnd(self.host)), crate::win::WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
    /// Call before reading the messages.
    pub fn awake(&self) {
        self.woken.store(false, SeqCst);
    }
    pub fn post<T: 'static>(&self, wrap: fn(T) -> Msg) -> Post<T> {
        let me = Mutex::new(self.clone());
        Arc::new(move |v| me.lock().unwrap().send(wrap(v)))
    }
}

/// The shell may take seconds to answer while video playback starts.
pub fn exclusive(link: &Link) -> Sender<isize> {
    let (tx, rx) = channel();
    let link = link.clone();
    thread("exclusive", move || {
        while let Ok(front) = rx.recv() {
            let on = os::wins::foreground() == front && os::wins::game_running() && os::wins::foreground() == front;
            link.send(Msg::Exclusive(front, on));
        }
    });
    tx
}

/// Loads pictures. Windows takes some 35 ms for one icon of a store app, hence several threads.
pub struct Loader(Sender<(String, Option<crate::icons::Window>)>);
impl Loader {
    pub fn new(link: &Link) -> Loader {
        let (tx, rx) = channel::<(String, Option<crate::icons::Window>)>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let (rx, link) = (rx.clone(), link.clone());
            thread("pictures", move || loop {
                let Ok((key, window)) = rx.lock().unwrap().recv() else { return };
                let p = crate::icons::load(&key, window);
                link.send(Msg::Icon(key, window, p));
            });
        }
        Loader(tx)
    }
    pub fn load(&self, key: String, window: Option<crate::icons::Window>) {
        let _ = self.0.send((key, window));
    }
}

pub struct Copied {
    pub kind: StashKind,
    pub picture: Option<Picture>,
    /// A small version of a screenshot, to show at once.
    pub small: Option<Pixels>,
}

/// A screenshot can arrive in several clipboard updates while its file is being saved.
/// Restart the quiet interval for each update, but never starve a busy clipboard.
fn clip_delay(elapsed: Duration, screenshot: bool) -> Duration {
    let quiet = Duration::from_millis(if screenshot { 300 } else { 20 });
    quiet.min(Duration::from_secs(2).saturating_sub(elapsed))
}

/// Reads what was copied, when told that something was. Programs may take their time to hand it over,
/// and a big picture takes a while to save.
pub fn clips(link: &Link) -> Sender<Vec<String>> {
    let (tx, rx) = channel::<Vec<String>>();
    let link = link.clone();
    thread("clipboard", move || {
        let (reader, mut sequence) = (os::clipboard::reader(), 0);
        while let Ok(mut excluded) = rx.recv() {
            let start = Instant::now();
            loop {
                let shot = os::clipboard::pending_picture() && is_shot(&os::clipboard::owner_program().unwrap_or_default(), os::keys::since_snip());
                let wait = clip_delay(start.elapsed(), shot);
                if wait.is_zero() {
                    break;
                }
                // A new copy supersedes the screenshot, including its exclusions and delay.
                match rx.recv_timeout(wait) {
                    Ok(newest) => excluded = newest,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
            let Some((clip, from)) = os::clipboard::read_history_except(reader, link.host, &mut sequence, &excluded) else { continue };
            let plain = |kind| Some(Copied { kind, picture: None, small: None });
            let c = match clip {
                os::clipboard::Clip::Text(t) => plain(StashKind::Text(t)),
                os::clipboard::Clip::Files(f) => plain(StashKind::Files(f)),
                os::clipboard::Clip::Image(p) => keep_picture(&p, None, &from),
                os::clipboard::Clip::Png(b) => os::image::decode(&b, 0).ok().and_then(|p| keep_picture(&p, Some(&b), &from)),
            };
            if let Some(c) = c {
                link.send(Msg::Copied(c, from));
            }
        }
    });
    tx
}
/// The longer side of a picture that is looked at closely.
pub const BIG: u32 = 720;

/// Keep existing keys for complete pairs of pixels; an odd last pixel counts too.
fn picture_key(p: &Pixels) -> u64 {
    let (pairs, tail) = p.bgra.as_chunks::<8>();
    let mix = |h: u64, c: &[u8; 8]| (h.rotate_left(5) ^ u64::from_le_bytes(*c)).wrapping_mul(0x517c_c1b7_2722_0a95);
    let sum = pairs.iter().fold(p.w as u64 * 31 + p.h as u64, mix);
    if tail.is_empty() {
        return sum;
    }
    let mut last = [0; 8];
    last[..tail.len()].copy_from_slice(tail);
    mix(sum, &last)
}

/// Save a picture that was copied. It gets a name that says something wherever it is dragged to, in a
/// folder of its own.
fn keep_picture(p: &Pixels, png: Option<&[u8]>, from: &str) -> Option<Copied> {
    let shot = is_shot(from, os::keys::since_snip());
    let dir = data_dir().join("stash");
    // The same picture gets the same name, so copying it twice keeps it once.
    let sum = picture_key(p);
    let own = dir.join(format!("{sum:016x}"));
    // Versions before 0.4 had no folders.
    let old = own.with_extension("png");
    let there = || std::fs::read_dir(&own).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png"));
    let path = match Some(old).filter(|o| o.exists()).or_else(there) {
        Some(p) => p,
        None => {
            std::fs::create_dir_all(&own).ok()?;
            let what = if shot { tr("Screenshot") } else { tr("Picture") };
            let path = own.join(format!("{what} {}.png", date::stamp(os::util::local_now())));
            match png {
                Some(b) => smooth_core::store::write_atomic(&path, b).ok()?,
                None => os::image::save_png(&path, p).ok()?,
            }
            path
        }
    };
    let k = (BIG as f32 / p.w.max(p.h) as f32).min(1.0);
    Some(Copied {
        picture: Some(Picture { w: p.w, h: p.h, bytes: path.metadata().map_or(0, |m| m.len()), shot }),
        small: shot.then(|| p.shrink((p.w as f32 * k) as u32, (p.h as f32 * k) as u32)),
        kind: StashKind::Image(path.to_string_lossy().into_owned()),
    })
}

pub fn reads(link: &Link) {
    let link = link.clone();
    thread("reads", move || link.send(Msg::Reads(os::ocr::ready())));
}
pub fn words(link: &Link, path: String) {
    let link = link.clone();
    thread("words", move || link.send(Msg::Words(os::ocr::read(&path).map(|l| read_text(&l)).map_err(|e| e.message()))));
}

pub fn scan_file(path: &str) -> smooth_core::qr::Scan {
    use smooth_core::qr;
    match os::image::load(path, 3072) {
        Ok(p) => qr::scan(p.w as usize, p.h as usize, &p.bgra),
        Err(_) => qr::Scan::Unreadable,
    }
}

/// Read only the file whose button was pressed, never the current clipboard.
pub fn read_qr(link: &Link, path: String) -> u64 {
    let (link, turn) = (link.clone(), QR.next());
    thread("read QR", move || {
        if QR.counts(turn) {
            link.send(Msg::Qr(turn, scan_file(&path)));
        }
    });
    turn
}

/// Measures the computer when asked. `None`: nobody looks any more.
pub fn stats(link: &Link) -> Sender<Option<os::stats::Ask>> {
    let (tx, rx) = channel::<Option<os::stats::Ask>>();
    let link = link.clone();
    thread("stats", move || {
        let mut s = os::stats::Sampler::default();
        while let Ok(mut ask) = rx.recv() {
            while let Ok(next) = rx.try_recv() {
                ask = next;
            }
            let Some(ask) = ask else {
                s.rest();
                continue;
            };
            let now = s.sample(&ask);
            let list = match &ask.top {
                Some((by, windows)) => {
                    let limit = if *by == os::stats::By::Memory { usize::MAX } else { 6 };
                    Some((*by, s.top(limit, *by, windows)))
                }
                None => {
                    s.clear_top();
                    None
                }
            };
            link.send(Msg::Stats { sample: now, requested_adapter: ask.adapter, disks_scanned: ask.disks, top: list });
        }
    });
    tx
}

static APPS: AtomicU64 = AtomicU64::new(0);
/// `folders`: also those of the Start menu.
pub fn apps(link: &Link, folders: bool) {
    let link = link.clone();
    let turn = APPS.fetch_add(1, SeqCst) + 1;
    thread("apps", move || {
        // Quick to read, so the bar does not wait for the list of apps to have its pins.
        link.send(Msg::Pins(os::apps::taskbar_pins()));
        let mut v = os::apps::installed();
        os::apps::start_catalogue(&mut v, folders);
        let games = os::apps::steam();
        fn key(a: &os::apps::App) -> (&str, &str) {
            (&a.id, &a.name)
        }
        let shortcuts = smooth_core::tasks::steam_shortcuts(v.iter().map(key), games.iter().map(key));
        for (g, shortcut) in games.into_iter().zip(shortcuts) {
            // Keep the Start shortcut and let the manifest supply the game folder.
            if let Some(i) = shortcut {
                let a = &mut v[i];
                if a.id == g.id && a.place.is_empty() {
                    a.place = g.place;
                }
            } else {
                v.push(g);
            }
        }
        v.sort_by_cached_key(|a| smooth_core::applist::order(&a.name));
        // A newer scan has started in the meantime.
        if APPS.load(SeqCst) == turn {
            link.send(Msg::Apps(v));
        }
    });
}
pub fn drives(link: &Link) {
    let link = link.clone();
    thread("drives", move || link.send(Msg::Drives(os::drives::list())));
}
pub fn eject(link: &Link, d: os::drives::Drive) {
    let link = link.clone();
    thread("eject", move || {
        let done = os::drives::eject(&d);
        link.send(Msg::Ejected(d, done));
    });
}
/// Remove an app, and tell when it is gone. An uninstaller asks questions and starts others to do the
/// work, so what counts is the list of Windows. After ten minutes nobody waits any more.
pub fn uninstall(link: &Link, a: os::apps::App) {
    let link = link.clone();
    thread("uninstall", move || {
        let there = || match &a.remove {
            Remove::Entry(e) => os::apps::listed(e),
            Remove::Steam(_) => os::apps::steam().iter().any(|g| g.id == a.id),
            _ => false,
        };
        let done = match os::apps::uninstall(&a.remove) {
            Ok(false) => return,
            Ok(true) => {
                let mut turns = 0;
                while there() {
                    turns += 1;
                    if turns > 300 {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                Ok(())
            }
            Err(e) => Err(e),
        };
        link.send(Msg::Uninstalled(a.id, a.name, done));
    });
}
/// Windows may wait for an unreachable domain controller when resolving a display name.
pub fn user_name(link: &Link, lookup: impl FnOnce() -> String + Send + 'static) {
    let link = link.clone();
    thread("account-name", move || link.send(Msg::UserName(lookup())));
}
pub fn user_picture(link: &Link) {
    let link = link.clone();
    thread("account-picture", move || link.send(Msg::UserPicture(os::util::account_picture())));
}
pub fn describe(link: &Link, exe: String) {
    let link = link.clone();
    thread("name", move || {
        let name = os::wins::describe(&exe);
        link.send(Msg::Name(exe, name));
    });
}
pub fn battery_hub(link: &Link, path: String) {
    let send = link.clone();
    let worker = path.clone();
    if !os::util::try_thread("battery-hub", move || {
        let result = os::agents::battery_hub(&worker);
        send.send(Msg::BatteryHub(worker, result));
    }) {
        link.send(Msg::BatteryHub(path, Err("Could not read device batteries")));
    }
}

/// Ask Windows what is pinned in its Start menu.
pub fn start_pins(link: &Link) {
    let link = link.clone();
    thread("start-pins", move || link.send(Msg::StartPins(os::apps::start_pins())));
}
pub fn windows_settings(link: &Link) {
    static LOAD: std::sync::Once = std::sync::Once::new();
    LOAD.call_once(|| {
        let link = link.clone();
        thread("Windows settings", move || {
            link.send(Msg::WindowsSettings(os::settings::all()));
            os::world::prepare();
        });
    });
}
pub fn recent(link: &Link) {
    let link = link.clone();
    thread("recent", move || link.send(Msg::Recent(os::apps::recent(6))));
}
/// Without this one, and with the next in its place.
pub fn forget_recent(link: &Link, path: String) {
    let link = link.clone();
    thread("recent", move || {
        os::apps::forget_recent(&path);
        link.send(Msg::Recent(os::apps::recent(6)))
    });
}
pub fn wallpapers(link: &Link, request: u64, folder: String, x: i32, y: i32) {
    let out = link.clone();
    if !os::util::try_thread("wallpapers", move || out.send(Msg::Wallpapers(request, os::wallpaper::gallery(&folder, x, y)))) {
        link.send(Msg::Wallpapers(request, os::wallpaper::Gallery { unavailable: true, ..Default::default() }));
    }
}

static QUERY: AtomicU64 = AtomicU64::new(0);
/// `everything`: ask the program of that name first, if it runs.
pub fn files(link: &Link, query: String, everything: Option<smooth_core::config::FileOrder>) {
    let link = link.clone();
    let turn = QUERY.fetch_add(1, SeqCst) + 1;
    thread("files", move || {
        const MAX: usize = 8;
        // Something else may be typed in the meantime.
        let current = || QUERY.load(SeqCst) == turn;
        if let Some(address) = os::files::address(&query) {
            let os::files::Address::Local(path) = address else { return };
            let hits = os::files::by_path(&path).into_iter().collect();
            if current() {
                link.send(Msg::Files(query, hits));
            }
            return;
        }
        if let Some(hits) = everything.and_then(|order| os::files::everything_ordered(&query, MAX, order)) {
            if current() {
                link.send(Msg::Files(query, hits));
            }
            return;
        }
        let mut hits = os::files::search(&query, MAX).unwrap_or_default();
        if current() {
            link.send(Msg::Files(query.clone(), hits.clone()));
        }
        if hits.len() < MAX && current() {
            let more = os::files::elsewhere(&query, MAX - hits.len());
            if !more.is_empty() && current() {
                hits.extend(more);
                link.send(Msg::Files(query, hits));
            }
        }
    });
}

pub fn weather(link: &Link, t: &Town, air: bool, model: smooth_core::config::WeatherModel) {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,uv_index_max,sunrise,sunset&timezone=auto&forecast_days=7",
        t.lat, t.lon
    );
    let air = air.then(|| format!("https://air-quality-api.open-meteo.com/v1/air-quality?latitude={:.3}&longitude={:.3}&current=european_aqi,us_aqi", t.lat, t.lon));
    let (link, turn) = (link.clone(), WEATHER.next());
    thread("weather", move || {
        let mut w = match model.forecast_id() {
            None => os::web::get(&url).ok().and_then(|j| feeds::weather(&j)),
            Some(id) => os::web::get(&format!("{url}&models={id},best_match")).ok().and_then(|json| {
                // A model can also have no current observation. Only then retry with the automatic forecast.
                feeds::model_weather(&json, id).or_else(|| os::web::get(&url).ok().and_then(|j| feeds::weather(&j)))
            }),
        };
        if let (Some(w), Some(air)) = (&mut w, air) {
            w.air = os::web::get(&air).ok().and_then(|j| feeds::air(&j));
        }
        link.send(Msg::Weather(turn, w))
    });
}
fn recordings(url: &str, fallback: Option<&str>, duration: f64, mut fetch: impl FnMut(&str) -> Option<Vec<Song>>) -> Option<Vec<Song>> {
    let mut found = fetch(url)?;
    if let Some(other) = fallback.filter(|_| lyrics::pick(&found, duration).is_none()) {
        found.extend(fetch(other)?);
    }
    Some(found)
}

#[test]
fn lyrics_retry_only_a_definitive_miss() {
    for (result, calls) in [(None, 1), (Some(200.), 1), (Some(210.), 2)] {
        let mut requested = vec![];
        let found = recordings("full", Some("first"), 200., |url| {
            requested.push(url.to_owned());
            let duration = if url == "full" { result? } else { 200. };
            Some(lyrics::songs(&serde_json::json!([{"duration":duration, "syncedLyrics":"[00:01]a\n[00:02]b"}]).to_string()))
        });
        assert_eq!(requested.len(), calls);
        assert_eq!(found.is_some_and(|all| lyrics::pick(&all, 200.).is_some()), result.is_some());
    }
}

pub fn songs(link: &Link, key: String, url: String, fallback: Option<String>, duration: f64) {
    let link = link.clone();
    thread("lyrics", move || {
        let found = recordings(&url, fallback.as_deref(), duration, |url| match os::web::get(url) {
            Ok(j) => Some(lyrics::songs(&j)),
            Err(e) if os::web::missing(&e) => Some(vec![]),
            Err(_) => None,
        });
        link.send(Msg::Songs(key, found))
    });
}
pub fn towns(link: &Link, name: &str) {
    // It knows `zh`, but not `zh-tw`.
    let lang = smooth_core::i18n::language_code().split('-').next().unwrap_or("en");
    let (link, turn, names) = (link.clone(), TOWNS.next(), feeds::town_names(name));
    thread("towns", move || {
        let ask = |name: &String| {
            let url = format!("https://geocoding-api.open-meteo.com/v1/search?count=50&language={lang}&name={}", smooth_core::search::encode(name));
            Some(feeds::towns(&os::web::get(&url).ok()?, name)).filter(|t| !t.is_empty())
        };
        link.send(Msg::Towns(turn, names.iter().find_map(ask).unwrap_or_default()));
    });
}
// Keep only cache names, never subscription tokens. Serialise retirement
// with the final write, not with the network request or the UI thread.
static CALENDAR_COPIES: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CalendarStatus {
    Current,
    Cached,
    Unavailable,
}

fn calendar_source(live: Option<String>, cached: impl FnOnce() -> Option<String>) -> (String, CalendarStatus) {
    if let Some(text) = live.filter(|t| ics::whole(t)) {
        (text, CalendarStatus::Current)
    } else if let Some(text) = cached().filter(|t| ics::whole(t)) {
        (text, CalendarStatus::Cached)
    } else {
        (String::new(), CalendarStatus::Unavailable)
    }
}

fn calendar_copy(url: &str) -> String {
    format!("{}.ics", feeds::calendar_key(url))
}

fn retire_copies(previous: &mut Vec<String>, urls: &[String], mut remove: impl FnMut(&str) -> bool) {
    let mut keep: Vec<_> = urls.iter().filter(|u| feeds::calendar(u).is_some()).map(|u| calendar_copy(u)).collect();
    for name in previous.drain(..) {
        // A user may even have selected the cached file itself as a local calendar.
        let local = |s: &String| Path::new(s).file_name().is_some_and(|f| f.eq_ignore_ascii_case(std::ffi::OsStr::new(&name)));
        if !keep.contains(&name) && !urls.iter().any(local) && !remove(&name) {
            keep.push(name);
        }
    }
    *previous = keep;
}

/// Calendars from last year to next year; a calendar that cannot be fetched keeps its last copy.
pub fn calendars(link: &Link, urls: Vec<String>) {
    // Many years of appointments can be longer than other documents.
    const LARGEST: usize = 32 << 20;
    let (link, turn) = (link.clone(), CALENDARS.next());
    thread("calendars", move || {
        let today = Date::of(os::util::local_now());
        let dir = data_dir().join("calendars");
        {
            let mut copies = CALENDAR_COPIES.lock().unwrap();
            if !CALENDARS.counts(turn) {
                return;
            }
            retire_copies(&mut copies, &urls, |name| match std::fs::remove_file(dir.join(name)) {
                Ok(()) => true,
                Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            });
        }
        let mut all = vec![];
        let mut status = vec![CalendarStatus::Unavailable; urls.len()];
        for (index, u) in urls.iter().enumerate() {
            if !CALENDARS.counts(turn) {
                return;
            }
            let text = if Path::new(u).is_file() {
                let Ok(text) = std::fs::read_to_string(u) else { continue };
                if ics::whole(&text) || text.lines().any(|l| l.trim().eq_ignore_ascii_case("BEGIN:VEVENT")) {
                    status[index] = CalendarStatus::Current;
                }
                text
            } else if feeds::calendar(u).is_some() {
                let copy = dir.join(calendar_copy(u));
                let (text, state) = calendar_source(os::web::get_up_to(u, LARGEST).ok(), || std::fs::read_to_string(&copy).ok());
                status[index] = state;
                if state == CalendarStatus::Current {
                    let _guard = CALENDAR_COPIES.lock().unwrap();
                    if !CALENDARS.counts(turn) {
                        return;
                    }
                    let _ = smooth_core::store::write_atomic(&copy, text.as_bytes());
                }
                text
            } else {
                continue;
            };
            all.extend(ics::events(&text, today.add(-60), today.add(370), &to_local).into_iter().map(|e| Event { calendar: Some(index), ..e }));
        }
        all.sort_by_key(|e| e.start);
        link.send(Msg::Events(turn, all, status));
    });
}
pub fn github(link: &Link, user: &str) {
    if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let url = format!("https://github.com/users/{user}/contributions");
    let (link, turn) = (link.clone(), GITHUB.next());
    thread("github", move || {
        if let Ok(t) = os::web::get(&url) {
            link.send(Msg::Github(turn, feeds::contributions(&t)));
        }
    });
}

/// Where the status line command leaves what Claude Code told it.
pub fn claude_file() -> PathBuf {
    data_dir().join("claude.json")
}
fn age(p: &Path) -> Option<i64> {
    Some(p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}
/// What the search for limits came upon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// A change to local sign-in state can mean a different account.
    pub codex_since: Option<i64>,
    /// Accounts T3 Code knows; `None` when it is not on this PC.
    pub t3: Option<usize>,
    /// The Claude app writes its limits down here.
    pub claude: bool,
    /// By source rather than by row: settings can change during a slow read.
    pub own: std::collections::BTreeMap<String, Vec<String>>,
}

impl Found {
    pub fn remove_sources(&mut self, sources: &[String]) -> std::collections::HashSet<String> {
        let mut removed = std::collections::HashSet::new();
        self.own.retain(|source, ids| {
            if sources.contains(source) {
                return true;
            }
            removed.extend(ids.drain(..));
            false
        });
        removed
    }
}

pub fn agents(link: &Link) {
    let link = link.clone();
    thread("agents", move || {
        let rows = os::agents::root().and_then(|r| os::agents::read(&r));
        link.send(Msg::Agents(rows.map(|r| smooth_core::agents::agents(&r))));
    });
}

/// Keep the local cache independent of potentially slow custom sources.
pub fn unpair(link: &Link, device: u128) {
    let link = link.clone();
    thread("unpair", move || link.send(Msg::Unpaired(device, os::net::unpair(device).unwrap_or(false))));
}

pub fn cli_limits(link: &Link, cli: &'static LimitCli, path: String) {
    let (send, turn) = (link.clone(), cli.turn.next());
    if !os::util::try_thread(cli.name, move || {
        if cli.turn.counts(turn) {
            send.send(Msg::CliLimits(cli, turn, (cli.query)(&path)));
        }
    }) {
        link.send(Msg::CliLimits(cli, turn, Err("That did not work")));
    }
}

pub fn magpie(link: &Link) -> bool {
    let (link, turn) = (link.clone(), MAGPIE.next());
    os::util::try_thread("magpie", move || link.send(Msg::Magpie(turn, os::agents::magpie_limits())))
}

pub fn routes(link: &Link) {
    let (link, turn) = (link.clone(), ROUTES.next());
    thread("magpie groups", move || link.send(Msg::Routes(turn, os::agents::magpie_routes().unwrap_or_default())));
}

pub fn apply_route(link: &Link, id: String, action: String) {
    let (link, turn) = (link.clone(), ROUTES.next());
    thread("magpie route", move || link.send(Msg::Applied(turn, os::agents::apply_route(&id, &action).is_some())));
}
pub fn live(link: &Link) {
    let (link, turn) = (link.clone(), LIVE.next());
    thread("magpie live", move || link.send(Msg::Live(turn, os::agents::magpie_activity())));
}
pub fn report(link: &Link) {
    let (link, turn) = (link.clone(), REPORT.next());
    thread("magpie usage", move || link.send(Msg::Report(turn, os::agents::magpie_report())));
}
pub fn magpie_panel(link: &Link) {
    let link = link.clone();
    thread("magpie panel", move || {
        if !os::agents::magpie_panel() {
            link.send(Msg::PanelFailed);
        }
    });
}

/// Reads the limits the tools left on this computer, and whatever else the settings name.
pub fn limits(link: &Link, cfg: &smooth_core::config::Ai, force: bool) -> bool {
    let (link, cfg, turn) = (link.clone(), cfg.clone(), LIMITS.next());
    os::util::try_thread("limits", move || {
        let f = claude_file();
        let app = claude_app_file();
        let claude = app.is_some();
        let mut all = vec![];
        if cfg.claude {
            all.extend(os::util::read(&f).and_then(|t| usage::claude(&t, age(&f)?)));
            all.extend(app.and_then(claude_app));
        }
        let home = cfg.codex.then(codex_home).flatten();
        let codex_since = home.as_ref().and_then(|p| age(&p.join("auth.json")));
        if let Some(home) = &home {
            all.extend(codex(home.join("sessions"), codex_since));
        }
        let files = os::agents::limits(cfg.t3);
        let mut t3: Vec<Plan> = files.iter().flatten().filter_map(|t| usage::t3(t)).collect();
        // It reads all accounts together, so one that stayed behind was removed there.
        let newest = t3.iter().map(|p| p.seen).max().unwrap_or(0);
        t3.retain(|p| p.seen > newest - 86400);
        let mut found = Found { codex_since, t3: files.map(|_| t3.len()), claude, own: Default::default() };
        if cfg.t3 {
            all.extend(t3);
        }
        let mut quota_file = None;
        for s in &cfg.sources {
            if !LIMITS.counts(turn) {
                link.send(Msg::Limits(turn, None));
                return;
            }
            if opencode_settings(s.as_ref()) {
                quota_file = Some(s);
                found.own.insert(s.clone(), vec![]);
                continue;
            }
            let own = match s.starts_with("https://") {
                true => usage::own(&fetched(s, force, turn), s, os::util::now()),
                false => os::util::read(s).map(|t| usage::own(&t, s, age(s.as_ref()).unwrap_or(0))).unwrap_or_default(),
            };
            found.own.insert(s.clone(), own.iter().map(|p| p.id.clone()).collect());
            all.extend(own);
        }
        // Read after slow web sources so the active account is still current.
        if cfg.gemini && LIMITS.counts(turn) {
            all.extend(antigravity_home().and_then(|root| gemini_cache(&root, |path| Some((os::util::read(path)?, age(path)?)))));
        }
        if cfg.opencode && LIMITS.counts(turn) {
            let plans = opencode_cache(quota_file.map(Path::new)).unwrap_or_default();
            if let Some(file) = quota_file {
                found.own.insert(file.clone(), plans.iter().map(|p| p.id.clone()).collect());
            }
            all.extend(plans);
        }
        all = usage::merge(all);
        // Built-in services first, accounts of one service together.
        let maker: Vec<String> = all.iter().map(|p| p.maker.clone()).collect();
        all.sort_by_key(|p| match p.id.as_str() {
            "claude" => 0,
            "codex" => 1,
            id if id.starts_with("gemini:") => 2,
            id if id.starts_with("opencode:") => 3,
            _ => 4 + maker.iter().position(|m| *m == p.maker).unwrap_or(0),
        });
        // A slow custom source may have kept this worker alive across an account switch.
        let current = home.as_ref().and_then(|p| age(&p.join("auth.json"))) == codex_since;
        link.send(Msg::Limits(turn, current.then_some((all, found))));
    })
}
/// A page that was asked for before.
struct Page {
    url: String,
    text: String,
    /// When it came. `None` while somebody is still waiting for it.
    at: Option<Instant>,
}
static KEPT: Mutex<Vec<Page>> = Mutex::new(vec![]);

pub fn forget_limit_pages(sources: &[String]) {
    KEPT.lock().unwrap().retain(|p| sources.contains(&p.url));
}

/// Cache successful responses for about five minutes. A failed request can retry on the next refresh.
fn fetched(url: &str, force: bool, turn: u64) -> String {
    kept(&KEPT, url, force, || LIMITS.counts(turn).then(|| os::web::get(url).ok()).flatten())
}
/// Nobody waits for a page that somebody else is fetching: a server may take very long, and the other limits have nothing to do with it.
fn kept(pages: &Mutex<Vec<Page>>, url: &str, force: bool, get: impl FnOnce() -> Option<String>) -> String {
    {
        let mut pages = pages.lock().unwrap();
        match pages.iter_mut().find(|p| p.url == url) {
            Some(p) if p.at.is_none_or(|t| !force && t.elapsed().as_secs() < 290) => return p.text.clone(),
            Some(p) => p.at = None,
            None => pages.push(Page { url: url.into(), text: String::new(), at: None }),
        }
    }
    let Some(text) = get() else {
        pages.lock().unwrap().retain(|p| p.url != url);
        return String::new();
    };
    if let Some(p) = pages.lock().unwrap().iter_mut().find(|p| p.url == url) {
        (p.text, p.at) = (text.clone(), Some(Instant::now()));
    }
    text
}
type Dated = (std::time::SystemTime, PathBuf);
/// In the folder of the Claude app: there is one for each edition of it, including MSIX packages.
fn claude_app_file() -> Option<Dated> {
    let dir = |v: &str| std::env::var_os(v).map(PathBuf::from);
    claude_app_file_in(dir("LOCALAPPDATA").as_deref(), dir("APPDATA").as_deref())
}
fn claude_app_file_in(local: Option<&Path>, roaming: Option<&Path>) -> Option<Dated> {
    const NAME: &str = "plan-usage-history.json";
    let editions = local.into_iter().flat_map(|d| std::fs::read_dir(d.join("Claude-Data")).into_iter().flatten().flatten().map(|e| e.path()));
    let msix = local.into_iter().flat_map(|d| {
        std::fs::read_dir(d.join("Packages"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().to_ascii_lowercase().starts_with("claude_"))
            .map(|e| e.path().join(r"LocalCache\Roaming\Claude"))
    });
    let files = editions.chain(msix).chain(roaming.map(|d| d.join("Claude"))).map(|d| d.join(NAME));
    files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f))).max_by_key(|f| f.0)
}
fn claude_app(f: Dated) -> Option<Plan> {
    // It is written a few times an hour and looked at more often.
    static KEPT: Mutex<Option<(Dated, String)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap();
    if kept.as_ref().is_none_or(|k| k.0 != f) {
        let text = os::util::read(&f.1)?;
        *kept = Some((f, text));
    }
    usage::claude_app(&kept.as_ref()?.1, os::util::now())
}
pub fn opencode_settings(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("settings.jsonc")) && path.parent().is_some_and(opencode_folder)
}

fn opencode_folder(path: &Path) -> bool {
    path.is_absolute() && path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("opencode-quota"))
}

pub fn limit_source(text: &str) -> String {
    let raw = text.trim().trim_matches('"');
    let path = Path::new(raw);
    if opencode_folder(path) && path.is_dir() {
        return path.join("settings.jsonc").to_string_lossy().into_owned();
    }
    raw.to_owned()
}

fn opencode_cache(file: Option<&Path>) -> Option<Vec<Plan>> {
    let (config, state) = opencode_paths(|key| std::env::var_os(key).filter(|s| !s.is_empty()).map(PathBuf::from))?;
    let text = os::util::read(file.unwrap_or(&config))?;
    let snapshot = os::util::read(&state)?;
    usage::opencode::plans(&text, &snapshot, os::util::now())
}

fn opencode_paths(env: impl Fn(&str) -> Option<PathBuf>) -> Option<(PathBuf, PathBuf)> {
    let home = |name, default| env(name).or_else(|| Some(env("USERPROFILE")?.join(default)));
    let config = env("OPENCODE_CONFIG_DIR").or_else(|| Some(home("XDG_CONFIG_HOME", ".config")?.join("opencode")))?;
    let state = home("XDG_STATE_HOME", ".local/state")?;
    Some((config.join("opencode-quota/settings.jsonc"), state.join("opencode/opencode-quota/snapshot-v6.json")))
}

fn antigravity_home() -> Option<PathBuf> {
    std::env::var_os("ANTIGRAVITY_TOOLS_HOME").filter(|p| !p.is_empty()).map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".antigravity_tools")))
}

fn gemini_cache(root: &Path, mut read: impl FnMut(&Path) -> Option<(String, i64)>) -> Option<Plan> {
    let index = root.join("accounts.json");
    let id = usage::gemini_account(&read(&index)?.0)?;
    let (json, seen) = read(&root.join("accounts").join(format!("{id}.json")))?;
    let plan = usage::gemini(&json, &id, seen)?;
    // Don't publish another account's quota if it switched while we read.
    (usage::gemini_account(&read(&index)?.0)? == id).then_some(plan)
}

fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME").filter(|p| !p.is_empty()).map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".codex")))
}
fn codex(root: PathBuf, since: Option<i64>) -> Option<Plan> {
    use std::io::{Read, Seek, SeekFrom};
    // Year, month, day: the newest folders are the last ones by name.
    let newest = |p: &PathBuf| {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.sort();
        v.reverse();
        v
    };
    let days = newest(&root).into_iter().take(2).flat_map(|y| newest(&y).into_iter().take(2)).flat_map(|m| newest(&m).into_iter().take(4));
    let mut files: Vec<_> = days.take(6).flat_map(|d| newest(&d)).filter_map(|f| Some((age(&f)?, f))).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.truncate(12);
    // Nothing has to be read again while none of them has grown.
    type Seen = (Option<i64>, Vec<(PathBuf, u64)>);
    static KEPT: Mutex<Option<(Seen, Option<Plan>)>> = Mutex::new(None);
    let seen = (since, files.iter().map(|(_, f)| (f.clone(), f.metadata().map_or(0, |m| m.len()))).collect());
    let mut kept = KEPT.lock().unwrap();
    if let Some((_, plan)) = kept.as_ref().filter(|k| k.0 == seen) {
        return plan.clone();
    }
    let plan = usage::newest_codex(&files, since, |f| {
        // The limits are repeated all the time, so the end of the file is enough.
        let mut f = std::fs::File::open(f).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(512 << 10))).ok()?;
        let mut b = vec![];
        f.take(512 << 10).read_to_end(&mut b).ok()?;
        Some(b)
    });
    *kept = Some((seen, plan.clone()));
    plan
}

static LOOK: AtomicU64 = AtomicU64::new(0);
/// The longer side of the small picture of a desktop.
const SMALL: f32 = 480.0;
/// `screens`: all with a bar, the main one first, as id, x, y, width, height. `blur`: whether the glass needs pictures too.
pub fn wallpaper(link: &Link, screens: Vec<(isize, i32, i32, i32, i32)>, blur: bool) {
    let link = link.clone();
    let turn = LOOK.fetch_add(1, SeqCst) + 1;
    thread("wallpaper", move || {
        let (mut small, mut accent, mut blurred) = (vec![], None, vec![]);
        for (id, x, y, w, h) in screens {
            let now = os::wallpaper::current(x + w / 2, y + h / 2);
            let k = SMALL / w.max(h).max(1) as f32;
            let p = os::wallpaper::pixels(&now, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
            if small.is_empty() {
                accent = smooth_core::color::accent(&p.rgba());
            }
            small.push((id, p));
            if blur {
                let mut p = os::wallpaper::pixels(&now, (w / 8).max(1) as u32, (h / 8).max(1) as u32);
                p.blur(9);
                blurred.push((id, p));
            }
        }
        // Drop the result if a newer check has started.
        if LOOK.load(SeqCst) == turn {
            link.send(Msg::Wallpaper(small, accent, blurred));
        }
    });
}

pub struct FileDialog {
    pub link: Link,
    pub back: Option<crate::app::SettingsPlace>,
}

impl FileDialog {
    pub fn wallpaper(self, turn: u64, monitor: isize, folder: String, import: bool) {
        self.run("wallpaper dialog", move || {
            let result = if import { crate::pick::wallpaper().map(|p| os::wallpaper::import(&folder, &p)).transpose().map_err(|e| e.to_string()) } else { Ok(crate::pick::wallpaper_folder(&folder)) };
            Some(Msg::WallpaperDialog { turn, monitor, import, result })
        });
    }

    fn run(self, name: &str, pick: impl FnOnce() -> Option<Msg> + Send + 'static) {
        // The usual worker starts in the multithreaded apartment. Shell
        // dialogs and the image decoder following them need a live STA.
        let link = self.link.clone();
        let back = self.back;
        let worker = std::thread::Builder::new().name(name.into());
        if worker.spawn(move || self.finish(crate::pick::in_apartment(pick))).is_err() {
            Self { link, back }.finish(None);
        }
    }

    pub(crate) fn finish(self, result: Option<Msg>) {
        // Apply the change before restoring the page, including changes to display layout.
        if let Some(m) = result {
            self.link.send(m);
        }
        if let Some(back) = self.back {
            self.link.send(Msg::FileClosed(back));
        }
    }

    pub fn choose_icon(self, id: String) {
        self.run("icon", move || {
            let p = crate::pick::picture()?;
            Some(os::image::load(&p, 16).map_or_else(|e| Msg::Kept(Err(e.message())), |_| Msg::ChosenIcon(id, p)))
        });
    }
    pub fn choose_timer_sound(self) {
        self.run("timer sound", || crate::pick::timer_sound().map(Msg::ChosenTimerSound));
    }
    pub fn choose_tool(self, t: Tool) {
        self.run("tool", move || crate::pick::program().map(|p| Msg::ChosenTool(t, p)));
    }
    pub fn choose_clipboard_exclusion(self) {
        self.run("clipboard exclusion", || crate::pick::program().map(Msg::ClipboardExclusion));
    }
    pub fn keep_settings(self, cfg: Config) {
        self.run("settings", move || {
            let p = crate::pick::settings(true)?;
            Some(Msg::Kept(cfg.save(Path::new(&p)).map_err(|e| e.to_string())))
        });
    }
    pub fn load_settings(self) {
        self.run("settings", || {
            let p = crate::pick::settings(false)?;
            Some(Msg::Loaded(std::fs::read_to_string(p).ok().and_then(|t| Config::given(&t)).map(Box::new)))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_wait_restarts_but_text_and_busy_clipboards_do_not_stall() {
        let ms = Duration::from_millis;
        assert_eq!(clip_delay(ms(0), true), ms(300));
        assert_eq!(clip_delay(ms(290), true), ms(300));
        assert_eq!(clip_delay(ms(300), false), ms(20));
        assert_eq!(clip_delay(ms(1900), true), ms(100));
        assert_eq!(clip_delay(ms(2010), true), Duration::ZERO);
    }

    #[test]
    fn calendar_refresh_distinguishes_live_cached_and_unavailable() {
        let valid = "BEGIN:VCALENDAR\r\nEND:VCALENDAR";
        assert_eq!(calendar_source(Some(valid.into()), || unreachable!()), (valid.into(), CalendarStatus::Current));
        assert_eq!(calendar_source(Some("BEGIN:VCALENDAR".into()), || Some(valid.into())), (valid.into(), CalendarStatus::Cached));
        assert_eq!(calendar_source(None, || Some("Not a calendar".into())), (String::new(), CalendarStatus::Unavailable));
    }
    #[test]
    fn only_retired_remote_calendar_copies_are_removed() {
        let (a, b) = ("https://example.org/a.ics".to_string(), "https://example.org/b.ics".to_string());
        let local = r"C:\Work\local.ics".to_string();
        let mut copies = vec![];
        retire_copies(&mut copies, &[a.clone(), b.clone(), local.clone()], |_| unreachable!());
        retire_copies(&mut copies, &[b.clone(), a.clone()], |_| unreachable!());
        let mut removed = vec![];
        retire_copies(&mut copies, &[b.clone(), local], |n| {
            removed.push(n.to_owned());
            true
        });
        assert_eq!(removed, [calendar_copy(&a)]);
        retire_copies(&mut copies, &[], |_| false);
        assert_eq!(copies, [calendar_copy(&b)]);
        retire_copies(&mut copies, &[], |n| {
            removed.push(n.to_owned());
            true
        });
        assert_eq!(removed, [calendar_copy(&a), calendar_copy(&b)]);
        assert!(copies.is_empty());
        retire_copies(&mut copies, std::slice::from_ref(&a), |_| unreachable!());
        retire_copies(&mut copies, &[format!("C:\\Export\\{}", calendar_copy(&a))], |_| unreachable!());
    }

    #[test]
    fn copied_pictures_include_the_last_pixel_without_renaming_even_sizes() {
        for w in [1, 3, 9] {
            let mut p = Pixels { w, h: 1, bgra: vec![255; 4 * w as usize] };
            let original = picture_key(&p);
            p.bgra[4 * (w as usize - 1)] = 0;
            assert_ne!(original, picture_key(&p));
        }
        let pair = Pixels { w: 2, h: 1, bgra: vec![0, 1, 2, 255, 3, 4, 5, 255] };
        let old = (63u64.rotate_left(5) ^ 0xff05_0403_ff02_0100).wrapping_mul(0x517c_c1b7_2722_0a95);
        assert_eq!(picture_key(&pair), old);
    }

    #[test]
    fn a_slow_account_lookup_does_not_hold_up_startup() {
        let (link, inbox) = Link::new(0);
        link.woken.store(true, SeqCst); // No window to wake.
        let (release, gate) = channel();
        let timeout = Duration::from_secs(5);
        user_name(&link, move || {
            gate.recv_timeout(timeout).unwrap();
            "Ada".into()
        });
        link.send(Msg::AppsChanged);
        assert!(matches!(inbox.try_recv(), Ok(Msg::AppsChanged)));
        release.send(()).unwrap();
        assert!(matches!(inbox.recv_timeout(timeout), Ok(Msg::UserName(name)) if name == "Ada"));
    }

    #[test]
    fn claude_app_file_finds_msix_and_picks_newest() {
        let base = std::env::temp_dir().join(format!("smooth-claude-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let local = base.join("Local");
        let roaming = base.join("Roaming");
        let old = roaming.join("Claude");
        let msix = local.join("Packages").join("Claude_pzs8sxrjxfjjc").join("LocalCache").join("Roaming").join("Claude");
        let other = local.join("Packages").join("Other_abc").join("LocalCache").join("Roaming").join("Claude");
        for d in [&old, &msix, &other] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(old.join("plan-usage-history.json"), "{}").unwrap();
        // Ensure a distinct newer timestamp for the MSIX file.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let expected = msix.join("plan-usage-history.json");
        std::fs::write(&expected, "{}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(other.join("plan-usage-history.json"), "{}").unwrap();

        let found = claude_app_file_in(Some(&local), Some(&roaming)).map(|(_, p)| p);
        assert_eq!(found, Some(expected));

        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn removing_a_limit_source_drops_its_rows_and_pending_response() {
        let mut found = Found::default();
        found.own.insert("one".into(), vec!["custom:one#work".into(), "one#Home".into()]);
        found.own.insert("two".into(), vec!["two#Other".into()]);
        let sources = ["two".to_owned()];
        let dropped = found.remove_sources(&sources);
        assert_eq!(dropped.len(), 2);
        assert!(dropped.contains("custom:one#work") && dropped.contains("one#Home"));
        assert_eq!(found.own["two"], ["two#Other"]);
        assert!(found.remove_sources(&sources).is_empty());
        kept(&KEPT, "two", false, || Some("retained".into()));
        kept(&KEPT, "one", false, || {
            forget_limit_pages(&sources);
            Some("obsolete".into())
        });
        assert_eq!(kept(&KEPT, "two", false, || unreachable!()), "retained");
        assert_eq!(kept(&KEPT, "one", false, || Some("new".into())), "new");
        forget_limit_pages(&[]);
    }

    #[test]
    fn failed_limit_fetches_do_not_start_the_cache_timer() {
        let pages = Mutex::new(vec![]);
        assert_eq!(kept(&pages, "failed", false, || None), "");
        assert_eq!(kept(&pages, "failed", false, || Some("fresh".into())), "fresh");
        assert_eq!(kept(&pages, "failed", false, || unreachable!()), "fresh");
        pages.lock().unwrap()[0].at = Instant::now().checked_sub(Duration::from_secs(300));
        assert_eq!(kept(&pages, "failed", false, || None), "");
        assert_eq!(kept(&pages, "failed", false, || Some("recovered".into())), "recovered");
    }
    #[test]
    fn opencode_cache_follows_the_plugin_roots() {
        assert!(!smooth_core::config::Ai::default().opencode);
        let (config, state) = opencode_paths(|key| (key == "USERPROFILE").then(|| PathBuf::from("C:/me"))).unwrap();
        assert_eq!(config, Path::new("C:/me/.config/opencode/opencode-quota/settings.jsonc"));
        assert!(opencode_settings(&config));
        assert!(opencode_settings(Path::new(r"D:\Tools\OpenCode-Quota\Settings.JSONC")));
        assert!(!opencode_settings(Path::new(r"D:\Tools\Other\settings.jsonc")));
        assert!(!opencode_settings(Path::new("opencode-quota/settings.jsonc")));
        assert_eq!(limit_source(r#" "D:\Tools\My Plans.jsonc" "#), r"D:\Tools\My Plans.jsonc");
        assert!(!opencode_settings(Path::new("https://example.org/opencode-quota/settings.jsonc")));
        assert_eq!(state, Path::new("C:/me/.local/state/opencode/opencode-quota/snapshot-v6.json"));
        let (config, state) = opencode_paths(|key| Some(PathBuf::from(key))).unwrap();
        assert_eq!(config, Path::new("OPENCODE_CONFIG_DIR/opencode-quota/settings.jsonc"));
        assert_eq!(state, Path::new("XDG_STATE_HOME/opencode/opencode-quota/snapshot-v6.json"));
    }
    #[test]
    fn gemini_reads_only_the_selected_cache_and_drops_an_inflight_switch() {
        let root = Path::new("tools");
        let index = root.join("accounts.json");
        let selected = root.join("accounts").join("work.json");
        let work = r#"{"current_account_id":"work","accounts":[{"id":"home"},{"id":"work"}]}"#;
        let other = r#"{"current_account_id":"home"}"#;
        for switched in [true, false] {
            let mut opened = false;
            let result = gemini_cache(root, |path| {
                let json = if path == index {
                    if switched && opened {
                        other
                    } else {
                        work
                    }
                } else {
                    assert_eq!(path, selected);
                    opened = true;
                    r#"{"id":"work","quota":{"models":[{"name":"gemini-pro","percentage":75}]}}"#
                };
                Some((json.into(), 50))
            });
            assert!(opened);
            assert_eq!(result.map(|p| p.id), (!switched).then(|| "gemini:work".to_string()));
        }
        assert!(!smooth_core::config::Ai::default().gemini);
    }
    #[test]
    fn manual_limits_refresh_bypasses_only_completed_responses() {
        let pages = Mutex::new(vec![]);
        kept(&pages, "source", false, || Some("old".into()));
        let fresh = kept(&pages, "source", true, || {
            assert_eq!(kept(&pages, "source", true, || unreachable!()), "old");
            Some("new".into())
        });
        assert_eq!(fresh, "new");
        assert_eq!(kept(&pages, "source", false, || unreachable!()), "new");
    }
    #[test]
    fn a_slow_server_holds_up_nobody_else() {
        let pages = Mutex::new(vec![]);
        kept(&pages, "slow", false, || {
            // While this one is still on its way.
            assert_eq!(kept(&pages, "quick", false, || Some("b".into())), "b");
            assert_eq!(kept(&pages, "slow", false, || unreachable!("asked for twice")), "");
            Some("a".into())
        });
        for (url, text) in [("slow", "a"), ("quick", "b")] {
            assert_eq!(kept(&pages, url, false, || unreachable!("asked for again too soon")), text);
        }
        // Once it is old it is fetched again, and until then the last answer counts.
        pages.lock().unwrap()[0].at = Instant::now().checked_sub(std::time::Duration::from_secs(300));
        let text = kept(&pages, "slow", false, || {
            assert_eq!(kept(&pages, "slow", false, || unreachable!("asked for twice")), "a");
            Some("c".into())
        });
        assert_eq!(text, "c");
    }
}
