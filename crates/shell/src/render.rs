//! Draws any view into a file, without touching the screen: `smooth --render home out.png`.
//! Used to look at the interface while working on it, and for the pictures in the docs.
use crate::state::*;
use crate::ui::*;
use crate::{layout, views};
use smooth_compose::{Bitmap, Gfx, Painter};
use smooth_core::agents::{Agent, Phase};
use smooth_core::bluetooth::DeviceKind;
use smooth_core::color::{rgb, Color, Contrast};
use smooth_core::config::{Agents, AppsAs, AtRest, Backing, Config, Engine, Island, Layout, Several, StartButton, StartSize};
use smooth_core::date::{minutes, Date};
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Day, Hour, Sky, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::Event;
use smooth_core::release::{Note, Release, Version};
use smooth_core::removal::{Entry, Remove};
use smooth_core::stash::{Picture, Sort, StashKind};
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::tasks::{Aside, Task};
use smooth_core::usage::{Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;

/// `what out.png [light] [contrast] [12h] [en|pl|ru|…] [scale=1.5] [screen=1366x768] [scroll=300] [set=status.seconds=true] [wall=picture.jpg] [accent=#rrggbb]`
/// With an accent the picture is used as it is, so that several views can be put back into one scene.
/// Use `qr=picture.png` with shot or clips-picture to render a real local scan.
/// Use `ics=calendar.ics day=YYYY-MM-DD` to preview a local calendar without subscribing.
/// Use `batteryhub=<JSON array>` to render a BatteryHub snapshot without starting the reader.
/// Use `hover-status` on a bar to include the Quick settings highlight.
/// Use `kept=60` to set the physical pixels still occupied by Explorer at the bar edge.
pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let has = |f: &str| args.iter().any(|a| a == f);
        let val = |f: &str| args.iter().find_map(|a| a.strip_prefix(f)?.strip_prefix('='));
        smooth_core::i18n::set_language(args.iter().find(|a| smooth_core::i18n::find(a).is_some()).map_or("en", |a| a.as_str()));
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(smooth_core::i18n::tag());
        let scale: f32 = val("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let screen = val("screen").and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((1920.0, 1080.0));
        crate::icons::LIGHT.store(has("light"), std::sync::atomic::Ordering::Relaxed);
        let scroll: f32 = val("scroll").and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let mut st = demo(!has("light"), val("wall"), val("accent").and_then(Color::parse));
        st.settings_group = val("group").and_then(|s| s.parse().ok()).unwrap_or(0);
        st.hide_user = has("hide-user");
        st.keep_taskbar = has("keep-taskbar");
        if let Some(b) = &mut st.battery {
            if let Some(level) = val("charge").and_then(|s| s.parse::<u8>().ok()) {
                b.percent = level.min(100);
            }
            b.charging = has("charging");
            b.plugged = b.charging || has("plugged");
            if b.plugged {
                b.minutes = None;
            }
        }
        if let Some(text) = val("todo-text") {
            st.tab = Tab::Todo;
            st.todos[0].text = text.into();
            if has("read-todo") || has("edit-todo") {
                st.read_todo(Some(0));
                st.edit_todo(has("edit-todo"));
            }
        }
        st.cleartype = val("cleartype").map_or_else(os::util::cleartype, |v| v == "on");
        if has("12h") {
            st.cfg.general.clock = smooth_core::config::Clock::H12;
        }
        for change in args.iter().filter_map(|a| a.strip_prefix("set=")) {
            match st.cfg.with(change) {
                Some(c) => st.cfg = c,
                None => eprintln!("no such setting: {change}"),
            }
        }
        if let Some(id) = val("edit-limit") {
            st.edit_limit = Some(id.into());
            st.drafts.insert(Field::LimitOpen, TextBox::new(st.cfg.ai.open.get(id).map_or("", String::as_str)));
        }
        for (d, t) in st.stats.disks.iter_mut().zip(args.iter().filter_map(|a| a.strip_prefix("celsius=")?.parse::<i16>().ok())) {
            d.heat = Some(std::sync::Arc::new(os::stats::DriveHeat { celsius: t, warning: None, critical: None, sensors: vec![(0, t)] }));
        }
        if let Some(pixels) = val("kept").and_then(|s| s.parse().ok()) {
            st.kept.insert(1, layout::Measured { edge: st.cfg.bar.edge, pixels, scale });
        }
        if has("performance") {
            st.stats.performance = os::stats::performance();
        }
        if let Some((down, up)) = val("link").and_then(|v| v.split_once(',')) {
            st.stats.link_bps = down.parse().ok().zip(up.parse().ok()).map(|(rx, tx)| [rx, tx]);
        }
        if let Some(data) = val("batteryhub") {
            st.cfg.tools.battery_hub = "batteryhub-json.exe".into();
            st.hub.finish(smooth_core::bluetooth::receivers(data.as_bytes(), os::util::now()).ok_or("Could not read device batteries"));
        }
        if st.cfg.ai.gemini {
            let now = os::util::now();
            let window = |used, left, length| Window { seen: now - 120, label: String::new(), used, resets_at: now + left, length };
            st.accounts.push(Plan {
                id: "gemini:example".into(),
                name: "Gemini".into(),
                maker: "Gemini".into(),
                windows: vec![window(25., 4300, 18000), window(60., 259200, 604800)],
                seen: now - 120,
                ..Default::default()
            });
        }
        if has("contrast") {
            // Two that come with Windows: Desert and Night sky.
            let [window, text, highlight, highlight_text, link] =
                if has("light") { [0xfffaef, 0x3d3d3d, 0x903909, 0xfff5e3, 0x1c5e75] } else { [0x000000, 0xffffff, 0xd6b4fd, 0x2b2b2b, 0x8080ff] }.map(rgb);
            st.contrast = Some(Contrast { window, text, highlight, highlight_text, link });
        }
        st.colour();
        st.sync_accent();
        if !st.cfg.status.names_keyboard(&[1, 2]) {
            st.keyboard = Default::default();
        }
        gfx.shared.set_family(&st.cfg.look.font);
        let name = args.first().map_or("bar", |s| s.as_str());
        if let Some(path) = val("ics") {
            let invalid = windows::Win32::Foundation::E_INVALIDARG;
            let text = std::fs::read_to_string(path).map_err(|_| invalid)?;
            if !smooth_core::ics::whole(&text) {
                return Err(invalid.into());
            }
            if let Some(date) = val("day") {
                st.day = Date::parse(date).filter(|d| (1..=9999).contains(&d.y) && d.key() == date).ok_or(invalid)?;
            }
            st.own.clear();
            st.cfg.feeds.calendars = vec![path.into()];
            st.calendar_status = vec![crate::jobs::CalendarStatus::Current];
            st.events = smooth_core::ics::events(&text, Date::new(st.day.y, 1, 1).add(-7), Date::new(st.day.y + 1, 1, 1).add(7), &os::util::to_local);
            for event in &mut st.events {
                event.calendar = Some(0);
            }
        }
        if has("ring") {
            st.cfg.home.ring = true;
        }
        if let Some(duration) = val("duration") {
            st.field = Some(Field::Timer);
            st.drafts.insert(Field::Timer, TextBox::new(duration));
        }
        if name == "menu-fonts" {
            st.fonts = gfx.shared.families();
            st.field = Some(Field::Font);
            st.drafts.insert(Field::Font, TextBox::new(val("query").unwrap_or("")));
        }
        if name == "layers" {
            let dir = std::path::PathBuf::from(args.get(1).map_or(".", |s| s.as_str()));
            let names: Vec<_> = args[2.min(args.len())..].iter().filter(|a| *a != "light" && smooth_core::i18n::find(a).is_none() && !a.contains('=')).collect();
            // Sharp enough to be seen from up close.
            crate::icons::SIZE.store(256, std::sync::atomic::Ordering::Relaxed);
            let picture = |f: &str| val(f).and_then(|p| os::image::load(p, 512).ok()).map(|p| Bitmap::new(p.w, p.h, p.bgra));
            let mut icons = std::collections::HashMap::from([("Notes".to_string(), picture("icon"))]);
            icons.insert(format!("{}{}", crate::icons::FACE, val("face").unwrap_or("")), picture("face"));
            let staged = || {
                let mut st = demo(!has("light"), None, val("accent").and_then(Color::parse));
                st.notes[0].face = val("face").map(|f| smooth_core::toast::Face { path: f.into(), round: true });
                if let Some(p) = val("cover").and_then(|p| os::image::load(p, 640).ok()) {
                    let tint = smooth_core::color::accent(&p.rgba());
                    st.cover = Some((Arc::new(p.clone()), Bitmap::new(p.w, p.h, p.bgra), tint));
                }
                st
            };
            return layers(&gfx, staged, icons, &dir, &names, scale);
        }
        let Some(mut list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            std::process::exit(2);
        };
        if let (Some(What::Tip(t)), Some(text)) = (list.first_mut(), val("query").filter(|_| name == "tip")) {
            *t = text.into();
        }
        if let Some(order) = val("picks").filter(|_| matches!(name, "clips" | "clips-pictures" | "home")) {
            let ids = if name == "home" { st.stash.items.iter().map(|i| i.id).collect() } else { st.clips.clone() };
            for n in order.split(',').filter_map(|s| s.parse::<usize>().ok()) {
                if let Some(&id) = ids.get(n) {
                    st.picks.choose(&ids, id, false);
                }
            }
        }
        if let Some(message) = val("query").filter(|_| name == "sessions") {
            let now = os::util::now();
            let event = smooth_core::agents::SessionEvent {
                agent: "Codex".into(),
                session_id: "12345678-abcd-4321-9a10-1234567890ab".into(),
                project: "docs".into(),
                status: Phase::Failed,
                timestamp: Some(now),
                message: message.into(),
                window_pid: None,
                window_handle: None,
                harness: String::new(),
            };
            st.apps.push(os::apps::App { id: "OpenAI.Codex_2p2nqsd0c76g0!App".into(), name: "Codex".into(), ..Default::default() });
            st.sessions.update(event, Agents::All, now);
        }
        if name == "clips-emoji" {
            st.drafts.insert(Field::Emoji, TextBox::new(val("query").unwrap_or_default()));
            st.emoji.group = val("group").and_then(|v| v.parse().ok()).filter(|&i| i < smooth_core::emoji::GROUPS.len()).unwrap_or(0);
            st.find_emoji();
        }
        if name.starts_with("pill-music") {
            if let Some(v) = val("volume").and_then(|n| n.parse::<u8>().ok()) {
                st.cfg.pill.player_wheel = true;
                let now = Instant::now();
                st.turn_player(1, 60, now);
                st.confirm_player(now, Some(f32::from(v.min(100)) / 100.));
            }
        }
        if matches!(name, "pill-volume" | "pill-light") && has("quiet") {
            quiet(&mut st);
        }
        if matches!(name, "search" | "start" | "pill-volume" | "pill-light") {
            let until = Instant::now() + Duration::from_secs(60);
            if let Some(v) = val("volume").filter(|_| name != "pill-light").and_then(|n| n.parse::<u8>().ok()) {
                st.sound.volume = f32::from(v.min(100)) / 100.;
                st.sound.muted = has("muted");
                st.volume_until = Some(until);
            }
            if let Some(v) = val("brightness").filter(|_| name != "pill-volume").and_then(|n| n.parse::<u8>().ok()) {
                st.light = Some((f32::from(v.min(100)) / 100., until));
            }
        }
        if name == "run" {
            if let Some(value) = val("query") {
                st.drafts.insert(Field::Run, TextBox::new(value));
            }
            if let Some(value) = val("recent") {
                st.run_history.remember(0, value.into());
                if has("recall") {
                    if let Some(line) = st.run_history.recall(val("query").unwrap_or_default(), true) {
                        st.drafts.insert(Field::Run, TextBox::new(&line));
                    }
                }
            }
        }
        if let Some(q) = val("query").filter(|_| name == "find") {
            st.drafts.insert(Field::Find, TextBox::new(q));
        }
        if let Some(q) = val("query").filter(|_| name == "search") {
            st.drafts.insert(Field::Search, TextBox::new(q));
            st.results = crate::search::results(&st, q);
            if let Some(os::files::Address::Local(path)) = os::files::address(q) {
                st.results.extend(os::files::by_path(&path).iter().map(crate::search::file_hit));
            }
            st.selected = val("index").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(st.results.len().saturating_sub(1));
        }
        if let Some(path) = val("qr").filter(|_| matches!(name, "shot" | "clips-picture")) {
            st.qr = Some(QrScan { source: st.shot.map_or(0, |s| s.id), turn: 1, result: Some(crate::jobs::scan_file(path)), copied: None });
            st.field = None;
        }
        // The pill is as wide as before somebody pointed at it.
        if let Some(k) = st.keys.take() {
            let ctx = Ctx { apps: 0, monitor: k.monitor, w: 1920.0, h: 1080.0 };
            st.keys = Some(Keys { width: views::bar::size(&st, &gfx.shared, ctx, Island::Pill).0, ..k });
        }
        let out = args.get(1).cloned().unwrap_or("out.png".into());
        // The first pass finds out which pictures are needed.
        for _ in 0..2 {
            gfx.shared.cut();
            let (w, h, px) = paint(&gfx, &st, &list, screen, scale, scroll, has("hover-status"))?;
            let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
            for k in wanted {
                let i = crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra));
                st.icons.borrow_mut().insert(k, i);
            }
            os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
        }
        for s in gfx.shared.cut() {
            eprintln!("does not fit: {s}");
        }
        Ok(())
    }
}

/// Words made up for the picture.
fn sing(st: &mut State) {
    let words = ["Lamps along the harbour", "Swaying in the rain", "", "Somebody is humming", "Waiting for a train", "All the windows glowing", "Someone waves goodbye"];
    st.lyrics = Some(words.iter().enumerate().map(|(i, w)| smooth_core::lyrics::Line { at: 70.0 + 6.0 * i as f64, text: w.to_string() }).collect());
    st.cfg.pill.lyrics = true;
    if let Some(t) = &mut st.track {
        t.position = 89.0;
    }
}
/// What a timer says at its end.
fn over(st: &State) -> Toast {
    let note = os::notify::Note { app: smooth_core::APP.into(), aumid: String::new(), title: tr("Time is up").into(), body: smooth_core::i18n::exact(600), source: None, ..st.notes[0].clone() };
    Toast::new(note, Instant::now() + Duration::from_secs(60), To::Timer(false, None))
}

/// Some of the apps on the bar in a folder.
fn folder(st: &mut State) {
    let apps = [1, 2, 3, 4].map(|i| st.taskbar_pins[i].clone()).to_vec();
    st.cfg.bar.folders = vec![smooth_core::start::Folder { id: 1, name: tr("Apps").into(), apps }];
}
fn pick(st: &mut State, name: &str) -> Option<Vec<What>> {
    let page = |s: &str| Page::ALL.into_iter().find(|p| format!("{p:?}").to_lowercase() == s);
    let island = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}").to_lowercase() == s);
    Some(vec![match name {
        "bar" => return Some(vec![]),
        "bar-dnd" => {
            quiet(st);
            st.cfg.alerts.do_not_disturb = true;
            st.cfg.pill.at_rest = AtRest::Greeting;
            return Some(vec![]);
        }
        "bar-screen-reserved" => {
            quiet(st);
            st.cfg.pill.at_rest = AtRest::Dot;
            st.cfg.pill.reserve_width = true;
            st.cfg.bar.move_to(Island::Pill, smooth_core::config::Zone::Right, st.cfg.bar.right.last().copied());
            st.cfg.bar.on_screen(&st.displays[0].key, |s| s.edge = Some(smooth_core::config::Edge::Top));
            return Some(vec![]);
        }
        "settings-bar-hidden-screen" => {
            let key = st.displays[1].key.clone();
            st.cfg.bar.on_screen(&key, |s| {
                s.edge = Some(smooth_core::config::Edge::Top);
                s.hide = Some(smooth_core::config::Hide::Always);
                s.keep_visible = Some(vec![Island::Status]);
            });
            st.only = Some(key);
            What::Settings(Page::Bar)
        }
        "bar-grouped" => {
            st.cfg.bar.separate_pins = true;
            st.tasks.retain(|t| t.pinned || !t.windows.is_empty());
            return Some(vec![]);
        }
        "bar-memory" | "bar-network" => {
            st.cfg.bar.meters = smooth_core::config::Meters::Full;
            What::Island(if name == "bar-memory" { Island::Memory } else { Island::Network })
        }
        "bar-sender" => {
            let note = os::notify::Note { app: "Notes".into(), aumid: "Notes".into(), ..st.notes.first()?.clone() };
            st.cfg.alerts.highlight_sender = true;
            st.toast = Some(Toast::new(note, Instant::now() + Duration::from_secs(60), To::Sender));
            return Some(vec![]);
        }
        "bar-switcher" => {
            st.cfg.bar.move_to(Island::Switcher, smooth_core::config::Zone::Middle, Some(Island::Apps));
            return Some(vec![]);
        }
        "bar-task-view" => {
            st.cfg.bar.move_to(Island::TaskView, smooth_core::config::Zone::Middle, Some(Island::Pill));
            return Some(vec![]);
        }
        "meters" => What::Meters,
        "processes" => What::Processes,
        "menu-meters" => What::Menu(Menu::Meters),
        "hidden-clock" => What::Island(Island::Clock),
        "status" => What::Island(Island::Status),
        "search-button" => What::Island(Island::SearchButton),
        "settings-quick" => What::Settings(Page::Quick),
        "run" => {
            st.field = Some(Field::Run);
            What::Run
        }
        "settings-language" => {
            st.drafts.insert(Field::Find, TextBox::new(tr("Compact language code")));
            What::Settings(Page::Islands)
        }
        "ime-latin" | "ime-native" => {
            st.cfg.status.hidden = smooth_core::config::Symbol::ALL.to_vec();
            st.cfg.status.date = smooth_core::config::DateShows::Off;
            st.cfg.status.devices = false;
            st.keyboard.layouts = vec![smooth_core::keyboard::Layout { id: 0x0804, language: "zh".into(), region: "CN".into(), ..Default::default() }];
            smooth_core::keyboard::label(&mut st.keyboard.layouts);
            st.keyboard.current = st.keyboard.layouts[0].choice();
            st.keyboard.sign = smooth_core::keyboard::sign(0x0804, true, u32::from(name == "ime-native"));
            What::Island(Island::Status)
        }
        "menu-hot-corner" => What::Menu(Menu::HotCorner(None, 3)),
        "bar-squares" => {
            st.cfg.bar.start_button = StartButton::Squares;
            return Some(vec![]);
        }
        "bar-no-start" => {
            st.cfg.bar.start_button = StartButton::Hidden;
            return Some(vec![]);
        }
        "bar-apart" | "bar-titles" => {
            (st.cfg.bar.several, st.cfg.bar.titles) = (Several::Apart, name == "bar-titles");
            return Some(vec![]);
        }
        "bar-folder" => {
            folder(st);
            return Some(vec![]);
        }
        // An icon rests on another one, which is about to become a folder.
        "bar-grouping" => {
            st.group_onto = Some((st.taskbar_pins[1].clone(), true));
            return Some(vec![]);
        }
        "folder" | "folder-rename" => {
            folder(st);
            if name == "folder-rename" {
                let mut field = TextBox::new(tr("Apps"));
                field.select_all();
                (st.field, st.naming) = (Some(Field::FolderName), Some(1));
                st.drafts.insert(Field::FolderName, field);
            }
            What::BarFolder(1)
        }
        "bar-lines" => {
            st.cfg.bar.marks = smooth_core::config::Marks::Lines;
            st.tasks.iter_mut().filter(|t| t.windows.is_empty()).for_each(|t| t.pinned = true);
            let lately: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
            st.tasks.extend(smooth_core::tasks::recent(&st.tasks, lately.iter().map(String::as_str), 2));
            return Some(vec![]);
        }
        "progress-panel" | "progress-island" => {
            pick(st, "bar-progress");
            if name == "progress-panel" {
                What::Widget(Island::Progress)
            } else {
                What::Island(Island::Progress)
            }
        }
        "bar-progress" => {
            use smooth_platform::tray::{Pace, Progress};
            let windows: Vec<isize> = st.tasks.iter().filter_map(|t| t.windows.first().copied()).collect();
            let all = windows.into_iter().zip([(62, Pace::Going), (35, Pace::Paused), (80, Pace::Failed)]);
            st.progress = all.map(|(w, (percent, pace))| (w, Progress { percent, pace })).collect();
            return Some(vec![]);
        }
        "bar-strip" | "bar-windows-strip" => {
            pick(st, name.strip_suffix("-strip")?);
            st.cfg.bar.backing = Backing::Always;
            return Some(vec![]);
        }
        "bar-touch" => {
            st.cfg.bar.put(Island::TouchKeyboard, Some(smooth_core::config::Zone::Right));
            return Some(vec![]);
        }
        "bar-mic" | "bar-mic-muted" | "bar-mic-missing" => {
            st.cfg.bar.put(Island::Microphone, Some(smooth_core::config::Zone::Right));
            st.sound.quiet = (name != "bar-mic-missing").then_some(name == "bar-mic-muted");
            return Some(vec![]);
        }
        "bar-battery-news" => {
            st.battery.as_mut()?.percent = 18;
            st.battery_news = Some(BatteryNews { change: BatteryChange::Low, shown: Some((BatterySpot::Status(1), Instant::now() + Duration::from_secs(60))) });
            return Some(vec![]);
        }
        "bar-airplane" | "bar-charging" | "bar-saver" | "bar-low" => {
            let b = st.battery.as_mut()?;
            match name {
                "bar-airplane" => st.net.flight = true,
                "bar-charging" => (b.charging, b.plugged) = (true, true),
                "bar-saver" => (b.percent, b.saver) = (18, true),
                _ => b.percent = 8,
            }
            return Some(vec![]);
        }
        "bar-windows" => {
            st.cfg.bar.put(Island::Wallpaper, None);
            st.cfg.bar.arrange(Layout::Windows);
            return Some(vec![]);
        }
        // The whole bar while nothing goes on and the pill is not there.
        "bar-quiet" => {
            quiet(st);
            st.cfg.pill.at_rest = AtRest::Nothing;
            return Some(vec![]);
        }
        "home-timers" | "menu-timers" => {
            st.recent_timers = vec![93, 300, 5400];
            if name == "home-timers" {
                What::Home
            } else {
                What::Menu(Menu::Timers)
            }
        }
        "home-focus" => {
            st.timer = Some(Timer { paused: Some(Duration::from_secs(546)), ..Timer::focus(&st.cfg.home) });
            What::Home
        }
        "home" | "player" | "player-pinned" => {
            st.apps.iter_mut().find(|a| a.id == "MSEdge")?.target = r"C:\Apps\msedge.exe".into();
            st.sound.sessions.push(os::audio::Session { exe: r"C:\Apps\msedge.exe".into(), volume: 0.65, muted: false, playing: true });
            if name == "player-pinned" {
                st.cfg.pill.pinned_player = st.track.as_ref()?.app.clone();
            }
            if name != "home" {
                What::Player
            } else {
                What::Home
            }
        }
        "calendar" => What::Calendar,
        "calendar-year" => {
            st.year = Some(st.day.y);
            st.refresh_year();
            What::Calendar
        }
        "month" => {
            st.month = true;
            st.tab = Tab::Todo;
            What::Home
        }
        "notes-read" => {
            st.tab = Tab::Notes;
            st.reading_id = Some(st.notes[0].id);
            What::Home
        }
        "notes" | "notes-many" | "notes-open" => {
            st.tab = Tab::Notes;
            if name != "notes" {
                let first = st.notes[0].clone();
                st.notes.extend([(3, "Ola Nowak", "The photos are in the shared folder now"), (4, "Newsletter", "Five walks for a rainy weekend")].map(|(id, title, body)| os::notify::Note {
                    id,
                    title: title.into(),
                    body: body.into(),
                    at: first.at - 900 * id as i64,
                    ..first.clone()
                }));
            }
            if name == "notes-open" {
                st.unfold_all(true);
            }
            What::Home
        }
        "start" | "start-recent" => {
            if name == "start-recent" {
                st.cfg.search.recent_first = true;
                for app in st.apps.iter().take(3) {
                    st.screen.visit(&app.id);
                }
            }
            // Use the same initial order as the app catalogue worker.
            st.apps.sort_by_cached_key(|a| smooth_core::applist::order(&a.name));
            What::Start
        }
        "start-groups" | "start-group-name" => {
            use smooth_core::start::Tile;
            let mut pins = st.start_pins();
            let app = |i: usize| Tile::App(st.apps[i].id.clone());
            for a in &st.apps {
                pins.set_pin(&a.id, true);
            }
            let work = pins.name_section(0, tr("Apps"))?;
            let more = pins.name_section(0, tr("More apps"))?;
            pins.group(&app(1), &app(2), tr("Folder"));
            pins.place(&Tile::Folder(1), work, 0);
            pins.place(&app(4), work, 1);
            pins.place(&app(5), work, 2);
            pins.place(&app(6), more, 0);
            pins.place(&app(7), more, 1);
            st.cfg.bar.start_pins = Some(pins);
            if name == "start-group-name" {
                st.edit_section = Some(work);
                st.field = Some(Field::SectionName);
                st.drafts.insert(Field::SectionName, TextBox::new(tr("Apps")));
            }
            What::Start
        }
        "start-small" => {
            st.cfg.search.start_size = StartSize::Small;
            What::Start
        }
        "start-large" => {
            (st.cfg.search.start_size, st.cfg.search.pinned) = (StartSize::Large, false);
            // The one Windows shows for somebody without a picture.
            st.user_picture = Some(r"C:\ProgramData\Microsoft\User Account Pictures\user-192.png".into());
            What::Start
        }
        "start-list" => {
            (st.cfg.search.apps_as, st.cfg.search.folders, st.cfg.search.recent) = (AppsAs::List, true, false);
            for i in [2, 3, 4] {
                st.apps[i].folder = "Accessories".into();
            }
            st.open_folders.insert("Accessories".into());
            What::Start
        }
        "start-folders" | "start-folder" | "start-rename" => {
            use smooth_core::start::Tile;
            let mut pins = st.start_pins();
            let app = |i: usize| Tile::App(st.taskbar_pins[i].clone());
            pins.group(&app(2), &app(1), tr("Apps"));
            pins.group(&app(3), &Tile::Folder(1), tr("Apps"));
            st.cfg.bar.start_pins = Some(pins);
            if name != "start-folders" {
                st.start_folder = Some(1);
            }
            if name == "start-rename" {
                let mut field = TextBox::new(tr("Apps"));
                field.select_all();
                st.field = Some(Field::FolderName);
                st.drafts.insert(Field::FolderName, field);
            }
            What::Start
        }
        "start-new-folder" | "start-insert" => {
            use smooth_core::start::{Drag, Tile, Zone};
            let mut d = Drag::new(&st.start_pins(), None, &Tile::App(st.taskbar_pins[3].clone()))?;
            d.aim(Some(if name == "start-new-folder" { Zone::Over(1) } else { Zone::Between(1) }), false);
            d.arm();
            st.pin_drag = Some(d);
            What::Start
        }
        "search" => {
            st.drafts.insert(Field::Search, TextBox::new("no"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "no");
            What::Start
        }
        "code" => What::Code,
        "update" | "updating" | "updated" | "stuck" => {
            st.update = new_version(name != "updated");
            match name {
                "updating" => st.update.stage = Stage::Fetching(0.46),
                "stuck" => st.update.stage = Stage::Failed(tr("What arrived is not what was published").into()),
                _ => {}
            }
            What::Update
        }
        "clips-emoji" => {
            st.sort = Sort::Emoji;
            st.field = Some(Field::Emoji);
            What::Clips
        }
        "clips" | "clips-large" | "clips-picture" | "clips-pictures" | "clips-search" | "clips-empty" | "shot" | "pill-shot" => {
            copy(st);
            if name.ends_with("pictures") {
                st.sort = Sort::Pictures;
            }
            if name.ends_with("search") {
                st.drafts.insert(Field::Clips, TextBox::new("the"));
            }
            if name.ends_with("empty") {
                st.stash = Default::default();
            }
            st.field = Some(Field::Clips);
            st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
            st.selected = st.newest();
            st.peek = name.ends_with("large");
            if name.ends_with("picture") {
                st.selected = st.clips.iter().position(|c| st.stash.get(*c).is_some_and(|i| i.shot())).unwrap_or(0);
            }
            st.reads = Some(true);
            match name {
                "shot" => What::Shot,
                "pill-shot" => {
                    (st.track, st.code) = (None, None);
                    What::Island(Island::Pill)
                }
                _ => What::Clips,
            }
        }
        "find" => {
            st.drafts.insert(Field::Find, TextBox::new("wi"));
            st.field = Some(Field::Find);
            What::Settings(Page::General)
        }
        "about" => {
            st.update = new_version(true);
            What::Settings(Page::About)
        }
        "newer" => {
            st.update = new_version(true);
            What::Home
        }
        "switcher" => {
            st.pointed = st.switch.get(st.switch_selected).copied();
            What::Switcher
        }
        "windows" => What::Windows("Notes".into()),
        "windows-mixed" => {
            st.preview_aspects.extend([(61, 9. / 16.), (62, 1.), (63, 16. / 9.)]);
            What::Windows("Notes".into())
        }
        "more-apps" => What::Widget(Island::Apps),
        "media-preview" | "media-windows" | "media-paused" => {
            let id = "MSEdge";
            st.players.push(os::media::Player { key: 1, app: id.into(), playing: name != "media-paused", can_play_pause: true, can_prev: true, can_next: true });
            st.owner.insert(401, id.into());
            st.wins.push(os::wins::Win { hwnd: 401, title: "Northern Lights – The Quiet Hours".into(), aumid: id.into(), exe: String::new(), pid: 1, topmost: false, minimized: true, monitor: 1 });
            if name == "media-windows" {
                st.owner.insert(402, id.into());
                st.wins.push(os::wins::Win { hwnd: 402, title: "Inbox – Mail".into(), ..st.wins.last()?.clone() });
            }
            What::Windows(id.into())
        }
        "carried" => What::Carried(61),
        "quick" => What::Quick(Quick::Main),
        "displays" | "quick-displays" => {
            st.screens.extend([(2, 0.35), (3, 0.8)].map(|(monitor, level)| os::power::Screen { monitor, level, panel: false }));
            st.cfg.quick.percent = true;
            What::Quick(if name == "displays" { Quick::Displays } else { Quick::Main })
        }
        "gpu-all" => {
            st.cfg.bar.gpu = smooth_core::config::GpuShows::All;
            What::Island(Island::Gpu)
        }
        "data-usage" => {
            st.cfg.bar.data_usage = true;
            for n in [0, 1] {
                st.usage.observe(st.today(), Some(smooth_core::flow::Count { adapter: 1, down: n * 3_580_000_000, up: n * 490_000_000 }));
            }
            What::Widget(Island::Network)
        }
        "power-saving" => {
            st.saver_sources = 2;
            st.saver = 2;
            st.battery.as_mut()?.saver = true;
            What::Quick(Quick::Power)
        }
        "quick-drives" => {
            let disk = |letter, label: &str, free: u64| os::stats::Disk { letter, label: label.into(), free: free << 30, total: 256 << 30, busy: 0.0, ..Default::default() };
            st.drives = vec![os::drives::Drive { number: 2, disks: vec![disk('E', "Holiday", 28)] }, os::drives::Drive { number: 3, disks: vec![disk('F', "Backup", 81), disk('G', "Photos", 40)] }];
            st.ejecting = vec![3];
            What::Quick(Quick::Main)
        }
        "quick-all" => {
            st.cfg.quick.tiles = smooth_core::config::Tile::ALL.to_vec();
            st.cfg.quick.percent = true;
            What::Quick(Quick::Main)
        }
        "tray-quick" | "tray-pins" | "tray-bar" | "tray-all" | "tray-arrow" | "tray-text" | "tray-text-settings" => {
            for (id, label) in [
                ("Microsoft.Windows.Explorer", "Explorer"),
                (r"C:\Windows\System32\notepad.exe", "Notepad"),
                (r"C:\Windows\System32\Taskmgr.exe", "Task Manager"),
                ("MSEdge", "Microsoft Edge"),
                (r"C:\Windows\System32\SnippingTool.exe", "Snipping Tool"),
                (r"C:\Windows\System32\mstsc.exe", "Remote Desktop"),
            ] {
                let Some(p) = crate::icons::load(id, None) else { continue };
                let i = st.tray.len();
                let mut icon = os::tray::Icon::default();
                icon.tip = label.into();
                icon.pin_key = id.into();
                icon.image = Some(Arc::new(p));
                st.tray.push(icon);
                if matches!(i, 0 | 2 | 3) {
                    st.cfg.bar.toggle_tray_pin(id);
                    if name.starts_with("tray-text") && i == 2 {
                        st.cfg.bar.toggle_tray_text(id);
                    }
                }
            }
            st.tray_pictures(&[]);
            match name {
                "tray-bar" | "tray-all" | "tray-text" => {
                    st.cfg.bar.tray_all = name == "tray-all";
                    for i in [Island::Wallpaper, Island::Github, Island::Ai] {
                        st.cfg.bar.put(i, None);
                    }
                    st.tasks.retain(|t| matches!(t.id.as_str(), "Microsoft.Windows.Explorer" | "MSEdge" | "Notes"));
                    st.code = None;
                    return Some(vec![]);
                }
                "tray-arrow" => {
                    st.cfg.bar.tray_arrow = true;
                    What::Widget(Island::Tray)
                }
                "tray-quick" => What::Quick(Quick::Main),
                _ => What::Quick(Quick::Tray),
            }
        }
        "wifi-limited" | "wifi-local" | "quick-limited" => {
            st.wifi_ask = None;
            st.net.online = false;
            st.net.issue = Some(if name == "wifi-local" { os::net::AccessIssue::LocalOnly } else { os::net::AccessIssue::Constrained });
            What::Quick(if name == "quick-limited" { Quick::Main } else { Quick::Wifi })
        }
        "wifi" | "wifi-refreshing" => {
            st.net.scanning = name == "wifi-refreshing";
            What::Quick(Quick::Wifi)
        }
        "wifi-password" => {
            st.drafts.insert(Field::WifiPassword, TextBox::new("correct horse battery"));
            (st.field, st.wifi_show) = (Some(Field::WifiPassword), true);
            What::Quick(Quick::Wifi)
        }
        "wifi-forget" => {
            st.net.networks[1].known = true;
            (st.wifi_ask, st.wifi_open, st.wifi_forget) = (None, Some("Harbour Guest".into()), Some("Harbour Guest".into()));
            What::Quick(Quick::Wifi)
        }
        "wifi-joining" => {
            (st.wifi_ask, st.wifi_open, st.net.joining) = (None, Some("Lighthouse".into()), Some("Library".into()));
            What::Quick(Quick::Wifi)
        }
        "bluetooth" | "bluetooth-refreshing" | "bluetooth-forget" => {
            st.forget_device = (name == "bluetooth-forget").then_some(2);
            st.device_request = u32::from(name == "bluetooth-refreshing");
            What::Quick(Quick::Bluetooth)
        }
        "bluetooth-asked" => {
            st.net.asked = [(1, false, false), (2, true, false), (3, true, true)].map(|(n, connect, failed)| os::net::Asked { device: n, connect, failed }).into();
            What::Quick(Quick::Bluetooth)
        }
        "mixer" | "mixer-empty" => {
            st.mixer = true;
            if name == "mixer-empty" {
                st.sound.sessions.clear();
            }
            What::Quick(Quick::Main)
        }
        "vpn" | "vpn-asked" | "vpn-app" => {
            if name == "vpn-app" {
                st.net.vpns[0].app = true;
            }
            st.net.dialing = (name == "vpn-asked").then(|| ("Home".into(), true));
            What::Quick(Quick::Vpn)
        }
        "vpn-none" | "vpn-unavailable" => {
            st.net.vpns.clear();
            st.net.vpn_unavailable = name == "vpn-unavailable";
            What::Quick(Quick::Vpn)
        }
        "sound" => What::Quick(Quick::Sound),
        "sound-preset" => {
            st.begin_preset();
            What::Quick(Quick::Sound)
        }
        "player-no-time" | "player-lyrics-error" => {
            st.cfg.pill.lyrics = true;
            st.tab = Tab::Lyrics;
            st.lyrics_failed = name == "player-lyrics-error";
            if !st.lyrics_failed {
                let t = st.track.as_mut()?;
                t.duration = 0.;
                t.can_seek = false;
            }
            What::Player
        }
        "player-lyrics" => {
            sing(st);
            st.tab = Tab::Lyrics;
            What::Player
        }
        "lyrics" => {
            sing(st);
            st.tab = Tab::Lyrics;
            What::Home
        }
        "power" => What::Quick(Quick::Power),
        "weather" | "weather-day" | "weather-skies" => {
            st.forecast = if name == "weather-day" { 2 } else { 0 };
            if name == "weather-skies" {
                let w = st.weather.as_mut()?;
                w.at.1 = 0;
                w.sky = Sky::Fog;
                let hours = [(Sky::Fog, false), (Sky::Clear, false), (Sky::Partly, false), (Sky::Partly, true), (Sky::Snow, true), (Sky::Rain, true), (Sky::Storm, true)];
                for (h, (sky, light)) in w.hours.iter_mut().step_by(2).zip(hours) {
                    (h.sky, h.light) = (sky, light);
                }
                for (d, sky) in w.days.iter_mut().zip([Sky::Fog, Sky::Cloudy, Sky::Clear, Sky::Snow, Sky::Storm, Sky::Partly, Sky::Rain]) {
                    d.sky = sky;
                }
            }
            What::Weather
        }
        "menu-pin-to" | "menu-pin-screen" => {
            st.main = 1;
            st.cfg.bar.all_screens = true;
            st.cfg.bar.apps_on = smooth_core::config::AppsOn::Own;
            let id = st.taskbar_pins[0].clone();
            What::Menu(if name == "menu-pin-to" { Menu::PinTo(id) } else { Menu::App(id) })
        }
        "menu" => What::Menu(Menu::App("Notes".into())),
        "menu-notice" => What::Menu(Menu::Notice("Notes".into())),
        "menu-engine" => What::Menu(Menu::Engine),
        "menu-file-order" => What::Menu(Menu::FileOrder),
        "menu-start-at" => What::Menu(Menu::StartAt),
        "menu-start-size" => What::Menu(Menu::StartSize),
        "menu-output-rule" => What::Menu(Menu::OutputRule),
        "menu-style" => What::Menu(Menu::StyleIsland),
        "search-settings" => {
            (st.cfg.search.engine, st.cfg.search.apps_as) = (Engine::Own, AppsAs::List);
            What::Settings(Page::Search)
        }
        "menu-system" => What::Menu(Menu::System),
        "menu-start-icon" => {
            st.cfg.bar.start_button = StartButton::Squares;
            What::Menu(Menu::System)
        }
        "menu-letters" => What::Menu(Menu::Letters),
        "menu-start" => What::Menu(Menu::StartApp("Notes".into())),
        "menu-language" => What::Menu(Menu::Language),
        "menu-fonts" => What::Menu(Menu::Fonts),
        "menu-screens" => What::Menu(Menu::Screens),
        "menu-alert-screen" | "settings-alert-screen" => {
            st.cfg.bar.all_screens = true;
            st.cfg.alerts.display = st.displays[1].key.clone();
            if name == "menu-alert-screen" {
                What::Menu(Menu::AlertScreen)
            } else {
                What::Settings(Page::Alerts)
            }
        }
        "menu-power" => What::Menu(Menu::Power),
        "menu-power-keys" => What::Menu(Menu::PowerKeys),
        "menu-bar" => What::Menu(Menu::Bar),
        "menu-island" => What::Menu(Menu::BarIsland(Island::Memory)),
        "disk-speeds" | "disk-settings" | "disk-bar" | "disk-meters" => {
            if st.cfg.bar.disk != smooth_core::config::DiskShows::Temperature {
                st.cfg.bar.disk = smooth_core::config::DiskShows::Speed;
            }
            st.stats.disks[0].io = Some([2.6e7, 3.7e6]);
            st.stats.disks[1].io = Some([600., 0.]);
            st.stats.disks.push(os::stats::Disk { letter: 'Z', network: true, ..Default::default() });
            match name {
                "disk-settings" => {
                    st.settings_island = Some(Island::Disk);
                    What::Settings(Page::Islands)
                }
                "disk-bar" => What::Island(Island::Disk),
                "disk-meters" => What::Meters,
                _ => What::Widget(Island::Disk),
            }
        }
        "island-settings" => {
            st.settings_island = Some(Island::Memory);
            What::Settings(Page::Islands)
        }
        "menu-date" => What::Menu(Menu::Date),
        "menu-world" => What::Menu(Menu::WorldClock(0)),
        "tip-meters" => What::Tip(views::bar::meter_summary(st, 1).0),
        "tip-world" => What::Tip(views::bar::clock_tip(st, smooth_core::i18n::long_date(st.day), views::bar::utc(st))),
        "menu-keyboard" => What::Menu(Menu::Keyboard),
        "menu-drive" => What::Menu(Menu::Drive),
        "menu-adapter" => What::Menu(Menu::Adapter),
        "menu-bin" => What::Menu(Menu::RecycleBin),
        "menu-rest" => What::Menu(Menu::AtRest),
        "menu-start-position" => What::Menu(Menu::StartAt),
        "menu-desktops" => What::Menu(Menu::Desktops),
        "menu-program" => What::Menu(Menu::Program(st.top.get(1)?.clone())),
        "menu-end" => What::Menu(Menu::End(st.top.get(1)?.clone())),
        "menu-reset" => What::Menu(Menu::Reset(Page::Look)),
        "menu-uninstall" => What::Menu(Menu::Uninstall("Notes".into())),
        "limits-ready" | "limits-busy" => {
            st.reading_limits = name == "limits-busy";
            st.cfg.ai.magpie = st.reading_limits;
            What::Widget(Island::Ai)
        }
        "sessions" | "session-alert" | "session-bar" => {
            let now = os::util::now();
            st.cfg.alerts.local_agents = Agents::All;
            st.cfg.ai.magpie = true;
            st.code = None;
            for (agent, project, status) in [("Codex", "docs", Phase::Done), ("Codex", "workspace", Phase::Working), ("Codex", "design", Phase::Question), ("Claude Code", "desktop", Phase::Approval)]
            {
                let event = smooth_core::agents::SessionEvent {
                    agent: agent.into(),
                    project: project.into(),
                    session_id: project.into(),
                    status,
                    timestamp: Some(now),
                    window_pid: None,
                    window_handle: None,
                    harness: String::new(),
                    message: String::new(),
                };
                st.sessions.update(event, Agents::All, now);
            }
            if name == "session-bar" {
                What::Island(Island::Ai)
            } else if name == "sessions" {
                What::Widget(Island::Ai)
            } else {
                st.toast = Some(Toast::local(st.sessions.next_alert(Agents::All, now)?, 60, now));
                What::Note
            }
        }
        "top-island-stack" => {
            pick(st, "notes-many");
            pick(st, "top-island");
            st.cfg.alerts.stack = true;
            for id in [2, 3] {
                st.wait_for_notice(id, Instant::now(), true);
            }
            What::Note
        }
        "top-island" | "top-island-short" | "top-island-timer" | "top-island-preview" | "top-island-settings" => {
            st.cfg.alerts.in_pill = true;
            st.cfg.alerts.card = smooth_core::config::Corner::TopIsland;
            st.code = None;
            if name == "top-island-settings" {
                What::Settings(Page::Alerts)
            } else {
                let mut t = over(st);
                if name == "top-island" {
                    t.note = st.notes.first()?.clone();
                    t.to = To::Sender;
                } else if name == "top-island-short" {
                    t.note.title = tr("Finished").into();
                    t.note.body.clear();
                    t.to = To::Preview;
                } else if name == "top-island-preview" {
                    t.note.title = tr("Top island").into();
                    t.note.body = tr("Only appears for notifications").into();
                    t.to = To::Preview;
                }
                st.toast = Some(t);
                What::Note
            }
        }
        "note-break" => {
            let mut toast = over(st);
            toast.to = To::BreakDone;
            toast.note.body = format!("{} · {}", tr("Break"), smooth_core::i18n::exact(300));
            st.toast = Some(toast);
            What::Note
        }
        "note-over" => {
            st.toast = Some(over(st));
            What::Note
        }
        "note" | "note-short" | "note-no-app" => {
            st.toast = st.notes.first().map(|n| Toast::new(n.clone(), Instant::now() + Duration::from_secs(60), To::Sender));
            let n = &mut st.toast.as_mut()?.note;
            if name == "note-short" {
                n.title.clone_from(&n.app);
                n.body.clear();
            } else if name == "note-no-app" {
                n.app.clear();
            }
            What::Note
        }
        "tip" => What::Tip("Visual Studio Code".into()),
        "tip-status" => What::Tip(views::bar::status(st).join(" · ")),
        "welcome0" => What::Welcome(0),
        "welcome1" => What::Welcome(1),
        "welcome2" => What::Welcome(2),
        _ => match name.split_once('-') {
            Some(("settings", "pill")) => {
                (st.cfg.pill.at_rest, st.cfg.pill.words) = (AtRest::Words, "Back at two".into());
                st.bright = Some(70);
                let player = |key, app: &str| os::media::Player { key, app: app.into(), playing: true, can_play_pause: true, can_prev: true, can_next: true };
                st.players = vec![player(1, "MSEdge"), player(2, "Spotify.exe")];
                st.cfg.pill.quiet = vec!["MSEdge".into()];
                st.drafts.insert(Field::Words, TextBox::new("Back at two"));
                st.drafts.insert(Field::Find, TextBox::new(tr("Pill")));
                What::Settings(Page::Islands)
            }
            Some(("settings", p)) => {
                // `settings-bar-screen`: for one screen alone.
                let one = p.strip_suffix("-screen");
                st.only = one.map(|_| st.displays[1].key.clone());
                What::Settings(page(one.unwrap_or(p))?)
            }
            Some(("widget", i)) => {
                let widget = island(i)?;
                if widget == Island::Wallpaper {
                    st.gallery = Some(os::wallpaper::gallery(&st.cfg.look.wallpaper_folder, 0, 0));
                }
                What::Widget(widget)
            }
            Some(("pill", mode)) => {
                if !mode.starts_with("music") {
                    st.track = None;
                }
                let soon = Instant::now() + Duration::from_secs(60);
                match mode {
                    "over" => st.toast = Some(over(st)),
                    "soon" => {
                        let note = os::notify::Note { title: "Design review".into(), body: format!("{}  Small room", st.clock(990)), ..over(st).note };
                        st.toast = Some(Toast::new(note, soon, To::Event(Some("https://meet.jit.si/a".into()))));
                    }
                    "toast" => st.toast = st.notes.first().map(|n| Toast::new(n.clone(), soon, To::Sender)),
                    "download" => {
                        let note = os::notify::Note { title: "win.ini".into(), body: format!("{} · 2.4 MB", tr("Downloaded")), aumid: String::new(), face: None, source: None, ..st.notes[0].clone() };
                        st.toast = Some(Toast::new(note, soon, To::File(r"C:\Windows\win.ini".into())))
                    }
                    "magpie" => st.live = Some("Magpie · 32 t/s".into()),
                    "agent" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Question)]),
                    "agents" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Working), agent("Release notes", Phase::Working)]),
                    "code" => {}
                    "music-line" | "music-fill" => {
                        st.cfg.pill.progress = true;
                        st.cfg.pill.progress_fill = mode == "music-fill";
                    }
                    "music-paused" => {
                        st.track.as_mut()?.playing = false;
                        st.song_until = Some(soon);
                    }
                    "music-live" => {
                        let t = st.track.as_mut()?;
                        t.duration = 0.0;
                        t.title = format!("{} – {}", t.title, t.artist);
                    }
                    "music-lyrics" => sing(st),
                    "music-pending" => {
                        st.cfg.pill.lyrics = true;
                        st.lyrics_pending = true;
                    }
                    "music-keys" => st.keys = Some(Keys { monitor: 1, width: 0.0, hold: false }),
                    "music-video" => {
                        let t = st.track.as_mut()?;
                        (t.can_prev, t.can_next) = (false, false);
                        st.keys = Some(Keys { monitor: 1, width: 0.0, hold: false });
                    }
                    "music-long" => {
                        st.track.as_mut()?.title = "Northern Lights over the Old Harbour".into();
                        st.keys = Some(Keys { monitor: 1, width: 0.0, hold: false });
                    }
                    "music-short" => {
                        st.events.clear();
                        st.own.clear();
                        st.agents = None;
                        let t = st.track.as_mut()?;
                        (t.title, t.artist, t.playing, t.can_prev) = ("Lights".into(), "Quiet".into(), false, false);
                        st.keys = Some(Keys { monitor: 1, width: 0.0, hold: true });
                    }
                    "volume" => st.volume_until = Some(soon),
                    "battery" => {
                        st.battery.as_mut()?.percent = 8;
                        st.battery_news = Some(BatteryNews { change: BatteryChange::Critical, shown: Some((BatterySpot::Pill(1), soon)) });
                    }
                    "louder" => return Some(vec![views::bar::volume_tip(0.4)]),
                    "keyboard" => st.keyboard_until = Some(soon),
                    "copied" => {
                        quiet(st);
                        st.cfg.feeds.copy_hint = true;
                        st.copy_notice = Some((soon, None));
                    }
                    "caps" => st.hint = Some(Hint { glyph: g::KEYBOARD, what: "Caps Lock".into(), how: tr("On"), until: soon, restore: None }),
                    "output" if !st.cfg.pill.return_from.is_empty() => st.output_changed("b", Instant::now()),
                    "output" => st.hint = Some(Hint { glyph: g::HEADPHONES, what: "Headphones (WH-900)".into(), how: "", until: soon, restore: None }),
                    "light" => st.light = Some((0.7, soon)),
                    "greeting" | "date" | "weather" | "words" | "dot" => {
                        quiet(st);
                        st.cfg.pill.words = "Back at two".into();
                        st.cfg.pill.at_rest = match mode {
                            "date" => AtRest::Date,
                            "weather" => AtRest::Weather,
                            "words" => AtRest::Words,
                            "dot" => AtRest::Dot,
                            _ => AtRest::Greeting,
                        };
                    }
                    "stopwatch" => st.timer = Some(Timer::up(Duration::from_secs(754))),
                    "timer" => st.timer = Some(Timer { ends: Instant::now() + Duration::from_secs(1112), ..Timer::focus(&st.cfg.home) }),
                    _ => {}
                }
                st.cfg.alerts.agents = Agents::All;
                if mode != "code" {
                    st.code = None;
                }
                if mode == "call" {
                    (st.events[0].start, st.events[0].link) = (st.now + 240, Some("https://meet.jit.si/a".into()));
                }
                if mode == "next" {
                    st.events[0].start = st.now + 720;
                }
                What::Island(Island::Pill)
            }
            _ => return None,
        },
    }])
}

/// Nothing is going on.
fn quiet(st: &mut State) {
    (st.track, st.code, st.agents) = (None, None, None);
    st.events.clear();
    st.own.clear();
}

/// Somebody has been copying for a while; the pictures are the ones Windows comes with.
fn copy(st: &mut State) {
    let utc = os::util::now();
    let mut put = |k, ago, p| {
        st.stash.push(k, utc - ago, p);
    };
    let mut at = 86400 * 3;
    for (i, name) in [
        "Screen\\img105",
        "Wallpaper\\ThemeB\\img25",
        "Wallpaper\\ThemeC\\img30",
        "Screen\\img104",
        "Wallpaper\\ThemeD\\img33",
        "Wallpaper\\ThemeA\\img21",
        "Wallpaper\\Windows\\img19",
        "Screen\\img101",
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("C:\\Windows\\Web\\{name}.jpg");
        if let Ok(Pixels { w, h, .. }) = os::image::load(&path, 4096) {
            let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
            put(StashKind::Image(path), at, Some(Picture { w, h, bytes, shot: i % 2 == 1 }));
            at /= 3;
        }
    }
    put(StashKind::Text("#2f7cf6".into()), 400, None);
    put(
        StashKind::Text("The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk.\n\nThe boat leaves from the second pier.".into()),
        200,
        None,
    );
    put(StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), r"C:\Windows\win.ini".into()]), 120, None);
    put(StashKind::Text("https://www.rust-lang.org/learn".into()), 50, None);
    if let Some(i) = st.stash.items.iter().find(|i| i.shot()) {
        st.shot = Some(Shot { id: i.id, until: Instant::now() + Duration::from_secs(60), away: false });
    }
}

/// The parts of views, each in a file of its own and without the glass, for putting them together elsewhere.
/// `layers.json` says where everything goes. A view can have a value: `pill-volume:0.4`, `search:timer 10`.
fn layers(gfx: &Rc<Gfx>, demo: impl Fn() -> State, mut icons: std::collections::HashMap<String, Option<Rc<Bitmap>>>, dir: &std::path::Path, names: &[&String], scale: f32) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let sh = &gfx.shared;
    let four = |r: Rect| serde_json::json!([r.x, r.y, r.w, r.h]);
    let hex = |c: Color| serde_json::json!([c.r, c.g, c.b, c.a]);
    let mut all = serde_json::Map::new();
    for (n, full) in names.iter().enumerate() {
        let (name, value) = full.split_once(':').unwrap_or((full, ""));
        let mut st = demo();
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            continue;
        };
        let number = value.parse::<f32>().ok();
        match (name, number) {
            ("pill-volume", Some(v)) => st.sound.volume = v,
            ("pill-timer", Some(v)) => st.timer = Some(Timer { ends: Instant::now() + Duration::from_secs_f32(v), ..Timer::new(600, false) }),
            ("switcher", Some(v)) => {
                st.switch_selected = v as usize;
                st.switch.truncate(6);
            }
            ("search", _) if !value.is_empty() => {
                st.drafts.insert(Field::Search, TextBox::new(value));
                st.results = crate::search::results(&st, value);
                st.selected = 0;
            }
            _ => {}
        }
        let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let whole = list.is_empty();
        let parts: Vec<(What, Rect)> = if whole {
            layout::islands(&st, sh, &mut ctx, None).into_iter().map(|(i, r)| (What::Island(i), r)).collect()
        } else {
            let s = views::size(&st, sh, ctx, &list[0]);
            vec![(list[0].clone(), rect(0.0, 0.0, s.0, s.1))]
        };
        for (what, r) in parts {
            let key = match &what {
                What::Island(i) if whole => format!("{full}/{}", format!("{i:?}").to_lowercase()),
                _ => full.to_string(),
            };
            let file = |k: &str| format!("{n}{}{k}.png", if whole { key.rsplit('/').next().unwrap_or("") } else { "" });
            let mut out = Out::default();
            // Twice: the first time finds out which pictures are needed.
            for _ in 0..2 {
                st.icons.borrow_mut().extend(icons.clone());
                let (w, h) = ((r.w * scale).ceil() as u32, (r.h * scale).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale, |p| {
                    p.inner(rect(0.0, 0.0, r.w, r.h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::draw(&mut ui, &what);
                        out = ui.out;
                    });
                    if let Some((a, h)) = out.body {
                        p.clip(a);
                        p.inner(rect(a.x, a.y, a.w, h), |p| views::body(&mut Ui::new(p, &st, ctx), &what));
                        p.unclip();
                    }
                    if let Some((a, h)) = out.day {
                        p.clip(a);
                        p.inner(rect(a.x, a.y, a.w, h), |p| views::day(&mut Ui::new(p, &st, ctx)));
                        p.unclip();
                    }
                })?;
                os::image::save_png(&dir.join(file("")), &Pixels { w, h, bgra })?;
                for k in st.wanted.borrow_mut().drain() {
                    icons.entry(k.clone()).or_insert_with(|| crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                }
            }
            let mut sprites = vec![];
            for (i, s) in out.sprites.iter().enumerate() {
                let (w, h) = ((s.r.w * scale * 1.5).ceil() as u32, (s.r.h * scale * 1.5).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale * 1.5, |p| draw_sprite(p, &st.pal, &s.draw, p.area()))?;
                let name = file(&format!("-{i}"));
                os::image::save_png(&dir.join(&name), &Pixels { w, h, bgra })?;
                sprites.push(serde_json::json!({ "key": s.key, "at": four(s.r), "file": name }));
            }
            let view = serde_json::json!({
                "file": file(""), "at": four(r), "radius": views::radius(&st, &what, r.h), "sprites": sprites,
                "ring": out.ring.map(|(r, q)| serde_json::json!([r.x, r.y, r.w, r.h, q])),
                "wave": out.wave.map(|(r, c)| serde_json::json!({ "at": four(r), "colour": hex(c) })),
                "caret": out.caret.map(four),
                "windows": out.thumbs.iter().map(|(h, r)| serde_json::json!({ "id": h, "at": four(*r) })).collect::<Vec<_>>(),
                "spots": out.spots.iter().map(|s| serde_json::json!({ "name": s.label, "at": four(s.r) })).collect::<Vec<_>>(),
            });
            all.insert(key, view);
        }
        let p = &st.pal;
        all.insert("palette".into(), serde_json::json!({ "accent": hex(p.accent), "text": hex(p.text), "dim": hex(p.dim), "rim": hex(p.rim.0), "top": hex(p.tint.0), "bottom": hex(p.tint.1) }));
    }
    let _ = std::fs::write(dir.join("layers.json"), serde_json::Value::Object(all).to_string());
    Ok(())
}

fn new_version(newer: bool) -> Update {
    let own = Version::own();
    let item = |t: &str| Note::Item(t.into());
    let notes = vec![
        Note::Head("New".into()),
        item("Smooth updates itself: the pill tells when there is a new version, one click brings it."),
        item("Windows can be moved to another screen by dragging their preview."),
        Note::Head("Better".into()),
        item("Alt+Tab lays windows out wider than tall."),
        item("Notifications show the picture of whoever wrote."),
    ];
    let version = if newer { Version(own.0, own.1 + 1, 0) } else { own };
    let release = Release { version, notes, url: String::new(), size: 1, sum: String::new(), page: String::new() };
    Update { release: Some(release), stage: Stage::Rest, looked: Some(Date::new(2026, 5, 14).at(16 * 60)) }
}

fn agent(title: &str, phase: Phase) -> Agent {
    Agent { id: title.into(), title: title.into(), project: "Notes".into(), run: String::new(), phase }
}

fn glass(p: &mut Painter, st: &State, ctx: Ctx, r: Rect, radius: f32, what: &What) {
    let (edge, amount) = match what {
        What::Island(i) => (st.edge_for(ctx.monitor, *i), st.cfg.bar.shadow as f32 / 100.0),
        _ => (st.edge_for(ctx.monitor, Island::Apps), 1.0),
    };
    let shadow = st.glass_shadow();
    if shadow.strength > 0.0 && amount > 0.0 {
        let scale = p.scale;
        let reach = (34.0 * scale * shadow.size).round();
        let corner = (22.0 * scale * shadow.round).round();
        let w = ((r.w * scale).round() + 2.0 * reach) as u32;
        let h = ((r.h * scale).round() + 2.0 * reach) as u32;
        let offset = (shadow.offset * scale).round() * if edge == smooth_core::config::Edge::Top { -1.0 } else { 1.0 };
        let px = smooth_compose::glass::shadow_pixels(w, h, reach, corner, shadow.strength, shadow.colour);
        let area = rect(r.x - reach / scale, r.y + (offset - reach) / scale, w as f32 / scale, h as f32 / scale);
        p.image(&Bitmap::new(w, h, px), area, 0.0, amount);
    }
    let pal = st.glass_palette(what);
    if st.solid_glass() {
        p.fill(r, radius, pal.solid);
    }
    p.fill_gradient(r, radius, &[(0.0, pal.tint.0), (1.0, pal.tint.1)], false);
    p.stroke(r, radius, pal.rim_width / p.scale, pal.rim.0);
}

fn scroll_thumb(p: &Painter, r: Rect, total: f32, offset: f32, c: Color) {
    if total > r.h {
        let (y, h) = crate::surface::thumb_position(r.h, total, offset);
        p.fill(rect(r.right() - 4.0, r.y + y, 3.0, h), 0.0, c);
    }
}

/// One view the way the compositor would show it.
pub fn view(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect, scroll: f32) -> Out {
    let mut out = Out::default();
    p.inner(r, |p| {
        let mut ui = Ui::new(p, st, ctx);
        views::draw(&mut ui, w);
        out = ui.out;
        if let Some((r, q)) = out.ring {
            p.stroke(r, q, 2.0, st.pal.accent);
        }
        // As on the screen, where a dot goes beneath those before it.
        for s in out.sprites.iter().rev() {
            draw_sprite(p, &st.pal, &s.draw, s.r);
            if let Some(b) = &s.badge {
                b.draw(p, b.place_on_bar(s.r, st.edge_for(ctx.monitor, Island::Apps)));
            }
        }
        if let Some((r, c)) = out.wave {
            for i in 0..5 {
                let h = r.h * [0.45, 0.8, 1.0, 0.6, 0.3][i];
                p.fill(rect(r.x + i as f32 * 5.6, r.cy() - h / 2.0, 3.4, h), 1.7, c);
            }
        }
        if let Some((r, t, s)) = &out.marquee {
            p.text(t, *r, *s);
        }
        if let Some((r, t, s)) = &out.verse {
            p.text(t, *r, *s);
        }
        if let Some(r) = out.caret {
            p.fill(r, 0.8, st.pal.accent);
        }
        if !matches!(w, What::Windows(_)) {
            for (_, r) in &out.thumbs {
                p.fill_gradient(*r, 9.0, &[(0.0, rgb(0x2b3350)), (1.0, rgb(0x10131f))], false);
            }
        }
        if let Some((r, h)) = out.body {
            p.clip(r);
            p.inner(rect(r.x, r.y - scroll.min(h - r.h).max(0.0), r.w, h), |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::body(&mut ui, w);
                if let Some(d) = st.pin_drag.as_ref().filter(|d| d.folder.is_some() == matches!(w, What::StartFolder(_))) {
                    for (i, tile) in d.tiles.iter().enumerate() {
                        if i != d.from {
                            if let Some(&r) = ui.out.pin_cells.get(d.position(i)) {
                                views::start::paint_tile(&ui, r, tile, d.preview(i));
                            }
                        }
                    }
                }
                let o = ui.out;
                if let Some((r, q)) = o.ring {
                    p.stroke(r, q, 2.0, st.pal.accent);
                }
                if let Some(c) = o.caret {
                    p.fill(c, 0.8, st.pal.accent);
                }
            });
            p.unclip();
            if st.cfg.look.scrollbars {
                scroll_thumb(p, r, h, scroll, st.pal.faint);
            }
        }
        if let Some((r, h)) = out.day {
            p.clip(r);
            p.inner(rect(r.x, r.y, r.w, h), |p| views::day(&mut Ui::new(p, st, ctx)));
            p.unclip();
            if st.cfg.look.scrollbars {
                scroll_thumb(p, r, h, 0., st.pal.faint);
            }
        }
    });
    out
}
fn paint(gfx: &Rc<Gfx>, st: &State, list: &[What], screen: (f32, f32), scale: f32, scroll: f32, hover_status: bool) -> Result<(u32, u32, Vec<u8>)> {
    let sh = &gfx.shared;
    let apps = if list.first() == Some(&What::Widget(Island::Apps)) { 1 } else { 10 };
    let mut ctx = Ctx { apps, monitor: 1, w: screen.0, h: screen.1 };
    let margin = (34.0 * st.cfg.look.shadow_size + (st.cfg.look.shadow_offset as f32).abs()).ceil().max(40.0);
    let (w, h) = match list.first() {
        None => (screen.0, (90.0 + margin) * if st.cfg.bar.split || st.cfg.pill.detached() { 2.0 } else { 1.0 }),
        Some(x) => {
            let s = views::size(st, sh, ctx, x);
            (s.0 + 2.0 * margin, s.1 + 2.0 * margin)
        }
    };
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let px = gfx.offscreen(pw, ph, scale, |p| {
        match st.desktops.get(&ctx.monitor) {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        }
        match list.first() {
            None => {
                let all = layout::islands(st, sh, &mut ctx, None);
                let whole = !st.cfg.pill.alone() && st.cfg.bar.effective_backing() == Backing::Always;
                let decorated = whole && st.cfg.bar.effective_style() != smooth_core::config::BackingStyle::Original;
                if decorated {
                    for edge in st.edges_on(ctx.monitor) {
                        let art = crate::band::Art::new(st, ctx, edge, &all, &Default::default());
                        let r = art.area.offset(0., if edge == smooth_core::config::Edge::Bottom { h - ctx.h } else { 0. });
                        art.paint(p, r, st, None);
                    }
                } else if whole {
                    for edge in st.edges_on(ctx.monitor) {
                        let strip = layout::band(st, ctx.monitor, edge);
                        let bottom = edge == smooth_core::config::Edge::Bottom;
                        if bottom && st.cfg.bar.dock() {
                            if let Some((r, radius)) = layout::dock_frame(st, ctx, &all) {
                                glass(p, st, ctx, r.offset(0., h - ctx.h), radius, &What::Island(Island::Apps));
                            }
                            continue;
                        }
                        let r = rect(-4.0, if bottom { h - strip } else { -4.0 }, w + 8.0, strip + 4.0);
                        p.fill_gradient(r, 0.0, &[(0.0, st.pal.tint.0), (1.0, st.pal.tint.1)], false);
                        p.stroke(r, 0.0, st.pal.rim_width / p.scale, st.pal.rim.0);
                    }
                }
                for (i, r) in all {
                    if i == Island::ShowDesktop && !st.cfg.bar.show_desktop_icon(false) {
                        continue;
                    }
                    let bottom = st.edge_for(ctx.monitor, i) == smooth_core::config::Edge::Bottom;
                    let r = r.offset(0.0, if bottom { h - ctx.h } else { 0.0 });
                    let what = What::Island(i);
                    if !whole || decorated || i == Island::Pill && st.cfg.pill.detached() {
                        glass(p, st, ctx, r, views::radius(st, &what, r.h), &what);
                    }
                    let out = view(p, st, ctx, &what, r, 0.0);
                    if hover_status && i == Island::Status {
                        if let Some(s) = out.spots.iter().find(|s| matches!(s.act, Act::Toggle(What::Quick(Quick::Main)))) {
                            if let Some(q) = s.glow {
                                let hr = s.r.offset(r.x, r.y);
                                if st.pal.edge.is_some() {
                                    p.stroke(hr, q, 2., st.pal.accent);
                                } else {
                                    p.fill(hr, q, st.pal.glow);
                                }
                            }
                        }
                    }
                }
            }
            Some(x) => {
                let r = rect(margin, margin, w - 2.0 * margin, h - 2.0 * margin);
                glass(p, st, ctx, r, views::radius(st, x, r.h), x);
                view(p, st, ctx, x, r, scroll);
                if let Some(f) = st.start_folder().filter(|_| *x == What::Start) {
                    let sheet = What::StartFolder(f.id);
                    let (w, h) = views::start::folder_size(st, ctx);
                    let folder = r.center(w, h);
                    let radius = views::radius(st, &sheet, h);
                    p.fill(folder, radius, st.pal.tint.0.alpha(1.0));
                    glass(p, st, ctx, folder, radius, x);
                    view(p, st, ctx, &sheet, folder, scroll);
                }
            }
        }
    })?;
    Ok((pw, ph, px))
}

/// A made-up day, so that every view has something to show.
fn demo(dark: bool, wall: Option<&str>, accent: Option<Color>) -> State {
    let mut cfg = Config::default();
    cfg.general.name = "Ada".into();
    cfg.bar.order = vec![Island::Wallpaper, Island::Github, Island::Cpu, Island::Memory, Island::Status, Island::Pill, Island::Apps, Island::Ai, Island::Disk];
    cfg.bar.right = vec![Island::ShowDesktop];
    cfg.weather.town = Some(Town { name: "Kraków".into(), region: "Małopolskie, Polska".into(), lat: 50.0, lon: 20.0 });
    cfg.feeds.github = "ada".into();
    cfg.bar.hidden_apps = vec!["Hidden".into()];
    cfg.bar.always_show = vec!["Notes".into()];
    let mut st = State::new(cfg, os::util::SystemLook { dark, transparency: true, animations: true, h24: true, language: "en", accent: None });
    let day = Date::new(2026, 5, 14);
    (st.now, st.day) = (day.at(16 * 60 + 29), day);
    st.user = "Ada Nowak".into();
    let picture = match wall {
        Some(f) => os::image::load(f, if accent.is_some() { 4096 } else { 480 }).ok(),
        None => None,
    };
    if let (None, Some(a)) = (&picture, accent) {
        st.accent = a;
        st.cfg.bar.put(Island::Wallpaper, None);
    }
    if let Some(mut p) = picture {
        match accent {
            Some(a) => {
                st.accent = a;
                st.cfg.bar.put(Island::Wallpaper, None);
            }
            None => {
                st.accent = smooth_core::color::accent(&p.rgba()).unwrap_or(st.accent);
                p.blur(9);
            }
        }
        st.desktops.insert(1, Bitmap::new(p.w, p.h, p.bgra));
    }
    st.colour();
    let app = |id: &str, name: &str, t: &str| os::apps::App { id: id.into(), name: name.into(), target: t.into(), ..Default::default() };
    st.apps = vec![
        app("Microsoft.Windows.Explorer", "Explorer", ""),
        app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", ""),
        app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", ""),
        app("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", ""),
        app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", ""),
        app("MSEdge", "Microsoft Edge", ""),
        app("Notes", "Notes", ""),
        app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", ""),
    ];
    let notes = &mut st.apps[6];
    (notes.target, notes.remove) = (r"C:\Program Files\Notes\notes.exe".into(), Remove::Entry(Entry { name: "Notes".into(), ..Default::default() }));
    let ids: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
    st.taskbar_pins = ids[..5].to_vec();
    let folder_icon = std::env::var("SystemRoot").ok().map(|root| (format!(r"{root}\System32\shell32.dll"), 3));
    let jump = |label: &str| smooth_core::jumps::Jump { label: label.into(), icon: folder_icon.clone(), ..Default::default() };
    st.jumps = vec![smooth_core::jumps::Group { title: "Recent Folders".into(), jumps: ["Letters", "Recipes", "garden-planner [SSH: greenhouse]"].map(jump).to_vec() }];
    st.tasks = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Task { id: id.clone(), windows: if i % 2 == 0 { (0..1 + i as isize / 3).map(|k| (i * 10) as isize + k + 1).collect() } else { vec![] }, pinned: i < 5 })
        .collect();
    for t in &st.tasks {
        for w in &t.windows {
            st.owner.insert(*w, t.id.clone());
            let title = match w {
                1 => "Pictures",
                21 => "Calculator",
                41 => "cargo build",
                42 => "~/projects",
                61 => "Packing list",
                62 => "Recipes",
                _ => "Ideas for the garden",
            };
            st.wins.push(os::wins::Win { hwnd: *w, title: title.into(), aumid: t.id.clone(), exe: String::new(), pid: 1, topmost: false, minimized: w % 4 == 3, monitor: 1 });
        }
    }
    st.left_out = vec![("MSEdge".into(), Aside::ClickThrough), ("Notes".into(), Aside::Asked)];
    st.active = 21;
    st.opened = st.wins.iter().map(|w| w.hwnd).collect();
    st.attention.insert(61, Instant::now());
    // A red dot, the plainest badge there is.
    let round: Vec<u8> = (0..1024i32).flat_map(|i| if (i % 32 * 2 - 31).pow(2) + (i / 32 * 2 - 31).pow(2) < 900 { [60, 60, 230, 255] } else { [0; 4] }).collect();
    st.badges.insert(61, Bitmap::new(32, 32, round));
    st.numbers.insert(st.apps[1].id.to_lowercase(), "3".into());
    st.switch = st.wins.iter().map(|w| w.hwnd).collect();
    st.switch_selected = 1;
    let mut cover = vec![];
    for y in 0..96u32 {
        for x in 0..96u32 {
            let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
            cover.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
        }
    }
    let cover = Arc::new(Pixels { w: 96, h: 96, bgra: cover });
    let tint = smooth_core::color::accent(&cover.rgba());
    st.cover = Some((cover.clone(), Bitmap::new(96, 96, cover.bgra.clone()), tint));
    st.track = Some(os::media::Track {
        revision: 1,
        app: "MSEdge".into(),
        title: "Northern Lights".into(),
        artist: "The Quiet Hours".into(),
        cover: Some(cover),
        playing: true,
        rate: 1.,
        position: 83.0,
        duration: 214.0,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
        shuffle: Some(true),
        repeat: Some(os::media::Repeat::One),
        source: Some(1),
        sources: 3,
    });
    let dev = |id: &str, name: &str, h| os::audio::Device { id: id.into(), name: name.into(), headphones: h };
    let ses = |exe: &str, volume, muted| os::audio::Session { exe: exe.into(), volume, muted, playing: true };
    st.sound = os::audio::Sound {
        volume: 0.62,
        muted: false,
        quiet: Some(false),
        device: "a".into(),
        devices: vec![dev("a", "Headphones", true), dev("b", "Desk speakers", false)],
        sessions: vec![ses(r"C:\Windows\explorer.exe", 0.8, false), ses(r"C:\Windows\notepad.exe", 0.4, true), ses("", 0.5, false)],
        stepped: None,
        player_level: None,
        preset: None,
    };
    let wifi = |s: &str, signal, secure, known, connected| os::net::Wifi { ssid: s.into(), signal, secure, known, connected, profile: String::new() };
    let bt = |n: u128, name: &str, kind, connected, battery| os::net::Bluetooth { name: name.into(), connected, battery, kind, container: n, audio: n < 4 };
    let vpn = |name: &str, connected| os::vpn::Vpn { name: name.into(), connected, app: false };
    st.net = os::net::Net {
        online: true,
        name: "Lighthouse".into(),
        wireless: true,
        bars: 3,
        wifi: Some(true),
        scanning: false,
        bluetooth: Some(true),
        airplane: Some(false),
        flight: false,
        hotspot: Some(false),
        vpns: vec![vpn("Office", true), vpn("Home", false), vpn("University", false)],
        networks: vec![wifi("Lighthouse", 90, true, true, true), wifi("Harbour Guest", 70, false, false, false), wifi("Library", 40, true, false, false)],
        blocked: false,
        joining: None,
        failed: Some("Harbour Guest".into()),
        devices: vec![
            bt(1, "Headphones", DeviceKind::Headphones, true, Some(80)),
            bt(4, "Mouse", DeviceKind::Mouse, true, Some(15)),
            bt(2, "Kitchen speaker", DeviceKind::Speaker, false, None),
            bt(3, "Car", DeviceKind::Speaker, false, None),
            bt(5, "Keyboard", DeviceKind::Keyboard, false, None),
        ],
        ..Default::default()
    };
    let layout = |id, language: &str, region: &str, name: &str| smooth_core::keyboard::Layout { id, language: language.into(), region: region.into(), name: name.into(), ..Default::default() };
    st.keyboard.layouts = vec![layout(1, "en", "US", "English"), layout(2, "pl", "PL", "Polish")];
    smooth_core::keyboard::label(&mut st.keyboard.layouts);
    st.keyboard.current = st.keyboard.layouts[0].choice();
    st.desks.all = ["", "Work", ""].iter().enumerate().map(|(n, name)| os::desks::Desk { id: n.to_string(), name: name.to_string() }).collect();
    st.desks.shown = 1;
    st.wifi_ask = Some("Library".into());
    st.battery = Some(os::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(312) });
    st.screens = vec![os::power::Screen { monitor: 1, level: 0.7, panel: true }];
    st.displays = [(1, "DELL U2723QE"), (2, "LG ULTRAGEAR (1)"), (3, "LG ULTRAGEAR (2)")].map(|(monitor, name)| Display { monitor, key: name.into(), name: name.into(), mirrors: vec![] }).to_vec();
    st.bars = vec![1, 2, 3];
    st.mode = Some(os::power::Mode::Balanced);
    st.can_hibernate = true;
    st.night = Some(true);
    st.plans = vec![os::power::Plan { id: 1, name: "Balanced".into(), active: true }, os::power::Plan { id: 2, name: "High performance".into(), active: false }];
    const GB: u64 = 1 << 30;
    let disk = |letter, label: &str, free, total, busy| os::stats::Disk { letter, label: label.into(), free: free * GB, total: total * GB, busy, ..Default::default() };
    let gpu = |name: &str, load, used, total, celsius| os::stats::Gpu { name: name.into(), load, used, total, celsius };
    st.stats = os::stats::Stats {
        cpu: 0.41,
        cpu_ticks: (0, 0),
        uptime: 3 * 86400 + 4 * 3600,
        performance: None,
        mem_used: 27 * GB,
        mem_total: 32 * GB,
        disks: vec![disk('C', "", 296, 953, 0.23), disk('D', "Games", 120, 1862, 0.04)],
        down: 1.4e6,
        up: 9.2e4,
        counters: None,
        link_bps: None,
        adapter: String::new(),
        gpus: vec![gpu("Example Graphics 9000 XT", 0.34, 6 * GB + GB / 5, 24 * GB, Some(52.0)), gpu("Example UHD Graphics", 0.03, GB / 2, 16 * GB, None)],
    };
    st.adapters = [("1", "Ethernet"), ("2", "VPN"), ("3", "Wi-Fi")].map(|(id, name)| os::stats::Adapter { id: id.into(), name: name.into() }).into();
    st.gpu = (0..60).map(|i| 0.22 + 0.12 * (i as f32 * 0.21).sin()).collect();
    st.cpu = (0..60).map(|i| 0.25 + 0.2 * (i as f32 * 0.35).sin().abs() + if i % 13 == 0 { 0.25 } else { 0.0 }).collect();
    st.traffic = (0..60).map(|i| (6e5 + 5e5 * (i as f32 * 0.3).sin(), 1e5 + 8e4 * (i as f32 * 0.5).cos())).collect();
    st.top = [("explorer", 0.12, 900), ("notepad", 0.06, 420), ("regedit", 0.02, 300), ("write", 0.01, 210), ("hh", 0.01, 120), ("splwow64", 0.0, 80)]
        .iter()
        .map(|p| os::stats::Process { exe: format!(r"C:\Windows\{}.exe", p.0), cpu: p.1, memory: p.2 << 20, gpu: p.1 * 2.0, window: true, ..Default::default() })
        .collect();
    let utc = os::util::now();
    let note = |id, app: &str, aumid: &str, title: &str, body: &str, ago| os::notify::Note {
        id,
        app: app.into(),
        aumid: aumid.into(),
        title: title.into(),
        body: body.into(),
        at: utc - ago,
        face: None,
        link: None,
        source: None,
        asks: false,
        tray: None,
    };
    st.notes = vec![
        note(1, "Mail", "MSEdge", "Olek Kowal", "Are we still on for tomorrow? I can bring the prints.", 240),
        note(2, "Calendar", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Design review", "Starts in 15 minutes in the small room", 3000),
    ];
    st.notes[0].source = Some("example.com".into());
    st.code = Some(Code { digits: "482913".into(), from: "Messages".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
    for (t, k) in [
        (500, StashKind::Text("https://www.rust-lang.org/learn".into())),
        (90, StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), "b".into()])),
        (40, StashKind::Text("Meet at the north entrance, 13:00".into())),
        (5, StashKind::Code { code: "482913".into(), from: "Messages".into() }),
    ] {
        st.stash.push(k, utc - t, None);
    }
    st.stash.items[1].pinned = true;
    st.todos = [("Send the invoice", false), ("Water the plants", false), ("Book train tickets", true)].iter().map(|t| Todo { text: t.0.into(), done: t.1, day }).collect();
    let ev = |source, t: &str, place: &str, d: i64, m: i64, len: i64| Event {
        calendar: Some(source),
        title: t.into(),
        place: place.into(),
        start: day.add(d).at(m),
        end: day.add(d).at(m + len),
        all_day: false,
        link: None,
    };
    st.events = vec![ev(0, "Design review", "Small room", 0, 990, 45), ev(1, "Dinner with Ola", "", 0, 1140, 90), ev(1, "Dentist", "", 2, 600, 30), ev(0, "Release day", "", 4, 540, 60)];
    st.own = vec![OwnEvent { title: "Call the bank".into(), start: day.at(17 * 60 + 30), all_day: Some(false) }];
    st.weather = Some(Weather {
        temp: 17.0,
        feels: 15.4,
        wind: 14.0,
        humidity: 62.0,
        sky: Sky::Partly,
        day: true,
        at: (day, minutes(st.now)),
        air: Some([44.0, 63.0]),
        hours: (0..7 * 24)
            .map(|i| {
                let hour = (i % 24) as u8;
                let warm = 12.0 + i as f32 / 24.0 - 5.0 * ((hour as f32 - 3.0) / 24.0 * std::f32::consts::TAU).cos();
                Hour { date: day.add(i / 24), hour, temp: warm, sky: if i % 5 == 3 { Sky::Rain } else { Sky::Partly }, rain: i as f32 * 7.0 % 60.0, light: (5..21).contains(&hour) }
            })
            .collect(),
        days: (0..7)
            .map(|i| {
                let sky = [Sky::Partly, Sky::Rain, Sky::Clear][i as usize % 3];
                Day { date: day.add(i), low: 6.0 + i as f32, high: 15.0 + (i % 3) as f32 * 2.0, sky, rain: [20.0, 85.0, 0.0][i as usize % 3], uv: Some(5.6), sun: Some((312, 1228)) }
            })
            .collect(),
    });
    let win = |label: &str, used, left, length| Window { seen: 0, label: label.into(), used, resets_at: utc + left, length };
    let plan = |id: &str, name: &str, maker: &str, windows, ago| Plan { id: id.into(), name: name.into(), maker: maker.into(), windows, seen: utc - ago, ..Default::default() };
    st.accounts = vec![
        plan("claude", "Claude", "Claude", vec![win("", 58.0, 7200, 18000), win("", 34.0, 4 * 86400, 7 * 86400)], 0),
        plan("codex", "Codex", "Codex", vec![win("", 81.0, 9000, 18000), win("", 61.0, 2 * 86400, 7 * 86400)], 4000),
    ];
    st.found = crate::jobs::Found { t3: Some(2), claude: true, ..Default::default() };
    st.github = (0..200).map(|i| (day.add(i - 199), [0, 2, 1, 3, 4, 0, 1][(i * i) as usize % 7], (i * i) as u32 % 7 * 2)).map(|(d, l, n)| (d, l, if l == 0 { 0 } else { n.max(1) })).collect();
    for d in 0..7 {
        for (i, a) in ids.iter().enumerate().take(5) {
            st.screen.add(day.add(-d), a, 900 * (5 - i as i64) + d * 700);
        }
    }
    st.recent = vec![("notepad.exe".into(), r"C:\Windows\notepad.exe".into()), ("win.ini".into(), r"C:\Windows\win.ini".into())];
    st.towns = vec![];
    st
}
