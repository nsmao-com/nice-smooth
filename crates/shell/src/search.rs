//! What typing in Start finds.
use crate::state::*;
use crate::ui::g;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::{calc, quickadd, search};
use smooth_platform::apps::App;
use smooth_platform::files::{self, Address};
use std::collections::HashMap;

pub const THIS_PC: &str = "shell:MyComputerFolder";

/// Pages of Windows settings and tools people look for: the name, what they might type instead, separated by commas, and
/// what to open. Without a colon in it that is a file in the folder of the system.
const PAGES: &[(&str, &str, &str, char)] = &[
    ("Display", "screen resolution, scaling, refresh rate", "ms-settings:display", g::SCREEN),
    ("Sound", "speakers, microphone, headphones", "ms-settings:sound", g::SPEAKER),
    ("Volume mixer", "", "ms-settings:apps-volume", g::SPEAKER),
    ("Bluetooth and devices", "", "ms-settings:bluetooth", g::BLUETOOTH),
    ("Wi-Fi", "", "ms-settings:network-wifi", g::WIFI[4]),
    ("Network and internet", "Ethernet, proxy, IP address", "ms-settings:network", g::NETWORK),
    ("VPN", "", "ms-settings:network-vpn", g::SHIELD),
    ("Wallpaper", "desktop background", "ms-settings:personalization-background", g::PICTURE),
    ("Colours", "dark mode, light mode, accent color", "ms-settings:personalization-colors", g::BRUSH),
    ("Lock screen", "", "ms-settings:lockscreen", g::LOCK),
    ("Fonts", "", "ms-settings:fonts", g::TEXT),
    ("Installed apps", "uninstall a program, add or remove programs", "ms-settings:appsfeatures", g::APPS),
    ("Default apps", "default browser, file types", "ms-settings:defaultapps", g::APPS),
    ("Startup apps", "", "ms-settings:startupapps", g::APPS),
    ("Optional features", "", "ms-settings:optionalfeatures", g::ADD),
    ("Windows Update", "check for updates", "ms-settings:windowsupdate", g::RESTART),
    ("Recovery", "reset this PC, advanced startup", "ms-settings:recovery", g::RESTART),
    ("Power and sleep", "battery, screen timeout", "ms-settings:powersleep", g::POWER),
    ("Storage", "free up space, temporary files", "ms-settings:storagesense", g::DISK),
    ("Mouse", "", "ms-settings:mousetouchpad", g::SETTINGS),
    ("Touchpad", "gestures, three-finger tap, three finger tap", "ms-settings:devices-touchpad", g::SETTINGS),
    ("Keyboard", "on-screen keyboard, sticky keys", "ms-settings:easeofaccess-keyboard", g::KEYBOARD),
    ("Language and region", "add a language, keyboard layout", "ms-settings:regionlanguage", g::GLOBE),
    ("Date and time", "time zone", "ms-settings:dateandtime", g::CLOCK),
    ("Printers and scanners", "", "ms-settings:printers", g::FILE),
    ("Accounts", "", "ms-settings:yourinfo", g::PERSON),
    ("Sign-in options", "password, PIN, fingerprint", "ms-settings:signinoptions", g::KEY),
    ("Privacy and security", "camera, location, permissions", "ms-settings:privacy", g::SHIELD),
    ("Windows Security", "antivirus, firewall, virus scan", "windowsdefender:", g::SHIELD),
    ("Core isolation", "memory integrity", "windowsdefender://coreisolation/", g::SHIELD),
    ("Clipboard settings", "clipboard history", "ms-settings:clipboard", g::STASH),
    ("Multitasking", "Snap windows", "ms-settings:multitasking", g::WINDOW),
    ("Game Mode", "", "ms-settings:gaming-gamemode", g::SETTINGS),
    ("Device encryption", "BitLocker", "ms-settings:deviceencryption", g::LOCK),
    ("Notifications", "do not disturb", "ms-settings:notifications", g::BELL),
    ("Accessibility", "text size, magnifier, animation effects, contrast", "ms-settings:easeofaccess", g::ACCESS),
    ("Night light", "", "ms-settings:nightlight", g::NIGHT),
    ("Taskbar", "", "ms-settings:taskbar", g::APPS),
    ("About this PC", "computer name, Windows version, system information", "ms-settings:about", g::INFO),
    ("Device Manager", "drivers", "devmgmt.msc", g::CPU),
    ("Computer Management", "", "compmgmt.msc", g::SCREEN),
    ("Disk Management", "partitions, drive letters", "diskmgmt.msc", g::DISK),
    ("Services", "", "services.msc", g::SETTINGS),
    ("Windows features", "turn Windows features on or off", "OptionalFeatures.exe", g::ADD),
    ("Event Viewer", "", "eventvwr.msc", g::TODO),
    ("Task Scheduler", "", "taskschd.msc", g::TIMER),
    ("Advanced system settings", "environment variables, virtual memory", "SystemPropertiesAdvanced.exe", g::SETTINGS),
    ("Create a restore point", "System Restore", "SystemPropertiesProtection.exe", g::RESTART),
    ("Control Panel", "", "control.exe", g::SETTINGS),
    ("Network connections", "", "shell:::{7007ACC7-3202-11D1-AAD2-00805FC1270E}", g::NETWORK),
    ("Power options", "power plan", "shell:::{025A5937-A6BE-4686-A844-36FE4BEC8B6D}", g::BOLT),
    ("Credential Manager", "saved passwords", "shell:::{1206F5F1-0569-412C-8FEC-3204630DFB70}", g::KEY),
];

// Prefer stable URIs for known pages, including when a localized keyword found them.
// Page identifiers from fursonek/smooth #773 and Windows 11's Settings catalog.
const LISTED: &[(&str, &str)] = &[
    ("ms-settings:display", "PCSystemDisplay"),
    ("ms-settings:sound", "Audio"),
    ("ms-settings:bluetooth", "PCSystemDevices"),
    ("ms-settings:network-wifi", "NetworkWiFi"),
    ("ms-settings:network", "GroupNetwork"),
    ("ms-settings:personalization-background", "Background"),
    ("ms-settings:personalization-colors", "Colors"),
    ("ms-settings:appsfeatures", "InstalledApps"),
    ("ms-settings:defaultapps", "AppsDefaults"),
    ("ms-settings:startupapps", "Startup"),
    ("ms-settings:windowsupdate", "RestoreMusUpdate"),
    ("ms-settings:powersleep", "PowerAndBattery"),
    ("ms-settings:storagesense", "StorageSenseStorageOverview"),
    ("ms-settings:mousetouchpad", "PCSystemDeviceSettings"),
    ("ms-settings:easeofaccess-keyboard", "EaseOfAccessKeyboard"),
    ("ms-settings:regionlanguage", "TimeRegionLanguage"),
    ("ms-settings:dateandtime", "TimeRegionDateTime"),
    ("ms-settings:printers", "DevicesPrinters"),
    ("ms-settings:yourinfo", "AccountsPicture"),
    ("ms-settings:privacy", "GroupPrivacy"),
    ("windowsdefender:", "WindowsDefender"),
    ("ms-settings:taskbar", "Taskbar"),
    ("ms-settings:about", "About"),
    ("ms-settings:network-vpn", "NetworkVPN"),
    ("ms-settings:lockscreen", "LockScreen"),
    ("ms-settings:fonts", "Fonts"),
    ("ms-settings:optionalfeatures", "OptionalFeatures"),
    ("ms-settings:devices-touchpad", "DevicesTouchpad"),
    ("ms-settings:signinoptions", "SignInOptions"),
    ("ms-settings:deviceencryption", "DeviceEncryption"),
    ("ms-settings:notifications", "AppsNotifications"),
    ("ms-settings:clipboard", "Clipboard"),
    ("ms-settings:multitasking", "MultiTasking"),
    ("ms-settings:gaming-gamemode", "GameMode"),
];

fn indexed(st: &State, query: &str, results: &mut Vec<Hit>) {
    if !st.cfg.search.windows_settings || st.windows_settings.is_empty() {
        return;
    }
    let q = search::plain(query);
    if !q.chars().any(char::is_alphanumeric) {
        return;
    }
    let mut found: Vec<_> = st.windows_settings.iter().filter_map(|x| Some((x.score(&q)?, x))).collect();
    found.sort_by_key(|(score, x)| (-score, x.name.len()));
    let mut shown = Vec::new();
    for (score, item) in found {
        if shown.contains(&item.page.as_str()) || results.iter().any(|h| h.title.eq_ignore_ascii_case(&item.name)) {
            continue;
        }
        let page = item.page.trim_start_matches("SettingsPage");
        let act = if let Some((url, _)) = LISTED.iter().find(|x| x.1 == page) {
            if results.iter().any(|h| matches!(&h.act, Act::Url(u) if u == url)) {
                continue;
            }
            Act::Url((*url).into())
        } else {
            Act::Jump(smooth_platform::settings::APP.into(), format!("page={}", item.page))
        };
        results.push(hit(&item.name, tr("Windows settings"), IconRef::Glyph(g::SETTINGS), tr("Settings"), act, score));
        shown.push(item.page.as_str());
        if shown.len() == 4 {
            break;
        }
    }
}

/// One of them by its name, if this Windows has it.
pub fn tool(name: &str) -> Option<(char, &'static str, Act)> {
    let (name, _, to, glyph) = PAGES.iter().find(|p| p.0 == name)?;
    let to = if to.contains(':') { to.to_string() } else { Some(smooth_platform::util::system(to)).filter(|p| std::path::Path::new(p).exists())? };
    Some((*glyph, tr(name), Act::Url(to)))
}

fn hit(title: &str, sub: &str, icon: IconRef, kind: &'static str, act: Act, score: i32) -> Hit {
    Hit { title: title.into(), sub: sub.into(), icon, act, kind, more: vec![], score, fallback: false }
}

fn app_hit(st: &State, app: &App, score: i32) -> Hit {
    let id = app.id.as_str();
    let game = smooth_core::tasks::launcher_link(id);
    let title = st.cfg.search.name_for(id, &app.name);
    let sub = if title == app.name { "" } else { &app.name };
    let mut h = hit(title, sub, IconRef::App(id.into()), if game { tr("Game") } else { tr("App") }, Act::Launch(id.into()), score);
    h.more = app_actions(st, id, Some(app)).concat();
    h
}
/// Where the program of an app is.
pub fn place(st: &State, id: &str) -> Option<(char, &'static str, Act)> {
    app_place(id, st.app(st.profile(id).map_or(id, |p| &p.app)))
}
fn app_place(id: &str, a: Option<&App>) -> Option<(char, &'static str, Act)> {
    let act = match a {
        // A pinned program goes by its path.
        _ if id.contains(":\\") && (a.is_none() || smooth_core::tasks::launcher_link(id)) => Act::Reveal(id.into()),
        Some(a) if a.target.contains(":\\") => Act::Reveal(a.target.clone()),
        Some(a) if !a.place.is_empty() => Act::Url(a.place.clone()),
        _ => return None,
    };
    Some((g::FOLDER, tr("Open file location"), act))
}
/// What else can be done with an app: to run it, to have it at hand, to be rid of it.
pub fn with_app(st: &State, id: &str) -> [Vec<(char, &'static str, Act)>; 3] {
    app_actions(st, id, st.app(id))
}
fn app_actions(st: &State, id: &str, app: Option<&App>) -> [Vec<(char, &'static str, Act)>; 3] {
    let mut run = vec![];
    if !smooth_core::tasks::launcher_link(id) {
        run.push((g::SHIELD, tr("Run as administrator"), Act::Admin(id.into())));
    }
    run.extend(app_place(id, app));
    if let Some((family, _)) = id.split_once('!').filter(|_| !id.contains(":\\")) {
        run.push((g::SETTINGS, tr("App settings"), Act::Url(format!("ms-settings:appsfeatures-app?{family}"))));
    }
    let mut v = vec![];
    let pinned = st.pins_on(st.monitor).iter().any(|p| p == id);
    let start = st.cfg.bar.start_pins.as_ref().map_or_else(|| st.initial_start_pins().iter().any(|p| p == id), |pins| pins.contains(id));
    // One that is hidden from the bar is not there, pinned or not.
    let bar = pinned && !st.cfg.bar.hidden_apps.iter().any(|h| h == id);
    v.push(if start { (g::UNPIN, tr("Unpin from Start"), Act::StartPin(id.into(), false)) } else { (g::PIN, tr("Pin to Start"), Act::StartPin(id.into(), true)) });
    v.push(if bar { (g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.into())) } else { (g::PIN, tr("Pin to the bar"), Act::Pin(id.into())) });
    let gone = match app.map_or(&Remove::No, |a| &a.remove) {
        Remove::No => vec![],
        // Steam asks by itself, and the list of Windows has a button of its own.
        Remove::Steam(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Uninstall(id.into()))],
        Remove::List => vec![(g::DELETE, tr("Uninstall…"), Act::Url("ms-settings:appsfeatures".into()))],
        Remove::Package(_) | Remove::Entry(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Open(What::Menu(Menu::Uninstall(id.into()))))],
    };
    [run, v, gone]
}
/// After something was pinned or unpinned, with the results still on the screen.
pub fn pins_changed(st: &mut State) {
    let more: Vec<_> = st.results.iter().map(|h| if let Act::Launch(id) = &h.act { Some(with_app(st, id).concat()) } else { None }).collect();
    for (h, more) in st.results.iter_mut().zip(more) {
        h.more = more.unwrap_or(std::mem::take(&mut h.more));
    }
}
pub fn file_hit(f: &smooth_platform::files::Hit) -> Hit {
    let dir = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut h = hit(&f.name, &dir, IconRef::File(f.path.clone()), if f.folder { tr("Folder") } else { tr("File") }, Act::Url(f.path.clone()), 60);
    if !f.folder && smooth_core::jumps::drive_path(&f.path) && f.path.to_ascii_lowercase().ends_with(".exe") {
        h.more.push((g::SHIELD, tr("Run as administrator"), Act::Admin(f.path.clone())));
    }
    h.more.extend([(g::FOLDER, tr("Show in folder"), Act::Reveal(f.path.clone())), (g::COPY, tr("Copy the path"), Act::Copy(f.path.clone()))]);
    h
}

/// Familiarity contributes less than a recent explicit search choice.
fn familiar(st: &State) -> HashMap<&str, i32> {
    let today = st.today();
    let mut seconds = HashMap::<&str, i64>::new();
    for day in st.screen.days.range(today.add(-13).key()..=today.key()).map(|(_, day)| day) {
        for (id, &secs) in day {
            if secs > 0 {
                let sum = seconds.entry(id).or_default();
                *sum = sum.saturating_add(secs);
            }
        }
    }
    // A game launched indirectly may be known by its executable instead of
    // its Start id. Only attribute it once, and never guess among namesakes.
    if seconds.keys().any(|s| s.contains(":\\")) {
        let mut names = HashMap::new();
        let mut paths = HashMap::new();
        for a in &st.apps {
            names.entry(search::plain(&a.name)).and_modify(|id| *id = None).or_insert(Some(a.id.as_str()));
            if !a.target.is_empty() {
                paths.entry(a.target.to_lowercase()).and_modify(|id| *id = None).or_insert((!a.shared).then_some(a.id.as_str()));
            }
            // An app already keyed by this path needs no second assignment.
            if a.id.contains(":\\") && seconds.contains_key(a.id.as_str()) {
                paths.insert(a.id.to_lowercase(), None);
            }
        }
        let recorded: Vec<_> = seconds.iter().filter(|(path, _)| path.contains(":\\")).map(|(&k, &v)| (k, v)).collect();
        for (path, secs) in recorded {
            let lower = path.to_lowercase();
            let Some(stem) = lower.strip_suffix(".exe") else { continue };
            let id = paths.get(&lower).copied().unwrap_or_else(|| {
                stem.rsplit('\\')
                    .take(4)
                    .filter(|s| s.len() >= 3 && !matches!(*s, "bin" | "apps" | "games" | "windows" | "system32" | "program files" | "launcher"))
                    .find_map(|s| names.get(&search::plain(s)).copied())
                    .flatten()
            });
            if let Some(id) = id {
                let sum = seconds.entry(id).or_default();
                *sum = sum.saturating_add(secs);
            }
        }
    }
    seconds.into_iter().map(|(id, secs)| (id, ((secs as f64 / 60.).ln_1p() * 7.).round().min(55.) as i32)).collect()
}

/// Everything that can be answered at once. Files arrive later, from `file_hit`.
pub fn results(st: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        return vec![];
    }
    if let Some(address) = files::address(q) {
        // Resolve a share only after an explicit click or Enter. A drive path
        // arrives through the same worker as other local file results.
        return match address {
            Address::Share(path) => vec![hit(&path, "", IconRef::Glyph(g::NETWORK), tr("Open"), Act::Url(path.to_string()), 60)],
            _ => vec![],
        };
    }
    let mut v = vec![];
    let comma = smooth_platform::util::decimal_comma();
    // `2027-02-01 - 2026-12-24` would also be a calculation.
    let days = quickadd::sum(q, smooth_core::date::Date::of(st.now));
    if let Some(sum) = days {
        let (title, sub, copy) = match sum {
            quickadd::Sum::Day(d) => (smooth_core::i18n::capital(&smooth_core::i18n::long_date(d)), d.key(), d.key()),
            quickadd::Sum::Days(n) => (smooth_core::i18n::plural(n, "day", "days"), q.to_string(), n.to_string()),
        };
        v.push(hit(&title, &sub, IconRef::Glyph(g::CALENDAR), tr("Result"), Act::Copy(copy), 1000));
    } else if let Some((wall, offset)) = smooth_platform::world::lookup(q, smooth_platform::util::now()) {
        let time = st.clock(smooth_core::date::minutes(wall));
        let sign = if offset < 0 { '-' } else { '+' };
        let sub = format!("{} · UTC{sign}{:02}:{:02}", smooth_core::date::Date::of(wall).key(), offset.abs() / 60, offset.abs() % 60);
        v.push(hit(&time, &sub, IconRef::Glyph(g::CLOCK), tr("Result"), Act::Copy(time.clone()), 1000));
    } else if let Some(x) = calc::eval(q, comma, smooth_platform::util::thousand_points()) {
        let s = calc::show(x, comma);
        v.push(hit(&s, q, IconRef::Glyph(g::CALC), tr("Result"), Act::Copy(s.replace(' ', "")), 1000));
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if let Some(s) = quickadd::timer(q) {
        v.push(hit(&format!("{} {}", tr("Timer"), smooth_core::i18n::exact(s)), "", IconRef::Glyph(g::TIMER), tr("Command"), Act::Timer(s), 990));
    }
    if let Some((name, url)) = search::shortcut(q) {
        v.push(hit(&format!("{}: {}", name, words[1..].join(" ")), "", IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), 950));
    }
    let other = search::other_layout(q);
    let reading = search::Reading::new(q);
    // Typed in the other layout by mistake. What was typed right comes first.
    let mistaken = |name: &str| other.as_deref().filter(|o| o.is_ascii() || !name.is_ascii()).and_then(|o| search::score_exact(o, name)).map(|s| s - 90);
    let score = |name: &str| search::score(q, name).max(mistaken(name));
    let habits = st.habits.lifts_at(q, smooth_platform::util::now());
    let usage = familiar(st);
    let habit = |what: &str| habits.get(what).copied().unwrap_or(0);
    let mut matched = vec![];
    for a in &st.apps {
        let alias = st.cfg.search.aliases.get(&a.id).and_then(|name| score(name));
        let lift = habit(&a.id);
        let own = score(&a.name).max(alias).max(search::learned_program_score(q, &a.target, lift > 0));
        let english = (!a.english.is_empty()).then(|| score(&a.english)).flatten().map(|s| s - 1);
        let direct = own.max(english);
        let via_name = || {
            let r = reading.as_ref()?;
            r.score(&a.name).max(st.cfg.search.aliases.get(&a.id).and_then(|alias| r.score(alias)))
        };
        if let Some(s) = direct.or_else(via_name) {
            // Something already open or pinned is more likely to be meant.
            let known = st.tasks.iter().any(|t| t.id == a.id) as i32 * 25;
            let mut h = app_hit(st, a, s + known + lift + usage.get(a.id.as_str()).copied().unwrap_or(0));
            h.fallback = direct.is_none();
            if english > own {
                h.sub.clone_from(&a.english);
            }
            matched.push(a);
            v.push(h);
        }
    }
    let commands = [
        ("This PC", g::SCREEN, Act::Url(THIS_PC.into())),
        ("Settings", g::SETTINGS, Act::Open(What::Settings(Page::General))),
        ("Lock", g::LOCK, Act::Session(Session::Lock)),
        ("Sleep", g::MOON, Act::Session(Session::Sleep)),
        ("Hibernate", g::HIBERNATE, Act::Session(Session::Hibernate)),
        ("Restart", g::RESTART, Act::Session(Session::Restart)),
        ("Shut down", g::POWER, Act::Session(Session::ShutDown)),
        ("Sign out", g::SIGN_OUT, Act::Session(Session::SignOut)),
        ("Focus", g::FOCUS, Act::Focus),
        ("Stopwatch", g::TIMER, Act::Stopwatch),
        ("Quick settings", g::SETTINGS, Act::Open(What::Quick(Quick::Main))),
        ("Screenshot", g::PICTURE, Act::Url("ms-screenclip:".into())),
        ("Clipboard", g::STASH, Act::Open(What::Clips)),
        ("Colour picker", g::PICKER, Act::ColorPicker),
        ("Task Manager", g::SPEED, Act::Url(smooth_platform::util::system("taskmgr.exe"))),
        ("Run", g::WINDOW, Act::RunDialog),
        ("Show desktop", g::HIDE, Act::ShowDesktop),
        ("Calendar", g::CALENDAR, Act::Open(What::Calendar)),
        ("Weather", g::SUN, Act::Open(What::Weather)),
    ];
    for (name, glyph, act) in commands {
        if name == "Weather" && st.weather.is_none() || name == "Hibernate" && !st.can_hibernate {
            continue;
        }
        // Nobody wants the computer to restart because of a slip in "reset".
        let found = |name: &str| if matches!(act, Act::Session(_)) { search::score_exact(q, name) } else { score(name) };
        if let Some(s) = found(tr(name)).max(found(name)) {
            v.push(hit(tr(name), smooth_core::APP, IconRef::Glyph(glyph), tr("Command"), act, s - 30));
        }
    }
    // Treat Windows as a scope only for system pages and utilities, never for session commands.
    let scoped = q.split_once(char::is_whitespace).filter(|(prefix, _)| prefix.eq_ignore_ascii_case("windows")).map(|(_, rest)| rest.trim()).filter(|rest| !rest.is_empty());
    let scoped_reading = scoped.and_then(search::Reading::new);
    for (name, also, url, glyph) in PAGES {
        // Exactly, and more than letters here and there: there are many of them.
        let extra = if *url == "ms-settings:multitasking" { "Virtual desktops" } else { "" };
        let terms = || [*also, tr(also), extra, tr(extra)].into_iter().filter(|w| !w.is_empty()).flat_map(|w| w.split(", "));
        let aliases = |query: &str, count: usize| terms().filter_map(|w| search::score_exact(query, w)).max().filter(|s| *s > 230 * count as i32).map(|s| s - 25);
        let tool = !url.contains(':');
        let file = tool.then(|| search::program_score(q, url)).flatten();
        let short = scoped.and_then(|rest| search::score_exact(rest, tr(name)).max(search::score_exact(rest, name)).max(aliases(rest, words.len() - 1))).map(|s| s - 10);
        let direct = score(tr(name)).max(score(name)).max(aliases(q, words.len())).max(file).max(short);
        let spoken = || {
            let r = if scoped.is_some() { scoped_reading.as_ref()? } else { reading.as_ref()? };
            page_reading(r, tr(name), terms())
        };
        let Some(s) = direct.or_else(spoken) else { continue };
        // Windows has some of its tools among its apps.
        let same_tool = |a: &&App| a.target.rsplit('\\').next().is_some_and(|f| f.eq_ignore_ascii_case(url)) || a.english.eq_ignore_ascii_case(name) || a.name.eq_ignore_ascii_case(name);
        if tool && matched.iter().any(same_tool) {
            continue;
        }
        let (sub, kind, to) = if tool { (*url, tr("App"), smooth_platform::util::system(url)) } else { (tr("Windows settings"), tr("Settings"), url.to_string()) };
        let mut result = hit(tr(name), sub, IconRef::Glyph(*glyph), kind, Act::Url(to), s - 45 + habit(url));
        result.fallback = direct.is_none();
        v.push(result);
    }
    indexed(st, scoped.unwrap_or(q), &mut v);
    if !st.private_previews(st.monitor) && q.chars().count() >= 2 {
        for w in st.wins.iter().filter(|w| !st.switcher_only || !st.away.contains(&w.hwnd)) {
            let label = st.window_label(st.monitor, w);
            let id = st.owner.get(&w.hwnd).map_or("", String::as_str);
            let app = st.app_name(id);
            let alias = st.cfg.search.aliases.get(id).map_or("", String::as_str);
            // Titles often only name the document. Match the owning app too, but
            // return one result per window and keep the launcher above app matches.
            let names = [label.as_ref(), app.as_str(), alias];
            let direct = names.iter().filter_map(|name| search::score_exact(q, name).max(mistaken(name))).max().filter(|s| *s > 100);
            let spoken = || names.iter().filter_map(|name| reading.as_ref()?.score(name)).max().filter(|s| *s > 100);
            if let Some(s) = direct.or_else(spoken) {
                let mut result = hit(&label, &app, IconRef::App(id.to_string()), tr("Open window"), Act::Window(w.hwnd), s - 70);
                result.fallback = direct.is_none();
                v.push(result);
            }
        }
    }
    if let Some(u) = search::as_url(q) {
        v.push(hit(q, tr("Open in the browser"), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(u), 940));
    }
    let (name, url) = st.cfg.search.web(q);
    let mut web = hit(q, &tr("Search with {}").replace("{}", name), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), 40);
    web.fallback = v.iter().any(|h| h.fallback);
    v.push(web);
    sort(&mut v, st.cfg.search.everything);
    v
}
/// Pronunciations match display text, never a URI, executable or session command.
fn page_reading<'a>(reading: &search::Reading, name: &str, terms: impl Iterator<Item = &'a str>) -> Option<i32> {
    let alias = terms.filter(|word| !word.is_ascii()).filter_map(|word| reading.score(word)).max().map(|s| s - 25);
    reading.score(name).max(alias).filter(|s| *s > 100)
}

/// The name a result is remembered by when it is chosen: apps, tools and pages of the settings. What is typed to find
/// anything else, the web above all, is nobody's business and is not written down.
pub fn habit(h: &Hit) -> Option<&str> {
    if matches!(h.icon, IconRef::File(_) | IconRef::Glyph(g::NETWORK)) && matches!(&h.act, Act::Url(u) if files::address(u).is_some()) {
        return None;
    }
    match &h.act {
        Act::Launch(id) => Some(id),
        Act::Url(u) => PAGES.iter().map(|p| p.2).find(|p| u == p || !p.contains(':') && u.ends_with(p)),
        _ => None,
    }
}
pub fn sort(v: &mut [Hit], keep_file_order: bool) {
    // Stable ties keep the provider's order even after the app index refreshes.
    v.sort_by_key(|h| (h.fallback, std::cmp::Reverse(h.score), if keep_file_order && matches!(h.icon, IconRef::File(_)) { usize::MAX } else { h.title.len() }));
}
/// Files can arrive after the user has moved down the list. Keep Enter on the
/// same target, but let the default first result follow the ranking.
pub fn reselect(results: &[Hit], at: usize, prior: Option<&Hit>) -> usize {
    let Some(hit) = prior.filter(|_| at != 0) else { return 0 };
    let same = |h: &Hit| match (&hit.act, &h.act) {
        (Act::Launch(a), Act::Launch(b)) | (Act::Url(a), Act::Url(b)) => a == b,
        (Act::Window(a), Act::Window(b)) => a == b,
        _ => h.title == hit.title && h.kind == hit.kind && h.icon == hit.icon,
    };
    results.iter().position(same).unwrap_or_else(|| at.min(results.len().saturating_sub(1)))
}
/// Recompute search results after the app list changed, keeping file hits that arrived earlier.
pub fn refresh(st: &State, query: &str, previous: &[Hit]) -> Vec<Hit> {
    match files::address(query) {
        Some(Address::Local(path)) => return previous.iter().filter(|h| matches!(&h.icon, IconRef::File(p) if std::path::Path::new(p) == path.as_ref())).cloned().collect(),
        Some(_) => return results(st, query),
        None => {}
    }
    let mut v = results(st, query);
    if !v.is_empty() {
        v.extend(previous.iter().filter(|h| matches!(h.icon, IconRef::File(_))).cloned());
        sort(&mut v, st.cfg.search.everything);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.apps = ["Notepad", "Notion", "Steam", "Calculator"].iter().map(|n| smooth_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }).collect();
        st
    }
    #[test]
    fn enter_copies_the_world_clock_in_the_selected_format() {
        let mut st = state();
        for (format, expected) in [(smooth_core::config::Clock::H24, "15:30"), (smooth_core::config::Clock::H12, "3:30 PM")] {
            st.cfg.general.clock = format;
            let hits = results(&st, "07:30 utc 转 北京");
            assert_eq!(hits[0].title, expected);
            assert!(hits[0].sub.ends_with("UTC+08:00"));
            assert!(matches!(&hits[0].act, Act::Copy(s) if s == expected));
        }
    }
    #[test]
    fn start_accepts_pinyin_for_aliases_but_prefers_a_literal_match() {
        let mut st = state();
        st.cfg.search.rename("notepad", "Notepad", "微信");
        for q in ["wx", "weixin", "wei xin"] {
            let hits = results(&st, q);
            assert_eq!(habit(&hits[0]), Some("notepad"), "{q}");
        }
        st.apps[1].name = "WX".into();
        let hits = results(&st, "wx");
        assert_eq!(habit(&hits[0]), Some("notion"));
        assert_eq!(hits.iter().filter(|h| habit(h) == Some("notepad")).count(), 1);
    }
    #[test]
    fn start_matches_kana_and_korean_initials_in_app_names_and_aliases() {
        let mut st = state();
        st.apps[1].name = "カレンダー".into();
        st.cfg.search.rename("notepad", "Notepad", "카카오톡");
        for (q, id) in [("かれんだー", "notion"), ("カレン", "notion"), ("ㅋㅋㅇㅌ", "notepad")] {
            assert_eq!(habit(&results(&st, q)[0]), Some(id), "{q}");
        }
        assert!(search::Reading::new("ㅋㅋ").unwrap().score("계산기").is_none());
        assert!(search::Reading::new("C:\\かれんだー").is_none());
    }
    #[test]
    fn gestures_find_touchpad_settings_without_the_windows_index() {
        let st = state();
        for q in ["gesture", "gestures", "three-finger tap", "three finger tap", "Windows gestures"] {
            assert_eq!(habit(&results(&st, q)[0]), Some("ms-settings:devices-touchpad"), "{q}");
        }
    }
    #[test]
    fn windows_clipboard_does_not_replace_smooth_clipboard() {
        let st = state();
        assert!(!st.cfg.search.windows_settings);
        let hits = results(&st, "clipboard");
        assert!(matches!(hits[0].act, Act::Open(What::Clips)));
        assert!(hits.iter().any(|h| habit(h) == Some("ms-settings:clipboard")));
    }
    #[test]
    #[ignore = "uses the installed Windows settings catalog"]
    fn localized_settings_are_opt_in_and_leave_room_for_other_hits() {
        let mut st = state();
        st.windows_settings = smooth_platform::settings::all();
        let name = st.windows_settings.iter().find(|x| !LISTED.iter().any(|y| x.page.trim_start_matches("SettingsPage") == y.1)).unwrap().name.clone();
        let catalog = |h: &&Hit| matches!(&h.act, Act::Jump(app, _) if app == smooth_platform::settings::APP);
        assert_eq!(results(&st, &name).iter().filter(catalog).count(), 0);
        st.cfg.search.windows_settings = true;
        let hits = results(&st, &name);
        assert!(hits.iter().filter(catalog).any(|h| h.title == name));
        assert!(hits.iter().any(|h| h.kind == tr("Web")));
        let mut sample = vec![];
        indexed(&st, &name.chars().next().unwrap().to_string(), &mut sample);
        assert!((1..=4).contains(&sample.len()));
        for q in ["clipboard", "about", "game mode"] {
            let urls: Vec<_> = results(&st, q)
                .into_iter()
                .filter_map(|h| match h.act {
                    Act::Url(u) => Some(u),
                    _ => None,
                })
                .collect();
            assert_eq!(urls.len(), urls.iter().collect::<std::collections::HashSet<_>>().len());
        }
    }
    #[test]
    fn start_finds_documents_by_app_alias_and_title_without_duplicates() {
        let mut st = state();
        st.cfg.search.rename("notepad", "Notepad", "记事本");
        for (hwnd, title) in [(1, "预算"), (2, "Notepad notes")] {
            st.wins.push(smooth_platform::wins::Win { hwnd, title: title.into(), aumid: String::new(), exe: String::new(), pid: 1, topmost: false, minimized: false, monitor: 1 });
            st.owner.insert(hwnd, "notepad".into());
        }
        for query in ["no", "notepad", "记事本", "jsb"] {
            let hits = results(&st, query);
            let windows = hits.iter().filter(|r| matches!(r.act, Act::Window(_))).collect::<Vec<_>>();
            assert_eq!(windows.len(), 2, "{query}");
            assert!(windows.iter().all(|r| r.sub == "Notepad" && habit(r).is_none()));
            assert!(hits.iter().position(|r| habit(r) == Some("notepad")).unwrap() < hits.iter().position(|r| matches!(r.act, Act::Window(_))).unwrap());
        }
        for query in ["预算", "yusuan"] {
            assert!(results(&st, query).iter().any(|r| matches!(r.act, Act::Window(1))));
        }
        assert!(!results(&st, "n").iter().any(|r| matches!(r.act, Act::Window(_))));
    }
    #[test]
    fn only_alt_tab_gets_the_extra_windows_it_requested() {
        let mut st = state();
        st.wins.push(smooth_platform::wins::Win { hwnd: 1, title: "Orchard".into(), aumid: String::new(), exe: String::new(), pid: 1, topmost: false, minimized: false, monitor: 1 });
        st.owner.insert(1, "notepad".into());
        st.away.push(1);
        let shown = |st: &State| results(st, "orchard").iter().any(|r| r.title == "Orchard");
        assert!(shown(&st));
        st.switcher_only = true;
        assert!(!shown(&st));
        assert!(st.previews_on("notepad", 1).is_empty());
        st.away.clear();
        assert!(shown(&st));
        assert_eq!(st.previews_on("notepad", 1).len(), 1);
    }
    #[test]
    fn the_obvious_answer_comes_first() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        assert_eq!(first("notep"), "Notepad");
        assert_eq!(first("2+2*3"), "8");
        assert_eq!(first("100-10-20+5"), "75");
        assert!(matches!(&results(&st, "2024-2-010")[0].act, Act::Copy(n) if n == "2012"));
        assert!(matches!(&results(&st, "2024-02-28 + 2")[0].act, Act::Copy(day) if day == "2024-03-01"));
        assert_eq!(first("timer 10"), "Timer 10m");
        assert_eq!(first("таймер 10"), "Timer 10m");
        assert_eq!(first("таймер 1ч 30м"), "Timer 1h 30m");
        assert_eq!(first("yt lofi beats"), "YouTube: lofi beats");
        assert_eq!(first("rust-lang.org"), "rust-lang.org");
        assert!(matches!(&results(&st, "[::1]:3000/app")[0].act, Act::Url(u) if u == "http://[::1]:3000/app"));
        assert_eq!(first("shut"), "Shut down");
        assert_eq!(first("how tall is the eiffel tower"), "how tall is the eiffel tower");
        assert!(results(&st, "  ").is_empty());
    }
    #[test]
    fn an_app_hidden_from_the_bar_can_be_pinned_there_again() {
        let mut st = state();
        st.cfg.bar.pins = Some(vec!["notion".into()]);
        let bar = |st: &State| with_app(st, "notion")[1].last().map(|a| a.1);
        assert_eq!(bar(&st), Some("Unpin from the bar"));
        st.cfg.bar.hidden_apps.push("notion".into());
        assert_eq!(bar(&st), Some("Pin to the bar"));
        assert_eq!(with_app(&st, "notion")[1][0].1, "Unpin from Start", "there it still is");
    }
    #[test]
    fn a_slip_finds_an_app_but_ends_no_session() {
        let st = state();
        assert_eq!(results(&st, "claculator")[0].title, "Calculator");
        for q in ["reset", "shot down", "sleap"] {
            assert!(!results(&st, q).iter().any(|h| matches!(h.act, Act::Session(_))), "{q}");
        }
        assert!(matches!(results(&st, "restart")[0].act, Act::Session(Session::Restart)));
    }
    #[test]
    fn transliteration_follows_direct_hits_and_stays_in_app_names() {
        let mut st = state();
        st.apps[0].name = "Kilo".into();
        st.apps[1].name = "Километры".into();
        st.apps[2].target = r"C:\Tools\kilo.exe".into();
        let hits = results(&st, "кило");
        assert_eq!((&*hits[0].title, &*hits[1].title), ("Километры", "Kilo"));
        assert!(matches!(&hits[1].act, Act::Launch(id) if id=="notepad"));
        assert!(!hits.iter().any(|h| h.title == "Steam"));
        assert_eq!(results(&st, "лшдщ")[0].title, "Kilo");
        st.apps[0].name = "Notes".into();
        st.apps[2].target.clear();
        assert_eq!(results(&st, "kilo")[0].title, "Километры");
        assert!(!results(&st, "рестарт").iter().any(|h| matches!(h.act, Act::Session(_))));
    }
    #[test]
    fn the_wrong_layout_finds_the_same() {
        let mut st = state();
        (st.apps[0].name, st.apps[1].name) = ("Discord".into(), "Блокнот".into());
        for (typed, found) in [("вшысщкв", "Discord"), (",kjryjn", "Блокнот"), ("ыщгтв", "Sound")] {
            assert_eq!(results(&st, typed)[0].title, found);
        }
        assert!(!results(&st, "куыефке").iter().any(|h| matches!(h.act, Act::Session(_))), "that is restart");
        st.apps[2].name = "вшысщкв".into();
        assert_eq!(results(&st, "вшысщкв")[0].title, "вшысщкв");
    }
    #[test]
    fn a_hit_uses_the_matched_app_for_its_name_and_actions() {
        let st = state();
        let app = App { id: "notes".into(), name: "Notes".into(), target: r"C:\Notes\notes.exe".into(), remove: Remove::Entry(Default::default()), ..Default::default() };
        let h = app_hit(&st, &app, 100);
        assert_eq!(h.title, app.name);
        assert!(h.more.iter().any(|m| matches!(&m.2, Act::Reveal(path) if path == &app.target)));
        assert!(h.more.iter().any(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == &app.id)));
    }
    #[test]
    fn recent_use_breaks_ties_but_not_an_exact_match_or_explicit_choice() {
        let mut st = state();
        let today = st.today();
        let first = |st: &State, q| results(st, q)[0].title.clone();
        st.screen.add(today.add(-14), "notepad", 86_400);
        st.screen.add(today.add(1), "notepad", 86_400);
        assert_eq!(first(&st, "not"), "Notion");
        st.screen.add(today.add(-13), "notepad", 3600);
        assert_eq!(familiar(&st)["notepad"], 29);
        assert_eq!(first(&st, "not"), "Notepad");
        st.screen.add(today, "notepad", 86_400 * 5);
        assert_eq!(familiar(&st)["notepad"], 55);
        assert_eq!(first(&st, "notion"), "Notion");
        st.habits.learn("not", "notion", smooth_platform::util::now());
        assert_eq!(first(&st, "not"), "Notion");
    }
    #[test]
    fn launcher_usage_resolves_a_unique_name_or_target_only() {
        let mut st = state();
        let path = r"D:\Games\Notepad\bin\client.exe";
        st.screen.add(st.today(), path, 60);
        assert_eq!(familiar(&st)["notepad"], 5);
        st.apps.push(App { id: "another".into(), name: "Notepad".into(), ..Default::default() });
        assert!(!familiar(&st).contains_key("notepad"));
        st.apps[1].target = path.to_lowercase();
        assert_eq!(familiar(&st)["notion"], 5);
        assert!(!familiar(&st).contains_key("notepad"));
        st.apps[1].shared = true;
        assert!(!familiar(&st).contains_key("notion"));
        st.apps[0].id = path.into();
        assert_eq!(familiar(&st)[path], 5);
    }
    #[test]
    fn what_was_chosen_before_comes_first() {
        let mut st = state();
        let first = |st: &State, q: &str| results(st, q)[0].title.clone();
        assert_eq!(first(&st, "not"), "Notion");
        let chosen = results(&st, "not").into_iter().find(|h| h.title == "Notepad").unwrap();
        st.habits.learn("not", habit(&chosen).unwrap(), smooth_platform::util::now());
        assert_eq!((first(&st, "not"), first(&st, "no"), first(&st, "noti")), ("Notepad".into(), "Notepad".into(), "Notion".into()));
        assert!(results(&st, "zzzz").iter().all(|h| habit(h).is_none()), "the web is not remembered");
    }
    #[test]
    fn a_localized_program_can_be_found_by_its_learned_initial() {
        let mut st = state();
        let now = smooth_platform::util::now();
        st.apps.push(App { id: "terminal".into(), name: "命令提示符".into(), target: r"C:\Windows\System32\cmd.exe".into(), ..Default::default() });
        let first = |st: &State| results(st, "c")[0].title.clone();
        assert_eq!(first(&st), "Calculator");
        st.habits.learn("cmd", "terminal", now - 365 * 86400);
        assert_eq!(first(&st), "Calculator");
        st.habits.learn("cmd", "terminal", now);
        assert_eq!(first(&st), "命令提示符");
        assert_eq!(results(&st, "calc")[0].title, "Calculator");
        st.apps[4].target = "conhost.exe".into();
        assert_eq!(first(&st), "Calculator");
    }
    #[test]
    fn settings_readings_match_the_page_or_a_translated_keyword() {
        for q in ["xianshi", "xs", "fbl", "shua xin lv"] {
            let reading = search::Reading::new(q).unwrap();
            assert!(page_reading(&reading, "显示", ["分辨率", "缩放", "刷新率"].into_iter()).is_some(), "{q}");
        }
        assert!(page_reading(&search::Reading::new("guanji").unwrap(), "显示", ["分辨率"].into_iter()).is_none());
    }
    #[test]
    fn settings_answer_to_what_people_call_them() {
        let st = state();
        for (q, name) in [
            ("dark mode", "Colours"),
            ("core isolation", "Core isolation"),
            ("Memory Integrity", "Core isolation"),
            ("Windows clipboard", "Clipboard settings"),
            ("clipboard history", "Clipboard settings"),
            ("snap windows", "Multitasking"),
            ("virtual desktops", "Multitasking"),
            ("Windows virtual desktops", "Multitasking"),
            ("game mode", "Game Mode"),
            ("resolution", "Display"),
            ("add or remove", "Installed apps"),
            ("bitlocker", "Device encryption"),
            ("environment var", "Advanced system settings"),
            ("restore point", "Create a restore point"),
            ("Windows  restore point", "Create a restore point"),
            ("windows recovery", "Recovery"),
            ("Windows Update", "Windows Update"),
            ("WINDOWS reset this PC", "Recovery"),
            ("time zone", "Date and time"),
        ] {
            let hits = results(&st, q);
            // The web shortcut echoes the query, even when it exactly names a settings page.
            let target = PAGES.iter().find(|page| page.0 == name).unwrap().2;
            assert_eq!(habit(&hits[0]), Some(target), "{q}");
            assert_eq!(hits.iter().filter(|h| habit(h) == Some(target)).count(), 1, "{q}");
        }
        assert!(!results(&st, "rkm").iter().any(|h| h.title == "Colours"), "letters here and there are not enough");
    }
    #[test]
    fn a_program_is_found_by_its_file() {
        let mut st = state();
        for (id, name, target) in [("git", "Git CMD", r"C:\Git\git-cmd.exe"), ("cmd", "Eingabeaufforderung", r"C:\Windows\System32\cmd.exe"), ("chat", "Chat", r"C:\Chat\Update.exe")] {
            st.apps.push(App { id: id.into(), name: name.into(), target: target.into(), ..Default::default() });
        }
        for (q, name) in [("cmd", "Eingabeaufforderung"), ("CMD.exe", "Eingabeaufforderung"), ("git cmd", "Git CMD"), ("devmgmt.msc", "Device Manager"), ("diskmgmt", "Disk Management")] {
            assert_eq!(results(&st, q)[0].title, name, "{q}");
        }
        assert!(!results(&st, "update").iter().any(|h| h.title == "Chat"));
    }
    #[test]
    fn english_search_explains_localized_hits_without_swallowing_tools() {
        let mut st = state();
        st.apps[3].name = "计算器".into();
        st.apps[3].english = "Calculator".into();
        st.apps.push(App { id: "control".into(), name: "控制面板".into(), english: "Control Panel".into(), ..Default::default() });
        for (query, title, sub) in [("calculator", "计算器", "Calculator"), ("计算", "计算器", ""), ("control panel", "控制面板", "Control Panel")] {
            let hits = results(&st, query);
            assert_eq!((hits[0].title.as_str(), hits[0].sub.as_str()), (title, sub));
        }
        assert_eq!(results(&st, "control panel").iter().filter(|h| h.kind == "App").count(), 1);
        assert!(results(&st, "control.exe").iter().any(|h| h.title == "Control Panel"));
    }
    #[test]
    fn tools_of_windows_are_found_once() {
        let mut st = state();
        let hits = |st: &State| results(st, "device man").into_iter().filter(|h| h.title.starts_with("Device")).collect::<Vec<_>>();
        let found = hits(&st);
        assert!(matches!(&found[..], [Hit { act: Act::Url(u), .. }] if u.to_lowercase().ends_with(r"\system32\devmgmt.msc")), "by its full path");
        assert_eq!(habit(&found[0]), Some("devmgmt.msc"));
        // Some have it in their Start menu.
        (st.apps[0].name, st.apps[0].target) = ("Device Manager".into(), r"C:\Windows\system32\devmgmt.msc".into());
        assert!(matches!(&hits(&st)[..], [Hit { act: Act::Launch(_), .. }]));
    }
    #[test]
    fn what_win_x_offers_is_found_by_its_name() {
        let st = state();
        for name in [
            "Installed apps",
            "Power options",
            "Event Viewer",
            "About this PC",
            "Device Manager",
            "Network connections",
            "Disk Management",
            "Computer Management",
            "Services",
            "Task Manager",
            "Run",
            "Show desktop",
        ] {
            assert_eq!(results(&st, name)[0].title, name);
        }
    }
    #[test]
    fn hibernate_is_found_only_while_windows_has_it() {
        let mut st = state();
        let found = |st: &State| results(st, "hiber").iter().any(|h| matches!(h.act, Act::Session(Session::Hibernate)));
        assert!(!found(&st));
        st.can_hibernate = true;
        assert!(found(&st));
    }
    #[test]
    fn pinning_from_the_results_can_be_taken_back() {
        let mut st = state();
        st.results = results(&st, "notep");
        let can = |st: &State, on: bool| st.results[0].more.iter().any(|m| matches!(&m.2, Act::StartPin(id, x) if id == "notepad" && *x == on));
        assert!(can(&st, true) && !can(&st, false));
        st.cfg.bar.pins = Some(vec!["notepad".into()]);
        pins_changed(&mut st);
        assert!(st.start_pins().contains("notepad") && can(&st, false));
        st.cfg.search.bar_pins = false;
        pins_changed(&mut st);
        assert!(!st.start_pins().contains("notepad") && can(&st, true));
        assert_eq!(st.pins(), ["notepad"]);
        st.cfg.bar.start_pins = Some(smooth_core::start::StartPins::from_bar(&["notepad".into()]));
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
        let pins = st.cfg.bar.start_pins.as_mut().unwrap();
        use smooth_core::start::Tile;
        pins.set_pin("notion", true);
        pins.group(&Tile::App("notepad".into()), &Tile::App("notion".into()), "Tools");
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
        st.cfg.bar.start_pins.as_mut().unwrap().set_pin("notepad", false);
        pins_changed(&mut st);
        assert!(can(&st, true) && !can(&st, false));
        assert!(st.results.iter().filter(|h| !matches!(h.act, Act::Launch(_))).all(|h| h.more.is_empty()));
    }
    #[test]
    fn an_app_can_be_found_and_removed() {
        let mut st = state();
        let what = |st: &State, id: &str| with_app(st, id).concat().iter().map(|m| m.1).collect::<Vec<_>>();
        let (at, off) = ("Open file location", "Uninstall…");
        assert!(![at, off].iter().any(|t| what(&st, "notepad").contains(t)));
        (st.apps[0].target, st.apps[0].remove) = (r"C:\Notes\n.exe".into(), Remove::Entry(Default::default()));
        assert!([at, off].iter().all(|t| what(&st, "notepad").contains(t)));
        // Nothing goes without a question.
        assert!(with_app(&st, "notepad")[2].iter().all(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == "notepad")));
        (st.apps[1].id, st.apps[1].place) = ("Notion_x!App".into(), r"C:\Apps\Notion".into());
        assert!([at, "App settings"].iter().all(|t| what(&st, "Notion_x!App").contains(t)));
        assert!(what(&st, r"D:\tool.exe").contains(&at));
    }
    /// Reads the sources, so that no text of the interface is forgotten.
    #[test]
    fn everything_has_a_translation() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                if f.path().is_dir() {
                    walk(&f.path(), out);
                } else if f.path().extension().is_some_and(|e| e == "rs") {
                    let s = std::fs::read_to_string(f.path()).unwrap();
                    out.extend(s.split("tr(\"").skip(1).filter_map(|t| Some(t[..t.find("\")")?].to_string())));
                }
            }
        }
        let mut all: Vec<String> = PAGES.iter().flat_map(|p| [p.0, p.1]).filter(|t| !t.is_empty()).map(String::from).collect();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        all.retain(|t| !t.contains("\").skip"));
        assert!(all.len() > 300);
        let missing: Vec<_> = all.iter().filter(|t| !smooth_core::i18n::known(t)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn the_web_is_always_an_option() {
        assert!(results(&state(), "zzzz").iter().any(|h| matches!(&h.act, Act::Url(u) if u.contains("zzzz"))));
    }
    #[test]
    fn everything_order_survives_app_refresh_and_different_name_lengths() {
        let mut st = state();
        st.cfg.search.everything = true;
        let files = ["quarterly report.txt", "a.txt"].map(|name| file_hit(&smooth_platform::files::Hit { name: name.into(), path: format!(r"C:\{name}"), folder: false }));
        let mut hits = refresh(&st, "notep", &files);
        let names = |v: &[Hit]| v.iter().filter(|h| matches!(h.icon, IconRef::File(_))).map(|h| h.title.clone()).collect::<Vec<_>>();
        assert_eq!(names(&hits), ["quarterly report.txt", "a.txt"]);
        sort(&mut hits, false);
        assert_eq!(names(&hits), ["a.txt", "quarterly report.txt"]);
    }
    #[test]
    fn launcher_links_keep_the_shortcut_and_skip_program_only_actions() {
        let mut st = state();
        let id = r"D:\Games!\Fortnite.URL";
        st.apps.push(App { id: id.into(), name: "Fortnite".into(), ..Default::default() });
        let hits = results(&st, "fortnite");
        let first = &hits[0];
        assert!(matches!(&first.act, Act::Launch(path) if path == id));
        assert!(matches!(&first.icon, IconRef::App(path) if path == id));
        assert!(first.more.iter().any(|m| matches!(&m.2, Act::Reveal(path) if path == id)));
        assert!(!first.more.iter().any(|m| matches!(m.2, Act::Admin(_) | Act::Url(_))));
    }
    #[test]
    fn start_only_offers_elevation_for_executable_file_results() {
        for (path, folder, admin) in [(r"C:\A B\app.EXE", false, true), (r"\\server\share\app.exe", false, false), (r"C:\app.exe", true, false), (r"C:\app.exe.txt", false, false)] {
            let hit = file_hit(&files::Hit { path: path.into(), name: "app".into(), folder });
            assert_eq!(hit.more.iter().any(|m| matches!(&m.2, Act::Admin(p) if p == path)), admin);
            assert!(matches!(hit.act, Act::Url(p) if p == path));
            assert!(hit.more.iter().any(|m| matches!(&m.2, Act::Copy(p) if p == path)));
        }
    }
    #[test]
    fn exact_paths_skip_web_and_index_and_survive_an_app_refresh() {
        let mut st = state();
        st.cfg.search.files = false;
        let dir = std::env::current_dir().unwrap();
        for path in [dir.clone(), dir.join("Cargo.toml")] {
            let query = format!(" \"{}\" ", path.display());
            assert!(results(&st, &query).is_empty());
            let Some(Address::Local(local)) = files::address(&query) else { panic!() };
            let found = files::by_path(&local).unwrap();
            assert_eq!(found.folder, path == dir);
            let refreshed = refresh(&st, &query, &[file_hit(&found)]);
            assert!(matches!(&refreshed[0].act, Act::Url(url) if url == &found.path));
            assert!(habit(&refreshed[0]).is_none());
            assert!(refresh(&st, r"C:\a missing folder", &refreshed).is_empty());
        }
        for q in [r"C:\a missing folder", r#""C:\quoted but unfinished"#, r"\\server", r"\\.\pipe\example", r"\\?\GLOBALROOT"] {
            assert!(results(&st, q).is_empty());
        }
        let remote = r"\\server\share\control.exe";
        let v = results(&st, remote);
        assert_eq!(v.len(), 1);
        assert!(matches!(v[0].icon, IconRef::Glyph(g::NETWORK)));
        assert!(matches!(&v[0].act, Act::Url(url) if url == remote));
        assert!(habit(&v[0]).is_none());
        assert!(files::address("https://example.com").is_none());
        assert!(!results(&st, "https://example.com").is_empty());
    }
    #[test]
    fn start_resolves_directory_abbreviations_without_a_web_fallback() {
        let mut st = state();
        st.cfg.search.files = false;
        for (query, name, suffix) in [(r#""%temp%""#, "TEMP", ""), (r"%AppData%\A B", "APPDATA", "A B"), ("~", "USERPROFILE", ""), ("~/Downloads", "USERPROFILE", "Downloads")] {
            let Some(Address::Local(path)) = files::address(query) else { panic!("{query}") };
            let base = std::path::PathBuf::from(std::env::var_os(name).unwrap());
            assert_eq!(path.as_ref(), base.join(suffix));
            assert!(results(&st, query).is_empty());
            let file = files::Hit { name: "dir".into(), path: path.to_string_lossy().into_owned(), folder: true };
            assert_eq!(refresh(&st, query, &[file_hit(&file)]).len(), 1);
        }
        for query in ["%user", "%PATH%", "%SOME_KEY%\\x", "%TEMP%x", "\"%TEMP%"] {
            assert_eq!(files::address(query), Some(Address::Incomplete));
            assert!(results(&st, query).is_empty());
        }
        assert_eq!(files::address("~song"), None);
    }
    #[test]
    fn refresh_drops_uninstalled_apps_and_keeps_files() {
        let mut st = state();
        let mut prev = results(&st, "notep");
        prev.push(file_hit(&smooth_platform::files::Hit { name: "notes.txt".into(), path: r"C:\notes.txt".into(), folder: false }));
        st.apps.retain(|a| a.id != "notepad");
        let after = refresh(&st, "notep", &prev);
        assert!(!after.iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "notepad")));
        assert!(after.iter().any(|h| matches!(&h.icon, IconRef::File(p) if p == r"C:\notes.txt")));
    }
}
