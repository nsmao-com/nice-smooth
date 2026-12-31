//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::applist::{self, Row};
use smooth_core::config::{AppsAs, StartAt, StartSize};
use smooth_core::i18n::tr;
use smooth_core::start::{Section, Target, Tile, Zone};
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const TILE: f32 = 92.0;
const COLUMN: f32 = 604.0 / 6.0;
const HEADER: f32 = 38.0;
const FOLDER_COLS: usize = 4;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
pub fn page_rows(height: f32) -> usize {
    ((height / ROW).floor() as usize).max(1)
}
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;
/// What stands above the recent files and all apps.
const HEADING: f32 = 34.0;
const FILE: f32 = 48.0;
/// All apps as a list: a letter, and an app or a folder.
const LETTER: f32 = 30.0;
const APP: f32 = 42.0;
const AZ: &str = "A–Z";

/// How many apps are next to each other, how many rows of pins there are before one has to scroll, and how many of all apps.
fn shape(st: &State) -> (usize, usize, f32) {
    match st.cfg.search.start_size {
        StartSize::Small => (5, 2, 1.4),
        StartSize::Normal => (6, 3, 2.4),
        StartSize::Large => (8, 4, 3.4),
    }
}
/// How many pins are next to each other, in Start itself and in a folder.
pub fn cols(st: &State, ctx: Ctx, folder: bool) -> usize {
    if folder {
        FOLDER_COLS
    } else {
        let available = (ctx.w - 24. - 2. * PAD).max(TILE);
        ((available / TILE).floor() as usize).clamp(1, shape(st).0)
    }
}
/// The apps listed below the pins.
fn listed(st: &State) -> Vec<&smooth_platform::apps::App> {
    let s = &st.cfg.search;
    st.apps.iter().filter(|a| s.all_apps && !a.uninstall_only && !s.hidden.contains(&a.id)).collect()
}
fn recent_grid(st: &State, monitor: isize) -> bool {
    st.cfg.search.recent_grid() && !st.private_previews(monitor)
}

/// Keep the normal name order (including aliases) for all unvisited apps.
fn grid_apps(st: &State, monitor: isize) -> Vec<&smooth_platform::apps::App> {
    let mut apps = listed(st);
    if !st.cfg.search.aliases.is_empty() {
        apps.sort_by_cached_key(|a| applist::order(st.cfg.search.name_for(&a.id, &a.name)));
    }
    if recent_grid(st, monitor) && !st.screen.recent_apps.is_empty() {
        let rank: std::collections::HashMap<_, _> = st.screen.recent_apps.iter().enumerate().map(|(i, id)| (id.as_str(), i)).collect();
        apps.sort_by_cached_key(|a| rank.get(a.id.as_str()).copied().unwrap_or(usize::MAX));
    }
    apps
}
fn categories(st: &State, monitor: isize) -> Vec<(&'static str, Vec<&smooth_platform::apps::App>)> {
    use applist::Category::*;
    let mut groups = std::collections::BTreeMap::new();
    for a in grid_apps(st, monitor) {
        // A browser used to launch a web app is not the web app's identity.
        let exe = if a.shared { String::new() } else { smooth_platform::util::file_stem(&a.target) };
        let category = applist::category(&a.name, &a.english, &exe, &a.id);
        groups.entry(category).or_insert_with(Vec::new).push(a);
    }
    groups
        .into_iter()
        .map(|(group, apps)| {
            let name = match group {
                Productivity => tr("Productivity"),
                Communication => tr("Communication"),
                Browsers => tr("Web browsers"),
                Creativity => tr("Creativity"),
                Development => tr("Developer tools"),
                Entertainment => tr("Entertainment"),
                Tools => tr("System tools"),
                Other => tr("Other apps"),
            };
            (name, apps)
        })
        .collect()
}
/// The same as a list.
fn rows(st: &State) -> Vec<Row> {
    let apps: Vec<(&str, &str)> = listed(st).iter().map(|a| (st.cfg.search.name_for(&a.id, &a.name), if st.cfg.search.folders { a.folder.as_str() } else { "" })).collect();
    applist::rows(&apps, &st.open_folders)
}
fn row_height(r: &Row) -> f32 {
    if matches!(r, Row::Letter(_)) {
        LETTER
    } else {
        APP
    }
}
/// The letters all apps begin with, and how far down each of them is.
pub fn letters(st: &State, ctx: Ctx) -> Vec<(char, f32)> {
    let monitor = ctx.monitor;
    let columns = cols(st, ctx, false);
    let mut y = pins_height(st, columns, usize::MAX) + recent_height(st, monitor) + HEADING;
    match st.cfg.search.apps_as {
        AppsAs::Categories => vec![],
        AppsAs::Grid if recent_grid(st, monitor) => vec![],
        AppsAs::Grid => applist::letters(grid_apps(st, monitor).iter().map(|a| st.cfg.search.name_for(&a.id, &a.name))).into_iter().map(|(l, i)| (l, y + (i / columns) as f32 * TILE)).collect(),
        AppsAs::List => {
            let mut out = vec![];
            for r in rows(st) {
                if let Row::Letter(l) = r {
                    out.push((l, y));
                }
                y += row_height(&r);
            }
            out
        }
    }
}
fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

/// Of the pins with their heading, up to that many rows of them.
fn pins_height(st: &State, columns: usize, most: usize) -> f32 {
    if !st.cfg.search.pinned {
        return 0.0;
    }
    let sections = st.start_pins().sections();
    let height: f32 = sections.iter().map(|s| section_height(s, columns, sections.len() > 1)).sum();
    height.min(HEADER + most as f32 * TILE)
}
fn section_height(s: &Section, cols: usize, grouped: bool) -> f32 {
    let rows = s.len.div_ceil(cols);
    HEADER
        + if rows == 0 && grouped {
            if s.id == 0 {
                0.
            } else {
                HEADER
            }
        } else {
            rows.max(1) as f32 * TILE
        }
}
fn recent_height(st: &State, monitor: isize) -> f32 {
    let files = recent(st, monitor).len().div_ceil(2) as f32 * FILE;
    let apps = if recent_apps(st, monitor).is_empty() { 0. } else { TILE };
    if files + apps > 0. {
        HEADING + files + apps
    } else {
        0.
    }
}
fn hidden_header(st: &State) -> f32 {
    if st.cfg.search.all_apps && !st.cfg.search.hidden.is_empty() {
        HEADING
    } else {
        0.
    }
}
fn category_height(st: &State, ctx: Ctx, mut rows: usize) -> f32 {
    let (mut h, c) = (HEADING, cols(st, ctx, false));
    for (_, apps) in categories(st, ctx.monitor) {
        if rows == 0 {
            break;
        }
        let n = apps.len().div_ceil(c).min(rows);
        h += HEADING + n as f32 * TILE;
        rows -= n;
    }
    h
}
fn list_height(st: &State, ctx: Ctx) -> f32 {
    let columns = cols(st, ctx, false);
    let apps = match st.cfg.search.apps_as {
        _ if listed(st).is_empty() => hidden_header(st),
        AppsAs::Grid => HEADING + listed(st).len().div_ceil(columns) as f32 * TILE,
        AppsAs::List => HEADING + rows(st).iter().map(row_height).sum::<f32>(),
        AppsAs::Categories => category_height(st, ctx, usize::MAX),
    };
    pins_height(st, columns, usize::MAX) + recent_height(st, ctx.monitor) + apps
}
/// The first rows of pins, the recent files, and enough of all apps to see that there is more below.
fn shown_height(st: &State, ctx: Ctx) -> f32 {
    let (_, pins, apps) = shape(st);
    let shown = match st.cfg.search.apps_as {
        _ if listed(st).is_empty() => hidden_header(st),
        AppsAs::Categories => category_height(st, ctx, apps as usize),
        _ => HEADING + apps * TILE,
    };
    pins_height(st, cols(st, ctx, false), pins) + recent_height(st, ctx.monitor) + shown
}

fn panel_height(preferred: f32, room: f32, percent: u8, minimum: f32) -> f32 {
    if percent == 0 {
        return preferred;
    }
    let avail = room.max(0.0);
    (avail * f32::from(percent) / 100.0).round().max(minimum).min(avail)
}

/// Use the same height when search changes the width. The compact result card
/// needs 292 units for six actions, plus the search field, footer and padding.
fn custom_height(st: &State, ctx: Ctx, preferred: f32) -> f32 {
    let percent = st.cfg.search.start_height;
    if percent == 0 {
        return preferred;
    }
    let room = match st.cfg.search.start_position(&st.cfg.bar) {
        StartAt::Button | StartAt::Dock => crate::layout::popover_room(st, ctx),
        StartAt::Bottom => {
            let (top, bottom) = bottom_bounds(st, ctx);
            bottom - top
        }
        StartAt::Middle => ctx.h - (2. * crate::layout::deepest(st, ctx.monitor)).max(120.),
        _ => crate::layout::room(st, ctx),
    };
    panel_height(preferred, room, percent, 420.)
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let (w, h) = if !st.cfg.search.fixed_start && searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        (800.0f32.min(ctx.w - 24.0), custom_height(st, ctx, PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD))
    } else {
        rest(st, ctx)
    };
    if st.cfg.search.start_at == StartAt::Bottom {
        let (top, bot) = bottom_bounds(st, ctx);
        (w, h.min((bot - top).max(0.)))
    } else {
        (w, h)
    }
}

fn bottom_bounds(st: &State, ctx: Ctx) -> (f32, f32) {
    use smooth_core::config::{Edge, Island};
    let pad = |edge| {
        if st.cfg.bar.split || st.edge_for(ctx.monitor, Island::Apps) == edge {
            (crate::layout::band(st, ctx.monitor, edge) + 8.0).max(12.0)
        } else {
            12.0
        }
    };
    (pad(Edge::Top), ctx.h - pad(Edge::Bottom))
}

pub fn bottom(st: &State, ctx: Ctx, s: (f32, f32)) -> Rect {
    let (top, bot) = bottom_bounds(st, ctx);
    let x = crate::layout::middle(ctx, s).x;
    rect(x, (bot - s.1).max(top), s.0, s.1)
}

fn fixed_size(size: StartSize, ctx: Ctx, room: f32) -> (f32, f32) {
    let (w, h): (f32, f32) = match size {
        StartSize::Small => (640.0, 540.0),
        StartSize::Normal => (720.0, 636.0),
        StartSize::Large => (840.0, 740.0),
    };
    // The longest app card has three launch actions, two pins and uninstall.
    let min_h = CARD + 6.0 * LINE + 2.0 * PAD + 48.0 + 12.0 + 12.0 + 20.0;
    (w.min(ctx.w - 24.0), h.max(min_h).min(room))
}

/// While nothing is looked for.
fn rest(st: &State, ctx: Ctx) -> (f32, f32) {
    // In the middle of the screen it leaves the bar alone.
    let room = if st.cfg.bar.split {
        crate::layout::popover_room(st, ctx)
    } else if st.cfg.search.start_at == StartAt::Middle {
        ctx.h - (2.0 * crate::layout::deepest(st, ctx.monitor)).max(120.0)
    } else {
        ctx.h - 24.0
    };
    if st.cfg.search.fixed_start {
        let floating = matches!(st.cfg.search.start_position(&st.cfg.bar), StartAt::Button | StartAt::Dock);
        let room = if floating { room.min(crate::layout::popover_room(st, ctx)) } else { room };
        let (w, h) = fixed_size(st.cfg.search.start_size, ctx, room);
        return (w, custom_height(st, ctx, h));
    }
    let w = 2.0 * PAD + shape(st).0 as f32 * COLUMN;
    let h = (PAD + 48.0 + 12.0 + shown_height(st, ctx) + 10.0 + 40.0 + PAD).min(room);
    (w.min(ctx.w - 24.0), custom_height(st, ctx, h))
}
fn vertical_bounds(st: &State, ctx: Ctx, height: f32) -> (f32, f32) {
    use smooth_core::config::Edge;
    let bar = &st.cfg.bar;
    let space = (ctx.h - height - 24.).max(0.);
    let clearance = |edge| crate::layout::band(st, ctx.monitor, edge) + 8. - 12.;
    let edge = st.edge_for(ctx.monitor, smooth_core::config::Island::Apps);
    let low = if bar.split || edge == Edge::Top { clearance(Edge::Top) } else { 0. };
    let high = if bar.split || edge == Edge::Bottom { clearance(Edge::Bottom) } else { 0. };
    let fit = (space / (low + high)).min(1.);
    (12. + low * fit, 12. + space - high * fit)
}
/// Where it is in the middle of the screen. The field stays where it is when typing turns Start into search.
pub fn middle(st: &State, ctx: Ctx, s: (f32, f32)) -> Rect {
    let rest = rest(st, ctx);
    let (m, top) = (crate::layout::middle(ctx, s), crate::layout::middle(ctx, rest).y);
    // Preserve the exact original placement, including small-screen behaviour.
    if st.cfg.search.start_y == 0 && !st.cfg.bar.dock() && crate::layout::deepest(st, ctx.monitor) == crate::layout::strip(st) {
        return rect(m.x, top.min(ctx.h - s.1 - 12.0).max(12.0), s.0, s.1);
    }
    let t = f32::from(st.cfg.search.start_y) / 100.;
    let (lo, hi) = vertical_bounds(st, ctx, rest.1);
    let end = if t < 0. { lo } else { hi };
    let y = top + (end - top) * t.abs();
    let (min_y, max_y) = vertical_bounds(st, ctx, s.1);
    rect(m.x, y.round().min(max_y).max(min_y), s.0, s.1)
}

/// Show feedback here only when Start has replaced the pill on this screen.
fn level_hint(st: &State, monitor: isize) -> Option<(char, String)> {
    if crate::overlay::grows_from(st, &What::Start, monitor) != Some(smooth_core::config::Island::Pill) {
        return None;
    }
    let (glyph, level) = match st.pill(monitor) {
        Pill::Volume => (super::bar::volume_glyph(st), if st.sound.muted { 0. } else { st.sound.volume }),
        Pill::Light => (g::SUN, st.light?.0),
        _ => return None,
    };
    Some((glyph, super::bar::percent(level)))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut top = a.cut_top(48.0);
    if let Some(id) = &st.edit_app {
        let cancel_rect = top.cut_right(36.0).center(36.0, 36.0);
        top.cut_right(4.0);
        let save_rect = top.cut_right(36.0).center(36.0, 36.0);
        top.cut_right(4.0);
        ui.field(top, Field::AppName, &st.app_name(id), Some(g::EDIT), 15.0);
        ui.icon_button(save_rect, g::CHECK, tr("Save"), Act::Submit(Field::AppName)).tip = Some(tr("Save").into());
        ui.icon_button(cancel_rect, g::CLOSE, tr("Cancel"), Act::CancelAppName).tip = Some(tr("Cancel").into());
    } else {
        let hint = level_hint(st, ui.ctx.monitor).filter(|_| top.w >= 282.);
        if let Some((glyph, label)) = hint {
            let r = top.cut_right(94.);
            top.cut_right(8.);
            ui.p.fill(r, 14., c.track);
            let mut b = r.inset(12., 0.);
            ui.p.icon(glyph, b.cut_left(20.), 16., c.text);
            b.cut_left(4.);
            ui.center(&label, b, 14., 600, c.text);
        }
        ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    }
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    ui.out.body = Some((a, list_height(st, ui.ctx)));

    // From the right. The first one behind a menu, so that no single click turns the computer off.
    let mut buttons =
        vec![(g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))), (g::LOCK, tr("Lock"), Act::Session(Session::Lock)), (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into()))];
    if st.cfg.search.this_pc {
        buttons.push((g::SCREEN, tr("This PC"), Act::Url(crate::search::THIS_PC.into())));
    }
    if st.cfg.search.places {
        // By the names Windows has for them, wherever they are.
        buttons.extend(
            [(g::PICTURE, tr("Pictures"), "shell:My Pictures"), (g::DOWNLOAD, tr("Downloads"), "shell:Downloads"), (g::FILE, tr("Documents"), "shell:Personal")]
                .map(|(gl, l, at)| (gl, l, Act::Url(at.into()))),
        );
    }
    let n = buttons.len() as f32;
    let bw = ((foot.w - 40.0).max(0.0) / n).min(40.0);
    let sz = (bw - 4.0).max(0.);
    let me = foot.cut_left((foot.w - bw * n).min(260.0));
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    let hit_w = if st.hide_user {
        ui.p.fill(pic, 15., c.track);
        ui.p.icon(g::PERSON, pic, 16., c.text);
        pic.w.min(me.w)
    } else {
        let name = Some(st.cfg.general.name.trim()).filter(|n| !n.is_empty()).unwrap_or(&st.user);
        match st.user_picture.as_ref().and_then(|p| st.icon(p)) {
            Some(b) => ui.p.image(&b, pic, 15.0, 1.0),
            None => {
                ui.p.fill(pic, 15.0, c.accent);
                let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
                ui.center(&initial, pic, 13.5, 600, c.on_accent);
            }
        }
        ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
        (pic.w + 18. + ui.p.measure(name, 13., 600)).min(me.w)
    };
    ui.spot(rect(me.x, me.y, hit_w, me.h).inset(0., 1.), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in buttons {
        let b = foot.cut_right(bw);
        ui.icon_button(b.center(sz, sz), gl, l, act);
    }
}
fn recent_apps(st: &State, monitor: isize) -> Vec<&smooth_platform::apps::App> {
    let search = &st.cfg.search;
    if !search.recent_apps || st.private_previews(monitor) {
        return vec![];
    }
    let pins = search.pinned.then(|| st.start_pins());
    let mut seen = std::collections::HashSet::new();
    let mut row = Vec::new();
    let visits = &st.screen.recent_apps;
    let fallback = visits.is_empty().then(|| st.screen.lately());
    for id in visits.iter().map(String::as_str).chain(fallback.into_iter().flatten()) {
        if !seen.insert(id) || pins.as_ref().is_some_and(|p| p.contains(id)) || st.owner.values().any(|app| app == id) {
            continue;
        }
        if let Some(app) = st.app(id).filter(|a| !a.uninstall_only && !search.hidden.contains(&a.id)) {
            row.push(app);
            if row.len() == shape(st).0 {
                break;
            }
        }
    }
    row
}

fn recent(st: &State, monitor: isize) -> &[(String, String)] {
    if st.cfg.search.recent && !st.private_previews(monitor) {
        &st.recent[..st.recent.len().min(6)]
    } else {
        &[]
    }
}

fn app_icon(ui: &Ui, r: Rect, id: &str) {
    ui.picture(&IconRef::App(id.into()), r);
}

pub const MAX_ICON_SIZE: f32 = 48.;

pub fn icon_size(size: StartSize) -> f32 {
    match size {
        StartSize::Small => 32.0,
        StartSize::Normal => 40.0,
        StartSize::Large => 48.0,
    }
}

/// The icon inside the clickable area, also the origin of a folder opening.
pub fn tile_icon(spot: Rect, size: StartSize) -> Rect {
    let s = icon_size(size);
    rect(spot.cx() - s * 0.5, spot.y + 32.0 - s * 0.5, s, s)
}

pub fn folder_radius(r: Rect) -> f32 {
    (r.w / 40.0) * 11.5
}

fn folder_icon<'a>(ui: &Ui, r: Rect, apps: impl Iterator<Item = &'a str> + Clone) {
    if !ui.p.sees(r.inset(-4.0, -4.0)) {
        return;
    }
    folder_plate(ui.p, &ui.c, r, folder_radius(r));
    let preview = apps.take(4);
    let count = preview.clone().count();
    for (i, id) in preview.enumerate() {
        app_icon(ui, miniature(r, count, i), id);
    }
}

pub fn drag_icon(ui: &Ui, tile: &Tile) {
    let side = icon_size(ui.st.cfg.search.icon_size);
    let r = ui.p.area().center(side, side);
    match tile {
        Tile::App(id) => app_icon(ui, r, id),
        Tile::Folder(id) => {
            if let Some(f) = ui.st.cfg.bar.start_pins.as_ref().and_then(|p| p.folder(*id)) {
                folder_icon(ui, r, f.apps.iter().map(String::as_str));
            }
        }
    }
}

pub fn folder_size(st: &State, ctx: Ctx) -> (f32, f32) {
    let count = st.start_folder().map_or(0, |f| f.apps.len());
    let rows = count.div_ceil(FOLDER_COLS).clamp(1, 3);
    let height = 80.0 + TILE * rows as f32;
    (436.0, height.min(size(st, ctx).1 - 32.0))
}

pub fn folder(ui: &mut Ui) {
    let Some(f) = ui.st.start_folder() else { return };
    let mut a = ui.p.area().inset(PAD, PAD);
    let header = a.cut_top(38.0);
    if ui.st.field == Some(Field::FolderName) {
        ui.field(header.inset(24.0, 0.0), Field::FolderName, tr("Folder name"), None, 16.0);
    } else {
        let width = (ui.p.measure(&f.name, 16.0, 600) + 32.0).clamp(72.0, header.w);
        let title = header.center(width, header.h);
        let s = ui.spot(title, &f.name, 12.0, Act::EditFolder(f.id));
        s.tip = Some(tr("Rename").into());
        ui.center(&f.name, title.inset(8.0, 0.0), 16.0, 600, ui.c.text);
    }
    a.cut_top(6.0);
    ui.out.body = Some((a, TILE * f.apps.len().div_ceil(FOLDER_COLS).max(1) as f32));
}

pub fn folder_body(ui: &mut Ui) {
    let Some(f) = ui.st.start_folder() else { return };
    let mut a = ui.p.area();
    grid(ui, &mut a, Some(f.id));
}

fn truncated_tip(ui: &Ui, hit: Rect, name: &str, size: f32, available: f32) -> Option<String> {
    (ui.p.sees(hit) && ui.p.measure(name, size, 400) > available).then(|| name.to_owned())
}

fn tile_name(ui: &Ui, r: Rect, name: &str) {
    ui.center(name, rect(r.x + 5.0, r.bottom() - 31.0, r.w - 10.0, 20.0), 12.0, 400, ui.c.text);
}

/// Draw both the static tiles and their individual layers during a drag.
pub fn paint_tile(ui: &Ui, r: Rect, tile: &Tile, group: Option<&str>) {
    let q = r.inset(4.0, 3.0);
    let icon = tile_icon(q, ui.st.cfg.search.icon_size);
    let pins = ui.st.cfg.bar.start_pins.as_ref();
    match (tile, group) {
        (Tile::App(id), None) => {
            app_icon(ui, icon, id);
            tile_name(ui, r, &ui.st.start_name(id));
        }
        (Tile::App(id), Some(held)) => {
            folder_icon(ui, icon, [id.as_str(), held].into_iter());
            let base = tr("New folder");
            let name = pins.map_or_else(|| base.to_owned(), |p| p.folder_name(base));
            tile_name(ui, r, &name);
        }
        (Tile::Folder(id), _) => {
            let Some(f) = pins.and_then(|p| p.folder(*id)) else { return };
            folder_icon(ui, icon, f.apps.iter().map(String::as_str).chain(group));
            tile_name(ui, r, &f.name);
        }
    }
    if group.is_some() {
        ui.p.stroke(q.inset(1.0, 1.0), 15.0, 2.0, ui.c.accent);
    }
}

fn section_head(ui: &mut Ui, mut r: Rect, id: u32, name: &str, up: bool, down: bool, editing: bool) {
    let c = ui.c;
    r = r.inset(4., 3.);

    if editing {
        let save = tr("Save");
        let cancel = tr("Cancel");
        let save_r = r.cut_right(30.).center(30., 30.);
        r.cut_right(4.);
        let cancel_r = r.cut_right(30.).center(30., 30.);
        r.cut_right(8.);

        ui.field(r, Field::SectionName, tr("Group name"), None, 13.);
        ui.icon_button(cancel_r, g::CLOSE, cancel, Act::CancelSection).tip = Some(cancel.into());
        ui.icon_button(save_r, g::CHECK, save, Act::Submit(Field::SectionName)).tip = Some(save.into());
        return;
    }

    if id == 0 {
        let title = tr("Pinned");
        let label = tr("New group");
        let title_need = (ui.p.measure(title, 13., 600) + 24.).min(r.w * 0.55);
        let max_btn_w = (r.w - title_need - 8.).max(36.).min(r.w);
        let btn_w = (ui.p.measure(label, 13., 600) + 46.).min(max_btn_w).max(0.);
        let btn_r = r.cut_right(btn_w).inset(0., 1.);
        r.cut_right(8.);

        ui.text(title, r.inset(8., 0.), 13., 600, c.dim);
        ui.button(btn_r, Some(g::ADD), label, Kind::Quiet, Act::EditSection(0));
        return;
    }

    let del_r = r.cut_right(28.).center(28., 28.);
    let down_r = if down {
        r.cut_right(2.);
        Some(r.cut_right(28.).center(28., 28.))
    } else {
        None
    };
    let up_r = if up {
        r.cut_right(2.);
        Some(r.cut_right(28.).center(28., 28.))
    } else {
        None
    };
    r.cut_right(8.);

    let spot_w = (ui.p.measure(name, 13., 600) + 40.).min(r.w).max(0.);
    let spot_r = r.cut_left(spot_w);
    ui.spot(spot_r, name, 10., Act::EditSection(id)).tip = Some(name.into());

    let mut inner = spot_r.inset(8., 0.);
    if inner.w >= 18. {
        let icon_r = inner.cut_right(14.).center(12., 12.);
        inner.cut_right(6.);
        ui.p.icon(g::EDIT, icon_r, 12., c.dim);
    }
    ui.text(name, inner, 13., 600, c.dim);

    if let Some(up_r) = up_r {
        let tip = tr("Move up");
        ui.icon_button(up_r, g::UP, tip, Act::ShiftSection(id, -1)).tip = Some(tip.into());
    }
    if let Some(down_r) = down_r {
        let tip = tr("Move down");
        ui.icon_button(down_r, g::DOWN, tip, Act::ShiftSection(id, 1)).tip = Some(tip.into());
    }
    let del_tip = tr("Remove group and keep apps");
    ui.icon_button(del_r, g::DELETE, del_tip, Act::RemoveSection(id)).tip = Some(del_tip.into());
}

fn insertion_mark(ui: &mut Ui, area: Rect, before: Option<Rect>, after: Option<Rect>) {
    let Some((edge_x, cell)) = after.map(|r| (r.x, r)).or_else(|| before.map(|r| (r.right(), r))) else {
        ui.chosen(area.inset(3., 2.), 10., 0.14);
        return;
    };

    let w = 3.;
    let h = (cell.h * 0.5).clamp(20., 48.).min((area.h - 4.).max(4.));
    let min_x = area.x + 2.;
    let max_x = (area.right() - w - 2.).max(min_x);
    let x = (edge_x - w * 0.5).clamp(min_x, max_x);
    let min_y = area.y + 2.;
    let max_y = (area.y + area.h - h - 2.).max(min_y);
    let y = (cell.cy() - h * 0.5).clamp(min_y, max_y);

    ui.p.fill(rect(x, y, w, h), 1.5, ui.c.accent);
}

fn empty_section(ui: &mut Ui, r: Rect) {
    ui.text(tr("Drop apps here"), r.inset(10., 0.), 12., 400, ui.c.faint);
}

/// Each heading owns its padding, so adjacent empty groups are distinct
/// destinations even when both have the same first tile index.
pub fn pin_zone(out: &Out, x: f32, y: f32) -> Option<Zone> {
    let cell = out.pin_cells.iter().enumerate().find(|(_, r)| r.contains(x, y)).map(|(i, r)| Zone::at(i, (x - r.x) / r.w, (y - r.y) / r.h));
    if out.pin_sections.is_empty() {
        return cell;
    }
    let (_, s) = out.pin_sections.iter().find(|(r, _)| r.contains(x, y))?;
    Some(match cell {
        Some(Zone::Between(edge)) => Zone::Place(s.id, edge.saturating_sub(s.start).min(s.len)),
        Some(over) => over,
        None => Zone::Place(s.id, s.len),
    })
}

fn grid(ui: &mut Ui, a: &mut Rect, folder: Option<u32>) {
    let st = ui.st;
    let cols = cols(st, ui.ctx, folder.is_some());
    let drag = st.pin_drag.as_ref().filter(|d| d.folder == folder);
    let pins = st.start_pins();
    let tiles = pins.tiles(folder).unwrap_or_default();
    if folder.is_some() {
        tile_rows(ui, a, &tiles, cols, drag.is_some(), false);
    } else {
        let groups = pins.sections();
        let grouped = groups.len() > 1;
        // Keep the tile spots first, in flat order, as expected by Ctrl+arrow.
        let mut heads = vec![];
        for (index, s) in groups.iter().enumerate() {
            let mut area = a.cut_top(section_height(s, cols, grouped));
            if grouped {
                ui.out.pin_sections.push((area, s.clone()));
            }
            let head = area.cut_top(HEADER);
            heads.push((index, head, s));
            if s.len == 0 && !grouped {
                ui.text(tr("Right-click an app to pin it here"), area.inset(6.0, 0.0), 13.0, 400, ui.c.faint);
            } else if s.len == 0 && s.id != 0 {
                empty_section(ui, area);
            } else {
                tile_rows(ui, &mut area, &tiles[s.start..s.start + s.len], cols, drag.is_some(), grouped);
            }
        }
        for (i, head, s) in heads {
            section_head(ui, head, s.id, &s.name, i > 1, i + 1 < groups.len(), st.edit_section == Some(s.id));
        }
    }
    if let Some(d) = drag {
        if let Some(r) = ui.out.pin_cells.get(d.gap).filter(|_| d.target == Target::Insert) {
            ui.chosen(r.inset(5.0, 4.0), 16.0, 0.13);
        }
        if let Target::Place(id, at) = d.target {
            if let Some((area, s)) = ui.out.pin_sections.iter().find(|(_, s)| s.id == id) {
                let cells = &ui.out.pin_cells[s.start..s.start + s.len];
                insertion_mark(ui, *area, at.checked_sub(1).and_then(|i| cells.get(i)).copied(), cells.get(at).copied());
            }
        }
    }
}

fn tile_rows(ui: &mut Ui, a: &mut Rect, tiles: &[Tile], cols: usize, dragging: bool, grouped: bool) {
    let st = ui.st;
    for row in tiles.chunks(cols) {
        for (i, r) in a.cut_top(TILE).columns(cols, 0.0).into_iter().enumerate() {
            if grouped && i >= row.len() {
                break;
            }
            ui.out.pin_cells.push(r);
            let Some(tile) = row.get(i) else { continue };
            if dragging {
                continue;
            }
            let q = r.inset(4.0, 3.0);
            let act = Act::StartTile(tile.clone());
            match tile {
                Tile::App(id) => {
                    let name = st.start_name(id);
                    let tip = truncated_tip(ui, q, &name, 12., r.w - 10.);
                    let spot = ui.spot(q, &name, 16.0, act);
                    spot.alt = Act::Open(What::Menu(Menu::StartApp(id.clone())));
                    spot.tip = tip;
                }
                Tile::Folder(id) => {
                    let Some(f) = st.cfg.bar.start_pins.as_ref().and_then(|p| p.folder(*id)) else { continue };
                    let s = ui.spot(q, &f.name, 16.0, act);
                    s.alt = Act::Open(What::Menu(Menu::StartFolder(*id)));
                    s.detail = tr("Folder").into();
                    s.tip = Some(f.name.clone());
                }
            }
            paint_tile(ui, r, tile, None);
        }
    }
}

pub fn body(ui: &mut Ui) {
    if searching(ui.st) {
        return result_rows(ui);
    }
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if st.cfg.search.pinned {
        grid(ui, &mut a, None);
    }
    let apps = recent_apps(st, ui.ctx.monitor);
    let files = recent(st, ui.ctx.monitor);
    if !apps.is_empty() || !files.is_empty() {
        ui.text(tr("Recent"), a.cut_top(HEADING).inset(6.0, 0.0), 13.0, 600, c.dim);
        if !apps.is_empty() {
            app_row(ui, a.cut_top(TILE), &apps);
        }
        for row in files.chunks(2) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(FILE).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
    // The list takes a moment after the start.
    let has_apps = !listed(st).is_empty();
    if !has_apps && hidden_header(st) == 0. {
        return;
    }
    let mut top = a.cut_top(HEADING).inset(6.0, 0.0);
    let recent_order = recent_grid(st, ui.ctx.monitor);
    let show_order = has_apps && st.cfg.search.apps_as == AppsAs::Grid && !st.private_previews(ui.ctx.monitor);
    let show_letters = has_apps && !recent_order && st.cfg.search.apps_as != AppsAs::Categories;
    if show_letters {
        let w = ui.p.measure(AZ, 12.0, 600) + 20.0;
        let az = top.cut_right(w).center(w, 24.0);
        ui.spot(az, tr("Go to a letter"), 9.0, Act::Open(What::Menu(Menu::Letters))).tip = Some(tr("Go to a letter").into());
        ui.center(AZ, az, 12.0, 600, c.dim);
    }
    if !st.cfg.search.hidden.is_empty() {
        if show_letters {
            top.cut_right(4.0);
        }
        let label = format!("{} {}", tr("Hidden apps"), st.cfg.search.hidden.len());
        let w = (ui.p.measure(&label, 13.0, 600) + 24.0).min(top.w * 0.5);
        let r = top.cut_right(w).center(w, 28.0);
        ui.button(r, None, &label, Kind::Quiet, Act::Open(What::Menu(Menu::HiddenApps)));
    }
    let title = tr("All apps");
    if show_order {
        let (by_name, recent) = (tr("By name"), tr("Recent"));
        let title_w = ui.p.measure(title, 13., 600).ceil() + 2.;
        let item_w = ui.p.measure(by_name, 12.5, 600).max(ui.p.measure(recent, 12.5, 600)).ceil() + 20.;
        let width = item_w * 2. + 6.;
        if top.w >= title_w + 10. + width {
            let title_rect = top.cut_left(title_w);
            top.cut_left(10.);
            let order = |on| Act::Set(std::rc::Rc::new(move |cfg| cfg.search.recent_first = on));
            ui.segments(top.cut_left(width).center(width, 28.), &[(by_name.into(), !recent_order, order(false)), (recent.into(), recent_order, order(true))]);
            top = title_rect;
        }
    }
    ui.text(title, top, 13.0, 600, c.dim);
    if st.cfg.search.apps_as == AppsAs::List {
        return list(ui, a);
    }
    if st.cfg.search.apps_as == AppsAs::Categories {
        for (name, apps) in categories(st, ui.ctx.monitor) {
            let mut heading = a.cut_top(HEADING).inset(8., 0.);
            heading.cut_top(6.);
            ui.right(&apps.len().to_string(), heading.cut_right(40.), 12., 400, c.dim);
            ui.text(name, heading, 13., 600, c.text);
            for row in apps.chunks(cols(st, ui.ctx, false)) {
                app_row(ui, a.cut_top(TILE), row);
            }
        }
        return;
    }
    for row in grid_apps(st, ui.ctx.monitor).chunks(cols(st, ui.ctx, false)) {
        app_row(ui, a.cut_top(TILE), row);
    }
}

fn app_row(ui: &mut Ui, area: Rect, apps: &[&smooth_platform::apps::App]) {
    let st = ui.st;
    for (app, r) in apps.iter().zip(area.columns(cols(st, ui.ctx, false), 0.0)) {
        let q = r.inset(4.0, 3.0);
        let name = st.cfg.search.name_for(&app.id, &app.name);
        let tip = truncated_tip(ui, q, name, 12., r.w - 10.);
        let spot = ui.spot(q, name, 16.0, Act::Launch(app.id.clone()));
        spot.alt = Act::Open(What::Menu(Menu::StartApp(app.id.clone())));
        spot.tip = tip;
        app_icon(ui, tile_icon(q, st.cfg.search.icon_size), &app.id);
        tile_name(ui, r, name);
    }
}

fn list(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let all = listed(st);
    for row in rows(st) {
        let r = a.cut_top(row_height(&row)).inset(2.0, 1.0);
        let (pic, text) = {
            let s = match st.cfg.search.icon_size {
                StartSize::Small => 20.0,
                StartSize::Normal => 26.0,
                StartSize::Large => 32.0,
            };
            (rect(r.x + 23.0 - s * 0.5, r.cy() - s * 0.5, s, s), rect(r.x + 48.0, r.y, r.w - 60.0, r.h))
        };
        match row {
            Row::Letter(l) => {
                ui.spot(rect(r.x + 6.0, r.y, 36.0, r.h), &l.to_string(), 9.0, Act::Open(What::Menu(Menu::Letters))).detail = tr("Go to a letter").into();
                ui.text(&l.to_string(), r.inset(18.0, 0.0), 12.5, 600, c.dim);
            }
            Row::Folder { name, count, open } => {
                let tip = truncated_tip(ui, r, &name, 13., text.w - 80.);
                let spot = ui.spot(r, &name, 12.0, Act::AppFolder(name.clone()));
                spot.role = Role::Toggle(open);
                spot.tip = tip;
                ui.p.icon(g::FOLDER, pic, 20.0, c.accent);
                ui.p.icon(if open { g::UP } else { g::DOWN }, rect(r.right() - 34.0, r.y, 24.0, r.h), 11.0, c.dim);
                ui.right(&count.to_string(), rect(r.right() - 84.0, r.y, 46.0, r.h), 12.0, 400, c.faint);
                ui.text(&name, rect(text.x, r.y, text.w - 80.0, r.h), 13.0, 400, c.text);
            }
            Row::App { at, inside } => {
                let app = all[at];
                let by = if inside { 32.0 } else { 0.0 };
                let r = rect(r.x + by, r.y, r.w - by, r.h);
                let name = st.cfg.search.name_for(&app.id, &app.name);
                let tip = truncated_tip(ui, r, name, 13., text.w - by);
                let spot = ui.spot(r, name, 12.0, Act::Launch(app.id.clone()));
                spot.alt = Act::Open(What::Menu(Menu::StartApp(app.id.clone())));
                spot.tip = tip;
                app_icon(ui, pic.offset(by, 0.0), &app.id);
                ui.text(name, rect(text.x + by, r.y, text.w - by, r.h), 13.0, 400, c.text);
            }
        }
    }
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut foot = a.cut_bottom(20.0);
    let selected = st.results.get(st.selected);
    let is_copy = selected.is_some_and(|h| matches!(h.act, Act::Copy(_)));
    let extra = selected.and_then(|h| {
        h.more.iter().find_map(|(_, _, act)| match act {
            Act::Admin(_) => Some(("Ctrl + Enter", tr("As administrator"))),
            Act::Copy(_) if matches!(h.icon, IconRef::File(_)) => Some(("Ctrl + Shift + C", tr("Copy the path"))),
            _ => None,
        })
    });
    for (key, what) in [Some(("Enter", if is_copy { tr("Copy") } else { tr("Open") })), extra, Some(("↑ ↓", tr("Choose"))), Some(("Esc", tr("Close")))].into_iter().flatten() {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let caption = ui.p.measure(what, 11.5, 400) + 18.0;
        if foot.w < w + 7.0 + caption {
            continue;
        }
        let k = foot.cut_left(w);
        ui.plate(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        ui.text(what, foot.cut_left(caption), 11.5, 400, c.faint);
    }
    let total = st.results.len();
    if total > page_rows(a.h - 12.) {
        let count = format!("{} / {total}", st.selected + 1);
        if foot.w >= ui.p.measure(&count, 11.5, 400) + 8. {
            ui.right(&count, foot, 11.5, 400, c.faint);
        }
    }
    a.cut_bottom(12.0);
    let side = a.cut_right(a.w * 0.4);
    a.cut_right(14.0);
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Search));
        return;
    }
    ui.out.body = Some((a, total as f32 * ROW));
    result_card(ui, side);
}

fn result_rows(ui: &mut Ui) {
    let mut a = ui.p.area();
    let (st, c) = (ui.st, ui.c);
    for (i, h) in st.results.iter().enumerate() {
        let r = a.cut_top(ROW);
        let q = r.inset(0.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 13.0, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        // All rows participate in keyboard navigation, only visible ones need measuring.
        if !ui.p.sees(q) {
            continue;
        }
        let mut r = q.inset(10.0, 0.0);
        ui.picture(&h.icon, r.cut_left(30.0).center(28.0, 28.0));
        r.cut_left(12.0);
        let w = ui.p.measure(h.kind, 11.5, 400) + 4.0;
        ui.right(h.kind, r.cut_right(w), 11.5, 400, c.faint);
        r.cut_right(8.0);
        if h.sub.is_empty() {
            ui.text(&h.title, r, 13.5, 600, c.text);
        } else {
            ui.text(&h.title, rect(r.x, r.y + 5.0, r.w, 20.0), 13.5, 600, c.text);
            ui.text(&h.sub, rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, c.dim);
        }
    }
}

fn result_card(ui: &mut Ui, mut side: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(h) = st.results.get(st.selected) else { return };
    ui.card(side);
    let compact = (st.cfg.search.fixed_start || st.cfg.search.start_height > 0 || st.cfg.search.start_at == StartAt::Bottom) && side.h < CARD + LINE * h.more.len() as f32;
    if compact {
        side = side.inset(14.0, 10.0);
        ui.center(&h.title, side.cut_top(22.0), 15.0, 600, c.text);
        side.cut_top(8.0);
    } else {
        side = side.inset(14.0, 16.0);
        let file = matches!(h.icon, IconRef::File(_));
        let pic = side.cut_top(if file { 76.0 } else { 62.0 });
        match &h.icon {
            IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
            i => ui.picture(i, pic.center(58.0, 58.0)),
        }
        side.cut_top(10.0);
        ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
        ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
        side.cut_top(12.0);
    }
    let label = if matches!(h.act, Act::Copy(_)) { tr("Copy") } else { tr("Open") };
    ui.button(side.cut_top(if compact { 32.0 } else { 36.0 }), None, label, Kind::Primary, Act::Result(st.selected));
    if compact {
        side.cut_top(6.0);
    }
    for (gl, l, act) in &h.more {
        if side.h < LINE {
            break;
        }
        side.cut_top(2.0);
        let mut r = side.cut_top(32.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::Config;

    fn desktop(monitor: isize) -> Ctx {
        Ctx { monitor, ..crate::ui::tests::screen(900.) }
    }

    fn state(cfg: Config) -> State {
        State::new(cfg, smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None })
    }

    #[test]
    fn private_start_keeps_only_the_account_button() {
        use crate::ui::tests::{screen, Easel};
        let mut st = state(Config::default());
        let e = Easel::new();
        let account = |st: &State| e.draw(st, screen(768.), (640., 540.), draw).spots.into_iter().find(|s| matches!(&s.act, Act::Url(u) if u=="ms-settings:yourinfo")).unwrap();
        st.user = "Example Person".into();
        let named = account(&st);
        assert!(named.r.w > 30. && named.r.w < 260.);
        st.cfg.general.name = "Nickname".into();
        st.hide_user = true;
        let hidden = account(&st);
        assert_eq!((hidden.r.x, hidden.r.w), (named.r.x, 30.));
        assert_eq!(hidden.label, tr("Account settings"));
    }
    #[test]
    fn this_pc_works_independently_of_personal_folders_and_remains_searchable() {
        use crate::ui::tests::{screen, Easel};
        let mut st = state(Config::default());
        let e = Easel::new();
        let is_pc = |a: &Act| matches!(a, Act::Url(u) if u == crate::search::THIS_PC);
        assert!(st.cfg.search.this_pc);
        for enabled in [true, false] {
            st.cfg.search.this_pc = enabled;
            for places in [true, false] {
                st.cfg.search.places = places;
                for width in [320., 640.] {
                    let out = e.draw(&st, screen(768.), (width, 540.), draw);
                    let pc = out.spots.iter().find(|s| is_pc(&s.act));
                    assert_eq!(pc.is_some(), enabled);
                    let mut footer: Vec<_> = out.spots.iter().filter(|s| s.label != tr("Search apps, files and the web") && s.r.y > 400.).collect();
                    assert_eq!(footer.len(), 4 + usize::from(enabled) + 3 * usize::from(places));
                    footer.sort_by(|a, b| a.r.x.total_cmp(&b.r.x));
                    assert!(footer.windows(2).all(|w| w[0].r.right() <= w[1].r.x));
                }
            }
        }
        assert!(is_pc(&crate::search::results(&st, "this pc")[0].act));
    }
    #[test]
    fn levels_leave_the_query_and_result_targets_in_place() {
        use crate::ui::tests::{screen, Easel};
        use std::time::{Duration, Instant};
        let mut st = state(Config::default());
        st.cfg.search.start_at = StartAt::Pill;
        st.field = Some(Field::Search);
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("notes"));
        st.results = crate::search::results(&st, "notes");
        let e = Easel::new();
        let ctx = screen(768.);
        let spots = |st: &State| e.draw(st, ctx, size(st, ctx), draw).spots.into_iter().map(|s| s.r).collect::<Vec<_>>();
        let before = spots(&st);
        let until = Instant::now() + Duration::from_secs(60);
        st.volume_until = Some(until);
        st.sound.volume = 0.72;
        st.sound.muted = false;
        let hint = |st: &State| level_hint(st, ctx.monitor);
        assert_eq!(hint(&st).unwrap().1, super::super::bar::percent(0.72));
        let during = spots(&st);
        assert_eq!(before[0].w - during[0].w, 102.);
        assert_eq!(before[1..], during[1..]);
        st.sound.muted = true;
        assert_eq!(hint(&st), Some((g::MUTE, super::super::bar::percent(0.))));
        st.cfg.bar.floating_panels = true;
        assert!(hint(&st).is_none());
        st.cfg.bar.floating_panels = false;
        st.cfg.search.start_at = StartAt::Apps;
        assert!(hint(&st).is_none());
        st.cfg.search.start_at = StartAt::Pill;
        st.volume_until = Some(Instant::now());
        st.light = Some((0.45, until));
        assert_eq!(hint(&st), Some((g::SUN, super::super::bar::percent(0.45))));
        st.light = None;
        assert_eq!(spots(&st), before);
        assert_eq!(st.draft(Field::Search), "notes");
        assert_eq!(st.field, Some(Field::Search));
    }
    #[test]
    fn named_sections_keep_real_tile_indices_and_make_empty_rows_drop_targets() {
        use crate::ui::tests::{screen, Easel};
        use smooth_core::start::{Drag, StartPins};
        let mut st = state(Config::default());
        let easel = Easel::new();
        let mut pins = StartPins::from_bar(&["a".into(), "b".into(), "c".into(), "d".into()]);
        let app = |id: &str| Tile::App(id.into());
        let long = "开发 · Tools für die tägliche Arbeit ".repeat(6);
        let one = pins.name_section(0, &long).unwrap();
        let two = pins.name_section(0, "Work").unwrap();
        pins.group(&app("b"), &app("c"), "Tools");
        pins.place(&Tile::Folder(1), one, 0);
        pins.place(&app("d"), one, 1);
        st.cfg.bar.start_pins = Some(pins.clone());
        st.apps.push(smooth_platform::apps::App { id: "a".into(), name: "Alpha".into(), ..Default::default() });
        let ctx = screen(600.);
        let paint = |st: &State| easel.draw(st, ctx, (size(st, ctx).0 - 2. * PAD, list_height(st, desktop(1))), body);
        for size in [StartSize::Small, StartSize::Normal, StartSize::Large] {
            st.cfg.search.start_size = size;
            let out = paint(&st);
            assert_eq!(out.pin_cells.len(), 3);
            assert_eq!(out.pin_sections.len(), 3);
            for (spot, tile) in out.spots.iter().zip(pins.tiles(None).unwrap()) {
                assert!(matches!(&spot.act,Act::StartTile(t) if *t==tile));
            }
            let title = out.spots.iter().find(|s| matches!(s.act,Act::EditSection(id) if id==one)).unwrap();
            assert_eq!(title.tip.as_deref(), Some(long.trim()));
            let down = out.spots.iter().find(|s| matches!(s.act,Act::ShiftSection(id,1) if id==one)).unwrap();
            assert!(title.r.right() <= down.r.x);
            let f = out.pin_cells[1];
            assert_eq!(pin_zone(&out, f.cx(), f.cy()), Some(Zone::Over(1)));
            assert_eq!(pin_zone(&out, f.x + 2., f.cy()), Some(Zone::Place(one, 0)));
            let empty = out.pin_sections[2].0;
            let zone = pin_zone(&out, empty.cx(), empty.bottom() - 5.);
            assert_eq!(zone, Some(Zone::Place(two, 0)));
            assert_eq!(letters(&st, desktop(1))[0].1, empty.bottom() + HEADING);
            let mut d = Drag::new(&pins, None, &app("a")).unwrap();
            d.aim(zone, false);
            st.pin_drag = Some(d);
            assert_eq!(paint(&st).pin_cells, out.pin_cells);
            let mut moved = pins.clone();
            assert!(st.pin_drag.take().unwrap().finish(&mut moved, "Folder"));
            assert_eq!(moved.sections()[2].len, 1);
            st.edit_section = Some(one);
            assert!(paint(&st).spots.iter().any(|s| matches!(s.act, Act::Submit(Field::SectionName))));
            st.edit_section = None;
        }
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("Alpha"));
        st.results = crate::search::results(&st, "Alpha");
        assert!(st.results.iter().any(|hit| hit.title == "Alpha"));
        assert!(paint(&st).pin_sections.is_empty());
    }

    #[test]
    fn results_beyond_the_first_page_can_be_chosen_and_learned() {
        use crate::search;
        use crate::ui::tests::{screen, Easel};
        let mut st = state(Config::default());
        st.apps = (0..18).map(|n| smooth_platform::apps::App { id: format!("id{n}"), name: format!("Choice {n:02}"), ..Default::default() }).collect();
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("c"));
        st.results = search::results(&st, "c");
        let at = st.results.iter().position(|h| h.title == "Choice 17").unwrap();
        assert!(at >= ROWS);
        st.selected = at;
        let (ctx, easel) = (screen(768.), Easel::new());
        let page = easel.draw(&st, ctx, size(&st, ctx), draw);
        let (area, total) = page.body.unwrap();
        assert!(total > area.h && area.h < ROW * (at as f32));
        assert!(page.spots.iter().any(|s| matches!(s.act, Act::Result(n) if n == at)));
        let out = easel.draw(&st, ctx, (area.w, total), body);
        assert_eq!(out.spots.len(), st.results.len());
        assert_eq!(out.ring.unwrap().0, out.spots[at].r);
        assert!(matches!(out.spots[at].act, Act::Result(n) if n == at));
        assert!(matches!(&out.spots[at].alt, Act::Open(What::Menu(Menu::StartApp(id))) if id == "id17"));
        let chosen = &st.results[at];
        st.habits.learn("c", search::habit(chosen).unwrap(), smooth_platform::util::now());
        let ranked = search::results(&st, "c");
        assert_eq!(ranked[0].title, "Choice 17");
        assert_eq!(search::reselect(&ranked, at, Some(chosen)), 0);
    }

    #[test]
    fn bottom_center_tracks_the_lower_edge_not_the_button_or_search_height() {
        use smooth_core::config::Edge;
        let mut st = state(Config::parse("[search]\nstart_at='bottom'\nstart_y=-100"));
        assert_eq!(st.cfg.search.start_at, StartAt::Bottom);
        st.taskbar_pins = (0..20).map(|i| i.to_string()).collect();
        for (edge, split) in [(Edge::Top, false), (Edge::Bottom, false), (Edge::Top, true)] {
            st.cfg.bar.edge = edge;
            st.cfg.bar.split = split;
            for (w, h) in [(1920., 1080.), (960., 540.)] {
                let ctx = Ctx { apps: 0, monitor: 0, w, h };
                for fixed in [false, true] {
                    st.cfg.search.fixed_start = fixed;
                    for query in ["", "notes"] {
                        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new(query));
                        let panel = bottom(&st, ctx, size(&st, ctx));
                        let lower = if split || edge == Edge::Bottom { crate::layout::band(&st, 0, Edge::Bottom) + 8. } else { 12. };
                        assert!((panel.bottom() - (h - lower)).abs() <= 0.5);
                        assert!((panel.cx() - w / 2.).abs() <= 0.5);
                        assert!(panel.y >= if split || edge == Edge::Top { crate::layout::band(&st, 0, Edge::Top) } else { 12. });
                    }
                }
            }
        }
    }

    #[test]
    fn start_vertical_position_respects_both_edges_and_keeps_search_aligned() {
        use smooth_core::config::Edge;
        let mut st = state(Config::parse("[search]\nstart_at='middle'\nstart_y=112"));
        assert_eq!(st.cfg.search.start_y, 100);
        st.taskbar_pins = (0..20).map(|i| i.to_string()).collect();
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920., h: 1080. };
        let place = |st: &State| middle(st, ctx, size(st, ctx));
        for (edge, split) in [(Edge::Top, false), (Edge::Bottom, false), (Edge::Bottom, true)] {
            st.cfg.bar.edge = edge;
            st.cfg.bar.split = split;
            let mut previous = 0.;
            for pos in [-100, -50, 0, 50, 100] {
                st.cfg.search.start_y = pos;
                let start = place(&st);
                assert_eq!(start.cx().round(), ctx.w / 2.);
                assert!(start.y > previous);
                previous = start.y;
                assert!(start.y >= if split || edge == Edge::Top { crate::layout::strip_on(&st, Edge::Top) } else { 12. });
                assert!(start.bottom() <= ctx.h - if split || edge == Edge::Bottom { crate::layout::strip_on(&st, Edge::Bottom) } else { 12. });
                st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("notes"));
                assert_eq!(place(&st).y, start.y);
                st.drafts.clear();
            }
        }
    }
    #[test]
    fn taller_start_shows_more_list_rows_without_widening_and_keeps_search_aligned() {
        use crate::ui::tests::Easel;
        let mut st = state(Config::default());
        st.cfg.search.apps_as = AppsAs::List;
        st.cfg.search.pinned = false;
        st.apps = (0..45).map(|i| smooth_platform::apps::App { id: format!("A{i}"), name: format!("Alpha {i}"), ..Default::default() }).collect();
        let ctx = desktop(1);
        let e = Easel::new();
        let viewport = |st: &State| e.draw(st, ctx, size(st, ctx), draw).body.unwrap().0;
        let (natural, short) = (size(&st, ctx), viewport(&st));
        st.cfg.search.start_height = 90;
        let tall = viewport(&st);
        assert_eq!(size(&st, ctx).0, natural.0);
        assert!(tall.h >= short.h + 4. * APP);
        let list = list_height(&st, ctx);
        assert!(list > tall.h);
        for at in [StartAt::Middle, StartAt::Apps, StartAt::Dock, StartAt::Button, StartAt::Pill, StartAt::Bottom] {
            st.cfg.search.start_at = at;
            for split in [true, false] {
                st.cfg.bar.split = split;
                for fixed in [true, false] {
                    st.cfg.search.fixed_start = fixed;
                    st.drafts.clear();
                    let before = size(&st, ctx);
                    assert!(before.1 > 500. && before.1 <= ctx.h - 24.);
                    st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("Alpha"));
                    assert_eq!(size(&st, ctx).1, before.1);
                }
            }
        }
        assert_eq!(panel_height(540., 380., 40, 420.), 380.);
        assert_eq!(panel_height(540., 800., 40, 420.), 420.);
    }
    #[test]
    fn fixed_search_leaves_actions_and_scrolling_available_on_a_short_screen() {
        use crate::ui::tests::Easel;
        use smooth_core::removal::Remove;
        let mut st = state(Config::default());
        st.cfg.search.fixed_start = true;
        st.cfg.search.start_at = StartAt::Middle;
        st.apps = (0..20)
            .map(|n| smooth_platform::apps::App { id: format!("Notes!{n}"), name: format!("Notes {n}"), target: format!(r"C:\Notes\{n}.exe"), remove: Remove::List, ..Default::default() })
            .collect();
        let ctx = Ctx { w: 960., h: 540., apps: 0, monitor: 1 };
        let e = Easel::new();
        let panel = size(&st, ctx);
        let idle = e.draw(&st, ctx, panel, draw);
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("Notes"));
        st.results = crate::search::results(&st, "Notes");
        assert_eq!(st.results[0].more.len(), 6);
        let out = e.draw(&st, ctx, size(&st, ctx), draw);
        assert_eq!(idle.spots[0].r, out.spots[0].r);
        let (viewport, height) = out.body.unwrap();
        assert!(height > viewport.h);
        for (_, label, _) in &st.results[0].more {
            assert!(out.spots.iter().any(|s| s.label == *label && s.r.bottom() <= viewport.bottom()), "{label}");
        }
    }

    #[test]
    fn fixed_start_keeps_its_bounds_when_search_changes() {
        let mut st = state(Config::default());
        st.cfg.search.fixed_start = true;
        st.taskbar_pins = (0..90).map(|i| i.to_string()).collect();
        for at in [StartAt::Pill, StartAt::Apps, StartAt::Middle, StartAt::Button, StartAt::Dock, StartAt::Bottom] {
            st.cfg.search.start_at = at;
            for setting in [StartSize::Small, StartSize::Normal, StartSize::Large] {
                st.cfg.search.start_size = setting;
                for (w, h) in [(1920., 1080.), (960., 540.), (680., 600.)] {
                    let ctx = Ctx { apps: 0, monitor: 1, w, h };
                    st.drafts.clear();
                    let idle = size(&st, ctx);
                    assert!(idle.0 <= w - 24. && idle.1 <= h - 24.);
                    assert!(list_height(&st, desktop(1)) > idle.1);
                    st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("notes"));
                    st.results.clear();
                    assert_eq!(size(&st, ctx), idle);
                    st.results = crate::search::results(&st, "notes");
                    assert!(!st.results.is_empty());
                    assert_eq!(size(&st, ctx), idle);
                    st.drafts.clear();
                    assert_eq!(size(&st, ctx), idle);
                }
            }
        }
    }

    #[test]
    fn start_in_the_middle_keeps_its_field_in_place_and_off_the_bar() {
        let mut cfg = Config::default();
        cfg.search.start_at = StartAt::Middle;
        let mut st = state(cfg);
        st.taskbar_pins = (0..20).map(|i| i.to_string()).collect();
        for size in [StartSize::Small, StartSize::Normal, StartSize::Large] {
            st.cfg.search.start_size = size;
            for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (960.0, 540.0)] {
                let ctx = Ctx { apps: 0, monitor: 0, w, h };
                st.drafts.clear();
                let start = middle(&st, ctx, super::size(&st, ctx));
                st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("notes"));
                let search = middle(&st, ctx, super::size(&st, ctx));
                assert!(start.x >= 0.0 && start.right() <= w && start.bottom() <= h - 60.0, "{start:?} on {w}x{h}");
                assert!(search.bottom() <= h && search.y <= start.y, "{search:?} on {w}x{h}");
                assert!(h < 600.0 || search.y == start.y);
            }
        }
    }
    #[test]
    fn private_start_omits_recent_files_including_their_height_and_letter_offsets() {
        use crate::ui::tests::{screen, Easel};
        let mut st = state(Config::default());
        st.displays.push(Display { monitor: 2, key: "tv".into(), name: "TV".into(), mirrors: vec![] });
        st.cfg.bar.on_screen("tv", |s| s.private_previews = true);
        st.recent.push(("Private".into(), "private.txt".into()));
        st.apps.push(smooth_platform::apps::App { id: "calc".into(), name: "Calculator".into(), ..Default::default() });
        let easel = Easel::new();
        let visible = |st: &State, monitor| {
            let ctx = Ctx { monitor, ..screen(1080.) };
            let out = easel.draw(st, ctx, (620., list_height(st, ctx)), body);
            out.spots.iter().any(|s| matches!(&s.act, Act::Url(p) if p == "private.txt"))
        };
        assert!(visible(&st, 1) && !visible(&st, 2));
        assert_eq!(letters(&st, desktop(1))[0].1 - letters(&st, desktop(2))[0].1, HEADING + FILE);
        st.cfg.bar.on_screen("tv", |s| s.private_previews = false);
        assert!(visible(&st, 2));
        assert_eq!(list_height(&st, desktop(2)), list_height(&st, desktop(1)));
    }
    #[test]
    fn category_view_keeps_visible_apps_launchable_and_covers_the_last_row() {
        use crate::ui::tests::{screen, Easel};
        let mut st = state(Config::parse("[search]\napps_as='categories'\nrecent_first=true\npinned=false\nrecent=false\nhidden=['steam']"));
        assert_eq!(st.cfg.search.apps_as, AppsAs::Categories);
        assert!(!st.cfg.search.recent_grid());
        st.apps = ["Paint", "CapCut", "Steam", "Visual Studio", "Unknown", "Chat"]
            .map(|name| smooth_platform::apps::App {
                id: name.to_lowercase(),
                name: name.into(),
                shared: name == "Chat",
                target: if name == "Chat" { "chrome.exe".into() } else { String::new() },
                ..Default::default()
            })
            .into();
        st.cfg.search.rename("paint", "Paint", "Art");
        let groups = categories(&st, 1);
        assert_eq!(groups.iter().map(|(name, apps)| (*name, apps.len())).collect::<Vec<_>>(), [(tr("Creativity"), 2), (tr("Developer tools"), 1), (tr("Other apps"), 2)]);
        assert_eq!(groups[0].1[0].id, "paint");
        assert!(letters(&st, desktop(1)).is_empty());
        let h = list_height(&st, desktop(1));
        assert_eq!(h, HEADING + 3. * (HEADING + TILE));
        for (size, rows) in [(StartSize::Small, 1.), (StartSize::Normal, 2.), (StartSize::Large, 3.)] {
            st.cfg.search.start_size = size;
            assert_eq!(shown_height(&st, desktop(1)), HEADING + rows * (HEADING + TILE));
        }
        st.cfg.search.start_size = StartSize::Normal;
        let out = Easel::new().draw(&st, screen(900.), (604., h), body);
        let targets = out.spots.iter().filter(|s| matches!(s.act, Act::Launch(_))).collect::<Vec<_>>();
        assert_eq!(targets.len(), 5);
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Menu(Menu::Letters)))));
        assert!(targets.iter().any(|s| s.label == "Art" && matches!(&s.act, Act::Launch(id) if id=="paint")));
        assert!(targets.iter().all(|s| matches!(&s.act,Act::Launch(id) if id!="steam") && matches!(s.alt, Act::Open(What::Menu(Menu::StartApp(_))))));
        assert_eq!(targets.last().unwrap().r.bottom(), h - 3.);
    }
    #[test]
    fn clipped_start_names_show_the_display_name_without_exposing_the_target() {
        use crate::ui::tests::{screen, Easel};
        use smooth_core::start::StartPins;
        let mut st = state(Config::default());
        let (ctx, easel) = (screen(900.), Easel::new());
        let long = "Professional Creative Studio – Advanced Rendering and Animation Edition 2027";
        st.apps = ["Studio", "Paint"].map(|id| smooth_platform::apps::App { id: id.into(), name: id.into(), target: format!(r"C:\Private\{id}.exe"), ..Default::default() }).into();
        st.cfg.search.rename("Studio", "Studio", long);
        st.cfg.search.pinned = true;
        st.cfg.bar.start_pins = Some(StartPins::from_bar(&["Studio".into(), "Paint".into()]));
        let verify = |out: Out, n| {
            let apps: Vec<_> = out.spots.iter().filter(|s| matches!(s.act, Act::StartTile(Tile::App(_)) | Act::Launch(_))).collect();
            assert_eq!(apps.len(), n);
            for s in apps {
                assert_eq!(s.tip.as_deref(), (s.label == long).then_some(long));
                assert!(matches!(s.alt, Act::Open(What::Menu(Menu::StartApp(_)))));
            }
            assert!(out.spots.iter().any(|s| s.tip.as_deref() == Some(long)));
        };
        for mode in [AppsAs::Grid, AppsAs::List, AppsAs::Categories] {
            st.cfg.search.apps_as = mode;
            verify(easel.draw(&st, ctx, (368., 800.), body), 4);
        }
        let pins = st.cfg.bar.start_pins.as_mut().unwrap();
        pins.group(&Tile::App("Studio".into()), &Tile::App("Paint".into()), "Art");
        st.start_folder = Some(1);
        verify(easel.draw(&st, ctx, (368., 180.), folder_body), 2);
    }
    #[test]
    fn start_alias_is_searchable_and_reorders_only_the_selected_shortcut() {
        use crate::ui::tests::{screen, Easel};
        let mut st = state(Config::default());
        st.apps = ["first", "second"].map(|id| smooth_platform::apps::App { id: id.into(), name: "Alpha".into(), ..Default::default() }).into();
        st.cfg.search.rename("first", "Alpha", "  Zebra  ");
        assert_eq!(st.start_name("first"), "Zebra");
        assert_eq!(st.app_name("first"), "Alpha");
        assert_eq!(st.start_name("second"), "Alpha");
        assert_eq!(grid_apps(&st, 1)[0].id, "second");
        for query in ["Alpha", "Zebra"] {
            let hits = crate::search::results(&st, query);
            assert!(hits.iter().any(|h| h.title == "Zebra" && h.sub == "Alpha" && matches!(&h.act, Act::Launch(id) if id == "first")));
        }
        let ctx = screen(800.);
        let easel = Easel::new();
        for mode in [AppsAs::Grid, AppsAs::List] {
            st.cfg.search.apps_as = mode;
            assert_eq!(letters(&st, desktop(1)).iter().map(|(l, _)| *l).collect::<String>(), "AZ");
            let out = easel.draw(&st, ctx, (size(&st, ctx).0 - 2. * PAD, list_height(&st, desktop(1))), body);
            assert!(out.spots.iter().any(|s| s.label == "Zebra" && matches!(&s.act, Act::Launch(id) if id == "first")));
        }
        st.edit_app = Some("first".into());
        let out = easel.draw(&st, ctx, size(&st, ctx), draw);
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Submit(Field::AppName))));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::CancelAppName)));
        st.cfg.search.rename("first", "Alpha", "");
        assert_eq!(st.start_name("first"), "Alpha");
        assert!(st.cfg.search.aliases.is_empty());
    }

    #[test]
    fn list_and_grid_jump_to_the_same_localized_aliases() {
        let mut st = state(Config::default());
        st.apps = ["Alpha", "Beta", "Gamma", "Windows", "Zoom"].map(|id| smooth_platform::apps::App { id: id.into(), name: id.into(), ..Default::default() }).into();
        st.cfg.search.rename("Alpha", "Alpha", "微信");
        st.cfg.search.rename("Beta", "Beta", "メモ");
        st.cfg.search.rename("Gamma", "Gamma", "메모장");
        let headings = |st: &State| letters(st, desktop(1)).into_iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(grid_apps(&st, 1).iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["Alpha", "Windows", "Zoom", "Beta", "Gamma"]);
        assert_eq!(headings(&st), ['W', 'Z', 'ま', 'ㅁ']);
        st.cfg.search.apps_as = AppsAs::List;
        assert_eq!(headings(&st), ['W', 'Z', 'ま', 'ㅁ']);
    }
    #[test]
    fn recent_wechat_resolves_the_executable_not_the_start_shortcut_id() {
        use crate::ui::tests::{screen, Easel};
        let mut st = state(Config::default());
        st.cfg.search.all_apps = false;
        st.cfg.search.recent_apps = true;
        st.cfg.search.pinned = false;
        let exe = r"C:\Tencent\Weixin.exe";
        st.apps = vec![smooth_platform::apps::App { id: "Tencent.Chat".into(), name: "微信".into(), target: exe.into(), ..Default::default() }];
        st.screen.visit("Tencent.Chat");
        let out = Easel::new().draw(&st, Ctx { monitor: 1, ..screen(800.) }, (640., list_height(&st, desktop(1))), body);
        let Act::Launch(id) = &out.spots.iter().find(|s| s.label == "微信").unwrap().act else { panic!() };
        assert_eq!(crate::acts::chat_target(&st, id), Some(exe));
        st.apps[0].shared = true;
        assert_eq!(crate::acts::chat_target(&st, id), None);
    }
    #[test]
    fn recent_apps_skip_visible_pins_open_and_hidden_apps_and_share_the_files_heading() {
        use crate::ui::tests::{screen, Easel};
        let mut st = state(Config::default());
        st.cfg.search.all_apps = false;
        st.cfg.search.recent = false;
        st.cfg.bar.pins = Some(vec!["Pin".into()]);
        st.cfg.search.hidden.push("Hidden".into());
        st.apps = ["Pin", "Open", "Hidden", "Last", "Older"].map(|id| smooth_platform::apps::App { id: id.into(), name: id.into(), ..Default::default() }).into();
        st.owner.insert(1, "Open".into());
        for id in ["Older", "Last", "Missing", "Hidden", "Open", "Pin"] {
            st.screen.visit(id);
        }
        assert_eq!(recent_height(&st, 1), 0.);
        st.cfg.search.recent_apps = true;
        assert_eq!(recent_height(&st, 1), HEADING + TILE);
        assert_eq!(recent_apps(&st, 1).iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["Last", "Older"]);
        let out = Easel::new().draw(&st, Ctx { monitor: 1, ..screen(800.) }, (640., list_height(&st, desktop(1))), body);
        let spot = out.spots.iter().find(|s| matches!(&s.act, Act::Launch(id) if id == "Last")).unwrap();
        assert!(matches!(&spot.alt, Act::Open(What::Menu(Menu::StartApp(id))) if id == "Last"));
        st.owner.clear();
        assert_eq!(recent_apps(&st, 1)[0].id, "Open");
        st.cfg.search.pinned = false;
        assert_eq!(recent_apps(&st, 1)[0].id, "Pin");
        st.cfg.search.recent = true;
        st.recent.push(("Doc".into(), "doc.txt".into()));
        assert_eq!(recent_height(&st, 1), HEADING + TILE + FILE);
        st.displays.push(Display { monitor: 2, key: "tv".into(), name: "TV".into(), mirrors: vec![] });
        st.cfg.bar.on_screen("tv", |s| s.private_previews = true);
        assert_eq!(recent_height(&st, 2), 0.);
    }
    #[test]
    fn recent_grid_tracks_foreground_order_and_keeps_private_screens_alphabetical() {
        use crate::ui::tests::{screen, Easel};
        let mut st = state(Config::default());
        st.cfg.search.pinned = false;
        st.apps = ["Alpha", "Beta", "Delta", "Hidden", "Zoo"].map(|id| smooth_platform::apps::App { id: id.into(), name: id.into(), ..Default::default() }).into();
        st.cfg.search.hidden.push("Hidden".into());
        st.displays.push(Display { monitor: 2, key: "tv".into(), name: "tv".into(), mirrors: vec![] });
        st.cfg.bar.on_screen("tv", |s| s.private_previews = true);
        let ctx = Ctx { monitor: 1, ..screen(800.) };
        let e = Easel::new();
        let draw = |st: &State| e.draw(st, ctx, (480., list_height(st, desktop(1))), body).spots;
        let named = draw(&st);
        let choose = |spots: &[Spot], cfg: &mut Config, name: &str| {
            let button = spots.iter().find(|s| s.label == name && matches!(s.role, Role::Radio(_))).unwrap();
            let Act::Set(set) = &button.act else { panic!() };
            set(cfg);
        };
        choose(&named, &mut st.cfg, tr("Recent"));
        for id in ["Delta", "Zoo", "Hidden", "Missing"] {
            st.screen.visit(id);
        }
        let ids = |st: &State, m| grid_apps(st, m).iter().map(|a| a.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&st, 1), ["Zoo", "Delta", "Alpha", "Beta"]);
        assert_eq!(ids(&st, 2), ["Alpha", "Beta", "Delta", "Zoo"]);
        assert!(letters(&st, desktop(1)).is_empty() && !letters(&st, desktop(2)).is_empty());
        let by_recent = draw(&st);
        assert!(!by_recent.iter().any(|s| matches!(s.act, Act::Open(What::Menu(Menu::Letters)))));
        assert!(matches!(by_recent.iter().find(|s|matches!(s.act,Act::Launch(_))).unwrap().act, Act::Launch(ref id) if id=="Zoo"));
        st.cfg.search.apps_as = AppsAs::List;
        assert!(!letters(&st, desktop(1)).is_empty());
        st.cfg.search.apps_as = AppsAs::Grid;
        choose(&by_recent, &mut st.cfg, tr("By name"));
        assert_eq!(ids(&st, 1), ids(&st, 2));
        assert!(!letters(&st, desktop(1)).is_empty());
    }
    #[test]
    fn uninstall_links_stay_pinned_and_searchable_but_out_of_all_apps() {
        let mut st = state(Config::default());
        st.apps = vec![smooth_platform::apps::App { id: "remove".into(), name: "Remove Editor".into(), uninstall_only: true, ..Default::default() }];
        st.cfg.bar.start_pins = Some(smooth_core::start::StartPins::from_bar(&["remove".into()]));
        assert!(listed(&st).is_empty() && grid_apps(&st, 1).is_empty() && categories(&st, 1).is_empty());
        assert!(st.start_pins().contains("remove"));
        assert!(crate::search::results(&st, "Remove Editor").iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "remove")));
    }
    #[test]
    fn all_apps_keeps_the_restore_button_even_when_every_app_is_hidden() {
        use crate::ui::tests::{screen, Easel};
        let mut st = state(Config::default());
        st.cfg.search.pinned = false;
        st.apps.push(smooth_platform::apps::App { id: "one".into(), name: "Alpha".into(), ..Default::default() });
        st.cfg.search.hidden = vec!["one".into()];
        let ctx = screen(600.);
        let h = list_height(&st, desktop(1));
        assert_eq!(h, HEADING);
        let out = Easel::new().draw(&st, ctx, (size(&st, ctx).0 - 2. * PAD, h), body);
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Menu(Menu::HiddenApps)))));
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::Launch(_) | Act::Open(What::Menu(Menu::Letters)))));
    }

    #[test]
    fn narrow_grids_wrap_and_letter_jumps_match_the_drawn_rows() {
        use crate::ui::tests::Easel;
        let mut st = state(Config::default());
        st.cfg.search.pinned = false;
        st.apps = ["Alpha", "Beta", "Calc", "Delta", "Echo", "Fax", "Golf"].map(|n| smooth_platform::apps::App { id: n.into(), name: n.into(), ..Default::default() }).into();
        let e = Easel::new();
        for (width, count) in [(360., 3), (480., 4), (1280., 6)] {
            let ctx = Ctx { w: width, ..desktop(1) };
            assert_eq!(cols(&st, ctx, false), count);
            let h = list_height(&st, ctx);
            assert_eq!(h, HEADING + 7usize.div_ceil(count) as f32 * TILE);
            let out = e.draw(&st, ctx, (size(&st, ctx).0 - 2. * PAD, h), body);
            let golf = out.spots.iter().find(|s| matches!(&s.act,Act::Launch(id) if id == "Golf")).unwrap();
            let top = letters(&st, ctx).into_iter().find(|l| l.0 == 'G').unwrap().1;
            assert_eq!(golf.r.cy(), top + TILE / 2.);
            assert!(golf.r.w >= TILE - 8.);
        }
    }
    #[test]
    fn a_letter_leads_to_where_its_apps_are() {
        let mut st = state(Config::default());
        st.apps = ["Alpha", "Beta", "Bravo", "Calc", "Delta", "Echo", "Fax", "Golf"].map(|n| smooth_platform::apps::App { id: n.into(), name: n.into(), ..Default::default() }).into();
        let top = pins_height(&st, cols(&st, desktop(1), false), usize::MAX) + HEADING;
        assert_eq!(letters(&st, desktop(1)).iter().find(|l| l.0 == 'G'), Some(&('G', top + TILE)));
        st.cfg.search.apps_as = AppsAs::List;
        assert_eq!(letters(&st, desktop(1))[1], ('B', top + LETTER + APP));
        assert_eq!(list_height(&st, desktop(1)), top + 7.0 * LETTER + 8.0 * APP);
        st.cfg.search.hidden = vec!["Alpha".into()];
        assert_eq!(letters(&st, desktop(1))[0], ('B', top));
        (st.cfg.search.pinned, st.cfg.search.all_apps) = (false, false);
        assert_eq!(list_height(&st, desktop(1)), 0.0);
    }

    #[test]
    fn icon_sizes_keep_the_same_folder_anchor_and_leave_room_for_names() {
        let tile = rect(20., 16., COLUMN, TILE);
        let spot = tile.inset(4., 3.);
        for (setting, side) in [(StartSize::Small, 32.), (StartSize::Normal, 40.), (StartSize::Large, 48.)] {
            let icon = tile_icon(spot, setting);
            assert_eq!((icon.cx(), icon.cy(), icon.w, icon.h), (tile.cx(), spot.y + 32., side, side));
            assert!(icon.bottom() < tile.bottom() - 31.);
            for count in 1..=4 {
                for i in 0..count {
                    let child = miniature(icon, count, i);
                    assert!(child.x >= icon.x && child.y >= icon.y && child.right() <= icon.right() && child.bottom() <= icon.bottom());
                }
            }
        }
    }

    #[test]
    fn folder_previews_centre_each_row_inside_the_tile() {
        let r = rect(31.5, 72.0, 40., 40.);
        for count in 1..=4 {
            let icons: Vec<_> = (0..count).map(|i| miniature(r, count, i)).collect();
            for row in icons.chunks(2) {
                assert_eq!((row[0].x + row.last().unwrap().right()) / 2.0, r.cx());
                if row.len() == 2 {
                    assert!(row[0].right() <= row[1].x);
                }
            }
            assert_eq!((icons[0].y + icons.last().unwrap().bottom()) / 2.0, r.cy());
            if count > 2 {
                assert!(icons[0].bottom() < icons[2].y);
            }
        }
    }
}
