//! What each piece of glass shows. Views only read the state; clicking returns an `Act`.
pub mod bar;
pub mod clips;
pub mod folder;
pub mod home;
pub mod menu;
pub mod note;
pub mod quick;
pub mod run;
pub mod settings;
pub mod start;
pub mod switcher;
pub mod update;
pub mod welcome;
pub mod widgets;

use crate::state::*;
use crate::ui::{Ctx, Ui};
use smooth_compose::painter::Shared;

/// Parts of the state. A view is painted again only when one of its parts changed.
pub mod topic {
    pub const CLOCK: u32 = 1;
    pub const MEDIA: u32 = 1 << 1;
    pub const SOUND: u32 = 1 << 2;
    pub const NET: u32 = 1 << 3;
    pub const POWER: u32 = 1 << 4;
    pub const CPU: u32 = 1 << 5;
    pub const APPS: u32 = 1 << 6;
    pub const ICONS: u32 = 1 << 7;
    pub const NOTES: u32 = 1 << 8;
    pub const TRAY: u32 = 1 << 9;
    pub const WEATHER: u32 = 1 << 10;
    pub const AGENDA: u32 = 1 << 11;
    pub const LISTS: u32 = 1 << 12;
    pub const TIMER: u32 = 1 << 13;
    pub const SEARCH: u32 = 1 << 14;
    pub const LIMITS: u32 = 1 << 15;
    pub const GITHUB: u32 = 1 << 16;
    pub const SCREEN: u32 = 1 << 17;
    pub const WALL: u32 = 1 << 18;
    pub const EDIT: u32 = 1 << 19;
    pub const PRIVACY: u32 = 1 << 20;
    pub const PILL: u32 = 1 << 21;
    pub const VIEW: u32 = 1 << 22;
    pub const UPDATE: u32 = 1 << 23;
    pub const PLAYERS: u32 = 1 << 24;
    pub const MEMORY: u32 = 1 << 25;
    pub const DISKS: u32 = 1 << 26;
    pub const TRAFFIC: u32 = 1 << 27;
    pub const GPU: u32 = 1 << 30;
    pub const STATS: u32 = CPU | MEMORY | DISKS | TRAFFIC | GPU;
    pub const KEYBOARD: u32 = 1 << 28;
    /// Another second on the clock of the bar.
    pub const SECOND: u32 = 1 << 29;
    /// Move the glass on pointer entry/exit without repainting the pages.
    pub const LENS: u32 = 1 << 31;
    pub const ALL: u32 = u32::MAX;
}

fn private_icon(ui: &Ui, shot: smooth_core::Rect, hwnd: isize) {
    let max_side = (shot.w.min(shot.h) - 12.0).max(0.0);
    let side = (shot.w.min(shot.h) * 0.45).clamp(16.0, 48.0).min(max_side);
    if side > 0.0 {
        let icon = ui.st.owner.get(&hwnd).map_or(IconRef::Glyph(crate::ui::g::WINDOW), |id| IconRef::App(id.clone()));
        ui.picture(&icon, shot.center(side, side));
    }
}

/// What a surface is called, for those who cannot see it.
pub fn title(st: &State, w: &What, monitor: isize) -> String {
    use smooth_core::i18n::tr;
    match w {
        What::Home => tr("Home").into(),
        What::Player => tr("Music").into(),
        What::StartFolder(_) => st.start_folder().map_or_else(|| tr("Folder").into(), |f| f.name.clone()),
        What::BarFolder(id) => st.bar_folder(*id).map_or_else(|| tr("Folder").into(), |f| f.name.clone()),
        What::Calendar => tr("Calendar").into(),
        What::Start => tr("Start").into(),
        What::Run => tr("Run").into(),
        What::Code => tr("Login code").into(),
        What::Clips => tr("Clipboard").into(),
        What::Shot => tr("Screenshot").into(),
        What::Update => tr("New version").into(),
        What::Quick(_) => tr("Quick settings").into(),
        What::Weather => tr("Weather").into(),
        What::Meters => tr("Meters").into(),
        What::Processes => tr("Processes").into(),
        What::Windows(id) => st.app_name(id),
        What::Carried(w) => st.wins.iter().find(|x| x.hwnd == *w).map_or(String::new(), |x| st.window_label(monitor, x).into_owned()),
        What::Settings(_) => tr("Settings").into(),
        What::Welcome(_) => smooth_core::APP.into(),
        What::Switcher => tr("Switch windows").into(),
        What::Menu(Menu::Uninstall(id)) => menu::question(st, id),
        What::Menu(Menu::End(p)) => menu::ending(st, p),
        What::Menu(Menu::Reset(p)) => settings::reset(*p).0.into(),
        What::Menu(Menu::Keyboard) => tr("Keyboard language").into(),
        What::Menu(Menu::Desktops) => tr("Virtual desktops").into(),
        What::Menu(_) => tr("Menu").into(),
        What::Tip(t) => t.clone(),
        What::Level { light } => tr(if *light { "Brightness" } else { "Volume" }).into(),
        What::Note => tr("Notifications").into(),
        What::Island(i) | What::Widget(i) => settings::island_name(*i).into(),
    }
}

pub fn topics(w: &What) -> u32 {
    use smooth_core::config::Island as I;
    use topic::*;
    match w {
        What::Island(I::Pill) => PILL | MEDIA | TIMER | NOTES | ICONS | AGENDA | CLOCK | SOUND | LISTS | KEYBOARD | WEATHER,
        What::Island(I::Status) => CLOCK | SECOND | NET | SOUND | POWER | WEATHER | PRIVACY | KEYBOARD,
        What::Island(I::Clock) => CLOCK | SECOND,
        What::Island(I::Brightness | I::Microphone) => SOUND,
        What::Island(I::Music) => MEDIA | PLAYERS,
        What::Island(I::Clipboard) => VIEW,
        What::Island(I::Start) => ICONS,
        What::Island(I::AppMenu) => APPS,
        What::Island(I::Notifications) | What::Widget(I::Notifications) => NOTES | ICONS | CLOCK | VIEW,
        What::Island(I::Todos) | What::Widget(I::Todos) => LISTS | EDIT | VIEW,
        What::Island(I::Tray) | What::Widget(I::Tray) => TRAY | ICONS,
        What::Island(I::ShowDesktop | I::TouchKeyboard | I::TaskView | I::Switcher | I::SearchButton) => 0,
        What::Island(I::Batteries) => NET | POWER,
        What::Island(I::Desktops | I::RecycleBin) => APPS,
        What::Island(I::Apps | I::Progress) | What::Widget(I::Apps | I::Progress) => APPS | ICONS,
        What::BarFolder(_) => APPS | ICONS | EDIT | VIEW,
        What::Island(I::Memory) => MEMORY,
        What::Island(I::Cpu) => CPU,
        What::Island(I::Gpu) => GPU,
        What::Island(I::Disk) => DISKS,
        What::Island(I::Network) => TRAFFIC,
        What::Widget(I::Memory | I::Cpu | I::Gpu | I::Disk | I::Network) => STATS | ICONS,
        What::Island(I::Ai) => LIMITS | CLOCK,
        What::Widget(I::Ai) => LIMITS | CLOCK | APPS | ICONS | VIEW,
        What::Island(I::Github) | What::Widget(I::Github) => GITHUB,
        What::Island(I::ScreenTime) | What::Widget(I::ScreenTime) => SCREEN | ICONS | VIEW,
        What::Island(I::Wallpaper) | What::Widget(I::Wallpaper) => WALL | ICONS,
        What::Widget(_) => VIEW,
        What::Home => MEDIA | SOUND | TIMER | NOTES | ICONS | AGENDA | CLOCK | LISTS | EDIT | VIEW | UPDATE,
        What::Player => MEDIA | SOUND | ICONS | VIEW,
        What::Start => SEARCH | ICONS | APPS | EDIT | VIEW | SOUND | PILL,
        What::Run => EDIT | VIEW,
        What::StartFolder(_) => SEARCH | ICONS | APPS | EDIT | VIEW,
        What::Calendar => AGENDA | CLOCK | EDIT | VIEW,
        What::Code => PILL | VIEW,
        What::Clips => LISTS | ICONS | EDIT | VIEW | CLOCK,
        What::Shot => PILL | LISTS | ICONS | VIEW,
        What::Update => UPDATE | VIEW,
        What::Switcher => VIEW | ICONS | EDIT,
        What::Quick(_) => SOUND | NET | POWER | PRIVACY | TRAY | ICONS | VIEW | EDIT | TIMER,
        What::Weather => WEATHER | VIEW,
        What::Meters => STATS | VIEW,
        What::Processes => STATS | VIEW | ICONS,
        What::Windows(_) => APPS | ICONS | PLAYERS | MEDIA,
        What::Carried(_) => APPS | ICONS,
        What::Menu(Menu::Keyboard) => VIEW | KEYBOARD,
        What::Menu(Menu::Desktops) => VIEW | APPS,
        What::Menu(Menu::Fonts) => VIEW | EDIT,
        What::Menu(Menu::App(_) | Menu::One(..)) => VIEW | ICONS,
        What::Menu(_) => VIEW,
        What::Tip(_) => 0,
        What::Level { .. } => PILL | SOUND,
        What::Note => NOTES | ICONS,
        What::Settings(Page::Ai) => VIEW | EDIT | ICONS | UPDATE | PLAYERS | LIMITS,
        What::Settings(_) | What::Welcome(_) => VIEW | EDIT | ICONS | UPDATE | PLAYERS,
    }
}

/// What a surface is, in two parts: the panel around the list, and the list in it. The month
/// in Home is in neither: opening it only makes the panel taller, painted in place.
pub struct Key {
    shell: String,
    content: String,
}

/// How much of a surface a change replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The same list: paint in place.
    InPlace,
    /// The same panel, another list in it: the chrome stays, only the list cross-fades. An island has no list: what is
    /// different on it cross-fades.
    Content,
    /// Another panel: the whole page cross-fades.
    Page,
}

pub fn change(old: &Key, new: &Key) -> Change {
    if old.shell != new.shell {
        Change::Page
    } else if old.content != new.content {
        Change::Content
    } else {
        Change::InPlace
    }
}

pub fn key(st: &State, w: &What, monitor: isize) -> Key {
    use smooth_core::config::Island as I;
    let (shell, content) = match w {
        What::Island(I::Pill) => (
            match st.pill(monitor) {
                Pill::Media => match &st.track {
                    // Live calls often put their elapsed time in the title.
                    Some(t) if t.duration <= 0.0 => format!("live:{}", t.app),
                    Some(t) => format!("m{}", t.title),
                    None => String::new(),
                },
                Pill::Shot => format!("s{}", st.shot.map_or(0, |s| s.id)),
                Pill::Toast => st.toast.as_ref().map_or(String::new(), |t| format!("t{}{}", t.note.id, t.note.title)),
                Pill::Hint => st.hint.as_ref().map_or(String::new(), |h| format!("h{}{}", h.what, h.how)),
                Pill::Battery => format!("battery{:?}", st.battery_change(monitor, true)),
                Pill::Idle => format!("{:?}", st.cfg.pill.at_rest),
                p => format!("{p:?}"),
            },
            match st.keys {
                _ if st.pill(monitor) != Pill::Media => String::new(),
                Some(k) if k.monitor == monitor && !st.cfg.pill.persistent_keys() => "keys".into(),
                _ => {
                    if bar::singing(st) {
                        "words".into()
                    } else {
                        String::new()
                    }
                }
            },
        ),
        What::Island(i) => (format!("{i:?}"), String::new()),
        What::Note => (st.toast.as_ref().map_or(String::new(), |t| format!("note{}{}", t.note.id, t.note.title)), String::new()),
        What::Home => ("home".into(), format!("{:?}:{:?}:{:?}", st.tab, st.reading().map(|n| n.id), st.reading_todo)),
        What::Processes => ("processes".into(), format!("{:?}:{}", st.process_list.sort, st.process_list.apps_only)),
        // Mixer and tiles have unrelated scrolling lists and different controls.
        What::Quick(Quick::Main) if st.mixer => ("mixer".into(), String::new()),
        What::Quick(Quick::Sound) => ("sound".into(), st.preset_draft.is_some().to_string()),
        What::Widget(I::Notifications) => ("notifications".into(), format!("{:?}", st.reading().map(|n| n.id))),
        What::Widget(I::Todos) => ("todos".into(), format!("{:?}", st.reading_todo)),
        What::Player => ("player".into(), (st.tab == Tab::Lyrics).to_string()),
        What::Clips | What::Shot if st.qr.is_some() => ("read-qr".into(), String::new()),
        What::Clips => (format!("clips{}", st.peek), format!("{:?}", st.sort)),
        // The results are chrome, not a list, and the panel changes size: a page change.
        What::Start => (format!("start{}", st.draft(Field::Search).trim().is_empty()), String::new()),
        What::Update => (format!("update{:?}", std::mem::discriminant(&st.update.stage)), String::new()),
        What::Settings(_) if settings::finding(st) => ("settings".into(), "find".into()),
        What::Settings(p) => ("settings".into(), format!("{p:?}:{}", st.settings_group)),
        What::Menu(Menu::Fonts) => ("fonts".into(), st.draft(Field::Font).to_string()),
        What::Tip(_) => ("tip".into(), String::new()),
        w => (format!("{w:?}"), String::new()),
    };
    Key { shell, content }
}

fn protected_size(ctx: Ctx) -> (f32, f32) {
    let w = (ctx.w - 32.0).clamp(240.0, 380.0).min(ctx.w);
    let h = (ctx.h - 32.0).clamp(118.0, 140.0).min(ctx.h);
    (w, h)
}

/// Size in units of the interface, before scaling.
pub fn size(st: &State, sh: &Shared, ctx: Ctx, w: &What) -> (f32, f32) {
    use smooth_core::config::Island;
    if hidden_panel(st, ctx.monitor, w) {
        return protected_size(ctx);
    }
    match w {
        What::Island(Island::Pill) => {
            let (w, h) = bar::size(st, sh, ctx, Island::Pill);
            (w.max(bar::pill_width(st, ctx.monitor)), h)
        }
        What::Island(i) => bar::size(st, sh, ctx, *i),
        What::Home => home::size(st, ctx),
        What::Player => home::player_size(st),
        What::Calendar => home::month_size(st, ctx),
        What::Start => start::size(st, ctx),
        What::Run => ((ctx.w - 32.).clamp(320., 480.).min(ctx.w), 172.),
        What::StartFolder(_) => start::folder_size(st, ctx),
        What::BarFolder(id) => folder::size(st, ctx, *id),
        What::Code => bar::CODE_SIZE,
        What::Clips | What::Shot if st.qr.is_some() => (380., 264.),
        What::Clips => clips::size(ctx),
        What::Shot => clips::shot_size(st),
        What::Update => update::size(st, sh, ctx),
        What::Switcher => switcher::size(st, ctx),
        What::Quick(q) => quick::size(st, ctx, *q),
        What::Widget(_) | What::Meters | What::Processes | What::Weather | What::Windows(_) => widgets::size_with(st, Some(sh), ctx, w),
        What::Carried(_) => widgets::PREVIEW,
        What::Menu(m) => menu::size(st, sh, ctx, m),
        What::Note => note::size(st, sh, ctx),
        What::Level { .. } => {
            use smooth_core::config::LevelAt;
            if matches!(st.cfg.pill.levels, LevelAt::Left | LevelAt::Right) {
                (46., 210_f32.min(ctx.h))
            } else {
                (246_f32.min(ctx.w), 46.)
            }
        }
        What::Tip(t) => {
            if tabular_tip(t) {
                let measure = |s: &str| sh.measure(s, 12.5, 600, None).0.ceil();
                let w = t
                    .lines()
                    .map(|line| match line.split_once('\t') {
                        Some((place, time)) => measure(place) + measure(time) + 28.,
                        None => measure(line),
                    })
                    .fold(0., f32::max);
                return ((w + 22.).min(ctx.w - 16.), 14. + t.lines().count() as f32 * 21.);
            }
            let width = sh.measure(t, 12.5, 400, None).0.ceil();
            let available = (ctx.w - 48.).clamp(64., 640.).floor();
            let is_swatch = swatch(t).is_some();
            if !is_swatch && (width > available || t.contains('\n')) {
                let wrap_w = width.clamp(1., available);
                let h = sh.measure(t, 12.5, 400, Some(wrap_w)).1;
                let max_h = if smooth_core::jumps::drive_path(t) { (ctx.h - 24.).max(30.) } else { (ctx.h - 24.).clamp(30., 240.) };
                (wrap_w + 22., (h.ceil() + 14.).clamp(30., max_h))
            } else {
                (width.min(640.) + 22. + if is_swatch { 22. } else { 0. }, 30.)
            }
        }
        What::Settings(_) => (settings::W.min(ctx.w - 24.0), settings::H.min(ctx.h - 90.0)),
        What::Welcome(_) => welcome::SIZE,
    }
}

/// Whether one simply takes the place of the other, as colours under a moving pointer do.
pub fn flows(a: &What, b: &What) -> bool {
    matches!((a, b), (What::Tip(a), What::Tip(b)) if swatch(a).is_some() && swatch(b).is_some())
}
/// A tip that names a colour shows it too.
fn swatch(t: &str) -> Option<smooth_core::color::Color> {
    t.starts_with('#').then(|| smooth_core::color::Color::parse(t)).flatten()
}

/// Corner radius of the glass.
pub fn radius(st: &State, w: &What, h: f32) -> f32 {
    let round = match w {
        What::Island(_) => (h / 2.0).min(24.0),
        What::Menu(_) | What::Widget(smooth_core::config::Island::Tray) => 18.0,
        What::Carried(_) => 15.0,
        What::Tip(_) => 11.0,
        What::Level { .. } => 23.,
        What::Note if st.notice_corner() == smooth_core::config::Corner::TopIsland => {
            if h <= note::ISLAND_H + 1. {
                h / 2.
            } else {
                28.
            }
        }
        What::Widget(_) | What::BarFolder(_) | What::Meters | What::Processes | What::Weather | What::Calendar | What::Windows(_) | What::Note => 24.0,
        _ => 28.0,
    };
    let percent = match w {
        What::Island(i) => st.cfg.bar.styles.get(i).and_then(|s| s.corners).map(|n| n.min(100) as f32),
        _ => None,
    };
    round * percent.unwrap_or(st.cfg.look.corners) / 100.0
}

fn protected(ui: &mut Ui, area: smooth_core::Rect) {
    use crate::ui::g;
    use smooth_core::i18n::tr;
    let title = tr("Previews hidden on this screen");
    if area.h < 104.0 || area.w < 180.0 {
        ui.center(title, area, 13.0, 600, ui.c.dim);
    } else {
        ui.empty(area, g::SHIELD, title, tr("Manage preview privacy in Quick settings"));
    }
}

fn hidden_panel(st: &State, monitor: isize, w: &What) -> bool {
    (matches!(w, What::Clips | What::Shot | What::Code | What::Note | What::Menu(Menu::Stash(_))) || matches!(w, What::Widget(smooth_core::config::Island::Ai)) && st.sessions.list().next().is_some())
        && st.private_previews(monitor)
}

pub fn draw(ui: &mut Ui, w: &What) {
    if matches!(w, What::Island(_)) && ui.st.use_cleartype() {
        ui.p.ground(Some(ui.st.glass_palette(w).ground()));
    }
    if hidden_panel(ui.st, ui.ctx.monitor, w) {
        return protected(ui, ui.p.area());
    }
    if let Some(scan) = ui.st.qr.as_ref().filter(|_| matches!(w, What::Clips | What::Shot)) {
        return clips::qr_result(ui, scan);
    }
    match w {
        What::Island(i) => bar::draw(ui, *i),
        What::Home => home::draw(ui),
        What::Player => home::draw_player(ui),
        What::Calendar => home::month(ui),
        What::Start => start::draw(ui),
        What::Run => run::draw(ui),
        What::StartFolder(_) => start::folder(ui),
        What::BarFolder(id) => folder::draw(ui, *id),
        What::Code => bar::code(ui),
        What::Clips => clips::draw(ui),
        What::Shot => clips::shot(ui),
        What::Update => update::draw(ui),
        What::Switcher => switcher::draw(ui),
        What::Quick(q) => quick::draw(ui, *q),
        What::Widget(_) | What::Meters | What::Processes | What::Weather | What::Windows(_) | What::Carried(_) => widgets::draw(ui, w),
        What::Menu(m) => menu::draw(ui, m),
        What::Note => note::draw(ui),
        What::Level { light } => bar::level_hud(ui, *light),
        What::Tip(t) => {
            let mut a = ui.p.area();
            if let Some(c) = swatch(t) {
                a.cut_left(9.0);
                ui.p.fill(a.cut_left(16.0).center(16.0, 16.0), 5.0, c);
            }
            if tabular_tip(t) {
                let mut area = a.inset(11., 7.);
                let mut lines = t.lines();
                if let Some(date) = lines.next() {
                    ui.text(date, area.cut_top(21.), 12.5, 600, ui.c.text);
                }
                for line in lines {
                    if let Some((city, time)) = line.split_once('\t') {
                        let mut row = area.cut_top(21.);
                        let w = ui.p.measure(time, 12.5, 600).ceil() + 2.;
                        let value = row.cut_right(w.min(row.w));
                        row.cut_right(10.);
                        ui.text(city, row, 12.5, 400, ui.c.dim);
                        ui.right(time, value, 12.5, 600, ui.c.text);
                    }
                }
            } else if a.h > 30. || t.contains('\n') {
                ui.para(t, a.inset(11., 7.), 12.5, ui.c.text);
            } else {
                ui.center(t, a.inset(6.0, 0.0), 12.5, 400, ui.c.text);
            }
        }
        What::Settings(p) => settings::draw(ui, *p),
        What::Welcome(n) => welcome::draw(ui, *n),
    }
}

fn tabular_tip(t: &str) -> bool {
    use smooth_core::i18n::tr;
    if !t.contains('\t') {
        return false;
    }
    if t.lines().next() == Some(tr("Meters")) {
        return (2..=6).contains(&t.lines().count()) && t.lines().skip(1).all(|line| line.contains('\t'));
    }
    (2..=7).contains(&t.lines().count())
        && t.lines()
            .skip(1)
            .all(|s| s.split_once('\t').is_some_and(|(name, value)| value.contains("  UTC") || [tr("Chinese lunar calendar"), tr("Civil Hijri"), tr("Bengali calendar")].contains(&name)))
}

pub use bar::singing;
pub use home::{crowded_out, day, day_row};
/// The scrolled part, if `draw` declared one. The area is as wide as the window onto it.
pub fn body(ui: &mut Ui, w: &What) {
    if hidden_panel(ui.st, ui.ctx.monitor, w) {
        return;
    }
    if let Some(scan) = ui.st.qr.as_ref().filter(|_| matches!(w, What::Clips | What::Shot)) {
        if let Some(text) = scan.text() {
            clips::qr_body(ui, text);
        }
        return;
    }
    match w {
        What::Home | What::Player => home::body(ui),
        What::Widget(smooth_core::config::Island::Todos) => home::list_body(ui, Tab::Todo),
        What::Widget(smooth_core::config::Island::Notifications) => home::list_body(ui, Tab::Notes),
        What::Start => start::body(ui),
        What::StartFolder(_) => start::folder_body(ui),
        What::BarFolder(id) => folder::body(ui, *id),
        What::Clips => clips::body(ui),
        What::Quick(q) => quick::body(ui, *q),
        What::Settings(p) => settings::body(ui, *p),
        What::Update => update::body(ui),
        What::Menu(m) => menu::body(ui, m),
        What::Widget(_) | What::Meters | What::Processes | What::Weather | What::Windows(_) => widgets::body(ui, w),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_tips_wrap_on_small_displays_without_covering_the_screen() {
        use crate::ui::tests::{screen, state, Easel};
        let (st, e) = (state(), Easel::new());
        let ctx = Ctx { w: 340., ..screen(768.) };
        let bounds = |text: &str| size(&st, &e.gfx.shared, ctx, &What::Tip(text.into()));
        assert_eq!(bounds("Paint").1, 30.);
        let (w, h) = bounds("Creative Studio – Professional Animation Edition 2027 · 专业版");
        assert!(w < ctx.w && h > 30.);
        assert!(bounds("Line one\nLine two").1 > 30.);
        assert!(bounds(&"Very long name ".repeat(100)).1 <= 240.);
    }
    #[test]
    fn run_panel_history_controls_are_available_only_on_nonprivate_displays() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.displays = [(1, "desk"), (2, "tv")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.cfg.bar.on_screen("tv", |s| s.private_previews = true);
        st.run_history.remember(0, "notepad".into());
        let line = st.run_history.recall("no", true).unwrap();
        st.drafts.insert(Field::Run, smooth_core::edit::TextBox::new(&line));
        for (monitor, w) in [(1, 320.), (1, 480.), (2, 480.)] {
            let ctx = Ctx { monitor, ..screen(800.) };
            let out = easel.draw(&st, ctx, (w, 172.), |ui| draw(ui, &What::Run));
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Field(Field::Run))));
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Submit(Field::Run))));
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Close)));
            assert_eq!(out.spots.iter().any(|s| matches!(s.act, Act::EarlierRun)), monitor == 1);
            assert_eq!(out.spots.iter().any(|s| matches!(s.act, Act::ClearRuns)), monitor == 1);
            assert_eq!(out.spots.iter().any(|s| matches!(s.act, Act::ForgetRun) && s.tip.as_deref().unwrap().contains("Shift + Del")), monitor == 1);
            assert!(out.spots.iter().all(|s| s.r.x >= 0. && s.r.right() <= w && s.r.bottom() <= 172.));
        }
    }
    #[test]
    fn private_previews_follow_the_destination_not_the_window_or_active_screen() {
        use crate::ui::{
            tests::{screen, state, Easel},
            Drawn,
        };
        use smooth_core::config::{Island, Several};
        let (mut st, easel) = (state(), Easel::new());
        let sh = smooth_compose::Gfx::fonts().unwrap();
        st.displays = [(1, "desk"), (2, "tv")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.cfg.bar.on_screen("tv", |s| s.private_previews = true);
        st.cfg.bar.several = Several::Apart;
        st.cfg.bar.titles = true;
        st.cfg.bar.labels = true;
        st.cfg.general.switch_close = true;
        st.tasks.push(smooth_core::tasks::Task { id: "notes".into(), windows: vec![1, 2], pinned: true });
        st.monitor = 1;
        st.switch = vec![1, 2];
        st.opening_order = vec![(2, 7), (1, 7)];
        for hwnd in [1, 2] {
            st.owner.insert(hwnd, "notes".into());
            st.wins.push(smooth_platform::wins::Win {
                hwnd,
                title: "Confidential document longer than a thumbnail".into(),
                aumid: "notes".into(),
                exe: String::new(),
                pid: 7,
                topmost: false,
                minimized: hwnd == 2,
                monitor: 1,
            });
        }
        for what in [What::Windows("notes".into()), What::Carried(1), What::Switcher, What::Island(Island::Apps)] {
            let paint = |monitor| {
                let ctx = Ctx { monitor, apps: 4, ..screen(1080.) };
                easel.draw(&st, ctx, size(&st, &sh, ctx, &what), |ui| draw(ui, &what))
            };
            let hidden = paint(2);
            assert!(hidden.thumbs.is_empty());
            assert!(hidden.spots.iter().all(|s| !s.label.contains("Confidential") && !s.detail.contains("Confidential") && !s.tip.as_deref().unwrap_or("").contains("Confidential")));
            let ordinary = paint(1);
            if what == What::Island(Island::Apps) {
                let contains_title = |out: &crate::ui::Out| out.sprites.iter().any(|s| matches!(&s.draw, Drawn::Title(t,..) if t.contains("Confidential")));
                assert!(contains_title(&ordinary) && !contains_title(&hidden));
            } else {
                assert!(!ordinary.thumbs.is_empty());
            }
            if matches!(what, What::Windows(_) | What::Switcher) {
                let card = |h| hidden.spots.iter().find(|s| matches!(s.act, Act::Window(w) if w == h)).unwrap();
                assert!(card(1).label.ends_with("· 2") && card(2).label.ends_with("· 1"));
                assert!(hidden.spots.iter().any(|s| matches!(s.act, Act::CloseWindow(1))));
            }
        }
        let found = |st: &State| crate::search::results(st, "Confidential").iter().any(|h| matches!(h.act, Act::Window(_)));
        assert!(found(&st));
        st.monitor = 2;
        assert!(!found(&st));
    }

    #[test]
    fn clipboard_privacy_covers_history_details_and_scans_before_drawing() {
        use crate::ui::tests::{screen, state, Easel};
        use smooth_core::{qr::Scan, stash::StashKind};
        let (mut st, easel) = (state(), Easel::new());
        st.displays = [(1, "desk"), (2, "tv")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.cfg.bar.on_screen("tv", |s| s.private_previews = true);
        st.monitor = 1;
        st.stash.push(StashKind::Image("private.png".into()), 0, None);
        let id = st.stash.items[0].id;
        st.clips = vec![id];
        let paint = |st: &State, monitor, what: What| {
            let ctx = Ctx { monitor, ..screen(680.) };
            easel.draw(st, ctx, clips::size(ctx), |ui| draw(ui, &what))
        };
        assert!(paint(&st, 1, What::Clips).body.is_some());
        for peek in [false, true] {
            st.peek = peek;
            let hidden = paint(&st, 2, What::Clips);
            assert!(hidden.body.is_none() && hidden.spots.is_empty());
        }
        st.qr = Some(QrScan { source: id, turn: 1, result: Some(Scan::Text("Confidential".into())), copied: None });
        for what in [What::Clips, What::Shot, What::Menu(Menu::Stash(id))] {
            let hidden = paint(&st, 2, what);
            assert!(hidden.body.is_none() && hidden.spots.is_empty());
        }
        st.displays[0].mirrors.push("tv".into());
        assert!(paint(&st, 1, What::Clips).spots.is_empty());
        st.cfg.bar.on_screen("tv", |s| s.private_previews = false);
        assert!(paint(&st, 1, What::Clips).spots.iter().any(|s| matches!(s.act, Act::QrCopy)));
        assert!(st.stash.get(id).is_some());
    }

    #[test]
    fn alternate_clock_dates_use_today_while_the_calendar_browses_elsewhere() {
        use smooth_core::config::{Config, DateShows};
        use smooth_core::date::Date;
        let mut st = crate::ui::tests::state();
        st.now = Date::new(2024, 2, 10).at(720);
        st.day = Date::new(2024, 9, 17);
        st.cfg = Config::parse("[home]\nlunar=true\nhijri=true\nbangla=true\n[status]\ndate='lunar'");
        assert_eq!(st.bar_date(st.cfg.status.date), "正月初一");
        let tip = bar::clock_tip(&st, "Today".into(), st.now);
        assert!(tabular_tip(&tip) && tip.contains("甲辰年 正月初一") && !tip.contains("八月十五"));
        assert!(tip.contains(&st.bar_date(DateShows::Hijri)) && tip.contains(&st.bar_date(DateShows::Bangla)));
        st.cfg.status.world = ["China Standard Time", "UTC", "Tokyo Standard Time"].map(String::from);
        let tip = bar::clock_tip(&st, "Today".into(), st.now);
        assert_eq!(tip.lines().count(), 7);
        assert!(tabular_tip(&tip));
        assert!(!tabular_tip("Title\nUnrelated\ttext"));
    }

    #[test]
    fn qr_actions_are_bound_to_the_image_and_never_replace_it() {
        use crate::ui::tests::{screen, state, Easel};
        use smooth_core::{qr::Scan, stash::StashKind};
        let (mut st, ctx, easel) = (state(), screen(680.), Easel::new());
        let image = StashKind::Image("picture.png".into());
        st.stash.push(image.clone(), 0, None);
        let id = st.stash.items[0].id;
        st.shot = Some(Shot { id, until: std::time::Instant::now(), away: false });
        st.clips = vec![id];
        st.reads = Some(true);
        for (what, bounds) in [(What::Shot, (380., 264.)), (What::Clips, clips::size(ctx))] {
            let panel = |s: &State| easel.draw(s, ctx, if s.qr.is_some() { (380., 264.) } else { bounds }, |ui| draw(ui, &what));
            let original = panel(&st);
            let read = original.spots.iter().find(|s| matches!(s.act, Act::ReadQr(i) if i == id)).unwrap();
            assert!(original.spots.iter().any(|s| matches!(s.act, Act::Words(_))));
            assert_eq!(original.spots.iter().filter(|s| s.r.contains(read.r.cx(), read.r.cy())).count(), 1);
            st.qr = Some(QrScan { source: id, turn: 7, result: None, copied: None });
            for result in [None, Some(Scan::Missing), Some(Scan::Hidden), Some(Scan::Unreadable)] {
                st.qr.as_mut().unwrap().result = result;
                let out = panel(&st);
                assert!(out.body.is_none());
                assert!(matches!(out.spots.as_slice(), [s] if matches!(s.act, Act::QrBack)));
            }
            st.qr.as_mut().unwrap().result = Some(Scan::Text("One line of text\n".repeat(50)));
            let out = panel(&st);
            let (area, height) = out.body.unwrap();
            assert!(height > area.h);
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::QrCopy) && s.r.y >= area.bottom()));
            assert!(!out.spots.iter().any(|s| matches!(s.act, Act::QrOpen)));
            st.qr.as_mut().unwrap().result = Some(Scan::Text("https://example.org/".into()));
            assert!(panel(&st).spots.iter().any(|s| matches!(s.act, Act::QrOpen)));
            st.qr = None;
            assert_eq!(st.stash.get(id).unwrap().kind, image);
        }
    }

    #[test]
    fn only_the_list_changes_under_the_same_chrome() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let home = key(&st, &What::Home, 0);
        st.tab = Tab::Todo;
        let todo = key(&st, &What::Home, 0);
        assert_eq!(change(&home, &todo), Change::Content);
        st.month = true;
        assert_eq!(change(&todo, &key(&st, &What::Home, 0)), Change::InPlace);
        assert_eq!(change(&key(&st, &What::Settings(Page::General), 0), &key(&st, &What::Settings(Page::Look), 0)), Change::Content);
        let clips = key(&st, &What::Clips, 0);
        st.sort = smooth_core::stash::Sort::Pictures;
        assert_eq!(change(&clips, &key(&st, &What::Clips, 0)), Change::Content);
        let start = key(&st, &What::Start, 0);
        st.start_folder = Some(1);
        assert_eq!(change(&start, &key(&st, &What::Start, 0)), Change::InPlace);
        assert_eq!(change(&key(&st, &What::Quick(Quick::Main), 0), &key(&st, &What::Quick(Quick::Wifi), 0)), Change::Page);
        let quick = key(&st, &What::Quick(Quick::Main), 0);
        st.mixer = true;
        assert_eq!(change(&quick, &key(&st, &What::Quick(Quick::Main), 0)), Change::Page);
        assert_eq!(change(&key(&st, &What::Welcome(0), 0), &key(&st, &What::Welcome(1), 0)), Change::Page);
        assert_eq!(change(&home, &key(&st, &What::Settings(Page::General), 0)), Change::Page);
        let tip = |t: &str| What::Tip(t.into());
        assert_eq!(change(&key(&st, &tip("12 MB/s"), 0), &key(&st, &tip("13 MB/s"), 0)), Change::InPlace);
        assert!(flows(&tip("#ff0000"), &tip("#ff0011")) && !flows(&tip("One icon"), &tip("Another")));
        let pill = |st: &State, monitor| key(st, &What::Island(smooth_core::config::Island::Pill), monitor);
        st.track = Some(crate::state::tests::track("player", true));
        let plain = pill(&st, 1);
        st.keys = Some(Keys { monitor: 1, width: 200.0, hold: false });
        assert_eq!((change(&plain, &pill(&st, 1)), change(&plain, &pill(&st, 2))), (Change::Content, Change::InPlace));
        // The words take the place of the title, and that of the next line is no news.
        let line = |at| smooth_core::lyrics::Line { at, text: "La".into() };
        st.lyrics = Some([line(0.0), line(1.0)].into());
        let words = pill(&st, 2);
        assert_eq!((change(&plain, &words), change(&words, &pill(&st, 1))), (Change::Content, Change::Content));
        st.track.as_mut().unwrap().position = 1.5;
        assert_eq!(change(&words, &pill(&st, 2)), Change::InPlace);
    }
}
