//! Settings. Each page is a list of rows; every change applies at once.
use super::bar::{limit, utc};
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::*;
use smooth_core::date::minutes;
use smooth_core::i18n::{english, percent, plural, tr};
use smooth_core::release::Version;
use smooth_core::search::mentions;
use smooth_core::stash::Stash;
use smooth_core::tasks::Aside;
use smooth_core::usage::seats;
use smooth_core::{rect, Rect};
use std::rc::Rc;

const GROUP_NAV: f32 = 176.;
pub const W: f32 = 880.0 + GROUP_NAV;
pub const H: f32 = 620.0;
const NAV: f32 = 216.0;
const ROW_PAD: f32 = 16.0;
const ROW_RADIUS: f32 = 14.0;

fn page(p: Page) -> (char, &'static str) {
    match p {
        Page::General => (g::SETTINGS, tr("General")),
        Page::Look => (g::BRUSH, tr("Appearance")),
        Page::Bar => (g::BAR, tr("Bar")),
        Page::Islands => (g::ISLANDS, tr("Islands")),
        Page::Apps => (g::APPS, tr("Apps and windows")),
        Page::Home => (g::HOME, tr("Home panel")),
        Page::Quick => (g::SLIDERS, tr("Quick settings")),
        Page::Search => (g::SEARCH, tr("Start and search")),
        Page::Alerts => (g::BELL, tr("Notifications")),
        Page::Keys => (g::KEYBOARD, tr("Shortcuts")),
        Page::Ai => (g::BOLT, tr("AI limits")),
        Page::Feeds => (g::GLOBE, tr("Weather and accounts")),
        Page::Privacy => (g::SHIELD, tr("Privacy")),
        Page::About => (g::INFO, tr("About")),
    }
}

pub fn draw(ui: &mut Ui, p: Page) {
    let c = ui.c;
    let mut a = ui.p.area();
    let mut nav = a.cut_left(NAV).inset(12.0, 14.0);
    let mut top = nav.cut_top(46.0);
    top.cut_left(8.0);
    mark(ui, top.cut_left(22.0).center(20.0, 20.0));
    top.cut_left(10.0);
    ui.text(smooth_core::APP, top, 15.0, 600, c.text);
    nav.cut_top(4.0);
    ui.field(nav.cut_top(34.0), Field::Find, tr("Find a setting"), Some(g::SEARCH), 13.0);
    nav.cut_top(8.0);
    let step = (nav.h / Page::ALL.len() as f32).min(38.0);
    let finding = finding(ui.st);
    for x in Page::ALL {
        let r = nav.cut_top(step).inset(0.0, 1.0);
        let on = x == p && !finding;
        let (gl, name) = page(x);
        if on {
            ui.out.ring = Some((r, 12.0));
        }
        ui.spot(r, name, 12.0, Act::SettingsPage(x)).role = Role::Radio(on);
        let mut q = r.inset(11.0, 0.0);
        ui.p.icon(gl, q.cut_left(18.0), 15.0, if on { c.accent } else { c.dim });
        q.cut_left(11.0);
        ui.text(name, q, 13.0, if on { 600 } else { 400 }, c.text);
        if x == Page::About && ui.st.update.newer().is_some() {
            ui.p.circle(r.right() - 14.0, r.cy(), 3.5, c.accent);
        }
    }
    ui.p.fill(rect(a.x, a.y + 16.0, 1.0, a.h - 32.0), 0.0, c.line);
    let mut title = if finding { tr("Find a setting") } else { page(p).1 };
    // Measure wrapped notes at the same width as the scrolling body.
    let wide = !finding && p != Page::About && a.w >= 816.;
    let measure = |ui: &mut Ui, w| fill(ui, rect(0., 0., w - 52., 1e5), true, p);
    let (mut left, groups) = measure(ui, if wide { a.w - GROUP_NAV } else { a.w });
    if wide && groups.len() > 1 {
        let col = a.cut_left(GROUP_NAV);
        ui.p.fill(rect(col.right() - 1., col.y + 16., 1., col.h - 32.), 0., c.line);
        let mut inner = col.inset(12., 16.);
        ui.text(page(p).1, inner.cut_top(42.).inset(10., 0.), 13., 600, c.dim);
        inner.cut_top(8.);
        let step = (inner.h / (groups.len() + 1) as f32).min(40.);
        for (n, label) in std::iter::once(tr("All")).chain(groups.iter().copied()).enumerate() {
            let r = inner.cut_top(step).inset(0., 2.);
            let on = ui.st.settings_group == n;
            if on {
                title = label;
                ui.chosen(r, 10., 0.12);
                ui.p.fill(rect(r.x + 3., r.cy() - 7., 3., 14.), 1.5, c.accent);
            }
            ui.spot(r, label, 10., Act::SettingsGroup(n)).role = Role::Radio(on);
            let (weight, fg) = if on { (600, c.text) } else { (400, c.dim) };
            ui.text(label, r.inset(14., 0.), 13., weight, fg);
        }
    } else if wide {
        // A single monitor's overrides don't have subpages.
        left = measure(ui, a.w).0;
    }
    let mut a = a.inset(26.0, 16.0);
    let mut head = a.cut_top(42.0);
    ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    ui.text(title, head, 20.0, 600, c.text);
    a.cut_top(8.0);
    let h = 1e5 - left;
    if !wide && groups.len() > 1 {
        let labels = std::iter::once(tr("All")).chain(groups);
        let items: Vec<_> = labels.enumerate().map(|(n, label)| (label.to_string(), ui.st.settings_group == n, Act::SettingsGroup(n))).collect();
        // Keep the tabs outside the scroll clip. Longer translations get another row.
        let widest = items.iter().map(|i| ui.p.measure(&i.0, 12.5, 600)).fold(0., f32::max) + 16.;
        let rows = (items.len() as f32 * widest / a.w).ceil().clamp(1., 3.) as usize;
        for row in items.chunks(items.len().div_ceil(rows)) {
            ui.segments(a.cut_top(38.), row);
            a.cut_top(6.);
        }
    }
    if finding && h == 0.0 {
        ui.center(tr("Nothing found"), a.center(a.w, 60.0), 13.5, 400, c.dim);
    }
    ui.out.body = Some((a, h + 12.0));
}

pub fn body(ui: &mut Ui, p: Page) {
    let a = ui.p.area();
    fill(ui, a, false, p);
}

/// Whether something is looked for, instead of a page being shown.
pub fn finding(st: &State) -> bool {
    !st.draft(Field::Find).trim().is_empty()
}
/// Collect navigation in the measuring pass, in the same order as the rows.
fn fill(ui: &mut Ui, a: Rect, dry: bool, p: Page) -> (f32, Vec<&'static str>) {
    let mut l = List { ui, a, dry, warn: false, lost: None, find: None, groups: vec![], hidden: false };
    if !finding(l.ui.st) {
        rows(&mut l, p);
        return (l.a.h, l.groups);
    }
    for p in Page::ALL {
        l.find = Some(Find::new(p));
        rows(&mut l, p);
    }
    (l.a.h, l.groups)
}

struct List<'u, 'a, 'p> {
    ui: &'u mut Ui<'a, 'p>,
    a: Rect,
    dry: bool,
    /// What the next row says below its title is a warning.
    warn: bool,
    /// The islands without room on the screen the settings are on, once somebody has asked.
    lost: Option<Vec<Island>>,
    /// Set while only the rows are wanted that have to do with what is looked for.
    find: Option<Find>,
    groups: Vec<&'static str>,
    hidden: bool,
}
struct Find {
    page: Page,
    index: usize,
    headed: bool,
    group: &'static str,
    section: &'static str,
}
impl Find {
    fn new(page: Page) -> Self {
        Self { page, index: 0, headed: false, group: "", section: "" }
    }
}

type Pick<'x> = (&'x str, bool, Change);

impl List<'_, '_, '_> {
    fn group(&mut self, name: &'static str) {
        if let Some(find) = &mut self.find {
            find.index += 1;
            find.headed = false;
            find.group = name;
            find.section = name;
            return;
        }
        self.groups.push(name);
        let active = self.ui.st.settings_group;
        self.hidden = active != 0 && active != self.groups.len();
    }
    fn section(&mut self, s: &'static str) {
        if self.hidden || self.ui.st.settings_group != 0 && self.groups.last() == Some(&s) {
            return;
        }
        if let Some(f) = &mut self.find {
            f.section = s;
            return;
        }
        self.a.cut_top(8.0);
        let r = self.a.cut_top(28.0);
        if !self.dry {
            self.ui.text(s, r.inset(4.0, 0.0), 12.5, 600, self.ui.c.dim);
        }
    }
    /// Put a link to the exact tab above its first matching row.
    fn wanted(&mut self, title: &str, sub: &str) -> bool {
        let Some(f) = &mut self.find else { return !self.hidden };
        // Those who read about a setting in English find it in every language.
        let texts = [title, sub, f.section, f.group].map(|t| [t, english(t).unwrap_or("")]).concat();
        if !mentions(self.ui.st.draft(Field::Find), &texts) {
            return false;
        }
        if !f.headed {
            f.headed = true;
            self.a.cut_top(8.0);
            let r = self.a.cut_top(28.0);
            if !self.dry {
                let (name, c) = (page(f.page).1, self.ui.c);
                let label = if f.group.is_empty() || f.group == name { name.to_owned() } else { format!("{name} › {}", f.group) };
                let w = (self.ui.p.measure(&label, 12.5, 600) + 30.).min(r.w + 4.);
                let hit = rect(r.x - 4., r.y, w, r.h);
                self.ui.spot(hit, &label, 9., Act::OpenSettingsGroup(f.page, f.index));
                self.ui.text(&label, rect(hit.x + 8., hit.y, (hit.w - 30.).max(0.), hit.h), 12.5, 600, c.dim);
                self.ui.p.icon(g::RIGHT, rect(hit.right() - 18., hit.y, 12., hit.h), 9., c.dim);
            }
        }
        true
    }
    /// Inline controls use the padded content area. A switch uses the entire card.
    fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.card(title, sub, ctl).map(|r| r.inset(ROW_PAD, 0.0))
    }
    fn card(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        let warn = std::mem::take(&mut self.warn);
        if !self.wanted(title, sub) {
            return None;
        }
        // Away from its page a row says where it belongs. There is a network island and a symbol for the network.
        let sub = self.find.as_ref().filter(|_| sub.is_empty()).map_or(sub, |f| f.section);
        let r = self.a.cut_top(if sub.is_empty() { 50.0 } else { 62.0 }).inset(0.0, 3.0);
        if self.dry {
            return None;
        }
        let c = self.ui.c;
        self.ui.plate(r, ROW_RADIUS, c.card);
        let q = r.inset(ROW_PAD, 0.0);
        let w = q.w - ctl - 14.0;
        if sub.is_empty() {
            self.ui.text(title, rect(q.x, q.y, w, q.h), 13.5, 400, c.text);
        } else {
            self.ui.text(title, rect(q.x, q.y + 9.0, w, 20.0), 13.5, 400, c.text);
            self.ui.text(sub, rect(q.x, q.y + 29.0, w, 18.0), 12.0, 400, if warn { c.warn } else { c.faint });
        }
        Some(r)
    }
    /// What to say about an island on the screen the settings are on: nothing, or that it has no room there.
    fn room(&mut self, i: Island) -> &'static str {
        let ui = &self.ui;
        self.warn = self.lost.get_or_insert_with(|| crate::layout::no_room(ui.st, ui.p.shared(), ui.ctx)).contains(&i);
        if self.warn {
            tr("Not enough room on this screen")
        } else if i == Island::Progress {
            tr("Downloads and copies reported to the taskbar")
        } else {
            ""
        }
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, f: fn(&mut Config)) {
        self.switch(title, sub, on, Act::Set(Rc::new(f)));
    }
    fn switch(&mut self, title: &str, sub: &str, on: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 44.0) {
            self.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, title, act);
        }
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        self.choose(title, sub, &items.iter().map(|(l, on, f)| (l.to_string(), *on, Act::Set(f.clone()))).collect::<Vec<_>>());
    }
    fn choose(&mut self, title: &str, sub: &str, items: &[(String, bool, Act)]) {
        let texts = items.iter().map(|i| self.ui.p.measure(&i.0, 12.5, 600) + 26.0);
        let (sum, widest) = texts.fold((0.0, 0.0), |(sum, widest): (f32, f32), w| (sum + w, widest.max(w)));
        // Where equal parts take too much, `segments` shares by need, and the rest is for the words beside it.
        let most = (self.a.w - 2.0 * ROW_PAD) * 0.62;
        let even = widest * items.len() as f32;
        let w = if even <= most { even } else { sum.min(most) };
        let Some(q) = self.row(title, sub, w) else { return };
        let r = rect(q.right() - w, q.cy() - 17.0, w, 34.0);
        let from = self.ui.out.spots.len();
        self.ui.segments(r, items);
        // Whoever cannot see the row hears which one it is.
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    /// A choice among many, which opens as a menu under the pointer.
    fn select(&mut self, title: &str, sub: &str, label: &str, widest: f32, menu: Menu) {
        let w = (widest + 68.0).min((self.a.w - 2.0 * ROW_PAD) * 0.5);
        let Some(q) = self.row(title, sub, w) else { return };
        let r = rect(q.right() - w, q.cy() - 16.0, w, 32.0);
        self.ui.p.icon(g::DOWN, rect(r.right() - 30.0, r.y, 20.0, r.h), 12.0, self.ui.c.dim);
        self.ui.button(r.inset(0.0, 0.0), None, label, Kind::Normal, Act::Open(What::Menu(menu))).detail = title.into();
    }
    /// A slider with the number it stands for.
    fn amount(&mut self, title: &str, label: &str, at: f32, slide: Slide) {
        self.amount_with_hint(title, "", label, at, slide);
    }
    fn amount_with_hint(&mut self, title: &str, hint: &str, label: &str, at: f32, slide: Slide) {
        let label_w = if matches!(slide, Slide::PreviewSize | Slide::StartHeight) { 116.0 } else { 58.0 };
        let Some(q) = self.row(title, hint, 192.0 + label_w) else { return };
        self.ui.slider(rect(q.right() - label_w - 140.0, q.cy() - 14.0, 132.0, 28.0), at, None, title, slide);
        let color = self.ui.c.text;
        self.ui.right(label, rect(q.right() - label_w, q.y, label_w, q.h), 12.5, 400, color);
    }
    fn button(&mut self, title: &str, sub: &str, label: &str, act: Act) {
        let w = self.ui.p.measure(label, 13.0, 600) + 32.0;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail =
                [title, sub].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
        }
    }
    fn field(&mut self, title: &str, sub: &str, f: Field, hint: &str) {
        let w = (self.a.w - 2.0 * ROW_PAD) * 0.36;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.field(rect(q.right() - w, q.cy() - 17.0, w, 34.0), f, hint, None, 13.0);
            if let Some(s) = self.ui.out.spots.last_mut() {
                s.detail = title.into();
            }
        }
    }
    fn note(&mut self, s: &str) {
        if self.hidden || self.find.is_some() {
            return;
        }
        let w = self.a.w - 8.0;
        let h = self.ui.p.shared().measure(s, 12.5, 400, Some(w)).1;
        let r = self.a.cut_top(h + 12.0);
        if !self.dry {
            self.ui.para(s, rect(r.x + 4.0, r.y + 4.0, w, h), 12.5, self.ui.c.dim);
        }
    }
}

macro_rules! picks {
    ($cur:expr, $a:ident . $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b = $val) as Change)),+]
    };
}

/// A way to show the date is called what it looks like today.
pub fn date_name(st: &State, d: DateShows) -> String {
    match d {
        DateShows::Off => tr("Off").into(),
        DateShows::Lunar => format!("{} ({})", tr("Chinese lunar calendar"), st.bar_date(d)),
        DateShows::Hijri => format!("{} ({})", tr("Civil Hijri"), st.bar_date(d)),
        DateShows::Bangla => format!("{} ({})", tr("Bengali calendar"), st.bar_date(d)),
        _ => st.bar_date(d),
    }
}

pub fn meter_modes() -> [(Option<Meters>, &'static str); 8] {
    [
        (Some(Meters::Full), tr("Full")),
        (Some(Meters::Tight), tr("Full with tighter spacing")),
        (Some(Meters::Compact), tr("Compact")),
        (Some(Meters::Number), tr("Only the number")),
        (Some(Meters::Icons), tr("Icons")),
        (None, tr("Combine meters")),
        (Some(Meters::Together), tr("Ring overview")),
        (Some(Meters::Single), tr("One icon · hover for readings")),
    ]
}

/// The ways of the pill to rest, with their names.
pub fn at_rest() -> [(AtRest, &'static str); 6] {
    [
        (AtRest::Greeting, tr("Greeting")),
        (AtRest::Date, tr("Date")),
        (AtRest::Weather, tr("Weather")),
        (AtRest::Words, tr("Your own words")),
        (AtRest::Dot, tr("Only a dot")),
        (AtRest::Nothing, tr("Nothing")),
    ]
}

pub fn island_name(i: Island) -> &'static str {
    match i {
        Island::AppMenu => smooth_core::APP,
        Island::Status => tr("Clock and status"),
        Island::Clock => tr("Separate clock"),
        Island::Notifications => tr("Notifications"),
        Island::Clipboard => tr("Clipboard"),
        Island::Todos => tr("To do"),
        Island::Music => tr("Music"),
        Island::Brightness => tr("Brightness"),
        Island::Microphone => tr("Microphone"),
        Island::TouchKeyboard => tr("Touch keyboard"),
        Island::Batteries => tr("Batteries of devices"),
        Island::Tray => tr("Tray icons"),
        Island::Desktops => tr("Virtual desktops"),
        Island::Start => tr("Start button"),
        Island::SearchButton => tr("Search"),
        Island::TaskView => tr("Task View"),
        Island::Switcher => tr("Switch windows"),
        Island::Pill => tr("Pill"),
        Island::Apps => tr("Apps"),
        Island::Memory => tr("Memory"),
        Island::Cpu => tr("Processor"),
        Island::Gpu => tr("Graphics card"),
        Island::Disk => tr("Disks"),
        Island::Network => tr("Network"),
        Island::Ai => tr("AI limits"),
        Island::Github => "GitHub",
        Island::ScreenTime => tr("Screen time"),
        Island::Progress => tr("Task progress"),
        Island::Wallpaper => tr("Wallpaper"),
        Island::RecycleBin => tr("Recycle Bin"),
        Island::ShowDesktop => tr("Show desktop"),
    }
}

/// The keys whose settings are on a page.
fn keys_of(p: Page) -> &'static [&'static str] {
    match p {
        Page::General => &[
            "general.language",
            "general.size",
            "bar.text_size",
            "general.clock",
            "general.week_starts_monday",
            "general.replace_taskbar",
            "general.release_on_sleep",
            "games.step_aside",
            "tools.task_manager",
            "tools.file_manager",
            "tools.settings",
            "tools.search",
        ],
        Page::Look => &[
            "look.theme",
            "look.wallpaper_folder",
            "look.glass",
            "look.tint",
            "bar.island_gap",
            "look.shadows",
            "look.shadow_size",
            "look.shadow_offset",
            "look.shadow_colour",
            "look.corners",
            "look.border",
            "look.border_width",
            "look.border_colour",
            "look.accent",
            "look.auto_accent",
            "look.colour",
            "look.font",
            "look.animations",
            "look.slide_hover",
            "look.style",
            "look.speed",
            "look.marquee",
            "look.scrollbars",
            "look.saving",
            "look.album_colour",
        ],
        Page::Bar => &[
            "bar.edge",
            "bar.split",
            "bar.classic_split",
            "bar.all_screens",
            "bar.follow_active",
            "bar.screens",
            "bar.apps_on",
            "bar.open_here",
            "bar.floating_panels",
            "bar.hide",
            "bar.hide_delay",
            "bar.show_delay",
            "bar.reveal_alerts",
            "bar.edge_glow",
            "bar.edge_glow_apps",
            "bar.edge_glow_seconds",
            "bar.click_edge",
            "bar.fullscreen_edge",
            "bar.keep_clock",
            "bar.keep_visible",
            "bar.kept_opacity",
            "bar.line",
            "bar.reserve_space",
            "bar.native_edge",
            "bar.flush",
            "bar.window_gap",
            "bar.pixel_shift",
            "bar.distance",
            "bar.strip_distance",
            "bar.middle_align",
            "bar.auto_focus_layout",
            "bar.center_pill",
            "bar.wide",
            "bar.backing",
            "bar.backing_style",
            "bar.shadow",
            "bar.locked",
            "bar.scrolling",
            "bar.wrap_desks",
            "bar.hot_corners",
            "bar.corner_delay",
        ],
        Page::Islands => &[
            "bar.order",
            "bar.left",
            "bar.right",
            "bar.opposite",
            "bar.alternate",
            "bar.desktop_by_apps",
            "bar.desktop_on_hover",
            "bar.desktop_invisible",
            "bar.mic_label",
            "bar.meters",
            "bar.combine",
            "bar.memory_alert",
            "bar.cpu_alert",
            "bar.hide_empty_notifications",
            "bar.screen_session",
            "bar.hide_screen_icons",
            "bar.styles",
            "bar.disk",
            "bar.storage_button",
            "bar.drive",
            "bar.temperature_drive",
            "bar.adapter",
            "bar.data_usage",
            "bar.graphics_card",
            "bar.bits",
            "bar.gpu",
            "bar.desktops",
            "bar.tray_arrow",
            "bar.tray_all",
            "status.seconds",
            "status.world",
            "status.date",
            "status.two_lines",
            "status.reverse_date",
            "status.calendar",
            "status.hidden",
            "status.battery_percent",
            "status.battery_icon",
            "status.battery_news",
            "status.battery_place",
            "status.battery_seconds",
            "status.device_alerts",
            "status.muted_devices",
            "status.devices",
            "tools.battery_hub",
            "status.keyboard",
            "status.compact_language",
            "status.compact_icons",
            "status.monochrome_battery",
            "status.keyboard_name",
            "status.keyboard_case",
            "status.keyboard_pill",
            "pill.at_rest",
            "pill.visible",
            "pill.position",
            "pill.over_full",
            "pill.playful",
            "pill.equal",
            "pill.width",
            "pill.reserve_width",
            "pill.compact",
            "pill.cover_only",
            "pill.brief",
            "pill.source",
            "pill.only_selected",
            "pill.selected",
            "pill.pinned_player",
            "pill.brightness",
            "pill.levels",
            "pill.changes",
            "pill.return_from",
            "pill.music",
            "pill.player_wheel",
            "pill.keys",
            "pill.always_keys",
            "pill.waveform",
            "pill.progress",
            "pill.progress_fill",
            "pill.player",
            "pill.lyrics",
            "pill.pill_lyrics",
            "pill.small_text",
            "pill.lyric_colour",
            "pill.lyric_offset",
            "home.new_songs",
        ],
        Page::Apps => &[
            "bar.icon_size",
            "bar.icon_spacing",
            "bar.separate_pins",
            "bar.hover_background",
            "bar.hover_opacity",
            "bar.magnify",
            "bar.single_magnify",
            "bar.growth",
            "bar.hop",
            "bar.round_icons",
            "bar.recycle_bin",
            "bar.middle_click_closes",
            "bar.double_click_launch",
            "bar.open_on_screen",
            "bar.several",
            "bar.wheel",
            "bar.marks",
            "bar.recent",
            "bar.titles",
            "bar.labels",
            "bar.jumps",
            "bar.right_click_tray",
            "bar.badges",
            "bar.progress_marks",
            "bar.follow_badges",
            "bar.window_counts",
            "bar.native_restore",
            "bar.previews",
            "bar.preview_order",
            "bar.preview_list",
            "bar.preview_names",
            "bar.tight_previews",
            "bar.preview_delay",
            "bar.preview_size",
            "bar.peek",
            "switcher.place",
            "switcher.by_click",
            "switcher.native_activation",
            "switcher.this_screen",
            "switcher.desktops",
        ],
        Page::Home => &[
            "home.height",
            "home.greeting",
            "home.evening",
            "home.media",
            "home.timer",
            "home.stash",
            "home.todo",
            "home.notifications",
            "home.calendar",
            "home.lunar",
            "home.hijri",
            "home.bangla",
            "home.focus_minutes",
            "home.focus_rounds",
            "home.water_minutes",
            "home.break_minutes",
            "home.timers",
            "home.remind_minutes",
            "home.ring",
            "home.timer_sound",
            "home.pause_on_exit",
            "home.timer_history",
        ],
        Page::Quick => &["quick.hover", "quick.at_pill", "quick.tiles", "quick.resized", "quick.shortcuts", "quick.percent", "quick.all_screens", "quick.chime", "quick.drives"],
        Page::Search => &[
            "search.engine",
            "search.files",
            "search.windows_settings",
            "search.everything",
            "search.file_order",
            "search.windows_start",
            "search.start_on_hover",
            "search.start_at",
            "search.start_y",
            "search.start_size",
            "search.start_height",
            "search.fixed_start",
            "search.icon_size",
            "search.pinned",
            "search.bar_pins",
            "search.recent_apps",
            "search.recent",
            "search.places",
            "search.this_pc",
            "search.all_apps",
            "search.apps_as",
            "search.recent_first",
            "search.folders",
            "bar.start_button",
        ],
        Page::Alerts => &[
            "alerts.do_not_disturb",
            "alerts.quiet_shared",
            "alerts.in_pill",
            "alerts.card",
            "alerts.only_ours",
            "alerts.flashing",
            "alerts.wechat_flash",
            "alerts.message_first",
            "alerts.highlight_sender",
            "alerts.pulse",
            "alerts.stack",
            "alerts.sound",
            "alerts.screen",
            "alerts.display",
            "alerts.codes",
            "alerts.over_full",
            "alerts.seconds",
            "alerts.agents",
            "alerts.local_agents",
            "alerts.shots",
            "alerts.downloads",
        ],
        Page::Keys => &[
            "general.win_key",
            "general.pass_through",
            "general.desk_keys",
            "general.profile_key",
            "general.bar_key",
            "general.run_key",
            "general.alt_tab",
            "general.switch_close",
            "general.media_keys",
            "general.clips_key",
            "general.search_key",
            "switcher.same_app",
        ],
        Page::Ai => &[
            "ai.t3",
            "ai.claude",
            "ai.codex",
            "ai.gemini",
            "ai.opencode",
            "tools.opencode_go",
            "tools.muse",
            "ai.magpie",
            "ai.live",
            "ai.recover",
            "ai.number",
            "ai.count",
            "ai.detail",
            "ai.order",
            "ai.warn",
            "ai.history",
        ],
        Page::Feeds => &["weather.units", "weather.air", "weather.model", "feeds.china_holidays"],
        Page::Privacy => &["feeds.mic_sessions", "feeds.clipboard", "feeds.copy_hint", "feeds.skip_secrets", "feeds.forget_days", "feeds.remember"],
        Page::About => &["general.updates"],
    }
}
/// What starts over with a page and what that is called. With About it is everything that is on a page.
pub fn reset(p: Page) -> (&'static str, Vec<&'static str>) {
    match p {
        Page::About => (tr("Reset all settings"), Page::ALL.into_iter().flat_map(keys_of).copied().collect()),
        p => (tr("Reset this page"), keys_of(p).into()),
    }
}

fn rows(l: &mut List, p: Page) {
    page_rows(l, p);
    // Reset operates on the entire page, not on an individual group.
    if !l.groups.is_empty() && l.ui.st.settings_group != 0 {
        return;
    }
    let (what, keys) = reset(p);
    if let Some(find) = &mut l.find {
        // A page reset is not part of the last tab.
        if find.index != 0 {
            *find = Find::new(p);
        }
    }
    let cfg = &l.ui.st.cfg;
    // While something is looked for this is done for every page, and then only what is found is worth the time.
    if l.find.is_some() || cfg.reset(&keys) != *cfg {
        l.a.cut_top(8.0);
        l.button(what, tr("What you pinned, hid or named stays"), tr("Reset"), Act::Open(What::Menu(Menu::Reset(p))));
    }
}
fn page_rows(l: &mut List, p: Page) {
    match p {
        Page::General => general(l),
        Page::Look => look(l),
        Page::Bar => bar(l),
        Page::Islands => islands(l),
        Page::Apps => apps(l),
        Page::Home => home(l),
        Page::Quick => quick(l),
        Page::Search => search(l),
        Page::Alerts => alerts(l),
        Page::Keys => keys(l),
        Page::Ai => ai(l),
        Page::Feeds => feeds(l),
        Page::Privacy => privacy(l),
        Page::About => about(l),
    }
}

fn general(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    l.group(tr("Basics"));
    l.section(tr("Basics"));
    let all = smooth_core::i18n::locales();
    let label = smooth_core::i18n::find(&cfg.general.language).map_or(tr("Auto"), |l| l.name());
    let widest = all.iter().map(|l| l.name()).chain([tr("Auto")]).map(|n| l.ui.p.measure(n, 13.0, 600)).fold(0.0, f32::max);
    l.select(tr("Language"), "", label, widest, Menu::Language);
    l.field(tr("What to call you"), "", Field::Name, st.user.split(' ').next().unwrap_or(""));
    let size = st.size.unwrap_or(cfg.general.size);
    l.amount(tr("Size"), &format!("{size}%"), (size - General::SIZE_MIN) / (General::SIZE_MAX - General::SIZE_MIN), Slide::Size);
    l.amount(tr("Taskbar text size"), &format!("{}%", cfg.bar.text_size), (cfg.bar.text_size - Bar::TEXT_MIN) as f32 / (Bar::TEXT_MAX - Bar::TEXT_MIN) as f32, Slide::BarText);
    l.pick(tr("Clock"), "", picks!(cfg.general.clock, general.clock; tr("Automatic") => Clock::Auto, tr("24 h") => Clock::H24, tr("12 h") => Clock::H12));
    l.toggle(tr("Week starts on Monday"), "", cfg.general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
    l.group("Windows");
    l.section("Windows");
    if !st.installed {
        l.button(tr("Install Smooth"), tr("Copies it to your programs and adds it to Start and to Installed apps"), tr("Install"), Act::Install);
    }
    l.switch(tr("Start with Windows"), "", st.autostart, Act::Autostart(!st.autostart));
    let replace_sub = if st.keep_taskbar { tr("Applies next launch without --keep-taskbar") } else { tr("The Windows taskbar hides while this runs") };
    l.toggle(tr("Replace the taskbar"), replace_sub, cfg.general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
    l.toggle(tr("Step aside for games"), tr("Hides the bar in full-screen games. Win and Alt+Tab follow your shortcut settings"), cfg.games.step_aside, |c| c.games.step_aside ^= true);
    stand_ins(l);
}

/// Programs of Windows another one can take the place of.
fn stand_ins(l: &mut List) {
    l.group(tr("Programs"));
    l.section(tr("Programs"));
    for (t, title) in [(Tool::TaskManager, tr("Task Manager")), (Tool::Files, tr("File manager")), (Tool::Settings, tr("Windows settings")), (Tool::Search, tr("Search"))] {
        match l.ui.st.cfg.tools.chosen(t) {
            Some(p) => l.button(title, p, tr("Reset"), Act::Set(Rc::new(move |c| c.tools.slot(t).clear()))),
            None => l.button(title, tr("The one that comes with Windows"), tr("Choose"), Act::ChooseTool(t)),
        }
    }
}

fn look(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    l.group(tr("Glass"));
    l.section(tr("Glass"));
    // What would change nothing is not there, and the reason is.
    let own = st.contrast.is_none();
    if !own {
        l.note(tr("A contrast theme is switched on in Windows, so its colours are used here too."));
    } else {
        l.pick(tr("Theme"), "", picks!(cfg.look.theme, look.theme; tr("Dark") => Theme::Dark, tr("Light") => Theme::Light, tr("Like Windows") => Theme::Auto));
        if st.look.transparency {
            l.pick(
                tr("Background"),
                tr("Live blurs what is behind; wallpaper costs less"),
                picks!(cfg.look.glass, look.glass; tr("Live") => Glass::Live, tr("Wallpaper") => Glass::Wallpaper, tr("Solid") => Glass::Solid),
            );
            if cfg.look.glass == Glass::Live && st.saving() {
                l.note(tr("Power is being saved, so the glass is made from the wallpaper for now."));
            }
        } else {
            l.note(tr("Transparency effects are switched off in Windows, so the glass is solid."));
        }
        let val = percent((cfg.look.tint * 100.).round() as u8);
        l.amount_with_hint(tr("Tint"), tr("How strongly the glass is coloured"), &val, (cfg.look.tint - 0.1) / 0.85, Slide::Tint);
        l.amount(tr("Shadows"), &percent(cfg.look.shadows), cfg.look.shadows / 100.0, Slide::Shadows);
        if cfg.look.shadows > 0.0 {
            l.amount(tr("Shadow size"), &percent(cfg.look.shadow_size * 100.0), (cfg.look.shadow_size - 0.5) / 1.5, Slide::ShadowSize);
            l.amount(tr("Shadow offset"), &format!("{} px", cfg.look.shadow_offset), (cfg.look.shadow_offset as f32 + 12.0) / 24.0, Slide::ShadowOffset);
            l.field(tr("Shadow colour"), tr("Enter #RRGGBB or clear to use black"), Field::ShadowColour, "#RRGGBB");
        }
    }
    l.group(tr("Border"));
    l.amount(tr("Round corners"), &percent(cfg.look.corners), cfg.look.corners / 100.0, Slide::Corners);
    l.amount(tr("Island spacing"), &format!("{} px", cfg.bar.island_gap), cfg.bar.island_gap as f32 / Bar::ISLAND_GAP_MAX as f32, Slide::IslandGap);
    if own {
        l.pick(
            tr("Border"),
            "",
            picks!(cfg.look.border, look.border;
            tr("Off") => Border::Off, tr("Normal") => Border::Normal, tr("Clearer") => Border::Clear, tr("Coloured") => Border::Colour),
        );
        if cfg.look.border != Border::Off {
            l.amount(tr("Border width"), &format!("{} px", cfg.look.border_width), (cfg.look.border_width as f32 - 1.) / 3., Slide::BorderWidth);
        }
        if cfg.look.border == Border::Colour {
            l.field(tr("Border colour"), tr("Enter #RRGGBB or clear to use the accent"), Field::BorderColour, "#RRGGBB");
        }
    }
    l.pick(
        tr("Save power"),
        tr("Calmer, with the wallpaper as glass"),
        picks!(cfg.look.saving, look.saving; tr("Like Windows") => Saving::Windows, tr("Always") => Saving::Always, tr("Never") => Saving::Never),
    );
    l.group(tr("Appearance"));
    if own {
        l.toggle(tr("Cycle accent colour"), tr("Change colour every minute"), cfg.look.auto_accent, |c| c.look.auto_accent ^= true);
        if !cfg.look.auto_accent {
            accent(l);
            l.field(tr("Custom colour"), tr("Enter #RRGGBB or clear to follow the wallpaper"), Field::Accent, "#RRGGBB");
        }
        l.amount(tr("Theme colour strength"), &percent(cfg.look.colour), cfg.look.colour as f32 / 100.0, Slide::Colour);
        l.toggle(tr("Colour from the album cover"), "", cfg.look.album_colour, |c| c.look.album_colour ^= true);
    }
    let font = Some(cfg.look.font.as_str()).filter(|f| !f.is_empty()).unwrap_or(tr("Like Windows"));
    let wide = l.ui.p.measure(font, 13.0, 600).max(100.0);
    l.select(tr("Typeface"), tr("Search local fonts"), font, wide, Menu::Fonts);
    let folder = if cfg.look.wallpaper_folder.is_empty() { tr("Auto") } else { &cfg.look.wallpaper_folder };
    l.button(tr("Wallpaper folder"), folder, tr("Open"), Act::Open(What::Widget(Island::Wallpaper)));
    l.toggle(tr("Always show scrollbars"), "", cfg.look.scrollbars, |c| c.look.scrollbars ^= true);
    l.group(tr("Motion"));
    l.section(tr("Motion"));
    l.pick(tr("Animations"), "", picks!(cfg.look.animations, look.animations; tr("Like Windows") => Animations::Windows, tr("On") => Animations::On, tr("Off") => Animations::Off));
    if !st.moves() {
        if cfg.look.animations == Animations::Windows {
            l.note(tr("Animation effects are switched off in Windows, so everything appears at once here too."));
        }
        return;
    }
    l.pick(tr("Character"), "", picks!(cfg.look.style, look.style; tr("Springy") => MotionStyle::Springy, tr("Calm") => MotionStyle::Calm));
    l.pick(tr("Speed"), "", picks!(cfg.look.speed, look.speed; tr("Relaxed") => MotionSpeed::Relaxed, tr("Normal") => MotionSpeed::Normal, tr("Snappy") => MotionSpeed::Snappy));
    l.toggle(tr("Slide hover highlight"), "", cfg.look.slide_hover, |c| c.look.slide_hover ^= true);
    l.toggle(tr("Scroll long titles"), "", cfg.look.marquee, |c| c.look.marquee ^= true);
}

/// The choice of the screen that the rest of the page is about, if it is one alone. What is looked for is found among the
/// settings for all of them.
fn only(l: &mut List) -> Option<String> {
    let st = l.ui.st;
    if st.choice().is_empty() {
        return None;
    }
    let widest = st.choice().iter().map(|d| d.name.as_str()).chain([tr("All screens")]).map(|n| l.ui.p.measure(n, 13.0, 600)).fold(0.0, f32::max);
    l.select(tr("Settings for"), "", st.only().map_or(tr("All screens"), |d| &d.name), widest, Menu::Screens);
    st.only().filter(|_| l.find.is_none()).map(|d| d.key.clone())
}
/// Whether that screen has a bar. Returns what it is now.
fn has_bar(l: &mut List, key: &str) -> bool {
    let st = l.ui.st;
    let all: Vec<String> = st.displays.iter().map(|d| d.key.clone()).collect();
    let bars = st.cfg.bar.bars(&all.iter().map(|k| k.as_str()).collect::<Vec<_>>());
    let on = bars.iter().any(|n| all[*n] == key);
    let screen = key.to_owned();
    let toggle = Act::Set(Rc::new(move |c| c.bar.toggle_screen(&screen, &all.iter().map(|k| k.as_str()).collect::<Vec<_>>())));
    l.switch(tr("Bar on this screen"), if on && bars.len() == 1 { tr("One screen always keeps its bar") } else { "" }, on, toggle);
    on
}
fn hiding(l: &mut List, now: Hide, set: impl Fn(Hide) -> Change) {
    let mid = if now == Hide::Active { Hide::Active } else { Hide::Covered };
    let items = [(tr("Never"), Hide::Never), (tr("When in the way"), mid), (tr("Always"), Hide::Always)];
    let hint = if l.ui.st.cfg.bar.click_edge { tr("Click the edge to show the bar") } else { tr("Touch the screen edge to bring it back") };
    l.pick(tr("Hide by itself"), hint, &items.map(|(name, h)| (name, now == h, set(h))));
    if matches!(now, Hide::Covered | Hide::Active) {
        l.switch(tr("Only avoid the active window"), "", now == Hide::Active, Act::Set(set(if now == Hide::Active { Hide::Covered } else { Hide::Active })));
    }
}
fn hiding_delays(l: &mut List, now: Hide, screen: Option<&str>) {
    if matches!(now, Hide::Never) {
        return;
    }
    let bar = &l.ui.st.cfg.bar;
    let (hide, show) = bar.delays(screen);
    let click_edge = bar.click_edge;

    l.amount(tr("Hide delay"), &format!("{hide} ms"), hide as f32 / Bar::HIDE_DELAY_MAX as f32, Slide::HideDelay(screen.map(str::to_owned)));

    if !click_edge {
        l.amount(tr("Show delay at the edge"), &format!("{show} ms"), show as f32 / Bar::SHOW_DELAY_MAX as f32, Slide::ShowDelay(screen.map(str::to_owned)));
    }
}
fn hiding_note(l: &mut List, now: Hide) {
    match now {
        Hide::Never => {}
        Hide::Covered => l.note(tr("The bar leaves while a window reaches it. The pill still comes out for notifications, codes and the volume.")),
        Hide::Always | Hide::Active => l.note(tr("The pill still comes out for notifications, codes and the volume.")),
    }
}

pub fn hot_name(action: HotAction) -> &'static str {
    match action {
        HotAction::Off => tr("Off"),
        HotAction::Desktop => tr("Show desktop"),
        HotAction::Peek => tr("Peek at desktop"),
        HotAction::Start => tr("Start and search"),
        HotAction::Notes => tr("Notifications"),
        HotAction::Quick => tr("Quick settings"),
        HotAction::TaskView => tr("Task view"),
        HotAction::Previous => tr("Previous desktop"),
        HotAction::Next => tr("Next desktop"),
    }
}

fn hot_corners(l: &mut List, screen: Option<String>) {
    l.section(tr("Hot corners"));
    let bar = &l.ui.st.cfg.bar;
    let rows = [(0, "↖", tr("Top left")), (1, "↗", tr("Top right")), (2, "↙", tr("Bottom left")), (3, "↘", tr("Bottom right"))].map(|(n, arrow, name)| {
        let label = match bar.corner_setting(screen.as_deref(), n) {
            Some(action) => hot_name(action),
            None => tr("Automatic"),
        };
        (n, format!("{arrow} {name}"), label)
    });

    for (n, s, label) in rows {
        let title = s.as_str();
        l.select(title, "", label, 180.0, Menu::HotCorner(screen.clone(), n));
    }

    if screen.is_none() {
        let bar = &l.ui.st.cfg.bar;
        l.pick(
            tr("Activation delay"),
            "",
            picks!(bar.corner_delay, bar.corner_delay;
                "300 ms" => 300,
                "500 ms" => 500,
                "800 ms" => 800,
                "1200 ms" => 1200
            ),
        );
    }
}

fn keep_visible(l: &mut List, key: Option<String>) {
    let bar = &l.ui.st.cfg.bar;
    let items = key.as_ref().map_or(Some(bar.keep_visible.as_slice()), |k| bar.screens.get(k)?.keep_visible.as_deref());
    let count;
    let label = match items {
        None => tr("Automatic"),
        Some([]) => tr("Off"),
        Some([i]) => island_name(*i),
        Some(v) => {
            count = v.len().to_string();
            &count
        }
    };
    l.select(tr("Keep visible when hidden"), tr("Except over full-screen apps"), label, 148.0, Menu::KeepVisible(key));
}

fn bar(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    if let Some(key) = only(l) {
        if has_bar(l, &key) {
            let s = cfg.bar.screens.get(&key).cloned().unwrap_or_default();
            if !cfg.bar.split {
                l.pick(
                    tr("Place on the screen"),
                    "",
                    &[(tr("Automatic"), None), (tr("Bottom"), Some(Edge::Bottom)), (tr("Top"), Some(Edge::Top))].map(|(n, v)| {
                        let k = key.clone();
                        (n, s.edge == v, Rc::new(move |c: &mut Config| c.bar.on_screen(&k, |s| s.edge = v)) as Change)
                    }),
                );
                let (now, all) = (cfg.bar.hide_on(&key), cfg.bar.hide);
                // What is like on the other screens goes on following them.
                hiding(l, now, |h| {
                    let key = key.clone();
                    Rc::new(move |c: &mut Config| c.bar.on_screen(&key, |s| s.hide = (h != all).then_some(h)))
                });
                hiding_note(l, now);
                hiding_delays(l, now, Some(&key));
                if now != Hide::Never {
                    keep_visible(l, Some(key.clone()));
                }
            }
            l.pick(
                tr("OLED pixel shift"),
                "",
                &[(tr("Automatic"), None), (tr("Off"), Some(false)), (tr("On"), Some(true))].map(|(n, v)| {
                    let k = key.clone();
                    (n, s.pixel_shift == v, Rc::new(move |c: &mut Config| c.bar.on_screen(&k, |s| s.pixel_shift = v)) as Change)
                }),
            );
            l.pick(
                tr("Open apps"),
                "",
                &[(tr("Automatic"), None), (tr("All"), Some(false)), (tr("Only its own"), Some(true))].map(|(n, v)| {
                    let k = key.clone();
                    (n, s.own_apps == v, Rc::new(move |c: &mut Config| c.bar.on_screen(&k, |s| s.own_apps = v)) as Change)
                }),
            );
            let scale = st.scale_draft(&key);
            let size = scale.map_or(cfg.general.size, f32::from);
            l.amount(tr("Scale on this screen"), &format!("{size:.0}%"), (size - General::SIZE_MIN) / (General::SIZE_MAX - General::SIZE_MIN), Slide::ScreenSize(key.clone()));
            l.pick(
                tr("Presets"),
                "",
                &[(tr("Automatic"), 0u8), ("85%", 85), ("100%", 100), ("115%", 115)].map(|(n, v)| {
                    let k = key.clone();
                    (n, scale.unwrap_or_default() == v, Rc::new(move |c: &mut Config| c.bar.on_screen(&k, |s| s.size = v)) as Change)
                }),
            );
            l.pick(
                tr("Layout"),
                "",
                &[(tr("Automatic"), ScreenLayout::Follow), (tr("Middle"), ScreenLayout::Center), (tr("As in Windows"), ScreenLayout::Edges)].map(|(n, v)| {
                    let k = key.clone();
                    (n, s.layout == v, Rc::new(move |c: &mut Config| c.bar.on_screen(&k, |s| s.layout = v)) as Change)
                }),
            );
            hot_corners(l, Some(key));
        }
        return;
    }
    l.group(tr("Position"));
    l.section(tr("Position"));
    l.toggle(tr("Two fixed bars"), tr("Apps below, information above"), cfg.bar.split, |c| c.bar.split ^= true);
    if cfg.bar.split {
        l.pick(tr("Mode"), "", picks!(cfg.bar.classic_split, bar.classic_split; tr("Menu bar and Dock") => false, tr("Classic") => true));
    }
    if !cfg.bar.split {
        l.pick(tr("Place on the screen"), "", picks!(cfg.bar.edge, bar.edge; tr("Bottom") => Edge::Bottom, tr("Top") => Edge::Top));
        l.amount(tr("Distance from the edge"), &format!("{} px", cfg.bar.distance as u32), cfg.bar.distance / Bar::DISTANCE_MAX, Slide::Distance);
    }
    l.toggle(tr("OLED pixel shift"), tr("Move slightly every three minutes when not in use"), cfg.bar.pixel_shift, |c| c.bar.pixel_shift ^= true);
    l.toggle(tr("On every screen"), "", cfg.bar.all_screens, |c| c.bar.all_screens ^= true);
    if cfg.bar.all_screens {
        l.pick(
            tr("Open apps"),
            tr("On the bar of each screen"),
            picks!(cfg.bar.apps_on, bar.apps_on; tr("All") => AppsOn::Everywhere, tr("All on main") => AppsOn::MainAndOwn, tr("Only its own") => AppsOn::Own),
        );
        if cfg.bar.open_on_screen != OpenOnScreen::All {
            l.toggle(tr("New window on this screen"), tr("A click opens one when an app is only open on other screens"), cfg.bar.open_here, |c| c.bar.open_here ^= true);
        }
    } else {
        l.toggle(tr("Follow the active window"), tr("Show one bar on the screen you are using"), cfg.bar.follow_active, |c| c.bar.follow_active ^= true);
    }
    l.group(tr("Display"));
    l.section(tr("Display"));
    if !cfg.bar.split {
        hiding(l, cfg.bar.hide, |h| Rc::new(move |c: &mut Config| c.bar.hide = h));
        hiding_note(l, cfg.bar.hide);
        hiding_delays(l, cfg.bar.hide, None);
    }
    if cfg.bar.split || cfg.bar.hide == Hide::Never {
        l.toggle(tr("Keep space for the bar"), tr("Maximised windows end above it"), cfg.bar.reserve_space, |c| c.bar.reserve_space ^= true);
        if st.replaces_taskbar() && cfg.bar.reserve_space {
            l.toggle(tr("Avoid the white line under maximised windows"), tr("Keep Windows taskbar space when every screen has a fixed bottom bar"), cfg.bar.native_edge, |c| c.bar.native_edge ^= true);
        }
        if cfg.bar.reserve_space && cfg.bar.effective_backing() == Backing::Off {
            l.toggle(tr("Flush with maximised windows"), tr("Remove the gap between floating islands and windows"), cfg.bar.flush, |c| c.bar.flush ^= true);
            if !cfg.bar.flush {
                l.pick(
                    tr("Gap to maximised windows"),
                    tr("Automatic: match the edge distance up to 4 px"),
                    picks!(
                        cfg.bar.window_gap, bar.window_gap;
                        tr("Automatic") => 0u8,
                        "1 px" => 1u8,
                        "2 px" => 2u8,
                        "3 px" => 3u8,
                        "4 px" => 4u8
                    ),
                );
            }
        }
    }
    l.toggle(tr("Reveal the bar in full screen"), tr("Pause at the screen edge · Except in games"), cfg.bar.fullscreen_edge, |c| c.bar.fullscreen_edge ^= true);
    if !cfg.bar.split && (cfg.bar.hide != Hide::Never || st.choice().iter().any(|d| cfg.bar.hide_on(&d.key) != Hide::Never)) {
        l.toggle(tr("Click the edge to show the bar"), "", cfg.bar.click_edge, |c| c.bar.click_edge ^= true);
        keep_visible(l, None);
        if st.pal.edge.is_none() && (cfg.bar.keep_clock || !cfg.bar.keep_visible.is_empty() || cfg.bar.screens.values().any(|s| s.keep_visible.as_ref().is_some_and(|v| !v.is_empty()))) {
            l.amount(tr("Kept island background opacity"), &percent(cfg.bar.kept_opacity), cfg.bar.kept_opacity as f32 / 100.0, Slide::KeptOpacity);
        }
        if cfg.status.shows(Symbol::Clock) {
            l.toggle(tr("Keep the clock visible"), tr("Except over full-screen apps"), cfg.bar.keep_clock, |c| c.bar.keep_clock ^= true);
        }
        l.toggle(tr("Glow at the screen edge"), "", cfg.bar.edge_glow, |c| c.bar.edge_glow ^= true);
        l.toggle(tr("Glow when an app opens or flashes"), "", cfg.bar.edge_glow_apps, |c| c.bar.edge_glow_apps ^= true);
        if cfg.bar.edge_glow_apps {
            l.pick(tr("For how long"), "", picks!(cfg.bar.edge_glow_seconds, bar.edge_glow_seconds; tr("1 s") => 1, tr("2 s") => 2, tr("3 s") => 3, tr("5 s") => 5));
        }
        l.toggle(tr("Reveal the bar for alerts"), "", cfg.bar.reveal_alerts, |c| c.bar.reveal_alerts ^= true);
        l.toggle(tr("Thin line while hidden"), tr("Shows where the bar comes out, and turns amber when a program wants you"), cfg.bar.line, |c| c.bar.line ^= true);
    }
    l.group(tr("Layout"));
    l.section(tr("Layout"));
    l.pick(
        tr("Bar profile"),
        tr("Focus starts as a copy. Edit each layout separately."),
        &[(tr("Standard"), false), (tr("Focus"), true)].map(|(name, to)| (name, cfg.bar.focus_layout == to, Rc::new(move |c: &mut Config| c.bar.select_layout(to)) as Change)),
    );
    l.toggle(tr("Switch layout for focus sessions"), tr("Restore afterwards unless you switch manually"), cfg.bar.auto_focus_layout, |c| c.bar.auto_focus_layout ^= true);
    let layout = |to: Layout| -> Change { Rc::new(move |c: &mut Config| c.bar.arrange(to)) };
    let now = cfg.bar.layout();
    l.pick(tr("Islands"), "", &[(tr("Middle"), Layout::Middle), (tr("As in Windows"), Layout::Windows)].map(|(name, to)| (name, now == Some(to), layout(to))));
    if !cfg.bar.dock() {
        l.pick(tr("Middle group alignment"), "", picks!(cfg.bar.middle_align, bar.middle_align; tr("Left") => Zone::Left, tr("Middle") => Zone::Middle, tr("Right") => Zone::Right));
        l.toggle(tr("Full width"), tr("Apps fill the remaining space"), cfg.bar.wide, |c| c.bar.wide ^= true);
        if cfg.bar.middle_align == Zone::Middle {
            l.toggle(tr("Keep the pill centred"), tr("Centre the group instead when space is tight"), cfg.bar.center_pill, |c| c.bar.center_pill ^= true);
        }
    }
    if !cfg.bar.split {
        l.pick(
            tr("Background behind the bar"),
            if cfg.bar.backing_style == BackingStyle::Original { tr("One strip of glass from side to side") } else { "" },
            picks!(cfg.bar.backing, bar.backing; tr("Off") => Backing::Off, tr("When maximised") => Backing::Filled, tr("Always") => Backing::Always),
        );
        if cfg.bar.backing != Backing::Off {
            l.pick(
                tr("Background style"),
                "",
                picks!(cfg.bar.backing_style, bar.backing_style;
                    tr("Original") => BackingStyle::Original, tr("Match") => BackingStyle::Match,
                    tr("Fade") => BackingStyle::Fade, tr("Frost") => BackingStyle::Frost, tr("Dock") => BackingStyle::Dock),
            );
            if cfg.bar.backing_style.samples() {
                l.note(tr("Uses colours from the screen edge. No images are saved."));
            }
        }
    }
    if cfg.bar.effective_backing() != Backing::Off {
        let gap = cfg.bar.strip_gap();
        l.amount(tr("Edge distance with background"), &format!("{} px", gap as u32), gap / Bar::DISTANCE_MAX, Slide::StripGap);
    }
    l.amount(tr("Taskbar shadow"), &percent(cfg.bar.shadow), cfg.bar.shadow as f32 / 100.0, Slide::BarShadow);
    l.toggle(tr("Lock the layout"), tr("Islands and apps stay where they are"), cfg.bar.locked, |c| c.bar.locked ^= true);
    l.button(tr("Reset the layout"), tr("The islands you see at the start come back to their places"), tr("Reset"), Act::Set(Rc::new(|c| c.bar.reset_layout())));
    if !cfg.bar.dock() {
        l.toggle(tr("Floating panels"), tr("Open panels without moving the icons on the bar"), cfg.bar.floating_panels, |c| c.bar.floating_panels ^= true);
    }
    l.pick(tr("Mouse wheel over the bar"), "", picks!(cfg.bar.scrolling, bar.scrolling; tr("Volume") => Scrolling::Volume, tr("Switch desktops") => Scrolling::Desktops));
    l.toggle(tr("Cycle through desktops"), "", cfg.bar.wrap_desks, |c| c.bar.wrap_desks ^= true);
    l.group(tr("Hot corners"));
    hot_corners(l, None);
}

fn mark_source(l: &mut List, top: f32) {
    let r = rect(l.a.x, top, l.a.w, l.a.y - top).inset(0.0, 3.0);
    l.ui.p.stroke(r.inset(1.0, 1.0), ROW_RADIUS - 1.0, 1.5, l.ui.c.accent);
    l.ui.out.centre = Some(r);
}

/// Tab zero is All. Keep the destinations next to the pages and check their
/// labels against the rendered tabs, including groups generated from islands.
pub(super) fn island_settings(island: Island) -> Option<(Page, usize, &'static str)> {
    Some(match island {
        Island::Status | Island::Clock => (Page::Islands, 6, tr("Clock and status")),
        Island::Batteries => (Page::Islands, 11, tr("Power and devices")),
        Island::Pill => (Page::Islands, 7, tr("Dynamic Island")),
        Island::Music => (Page::Islands, 8, tr("Music")),
        Island::Tray => (Page::Islands, 5, tr("Tray icons")),
        Island::Apps => (Page::Apps, 2, tr("Window previews")),
        Island::Switcher => (Page::Apps, 4, tr("Switch windows")),
        Island::Start => (Page::Search, 2, tr("Start")),
        Island::SearchButton => (Page::Search, 1, tr("Search")),
        Island::Notifications => (Page::Alerts, 2, tr("Notifications")),
        Island::Ai => (Page::Ai, 1, tr("Accounts")),
        i if i.meter() => (Page::Islands, 3, tr("Meters")),
        _ => return None,
    })
}

fn islands(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    if let Some(key) = only(l) {
        if !has_bar(l, &key) {
            return;
        }
        l.section(tr("On the bar of this screen"));
        for i in cfg.bar.islands().filter(|i| *i != Island::Pill && (*i != Island::Tray || cfg.bar.has_tray())) {
            let (on, key) = (cfg.bar.is_on(i, &key), key.clone());
            let act = Act::Set(Rc::new(move |c: &mut Config| {
                c.bar.on_screen(&key, |s| {
                    s.without.retain(|x| *x != i);
                    s.without.extend(on.then_some(i));
                })
            }));
            let here = st.only().is_some_and(|d| d.monitor == l.ui.ctx.monitor);
            let sub = if here { l.room(i) } else { "" };
            l.switch(island_name(i), sub, on, act);
        }
        return;
    }
    l.group(tr("Position"));
    l.section(tr("On the bar"));
    if !cfg.bar.locked {
        l.note(tr("Drag islands along the bar to arrange them."));
    }
    let category = |i: Island| match i {
        Island::Start | Island::SearchButton | Island::TaskView | Island::Switcher | Island::Apps | Island::Desktops | Island::RecycleBin | Island::ShowDesktop => 1,
        Island::Ai | Island::Github | Island::ScreenTime | Island::Progress => 2,
        _ if i.meter() => 2,
        _ => 0,
    };
    let mut entries = Island::ALL.to_vec();
    entries.sort_by_key(|&i| category(i));
    let mut current = 0;
    for i in entries {
        if category(i) != current {
            current = category(i);
            let title = if current == 1 { tr("Apps") } else { tr("Meters") };
            l.group(title);
            l.section(title);
        }
        let now = cfg.bar.zone(i);
        let off = if i == Island::Start && cfg.bar.start_button != StartButton::Hidden { tr("With apps") } else { tr("Off") };
        let middle = if cfg.bar.dock() && cfg.bar.edge_for(i) == Edge::Top && i != Island::Pill { tr("Automatic") } else { tr("Middle") };
        let places = [(off, None), (tr("Left"), Some(Zone::Left)), (middle, Some(Zone::Middle)), (tr("Right"), Some(Zone::Right))];
        // The tray is there as soon as something is pinned to it.
        let places = places.iter().filter(|p| p.1.is_some() || !i.fixed() && i != Island::Tray);
        let by_apps = i == Island::ShowDesktop && cfg.bar.desktop_by_apps || i == Island::RecycleBin && cfg.bar.recycle_bin;
        let mut places: Vec<_> = places
            .map(|(name, z)| {
                (*name, !by_apps && now == *z, {
                    let z = *z;
                    Rc::new(move |c: &mut Config| c.bar.put(i, z)) as Change
                })
            })
            .collect();
        if i == Island::ShowDesktop {
            places.push((tr("By apps"), by_apps, Rc::new(|c: &mut Config| c.bar.desktop_by_apps = true)));
        }
        if i == Island::RecycleBin {
            places.push((tr("By apps"), by_apps, Rc::new(|c: &mut Config| c.bar.bin_by_apps(true))));
        }
        match i {
            Island::Tray if !cfg.bar.has_tray() => {}
            _ => {
                let sub = l.room(i);
                let top = l.a.y;
                l.pick(island_name(i), sub, &places);
                if now.is_some() {
                    l.switch(
                        tr("Opposite edge"),
                        tr("Place this island on the other screen edge"),
                        cfg.bar.on_opposite(i),
                        Act::Set(Rc::new(move |c| c.bar.toggle_opposite(i))),
                    );
                }
                if !l.hidden && !l.dry && l.find.is_none() && st.settings_island == Some(i) {
                    mark_source(l, top);
                }
            }
        }
        if i == Island::Memory && now.is_some() {
            l.toggle(tr("Show memory only on alert"), tr("Above 85% for 10s · Below 75% for 30s"), cfg.bar.memory_alert, |c| c.bar.memory_alert ^= true);
        }
        if i == Island::Cpu && now.is_some() {
            l.toggle(tr("Show CPU only on alert"), tr("Above 85% for 10s · Below 75% for 30s"), cfg.bar.cpu_alert, |c| c.bar.cpu_alert ^= true);
        }
        if i == Island::Notifications && now.is_some() {
            l.toggle(tr("Hide when there are no notifications"), "", cfg.bar.hide_empty_notifications, |c| c.bar.hide_empty_notifications ^= true);
        }
        if i == Island::Microphone && now.is_some() {
            l.toggle(tr("Show microphone status text"), "", cfg.bar.mic_label, |c| c.bar.mic_label ^= true);
        }
        if i == Island::ShowDesktop && now.is_some() {
            let set_desktop = |on_hover, invisible| {
                Act::Set(Rc::new(move |c: &mut Config| {
                    c.bar.desktop_on_hover = on_hover;
                    c.bar.desktop_invisible = invisible;
                }))
            };
            let buttons = [
                (tr("Always").into(), cfg.bar.show_desktop_icon(false), set_desktop(false, false)),
                (tr("On hover").into(), cfg.bar.desktop_on_hover && !cfg.bar.desktop_invisible, set_desktop(true, false)),
                (tr("Invisible").into(), cfg.bar.desktop_invisible, set_desktop(false, true)),
            ];
            l.choose(&format!("{} · {}", tr("Show desktop"), tr("Appearance")), tr("Invisible keeps the click area"), &buttons);
        }
        if i == Island::ScreenTime && now.is_some() {
            l.toggle(tr("Since Smooth started"), "", cfg.bar.screen_session, |c| c.bar.screen_session ^= true);
            l.toggle(tr("Hide app icons on the bar"), "", cfg.bar.hide_screen_icons, |c| c.bar.hide_screen_icons ^= true);
        }
        if i == Island::Disk && now.is_some() {
            l.pick(tr("On the disk island"), "", picks!(cfg.bar.disk, bar.disk; tr("Free space") => DiskShows::Free, tr("Activity") => DiskShows::Activity, tr("Speed") => DiskShows::Speed, tr("Temperature") => DiskShows::Temperature));
            l.toggle(tr("Show the “Free up space” button"), "", cfg.bar.storage_button, |c| c.bar.storage_button ^= true);
            // Known since the island measures them.
            if cfg.bar.disk == DiskShows::Temperature {
                let choices = super::bar::temperature_choices(st);
                let widest = choices.iter().map(|(_, n)| l.ui.p.measure(n, 13., 600)).fold(0., f32::max);
                let name = choices.iter().find(|(k, _)| *k == cfg.bar.temperature_drive).map_or(tr("Not available"), |(_, n)| n.as_str());
                l.select(tr("Drive"), "", name, widest, Menu::Drive);
            } else if st.stats.disks.len() > 1 {
                let all = [tr("All together").to_string()].into_iter().chain(st.stats.disks.iter().map(|d| d.name())).collect::<Vec<_>>();
                let widest = all.iter().map(|n| l.ui.p.measure(n, 13.0, 600)).fold(0.0, f32::max);
                let name = match cfg.bar.drives(&st.stats.disks, |d| d.letter) {
                    [d] => d.name(),
                    _ => all[0].clone(),
                };
                l.select(tr("Drive"), "", &name, widest, Menu::Drive);
            }
        }
        if i == Island::Network && now.is_some() {
            // Its name is known from the menu, and before that from measuring it.
            let id = &cfg.bar.adapter;
            let name = match st.adapters.iter().find(|a| a.id == *id) {
                _ if id.is_empty() => tr("Automatic"),
                Some(a) => &a.name,
                None if st.stats.adapter.is_empty() => tr("Not connected"),
                None => &st.stats.adapter,
            };
            let w = l.ui.p.measure(name, 13.0, 600);
            l.select(tr("Network adapter"), "", name, w, Menu::Adapter);
            let bytes = format!("{}{}", tr("MB"), tr("/s"));
            l.pick(tr("Speeds"), "", picks!(cfg.bar.bits, bar.bits; bytes.as_str() => false, tr("Mbps") => true));
            l.toggle(tr("Track data usage"), tr("Daily totals on this PC while monitoring"), cfg.bar.data_usage, |c| c.bar.data_usage ^= true);
        }
        if i == Island::Gpu && now.is_some() {
            if st.stats.gpus.len() > 1 || !cfg.bar.graphics_card.is_empty() {
                let preferred = &cfg.bar.graphics_card;
                let name = if preferred.is_empty() { tr("Automatic") } else { preferred.as_str() };
                let sub = if !preferred.is_empty() && !st.stats.gpus.iter().any(|g| g.name == *preferred) { tr("Not connected") } else { "" };
                let w = l.ui.p.measure(name, 13.0, 600);
                l.select(tr("Graphics card to monitor"), sub, name, w, Menu::GraphicsCard);
            }
            l.warn = cfg.bar.gpu == GpuShows::Temperature && st.stats.gpus.first().is_some_and(|g| g.celsius.is_none());
            let sub = if l.warn { tr("This card does not tell its temperature") } else { "" };
            l.pick(
                tr("On the graphics card island"),
                sub,
                picks!(cfg.bar.gpu, bar.gpu; tr("Load") => GpuShows::Load, tr("Video memory") => GpuShows::Memory, tr("Temperature") => GpuShows::Temperature, tr("All") => GpuShows::All),
            );
        }
        if i == Island::Desktops && now.is_some() {
            l.pick(tr("On the desktops island"), "", picks!(cfg.bar.desktops, bar.desktops; tr("Dots") => Desks::Dots, tr("Numbers") => Desks::Numbers));
        }
    }
    let modes = meter_modes();
    let label = modes.iter().find(|(mode, _)| *mode == cfg.bar.meter_mode()).unwrap().1;
    let widest = modes.iter().map(|(_, name)| l.ui.p.measure(name, 13., 600)).fold(0., f32::max);
    l.select(tr("Meters"), tr("Memory, processor and the like"), label, widest, Menu::Meters);
    l.group(tr("Appearance"));
    l.section(tr("Appearance"));
    let island = st.style_island;
    let style = cfg.bar.styles.get(&island).copied().unwrap_or_default();
    l.select(tr("Island style"), "", island_name(island), 148.0, Menu::StyleIsland);
    if cfg.bar.can_shift(island, false) || cfg.bar.can_shift(island, true) {
        let zone = cfg.bar.display_zone(island, cfg.bar.zone(island).unwrap());
        let row = cfg.bar.lane(cfg.bar.edge_for(island), zone).map(island_name).collect::<Vec<_>>().join(" · ");
        order_row(l, island, tr("Order in this area"), &row);
    }
    l.pick(
        tr("Tint"),
        "",
        &[(tr("Automatic"), 0u8), ("10%", 10), ("30%", 30), ("60%", 60), ("100%", 100)]
            .map(|(n, v)| (n, style.opacity == v, Rc::new(move |c: &mut Config| c.bar.styles.entry(island).or_default().opacity = v) as Change)),
    );
    l.pick(
        tr("Round corners"),
        "",
        &[(tr("Automatic"), None), ("0%", Some(0)), ("50%", Some(50)), ("100%", Some(100))]
            .map(|(n, v)| (n, style.corners == v, Rc::new(move |c: &mut Config| c.bar.styles.entry(island).or_default().corners = v) as Change)),
    );
    l.group(tr("Tray icons"));
    l.section(tr("Tray icons"));
    l.button(tr("Tray icons"), "", tr("Choose"), Act::Open(What::Quick(Quick::Tray)));
    l.toggle(tr("All tray icons on the bar"), "", cfg.bar.tray_all, |c| {
        c.bar.tray_all ^= true;
        c.bar.place_tray();
    });
    l.toggle(tr("An arrow for the other tray icons"), tr("Opens them next to the bar instead of in quick settings"), cfg.bar.tray_arrow, |c| {
        c.bar.tray_arrow ^= true;
        c.bar.place_tray();
    });
    l.group(tr("Clock and status"));
    l.section(island_name(Island::Status));
    l.toggle(tr("Compact status icons"), "", cfg.status.compact_icons, |c| c.status.compact_icons ^= true);
    let symbol = |l: &mut List, name: &str, s: Symbol| {
        let on = cfg.status.shows(s);
        l.switch(name, "", on, Act::Set(Rc::new(move |c| c.status.show(s, !on))));
    };
    let clock = cfg.status.shows(Symbol::Clock);
    symbol(l, tr("Clock"), Symbol::Clock);
    if clock {
        l.toggle(tr("Show seconds"), "", cfg.status.seconds, |c| c.status.seconds ^= true);
    }
    let widest = DateShows::ALL.iter().map(|d| l.ui.p.measure(&date_name(st, *d), 13.0, 600)).fold(0.0, f32::max);
    l.select(tr("Date"), "", &date_name(st, cfg.status.date), widest, Menu::Date);
    if clock && cfg.status.date != DateShows::Off {
        l.toggle(tr("Two lines"), "", cfg.status.two_lines, |c| c.status.two_lines ^= true);
        l.toggle(tr("Reverse date and time"), "", cfg.status.reverse_date, |c| c.status.reverse_date ^= true);
    }
    let hint = if cfg.bar.panels_float() { "" } else { tr("Calendar expands where you click the clock") };
    l.pick(tr("A click on the clock opens"), hint, picks!(cfg.status.calendar, status.calendar; tr("Home") => false, tr("Calendar") => true));
    l.section(tr("World clocks"));
    for (n, key) in cfg.status.world.iter().enumerate() {
        let label = if key.is_empty() { tr("Off").to_owned() } else { smooth_platform::world::label(key) };
        let title = format!("{} {}", tr("World clock"), n + 1);
        let w = l.ui.p.measure(&label, 13., 600).max(164.);
        l.select(&title, "", &label, w, Menu::WorldClock(n));
    }
    l.section(island_name(Island::Status));
    if cfg.weather.town.is_some() {
        symbol(l, tr("Weather"), Symbol::Weather);
    }
    symbol(l, tr("Network"), Symbol::Network);
    symbol(l, tr("Sound"), Symbol::Sound);
    if !super::bar::opens_quick(st) {
        l.note(tr("Right-click the bar to open the quick settings."));
    }
    symbol(l, tr("Microphone in use"), Symbol::Microphone);
    symbol(l, tr("Camera in use"), Symbol::Camera);
    l.pick(
        tr("Keyboard language"),
        tr("Automatic: when there is more than one"),
        picks!(cfg.status.keyboard, status.keyboard; tr("Automatic") => Shows::Auto, tr("Always") => Shows::Always, tr("Never") => Shows::Never),
    );
    if cfg.status.keyboard != Shows::Never {
        l.toggle(tr("Compact language code"), tr("Use the accent colour next to the clock"), cfg.status.compact_language, |c| c.status.compact_language ^= true);
        l.toggle(tr("Show input method name"), tr("Keep the name next to the language code"), cfg.status.keyboard_name, |c| c.status.keyboard_name ^= true);
        l.toggle(tr("Show English letter case"), tr("Show A or a with the language when typing in English"), cfg.status.keyboard_case, |c| c.status.keyboard_case ^= true);
        l.toggle(tr("Name it in the pill"), tr("Briefly show language and input mode changes"), cfg.status.keyboard_pill, |c| c.status.keyboard_pill ^= true);
    }
    pill(l);

    l.group(tr("Power and devices"));
    if st.battery.is_some() {
        l.section(tr("Battery"));
        symbol(l, tr("Battery"), Symbol::Battery);
        l.pick(
            tr("Battery icon"),
            "",
            picks!(
                cfg.status.battery_icon, status.battery_icon;
                tr("Classic battery") => BatteryIcon::Classic,
                tr("Capsule") => BatteryIcon::Capsule,
                tr("Segmented") => BatteryIcon::Segmented,
                tr("Upright") => BatteryIcon::Upright,
            ),
        );
        if cfg.status.shows(Symbol::Battery) {
            l.pick(
                tr("Battery percentage"),
                &tr("Low is {} or less").replace("{}", &percent(Status::LOW)),
                picks!(cfg.status.battery_percent, status.battery_percent; tr("Always") => Percentage::Always, tr("When low") => Percentage::Low, tr("Never") => Percentage::Never),
            );
            l.toggle(tr("Monochrome battery icon"), "", cfg.status.monochrome_battery, |c| c.status.monochrome_battery ^= true);
        }
        l.toggle(tr("Show battery changes"), tr("Power connection, charge level and battery saver"), cfg.status.battery_news, |c| c.status.battery_news ^= true);
        if cfg.status.battery_news {
            l.pick(
                tr("Battery alerts"),
                "",
                picks!(
                    cfg.status.battery_place, status.battery_place;
                    tr("Automatic") => BatteryPlace::Auto,
                    tr("Battery icon") => BatteryPlace::Status,
                    tr("Pill") => BatteryPlace::Pill
                ),
            );
            l.pick(
                tr("For how long"),
                "",
                picks!(
                    cfg.status.battery_seconds, status.battery_seconds;
                    tr("Automatic") => 0,
                    tr("4 s") => 4,
                    tr("6 s") => 6,
                    tr("10 s") => 10,
                    tr("20 s") => 20
                ),
            );
        }
    }

    l.section(tr("Batteries of devices"));
    if st.net.bluetooth.is_some() {
        l.toggle(tr("Batteries of devices"), tr("A small ring for each one that is connected over Bluetooth"), cfg.status.devices, |c| c.status.devices ^= true);
    }
    match cfg.tools.chosen(Tool::BatteryHub) {
        Some(path) => {
            l.button("BatteryHub", path, tr("Reset"), Act::Set(Rc::new(|c| c.tools.battery_hub.clear())));
            if let Some(reason) = st.hub.error {
                l.note(tr(reason));
            }
        }
        None => l.button("BatteryHub", tr("Choose batteryhub-json.exe for 2.4 GHz devices"), tr("Choose"), Act::ChooseTool(Tool::BatteryHub)),
    }
    l.pick(
        tr("Low device battery"),
        tr("Automatic follows Bluetooth rings and battery alerts"),
        picks!(
            cfg.status.device_alerts, status.device_alerts;
            tr("Automatic") => DeviceAlerts::Auto,
            tr("On") => DeviceAlerts::On,
            tr("Off") => DeviceAlerts::Off
        ),
    );
    if !l.hidden && cfg.status.warn_devices(cfg.bar.zone(Island::Batteries).is_some()) {
        for (key, name, detail) in st.battery_alert_rows() {
            let on = !cfg.status.muted_devices.contains(&key);
            l.switch(&name, &detail, on, Act::Set(Rc::new(move |c| c.status.toggle_device_alert(&key))));
        }
    }
}

fn pill(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    l.group(tr("Dynamic Island"));
    l.section(tr("Pill"));
    l.toggle(tr("Show the pill"), tr("When hidden, notifications appear in a corner"), cfg.pill.visible, |c| c.pill.visible ^= true);
    l.toggle(tr("Playful pill"), "", cfg.pill.playful, |c| c.pill.playful ^= true);
    l.toggle(tr("Match island height"), tr("Use the same height for the pill and other islands"), cfg.pill.equal, |c| c.pill.equal ^= true);
    if cfg.pill.visible {
        let hint = if cfg.pill.alone() { tr("Keep the Windows taskbar and show only the top pill") } else { "" };
        l.pick(tr("Pill position"), hint, picks!(cfg.pill.position, pill.position; tr("On the bar") => PillPlace::Bar, tr("Top center") => PillPlace::Top, tr("Pill only") => PillPlace::Only));
        l.pick(tr("Minimum pill width"), "", picks!(cfg.pill.width, pill.width; tr("Automatic") => PillWidth::Auto, "220 px" => PillWidth::Medium, "340 px" => PillWidth::Wide));
        if !cfg.pill.detached() {
            l.toggle(tr("Reserve room for the pill"), tr("Keep nearby islands steady when space allows"), cfg.pill.reserve_width, |c| c.pill.reserve_width ^= true);
        } else {
            l.toggle(tr("Keep the pill over full-screen apps"), tr("Hide the bar and keep the pill visible, except in games"), cfg.pill.over_full, |c| c.pill.over_full ^= true);
        }
        l.pick(
            tr("Full-screen volume and brightness"),
            "",
            picks!(cfg.pill.levels, pill.levels;
            tr("Pill") => LevelAt::Pill, tr("Top") => LevelAt::Top, tr("Bottom") => LevelAt::Bottom, tr("Left") => LevelAt::Left, tr("Right") => LevelAt::Right),
        );
    }
    let rests = at_rest();
    let widest = rests.iter().map(|r| l.ui.p.measure(r.1, 13.0, 600)).fold(0.0, f32::max);
    let label = rests.iter().find(|r| r.0 == cfg.pill.at_rest).map_or("", |r| r.1);
    let about = if cfg.pill.at_rest == AtRest::Nothing { tr("It comes back for music, timers and notifications") } else { tr("What it shows while nothing is going on") };
    l.select(tr("The pill at rest"), about, label, widest, Menu::AtRest);
    match cfg.pill.at_rest {
        AtRest::Words => l.field(tr("Your own words"), tr("Without any, it greets you"), Field::Words, &super::bar::greeting(st)),
        AtRest::Weather if cfg.weather.town.is_none() => l.button(tr("Town"), tr("Weather comes from Open-Meteo once you choose one"), tr("Choose"), Act::Open(What::Settings(Page::Feeds))),
        _ => {}
    }
    l.group(tr("Music"));
    l.section(tr("Music"));
    l.toggle(tr("Music"), tr("What plays is listed below, so that you can leave it out"), cfg.pill.music, |c| c.pill.music ^= true);
    if cfg.pill.music {
        l.toggle(tr("Smaller music text"), "", cfg.pill.small_text, |c| c.pill.small_text ^= true);
        l.toggle(tr("Scroll to adjust player volume"), tr("On the music pill, change only the playing app, not system volume"), cfg.pill.player_wheel, |c| c.pill.player_wheel ^= true);
        l.toggle(tr("Only selected players"), "", cfg.pill.only_selected, |c| c.pill.only_selected ^= true);
        if !cfg.pill.pinned_player.is_empty() {
            let pinned_name = super::home::player_name(st, &cfg.pill.pinned_player);
            let clear_action = Act::Set(Rc::new(|c| c.pill.pinned_player.clear()));
            l.button(tr("Pinned player"), &pinned_name, tr("Unpin"), clear_action);
        }
        let only = cfg.pill.only_selected;
        let list = if only { &cfg.pill.selected } else { &cfg.pill.quiet };
        let mut all: Vec<&String> = list.iter().chain(st.players.iter().map(|p| &p.app)).collect();
        all.sort();
        all.dedup();
        for app in all {
            let (on, app) = (list.contains(app) == only, app.clone());
            let title = tr("Music from {}").replace("{}", &super::home::player_name(st, &app));
            l.switch(
                &title,
                "",
                on,
                Act::Set(Rc::new(move |c| {
                    let list = if only { &mut c.pill.selected } else { &mut c.pill.quiet };
                    if on == only {
                        list.retain(|q| *q != app);
                    } else {
                        list.push(app.clone());
                    }
                })),
            );
        }
        l.toggle(tr("Show music briefly"), tr("Hide on pause or after the notification timeout"), cfg.pill.brief, |c| c.pill.brief ^= true);
        if !cfg.pill.brief {
            l.toggle(tr("Show new songs in the pill"), tr("For a moment, also while it shows something else"), cfg.home.new_songs, |c| c.home.new_songs ^= true);
        }
        l.toggle(tr("Compact music pill"), "", cfg.pill.compact, |c| {
            c.pill.compact ^= true;
            c.pill.cover_only = false;
        });
        l.toggle(tr("Only the cover"), tr("Previous, pause and next while you point at the pill"), cfg.pill.cover_only, |c| {
            c.pill.cover_only ^= true;
            c.pill.compact = false;
        });
        if !cfg.pill.compact && !cfg.pill.cover_only {
            let hint = if cfg.pill.persistent_keys() { "" } else { tr("Previous, pause and next while you point at the pill") };
            l.toggle(tr("Keys for the music"), hint, cfg.pill.keys, |c| c.pill.keys ^= true);
            if cfg.pill.keys {
                l.toggle(tr("Always show"), tr("Keys for the music"), cfg.pill.always_keys, |c| c.pill.always_keys ^= true);
            }
            l.toggle(tr("Music waveform"), "", cfg.pill.waveform, |c| c.pill.waveform ^= true);
        }
        let choices = [(tr("Off"), false, false), (tr("Thin line"), true, false), (tr("Background"), true, true)].map(|(label, show, fill)| {
            let selected = cfg.pill.progress == show && (!show || cfg.pill.progress_fill == fill);
            let set: Change = Rc::new(move |c| {
                c.pill.progress = show;
                c.pill.progress_fill = fill;
            });
            (label, selected, set)
        });
        l.pick(tr("How far the song is"), tr("A thin line or soft fill across the pill"), &choices);
        l.toggle(tr("Open the source app on click"), tr("Bring the playing app to the front"), cfg.pill.source, |c| c.pill.source ^= true);
        if !cfg.pill.compact && !cfg.pill.source {
            l.toggle(tr("The player on its own"), tr("A click on the music opens only the player instead of all of Home"), cfg.pill.player, |c| c.pill.player ^= true);
        }
        l.toggle(tr("Lyrics"), tr("Title and artist of what plays go to lrclib.net"), cfg.pill.lyrics, |c| c.pill.lyrics ^= true);
        if cfg.pill.lyrics {
            if !cfg.pill.compact {
                l.toggle(tr("Lyrics in the pill"), tr("Turn off to keep the song title"), cfg.pill.pill_lyrics, |c| c.pill.pill_lyrics ^= true);
            }
            l.field(tr("Lyric colour"), tr("Enter #RRGGBB or clear for normal text"), Field::LyricColour, "#RRGGBB");
            l.amount(tr("Lyric timing"), &format!("{:+} ms", cfg.pill.lyric_offset), (cfg.pill.lyric_offset as f32 + 3000.) / 6000., Slide::LyricOffset);
        }
    }
    l.group(tr("Sound"));
    l.section(tr("Small changes"));
    if st.bright.is_some() {
        l.toggle(tr("Brightness"), tr("The pill shows it instead of the Windows bubble"), cfg.pill.brightness, |c| c.pill.brightness ^= true);
    }
    l.toggle(tr("Small changes"), tr("Lock keys, Insert, and audio output changes show briefly"), cfg.pill.changes, |c| c.pill.changes ^= true);
    let rule = &cfg.pill.return_from;
    let selected = st.sound.devices.iter().find(|d| d.id == *rule);
    let label = if rule.is_empty() { tr("Off") } else { selected.map_or(tr("Not connected"), |d| d.name.as_str()) };
    let widest = st.sound.devices.iter().map(|d| d.name.as_str()).chain([label, tr("Off")]).map(|n| l.ui.p.measure(n, 13.0, 600)).fold(0.0, f32::max);
    l.select(tr("Offer to switch back"), tr("When audio switches to this output"), label, widest, Menu::OutputRule);
    if let Some(target) = selected {
        if let Some(old) = st.sound.devices.iter().find(|d| d.id == st.sound.device && d.id != target.id) {
            let preview = tr("Switch back to {}").replace("{}", &old.name);
            l.note(&format!("{} → {preview}", target.name));
        }
    }
    l.group(tr("Order in this area"));
    if l.hidden {
        return;
    }
    l.section(tr("Order in this area"));
    for (edge, side) in [(Edge::Top, tr("Top")), (Edge::Bottom, tr("Bottom"))] {
        if cfg.bar.split {
            l.section(side);
        }
        for (zone, name) in [(Zone::Left, tr("Left")), (Zone::Middle, tr("Middle")), (Zone::Right, tr("Right"))] {
            let mut lane = cfg.bar.lane(edge, zone).peekable();
            if !cfg.bar.split && lane.peek().is_some() {
                l.section(name);
            }
            for island in lane {
                let sub = if island == Island::ShowDesktop && cfg.bar.desktop_by_apps {
                    tr("By apps")
                } else if cfg.bar.split {
                    name
                } else {
                    ""
                };
                order_row(l, island, island_name(island), sub);
            }
        }
    }
}

fn order_row(l: &mut List, island: Island, title: &str, sub: &str) {
    let Some(mut r) = l.row(title, sub, 72.) else { return };
    for (right, glyph, name) in [(true, g::RIGHT, tr("Right")), (false, g::LEFT, tr("Left"))] {
        let b = r.cut_right(36.).center(30., 30.);
        if l.ui.st.cfg.bar.can_shift(island, right) {
            l.ui.chosen(b, 9., 0.09);
            l.ui.icon_button(b, glyph, name, Act::Set(Rc::new(move |c| c.bar.shift(island, right)))).detail = island_name(island).into();
        }
    }
}

fn apps(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    l.group(tr("Apps"));
    l.section(tr("On the bar"));
    l.toggle(tr("Separate pinned and running apps"), "", cfg.bar.separate_pins, |c| c.bar.separate_pins ^= true);
    l.toggle(tr("Double-click to launch apps"), tr("Open windows still respond to one click"), cfg.bar.double_click_launch, |c| c.bar.double_click_launch ^= true);
    l.pick(
        tr("Open on the clicked screen"),
        "",
        picks!(cfg.bar.open_on_screen, bar.open_on_screen; tr("Off") => OpenOnScreen::Off, tr("New windows") => OpenOnScreen::New, tr("All windows") => OpenOnScreen::All),
    );
    l.toggle(tr("Middle-click to close an app"), tr("Closes all its windows instead of opening a new one"), cfg.bar.middle_click_closes, |c| c.bar.middle_click_closes ^= true);
    l.toggle(tr("Right-click for the tray menu"), tr("Shift + right-click opens the Smooth menu"), cfg.bar.right_click_tray, |c| c.bar.right_click_tray ^= true);
    l.pick(
        tr("Several windows of an app"),
        "",
        picks!(cfg.bar.several, bar.several; tr("Next one") => Several::Next, tr("Show all") => Several::Show, tr("Minimize all") => Several::Minimize, tr("An icon each") => Several::Apart),
    );
    if cfg.bar.several == Several::Apart {
        l.toggle(tr("Titles next to the icons"), tr("While there is room for them"), cfg.bar.titles, |c| c.bar.titles ^= true);
    }
    l.pick(tr("Scrolling over an app"), "", picks!(cfg.bar.wheel, bar.wheel; tr("Off") => Wheel::Nothing, tr("Its windows") => Wheel::Windows, tr("Volume") => Wheel::Volume));
    let n = cfg.bar.recent;
    l.amount(tr("Recently used apps"), &n.to_string(), n as f32 / Bar::RECENT_MAX as f32, Slide::Recent);
    l.toggle(tr("Recycle Bin"), tr("Behind the apps, to drop files on"), cfg.bar.recycle_bin, |c| c.bar.bin_by_apps(!c.bar.recycle_bin));
    l.toggle(tr("Show names while pointing"), "", cfg.bar.labels, |c| c.bar.labels ^= true);
    l.toggle(tr("What apps offer in their menu"), tr("Recent folders and the like, on a right click"), cfg.bar.jumps, |c| c.bar.jumps ^= true);
    l.toggle(tr("Show badges on apps"), tr("Such as unread messages, or how far a copy is"), cfg.bar.badges, |c| c.bar.badges ^= true);
    if cfg.bar.badges {
        l.toggle(tr("Progress bars under app icons"), "", cfg.bar.progress_marks, |c| c.bar.progress_marks ^= true);
        let system = format!("Windows: {}", if st.windows_badges { tr("On") } else { tr("Off") });
        l.toggle(tr("Follow Windows badge settings"), &system, cfg.bar.follow_badges, |c| c.bar.follow_badges ^= true);
    }
    for id in &cfg.bar.hidden_apps {
        let k = id.clone();
        l.button(&st.app_name(id), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
    }
    l.group(tr("Window previews"));
    l.section(tr("Window previews"));
    let which = picks!(cfg.bar.previews, bar.previews; tr("Always") => Previews::Always, tr("Several windows") => Previews::Several, tr("Off") => Previews::Never);
    l.pick(tr("Window previews"), tr("While pointing at an app"), which);
    if cfg.bar.previews != Previews::Never {
        l.amount(tr("Preview delay"), &format!("{} ms", cfg.bar.preview_delay), cfg.bar.preview_delay as f32 / Bar::PREVIEW_DELAY_MAX as f32, Slide::PreviewDelay);
    }
    l.toggle(tr("List windows by title"), "", cfg.bar.preview_list, |c| c.bar.preview_list ^= true);
    if !cfg.bar.preview_list {
        let (w, h) = super::widgets::preview_size(&cfg.bar);
        l.amount(tr("Preview size"), &format!("{}% · {w}×{h}", cfg.bar.preview_size), (cfg.bar.preview_size - 50) as f32 / 250., Slide::PreviewSize);
        l.toggle(tr("Show window titles"), tr("When hidden, point at a preview to read its title"), cfg.bar.preview_names, |c| c.bar.preview_names ^= true);
        l.toggle(tr("Compact preview spacing"), "", cfg.bar.tight_previews, |c| c.bar.tight_previews ^= true);
    }
    if cfg.bar.several != Several::Apart {
        let choices = preview_orders(cfg);
        let widest = choices.into_iter().map(|(name, ..)| l.ui.p.measure(name, 13.0, 600)).fold(0.0, f32::max);
        let label = choices.into_iter().find(|x| x.2).unwrap().0;
        l.select(tr("Window preview order"), "", label, widest, Menu::PreviewOrder);
    }
    l.toggle(tr("Peek at windows"), tr("Shows a window while pointing at its preview, and the desktop at its button"), cfg.bar.peek, |c| c.bar.peek ^= true);
    l.group(tr("Icons"));
    l.section(tr("Icons of the apps"));
    let size = cfg.bar.icon_size;
    l.amount(tr("App icon size"), &format!("{} px", size as u32), (size - Bar::ICON_SIZE_MIN) / (Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN), Slide::IconSize);
    let spacing = cfg.bar.icon_spacing;
    l.amount(tr("App icon spacing"), &format!("{} px", spacing as u32), (spacing - Bar::SPACING_MIN) / (Bar::SPACING_MAX - Bar::SPACING_MIN), Slide::IconSpacing);
    let hover = cfg.bar.hover_strength();
    l.amount(tr("Hover background"), &percent(hover), hover as f32 / 100.0, Slide::HoverStrength);
    l.toggle(tr("Magnify icons"), "", cfg.bar.magnify, |c| c.bar.magnify ^= true);
    if cfg.bar.magnify {
        l.toggle(tr("Only the hovered icon"), "", cfg.bar.single_magnify, |c| c.bar.single_magnify ^= true);
        let v = (cfg.bar.growth - Bar::GROWTH_MIN) / (Bar::GROWTH_MAX - Bar::GROWTH_MIN);
        l.amount(tr("How much they grow"), &smooth_core::i18n::percent((cfg.bar.growth * 100.0).round() as u8), v, Slide::Growth);
    }
    if cfg.look.style == MotionStyle::Springy {
        l.toggle(tr("Let icons hop"), tr("On a click, while an app starts and when it wants attention"), cfg.bar.hop, |c| c.bar.hop ^= true);
    }
    l.toggle(tr("Round off square icons"), "", cfg.bar.round_icons, |c| c.bar.round_icons ^= true);
    l.pick(tr("Marks under open apps"), "", picks!(cfg.bar.marks, bar.marks; tr("Dots") => Marks::Dots, tr("Lines") => Marks::Lines, tr("Off") => Marks::None));
    l.group(tr("Switch windows"));
    l.toggle(tr("Window counts"), "", cfg.bar.window_counts, |c| c.bar.window_counts ^= true);
    l.toggle(tr("Let Windows restore minimized windows"), tr("Try this if a remote desktop stops responding after a switch"), cfg.bar.native_restore, |c| c.bar.native_restore ^= true);
    switcher(l);
    // Those that were chosen stay in the list while they are closed, or they could not be switched off.
    let closed = cfg.bar.always_show.iter().filter(|id| !st.left_out.iter().any(|a| a.0 == **id)).map(|id| (id, None));
    let apps: Vec<_> = st.left_out.iter().map(|(id, why)| (id, Some(*why))).chain(closed).collect();
    if !apps.is_empty() {
        l.section(tr("Always show"));
        l.note(tr("Windows of these apps stay out of the bar and Alt+Tab, as in Windows. Switch on the ones you miss."));
    }
    for (id, why) in apps {
        let (k, on) = (id.clone(), cfg.bar.always_show.contains(id));
        let sub = match why {
            Some(Aside::Asked) => tr("Asks to be left out"),
            Some(Aside::ClickThrough) => tr("Lets clicks through"),
            None => "",
        };
        l.switch(&st.app_name(id), sub, on, Act::Set(Rc::new(move |c| if on { c.bar.always_show.retain(|x| *x != k) } else { c.bar.always_show.push(k.clone()) })));
    }
}

fn switcher(l: &mut List) {
    let cfg = &l.ui.st.cfg;
    if !cfg.general.alt_tab && cfg.bar.zone(Island::Switcher).is_none() {
        return;
    }
    l.section(if cfg.general.alt_tab { "Alt+Tab" } else { tr("Switch windows") });
    l.pick(
        tr("Virtual desktops"),
        "",
        picks!(cfg.switcher.desktops, switcher.desktops; tr("Like Windows") => DeskScope::System, tr("Current desktop") => DeskScope::Current, tr("All") => DeskScope::All),
    );
    l.pick(tr("Place on the screen"), "", picks!(cfg.switcher.place, switcher.place; tr("Middle") => SwitcherAt::Middle, tr("At the bar") => SwitcherAt::Bar));
    l.toggle(tr("Only windows of this screen"), tr("The one the pointer is on"), cfg.switcher.this_screen, |c| c.switcher.this_screen ^= true);
    l.toggle(tr("Choose only by click"), tr("Pointing at a window does not select it"), cfg.switcher.by_click, |c| c.switcher.by_click ^= true);
    l.toggle(tr("Let Windows activate the selected window"), "", cfg.switcher.native_activation, |c| c.switcher.native_activation ^= true);
}

fn home(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    l.group(tr("Display"));
    l.section(tr("What the pill opens"));
    l.toggle(tr("Greeting"), "", cfg.home.greeting, |c| c.home.greeting ^= true);
    l.pick(tr("Good evening"), "", picks!(cfg.home.evening, home.evening; "16:00" => 16, "17:00" => 17, "18:00" => 18, "19:00" => 19));
    l.pick(tr("Panel height"), "", picks!(cfg.home.height, home.height; tr("Compact") => HomeHeight::Compact, tr("Normal") => HomeHeight::Normal, tr("Tall") => HomeHeight::Tall));
    l.toggle(tr("Music"), "", cfg.home.media, |c| c.home.media ^= true);
    l.toggle(tr("Timer and focus"), "", cfg.home.timer, |c| c.home.timer ^= true);
    l.toggle(tr("Stash"), tr("Remembers what you copied"), cfg.home.stash, |c| c.home.stash ^= true);
    l.toggle(tr("To do"), "", cfg.home.todo, |c| c.home.todo ^= true);
    l.toggle(tr("Notifications"), "", cfg.home.notifications, |c| c.home.notifications ^= true);
    l.toggle(tr("Calendar"), "", cfg.home.calendar, |c| c.home.calendar ^= true);
    l.group(tr("Timer and focus"));
    l.section(tr("Timer and focus"));
    l.pick(tr("Water reminder"), tr("Minutes"), picks!(cfg.home.water_minutes, home.water_minutes; tr("Off") => 0, "30" => 30, "45" => 45, "60" => 60, "90" => 90));
    l.toggle(tr("Pause timers on exit"), tr("Resume manually when Smooth reopens"), cfg.home.pause_on_exit, |c| c.home.pause_on_exit ^= true);
    l.toggle(tr("Remember recent timers"), tr("Keeps the last six durations on this PC"), cfg.home.timer_history, |c| c.home.timer_history ^= true);
    l.toggle(tr("Ring when the time is up"), "", cfg.home.ring, |c| c.home.ring ^= true);
    if cfg.home.ring {
        if cfg.home.timer_sound.is_empty() {
            l.button(tr("Timer sound"), "WAV", tr("Choose"), Act::ChooseTimerSound);
        } else {
            let name = std::path::Path::new(&cfg.home.timer_sound).file_name().and_then(|n| n.to_str()).unwrap_or("WAV");
            l.button(tr("Timer sound"), name, tr("Reset"), Act::Set(Rc::new(|c| c.home.timer_sound.clear())));
        }
        l.button(tr("Preview sound"), "", tr("Play"), Act::PreviewTimerSound);
    }
    l.pick(tr("Quick timers"), tr("Minutes"), picks!(cfg.home.timers, home.timers; "3 · 10" => [3, 10], "5 · 15" => [5, 15], "10 · 30" => [10, 30], "20 · 60" => [20, 60]));
    l.pick(tr("Focus"), tr("Minutes"), picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90));
    l.pick(tr("Focus rounds"), tr("Starts by itself"), picks!(cfg.home.focus_rounds, home.focus_rounds; "1" => 1, "2" => 2, "3" => 3, "4" => 4, "5" => 5, "6" => 6));
    l.pick(tr("Break after focus"), tr("Starts by itself"), picks!(cfg.home.break_minutes, home.break_minutes; tr("Off") => 0, "5" => 5, "10" => 10, "15" => 15));
    l.group(tr("Calendar"));
    l.section(tr("Calendar"));
    l.toggle(tr("Chinese lunar calendar"), "1901 – 2100", cfg.home.lunar, |c| c.home.lunar ^= true);
    l.toggle(tr("Civil Hijri"), tr("Tabular dates, not moon sightings"), cfg.home.hijri, |c| c.home.hijri ^= true);
    l.toggle(tr("Bengali calendar"), tr("Bangladesh, 2019 revision"), cfg.home.bangla, |c| c.home.bangla ^= true);
    l.pick(tr("Remind before events"), tr("Minutes"), picks!(cfg.home.remind_minutes, home.remind_minutes; tr("Off") => 0, "5" => 5, "10" => 10, "15" => 15, "30" => 30, "60" => 60));
}

fn quick(l: &mut List) {
    let st = l.ui.st;
    l.group(tr("Basics"));
    l.toggle(tr("Open Quick settings on hover"), tr("Point to the network, sound or battery icons"), st.cfg.quick.hover, |c| c.quick.hover ^= true);
    l.toggle(tr("Open Quick settings at the pill"), "", st.cfg.quick.at_pill, |c| c.quick.at_pill ^= true);
    if st.cfg.quick.shortcuts.len() < 4 {
        l.field(tr("Add shortcut"), tr("Program or folder"), Field::Shortcut, r"C:\…");
    }
    for path in &st.cfg.quick.shortcuts {
        let gone = path.clone();
        l.button(path, "", tr("Remove"), Act::Set(Rc::new(move |c| c.quick.shortcuts.retain(|p| *p != gone))));
    }
    l.group(tr("Layout"));
    let there = |t: &Tile, wide| st.cfg.quick.wide(*t) == wide && super::quick::useful(st, *t);
    for (wide, title) in [(true, tr("Wide tiles")), (false, tr("Small tiles"))] {
        l.section(title);
        let shown: Vec<Tile> = st.cfg.quick.tiles.iter().copied().filter(|t| there(t, wide)).collect();
        for (i, t) in shown.iter().enumerate() {
            tile(l, *t, Some((i > 0, i + 1 < shown.len())));
        }
        for t in Tile::ALL.iter().filter(|t| there(t, wide) && !shown.contains(t)) {
            tile(l, *t, None);
        }
    }
    l.group(tr("Sliders"));
    l.toggle(tr("Sticks and disks to eject"), tr("A line for each one, only while it is plugged in"), st.cfg.quick.drives, |c| c.quick.drives ^= true);
    l.section(tr("Sliders"));
    l.toggle(tr("Show percentages"), "", st.cfg.quick.percent, |c| c.quick.percent ^= true);
    l.toggle(tr("One brightness slider for all screens"), "", st.cfg.quick.all_screens, |c| c.quick.all_screens ^= true);
    l.toggle(tr("Sound after changing the volume"), "", st.cfg.quick.chime, |c| c.quick.chime ^= true);
}

/// `places`: whether there is another one before and after it, if it is shown.
fn tile(l: &mut List, t: Tile, places: Option<(bool, bool)>) {
    let name = super::quick::tile(t).1;
    let detail = if t == Tile::DarkMode { tr("Of Windows and the apps") } else { "" };
    let Some(r) = l.card(name, detail, 162.0) else { return };
    l.ui.toggle(r, ROW_PAD, ROW_RADIUS, places.is_some(), name, Act::Set(Rc::new(move |c| c.quick.toggle(t))));
    let size = rect(r.right() - ROW_PAD - 162.0, r.cy() - 16.0, 32.0, 32.0);
    let (glyph, tip) = if l.ui.st.cfg.quick.wide(t) { ('\u{E73F}', tr("Small tiles")) } else { ('\u{E740}', tr("Wide tiles")) };
    l.ui.icon_button(size, glyph, tip, Act::Set(Rc::new(move |c| c.quick.resize(t)))).detail = name.into();
    let Some((before, after)) = places else { return };
    let saver = super::quick::useful(l.ui.st, Tile::BatterySaver);
    let mut a = rect(r.right() - ROW_PAD - 122.0, r.cy() - 16.0, 68.0, 32.0);
    for (there, back, glyph, label) in [(before, true, g::UP, tr("Move up")), (after, false, g::DOWN, tr("Move down"))] {
        let b = a.cut_left(34.0).center(32.0, 32.0);
        if there {
            let action = Act::Set(Rc::new(move |c| c.quick.step_visible(t, back, |x| x != Tile::BatterySaver || saver)));
            l.ui.icon_button(b, glyph, label, action).detail = name.into();
        }
    }
}

pub(super) fn preview_orders(cfg: &Config) -> [(&'static str, PreviewOrder, bool); 4] {
    [(tr("Front first"), PreviewOrder::Front), (tr("Oldest first"), PreviewOrder::Oldest), (tr("Newest first"), PreviewOrder::Newest), (tr("Left to right"), PreviewOrder::Position)]
        .map(|(label, order)| (label, order, order == cfg.bar.preview_order))
}

pub(super) fn start_sizes(cfg: &Config) -> [(&'static str, StartSize, bool, bool); 6] {
    use StartSize::*;
    [(tr("Small"), Small, false), (tr("Normal"), Normal, false), (tr("Large"), Large, false), (tr("Fixed small"), Small, true), (tr("Fixed medium"), Normal, true), (tr("Fixed large"), Large, true)]
        .map(|(label, size, fixed)| (label, size, fixed, (size, fixed) == (cfg.search.start_size, cfg.search.fixed_start)))
}

pub(super) fn start_places(cfg: &Config) -> impl Iterator<Item = (&'static str, StartAt, bool)> {
    let places = [
        (tr("At the pill"), StartAt::Pill),
        (tr("Expand the apps bar"), StartAt::Apps),
        (tr("Centered on the bar"), StartAt::Dock),
        (tr("Bottom center"), StartAt::Bottom),
        (tr("In the middle"), StartAt::Middle),
        (tr("At its button"), StartAt::Button),
    ];
    // Floating panels override both in-place choices without overwriting the preference.
    let floating = cfg.bar.panels_float();
    let skip = if floating { 2 } else { usize::from(cfg.bar.split) };
    let now = cfg.search.start_position(&cfg.bar);
    places.into_iter().skip(skip).map(move |(name, to)| (name, to, to == now))
}

pub(super) fn file_order_label(order: FileOrder) -> &'static str {
    match order {
        FileOrder::Modified => tr("Date modified"),
        FileOrder::Runs => tr("Run count"),
        FileOrder::Name => tr("By name"),
        FileOrder::Path => tr("File path"),
        FileOrder::Size => tr("Size"),
        FileOrder::Created => tr("Date created"),
        FileOrder::Accessed => tr("Date accessed"),
        FileOrder::LastRun => tr("Last run"),
    }
}
fn search(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    l.group(tr("Search"));
    l.section(tr("Search"));
    let name = Engine::KNOWN.iter().find(|k| k.0 == cfg.search.engine).map_or(tr("Another one"), |k| k.1);
    let widest = Engine::KNOWN.iter().map(|k| k.1).chain([tr("Another one")]).map(|n| l.ui.p.measure(n, 13.0, 600)).fold(0.0, f32::max);
    l.select(tr("Search the web with"), "", name, widest, Menu::Engine);
    if cfg.search.engine == Engine::Own {
        let fits = cfg.search.own.is_empty() || site(&cfg.search.own).is_some();
        l.field(tr("Address of the search"), if fits { tr("With %s where your words go") } else { tr("This is not an address with %s in it") }, Field::Engine, "https://example.com/?q=%s");
    }
    l.toggle(tr("Index Windows settings"), tr("Read the local list once in the background when Start opens"), cfg.search.windows_settings, |c| c.search.windows_settings ^= true);
    l.toggle(tr("Find files"), tr("Uses the index Windows already keeps"), cfg.search.files, |c| c.search.files ^= true);
    if cfg.search.files {
        l.toggle("Everything", tr("While that program is running, it finds the files, on all disks"), cfg.search.everything, |c| c.search.everything ^= true);
        if cfg.search.everything {
            let name = file_order_label(cfg.search.file_order);
            let widest = FileOrder::ALL.iter().copied().map(file_order_label).map(|n| l.ui.p.measure(n, 13., 600)).fold(0.0, f32::max);
            l.select(tr("Everything results"), "ext:pdf  ·  *.png | *.jpg", name, widest, Menu::FileOrder);
        }
    }
    l.group(tr("Start"));
    l.section(tr("Start"));
    let look = |to: StartButton| {
        Act::Set(Rc::new(move |c: &mut Config| {
            if to == StartButton::Hidden {
                c.bar.put(Island::Start, None);
            }
            c.bar.start_button = to;
        }))
    };
    let now = cfg.bar.start_button;
    let mut buttons = vec![
        (smooth_core::APP.to_string(), now == StartButton::Smooth, look(StartButton::Smooth)),
        (tr("Squares").into(), now == StartButton::Squares, look(StartButton::Squares)),
        // Choosing it again is the way to another one.
        (tr("Picture…").into(), now == StartButton::Picture, Act::ChooseIcon(super::bar::START.into())),
    ];
    if cfg.general.win_key {
        buttons.push((tr("No button").into(), now == StartButton::Hidden, look(StartButton::Hidden)));
    }
    l.choose(tr("Start button"), if now == StartButton::Hidden && cfg.general.win_key { tr("The Windows key still opens Start") } else { "" }, &buttons);
    l.toggle(tr("Use the Start menu of Windows"), if cfg.general.win_key && cfg.general.search_key { tr("Win+S still opens this one") } else { "" }, cfg.search.windows_start, |c| {
        c.search.windows_start ^= true
    });
    if !cfg.search.windows_start {
        l.toggle(tr("Type to search while pointing at Start"), "", cfg.search.start_on_hover, |c| c.search.start_on_hover ^= true);
    }
    let choices = start_places(cfg);
    let widest = choices.map(|(name, ..)| l.ui.p.measure(name, 13.0, 600)).fold(0.0, f32::max);
    let label = start_places(cfg).find(|x| x.2).unwrap().0;
    l.select(tr("Where Start opens"), "", label, widest, Menu::StartAt);
    if cfg.search.start_position(&cfg.bar) == StartAt::Middle {
        l.amount(tr("Vertical position"), &format!("{:+}%", cfg.search.start_y), (cfg.search.start_y as f32 + 100.) / 200., Slide::StartY);
    }
    let choices = start_sizes(cfg);
    let widest = choices.iter().map(|&(name, ..)| l.ui.p.measure(name, 13.0, 600)).fold(0.0, f32::max);
    let label = choices.iter().find(|x| x.3).unwrap().0;
    l.select(tr("Size of Start"), "", label, widest, Menu::StartSize);
    let height_pct;
    let height_label = if cfg.search.start_height == 0 {
        tr("Automatic")
    } else {
        height_pct = smooth_core::i18n::percent(cfg.search.start_height);
        &height_pct
    };
    l.amount(tr("Panel height"), height_label, cfg.search.height_fraction(), Slide::StartHeight);
    l.pick(
        tr("Start icon size"),
        "",
        picks!(
            cfg.search.icon_size, search.icon_size;
            tr("Small") => StartSize::Small,
            tr("Normal") => StartSize::Normal,
            tr("Large") => StartSize::Large
        ),
    );
    l.group(tr("Apps"));
    l.toggle(tr("Show pinned apps"), "", cfg.search.pinned, |c| c.search.pinned ^= true);
    if cfg.search.pinned {
        if cfg.bar.start_pins.is_none() {
            l.toggle(tr("Use taskbar pins in Start"), "", cfg.search.bar_pins, |c| c.search.bar_pins ^= true);
        }
        l.button(tr("Pins of the Windows menu"), tr("Adds them to those here, once. What is in a folder comes as single apps"), tr("Take over"), Act::TakePins);
    }
    l.toggle(tr("Recently used apps"), "", cfg.search.recent_apps, |c| c.search.recent_apps ^= true);
    l.toggle(tr("Show recent files"), "", cfg.search.recent, |c| c.search.recent ^= true);
    l.toggle(tr("This PC"), "", cfg.search.this_pc, |c| c.search.this_pc ^= true);
    l.toggle(tr("Folders beside the power button"), tr("Documents, downloads and pictures"), cfg.search.places, |c| c.search.places ^= true);
    l.toggle(tr("Show all apps"), tr("Without them only the pinned ones; search still finds everything"), cfg.search.all_apps, |c| c.search.all_apps ^= true);
    if cfg.search.all_apps {
        l.pick(tr("Arrange all apps"), "", picks!(cfg.search.apps_as, search.apps_as; tr("Grid") => AppsAs::Grid, tr("List") => AppsAs::List, tr("Categories") => AppsAs::Categories));
        if cfg.search.apps_as == AppsAs::List {
            l.toggle(tr("Folders of the Windows menu"), tr("Apps that Windows keeps together stay together"), cfg.search.folders, |c| c.search.folders ^= true);
        } else if cfg.search.apps_as == AppsAs::Grid {
            l.pick(tr("All apps"), "", picks!(cfg.search.recent_first, search.recent_first; tr("By name") => false, tr("Recent") => true));
        }
        for id in &cfg.search.hidden {
            l.button(&st.start_name(id), tr("Hidden from All apps"), tr("Show again"), super::menu::visibility(id, true));
        }
    }
    l.section(tr("Good to know"));
    l.note(tr("Type a sum to calculate it, “timer 10” to start a timer, “yt”, “gh”, “wiki” or “maps” and a few words to search there."));
}

pub(crate) fn card_position(c: Corner) -> &'static str {
    match c {
        Corner::TopLeft => tr("Top left"),
        Corner::TopCenter => tr("Top center"),
        Corner::TopRight => tr("Top right"),
        Corner::BottomLeft => tr("Bottom left"),
        Corner::BottomCenter => tr("Bottom center"),
        Corner::BottomRight => tr("Bottom right"),
        _ => tr("Notifications"),
    }
}

fn alerts(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    l.group(tr("Display"));
    l.section(tr("Notifications"));
    l.toggle(tr("Do not disturb"), tr("New ones wait quietly in the home panel"), cfg.alerts.do_not_disturb, |c| c.alerts.do_not_disturb ^= true);
    l.toggle(tr("Quiet while the screen is shared"), tr("Or recorded, or shown the same by a projector"), cfg.alerts.quiet_shared, |c| c.alerts.quiet_shared ^= true);
    let place = cfg.alerts.in_pill.then_some(cfg.alerts.card);
    let set = |p: Option<Corner>| Rc::new(move |c: &mut Config| (c.alerts.in_pill, c.alerts.card) = (p.is_some(), p.unwrap_or(Corner::Off))) as Change;
    let corner = match cfg.alerts.card {
        Corner::Off | Corner::TopIsland => Corner::BottomRight,
        c => c,
    };
    let places = [(tr("Off"), None), (tr("Pill"), Some(Corner::Off)), (tr("Top island"), Some(Corner::TopIsland)), (tr("Card"), Some(corner))];
    l.pick(tr("Show new ones"), "", &places.map(|(name, p)| (name, p == place, set(p))));
    if place == Some(corner) {
        let corners = [("↖", Corner::TopLeft), ("↑", Corner::TopCenter), ("↗", Corner::TopRight), ("↙", Corner::BottomLeft), ("↓", Corner::BottomCenter), ("↘", Corner::BottomRight)];
        l.pick(tr("Position"), "", &corners.map(|(symbol, c)| (symbol, place == Some(c), set(Some(c)))));
        l.button(tr("Notifications"), card_position(corner), tr("Preview"), Act::PreviewNotice);
        l.toggle(tr("Pulse the card outline"), "", cfg.alerts.pulse, |c| c.alerts.pulse ^= true);
    } else if place == Some(Corner::TopIsland) {
        l.button(tr("Top island"), tr("Only appears for notifications"), tr("Preview"), Act::PreviewNotice);
        l.toggle(tr("Stack incoming notifications"), tr("Up to three at a time"), cfg.alerts.stack, |c| c.alerts.stack ^= true);
    }
    if matches!(place, Some(Corner::Off | Corner::TopIsland)) {
        l.toggle(tr("Show message first"), tr("Put the title below the message in the pill and top island"), cfg.alerts.message_first, |c| c.alerts.message_first ^= true);
    }
    if st.notes_denied {
        l.button(tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"), tr("Open settings"), Act::Url("ms-settings:privacy-notifications".into()));
    } else if cfg.alerts.in_pill {
        l.toggle(tr("Hide the banners of Windows"), tr("Keep Windows notifications on. Calls, alarms and reminders keep their buttons."), cfg.alerts.only_ours, |c| c.alerts.only_ours ^= true);
    }
    if cfg.bar.all_screens || !cfg.alerts.display.is_empty() {
        let choices = st.notice_choices();
        let label = choices.iter().find(|(_, selected, _)| *selected).map(|(n, _, _)| n.as_str()).unwrap_or_else(|| tr("Not connected"));
        let widest = choices.iter().map(|(n, _, _)| n.as_str()).chain([label]).map(|n| l.ui.p.measure(n, 13., 600)).fold(0., f32::max);
        l.select(tr("On which screen"), "", label, widest, Menu::AlertScreen);
    }
    l.pick(tr("For how long"), "", picks!(cfg.alerts.seconds, alerts.seconds; tr("4 s") => 4, tr("6 s") => 6, tr("10 s") => 10, tr("20 s") => 20));
    if cfg.alerts.in_pill {
        l.pick(tr("Sound"), "", picks!(cfg.alerts.sound, alerts.sound; tr("Off") => false, "Windows" => true));
        l.toggle(tr("Highlight the sending app"), tr("While the notification is visible"), cfg.alerts.highlight_sender, |c| c.alerts.highlight_sender ^= true);
    }
    l.group(tr("Notifications"));
    l.toggle(tr("Over full screen"), tr("New ones and login codes also show over a video or a game"), cfg.alerts.over_full, |c| c.alerts.over_full ^= true);
    l.toggle(tr("Offer login codes"), tr("A code from a message is one click from the clipboard"), cfg.alerts.codes, |c| c.alerts.codes ^= true);
    l.toggle(tr("Screenshots"), tr("They wait in the pill for a moment, to be dragged where you need them"), cfg.alerts.shots, |c| c.alerts.shots ^= true);
    l.toggle(tr("Downloads"), tr("A file waits in the pill once it is complete, to be opened or dragged away"), cfg.alerts.downloads, |c| c.alerts.downloads ^= true);
    l.group(tr("Agents"));
    l.section(tr("Local AI sessions"));
    l.pick(
        tr("Top island"),
        tr("Claude Code, Codex and local hooks"),
        picks!(cfg.alerts.local_agents, alerts.local_agents; tr("Off") => Agents::Off, tr("When needed") => Agents::Needed, tr("Also when done") => Agents::All),
    );
    l.section("T3 Code");
    l.pick(
        tr("Agents"),
        if st.found.t3.is_some() { tr("The pill tells, a click opens the thread") } else { tr("T3 Code is not on this computer") },
        picks!(cfg.alerts.agents, alerts.agents; tr("Off") => Agents::Off, tr("When needed") => Agents::Needed, tr("Also when done") => Agents::All),
    );
    l.section(tr("From other programs"));
    for id in &cfg.alerts.muted {
        l.button(&st.app_name(id), tr("Muted"), tr("Unmute"), st.toggle_mute(id));
    }
    if cfg.alerts.in_pill {
        l.toggle(tr("When a window flashes"), tr("Some messengers do nothing else when somebody writes"), cfg.alerts.flashing, |c| c.alerts.flashing ^= true);
        l.toggle(tr("WeChat flash alerts"), tr("When the WeChat window or tray icon flashes"), cfg.alerts.wechat_flash, |c| c.alerts.wechat_flash ^= true);
    }
}

fn keys(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    l.group("Windows");
    l.section(tr("Taken over from Windows"));
    l.toggle(tr("Windows key"), tr("Choose which shortcuts Smooth handles"), cfg.general.win_key, |c| c.general.win_key ^= true);
    if cfg.general.win_key {
        let item = |l: &mut List, title: &str, sub: &str, key: WinShortcut| {
            l.switch(title, sub, !cfg.general.pass_through.contains(&key), Act::Set(Rc::new(move |c| c.general.toggle_pass_through(key))));
        };
        if !cfg.search.windows_start {
            item(l, "Win / Ctrl+Esc", tr("Start and search"), WinShortcut::Start);
        }
        l.section(tr("Apps"));
        item(l, "Win+1–9", tr("Open or switch to an app on the bar"), WinShortcut::App);
        item(l, "Win+Shift+1–9", tr("New window of that app"), WinShortcut::NewWindow);
        item(l, "Win+Alt+1–9", tr("Menu"), WinShortcut::AppMenu);
        item(l, "Win+Ctrl+Shift+1–9", tr("Run as administrator"), WinShortcut::Admin);
        l.section(tr("System tools"));
        item(l, "Win+A", tr("Quick settings"), WinShortcut::Quick);
        item(l, "Win+B", tr("Apps in the background"), WinShortcut::Tray);
        item(l, "Win+X", tr("System tools"), WinShortcut::System);
        if cfg.home.notifications {
            item(l, "Win+N", tr("Notifications"), WinShortcut::Notifications);
        }
        item(l, "Win+Ctrl+V", tr("Sound"), WinShortcut::Sound);
        l.toggle("Win+S / Win+Q", tr("Opens this search. Switched off, that of Windows"), cfg.general.search_key, |c| c.general.search_key ^= true);
    }
    l.group(tr("More shortcuts"));
    l.section(tr("More shortcuts"));
    l.toggle("Ctrl+Win+1–9", tr("Switch directly to a desktop"), cfg.general.desk_keys, |c| c.general.desk_keys ^= true);
    l.toggle("Win+T", tr("Hides the bar or shows it"), cfg.general.bar_key, |c| c.general.bar_key ^= true);
    l.toggle("Win+R", tr("Use Smooth Run and keep history until exit"), cfg.general.run_key, |c| c.general.run_key ^= true);
    let profile_hint = format!("Ctrl+Win+F9–F11 · {} / {}", tr("Standard"), tr("Focus layout"));
    l.pick(
        tr("Bar profile"),
        &profile_hint,
        picks!(cfg.general.profile_key, general.profile_key; tr("Off") => ProfileKey::Off, "F9" => ProfileKey::F9, "F10" => ProfileKey::F10, "F11" => ProfileKey::F11),
    );
    l.toggle("Alt+Tab", tr("Live window switcher; type to filter, Del or Ctrl+W closes"), cfg.general.alt_tab, |c| c.general.alt_tab ^= true);
    if cfg.general.alt_tab {
        l.toggle(tr("Alt and the key above Tab"), tr("Goes through the windows of the app in front"), cfg.switcher.same_app, |c| c.switcher.same_app ^= true);
    }
    if cfg.general.alt_tab || cfg.bar.zone(Island::Switcher).is_some() {
        l.toggle(tr("Close buttons in Alt+Tab"), "", cfg.general.switch_close, |c| c.general.switch_close ^= true);
    }
    l.toggle(tr("Volume keys"), tr("The pill shows the volume instead of the Windows bubble"), cfg.general.media_keys, |c| c.general.media_keys ^= true);
    l.toggle("Win+V", if cfg.feeds.clipboard { tr("What you copied, with pictures and a search") } else { tr("Needs “Remember what I copy”, under Privacy") }, cfg.general.clips_key, |c| {
        c.general.clips_key ^= true
    });
    l.group(tr("Shortcuts"));
    l.section(tr("All shortcuts"));
    for (k, t) in [
        ("Win", tr("Start and search")),
        ("Win + 1…9", tr("Open or switch to an app on the bar")),
        ("Win + Shift + 1…9", tr("New window of that app")),
        ("Win + Ctrl + Shift + 1…9", tr("Run as administrator")),
        ("Win + A", tr("Quick settings")),
        ("Win + X", tr("System tools")),
        ("Win + N", tr("Notifications")),
        ("Win + B", tr("Apps in the background")),
        ("Win + V", tr("What you copied")),
        ("Win + Ctrl + V", tr("Sound")),
        ("Alt + Tab", tr("Switch windows")),
        ("Ctrl + ↵", tr("Open a result as administrator")),
        ("Esc", tr("Close")),
    ] {
        let w = l.ui.p.measure(k, 12.5, 600) + 20.0;
        if let Some(q) = l.row(t, "", (w + 16.0).max(190.0)) {
            let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
            l.ui.plate(r, 8.0, l.ui.c.track);
            l.ui.center(k, r, 12.5, 600, l.ui.c.dim);
        }
    }
    l.note(tr("While a window that runs as administrator is in front, Windows keeps these keys to itself."));
}

fn magpie_status(st: &State) -> String {
    let label = tr("Read cached limits from this PC");
    if !st.cfg.ai.magpie {
        return label.into();
    }
    match st.magpie_total {
        Some(total) => {
            let n = st.accounts.iter().filter(|p| p.id.starts_with("magpie:")).count();
            format!("{}: {n}/{total}", tr("Cached limits"))
        }
        None if st.refreshing_magpie => tr("Refreshing…").into(),
        None => tr("Magpie unavailable").into(),
    }
}

fn last_provider(st: &State) -> String {
    st.accounts
        .iter()
        .zip(seats(&st.cfg.ai, &st.accounts))
        .find(|(p, s)| Some(&p.id) == st.last_provider.as_ref() && *s != Seat::Hidden)
        .map(|(p, _)| format!("{}: {}", tr("Last served"), p.name))
        .unwrap_or_default()
}

pub fn route_name(action: &str) -> &str {
    match action {
        "codex" => "Codex",
        "claude" => "Claude Code",
        "order" => tr("In order"),
        "smart" => tr("Smart selection"),
        "usage" => tr("Most remaining"),
        "fast" => tr("Fastest"),
        "cheap" => tr("Cheapest"),
        _ => action,
    }
}

fn magpie(l: &mut List) {
    let st = l.ui.st;
    l.toggle("Magpie", &magpie_status(st), st.cfg.ai.magpie, |c| c.ai.magpie ^= true);
    if !st.cfg.ai.magpie {
        return;
    }
    l.button(tr("Magpie panel"), &last_provider(st), tr("Open"), Act::MagpiePanel);
    l.toggle(tr("Live requests"), tr("Model, provider, elapsed time and today's average speed"), st.cfg.ai.live, |c| c.ai.live ^= true);
    let status = if st.reporting {
        tr("Refreshing…")
    } else if st.report_failed {
        tr("Magpie unavailable")
    } else {
        ""
    };
    l.button(tr("Usage and cost"), status, tr("Refresh"), Act::Usage);
    if let Some(report) = &st.report {
        let mut labels = vec![tr("Today").into(), tr("This week").into(), tr("This month").into()];
        if !report.costs.is_empty() {
            labels.push(plural(14, "day", "days"));
        }
        let opts = labels.into_iter().enumerate().map(|(p, s)| (s, st.period == p, Act::Period(p))).collect::<Vec<_>>();
        l.choose("Magpie", "", &opts);
        let totals = &report.totals[st.period];
        if totals.is_empty() {
            l.note(tr("No numbers yet"));
        }
        // One scale across providers: equal heights mean equal spending.
        let trends = (st.period == smooth_core::usage::magpie::FORTNIGHT).then_some(&report.costs);
        let peak = trends.into_iter().flat_map(|rows| rows.values().flatten()).filter_map(|(_, v)| *v).fold(0., f64::max);
        for (name, t) in totals {
            let mut sub = format!("{} tokens · ${:.2}", t.tokens, t.cost);
            if let Some(rate) = t.speed() {
                sub.push_str(&format!(" · {rate:.1} tok/s"));
            }
            let days = trends.and_then(|rows| rows.get(name));
            let ctl = if days.is_some() { 240. } else { 0. };
            if let (Some(mut r), Some(days)) = (l.row(name, &sub, ctl), days) {
                super::widgets::day_chart(l.ui, r.cut_right(ctl).inset(0., 4.), days, peak, |v| if v > 0. && v < 0.01 { format!("${v}") } else { format!("${v:.2}") });
            }
        }
    }
    if st.routing {
        l.row(tr("Provider routing"), tr("Refreshing…"), 0.0);
    } else {
        let label = if st.routes.is_some() { tr("Close") } else { tr("Show everything") };
        l.button(tr("Provider routing"), tr("Configured order, not live availability"), label, Act::MagpieRoutes);
    }
    if let Some(routes) = &st.routes {
        if routes.is_empty() {
            l.note(tr("No routing rules found"));
        } else {
            for r in routes {
                l.button(&r.name, route_name(&r.policy), tr("Choose"), Act::Open(What::Menu(Menu::Route(r.id.clone()))));
                l.note(&r.chain);
            }
        }
    }
}

fn ai(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    l.group(tr("Accounts"));
    l.section(tr("Where the numbers come from"));
    magpie(l);
    match st.found.t3 {
        Some(n) => {
            let sub = format!("{} {}", tr("Found:"), plural(n as u64, "account with limits", "accounts with limits"));
            l.toggle("T3 Code", &sub, cfg.ai.t3, |c| c.ai.t3 ^= true)
        }
        None => {
            l.row("T3 Code", tr("Not on this PC. It knows the limits of all accounts you use in it"), 0.0);
        }
    }
    let (now, sub) = match (cfg.ai.claude, st.claude_ready, st.found.claude) {
        (true, true, _) => (Claude::Code, tr("Connected: limits update while you use it")),
        (true, _, true) => (Claude::App, tr("Claude Code also tells when limits start over")),
        (false, _, true) => (Claude::Off, tr("Nothing is read")),
        _ => (Claude::Off, tr("Reads your limits from Claude Code, never your account")),
    };
    let mut ways = vec![(tr("Off"), Claude::Off), (tr("App"), Claude::App), ("Claude Code", Claude::Code)];
    ways.retain(|w| w.1 != Claude::App || st.found.claude);
    l.choose("Claude", sub, &ways.into_iter().map(|(n, c)| (n.to_string(), now == c, Act::Claude(c))).collect::<Vec<_>>());
    l.toggle("Codex", tr("Reads what it writes down on this PC"), cfg.ai.codex, |c| c.ai.codex ^= true);
    l.toggle(
        "Gemini · Antigravity Tools",
        if cfg.ai.gemini && !st.reading_limits && !st.accounts.iter().any(|p| p.id.starts_with("gemini:")) { tr("No limits in there") } else { tr("Reads what it writes down on this PC") },
        cfg.ai.gemini,
        |c| c.ai.gemini ^= true,
    );
    l.toggle(
        "OpenCode Quota",
        if cfg.ai.opencode && !st.reading_limits && !st.accounts.iter().any(|p| p.id.starts_with("opencode:")) { tr("No limits in there") } else { tr("Reads what it writes down on this PC") },
        cfg.ai.opencode,
        |c| c.ai.opencode ^= true,
    );
    for (tool, label, hint) in [(Tool::OpenCodeGo, "OpenCode Go", "Choose opencode.exe or opencode-cli.exe to query your limits"), (Tool::Muse, "Muse Code", "Choose muse.exe to query your limits")] {
        match cfg.tools.chosen(tool) {
            Some(path) => {
                l.button(label, path, tr("Reset"), Act::Set(Rc::new(move |c| c.tools.slot(tool).clear())));
                if let Some(error) = st.cli_limits.get(&tool).and_then(|s| s.error) {
                    l.note(tr(error));
                }
            }
            None => l.button(label, tr(hint), tr("Choose"), Act::ChooseTool(tool)),
        }
    }
    for s in &cfg.ai.sources {
        let name = if s.starts_with("https://") { short_url(s) } else { smooth_platform::util::file_stem(s) };
        let sub = match st.found.own.get(s).map(Vec::len) {
            Some(0) => tr("No limits in there").to_string(),
            Some(n) => plural(n as u64, "account with limits", "accounts with limits"),
            None => String::new(),
        };
        let gone = s.clone();
        l.button(&name, &sub, tr("Remove"), Act::Set(Rc::new(move |c| c.ai.sources.retain(|x| *x != gone))));
    }
    l.field(tr("Something else"), tr("A JSON/JSONC file or an https:// address"), Field::Limits, "C:\\…\\limits.jsonc");
    l.button(tr("Example of such a file"), tr("Any program or script can write one"), tr("Copy"), Act::Copy(example_limits(st.today())));
    if !st.accounts.is_empty() {
        l.section(tr("Accounts"));
        let accounts: Vec<_> = smooth_core::usage::placed(&cfg.ai, &st.accounts).collect();
        let count = accounts.len();
        let ids = Rc::new(accounts.iter().map(|(p, _)| p.id.clone()).collect::<Vec<_>>());
        for (i, (p, seat)) in accounts.into_iter().enumerate() {
            let used = p.main(cfg.ai.number, utc(st)).map_or_else(|| p.balance.clone(), |w| limit(&cfg.ai, w.used));
            let sub = if p.maker == p.name { used } else { format!("{}, {used}", p.maker) };
            let to = |s: Seat| -> Change {
                let id = p.id.clone();
                Rc::new(move |c: &mut Config| {
                    c.ai.accounts.insert(id.clone(), s);
                })
            };
            let items = [(tr("On the bar"), Seat::Bar), (tr("In the panel"), Seat::Panel), (tr("Hidden"), Seat::Hidden)].map(|(n, s)| (n.to_owned(), seat == s, Act::Set(to(s))));
            let move_to = |up| {
                let ids = Rc::clone(&ids);
                Act::Set(Rc::new(move |c| c.ai.move_account(&ids, i, up)))
            };
            let w = items.iter().map(|(n, _, _)| l.ui.p.measure(n, 12.5, 600) + 26.).sum::<f32>().min((l.a.w - 2. * ROW_PAD) * 0.60);
            let arrows_w = if count > 1 { 72. } else { 0. };
            if st.edit_limit.as_ref() == Some(&p.id) {
                let fw = (l.a.w - 2. * ROW_PAD) * 0.5;
                if let Some(q) = l.row(&p.name, &sub, fw + 76.) {
                    let cancel = rect(q.right() - 32., q.cy() - 16., 32., 32.);
                    let save = rect(q.right() - 68., q.cy() - 16., 32., 32.);
                    let field = rect(q.right() - 76. - fw, q.cy() - 16., fw, 32.);
                    l.ui.field(field, Field::LimitOpen, r"https://… / C:\…\app.exe", None, 13.);
                    l.ui.icon_button(save, g::CHECK, tr("Save"), Act::Submit(Field::LimitOpen));
                    l.ui.icon_button(cancel, g::CLOSE, tr("Cancel"), Act::EditLimit(None));
                }
            } else if let Some(q) = l.row(&p.name, &sub, w + arrows_w + 36.) {
                let seg_x = q.right() - w;
                let from = l.ui.out.spots.len();
                let link = rect(seg_x - arrows_w - 36., q.cy() - 16., 32., 32.);
                if cfg.ai.open.contains_key(&p.id) {
                    l.ui.chosen(link, 10., 0.16);
                }
                l.ui.icon_button(link, g::LINK, tr("Open link"), Act::EditLimit(Some(p.id.clone()))).tip = Some(tr("Open link").into());
                if i > 0 {
                    l.ui.icon_button(rect(seg_x - 72., q.cy() - 16., 32., 32.), g::UP, tr("Move up"), move_to(true));
                }
                if i + 1 < count {
                    l.ui.icon_button(rect(seg_x - 36., q.cy() - 16., 32., 32.), g::DOWN, tr("Move down"), move_to(false));
                }
                l.ui.segments(rect(seg_x, q.cy() - 17., w, 34.), &items);
                l.ui.out.spots[from..].iter_mut().for_each(|s| s.detail.clone_from(&p.name));
            }
            if seat != Seat::Hidden && !p.windows.is_empty() && !cfg.ai.warn {
                let id = p.id.clone();
                let on = cfg.ai.recover.contains(&id);
                l.switch(
                    tr("Notify on recovery"),
                    &p.name,
                    on,
                    Act::Set(Rc::new(move |c| {
                        if on {
                            c.ai.recover.retain(|x| *x != id);
                        } else {
                            c.ai.recover.push(id.clone());
                        }
                    })),
                );
            }
        }
    }
    l.group(tr("Display"));
    l.section(tr("On the bar"));
    let name = details().into_iter().find(|(_, v)| *v == cfg.ai.detail).unwrap().0;
    let w = l.ui.p.measure(name, 13.0, 600);
    l.select(tr("How much to show"), tr("A click always shows everything"), name, w, Menu::AiDetail);
    l.pick(tr("Numbers and rings show"), "", picks!(cfg.ai.count, ai.count; tr("What is left") => Count::Left, tr("What is used") => Count::Used));
    l.pick(tr("Which limit"), "", picks!(cfg.ai.number, ai.number; tr("The most used") => Number::Fullest, tr("Session") => Number::Session, tr("Week") => Number::Week));
    l.toggle(tr("Keep limit history"), tr("Save percentages and times on this PC for up to 32 days"), cfg.ai.history, |c| c.ai.history ^= true);
    let on = cfg.bar.zone(Island::Ai).is_some();
    let sub = l.room(Island::Ai);
    l.switch(tr("Show this island"), sub, on, Act::Set(Rc::new(move |c| c.bar.set_visible(Island::Ai, !on))));
    l.group(tr("Notifications"));
    l.section(tr("Notifications"));
    l.toggle(tr("Tell me about my limits"), tr("When one is nearly used up, and when it is back"), cfg.ai.warn, |c| c.ai.warn ^= true);
}

const CALENDAR_COLOURS: [(&str, &str); 7] = [("", "Automatic"), ("#7aa2f7", "Blue"), ("#a78bfa", "Violet"), ("#fb7185", "Rose"), ("#fb923c", "Orange"), ("#4ade80", "Green"), ("#2dd4bf", "Teal")];

const CHINA_CALENDAR: &str = "https://cdn.jsdelivr.net/gh/lanceliao/china-holiday-calender@master/holidayCal.ics";

fn calendar_row(l: &mut List, title: &str, sub: &str, current: &str, choose: impl Fn(&'static str) -> Act, remove: Option<Act>) {
    let step = 30.;
    let right_w = CALENDAR_COLOURS.len() as f32 * step + 34.;
    let Some(mut q) = l.row(title, sub, right_w) else {
        return;
    };
    let remove_r = q.cut_right(30.).center(28., 28.);
    q.cut_right(4.);
    let mut cells = [q; CALENDAR_COLOURS.len()];
    for cell in cells.iter_mut().rev() {
        *cell = q.cut_right(step).center(28., 28.);
    }
    let c = l.ui.c;
    for (&(hex, label), r) in CALENDAR_COLOURS.iter().zip(cells) {
        let selected = hex == current;
        let col = crate::state::calendar_ink(c, hex).unwrap_or(c.accent);
        let name = tr(label);
        l.ui.p.circle(r.cx(), r.cy(), 9., col);
        if selected {
            l.ui.p.ring(r.cx(), r.cy(), 12., 1.6, 1., c.text, c.text);
        }
        if hex.is_empty() {
            l.ui.center("A", r, 11., 600, c.on_accent);
        }
        let s = l.ui.spot(r, name, 13., choose(hex));
        s.role = Role::Radio(selected);
        s.detail = title.into();
        s.tip = Some(name.into());
    }
    if let Some(act) = remove {
        l.ui.icon_button(remove_r, g::CLOSE, tr("Remove"), act).detail = title.into();
    }
}

fn feeds(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    l.group(tr("Weather"));
    l.section(tr("Weather"));
    match &cfg.weather.town {
        Some(t) => l.button(&t.name, &t.region, tr("Remove"), Act::Set(Rc::new(|c| c.weather.town = None))),
        None => {
            l.field(tr("Town"), tr("Weather comes from Open-Meteo once you choose one"), Field::Town, tr("Search for a town"));
            for t in st.towns.iter().take(6) {
                l.button(&t.name, &t.region, tr("Choose"), Act::Town(t.clone()));
            }
        }
    }
    l.pick(
        tr("Forecast model"),
        tr("Fill gaps automatically"),
        picks!(cfg.weather.model, weather.model; tr("Automatic") => WeatherModel::Auto, "CMA" => WeatherModel::Cma, "ECMWF" => WeatherModel::Ecmwf, "GFS" => WeatherModel::Gfs),
    );
    l.pick(tr("Units"), "", picks!(cfg.weather.units, weather.units; "°C" => Units::Celsius, "°F" => Units::Fahrenheit));
    if cfg.weather.town.is_some() {
        l.toggle(tr("Air quality"), tr("With °C by the European index, with °F by the American one"), cfg.weather.air, |c| c.weather.air ^= true);
    }
    l.group(tr("Calendars"));
    l.section(tr("Calendars"));
    l.toggle(tr("Chinese holidays and make-up workdays"), tr("Mark days off (休) and workdays (班) from .ics calendars"), cfg.feeds.china_holidays, |c| c.feeds.china_holidays ^= true);
    if cfg.feeds.china_holidays && !cfg.feeds.calendars.iter().any(|s| s == CHINA_CALENDAR) {
        l.button(tr("Chinese holiday calendar"), "ShuYZ · cdn.jsdelivr.net", tr("Subscribe"), Act::Set(Rc::new(|c| c.feeds.subscribe(CHINA_CALENDAR.into(), ""))));
    }
    if !cfg.feeds.calendars.is_empty() {
        let sub = if st.refreshing_calendars {
            tr("Refreshing…")
        } else if cfg.home.remind_minutes > 0 {
            tr("Refreshes every ten minutes")
        } else {
            tr("Refreshes every half hour")
        };
        l.button(tr("Calendars"), sub, tr("Refresh"), Act::RefreshCalendars);
    }
    for (i, u) in cfg.feeds.calendars.iter().enumerate() {
        use crate::jobs::CalendarStatus;
        let title = if u == CHINA_CALENDAR { format!("{}. ShuYZ · {}", i + 1, tr("Chinese holiday calendar")) } else { format!("{}. {}", i + 1, short_url(u)) };
        let status = match st.calendar_status.get(i) {
            Some(CalendarStatus::Current) => tr("Up to date"),
            Some(CalendarStatus::Cached) => tr("Using saved copy"),
            Some(CalendarStatus::Unavailable) => tr("Not available"),
            None => tr("Refreshing…"),
        };
        calendar_row(l, &title, status, cfg.feeds.calendar_colour(i), |hex| Act::Set(Rc::new(move |c| c.feeds.colour_calendar(i, hex))), Some(Act::Set(Rc::new(move |c| c.feeds.unsubscribe(i)))));
    }
    calendar_row(l, tr("New calendar colour"), "", st.calendar_colour, Act::CalendarColour, None);
    l.field(tr("Add a calendar"), tr("Private .ics address from Google, Outlook or Apple"), Field::Calendar, "https://… or C:\\…ics");
    l.note(tr("Holidays come the same way: from the .ics address of a calendar with those of your country."));
    l.group(tr("Accounts"));
    l.section(tr("Accounts"));
    l.field("GitHub", tr("Shows public contributions of this user"), Field::Github, tr("User name"));
}

fn privacy(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    l.group(tr("What stays here"));
    l.section(tr("What stays here"));
    l.note(tr("There is no account and no tracking. Notes, clipboard and screen time live in one folder on this PC and are never sent anywhere."));
    l.note(tr("Login codes are forgotten when Smooth closes, unless you pin one. Notifications are only read while the home panel, the pill or login codes need them."));
    l.toggle(tr("Check microphone sessions"), tr("When off, use Windows activity records only. Some apps may be missing."), cfg.feeds.mic_sessions, |c| c.feeds.mic_sessions ^= true);
    l.toggle(tr("Remember what I copy"), tr("Passwords from password managers are always skipped"), cfg.feeds.clipboard, |c| c.feeds.clipboard ^= true);
    if cfg.feeds.clipboard {
        l.toggle(tr("Leave out keys and tokens"), tr("Text that looks like an access key or a private key is not remembered"), cfg.feeds.skip_secrets, |c| c.feeds.skip_secrets ^= true);
        l.toggle(tr("Show “Copied” in the pill"), "", cfg.feeds.copy_hint, |c| c.feeds.copy_hint ^= true);
        l.button(tr("Clipboard exclusions"), tr("By .exe name. Illustrator is always excluded."), tr("Choose"), Act::ChooseClipboardExclusion);
        for exe in &cfg.feeds.clipboard_exclusions {
            let name = exe.clone();
            l.button(exe, "", tr("Remove"), Act::Set(Rc::new(move |c| c.feeds.clipboard_exclusions.retain(|e| e != &name))));
        }
        if !cfg.feeds.clipboard_exclusions.is_empty() {
            l.note(tr("Copies from unidentified apps are also skipped."));
        }
    }
    // Things can also be dragged there while copying is not remembered.
    l.pick(tr("Forget copied things after"), tr("What you keep stays"), picks!(cfg.feeds.forget_days, feeds.forget_days; tr("Never") => 0, tr("1 day") => 1, tr("1 week") => 7, tr("1 month") => 30));
    l.pick(
        tr("How many copied things are remembered"),
        &tr("And up to {} pictures").replace("{}", &Stash::pictures(cfg.feeds.remember).to_string()),
        picks!(cfg.feeds.remember, feeds.remember; "50" => 50, "150" => 150, "500" => 500),
    );
    l.group(tr("What goes online"));
    l.section(tr("What goes online"));
    l.note(tr("GitHub is asked for new versions, unless you switch that off. The rest only if you switch it on: weather (Open-Meteo), calendars at the addresses you add, public contributions from GitHub. Web searches open in your browser."));
    l.note(tr("Lyrics come from lrclib.net, also only if you switch them on. It is told the title and the artist of each song, once."));
    l.button(tr("Your data"), "", tr("Open folder"), Act::Url(smooth_platform::util::data_dir().to_string_lossy().into_owned()));
    l.button(tr("Settings in a file"), tr("For another PC or to be safe. The addresses of your calendars are in it too"), tr("Save…"), Act::KeepSettings);
    l.button(tr("Settings from a file"), tr("Takes the place of what is set now"), tr("Load…"), Act::LoadSettings);
}

fn about(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    l.section(smooth_core::APP);
    let u = &st.update;
    let title = format!("{} {}", tr("Version"), Version::own());
    let last = || u.looked.map_or(String::new(), |t| tr("looked at {}").replace("{}", &st.clock(minutes(t))));
    match (&u.stage, u.newer()) {
        (Stage::Fetching(_) | Stage::Ready, _) => drop(l.row(&title, tr("Fetching the new version"), 0.0)),
        (_, Some(r)) => l.button(&title, &tr("Smooth {} is here").replace("{}", &r.version.to_string()), tr("See what is new"), Act::Open(What::Update)),
        (Stage::Looking, _) => drop(l.row(&title, tr("Looking for a new version…"), 0.0)),
        (Stage::Failed(e), _) => l.button(&title, e, tr("Look again"), Act::LookForUpdate),
        (Stage::Rest, None) if u.looked.is_some() => l.button(&title, &format!("{} · {}", tr("This is the newest version"), last()), tr("Look again"), Act::LookForUpdate),
        (Stage::Rest, None) => l.button(&title, "", tr("Look for a new one"), Act::LookForUpdate),
    }
    l.toggle(tr("Look for new versions"), tr("Asks GitHub a few times a day; nothing is installed by itself"), cfg.general.updates, |c| c.general.updates ^= true);
    l.note(tr("Free software under the GPL 3.0 licence. An independent project, not connected with Microsoft."));
    l.button(tr("Quit"), tr("The Windows taskbar comes back at once"), tr("Quit"), Act::Quit);
}

/// Limits from anywhere, in the format of `usage::own`.
pub(super) fn details() -> [(&'static str, Detail); 6] {
    [
        (tr("Only rings"), Detail::Rings),
        (tr("Numbers"), Detail::Numbers),
        (tr("Names too"), Detail::Names),
        (tr("Icons"), Detail::Icons),
        (tr("Names and icons"), Detail::Both),
        (tr("Balance"), Detail::Balance),
    ]
}

fn example_limits(today: smooth_core::date::Date) -> String {
    serde_json::json!({
        "name": "Budget", "group": "Work", "balance": "$28.00", "currency": "USD",
        "days": { (today.add(-2).key()): 0.40, (today.add(-1).key()): 1.20, (today.key()): 0.65 },
        "windows": [{"label": "Tokens", "used": 40, "of": 200, "resets_at": today.add(15).key(), "minutes": 43200}]
    })
    .to_string()
}

fn accent(l: &mut List) {
    let st = l.ui.st;
    let cur = st.cfg.look.accent.clone();
    let Some(q) = l.row(tr("Accent"), tr("Automatic follows the wallpaper"), 321.0) else { return };
    let c = l.ui.c;
    let choices = ["", "windows", "#7aa2f7", "#a78bfa", "#f472b6", "#fb7185", "#fb923c", "#facc15", "#4ade80", "#2dd4bf", "#ffffff"];
    let mut x = q.right();
    for hex in choices.iter().rev() {
        let r = rect(x - 28.0, q.cy() - 13.0, 26.0, 26.0);
        x -= 29.0;
        let letter = match *hex {
            "" => "A",
            "windows" => "W",
            _ => "",
        };
        let own = st.look.accent.filter(|_| *hex == "windows").map(|c| smooth_core::color::readable(smooth_core::color::rgb(c)));
        let col = own.or(smooth_core::color::Color::parse(hex)).unwrap_or(st.accent);
        l.ui.p.circle(r.cx(), r.cy(), 10.0, col);
        if *hex == "#ffffff" {
            // It would be lost on light glass.
            l.ui.p.ring(r.cx(), r.cy(), 9.6, 1.0, 1.0, c.faint, c.faint);
        }
        if !letter.is_empty() {
            l.ui.center(letter, r, 11.0, 600, smooth_core::color::rgb(0x101014));
        }
        if *hex == cur {
            l.ui.p.ring(r.cx(), r.cy(), 12.6, 1.8, 1.0, c.text, c.text);
        }
        let v = hex.to_string();
        let name = match *hex {
            "" => tr("Automatic"),
            "windows" => tr("As in Windows"),
            _ => hex,
        };
        l.ui.spot(r, name, 13.0, Act::Set(Rc::new(move |c| c.look.accent = v.clone()))).role = Role::Radio(*hex == cur);
    }
}

/// Where a calendar comes from, without what is secret in its address.
fn short_url(u: &str) -> String {
    match u.split_once("://") {
        Some((_, rest)) => {
            let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
            format!("{}/…", host.rsplit('@').next().unwrap_or_default())
        }
        None => u.rsplit(['\\', '/']).next().unwrap_or(u).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_categories_keep_their_own_selection_and_fit_both_widths() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        assert_eq!(st.last_group(Page::Islands), 1);
        st.choose_group(Page::Apps, 0);
        st.choose_group(Page::Islands, 7);
        assert_eq!(st.last_group(Page::Apps), 0);
        assert_eq!(st.last_group(Page::Islands), 7);
        assert_eq!(st.last_group(Page::About), 0);
        for (w, h) in [(W, H), (880., 450.)] {
            let out = easel.draw(&st, screen(900.), (w, h), |ui| draw(ui, Page::Islands));
            let (area, _) = out.body.unwrap();
            let groups = out.spots.iter().filter(|s| matches!(s.act, Act::SettingsGroup(_))).collect::<Vec<_>>();
            assert_eq!(groups.len(), 12);
            assert!(area.w >= 611.);
            for s in groups {
                assert!(s.r.x >= NAV && s.r.right() <= w && s.r.bottom() <= h);
                assert!(if w == W { s.r.right() <= area.x } else { s.r.bottom() <= area.y });
            }
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::SettingsPage(Page::Home))));
        }
    }
    #[test]
    fn order_page_moves_dock_buttons_without_reordering_menu_items() {
        use crate::ui::tests::{screen, state, Easel};
        use Island::*;
        let (mut st, easel) = (state(), Easel::new());
        st.cfg.bar.split = true;
        st.cfg.bar.classic_split = false;
        st.cfg.bar.left = vec![];
        st.cfg.bar.order = vec![Apps, Pill, Cpu, TaskView, Status];
        st.cfg.bar.right = vec![];
        st.cfg.bar.desktop_by_apps = false;
        let nav = easel.draw(&st, screen(900.), (W, H), |ui| draw(ui, Page::Islands));
        st.settings_group = nav
            .spots
            .iter()
            .find_map(|s| match s.act {
                Act::SettingsGroup(n) if s.label == tr("Order in this area") => Some(n),
                _ => None,
            })
            .unwrap();
        let page = easel.draw(&st, screen(900.), (612., 900.), |ui| body(ui, Page::Islands));
        let right = page.spots.iter().find(|s| s.detail == island_name(Apps) && s.label == tr("Right")).unwrap();
        let Act::Set(apply) = &right.act else { panic!() };
        apply(&mut st.cfg);
        assert_eq!(st.cfg.bar.order, [TaskView, Pill, Cpu, Apps, Status]);
        assert_eq!(Config::parse(&st.cfg.text().unwrap()).bar.order, st.cfg.bar.order);
    }
    #[test]
    fn island_shortcuts_go_to_the_named_tab() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        for (page, group, label) in Island::ALL.iter().copied().filter_map(island_settings) {
            st.settings_group = group;
            let out = easel.draw(&st, screen(900.), (W, H), |ui| draw(ui, page));
            assert!(out.spots.iter().any(|s| s.label == label && matches!(s.act, Act::SettingsGroup(n) if n == group) && matches!(s.role, Role::Radio(true))), "{label}");
        }
    }
    #[test]
    fn search_heading_opens_the_tab_with_the_matching_control() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, e) = (state(), Easel::new());
        let rows = |st: &State, page| e.draw(st, screen(900.), (612., 1800.), |ui| body(ui, page)).spots;
        st.battery = Some(smooth_platform::power::Battery { percent: 78, charging: true, plugged: true, saver: false, minutes: None });
        assert!(st.cfg.look.slide_hover && !st.cfg.status.monochrome_battery);
        for (page, title, label) in [
            (Page::Home, "Water reminder", "Timer and focus"),
            (Page::Islands, "Smaller music text", "Music"),
            (Page::Islands, "Compact status icons", "Clock and status"),
            (Page::Islands, "Monochrome battery icon", "Power and devices"),
            (Page::Look, "Slide hover highlight", "Motion"),
        ] {
            st.drafts.insert(Field::Find, smooth_core::edit::TextBox::new(title));
            let hits = rows(&st, Page::General);
            let links = hits
                .iter()
                .filter_map(|s| match s.act {
                    Act::OpenSettingsGroup(p, group) if p == page && s.label.ends_with(tr(label)) => Some(group),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(links.len(), 1, "{title}");
            st.drafts.clear();
            st.settings_group = links[0];
            assert_ne!(st.settings_group, 0);
            let tab = rows(&st, page);
            let item = tab.iter().find(|s| s.label == tr(title) || s.detail == tr(title) && s.label == "45").unwrap();
            let Act::Set(apply) = &item.act else { panic!() };
            apply(&mut st.cfg);
        }
        st.settings_group = island_settings(Island::Batteries).unwrap().1;
        let power = rows(&st, Page::Islands);
        for label in ["Upright", "Pill", "10 s"] {
            let spot = power.iter().find(|s| s.label == tr(label)).unwrap_or_else(|| panic!("{label}"));
            let Act::Set(apply) = &spot.act else { panic!() };
            apply(&mut st.cfg);
        }
        let saved = Config::parse(&st.cfg.text().unwrap());
        assert_eq!((saved.status.battery_icon, saved.status.battery_place, saved.status.battery_seconds), (BatteryIcon::Upright, BatteryPlace::Pill, 10));
        assert_eq!(saved.home.water_minutes, 45);
        assert!(saved.status.compact_icons && saved.pill.small_text);
        assert!(!saved.look.slide_hover && saved.status.monochrome_battery);
        assert!(saved.reset(keys_of(Page::Look)).look.slide_hover);
        assert_eq!(saved.reset(keys_of(Page::Home)).home.water_minutes, 0);
        let reset = saved.reset(keys_of(Page::Islands));
        assert!(!reset.status.compact_icons && !reset.pill.small_text && !reset.status.monochrome_battery);
        assert_eq!((reset.status.battery_icon, reset.status.battery_place, reset.status.battery_seconds), (BatteryIcon::Classic, BatteryPlace::Auto, 0));
    }
    #[test]
    fn device_switches_control_alerts_even_without_a_battery_or_rings() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, e) = (state(), Easel::new());
        st.settings_group = island_settings(Island::Batteries).unwrap().1;
        st.battery = None;
        st.cfg.status.devices = false;
        st.cfg.status.device_alerts = DeviceAlerts::Off;
        st.net.devices.push(smooth_platform::net::Bluetooth { name: "Mouse".into(), container: 17, battery: Some(12), connected: true, ..Default::default() });
        let rows = |st: &State| e.draw(st, screen(900.), (612., 1800.), |ui| body(ui, Page::Islands)).spots;
        let off = rows(&st);
        assert!(!off.iter().any(|s| s.label == "Mouse" || s.detail == tr("Battery icon")));
        let on = off.iter().find(|s| s.detail == tr("Low device battery") && s.label == tr("On")).unwrap();
        let Act::Set(enable) = &on.act else { panic!() };
        enable(&mut st.cfg);
        let enabled = rows(&st);
        let mouse = enabled.iter().find(|s| s.label == "Mouse").unwrap();
        let Act::Set(mute) = &mouse.act else { panic!() };
        mute(&mut st.cfg);
        assert_eq!(st.cfg.status.muted_devices, [st.net.devices.last().unwrap().alert_key()]);
        assert!(rows(&st).iter().any(|s| s.label == "Mouse" && matches!(s.role, Role::Toggle(false))));
        assert!(st.cfg.reset(keys_of(Page::Islands)).status.muted_devices.is_empty());
    }
    #[test]
    fn settings_tabs_isolate_rows_but_search_reaches_other_groups() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let ctx = screen(900.);
        let chrome = |st: &State, page| easel.draw(st, ctx, (W, H), |ui| draw(ui, page));
        let rows = |st: &State, page| easel.draw(st, ctx, (612., 1200.), |ui| body(ui, page)).spots;
        for (page, label, shown, absent) in [
            (Page::Apps, tr("Window previews"), tr("Preview size"), tr("Magnify icons")),
            (Page::Islands, tr("Dynamic Island"), tr("Show the pill"), tr("Music")),
            (Page::Bar, tr("Position"), tr("Two fixed bars"), tr("Full width")),
        ] {
            st.settings_group = 0;
            let out = chrome(&st, page);
            let item = out.spots.iter().find(|s| s.label == label && matches!(s.act, Act::SettingsGroup(_))).unwrap();
            let Act::SettingsGroup(group) = item.act else { unreachable!() };
            st.settings_group = group;
            let active = chrome(&st, page);
            assert!(active.body.unwrap().1 < out.body.unwrap().1);
            assert!(active.spots.iter().any(|s| s.label == label && matches!(s.role, Role::Radio(true))));
            let controls = rows(&st, page);
            assert!(controls.iter().any(|s| s.label == shown || s.detail == shown), "{shown}");
            assert!(!controls.iter().any(|s| s.label == absent || s.detail == absent));
            st.drafts.insert(Field::Find, smooth_core::edit::TextBox::new(absent));
            assert!(!chrome(&st, page).spots.iter().any(|s| matches!(s.act, Act::SettingsGroup(_))));
            assert!(rows(&st, page).iter().any(|s| s.label == absent || s.detail == absent));
            st.drafts.clear();
        }
    }
    #[test]
    fn screen_scale_follows_the_selected_display_and_presets_restore_automatic() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.displays = [(0, "desk"), (1, "tv")].map(|(monitor, k)| Display { monitor, key: k.into(), name: k.into(), mirrors: vec![] }).into();
        st.only = Some("tv".into());
        st.cfg.general.size = 105.;
        st.cfg.bar.on_screen("tv", |s| s.size = 137);
        st.cfg = Config::parse(&st.cfg.text().unwrap());
        assert_eq!((st.screen_size(0), st.screen_size(1)), (105., 137.));
        st.screen_scale = Some(("tv".into(), 83));
        let out = easel.draw(&st, screen(900.), (612., 1800.), |ui| body(ui, Page::Bar));
        let slider = out.spots.iter().find(|s| matches!(&s.act, Act::Slide(Slide::ScreenSize(k)) if k == "tv")).unwrap();
        assert!((slider.value - 13. / 80.).abs() < 0.001);
        assert_eq!((st.scale_draft("desk"), st.screen_size(1)), (None, 137.));
        st.screen_scale = None;
        let auto = out.spots.iter().find(|s| s.detail == tr("Presets") && s.label == tr("Automatic")).unwrap();
        let Act::Set(set) = &auto.act else { panic!() };
        set(&mut st.cfg);
        assert_eq!((st.screen_size(1), st.scale_draft("tv")), (105., None));
    }
    #[test]
    fn active_window_avoidance_is_a_per_screen_choice() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.displays = [(0, "desk"), (1, "tv")].map(|(monitor, k)| Display { monitor, key: k.into(), name: k.into(), mirrors: vec![] }).into();
        st.only = Some("tv".into());
        st.cfg.bar.hide = Hide::Covered;
        for expected in [Hide::Active, Hide::Covered] {
            let out = easel.draw(&st, screen(900.), (612., 1800.), |ui| body(ui, Page::Bar));
            let toggle = out.spots.iter().find(|s| s.label == tr("Only avoid the active window")).unwrap();
            let Act::Set(change) = &toggle.act else { panic!() };
            change(&mut st.cfg);
            st.cfg = Config::parse(&st.cfg.text().unwrap());
            assert_eq!((st.hide_on(0), st.hide_on(1)), (Hide::Covered, expected));
        }
        assert!(!st.cfg.bar.screens.contains_key("tv"));
    }
    #[test]
    fn position_picker_changes_only_the_selected_screen_and_panels_follow() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.displays = [(0, "desk"), (1, "tv")].map(|(monitor, k)| Display { monitor, key: k.into(), name: k.into(), mirrors: vec![] }).into();
        st.only = Some("tv".into());
        st.cfg.bar.edge = Edge::Bottom;
        st.cfg.bar.on_screen("tv", |s| s.hide = Some(Hide::Always));
        let ctx = screen(900.);
        let paint = |st: &State| easel.draw(st, ctx, (612., 1800.), |ui| body(ui, Page::Bar)).spots;
        let spots = paint(&st);
        assert!(spots.iter().any(|s| matches!(&s.act, Act::Open(What::Menu(Menu::KeepVisible(Some(k)))) if k == "tv")));
        let choose = |st: &mut State, label: &str| {
            let pick = spots.iter().find(|s| s.detail == tr("Place on the screen") && s.label == label).unwrap();
            let Act::Set(set) = &pick.act else { panic!() };
            set(&mut st.cfg);
        };
        choose(&mut st, tr("Top"));
        for monitor in [0, 1] {
            let mut ctx = Ctx { monitor, ..ctx };
            let row = crate::layout::islands(&st, &easel.gfx.shared, &mut ctx, None);
            assert!(!row.is_empty() && row.iter().all(|(_, r)| (r.y < ctx.h / 2.) == (monitor == 1)));
            assert_eq!(crate::layout::from_bottom(&st, ctx, row[0].1.y), monitor == 0);
        }
        st.cfg.bar.split = true;
        assert!(!paint(&st).iter().any(|s| s.detail == tr("Place on the screen") || s.detail == tr("Keep visible when hidden")));
        st.cfg.bar.split = false;
        choose(&mut st, tr("Automatic"));
        assert_eq!(st.edge_for(1, Island::Apps), Edge::Bottom);
    }
    #[test]
    fn native_edge_is_opt_in_and_requires_reserved_space() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let toggle = |st: &State| easel.draw(st, screen(900.), (612., 1800.), |ui| body(ui, Page::Bar)).spots.into_iter().find(|s| s.label == tr("Avoid the white line under maximised windows"));
        st.cfg.general.replace_taskbar = true;
        st.cfg.bar.hide = Hide::Never;
        assert!(!st.cfg.bar.native_edge);
        let Act::Set(set) = toggle(&st).unwrap().act else { panic!() };
        set(&mut st.cfg);
        assert!(st.cfg.bar.native_edge);
        st.cfg.bar.hide = Hide::Always;
        assert!(toggle(&st).is_none());
        st.cfg.bar.split = true;
        let Act::Set(set) = toggle(&st).unwrap().act else { panic!() };
        set(&mut st.cfg);
        assert!(!st.cfg.bar.native_edge);
        st.cfg.bar.classic_split = true;
        assert!(toggle(&st).is_some());
        st.cfg.bar.reserve_space = false;
        assert!(toggle(&st).is_none());
        st.cfg.bar.reserve_space = true;
        st.cfg.general.replace_taskbar = false;
        assert!(toggle(&st).is_none());
    }
    #[test]
    fn usage_period_switches_to_the_provider_trend_without_extra_reads() {
        use crate::ui::tests::{screen, state, Easel};
        use smooth_core::usage::{magpie, own};
        let (mut st, easel) = (state(), Easel::new());
        let day = smooth_core::date::Date::new(2026, 12, 14);
        st.now = day.at(720);
        st.cfg.ai.magpie = true;
        let series: Vec<_> = (0..14).rev().map(|i| serde_json::json!({"time":day.add(-i).key(), "by":{"provider":{"cloud":{"tokens":10,"calls":1,"cost":0.005}}}})).collect();
        st.report = magpie::report(&serde_json::json!({"series":series}).to_string(), |_| None);
        let paint = |st: &State| easel.draw(st, screen(900.), (612., 1800.), |ui| body(ui, Page::Ai)).spots;
        let first = paint(&st);
        assert!(!first.iter().any(|s| matches!(s.role, Role::Progress)));
        assert!(first.iter().any(|s| matches!(s.act, Act::Period(magpie::FORTNIGHT))));
        st.period = magpie::FORTNIGHT;
        let second = paint(&st);
        let bars = second.iter().filter(|s| matches!(s.role, Role::Progress)).collect::<Vec<_>>();
        assert_eq!(bars.len(), 14);
        assert!(bars.iter().all(|s| s.r.right() <= 612. && s.tip.as_ref().unwrap().ends_with("$0.005")));
        let json = second
            .iter()
            .find_map(|s| match &s.act {
                Act::Copy(t) if t.contains("\"days\"") => Some(t),
                _ => None,
            })
            .unwrap();
        let sample = own(json, "example", st.now);
        assert_eq!(sample[0].daily.recent(day).len(), 3);
    }

    #[test]
    fn glass_controls_follow_the_chosen_border_and_reset_together() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.cfg = Config::parse("[look]\ntint=0.1\nborder_width=4\nborder_colour='#16ba83'\nshadow_size=2.0\nshadow_offset=-12\nshadow_colour='#aa4411'\n[bar]\nisland_gap=24");
        let paint = |st: &State| easel.draw(st, screen(900.), (612., 1800.), |ui| body(ui, Page::Look)).spots;
        let spots = paint(&st);
        for (slide, value) in [(Slide::Tint, 0.), (Slide::IslandGap, 1.), (Slide::BorderWidth, 1.), (Slide::ShadowSize, 1.), (Slide::ShadowOffset, 0.)] {
            let spot = spots.iter().find(|s| matches!(&s.act, Act::Slide(a) if *a == slide)).unwrap();
            assert_eq!(spot.value, value);
        }
        let choose = |st: &mut State, label: &'static str| {
            let choice = spots.iter().find(|s| s.detail == tr("Border") && s.label == tr(label)).unwrap();
            let Act::Set(set) = &choice.act else { panic!() };
            set(&mut st.cfg);
            st.colour();
        };
        choose(&mut st, "Coloured");
        st.cfg = Config::parse(&st.cfg.text().unwrap());
        st.sync_accent();
        assert_eq!(st.draft(Field::BorderColour), "#16ba83");
        assert_eq!(st.draft(Field::ShadowColour), "#aa4411");
        st.cfg.look.shadows = 0.;
        assert!(!paint(&st).iter().any(|s| matches!(s.act, Act::Slide(Slide::ShadowSize | Slide::ShadowOffset)) || s.detail == tr("Shadow colour")));
        assert_eq!((st.pal.rim.0.hex(), st.pal.rim_width, st.pal.tint.0.a), ("#16ba83".into(), 4., 0.1));
        assert!(paint(&st).iter().any(|s| s.detail == tr("Border colour")));
        st.cfg.look.border_colour.clear();
        st.colour();
        assert_eq!(st.pal.rim.0.hex(), st.pal.accent.hex());
        choose(&mut st, "Off");
        assert_eq!(st.pal.rim.0.a, 0.);
        assert!(!paint(&st).iter().any(|s| matches!(s.act, Act::Slide(Slide::BorderWidth))));
        let reset = st.cfg.reset(keys_of(Page::Look));
        assert_eq!((reset.look, reset.bar.island_gap), (Look::default(), 8));
    }
    #[test]
    fn start_height_and_native_switching_reset_with_their_own_pages() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.settings_group = 2;
        st.cfg.search.start_height = 90;
        let start = easel.draw(&st, screen(900.), (612., 1500.), |ui| body(ui, Page::Search));
        assert!(start.spots.iter().any(|s| matches!(s.act, Act::Slide(Slide::StartHeight))));
        st.settings_group = 4;
        st.cfg.general.alt_tab = true;
        let apps = easel.draw(&st, screen(900.), (612., 1500.), |ui| body(ui, Page::Apps));
        let choice = apps.spots.iter().find(|s| s.label == tr("Let Windows activate the selected window")).unwrap();
        let Act::Set(set) = &choice.act else { panic!() };
        set(&mut st.cfg);
        assert!(st.cfg.switcher.native_activation);
        let reset = st.cfg.reset(keys_of(Page::Apps));
        assert!(!reset.switcher.native_activation);
        assert_eq!(reset.search.start_height, 90);
        assert_eq!(reset.reset(keys_of(Page::Search)).search.start_height, 0);
    }
    #[test]
    fn native_restore_does_not_require_taking_over_alt_tab() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.cfg.general.alt_tab = false;
        st.settings_group = 4;
        let spots = easel.draw(&st, screen(900.), (612., 900.), |ui| body(ui, Page::Apps)).spots;
        let choice = spots.iter().find(|s| s.label == tr("Let Windows restore minimized windows")).unwrap();
        let Act::Set(set) = &choice.act else { panic!() };
        set(&mut st.cfg);
        assert!(st.cfg.bar.native_restore && !st.cfg.general.alt_tab);
        assert!(!st.cfg.reset(keys_of(Page::Apps)).bar.native_restore);
    }
    #[test]
    fn group_minimising_is_an_independent_app_choice() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.settings_group = 1;
        let spots = easel.draw(&st, screen(900.), (612., 3400.), |ui| body(ui, Page::Apps)).spots;
        let choice = spots.iter().find(|s| s.detail == tr("Several windows of an app") && s.label == tr("Minimize all")).unwrap();
        let Act::Set(set) = &choice.act else { panic!() };
        set(&mut st.cfg);
        assert_eq!(st.cfg.bar.several, Several::Minimize);
        assert_eq!(st.cfg.reset(keys_of(Page::Apps)).bar.several, Several::Next);
    }
    #[test]
    fn clicked_screen_choices_change_only_the_placement_policy() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.cfg.bar.open_here = true;
        let spots = easel.draw(&st, screen(900.), (612., 3400.), |ui| body(ui, Page::Apps)).spots;
        for (label, expected) in [("New windows", OpenOnScreen::New), ("All windows", OpenOnScreen::All), ("Off", OpenOnScreen::Off)] {
            let choice = spots.iter().find(|s| s.detail == tr("Open on the clicked screen") && s.label == tr(label)).unwrap();
            let Act::Set(set) = &choice.act else { panic!() };
            set(&mut st.cfg);
            assert_eq!(st.cfg.bar.open_on_screen, expected);
            let reset = st.cfg.reset(keys_of(Page::Apps));
            assert_eq!(reset.bar.open_on_screen, OpenOnScreen::Off);
            assert!(reset.bar.open_here);
        }
    }
    #[test]
    fn windows_shortcut_exceptions_survive_a_master_toggle_and_reset_with_the_page() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.cfg = Config::parse("[general]\nwin_key = true\nsearch_key = false");
        st.cfg.home.notifications = true;
        let spots = easel.draw(&st, screen(900.), (612., 2400.), |ui| body(ui, Page::Keys)).spots;
        let toggle = |cfg: &mut Config, label: &str| {
            let Act::Set(change) = &spots.iter().find(|s| s.label == label).unwrap().act else { panic!() };
            change(cfg);
        };
        assert!(st.cfg.general.pass_through.is_empty());
        toggle(&mut st.cfg, "Win+1–9");
        assert!(st.cfg.takes_start_key());
        toggle(&mut st.cfg, tr("Windows key"));
        let mut saved = Config::parse(&st.cfg.text().unwrap());
        assert!(!saved.general.win_key && !saved.general.search_key);
        toggle(&mut saved, tr("Windows key"));
        assert_eq!(saved.general.pass_through, [WinShortcut::App]);
        toggle(&mut saved, "Win+1–9");
        for label in ["Win / Ctrl+Esc", "Win+1–9", "Win+Shift+1–9", "Win+Alt+1–9", "Win+Ctrl+Shift+1–9", "Win+A", "Win+B", "Win+X", "Win+N", "Win+Ctrl+V"] {
            toggle(&mut saved, label);
        }
        assert_eq!(saved.general.pass_through, WinShortcut::ALL);
        assert!(!saved.takes_start_key());
        let reset = saved.reset(keys_of(Page::Keys));
        assert!(reset.general.pass_through.is_empty() && reset.takes_start_key());
    }
    #[test]
    fn run_is_opt_in_and_resets_with_the_shortcuts() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.cfg.general.win_key = false;
        assert!(!st.cfg.general.run_key);
        let spots = easel.draw(&st, screen(900.), (612., 1800.), |ui| body(ui, Page::Keys)).spots;
        let Act::Set(toggle) = &spots.iter().find(|s| s.label == "Win+R").unwrap().act else { panic!() };
        toggle(&mut st.cfg);
        let saved = Config::parse(&st.cfg.text().unwrap());
        assert!(saved.general.run_key && !saved.general.win_key);
        assert!(!saved.reset(keys_of(Page::Keys)).general.run_key);
    }
    #[test]
    fn profile_shortcut_round_trips_and_resets_without_switching_layouts() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.cfg.bar.select_layout(true);
        let spots = easel.draw(&st, screen(900.), (612., 1800.), |ui| body(ui, Page::Keys)).spots;
        for (label, expected) in [("F9", ProfileKey::F9), ("F10", ProfileKey::F10), ("F11", ProfileKey::F11), (tr("Off"), ProfileKey::Off)] {
            let choice = spots.iter().find(|s| s.detail == tr("Bar profile") && s.label == label).unwrap();
            let Act::Set(set) = &choice.act else { panic!() };
            set(&mut st.cfg);
            let saved = Config::parse(&st.cfg.text().unwrap());
            assert_eq!(saved.general.profile_key, expected);
            let reset = saved.reset(keys_of(Page::Keys));
            assert_eq!(reset.general.profile_key, ProfileKey::Off);
            assert!(reset.bar.focus_layout);
        }
    }
    #[test]
    fn thumbnail_options_and_pill_width_reset_on_their_own_pages() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let paint = |st: &State, page| easel.draw(st, screen(900.), (612., 1000.), |ui| body(ui, page)).spots;
        st.settings_group = 2;
        for label in ["Show window titles", "Compact preview spacing"] {
            let spots = paint(&st, Page::Apps);
            let Act::Set(toggle) = &spots.iter().find(|s| s.label == tr(label)).unwrap().act else { panic!() };
            toggle(&mut st.cfg);
        }
        st.cfg.bar.preview_list = true;
        assert!(paint(&st, Page::Apps).iter().all(|s| s.label != tr("Show window titles") && s.label != tr("Compact preview spacing")));
        st.settings_group = 7;
        for (label, width) in [("220 px", PillWidth::Medium), ("340 px", PillWidth::Wide)] {
            let spots = paint(&st, Page::Islands);
            let choice = spots.iter().find(|s| s.detail == tr("Minimum pill width") && s.label == label).unwrap();
            let Act::Set(set) = &choice.act else { panic!() };
            set(&mut st.cfg);
            let saved = Config::parse(&st.cfg.text().unwrap());
            assert_eq!(saved.pill.width, width);
            assert!(!saved.bar.preview_names && saved.bar.tight_previews);
            let reset = saved.reset(keys_of(Page::Apps));
            assert!(reset.bar.preview_names && !reset.bar.tight_previews);
            assert_eq!(reset.pill.width, width);
            assert_eq!(saved.reset(keys_of(Page::Islands)).pill.width, PillWidth::Auto);
        }
    }
    #[test]
    fn player_wheel_is_optional_and_resets_with_islands() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        assert!(!st.cfg.pill.player_wheel);
        let spots = easel.draw(&st, screen(900.), (612., 6400.), |ui| body(ui, Page::Islands)).spots;
        let Act::Set(toggle) = &spots.iter().find(|s| s.label == tr("Scroll to adjust player volume")).unwrap().act else { panic!() };
        toggle(&mut st.cfg);
        let saved = Config::parse(&st.cfg.text().unwrap());
        assert!(saved.pill.player_wheel);
        assert!(!saved.reset(keys_of(Page::Islands)).pill.player_wheel);
    }
    #[test]
    fn music_progress_choices_round_trip_and_reset_with_islands() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.cfg = Config::parse("[pill]\nprogress=true");
        assert!(st.cfg.pill.progress && !st.cfg.pill.progress_fill);
        let spots = easel.draw(&st, screen(900.), (612., 6400.), |ui| body(ui, Page::Islands)).spots;
        for (label, expected) in [("Background", (true, true)), ("Thin line", (true, false)), ("Off", (false, false))] {
            let choice = spots.iter().find(|s| s.detail == tr("How far the song is") && s.label == tr(label)).unwrap();
            let Act::Set(set) = &choice.act else { panic!() };
            set(&mut st.cfg);
            let saved = Config::parse(&st.cfg.text().unwrap());
            assert_eq!((saved.pill.progress, saved.pill.progress_fill), expected);
            let reset = saved.reset(keys_of(Page::Islands));
            assert!(!reset.pill.progress && !reset.pill.progress_fill);
        }
    }
    #[test]
    fn full_screen_level_positions_are_selectable() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.drafts.insert(Field::Find, smooth_core::edit::TextBox::new(tr("Full-screen volume and brightness")));
        for (label, choice) in [("Top", LevelAt::Top), ("Bottom", LevelAt::Bottom), ("Left", LevelAt::Left), ("Right", LevelAt::Right), ("Pill", LevelAt::Pill)] {
            let out = easel.draw(&st, screen(900.), (612., 800.), |ui| body(ui, Page::Islands));
            let spot = out.spots.iter().find(|s| s.label == tr(label) && s.detail == tr("Full-screen volume and brightness")).unwrap();
            let Act::Set(set) = &spot.act else { panic!() };
            set(&mut st.cfg);
            assert_eq!(st.cfg.pill.levels, choice);
        }
    }
    #[test]
    fn pill_placement_is_independent_of_notification_delivery_and_bar_preferences() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.cfg.general.replace_taskbar = true;
        st.cfg.alerts.card = Corner::TopIsland;
        let paint = |st: &State| easel.draw(st, screen(900.), (612., 12000.), |ui| body(ui, Page::Islands)).spots;
        for (label, position) in [("Pill only", PillPlace::Only), ("Top center", PillPlace::Top), ("On the bar", PillPlace::Bar)] {
            let spots = paint(&st);
            let row = spots.iter().find(|s| s.detail == tr("Pill position") && s.label == tr(label)).unwrap();
            let Act::Set(set) = &row.act else { panic!() };
            set(&mut st.cfg);
            assert_eq!(st.cfg.pill.position, position);
            assert_eq!(st.cfg.alerts.card, Corner::TopIsland);
            assert_eq!(st.cfg.replaces_taskbar(), position != PillPlace::Only);
            let now = paint(&st);
            let option = now.iter().find(|s| s.label == tr("Keep the pill over full-screen apps"));
            assert_eq!(option.is_some(), position != PillPlace::Bar);
            if let Some(spot) = option {
                let Act::Set(toggle) = &spot.act else { panic!() };
                let before = st.cfg.pill.over_full;
                toggle(&mut st.cfg);
                assert_ne!(st.cfg.pill.over_full, before);
                assert!(!st.cfg.alerts.over_full);
                assert!(!st.cfg.reset(keys_of(Page::Islands)).pill.over_full);
            }
            assert_eq!(st.cfg.reset(keys_of(Page::Islands)).pill.position, PillPlace::Bar);
        }
    }
    #[test]
    fn top_island_is_optional_and_all_corners_are_still_selectable() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let paint = |st: &State| easel.draw(st, screen(900.), (612., 1100.), |ui| body(ui, Page::Alerts)).spots;
        let select = |st: &mut State, label: &str| {
            let spots = paint(st);
            let Act::Set(set) = &spots.iter().find(|s| s.label == label).unwrap().act else { panic!() };
            set(&mut st.cfg);
        };
        select(&mut st, tr("Top island"));
        assert!(st.cfg.alerts.in_pill && st.cfg.alerts.card == Corner::TopIsland);
        assert!(paint(&st).iter().any(|s| matches!(s.act, Act::PreviewNotice)));
        assert!(!st.cfg.alerts.sound);
        select(&mut st, "Windows");
        assert!(st.cfg.alerts.sound && !st.cfg.quick.chime);
        assert!(!st.cfg.alerts.stack);
        select(&mut st, tr("Stack incoming notifications"));
        assert!(st.cfg.alerts.stack);
        select(&mut st, tr("Show message first"));
        assert!(st.cfg.alerts.message_first);
        select(&mut st, tr("Card"));
        assert!(!st.cfg.alerts.pulse);
        select(&mut st, tr("Pulse the card outline"));
        assert!(st.cfg.alerts.pulse);
        assert!(!st.cfg.reset(keys_of(Page::Alerts)).alerts.pulse);
        assert!(!paint(&st).iter().any(|s| s.label == tr("Show message first")));
        assert!(!paint(&st).iter().any(|s| s.label == tr("Stack incoming notifications")));
        for (symbol, corner) in [("↖", Corner::TopLeft), ("↑", Corner::TopCenter), ("↗", Corner::TopRight), ("↙", Corner::BottomLeft), ("↓", Corner::BottomCenter), ("↘", Corner::BottomRight)]
        {
            select(&mut st, symbol);
            assert_eq!(st.cfg.alerts.card, corner);
            assert!(paint(&st).iter().any(|s| matches!(s.act, Act::PreviewNotice)));
        }
        select(&mut st, tr("Pill"));
        assert!(st.cfg.alerts.in_pill && st.cfg.alerts.card == Corner::Off);
        select(&mut st, tr("Off"));
        assert!(!st.cfg.alerts.in_pill);
        assert!(!paint(&st).iter().any(|s| s.label == "Windows"));
    }
    #[test]
    fn hiding_windows_banners_keeps_the_notification_feed_and_the_pill() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let paint = |st: &State| easel.draw(st, screen(900.), (612., 1100.), |ui| body(ui, Page::Alerts)).spots;
        let title = tr("Hide the banners of Windows");
        st.cfg.alerts.only_ours = false;
        st.cfg.alerts.in_pill = true;
        let spots = paint(&st);
        let Act::Set(toggle) = &spots.iter().find(|s| s.label == title).unwrap().act else { panic!() };
        toggle(&mut st.cfg);
        assert!(st.cfg.reads_notifications() && st.cfg.alerts.in_pill && st.cfg.hides_banners());
        st.notes_denied = true;
        let denied = paint(&st);
        assert!(denied.iter().any(|s| matches!(&s.act, Act::Url(url) if url == "ms-settings:privacy-notifications")));
        assert!(!denied.iter().any(|s| s.label == title));
        st.notes_denied = false;
        st.cfg.alerts.in_pill = false;
        assert!(!st.cfg.hides_banners());
        assert!(!paint(&st).iter().any(|s| s.label == title));
    }

    #[test]
    fn quick_settings_resize_buttons_move_both_visible_and_hidden_tiles() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let paint = |st: &State| easel.draw(st, screen(900.), (612., 1900.), |ui| body(ui, Page::Quick)).spots;
        for (t, destination) in [(Tile::Hotspot, "Wide tiles"), (Tile::Sound, "Small tiles")] {
            let name = crate::views::quick::tile(t).1;
            let spots = paint(&st);
            let button = spots.iter().find(|s| s.label == tr(destination) && s.detail == name).unwrap();
            let Act::Set(resize) = &button.act else { panic!() };
            let shown = st.cfg.quick.tiles.contains(&t);
            resize(&mut st.cfg);
            assert_eq!(st.cfg.quick.tiles.contains(&t), shown);
            assert_ne!(st.cfg.quick.wide(t), t.wide());
            assert!(!paint(&st).iter().any(|s| s.label == tr(destination) && s.detail == name));
        }
        st.cfg.quick.tiles = vec![Tile::Quiet, Tile::BatterySaver, Tile::Sound];
        let spots = paint(&st);
        let up = spots.iter().find(|s| s.detail == tr("Sound") && s.label == tr("Move up")).unwrap();
        let Act::Set(move_up) = &up.act else { panic!() };
        move_up(&mut st.cfg);
        assert_eq!(st.cfg.quick.tiles, [Tile::Sound, Tile::BatterySaver, Tile::Quiet]);
    }
    #[test]
    fn account_buttons_reorder_the_saved_list_without_changing_the_source() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.accounts = smooth_core::usage::own(r#"[{"name":"First","balance":"$5"},{"name":"Second","balance":"$8"}]"#, "file", 1);
        st.settings_group = 1;
        let paint = |st: &State| easel.draw(st, screen(900.), (612., 2200.), |ui| body(ui, Page::Ai)).spots;
        let spots = paint(&st);
        let up = spots.iter().find(|s| s.detail == "Second" && s.label == tr("Move up")).unwrap();
        assert!(spots.iter().all(|s| s.detail != "First" || s.label != tr("Move up")));
        let Act::Set(change) = &up.act else { panic!() };
        change(&mut st.cfg);
        st.cfg.ai.detail = Detail::Both;
        st.cfg = Config::parse(&st.cfg.text().unwrap());
        assert_eq!(st.cfg.ai.detail, Detail::Both);
        assert_eq!(st.cfg.ai.order, ["file#Second", "file#First"]);
        assert_eq!(st.accounts[0].name, "First");
        assert!(paint(&st).iter().any(|s| s.detail == "First" && s.label == tr("Move up")));
        assert!(st.cfg.reset(&reset(Page::Ai).1).ai.order.is_empty());
        assert!(spots.iter().any(|s| matches!(&s.act, Act::EditLimit(Some(id)) if id == "file#Second")));
        st.edit_limit = Some("file#Second".into());
        let edit = paint(&st);
        assert!(edit.iter().any(|s| matches!(s.act, Act::Submit(Field::LimitOpen))));
        assert!(edit.iter().any(|s| matches!(s.act, Act::EditLimit(None))));
        assert!(edit.iter().any(|s| matches!(&s.act, Act::EditLimit(Some(id)) if id == "file#First")));
    }
    #[test]
    fn calendar_swatches_apply_to_one_source_without_exposing_private_links() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.cfg.feeds.subscribe("https://example.org?private".into(), "");
        st.cfg.feeds.subscribe("https://user:private@example.org/holiday".into(), "#4ade80");
        let paint = |st: &State| easel.draw(st, screen(900.), (612., 1100.), |ui| body(ui, Page::Feeds)).spots;
        let spots = paint(&st);
        assert!(!spots.iter().any(|s| s.detail.contains("private") || s.label.contains("private")));
        let Act::Set(toggle) = &spots.iter().find(|s| s.label == tr("Chinese holidays and make-up workdays")).unwrap().act else { panic!() };
        toggle(&mut st.cfg);
        assert!(st.cfg.feeds.china_holidays);
        assert!(!st.cfg.reset(&reset(Page::Feeds).1).feeds.china_holidays);
        assert!(spots.iter().any(|s| matches!(s.act, Act::RefreshCalendars)));
        assert!(!spots.iter().any(|s| s.label == tr("Subscribe")));
        let enabled = paint(&st);
        let Act::Set(subscribe) = &enabled.iter().find(|s| s.label == tr("Subscribe")).unwrap().act else { panic!() };
        subscribe(&mut st.cfg);
        subscribe(&mut st.cfg);
        assert_eq!(st.cfg.feeds.calendars.len(), 3);
        assert_eq!(st.cfg.feeds.calendars[2], CHINA_CALENDAR);
        assert!(!paint(&st).iter().any(|s| s.label == tr("Subscribe")));
        st.cfg.feeds.unsubscribe(2);
        assert_eq!(spots.iter().filter(|s| matches!(s.act, Act::CalendarColour(_))).count(), CALENDAR_COLOURS.len());
        let first = spots.iter().find(|s| s.detail == "1. example.org/…" && s.label == tr("Rose")).unwrap();
        let Act::Set(change) = &first.act else { panic!() };
        change(&mut st.cfg);
        assert_eq!(st.cfg.feeds.calendar_colour(0), "#fb7185");
        assert_eq!(st.cfg.feeds.calendar_colour(1), "#4ade80");
        let spots = paint(&st);
        assert!(spots.iter().any(|s| s.detail == "1. example.org/…" && s.label == tr("Rose") && matches!(s.role, Role::Radio(true))));
        let Act::Set(remove) = &spots.iter().find(|s| s.detail == "1. example.org/…" && s.label == tr("Remove")).unwrap().act else { panic!() };
        remove(&mut st.cfg);
        assert_eq!(st.cfg.feeds.calendar_colour(0), "#4ade80");
    }
    #[test]
    fn the_microphone_session_switch_is_independent_of_the_clipboard() {
        use crate::ui::tests::{screen, state, Easel};
        let mut st = state();
        st.cfg.feeds.clipboard = false;
        let page = Easel::new().draw(&st, screen(900.), (612., 1100.), |ui| body(ui, Page::Privacy));
        let Act::Set(toggle) = &page.spots.iter().find(|s| s.label == tr("Check microphone sessions")).unwrap().act else { panic!() };
        assert!(!st.cfg.feeds.mic_sessions);
        toggle(&mut st.cfg);
        assert!(st.cfg.feeds.mic_sessions);
        assert!(!st.cfg.feeds.clipboard);
        assert!(!st.cfg.reset(&reset(Page::Privacy).1).feeds.mic_sessions);
    }
    #[test]
    fn clipboard_exclusions_are_removable_by_name_and_survive_a_settings_reset() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let paint = |st: &State| easel.draw(st, screen(900.), (612., 1100.), |ui| body(ui, Page::Privacy)).spots;
        st.cfg.feeds.exclude_clipboard_app("Notes.exe");
        st.cfg.feeds.exclude_clipboard_app("Editor.exe");
        st.cfg = st.cfg.reset(&reset(Page::Privacy).1);
        let rows = paint(&st);
        assert!(rows.iter().any(|s| matches!(s.act, Act::ChooseClipboardExclusion)));
        let Act::Set(remove) = &rows.iter().find(|s| s.detail == "Notes.exe" && s.label == tr("Remove")).unwrap().act else { panic!() };
        remove(&mut st.cfg);
        assert_eq!(st.cfg.feeds.clipboard_exclusions, ["Editor.exe"]);
        st.cfg.feeds.clipboard = false;
        assert!(!paint(&st).iter().any(|s| matches!(s.act, Act::ChooseClipboardExclusion) || s.detail == "Editor.exe"));
    }
    #[test]
    fn every_setting_is_on_one_page_or_stays_when_all_start_over() {
        // What people have put together themselves, or what is not on a page at all.
        let stays = [
            "general.name",
            "general.welcomed",
            "games.exes",
            "bar.pins",
            "bar.folders",
            "bar.screen_pins",
            "bar.start_pins",
            "bar.hidden_apps",
            "bar.always_show",
            "bar.icons",
            "bar.profiles",
            // Reset edits the live profile without discarding the other arrangement or its return path.
            "bar.focus_layout",
            "bar.restore_layout",
            "bar.other_layout",
            "bar.tray_pins",
            "bar.tray_text",
            "bar.tray_order",
            "bar.tray_hidden",
            "pill.words",
            "pill.quiet",
            "search.own",
            "search.hidden",
            "search.aliases",
            "alerts.muted",
            "weather.town",
            "feeds.github",
            "feeds.calendars",
            "feeds.clipboard_exclusions",
            "quick.sound_presets",
            "feeds.calendar_colours",
            "ai.sources",
            "ai.accounts",
            "ai.open",
        ];
        let on_pages = reset(Page::About).1;
        let mut all: Vec<&str> = on_pages.iter().chain(&stays).copied().collect();
        all.sort();
        assert!(all.windows(2).all(|w| w[0] != w[1]), "twice: {all:?}");
        let first = serde_json::to_value(Config::default()).unwrap();
        for (section, keys) in first.as_object().unwrap() {
            for key in keys.as_object().unwrap().keys() {
                let name = format!("{section}.{key}");
                assert!(all.contains(&name.as_str()), "{name} is on no page, see keys_of");
            }
        }
        // A key that was renamed would not be reset any more.
        for name in on_pages {
            let (section, key) = name.split_once('.').unwrap();
            // An optional setting can be present with a null default.
            assert!(first[section].get(key).is_some(), "{name}");
        }
    }
}
