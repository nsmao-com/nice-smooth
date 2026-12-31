//! The panels that open above the smaller islands.
use super::bar::*;
use crate::state::*;
use crate::ui::*;
use smooth_compose::{Align, TextStyle};
use smooth_core::config::{Count, DiskShows, Island, Seat, Units};
use smooth_core::date::{Date, DAY};
use smooth_core::feeds::air_level;
use smooth_core::i18n::{capital, plural, span, tr, weekday, weekday_short};
use smooth_core::usage::{history, placed, Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform::media::{Button, Cmd, Player};
use smooth_platform::stats::{By, Disk, DriveHeat, Gpu};
use smooth_platform::wins::Win;

const PAD: f32 = 18.0;
const TOP: usize = 6;
const PROCESS_ROW: f32 = 38.0;
const PROCESS_PAD: f32 = 8.0;
const DISK_ROW: f32 = 92.0;
const DISK_TEMP_ROW: f32 = 22.;
const STORAGE_BUTTON: f32 = 34.0;
const STORAGE_GAP: f32 = 6.0;
const TRANSPORT: f32 = 44.0;
const PAGER: f32 = 36.0;
/// One window among those of an app.
pub const PREVIEW: (f32, f32) = (230.0, 170.0);
const TITLE_ROW: (f32, f32) = (380., 36.);
const TITLE_ICON: f32 = 28.;

#[derive(Clone, Copy)]
struct PreviewSpacing {
    padding: f32,
    gap: f32,
    inset: f32,
}

impl PreviewSpacing {
    fn new(st: &State, closes: bool) -> Self {
        if closes && st.cfg.bar.tight_previews && !st.cfg.bar.preview_list {
            Self { padding: 6., gap: 2., inset: 4. }
        } else {
            Self { padding: 10., gap: 6., inset: 8. }
        }
    }
}

pub(super) fn preview_size(bar: &smooth_core::config::Bar) -> (f32, f32) {
    if bar.preview_list {
        return TITLE_ROW;
    }
    let scale = bar.preview_size as f32 / 100.;
    ((PREVIEW.0 * scale).round(), (PREVIEW.1 * scale).round())
}

pub(crate) fn preview_grid(st: &State, ctx: Ctx, n: usize) -> (usize, f32) {
    let avail = (ctx.w - 48.0).max(120.0);
    let width = preview_size(&st.cfg.bar).0 + PreviewSpacing::new(st, true).gap;
    let cols = if st.cfg.bar.preview_list { 1 } else { n.max(1).min(((avail / width).floor() as usize).clamp(1, 4)) };
    (cols, width.min(avail / cols as f32))
}

/// Keep columns aligned across rows. On paged lists, changing pages must not
/// move the navigation buttons, even when the last window is much narrower.
fn preview_columns(st: &State, ctx: Ctx, list: &[&Win], step: f32, pages: usize) -> Vec<f32> {
    let (cols, max) = preview_grid(st, ctx, list.len());
    if st.cfg.bar.preview_list || pages > 1 || list.is_empty() || st.private_previews(ctx.monitor) {
        return vec![max; cols];
    }
    let mut widths = vec![150.0_f32.min(max); cols];
    let sp = PreviewSpacing::new(st, true);
    let image_h = step - sp.gap - 34. - sp.inset;
    for (i, w) in list.iter().enumerate() {
        let width = st.preview_aspects.get(&w.hwnd).map_or(max, |ratio| (ratio * image_h + 2. * sp.inset + sp.gap).ceil().min(max));
        widths[i % cols] = widths[i % cols].max(width);
    }
    widths
}

/// A crowded preview should never shrink until its title buttons cover another window.
/// Keep the same number of rows on the last page so the navigation stays under the pointer.
fn page_grid(st: &State, ctx: Ctx, n: usize, keys: f32) -> (usize, usize, usize) {
    let (cols, _) = preview_grid(st, ctx, n);
    let sp = PreviewSpacing::new(st, true);
    let available = preview_room(st, ctx) - 2. * sp.padding - keys;
    let rows = n.div_ceil(cols).max(1);
    // Keep the default density but page sooner for larger thumbnails.
    let step = preview_size(&st.cfg.bar).1 + sp.gap;
    let min_row = (step - 64.).max(112.).min(step);
    let per_page = if available >= rows as f32 * min_row { rows } else { (((available - PAGER) / min_row).floor() as usize).max(1) };
    let pages = rows.div_ceil(per_page);
    (st.preview_page.min(pages - 1), pages, per_page * cols)
}

fn preview_room(st: &State, ctx: Ctx) -> f32 {
    if st.more_preview.is_some() {
        let grid = size(st, ctx, &What::Widget(Island::Apps));
        (crate::layout::popover_room(st, ctx) - grid.1 - crate::layout::MORE_GAP - 12.).max(1.)
    } else if st.cfg.bar.split {
        crate::layout::popover_room(st, ctx).max(1.0)
    } else {
        ctx.h - 90.0
    }
}

pub fn preview_range(st: &State, ctx: Ctx, id: &str) -> (usize, usize, usize) {
    preview_range_for(st, ctx, id, st.previews_on(id, ctx.monitor).len())
}

pub(crate) fn preview_range_for(st: &State, ctx: Ctx, id: &str, n: usize) -> (usize, usize, usize) {
    let keys = if preview_player(st, id).is_some() { TRANSPORT } else { 0.0 };
    page_grid(st, ctx, n, keys)
}

const METER_H: f32 = 182.;
fn meter_grid(st: &State, ctx: Ctx) -> (usize, f32) {
    let n = st.visible_islands(ctx.monitor).filter(|i| i.meter()).count().max(1);
    let room = (ctx.w - 32. - 2. * PAD + 10.).max(1.);
    let cols = n.min(((room / 172.).floor() as usize).max(1));
    let rows = n.div_ceil(cols) as f32;
    let available = crate::layout::popover_room(st, ctx).min(ctx.h - 90.) - 30. - 2. * PAD;
    let row_h = (available / rows).floor().clamp(152., METER_H);
    (cols, rows * row_h)
}

fn disk_row_height(d: &Disk) -> f32 {
    DISK_ROW + if d.heat.is_some() { DISK_TEMP_ROW } else { 0. }
}

fn disk_list_height(st: &State) -> f32 {
    st.stats.disks.iter().map(disk_row_height).sum::<f32>().max(DISK_ROW)
}

fn sensor_tip(st: &State, heat: &DriveHeat) -> Option<String> {
    let lines = heat.sensors.iter().filter(|(index, _)| *index != 0).map(|(index, t)| format!("{} #{index}: {}", tr("Temperature"), temperature(st, *t as f32))).collect::<Vec<_>>();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

pub fn size(st: &State, ctx: Ctx, w: &What) -> (f32, f32) {
    size_with(st, None, ctx, w)
}

pub fn size_with(st: &State, sh: Option<&smooth_compose::painter::Shared>, ctx: Ctx, w: &What) -> (f32, f32) {
    let max = ctx.h - 90.0;
    match w {
        What::Processes => (480_f32.min(ctx.w - 32.), (2. * PAD + 112. + 10. * PROCESS_ROW).min(crate::layout::popover_room(st, ctx)).min(max)),
        What::Meters => {
            let (cols, height) = meter_grid(st, ctx);
            let width = (cols as f32 * 210. - 10. + 2. * PAD).min(ctx.w - 32.);
            (width, (height + 30. + 2. * PAD).min(crate::layout::popover_room(st, ctx)).min(max))
        }
        What::Weather => (400.0, WEATHER + forecast(st, max) as f32 * FORECAST),
        What::Windows(id) => {
            let list = st.previews_on(id, ctx.monitor);
            let n = list.len().max(1);
            let (cols, _) = preview_grid(st, ctx, n);
            let keys = if preview_player(st, id).is_some() { TRANSPORT } else { 0.0 };
            let (_, pages, count) = page_grid(st, ctx, n, keys);
            let pager = if pages > 1 { PAGER } else { 0.0 };
            let rows = (count / cols) as f32;
            let sp = PreviewSpacing::new(st, true);
            let chrome = 2. * sp.padding + keys + pager;
            let height = (rows * (preview_size(&st.cfg.bar).1 + sp.gap) + chrome).min(preview_room(st, ctx));
            let widths = preview_columns(st, ctx, &list, (height - chrome) / rows, pages);
            (widths.iter().sum::<f32>() + 2. * sp.padding, height)
        }
        What::Widget(i) => match i {
            Island::Memory | Island::Cpu => {
                let extra = if st.stats.performance.is_some_and(|p| *i == Island::Cpu || p.limit > 0) { 66. } else { 0. };
                (340.0, (PAD * 2.0 + 30.0 + 92.0 + extra + 34.0 + TOP as f32 * PROCESS_ROW).min(max))
            }
            Island::Gpu => (340.0, (PAD * 2.0 + 30.0 + 92.0 + CARD + st.stats.gpus.len().saturating_sub(1) as f32 * LINE + 34.0 + TOP as f32 * PROCESS_ROW).min(max)),
            Island::Network => (366_f32.min(ctx.w - 32.), (2. * PAD + 30. + network_height(st)).min(crate::layout::popover_room(st, ctx)).min(max)),
            Island::Disk => {
                let footer = if st.cfg.bar.storage_button { STORAGE_BUTTON + STORAGE_GAP } else { 0. };
                (360.0_f32.min(ctx.w - 32.), (PAD * 2.0 + 34.0 + disk_list_height(st) + footer).min(max))
            }
            Island::Ai => (404.0, (PAD * 2.0 + 34.0 + if limits_empty(st) { 210.0 } else { plans_height(st, sh) }).min(max)),
            Island::Github => (400.0, 260.0),
            Island::Progress => {
                let rows = st.progress_rows(ctx.monitor).len();
                let height = if rows == 0 { 150. } else { rows as f32 * PROGRESS_ROW };
                (372f32.min(ctx.w - 32.), (PAD * 2. + 30. + height).min(crate::layout::popover_room(st, ctx)).min(max))
            }
            Island::ScreenTime => (350.0, PAD * 2.0 + 40.0 + 60.0 + if st.cfg.bar.screen_session { 0. } else { 126. } + 6.0 * 38.0),
            Island::Notifications | Island::Todos => (440f32.min(ctx.w - 32.), super::home::list_height(st, if *i == Island::Todos { Tab::Todo } else { Tab::Notes }).min(max)),
            Island::Wallpaper => (440.0, 460.0f32.min(max)),
            Island::Tray => super::quick::tray_size(st, ctx),
            Island::Apps => {
                let n = st.tasks_on(ctx.monitor).len().saturating_sub(ctx.apps).max(1);
                // Leave room for at least one row of previews. The grid scrolls
                // rather than moving away from the pointer when a preview opens.
                let cap = (crate::layout::popover_room(st, ctx) - 230.).max(APP_H + 24.).min(max);
                (n.min(APP_COLS) as f32 * APP_W + 24.0, (n.div_ceil(APP_COLS) as f32 * APP_H + 24.0).min(cap))
            }
            _ => (300.0, 200.0),
        },
        _ => (300.0, 200.0),
    }
}

fn title(ui: &mut Ui, a: &mut Rect, s: &str, right: &str) {
    let mut h = a.cut_top(24.0);
    a.cut_top(6.0);
    let w = ui.p.measure(right, 12.5, 400) + 4.0;
    ui.right(right, h.cut_right(w), 12.5, 400, ui.c.dim);
    ui.text(s, h, 15.0, 600, ui.c.text);
}

/// The same with a way to the Task Manager, for those who want to know more.
fn meter_title(ui: &mut Ui, a: &mut Rect, s: &str, right: &str) {
    ui.icon_button(rect(a.right() - 26.0, a.y - 3.0, 30.0, 30.0), g::SPEED, tr("Task Manager"), Act::Url(smooth_platform::util::system("taskmgr.exe")));
    let mut t = rect(a.x, a.y, a.w - 34.0, a.h);
    title(ui, &mut t, s, right);
    *a = rect(a.x, t.y, a.w, t.h);
}

pub(super) fn traffic_chart<const N: usize>(ui: &Ui, r: Rect, width: f32) -> f32 {
    let (st, c) = (ui.st, ui.c);
    let recent = st.traffic.iter().skip(st.traffic.len().saturating_sub(N));
    let peak = recent.clone().flat_map(|t| [t.0, t.1]).fold(64.0 * 1024.0, f32::max);
    for (k, col) in [(0, c.accent), (1, c.good)] {
        let h = samples::<N>(recent.clone().map(|t| if k == 0 { t.0 } else { t.1 } / peak));
        ui.p.chart(r, &h, width, col, k == 0);
    }
    peak
}

fn meter_plot(ui: &Ui, m: Island, r: Rect) {
    let st = ui.st;
    match m {
        Island::Cpu => curve::<60>(ui, r, &st.cpu, 2.0),
        Island::Gpu if meter_gauge(st, m).1.is_some() && !gpu_memory(st) => {
            curve::<60>(ui, r, &st.gpu, 2.0);
        }
        Island::Network => {
            traffic_chart::<60>(ui, r, 2.);
        }
        _ => {
            let (_, load) = meter_gauge(st, m);
            if let Some(v) = load {
                level(ui, r.center(r.w, 7.), v);
            }
        }
    }
}

fn overview(ui: &mut Ui, mut a: Rect) {
    meter_title(ui, &mut a, tr("Meters"), "");
    let (_, height) = meter_grid(ui.st, ui.ctx);
    ui.out.body = Some((a, height));
}

fn overview_body(ui: &mut Ui) {
    let meters = ui.st.visible_islands(ui.ctx.monitor).filter(|m| m.meter()).collect::<Vec<_>>();
    let (cols, height) = meter_grid(ui.st, ui.ctx);
    if meters.is_empty() {
        return;
    }
    let row_h = height / meters.len().div_ceil(cols) as f32;

    let c = ui.c;
    let mut a = ui.p.area();

    for row in meters.chunks(cols) {
        let slots = a.cut_top(row_h).columns(cols, 10.);
        for (&m, slot) in row.iter().zip(slots) {
            let mut r = slot;
            let card = r.cut_top(row_h - 10.);

            let label = super::settings::island_name(m);
            let (value, note) = meter_text(ui.st, m);

            ui.card(card);
            ui.spot(card, label, 16., Act::Open(What::Widget(m)));

            let mut inner = card.inset(14., 16.);

            let mut head = inner.cut_top(18.);
            let arrow = head.cut_right(14.);
            head.cut_right(6.);
            ui.text(label, head, 13., 500, c.dim);
            ui.p.icon(g::RIGHT, arrow, 12., c.dim);

            if m == Island::Disk && ui.st.cfg.bar.disk == DiskShows::Speed {
                inner.cut_top(4.);
                let rd_lbl = inner.cut_top(15.);
                ui.text(tr("Read"), rd_lbl, 11.5, 500, c.accent);
                let rd_val = inner.cut_top(20.);
                ui.text(&value, rd_val, 15.0, 600, c.text);

                let gap = (inner.h - 35.).clamp(4., 8.);
                inner.cut_top(gap);

                let wr_lbl = inner.cut_top(15.);
                ui.text(tr("Write"), wr_lbl, 11.5, 500, c.good);
                let wr_val = inner.cut_top(20.);
                ui.text(&note, wr_val, 15.0, 600, c.text);
                continue;
            }
            inner.cut_top(6.);
            let val_r = inner.cut_top(28.);
            let color = if m == Island::Disk && ui.st.cfg.bar.disk == DiskShows::Temperature { heat_color(ui.st) } else { c.text };
            ui.text(&value, val_r, 22., 600, color);

            inner.cut_top(12.);
            let plot_r = inner.cut_top(44. - (METER_H - row_h));
            meter_plot(ui, m, plot_r);

            inner.cut_top(12.);
            ui.text(&note, inner, 12., 400, c.dim);
        }
    }
}

pub fn draw(ui: &mut Ui, w: &What) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let i = match w {
        What::Processes => return processes(ui, a),
        What::Meters => return overview(ui, a),
        What::Weather => return weather(ui, a),
        What::Windows(id) => return app_windows(ui, id),
        What::Carried(h) => {
            if let Some(w) = st.wins.iter().find(|w| w.hwnd == *h) {
                preview(ui, w, &st.window_label(ui.ctx.monitor, w), ui.p.area(), false, None);
            }
            return;
        }
        What::Widget(Island::Tray) => return super::quick::tray_panel(ui),
        What::Widget(i @ (Island::Notifications | Island::Todos)) => {
            ui.text(super::settings::island_name(*i), a.cut_top(32.), 15., 600, c.text);
            a.cut_top(4.);
            return super::home::list(ui, a, if *i == Island::Todos { Tab::Todo } else { Tab::Notes });
        }
        What::Widget(i) => *i,
        _ => return,
    };
    match i {
        Island::Memory => {
            let s = &st.stats;
            meter_title(ui, &mut a, tr("Memory"), &format!("{} / {}", bytes(s.mem_used), bytes(s.mem_total)));
            big(ui, &mut a, part(s.mem_used, s.mem_total), tr("in use"));
            if let Some(info) = s.performance.filter(|p| p.limit > 0 && a.h >= 160.) {
                let card = a.cut_top(56.);
                a.cut_top(10.);
                ui.card(card);
                let mut inner = card.inset(12., 10.);
                let row = inner.cut_top(18.);
                let summary = format!("{} / {}", bytes(info.committed), bytes(info.limit));
                ui.text(tr("Committed"), row, 12., 500, c.dim);
                ui.right(&summary, row, 12., 600, c.text);
                inner.cut_top(8.);
                level(ui, inner.cut_top(8.), part(info.committed, info.limit));
            }
            top(ui, a, By::Memory);
        }
        Island::Cpu => {
            let up = if st.stats.uptime > 0 { tr("Up for {}").replace("{}", &span(st.stats.uptime)) } else { String::new() };
            meter_title(ui, &mut a, tr("Processor"), &up);
            lately(ui, &mut a, st.stats.cpu, &st.cpu);
            if let Some(info) = st.stats.performance.filter(|_| a.h >= 160.) {
                let card = a.cut_top(56.);
                a.cut_top(10.);
                ui.card(card);
                let items = [(tr("Processes"), info.processes), (tr("Threads"), info.threads), (tr("Handles"), info.handles)];
                for (mut col, (label, val)) in card.inset(12., 8.).columns(3, 8.).into_iter().zip(items) {
                    ui.center(label, col.cut_top(18.), 12., 500, c.dim);
                    ui.center(&val.to_string(), col, 14., 600, c.text);
                }
            }
            top(ui, a, By::Cpu);
        }
        Island::Gpu => {
            meter_title(ui, &mut a, tr("Graphics card"), "");
            let Some((g, others)) = st.stats.gpus.split_first() else {
                return ui.empty(a, g::INFO, tr("No graphics card found"), "");
            };
            lately(ui, &mut a, g.load, &st.gpu);
            let r = a.cut_top(CARD);
            card(ui, rect(r.x, r.y - 4.0, r.w, r.h - 4.0), g);
            for g in others {
                let mut r = a.cut_top(LINE);
                ui.right(&percent(g.load), r.cut_right(48.0).offset(-14.0, 0.0), 12.0, 600, c.dim);
                ui.text(&g.name, r.inset(14.0, 0.0), 12.0, 400, c.dim);
            }
            top(ui, a, By::Gpu);
        }
        Island::Network => {
            let bar = &st.cfg.bar;
            let name = if bar.adapter.is_empty() { &st.net.name } else { &st.stats.adapter };
            meter_title(ui, &mut a, tr("Network"), if name.is_empty() { tr("Not connected") } else { name });
            ui.out.body = Some((a, network_height(st)));
        }
        Island::Disk => {
            meter_title(ui, &mut a, tr("Disks"), "");
            a.cut_top(4.0);
            if st.cfg.bar.storage_button {
                let button = a.cut_bottom(STORAGE_BUTTON);
                a.cut_bottom(STORAGE_GAP);
                ui.button(button, None, tr("Free up space"), Kind::Normal, Act::Url("ms-settings:storagesense".into()));
            }
            if a.h > 0. && !st.stats.disks.is_empty() {
                ui.out.body = Some((a, disk_list_height(st)));
            }
        }
        Island::Ai => limits(ui, a),
        Island::Github => github(ui, a),
        Island::Progress => {
            let rows = st.progress_rows(ui.ctx.monitor);
            title(ui, &mut a, tr("Task progress"), &rows.len().to_string());
            if rows.is_empty() {
                ui.empty(a, g::DOWNLOAD, tr("Nothing here yet"), "");
            } else {
                ui.out.body = Some((a, rows.len() as f32 * PROGRESS_ROW));
            }
        }
        Island::ScreenTime => screen(ui, a),
        Island::Wallpaper => wallpaper(ui, a),
        Island::Apps => {
            let n = st.tasks_on(ui.ctx.monitor).len().saturating_sub(ui.ctx.apps);
            ui.out.body = Some((ui.p.area().inset(12.0, 12.0), n.div_ceil(APP_COLS) as f32 * APP_H));
        }
        _ => {}
    }
}

/// The apps there was no room for on the bar.
const APP_W: f32 = 42.0;
const APP_H: f32 = 40.0;
const APP_COLS: usize = 5;

fn more_apps(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let tasks = st.tasks_on(ui.ctx.monitor);
    let mut a = ui.p.area();
    let isz = st.cfg.bar.icon_size;
    for row in tasks[ui.ctx.apps.min(tasks.len())..].chunks(APP_COLS) {
        let mut line = a.cut_top(APP_H);
        for t in row {
            let r = line.cut_left(APP_W).inset(2.0, 2.0);
            let AppButton { name, act, menu, .. } = button(st, t, ui.ctx.monitor);
            let active = t.windows.contains(&st.active);
            let alert = st.alert(t);
            if active {
                ui.chosen(r, 9.0, 0.18);
            } else if alert {
                ui.p.fill(r, 9.0, c.warn.alpha(0.14));
            }
            let spot = ui.spot(r, &name, 9.0, act);
            spot.alt = menu;
            spot.tip = Some(name);
            let icon = rect(r.cx() - isz * 0.5, r.cy() - isz * 0.5 - 1.5, isz, isz);
            ui.picture(&IconRef::Task(t.clone()), icon);
            if let Some(b) = st.badge(t) {
                // The body clips exactly at the first row and the last column.
                let mut badge = b.place(icon);
                badge.x = badge.x.min(r.right() - badge.w);
                badge.y = badge.y.max(r.y - 1.);
                b.draw(ui.p, badge);
            }
            if !t.windows.is_empty() {
                let (w, col) = if alert {
                    (10.0, c.warn)
                } else if active {
                    (12.0, c.accent)
                } else {
                    (5.0, c.faint)
                };
                ui.p.fill(rect(r.cx() - w * 0.5, r.bottom() - 3.0, w, 2.5), 1.25, col);
            }
        }
    }
}

/// The place of the graphics card that is shown.
const CARD: f32 = 84.0;
fn card(ui: &mut Ui, r: Rect, g: &Gpu) {
    let c = ui.c;
    ui.card(r);
    let mut q = r.inset(14.0, 10.0);
    let mut t = q.cut_top(20.0);
    if let Some(v) = g.celsius {
        ui.right(&temperature(ui.st, v), t.cut_right(60.0), 13.0, 600, c.text);
    }
    ui.text(&g.name, t, 13.0, 600, c.text);
    t = q.cut_top(20.0);
    ui.right(&format!("{} / {}", bytes(g.used), bytes(g.total)), t.cut_right(150.0), 12.0, 400, c.dim);
    ui.text(tr("Video memory"), t, 12.0, 400, c.dim);
    level(ui, rect(q.x, q.y + 5.0, q.w, 7.0), part(g.used, g.total));
}
fn level(ui: &Ui, r: Rect, v: f32) {
    ui.p.fill(r, r.h / 2.0, ui.c.track);
    ui.p.fill(rect(r.x, r.y, (r.w * v.min(1.0)).max(r.h), r.h), r.h / 2.0, load_color(&ui.c, v));
}
/// A load now, and how it was in the last minute.
fn lately(ui: &mut Ui, a: &mut Rect, load: f32, loads: &std::collections::VecDeque<f32>) {
    let mut r = a.cut_top(80.0);
    a.cut_top(12.0);
    ui.card(r);
    r = r.inset(14.0, 12.0);
    ui.text(&percent(load), r.cut_left(86.0), 26.0, 600, ui.c.text);
    curve::<60>(ui, r, loads, 2.0);
}
fn big(ui: &mut Ui, a: &mut Rect, v: f32, what: &str) {
    let c = ui.c;
    let r = a.cut_top(80.0);
    a.cut_top(12.0);
    ui.card(r);
    let mut q = r.inset(16.0, 0.0);
    let ring = q.cut_left(56.0);
    ui.p.ring(ring.cx(), ring.cy(), 24.0, 6.0, v, load_color(&c, v), c.track);
    q.cut_left(16.0);
    ui.text(&percent(v), rect(q.x, q.cy() - 25.0, q.w, 32.0), 26.0, 600, c.text);
    ui.text(what, rect(q.x, q.cy() + 7.0, q.w, 18.0), 12.5, 400, c.dim);
}

/// Small loads with a digit after the point, or everything would be 0%.
fn share(v: f32) -> String {
    let p = v * 100.0;
    smooth_core::i18n::percent(if p < 9.95 { tenths(p as f64) } else { format!("{p:.0}") })
}
fn process_columns(mut r: Rect) -> (Rect, Rect, Rect) {
    let mem = r.cut_right(86.);
    r.cut_right(8.);
    let cpu = r.cut_right(64.);
    r.cut_right(8.);
    (r, cpu, mem)
}

fn processes(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let pl = &st.process_list;
    let count = st.top.iter().filter(|p| !pl.apps_only || p.window).count();
    let mut top = a.cut_top(30.);
    let manager = top.cut_right(28.).center(28., 28.);
    top.cut_right(4.);
    let pause = top.cut_right(28.).center(28., 28.);
    top.cut_right(8.);
    ui.text(&format!("{} ({count})", tr("Processes")), top, 15., 600, c.text);
    let (glyph, label) = if pl.paused { (g::PLAY, tr("Resume updates")) } else { (g::PAUSE, tr("Pause updates")) };
    ui.icon_button(pause, glyph, label, Act::PauseProcesses);
    ui.icon_button(manager, g::SPEED, tr("Task Manager"), Act::Url(smooth_platform::util::system("taskmgr.exe")));
    a.cut_top(8.);
    ui.segments(a.cut_top(32.), &[(tr("All").into(), !pl.apps_only, Act::ProcessFilter(false)), (tr("Open apps").into(), pl.apps_only, Act::ProcessFilter(true))]);
    a.cut_top(8.);
    let (name, cpu, mem) = process_columns(a.cut_top(28.).inset(8., 0.));
    for (r, label, kind) in [(name, tr("Programs"), ProcessSort::Name), (cpu, "CPU", ProcessSort::Cpu), (mem, tr("Memory"), ProcessSort::Memory)] {
        let active = kind == pl.sort;
        let ink = if active { c.accent } else { c.dim };
        let arrow = if kind == ProcessSort::Name { "↑" } else { "↓" };
        let text = if active { format!("{label} {arrow}") } else { label.to_string() };
        ui.spot(r, label, 6., Act::SortProcesses(kind));
        if kind == ProcessSort::Name {
            ui.text(&text, r, 12.5, 600, ink);
        } else {
            ui.right(&text, r, 12.5, 600, ink);
        }
    }
    a.cut_top(6.);
    if count > 0 && a.h > 0. {
        ui.out.body = Some((a, count as f32 * PROCESS_ROW));
    } else if pl.apps_only {
        ui.text(tr("No windows"), a.cut_top(PROCESS_ROW).inset(8., 0.), 13., 400, c.dim);
    }
}

fn process_body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for p in st.process_rows() {
        let row = a.cut_top(PROCESS_ROW);
        let name = st.app_name(&p.exe);
        let (cpu_s, mem_s) = (share(p.cpu), bytes(p.memory));
        if let Some((primary, secondary)) = super::menu::program(p) {
            let s = ui.spot(row, &name, 8., primary);
            s.alt = secondary;
            s.detail = format!("{cpu_s} · {mem_s}");
            s.tip = Some(p.exe.clone());
        }
        if !ui.p.sees(row) {
            continue;
        }
        let (mut inner, cpu, mem) = process_columns(row.inset(8., 0.));
        ui.picture(&IconRef::App(p.exe.clone()), inner.cut_left(22.).center(20., 20.));
        inner.cut_left(8.);
        ui.text(&name, inner, 13., 400, c.text);
        let ink = |sort| if st.process_list.sort == sort { c.text } else { c.dim };
        ui.right(&cpu_s, cpu, 12.5, 500, ink(ProcessSort::Cpu));
        ui.right(&mem_s, mem, 12.5, 500, ink(ProcessSort::Memory));
    }
}

fn top(ui: &mut Ui, mut a: Rect, by: By) {
    let (st, c) = (ui.st, ui.c);
    let head = match by {
        By::Memory => tr("Takes the most memory"),
        By::Cpu => tr("Works the hardest"),
        By::Gpu => tr("Uses it the most"),
    };
    ui.text(head, a.cut_top(28.0), 12.5, 600, c.dim);
    a.cut_top(6.0);
    if by == By::Memory {
        if !st.top.is_empty() && a.h > 0. {
            ui.out.body = Some((a.inset(-PROCESS_PAD, 0.), st.top.len() as f32 * PROCESS_ROW));
        }
    } else {
        process_rows(ui, a, by, TOP.min((a.h / PROCESS_ROW) as usize));
    }
}

fn process_rows(ui: &mut Ui, mut a: Rect, by: By, limit: usize) {
    let (st, c) = (ui.st, ui.c);
    for p in st.top.iter().take(limit) {
        let mut r = a.cut_top(PROCESS_ROW);
        let name = st.app_name(&p.exe);
        let act = super::menu::program(p);
        ui.picture(&IconRef::App(p.exe.clone()), r.cut_left(26.0).center(24.0, 24.0));
        let all = rect(a.x - PROCESS_PAD, r.y, a.w + 2. * PROCESS_PAD, r.h);
        r.cut_left(10.0);
        let says = match by {
            By::Memory => bytes(p.memory),
            By::Cpu => share(p.cpu),
            By::Gpu => share(p.gpu),
        };
        if let Some((primary, secondary)) = act {
            let s = ui.spot(all, &name, 11.0, primary);
            (s.alt, s.detail) = (secondary, says.clone());
        }
        ui.right(&says, r.cut_right(74.0), 12.5, 600, c.text);
        ui.text(&name, r, 13.0, 400, c.text);
    }
}

/// All but the days, and one of them.
const WEATHER: f32 = PAD * 2.0 + 64.0 + 8.0 + 46.0 + 10.0 + 92.0 + 10.0;
const FORECAST: f32 = 27.0;
fn forecast(st: &State, max: f32) -> usize {
    st.weather.as_ref().map_or(0, |w| w.days.len()).min(((max - WEATHER) / FORECAST) as usize)
}

fn weather(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(w) = &st.weather else { return };
    let town = st.cfg.weather.town.as_ref().map_or("", |t| t.name.as_str());
    let mut h = a.cut_top(64.0);
    sky_icon(ui, h.cut_left(60.0), 48.0, w.sky, w.day);
    h.cut_left(8.0);
    ui.text(&degrees(st, w.temp), h.cut_left(84.0), 38.0, 600, c.text);
    ui.right(town, rect(h.x, h.y + 10.0, h.w, 22.0), 15.0, 600, c.text);
    ui.right(sky_name(w.sky), rect(h.x, h.y + 32.0, h.w, 18.0), 12.5, 400, c.dim);
    a.cut_top(8.0);
    let fahrenheit = st.cfg.weather.units == Units::Fahrenheit;
    let mut facts = vec![
        (tr("Feels like"), degrees(st, w.feels), c.dim),
        (tr("Wind"), format!("{:.0} {}", w.wind, tr("km/h")), c.dim),
        (tr("Humidity"), smooth_core::i18n::percent(w.humidity.round()), c.dim),
        (tr("UV index"), w.days.first().and_then(|d| d.uv).map_or("–".into(), |v| format!("{v:.0}")), c.dim),
    ];
    facts.extend(w.sun().map(|(rises, at)| (if rises { tr("Sunrise") } else { tr("Sunset") }, st.clock(at), c.dim)));
    if let Some(v) = w.air.map(|v| v[fahrenheit as usize]) {
        let (word, col) = [(tr("good"), c.dim), (tr("moderate"), c.dim), (tr("poor"), c.warn), (tr("very poor"), c.warn)][air_level(v, fahrenheit)];
        facts.push((tr("Air"), format!("{v:.0} {word}"), col));
    }
    // The longest of each column decides how wide it is.
    let wide = |ui: &Ui, n: usize| facts.iter().skip(n).step_by(3).map(|(l, v, _)| ui.p.measure(l, 12.0, 400) + 5.0 + ui.p.measure(v, 12.0, 600)).fold(0.0, f32::max).ceil() + 1.0;
    let cols = [0, 1, 2].map(|n| wide(ui, n));
    let gap = ((a.w - cols.iter().sum::<f32>()) / 2.0).clamp(6.0, 40.0);
    for row in facts.chunks(3) {
        let mut line = a.cut_top(23.0);
        for ((l, v, col), w) in row.iter().zip(cols) {
            let mut r = line.cut_left(w);
            line.cut_left(gap);
            let lw = ui.p.measure(l, 12.0, 400) + 5.0;
            ui.text(l, r.cut_left(lw), 12.0, 400, c.faint);
            ui.text(v, r, 12.0, 600, *col);
        }
    }
    a.cut_top(10.0);
    let hours = a.cut_top(92.0);
    ui.card(hours);
    // `10:00 p. m.` is wider than a column.
    let size = 10.8 * ((hours.w - 16.0) / 7.0 / (ui.p.measure(&st.clock(22 * 60), 10.8, 400) + 5.0)).min(1.0);
    let chance = |rain: f32| if rain >= 10.0 { smooth_core::i18n::percent(rain.round()) } else { String::new() };
    for (r, h) in hours.inset(8.0, 8.0).columns(7, 0.0).into_iter().zip(w.hours(st.forecast)) {
        ui.center(&st.clock(h.hour as i64 * 60), rect(r.x, r.y, r.w, 16.0), size, 400, c.faint);
        sky_icon(ui, rect(r.x, r.y + 18.0, r.w, 24.0), 22.0, h.sky, h.light);
        ui.center(&degrees(st, h.temp), rect(r.x, r.y + 43.0, r.w, 18.0), 13.0, 600, c.text);
        ui.center(&chance(h.rain), rect(r.x, r.y + 61.0, r.w, 14.0), 10.5, 400, c.accent);
    }
    a.cut_top(10.0);
    let shown = &w.days[..((a.h / FORECAST + 0.5) as usize).min(w.days.len())];
    let (lo, hi) = shown.iter().fold((f32::MAX, f32::MIN), |m, d| (m.0.min(d.low), m.1.max(d.high)));
    for (n, d) in shown.iter().enumerate() {
        let mut r = a.cut_top(FORECAST);
        let name = if n == 0 { tr("Today").to_string() } else { capital(weekday(d.date.weekday())) };
        let row = rect(r.x - 8.0, r.y + 1.0, r.w + 16.0, r.h - 2.0);
        if n == st.forecast {
            ui.plate(row, 9.0, c.card);
        }
        ui.spot(row, &name, 9.0, Act::Forecast(n)).role = Role::Radio(n == st.forecast);
        ui.text(&name, r.cut_left(106.0), 13.0, 400, c.text);
        sky_icon(ui, r.cut_left(28.0), 19.0, d.sky, true);
        ui.right(&chance(d.rain), r.cut_left(36.0), 11.5, 400, c.accent);
        ui.right(&degrees(st, d.low), r.cut_left(36.0), 12.5, 400, c.dim);
        ui.right(&degrees(st, d.high), r.cut_right(36.0), 12.5, 600, c.text);
        let b = rect(r.x + 10.0, r.cy() - 2.5, r.w - 14.0, 5.0);
        let k = (hi - lo).max(1.0);
        ui.p.fill(b, 2.5, c.track);
        ui.p.fill_gradient(rect(b.x + b.w * (d.low - lo) / k, b.y, (b.w * (d.high - d.low) / k).max(5.0), 5.0), 2.5, &[(0.0, c.accent), (1.0, c.warn)], true);
    }
}
pub fn sky_name(s: smooth_core::feeds::Sky) -> &'static str {
    use smooth_core::feeds::Sky::*;
    match s {
        Clear => tr("Clear"),
        Partly => tr("Partly cloudy"),
        Cloudy => tr("Cloudy"),
        Fog => tr("Fog"),
        Rain => tr("Rain"),
        Snow => tr("Snow"),
        Storm => tr("Storm"),
    }
}

/// What a limit is on, in words.
pub fn window_name(w: &Window) -> String {
    match w.length / DAY {
        _ if !w.label.is_empty() => &w.label,
        _ if w.length == 0 => tr("Limit"),
        0 | 1 => tr("Session"),
        2..=10 => tr("Week"),
        _ => tr("Month"),
    }
    .to_string()
}
/// The accounts of the panel.
fn plans(st: &State) -> impl Iterator<Item = &Plan> {
    placed(&st.cfg.ai, &st.accounts).filter(|x| x.1 != Seat::Hidden).map(|x| x.0)
}
const GAP: f32 = 10.0;
const HEAD: f32 = 30.0;
const LIMIT: f32 = 44.0;
const LINE: f32 = 20.0;
/// The worst that is about to happen to an account.
fn trouble(p: &Plan, now: i64) -> Option<String> {
    let soon = p.windows.iter().filter(|w| w.used < 99.5).filter_map(|w| Some((w.runs_out(now)?, w)));
    soon.min_by_key(|s| s.0).map(|(s, w)| format!("{}: {}", window_name(w), tr("at this pace runs out in {}").replace("{}", &span(s))))
}
const TREND: f32 = 96.;
fn plan_height(st: &State, p: &Plan, now: i64) -> f32 {
    let lines = trouble(p, now).is_some() as u8 + (p.spare > 0) as u8 + !p.balance.is_empty() as u8 + (st.last_provider.as_ref() == Some(&p.id)) as u8;
    let expanded = st.trend.is_some_and(|(key, _)| p.windows.iter().chain(&p.extras).enumerate().any(|(i, w)| p.available(w, now) && history::key(p, w, i) == key));
    26.0 + HEAD + (p.windows.len() + p.extras.len()) as f32 * LIMIT + lines as f32 * LINE + if expanded { TREND } else { 0. }
}
enum PlanRow<'a> {
    Sessions(&'a str, usize, bool),
    Session(&'a smooth_core::agents::Session),
    Suggest(String),
    Group(&'a str, usize, bool),
    Account(&'a Plan, Vec<(Date, Option<f64>)>),
}
// Measuring and painting use the same visible rows, even for a collapsed group.
fn session_height(sh: Option<&smooth_compose::painter::Shared>, width: f32, message: &str) -> f32 {
    if message.trim().is_empty() {
        return 62.;
    }
    let text_w = (width - 94.).max(1.);
    let text_h =
        sh.map_or_else(|| message.lines().map(|line| (line.chars().count() as f32 / 42.).ceil().max(1.)).sum::<f32>() * 15., |shared| shared.measure(message, 12., 400, Some(text_w)).1.ceil());
    (62. + text_h + 10.).min(220.)
}

fn plan_rows<'a>(st: &'a State, sh: Option<&smooth_compose::painter::Shared>) -> Vec<(f32, PlanRow<'a>)> {
    let now = utc(st);
    let mut groups: Vec<(&str, Vec<&Plan>)> = vec![];
    for p in plans(st) {
        if let Some((_, list)) = groups.iter_mut().find(|(name, _)| *name == p.maker) {
            list.push(p);
        } else {
            groups.push((&p.maker, vec![p]));
        }
    }
    let mut rows = vec![];
    let count = st.sessions.list().count();
    if count > 0 {
        let name = tr("Local AI sessions");
        let open = !st.folded.contains(name);
        rows.push((34., PlanRow::Sessions(name, count, open)));
        if open {
            rows.extend(st.sessions.entries().map(|s| (session_height(sh, 404., &s.event.message), PlanRow::Session(s))));
        }
    }
    for (name, list) in groups {
        let multi = list.len() > 1 && !name.is_empty();
        if name == "Magpie" && multi {
            let recent = list
                .iter()
                .filter(|p| p.id.starts_with("magpie:") && (0..3600).contains(&(now.saturating_sub(p.seen))))
                .filter_map(|p| Some((*p, p.main(smooth_core::config::Number::Fullest, now)?.used)));
            if recent.clone().any(|(p, n)| st.last_provider.as_ref() == Some(&p.id) && n >= 90.) {
                if let Some((p, n)) = recent.filter(|(_, n)| *n < 90.).min_by(|a, b| a.1.total_cmp(&b.1)) {
                    rows.push((24., PlanRow::Suggest(format!("{}: {} · {}", tr("Recommended"), p.name, limit(&st.cfg.ai, n)))));
                }
            }
        }
        if multi {
            let open = !st.folded.contains(name);
            rows.push((34., PlanRow::Group(name, list.len(), open)));
            if !open {
                continue;
            }
        }
        for p in list {
            let days = p.daily.recent(st.today());
            let extra = if days.is_empty() { 0. } else { 92. };
            rows.push((plan_height(st, p, now) + extra, PlanRow::Account(p, days)));
        }
    }
    rows
}
fn plans_height(st: &State, sh: Option<&smooth_compose::painter::Shared>) -> f32 {
    plan_rows(st, sh).iter().enumerate().map(|(i, (h, _))| h + if i == 0 { 0. } else { GAP }).sum()
}

fn limits_empty(st: &State) -> bool {
    st.sessions.list().next().is_none() && plans(st).next().is_none()
}

fn limits(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let gear = rect(a.right() - 26.0, a.y - 3.0, 30.0, 30.0);
    let refresh = rect(gear.x - 30.0, gear.y, 30.0, 30.0);
    let link = rect(refresh.x - 30.0, gear.y, 30.0, 30.0);
    let busy = st.limits_busy();
    let edge = if st.cfg.ai.magpie { link.x } else { refresh.x };
    let what = if busy {
        tr("Refreshing…")
    } else if st.cfg.ai.count == Count::Left {
        tr("what is left")
    } else {
        tr("what is used")
    };
    let w = ui.p.measure(tr("AI limits"), 15.0, 600) + 9.0;
    ui.text(what, rect(a.x + w, a.y + 1.0, (edge - a.x - w - 4.0).max(0.0), 24.0), 12.5, 400, ui.c.faint);
    title(ui, &mut a, tr("AI limits"), "");
    if st.cfg.ai.magpie {
        ui.icon_button(link, g::LINK, tr("Magpie panel"), Act::MagpiePanel);
    }
    if busy {
        ui.icon_button(refresh, g::CLOCK, tr("Refreshing…"), Act::None);
    } else {
        ui.icon_button(refresh, g::REFRESH, tr("Refresh"), Act::RefreshLimits);
    }
    ui.icon_button(gear, g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Ai)));
    a.cut_top(4.0);
    if limits_empty(st) {
        let foot = a.cut_bottom(36.0);
        ui.empty(a, g::BOLT, tr("No numbers yet"), tr("Choose where they should come from"));
        ui.button(foot, None, tr("Choose sources"), Kind::Normal, Act::Open(What::Settings(Page::Ai)));
        return;
    }
    ui.out.body = Some((a, plans_height(st, Some(ui.p.shared()))));
}
/// Reuse the installed app's icon, or a compact initial for a custom provider.
pub(super) fn provider_icon(ui: &mut Ui, maker: &str, icon: Rect) {
    let apps = &ui.st.apps;
    let app = apps.iter().find(|a| a.name.eq_ignore_ascii_case(maker)).or_else(|| apps.iter().find(|a| !maker.is_empty() && a.name.get(..maker.len()).is_some_and(|s| s.eq_ignore_ascii_case(maker))));
    if let Some(a) = app {
        ui.picture(&IconRef::App(a.id.clone()), icon);
    } else {
        letter(ui.p, &ui.c, maker, icon);
    }
}

fn session_row(ui: &mut Ui, r: Rect, session: &smooth_core::agents::Session) {
    use smooth_core::agents::Phase;
    let e = &session.event;
    let id = session.id;
    ui.card(r);
    provider_icon(ui, &e.agent, rect(r.x + 14., r.cy() - 14., 28., 28.));
    let mut hit = r;
    let has_copy = !e.message.is_empty();
    if session.unread || has_copy {
        hit.cut_right(6.);
    }
    let check_btn = session.unread.then(|| hit.cut_right(32.).center(28., 28.));
    let copy_btn = has_copy.then(|| hit.cut_right(32.).center(28., 28.));
    if let Some(btn) = copy_btn {
        ui.icon_button(btn, g::COPY, tr("Copy message"), Act::CopySession(id));
    }
    if let Some(btn) = check_btn {
        ui.icon_button(btn, g::CHECK, tr("Mark as read"), Act::ReadSession(id));
    }
    let can_open = ui.st.session_target(e).is_some();
    if can_open {
        ui.p.icon(g::RIGHT, rect(hit.right() - 28., hit.cy() - 7., 14., 14.), 14., ui.c.dim);
    }
    let x = hit.x + 54.;
    let width = (hit.right() - x - if can_open { 36. } else { 14. }).max(0.);
    let heading = e.heading();
    let status = super::bar::doing(e.status);
    let color = match e.status {
        Phase::Working => ui.c.accent,
        Phase::Approval | Phase::Question => ui.c.warn,
        Phase::Done => ui.c.good,
        Phase::Failed => ui.c.bad,
        Phase::Idle => ui.c.dim,
    };
    ui.text(&heading, rect(x, r.y + 11., width, 20.), 13.5, 600, ui.c.text);
    ui.p.fill(rect(x, r.y + 39., 6., 6.), 3., color);
    ui.text(status, rect(x + 12., r.y + 33., (width - 12.).max(0.), 18.), 12., 400, ui.c.dim);
    if !e.message.trim().is_empty() {
        ui.p.text(&e.message, rect(x + 12., r.y + 51., (width - 12.).max(0.), (r.h - 56.).max(1.)), TextStyle { size: 12., weight: 400, align: Align::Left, color: ui.c.dim, wrap: true });
    }
    let label = if e.message.is_empty() { format!("{heading} · {status}") } else { format!("{heading} · {status} · {}", e.message) };
    let act = if can_open { Act::LocalSession(id) } else { Act::None };
    let spot = ui.spot(hit, &label, 12., act);
    spot.tip = Some(label);
    if !can_open {
        spot.glow = None;
    }
}

fn plan(ui: &mut Ui, r: Rect, p: &Plan, days: &[(Date, Option<f64>)]) {
    let (st, c, now) = (ui.st, ui.c, utc(ui.st));
    ui.card(r);
    let mut q = r.inset(15.0, 13.0);
    let mut h = q.cut_top(HEAD).inset(0.0, 1.0);
    h.h = 22.0;
    if let Some(target) = st.cfg.ai.open.get(&p.id) {
        let head = h;
        ui.p.icon(g::LINK, h.cut_right(22.).center(18., 18.), 13., c.accent);
        let link = ui.spot(head, tr("Open link"), 6., Act::OpenLimit(p.id.clone()));
        link.detail.clone_from(&p.name);
        link.tip = Some(target.split(['?', '#']).next().unwrap_or_default().into());
    }
    provider_icon(ui, &p.maker, h.cut_left(22.0));
    h.cut_left(9.0);
    if now - p.seen > 1800 {
        let old = tr("Last seen {} ago").replace("{}", &span(now - p.seen));
        let w = ui.p.measure(&old, 11.5, 400) + 4.0;
        ui.right(&old, h.cut_right(w), 11.5, 400, c.faint);
    }
    let w = ui.p.measure(&p.name, 14.0, 600).min(h.w) + 7.0;
    ui.text(&p.name, h.cut_left(w), 14.0, 600, c.text);
    if p.name != p.maker {
        ui.text(&p.maker, h, 12.0, 400, c.faint);
    }
    if st.last_provider.as_ref() == Some(&p.id) {
        ui.text(tr("Last served"), q.cut_top(LINE), 13.0, 400, c.accent);
    }
    if !p.balance.is_empty() {
        let mut line = q.cut_top(LINE);
        ui.right(&p.balance, line.cut_right(150.0), 13.0, 600, c.text);
        ui.text(tr("Balance"), line, 13.0, 400, c.dim);
    }
    for (index, w) in p.windows.iter().chain(&p.extras).enumerate() {
        let mut l = q.cut_top(LIMIT);
        if !p.available(w, now) {
            ui.text(tr("No numbers yet"), l, 13.0, 400, c.faint);
            continue;
        }
        let key = history::key(p, w, index);
        let open = st.trend.is_some_and(|(selected, _)| selected == key);
        let zoom = st.trend == Some((key, true));
        let w = w.current(now);
        let name = window_name(&w);
        let spot = ui.spot(l, &format!("{} · {name}", p.name), 6., Act::Trend(key, zoom));
        spot.detail = limit(&st.cfg.ai, w.used);
        spot.role = Role::Toggle(open);
        let v = w.used / 100.0;
        let shown = st.cfg.ai.shown(v);
        let mut t = l.cut_top(20.0);
        let label = smooth_core::i18n::percent(st.cfg.ai.limit_number(w.used));
        let width = (ui.p.measure(&label, 13.0, 600) + 6.0).max(42.0);
        ui.right(&label, t.cut_right(width), 13.0, 600, if v > 0.8 { load_color(&c, v) } else { c.text });
        let left = w.resets_at - now;
        let when = match left {
            _ if w.resets_at == 0 => String::new(),
            1.. => tr("resets in {}").replace("{}", &span(left)),
            _ => tr("just reset").into(),
        };
        let long = ui.p.measure(&when, 12.0, 400) + 6.0;
        ui.right(&when, t.cut_right(long), 12.0, 400, c.faint);
        ui.p.icon(if open { g::UP } else { g::DOWN }, t.cut_left(14.), 9., c.dim);
        ui.text(&name, t, 12.5, 500, c.text);
        let bar = rect(l.x, l.y + 5.0, l.w, 7.0);
        ui.p.fill(bar, 3.5, load_track(&c, v));
        if shown > 0.0 {
            ui.p.fill(rect(bar.x, bar.y, (bar.w * shown.min(1.0)).max(7.0), 7.0), 3.5, load_color(&c, v));
        }
        // Where an even pace would be by now.
        if let Some(g) = w.gone(now) {
            let x = bar.x + bar.w * st.cfg.ai.shown(g);
            let d = v - g;
            let t = (d.abs() / 0.25).clamp(0., 1.);
            let color = c.warn.mix(if d <= 0. { c.good } else { c.bad }, t);
            let m = rect(x.clamp(bar.x + 1., bar.right() - 3.), bar.y - 2., 2., 11.);
            ui.p.stroke(rect(m.x - 0.5, m.y - 0.5, m.w + 1., m.h + 1.), 1.5, 1., c.solid);
            ui.p.fill(m, 1., color);
        }
        if open {
            trend(ui, q.cut_top(TREND), &trend_plot(st, key, &w, now, zoom), key, zoom);
        }
    }
    if let Some(t) = trouble(p, now) {
        ui.text(&t, q.cut_top(LINE), 12.0, 400, c.warn);
    }
    if p.spare > 0 {
        ui.text(&plural(p.spare as u64, "reset left to use", "resets left to use"), q.cut_top(LINE), 12.0, 400, c.dim);
    }
    if !days.is_empty() {
        q.cut_top(4.);
        let mut hdr = q.cut_top(20.);
        ui.text(&plural(days.len() as u64, "day", "days"), hdr.cut_left(80.), 12., 400, c.dim);
        let first = days[0].0.key();
        let range = if days.len() == 1 { first } else { format!("{} – {}", first, days[days.len() - 1].0.key()) };
        ui.right(&range, hdr, 12., 400, c.dim);
        day_chart(ui, q.cut_top(68.), days, 0., |v| p.daily.amount(v));
    }
}

struct TrendPlot {
    points: Vec<(f32, f32, String)>,
    values: Vec<f32>,
    start: String,
    end: String,
    zoomable: bool,
    reset: bool,
}

fn trend_plot(st: &State, key: u64, w: &Window, now: i64, zoom: bool) -> TrendPlot {
    let readings = st.limit_history.readings(key, now, w, zoom);
    let (first, last) = (readings.first().map_or(now, |p| p.0), readings.last().map_or(now, |p| p.0));
    let reset = !zoom && w.resets_at > now;
    let start = if zoom { now - 5 * 3600 } else { first };
    let end = if reset { w.resets_at } else { now };
    let stamp = |at: i64, full: bool| {
        let local = smooth_platform::util::to_local(at);
        let day = Date::of(local);
        let time = smooth_core::date::clock(smooth_core::date::minutes(local), st.h24());
        if full {
            format!("{} {time}", smooth_core::i18n::long_date(day))
        } else if day == st.today() {
            time
        } else {
            format!("{:02}-{:02} {time}", day.m, day.d)
        }
    };
    let ai = &st.cfg.ai;
    // Leave a gap before a future reset, but don't let it compress the
    // first few hours of a week into a single pixel.
    let span = if reset { (end - start).min((now - start).max(60) * 5 / 4) } else { end - start }.max(1);
    let mut points = vec![];
    let mut values = vec![];
    if !readings.is_empty() {
        // Evenly spaced drawing samples; hit targets retain actual reading times.
        let steps = if first == last { 0 } else { 160 };
        let mut index = 0;
        for i in 0..=steps {
            let t = first + (last - first) * i / steps.max(1);
            while index + 1 < readings.len() && readings[index + 1].0 <= t {
                index += 1;
            }
            values.push(ai.shown(readings[index].1 / 100.));
        }
        // Format local timestamps only for the first point and the last in each column.
        let position = |at: i64| (at - start) as f32 / span as f32;
        for (i, &(at, used)) in readings.iter().enumerate() {
            let x = position(at);
            if i > 0 && readings.get(i + 1).is_some_and(|next| (position(next.0) * 32.) as usize == (x * 32.) as usize) {
                continue;
            }
            points.push((x, ai.shown(used / 100.), format!("{} · {}", stamp(at, true), limit(ai, used))));
        }
    }
    TrendPlot { points, values, start: stamp(start, false), end: stamp(end, false), reset, zoomable: w.length > 5 * 3600 }
}

fn trend(ui: &mut Ui, mut a: Rect, plot: &TrendPlot, key: u64, zoom: bool) {
    let foot = a.cut_bottom(28.);
    let chart = a.inset(4., 5.);

    if plot.points.is_empty() || plot.values.is_empty() {
        ui.center(tr("No numbers yet"), chart, 11.5, 400, ui.c.dim);
    } else {
        for i in 0..3 {
            let gy = chart.y + chart.h * (i as f32 / 2.);
            ui.p.fill(rect(chart.x, gy.round(), chart.w, 1.), 0., ui.c.track);
        }

        let (x0, _, _) = plot.points[0];
        let &(x1, y1, _) = plot.points.last().unwrap();
        let px0 = chart.x + x0.clamp(0., 1.) * chart.w;
        let px1 = chart.x + x1.clamp(0., 1.) * chart.w;
        let span_w = (px1 - px0).max(1.);

        ui.p.chart(rect(px0, chart.y, span_w, chart.h), &plot.values, 2., ui.c.accent, true);

        let end_y = chart.bottom() - y1.clamp(0., 1.) * chart.h;
        ui.p.circle(px1, end_y, 3., ui.c.accent);

        let n = plot.points.len();
        for (i, (rx, ry, label)) in plot.points.iter().enumerate() {
            let left_rx = if i == 0 { 0. } else { 0.5 * (plot.points[i - 1].0 + *rx) };
            let right_rx = if i + 1 == n { 1. } else { 0.5 * (*rx + plot.points[i + 1].0) };
            let hx = chart.x + left_rx.clamp(0., 1.) * chart.w;
            let hw = ((right_rx.clamp(0., 1.) - left_rx.clamp(0., 1.)) * chart.w).max(0.);
            let s = ui.spot(rect(hx, chart.y, hw, chart.h), label, 3., Act::None);
            s.tip = Some(label.clone());
            s.role = Role::Progress;
            s.value = ry.clamp(0., 1.);
        }
    }

    let toggle = if zoom { tr("All") } else { tr("Last 5h") };
    let width = (ui.p.measure(toggle, 13., 600) + 22.).max(62.);
    let side_w = if plot.zoomable { (foot.w - width - 8.) * 0.5 } else { foot.w * 0.5 };
    let left_r = rect(foot.x, foot.y, side_w, foot.h);
    let right_r = rect(foot.right() - side_w, foot.y, side_w, foot.h);

    if !plot.start.is_empty() {
        ui.text(&plot.start, left_r, 11.5, 400, ui.c.dim);
    }

    if plot.zoomable {
        ui.button(foot.center(width, 24.), None, toggle, Kind::Normal, Act::Trend(key, !zoom));
    }

    if !plot.end.is_empty() {
        ui.right(&plot.end, right_r, 11.5, 400, ui.c.dim);
        if plot.reset {
            let text_est_w = (ui.p.measure(&plot.end, 11.5, 400) + 2.).min(right_r.w - 16.);
            let icon_x = (right_r.right() - text_est_w - 15.).max(right_r.x);
            ui.p.icon(g::CLOCK, rect(icon_x, right_r.y, 13., right_r.h), 12., ui.c.dim);
        }
    }
}

pub(super) fn day_chart(ui: &mut Ui, area: Rect, days: &[(Date, Option<f64>)], shared_peak: f64, amount: impl Fn(f64) -> String) {
    if days.is_empty() || area.w <= 0. || area.h <= 21. {
        return;
    }
    let n = days.len();
    let col_w = area.w / n as f32;
    let bar_w = (col_w - 4.).clamp(2., 16.);
    let radius = (bar_w * 0.25).clamp(1.5, 3.5);
    let max_bar_h = area.h - 21.;
    let base_y = area.y + max_bar_h;
    let peak = days.iter().filter_map(|(_, v)| *v).fold(shared_peak, f64::max);
    for (i, &(day, val)) in days.iter().enumerate() {
        let cell = rect(area.x + i as f32 * col_w, area.y, col_w, area.h);
        let cx = cell.cx();
        let x = cx - bar_w * 0.5;
        let latest = i + 1 == n;
        let value = val.map_or_else(|| tr("Nothing recorded that day").to_string(), &amount);
        let label = format!("{} · {}", smooth_core::i18n::long_date(day), value);
        let ratio = if peak > 0. { (val.unwrap_or_default() / peak) as f32 } else { 0. };
        let s = ui.spot(cell, &label, 4., Act::None);
        s.tip = Some(label);
        s.role = Role::Progress;
        s.value = ratio;
        let color = if latest { ui.c.accent } else { ui.c.accent.alpha(0.68) };
        match val {
            Some(v) if v > 0. => {
                let h = (ratio * max_bar_h).max(2.5).min(max_bar_h);
                ui.p.fill(rect(x, base_y - h, bar_w, h), radius.min(h * 0.5), color);
            }
            Some(_) => ui.p.fill(rect(x, base_y - 1.5, bar_w, 1.5), 0.75, color),
            None => ui.p.circle(cx, base_y - 2., 1.6, ui.c.faint),
        }
        if n <= 7 || (n - 1 - i).is_multiple_of(2) {
            let w = if n > 7 { col_w * 1.8 } else { col_w };
            let r = rect(cx - w * 0.5, area.bottom() - 16., w, 16.);
            ui.center(&day.d.to_string(), r, 11., 400, if latest { ui.c.accent } else { ui.c.dim });
        }
    }
}

fn github(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let user = &st.cfg.feeds.github;
    let profile = Act::Url(format!("https://github.com/{user}"));
    if !user.is_empty() {
        // Also the way to see whether the name is right, as long as there is nothing else.
        let w = ui.p.measure(user, 12.5, 400) + 16.0;
        ui.spot(rect(a.right() + 8.0 - w, a.y, w, 24.0), tr("Open profile"), 8.0, profile.clone());
    }
    title(ui, &mut a, "GitHub", user);
    if user.is_empty() || st.github.is_empty() {
        ui.empty(rect(a.x, a.y, a.w, a.h - 46.0), g::CODE, if user.is_empty() { tr("Whose contributions?") } else { tr("Nothing to show yet") }, tr("Enter a user name in settings"));
        ui.button(a.cut_bottom(36.0), None, tr("Open settings"), Kind::Normal, Act::Open(What::Settings(Page::Feeds)));
        return;
    }
    let today = st.today();
    let sum = |n: i64| st.github.iter().filter(|d| d.0 > today.add(-n) && d.0 <= today).map(|d| d.2 as u64).sum::<u64>();
    let row = a.cut_top(56.0).columns(4, 8.0);
    let days = |n| plural(n, "day", "days");
    for (r, (l, v)) in row.into_iter().zip([(tr("Today").into(), sum(1)), (days(7), sum(7)), (days(30), sum(30)), (tr("Streak").into(), streak(st, today))]) {
        ui.card(r);
        ui.text(&v.to_string(), rect(r.x + 11.0, r.y + 7.0, r.w - 14.0, 24.0), 18.0, 600, c.text);
        ui.text(&l, rect(r.x + 11.0, r.y + 31.0, r.w - 14.0, 16.0), 11.5, 400, c.dim);
    }
    a.cut_top(12.0);
    let weeks = 24;
    let first = today.week_start(st.cfg.general.week_starts_monday).add(-(weeks - 1) * 7);
    let cell = (a.w + 3.0) / weeks as f32;
    for d in &st.github {
        let n = d.0.days() - first.days();
        if n >= 0 && d.0 <= today {
            ui.p.fill(rect(a.x + (n / 7) as f32 * cell, a.y + (n % 7) as f32 * cell, cell - 3.0, cell - 3.0), 3.4, level_color(&c, d.1));
        }
    }
    let area = rect(a.x, a.y, a.w, 7.0 * cell);
    ui.spot(area, tr("Open profile"), 6.0, profile).glow = None;
}
fn streak(st: &State, today: Date) -> u64 {
    let n = |d: Date| st.github.iter().find(|x| x.0 == d).map_or(0, |x| x.2);
    // Today does not break the streak until it is over.
    let start = if n(today) > 0 { 0 } else { 1 };
    (start..400i64).take_while(|i| n(today.add(-i)) > 0).count() as u64
}

fn screen(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if st.cfg.bar.screen_session {
        let (session, day) = st.screen_usage();
        ui.text(tr("Screen time"), a.cut_top(34.), 15., 600, c.text);
        a.cut_top(6.);
        ui.text(&span(session.total(day)), a.cut_top(34.), 28., 600, c.text);
        ui.text(tr("Since Smooth started"), a.cut_top(22.), 12.5, 400, c.dim);
        a.cut_top(4.);
        return screen_rows(ui, a, session.top(day, 6));
    }
    let today = st.today();
    let day = today.add(st.screen_day);
    let mut h = a.cut_top(34.0);
    a.cut_top(6.0);
    if st.screen_day < 0 {
        ui.icon_button(h.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Next day"), Act::ScreenDay(st.screen_day + 1));
    } else {
        h.cut_right(30.0);
    }
    ui.icon_button(h.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Previous day"), Act::ScreenDay(st.screen_day - 1));
    let name = match st.screen_day {
        0 => tr("Today").to_string(),
        -1 => tr("Yesterday").to_string(),
        _ => smooth_core::i18n::long_date(day),
    };
    ui.text(tr("Screen time"), h, 15.0, 600, c.text);
    let mut t = a.cut_top(60.0);
    ui.text(&span(st.screen.total(day)), rect(t.x, t.y, t.w, 34.0), 28.0, 600, c.text);
    ui.text(&name, rect(t.x, t.y + 35.0, t.w, 18.0), 12.5, 400, c.dim);
    t = a.cut_top(118.0);
    a.cut_top(8.0);
    let first = day.week_start(st.cfg.general.week_starts_monday);
    let week: Vec<_> = (0..7).map(|i| first.add(i)).collect();
    let max = week.iter().map(|d| st.screen.total(*d)).max().unwrap_or(0).max(3600) as f32;
    for (d, r) in week.into_iter().zip(t.columns(7, 8.0)) {
        let v = st.screen.total(d) as f32 / max;
        let bar = rect(r.x + 4.0, r.y, r.w - 8.0, r.h - 24.0);
        ui.plate(bar, 8.0, c.card);
        let q = rect(bar.x, bar.bottom() - (bar.h * v).max(if v > 0.0 { 8.0 } else { 0.0 }), bar.w, (bar.h * v).max(8.0));
        if v > 0.0 {
            ui.p.fill(q, 8.0, if d == day { c.accent } else { c.accent.alpha(0.38) });
        }
        ui.center(
            weekday_short(d.weekday()).trim_end_matches('.'),
            rect(r.x - 4.0, r.bottom() - 19.0, r.w + 8.0, 16.0),
            11.0,
            if d == day { 600 } else { 400 },
            if d == day { c.text } else { c.faint },
        );
        if d <= today {
            ui.spot(r, &format!("{}: {}", weekday(d.weekday()), span(st.screen.total(d))), 9.0, Act::ScreenDay(d.days() - today.days())).role = Role::Radio(d == day);
        }
    }
    screen_rows(ui, a, st.screen.top(day, 6));
}
fn screen_rows(ui: &mut Ui, mut a: Rect, top: Vec<(String, i64)>) {
    let (st, c) = (ui.st, ui.c);
    if top.is_empty() {
        ui.text(if st.cfg.bar.screen_session { tr("No numbers yet") } else { tr("Nothing recorded that day") }, a.cut_top(38.0), 13.0, 400, c.faint);
    }
    for (id, s) in top {
        let mut r = a.cut_top(38.0);
        ui.picture(&IconRef::App(id.clone()), r.cut_left(26.0).center(24.0, 24.0));
        r.cut_left(10.0);
        ui.right(&span(s), r.cut_right(74.0), 12.5, 600, c.text);
        ui.text(&st.app_name(&id), r, 13.0, 400, c.text);
    }
}

/// A preview represents the whole app. Never guess between two sessions or use the current player as a fallback.
fn preview_player<'a>(st: &'a State, id: &str) -> Option<&'a Player> {
    if !st.cfg.home.media || st.players.is_empty() {
        return None;
    }
    let windows = st.wins.iter().filter_map(|w| Some((st.owner.get(&w.hwnd)?.as_str(), w.aumid.as_str(), w.exe.as_str())));
    let mut matches = st.players.iter().filter(|p| smooth_core::tasks::media_owner(&p.app, windows.clone()) == Some(id));
    let p = matches.next()?;
    (matches.next().is_none() && (p.can_prev || p.can_play_pause || p.can_next)).then_some(p)
}

/// All windows of one app, as live pictures or title rows.
fn app_windows(ui: &mut Ui, id: &str) {
    let st = ui.st;
    let sp = PreviewSpacing::new(st, true);
    let list = st.previews_on(id, ui.ctx.monitor);
    let mut area = ui.p.area();
    let player = preview_player(st, id);
    // Media sessions identify an app, not an HWND. A page, screen or separate
    // taskbar button can show just one of several windows owned by that app.
    let artwork = player.filter(|p| !st.cfg.bar.preview_list && p.playing && st.cover.is_some()).and_then(|p| {
        let track = st.track.as_ref().filter(|t| t.playing && t.app.eq_ignore_ascii_case(&p.app))?;
        let own: Vec<_> = st.wins.iter().filter(|w| st.owner.get(&w.hwnd).is_some_and(|owner| owner == id)).map(|w| (w.hwnd, w.title.as_str())).collect();
        smooth_core::tasks::artwork_window(&track.title, &own)
    });
    if let Some(p) = player {
        let keys = area.cut_bottom(TRANSPORT).offset(0.0, -sp.padding);
        let cmd = |b| Cmd::Preview(p.key, b);
        let toggle = if p.playing { Button::Pause } else { Button::Play };
        super::home::transport_keys(ui, keys, p.playing, p.can_prev.then(|| cmd(Button::Previous)), p.can_play_pause.then(|| cmd(toggle)), p.can_next.then(|| cmd(Button::Next)));
    }
    let (cols, _) = preview_grid(st, ui.ctx, list.len());
    let (page, pages, count) = page_grid(st, ui.ctx, list.len(), if player.is_some() { TRANSPORT } else { 0.0 });
    preview_pages(ui, &mut area, page, pages);
    let rows = count / cols;
    let step = ((area.h - 2. * sp.padding) / rows as f32).min(preview_size(&st.cfg.bar).1 + sp.gap);
    let widths = preview_columns(st, ui.ctx, &list, step, pages);
    let origin = sp.padding + sp.gap * 0.5;
    for (n, w) in list.iter().skip(page * count).take(count).enumerate() {
        let col = n % cols;
        let x = origin + widths[..col].iter().sum::<f32>();
        let r = rect(x, origin + (n / cols) as f32 * step, widths[col] - sp.gap, step - sp.gap);
        let on = w.hwnd == st.active;
        if on {
            ui.chosen(r, 15.0, 0.18);
        }
        // Match the header inset and the buttons actually drawn by preview().
        let icon = if st.cfg.bar.preview_list && st.owner.contains_key(&w.hwnd) { TITLE_ICON } else { 0. };
        let title_width = r.w - 68.0 - icon - if w.minimized { 0.0 } else { 28.0 };
        let label = st.window_label(ui.ctx.monitor, w);
        let hidden = !st.cfg.bar.preview_list && !st.cfg.bar.preview_names;
        let tip = (!label.is_empty() && (hidden || title_width < 28. || ui.p.measure(&label, 12.0, 400) > title_width)).then(|| label.to_string());
        let spot = ui.spot(r, &label, 15.0, Act::Window(w.hwnd));
        spot.role = Role::Radio(on);
        spot.tip = tip;
        preview(ui, w, &label, r, true, player.filter(|_| artwork == Some(w.hwnd)));
    }
}
fn preview_pages(ui: &mut Ui, area: &mut Rect, page: usize, pages: usize) {
    if pages <= 1 {
        return;
    }
    let r = area.cut_bottom(PAGER);
    let (cx, y) = (r.cx(), r.cy() - 14.0);
    if page > 0 {
        ui.icon_button(rect(cx - 60.0, y, 28.0, 28.0), g::LEFT, tr("Previous page"), Act::PreviewPage(page - 1));
    }
    ui.center(&format!("{} / {}", page + 1, pages), r, 12.0, 600, ui.c.dim);
    if page + 1 < pages {
        ui.icon_button(rect(cx + 32.0, y, 28.0, 28.0), g::RIGHT, tr("Next page"), Act::PreviewPage(page + 1));
    }
}

/// The name of a window and what it looks like now. `closes`: with a button for that.
fn preview(ui: &mut Ui, w: &Win, label: &str, r: Rect, closes: bool, player: Option<&Player>) {
    let mut h = rect(r.x + 10.0, r.y + 4.0, r.w - 14.0, 28.0);
    let list = closes && ui.st.cfg.bar.preview_list;
    if let Some(id) = ui.st.owner.get(&w.hwnd).filter(|_| list) {
        let icon_slot = h.cut_left(TITLE_ICON - 4.);
        h.cut_left(4.);
        ui.picture(&ui.st.preview_icon(ui.ctx.monitor, id, w.hwnd), icon_slot.center(18., 18.));
    }
    let x = h.cut_right(26.0);
    if closes {
        ui.icon_button(x.center(24.0, 24.0), g::CLOSE, &format!("{} {label}", tr("Close")), Act::CloseWindow(w.hwnd)).tip = None;
        let p = h.cut_right(28.0).center(24.0, 24.0);
        if w.topmost {
            ui.chosen(p, 12.0, 0.18);
        }
        let (icon, tip) = if w.topmost { (g::UNPIN, tr("Stop keeping on top")) } else { (g::PIN, tr("Always on top")) };
        ui.icon_button(p, icon, tip, Act::Topmost(w.hwnd, w.pid, !w.topmost));
        if !w.minimized {
            let min_rect = h.cut_right(28.0).center(24.0, 24.0);
            let min_label = format!("{} {label}", tr("Minimize"));
            ui.icon_button(min_rect, '\u{E921}', &min_label, Act::Minimize(w.hwnd, w.pid)).tip = Some(tr("Minimize").into());
        }
    }
    if list || !closes || ui.st.cfg.bar.preview_names {
        if h.w >= 28.0 {
            ui.text(label, h, 12.0, 400, ui.c.text);
        }
    } else if h.w >= 20. {
        if let Some(id) = ui.st.owner.get(&w.hwnd) {
            let icon = ui.st.preview_icon(ui.ctx.monitor, id, w.hwnd);
            ui.picture(&icon, h.cut_left(20.).center(16., 16.));
        }
    }
    if list {
        return;
    }
    let sp = PreviewSpacing::new(ui.st, closes);
    let frame = rect(r.x + sp.inset, r.y + 34., r.w - 2. * sp.inset, r.h - 34. - sp.inset);
    if frame.h < 1.0 || frame.w < 1.0 {
        return;
    }
    let shot = match ui.st.preview_aspects.get(&w.hwnd).copied().filter(|_| closes && !ui.st.private_previews(ui.ctx.monitor)) {
        Some(k) => {
            let (sw, sh) = if frame.w / frame.h > k { (frame.h * k, frame.h) } else { (frame.w, frame.w / k) };
            frame.center(sw.clamp(1., frame.w), sh.clamp(1., frame.h))
        }
        None => frame,
    };
    ui.plate(shot, 9.0, ui.c.card);
    if ui.st.private_previews(ui.ctx.monitor) {
        return super::private_icon(ui, shot, w.hwnd);
    }
    if w.minimized {
        if let (Some(p), Some(t), Some(cover)) = (player, &ui.st.track, &ui.st.cover) {
            if shot.h > 24.0 && p.app.eq_ignore_ascii_case(&t.app) {
                let side = (shot.h - 16.0).min(104.0);
                let tint = music_color(ui.st);
                ui.wash(shot, 9.0, tint, 0.08);
                ui.p.image(&cover.1, shot.center(side, side), 10.0, 1.0);
                return;
            }
        }
    }
    // DWM covers the fallback only when a thumbnail is available.
    if let Some(id) = ui.st.owner.get(&w.hwnd) {
        let side = (shot.w.min(shot.h) * 0.6).min(40.);
        if side > 0. {
            ui.picture(&ui.st.preview_icon(ui.ctx.monitor, id, w.hwnd), shot.center(side, side));
        }
    }
    ui.out.thumbs.push((w.hwnd, shot));
}

const PROGRESS_ROW: f32 = 72.;

fn task_progress(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for (w, id, p) in st.progress_rows(ui.ctx.monitor) {
        let r = a.cut_top(PROGRESS_ROW).inset(0., 3.);
        let (col, status) = progress_style(&c, p.pace);
        let label = st.window_label(ui.ctx.monitor, w);
        let app = st.app_name(id);
        let pct = smooth_core::i18n::percent(p.percent);
        let sub = if label == app { status.to_string() } else { format!("{app} · {status}") };
        ui.card(r);
        let mut inner = r.inset(12., 10.);
        let bar = inner.cut_bottom(10.).cut_bottom(4.);
        ui.picture(&IconRef::App(id.into()), inner.cut_left(32.).center(24., 24.));
        inner.cut_left(10.);
        ui.right(&pct, inner.cut_right(44.), 13., 600, col);
        inner.cut_right(8.);
        ui.text(&label, inner.cut_top(20.), 13., 600, c.text);
        ui.text(&sub, inner, 12., 400, c.dim);
        ui.p.fill(bar, 2., c.track);
        let fill = bar.w * p.percent as f32 / 100.;
        if fill > 0. {
            ui.p.fill(rect(bar.x, bar.y, fill, bar.h), 2., col);
        }
        let spot = ui.spot(r, &label, 14., Act::Window(w.hwnd));
        spot.detail = format!("{sub} ({pct})");
        spot.tip = Some(format!("{label} · {sub}"));
    }
}

fn network_height(st: &State) -> f32 {
    let mut h = 150. + 66. + 42.;
    if st.stats.link_bps.is_some() {
        h += 50.;
    }
    if st.cfg.bar.data_usage {
        h += 136. + 130.;
    }
    h
}

fn link_text([down, up]: [u64; 2]) -> String {
    let rate = |n| if n == 0 { "–".to_string() } else { rate_text(n as f64 / 8., true) };
    if down == up {
        rate(down)
    } else {
        format!("↓ {}   ↑ {}", rate(down), rate(up))
    }
}

fn network_body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let bar = &st.cfg.bar;
    let mut a = ui.p.area();
    let r = a.cut_top(138.0);
    a.cut_top(12.0);
    ui.card(r);
    let peak = traffic_chart::<60>(ui, r.inset(12., 16.), 2.);
    ui.right(&speed(bar, peak as f64), rect(r.x, r.y + 5.0, r.w - 10.0, 14.0), 10.5, 400, c.faint);
    for (r, (l, v, col)) in a.cut_top(66.).columns(2, 10.0).into_iter().zip([(tr("Download"), st.stats.down, c.accent), (tr("Upload"), st.stats.up, c.good)]) {
        ui.card(r);
        ui.p.circle(r.x + 17.0, r.y + 21.0, 4.0, col);
        ui.text(l, rect(r.x + 28.0, r.y + 11.0, r.w - 34.0, 18.0), 12.0, 400, c.dim);
        ui.text(&speed(bar, v), rect(r.x + 14.0, r.y + 31.0, r.w - 20.0, 22.0), 15.0, 600, c.text);
    }
    a.cut_top(10.);
    let mut speed_row = a.cut_top(32.);
    let seg_r = speed_row.cut_right(148.);
    ui.text(tr("Speeds"), speed_row, 12., 500, c.dim);
    let labels = [format!("{}{}", tr("MB"), tr("/s")), tr("Mbps").into()];
    let segs = [false, true].map(|bits| (labels[bits as usize].clone(), bar.bits == bits, Act::Set(std::rc::Rc::new(move |cfg| cfg.bar.bits = bits))));
    ui.segments(seg_r, &segs);
    if let Some(rates) = st.stats.link_bps {
        a.cut_top(10.);
        let card = a.cut_top(40.);
        ui.card(card);
        let mut row = card.inset(12., 0.);
        let link = link_text(rates);
        let width = (ui.p.measure(&link, 12.5, 600).ceil() + 2.).min(row.w * 0.65);
        let value = row.cut_right(width);
        row.cut_right(8.);
        ui.text(tr("Link speed"), row, 12.5, 500, c.dim);
        ui.right(&link, value, 12.5, 600, c.text);
    }
    if bar.data_usage {
        a.cut_top(10.);
        let mut card = a.cut_top(126.);
        ui.card(card);
        card.cut_top(7.);
        let rows = [tr("Today"), tr("This week"), tr("This month")];
        let items = std::iter::once((tr("Session"), st.usage.session())).chain(rows.into_iter().zip(st.usage_totals()));
        for (i, (label, (down, up))) in items.enumerate() {
            let mut row = card.cut_top(28.).inset(12., 0.);
            if i == 0 {
                ui.icon_button(row.cut_left(26.), g::REFRESH, tr("Reset session traffic"), Act::ResetTraffic).tip = Some(tr("Reset session traffic").into());
            }
            let up_r = row.cut_right(88.);
            row.cut_right(8.);
            let down_r = row.cut_right(88.);
            row.cut_right(6.);
            ui.text(label, row, 12.5, 600, c.dim);
            ui.right(&format!("↓ {}", bytes(down)), down_r, 12.5, 600, c.accent);
            ui.right(&format!("↑ {}", bytes(up)), up_r, 12.5, 600, c.good);
        }
        a.cut_top(10.);
        usage_week(ui, a.cut_top(120.));
    }
}

fn usage_week(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut inner = r.inset(12., 10.);
    let days = st.usage.week(st.today());
    let total = days.iter().fold(0u64, |v, &(_, rx, tx)| v.saturating_add(rx).saturating_add(tx));
    let max_v = days.iter().flat_map(|&(_, rx, tx)| [rx, tx]).max().unwrap_or(1).max(1);
    let head = inner.cut_top(16.);
    ui.text(tr("Last 7 days"), head, 12., 500, c.dim);
    ui.right(&bytes(total), head, 12., 600, c.text);
    inner.cut_top(8.);
    for (cell, (day, rx, tx)) in inner.columns(7, 4.).into_iter().zip(days) {
        let label = format!("{}\n↓ {}  ↑ {}", day.key(), bytes(rx), bytes(tx));
        ui.spot(cell, &label, 6., Act::None).tip = Some(label.clone());
        let mut col = cell.inset(2., 2.);
        let bars = col.cut_top((col.h - 16.).max(0.));
        for (x, n, color) in [(bars.cx() - 7., rx, c.accent), (bars.cx() + 1., tx, c.good)] {
            let h = if n > 0 { (part(n, max_v) * bars.h).clamp(3., bars.h) } else { 2. };
            ui.p.fill(rect(x, bars.bottom() - h, 6., h), 3., if n > 0 { color } else { c.dim });
        }
        ui.center(weekday_short(day.weekday()), col, 11., 500, c.dim);
    }
}

pub fn body(ui: &mut Ui, w: &What) {
    if *w == What::Widget(Island::Network) {
        return network_body(ui);
    }
    if *w == What::Processes {
        return process_body(ui);
    }
    if *w == What::Widget(Island::Progress) {
        return task_progress(ui);
    }
    if *w == What::Widget(Island::Disk) {
        let (st, c) = (ui.st, ui.c);
        let mut a = ui.p.area();
        for d in &st.stats.disks {
            let r = a.cut_top(disk_row_height(d)).inset(0.0, 4.0);
            ui.card(r);
            let mut q = r.inset(14.0, 11.0);
            let name = d.name();
            let status = disk_status(d);
            let mut t = q.cut_top(20.);
            let sw = (ui.p.measure(&status, 12., 400).ceil() + 6.).min(t.w * 0.6);
            let sr = t.cut_right(sw);
            ui.right(&status, sr, 12., 400, c.dim);
            ui.text(&name, t, 13., 600, c.text);

            q.cut_top(4.);
            let cols = q.cut_top(22.).columns(2, 8.);
            let [rd, wr] = disk_rates(d.io);
            for (mut cell, label, col, val) in [(cols[0], tr("Read"), c.accent, &rd), (cols[1], tr("Write"), c.good, &wr)] {
                let lw = ui.p.measure(label, 12., 500).ceil() + 6.;
                let lr = cell.cut_left(lw.min(cell.w));
                ui.text(label, lr, 12., 500, col);
                ui.right(val, cell, 12., 500, c.text);
            }

            let mut detail = format!("{name}, {status}, {} {rd}, {} {wr}", tr("Read"), tr("Write"));
            if let Some(temp) = &d.heat {
                let row = q.cut_top(DISK_TEMP_ROW);
                let text = temperature(st, temp.celsius as f32);
                ui.text(tr("Temperature"), row, 12., 500, c.dim);
                ui.right(&text, row, 12., 600, temp_color(c, temp));
                detail.push_str(&format!(", {} {text}", tr("Temperature")));
            }
            if d.total > 0 {
                level(ui, rect(q.x, q.bottom() - 8., q.w, 6.), 1. - part(d.free, d.total));
            }
            let spot = ui.spot(r, &detail, 16.0, Act::Url(format!("{}:\\", d.letter)));
            spot.tip = d.heat.as_ref().and_then(|heat| sensor_tip(st, heat));
        }
        return;
    }
    if *w == What::Widget(Island::Memory) {
        let a = ui.p.area().inset(PROCESS_PAD, 0.);
        return process_rows(ui, a, By::Memory, ui.st.top.len());
    }
    if *w == What::Widget(Island::Tray) {
        return super::quick::tray_body(ui);
    }
    if *w == What::Meters {
        return overview_body(ui);
    }
    let st = ui.st;
    let mut a = ui.p.area();
    if *w == What::Widget(Island::Ai) {
        for (i, (h, row)) in plan_rows(st, Some(ui.p.shared())).into_iter().enumerate() {
            if i > 0 {
                a.cut_top(GAP);
            }
            let r = a.cut_top(h);
            match row {
                PlanRow::Suggest(label) => ui.text(&label, r, 13., 600, ui.c.accent),
                PlanRow::Group(name, count, open) | PlanRow::Sessions(name, count, open) => {
                    let mut header = r;
                    if open && matches!(row, PlanRow::Sessions(..)) {
                        let ids = ui.st.sessions.unread_ids();
                        if ids.len() > 1 {
                            let btn = header.cut_right(34.);
                            header.cut_right(4.);
                            ui.icon_button(btn, g::CHECK, tr("Mark all as read"), Act::ReadSessions(ids));
                        }
                    }
                    ui.button(header, Some(if open { g::UP } else { g::DOWN }), &format!("{name} ({count})"), Kind::Normal, Act::FoldPlans(name.into()));
                }
                PlanRow::Account(p, days) => plan(ui, r, p, &days),
                PlanRow::Session(e) => session_row(ui, r, e),
            }
        }
        return;
    }
    if *w == What::Widget(Island::Apps) {
        more_apps(ui);
    }
}

fn wallpaper(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let count = st.gallery.as_ref().filter(|g| !g.unavailable).map(|g| g.files.len().to_string()).unwrap_or_default();
    title(ui, &mut a, tr("Wallpaper"), &count);
    a.cut_top(6.0);
    let mut tool = a.cut_top(32.0);
    let folder = &st.cfg.look.wallpaper_folder;
    if folder.is_empty() {
        ui.button(tool, Some(g::FOLDER), tr("Choose folder"), Kind::Normal, Act::ChooseWallpaperFolder);
    } else {
        let reset = tool.cut_right(32.);
        tool.cut_right(6.);
        let add = tool.cut_right(32.);
        tool.cut_right(6.);
        let label = std::path::Path::new(folder).file_name().and_then(|n| n.to_str()).unwrap_or(folder);
        ui.button(tool, Some(g::FOLDER), label, Kind::Normal, Act::ChooseWallpaperFolder).tip = Some(folder.clone());
        if st.gallery.as_ref().is_some_and(|g| !g.unavailable) {
            ui.icon_button(add, g::ADD, tr("Import wallpaper"), Act::ImportWallpaper);
        }
        ui.icon_button(reset, g::REFRESH, tr("Reset"), Act::ResetWallpaperFolder);
    }
    a.cut_top(10.);
    let mut foot = a.cut_bottom(34.);
    a.cut_bottom(10.);
    let pages = st.gallery.as_ref().map_or(0, |g| g.pages());
    let page = st.wall_page;
    if pages > 1 {
        let mut pager = foot.cut_right(164.);
        foot.cut_right(8.);
        let prev = pager.cut_left(34.);
        let next = pager.cut_right(34.);
        if page > 0 {
            ui.icon_button(prev, g::LEFT, tr("Previous page"), Act::WallpaperPage(page - 1));
        }
        if page + 1 < pages {
            ui.icon_button(next, g::RIGHT, tr("Next page"), Act::WallpaperPage(page + 1));
        }
        ui.center(&format!("{} / {}", page + 1, pages), pager, 12., 500, c.dim);
    }
    ui.button(foot, None, tr("Personalisation"), Kind::Normal, Act::Url("ms-settings:personalization-background".into()));
    let Some(gallery) = &st.gallery else {
        ui.center("…", a, 12., 500, c.dim);
        return;
    };
    if gallery.files.is_empty() {
        ui.empty(a, g::PICTURE, if gallery.unavailable { tr("Folder unavailable") } else { tr("No wallpapers in this folder") }, "");
        return;
    }
    let row_h = ((a.h - 16.) / 3.).max(0.);
    for row in gallery.visible(page).chunks(3) {
        for (p, r) in row.iter().zip(a.cut_top(row_h).columns(3, 8.0)) {
            match st.icon(&format!("wall:{p}")) {
                Some(b) => ui.p.image(&b, r, 12.0, 1.0),
                None => ui.plate(r, 12.0, ui.c.card),
            }
            let current = p.eq_ignore_ascii_case(&gallery.current);
            if current {
                let (x, y) = (r.right() - 16., r.y + 16.);
                ui.p.circle(x, y, 10., c.accent);
                ui.p.icon(g::CHECK, rect(x - 8., y - 8., 16., 16.), 11., c.on_accent);
            }
            let name = smooth_platform::util::file_stem(p);
            let spot = ui.spot(r, &name, 12.0, Act::Wallpaper(p.clone()));
            spot.tip = Some(name);
            spot.role = Role::Toggle(current);
        }
        a.cut_top(8.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::Easel;
    use smooth_core::feeds::{Day, Sky, Weather};

    #[test]
    fn wallpaper_pages_load_only_visible_images_and_mark_the_active_desktop() {
        let easel = Easel::new();
        let mut st = example();
        let ctx = Ctx { apps: 0, monitor: 1, w: 1280., h: 720. };
        let panel = What::Widget(Island::Wallpaper);
        st.cfg.look.wallpaper_folder = "Pictures".into();
        st.gallery = Some(smooth_platform::wallpaper::Gallery { files: (0..11).map(|n| format!("{n}.jpg")).collect(), current: "10.jpg".into(), ..Default::default() });
        for (page, count) in [(0, 9), (1, 2)] {
            st.wall_page = page;
            st.wanted.borrow_mut().clear();
            let out = easel.draw(&st, ctx, size(&st, ctx, &panel), |ui| draw(ui, &panel));
            let pics = out.spots.iter().filter(|s| matches!(s.act, Act::Wallpaper(_))).collect::<Vec<_>>();
            assert_eq!(pics.len(), count);
            assert_eq!(st.wanted.borrow().iter().filter(|k| k.starts_with("wall:")).count(), count);
            assert_eq!(pics.iter().filter(|s| matches!(s.role, Role::Toggle(true))).count(), page);
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::WallpaperPage(to) if to == 1 - page)));
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::ImportWallpaper)));
        }
    }

    #[test]
    fn network_panel_keeps_reset_reachable_on_small_screens() {
        let mut st = example();
        let easel = Easel::new();
        let ctx = Ctx { apps: 0, monitor: 1, w: 360., h: 430. };
        let panel = What::Widget(Island::Network);
        st.stats.link_bps = Some([2_500_000_000, 1_000_000_000]);
        assert_eq!(link_text([2_500_000_000, 1_000_000_000]), "↓ 2.5 Gbps   ↑ 1 Gbps");
        assert_eq!(link_text([100_000_000; 2]), "100 Mbps");
        assert_eq!(link_text([0, 10_000_000]), "↓ –   ↑ 10 Mbps");
        for enabled in [true, false] {
            st.cfg.bar.data_usage = enabled;
            let (view, h) = easel.draw(&st, ctx, size(&st, ctx, &panel), |ui| draw(ui, &panel)).body.unwrap();
            assert!(view.w < ctx.w && view.h > 0.);
            if enabled {
                assert!(h > view.h);
            }
            let rows = easel.draw(&st, ctx, (view.w, h), |ui| body(ui, &panel));
            let units: Vec<_> = rows.spots.iter().filter(|s| matches!(s.role, Role::Radio(_))).collect();
            assert_eq!(units.len(), 2);
            for (unit, bits) in units.into_iter().zip([false, true]) {
                let Act::Set(change) = &unit.act else { panic!() };
                st.cfg.bar.bits = !bits;
                change(&mut st.cfg);
                assert_eq!(st.cfg.bar.bits, bits);
            }
            let days: Vec<_> = rows.spots.iter().filter(|s| s.tip.as_ref().is_some_and(|t| t.contains("↓ ") && t.contains("↑ "))).collect();
            assert_eq!(days.len(), if enabled { 7 } else { 0 });
            for (i, day) in days.iter().enumerate() {
                assert!(day.r.x >= 0. && day.r.bottom() <= h);
                assert!(day.tip.as_ref().unwrap().starts_with(&st.today().add(i as i64 - 6).key()));
            }
            let reset = rows.spots.iter().find(|s| matches!(s.act, Act::ResetTraffic));
            assert_eq!(reset.is_some(), enabled);
            if let Some(spot) = reset {
                assert!(spot.r.x >= 0. && spot.r.bottom() <= h);
                assert_eq!(spot.tip.as_deref(), Some(tr("Reset session traffic")));
            }
        }
    }
    #[test]
    fn disk_rows_reserve_space_only_for_available_temperatures() {
        let mut st = example();
        st.cfg.weather.units = Units::Celsius;
        let easel = Easel::new();
        let ctx = Ctx { apps: 0, monitor: 1, w: 800., h: 600. };
        let panel = What::Widget(Island::Disk);
        st.stats.disks = ['C', 'D'].map(|letter| Disk { letter, ..Default::default() }).into();
        let height = size(&st, ctx, &panel).1;
        st.stats.disks[0].heat = Some(std::sync::Arc::new(DriveHeat { celsius: 47, sensors: vec![(0, 47), (1, 54)], warning: None, critical: None }));
        assert_eq!(size(&st, ctx, &panel).1, height + DISK_TEMP_ROW);
        let h = disk_list_height(&st);
        let rows = easel.draw(&st, ctx, (320., h), |ui| body(ui, &panel)).spots;
        assert_eq!(rows.len(), 2);
        assert!(rows[0].label.contains("47 °C"));
        assert!(rows[0].tip.as_deref().unwrap().contains("#1: 54 °C"));
        assert!(rows[1].tip.is_none() && rows[0].r.bottom() < rows[1].r.y && rows[1].r.bottom() <= h);
    }
    #[test]
    fn disk_shortcut_resets_and_drives_scroll_without_moving_the_header_or_footer() {
        let easel = Easel::new();
        let mut st = example();
        let ctx = Ctx { apps: 0, monitor: 1, w: 1280., h: 720. };
        let panel = What::Widget(Island::Disk);
        let draw_panel = |st: &State| easel.draw(st, ctx, size(st, ctx, &panel), |ui| draw(ui, &panel));
        st.stats.disks = ('C'..='D').map(|letter| smooth_platform::stats::Disk { letter, ..Default::default() }).collect();
        let full = size(&st, ctx, &panel);
        let with = draw_panel(&st);
        assert!(with.spots.iter().any(|s| matches!(&s.act,Act::Url(url) if url=="ms-settings:storagesense")));
        st.cfg = st.cfg.with("bar.storage_button=false").unwrap();
        assert_eq!(size(&st, ctx, &panel), (full.0, full.1 - 40.));
        let without = draw_panel(&st);
        assert_eq!(without.spots.len(), 1);
        assert_eq!(without.spots[0].r, with.spots[0].r);
        assert_eq!(without.body, with.body);
        st.cfg = st.cfg.reset(&crate::views::settings::reset(Page::Islands).1);
        assert!(st.cfg.bar.storage_button);
        st.stats.disks = ('C'..='Z').map(|letter| smooth_platform::stats::Disk { letter, ..Default::default() }).collect();
        for button in [true, false] {
            st.cfg.bar.storage_button = button;
            let panel_out = draw_panel(&st);
            let (view, height) = panel_out.body.unwrap();
            assert!(size(&st, ctx, &panel).1 <= ctx.h - 90. && height > view.h);
            assert_eq!(panel_out.spots.len(), 1 + usize::from(button));
            if button {
                assert!(view.bottom() < panel_out.spots[1].r.y);
            }
            let rows = easel.draw(&st, ctx, (view.w, height), |ui| body(ui, &panel));
            assert_eq!(rows.spots.len(), 24);
            let last = rows.spots.last().unwrap();
            assert!(matches!(&last.act,Act::Url(url) if url==r"Z:\"));
            assert!(last.r.bottom() <= height && last.r.bottom() > height - view.h);
        }
    }
    #[test]
    fn process_list_filters_sorts_and_keeps_the_selected_snapshot() {
        let mut st = example();
        let easel = Easel::new();
        let ctx = Ctx { apps: 0, monitor: 1, w: 800., h: 600. };
        st.top = [("Zeta", 30, 0.02, true), ("Beta", 20, 0.5, false), ("Alpha", 10, 0.15, true)]
            .map(|(name, memory, cpu, window)| smooth_platform::stats::Process { exe: format!(r"C:\{name}.exe"), memory, cpu, window, ..Default::default() })
            .into();
        let panel = What::Processes;
        let header = |st: &State| easel.draw(st, ctx, size(st, ctx, &panel), |ui| draw(ui, &panel));
        let out = header(&st);
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::PauseProcesses)));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::ProcessFilter(true))));
        assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::SortProcesses(_))).count(), 3);
        assert_eq!(st.process_rows()[0].memory, 30);
        st.process_list.sort = ProcessSort::Cpu;
        assert_eq!(st.process_rows()[0].memory, 20);
        st.process_list.apps_only = true;
        let (area, height) = header(&st).body.unwrap();
        assert_eq!(height, 2. * PROCESS_ROW);
        let list = easel.draw(&st, ctx, (area.w, height), |ui| body(ui, &panel));
        assert_eq!(list.spots.len(), 2);
        let first = &list.spots[0];
        assert!(matches!(&first.act, Act::SwitchProgram(p) if p.memory==10));
        st.process_list.sort = ProcessSort::Name;
        st.process_list.apps_only = false;
        assert_eq!(st.process_rows().iter().map(|p| p.memory).collect::<Vec<_>>(), [10, 20, 30]);
        st.top.clear();
        assert!(matches!(&first.alt,Act::Open(What::Menu(Menu::Program(p))) if p.memory==10));
    }
    #[test]
    fn memory_scrolls_to_the_last_program_and_keeps_both_menu_actions() {
        let easel = Easel::new();
        let mut st = example();
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920., h: 1080. };
        let memory = What::Widget(Island::Memory);
        st.top = (0..10).map(|i| smooth_platform::stats::Process { exe: format!(r"C:\app{i}.exe"), ..Default::default() }).collect();
        let (a, h) = easel.draw(&st, ctx, size(&st, ctx, &memory), |ui| draw(ui, &memory)).body.unwrap();
        assert_eq!((a.h, h), (6. * PROCESS_ROW, 10. * PROCESS_ROW));
        let height = size(&st, ctx, &memory).1;
        st.stats.performance = Some(smooth_platform::stats::Performance { processes: 100, threads: 1000, handles: 2000, committed: 1, limit: 2 });
        for panel in [&memory, &What::Widget(Island::Cpu)] {
            let dim = size(&st, ctx, panel);
            assert_eq!(dim.1, height + 66.);
            let out = easel.draw(&st, ctx, dim, |ui| draw(ui, panel));
            if panel == &memory {
                assert_eq!(out.body.unwrap().0.h, a.h);
            } else {
                assert_eq!(out.spots.iter().filter(|s| matches!(s.alt, Act::Open(What::Menu(Menu::Program(_))))).count(), TOP);
            }
        }
        let list = easel.draw(&st, ctx, (a.w, h), |ui| body(ui, &memory));
        assert_eq!(list.spots.len(), 10);
        let last = list.spots.last().unwrap();
        assert_eq!(last.r.bottom(), h);
        for act in [&last.act, &last.alt] {
            assert!(matches!(act,Act::Open(What::Menu(Menu::Program(p))) if p == &st.top[9]));
        }
        for by in [By::Cpu, By::Gpu] {
            st.top[0].window = true;
            let out = easel.draw(&st, ctx, (340., 500.), |ui| top(ui, ui.p.area(), by));
            assert!(out.body.is_none());
            assert_eq!(out.spots.len(), 6);
            assert!(matches!(&out.spots[0].act, Act::SwitchProgram(p) if p == &st.top[0]));
            assert!(matches!(&out.spots[0].alt, Act::Open(What::Menu(Menu::Program(p))) if p == &st.top[0]));
        }
    }
    #[test]
    fn rings_open_one_overview_with_only_this_displays_meters() {
        use crate::views::bar;
        use smooth_core::config::Meters;
        let easel = Easel::new();
        let mut st = example();
        let meters = [Island::Gpu, Island::Cpu, Island::Memory, Island::Disk, Island::Network];
        st.cfg.bar.order = meters.into();
        st.cfg.bar.all_screens = true;
        st.displays = [(1, "one"), (2, "two")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.cfg.bar.on_screen("two", |s| s.without.push(Island::Gpu));
        let count = |st: &State| st.islands_on(1).filter(|m| m.meter()).count();
        st.cfg.bar.meters = Meters::Full;
        assert_eq!(count(&st), 5);
        st.cfg.bar.meters = Meters::Together;
        assert_eq!(count(&st), 1);
        assert_eq!(meter_text(&st, Island::Gpu).0, "–");
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920., h: 1080. };
        let strip = |st: &State, ctx: Ctx| {
            let first = st.islands_on(ctx.monitor).find(|m| m.meter()).unwrap();
            easel.draw(st, ctx, bar::size(st, &easel.gfx.shared, ctx, first), |ui| bar::draw(ui, first)).spots
        };
        st.cfg.bar.combine = true;
        assert!(strip(&st, ctx).iter().all(|s| matches!(s.act, Act::Toggle(What::Widget(_)))));
        st.cfg.bar.combine = false;
        for ctx in [ctx, Ctx { w: 610., h: 480., ..ctx }, Ctx { monitor: 2, ..ctx }] {
            let visible = if ctx.monitor == 1 { &meters[..] } else { &meters[1..] };
            st.cfg.bar.meters = Meters::Single;
            let single = strip(&st, ctx);
            assert_eq!(single.len(), 1);
            assert_eq!(single[0].r.w, 38.);
            assert!(matches!(single[0].act, Act::Toggle(What::Meters)));
            let tip = single[0].tip.as_ref().unwrap();
            assert!(crate::views::tabular_tip(tip));
            assert_eq!(tip.lines().count(), visible.len() + 1);
            for (row, &meter) in tip.lines().skip(1).zip(visible) {
                let (name, value) = row.split_once('\t').unwrap();
                assert_eq!(name, crate::views::settings::island_name(meter));
                assert!(!value.is_empty());
            }
            st.cfg.bar.meters = Meters::Together;
            let spots = strip(&st, ctx);
            assert_eq!(spots.len(), visible.len());
            assert!(spots.iter().all(|s| matches!(s.act, Act::Toggle(What::Meters)) && s.tip.is_some()));
            let (a, h) = easel.draw(&st, ctx, size(&st, ctx, &What::Meters), |ui| draw(ui, &What::Meters)).body.unwrap();
            assert!(h <= a.h);
            let cards = easel.draw(&st, ctx, (a.w, h), |ui| body(ui, &What::Meters)).spots;
            assert_eq!(cards.len(), visible.len());
            for (card, &m) in cards.iter().zip(visible) {
                assert!(matches!(card.act, Act::Open(What::Widget(i)) if i==m));
                assert!(card.r.right() <= a.w + 1. && card.r.bottom() <= h);
            }
        }
        st.cfg.bar.memory_alert = true;
        assert_eq!(strip(&st, ctx).len(), 4);
        st.cfg.bar.cpu_alert = true;
        assert_eq!(strip(&st, ctx).len(), 3);
        let start = std::time::Instant::now();
        for seconds in [0, 5, 10] {
            st.cpu_alert.observe(90, 100, false, start + std::time::Duration::from_secs(seconds));
        }
        assert_eq!(strip(&st, ctx).len(), 4);
        assert!(st.visible_islands(ctx.monitor).any(|i| i == Island::Cpu));
        assert!(!st.visible_islands(ctx.monitor).any(|i| i == Island::Memory));
    }
    #[test]
    fn session_controls_do_not_intercept_each_other_or_later_turns() {
        use smooth_core::{agents::SessionEvent, config::Agents};
        let (mut st, easel) = (example(), Easel::new());
        let mut event = SessionEvent::parse(br#"{"agent":"Codex","session_id":"12345678-abcd-4321-9a10-1234567890ab","status":"completed","message":"full text"}"#, "", 100).unwrap();
        assert!(st.session_target(&event).is_none());
        st.apps.push(smooth_platform::apps::App { id: "OpenAI.Codex_2p2nqsd0c76g0!App".into(), name: "Codex".into(), ..Default::default() });
        let add = |st: &mut State, event: &SessionEvent| st.sessions.update(event.clone(), Agents::All, 100);
        add(&mut st, &event);
        event.session_id.replace_range(35.., "c");
        add(&mut st, &event);
        let paint = |st: &State| easel.draw(st, crate::ui::tests::screen(800.), (320., plans_height(st, None)), |ui| body(ui, &What::Widget(Island::Ai))).spots;
        let spots = paint(&st);
        let mut links = vec![];
        let mut batch = vec![];
        let mut copies = 0;
        for button in &spots {
            match &button.act {
                Act::ReadSessions(ids) => batch = ids.clone(),
                Act::LocalSession(id) => {
                    let Some(Act::Url(url)) = st.session_target(st.sessions.get(*id).unwrap()) else { panic!("missing thread") };
                    links.push(url);
                }
                Act::CopySession(id) => {
                    assert_eq!(st.sessions.get(*id).unwrap().message, "full text");
                    copies += 1;
                }
                Act::ReadSession(_) => {}
                _ => continue,
            }
            assert_eq!(spots.iter().filter(|s| s.r.contains(button.r.cx(), button.r.cy())).count(), 1);
        }
        assert_eq!(links, ["codex://threads/12345678-abcd-4321-9a10-1234567890ac", "codex://threads/12345678-abcd-4321-9a10-1234567890ab"]);
        assert_eq!((copies, batch.len()), (2, 2));
        st.folded.insert(tr("Local AI sessions").into());
        assert!(!paint(&st).iter().any(|s| matches!(s.act, Act::ReadSessions(_) | Act::CopySession(_))));
        st.folded.clear();
        event.status = smooth_core::agents::Phase::Working;
        add(&mut st, &event);
        event.status = smooth_core::agents::Phase::Done;
        add(&mut st, &event);
        st.toast = Some(Toast::local(st.sessions.next_alert(Agents::All, 100).unwrap(), 60, 100));
        st.read_sessions(&batch);
        assert_eq!(st.sessions.unread_ids().len(), 1);
        assert!(st.toast.is_some());
        assert!(!paint(&st).iter().any(|s| matches!(s.act, Act::ReadSessions(_))));
    }
    #[test]
    fn long_session_messages_get_a_wrapped_card_instead_of_being_clipped() {
        assert_eq!(session_height(None, 404., ""), 62.);
        assert!(session_height(None, 404., &"详细错误信息 ".repeat(40)) > 62.);
        assert!(session_height(None, 404., &"详细错误信息 ".repeat(200)) <= 220.);
    }
    #[test]
    fn only_unread_results_offer_a_read_receipt() {
        use smooth_core::{agents::SessionEvent, config::Agents};
        let (mut st, easel) = (example(), Easel::new());
        let ctx = crate::ui::tests::screen(800.);
        let paint = |st: &State| easel.draw(st, ctx, (360., plans_height(st, None)), |ui| body(ui, &What::Widget(Island::Ai))).spots;
        for status in ["waiting_approval", "failed", "working"] {
            let raw = format!(r#"{{"agent":"Editor","session_id":"{status}","status":"{status}"}}"#);
            st.sessions.update(SessionEvent::parse(raw.as_bytes(), "", 100).unwrap(), Agents::All, 100);
        }
        let spots = paint(&st);
        let mut actions = spots.iter().filter(|s| matches!(s.act, Act::ReadSession(..)));
        let button = actions.next().unwrap();
        assert!(actions.next().is_none());
        assert_eq!(spots.iter().filter(|s| s.r.contains(button.r.cx(), button.r.cy())).count(), 1);
        let Act::ReadSession(id) = button.act else { unreachable!() };
        assert!(st.sessions.mark_read(id));
        assert!(!paint(&st).iter().any(|s| matches!(s.act, Act::ReadSession(..))));
        assert_eq!(st.sessions.list().count(), 3);
    }
    #[test]
    fn expanding_a_week_leaves_the_next_row_clickable_and_zoom_shows_only_recent_readings() {
        let easel = Easel::new();
        let mut st = example();
        let now = utc(&st);
        let w = Window { seen: 0, label: String::new(), used: 10., length: 7 * DAY, resets_at: now + DAY };
        let mut p = Plan { id: "A".into(), name: "Work".into(), windows: vec![w.clone(), Window { length: 18000, resets_at: now + 3600, ..w.clone() }], seen: now - DAY, ..Default::default() };
        let key = history::key(&p, &w, 0);
        st.limit_history.observe(&p, now, None);
        p.seen = now - 3600;
        p.windows[0].used = 25.;
        st.limit_history.observe(&p, now, None);
        st.accounts.push(p);
        let ctx = Ctx { apps: 0, monitor: 1, w: 1440., h: 540. };
        let paint = |st: &State| easel.draw(st, ctx, (340., plans_height(st, None)), |ui| body(ui, &What::Widget(Island::Ai))).spots;
        let height = plans_height(&st, None);
        assert_eq!(paint(&st).iter().filter(|s| matches!(s.act, Act::Trend(_, false))).count(), 2);
        assert!(!paint(&st).iter().any(|s| matches!(s.act, Act::OpenLimit(_))));
        st.cfg.ai.open.insert("A".into(), "https://example.org/billing?tab=usage".into());
        let spots = paint(&st);
        let link = spots.iter().find(|s| matches!(&s.act, Act::OpenLimit(id) if id == "A")).unwrap();
        assert_eq!(link.tip.as_deref(), Some("https://example.org/billing"));
        assert!(spots.iter().filter(|s| matches!(s.act, Act::Trend(..))).all(|s| s.r.y >= link.r.bottom()));
        st.trend = Some((key, false));
        assert_eq!(plans_height(&st, None), height + TREND);
        let open = paint(&st);
        let toggle = open.iter().find(|s| matches!(s.act,Act::Trend(k,true) if k==key)).unwrap();
        assert!(open.iter().any(|s| matches!(s.act,Act::Trend(k,false) if k!=key) && s.r.y >= toggle.r.bottom()));
        let full = trend_plot(&st, key, &w, now, false);
        assert!(full.reset && full.points.len() == 2 && full.points[1].0 < 1.);
        assert_eq!(full.values.last(), Some(&0.75));
        st.cfg.ai.count = Count::Used;
        st.trend = Some((key, true));
        let zoom = trend_plot(&st, key, &w, now, true);
        assert_eq!(zoom.points.len(), 1);
        assert!((zoom.points[0].0 - 0.8).abs() < 0.001);
        assert_eq!(zoom.values, [0.25]);
        assert!(paint(&st).iter().any(|s| matches!(s.act,Act::Trend(k,false) if k==key)));
    }

    #[test]
    fn empty_limits_can_refresh_without_magpie_and_busy_limits_cannot_repeat() {
        let easel = Easel::new();
        let mut st = example();
        st.cfg.ai.magpie = false;
        st.accounts.clear();
        let ctx = Ctx { apps: 0, monitor: 1, w: 1440., h: 540. };
        let refresh = |st: &State| easel.draw(st, ctx, (340., 280.), |ui| limits(ui, rect(12., 12., 316., 256.))).spots.iter().any(|s| matches!(s.act, Act::RefreshLimits));
        assert!(refresh(&st));
        st.reading_limits = true;
        assert!(!refresh(&st));
        st.reading_limits = false;
        st.cfg.ai.magpie = true;
        st.refreshing_magpie = true;
        assert!(!refresh(&st));
        st.refreshing_magpie = false;
        for cli in &crate::jobs::LIMIT_CLIS {
            st.cli_limits.entry(cli.tool).or_default().busy = true;
            assert!(!refresh(&st));
            st.cli_limits.remove(&cli.tool);
        }
        assert!(refresh(&st));
    }

    #[test]
    fn daily_bars_leave_room_for_hover_and_disappear_when_folded() {
        let easel = Easel::new();
        let mut st = example();
        st.now = Date::new(2026, 12, 25).at(720);
        st.accounts = smooth_core::usage::own(
            r#"[{"name":"A","group":"Team","balance":"$1","currency":"USD","days":{"2026-12-23":1.2,"2026-12-25":0}},
            {"name":"B","group":"Team","balance":"$2"}]"#,
            "local",
            st.now,
        );
        let panel = What::Widget(Island::Ai);
        let ctx = Ctx { apps: 0, monitor: 1, w: 1440., h: 540. };
        let draw = |st: &State| easel.draw(st, ctx, (340., plans_height(st, None)), |ui| body(ui, &panel)).spots;
        let height = plans_height(&st, None);
        let spots = draw(&st);
        let bars = spots.iter().filter(|s| matches!(s.role, Role::Progress)).collect::<Vec<_>>();
        assert_eq!(bars.len(), 3);
        assert_eq!(bars[0].value, 1.);
        assert!(bars[0].tip.as_ref().unwrap().ends_with("1.20 USD"));
        assert!(bars[1].tip.as_ref().unwrap().ends_with("Nothing recorded that day"));
        assert!(bars[2].tip.as_ref().unwrap().ends_with("0.00 USD"));
        assert!(bars.windows(2).all(|w| w[0].r.right() <= w[1].r.x + 0.01));
        assert!(bars.iter().all(|s| s.r.bottom() <= height));
        st.folded.insert("Team".into());
        assert_eq!(draw(&st).len(), 1);
        st.folded.clear();
        st.now += 14 * DAY;
        assert_eq!(plans_height(&st, None), height - 92.);
    }
    #[test]
    fn limits_fit_the_last_warning_and_scroll_only_at_the_screen_edge() {
        let mut st = example();
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let panel = What::Widget(Island::Ai);
        assert_eq!(size(&st, ctx, &panel).1, PAD * 2.0 + 34.0 + 210.0);
        for i in 1..=5 {
            let w = Window { seen: 0, label: String::new(), used: 87.0, resets_at: utc(&st) + 4000, length: 7200 };
            st.accounts.push(Plan { id: i.to_string(), windows: vec![w], spare: 1, ..Default::default() });
            let cards = i as f32 * (26.0 + HEAD + LIMIT + 2.0 * LINE) + (i - 1) as f32 * GAP;
            assert_eq!(plans_height(&st, None), cards);
            assert_eq!(size(&st, ctx, &panel).1, PAD * 2.0 + 34.0 + cards);
        }
        assert_eq!(size(&st, Ctx { h: 520.0, ..ctx }, &panel).1, 430.0);
        st.cfg.ai.accounts.insert("5".into(), Seat::Hidden);
        assert_eq!(plans(&st).count(), 4);
        assert_eq!(size(&st, ctx, &panel).1, PAD * 2.0 + 34.0 + plans_height(&st, None));
    }

    #[test]
    fn the_weather_fits_and_each_day_can_be_chosen() {
        let easel = Easel::new();
        let mut st = example();
        let first = Date::new(2026, 12, 24);
        let day = |i| Day { date: first.add(i), low: -20.0, high: 30.0, sky: Sky::Rain, rain: 100.0, uv: None, sun: None };
        let days: Vec<_> = (0..7).map(day).collect();
        st.weather = Some(Weather { at: (first, 0), temp: 1.0, feels: 1.0, wind: 1.0, humidity: 1.0, sky: Sky::Rain, day: true, air: None, hours: vec![], days });
        for (h, n) in [(1080.0, 7), (540.0, 6), (480.0, 4)] {
            let ctx = Ctx { apps: 10, monitor: 1, w: 960.0, h };
            let (w, tall) = size(&st, ctx, &What::Weather);
            let days: Vec<_> = easel.draw(&st, ctx, (w, tall), |ui| draw(ui, &What::Weather)).spots.into_iter().filter(|s| matches!(s.act, Act::Forecast(_))).collect();
            assert_eq!(days.len(), n, "on {h}");
            assert!(tall <= h - 90.0 && days.iter().all(|d| d.r.bottom() <= tall - PAD + 1.0));
        }
    }

    fn example() -> State {
        let mut st = State::new(Default::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.owner.insert(1, "Player".into());
        st.wins.push(Win { hwnd: 1, title: "Other.exe".into(), aumid: "Player.Id".into(), exe: r"C:\Apps\Player.exe".into(), pid: 1, topmost: false, minimized: false, monitor: 1 });
        for (key, app) in [(1, "Other.exe"), (2, "player.EXE")] {
            st.players.push(Player { key, app: app.into(), playing: key == 1, can_play_pause: true, can_prev: false, can_next: false });
        }
        st
    }

    #[test]
    fn task_progress_only_shows_live_local_windows_and_protects_private_titles() {
        use smooth_platform::tray::{Pace, Progress};
        let (mut st, easel) = (example(), Easel::new());
        let mut ctx = Ctx { apps: 1, monitor: 1, w: 900., h: 400. };
        let what = What::Widget(Island::Progress);
        let island = Island::Progress;
        let shown = |st: &State, ctx: &mut Ctx, grown| crate::layout::islands(st, &easel.gfx.shared, ctx, grown).iter().any(|i| i.0 == island);
        assert!(st.cfg.bar.zone(island).is_none());
        st.cfg.bar.order.retain(|i| i.fixed());
        st.cfg.bar.put(island, Some(smooth_core::config::Zone::Right));
        st.cfg.bar.badges = false;
        st.cfg.bar.apps_on = smooth_core::config::AppsOn::Own;
        (st.main, st.bars) = (1, vec![1, 2]);
        assert!(!shown(&st, &mut ctx, None));
        st.tasks.push(smooth_core::tasks::Task { id: "Player".into(), pinned: false, windows: (1..=10).collect() });
        for hwnd in 2..=9 {
            st.owner.insert(hwnd, "Player".into());
            st.wins.push(Win { hwnd, monitor: if hwnd == 9 { 2 } else { 1 }, ..st.wins[0].clone() });
        }
        st.away.push(8);
        for hwnd in 1..=11 {
            st.progress.insert(hwnd, Progress { percent: hwnd as u8 * 8, pace: [Pace::Going, Pace::Paused, Pace::Failed][hwnd as usize % 3] });
        }
        assert_eq!(st.progress_rows(1).len(), 7);
        assert!(shown(&st, &mut ctx, None));
        assert_eq!(st.progress_rows(2).len(), 1);
        st.progress.insert(9, Progress { percent: 0, pace: Pace::Going });
        assert!(st.progress_rows(2).is_empty());
        st.progress.insert(9, Progress { percent: 1, pace: Pace::Going });
        assert_eq!(st.progress_rows(2).len(), 1);
        let bounds = size(&st, ctx, &what);
        let (area, total) = easel.draw(&st, ctx, bounds, |ui| draw(ui, &what)).body.unwrap();
        assert!(area.h < total && bounds.1 <= ctx.h - 90.);
        assert_eq!(total, 7. * PROGRESS_ROW);
        let list = |st: &State| easel.draw(st, ctx, (area.w, total), |ui| body(ui, &what)).spots;
        let spots = list(&st);
        assert_eq!(spots.len(), 7);
        assert_eq!(spots[0].label, "Other.exe");
        assert!(spots.iter().enumerate().all(|(i, s)| matches!(s.act,Act::Window(h) if h == i as isize+1) && s.r.bottom() <= total));
        st.displays = vec![Display { monitor: 1, key: "private".into(), name: String::new(), mirrors: vec![] }];
        st.cfg.bar.on_screen("private", |s| s.private_previews = true);
        assert!(list(&st).iter().all(|s| !format!("{} {} {:?}", s.label, s.detail, s.tip).contains("Other.exe")));
        st.progress.clear();
        assert!(shown(&st, &mut ctx, Some((island, bounds))));
        assert!(!shown(&st, &mut ctx, None));
        assert!(easel.draw(&st, ctx, size(&st, ctx, &what), |ui| draw(ui, &what)).body.is_none());
    }

    #[test]
    fn shared_executable_does_not_target_another_profile() {
        let mut st = example();
        st.owner.insert(2, "Work".into());
        st.wins.push(Win { hwnd: 2, aumid: "Work.Id".into(), ..st.wins[0].clone() });
        assert!(preview_player(&st, "Player").is_none());
        assert!(preview_player(&st, "Work").is_none());
        st.players[1].app = "Work.Id".into();
        assert!(preview_player(&st, "Player").is_none());
        assert_eq!(preview_player(&st, "Work").unwrap().key, 2);
    }

    #[test]
    fn whole_numbers_have_no_zero_behind_them() {
        assert_eq!([80 << 20, 900 << 20, 3 << 29, 16 << 30].map(bytes), ["80 MB", "900 MB", "1.5 GB", "16 GB"]);
        assert_eq!([0.0, 0.004, 0.06, 0.0999, 0.12].map(share), ["0%", "0.4%", "6%", "10%", "12%"]);
    }

    #[test]
    fn preview_targets_the_owner_even_when_paused() {
        let mut st = example();
        assert_eq!(preview_player(&st, "Player").unwrap().key, 2);
        assert!(preview_player(&st, "Unrelated").is_none());
        for name in ["PLAYER.ID", "player", r"C:\Apps\Player.exe"] {
            st.players[1].app = name.into();
            assert_eq!(preview_player(&st, "Player").unwrap().key, 2);
        }
        st.players.pop();
        assert!(preview_player(&st, "Player").is_none());
    }

    #[test]
    fn preview_has_no_controls_for_ambiguous_disabled_or_read_only_sessions() {
        let mut st = example();
        st.players[0].app = "Player.exe".into();
        assert!(preview_player(&st, "Player").is_none());
        st.players.pop();
        st.cfg.home.media = false;
        assert!(preview_player(&st, "Player").is_none());
        st.cfg.home.media = true;
        st.players[0].can_play_pause = false;
        assert!(preview_player(&st, "Player").is_none());
        st.players[0].can_next = true;
        assert!(preview_player(&st, "Player").is_some());
    }

    #[test]
    fn compact_overflow_keeps_tooltips_actions_and_row_bounds() {
        let mut st = example();
        let ctx = Ctx { w: 720., h: 500., monitor: 1, apps: 1 };
        let easel = Easel::new();
        let panel = What::Widget(Island::Apps);
        st.tasks = (0..8).map(|i| smooth_core::tasks::Task { id: format!("App {i}"), pinned: true, windows: vec![] }).collect();
        let (w, h) = size(&st, ctx, &panel);
        assert_eq!((w, h), (234., 104.));
        let (area, height) = easel.draw(&st, ctx, (w, h), |ui| draw(ui, &panel)).body.unwrap();
        assert_eq!(area.h, height);
        let out = easel.draw(&st, ctx, (area.w, height), |ui| body(ui, &panel));
        assert_eq!(out.spots.len(), 7);
        for (i, s) in out.spots.iter().enumerate() {
            assert_eq!(s.tip.as_ref(), Some(&s.label));
            assert!(matches!(&s.act, Act::App(id) if *id == format!("App {}", i + 1)));
            assert!(matches!(&s.alt, Act::Open(What::Menu(Menu::App(_)))));
            assert_eq!((s.r.cx(), s.r.cy()), ((i % 5) as f32 * 42. + 21., (i / 5) as f32 * 40. + 20.));
        }
    }
    #[test]
    fn portrait_columns_fit_the_frame_and_keep_actions_reachable() {
        let mut st = example();
        let ctx = Ctx { w: 1024., h: 700., monitor: 1, apps: 1 };
        let panel = What::Windows("Player".into());
        let plain = size(&st, ctx, &panel);
        st.preview_aspects.insert(1, 9. / 16.);
        let portrait = size(&st, ctx, &panel);
        assert!(portrait.0 < plain.0 && portrait.1 == plain.1);
        let out = Easel::new().draw(&st, ctx, portrait, |ui| draw(ui, &panel));
        let frame = out.thumbs[0].1;
        assert!((frame.w / frame.h - 9. / 16.).abs() < 0.01);
        assert_eq!(frame.cx(), portrait.0 * 0.5);
        let controls: Vec<_> = out.spots.iter().filter(|s| matches!(s.act, Act::Minimize(..) | Act::Topmost(..) | Act::CloseWindow(_))).collect();
        assert_eq!(controls.len(), 3);
        assert!(controls.iter().all(|b| b.r.x >= 0. && b.r.right() <= portrait.0 && b.r.bottom() < frame.y));
        assert!(controls.windows(2).all(|b| b[1].r.right() < b[0].r.x));
        st.owner.insert(2, "Player".into());
        st.wins.push(Win { hwnd: 2, ..st.wins[0].clone() });
        let both = size(&st, ctx, &panel);
        assert_eq!(both.0, plain.0 + portrait.0 - 20.);
        let cards = Easel::new().draw(&st, ctx, both, |ui| draw(ui, &panel));
        assert!(cards.thumbs[0].1.right() < cards.thumbs[1].1.x && cards.thumbs[1].1.right() < both.0);
        st.displays = vec![Display { monitor: 1, key: "private".into(), name: String::new(), mirrors: vec![] }];
        st.cfg.bar.on_screen("private", |s| s.private_previews = true);
        assert_eq!(size(&st, ctx, &panel).0, 2. * plain.0 - 20.);
        assert!(Easel::new().draw(&st, ctx, both, |ui| draw(ui, &panel)).thumbs.is_empty());
    }
    #[test]
    fn compact_previews_keep_actions_and_only_offer_safe_titles() {
        let (mut st, easel) = (example(), Easel::new());
        let ctx = Ctx { w: 1024., h: 700., monitor: 1, apps: 1 };
        let panel = What::Windows("Player".into());
        st.owner.insert(2, "Player".into());
        st.wins.push(Win { hwnd: 2, ..st.wins[0].clone() });
        st.preview_aspects.insert(2, 9. / 16.);
        let plain = size(&st, ctx, &panel);
        let before = easel.draw(&st, ctx, plain, |ui| draw(ui, &panel));
        st.cfg.bar.tight_previews = true;
        st.cfg.bar.preview_names = false;
        let tight = size(&st, ctx, &panel);
        assert!(tight.0 < plain.0 && tight.1 < plain.1);
        let out = easel.draw(&st, ctx, tight, |ui| draw(ui, &panel));
        assert_eq!(out.thumbs.len(), 2);
        assert!(out.thumbs[0].1.h > before.thumbs[0].1.h);
        assert!(out.thumbs[0].1.right() < out.thumbs[1].1.x);
        for &(hwnd, frame) in &out.thumbs {
            let card = out.spots.iter().find(|s| matches!(s.act, Act::Window(h) if h == hwnd)).unwrap();
            assert_eq!(card.tip.as_deref(), Some("Other.exe"));
            let buttons: Vec<_> = out.spots.iter().filter(|s| matches!(s.act, Act::Minimize(h, _) | Act::Topmost(h, ..) | Act::CloseWindow(h) if h == hwnd)).collect();
            assert_eq!(buttons.len(), 3);
            assert!(buttons.iter().all(|s| s.r.bottom() < frame.y && s.r.x >= card.r.x && s.r.right() <= card.r.right()));
        }
        st.displays = vec![Display { monitor: 1, key: "private".into(), name: String::new(), mirrors: vec![] }];
        st.cfg.bar.on_screen("private", |s| s.private_previews = true);
        let out = easel.draw(&st, ctx, size(&st, ctx, &panel), |ui| draw(ui, &panel));
        assert!(out.thumbs.is_empty());
        assert!(out.spots.iter().all(|s| !s.tip.as_deref().unwrap_or("").contains("Other.exe")));
    }
    #[test]
    fn preview_uses_each_console_icon_except_on_private_displays() {
        let (mut st, easel) = (example(), Easel::new());
        let ctx = Ctx { w: 900., h: 640., monitor: 1, apps: 1 };
        let id = r"C:\Windows\System32\cmd.exe";
        let panel = What::Windows(id.into());
        st.wins[0].exe = id.into();
        st.wins.push(Win { hwnd: 2, ..st.wins[0].clone() });
        for h in [1, 2] {
            st.owner.insert(h, id.into());
        }
        st.displays = vec![Display { monitor: 1, key: "desk".into(), name: String::new(), mirrors: vec![] }];
        for list in [true, false] {
            st.cfg.bar.preview_list = list;
            for private in [false, true] {
                st.cfg.bar.on_screen("desk", |s| s.private_previews = private);
                st.wanted.borrow_mut().clear();
                easel.draw(&st, ctx, size(&st, ctx, &panel), |ui| draw(ui, &panel));
                for w in &st.wins {
                    assert_eq!(st.wanted.borrow().contains(&crate::icons::window_key(w, id)), !private);
                }
            }
        }
    }
    #[test]
    fn preview_cards_close_and_switch_the_window_under_the_pointer() {
        let easel = Easel::new();
        let mut st = example();
        let ctx = Ctx { w: 610., h: 480., monitor: 1, apps: 1 };
        let panel = What::Windows("Player".into());
        for h in 2..=4 {
            st.owner.insert(h, "Player".into());
            st.wins.push(Win { hwnd: h, ..st.wins[0].clone() });
        }
        st.wins[1].title = "Northern Lights – The Quiet Hours — Live session recording".into();
        st.wins[2].minimized = true;
        for (target, expected) in [(None, vec![1, 2, 3, 4]), (Some(2), vec![2]), (Some(3), vec![3])] {
            st.preview_one = target;
            let (w, h) = size(&st, ctx, &panel);
            assert!(w <= ctx.w && h <= ctx.h - 90.);
            let out = easel.draw(&st, ctx, (w, h), |ui| draw(ui, &panel));
            assert_eq!(out.thumbs.iter().map(|t| t.0).collect::<Vec<_>>(), expected);
            for (hwnd, r) in out.thumbs {
                assert!(r.x >= 0. && r.y >= 0. && r.right() <= w && r.bottom() <= h - TRANSPORT);
                let card = out.spots.iter().find(|s| matches!(s.act,Act::Window(x) if x==hwnd)).unwrap();
                assert_eq!(card.tip.as_ref(), (hwnd == 2).then_some(&st.wins[1].title));
                assert!(out.spots.iter().any(|s| matches!(s.act,Act::CloseWindow(x) if x==hwnd)));
                assert!(out.spots.iter().any(|s| matches!(s.act,Act::Topmost(x,1,true) if x==hwnd)));
                assert_eq!(out.spots.iter().any(|s| matches!(s.act,Act::Minimize(x,1) if x==hwnd)), hwnd != 3);
            }
        }
    }

    #[test]
    fn preview_scaling_keeps_controls_and_every_page_in_bounds() {
        let (mut st, easel) = (example(), Easel::new());
        let ctx = Ctx { w: 610., h: 480., monitor: 1, apps: 1 };
        let what = What::Windows("Player".into());
        for hwnd in 2..=13 {
            st.owner.insert(hwnd, "Player".into());
            st.wins.push(Win { hwnd, ..st.wins[0].clone() });
        }
        for (scale, dimensions, cols) in [(50, (115., 85.), 4), (100, PREVIEW, 2), (180, (414., 306.), 1), (300, (690., 510.), 1)] {
            for compact in [false, true] {
                st.cfg.bar.tight_previews = compact;
                st.cfg.bar.preview_size = scale;
                assert_eq!(preview_size(&st.cfg.bar), dimensions);
                assert_eq!(preview_grid(&st, ctx, 13).0, cols);
                let (_, pages, _) = preview_range(&st, ctx, "Player");
                let bounds = size(&st, ctx, &what);
                assert!(bounds.0 < ctx.w && bounds.1 <= ctx.h - 90.);
                let mut seen = vec![];
                for page in 0..pages {
                    st.preview_page = page;
                    assert_eq!(size(&st, ctx, &what), bounds);
                    let out = easel.draw(&st, ctx, bounds, |ui| draw(ui, &what));
                    assert!(out.spots.iter().all(|s| s.r.x >= 0. && s.r.y >= 0. && s.r.right() <= bounds.0 && s.r.bottom() <= bounds.1));
                    seen.extend(out.thumbs.iter().map(|t| t.0));
                }
                assert_eq!(seen, (1..=13).collect::<Vec<_>>());
            }
        }
    }
    #[test]
    fn title_list_pages_keep_actions_without_requesting_live_windows() {
        let (mut st, easel) = (example(), Easel::new());
        let ctx = Ctx { w: 354., h: 480., monitor: 1, apps: 1 };
        let what = What::Windows("Player".into());
        st.cfg.bar.preview_list = true;
        st.cfg.bar.preview_size = 300;
        for hwnd in 2..=16 {
            st.owner.insert(hwnd, "Player".into());
            st.wins.push(Win { hwnd, title: "Long title ".repeat(16), ..st.wins[0].clone() });
            st.preview_aspects.insert(hwnd, 0.6);
        }
        let (_, pages, count) = preview_range(&st, ctx, "Player");
        assert_eq!((pages, count), (3, 6));
        let bounds = size(&st, ctx, &what);
        st.cfg.bar.tight_previews = true;
        st.cfg.bar.preview_names = false;
        assert_eq!(size(&st, ctx, &what), bounds);
        assert!(bounds.0 <= ctx.w);
        let mut seen = Vec::new();
        for page in 0..pages {
            st.preview_page = page;
            assert_eq!(size(&st, ctx, &what), bounds);
            let out = easel.draw(&st, ctx, bounds, |ui| draw(ui, &what));
            assert!(out.thumbs.is_empty());
            let mut bottom = 0.;
            for spot in &out.spots {
                let Act::Window(h) = spot.act else { continue };
                assert!(spot.r.y >= bottom && spot.r.bottom() <= bounds.1 - PAGER - TRANSPORT);
                bottom = spot.r.bottom();
                if h > 1 {
                    assert_eq!(spot.tip.as_deref(), Some(st.wins[h as usize - 1].title.as_str()));
                }
                assert!(out.spots.iter().any(|s| matches!(s.act, Act::CloseWindow(x) if x == h) && s.r.right() <= spot.r.right()));
                seen.push(h);
            }
        }
        assert_eq!(seen, (1..=16).collect::<Vec<_>>());
    }
    #[test]
    fn preview_pages_reach_every_window_and_clamp_after_closing() {
        let easel = Easel::new();
        let mut st = example();
        let ctx = Ctx { w: 610., h: 480., monitor: 1, apps: 1 };
        let what = What::Windows("Player".into());
        for hwnd in 2..=21 {
            st.owner.insert(hwnd, "Player".into());
            st.wins.push(Win { hwnd, topmost: hwnd == 21, ..st.wins[0].clone() });
        }
        let (_, pages, count) = preview_range(&st, ctx, "Player");
        assert_eq!((pages, count), (6, 4));
        let bounds = size(&st, ctx, &what);
        let mut seen = vec![];
        for page in 0..pages {
            st.preview_page = page;
            assert_eq!(size(&st, ctx, &what), bounds);
            let out = easel.draw(&st, ctx, bounds, |ui| draw(ui, &what));
            assert_eq!(out.spots.iter().any(|s| matches!(s.act,Act::PreviewPage(i) if i>page)), page + 1 < pages);
            assert_eq!(out.spots.iter().any(|s| matches!(s.act,Act::PreviewPage(i) if i<page)), page > 0);
            for (hwnd, r) in out.thumbs {
                assert!(r.h > 40. && r.bottom() <= bounds.1 - PAGER - TRANSPORT);
                let pin = out.spots.iter().find(|s| matches!(s.act,Act::Topmost(h,1,on) if h==hwnd && on==(h!=21))).unwrap();
                let minimize = out.spots.iter().find(|s| matches!(s.act,Act::Minimize(h,1) if h==hwnd)).unwrap();
                assert!(minimize.r.right() < pin.r.x && minimize.r.bottom() <= r.y);
                let close = out.spots.iter().find(|s| matches!(s.act,Act::CloseWindow(h) if h==hwnd)).unwrap();
                assert!(pin.r.right() < close.r.x && pin.r.bottom() <= r.y);
                seen.push(hwnd);
            }
        }
        assert_eq!(seen, (1..=21).collect::<Vec<_>>());
        st.wins.pop();
        assert_eq!(preview_range(&st, ctx, "Player"), (4, 5, 4));
        st.cfg.bar.split = true;
        st.cfg.bar.strip_distance = Some(24.);
        let (_, pages, _) = preview_range(&st, ctx, "Player");
        let bounds = size(&st, ctx, &what);
        let from = rect(205., ctx.h - 64., 200., 40.);
        let preview = crate::layout::above(&st, ctx, from, bounds, 10.);
        assert!(preview.y >= crate::layout::strip_on(&st, smooth_core::config::Edge::Top) && preview.bottom() < ctx.h - crate::layout::strip(&st));
        let mut seen = Vec::new();
        for page in 0..pages {
            st.preview_page = page;
            let out = easel.draw(&st, ctx, bounds, |ui| draw(ui, &what));
            for (hwnd, r) in out.thumbs {
                assert!(r.h > 40. && r.bottom() <= bounds.1 - PAGER - TRANSPORT);
                seen.push(hwnd);
            }
        }
        assert_eq!(seen, (1..=20).collect::<Vec<_>>());
    }
    #[test]
    fn hidden_and_stale_plans_are_not_recommended() {
        let mut st = example();
        let now = utc(&st);
        for (i, used) in [96., 40., 10., 5.].into_iter().enumerate() {
            let w = Window { seen: 0, label: String::new(), used, resets_at: now + 600, length: 7200 };
            st.accounts.push(Plan { id: format!("magpie:{i}"), name: format!("P{i}"), maker: "Magpie".into(), seen: if i == 2 { now - 4000 } else { now }, windows: vec![w], ..Default::default() });
        }
        st.last_provider = Some("magpie:0".into());
        st.cfg.ai.accounts.insert("magpie:3".into(), Seat::Hidden);
        st.folded.insert("Magpie".into());
        let rows = plan_rows(&st, None);
        assert!(matches!(rows.as_slice(),[(_,PlanRow::Suggest(s)),(_,PlanRow::Group("Magpie",3,false))] if s.contains("P1")));
        assert_eq!(plans_height(&st, None), 24. + GAP + 34.);
        st.folded.clear();
        assert_eq!(plan_rows(&st, None).len(), 5);
    }
    #[test]
    fn preview_reserves_one_row_per_app_and_respects_screen_height() {
        let mut st = example();
        let mut ctx = Ctx { w: 1366.0, h: 768.0, monitor: 1, apps: 1 };
        let what = What::Windows("Player".into());
        let height = size(&st, ctx, &what).1;
        st.cfg.home.media = false;
        assert_eq!(height, size(&st, ctx, &what).1 + TRANSPORT);
        st.cfg.home.media = true;
        ctx.h = 300.0;
        assert_eq!(size(&st, ctx, &what).1, 210.0);
    }

    #[test]
    fn minimized_windows_have_a_picture_too_unless_they_play() {
        use windows::Win32::System::WinRT::*;
        // The compositor wants one on its thread.
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        let gfx = smooth_compose::Gfx::new().unwrap();
        let ctx = Ctx { w: 1920.0, h: 1080.0, monitor: 1, apps: 1 };
        let what = What::Windows("Player".into());
        let shown = |st: &State| {
            let (w, h) = size(st, ctx, &what);
            let mut list = vec![];
            gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                p.inner(rect(0.0, 0.0, w, h), |p| {
                    let mut ui = Ui::new(p, st, ctx);
                    draw(&mut ui, &what);
                    list = ui.out.thumbs.iter().map(|t| t.0).collect();
                })
            })
            .unwrap();
            list
        };
        let mut st = example();
        let open = shown(&st);
        st.wins.iter_mut().for_each(|w| w.minimized = true);
        assert!(!open.is_empty());
        assert_eq!(shown(&st), open);
        // The cover of what plays says more than the window did.
        let app = st.wins[0].aumid.clone();
        st.players[1].app = app.clone();
        st.cover = Some((std::sync::Arc::new(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }), smooth_compose::Bitmap::new(1, 1, vec![255; 4]), None));
        st.track = Some(smooth_platform::media::Track {
            revision: 1,
            app,
            title: "Song".into(),
            artist: String::new(),
            cover: None,
            playing: true,
            rate: 1.,
            position: 0.0,
            duration: 0.0,
            at: std::time::Instant::now(),
            can_next: true,
            can_prev: true,
            can_seek: false,
            shuffle: None,
            repeat: None,
            sources: 1,
            source: None,
        });
        // Session and track updates may arrive in either order.
        assert_eq!(shown(&st), [1]);
        st.players[1].playing = true;
        assert!(shown(&st).is_empty());
        // A paused session may keep its old artwork even after changing tabs.
        st.track.as_mut().unwrap().playing = false;
        assert_eq!(shown(&st), [1]);
        st.track.as_mut().unwrap().playing = true;
        st.owner.insert(2, "Player".into());
        st.wins.push(Win { hwnd: 2, monitor: 2, ..st.wins[0].clone() });
        assert_eq!(shown(&st), [1, 2]);
        assert_eq!(preview_player(&st, "Player").unwrap().key, 2);
        st.wins[1].title = "SONG – Player".into();
        assert_eq!(shown(&st), [1]);
        st.wins[0].title = "Song – lyrics".into();
        assert_eq!(shown(&st), [1, 2]);
        st.wins[0].title = "Mail".into();
        st.away.push(2);
        assert_eq!(shown(&st), [1]);
        st.away.clear();
        st.preview_one = Some(2);
        assert!(shown(&st).is_empty());
        st.track.as_mut().unwrap().title = "A hidden tab".into();
        assert_eq!(shown(&st), [2]);
        st.preview_one = None;
        st.bars = vec![1, 2];
        st.cfg.bar.apps_on = smooth_core::config::AppsOn::Own;
        assert_eq!(shown(&st), [1]);
    }
}
