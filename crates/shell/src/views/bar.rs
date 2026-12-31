//! The bar: the islands and the pill at rest.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_core::agents::Phase;
use smooth_core::bluetooth::DeviceKind;
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Ai, AtRest, Bar, BatteryIcon, Count, Desks, Detail, DiskShows, Edge, GpuShows, Island, Marks, Meters, Percentage, PillWidth, Several, StartButton, Status, Symbol};
use smooth_core::date::{countdown, minutes, Date};
use smooth_core::feeds::Sky;
use smooth_core::folders;
use smooth_core::i18n::{plural, span, tr};
use smooth_core::stash::StashKind;
use smooth_core::{rect, Rect};
use smooth_platform::media::Cmd;
use smooth_platform::stats::{Disk, DriveHeat, Gpu};
use smooth_platform::tray::Pace;

pub const H: f32 = 40.0;
pub const PILL_H: f32 = 46.0;
/// The sprite of the mark, among those of the apps, and the picture for it among the chosen ones.
pub const START: &str = "start:";
pub const BIN: &str = "shell:RecycleBinFolder";
/// The picture of a screenshot in the pill.
const SHOT_H: f32 = 34.0;
const SHOT_GAP: f32 = 6.0;
pub const SHOT_ROUND: f32 = 10.0;
/// The most room for words of one's own.
const WORDS_W: f32 = 320.0;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);

/// Lays things out from left to right. Without a painter it only measures.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    origin: f32,
    x: f32,
    h: f32,
    spacing: f32,
    text_scale: f32,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.origin + self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w * self.spacing;
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.wide(s, size, weight).max(self.wide(like, size, weight)).ceil() + 1.0;
        let sh = self.sh;
        let k = self.text_scale;
        let scaled = size * k;
        self.add(w, |ui, r| {
            // Each in the middle of the island, two sizes next to each other could be a pixel apart. What is bigger stands alone.
            let up = if size < 14.0 { sh.baseline(s, scaled, weight) - sh.baseline("0", 13.0 * k, 400) } else { 0.0 };
            ui.text(s, r.offset(0.0, -up), scaled, weight, col)
        });
    }
    fn wide(&self, s: &str, size: f32, weight: u16) -> f32 {
        self.sh.measure(s, size * self.text_scale, weight, None).0
    }
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.p.icon(glyph, r, size, col));
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let h = if i == Island::Pill { pill_height(st, ctx.monitor) } else { H };
    let mut f = Flow { ui: None, sh, c: st.pal, origin: 0., x: 0.0, h, spacing: 1.0, text_scale: 1.0 };
    island(&mut f, st, ctx, i);
    (f.x.ceil(), h)
}
/// A preference, not a claim on the space needed by app icons.
pub fn pill_width(st: &State, monitor: isize) -> f32 {
    let base = match st.cfg.pill.width {
        PillWidth::Auto => return 0.,
        PillWidth::Medium => 220.,
        PillWidth::Wide => 340.,
    };
    match st.pill(monitor) {
        Pill::Idle if matches!(st.cfg.pill.at_rest, AtRest::Dot | AtRest::Nothing) => 0.,
        Pill::Shot => 0.,
        Pill::Media if st.folded_cover(monitor) => 0.,
        _ => base,
    }
}
pub fn pill_rest(st: &State) -> f32 {
    if st.cfg.pill.equal {
        H
    } else {
        PILL_H
    }
}
pub fn pill_height(st: &State, monitor: isize) -> f32 {
    match st.pill(monitor) {
        Pill::Toast => 62.0,
        Pill::Idle if st.cfg.pill.at_rest == AtRest::Dot && !st.cfg.pill.playful => H,
        _ => pill_rest(st),
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c, h) = (ui.st, ui.ctx, ui.c, ui.p.area().h);
    let spot_start = ui.out.spots.len();
    let sh = ui.p.shared();
    if let Some(whole) = whole(st, i, ctx.monitor) {
        let a = ui.p.area();
        if i == Island::Pill && st.pill(ctx.monitor) == Pill::Media {
            if let Some(tint) = cover_tint(st) {
                let (top, bottom) = if c.dark { (0.21, 0.06) } else { (0.13, 0.03) };
                ui.p.fill_gradient(a, super::radius(st, &What::Island(i), a.h), &[(0.0, tint.alpha(top)), (1.0, tint.alpha(bottom))], false);
            }
        }
        let s = ui.spot(a, &whole.0, super::radius(st, &What::Island(i), a.h), whole.1);
        s.alt = Act::Open(What::Menu(match i {
            Island::RecycleBin => Menu::RecycleBin,
            Island::TaskView => Menu::Desktops,
            Island::Pill if st.pill(ctx.monitor) == Pill::Toast => st.toast.as_ref().and_then(super::note::sender_menu).unwrap_or(Menu::BarIsland(i)),
            _ => Menu::BarIsland(i),
        }));
        s.detail = detail(st, i, ctx.monitor);
        s.take = match st.pill(ctx.monitor) {
            Pill::Shot if i == Island::Pill => st.shot.map(|s| s.id),
            Pill::Toast if i == Island::Pill => offered(st),
            _ => None,
        };
        s.tip = match i {
            // A number alone says neither which limit it is nor whether that much is used or left.
            Island::Ai | Island::Batteries => Some(s.detail.clone()).filter(|d| !d.is_empty()),
            Island::Progress => Some(format!("{} · {}", s.label, s.detail)),
            Island::TaskView | Island::Switcher | Island::ShowDesktop | Island::Microphone | Island::TouchKeyboard => Some(s.label.clone()),
            Island::SearchButton => Some(s.label.clone()),
            Island::RecycleBin => Some(bin_tip(st)),
            Island::Pill if st.pill(ctx.monitor) == Pill::Live => Some(s.label.clone()),
            Island::Pill if matches!(s.act, Act::RestoreOutput(_)) => Some(s.label.clone()),
            Island::Pill if st.cfg.pill.compact && st.pill(ctx.monitor) == Pill::Media => Some(s.label.clone()),
            Island::Brightness | Island::Clipboard | Island::Notifications | Island::Todos | Island::Music => Some(s.label.clone()),
            // What was left out, and which number it is.
            i if i.meter() && !matches!(st.cfg.bar.meters, Meters::Full | Meters::Tight) => Some(format!("{} · {}", s.label, s.detail)),
            Island::Pill if st.cfg.pill.at_rest == AtRest::Dot && st.pill(ctx.monitor) == Pill::Idle => Some(s.label.clone()),
            _ => None,
        };
    }
    let origin = if i == Island::Pill && pill_width(st, ctx.monitor) > 0. { ((ui.p.area().w - size(st, sh, ctx, i).0) * 0.5).floor().max(0.) } else { 0. };
    island(&mut Flow { ui: Some(ui), sh, c, origin, x: 0., h, spacing: 1.0, text_scale: 1.0 }, st, ctx, i);
    if i != Island::Pill {
        // Inset highlights share the glass's corner centre, including when an
        // island overrides the global shape. Leave the hit rectangles alone.
        let outer = super::radius(st, &What::Island(i), h);
        for spot in &mut ui.out.spots[spot_start..] {
            if let Some(glow) = &mut spot.glow {
                let inner = outer - (h - spot.r.h).max(0.) / 2.;
                *glow = glow.min(inner).min(spot.r.w / 2.).min(spot.r.h / 2.).max(0.);
            }
        }
    }
}

/// The meters, which need no new picture while what they say stays the same.
pub fn meters(st: &State) -> [(u32, String); 5] {
    use super::topic::*;
    [(MEMORY, Island::Memory), (CPU, Island::Cpu), (GPU, Island::Gpu), (DISKS, Island::Disk), (TRAFFIC, Island::Network)].map(|(t, i)| (t, detail(st, i, 0)))
}
/// Those with a curve. It moves on even then.
pub fn curves(st: &State) -> u32 {
    use super::topic::*;
    match st.cfg.bar.meters {
        Meters::Full | Meters::Tight if matches!(gpu(st).1, GpuShows::Load | GpuShows::All) => CPU | GPU | TRAFFIC,
        Meters::Full | Meters::Tight => CPU | TRAFFIC,
        _ => 0,
    }
}
/// The letter of all drives together.
const ALL: char = '*';

/// Keep a temperature selection independent from the volume used for space
/// and speed. One physical device may have several local letters.
pub(super) fn temperature_choices(st: &State) -> Vec<(String, String)> {
    let mut groups: Vec<Vec<&Disk>> = Vec::new();
    for d in st.stats.disks.iter().filter(|d| !d.network) {
        match groups.iter_mut().find(|g| d.physical.is_some() && g[0].physical == d.physical) {
            Some(g) => g.push(d),
            None => groups.push(vec![d]),
        }
    }
    let mut choices = vec![(Bar::ALL_DRIVES.into(), tr("Hottest drive").to_owned())];
    for group in groups {
        let first = group[0];
        let selected = group.iter().find(|d| st.cfg.bar.temperature_drive == d.letter.to_string()).copied().unwrap_or(first);
        let name = if group.len() == 1 { first.name() } else { group.iter().map(|d| format!("{}:", d.letter)).collect::<Vec<_>>().join(" / ") };
        choices.push((selected.letter.into(), name));
    }
    choices
}

fn thermal_disk(st: &State) -> Option<&Disk> {
    let target = &st.cfg.bar.temperature_drive;
    let mut local = st.stats.disks.iter().filter(|d| !d.network);
    if target == Bar::ALL_DRIVES {
        local.filter_map(|d| Some((d.heat.as_ref()?.celsius, d))).max_by_key(|(t, d)| (*t, std::cmp::Reverse(d.letter))).map(|(_, d)| d)
    } else {
        local.find(|d| target.len() == 1 && target.starts_with(d.letter))
    }
}

pub(super) fn temp_color(c: Palette, heat: &DriveHeat) -> Color {
    if heat.critical.is_some_and(|v| heat.celsius >= v) {
        c.bad
    } else if heat.warning.is_some_and(|v| heat.celsius >= v) {
        c.warn
    } else {
        c.text
    }
}
pub(super) fn heat_color(st: &State) -> Color {
    thermal_disk(st).and_then(|d| d.heat.as_ref()).map_or(st.pal.dim, |t| temp_color(st.pal, t))
}

/// What the disk island is about. Several drives are as busy as the busiest.
fn disk(st: &State) -> Option<Disk> {
    if st.cfg.bar.disk == DiskShows::Temperature {
        return thermal_disk(st).cloned();
    }
    let mut all = st.cfg.bar.drives(&st.stats.disks, |d| d.letter).iter().cloned();
    let one = all.next()?;
    Some(all.fold(one, |a, d| Disk {
        letter: ALL,
        free: a.free.saturating_add(d.free),
        total: a.total.saturating_add(d.total),
        busy: a.busy.max(d.busy),
        network: a.network && d.network,
        io: match (a.io, d.io) {
            (Some([r, w]), Some([read, write])) => Some([r + read, w + write]),
            (a, b) => a.or(b),
        },
        ..a
    }))
}

pub(super) fn disk_rates(io: Option<[f64; 2]>) -> [String; 2] {
    io.map_or_else(|| ["–".into(), "–".into()], |pair| pair.map(|n| rate_text(n, false)))
}

pub(super) fn disk_status(d: &Disk) -> String {
    let free = if d.total > 0 { tr("{} free").replace("{}", &bytes(d.free)) } else { tr("Not available").to_owned() };
    if d.network {
        free
    } else {
        format!("{} · {free}", tr("{} active").replace("{}", &percent(d.busy)))
    }
}

fn disk_reading(st: &State) -> (f32, String) {
    let Some(d) = disk(st) else { return (0., "–".into()) };
    match st.cfg.bar.disk {
        DiskShows::Free if d.total > 0 => (1. - part(d.free, d.total), bytes(d.free)),
        DiskShows::Activity if !d.network => (d.busy, percent(d.busy)),
        DiskShows::Temperature => (0., d.heat.map_or_else(|| "–".into(), |h| format!("{}: {}", d.letter, temperature(st, h.celsius as f32)))),
        DiskShows::Speed => {
            let [read, write] = disk_rates(d.io);
            (0., format!("R {read}  W {write}"))
        }
        _ => (0., "–".into()),
    }
}
fn disk_width(st: &State) -> String {
    match st.cfg.bar.disk {
        // Leave room for the fractional digit even before the first scan.
        DiskShows::Free => bytes(88 * (1 << 30) + (1 << 29)),
        DiskShows::Activity => percent(1.),
        DiskShows::Temperature => format!("W: {}", temperature(st, 108.)),
        DiskShows::Speed => {
            let wide = rate_text(93.1e6, false);
            format!("R {wide}  W {wide}")
        }
    }
}
/// The graphics card, and what there is to tell about it. Not every one knows its temperature.
fn gpu(st: &State) -> (Option<&Gpu>, GpuShows) {
    let g = st.stats.gpus.first();
    (g, if g.is_some_and(|g| g.celsius.is_none()) && st.cfg.bar.gpu == GpuShows::Temperature { GpuShows::Load } else { st.cfg.bar.gpu })
}
pub fn temperature(st: &State, v: f32) -> String {
    match st.cfg.weather.units {
        smooth_core::config::Units::Fahrenheit => format!("{:.0} °F", v * 1.8 + 32.0),
        smooth_core::config::Units::Celsius => format!("{v:.0} °C"),
    }
}
/// The downloaded file the pill tells about, in the list of what was copied.
pub fn offered(st: &State) -> Option<u64> {
    let To::File(p) = &st.toast.as_ref()?.to else { return None };
    st.stash.items.iter().find(|i| matches!(&i.kind, StashKind::Files(f) if f[..] == [p.clone()])).map(|i| i.id)
}

/// What an island says, in words.
fn detail(st: &State, i: Island, monitor: isize) -> String {
    let s = &st.stats;
    match i {
        Island::Batteries => st.battery_rings(true).iter().map(|d| format!("{} {}", d.name, smooth_core::i18n::percent(d.percent))).collect::<Vec<_>>().join(" · "),
        Island::Memory if s.mem_total > 0 => format!("{}, {}", percent(part(s.mem_used, s.mem_total)), bytes(s.mem_used)),
        Island::Cpu => percent(s.cpu),
        Island::Gpu => match gpu(st) {
            (None, _) => String::new(),
            (Some(g), GpuShows::Load) => percent(g.load),
            (Some(g), GpuShows::Memory) => format!("{}, {}", percent(part(g.used, g.total)), bytes(g.used)),
            (Some(g), GpuShows::Temperature) => g.celsius.map(|v| temperature(st, v)).unwrap_or_default(),
            (Some(g), GpuShows::All) => {
                let mut fields = vec![percent(g.load)];
                if g.total > 0 {
                    fields.push(bytes(g.used));
                }
                if let Some(t) = g.celsius {
                    fields.push(temperature(st, t));
                }
                fields.join(" · ")
            }
        },
        Island::Disk => disk(st).map_or_else(
            || tr("Not available").into(),
            |d| {
                let which = if d.letter == ALL { String::new() } else { format!("{}: ", d.letter) };
                which
                    + &match st.cfg.bar.disk {
                        DiskShows::Free if d.total > 0 => tr("{} free").replace("{}", &bytes(d.free)),
                        DiskShows::Activity if !d.network => tr("{} active").replace("{}", &percent(d.busy)),
                        DiskShows::Temperature => d.heat.map_or_else(|| tr("Not available").into(), |h| temperature(st, h.celsius as f32)),
                        DiskShows::Speed if d.io.is_some() => {
                            let [read, write] = disk_rates(d.io);
                            format!("{} {read}, {} {write}", tr("Read"), tr("Write"))
                        }
                        _ => tr("Not available").into(),
                    }
            },
        ),
        Island::Network => format!("{} {}, {} {}", tr("Download"), speed(&st.cfg.bar, s.down), tr("Upload"), speed(&st.cfg.bar, s.up)),
        Island::Ai => {
            let mut all: Vec<_> = on_bar(st)
                .map(|(p, w)| match w {
                    Some(w) => format!("{} {}: {}", p.name, super::widgets::window_name(&w), limit(&st.cfg.ai, w.used)),
                    None => format!("{}: {}", p.name, p.balance),
                })
                .collect();
            all.extend(st.session_counts(monitor).map(|(phase, n)| format!("{}: {n}", doing(phase))));
            all.join(", ")
        }
        Island::ScreenTime => {
            let (usage, day) = st.screen_usage();
            span(usage.total(day))
        }
        Island::Progress => st
            .progress_rows(monitor)
            .into_iter()
            .map(|(_, id, p)| format!("{} · {} {}", st.app_name(id), progress_style(&st.pal, p.pace).1, smooth_core::i18n::percent(p.percent)))
            .collect::<Vec<_>>()
            .join(", "),
        Island::Notifications => st.unread().to_string(),
        Island::Todos => st.todos.iter().filter(|t| !t.done).count().to_string(),
        Island::Pill if st.pill(monitor) == Pill::Idle => match &st.weather {
            Some(w) if st.cfg.pill.at_rest == AtRest::Weather => format!("{}, {}", degrees(st, w.temp), super::widgets::sky_name(w.sky)),
            _ => resting(st),
        },
        _ => String::new(),
    }
}

fn mic_state_text(quiet: Option<bool>) -> &'static str {
    match quiet {
        Some(false) => tr("On"),
        Some(true) => tr("Muted"),
        None => tr("Not available"),
    }
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, i: Island, monitor: isize) -> Option<(String, Act)> {
    if i.meter() && st.cfg.bar.combined() {
        return None;
    }
    let w = |s: &'static str| Some((tr(s).to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => Some(match st.pill(monitor) {
            Pill::Volume => (tr("Volume").into(), Act::None),
            Pill::Light => (tr("Brightness").into(), Act::None),
            Pill::Live => (st.live.clone()?, Act::Toggle(What::Widget(Island::Ai))),
            Pill::Toast => super::note::whole(st.toast.as_ref()?),
            Pill::Battery => {
                let (b, change) = (st.battery.as_ref()?, st.battery_change(monitor, true)?);
                (format!("{} {}", change.label(), smooth_core::i18n::percent(b.percent)), Act::Toggle(What::Quick(Quick::Power)))
            }
            Pill::Agents => match st.busy_agents()[..] {
                [a] => (format!("{}: {}", a.title, doing(a.phase)), Act::Agent(a.id.clone())),
                _ => ("T3 Code".into(), st.t3().map_or(Act::Toggle(What::Home), |a| Act::App(a.id.clone()))),
            },
            Pill::Hint => {
                let h = st.hint.as_ref()?;
                let act = if h.restore.is_some() { Act::RestoreOutput(h.until) } else { Act::Toggle(What::Home) };
                (format!("{} {}", h.what, h.how).trim().into(), act)
            }
            Pill::Shot => (tr("Screenshot").into(), Act::Open(What::Shot)),
            Pill::Copied => (tr("Copied").into(), Act::Toggle(What::Clips)),
            Pill::Code => (format!("{}: {}", tr("Copy"), st.code.as_ref()?.digits), Act::CopyCode),
            Pill::Media => {
                let t = st.music()?;
                let act = if st.cfg.pill.source { Act::MusicSource } else { Act::Toggle(st.music_panel()) };
                (format!("{} – {}", t.title, t.artist), act)
            }
            _ => (tr("Home").to_string(), Act::Toggle(What::Home)),
        }),
        Island::Memory => w("Memory"),
        Island::Cpu => w("Processor"),
        Island::Gpu => w("Graphics card"),
        Island::Disk => w("Disks"),
        Island::Network => w("Network"),
        Island::Ai => w("AI limits"),
        Island::Github => w("GitHub"),
        Island::ScreenTime => w("Screen time"),
        Island::Progress => w("Task progress"),
        Island::Clock => None,
        Island::Notifications => w("Notifications"),
        Island::Todos => w("To do"),
        Island::Brightness => Some((tr("Brightness").into(), Act::Toggle(What::Quick(Quick::Main)))),
        Island::TouchKeyboard => Some((tr("Touch keyboard").into(), Act::TouchKeyboard)),
        Island::Microphone => Some((format!("{} · {}", tr("Microphone"), mic_state_text(st.sound.quiet)), st.sound.quiet.map_or(Act::None, |on| Act::Quiet(!on)))),
        Island::Clipboard => Some((tr("Clipboard").into(), if st.cfg.feeds.clipboard { Act::Toggle(What::Clips) } else { Act::Open(What::Settings(Page::Privacy)) })),
        Island::Music => Some((tr("Music").into(), if st.track.is_some() { Act::Toggle(What::Player) } else { Act::Toggle(What::Home) })),
        Island::Batteries => Some((tr("Batteries of devices").into(), Act::Toggle(What::Quick(Quick::Bluetooth)))),
        Island::Wallpaper => w("Wallpaper"),
        Island::RecycleBin => Some((tr("Recycle Bin").into(), Act::Url(BIN.into()))),
        Island::ShowDesktop => Some((super::settings::island_name(i).into(), Act::ShowDesktop)),
        Island::TaskView => Some((tr("Task View").into(), Act::TaskView)),
        Island::SearchButton => Some((tr("Search").into(), Act::SearchButton)),
        Island::Switcher => Some((tr("Switch windows").into(), Act::SwitchWindows)),
        Island::AppMenu | Island::Status | Island::Start | Island::Apps | Island::Tray | Island::Desktops => None,
    }
}

fn session_badge(f: &mut Flow, st: &State, monitor: isize) {
    for (phase, n) in st.session_counts(monitor) {
        f.gap(5.);
        f.add(if n < 10 { 34. } else { 41. }, |ui, r| {
            let color = match phase {
                Phase::Approval | Phase::Question => ui.c.warn,
                Phase::Failed => ui.c.bad,
                Phase::Done => ui.c.accent,
                _ => return,
            };
            let bg = r.center(r.w, 22.);
            ui.p.fill(bg, 11., color.alpha(0.16));
            let left = rect(r.x + 3., bg.y, 16., 22.);
            match phase {
                Phase::Approval => ui.p.icon(g::SHIELD, left.center(12., 12.), 12., color),
                Phase::Question => ui.center("?", left, 14., 600, color),
                Phase::Failed => ui.center("!", left, 14., 600, color),
                Phase::Done => ui.p.circle(left.cx(), r.cy(), 3., color),
                _ => {}
            }
            let right = rect(r.x + 17., bg.y, r.w - 21., 22.);
            ui.center(&n.to_string(), right, 12., 600, ui.c.text);
            let s = ui.spot(r.center(r.w, 26.), &format!("{}: {n}", doing(phase)), 11., Act::OpenSessions);
            s.tip = Some(s.label.clone());
        });
    }
}

/// The AI accounts on the bar, each with the limit that stands for it.
fn on_bar(st: &State) -> impl Iterator<Item = (&smooth_core::usage::Plan, Option<smooth_core::usage::Window>)> {
    smooth_core::usage::placed(&st.cfg.ai, &st.accounts).filter(|x| x.1 == smooth_core::config::Seat::Bar).filter_map(|(p, _)| {
        if st.cfg.ai.detail == Detail::Balance {
            return (!p.balance.is_empty()).then_some((p, None));
        }
        let main = p.main(st.cfg.ai.number, utc(st));
        (main.is_some() || !p.balance.is_empty()).then_some((p, main))
    })
}

/// 0–1, also of nothing.
pub fn part(used: u64, total: u64) -> f32 {
    used as f32 / total.max(1) as f32
}
pub fn percent(v: f32) -> String {
    smooth_core::i18n::percent((v.clamp(0.0, 1.0) * 100.0).round() as u32)
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    if v > 0.92 {
        c.bad
    } else if v > 0.8 {
        c.warn
    } else {
        c.accent
    }
}
/// The empty part next to it. That is all there is to see of a limit with nothing left, so it has to say so.
pub fn load_track(c: &Palette, v: f32) -> Color {
    if v > 0.8 {
        load_color(c, v).alpha(0.3)
    } else {
        c.track
    }
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, used: f32) -> String {
    let words = if ai.count == Count::Left { tr("{} left") } else { tr("{} used") };
    words.replace("{}", &smooth_core::i18n::percent(ai.limit_number(used)))
}
/// Bytes in a second, told in bits if that is what is wanted.
pub fn speed(bar: &Bar, v: f64) -> String {
    rate_text(v, bar.bits)
}
pub(super) fn rate_text(v: f64, bits: bool) -> String {
    // Small transfers in opposite directions should not both round to an idle connection.
    let small = |n: f64| if n < 1.0 { "<1".into() } else { format!("{n:.0}") };
    if !bits {
        if v > 0.0 && v < 1024.0 {
            return format!("{} {}{}", small(v), tr("B"), tr("/s"));
        }
        if (1024.0..102400.0).contains(&v) {
            return format!("{} {}{}", tenths(v / 1024.0), tr("KB"), tr("/s"));
        }
        return format!("{}{}", bytes(v as u64), tr("/s"));
    }
    // Not in steps of 1024: that is how connections are sold and Windows tells their speed.
    let (v, unit) = match v * 8.0 {
        v if v >= 1e9 => (v / 1e9, tr("Gbps")),
        v if v >= 1e6 => (v / 1e6, tr("Mbps")),
        v if v > 0.0 && v < 1e3 => return format!("{} {}", small(v), tr("bps")),
        v => (v / 1e3, tr("Kbps")),
    };
    let v = if v >= 100.0 { format!("{v:.0}") } else { tenths(v) };
    format!("{v} {unit}")
}
/// One that is as wide as they usually get, so that the island does not change its size all the time.
fn wide_speed(bar: &Bar) -> String {
    speed(bar, if bar.bits { 11.1e6 } else { 93.1e6 })
}

/// Stands for the graphics card, for which the font has no sign.
const CARD: char = '\0';
fn sign(ui: &Ui, glyph: char, r: Rect, size: f32, col: Color) {
    if glyph != CARD {
        return ui.p.icon(glyph, r, size, col);
    }
    // A board with two fans, and its connector below.
    let k = size / 15.0;
    let (w, line) = (1.2 * k.max(0.8), |x, y, w, h| rect(r.cx() + x * k, r.cy() + y * k, w * k, h * k));
    ui.p.stroke(line(-7.5, -5.0, 15.0, 9.5), 1.8 * k, w, col);
    for x in [-5.7, 0.7] {
        ui.p.stroke(line(x, -2.8, 5.0, 5.0), 2.5 * k, w, col);
    }
    ui.p.fill(line(-5.0, 5.3, 6.5, 1.6), 0.5 * k, col);
}
fn gauge(f: &mut Flow, v: f32, glyph: char) {
    let c = f.c;
    f.add(24.0, |ui, r| {
        ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, v, load_color(&c, v), c.track);
        sign(ui, glyph, r, 10.0, c.dim);
    });
}
/// Fixed-size meter history, newest on the right, even before the queue fills.
pub(super) fn samples<const N: usize>(values: impl DoubleEndedIterator<Item = f32>) -> [f32; N] {
    let mut line = [0.; N];
    for (point, value) in line.iter_mut().rev().zip(values.rev()) {
        *point = value;
    }
    line
}

pub fn curve<const N: usize>(ui: &Ui, r: Rect, loads: &std::collections::VecDeque<f32>, width: f32) {
    let last = loads.back().copied().unwrap_or(0.0);
    let all = samples::<N>(loads.iter().copied());
    ui.p.chart(r, &all, width, load_color(&ui.c, last), true);
}

// Draw in a 24-unit square instead of relying on weather emoji in the system font.
pub fn sky_icon(ui: &Ui, r: Rect, size: f32, sky: Sky, day: bool) {
    let u = size / 24.0;
    let ox = r.cx() - size * 0.5;
    let oy = r.cy() - size * 0.5;

    let fg = ui.c.text;
    let secondary = if ui.c.edge.is_some() { ui.c.text } else { ui.c.dim };

    let px = |x: f32| ox + x * u;
    let py = |y: f32| oy + y * u;
    let pr = |x: f32, y: f32, w: f32, h: f32| rect(px(x), py(y), w * u, h * u);

    let cloud = |x: f32, y: f32, scale: f32, color| {
        let su = u * scale;
        let cx = ox + x * u;
        let cy = oy + y * u;
        ui.p.fill(rect(cx + su, cy + 5.0 * su, 14.0 * su, 5.0 * su), 2.5 * su, color);
        ui.p.circle(cx + 4.5 * su, cy + 6.0 * su, 3.5 * su, color);
        ui.p.circle(cx + 9.0 * su, cy + 4.2 * su, 4.2 * su, color);
        ui.p.circle(cx + 12.2 * su, cy + 6.4 * su, 2.8 * su, color);
    };

    match sky {
        Sky::Clear => {
            if day {
                ui.p.icon(g::SUN, pr(2.0, 2.0, 20.0, 20.0), 19.0 * u, fg);
            } else {
                ui.p.arc(px(13.0), py(12.0), 5.6 * u, 2.8 * u, 0.34, 0.94, fg);
                ui.p.circle(px(17.5), py(7.2), 1.4 * u, fg);
            }
        }
        Sky::Partly => {
            if day {
                ui.p.icon(g::SUN, pr(10.8, 1.2, 12.0, 12.0), 11.5 * u, secondary);
            } else {
                ui.p.arc(px(17.2), py(7.0), 3.6 * u, 2.1 * u, 0.34, 0.94, secondary);
                ui.p.circle(px(20.1), py(3.9), 1.05 * u, secondary);
            }
            cloud(1.5, 9.8, 0.88, fg);
        }
        Sky::Cloudy => {
            cloud(6.2, 3.8, 0.78, secondary);
            cloud(1.8, 8.8, 1.0, fg);
        }
        Sky::Fog => {
            ui.p.fill(pr(3.0, 6.2, 15.0, 2.4), 1.2 * u, fg);
            ui.p.fill(pr(6.0, 11.0, 15.0, 2.4), 1.2 * u, secondary);
            ui.p.fill(pr(2.5, 15.8, 13.5, 2.4), 1.2 * u, fg);
        }
        Sky::Rain => {
            cloud(4.0, 2.2, 1.0, fg);
            for (rx, ry, rh) in [(6.6, 14.4, 4.2), (11.1, 15.2, 4.8), (15.6, 14.4, 4.2)] {
                ui.p.fill(pr(rx, ry, 1.8, rh), 0.9 * u, secondary);
            }
        }
        Sky::Snow => {
            cloud(4.0, 2.2, 1.0, fg);
            for (sx, sy) in [(7.2, 15.4), (12.0, 14.8), (16.8, 15.4), (9.6, 18.8), (14.4, 18.8)] {
                ui.p.circle(px(sx), py(sy), 1.3 * u, secondary);
            }
        }
        Sky::Storm => {
            cloud(4.0, 1.8, 1.0, fg);
            ui.p.icon(g::BOLT, pr(7.5, 12.6, 9.0, 10.0), 9.5 * u, secondary);
        }
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.cfg.weather.units == smooth_core::config::Units::Fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
pub(super) fn access_label(issue: smooth_platform::net::AccessIssue) -> &'static str {
    match issue {
        smooth_platform::net::AccessIssue::LocalOnly => tr("No internet"),
        smooth_platform::net::AccessIssue::Constrained => tr("Limited access"),
    }
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() || n.issue.is_some() {
        g::OFFLINE
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn volume_glyph(st: &State) -> char {
    if st.sound.muted {
        g::MUTE
    } else {
        loud(st.sound.volume)
    }
}
pub fn loud(v: f32) -> char {
    match (v * 100.0) as u32 {
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
pub fn battery_glyph(b: &smooth_platform::power::Battery) -> char {
    let i = (b.percent as usize + 5) / 10;
    if b.plugged {
        g::CHARGING[i.min(10)]
    } else if b.saver {
        g::SAVER[i.min(10)]
    } else {
        g::BATTERY[i.min(10)]
    }
}

#[derive(Debug, PartialEq)]
enum BatteryMark {
    None,
    Bolt,
    Plug,
}

fn battery_mark(b: &smooth_platform::power::Battery) -> BatteryMark {
    if b.charging {
        BatteryMark::Bolt
    } else if b.plugged {
        BatteryMark::Plug
    } else {
        BatteryMark::None
    }
}

pub fn draw_battery(ui: &Ui, r: Rect, size: f32, b: &smooth_platform::power::Battery, col: Color) {
    let style = ui.st.cfg.status.battery_icon;

    let (cx, cy) = (r.cx(), r.cy());
    let pct = (b.percent.min(100) as f32) * 0.01;
    let dim = col.alpha(0.3);
    let border = col.alpha(0.85);
    let mark = battery_mark(b);
    let has_mark = !matches!(mark, BatteryMark::None);

    match style {
        BatteryIcon::Classic => return ui.p.icon(battery_glyph(b), r, size, col),
        BatteryIcon::Capsule => {
            let oy = if has_mark { -0.8 } else { 0.0 };
            let (bx, by, bw, bh) = (cx - 8.8, cy + oy - 4.5, 15.4, 9.0);
            ui.p.fill(rect(bx, by, bw, bh), 4.5, col.alpha(0.14));
            ui.p.stroke(rect(bx, by, bw, bh), 4.5, 1.25, border);
            ui.p.fill(rect(bx + bw + 0.5, cy + oy - 1.8, 1.4, 3.6), 0.7, if b.percent >= 95 { col } else { dim });
            if b.percent > 0 {
                let (ix, iw, ih) = (bx + 1.7, bw - 3.4, bh - 3.4);
                let fw = (iw * pct).max(2.0);
                let fh = if fw < ih { (ih * (fw / ih).sqrt()).max(2.2) } else { ih };
                ui.p.fill(rect(ix, cy + oy - fh * 0.5, fw, fh), (fh * 0.5).min(fw * 0.5), col);
            }
        }
        BatteryIcon::Segmented => {
            let oy = if has_mark { -0.8 } else { 0.0 };
            let (bx, by, bw, bh) = (cx - 8.8, cy + oy - 4.5, 15.4, 9.0);
            ui.p.stroke(rect(bx, by, bw, bh), 2.0, 1.2, border);
            ui.p.fill(rect(bx + bw + 0.5, cy + oy - 1.8, 1.4, 3.6), 0.7, if b.percent >= 88 { col } else { dim });
            let (ix, iy, ih) = (bx + 1.7, by + 1.7, bh - 3.4);
            for (i, th) in [1u8, 26, 51, 76].into_iter().enumerate() {
                let sx = ix + i as f32 * 3.2;
                let scol = if b.percent >= th { col } else { col.alpha(0.18) };
                ui.p.fill(rect(sx, iy, 2.4, ih), 0.6, scol);
            }
        }
        BatteryIcon::Upright => {
            let ox = if has_mark { -1.6 } else { 0.0 };
            let (bx, by, bw, bh) = (cx + ox - 4.7, cy - 6.6, 9.4, 15.0);
            ui.p.fill(rect(cx + ox - 2.1, cy - 8.4, 4.2, 1.6), 0.7, if b.percent >= 95 { col } else { dim });
            ui.p.fill(rect(bx, by, bw, bh), 2.1, col.alpha(0.14));
            ui.p.stroke(rect(bx, by, bw, bh), 2.1, 1.25, border);
            if b.percent > 0 {
                let (ix, iw, max_h) = (bx + 1.7, bw - 3.4, bh - 3.4);
                let fh = (max_h * pct).max(1.8);
                ui.p.fill(rect(ix, by + bh - 1.7 - fh, iw, fh), 0.9, col);
            }
        }
    }

    let (mx, my) = (cx + 4.9, cy + 4.6);
    let bg = if col.luminance() > 0.45 { Color::BLACK.alpha(0.84) } else { Color::WHITE.alpha(0.88) };
    match mark {
        BatteryMark::Bolt => {
            ui.p.circle(mx, my, 4.5, bg);
            ui.p.icon(g::BOLT, rect(mx - 4.5, my - 4.5, 9.0, 9.0), 9.5, col);
        }
        BatteryMark::Plug => {
            ui.p.circle(mx, my, 4.5, bg);
            ui.p.fill(rect(mx - 1.9, my - 3.7, 1.1, 2.1), 0.4, col);
            ui.p.fill(rect(mx + 0.8, my - 3.7, 1.1, 2.1), 0.4, col);
            ui.p.fill(rect(mx - 3.0, my - 1.7, 6.0, 1.2), 0.5, col);
            ui.p.fill(rect(mx - 2.4, my - 1.0, 4.8, 2.8), 1.3, col);
            ui.p.fill(rect(mx - 0.65, my + 1.6, 1.3, 2.1), 0.5, col);
        }
        BatteryMark::None => {}
    }
}

/// What stands out about a battery. `rest` is for one that is simply there.
pub fn battery_color(b: &smooth_platform::power::Battery, c: &Palette, rest: Color) -> Color {
    if b.percent <= 10 && !b.plugged {
        c.bad
    } else if b.saver {
        c.warn
    } else if b.charging {
        c.good
    } else {
        rest
    }
}

pub fn device_glyph(k: DeviceKind) -> char {
    match k {
        DeviceKind::Other => g::BLUETOOTH,
        DeviceKind::Headphones => g::HEADPHONES,
        DeviceKind::Speaker => g::SPEAKER,
        DeviceKind::Keyboard => g::KEYBOARD,
        DeviceKind::Mouse => g::MOUSE,
        DeviceKind::Gamepad => g::GAMEPAD,
        DeviceKind::Phone => g::PHONE,
    }
}
/// The battery of a device is nobody's business until it runs out.
pub fn device_color(percent: u8, c: &Palette) -> Color {
    match percent {
        0..=10 => c.bad,
        11..=Status::LOW => c.warn,
        _ => c.dim,
    }
}

fn device_ring(percent: u8, c: &Palette) -> Color {
    if c.edge.is_some() {
        return c.text;
    }
    let low = Status::LOW;
    if percent <= low {
        c.bad.mix(c.warn, percent as f32 / low as f32)
    } else {
        c.warn.mix(c.good, (percent.min(100) - low) as f32 / (100 - low) as f32)
    }
}

/// The symbols that open the quick settings, from left to right.
fn symbols(st: &State) -> Vec<Symbol> {
    let all = [
        (Symbol::Microphone, !st.in_use.microphone.is_empty()),
        (Symbol::Camera, !st.in_use.camera.is_empty()),
        (Symbol::Network, true),
        (Symbol::Sound, true),
        (Symbol::Battery, st.battery.is_some()),
    ];
    all.into_iter().filter(|(s, there)| *there && st.cfg.status.shows(*s)).map(|(s, _)| s).collect()
}
/// Is there always one of them to click on? What is only in use now and then does not count.
pub fn opens_quick(st: &State) -> bool {
    symbols(st).iter().any(|s| !matches!(s, Symbol::Microphone | Symbol::Camera))
}
/// What they say, in words.
pub fn status(st: &State) -> Vec<String> {
    status_words(st, &symbols(st))
}

fn status_words(st: &State, shown: &[Symbol]) -> Vec<String> {
    let words = |s: &Symbol| match s {
        Symbol::Microphone => Some(tr("{} is listening").replace("{}", &st.app_name(st.in_use.microphone.first()?))),
        Symbol::Camera => Some(format!("{}: {}", tr("Camera in use"), st.app_name(st.in_use.camera.first()?))),
        Symbol::Network if st.net.flight => Some([tr("Airplane mode"), &st.net.name].join(" ").trim_end().to_string()),
        Symbol::Network if st.net.issue.is_some() => {
            let label = access_label(st.net.issue?);
            Some(if st.net.name.is_empty() { label.into() } else { format!("{} · {label}", st.net.name) })
        }
        Symbol::Network if st.net.name.is_empty() => Some(tr("Not connected").to_string()),
        Symbol::Network => Some(st.net.name.clone()),
        Symbol::Sound if st.sound.muted => Some(tr("Muted").to_string()),
        Symbol::Sound => Some(format!("{} {}", tr("Volume"), percent(st.sound.volume))),
        Symbol::Battery => st.battery.as_ref().map(|b| format!("{}, {}", smooth_core::i18n::percent(b.percent), super::quick::battery(b))),
        _ => None,
    };
    let quiet = st.cfg.alerts.do_not_disturb.then(|| tr("Quiet").to_string());
    quiet.into_iter().chain(shown.iter().filter_map(words)).collect()
}

fn tray_metrics(st: &State, ctx: Ctx) -> (f32, f32) {
    if st.cfg.bar.tray_all {
        (22., ctx.w * 0.30 - 10.)
    } else {
        (32., ctx.w * 0.18)
    }
}
/// Pins first. Compact mode spends at most 30% of the row including padding and overflow.
fn pinned_tray(st: &State, ctx: Ctx) -> (Vec<usize>, usize) {
    let (cell, budget) = tray_metrics(st, ctx);
    let mut pins = st.tray_pins();
    if st.cfg.bar.tray_all {
        let mut others = st.tray_icons();
        others.retain(|i| !pins.contains(i));
        pins.extend(others);
        let overflow = if st.cfg.bar.tray_arrow { 28. } else { 36. };
        let visible = if pins.len() as f32 * cell <= budget { pins.len() } else { ((budget - overflow) / cell) as usize };
        return (pins, visible);
    }
    let slots = ((budget / cell) as usize).max(2);
    let visible = if pins.len() > slots && !st.cfg.bar.tray_arrow { slots - 1 } else { pins.len().min(slots) };
    (pins, visible)
}
/// What is behind the arrow.
pub fn other_tray(st: &State, ctx: Ctx) -> Vec<usize> {
    if !st.cfg.bar.tray_arrow {
        return vec![];
    }
    let (pins, visible) = pinned_tray(st, ctx);
    let mut all = st.tray_icons();
    all.retain(|i| !pins[..visible].contains(i));
    all
}

fn tray(f: &mut Flow, st: &State, ctx: Ctx) {
    let ((pins, visible), arrow) = (pinned_tray(st, ctx), st.cfg.bar.tray_arrow);
    let others = arrow && (visible < pins.len() || !st.cfg.bar.tray_all && st.tray_icons().iter().any(|i| !pins.contains(i)));
    if pins.is_empty() && !others {
        return;
    }
    f.gap(5.0);
    if others {
        f.add(28.0, |ui, r| {
            let q = r.center(28.0, 32.0);
            ui.p.icon(if st.edge_for(ctx.monitor, Island::Tray) == Edge::Bottom { g::UP } else { g::DOWN }, q, 11.0, ui.c.dim);
            // The arrow owns the glass around it, but not the drag margin of the next icon.
            let hit = rect(0., r.y, r.right() + if visible == 0 { 5. } else { 0. }, r.h);
            ui.spot(hit, tr("In the background"), 11.0, Act::Toggle(What::Widget(Island::Tray))).alt = Act::Open(What::Quick(Quick::Tray));
        });
    }
    // Labels share only the spare space in the tray budget. Never evict an icon for text.
    let private = st.private_previews(ctx.monitor);
    let labelled = |i: usize| !private && st.cfg.bar.tray_text.contains(&st.tray[i].pin_key) && !st.tray[i].tip.trim().is_empty();
    let count = pins[..visible].iter().filter(|i| labelled(**i)).count();
    let (cell, budget) = tray_metrics(st, ctx);
    let spare = budget
        - visible as f32 * cell
        - if others {
            28.0
        } else if visible < pins.len() {
            36.0
        } else {
            0.0
        };
    let cap = (spare / count.max(1) as f32).floor().min(144.0);
    for &i in &pins[..visible] {
        let show = cap >= 36.0 && labelled(i);
        let extra = if show { (f.wide(&super::quick::tray_label(st, i), 12.0, 500).ceil() + 9.0).min(cap) } else { 0.0 };
        let width = cell + extra;
        f.add(width, |ui, r| super::quick::tray_icon(ui, i, r.center(width, 32.0), cell, show));
    }
    if visible < pins.len() && !arrow {
        f.add(36.0, |ui, r| {
            let q = r.center(36.0, 32.0);
            ui.center(&format!("+{}", pins.len() - visible), q, 12.0, 600, ui.c.dim);
            ui.spot(rect(r.x, r.y, r.w + 5., r.h), tr("In the background"), 11.0, Act::Toggle(What::Quick(Quick::Main)));
        });
    }
    f.gap(5.0);
}

/// What a virtual desktop is called.
pub fn desk_name(st: &State, n: usize) -> String {
    match st.desks.all.get(n).map_or("", |d| &d.name) {
        "" => tr("Desktop {}").replace("{}", &(n + 1).to_string()),
        name => format!("{} · {name}", n + 1),
    }
}
fn desks(f: &mut Flow, st: &State) {
    let c = f.c;
    f.gap(8.0);
    for (n, d) in st.desks.all.iter().enumerate() {
        let on = n == st.desks.shown;
        let w = if st.cfg.bar.desktops == Desks::Numbers || on { 26.0 } else { 18.0 };
        f.add(w, |ui, r| {
            let name = desk_name(st, n);
            let s = ui.spot(r.center(w, 30.0), &name, 10.0, Act::Desktop(n));
            s.alt = Act::Open(What::Menu(Menu::Desktops));
            s.role = Role::Radio(on);
            s.tip = Some(name);
            if st.cfg.bar.desktops == Desks::Dots {
                let (w, col) = if on { (20.0, c.accent) } else { (7.0, c.faint) };
                // It keeps its identity, so it stretches when it becomes the one that is shown.
                return ui.out.sprites.push(Sprite { key: format!("desk:{}", d.id), r: r.center(w, 7.0), draw: Drawn::Dot(col), badge: None, magnify: false });
            }
            if on {
                ui.p.fill(r.center(22.0, 22.0), 11.0, c.accent);
            }
            ui.center(&(n + 1).to_string(), r, 12.0, 600, if on { c.on_accent } else { c.dim });
        });
    }
    f.gap(8.0);
}

/// One number with a ring around the sign, or all by itself. Then its colour has to say when it is too much.
fn short(f: &mut Flow, form: Meters, glyph: char, v: f32, says: &str, like: &str) {
    let c = f.c;
    if form == Meters::Number {
        let w = f.wide(says, 13.0, 600).max(f.wide(like, 13.0, 600)).ceil() + 1.0;
        let k = f.text_scale;
        return f.add(w, |ui, r| ui.center(says, r, 13.0 * k, 600, if v > 0.8 { load_color(&c, v) } else { c.text }));
    }
    gauge(f, v, glyph);
    f.gap(6.0);
    f.sized(says, like, 13.0, 600, c.text);
}
fn line(r: Rect, y: f32, h: f32, k: f32) -> Rect {
    rect(r.x, r.cy() + y * k, r.w, h * k)
}

/// How much of some memory is taken.
fn filled(f: &mut Flow, form: Meters, glyph: char, used: u64, total: u64) {
    let (c, v) = (f.c, part(used, total));
    if form != Meters::Full {
        return short(f, form, glyph, v, &percent(v), &percent(1.0));
    }
    gauge(f, v, glyph);
    f.gap(8.0);
    let top = percent(v);
    let bottom = bytes(used);
    // Reserve space for a fractional reading even when the current value is whole.
    const GB: u64 = 1 << 30;
    let w_top = f.wide(&top, 12.5, 600).max(f.wide(&percent(1.0), 12.5, 600));
    let w_bottom = f.wide(&bottom, 11.5, 400).max(f.wide(&bytes(total / GB * GB + GB * 4 / 5), 11.5, 400));
    let k = f.text_scale;
    f.add(w_top.max(w_bottom).ceil() + 1., |ui, r| {
        ui.text(&top, line(r, -14.5, 14., k), 12.5 * k, 600, c.text);
        ui.text(&bottom, line(r, 0.5, 14., k), 11.5 * k, 400, c.dim);
    });
}
/// How hard something works, now and lately. `None`: nobody knows.
fn busy(f: &mut Flow, form: Meters, glyph: char, load: Option<f32>, lately: &std::collections::VecDeque<f32>) {
    let (c, says) = (f.c, load.map_or("–".into(), percent));
    if form != Meters::Full {
        return short(f, form, glyph, load.unwrap_or(0.0), &says, &percent(1.0));
    }
    f.add(17.0, |ui, r| sign(ui, glyph, r, 15.0, c.dim));
    f.gap(7.0);
    f.sized(&says, &percent(1.0), 13.0, 600, c.text);
    f.gap(8.0);
    f.add(52.0, |ui, r| curve::<30>(ui, rect(r.x, 11.0, r.w, r.h - 22.0), lately, 1.6));
}

pub const SHIELD_WIDTH: f32 = 34.0;

pub fn shield_on(st: &State, monitor: isize) -> Option<Island> {
    if !st.private_previews(monitor) {
        return None;
    }
    // A secondary screen may omit the clock and even the app list.
    Some([Island::Status, Island::Apps].into_iter().find(|i| st.cfg.bar.is_on(*i, st.key(monitor))).unwrap_or(Island::Pill))
}

fn shield(f: &mut Flow) {
    f.add(SHIELD_WIDTH, |ui, r| {
        ui.p.icon(g::SHIELD, r.center(16.0, 16.0), 16.0, ui.c.accent);
        let s = ui.spot(r.center(32.0, 32.0), tr("Previews hidden on this screen"), 12.0, Act::Toggle(What::Quick(Quick::Main)));
        s.tip = Some(s.label.clone());
    });
}

pub(super) fn gpu_memory(st: &State) -> bool {
    st.cfg.bar.gpu == GpuShows::Memory
}

/// Temperatures have no defined 100% value. The GPU ring represents
/// utilisation unless the user specifically selected video memory.
pub(super) fn meter_gauge(st: &State, i: Island) -> (char, Option<f32>) {
    let s = &st.stats;
    match i {
        Island::Cpu => (g::CPU, Some(s.cpu)),
        Island::Memory => (g::MEMORY, (s.mem_total > 0).then(|| part(s.mem_used, s.mem_total))),
        Island::Gpu => (CARD, s.gpus.first().and_then(|gpu| if gpu_memory(st) { (gpu.total > 0).then(|| part(gpu.used, gpu.total)) } else { Some(gpu.load) })),
        Island::Disk => (
            g::DISK,
            disk(st).and_then(|d| match st.cfg.bar.disk {
                DiskShows::Free => (d.total > 0).then(|| 1. - part(d.free, d.total)),
                DiskShows::Activity => (!d.network).then_some(d.busy),
                DiskShows::Speed | DiskShows::Temperature => None,
            }),
        ),
        _ => (g::NETWORK, None),
    }
}

pub(super) fn meter_text(st: &State, i: Island) -> (String, String) {
    let s = &st.stats;
    if i == Island::Disk && st.cfg.bar.disk == DiskShows::Speed {
        return disk_rates(disk(st).and_then(|d| d.io)).into();
    }
    if i == Island::Disk && st.cfg.bar.disk == DiskShows::Temperature {
        return (disk_reading(st).1, tr("Temperature").into());
    }
    if i == Island::Network {
        return (format!("↓ {}", speed(&st.cfg.bar, s.down)), format!("↑ {}", speed(&st.cfg.bar, s.up)));
    }
    let Some(v) = meter_gauge(st, i).1 else { return ("–".into(), tr("Not available").into()) };
    let capacity = |used, total| format!("{} / {}", bytes(used), bytes(total));
    let note = match i {
        Island::Memory => capacity(s.mem_used, s.mem_total),
        Island::Cpu if s.uptime > 0 => tr("Up for {}").replace("{}", &span(s.uptime)),
        Island::Gpu => s.gpus.first().map(|g| if gpu_memory(st) { capacity(g.used, g.total) } else { g.celsius.map_or_else(|| g.name.clone(), |t| temperature(st, t)) }).unwrap_or_default(),
        Island::Disk => disk(st)
            .map(|d| {
                let free = tr("{} free").replace("{}", &bytes(d.free));
                if d.letter == ALL {
                    free
                } else {
                    format!("{}: {free}", d.letter)
                }
            })
            .unwrap_or_default(),
        _ => String::new(),
    };
    (percent(v), note)
}

fn compact_network(f: &mut Flow, st: &State) {
    let c = f.c;
    let lines = [("↑", speed(&st.cfg.bar, st.stats.up), -14.5, c.good), ("↓", speed(&st.cfg.bar, st.stats.down), 0.5, c.accent)];
    let w = lines.iter().map(|l| f.wide(&l.1, 11.5, 400)).fold(f.wide(&wide_speed(&st.cfg.bar), 11.5, 400), f32::max).ceil() + 1.0;
    let k = f.text_scale;
    f.add(13.0 * k + w, |ui, r| {
        for (way, v, y, col) in &lines {
            let l = line(r, *y, 14., k);
            ui.text(way, l, 11.5 * k, 600, *col);
            ui.text(v, rect(l.x + 13.0 * k, l.y, w, l.h), 11.5 * k, 400, c.text);
        }
    });
}

fn compact_disk(f: &mut Flow, st: &State) {
    let c = f.c;
    let [rd, wr] = disk_rates(disk(st).and_then(|d| d.io));
    let lines = [("R", rd, -14.5, c.accent), ("W", wr, 0.5, c.good)];
    let w = lines.iter().map(|l| f.wide(&l.1, 11.5, 400)).fold(f.wide(&rate_text(93.1e6, false), 11.5, 400), f32::max).ceil() + 1.;
    let k = f.text_scale;
    f.add(14. * k + w, |ui, r| {
        for (way, v, y, col) in &lines {
            let l = line(r, *y, 14., k);
            ui.text(way, l, 11.5 * k, 600, *col);
            ui.text(v, rect(l.x + 14. * k, l.y, w, l.h), 11.5 * k, 400, c.text);
        }
    });
}

/// Share the overview's display filter. Only percentages have a meaningful warning threshold.
pub(crate) fn meter_summary(st: &State, monitor: isize) -> (String, f32) {
    use std::fmt::Write;
    let mut tip = tr("Meters").to_owned();
    let mut peak = 0_f32;
    for m in st.visible_islands(monitor).filter(|m| m.meter()) {
        let value = detail(st, m, monitor);
        let reading = if value.is_empty() { tr("Not available") } else { &value };
        let _ = write!(tip, "\n{}\t{reading}", super::settings::island_name(m));
        if m != Island::Gpu || gpu(st).1 != GpuShows::Temperature {
            if let Some(v) = meter_gauge(st, m).1 {
                peak = peak.max(v);
            }
        }
    }
    (tip, peak)
}

fn meter_button(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    f.add(38., |ui, r| {
        let (tip, peak) = meter_summary(st, ctx.monitor);
        let mid = if peak > 0.8 { load_color(&c, peak) } else { c.text };
        let bottom = r.cy() + 8.;
        for (x, height, color) in [(-7., 8., c.text), (0., 16., mid), (7., 11., c.text)] {
            ui.p.fill(rect(r.cx() + x - 1.5, bottom - height, 3., height), 1.5, color);
        }
        let s = ui.spot(r, tr("Meters"), 12., Act::Toggle(What::Meters));
        s.alt = Act::Open(What::Menu(Menu::BarIsland(i)));
        s.detail = tip.lines().skip(1).collect::<Vec<_>>().join(", ");
        s.tip = Some(tip);
    });
}

fn rings_on_bar(f: &mut Flow, st: &State, ctx: Ctx) {
    let mut iter = st.visible_islands(ctx.monitor).filter(|m| m.meter()).peekable();
    let mut first = true;

    while let Some(m) = iter.next() {
        let from = f.x;
        f.gap(if first { 10. } else { 4. });
        first = false;

        if m == Island::Network {
            compact_network(f, st);
        } else if m == Island::Disk && st.cfg.bar.disk == DiskShows::Speed {
            compact_disk(f, st);
        } else if m == Island::Disk && st.cfg.bar.disk == DiskShows::Temperature {
            f.icon(g::DISK, 13., f.c.dim);
            f.gap(5.);
            f.sized(&disk_reading(st).1, &disk_width(st), 12., 600, heat_color(st));
        } else {
            let (glyph, load) = meter_gauge(st, m);
            if let Some(v) = load {
                gauge(f, v, glyph);
            } else {
                f.add(24., |ui, r| sign(ui, glyph, r, 14., ui.c.faint));
            }
        }

        f.gap(if iter.peek().is_none() { 10. } else { 4. });

        if let Some(ui) = &mut f.ui {
            let label = super::settings::island_name(m);
            let s = ui.spot(rect(from, 0., f.x - from, f.h), label, 14., Act::Toggle(What::Meters));
            let info = detail(st, m, ctx.monitor);
            s.tip = Some(format!("{label} · {}", if info.is_empty() { tr("Not available") } else { &info }));
        }
    }
}

pub(super) fn progress_style(c: &Palette, pace: Pace) -> (Color, &'static str) {
    match pace {
        Pace::Going => (c.accent, tr("At work")),
        Pace::Paused => (c.warn, tr("Paused")),
        Pace::Failed => (c.bad, tr("Stopped by an error")),
    }
}

fn app_menu(f: &mut Flow, st: &State) {
    let c = f.c;
    f.add(32., |ui, r| {
        super::welcome::mark(ui, r.center(18., 18.));
        ui.spot(r, smooth_core::APP, 8., Act::Open(What::Menu(Menu::Bar)));
    });
    let (name, menu) = match st.owner.get(&st.active) {
        Some(id) => (st.app_name(id), Menu::App(id.clone())),
        None => (smooth_core::APP.to_owned(), Menu::Bar),
    };
    f.gap(4.);
    f.add(1., |ui, r| ui.p.fill(r.center(1., 16.), 0.5, c.line));
    f.gap(4.);
    let w = (f.wide(&name, 13., 600) + 16.).clamp(40., 160.);
    let size = 13. * f.text_scale;
    f.add(w, |ui, r| {
        ui.spot(r, &name, 8., Act::Open(What::Menu(menu))).tip = Some(name.clone());
        ui.text(&name, r.inset(8., 0.), size, 600, c.text);
    });
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    // The pill uses its own fixed media and notification layouts.
    let k = if i == Island::Pill { 1.0 } else { st.cfg.bar.text_scale() };
    f.text_scale = k;
    let c = f.c;
    if i.meter() {
        match st.cfg.bar.meter_mode() {
            Some(Meters::Together) => return rings_on_bar(f, st, ctx),
            Some(Meters::Single) => return meter_button(f, st, ctx, i),
            _ => {}
        }
    }
    if i.meter() && st.cfg.bar.combine {
        f.gap(5.0);
        for m in st.visible_islands(ctx.monitor).filter(|m| m.meter()) {
            let from = f.x;
            f.gap(7.0);
            let (glyph, value) = match m {
                Island::Cpu => (g::CPU, percent(st.stats.cpu)),
                Island::Memory => (g::MEMORY, percent(part(st.stats.mem_used, st.stats.mem_total))),
                Island::Gpu => (CARD, detail(st, m, ctx.monitor).split(", ").next().unwrap_or("").to_string()),
                Island::Disk => (g::DISK, disk_reading(st).1),
                Island::Network => (g::WIFI[4], format!("↓{} ↑{}", speed(&st.cfg.bar, st.stats.down), speed(&st.cfg.bar, st.stats.up))),
                _ => continue,
            };
            f.add(16.0, |ui, r| sign(ui, glyph, r, 14.0, c.dim));
            f.gap(4.0);
            let like = if m == Island::Disk { disk_width(st) } else { percent(1.0) };
            let color = if m == Island::Disk && st.cfg.bar.disk == DiskShows::Temperature { heat_color(st) } else { c.text };
            f.sized(if value.is_empty() { "–" } else { &value }, &like, 12.5, 600, color);
            f.gap(7.0);
            if let Some(ui) = &mut f.ui {
                let label = super::settings::island_name(m);
                let s = ui.spot(rect(from, 4.0, f.x - from, f.h - 8.0), label, 16.0, Act::Toggle(What::Widget(m)));
                s.tip = Some(format!("{label} · {}", detail(st, m, ctx.monitor)));
            }
        }
        f.gap(5.0);
        return;
    }
    let day = Date::of(st.now);
    match i {
        Island::Pill => {
            pill(f, st, ctx);
            if shield_on(st, ctx.monitor) == Some(i) {
                shield(f);
            }
            return;
        }
        Island::AppMenu => return app_menu(f, st),
        Island::Apps => return apps(f, st, ctx),
        Island::Start => return start_button(f, st, true),
        Island::SearchButton => return f.add(H, |ui, r| ui.p.icon(g::SEARCH, r, 18.0, c.text)),
        Island::Tray => return tray(f, st, ctx),
        Island::Desktops => return desks(f, st),
        Island::TaskView => {
            return f.add(H, |ui, r| {
                if c.edge.is_some() {
                    ui.p.icon(g::TASK_VIEW, r, 18.0, c.text);
                } else {
                    let (x, y) = (r.cx() - 10.0, r.cy() - 8.0);
                    ui.p.fill(rect(x, y + 4.0, 14.0, 12.0), 3.0, c.dim);
                    ui.p.fill(rect(x + 4.5, y - 1.5, 17.0, 15.0), 4.0, c.solid);
                    ui.p.fill(rect(x + 6.0, y, 14.0, 12.0), 3.0, c.text);
                }
            })
        }
        Island::Switcher => {
            return f.add(H, |ui, r| {
                let (x, y) = (r.cx() - 9., r.cy() - 9.);
                let (cell, step) = (7.5, 10.5);
                let (active, other) = if c.edge.is_some() { (c.text, c.text) } else { (c.accent, c.dim) };
                ui.p.fill(rect(x, y, cell, cell), 1.5, active);
                ui.p.fill(rect(x + step, y, cell, cell), 1.5, c.text);
                ui.p.fill(rect(x, y + step, cell, cell), 1.5, other);
                ui.p.fill(rect(x + step, y + step, cell, cell), 1.5, other);
            })
        }
        Island::ShowDesktop => return f.add(H, |ui, r| ui.p.icon(g::SCREEN, r, 18.0, c.text)),
        Island::TouchKeyboard => return f.add(H, |ui, r| ui.p.icon(g::KEYBOARD, r, 18.0, c.text)),
        Island::Microphone => {
            let quiet = st.sound.quiet;
            let (glyph, col) = match quiet {
                Some(true) => (g::MIC_OFF, c.warn),
                Some(false) => (g::MIC, c.text),
                None => (g::MIC_OFF, c.dim),
            };
            let label = st.cfg.bar.mic_label;
            if label {
                f.gap(12.0);
            }
            f.add(if label { 18.0 } else { H }, |ui, r| {
                ui.p.icon(glyph, r, 18.0, col);
                if quiet.is_none() {
                    ui.p.fill(rect(r.cx() - 4.0, r.bottom() - 5.0, 8.0, 2.0), 1.0, c.dim);
                }
            });
            if label {
                let width = [Some(false), Some(true), None].into_iter().map(|s| f.wide(mic_state_text(s), 12.5, 500)).fold(0.0_f32, f32::max).ceil() + 4.0;
                f.gap(8.0);
                f.add(width, |ui, r| ui.text(mic_state_text(quiet), r, 12.5 * k, 500, c.text));
                f.gap(12.0);
            }
            return;
        }
        Island::RecycleBin => return f.add(H, |ui, r| bin_icon(ui, r, 18.)),
        Island::Status | Island::Clock => {
            let compact = st.cfg.status.compact_icons && i != Island::Clock;
            let (edge_gap, half_gap): (f32, f32) = if compact { (6., 2.5) } else { (9., 4.) };
            f.gap(6.0);
            let chunk = |f: &mut Flow, label: &str, detail: String, tip: Option<String>, act: Act, draw: &mut dyn FnMut(&mut Flow)| {
                let from = f.x;
                // The clickable area goes under what is drawn, so reserve it first.
                f.gap(edge_gap);
                draw(f);
                f.gap(edge_gap);
                let r = rect(from, 4.0, f.x - from, f.h - 8.0);
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, 16.0, act);
                    s.alt = Act::Open(What::Menu(Menu::BarIsland(i)));
                    s.detail = detail;
                    s.tip = tip;
                }
            };
            if i == Island::Status {
                if shield_on(st, ctx.monitor) == Some(i) {
                    shield(f);
                }
                if let Some(w) = st.weather.as_ref().filter(|_| st.cfg.status.shows(Symbol::Weather)) {
                    chunk(f, tr("Weather"), degrees(st, w.temp), None, Act::Toggle(What::Weather), &mut |f| {
                        f.add(18.0, |ui, r| sky_icon(ui, r, 18.0, w.sky, w.day));
                        f.gap(5.0);
                        f.text(&degrees(st, w.temp), 13.0, 600, c.text);
                    });
                }
                let keyboard_name = |f: &mut Flow, name: &str| {
                    if st.cfg.status.keyboard_name && !name.trim().is_empty() {
                        let w = (f.wide(name, 12., 500).ceil() + 1.).min(112.);
                        f.add(w, |ui, r| ui.text(name, r, 12. * k, 500, c.text));
                        f.gap(6.);
                    }
                };
                if let Some(l) = st.keyboard.layout().filter(|_| !st.cfg.status.compact_language) {
                    let case = st.cfg.status.keyboard_case;
                    let label = l.indicator(st.keyboard.sign, case.then_some(st.caps_lock));
                    let detail = if label == l.short { l.name.clone() } else { format!("{} · {label}", l.name) };
                    chunk(f, tr("Keyboard language"), detail.clone(), Some(detail), Act::Open(What::Menu(Menu::Keyboard)), &mut |f| {
                        keyboard_name(f, &l.name);
                        // As wide as the widest of them, so that the clock stays where it is.
                        let widest = st.keyboard.layouts.iter().map(|l| l.short.as_str()).max_by(|a, b| f.wide(a, 12.5, 600).total_cmp(&f.wide(b, 12.5, 600))).unwrap_or("");
                        let widest = if case { std::borrow::Cow::Owned(format!("{widest} A")) } else { std::borrow::Cow::Borrowed(widest) };
                        // A single IME glyph should sit in the middle of the reserved slot.
                        let w = f.wide(&label, 12.5, 600).max(f.wide(&widest, 12.5, 600)).ceil() + 1.0;
                        f.add(w, |ui, r| ui.center(&label, r, 12.5 * k, 600, c.dim));
                    });
                }
                let rings = if (st.cfg.status.devices || st.hub_enabled()) && !st.islands_on(ctx.monitor).any(|i| i == Island::Batteries) { st.battery_rings(false) } else { vec![] };
                if !rings.is_empty() {
                    let words: Vec<_> = rings.iter().map(|d| format!("{} {}", d.name, smooth_core::i18n::percent(d.percent))).collect();
                    let label = if st.hub_enabled() { tr("Batteries of devices") } else { "Bluetooth" };
                    chunk(f, label, words.join(", "), Some(words.join(" · ")), Act::Toggle(What::Quick(Quick::Bluetooth)), &mut |f| {
                        for (n, d) in rings.iter().enumerate() {
                            f.gap(if n > 0 { 7.0 } else { 0.0 });
                            f.add(20.0, |ui, r| {
                                let col = if d.charging { c.good } else { device_ring(d.percent, &c) };
                                let stroke = if d.percent <= Status::LOW { 2.4 } else { 2.0 };
                                ui.p.ring(r.cx(), r.cy(), 9.0, stroke, d.percent as f32 / 100.0, col, c.track);
                                ui.p.icon(device_glyph(d.kind), r, 9.0, if d.percent == 0 { col } else { c.text });
                            });
                        }
                    });
                }
                let shown = symbols(st);
                let count = usize::from(st.cfg.alerts.do_not_disturb) + shown.len();
                if count > 0 {
                    let mut tips = f.ui.is_some().then(|| status_words(st, &shown).into_iter());
                    let mut idx = 0;
                    let mut slot = |f: &mut Flow, glyph_width: f32, draw: &mut dyn FnMut(&mut Flow)| {
                        // Split the gutter between neighbours, keeping each hit target at least 24 units wide.
                        let pad = half_gap.max((24. - glyph_width) * 0.5);
                        let from = f.x;
                        f.gap(if idx == 0 { edge_gap } else { pad });
                        draw(f);
                        idx += 1;
                        f.gap(if idx == count { edge_gap } else { pad });
                        if let Some(ui) = &mut f.ui {
                            let spot = ui.spot(rect(from, 4., f.x - from, f.h - 8.), tr("Quick settings"), 16., Act::Toggle(What::Quick(Quick::Main)));
                            spot.alt = Act::Open(What::Menu(Menu::BarIsland(i)));
                            spot.tip = tips.as_mut().and_then(Iterator::next);
                            spot.detail = spot.tip.clone().unwrap_or_default();
                        }
                    };
                    if st.cfg.alerts.do_not_disturb {
                        slot(f, 15., &mut |f| f.icon(g::BELL, 13., c.dim));
                    }
                    for s in &shown {
                        let width = match s {
                            Symbol::Microphone | Symbol::Camera => 15.,
                            Symbol::Battery => 19.,
                            _ => 17.,
                        };
                        slot(f, width, &mut |f| {
                            match (s, &st.battery) {
                                (Symbol::Microphone, _) => f.icon(g::MIC, 13.0, c.warn),
                                (Symbol::Camera, _) => f.icon(g::CAMERA, 13.0, c.good),
                                // Wi-Fi can stay on in airplane mode, and then nothing else would tell.
                                (Symbol::Network, _) if st.net.flight => f.icon(g::AIRPLANE, 15.0, c.text),
                                (Symbol::Network, _) if st.net.issue.is_some() => f.icon(g::OFFLINE, 15.0, c.warn),
                                (Symbol::Network, _) => f.icon(net_glyph(st), 15.0, if st.net.online { c.text } else { c.dim }),
                                (Symbol::Sound, _) => f.icon(volume_glyph(st), 15.0, if st.sound.muted { c.dim } else { c.text }),
                                (Symbol::Battery, Some(b)) => {
                                    let col = if st.cfg.status.monochrome_battery { c.text } else { battery_color(b, &c, c.text) };
                                    f.add(19.0, |ui, r| draw_battery(ui, r, 17.0, b, col));
                                    let low = b.percent <= Status::LOW && !b.plugged;
                                    let number = match st.cfg.status.battery_percent {
                                        Percentage::Always => true,
                                        Percentage::Low => low,
                                        Percentage::Never => false,
                                    };
                                    if number {
                                        f.gap(3.0);
                                        f.sized(&smooth_core::i18n::percent(b.percent), &percent(1.0), 12.5, 400, c.dim);
                                    }
                                    if let Some(change) = st.battery_change(ctx.monitor, false) {
                                        let color = match change {
                                            BatteryChange::Critical => c.bad,
                                            BatteryChange::Low => c.warn,
                                            _ => c.dim,
                                        };
                                        f.gap(5.0);
                                        f.text(change.label(), 12.5, 600, color);
                                    }
                                }
                                _ => {}
                            }
                        });
                    }
                }
                if let Some(l) = st.keyboard.layout().filter(|_| st.cfg.status.compact_language) {
                    let case = st.cfg.status.keyboard_case;
                    let caps = case.then_some(st.caps_lock);
                    let label = l.compact(st.keyboard.sign, caps);
                    let detail = format!("{} · {}", l.name, l.indicator(st.keyboard.sign, caps));
                    chunk(f, tr("Keyboard language"), detail.clone(), Some(detail), Act::Open(What::Menu(Menu::Keyboard)), &mut |f| {
                        keyboard_name(f, &l.name);
                        // Include inactive layouts and the widest live mode, so
                        // changing the foreground window never moves the clock.
                        let width = |s: &str| f.wide(s, 12.5, 600);
                        let mut w = width(&label);
                        for layout in &st.keyboard.layouts {
                            w = w.max(width(&layout.compact(None, case.then_some(true))));
                            // Latin, native and (for Japanese) Katakana.
                            for mode in [0, 1, 3] {
                                let Some(sign) = smooth_core::keyboard::sign(layout.id, true, mode) else { break };
                                w = w.max(width(&layout.indicator(Some(sign), case.then_some(true))));
                            }
                        }
                        f.add(w.ceil() + 1., |ui, r| ui.center(&label, r, 12.5 * k, 600, c.accent));
                    });
                }
                if st.islands_on(ctx.monitor).any(|i| i == Island::Clock) {
                    if f.x == 6. {
                        chunk(f, tr("Quick settings"), String::new(), None, Act::Toggle(What::Quick(Quick::Main)), &mut |f| f.icon(g::SETTINGS, 15., c.text));
                    }
                    f.gap(6.);
                    return;
                }
            }
            let date = st.bar_date(st.cfg.status.date);
            // With everything hidden there would be no island left to click on.
            let clock = st.cfg.status.shows(Symbol::Clock) || date.is_empty() && f.x == 6.0;
            if !clock && date.is_empty() {
                f.gap(6.0);
                return;
            }
            let long = smooth_core::i18n::long_date(day);
            let (name, opens) = if st.cfg.status.calendar { ("Calendar", What::Calendar) } else { ("Home", What::Home) };
            let mut tip = smooth_core::i18n::capital(&long);
            let h = &st.cfg.home;
            if f.ui.is_some() && (h.lunar || h.hijri || h.bangla || st.cfg.status.world.iter().any(|s| !s.is_empty())) {
                tip = clock_tip(st, tip, utc(st));
            }
            chunk(f, tr(name), format!("{long}, {}", st.clock(minutes(st.now))), Some(tip), Act::Toggle(opens), &mut |f| {
                let (time, like) = (st.bar_clock(st.now), st.bar_clock(20 * 3600));
                if !clock {
                    return f.text(&date, 13.0, 400, c.dim);
                }
                if st.cfg.status.two_lines && !date.is_empty() {
                    let w = f.wide(&date, 11.0, 400).max(f.wide(&time, 12.5, 600)).max(f.wide(&like, 12.5, 600)).ceil() + 1.0;
                    return f.add(w, |ui, r| {
                        if st.cfg.status.reverse_date {
                            ui.center(&date, line(r, -15.0, 14.0, k), 11.0 * k, 400, c.dim);
                            ui.center(&time, line(r, -1.0, 17.0, k), 12.5 * k, 600, c.text);
                            return;
                        }
                        ui.center(&time, line(r, -16.0, 17.0, k), 12.5 * k, 600, c.text);
                        ui.center(&date, line(r, 1.0, 14.0, k), 11.0 * k, 400, c.dim);
                    });
                }
                if !date.is_empty() && !st.cfg.status.reverse_date {
                    f.text(&date, 13.5, 600, c.dim);
                    f.gap(7.0);
                }
                f.sized(&time, &like, 13.5, 600, c.text);
                if !date.is_empty() && st.cfg.status.reverse_date {
                    f.gap(7.0);
                    f.text(&date, 13.5, 600, c.dim);
                }
            });
            f.gap(6.0);
            return;
        }
        _ => {}
    }
    // Only gaps shrink. Text, graph widths and the whole click target height stay full size.
    let form = match st.cfg.bar.meters {
        _ if !i.meter() => Meters::Full,
        Meters::Tight => {
            f.spacing = 0.7;
            Meters::Full
        }
        mode => mode,
    };
    if form == Meters::Icons {
        let glyph = match i {
            Island::Cpu => Some(g::CPU),
            Island::Memory => Some(g::MEMORY),
            Island::Gpu => Some(CARD),
            Island::Disk => Some(g::DISK),
            Island::Network => Some(g::NETWORK),
            _ => None,
        };
        if let Some(glyph) = glyph {
            f.add(f.h, |ui, r| sign(ui, glyph, r, 14.0, c.dim));
            return;
        }
    }
    // A ring is as far from the round end as from the edges.
    let (before, after) = match form {
        Meters::Full if i != Island::Ai => (10.0, 14.0),
        Meters::Compact if i != Island::Network => (8.0, 11.0),
        _ => (12.0, 12.0),
    };
    f.gap(before);
    match i {
        Island::Clipboard => f.icon(g::STASH, 16., c.text),
        Island::Notifications | Island::Todos => {
            let (glyph, n) = if i == Island::Notifications { (g::BELL, st.unread()) } else { (g::TODO, st.todos.iter().filter(|t| !t.done).count()) };
            f.icon(glyph, 16., if n > 0 { c.text } else { c.dim });
            if n > 0 {
                f.gap(5.);
                let count = if n > 99 { "99+".into() } else { n.to_string() };
                f.text(&count, 13., 600, c.text);
            }
        }
        Island::Brightness => {
            f.icon(g::SUN, 15., c.dim);
            f.gap(5.);
            if let Some(s) = super::quick::brightness(st, ctx) {
                f.sized(&percent(s.level), &percent(1.), 13., 600, c.text);
            } else {
                f.text("–", 13., 600, c.dim);
            }
        }
        Island::Music => {
            if let Some(t) = &st.track {
                let play = if t.playing { (g::PAUSE, tr("Pause")) } else { (g::PLAY, tr("Play")) };
                for (can, glyph, label, cmd) in [(t.can_prev, g::PREV, tr("Previous"), Cmd::Prev), (true, play.0, play.1, Cmd::Toggle), (t.can_next, g::NEXT, tr("Next"), Cmd::Next)] {
                    f.add(32., |ui, r| {
                        let b = r.center(30., 30.);
                        if can {
                            ui.icon_button(b, glyph, label, Act::Media(cmd));
                        } else {
                            ui.p.icon(glyph, b, 14., c.faint);
                            ui.spot(b, label, 0., Act::None).glow = None;
                        }
                    });
                }
            } else {
                f.icon(g::PLAY, 14., c.dim);
                f.gap(5.);
                f.text("–", 13., 600, c.dim);
            }
        }
        Island::Batteries => {
            let list = st.battery_rings(true);
            if list.is_empty() {
                f.icon(g::BLUETOOTH, 14.0, c.dim);
            }
            for (idx, d) in list.into_iter().enumerate() {
                if idx > 0 {
                    f.gap(8.0);
                }
                let col = if d.charging { c.good } else { device_color(d.percent, &c) };
                f.icon(device_glyph(d.kind), 14.0, col);
                f.gap(4.0);
                f.text(&smooth_core::i18n::percent(d.percent), 12.5, 600, col);
                if d.charging {
                    f.gap(2.);
                    f.icon(g::BOLT, 10., c.good);
                }
            }
        }
        Island::Memory => filled(f, form, g::MEMORY, st.stats.mem_used, st.stats.mem_total),
        Island::Cpu => busy(f, form, g::CPU, Some(st.stats.cpu), &st.cpu),
        Island::Gpu => match gpu(st) {
            (Some(g), GpuShows::Memory) => filled(f, form, CARD, g.used, g.total),
            (Some(g), GpuShows::All) => {
                if form == Meters::Full {
                    busy(f, form, CARD, Some(g.load), &st.gpu);
                } else {
                    if form != Meters::Number {
                        f.add(17., |ui, r| sign(ui, CARD, r, 15., c.dim));
                        f.gap(6.);
                    }
                    f.sized(&percent(g.load), &percent(1.), 13., 600, c.text);
                }
                if g.total > 0 {
                    f.gap(6.);
                    f.sized(&bytes(g.used), &bytes(12 << 30), 13., 600, c.text);
                }
                if let Some(t) = g.celsius {
                    f.gap(6.);
                    f.sized(&temperature(st, t), &temperature(st, 88.), 13., 600, c.text);
                }
            }
            (Some(Gpu { celsius: Some(t), .. }), GpuShows::Temperature) => {
                if form != Meters::Number {
                    f.gap(12.0 - before);
                    f.add(17.0, |ui, r| sign(ui, CARD, r, 15.0, c.dim));
                    f.gap(7.0);
                }
                f.sized(&temperature(st, *t), &temperature(st, 88.0), 13.0, 600, c.text);
            }
            (g, _) => busy(f, form, CARD, g.map(|g| g.load), &st.gpu),
        },
        Island::Disk if st.cfg.bar.disk == DiskShows::Temperature => {
            if form != Meters::Number {
                f.icon(g::DISK, 15., c.dim);
                f.gap(7.);
            }
            f.sized(&disk_reading(st).1, &disk_width(st), 13., 600, heat_color(st));
        }
        Island::Disk if st.cfg.bar.disk == DiskShows::Speed => {
            if form == Meters::Full {
                f.icon(g::DISK, 15., c.dim);
                f.gap(7.);
            }
            compact_disk(f, st);
        }
        Island::Disk => {
            let (v, says) = disk_reading(st);
            let like = disk_width(st);
            if form != Meters::Full {
                short(f, form, g::DISK, v, &says, &like);
            } else {
                gauge(f, v, g::DISK);
                f.gap(8.0);
                f.sized(&says, &like, 13.0, 600, c.text);
                if st.cfg.bar.disk == DiskShows::Free {
                    f.gap(5.0);
                    f.text(tr("free"), 12.5, 400, c.dim);
                }
            }
        }
        // One above the other, and the one that comes in at the bottom.
        Island::Network => {
            compact_network(f, st);
            if form == Meters::Full {
                f.gap(8.0);
                f.add(48.0, |ui, r| {
                    super::widgets::traffic_chart::<30>(ui, r.center(48., 20.), 1.5);
                });
            }
        }
        Island::Ai => {
            let mut any = false;
            let cfg = &st.cfg.ai;
            if cfg.detail == Detail::Rings && on_bar(st).any(|(_, w)| w.is_some()) {
                // One small thing, quiet until a limit is nearly used up. The rest is a click away.
                f.x = (f.h - 24.0) / 2.0;
                f.add(24.0, |ui, r| {
                    for (i, w) in on_bar(st).filter_map(|(_, w)| w).take(3).enumerate() {
                        let v = w.used / 100.0;
                        ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * i as f32, 2.3, cfg.shown(v), if v > 0.8 { load_color(&c, v) } else { c.dim }, load_track(&c, v));
                    }
                });
                session_badge(f, st, ctx.monitor);
                f.x += (f.h - 24.0) / 2.0;
                return;
            }
            let show_icons = matches!(cfg.detail, Detail::Icons | Detail::Both);
            let show_names = matches!(cfg.detail, Detail::Names | Detail::Both);
            for (p, w) in on_bar(st) {
                f.gap(if any { 12.0 } else { 0.0 });
                any = true;
                if show_icons {
                    f.add(17.0, |ui, r| super::widgets::provider_icon(ui, &p.maker, r.center(17.0, 17.0)));
                    f.gap(4.0);
                }
                let Some(w) = w else {
                    if show_names {
                        f.text(&p.name, 12.5, 400, c.dim);
                        f.gap(5.0);
                    }
                    f.text(&p.balance, 13.0, 600, c.text);
                    continue;
                };
                let v = w.used / 100.0;
                let shown = cfg.shown(v);
                f.add(20.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, load_color(&c, v), load_track(&c, v)));
                f.gap(7.0);
                if show_names {
                    f.text(&p.name, 12.5, 400, c.dim);
                    f.gap(5.0);
                }
                f.text(&smooth_core::i18n::percent(cfg.limit_number(w.used)), 13.0, 600, c.text);
            }
            if !any {
                f.icon(g::BOLT, 14.0, c.dim);
                f.gap(7.0);
                f.text(tr("AI limits"), 12.5, 400, c.dim);
            }
            session_badge(f, st, ctx.monitor);
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.icon(g::CODE, 14.0, c.dim);
            f.gap(8.0);
            f.text(&today.to_string(), 13.0, 600, c.text);
            f.gap(5.0);
            f.text(tr("today"), 12.5, 400, c.dim);
            f.gap(9.0);
            for i in (0..7).rev() {
                let level = st.github.iter().find(|d| d.0 == day.add(-i)).map_or(0, |d| d.1);
                f.add(10.0, |ui, r| ui.p.fill(r.center(10.0, 10.0), 3.0, level_color(&c, level)));
                f.gap(if i > 0 { 3.0 } else { 0.0 });
            }
        }
        Island::Progress => {
            let rows = st.progress_rows(ctx.monitor);
            if let Some(&(_, id, p)) = rows.iter().min_by_key(|(_, _, p)| match p.pace {
                Pace::Failed => 0,
                Pace::Paused => 1,
                Pace::Going => 2,
            }) {
                let (col, _) = progress_style(&c, p.pace);
                f.add(28., |ui, r| {
                    ui.p.ring(r.cx(), r.cy(), 12., 2.4, p.percent as f32 / 100., col, c.track);
                    ui.picture(&IconRef::App(id.into()), r.center(16., 16.));
                });
                f.gap(6.);
                f.sized(&smooth_core::i18n::percent(p.percent), "100%", 13., 600, c.text);
                if rows.len() > 1 {
                    f.gap(4.);
                    f.sized(&format!("+{}", rows.len() - 1), "+9", 12., 600, c.dim);
                }
            }
        }
        Island::ScreenTime => {
            let (usage, day) = st.screen_usage();
            if !st.cfg.bar.hide_screen_icons {
                for (id, _) in usage.top(day, 3) {
                    f.add(20.0, |ui, r| ui.picture(&IconRef::App(id), r.center(20.0, 20.0)));
                    f.gap(3.0);
                }
                f.gap(5.0);
            }
            f.text(&span(usage.total(day)), 13.0, 600, c.text);
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(74.0, |ui, r| {
                let r = r.inset(0.0, 5.0);
                match st.desktops.get(&ctx.monitor) {
                    Some(b) => ui.p.image(b, r, r.h / 2.0, 1.0),
                    None => ui.p.fill(r, r.h / 2.0, c.track),
                }
            });
            f.gap(5.0);
            return;
        }
        _ => {}
    }
    f.gap(after);
}

pub(crate) fn clock_tip(st: &State, mut tip: String, now: i64) -> String {
    use smooth_platform::world;
    // The flyout may be browsing a different day. The clock always describes today.
    for (name, date) in super::home::extra_dates(st, st.today()) {
        tip.push_str(&format!("\n{name}\t{date}"));
    }
    let now = now.div_euclid(60) * 60;
    for key in st.cfg.status.world.iter().filter(|s| !s.is_empty()) {
        let Some(wall) = world::clock(key, now) else { continue };
        let offset = (wall - now) / 60;
        let sign = if offset < 0 { '-' } else { '+' };
        tip.push_str(&format!("\n{}\t{}  UTC{sign}{:02}:{:02}", world::label(key), st.clock(minutes(wall)), offset.abs() / 60, offset.abs() % 60));
    }
    tip
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    smooth_platform::util::now()
}
pub fn level_color(c: &Palette, level: u8) -> Color {
    match level {
        0 => c.track,
        n => c.accent.alpha([0.35, 0.55, 0.78, 1.0][(n as usize - 1).min(3)]),
    }
}

const MARK_HEIGHT: f32 = 3.4;
const MARK_GAP: f32 = 2.0;

/// Single-icon zoom grows about the centre rather than away from the mark.
pub fn single_growth(bar: &Bar) -> f32 {
    let room = (H - MARK_HEIGHT - MARK_GAP - 1.).floor().min(bar.icon_spacing - 4.);
    bar.grows().min(room / bar.icon_size)
}

fn places(r: Rect, bar: &Bar, edge: Edge) -> (Rect, f32) {
    let icon = bar.icon_size;
    let reserve = if bar.magnify && bar.single_magnify { icon * single_growth(bar) } else { icon };
    // First move the mark towards the edge, then move the icon just enough
    // to clear it. Mirror the pair for a top bar.
    let centre = r.h / 2. - 1.;
    let space = reserve / 2. + MARK_GAP;
    let dot = (r.h - 6.).max(centre + space).min(r.h - MARK_HEIGHT - 1.);
    let cy = centre.min(dot - space);
    let (cy, dot) = match edge {
        Edge::Top => (r.bottom() - cy, r.bottom() - dot - MARK_HEIGHT),
        Edge::Bottom => (r.y + cy, r.y + dot),
    };
    (rect(r.cx() - icon / 2., cy - icon / 2., icon, icon), dot)
}

/// What the icon of a task is about: its app, or one window when each has its own.
pub struct AppButton {
    pub name: String,
    pub act: Act,
    pub menu: Act,
    key: String,
}
pub fn button(st: &State, t: &smooth_core::tasks::Task, monitor: isize) -> AppButton {
    let id = t.id.clone();
    if let Some(f) = folders::of_key(&id).and_then(|f| st.bar_folder(f)) {
        return AppButton { name: f.name.clone(), act: Act::Toggle(What::BarFolder(f.id)), key: id, menu: Act::Open(What::Menu(Menu::BarFolder(f.id))) };
    }
    match st.one(t) {
        Some(w) => AppButton { name: st.window_label(monitor, w).into_owned(), act: Act::One(id.clone(), w.hwnd), key: st.icon_of(&id, w.hwnd), menu: Act::Open(What::Menu(Menu::One(id, w.hwnd))) },
        None => AppButton { name: st.app_name(&id), act: Act::App(id.clone()), key: id.clone(), menu: Act::Open(What::Menu(Menu::App(id))) },
    }
}

pub fn folder_picture(st: &State, task: &smooth_core::tasks::Task) -> Option<Drawn> {
    let folder = st.bar_folder(folders::of_key(&task.id)?)?;
    let icons =
        folder.apps.iter().filter_map(|id| st.tasks.iter().find(|t| t.id == *id)).take(4).map(|t| st.task_icon(t).map_or_else(|| Drawn::Letter(st.app_name(&t.id)), |b| Drawn::Icon(b, 1.0))).collect();
    Some(Drawn::Folder(icons))
}

pub const PIN_GAP: f32 = 10.;

pub fn pin_split(st: &State, tasks: &[smooth_core::tasks::Task]) -> Option<usize> {
    if !st.cfg.bar.separate_pins || !tasks.first()?.pinned {
        return None;
    }
    tasks.iter().position(|t| !t.pinned && !t.windows.is_empty())
}

fn titled(t: &smooth_core::tasks::Task) -> bool {
    !t.windows.is_empty() && folders::of_key(&t.id).is_none()
}

fn inline_start(st: &State, monitor: isize, empty: bool) -> bool {
    !st.separate_start(monitor) && (st.cfg.bar.start_button != StartButton::Hidden || !st.cfg.general.win_key || empty)
}

/// Space for everything except tasks, their pin divider and the overflow button.
pub fn app_pad(st: &State, monitor: isize, empty: bool) -> f32 {
    let slots = usize::from(inline_start(st, monitor, empty)) + usize::from(st.cfg.bar.recycle_bin);
    10. + slots as f32 * st.cfg.bar.icon_spacing + if shield_on(st, monitor) == Some(Island::Apps) { SHIELD_WIDTH } else { 0. }
}

fn measured_title(st: &State, sh: &Shared, monitor: isize, t: &smooth_core::tasks::Task) -> f32 {
    if !titled(t) {
        return 0.;
    }
    let k = st.cfg.bar.text_scale();
    let max_w = (130. * k).floor();
    if let Some(w) = st.one(t) {
        // Reserve the active weight even for background windows so focus never moves a button.
        let name = st.window_label(monitor, w);
        (sh.measure(&name, 12.5 * k, 600, None).0 + 8.).ceil().clamp((44. * k).ceil(), max_w)
    } else {
        max_w
    }
}

/// Find the largest common cap that fits. Short labels leave their unused pixels
/// for longer ones. Whole units keep sizing and painting on the same threshold.
fn fit_titles(widths: &mut [f32], budget: f32) {
    if widths.iter().sum::<f32>() <= budget {
        return;
    }
    let mut low = 0.;
    let mut high = widths.iter().copied().fold(0., f32::max);
    while low < high {
        let cap = ((low + high) * 0.5).ceil();
        if widths.iter().map(|w| w.min(cap)).sum::<f32>() <= budget {
            low = cap;
        } else {
            high = cap - 1.;
        }
    }
    for w in widths {
        *w = w.min(low);
    }
}

pub fn app_widths(st: &State, sh: &Shared, ctx: Ctx, tasks: &[smooth_core::tasks::Task], room: f32) -> (f32, Vec<f32>) {
    let bar = &st.cfg.bar;
    let n = ctx.apps.min(tasks.len());
    let gap = if pin_split(st, &tasks[..n]).is_some() { PIN_GAP } else { 0. };
    let slots = n + usize::from(n < tasks.len());
    let base = (app_pad(st, ctx.monitor, tasks.is_empty()) + slots as f32 * bar.icon_spacing + gap).ceil();
    if !bar.titles || bar.several != Several::Apart || n < tasks.len() {
        return (base, vec![]);
    }
    let count = tasks.iter().filter(|t| titled(t)).count();
    let budget = room.floor() - base;
    if count == 0 || budget < count as f32 * (44. * bar.text_scale()).ceil() {
        return (base, vec![]);
    }
    let mut widths: Vec<_> = tasks.iter().map(|t| measured_title(st, sh, ctx.monitor, t)).collect();
    fit_titles(&mut widths, budget);
    (base + widths.iter().sum::<f32>(), widths)
}

/// Show one mark per window up to three. The tooltip gives the exact count
/// even if the app has its own badge or is showing download progress.
fn running_marks(ui: &mut Ui, key: &str, icon: Rect, dot: f32, count: usize, active: bool, col: Color) {
    if count == 0 {
        return;
    }
    let lines = ui.st.cfg.bar.marks == Marks::Lines;
    let n = count.min(3);
    let gap = 2.0;
    let (total, w) = if n == 1 {
        let w = if lines {
            icon.w * if active { 1.0 } else { 0.6 }
        } else if active {
            16.0
        } else {
            4.0
        };
        (w, w)
    } else {
        let nf = n as f32;
        let gaps = (nf - 1.0) * gap;
        let total = if lines {
            (icon.w * if active { 1.0 } else { 0.75 }).max(nf * 3.4 + gaps)
        } else if active {
            if n == 2 {
                16.0
            } else {
                19.0
            }
        } else {
            nf * 3.6 + gaps
        }
        .min(icon.w);
        (total, ((total - gaps) / nf).max(1.0))
    };

    let x0 = icon.cx() - total * 0.5;
    for index in 0..n {
        let x = x0 + index as f32 * (w + gap);
        let sprite_key = if index == 0 { format!("dot:{key}") } else { format!("mark{index}:{key}") };
        ui.out.sprites.push(Sprite { key: sprite_key, r: rect(x, dot, w, MARK_HEIGHT), draw: Drawn::Dot(col), badge: None, magnify: false });
    }
}

fn sender_frame(ui: &Ui, r: Rect) {
    let c = &ui.c;
    let w = (r.w - 3.0).min(36.0);
    let h = (r.h - 2.0).min(34.0);
    let frame = r.center(w, h);
    let radius = (w.min(h) * 0.32).clamp(6.0, 11.0);
    ui.p.fill(frame, radius, c.accent.alpha(0.20));
    ui.p.stroke(frame, radius, 1.5, c.edge.unwrap_or(c.accent));
}

fn start_button(f: &mut Flow, st: &State, separate: bool) {
    let icon = st.cfg.bar.icon_size;
    let slot = if separate { H } else { st.cfg.bar.icon_spacing };
    f.add(slot, |ui, r| {
        let a = if separate { r } else { r.center(36., 32.) };
        let draw = match st.cfg.bar.start_button {
            StartButton::Squares => Drawn::Squares,
            StartButton::Picture => st.cfg.bar.icons.get(START).and_then(|p| st.icon(p)).map_or(Drawn::Mark, |b| Drawn::Icon(b, 1.0)),
            _ => Drawn::Mark,
        };
        ui.out.sprites.push(Sprite { key: START.into(), r: a.center(icon, icon), draw, badge: None, magnify: !separate });
        let s = ui.spot(a, tr("Start"), if separate { H / 2. } else { 11. }, Act::Toggle(What::Start));
        if separate {
            s.tip = Some(tr("Start").into());
        } else if !(st.cfg.bar.magnify && st.cfg.bar.single_magnify) {
            s.hit_pad = (slot - a.w) / 2.;
        }
        s.alt = Act::Open(What::Menu(Menu::System));
        s.pic = Some(START.into());
    });
}

fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let slot = st.cfg.bar.icon_spacing;
    // Single-icon zoom deliberately leaves a neutral point between neighbours.
    let single = st.cfg.bar.magnify && st.cfg.bar.single_magnify;
    let padding = |room: f32, button: f32| if single { 0.0 } else { (room - button) * 0.5 };
    let room = f.ui.as_ref().map_or(ctx.w, |ui| ui.p.area().w).min(ctx.w);
    let tasks = st.tasks_on(ctx.monitor);
    let (used, titles) = app_widths(st, f.sh, ctx, &tasks, room);
    if f.ui.is_none() {
        f.x += used;
        return;
    }
    if st.cfg.bar.wide {
        let rem = (room - used).max(0.0);
        match crate::layout::anchor_zone(st, ctx, Island::Apps).unwrap_or_default() {
            smooth_core::config::Zone::Left => {}
            smooth_core::config::Zone::Middle => f.x += (rem * 0.5).round(),
            smooth_core::config::Zone::Right => f.x += rem,
        }
    }
    f.gap(5.);
    let sender = f.ui.as_ref().and_then(|_| st.highlighted_sender(ctx.monitor)).map(|id| st.stands_in(&id));
    let teams = f.ui.as_ref().and_then(|_| st.teams_button());
    // Without the button there has to be another way to Start, and something else on the island.
    if inline_start(st, ctx.monitor, tasks.is_empty()) {
        start_button(f, st, false);
    }
    let n = tasks.len().min(ctx.apps);
    let split = pin_split(st, &tasks[..n]);
    for (i, t) in tasks[..n].iter().enumerate() {
        if split == Some(i) {
            let sep = c.edge.unwrap_or_else(|| c.dim.alpha(0.55));
            f.add(PIN_GAP, |ui, r| {
                ui.p.fill(r.center(1., 20.), 0.5, sep);
            });
        }
        let title = titles.get(i).copied().unwrap_or(0.);
        f.add(slot + title, |ui, all| {
            let r = rect(all.x, all.y, slot, all.h);
            let AppButton { name, act, menu, key } = button(st, t, ctx.monitor);
            let on = t.windows.contains(&st.active);
            let recent = |t: &smooth_core::tasks::Task| t.windows.is_empty() && !t.pinned;
            if recent(t) && (i == 0 || !recent(&tasks[i - 1])) {
                ui.p.fill(rect(all.x - 0.5, all.cy() - 9.0, 1.0, 18.0), 0.5, c.track);
            }
            if title > 0.0 {
                ui.out.sprites.push(Sprite {
                    key: format!("title:{key}"),
                    r: rect(r.right() - 2.0, r.y, title - 6.0, r.h),
                    draw: Drawn::Title(name.clone(), on, if on { c.text } else { c.dim }, st.cfg.bar.text_scale()),
                    badge: None,
                    magnify: false,
                });
            }
            let alert = st.alert(t);
            let open = if t.windows.is_empty() || key != t.id { String::new() } else { format!(", {}", plural(t.windows.len() as u64, "window", "windows")) };
            let s = ui.spot(all.center(all.w - 4.0, 34.0), &format!("{name}{open}"), 11.0, act);
            s.hit_pad = padding(all.w, s.r.w);
            s.alt = menu;
            let progress = st.progress(t);
            let far = progress.map(|p| smooth_core::i18n::percent(p.percent));
            s.tip = st.cfg.bar.labels.then(|| {
                let label = if t.windows.len() > 1 { &s.label } else { &name };
                far.as_ref().map_or_else(|| label.clone(), |p| format!("{label} · {p}"))
            });
            s.drag = Some(key.clone());
            s.pic = s.drag.clone();
            let badge = st.badge(t);
            s.detail = match (far, &badge) {
                (Some(p), _) => p,
                (_, Some(Badge::Number(n))) => n.clone(),
                _ if alert => tr("Wants your attention").into(),
                _ if folders::of_key(&t.id).is_some() => tr("Folder").into(),
                _ => String::new(),
            };
            let (icon, dot) = places(r, &st.cfg.bar, st.edge_for(ctx.monitor, Island::Apps));
            let mut draw = folder_picture(st, t).unwrap_or_else(|| match teams.and_then(|button| st.teams_picture(t, button)).or_else(|| st.task_icon(t)) {
                Some(b) => Drawn::Icon(b, 1.0),
                None => Drawn::Letter(name),
            });
            if st.group_onto.as_ref().is_some_and(|(id, ready)| *ready && *id == key) {
                let group_box = r.inset(3.0, 3.0);
                ui.chosen(group_box, 10.0, 0.16);
                ui.p.stroke(group_box, 10.0, 1.5, c.accent.alpha(0.75));
                if !matches!(draw, Drawn::Folder(_)) {
                    draw = Drawn::Folder(vec![draw]);
                }
            }
            ui.out.sprites.push(Sprite { key: key.clone(), r: icon, draw, badge, magnify: true });
            if sender.as_deref() == Some(&t.id) {
                sender_frame(ui, r);
            } else if alert {
                ui.p.fill(r.center(36.0, 34.0), 11.0, c.warn.alpha(0.22));
            }
            if let Some(p) = progress {
                // The dot grows along a line below it. It comes first, since each goes beneath the ones before.
                let col = match p.pace {
                    Pace::Going => c.accent,
                    Pace::Paused => c.warn,
                    Pace::Failed => c.bad,
                };
                let mut line = |key: String, w, col| ui.out.sprites.push(Sprite { key, r: rect(icon.x, dot, w, MARK_HEIGHT), draw: Drawn::Dot(col), badge: None, magnify: false });
                line(format!("dot:{key}"), (icon.w * p.percent as f32 / 100.0).max(4.0), col);
                line(format!("line:{key}"), icon.w, c.faint.alpha(c.faint.a * 0.6));
            } else if !t.windows.is_empty() && (alert || st.cfg.bar.marks != Marks::None) {
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                running_marks(ui, &key, icon, dot, t.windows.len(), on || alert, col);
            }
        });
    }
    if n < tasks.len() {
        f.add(slot, |ui, r| {
            let alert = tasks[n..].iter().any(|t| st.alert(t));
            if sender.as_ref().is_some_and(|id| tasks[n..].iter().any(|t| t.id == *id)) {
                sender_frame(ui, r);
            }
            ui.p.icon(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            let s = ui.spot(r.center(36.0, 32.0), tr("More apps"), 11.0, Act::Toggle(What::Widget(Island::Apps)));
            s.hit_pad = padding(slot, s.r.w);
        });
    }
    if shield_on(st, ctx.monitor) == Some(Island::Apps) {
        shield(f);
    }
    if st.cfg.bar.recycle_bin {
        f.add(slot, |ui, r| {
            bin_icon(ui, r, st.cfg.bar.icon_size * 0.9);
            let s = ui.spot(r.center(38.0, 34.0), tr("Recycle Bin"), 11.0, Act::Url(BIN.into()));
            s.hit_pad = padding(slot, s.r.w);
            s.alt = Act::Open(What::Menu(Menu::RecycleBin));
            s.tip = st.cfg.bar.labels.then(|| bin_tip(st));
        });
    }
    f.gap(5.0);
}

fn bin_icon(ui: &Ui, r: Rect, size: f32) {
    let full = ui.st.bin.is_some_and(|(count, _)| count > 0);
    ui.p.icon(g::DELETE, r, size, if full { ui.c.accent } else { ui.c.dim });
}

fn bin_tip(st: &State) -> String {
    let title = tr("Recycle Bin");
    match st.bin {
        None => title.into(),
        Some((0, _)) => format!("{title} · {}", plural(0, "item", "items")),
        Some((count, size)) => {
            let total = if size < 1024 { format!("{size} {}", tr("B")) } else { bytes(size) };
            format!("{title} · {} · {total}", plural(count, "item", "items"))
        }
    }
}

/// What an agent is up to.
pub fn doing(p: Phase) -> &'static str {
    match p {
        Phase::Question => tr("Waiting for your answer"),
        Phase::Approval => tr("Waiting for your permission"),
        Phase::Failed => tr("Stopped by an error"),
        Phase::Done => tr("Finished"),
        Phase::Working | Phase::Idle => tr("At work"),
    }
}
pub fn greeting(st: &State) -> String {
    let hello = match minutes(st.now) / 60 {
        5..=11 => tr("Good morning"),
        hour @ 12..=22 if hour < st.cfg.home.evening => tr("Good afternoon"),
        12..=22 => tr("Good evening"),
        _ => tr("Good night"),
    };
    let name = if st.cfg.general.name.is_empty() { st.user.split(' ').next().unwrap_or("") } else { &st.cfg.general.name };
    if name.is_empty() {
        hello.into()
    } else {
        format!("{hello}, {name}")
    }
}
/// What the pill says while nothing is going on.
fn resting(st: &State) -> String {
    match st.cfg.pill.at_rest {
        AtRest::Date | AtRest::Weather => smooth_core::i18n::capital(&smooth_core::i18n::long_date(Date::of(st.now))),
        AtRest::Words if !st.cfg.pill.words.trim().is_empty() => st.cfg.pill.words.trim().into(),
        _ => greeting(st),
    }
}
/// The colour of the album cover, if that is wanted and there is one.
pub fn music_color(st: &State) -> Color {
    cover_tint(st).unwrap_or(st.pal.accent)
}
fn cover_tint(st: &State) -> Option<Color> {
    st.cover.as_ref().and_then(|c| c.2).filter(|_| st.cfg.look.album_colour && st.pal.edge.is_none())
}
fn song_colours(st: &State) -> (Color, Color) {
    match cover_tint(st) {
        Some(tint) => (st.pal.text.mix(tint, 0.10), st.pal.dim.mix(tint, 0.08)),
        None => (st.pal.text, st.pal.dim),
    }
}

/// Where the picture of a screenshot sits in the pill.
pub fn shot_place(st: &State) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    let w = (SHOT_H * p.w as f32 / p.h.max(1) as f32).clamp(SHOT_H, 64.0).round();
    Some(rect(SHOT_GAP, (pill_rest(st) - SHOT_H) / 2.0, w, SHOT_H))
}

/// How wide a key of the music is, and what is before the title.
const KEY: f32 = 30.0;
const COVER: f32 = 48.0;

fn player_rail(a: Rect, equal: bool) -> Option<Rect> {
    // Leave the art and rounded ends clear, even with only a pause button.
    let w = a.w - COVER - 18.;
    (w >= 16.).then(|| rect(a.x + COVER, a.bottom() - if equal { 5. } else { 7. }, w, 3.))
}

fn playback_width(t: &smooth_platform::media::Track) -> f32 {
    if t.can_next {
        3. * KEY
    } else if t.can_prev {
        2. * KEY
    } else {
        KEY
    }
}

fn playback_keys(f: &mut Flow, t: &smooth_platform::media::Track) {
    // Keep Pause in place at the start of a playlist, never pad after the last button.
    if !t.can_prev && t.can_next {
        f.gap(KEY);
    }
    let play = if t.playing { (g::PAUSE, tr("Pause")) } else { (g::PLAY, tr("Play")) };
    for (can, glyph, label, cmd) in [(t.can_prev, g::PREV, tr("Previous"), Cmd::Prev), (true, play.0, play.1, Cmd::Toggle), (t.can_next, g::NEXT, tr("Next"), Cmd::Next)] {
        if can {
            f.add(KEY, |ui, r| {
                ui.icon_button(r.center(30.0, 30.0), glyph, label, Act::Media(cmd));
            });
        }
    }
}

fn song_sizes(st: &State) -> (f32, f32) {
    if st.cfg.pill.small_text {
        (12., 11.)
    } else {
        (13., 11.5)
    }
}

fn song(ui: &mut Ui, st: &State, t: &smooth_platform::media::Track, r: Rect) {
    let (text, dim) = song_colours(st);
    let marquee = t.playing && t.duration > 0.0 && st.cfg.look.marquee && st.moves() && !st.saving();
    let (title_sz, artist_sz) = song_sizes(st);
    let (title, artist) = if t.artist.is_empty() {
        (r, None)
    } else if st.cfg.pill.small_text {
        (rect(r.x, r.cy() - 15., r.w, 16.), Some(rect(r.x, r.cy() - 0.5, r.w, 14.5)))
    } else {
        (rect(r.x, r.cy() - 17.0, r.w, 18.0), Some(rect(r.x, r.cy(), r.w, 16.0)))
    };
    let style = Ui::style(title_sz, 600, text, Align::Left);
    if marquee && ui.p.measure(&t.title, title_sz, 600) > r.w {
        ui.out.marquee = Some((title, t.title.clone(), style));
    } else {
        ui.p.text(&t.title, title, style);
    }
    if let Some(a) = artist {
        ui.text(&t.artist, a, artist_sz, 400, dim);
    }
}

/// How wide the words of a song may be. One width for all of them, or the neighbours would move with every line.
const LYRIC: f32 = 300.0;
/// Whether the pill shows the words of the song.
pub fn singing(st: &State) -> bool {
    st.cfg.pill.pill_lyrics && st.lyrics.as_ref().is_some_and(|l| !l.is_empty()) && st.music().is_some_and(|t| t.playing)
}
fn waiting_for_lyrics(st: &State) -> bool {
    st.lyrics_pending && st.cfg.pill.lyrics && st.cfg.pill.pill_lyrics && st.music().is_some_and(|t| t.playing)
}
fn sung(ui: &mut Ui, st: &State, t: &smooth_platform::media::Track, r: Rect) {
    let line = st.line().and_then(|i| st.lyrics.as_ref()?.get(i)).map(|l| l.text.as_str()).filter(|l| !l.trim().is_empty());
    let ink = if line.is_some() { st.lyric_ink(ui.c) } else { ui.c.text };
    let (line, below) = match line {
        Some(l) => (l, ""),
        None => (t.title.as_str(), t.artist.as_str()),
    };
    // A long line is written smaller before it is cut short.
    let sizes = if st.cfg.pill.small_text { [12., 11.5, 11.] } else { [13.5, 12.5, 11.5] };
    let size = sizes.into_iter().find(|s| ui.p.measure(line, *s, 600) <= r.w).unwrap_or(sizes[2]);
    let high = if below.is_empty() { r.center(r.w, 22.0) } else { rect(r.x, r.cy() - 18.0, r.w, 20.0) };
    ui.out.verse = Some((high, line.into(), Ui::style(size, 600, ink, Align::Center)));
    if !below.is_empty() {
        ui.center(below, rect(r.x, r.cy() + 1.0, r.w, 15.0), 11.0, 400, ui.c.dim);
    }
}
fn pill(f: &mut Flow, st: &State, ctx: Ctx) {
    let now = st.pill(ctx.monitor);
    let wide = if matches!(now, Pill::Volume | Pill::Light | Pill::Hint | Pill::Battery | Pill::Copied) {
        let mut below = Flow { ui: None, sh: f.sh, c: f.c, origin: 0., x: 0.0, h: f.h, spacing: 1.0, text_scale: 1.0 };
        says(&mut below, st, ctx, st.pill_below(ctx.monitor), 0.0);
        below.x.ceil()
    } else {
        0.0
    };
    says(f, st, ctx, now, wide);
}
/// What comes up only for a moment stays as `wide` as what was there, as far as it can, so that the neighbours keep their places.
fn says(f: &mut Flow, st: &State, ctx: Ctx, what: Pill, wide: f32) {
    let c = f.c;
    match what {
        Pill::Live => {
            let label = st.live.as_deref().unwrap_or_default();
            f.gap(12.);
            f.icon(g::BOLT, 14., c.accent);
            f.gap(6.);
            let w = (f.wide(label, 12.5, 600).ceil() + 2.).min(320.);
            f.add(w, |ui, r| ui.text(label, r, 12.5, 600, c.text));
            f.gap(12.);
        }
        Pill::Idle if st.cfg.pill.playful => {
            let faces = ["(•‿•)", "(•‿•)", "(•‿•)", "(–‿–)", "(•‿•)", "(◕‿◕)"];
            let i = if st.moves() && !st.saving() { st.now.rem_euclid(faces.len() as i64) as usize } else { 0 };
            f.add(68.0, |ui, r| ui.center(faces[i], r, 15.0, 600, c.accent));
        }
        Pill::Idle => match (st.cfg.pill.at_rest, &st.weather) {
            // As round as it gets.
            (AtRest::Dot, _) => f.add(H, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5, c.accent)),
            (AtRest::Weather, Some(w)) => {
                f.gap(16.0);
                f.add(20.0, |ui, r| sky_icon(ui, r, 20.0, w.sky, w.day));
                f.gap(8.0);
                f.text(&degrees(st, w.temp), 13.5, 600, c.text);
                f.gap(8.0);
                f.text(super::widgets::sky_name(w.sky), 12.5, 400, c.dim);
                f.gap(18.0);
            }
            _ => {
                let words = resting(st);
                let w = f.sh.measure(&words, 13.5, 600, None).0.ceil() + 1.0;
                f.gap(18.0);
                f.add(8.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5, c.accent));
                f.gap(9.0);
                f.add(w.min(WORDS_W), |ui, r| ui.text(&words, r, 13.5, 600, c.text));
                if st.cfg.alerts.do_not_disturb {
                    f.gap(10.0);
                    f.icon(g::BELL, 13.0, c.dim);
                    f.gap(6.0);
                    f.text(tr("Quiet"), 12.5, 400, c.dim);
                }
                f.gap(20.0);
            }
        },
        Pill::Agents => {
            let list = st.busy_agents();
            let Some(a) = list.first() else { return };
            let waits = a.phase.waits();
            f.gap(11.0);
            f.add(26.0, |ui, r| match st.t3() {
                Some(a) => ui.picture(&IconRef::App(a.id.clone()), r.center(26.0, 26.0)),
                None => ui.p.icon(g::CODE, r, 16.0, c.dim),
            });
            f.gap(10.0);
            let n = list.len() as u64;
            let title = match n {
                1 => a.title.clone(),
                _ if waits => plural(n, "agent waits for you", "agents wait for you"),
                _ => plural(n, "agent at work", "agents at work"),
            };
            let w = f.sh.measure(&title, 13.0, 600, None).0.ceil() + 2.0;
            f.add(w.clamp(60.0, 230.0), |ui, r| {
                if n > 1 {
                    return ui.text(&title, r, 13.0, 600, if waits { c.warn } else { c.text });
                }
                ui.text(&title, rect(r.x, r.cy() - 17.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(doing(a.phase), rect(r.x, r.cy(), r.w, 16.0), 11.5, 400, if waits { c.warn } else { c.dim });
            });
            f.gap(18.0);
        }
        Pill::Media => {
            let Some(t) = &st.track else { return };
            let folded = st.folded_cover(ctx.monitor);
            if let Some(Some(volume)) = st.player_level(ctx.monitor) {
                let equal = st.cfg.pill.equal;
                let v = volume.clamp(0., 1.);
                let fg = if c.edge.is_some() { c.text } else { music_color(st) };
                f.add(0., |ui, _| {
                    if let Some(r) = player_rail(ui.p.area(), equal) {
                        ui.p.fill(r, 1.5, c.track);
                        if v > 0. {
                            ui.p.fill(Rect { w: r.w * v, ..r }, 1.5, fg);
                        }
                        ui.p.circle(r.x + r.w * v, r.cy(), 2.5, c.text);
                    }
                });
            } else if !folded && st.cfg.pill.progress && t.duration.is_finite() && t.duration > 0.0 {
                f.add(0.0, |ui, _| {
                    let a = ui.p.area();
                    let played = (t.now() / t.duration).clamp(0.0, 1.0) as f32;
                    if st.cfg.pill.progress_fill && c.edge.is_none() {
                        let fill_w = a.w * played;
                        if fill_w > 0.5 {
                            let alpha = if c.dark { 0.22 } else { 0.15 };
                            let r = super::radius(st, &What::Island(Island::Pill), a.h);
                            ui.p.clip(rect(a.x, a.y, fill_w, a.h));
                            ui.p.fill(a, r, music_color(st).alpha(alpha));
                            ui.p.unclip();
                        }
                    } else {
                        // Keep the solid line in high contrast.
                        let line = rect(a.h / 2.0, a.h - if st.cfg.pill.equal { 3.0 } else { 4.5 }, a.w - a.h, 2.0);
                        ui.p.fill(line, 1.0, c.track);
                        ui.p.fill(rect(line.x, line.y, (line.w * played).max(2.0), line.h), 1.0, music_color(st));
                    }
                });
            }
            let pad = (f.h - 30.0) * 0.5;
            f.gap(if folded { pad } else { 8.0 });
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                match &st.cover {
                    Some(k) => ui.p.image(&k.1, r, 9.0, 1.0),
                    None => ui.picture(&IconRef::App(t.app.clone()), r),
                }
            });
            if folded {
                f.gap(pad);
                return;
            }
            f.gap(10.0);
            let cover = st.cfg.pill.cover_only;
            if st.cfg.pill.compact && !cover {
                let (glyph, label) = if t.playing { (g::PAUSE, tr("Pause")) } else { (g::PLAY, tr("Play")) };
                f.add(30., |ui, r| {
                    ui.icon_button(r.center(30., 30.), glyph, label, Act::Media(Cmd::Toggle));
                });
                f.gap(8.);
                return;
            }
            let (title_sz, artist_sz) = song_sizes(st);
            let w = if t.duration > 0.0 { f.sh.measure(&t.title, title_sz, 600, None).0.max(f.sh.measure(&t.artist, artist_sz, 400, None).0).ceil() + 2.0 } else { 210.0 };
            let shown = w.clamp(60.0, 210.0);
            let stay = st.cfg.pill.persistent_keys();
            let Some(keys) = st.keys.filter(|k| !stay && k.monitor == ctx.monitor) else {
                if cover {
                    f.add(shown, |ui, r| song(ui, st, t, r));
                    f.gap(16.);
                    return;
                }
                // Keep the cover, wave and buttons in the same slots as lyrics arrive.
                let locked = st.music_width(ctx.monitor).map(|width| {
                    let wave = if st.cfg.pill.waveform { 40. } else { 0. };
                    let tail = if stay { 14. + playback_width(t) } else { 16. };
                    (width - COVER - wave - tail).max(16.)
                });
                let words = singing(st);
                let slot = locked.unwrap_or(if words || waiting_for_lyrics(st) { LYRIC.min(ctx.w * 0.16) } else { shown });
                if words {
                    f.add(slot, |ui, r| sung(ui, st, t, r));
                } else {
                    f.add(slot, |ui, r| song(ui, st, t, r));
                }
                if st.cfg.pill.waveform {
                    f.gap(14.0);
                    f.add(26.0, |ui, r| {
                        let color = music_color(st);
                        let wr = r.center(26.0, 20.0);
                        if t.playing && st.moves() && !st.saving() {
                            ui.out.wave = Some((wr, color));
                        } else {
                            let cy = wr.cy();
                            let radius = 1.6;
                            let step = (wr.w - radius * 2.0) / 4.0;
                            for i in 0..5 {
                                let cx = wr.x + radius + step * (i as f32);
                                ui.p.circle(cx, cy, radius, color);
                            }
                        }
                    });
                } else if !stay && st.cfg.pill.keys && (t.can_prev || t.can_next) {
                    // Reserve only the controls this player can actually show.
                    f.gap((COVER + playback_width(t) + 8. - f.x - 16.).max(0.));
                }
                if stay {
                    f.gap(6.);
                    playback_keys(f, t);
                    f.gap(8.);
                } else {
                    f.gap(16.);
                }
                return;
            };
            // The keys take the place of the wave, and what else they need from the title. If too little is left of that, all of it.
            // A folded cover has no title space to borrow. Reserve it once, before lyrics arrive.
            let width = if cover {
                COVER + 3.0 * KEY + 14.0 + if st.cfg.pill.lyrics && st.cfg.pill.pill_lyrics { (ctx.w * 0.16).clamp(84., LYRIC) } else { 150. }
            } else {
                // Next can become available while an earlier hover is still held.
                keys.width.max(COVER + playback_width(t) + 8.)
            };
            let room = width - COVER;
            let keys = playback_width(t) + 8.0;
            let left = room - keys - 6.0;
            let min_w = if t.can_prev && !t.can_next { 60.0 } else { 84.0 };
            if left >= min_w {
                f.add(left, |ui, r| if cover && singing(st) { sung(ui, st, t, r) } else { song(ui, st, t, r) });
                f.gap(6.0);
            } else {
                f.gap((room - keys).max(0.0));
            }
            playback_keys(f, t);
            f.x = width;
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let (time, full) = t.shown();
            f.gap(10.0);
            f.add(28.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, full, c.accent, c.track);
                ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
            });
            f.gap(10.0);
            let like = if t.counts_up() { time.replace(|c: char| c.is_ascii_digit(), "0") } else { countdown(t.total) };
            f.sized(&time, &like, 15.0, 600, c.text);
            f.gap(8.0);
            let round = t.round_label();
            let label = round.as_deref().unwrap_or_else(|| {
                if t.paused.is_some() {
                    tr("Paused")
                } else if t.focus {
                    tr("Focus")
                } else if t.counts_up() {
                    tr("Stopwatch")
                } else {
                    tr("Timer")
                }
            });
            f.text(label, 12.5, 400, c.dim);
            f.gap(10.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
                ui.icon_button(r, gl, l, Act::TimerPause);
            });
            f.gap(8.0);
        }
        Pill::Toast => {
            let Some(t @ Toast { note: n, to, .. }) = &st.toast else { return };
            let file = if let To::File(p) = to { Some(p) } else { None };
            f.gap(16.0);
            f.add(32.0, |ui, r| super::note::face(ui, t, r));
            f.gap(13.0);
            let lines = super::note::Summary::new(t, st.cfg.alerts.message_first, false);
            let w = lines.width(f.sh, 13.5).clamp(152.0, 332.0);
            f.add(w, |ui, r| {
                lines.draw(ui, rect(r.x, 11.0, r.w, 20.0), rect(r.x, 31.0, r.w, 18.0), 13.5);
            });
            f.gap(8.0);
            if let Some(p) = file {
                f.add(30.0, |ui, r| {
                    ui.icon_button(r.center(28.0, 28.0), g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()));
                });
            }
            if let Some((label, name, act, w)) = super::note::extra(f.sh, t) {
                f.add(w, |ui, r| ui.button(r.center(w, 28.0), None, &label, Kind::Normal, act).label = name.into());
                f.gap(6.0);
            } else if super::note::can_read(st, t) {
                f.add(32.0, |ui, r| {
                    ui.icon_button(r.center(28.0, 28.0), g::DOWN, tr("Read full notification"), Act::ReadNote(Some(n.id)));
                });
            }
            f.add(30.0, |ui, r| {
                ui.icon_button(r.center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
            });
            f.gap(12.0);
        }
        Pill::Shot => {
            let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st)?))) else { return };
            f.gap(SHOT_GAP);
            f.add(place.w, |ui, r| {
                let r = r.center(place.w, place.h);
                match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                    Some(b) if !shot.away => {
                        ui.p.image(&b, r, SHOT_ROUND, 1.0);
                        ui.p.stroke(r, SHOT_ROUND, 1.0, c.line);
                    }
                    // Its place, until it is there.
                    _ => ui.p.fill(r, SHOT_ROUND, c.track),
                }
            });
            f.gap(11.0);
            let (title, sub) = (tr("Screenshot"), tr("Drag it anywhere"));
            let w = f.sh.measure(title, 13.0, 600, None).0.max(f.sh.measure(sub, 11.5, 400, None).0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(title, rect(r.x, r.cy() - 17.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(sub, rect(r.x, r.cy(), r.w, 16.0), 11.5, 400, c.dim);
            });
            f.gap(20.0);
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            f.gap(18.0);
            f.icon(g::KEY, 14.0, c.dim);
            f.gap(9.0);
            f.text(&spaced(&k.digits), 16.0, 600, c.text);
            f.gap(10.0);
            f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0, if k.copied { c.good } else { c.dim });
            f.gap(18.0);
        }
        Pill::Volume => {
            let (pad, step) = level_spacing(wide);
            f.gap(pad);
            f.add(18.0, |ui, r| {
                let s = ui.icon_button(r.center(26.0, 26.0), volume_glyph(st), if st.sound.muted { tr("Unmute") } else { tr("Mute") }, Act::Mute);
                s.role = Role::Toggle(st.sound.muted);
                s.alt = Act::Open(What::Menu(Menu::BarIsland(Island::Pill)));
            });
            f.gap(step);
            level(f, if st.sound.muted { 0.0 } else { st.sound.volume }, wide, Some(Slide::Volume), tr("Volume"));
        }
        Pill::Light => {
            let Some((v, _)) = st.light else { return };
            let (pad, step) = level_spacing(wide);
            f.gap(pad);
            f.icon(g::SUN, 16.0, c.text);
            f.gap(step);
            level(f, v, wide, st.light_target().map(Slide::Brightness), tr("Brightness"));
        }
        Pill::Keyboard => {
            let Some(l) = st.keyboard.layout() else { return };
            let mode = st.keyboard.sign.unwrap_or("");
            hint(f, g::KEYBOARD, &l.name, mode, None);
        }
        Pill::Battery => {
            if let (Some(b), Some(change)) = (st.battery.as_ref(), st.battery_change(ctx.monitor, true)) {
                hint(f, battery_glyph(b), change.label(), &smooth_core::i18n::percent(b.percent), Some(wide));
            }
        }
        Pill::Copied => hint(f, g::COPY, tr("Copied"), "", Some(wide)),
        Pill::Hint => {
            let Some(Hint { glyph, what, how, restore, .. }) = &st.hint else { return };
            if restore.is_some() {
                switch_back(f, *glyph, what);
            } else {
                hint(f, *glyph, what, how, Some(wide));
            }
        }
        Pill::Next(start, title) => {
            let min = (start - st.now + 59) / 60;
            f.gap(16.0);
            f.icon(g::CALENDAR, 15.0, c.accent);
            f.gap(10.0);
            let w = f.sh.measure(&title, 13.0, 600, None).0.min(210.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&title, r, 13.0, 600, c.text));
            f.gap(8.0);
            f.text(&if min > 0 { tr("in {}").replace("{}", &format!("{min} {}", tr("min"))) } else { tr("now").to_string() }, 12.5, 400, c.dim);
            if let Some(link) = st.call(start) {
                let w = f.sh.measure(tr("Join"), 13.0, 600, None).0.ceil() + 24.0;
                f.gap(10.0);
                f.add(w, |ui, r| {
                    ui.button(r.center(w, 28.0), None, tr("Join"), Kind::Primary, Act::Join(link.clone()));
                });
                f.gap(8.0);
            } else {
                f.gap(18.0);
            }
        }
    }
}

fn switch_back(f: &mut Flow, glyph: char, label: &str) {
    f.gap(16.0);
    f.icon(glyph, 16.0, f.c.accent);
    f.gap(10.0);
    let w = f.wide(label, 13.0, 600).ceil().min(245.0);
    f.add(w, |ui, r| ui.text(label, r, 13.0, 600, ui.c.text));
    f.gap(8.0);
    f.icon(g::BACK, 12.0, f.c.accent);
    f.gap(16.0);
}

/// What has changed, in the middle of the pill.
fn hint(f: &mut Flow, glyph: char, what: &str, how: &str, wide: Option<f32>) {
    let c = f.c;
    let w = f.wide(what, 13.5, 600).min(230.0).ceil() + 1.0;
    let more = if how.is_empty() { 0.0 } else { 9.0 + f.wide(how, 12.5, 400).ceil() };
    let (left, right) = match wide {
        Some(wide) => {
            let side = ((wide - 63.0 - w - more) / 2.0).max(0.0);
            (16.0 + side, 18.0 + side)
        }
        None => (20.0, 20.0),
    };
    f.gap(left);
    f.icon(glyph, 16.0, c.dim);
    f.gap(11.0);
    f.add(w, |ui, r| ui.text(what, r, 13.5, 600, c.text));
    if more > 0.0 {
        f.gap(8.0);
        f.text(how, 12.5, 400, c.dim);
    }
    f.gap(right);
}
pub fn volume_tip(level: f32) -> What {
    What::Tip(format!("{} · {}", tr("Volume"), percent(level)))
}
pub fn player_tip(st: &State, monitor: isize) -> Option<What> {
    let level = st.player_level(monitor)?;
    if st.pill(monitor) != Pill::Media {
        return None;
    }
    Some(level.map_or_else(|| What::Tip(tr("Not available").into()), volume_tip))
}
pub fn level_hud(ui: &mut Ui, light: bool) {
    let a = ui.p.area();
    let (level, glyph) = if light { (ui.st.light.map_or(0., |l| l.0), g::SUN) } else { (if ui.st.sound.muted { 0. } else { ui.st.sound.volume }, volume_glyph(ui.st)) };
    let v = level.clamp(0., 1.);
    let vertical = a.h > a.w;
    let (icon, text, track) = if vertical {
        (rect(a.cx() - 8., a.bottom() - 30., 16., 16.), rect(a.x + 2., a.y + 10., a.w - 4., 22.), rect(a.cx() - 3., a.y + 40., 6., (a.h - 82.).max(0.)))
    } else {
        (rect(a.x + 16., a.cy() - 8., 16., 16.), rect(a.right() - 52., a.y, 40., a.h), rect(a.x + 44., a.cy() - 3., (a.w - 106.).max(0.), 6.))
    };
    ui.p.icon(glyph, icon, 16., ui.c.text);
    ui.center(&percent(v), text, 12., 600, ui.c.text);
    ui.p.fill(track, 3., ui.c.track);
    if v > 0. {
        let mut fill = track;
        if vertical {
            fill.h = (track.h * v).max(6.).min(track.h);
            fill.y = track.bottom() - fill.h;
        } else {
            fill.w = (track.w * v).max(6.).min(track.w);
        }
        ui.p.fill(fill, 3., ui.c.accent);
    }
}
pub fn level_tip(st: &State, monitor: isize) -> Option<What> {
    match st.pill(monitor) {
        Pill::Volume => Some(volume_tip(if st.sound.muted { 0. } else { st.sound.volume })),
        Pill::Light => Some(What::Tip(format!("{} · {}", tr("Brightness"), percent(st.light?.0)))),
        _ => None,
    }
}
/// A line that shows how much, and the number.
fn level_spacing(wide: f32) -> (f32, f32) {
    if wide < 110. {
        (8., 6.)
    } else if wide < 170. {
        (11., 8.)
    } else {
        (16., 12.)
    }
}

fn level(f: &mut Flow, v: f32, wide: f32, slide: Option<Slide>, label: &str) {
    let c = f.c;
    let number = percent(v);
    let w = f.wide(&number, 13.0, 600).max(f.wide("100%", 13.0, 600)).ceil() + 1.0;
    let (pad, step) = level_spacing(wide);
    let room = wide - f.x - (step + pad) * f.spacing - w;
    // The mute target extends four pixels past its icon on either side.
    let gap = step * f.spacing;
    let (ext_l, ext_r) = ((gap - 4.0).clamp(0.0, 6.0), gap.clamp(0.0, 6.0));
    // Stack the number above the track before widening the island. Even
    // the smallest layout keeps a 50 px slider separate from the mute target.
    let compact = room < 42.;
    let width = if compact { (wide - f.x - pad * f.spacing).max(42.) } else { room };
    let size = (if compact { 12. } else { 13. }) * f.text_scale;
    let interactive = slide.is_some();
    f.add(width, |ui, r| {
        let hit = rect(r.x - ext_l, r.cy() - 13.0, r.w + ext_l + ext_r, 26.0);
        if let Some(slide) = slide {
            let s = ui.spot(hit, label, 0.0, Act::Slide(slide));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
            s.alt = Act::Open(What::Menu(Menu::BarIsland(Island::Pill)));
        }
        let (bx, bw) = if interactive { (hit.x + 13., hit.w - 26.) } else { (r.x, r.w) };
        let (by, bh, knob) = if compact {
            ui.center(&number, rect(r.x, r.cy() - 14., r.w, 17.), size, 600, c.text);
            (r.cy() + 8., 4., 4.5)
        } else {
            (r.cy(), 6., 7.)
        };
        let bar = rect(bx, by - bh * 0.5, bw, bh);
        ui.p.fill(bar, bh * 0.5, c.track);
        let fw = bw * v.clamp(0., 1.);
        if fw > 0. {
            ui.p.fill(rect(bar.x, bar.y, fw.max(bh).min(bw), bh), bh * 0.5, c.accent);
        }
        if interactive {
            ui.p.circle(bx + fw, by, knob, c.accent);
        }
    });
    if !compact {
        f.gap(step);
        f.add(w, |ui, r| ui.right(&number, r, size, 600, c.text));
    }
    f.gap(pad);
}

/// `482913` → `482 913`.
pub fn spaced(d: &str) -> String {
    let n = d.chars().count();
    if n < 5 || d.contains(['-', ' ']) {
        return d.into();
    }
    d.chars().take(n / 2).chain([' ']).chain(d.chars().skip(n / 2)).collect()
}

/// A one-time code from a notification.
pub fn code(ui: &mut Ui) {
    let Some(k) = &ui.st.code else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(22.0, 20.0);
    let mut head = a.cut_top(22.0);
    ui.icon_button(head.cut_right(24.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::KEY, head.cut_left(18.0), 14.0, c.dim);
    head.cut_left(8.0);
    ui.text(&tr("Code from {}").replace("{}", &k.from), head, 13.0, 400, c.dim);
    a.cut_top(16.0);
    let row = a.cut_top(60.0);
    let n = k.digits.chars().count();
    let half = if n >= 5 { n / 2 } else { n };
    let (w, gap, mid) = (((row.w - 16.0) / n as f32 - 6.0).min(48.0), 6.0, 14.0);
    let total = n as f32 * w + (n as f32 - 1.0) * gap + if half < n { mid - gap } else { 0.0 };
    let mut x = row.cx() - total / 2.0;
    for (i, ch) in k.digits.chars().enumerate() {
        let r = rect(x, row.y, w, row.h);
        ui.plate(r, 13.0, if k.copied { c.good.alpha(0.22) } else { c.card });
        ui.center(&ch.to_string(), r, 28.0, 600, if k.copied { c.good } else { c.text });
        x += w + if i + 1 == half { mid } else { gap };
    }
    let b = a.cut_bottom(38.0);
    let (gl, l) = if k.copied { (g::CHECK, tr("Copied")) } else { (g::COPY, tr("Copy")) };
    ui.button(b, Some(gl), l, if k.copied { Kind::Normal } else { Kind::Primary }, Act::CopyCode);
}

#[cfg(test)]
mod tests {
    fn plain() -> smooth_platform::util::SystemLook {
        smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None }
    }
    #[test]
    fn output_rule_offers_one_restore_across_screens_and_drops_obsolete_clicks() {
        use super::*;
        use std::time::{Duration, Instant};
        let mut st = State::new(Default::default(), plain());
        let now = Instant::now();
        let devices = ["desk", "hdmi", "usb"].map(|id| smooth_platform::audio::Device { id: id.into(), name: id.into(), headphones: false });
        st.sound.devices = devices.to_vec();
        st.sound.device = "hdmi".into();
        st.sound.quiet = Some(true);
        st.output_changed("desk", now);
        assert!(st.hint.is_none());
        st.cfg.pill.changes = true;
        st.output_changed("desk", now);
        assert!(matches!(whole(&st, Island::Pill, 1), Some((name, Act::Toggle(What::Home))) if name == "hdmi"));
        st.hush();
        st.cfg.pill.changes = false;
        st.cfg.pill.return_from = "hdmi".into();
        st.output_changed("", now);
        assert!(st.hint.is_none());
        st.output_changed("desk", now);
        let button = |st: &State, monitor| {
            let (label, Act::RestoreOutput(until)) = whole(st, Island::Pill, monitor).unwrap() else { panic!() };
            assert!(label.contains("desk"));
            until
        };
        let first = button(&st, 1);
        st.output_changed("hdmi", now + Duration::from_millis(500));
        assert_eq!(button(&st, 2), first);
        let restore = st.take_restore(first, now).unwrap();
        assert_eq!((restore.from.as_str(), restore.to.as_str()), ("hdmi", "desk"));
        assert!(st.take_restore(first, now).is_none());
        st.sound.device = "desk".into();
        st.output_changed("hdmi", now);
        assert!(st.hint.is_none());
        st.sound.device = "hdmi".into();
        st.output_changed("desk", now);
        assert!(st.take_restore(first, first).is_none());
        st.output_changed("desk", now);
        st.sound.devices.remove(0);
        st.output_changed("hdmi", now);
        assert!(st.hint.is_none());
        st.sound.devices = devices.to_vec();
        st.output_changed("desk", now);
        st.sound.device = "usb".into();
        assert!(st.take_restore(first, now).is_none());
        assert_eq!(st.sound.quiet, Some(true));
    }

    #[test]
    fn playback_can_keep_its_controls_without_running_the_wave() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let mut st = State::new(Default::default(), plain());
        let (ctx, e) = (screen(1280.), Easel::new());
        let view = |st: &State| {
            let dim = size(st, &e.gfx.shared, ctx, Island::Pill);
            (dim.0, e.draw(st, ctx, dim, |ui| draw(ui, Island::Pill)))
        };
        st.cfg.look.marquee = true;
        st.cfg.look.animations = smooth_core::config::Animations::On;
        let mut track = crate::state::tests::track("music", true);
        track.title = "Long title ".repeat(7);
        st.track = Some(track);
        let (full, live) = view(&st);
        assert!(live.wave.is_some() && live.marquee.is_some());
        st.track.as_mut().unwrap().playing = false;
        let (paused, still) = view(&st);
        assert_eq!(paused, full);
        assert!(still.wave.is_none() && still.marquee.is_none());
        st.track.as_mut().unwrap().playing = true;
        st.cfg.look.saving = smooth_core::config::Saving::Always;
        assert!(view(&st).1.wave.is_none());
        st.cfg.look.saving = smooth_core::config::Saving::Never;
        st.cfg = st.cfg.with("pill.waveform=false").unwrap();
        let (narrow, no_wave) = view(&st);
        assert_eq!(narrow, full - 40.);
        assert!(no_wave.wave.is_none() && no_wave.marquee.is_some());
        st.track.as_mut().unwrap().title = "XY".into();
        st.track.as_mut().unwrap().artist.clear();
        let width = view(&st).0;
        st.keys = Some(Keys { monitor: ctx.monitor, width, hold: false });
        let (hover, controls) = view(&st);
        assert_eq!(hover, width);
        let keys = controls.spots.iter().filter(|s| matches!(s.act, Act::Media(_))).collect::<Vec<_>>();
        assert_eq!(keys.len(), 3);
        assert!(keys.iter().all(|s| s.r.right() <= width));
        for title in ["X", "Morning Song", "A title long enough to share the controls"] {
            for wave in [true, false] {
                st.cfg.pill.waveform = wave;
                st.keys = None;
                st.track.as_mut().unwrap().title = title.into();
                let width = view(&st).0;
                st.keys = Some(Keys { monitor: ctx.monitor, width, hold: false });
                let (hover, controls) = view(&st);
                assert_eq!(hover, width);
                let offsets: Vec<_> = controls.spots.iter().filter(|s| matches!(s.act, Act::Media(_))).map(|s| width - s.r.right()).collect();
                assert_eq!(offsets, [68., 38., 8.]);
            }
        }
        st.keys = None;
        let track = st.track.as_mut().unwrap();
        track.title = "X".into();
        track.can_next = false;
        let width = view(&st).0;
        assert_eq!(width, COVER + 60. + 16.);
        st.keys = Some(Keys { monitor: ctx.monitor, width, hold: false });
        for next in [false, true] {
            st.track.as_mut().unwrap().can_next = next;
            let (hover, controls) = view(&st);
            assert_eq!(hover, if next { COVER + 3. * KEY + 8. } else { width });
            let last = controls.spots.iter().rfind(|s| matches!(s.act, Act::Media(_))).unwrap();
            assert_eq!(hover - last.r.right(), 8.);
        }
        st.cfg = st.cfg.reset(&crate::views::settings::reset(Page::Islands).1);
        assert!(st.cfg.pill.waveform);
    }
    #[test]
    fn evening_changes_on_the_selected_hour_in_both_greetings() {
        use super::*;
        let mut st = crate::ui::tests::state();
        st.cfg.general.name.clear();
        st.user.clear();
        st.cfg.pill.at_rest = AtRest::Greeting;
        for start in 16..=19 {
            st.cfg.home.evening = start;
            for (minute, label) in [(start * 60 - 1, "Good afternoon"), (start * 60, "Good evening"), (23 * 60, "Good night")] {
                st.now = 60 * minute;
                assert_eq!(greeting(&st), tr(label));
                assert_eq!(resting(&st), tr(label));
            }
        }
        st.cfg.home.evening = 0;
        st.cfg.repair();
        assert_eq!(st.cfg.home.evening, 18);
    }
    #[test]
    fn persistent_keys_keep_wave_and_lyrics_in_place_on_hover() {
        use super::*;
        use crate::ui::tests::{screen, state, Easel};
        use crate::views::{change, key, Change};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(768.));
        st.track = Some(crate::state::tests::track("music", true));
        st.cfg.look.animations = smooth_core::config::Animations::On;
        st.lyrics = Some([smooth_core::lyrics::Line { at: 0., text: "Line".into() }].into());
        let view = |st: &State| {
            let dim = size(st, &e.gfx.shared, ctx, Island::Pill);
            let out = e.draw(st, ctx, dim, |ui| draw(ui, Island::Pill));
            let buttons: Vec<_> = out.spots.iter().filter(|s| matches!(s.act, Act::Media(_))).map(|s| s.r).collect();
            assert!(buttons.iter().all(|b| b.right() <= dim.0));
            (dim, buttons, out.wave.is_some(), out.verse.map(|v| v.0))
        };
        assert!(view(&st).1.is_empty());
        st.cfg = st.cfg.with("pill.always_keys=true").unwrap();
        let before = view(&st);
        assert!(before.2 && before.3.is_some());
        assert_eq!(before.1.len(), 3);
        let page = |st: &State| key(st, &What::Island(Island::Pill), ctx.monitor);
        let plain = page(&st);
        st.keys = Some(Keys { monitor: ctx.monitor, width: before.0 .0, hold: false });
        assert_eq!(view(&st), before);
        assert_eq!(change(&plain, &page(&st)), Change::InPlace);
        st.keys = None;
        st.cfg.pill.waveform = false;
        st.cfg.pill.pill_lyrics = false;
        assert!(view(&st).3.is_none());
        assert!(st.lyrics.is_some());
        st.cfg.pill.pill_lyrics = true;
        st.track.as_mut().unwrap().can_next = false;
        let last = view(&st);
        assert_eq!(last.1.len(), 2);
        assert_eq!(last.0 .0 - last.1.last().unwrap().right(), 8.);
        st.cfg.pill.always_keys = false;
        st.keys = Some(Keys { monitor: ctx.monitor, width: last.0 .0, hold: false });
        let hovered = view(&st);
        assert_eq!(hovered.1, last.1);
        st.keys = None;
        st.cfg.pill.always_keys = true;
        st.track.as_mut().unwrap().can_prev = false;
        st.track.as_mut().unwrap().can_next = false;
        let solo = view(&st);
        assert!(!solo.2 && solo.3.is_some());
        assert_eq!(solo.1.len(), 1);
        st.cfg.pill.keys = false;
        assert!(view(&st).1.is_empty());
        st.cfg = st.cfg.reset(&crate::views::settings::reset(Page::Islands).1);
        assert!(!st.cfg.pill.always_keys);
    }
    #[test]
    fn live_titles_update_without_moving_or_restarting_the_pill() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        use crate::views::{change, key, Change};
        let mut st = State::new(Default::default(), plain());
        let e = Easel::new();
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let ctx = screen(1280.);
        let pill = |st: &State| key(st, &What::Island(Island::Pill), ctx.monitor);
        st.cfg.home.new_songs = true;
        st.cfg.look.marquee = true;
        let mut call = crate::state::tests::track("chrome", true);
        call.duration = 0.0;
        st.track = Some(call.clone());
        let initial = pill(&st);
        let dimensions = size(&st, &sh, ctx, Island::Pill);
        for second in 0..60 {
            call.title = format!("{}:{second:02}", "Call".repeat(second + 1));
            assert_eq!(st.song_news(Some(&call)), None);
            st.track = Some(call.clone());
            assert_eq!(change(&initial, &pill(&st)), Change::InPlace);
            assert_eq!(size(&st, &sh, ctx, Island::Pill), dimensions);
        }
        assert!(e.draw(&st, ctx, dimensions, |ui| draw(ui, Island::Pill)).marquee.is_none());
        st.track.as_mut().unwrap().app = "other".into();
        assert_eq!(change(&initial, &pill(&st)), Change::Page);
        st.track = Some(crate::state::tests::track("player", true));
        let song = pill(&st);
        st.track.as_mut().unwrap().title = "Next".into();
        assert_eq!(change(&song, &pill(&st)), Change::Page);
    }
    #[test]
    fn touch_keyboard_is_opt_in_and_the_whole_button_works() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let mut st = State::new(Default::default(), plain());
        let ctx = screen(1280.);
        let i = Island::TouchKeyboard;
        assert!(!st.islands_on(ctx.monitor).any(|item| item == i));
        st.cfg.bar.put(i, Some(smooth_core::config::Zone::Right));
        assert!(st.islands_on(ctx.monitor).any(|item| item == i));
        let dims = size(&st, &smooth_compose::Gfx::fonts().unwrap(), ctx, i);
        assert_eq!(dims, (H, H));
        let out = Easel::new().draw(&st, ctx, dims, |ui| draw(ui, i));
        assert!(matches!(out.spots[0].act, Act::TouchKeyboard));
        assert_eq!(out.spots[0].tip.as_deref(), Some(tr("Touch keyboard")));
        st.cfg.bar.put(i, None);
        assert!(!st.islands_on(ctx.monitor).any(|item| item == i));
    }
    #[test]
    fn microphone_shares_confirmed_state_on_both_screens_without_changing_width() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let mut st = State::new(Default::default(), plain());
        let e = Easel::new();
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let mic = Island::Microphone;
        assert_eq!(st.cfg.bar.zone(mic), None);
        st.cfg.bar.put(mic, Some(smooth_core::config::Zone::Right));
        for label in [false, true] {
            st.cfg.bar.mic_label = label;
            let dimensions = size(&st, &sh, screen(1280.), mic);
            assert_eq!(dimensions.0 > H, label);
            for quiet in [None, Some(false), Some(true), None] {
                st.sound.quiet = quiet;
                for monitor in [1, 2] {
                    let ctx = Ctx { monitor, ..screen(1280.) };
                    assert!(st.islands_on(monitor).any(|i| i == mic));
                    assert_eq!(size(&st, &sh, ctx, mic), dimensions);
                    let out = e.draw(&st, ctx, dimensions, |ui| draw(ui, mic));
                    let spot = &out.spots[0];
                    assert!(spot.tip.as_ref().unwrap().contains(mic_state_text(quiet)));
                    match quiet {
                        Some(q) => assert!(matches!(spot.act, Act::Quiet(on) if on != q)),
                        None => assert!(matches!(spot.act, Act::None)),
                    }
                }
            }
        }
    }
    #[test]
    fn the_pill_can_read_a_saved_message_without_opening_the_sender() {
        use super::*;
        use crate::ui::tests::{screen, state, Easel};
        use std::time::{Duration, Instant};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(768.));
        st.cfg.home.notifications = true;
        let note = smooth_platform::notify::Note {
            id: 8,
            app: "Mail".into(),
            aumid: "mail".into(),
            title: "Subject".into(),
            body: "Long message ".repeat(30),
            at: 0,
            face: None,
            link: None,
            source: Some("example.org".into()),
            tray: None,
            asks: false,
        };
        st.notes.push(note.clone());
        st.toast = Some(Toast::new(note, Instant::now() + Duration::from_secs(60), To::Sender));
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let paint = |st: &State| e.draw(st, ctx, size(st, &sh, ctx, Island::Pill), |ui| draw(ui, Island::Pill)).spots;
        for first in [false, true] {
            st.cfg.alerts.message_first = first;
            let spots = paint(&st);
            let read = spots.iter().find(|s| matches!(s.act, Act::ReadNote(Some(8)))).unwrap();
            let close = spots.iter().find(|s| matches!(s.act, Act::NoteDismiss(8))).unwrap();
            assert!(read.r.right() < close.r.x);
            assert!(matches!(spots.iter().rfind(|s| s.r.contains(read.r.cx(), read.r.cy())).unwrap().act, Act::ReadNote(Some(8))));
        }
        st.notes.clear();
        assert!(!paint(&st).iter().any(|s| matches!(s.act, Act::ReadNote(_))));
        assert!(!st.read_banner(7));
        assert!(st.read_banner(8));
    }
    #[test]
    fn quick_settings_highlight_follows_the_status_corner_override() {
        use super::*;
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel, ctx) = (state(), Easel::new(), screen(900.));
        st.cfg.alerts.do_not_disturb = true;
        let quick = |st: &State| {
            let island = Island::Status;
            let dims = size(st, &easel.gfx.shared, ctx, island);
            let out = easel.draw(st, ctx, dims, |ui| draw(ui, island));
            let spot = out.spots.iter().find(|s| matches!(s.act, Act::Toggle(What::Quick(Quick::Main)))).unwrap();
            (spot.r, spot.glow.unwrap())
        };
        st.cfg.look.corners = 100.;
        let (bounds, round) = quick(&st);
        assert_eq!(round, 16.0_f32.min(bounds.w / 2.));
        st.cfg.look.corners = 0.;
        assert_eq!(quick(&st), (bounds, 0.));
        st.cfg.bar.styles.entry(Island::Status).or_default().corners = Some(60);
        assert_eq!(quick(&st), (bounds, 8.));
    }
    #[test]
    fn taskbar_type_reflows_without_resizing_the_icons_or_pill() {
        use super::*;
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(1080.));
        let sh = smooth_compose::Gfx::fonts().unwrap();
        st.cfg.status.two_lines = true;
        let fixed = |st: &State| [Island::Start, Island::Pill].map(|i| size(st, &sh, ctx, i));
        let initial = fixed(&st);
        let mut previous = 0.;
        for value in [80, 100, 125] {
            st.cfg.bar.text_size = value;
            assert_eq!(initial, fixed(&st));
            let clock = size(&st, &sh, ctx, Island::Clock);
            assert!(clock.0 > previous && clock.1 == H);
            previous = clock.0;
            e.draw(&st, ctx, clock, |ui| draw(ui, Island::Clock));
        }
    }
    #[test]
    fn switching_ime_modes_keeps_the_same_slot_and_clock_position() {
        use super::*;
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(768.));
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let zh = smooth_core::keyboard::Layout { id: 0x804, language: "zh".into(), name: "拼音".into(), short: "ZH²".into(), ..Default::default() };
        st.keyboard.current = zh.choice();
        st.keyboard.layouts = vec![zh];
        st.cfg.status.calendar = true;
        for compact in [false, true] {
            st.cfg.status.compact_language = compact;
            st.cfg.status.keyboard_name = false;
            let normal = size(&st, &sh, ctx, Island::Status).0;
            st.cfg.status.keyboard_name = true;
            assert!(size(&st, &sh, ctx, Island::Status).0 > normal);
            st.keyboard.layouts[0].name = "输入法".repeat(30);
            assert!(size(&st, &sh, ctx, Island::Status).0 <= normal + 120.);
            st.keyboard.layouts[0].name = "拼音".into();
        }
        st.cfg.status.compact_language = false;
        for case in [false, true] {
            st.cfg.status.keyboard_case = case;
            let initial = size(&st, &sh, ctx, Island::Status);
            let mut positions = None;
            for sign in [Some("中"), Some("英"), None] {
                st.keyboard.sign = sign;
                assert_eq!(size(&st, &sh, ctx, Island::Status), initial);
                let out = e.draw(&st, ctx, initial, |ui| draw(ui, Island::Status));
                let key = out.spots.iter().find(|s| matches!(s.act, Act::Open(What::Menu(Menu::Keyboard)))).unwrap();
                let clock = out.spots.iter().find(|s| matches!(s.act, Act::Toggle(What::Calendar))).unwrap();
                let current = (key.r, clock.r);
                assert_eq!(*positions.get_or_insert(current), current);
            }
        }
    }
    #[test]
    fn compact_language_sits_between_quick_settings_and_the_date() {
        use super::*;
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(768.));
        let sh = smooth_compose::Gfx::fonts().unwrap();
        st.cfg.status.compact_language = true;
        st.cfg.status.calendar = true;
        st.cfg.status.keyboard_case = true;
        st.keyboard.layouts = [(0x804, "zh", "ZH²"), (0x809, "en", "UK"), (0x419, "ru", "RU")]
            .map(|(id, language, short)| smooth_core::keyboard::Layout { id, language: language.into(), short: short.into(), name: language.into(), ..Default::default() })
            .into();
        let mut positions = None;
        for (at, sign) in [(0, Some("中")), (0, Some("英")), (0, None), (1, None), (2, None)] {
            st.keyboard.current = st.keyboard.layouts[at].choice();
            st.keyboard.sign = sign;
            let out = e.draw(&st, ctx, size(&st, &sh, ctx, Island::Status), |ui| draw(ui, Island::Status));
            let key = out.spots.iter().find(|s| matches!(s.act, Act::Open(What::Menu(Menu::Keyboard)))).unwrap();
            let clock = out.spots.iter().find(|s| matches!(s.act, Act::Toggle(What::Calendar))).unwrap();
            let quick = out.spots.iter().rfind(|s| matches!(s.act, Act::Toggle(What::Quick(Quick::Main)))).unwrap();
            assert_eq!(quick.r.right(), key.r.x);
            assert_eq!(key.r.right(), clock.r.x);
            if at == 1 {
                assert!(key.detail.contains("UK"));
            }
            let current = (key.r, clock.r);
            assert_eq!(*positions.get_or_insert(current), current);
        }
    }
    #[test]
    fn english_case_keeps_the_clock_and_switch_menu_in_place() {
        use super::*;
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(768.));
        let sh = smooth_compose::Gfx::fonts().unwrap();
        st.keyboard.layouts.push(smooth_core::keyboard::Layout { id: 0x409, language: "en".into(), name: "English".into(), short: "EN".into(), ..Default::default() });
        st.keyboard.current = st.keyboard.layouts[0].choice();
        st.cfg.status.keyboard_case = true;
        let initial = size(&st, &sh, ctx, Island::Status);
        for on in [true, false] {
            st.caps_lock = on;
            assert_eq!(size(&st, &sh, ctx, Island::Status), initial);
            let panel = e.draw(&st, ctx, initial, |ui| draw(ui, Island::Status));
            let key = panel.spots.iter().find(|s| matches!(s.act, Act::Open(What::Menu(Menu::Keyboard)))).unwrap();
            assert_eq!(key.detail, if on { "English · EN A" } else { "English · EN a" });
        }
    }
    #[test]
    fn status_tooltips_follow_each_symbol_and_its_click_target() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let mut st = State::new(Default::default(), plain());
        let e = Easel::new();
        let ctx = screen(900.);
        st.cfg.alerts.do_not_disturb = true;
        st.in_use.microphone = vec!["Recorder.exe".into()];
        st.in_use.camera = vec!["Video.exe".into()];
        st.net.name = "Lighthouse".into();
        st.sound.volume = 0.4;
        st.battery = Some(smooth_platform::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(125) });
        for compact in [false, true] {
            st.cfg.status.compact_icons = compact;
            for network in [true, false] {
                st.cfg.status.show(Symbol::Network, network);
                let dims = size(&st, &e.gfx.shared, ctx, Island::Status);
                let page = e.draw(&st, ctx, dims, |ui| draw(ui, Island::Status));
                let spots: Vec<_> = page.spots.iter().filter(|s| matches!(s.act, Act::Toggle(What::Quick(Quick::Main)))).collect();
                assert_eq!(spots.len(), 5 + usize::from(network));
                assert_eq!(spots[0].tip.as_deref(), Some("Quiet"));
                assert_eq!(spots[1].tip.as_deref(), Some("Recorder is listening"));
                assert_eq!(spots[spots.len() - 2].tip.as_deref(), Some("Volume 40%"));
                assert_eq!(spots.last().unwrap().tip.as_deref(), Some("78%, 2h 5m left"));
                assert_eq!(spots.iter().any(|s| s.detail == "Lighthouse"), network);
                assert!(spots.windows(2).all(|s| s[0].r.right() == s[1].r.x));
                assert!(spots.iter().all(|s| s.r.w >= 24. && s.r.right() <= dims.0 && s.tip.as_ref() == Some(&s.detail) && matches!(s.alt, Act::Open(What::Menu(Menu::BarIsland(Island::Status))))));
            }
        }
    }
    #[test]
    fn compact_status_keeps_separate_clock_and_click_targets() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let mut st = State::new(Default::default(), plain());
        let e = Easel::new();
        let ctx = screen(768.);
        let measure = |st: &State, i| size(st, &e.gfx.shared, ctx, i);
        let draw_status = |st: &State| e.draw(st, ctx, measure(st, Island::Status), |ui| draw(ui, Island::Status)).spots;
        let before = draw_status(&st);
        let normal = measure(&st, Island::Status);
        let clock = measure(&st, Island::Clock);
        st.cfg.status.compact_icons = true;
        assert!(measure(&st, Island::Status).0 < normal.0);
        assert_eq!(measure(&st, Island::Clock), clock);
        let after = draw_status(&st);
        assert_eq!(before.len(), after.len());
        for (a, b) in before.iter().zip(after) {
            assert_eq!(a.label, b.label);
            assert!(b.r.w >= 24.);
        }
    }
    #[test]
    fn lyrics_center_only_the_sung_line_and_restore_the_title_in_gaps() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let mut st = State::new(Default::default(), plain());
        st.track = Some(crate::state::tests::track("music", true));
        let e = Easel::new();
        let area = rect(0., 0., 300., 48.);
        st.cfg.pill.lyric_colour = "#029c65".into();
        for (time, words, active) in [(0., "Line", true), (0., " ", false), (120., "Later", false)] {
            st.lyrics = Some([smooth_core::lyrics::Line { at: time, text: words.into() }].into());
            let t = st.track.as_ref().unwrap();
            let out = e.draw(&st, screen(768.), (area.w, area.h), |ui| sung(ui, &st, t, area));
            let (r, label, style) = out.verse.unwrap();
            assert_eq!(style.color, if active { st.lyric_ink(st.pal) } else { st.pal.text });
            assert_eq!(r.cy() == area.cy(), active);
            assert_eq!(label, if active { words } else { &t.title });
            st.cfg.pill.small_text = true;
            let small = e.draw(&st, screen(768.), (area.w, area.h), |ui| sung(ui, &st, t, area));
            assert!(small.verse.unwrap().2.size < style.size);
            st.cfg.pill.small_text = false;
        }
    }
    #[test]
    fn independent_controls_keep_their_actions() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let mut st = State::new(Default::default(), plain());
        let e = Easel::new();
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let ctx = screen(768.);
        let paint = |st: &State, i| e.draw(st, ctx, size(st, &sh, ctx, i), |ui| draw(ui, i)).spots;
        st.cfg.feeds.clipboard = false;
        assert!(matches!(paint(&st, Island::Clipboard)[0].act, Act::Open(What::Settings(Page::Privacy))));
        st.cfg.feeds.clipboard = true;
        assert!(matches!(paint(&st, Island::Clipboard)[0].act, Act::Toggle(What::Clips)));
        st.cfg.bar.put(Island::Clock, Some(smooth_core::config::Zone::Left));
        st.cfg.status.calendar = true;
        assert!(paint(&st, Island::Clock).iter().any(|s| matches!(s.act, Act::Toggle(What::Calendar))));
        assert!(!paint(&st, Island::Status).iter().any(|s| matches!(s.act, Act::Toggle(What::Calendar))));
        st.track = Some(crate::state::tests::track("music", true));
        let controls = paint(&st, Island::Music);
        for cmd in [Cmd::Prev, Cmd::Toggle, Cmd::Next] {
            assert!(controls.iter().any(|s| matches!(&s.act,Act::Media(c) if *c==cmd)));
        }
        let normal = size(&st, &sh, ctx, Island::Pill).0;
        st.cfg.pill.compact = true;
        assert!(size(&st, &sh, ctx, Island::Pill).0 < normal);
        let mini = paint(&st, Island::Pill);
        assert!(mini.iter().any(|s| matches!(s.act, Act::Media(Cmd::Toggle))));
        assert!(mini.iter().any(|s| matches!(s.act, Act::Toggle(What::Player))));
        st.cfg.pill.source = true;
        assert!(crate::views::home::player_target(&st, "music").is_none());
        assert!(matches!(st.music_panel(), What::Player));
        st.owner.insert(1, "player".into());
        st.wins.push(smooth_platform::wins::Win { hwnd: 1, title: "Song".into(), aumid: "music".into(), exe: String::new(), pid: 7, topmost: false, minimized: true, monitor: 1 });
        assert!(matches!(crate::views::home::player_target(&st, "music"), Some(Act::Playing(id)) if id == "player"));
        let mini = paint(&st, Island::Pill);
        assert!(mini.iter().any(|s| matches!(s.act, Act::MusicSource)));
        assert!(mini.iter().any(|s| matches!(s.act, Act::Media(Cmd::Toggle))));
        st.cfg.pill.compact = false;
        assert!(paint(&st, Island::Pill).iter().any(|s| matches!(s.act, Act::MusicSource)));
        st.cfg.pill.cover_only = true;
        st.cfg.pill.lyrics = true;
        let width = |st: &State| size(st, &sh, ctx, Island::Pill).0;
        assert_eq!(width(&st), pill_rest(&st));
        st.keys = Some(crate::state::Keys { monitor: ctx.monitor, width: width(&st), hold: false });
        assert!(st.folded_cover(ctx.monitor + 1));
        let open = width(&st);
        assert!(open >= COVER + 3. * KEY + 84.);
        st.lyrics = Some([smooth_core::lyrics::Line { at: 0., text: "First line".into() }].into());
        assert_eq!(width(&st), open);
        assert_eq!(paint(&st, Island::Pill).iter().filter(|s| matches!(s.act, Act::Media(_))).count(), 3);
        let pause = |st: &State| paint(st, Island::Pill).iter().find(|s| matches!(s.act, Act::Media(Cmd::Toggle))).unwrap().r.x;
        let middle = pause(&st);
        st.track.as_mut().unwrap().can_prev = false;
        assert_eq!(pause(&st), middle);
        assert!(!paint(&st, Island::Pill).iter().any(|s| s.label == tr("Previous")));
        st.track.as_mut().unwrap().can_next = false;
        assert!(pause(&st) > middle);
        assert_eq!(width(&st), open);
        assert_eq!(paint(&st, Island::Pill).iter().filter(|s| matches!(s.act, Act::Media(_))).count(), 1);
        st.keys = None;
        st.song_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
        assert!(width(&st) > pill_rest(&st));
        st.song_until = None;
        assert_eq!(width(&st), pill_rest(&st));
    }
    #[test]
    fn icon_visibility_does_not_change_screen_time_or_history() {
        use super::*;
        let mut st = State::new(Default::default(), plain());
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let ctx = crate::ui::tests::screen(768.);
        let width = |st: &State| size(st, &sh, ctx, Island::ScreenTime).0;
        st.screen.add(st.today(), "editor", 7200);
        st.session.add(Date::of(0), "editor", 600);
        let w = width(&st);
        st.cfg.bar.hide_screen_icons = true;
        assert!(width(&st) < w);
        assert_eq!(detail(&st, Island::ScreenTime, 0), span(7200));
        st.cfg.bar.screen_session = true;
        st.now += 86400;
        assert_eq!(detail(&st, Island::ScreenTime, 0), span(600));
        assert_eq!(st.screen.total(st.today().add(-1)), 7200);
    }
    #[test]
    fn tray_arrow_uses_the_glass_but_pinned_icons_keep_their_drag_margin() {
        use super::*;
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(1440.));
        let mut icon = smooth_platform::tray::Icon::default();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        icon.pin_key = "calendar".into();
        st.tray.push(icon);
        st.cfg.bar.tray_arrow = true;
        let render = |st: &State, i| {
            let dims = size(st, &e.gfx.shared, ctx, i);
            (dims, e.draw(st, ctx, dims, |ui| draw(ui, i)))
        };
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            for i in [Island::Tray, Island::ShowDesktop] {
                let ((w, h), out) = render(&st, i);
                assert_eq!(out.spots.len(), 1);
                assert_eq!(out.spots[0].r, rect(0., 0., w, h));
            }
        }
        st.cfg.bar.toggle_tray_pin("calendar");
        let (_, out) = render(&st, Island::Tray);
        assert!(out.spots[0].drag.is_some());
        assert!(!out.spots[0].r.contains(1., 10.));
    }
    #[test]
    fn tray_text_shares_one_click_target_and_yields_to_icons_and_privacy() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let mut st = State::new(Default::default(), plain());
        let e = Easel::new();
        let mut icon = smooth_platform::tray::Icon::default();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        icon.pin_key = "calendar".into();
        icon.tip = "Next event\r\nDesign review in 10 minutes".into();
        st.tray.push(icon);
        st.cfg.bar.toggle_tray_pin("calendar");
        let ctx = Ctx { monitor: 1, w: 1440., ..screen(768.) };
        let dims = |st: &State, ctx| size(st, &e.gfx.shared, ctx, Island::Tray);
        let plain = dims(&st, ctx);
        st.cfg.bar.toggle_tray_text("calendar");
        let expanded = dims(&st, ctx);
        assert!(expanded.0 > plain.0 && expanded.0 <= plain.0 + 144.);
        let out = e.draw(&st, ctx, expanded, |ui| draw(ui, Island::Tray));
        assert_eq!(out.spots.len(), 1);
        let s = &out.spots[0];
        assert!(matches!(s.act, Act::Tray(0)) && matches!(s.alt, Act::TrayMenu(0)));
        assert_eq!(s.drag.as_deref(), Some("calendar"));
        assert_eq!(s.tip.as_deref(), Some("Next event Design review in 10 minutes"));
        assert_eq!(s.r.w, expanded.0 - 10.);
        assert_eq!(dims(&st, Ctx { w: 320., ..ctx }), plain);
        st.displays.push(Display { monitor: 1, key: "desk".into(), name: "desk".into(), mirrors: vec![] });
        st.cfg.bar.on_screen("desk", |s| s.private_previews = true);
        assert_eq!(dims(&st, ctx), plain);
        st.cfg.bar.toggle_tray_text("calendar");
        assert!(st.cfg.bar.tray_text.is_empty());
    }
    #[test]
    fn switch_windows_button_is_independent_of_task_view_and_alt_tab() {
        use super::*;
        use crate::ui::tests::{screen, state, Easel};
        use smooth_core::config::{Layout, Zone};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(768.));
        let i = Island::Switcher;
        assert!(st.cfg.bar.zone(i).is_none());
        st.cfg.general.alt_tab = false;
        st.cfg.bar.put(i, Some(Zone::Middle));
        st.cfg.bar.arrange(Layout::Windows);
        assert_eq!(st.cfg.bar.zone(i), Some(Zone::Left));
        st.cfg.bar.split = true;
        assert_eq!(st.cfg.bar.edge_for(i), st.cfg.bar.edge_for(Island::Apps));
        let dim = size(&st, &e.gfx.shared, ctx, i);
        assert_eq!(dim, (H, H));
        let out = e.draw(&st, ctx, dim, |ui| draw(ui, i));
        assert!(matches!(out.spots[0].act, Act::SwitchWindows));
        assert!(matches!(out.spots[0].alt, Act::Open(What::Menu(Menu::BarIsland(Island::Switcher)))));
        assert_eq!(out.spots[0].tip.as_deref(), Some(tr("Switch windows")));
    }
    #[test]
    fn detached_start_keeps_the_icon_and_menu_without_a_second_button() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        use smooth_core::config::Zone;
        let (mut st, e) = (State::new(Default::default(), plain()), Easel::new());
        let ctx = screen(768.);
        st.cfg.bar.start_button = StartButton::Squares;
        st.cfg.bar.put(Island::Start, Some(Zone::Right));
        let paint = |st: &State, i| e.draw(st, ctx, size(st, &e.gfx.shared, ctx, i), |ui| draw(ui, i));
        let out = paint(&st, Island::Start);
        assert_eq!(out.spots.len(), 1);
        let spot = &out.spots[0];
        assert!(matches!(spot.act, Act::Toggle(What::Start)));
        assert!(matches!(spot.alt, Act::Open(What::Menu(Menu::System))));
        assert!(matches!(out.sprites[0].draw, Drawn::Squares));
        assert!(!paint(&st, Island::Apps).sprites.iter().any(|s| s.key == START));
        let key = st.key(ctx.monitor).to_owned();
        st.cfg.bar.on_screen(&key, |s| s.without.push(Island::Start));
        assert!(paint(&st, Island::Apps).sprites.iter().any(|s| s.key == START));
    }
    #[test]
    fn task_view_button_opens_the_desktop_menu_on_right_click() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let st = State::new(Default::default(), plain());
        let e = Easel::new();
        let ctx = screen(768.);
        let dims = size(&st, &e.gfx.shared, ctx, Island::TaskView);
        assert_eq!(dims, (H, H));
        let out = e.draw(&st, ctx, dims, |ui| draw(ui, Island::TaskView));
        let spot = &out.spots[0];
        assert!(matches!(spot.act, Act::TaskView));
        assert!(matches!(spot.alt, Act::Open(What::Menu(Menu::Desktops))));
        assert_eq!(spot.tip.as_deref(), Some(tr("Task View")));
        let dims = size(&st, &e.gfx.shared, ctx, Island::SearchButton);
        assert_eq!(dims, (H, H));
        let out = e.draw(&st, ctx, dims, |ui| draw(ui, Island::SearchButton));
        assert_eq!(out.spots.len(), 1);
        let spot = &out.spots[0];
        assert!(matches!(spot.act, Act::SearchButton));
        assert!(matches!(spot.alt, Act::Open(What::Menu(Menu::BarIsland(Island::SearchButton)))));
        assert_eq!(spot.tip.as_deref(), Some(tr("Search")));
    }
    #[test]
    fn show_desktop_is_a_button_without_a_panel() {
        use super::*;
        let st = State::new(Default::default(), plain());
        assert!(matches!(whole(&st, Island::ShowDesktop, 0), Some((_, Act::ShowDesktop))));
    }

    #[test]
    fn language_pill_fits_the_name_and_mode_not_the_previous_message() {
        use super::*;
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let mut st = State::new(Default::default(), plain());
        st.cfg.pill.at_rest = AtRest::Words;
        st.keyboard_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
        for (name, sign) in [("English", None), ("微软拼音", Some("中")), ("拼音", Some("英")), (&"名称".repeat(60)[..], None)] {
            let layout = smooth_core::keyboard::Layout { id: 0x804, name: name.into(), ..Default::default() };
            st.keyboard.current = layout.choice();
            st.keyboard.layouts = vec![layout];
            st.keyboard.sign = sign;
            let title = sh.measure(name, 13.5, 600, None).0.min(230.).ceil() + 1.;
            let mode = sign.map_or(0., |s| 9. + sh.measure(s, 12.5, 400, None).0.ceil());
            for words in ["Hi", "A name that takes a good deal more room"] {
                st.cfg.pill.words = words.into();
                let width = size(&st, &sh, crate::ui::tests::screen(1080.), Island::Pill).0;
                assert_eq!(width, 20. + 18. + 11. + title + mode + 20., "{name} over {words}");
            }
        }
    }
    #[test]
    fn the_pill_keeps_its_width_while_the_volume_is_turned() {
        use super::*;
        let gfx = smooth_compose::Gfx::fonts().unwrap();
        let mut st = State::new(Default::default(), plain());
        let wide = |st: &State| size(st, &gfx, crate::ui::tests::screen(1080.0), Island::Pill).0;
        for name in ["Ada", "Volume", "Quick controls", "A name that takes a good deal more room"] {
            st.cfg.pill.words = name.into();
            st.cfg.pill.at_rest = AtRest::Words;
            let rest = wide(&st);
            st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
            assert!(wide(&st) >= rest - 0.5, "{name}");
            if name != "Ada" {
                for v in [0., 0.03, 0.65, 1.] {
                    st.sound.volume = v;
                    assert_eq!(wide(&st), rest, "{name}: {v}");
                }
            } else {
                assert_eq!(wide(&st), rest.max(82.));
            }
            st.volume_until = None;
            st.light = Some((0.75, std::time::Instant::now() + std::time::Duration::from_secs(60)));
            if name != "Ada" {
                assert_eq!(wide(&st), rest);
            }
            st.light = None;
        }
    }
    #[test]
    fn the_island_of_the_desktops_stays_as_wide_whichever_is_shown() {
        use super::*;
        use smooth_platform::desks;
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let mut st = State::new(Default::default(), plain());
        st.desks.all = ["", "Work", ""].iter().enumerate().map(|(n, name)| desks::Desk { id: n.to_string(), name: name.to_string() }).collect();
        for look in [Desks::Dots, Desks::Numbers] {
            st.cfg.bar.desktops = look;
            let w = [0, 1, 2].map(|n| {
                st.desks.shown = n;
                size(&st, &sh, Ctx { apps: 4, monitor: 0, w: 1920.0, h: 1080.0 }, Island::Desktops).0
            });
            assert!(w[0] == w[1] && w[1] == w[2], "{w:?}");
        }
        assert_eq!((desk_name(&st, 0), desk_name(&st, 1)), ("Desktop 1".into(), "2 · Work".into()));
    }

    #[test]
    fn a_limit_says_whether_it_is_used_or_left() {
        use super::*;
        let says = |count| limit(&Ai { count, ..Default::default() }, 62.0);
        assert_eq!((says(Count::Used), says(Count::Left)), ("62% used".into(), "38% left".into()));
    }

    #[test]
    fn session_counters_are_independent_of_limits_and_hide_on_private_displays() {
        use super::*;
        use smooth_core::{agents::SessionEvent, config::Agents};
        let (easel, ctx, mut st) = (crate::ui::tests::Easel::new(), crate::ui::tests::screen(800.), crate::ui::tests::state());
        st.cfg.alerts.local_agents = Agents::All;
        st.accounts = smooth_core::usage::own(r#"{"name":"Budget","windows":[{"used":12}]}"#, "file", 1);
        for (id, status) in ["waiting_input", "waiting_approval", "completed", "failed", "working", "completed"].iter().enumerate() {
            let raw = format!(r#"{{"agent":"PrivateName","session_id":"{id}","status":"{status}","message":"PrivateBody"}}"#);
            st.sessions.update(SessionEvent::parse(raw.as_bytes(), "", 100).unwrap(), Agents::All, 100);
        }
        st.sessions.silence();
        assert_eq!(st.session_counts(ctx.monitor).collect::<Vec<_>>(), [(Phase::Approval, 1), (Phase::Question, 1), (Phase::Failed, 1), (Phase::Done, 2)]);
        let sh = smooth_compose::Gfx::fonts().unwrap();
        for mode in [Detail::Rings, Detail::Both, Detail::Balance] {
            st.cfg.ai.detail = mode;
            let (width, h) = size(&st, &sh, ctx, Island::Ai);
            let out = easel.draw(&st, ctx, (width, h), |ui| draw(ui, Island::Ai));
            let counters: Vec<_> = out.spots.iter().filter(|s| matches!(s.act, Act::OpenSessions)).collect();
            assert_eq!(counters.len(), 4);
            assert!(counters.windows(2).all(|pair| pair[0].r.right() <= pair[1].r.x));
            assert!(counters.last().unwrap().r.right() <= width);
            assert!(!detail(&st, Island::Ai, ctx.monitor).contains("Private"));
        }
        st.displays = vec![Display { monitor: ctx.monitor, key: "tv".into(), name: String::new(), mirrors: vec![] }];
        st.cfg.bar.on_screen("tv", |s| s.private_previews = true);
        assert!(st.session_counts(ctx.monitor).next().is_none());
        assert!(detail(&st, Island::Ai, ctx.monitor).is_empty());
    }
    #[test]
    fn limit_width_tracks_the_displayed_digits_but_not_in_ring_mode() {
        use super::*;
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let ctx = crate::ui::tests::screen(1280.);
        let mut st = crate::ui::tests::state();
        st.cfg.ai.count = Count::Used;
        st.accounts = smooth_core::usage::own(r#"[{"name":"First","windows":[{"used":0}]}]"#, "file", 1);
        for detail in [Detail::Numbers, Detail::Names, Detail::Icons, Detail::Both, Detail::Rings] {
            st.cfg.ai.detail = detail;
            let [short, long] = [0., 99.9].map(|used| {
                st.accounts[0].windows[0].used = used;
                size(&st, &sh, ctx, Island::Ai).0
            });
            if detail == Detail::Rings {
                assert_eq!(short, long);
            } else {
                let width = |v| sh.measure(&smooth_core::i18n::percent(st.cfg.ai.limit_number(v)), 13., 600, None).0.ceil();
                assert_eq!(long - short, width(99.9) - width(0.));
            }
        }
    }

    #[test]
    fn meter_samples_keep_the_latest_values_on_the_right_after_wrapping() {
        use super::samples;
        let mut q = std::collections::VecDeque::with_capacity(60);
        for i in 0..180 {
            let check = |line: &[f32]| {
                for (age, value) in line.iter().rev().enumerate() {
                    assert_eq!(*value, (i - age as i32).max(0) as f32);
                }
            };
            check(&samples::<30>(q.iter().copied()));
            check(&samples::<60>(q.iter().copied()));
            if q.len() == 60 {
                q.pop_front();
            }
            q.push_back((i + 1) as f32);
        }
    }
    #[test]
    fn a_meter_is_painted_again_only_when_it_says_something_else() {
        use super::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        (st.stats.mem_total, st.stats.mem_used) = (32 << 30, 8 << 30);
        let was = meters(&st);
        st.stats.mem_used += 1000;
        assert_eq!(meters(&st), was);
        st.stats.mem_used += 1 << 30;
        let now = meters(&st);
        assert_ne!(now[0], was[0]);
        assert_eq!(now[1..], was[1..]);
    }

    #[test]
    fn unknown_space_is_not_a_full_drive() {
        use super::*;
        let mut st = State::new(Default::default(), plain());
        st.cfg.bar.disk = DiskShows::Free;
        assert_eq!(disk_reading(&st).1, "–");
        st.stats.disks.push(Disk { letter: 'C', total: 1 << 30, ..Default::default() });
        assert_eq!(disk_reading(&st), (1., "0 KB".into()));
        assert_eq!(detail(&st, Island::Disk, 0), "C: 0 KB free");
    }

    #[test]
    fn the_disk_island_is_about_the_drive_that_was_chosen() {
        use super::*;
        let mut st = State::new(Default::default(), plain());
        let one = |letter, free: u64, busy| Disk { letter, free: free << 30, total: 500 << 30, busy, ..Default::default() };
        st.stats.disks = vec![one('A', 4, 0.5), one('D', 60, 0.25)];
        let mut says = |drive: &str| {
            st.cfg.bar.drive = drive.into();
            DiskShows::ALL.iter().map(|shows| (st.cfg.bar.disk = *shows, detail(&st, Island::Disk, 0)).1).collect::<Vec<_>>()
        };
        assert_eq!(says(""), ["A: 4 GB free", "A: 50% active", "A: Not available", "Not available"]);
        assert_eq!(says("D"), ["D: 60 GB free", "D: 25% active", "D: Not available", "Not available"]);
        assert_eq!(says("all"), ["64 GB free", "50% active", "Not available", "Not available"]);
    }

    #[test]
    fn disk_temperatures_follow_physical_devices_and_use_the_configured_units() {
        use super::*;
        let mut st = State::new(Default::default(), plain());
        let disk = |letter, n, t| Disk {
            letter,
            physical: Some(n),
            network: letter == 'Z',
            heat: Some(std::sync::Arc::new(DriveHeat { celsius: t, warning: Some(65), critical: Some(80), sensors: vec![(0, t)] })),
            ..Default::default()
        };
        st.stats.disks = vec![disk('C', 0, 50), disk('D', 0, 50), disk('F', 1, 70), disk('Z', 2, 95)];
        st.cfg.weather.units = smooth_core::config::Units::Celsius;
        st.cfg.bar.disk = DiskShows::Temperature;
        assert_eq!(disk_reading(&st).1, "F: 70 °C");
        assert_eq!(heat_color(&st), st.pal.warn);
        assert_eq!(meter_gauge(&st, Island::Disk).1, None);
        st.cfg.bar.temperature_drive = "D".into();
        let choices = temperature_choices(&st);
        assert_eq!(choices.len(), 3);
        assert_eq!(choices[1], ("D".into(), "C: / D:".into()));
        st.cfg.weather.units = smooth_core::config::Units::Fahrenheit;
        assert_eq!(detail(&st, Island::Disk, 0), "D: 122 °F");
        assert_eq!(heat_color(&st), st.pal.text);
        st.stats.disks.remove(1);
        assert_eq!(disk_reading(&st).1, "–");
        st.cfg.bar.temperature_drive = Bar::ALL_DRIVES.into();
        st.stats.disks.push(disk('X', 3, 80));
        assert_eq!(heat_color(&st), st.pal.bad);
    }

    #[test]
    fn disk_rates_sum_reporting_volumes_without_using_network_bit_units() {
        use super::*;
        let mut st = State::new(Default::default(), plain());
        st.cfg.bar.disk = DiskShows::Speed;
        st.cfg.bar.bits = true;
        st.stats.disks = vec![
            Disk { letter: 'C', io: Some([100., 0.]), ..Default::default() },
            Disk { letter: 'D', io: Some([412., 2048.]), ..Default::default() },
            Disk { letter: 'Z', network: true, ..Default::default() },
        ];
        st.cfg.bar.drive = "all".into();
        assert_eq!(detail(&st, Island::Disk, 0), "Read 512 B/s, Write 2 KB/s");
        st.cfg.bar.drive = "C".into();
        assert_eq!(meter_text(&st, Island::Disk), ("100 B/s".into(), "0 KB/s".into()));
        st.cfg.bar.drive = "Z".into();
        assert_eq!(disk(&st).unwrap().name(), "Network (Z:)");
        for mode in DiskShows::ALL {
            st.cfg.bar.disk = *mode;
            assert_eq!(detail(&st, Island::Disk, 0), if *mode == DiskShows::Temperature { "Not available" } else { "Z: Not available" });
            assert_eq!(meter_gauge(&st, Island::Disk).1, None);
        }
    }

    #[test]
    fn a_connection_in_bits_is_what_it_was_sold_as() {
        use smooth_core::config::Bar;
        let says = |bits| {
            let bar = Bar { bits, ..Default::default() };
            [0.0, 9e4, 1.4e6, 125e6 / 8.0, 312.5e6].map(|v| super::speed(&bar, v))
        };
        assert_eq!(says(false), ["0 KB/s", "87.9 KB/s", "1.3 MB/s", "14.9 MB/s", "298 MB/s"]);
        assert_eq!(says(true), ["0 Kbps", "720 Kbps", "11.2 Mbps", "125 Mbps", "2.5 Gbps"]);
        assert_eq!([false, true].map(|bits| super::wide_speed(&Bar { bits, ..Default::default() })), ["88.8 MB/s", "88.8 Mbps"]);
    }

    #[test]
    fn a_small_upload_changes_the_network_meter_independently() {
        use super::*;
        use smooth_core::flow::{Count, Flow};
        let mut st = State::new(Default::default(), plain());
        st.cfg.bar.bits = false;
        let mut flow = Flow::default();
        flow.speed(Some(Count { adapter: 1, down: 1800, up: 800 }), 1.0);
        (st.stats.down, st.stats.up) = flow.speed(Some(Count { adapter: 1, down: 2600, up: 1000 }), 2.0);
        let before = meters(&st);
        assert_eq!(detail(&st, Island::Network, 0), "Download 400 B/s, Upload 100 B/s");
        (st.stats.down, st.stats.up) = flow.speed(Some(Count { adapter: 1, down: 3400, up: 1090 }), 2.0);
        assert_ne!(before, meters(&st));
        assert_eq!(detail(&st, Island::Network, 0), "Download 400 B/s, Upload 45 B/s");
        assert_eq!(speed(&st.cfg.bar, 0.25), "<1 B/s");
        assert_eq!(speed(&st.cfg.bar, 1024.), "1 KB/s");
        st.cfg.bar.bits = true;
        assert_eq!(detail(&st, Island::Network, 0), "Download 3.2 Kbps, Upload 360 bps");
        assert_eq!(speed(&st.cfg.bar, 125.), "1 Kbps");
    }

    #[test]
    fn independent_bin_reuses_the_file_target_and_context_menu() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let mut st = State::new(Default::default(), plain());
        st.cfg.bar.put(Island::RecycleBin, Some(smooth_core::config::Zone::Right));
        let easel = Easel::new();
        for totals in [None, Some((0, 0)), Some((2, 2048)), Some((1, 48))] {
            st.bin = totals;
            let out = easel.draw(&st, screen(768.), (H, H), |ui| draw(ui, Island::RecycleBin));
            assert_eq!(out.spots.len(), 1);
            let spot = &out.spots[0];
            assert!(matches!(&spot.act, Act::Url(s) if s == BIN));
            assert!(matches!(spot.alt, Act::Open(What::Menu(Menu::RecycleBin))));
            let tip = spot.tip.as_ref().unwrap();
            match totals {
                Some((2, _)) => assert!(tip.contains("2 items") && tip.contains("2 KB")),
                Some((1, _)) => assert!(tip.contains("1 item") && tip.contains("48 B")),
                Some(_) => assert!(tip.contains("0 items")),
                None => assert_eq!(tip, "Recycle Bin"),
            }
        }
    }

    #[test]
    fn grouped_windows_have_separate_marks_without_using_the_badge_or_progress_track() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let easel = Easel::new();
        let mut st = State::new(Default::default(), plain());
        st.cfg.bar.labels = true;
        st.cfg.bar.badges = true;
        st.cfg.bar.window_counts = false;
        st.numbers.insert("notes".into(), "8".into());
        st.tasks.push(smooth_core::tasks::Task { id: "notes".into(), windows: vec![], pinned: true });
        for hwnd in 1..=6 {
            st.wins.push(smooth_platform::wins::Win { hwnd, title: "Note".into(), aumid: "notes".into(), exe: String::new(), pid: 1, topmost: false, minimized: false, monitor: 1 });
        }
        let paint = |st: &State| easel.draw(st, Ctx { apps: 6, monitor: 1, ..screen(1080.) }, (480., H), |ui| draw(ui, Island::Apps));
        for (marks, edge, icon, active) in [(Marks::Dots, Edge::Bottom, 16., 0), (Marks::Lines, Edge::Top, 32., 1), (Marks::Lines, Edge::Bottom, 16., 0), (Marks::Dots, Edge::Top, 24., 1)] {
            st.cfg.bar.marks = marks;
            st.cfg.bar.edge = edge;
            st.cfg.bar.icon_size = icon;
            st.active = active;
            for n in [1, 2, 3, 6] {
                st.tasks[0].windows = (1..=n).collect();
                let out = paint(&st);
                let app = out.sprites.iter().find(|s| s.key == "notes").unwrap();
                assert!(matches!(&app.badge,Some(Badge::Number(s)) if s=="8"));
                let picture = Badge::Picture(smooth_compose::Bitmap::new(1, 1, vec![255; 4]));
                for badge in [app.badge.as_ref().unwrap(), &picture] {
                    let at = badge.place_on_bar(app.r, edge);
                    assert!(at.y >= 0. && at.bottom() <= H);
                    assert_eq!(at.cy() > app.r.cy(), edge == Edge::Top);
                }
                let dots: Vec<_> = out.sprites.iter().filter(|s| s.key.ends_with(":notes") && matches!(s.draw, Drawn::Dot(_))).collect();
                assert_eq!(dots.len(), (n as usize).min(3));
                assert_eq!(dots[0].key, "dot:notes");
                assert!(dots.windows(2).all(|p| p[0].r.right() < p[1].r.x && p[0].key != p[1].key));
                assert!((dots[0].r.x + dots.last().unwrap().r.right() - 2. * app.r.cx()).abs() < 0.01);
                assert!(dots.iter().all(|s| s.r.w >= 3.4 && s.r.y >= 0. && s.r.bottom() <= H));
                if n > 1 {
                    let s = out.spots.iter().find(|s| matches!(&s.act,Act::App(id) if id=="notes")).unwrap();
                    assert!(s.tip.as_ref().unwrap().contains(&plural(n as u64, "window", "windows")));
                }
            }
        }
        st.cfg.bar.marks = Marks::None;
        assert!(!paint(&st).sprites.iter().any(|s| matches!(s.draw, Drawn::Dot(_))));
        st.progress.insert(1, smooth_platform::tray::Progress { pace: Pace::Going, percent: 50 });
        let out = paint(&st);
        assert!(out.sprites.iter().any(|s| s.key == "line:notes"));
        assert!(!out.sprites.iter().any(|s| s.key == "mark1:notes"));
        st.cfg.bar.progress_marks = false;
        assert!(!paint(&st).sprites.iter().any(|s| matches!(s.draw, Drawn::Dot(_))));
        st.cfg.bar.marks = Marks::Dots;
        let dots = paint(&st);
        assert!(dots.sprites.iter().any(|s| s.key == "dot:notes"));
        assert!(!dots.sprites.iter().any(|s| s.key == "line:notes"));
    }
    #[test]
    fn separate_console_buttons_get_their_own_bitmaps() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let easel = Easel::new();
        let mut st = State::new(Default::default(), plain());
        let id = r"C:\Windows\System32\mmc.exe";
        st.cfg.bar.several = Several::Apart;
        st.tasks.push(smooth_core::tasks::Task { id: id.into(), windows: vec![1, 2], pinned: false });
        for hwnd in [1, 2] {
            let w = smooth_platform::wins::Win { hwnd, title: "Console".into(), aumid: String::new(), exe: id.into(), pid: 20, topmost: false, minimized: false, monitor: 1 };
            st.owner.insert(hwnd, id.into());
            st.icons.borrow_mut().insert(crate::icons::window_key(&w, id), Some(smooth_compose::Bitmap::new(1, 1, vec![hwnd as u8, 0, 0, 255])));
            st.wins.push(w);
        }
        let out = easel.draw(&st, Ctx { apps: 2, monitor: 1, ..screen(1080.) }, (480., H), |ui| draw(ui, Island::Apps));
        for w in &st.wins {
            let sprite = out.sprites.iter().find(|s| s.key == st.icon_of(id, w.hwnd)).unwrap();
            let expected = st.icon(&crate::icons::window_key(w, id)).unwrap();
            assert!(matches!(&sprite.draw, Drawn::Icon(bitmap, _) if std::rc::Rc::ptr_eq(bitmap, &expected)));
        }
    }
    #[test]
    fn short_titles_share_spare_width_without_moving_on_focus() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let mut widths = [0., 44., 126., 130.];
        fit_titles(&mut widths, 204.);
        assert_eq!(widths, [0., 44., 80., 80.]);
        let easel = Easel::new();
        let mut st = State::new(Default::default(), plain());
        st.cfg.bar.several = Several::Apart;
        st.cfg.bar.titles = true;
        st.tasks.push(smooth_core::tasks::Task { id: "notes".into(), windows: vec![1, 2], pinned: true });
        for (hwnd, title) in [(1, "A"), (2, "A much longer title for a document")] {
            st.wins.push(smooth_platform::wins::Win { hwnd, title: title.into(), aumid: "notes".into(), exe: String::new(), pid: 1, topmost: false, minimized: false, monitor: 1 });
        }
        let paint = |st: &State| {
            let ctx = Ctx { apps: 2, monitor: 1, ..screen(1080.) };
            let out = easel.draw(st, ctx, (260., H), |ui| draw(ui, Island::Apps));
            assert!(out.spots.iter().all(|s| s.r.right() <= 260.));
            out.sprites.iter().filter(|s| matches!(s.draw, Drawn::Title(..))).map(|s| s.r).collect::<Vec<_>>()
        };
        st.active = 1;
        let a = paint(&st);
        assert_eq!(a.len(), 2);
        assert!(a[0].w < a[1].w);
        st.active = 2;
        assert_eq!(a, paint(&st));
    }
    #[test]
    fn closing_a_window_moves_the_remaining_titles_with_their_icons() {
        use super::*;
        use crate::ui::tests::{screen, Easel};
        let easel = Easel::new();
        let mut st = State::new(Default::default(), plain());
        st.cfg.bar.several = Several::Apart;
        st.cfg.bar.titles = true;
        st.tasks.push(smooth_core::tasks::Task { id: "notes".into(), windows: vec![1, 2, 3], pinned: true });
        for hwnd in 1..=3 {
            st.wins.push(smooth_platform::wins::Win { hwnd, title: "Same title".into(), aumid: "notes".into(), exe: String::new(), pid: 1, topmost: false, minimized: false, monitor: 1 });
        }
        st.active = 2;
        let paint = |st: &State, w| easel.draw(st, Ctx { apps: 3, monitor: 1, w, ..screen(1080.) }, (720., H), |ui| draw(ui, Island::Apps));
        let pair = |out: &Out, id| {
            let key = format!("notes#{id}");
            let icon = out.sprites.iter().find(|s| s.key == key).unwrap();
            let title = out.sprites.iter().find(|s| s.key == format!("title:{key}")).unwrap();
            assert!(matches!(&title.draw, Drawn::Title(name, on, ..) if name == "Same title" && *on == (id == 2)));
            assert!(!title.magnify && title.badge.is_none() && title.r.x > icon.r.right());
            (icon.r.x, title.r.x)
        };
        let before = paint(&st, 1920.);
        st.tasks[0].windows.remove(0);
        st.wins.remove(0);
        let after = paint(&st, 1920.);
        for id in [2, 3] {
            let (x, t) = pair(&before, id);
            let (nx, nt) = pair(&after, id);
            assert!(x > nx && x - nx == t - nt);
        }
        assert!(!after.sprites.iter().any(|s| s.key == "title:notes#1"));
        assert!(!paint(&st, 210.).sprites.iter().any(|s| matches!(s.draw, Drawn::Title(..))));
    }

    #[test]
    fn the_recycle_bin_stays_when_the_apps_are_many() {
        use super::*;
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let mut st = State::new(Default::default(), plain());
        st.cfg.bar.recycle_bin = true;
        st.tasks = (0..40).map(|i| smooth_core::tasks::Task { id: i.to_string(), ..Default::default() }).collect();
        let mut ctx = Ctx { apps: 0, monitor: 1, w: 900.0, h: 600.0 };
        let all = crate::layout::islands(&st, &sh, &mut ctx, None);
        assert!((4..40).contains(&ctx.apps) && all.iter().all(|(_, r)| r.x >= 0.0 && r.right() <= ctx.w), "{} in {all:?}", ctx.apps);
        let wide = size(&st, &sh, ctx, Island::Apps).0;
        st.cfg.bar.recycle_bin = false;
        assert_eq!(wide - size(&st, &sh, ctx, Island::Apps).0, st.cfg.bar.icon_spacing);
    }

    #[test]
    fn pin_separator_only_takes_space_between_visible_groups() {
        use super::*;
        use smooth_core::tasks::Task;
        let easel = crate::ui::tests::Easel::new();
        let mut st = State::new(Default::default(), plain());
        let task = |id: &str, pinned, windows| Task { id: id.into(), pinned, windows };
        st.tasks = vec![task("open", false, vec![1]), task("closed", true, vec![]), task("both", true, vec![2, 3]), task("recent", false, vec![])];
        let mut ctx = Ctx { apps: 4, monitor: 1, w: 1100., h: 600. };
        let width = |st: &State, ctx| size(st, &easel.gfx.shared, ctx, Island::Apps).0;
        let original = width(&st, ctx);
        st.cfg.bar.separate_pins = true;
        let tasks = st.tasks_on(1);
        assert_eq!(tasks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["closed", "both", "open", "recent"]);
        assert_eq!(width(&st, ctx), original + PIN_GAP);
        assert_eq!(pin_split(&st, &tasks[..2]), None);
        assert_eq!(pin_split(&st, &tasks[2..]), None);
        assert_eq!(pin_split(&st, &tasks), Some(2));
        st.cfg.bar.several = Several::Apart;
        assert_eq!(pin_split(&st, &st.tasks_on(1)), Some(3));
        st.cfg.bar.several = Several::Next;
        for w in (550..1100).step_by(13) {
            ctx.w = w as f32;
            let row = crate::layout::islands(&st, &easel.gfx.shared, &mut ctx, None);
            let r = row.iter().find(|p| p.0 == Island::Apps).unwrap().1;
            assert!(r.x >= 0. && r.right() <= ctx.w);
            let out = easel.draw(&st, ctx, (r.w, r.h), |ui| draw(ui, Island::Apps));
            let buttons = out.spots.iter().filter(|s| matches!(s.act, Act::App(_))).collect::<Vec<_>>();
            assert_eq!(buttons.len(), ctx.apps);
            assert_eq!(out.spots.iter().any(|s| matches!(s.act, Act::Toggle(What::Widget(Island::Apps)))), ctx.apps < tasks.len());
            if ctx.apps >= 3 {
                assert_eq!(buttons[2].r.cx() - buttons[1].r.cx(), st.cfg.bar.icon_spacing + PIN_GAP);
            }
        }
        st.cfg.bar.separate_pins = false;
        assert_eq!(st.apps_on(1), st.tasks);
    }
    #[test]
    fn spacing_moves_sprites_and_hit_targets_together_in_overflow() {
        use super::*;
        let easel = crate::ui::tests::Easel::new();
        let mut st = State::new(Default::default(), plain());
        st.tasks = (0..40).map(|i| smooth_core::tasks::Task { id: i.to_string(), pinned: true, ..Default::default() }).collect();
        let mut ctx = Ctx { apps: 0, monitor: 1, w: 1100., h: 600. };
        for spacing in [Bar::SPACING_MIN, Bar::SPACING_DEFAULT, Bar::SPACING_MAX] {
            st.cfg.bar.icon_spacing = spacing;
            let row = crate::layout::islands(&st, &easel.gfx.shared, &mut ctx, None);
            let r = row.iter().find(|p| p.0 == Island::Apps).unwrap().1;
            assert!(r.x >= 0. && r.right() <= ctx.w);
            let out = easel.draw(&st, ctx, (r.w, r.h), |ui| draw(ui, Island::Apps));
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Toggle(What::Widget(Island::Apps)))));
            let buttons: Vec<_> = out.spots.iter().filter(|s| matches!(s.act, Act::App(_))).collect();
            assert_eq!(buttons.len(), ctx.apps);
            assert!(buttons.len() >= 2);
            for pair in out.spots.windows(2) {
                let seam = pair[0].r.cx() + spacing * 0.5;
                let y = r.h * 0.5;
                assert!(pair[0].hit(seam - 0.25, y));
                assert!(!pair[0].hit(seam, y));
                assert!(pair[1].hit(seam, y));
            }
            for (i, b) in buttons.iter().enumerate() {
                let sprite = out.sprites.iter().find(|s| s.key == i.to_string()).unwrap();
                assert_eq!(sprite.r.w, 26.);
                assert_eq!(sprite.r.cx(), b.r.cx());
                assert_eq!(b.r.cx() - buttons[0].r.cx(), i as f32 * spacing);
            }
        }
    }

    #[test]
    fn temperature_follows_weather_and_balances_respect_seats() {
        use super::*;
        use smooth_core::config::{Seat, Units};
        let mut st = State::new(Default::default(), plain());
        st.cfg.weather.units = Units::Celsius;
        assert_eq!(temperature(&st, 50.0), "50 °C");
        st.cfg.weather.units = Units::Fahrenheit;
        assert_eq!(temperature(&st, 50.0), "122 °F");
        st.accounts = smooth_core::usage::own(r#"[{"name":"First","balance":"¥5.50","windows":[{"used":10}]},{"name":"Second","balance":"$4"},{"name":"Other","windows":[{"used":2}]}]"#, "file", 1);
        st.cfg.ai.detail = Detail::Balance;
        st.cfg.ai.accounts.insert("file#Second".into(), Seat::Hidden);
        assert_eq!(on_bar(&st).map(|(p, w)| (p.balance.as_str(), w.is_none())).collect::<Vec<_>>(), [("¥5.50", true)]);
    }
    #[test]
    fn all_gpu_metrics_omit_unknown_values_and_follow_temperature_units() {
        use super::*;
        let mut st = State::new(Default::default(), plain());
        st.cfg.bar.gpu = GpuShows::All;
        st.stats.gpus = vec![Gpu { load: 0.43, ..Default::default() }];
        assert_eq!(detail(&st, Island::Gpu, 1), percent(0.43));
        st.cfg.weather.units = smooth_core::config::Units::Fahrenheit;
        st.stats.gpus[0] = Gpu { load: 0.43, used: 2 << 30, total: 8 << 30, celsius: Some(50.0), ..Default::default() };
        assert_eq!(detail(&st, Island::Gpu, 1), format!("{} · {} · 122 °F", percent(0.43), bytes(2 << 30)));
    }
    #[test]
    fn tight_meters_preserve_the_full_readout_and_charts() {
        use super::*;
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920., h: 1080. };
        let mut st = State::new(Default::default(), plain());
        st.stats.gpus = vec![Gpu { celsius: Some(50.0), load: 0.53, used: 2 << 30, total: 8 << 30, ..Default::default() }];
        for gpu in GpuShows::ALL {
            st.cfg.bar.gpu = *gpu;
            for i in Island::ALL.iter().copied().filter(|i| i.meter() || *i == Island::Status) {
                st.cfg.bar.meters = Meters::Full;
                let full = size(&st, &sh, ctx, i);
                let expected = (detail(&st, i, 1), curves(&st));
                st.cfg.bar.meters = Meters::Tight;
                let tight = size(&st, &sh, ctx, i);
                assert_eq!(tight.1, full.1);
                assert_eq!((detail(&st, i, 1), curves(&st)), expected);
                if i.meter() {
                    assert!(tight.0 < full.0, "{i:?} {gpu:?}: {tight:?}, {full:?}");
                } else {
                    assert_eq!(tight, full);
                }
            }
        }
    }
    #[test]
    fn full_meters_keep_space_for_changing_digits_and_advance_traffic() {
        use super::*;
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920., h: 1080. };
        let mut st = State::new(Default::default(), plain());
        st.cfg.bar.meters = Meters::Full;
        st.stats.mem_total = 32 << 30;
        let widths = |st: &State| [Island::Memory, Island::Network].map(|i| size(st, &sh, ctx, i).0);
        let idle = widths(&st);
        st.stats.mem_used = 27 << 30;
        st.stats.up = 1.4e6;
        st.stats.down = 9.2e4;
        assert_eq!(widths(&st), idle);
        assert_ne!(curves(&st) & crate::views::topic::TRAFFIC, 0);
        st.cfg.bar.meters = Meters::Compact;
        assert_eq!(curves(&st) & crate::views::topic::TRAFFIC, 0);
    }
    #[test]
    fn less_to_say_takes_less_room() {
        use super::*;
        use smooth_core::config::GpuShows;
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 };
        let mut st = State::new(Default::default(), plain());
        st.stats.gpus = vec![Gpu { celsius: Some(50.0), total: 8 << 30, ..Default::default() }];
        for shows in GpuShows::ALL {
            st.cfg.bar.gpu = *shows;
            for i in Island::ALL.iter().copied().filter(|i| i.meter()) {
                let mut width = |form| {
                    st.cfg.bar.meters = form;
                    size(&st, &sh, ctx, i).0
                };
                let [full, compact, number] = [Meters::Full, Meters::Compact, Meters::Number].map(&mut width);
                assert_eq!(width(Meters::Icons), H);
                assert!(compact < full || *shows == GpuShows::Temperature && i == Island::Gpu, "{i:?} {compact} {full}");
                assert!(number < compact || i == Island::Network, "{i:?} {number} {compact}");
            }
        }
    }

    #[test]
    fn a_magnified_icon_leaves_its_dot_free() {
        use super::*;
        use smooth_core::config::Bar;
        let slot = rect(0.0, 0.0, Bar::SPACING_DEFAULT, H);
        for size in Bar::ICON_SIZE_MIN as u8..=Bar::ICON_SIZE_MAX as u8 {
            for single_magnify in [false, true] {
                let bar = Bar { icon_size: size as f32, magnify: true, single_magnify, growth: Bar::GROWTH_MAX, ..Default::default() };
                let extra = if single_magnify { (single_growth(&bar) - 1.) * bar.icon_size / 2. } else { 0. };
                let (icon, dot) = places(slot, &bar, Edge::Bottom);
                assert!(icon.y >= extra && dot + MARK_HEIGHT <= H - 1.);
                assert!(dot - icon.bottom() - extra >= MARK_GAP - 0.001);
                let (top, mark) = places(slot, &bar, Edge::Top);
                assert!(top.bottom() + extra <= H && mark >= 0.999);
                assert!(top.y - extra - mark - MARK_HEIGHT >= MARK_GAP - 0.001);
                assert!((top.y + icon.bottom() - H).abs() < 0.001);
            }
        }
    }

    #[test]
    fn the_island_says_only_what_it_shows() {
        use super::*;
        let mut st = State::new(Default::default(), plain());
        st.sound.volume = 0.4;
        let says = |st: &State| status(st).join(" · ");
        assert_eq!(says(&st), "Not connected · Volume 40%");
        st.battery = Some(smooth_platform::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(125) });
        assert_eq!(says(&st), "Not connected · Volume 40% · 78%, 2h 5m left");
        (st.battery, st.sound.muted) = (None, true);
        assert_eq!(says(&st), "Not connected · Muted");
        st.net.name = "Lighthouse".into();
        st.cfg.status.show(Symbol::Sound, false);
        assert_eq!((says(&st), opens_quick(&st)), ("Lighthouse".into(), true));
        st.net.issue = Some(smooth_platform::net::AccessIssue::LocalOnly);
        assert_eq!(says(&st), "Lighthouse · No internet");
        st.net.issue = Some(smooth_platform::net::AccessIssue::Constrained);
        assert_eq!(says(&st), "Lighthouse · Limited access");
        assert_eq!(net_glyph(&st), g::OFFLINE);
        st.net.issue = None;
        st.net.flight = true;
        assert_eq!(says(&st), "Airplane mode Lighthouse");
        st.cfg.status.show(Symbol::Network, false);
        st.in_use.microphone = vec!["C:\\Recorder.exe".into()];
        assert_eq!((symbols(&st), opens_quick(&st)), (vec![Symbol::Microphone], false), "a program that listens does not do so for ever");
        assert_eq!(says(&st), "Recorder is listening");
        st.cfg.alerts.do_not_disturb = true;
        assert_eq!(says(&st), "Quiet · Recorder is listening");
        st.cfg.alerts.do_not_disturb = false;
        // With nothing left the time stays, or there would be nothing to point at.
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0 };
        st.cfg.status.date = smooth_core::config::DateShows::Off;
        st.cfg.status.hidden = vec![Symbol::Clock];
        let whole = size(&st, &sh, ctx, Island::Status).0;
        st.cfg.status.hidden = Symbol::ALL.to_vec();
        let time = size(&st, &sh, ctx, Island::Status).0;
        assert!(time > 40.0 && time < whole, "{time} {whole}");
    }
    #[test]
    fn copy_confirmation_opens_history_only_on_the_chosen_non_private_screen() {
        use super::*;
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, ctx, e) = (state(), screen(1080.), Easel::new());
        let now = std::time::Instant::now();
        let until = now + std::time::Duration::from_secs(20);
        st.copy_notice = Some((until, Some(ctx.monitor)));
        assert_ne!(st.pill(ctx.monitor), Pill::Copied);
        st.cfg.feeds.copy_hint = true;
        assert_eq!(st.pill(ctx.monitor), Pill::Copied);
        assert_ne!(st.pill(ctx.monitor + 1), Pill::Copied);
        let out = e.draw(&st, ctx, size(&st, &e.gfx.shared, ctx, Island::Pill), |ui| draw(ui, Island::Pill));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Toggle(What::Clips)) && s.label == tr("Copied") && s.take.is_none()));
        st.displays.push(Display { monitor: ctx.monitor, key: "tv".into(), name: "tv".into(), mirrors: vec![] });
        st.cfg.bar.on_screen("tv", |s| s.private_previews = true);
        assert_ne!(st.pill(ctx.monitor), Pill::Copied);
        st.cfg.bar.on_screen("tv", |s| s.private_previews = false);
        st.shot = Some(Shot { id: 3, until, away: false });
        assert_eq!(st.pill(ctx.monitor), Pill::Shot);
        st.shot = None;
        st.cfg.feeds.clipboard = false;
        assert_ne!(st.pill(ctx.monitor), Pill::Copied);
        st.cfg.feeds.clipboard = true;
        st.copy_notice = Some((now, None));
        assert_ne!(st.pill(ctx.monitor), Pill::Copied);
        st.copy_notice = Some((until, None));
        st.hush();
        assert_ne!(st.pill(ctx.monitor), Pill::Copied);
    }
    #[test]
    fn battery_news_uses_one_surface_and_opens_the_power_panel() {
        use super::*;
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, ctx, e) = (state(), screen(900.), Easel::new());
        let fonts = smooth_compose::Gfx::fonts().unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(6);
        st.battery = Some(smooth_platform::power::Battery { percent: 8, charging: false, plugged: false, saver: false, minutes: None });
        let width = |st: &State| size(st, &fonts, ctx, Island::Status).0;
        let base = width(&st);
        st.battery_news = Some(BatteryNews { change: BatteryChange::Critical, shown: Some((BatterySpot::Status(ctx.monitor), until)) });
        assert!(width(&st) > base);
        assert_ne!(st.pill(ctx.monitor), Pill::Battery);
        st.battery_news.as_mut().unwrap().shown = Some((BatterySpot::Pill(ctx.monitor), until));
        assert_eq!(width(&st), base);
        assert_eq!(st.pill(ctx.monitor), Pill::Battery);
        assert_ne!(st.pill(ctx.monitor + 1), Pill::Battery);
        let out = e.draw(&st, ctx, size(&st, &fonts, ctx, Island::Pill), |ui| draw(ui, Island::Pill));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Toggle(What::Quick(Quick::Power))) && s.label.contains('8')));
    }
    #[test]
    fn charge_limit_and_full_do_not_mean_charging() {
        use super::*;
        let mut b = smooth_platform::power::Battery { percent: 80, charging: false, plugged: true, saver: false, minutes: None };
        assert_eq!(battery_mark(&b), BatteryMark::Plug);
        b.percent = 100;
        assert_eq!(battery_mark(&b), BatteryMark::Plug);
        b.plugged = false;
        assert_eq!(battery_mark(&b), BatteryMark::None);
        b.charging = true;
        b.plugged = true;
        assert_eq!(battery_mark(&b), BatteryMark::Bolt);
    }

    #[test]
    fn a_battery_stands_out_when_something_is_up() {
        use super::*;
        let c = State::new(Default::default(), plain()).pal;
        let look = |percent, charging, plugged, saver| {
            let b = smooth_platform::power::Battery { percent, charging, plugged, saver, minutes: None };
            (battery_glyph(&b), battery_color(&b, &c, c.text))
        };
        assert_eq!(look(48, false, false, false), (g::BATTERY[5], c.text));
        assert_eq!(look(62, true, true, false), (g::CHARGING[6], c.good));
        assert_eq!(look(100, false, true, false), (g::CHARGING[10], c.text), "full and plugged in all day is no news");
        assert_eq!(look(18, false, false, true), (g::SAVER[2], c.warn));
        assert_eq!(look(8, false, false, true), (g::SAVER[1], c.bad), "nearly empty counts for more");
    }
    #[test]
    fn menu_bar_follows_the_active_app_without_replacing_the_dock() {
        use super::*;
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let ctx = screen(900.);
        st.cfg.bar.split = true;
        st.active = 17;
        st.owner.insert(17, "editor".into());
        let dims = size(&st, &easel.gfx.shared, ctx, Island::AppMenu);
        let out = easel.draw(&st, ctx, dims, |ui| draw(ui, Island::AppMenu));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Menu(Menu::Bar)))));
        assert!(out.spots.iter().any(|s| matches!(&s.act, Act::Open(What::Menu(Menu::App(id))) if id == "editor")));
        assert!(!st.cfg.bar.islands().any(|i| i == Island::AppMenu));
    }
    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(super::spaced("482913"), "482 913");
        assert_eq!(super::spaced("1234"), "1234");
        assert_eq!(super::spaced("AB-12-CD"), "AB-12-CD");
    }
}
