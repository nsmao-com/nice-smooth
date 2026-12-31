//! Where the islands of one screen go.
use crate::state::{State, What};
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Backing, Bar, Corner, Edge, Island, ScreenLayout, Zone};
use smooth_core::layout::{fit_apps, grow, make_room, Item, Placed, RowLayout};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;

pub const GAP: f32 = 8.0;
pub fn row_layout(st: &State, ctx: Ctx) -> RowLayout {
    let bar = &st.cfg.bar;
    if bar.dock() {
        return RowLayout { width: ctx.w, gap: bar.island_gap as f32, margin: 20., align: Zone::Middle };
    }
    let centered = bar.screens.get(st.key(ctx.monitor)).is_some_and(|s| s.layout == ScreenLayout::Center);
    RowLayout { width: ctx.w, gap: bar.island_gap as f32, margin: bar.distance, align: if centered { Zone::Middle } else { bar.middle_align } }
}

// A panel opens away from the end its group is attached to, without changing group membership.
pub(crate) fn anchor_zone(st: &State, ctx: Ctx, i: Island) -> Option<Zone> {
    if i == Island::Pill && st.cfg.pill.detached() {
        return Some(Zone::Middle);
    }
    match st.zone_on(ctx.monitor, i) {
        Some(Zone::Middle) => Some(row_layout(st, ctx).align),
        zone => zone,
    }
}
/// How far panels stay from the edges of the screen at least.
const MARGIN: f32 = 8.0;
/// How high the strip is that is kept free for the bar.
pub fn strip(st: &State) -> f32 {
    if st.cfg.bar.dock() {
        return DOCK_H + st.cfg.bar.strip_gap() + 2.;
    }
    let clearance = st.cfg.bar.clearance();
    let tail = if st.cfg.bar.effective_backing() != Backing::Off || st.cfg.bar.window_gap == 0 { clearance.min(4.0) } else { 4.0 };
    clearance + bar::pill_rest(st) + tail
}

const DOCK_H: f32 = bar::H + 16.;

pub fn strip_on(st: &State, edge: Edge) -> f32 {
    if st.cfg.bar.dock() && edge == Edge::Top {
        bar::pill_rest(st)
    } else {
        strip(st)
    }
}

/// One frame for the resting buttons, before a dragged island follows the pointer.
pub fn dock_frame(st: &State, ctx: Ctx, places: &[(Island, Rect)]) -> Option<(Rect, f32)> {
    if !st.cfg.bar.dock() {
        return None;
    }
    let mut buttons = places.iter().filter(|(i, _)| st.edge_for(ctx.monitor, *i) == Edge::Bottom).map(|(_, r)| r);
    let first = buttons.next()?;
    let (left, right) = buttons.fold((first.x, first.right()), |(l, r), b| (l.min(b.x), r.max(b.right())));
    let w = (right - left + 24.).min((ctx.w - 16.).max(DOCK_H));
    let x = ((left + right - w) * 0.5).clamp(8., (ctx.w - w - 8.).max(8.));
    Some((rect(x, first.cy() - DOCK_H * 0.5, w, DOCK_H), (DOCK_H * 0.36).min(w * 0.25)))
}

#[derive(PartialEq)]
pub struct Measured {
    pub edge: Edge,
    pub pixels: i32,
    pub scale: f32,
}

/// Only the glass follows Explorer. Asking Windows to reserve this depth would
/// keep the extra space even after Explorer gives it back.
pub fn band(st: &State, monitor: isize, edge: Edge) -> f32 {
    let base = strip_on(st, edge);
    let Some(m) = st.kept.get(&monitor) else { return base };
    if m.edge != edge || m.pixels <= (base * m.scale).round() as i32 {
        return base;
    }
    match st.cfg.bar.effective_backing() {
        Backing::Off => base,
        Backing::Filled if !st.filled.contains(&monitor) => base,
        _ => m.pixels as f32 / m.scale,
    }
}

pub fn deepest(st: &State, monitor: isize) -> f32 {
    st.edges_on(monitor).map(|edge| band(st, monitor, edge)).fold(strip(st), f32::max)
}

pub fn bar_gap(st: &State, monitor: isize, edge: Edge, whole: bool) -> f32 {
    if !whole {
        return st.cfg.bar.distance;
    }
    let depth = band(st, monitor, edge);
    if st.cfg.bar.dock() {
        return match edge {
            Edge::Top => (depth - bar::pill_rest(st)) * 0.5,
            Edge::Bottom => st.cfg.bar.strip_gap() + (DOCK_H - bar::pill_rest(st)) * 0.5,
        };
    }
    if depth > strip(st) {
        (depth - bar::pill_rest(st)) * 0.5
    } else {
        st.cfg.bar.strip_gap()
    }
}

fn inner_gap(st: &State, monitor: isize) -> Option<u8> {
    let bar = &st.cfg.bar;
    if !bar.reserve_space || bar.effective_backing() != Backing::Off || st.hide_on(monitor) != smooth_core::config::Hide::Never {
        return None;
    }
    if bar.flush {
        Some(0)
    } else {
        let gap = if bar.window_gap == 0 { (bar.distance as u8).min(4) } else { bar.window_gap };
        Some(gap)
    }
}

/// Round the same edge as the island, not its distance from the screen bottom.
/// These differ by one pixel at half-pixel boundaries on scaled displays.
pub fn reserved_on(st: &State, ctx: Ctx, scale: f32, edge: Edge) -> i32 {
    if st.cfg.bar.dock() {
        return (strip_on(st, edge) * scale).round() as i32;
    }
    reserved(st, ctx, scale)
}
pub fn reserved(st: &State, ctx: Ctx, scale: f32) -> i32 {
    let Some(gap) = inner_gap(st, ctx.monitor) else {
        return (strip(st) * scale).round() as i32;
    };
    let inner = st.cfg.bar.distance + bar::pill_rest(st);
    let boundary = match st.edge_for(ctx.monitor, Island::Apps) {
        Edge::Top => (inner * scale).round() as i32,
        Edge::Bottom => (ctx.h * scale).round() as i32 - ((ctx.h - inner) * scale).round() as i32,
    };
    boundary + (f32::from(gap) * scale).round() as i32
}

/// Are there apps the bar of a screen has no room for?
pub fn more_apps(st: &State, sh: &Shared, mut ctx: Ctx) -> bool {
    islands(st, sh, &mut ctx, None);
    st.tasks_on(ctx.monitor).len() > ctx.apps
}

/// Places in units of the interface, on a screen of `w`×`h` such units, from left to right. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    islands_on(st, sh, ctx, grown, st.cfg.bar.effective_backing() == Backing::Always)
}

/// One screen can show the strip while the others have floating islands.
pub fn islands_on(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>, whole: bool) -> Vec<(Island, Rect)> {
    ctx.apps = 0;
    let mut places = Vec::new();
    let detached = st.cfg.pill.detached();
    if !st.cfg.pill.alone() {
        for edge in st.edges_on(ctx.monitor) {
            let grown = grown.filter(|(i, _)| !(detached && *i == Island::Pill) && st.edge_for(ctx.monitor, *i) == edge);
            places.extend(place_row(st, sh, ctx, grown, whole, edge));
        }
    }
    if detached && st.islands_on(ctx.monitor).any(|i| i == Island::Pill) {
        if let Some(r) = detached_pill(st, sh, *ctx, grown) {
            places.push((Island::Pill, r));
        }
    }
    places
}

/// A top menu keeps its own row. A detached pill never reserves a second strip.
fn detached_y(st: &State, ctx: Ctx) -> f32 {
    if !st.cfg.pill.alone() && st.edges_on(ctx.monitor).any(|e| e == Edge::Top) {
        band(st, ctx.monitor, Edge::Top) + GAP
    } else {
        GAP
    }
}

fn detached_pill(st: &State, sh: &Shared, ctx: Ctx, grown: Option<(Island, (f32, f32))>) -> Option<Rect> {
    let (mut w, mut h) = match grown {
        Some((Island::Pill, sz)) => sz,
        _ => {
            if st.pill_away(ctx.monitor) && bar::shield_on(st, ctx.monitor) != Some(Island::Pill) {
                return None;
            }
            crate::views::size(st, sh, ctx, &What::Island(Island::Pill))
        }
    };
    let y = detached_y(st, ctx);
    w = w.min((ctx.w - 2. * MARGIN).max(1.));
    let bottom = if st.edges_on(ctx.monitor).any(|e| e == Edge::Bottom) { band(st, ctx.monitor, Edge::Bottom) } else { 0. };
    h = h.min((ctx.h - y - bottom - MARGIN).max(1.));
    Some(rect(((ctx.w - w) * 0.5).round(), y, w, h))
}

const PILL_SLOT: f32 = 340.;

/// Spend only space left after fitting the apps. The hit target stays the size of the visible pill.
pub fn reserve_pill<'a>(st: &State, ctx: Ctx, items: impl Iterator<Item = &'a mut Item<Island>>) -> Option<f32> {
    let minimum = bar::pill_width(st, ctx.monitor);
    if !st.cfg.pill.reserve_width && minimum == 0. {
        return None;
    }
    let layout = row_layout(st, ctx);
    let gap = layout.gap;
    let mut slack = ctx.w - 2.0 * layout.margin + gap;
    let mut pill = None;
    for item in items {
        slack -= item.w + gap;
        if item.kind == Island::Pill {
            pill = Some(item);
        }
    }
    let pill = pill?;
    let available = pill.w + slack.floor().max(0.);
    pill.w = pill.w.max(minimum.min(available));
    if !st.cfg.pill.reserve_width {
        return None;
    }
    let visible = pill.w;
    pill.w = visible.max(PILL_SLOT.min(available));
    Some(visible)
}

fn place_row(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>, whole: bool, edge: Edge) -> Vec<(Island, Rect)> {
    let bar = &st.cfg.bar;
    let layout = row_layout(st, *ctx);
    let margin = layout.margin;
    let menu = (bar.dock() && edge == Edge::Top).then_some(Island::AppMenu);
    let order: Vec<_> = menu.into_iter().chain(st.islands_on(ctx.monitor).filter(|i| !(*i == Island::Pill && st.cfg.pill.detached()) && st.edge_for(ctx.monitor, *i) == edge)).collect();
    let at = |i: Island| order.iter().position(|o| *o == i).unwrap_or(0);
    let from_pill = |i: Island| at(i).abs_diff(at(Island::Pill));
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } }).collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| i.kind != Island::Tray || i.w > 0.0);
    if hide_notifications(st) && grown.is_none_or(|g| g.0 != Island::Notifications) {
        items.retain(|i| i.kind != Island::Notifications);
    }
    items.retain(|i| i.kind != Island::Progress || grown.is_some_and(|g| g.0 == i.kind) || !st.progress_rows(ctx.monitor).is_empty());
    // A panel that grows out of the pill brings it back while it is open.
    let shield = bar::shield_on(st, ctx.monitor);
    if st.pill_away(ctx.monitor) && shield != Some(Island::Pill) && grown.is_none_or(|g| g.0 != Island::Pill) {
        items.retain(|i| i.kind != Island::Pill);
    }
    // The apps take what the others leave.
    let owner = grown.map(|(i, _)| i);
    let tasks = order.contains(&Island::Apps).then(|| st.tasks_on(ctx.monitor));
    // With Start detached there may be nothing left to show in the apps glass.
    let apps = tasks.as_ref().and_then(|tasks| {
        let least = bar::app_pad(st, ctx.monitor, tasks.is_empty());
        (!tasks.is_empty() || least > 10. || owner == Some(Island::Apps)).then(|| (tasks.len(), least, bar::pin_split(st, tasks)))
    });
    if apps.is_none() {
        items.retain(|i| i.kind != Island::Apps);
    }
    let room = loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + layout.gap).sum();
        let room = (ctx.w - margin * 2.0 - others).floor();
        if let Some((n, least, split)) = apps {
            ctx.apps = fit_apps(n, bar.icon_spacing, least, room);
            if let Some(at) = split.filter(|&at| at < ctx.apps) {
                // If only pins fit, there is no divider before More.
                ctx.apps = fit_apps(n, bar.icon_spacing, least + bar::PIN_GAP, room).max(at);
            }
            // fit_apps always offers at least one slot. A single app still needs
            // its full width before we can stop removing lower-priority widgets.
            let minimum = if n == 0 { least } else { least + bar.icon_spacing };
            if ctx.apps >= n.min(4) && room >= minimum {
                break room;
            }
        } else if room + layout.gap >= 0.0 {
            break room;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first. What only is to be
        // clicked goes after all that is to be read.
        let rank = |i: Island| {
            (
                i != Island::AppMenu,
                !matches!(i, Island::Tray | Island::Desktops | Island::TaskView | Island::SearchButton | Island::Switcher | Island::RecycleBin | Island::ShowDesktop | Island::TouchKeyboard),
                from_pill(i),
            )
        };
        // Keep the island showing an open panel even if its button would no longer fit.
        let Some(out) = items.iter().map(|i| i.kind).filter(|i| !i.fixed() && *i != Island::Start && Some(*i) != owner).max_by_key(|i| rank(*i)) else { break room };
        items.retain(|i| i.kind != out);
    };
    // Titles may shrink for the pill slot or a panel. Never sacrifice icon slots.
    if let (Some(tasks), Some(idx)) = (tasks, items.iter().position(|i| i.kind == Island::Apps)) {
        let title_room = if bar.titles && bar.several == smooth_core::config::Several::Apart {
            let extra: f32 = items
                .iter()
                .map(|i| {
                    let mut need = i.w;
                    if i.kind == Island::Pill {
                        let slot = if st.cfg.pill.reserve_width { PILL_SLOT } else { bar::pill_width(st, ctx.monitor) };
                        need = need.max(slot);
                    }
                    if let Some((kind, (width, _))) = grown {
                        if i.kind == kind && kind != Island::Apps {
                            need = need.max(width);
                        }
                    }
                    need - i.w
                })
                .sum();
            (room - extra).max(0.0)
        } else {
            room
        };
        items[idx].w = bar::app_widths(st, sh, *ctx, &tasks, title_room).0;
    }
    let natural = reserve_pill(st, *ctx, items.iter_mut());
    // Let a growing panel use the spare width before it pushes neighbours off screen.
    // Never take space away from the icons or expand a panel in place of the apps.
    let mut panel_fitted = false;
    if bar.wide && !bar.dock() && owner != Some(Island::Apps) && apps.is_some() {
        let slack = ctx.w - margin * 2.0 + layout.gap - items.iter().map(|i| i.w + layout.gap).sum::<f32>();
        let mut extra = if grown.is_some() { 0.0 } else { slack };
        if let Some((kind, (width, _))) = grown {
            if let Some(panel) = items.iter_mut().find(|i| i.kind == kind && width - i.w <= slack) {
                extra = slack - (width - panel.w);
                panel.w = width;
                panel_fitted = true;
            }
        }
        if let Some(apps) = items.iter_mut().find(|i| i.kind == Island::Apps) {
            apps.w += extra.floor().max(0.0);
        }
    }
    let [left, middle, right] = Bar::ZONES.map(|z| items.iter().filter(|i| st.zone_on(ctx.monitor, i.kind) == Some(z)).copied().collect::<Vec<_>>());
    let mut placed = layout.place_around([&left, &middle, &right], |i| bar.center_pill && i == Island::Pill);
    if let Some(w) = natural.filter(|_| !(panel_fitted && owner == Some(Island::Pill))) {
        // At an outside edge, reserve space inwards, never in the screen margin.
        let len = placed.len();
        if let Some((idx, p)) = placed.iter_mut().enumerate().find(|(_, p)| p.kind == Island::Pill) {
            let align = match anchor_zone(st, *ctx, Island::Pill) {
                Some(Zone::Right) if idx + 1 == len => 1.0,
                Some(Zone::Left) if idx == 0 => 0.0,
                _ => 0.5,
            };
            p.x += (p.w - w) * align;
            p.w = w;
        }
    }
    if let Some((i, s)) = grown.filter(|_| !panel_fitted) {
        // A panel stays over its island. At an end of the bar it opens towards the middle, and next to the pill away from that.
        let hold = match anchor_zone(st, *ctx, i) {
            Some(Zone::Left) => 0.0,
            Some(Zone::Right) => 1.0,
            _ if !order.contains(&Island::Pill) || st.zone_on(ctx.monitor, Island::Pill) != Some(Zone::Middle) => 0.5,
            _ => match at(i).cmp(&at(Island::Pill)) {
                Ordering::Less => 1.0,
                Ordering::Equal => 0.5,
                Ordering::Greater => 0.0,
            },
        };
        placed = grow(&placed, i, s.0, hold, ctx.w, layout.gap, margin);
    }
    let bottom = edge == Edge::Bottom;
    let gap = bar_gap(st, ctx.monitor, edge, whole);
    let pill = bar::pill_rest(st);
    let height = bar::pill_height(st, ctx.monitor);
    let base = if owner == Some(Island::Pill) { pill } else { height.min(pill) };
    // Full spacing keeps the smaller islands centred. Still round its work
    // area at the painted boundary, just like the compact gaps.
    let inner = inner_gap(st, ctx.monitor).filter(|gap| *gap < 4);
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { base } else { bar::H };
        let inset = if inner.is_some() { gap + pill - rest } else { gap + (pill - rest) / 2.0 };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => height,
            _ => bar::H,
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { ctx.h - (inset + h) } else { inset }, p.w, h))
    };
    let mut row: Vec<_> = placed.into_iter().map(place).collect();
    if grown.is_none() {
        let (dx, toward) = st.pixel_shift(ctx.monitor);
        if dx != 0. || toward != 0. {
            // Use only spare space; a full-width bar can still move towards its edge.
            let dx = row.iter().fold(dx, |step, (_, r)| step.clamp(-r.x.max(0.), (ctx.w - r.right()).max(0.)));
            let dy = if inner == Some(0) || bar.dock() && edge == Edge::Top {
                0.
            } else if bottom {
                toward.min(if bar.dock() { bar.strip_gap() } else { gap })
            } else {
                -toward.min(gap)
            };
            for (_, r) in &mut row {
                r.x += dx;
                r.y += dy;
            }
        }
    }
    row
}

/// Expand only the glass. Keep every icon under the same pointer, even
/// when the outside islands leave no room for horizontal growth.
pub fn swell(bar: &Bar, edge: Edge, width: f32, places: &mut [(Island, Rect)]) -> Option<Rect> {
    // Split bars have a continuous background. Never push a status island for an app.
    if bar.split {
        return None;
    }
    let idx = places.iter().position(|(i, _)| *i == Island::Apps)?;
    let apps = places[idx].1;

    let extra = ((bar.grows() - 1.0) * bar.icon_size * 0.55).round().max(0.0);
    let dy = (extra * 0.65).round();

    let row: Vec<Placed<Island>> = places.iter().map(|(i, r)| Placed { kind: *i, x: r.x, w: r.w }).collect();

    let gap = bar.island_gap as f32;
    let left_need: f32 = row[..idx].iter().map(|p| p.w + gap).sum();
    let right_need: f32 = row[idx + 1..].iter().map(|p| p.w + gap).sum();
    let avail_l = (apps.x - left_need).max(0.0);
    let avail_r = (width - apps.right() - right_need).max(0.0);
    let dx = extra.min(avail_l).min(avail_r);

    let (x, w) = if dx > 0.0 {
        let target = Placed { kind: Island::Apps, x: (apps.x - dx).max(0.0), w: apps.w + dx * 2.0 };
        let next = make_room(&row, target, width, gap, 0.0);
        if next.len() == row.len() {
            for ((kind, r), p) in places.iter_mut().zip(&next) {
                if *kind != Island::Apps {
                    r.x = p.x;
                }
            }
            (next[idx].x, next[idx].w)
        } else {
            (apps.x, apps.w)
        }
    } else {
        (apps.x, apps.w)
    };

    let y = if edge == Edge::Bottom { apps.y - dy } else { apps.y };
    let h = apps.h + dy;

    Some(rect(x, y, w, h))
}

/// Keep a separately positioned clock where it was. Otherwise borrow the clock end of Status
/// without reserving another slot on the expanded bar.
pub fn hidden_clock(st: &State, sh: &Shared, ctx: Ctx, places: &mut Vec<(Island, Rect)>) {
    if places.iter().any(|(i, _)| matches!(i, Island::Clock)) {
        return;
    }
    let Some((_, status)) = places.iter().find(|(i, _)| matches!(i, Island::Status)) else { return };
    let (w, h) = bar::size(st, sh, ctx, Island::Clock);
    let x = if status.cx() < ctx.w * 0.5 { status.x } else { status.right() - w }.clamp(0.0, (ctx.w - w).max(0.0));
    let y = status.cy() - h * 0.5;
    places.push((Island::Clock, rect(x, y, w, h)));
}

/// How far from the edge a floating panel starts. Keeps the whole row clear, even when a notification makes the pill taller.
fn inset(st: &State, monitor: isize, edge: Edge) -> f32 {
    let rest = bar::pill_rest(st);
    let extra = bar::pill_height(st, monitor).max(rest) - rest;
    let margin = if st.cfg.bar.magnify { 12.0 } else { 6.0 };
    band(st, monitor, edge) + extra + margin
}
/// How tall a panel of an island can be.
pub fn room(st: &State, ctx: Ctx) -> f32 {
    if st.cfg.bar.floating_panels || st.cfg.bar.split {
        popover_room(st, ctx)
    } else {
        ctx.h - 24.0
    }
}
pub fn popover_room(st: &State, ctx: Ctx) -> f32 {
    if st.cfg.bar.dock() {
        ctx.h - inset(st, ctx.monitor, Edge::Top) - inset(st, ctx.monitor, Edge::Bottom).max(band(st, ctx.monitor, Edge::Bottom) + 10.)
    } else if st.cfg.bar.split {
        ctx.h - inset(st, ctx.monitor, Edge::Top) - MARGIN - band(st, ctx.monitor, Edge::Bottom)
    } else {
        ctx.h - inset(st, ctx.monitor, st.edge_for(ctx.monitor, Island::Apps)) - MARGIN
    }
}
/// The same island expands in place or anchors the floating widget.
pub fn widget_owner(what: &What) -> Option<Island> {
    match what {
        What::Weather | What::Calendar => Some(Island::Status),
        // More apps belongs to the overflow button. Keep the app icons available.
        What::Widget(i) if *i != Island::Apps => Some(*i),
        _ => None,
    }
}
/// Opening one panel closes the one before, which can move its island.
pub fn anchored(what: &What, from: Rect, places: &[(Island, Rect)]) -> Rect {
    if matches!(what, What::Meters | What::Processes) {
        return places.iter().find(|(i, _)| i.meter()).map_or(from, |p| p.1);
    }
    if matches!(what, What::Calendar | What::Clips) {
        let owner = if *what == What::Calendar { Island::Clock } else { Island::Clipboard };
        if let Some((_, r)) = places.iter().find(|(i, _)| *i == owner) {
            return *r;
        }
    }
    let Some(island) = widget_owner(what) else { return from };
    places.iter().find(|p| p.0 == island).map_or(from, |p| p.1)
}

fn hide_notifications(st: &State) -> bool {
    st.cfg.bar.hide_empty_notifications && st.unread() == 0
}

/// Islands that are switched on and find no room on a screen.
pub fn no_room(st: &State, sh: &Shared, mut ctx: Ctx) -> Vec<Island> {
    let there = islands(st, sh, &mut ctx, None);
    let empty = |i: Island| match i {
        Island::Tray => bar::size(st, sh, ctx, i).0 == 0.0,
        Island::Apps => st.separate_start(ctx.monitor) && st.tasks_on(ctx.monitor).is_empty() && !st.cfg.bar.recycle_bin && bar::shield_on(st, ctx.monitor) != Some(Island::Apps),
        Island::Pill => st.pill_away(ctx.monitor),
        Island::Notifications => hide_notifications(st),
        Island::Progress => st.progress_rows(ctx.monitor).is_empty(),
        _ => false,
    };
    st.islands_on(ctx.monitor).filter(|i| !empty(*i) && !there.iter().any(|t| t.0 == *i)).collect()
}
/// Where a pill of that width goes when it comes out without the others: into the middle, or to its end of the bar.
pub fn alone(st: &State, ctx: Ctx, w: f32) -> f32 {
    match anchor_zone(st, ctx, Island::Pill) {
        Some(Zone::Left) => st.cfg.bar.distance,
        Some(Zone::Right) => (ctx.w - st.cfg.bar.distance - w).floor(),
        _ => ((ctx.w - w) / 2.0).round(),
    }
}
/// Keep an open panel where it is although its row has become wider or narrower.
pub fn hold(st: &State, ctx: Ctx, places: &mut Vec<(Island, Rect)>, i: Island, x: f32) {
    let zone = |k: Island| st.zone_on(ctx.monitor, k);
    let Some(dx) = places.iter().find(|p| p.0 == i).map(|p| x - p.1.x).filter(|dx| *dx != 0.0) else { return };
    let edge = st.edge_for(ctx.monitor, i);
    let same_row = |k| !(k == Island::Pill && st.cfg.pill.detached()) && st.edge_for(ctx.monitor, k) == edge;
    let row: Vec<_> = places.iter().filter(|(k, _)| same_row(*k)).map(|(k, r)| Placed { kind: *k, x: r.x + if zone(*k) == zone(i) { dx } else { 0.0 }, w: r.w }).collect();
    let Some(panel) = row.iter().find(|p| p.kind == i) else { return };
    let row = make_room(&row, *panel, ctx.w, st.cfg.bar.island_gap as f32, st.cfg.bar.distance);
    places.retain_mut(|(k, r)| !same_row(*k) || row.iter().find(|p| p.kind == *k).map(|p| r.x = p.x).is_some());
}

pub fn from_bottom(st: &State, ctx: Ctx, y: f32) -> bool {
    if st.cfg.pill.alone() {
        false
    } else if st.cfg.bar.split || st.cfg.pill.detached() && st.edge_for(ctx.monitor, Island::Apps) == Edge::Bottom {
        y >= ctx.h * 0.5
    } else {
        st.edge_for(ctx.monitor, Island::Apps) == Edge::Bottom
    }
}

pub fn floating(st: &State, ctx: Ctx, what: &What, from: Rect, size: (f32, f32)) -> Rect {
    let centered = match what {
        What::Start => st.cfg.search.start_position(&st.cfg.bar) == smooth_core::config::StartAt::Dock,
        What::Home => anchor_zone(st, ctx, Island::Pill) == Some(Zone::Middle),
        _ => false,
    };
    let mut r = popover(st, ctx, from, size);
    if centered {
        r.x = (ctx.w - r.w) * 0.5;
    }
    r
}

pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let bottom = from_bottom(st, ctx, from.cy());
    let inset = inset(st, ctx.monitor, if bottom { Edge::Bottom } else { Edge::Top });
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min(popover_room(st, ctx).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if bottom {
        ctx.h - inset - h
    } else if st.cfg.pill.detached() && from.y >= detached_y(st, ctx) - 1. {
        (from.bottom() + GAP).min(ctx.h - h - MARGIN).max(MARGIN)
    } else {
        inset
    };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = from_bottom(st, ctx, from.cy());
    let depth = band(st, ctx.monitor, if bottom { Edge::Bottom } else { Edge::Top });
    let inside = if st.cfg.bar.dock() || depth > strip(st) { depth } else { st.cfg.bar.clearance() + (bar::pill_rest(st) + bar::H) / 2.0 };
    let y = if bottom { from.y.min(ctx.h - inside) - gap - s.1 } else { from.bottom().max(inside) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub const MORE_GAP: f32 = 6.;

/// Keep the grid between the preview and the bar, including on split bars.
pub fn above_more(st: &State, ctx: Ctx, bar_button: Rect, grid: Rect, x: f32, size: (f32, f32)) -> Rect {
    let (w, h) = size;
    let px = (x - w * 0.5).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let py = if from_bottom(st, ctx, bar_button.cy()) { grid.y - MORE_GAP - h } else { grid.bottom() + MORE_GAP };
    rect(px, py.clamp(MARGIN, (ctx.h - h - MARGIN).max(MARGIN)), w, h)
}

/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = from_bottom(st, ctx, y);
    let strip = band(st, ctx.monitor, if bottom { Edge::Bottom } else { Edge::Top });
    if if bottom { y > ctx.h - strip } else { y < strip } {
        return above(st, ctx, rect(x, if bottom { ctx.h - strip } else { strip }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// The same place on an island that slides back because the panel next to it closes.
pub fn follow_island(x: f32, was: Rect, is: Rect) -> f32 {
    is.x + (x - was.x).clamp(0.0, is.w)
}
/// Reserve the full strip only while it is visible. A solitary clock or
/// pill at the other end of the screen needs no clearance here.
pub fn corner(st: &State, ctx: Ctx, c: Corner, s: (f32, f32), bar: bool, obstacles: impl IntoIterator<Item = Rect>) -> Rect {
    let left = matches!(c, Corner::TopLeft | Corner::BottomLeft);
    let island = c == Corner::TopIsland;
    let top = island || matches!(c, Corner::TopLeft | Corner::TopCenter | Corner::TopRight);
    let dist = if island { GAP } else { st.cfg.bar.distance };
    let edge = if top { Edge::Top } else { Edge::Bottom };
    let far = if bar && !st.cfg.pill.alone() && st.edges_on(ctx.monitor).any(|e| e == edge) { band(st, ctx.monitor, edge) + dist } else { dist };
    let x = if island || matches!(c, Corner::TopCenter | Corner::BottomCenter) {
        (ctx.w - s.0) * 0.5
    } else if left {
        dist
    } else {
        ctx.w - s.0 - dist
    };
    let mut y = if top { far } else { ctx.h - s.1 - far };
    for obs in obstacles {
        if x < obs.right() && x + s.0 > obs.x && y < obs.bottom() && y + s.1 > obs.y {
            y = if top { obs.bottom() + GAP } else { obs.y - GAP - s.1 };
        }
    }
    rect(x.clamp(0., (ctx.w - s.0).max(0.)), y.clamp(0., (ctx.h - s.1).max(0.)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}
/// Keep the same fraction of the sheet under the pointer when a smaller screen shrinks it.
pub fn sheet_offset(ctx: Ctx, size: (f32, f32), at: (f32, f32), grip: (f32, f32)) -> (f32, f32) {
    let centre = middle(ctx, size);
    (at.0 - grip.0 * size.0 - centre.x, at.1 - grip.1 * size.1 - centre.y)
}
/// The same, moved away from the middle, but never off the screen. Also returns how far that was possible.
pub fn aside(ctx: Ctx, s: (f32, f32), by: (f32, f32)) -> (Rect, (f32, f32)) {
    let m = middle(ctx, s);
    let within = |at: f32, room: f32| at.clamp(MARGIN, (room - MARGIN).max(MARGIN)).round();
    let (x, y) = (within(m.x + by.0, ctx.w - m.w), within(m.y + by.1, ctx.h - m.h));
    (rect(x, y, m.w, m.h), (x - m.x, y - m.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    use smooth_core::config::DiskShows;
    use smooth_platform::power::Battery;
    use smooth_platform::stats::{Disk, Stats};
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn independent_pill_grows_without_reflowing_apps_or_adding_a_strip() {
        use smooth_core::config::{AtRest, PillPlace};
        let (mut ctx, mut st) = screen(1280., 800.);
        let sh = shared();
        st.cfg.bar.put(Island::Pill, Some(Zone::Left));
        st.cfg.pill.position = PillPlace::Top;
        st.cfg.pill.at_rest = AtRest::Greeting;
        for (edge, split) in [(Edge::Bottom, false), (Edge::Top, false), (Edge::Bottom, true)] {
            st.cfg.bar.edge = edge;
            st.cfg.bar.split = split;
            let mut resting = islands(&st, &sh, &mut ctx, None);
            let (i, pill) = resting.pop().unwrap();
            assert_eq!(i, Island::Pill);
            assert!((pill.cx() - ctx.w * 0.5).abs() < 1.);
            assert_eq!(alone(&st, ctx, pill.w), pill.x);
            assert_eq!(st.edges_on(ctx.monitor).count(), if split { 2 } else { 1 });
            if split || edge == Edge::Top {
                assert!(pill.y >= band(&st, ctx.monitor, Edge::Top));
            } else {
                assert_eq!(pill.y, GAP);
            }
            let mut open = islands(&st, &sh, &mut ctx, Some((Island::Pill, (640., 700.))));
            let panel = open.pop().unwrap().1;
            assert_eq!((panel.y, panel.cx()), (pill.y, ctx.w * 0.5));
            assert_eq!(open, resting);
            let card = corner(&st, ctx, Corner::TopIsland, (360., 70.), true, [pill]);
            assert!(card.y >= pill.bottom());
            assert!(popover(&st, ctx, pill, (360., 260.)).y >= pill.bottom());
        }
        st.cfg.pill.position = PillPlace::Only;
        let only = islands(&st, &sh, &mut ctx, None);
        assert_eq!(only.len(), 1);
        assert_eq!((only[0].0, only[0].1.y, ctx.apps), (Island::Pill, GAP, 0));
        assert!(dock_frame(&st, ctx, &only).is_none());
        st.cfg.pill.at_rest = AtRest::Nothing;
        assert!(islands(&st, &sh, &mut ctx, None).is_empty());
        assert_eq!(islands(&st, &sh, &mut ctx, Some((Island::Pill, (420., 600.)))).len(), 1);
    }

    #[test]
    fn island_spacing_survives_expansion_reservation_and_magnification() {
        let (mut ctx, mut st) = screen(1280., 800.);
        let sh = shared();
        st.cfg.bar.order = vec![Island::Cpu, Island::Apps, Island::Pill, Island::Status];
        st.cfg.bar.magnify = true;
        let edge = reserved(&st, ctx, 1.25);
        for gap in [0, 3, 8, 24] {
            st.cfg.bar.island_gap = gap;
            st.cfg.pill.reserve_width = false;
            assert_eq!(reserved(&st, ctx, 1.25), edge);
            let mut row = islands(&st, &sh, &mut ctx, None);
            assert_eq!(row.len(), 4);
            assert!(row.windows(2).all(|p| p[1].1.x - p[0].1.right() == gap as f32));
            let apps = row[1].1;
            let glass = swell(&st.cfg.bar, st.edge_for(ctx.monitor, Island::Apps), ctx.w, &mut row).unwrap();
            assert_eq!(row[1].1, apps);
            assert!(row[0].1.right() + gap as f32 <= glass.x && glass.right() + gap as f32 <= row[2].1.x);
            st.cfg.pill.reserve_width = true;
            for open in [None, Some((Island::Status, (360., 300.)))] {
                let row = islands(&st, &sh, &mut ctx, open);
                assert!(row.windows(2).all(|p| p[1].1.x - p[0].1.right() >= gap as f32));
            }
        }
    }
    #[test]
    fn magnification_keeps_the_last_island_and_only_moves_near_neighbours() {
        let (_, st) = screen(960., 540.);
        let apps = rect(68., 400., 100., 40.);
        let row = [(Island::Cpu, rect(20., 400., 40., 40.)), (Island::Apps, apps), (Island::Memory, rect(176., 400., 40., 40.)), (Island::Clock, rect(244., 400., 40., 40.))];
        for width in [284., 320.] {
            let mut places = row;
            let glass = swell(&st.cfg.bar, Edge::Bottom, width, &mut places).unwrap();
            assert_eq!(places[1].1, apps);
            assert_eq!(glass.cx(), apps.cx());
            assert!(places[0].1.right() + GAP <= glass.x);
            assert!(places[2].1.x >= glass.right() + GAP);
            assert_eq!(places[3], row[3]);
        }
        let mut tight = row[..3].to_vec();
        let glass = swell(&st.cfg.bar, Edge::Bottom, 216., &mut tight).unwrap();
        assert_eq!(tight, row[..3]);
        assert_eq!(glass.w, apps.w);
        assert!(glass.h > apps.h);
    }
    #[test]
    fn an_empty_bell_can_hide_without_dismissing_its_list() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920., 1080.);
        let bell = Island::Notifications;
        st.cfg.bar.put(bell, Some(Zone::Right));
        let mut shown = |st: &State, grown| islands(st, &sh, &mut ctx, grown).iter().any(|i| i.0 == bell);
        assert!(shown(&st, None));
        st.cfg.bar.hide_empty_notifications = true;
        assert!(!shown(&st, None));
        assert!(shown(&st, Some((bell, (440., 330.)))));
        assert!(!no_room(&st, &sh, ctx).contains(&bell));
    }
    #[test]
    fn oled_motion_is_bounded_per_screen_and_preserves_capacity_and_work_area() {
        use crate::state::Display;
        let (mut ctx, mut st) = screen(1280., 800.);
        st.displays = [(0, "desk"), (1, "oled")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        let sh = shared();
        st.cfg.bar.order = vec![Island::Apps];
        st.cfg.bar.left = vec![Island::Pill];
        st.cfg.bar.right = vec![Island::Status];
        st.cfg.bar.on_screen("oled", |o| o.pixel_shift = Some(true));
        st.cfg = smooth_core::config::Config::parse(&st.cfg.text().unwrap());
        ctx.monitor = 1;
        for edge in [Edge::Bottom, Edge::Top] {
            st.cfg.bar.edge = edge;
            for margin in [0., 1., 8.] {
                st.cfg.bar.distance = margin;
                st.pixel_step = 0;
                let start = islands(&st, &sh, &mut ctx, None);
                let work = reserved(&st, ctx, 1.5);
                let count = ctx.apps;
                for step in 1..=8 {
                    st.pixel_step = step;
                    assert_eq!(st.pixel_shift(0), (0., 0.));
                    let moved = islands(&st, &sh, &mut ctx, None);
                    assert_eq!(moved.len(), start.len());
                    let dx = moved[0].1.x - start[0].1.x;
                    let dy = moved[0].1.y - start[0].1.y;
                    assert!(dx.abs() <= 2. && dy.abs() <= 2.);
                    if margin >= 2. && step != 8 {
                        assert_ne!((dx, dy), (0., 0.));
                    }
                    for ((i, r), (j, orig)) in moved.iter().zip(&start) {
                        assert_eq!(i, j);
                        assert_eq!(*r, orig.offset(dx, dy));
                        assert!(r.x >= 0. && r.right() <= ctx.w && r.y >= 0. && r.bottom() <= ctx.h);
                    }
                    assert_eq!((ctx.apps, reserved(&st, ctx, 1.5)), (count, work));
                }
            }
        }
        st.cfg.bar.pixel_shift = true;
        st.cfg.bar.on_screen("oled", |o| o.pixel_shift = Some(false));
        st.pixel_step = 2;
        assert_ne!(st.pixel_shift(0), (0., 0.));
        assert_eq!(st.pixel_shift(1), (0., 0.));
    }
    #[test]
    fn changing_music_and_loading_lyrics_do_not_move_a_pointed_row() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1600., 900.);
        st.cfg.bar.order = vec![Island::Status, Island::Pill, Island::Apps];
        st.cfg.pill.lyrics = true;
        let mut song = crate::state::tests::track("player", true);
        song.title = "Short".into();
        song.artist.clear();
        for keys in [false, true] {
            st.cfg.pill.always_keys = keys;
            for wave in [true, false] {
                st.cfg.pill.waveform = wave;
                st.lyrics = None;
                st.track = Some(song.clone());
                let before = islands(&st, &sh, &mut ctx, None);
                let width = before.iter().find(|a| a.0 == Island::Pill).unwrap().1.w;
                st.lyrics_pending = true;
                let pending = islands(&st, &sh, &mut ctx, None);
                assert_ne!(pending, before);
                st.cfg.pill.pill_lyrics = false;
                assert_eq!(islands(&st, &sh, &mut ctx, None), before);
                st.cfg.pill.pill_lyrics = true;
                st.track.as_mut().unwrap().playing = false;
                assert_eq!(islands(&st, &sh, &mut ctx, None), before);
                st.track.as_mut().unwrap().playing = true;
                st.lyrics_pending = false;
                st.lyrics = Some([].into());
                assert_eq!(islands(&st, &sh, &mut ctx, None), before);
                st.lyrics = None;
                st.held_music = Some((ctx.monitor, width));
                st.track.as_mut().unwrap().title = "Long title ".repeat(10);
                assert_eq!(islands(&st, &sh, &mut ctx, None), before);
                st.lyrics = Some([smooth_core::lyrics::Line { at: 0., text: "Line".into() }].into());
                assert_eq!(islands(&st, &sh, &mut ctx, None), before);
                assert_eq!(st.music_width(ctx.monitor + 1), None);
                st.held_music = None;
                let sung = islands(&st, &sh, &mut ctx, None);
                assert_ne!(sung, before);
                assert_eq!(sung, pending);
                st.held_music = Some((ctx.monitor, bar::size(&st, &sh, ctx, Island::Pill).0));
                st.lyrics = None;
                assert_eq!(islands(&st, &sh, &mut ctx, None), sung);
                st.held_music = None;
            }
        }
    }
    #[test]
    fn a_reserved_pill_at_the_outer_edge_keeps_the_configured_margin() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920., 1080.);
        st.cfg.pill.at_rest = smooth_core::config::AtRest::Dot;
        st.cfg.pill.reserve_width = true;
        st.cfg.bar.order = vec![Island::Apps, Island::Status];
        for side in [Zone::Right, Zone::Left] {
            st.cfg.bar.left.clear();
            st.cfg.bar.right.clear();
            st.cfg.bar.put(Island::Pill, Some(side));
            for playing in [false, true] {
                st.track = playing.then(|| crate::state::tests::track("player", true));
                let row = islands(&st, &sh, &mut ctx, None);
                let r = row.iter().find(|p| p.0 == Island::Pill).unwrap().1;
                assert_eq!(if side == Zone::Right { ctx.w - r.right() } else { r.x }, st.cfg.bar.distance);
                assert_eq!(r.w, bar::size(&st, &sh, ctx, Island::Pill).0);
            }
        }
    }
    #[test]
    fn minimum_pill_width_spends_only_spare_room() {
        use smooth_core::config::{AtRest, PillPlace, PillWidth};
        let (mut ctx, mut st) = screen(1280., 800.);
        let sh = shared();
        st.cfg.bar.order = vec![Island::Pill, Island::Apps];
        st.cfg.bar.left.clear();
        st.cfg.bar.right.clear();
        st.cfg.pill.at_rest = AtRest::Words;
        st.cfg.pill.words = "Hi".into();
        let pill = |st: &State, ctx: &mut Ctx| islands(st, &sh, ctx, None).into_iter().find(|p| p.0 == Island::Pill).unwrap().1;
        for position in [PillPlace::Top, PillPlace::Only, PillPlace::Bar] {
            st.cfg.pill.position = position;
            for reserve in [true, false] {
                st.cfg.pill.reserve_width = reserve;
                for (width, pixels) in [(PillWidth::Medium, 220.), (PillWidth::Wide, 340.)] {
                    st.cfg.pill.width = width;
                    let r = pill(&st, &mut ctx);
                    assert_eq!(r.w, pixels);
                    if st.cfg.pill.detached() {
                        assert_eq!(r.cx(), ctx.w * 0.5);
                    }
                }
            }
            st.cfg.pill.at_rest = AtRest::Dot;
            assert_eq!(pill(&st, &mut ctx).w, bar::H);
            st.cfg.pill.at_rest = AtRest::Nothing;
            assert!(!islands(&st, &sh, &mut ctx, None).iter().any(|p| p.0 == Island::Pill));
            st.cfg.pill.at_rest = AtRest::Words;
        }
        ctx.w = 480.;
        st.tasks = (0..15).map(|i| smooth_core::tasks::Task { id: i.to_string(), windows: vec![], pinned: true }).collect();
        st.cfg.pill.width = PillWidth::Auto;
        let natural = pill(&st, &mut ctx).w;
        let count = ctx.apps;
        st.cfg.pill.width = PillWidth::Wide;
        let squeezed = pill(&st, &mut ctx).w;
        assert!(squeezed >= natural && squeezed < 340.);
        assert_eq!(count, ctx.apps);
    }
    #[test]
    fn a_pill_slot_holds_neighbours_without_hiding_any_apps_or_enlarging_the_dot() {
        use smooth_core::config::AtRest;
        let sh = shared();
        let (mut ctx, mut st) = screen(1920., 1080.);
        st.cfg.pill.at_rest = AtRest::Dot;
        st.cfg.bar.order = vec![Island::Status, Island::Pill, Island::Apps];
        st.cfg.bar.left.clear();
        st.cfg.bar.right.clear();
        assert!(!st.cfg.pill.reserve_width);
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            st.cfg.pill.reserve_width = true;
            let dot = islands(&st, &sh, &mut ctx, None);
            assert_eq!(dot[1].1.w, bar::H);
            st.track = Some(crate::state::tests::track("player", true));
            let playing = islands(&st, &sh, &mut ctx, None);
            assert!(playing[1].1.w > bar::H);
            assert_eq!(playing[1].1.cx(), dot[1].1.cx());
            assert_eq!((playing[0], playing[2]), (dot[0], dot[2]));
            st.track = None;
        }
        ctx.w = 480.;
        st.tasks = (0..15).map(|i| smooth_core::tasks::Task { id: i.to_string(), windows: vec![], pinned: true }).collect();
        st.cfg.pill.reserve_width = false;
        let row = islands(&st, &sh, &mut ctx, None);
        let count = ctx.apps;
        st.cfg.pill.reserve_width = true;
        let reserved = islands(&st, &sh, &mut ctx, None);
        assert_eq!((row.len(), count), (reserved.len(), ctx.apps));
        assert!(reserved.windows(2).all(|p| p[0].1.right() + GAP <= p[1].1.x));
    }
    #[test]
    fn the_pill_can_rest_in_other_ways() {
        use smooth_core::config::AtRest;
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let width = |st: &State| bar::size(st, &sh, ctx, Island::Pill).0;
        let greeting = width(&st);
        // Without words of one's own it still greets, and long ones end somewhere.
        st.cfg.pill.at_rest = AtRest::Words;
        assert_eq!(width(&st), greeting);
        st.cfg.pill.words = "Hi".into();
        assert!(width(&st) < greeting);
        for words in ["Quick controls", "Volume"] {
            st.cfg.pill.words = words.into();
            for edge in [Edge::Bottom, Edge::Top] {
                let mut ctx = ctx;
                st.cfg.bar.edge = edge;
                let before = islands(&st, &sh, &mut ctx, None);
                assert!(before.iter().any(|(i, _)| *i == Island::Apps));
                st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
                assert_eq!(islands(&st, &sh, &mut ctx, None), before);
                st.volume_until = None;
                st.light = Some((0.75, std::time::Instant::now() + std::time::Duration::from_secs(60)));
                assert_eq!(islands(&st, &sh, &mut ctx, None), before);
                st.light = None;
            }
        }
        st.cfg.pill.words = "word ".repeat(200);
        assert!(width(&st) < 400.0);
        // Until there is a forecast, the date.
        st.cfg.pill.at_rest = AtRest::Date;
        let date = width(&st);
        st.cfg.pill.at_rest = AtRest::Weather;
        assert_eq!(width(&st), date);
        st.cfg.pill.at_rest = AtRest::Dot;
        assert_eq!(width(&st), bar::H);
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            let row = islands(&st, &sh, &mut ctx, None);
            let item = |i| row.iter().find(|p| p.0 == i).unwrap().1;
            assert_eq!(item(Island::Pill).y, item(Island::Apps).y);
            assert_eq!(item(Island::Pill).h, bar::H);
            let clearance = inset(&st, ctx.monitor, edge);
            st.track = Some(crate::state::tests::track("player", true));
            assert_eq!(bar::size(&st, &sh, ctx, Island::Pill).1, bar::PILL_H);
            assert_eq!(inset(&st, ctx.monitor, edge), clearance);
            st.track = None;
        }
        st.cfg.pill.equal = true;
        assert_eq!(bar::size(&st, &sh, ctx, Island::Pill), (bar::H, bar::H));
        st.track = Some(crate::state::tests::track("player", true));
        assert_eq!(bar::size(&st, &sh, ctx, Island::Pill).1, bar::H);
        assert_eq!(strip(&st), st.cfg.bar.clearance() + bar::H + 4.);
        st.track = None;
        st.cfg.pill.equal = false;

        st.cfg.pill.at_rest = AtRest::Nothing;
        let mut shown = |st: &State, grown| islands(st, &sh, &mut ctx, grown).iter().any(|i| i.0 == Island::Pill);
        assert!(!shown(&st, None));
        assert!(!shown(&st, Some((Island::Status, (384.0, 500.0)))));
        assert!(shown(&st, Some((Island::Pill, (456.0, 700.0)))));
        st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
        assert!(shown(&st, None));
        st.cfg.pill.visible = false;
        assert!(!shown(&st, None));
        assert!(shown(&st, Some((Island::Pill, (456.0, 700.0)))));
        st.cfg.pill.visible = true;
        assert!(shown(&st, None));
    }
    #[test]
    fn touch_keyboard_stays_on_a_crowded_tablet_bar() {
        let sh = shared();
        let (mut ctx, mut st) = screen(900., 720.);
        for i in [Island::Cpu, Island::Memory, Island::Network, Island::Gpu, Island::Disk, Island::TouchKeyboard] {
            st.cfg.bar.put(i, Some(Zone::Right));
        }
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.len() < st.islands_on(ctx.monitor).count());
        assert!(shown.iter().any(|(i, _)| *i == Island::TouchKeyboard));
    }
    #[test]
    fn near_the_edge_automatic_gaps_shrink_but_manual_gaps_stay() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920., 1080.);
        st.cfg.bar.backing = Backing::Off;
        st.cfg.bar.hide = smooth_core::config::Hide::Never;
        st.cfg.bar.reserve_space = true;
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            for distance in [0., 1., 2., 3., 4., 8.] {
                st.cfg.bar.distance = distance;
                for setting in [0, 1, 4] {
                    st.cfg.bar.window_gap = setting;
                    let expected = if setting == 0 { distance.min(4.) } else { setting as f32 };
                    let row = islands(&st, &sh, &mut ctx, None);
                    let pill = row.iter().find(|p| p.0 == Island::Pill).unwrap().1;
                    for scale in [1., 1.25, 1.5, 1.75, 2.] {
                        let r = crate::surface::px(pill, scale);
                        let end = if edge == Edge::Top { r.bottom() } else { ctx.h * scale - r.y };
                        let gap = reserved_on(&st, ctx, scale, edge) as f32 - end;
                        assert_eq!(gap, (expected * scale).round(), "{edge:?} distance={distance} choice={setting} scale={scale}");
                    }
                }
            }
        }
    }
    #[test]
    fn compact_window_gap_tracks_the_drawn_edge_at_fractional_scale() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920., 1080.);
        st.cfg.bar.backing = Backing::Off;
        st.cfg.bar.hide = smooth_core::config::Hide::Never;
        st.cfg.bar.distance = 7.;
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            for gap in 1..=3 {
                st.cfg.bar.window_gap = gap;
                let positions = islands(&st, &sh, &mut ctx, None);
                assert!(!positions.is_empty());
                for scale in [1., 1.25, 1.5, 1.75, 2.] {
                    let keep = reserved_on(&st, ctx, scale, edge);
                    for (_, pos) in &positions {
                        let r = crate::surface::px(*pos, scale);
                        let end = if edge == Edge::Top { r.bottom() } else { ctx.h * scale - r.y };
                        assert_eq!(keep as f32 - end, (f32::from(gap) * scale).round());
                    }
                }
            }
        }
        st.cfg.bar.backing = Backing::Filled;
        assert_eq!(reserved(&st, ctx, 1.), strip(&st) as i32);
    }
    #[test]
    fn flush_islands_meet_the_work_area_at_both_edges() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920., 1080.);
        st.cfg.bar.backing = Backing::Off;
        st.cfg.bar.hide = smooth_core::config::Hide::Never;
        st.cfg.bar.flush = true;
        st.cfg.bar.distance = 8.;
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            for equal in [true, false] {
                st.cfg.pill.equal = equal;
                for scale in [1., 1.25, 1.5, 1.75] {
                    let keep = reserved(&st, ctx, scale);
                    let positions = islands(&st, &sh, &mut ctx, None);
                    assert!(positions.len() > 1);
                    for (_, pos) in positions {
                        let r = crate::surface::px(pos, scale);
                        let end = if edge == Edge::Top { r.bottom() } else { ctx.h * scale - r.y };
                        assert_eq!(end, keep as f32);
                    }
                }
            }
        }
        st.cfg.bar.backing = Backing::Filled;
        assert_eq!(reserved(&st, ctx, 1.), strip(&st) as i32);
        st.cfg.bar.backing = Backing::Off;
        st.cfg.bar.flush = false;
        assert_eq!(reserved(&st, ctx, 1.), strip(&st) as i32);
    }
    #[test]
    fn top_island_centres_below_visible_top_content_only() {
        for width in [360., 1920.] {
            let (ctx, mut st) = screen(width, 1080.);
            st.cfg.bar.distance = 24.;
            for (edge, split) in [(Edge::Bottom, false), (Edge::Top, false), (Edge::Bottom, true)] {
                st.cfg.bar.edge = edge;
                st.cfg.bar.split = split;
                let place = |bar, obs| corner(&st, ctx, Corner::TopIsland, (320., 68.), bar, obs);
                let top = place(true, None);
                assert_eq!(top.cx(), width / 2.);
                assert_eq!(
                    top.y,
                    GAP + if split {
                        bar::pill_rest(&st)
                    } else if edge == Edge::Top {
                        strip(&st)
                    } else {
                        0.
                    }
                );
                assert_eq!(place(false, None).y, GAP);
                let clock = rect(width / 2. - 80., 12., 160., 42.);
                assert_eq!(place(false, Some(clock)).y, clock.bottom() + GAP);
            }
        }
    }
    #[test]
    fn a_card_in_a_corner_is_clear_of_the_bar() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        for edge in [Edge::Bottom, Edge::Top] {
            st.cfg.bar.edge = edge;
            for c in [Corner::TopLeft, Corner::TopCenter, Corner::TopRight, Corner::BottomLeft, Corner::BottomCenter, Corner::BottomRight] {
                for distance in [0., 8., 16., 24.] {
                    st.cfg.bar.distance = distance;
                    let place = |bar, obs| corner(&st, ctx, c, (360., 90.), bar, obs);
                    let top = matches!(c, Corner::TopLeft | Corner::TopCenter | Corner::TopRight);
                    let centered = matches!(c, Corner::TopCenter | Corner::BottomCenter);
                    let left = matches!(c, Corner::TopLeft | Corner::BottomLeft);
                    let offset = |r: Rect| if top { r.y } else { ctx.h - r.bottom() };
                    let hidden = place(false, None);
                    if centered {
                        assert_eq!(hidden.cx(), ctx.w / 2.);
                    } else {
                        assert_eq!(if left { hidden.x } else { ctx.w - hidden.right() }, distance);
                    }
                    assert_eq!(offset(hidden), distance);
                    assert_eq!(offset(place(true, None)), distance + if top == (edge == Edge::Top) { strip(&st) } else { 0. });
                    let y = if top { distance } else { ctx.h - distance - 46. };
                    assert_eq!(place(false, Some(rect(if centered { 0. } else { 880. }, y, 160., 46.))), hidden);
                    assert_eq!(offset(place(false, Some(rect(hidden.x, y, 140., 46.)))), distance + 46. + GAP);
                }
            }
        }
    }
    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        // A program can give the same number to all of its icons, one window each: one pin shows them all.
        let one = bar::size(&st, &sh, ctx, Island::Tray).0;
        st.tray.push(st.tray[0].clone());
        assert!(bar::size(&st, &sh, ctx, Island::Tray).0 > one);
        st.tray.pop();
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
        // The arrow has the rest: what has no room and what is not pinned, but nothing that is hidden.
        st.cfg.bar.tray_arrow = true;
        st.cfg.bar.toggle_tray_pin("app:chat:2");
        let others = bar::other_tray(&st, ctx);
        assert!(!others.contains(&0) && others.contains(&1) && others.contains(&29));
        st.cfg.bar.tray_pins.clear();
        assert_eq!(bar::other_tray(&st, ctx).len(), 30);
        assert!(bar::size(&st, &sh, ctx, Island::Tray).0 > 0.0);
        st.cfg.bar.tray_all = true;
        st.cfg.bar.toggle_tray_pin("app:chat:30");
        for w in [640., 1280., 1920.] {
            let screen = Ctx { w, ..ctx };
            let others = bar::other_tray(&st, screen);
            assert!(!others.contains(&29) && others.contains(&28));
            assert!(bar::size(&st, &sh, screen, Island::Tray).0 <= w * 0.30);
            st.cfg.bar.tray_arrow = false;
            assert!(bar::size(&st, &sh, screen, Island::Tray).0 <= w * 0.30);
            st.cfg.bar.tray_arrow = true;
        }
        st.cfg.bar.toggle_tray_pin("app:chat:30");
        assert!(bar::size(&st, &sh, ctx, Island::Tray).0 > 38.);
        for i in 1..=30 {
            st.cfg.bar.toggle_tray_hidden(&format!("app:chat:{i}"));
        }
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn floating_start_and_home_center_without_detaching_from_the_bar() {
        use smooth_core::config::StartAt;
        let (ctx, mut st) = screen(1365., 768.);
        st.cfg.bar.floating_panels = true;
        st.cfg.bar.middle_align = Zone::Middle;
        st.cfg.bar.put(Island::Pill, Some(Zone::Middle));
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            let from = rect(72., 0., 40., 40.);
            let size = (520., 550.);
            let button = popover(&st, ctx, from, size);
            for at in [StartAt::Pill, StartAt::Apps, StartAt::Dock] {
                st.cfg.search.start_at = at;
                for what in [What::Start, What::Home] {
                    let r = floating(&st, ctx, &what, from, size);
                    assert_eq!((r.cx(), r.y), (ctx.w * 0.5, button.y));
                }
            }
            st.cfg.search.start_at = StartAt::Button;
            assert_eq!(floating(&st, ctx, &What::Start, from, size), button);
            assert_eq!(floating(&st, ctx, &What::Shot, from, size), button);
        }
    }
    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for (edge, distance) in [(Edge::Bottom, 8.0), (Edge::Top, 8.0), (Edge::Bottom, 0.0), (Edge::Top, 24.0)] {
                (st.cfg.bar.edge, st.cfg.bar.distance) = (edge, distance);
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn clock_and_start_expand_in_place_without_bringing_back_an_idle_pill() {
        use crate::overlay::grows_from;
        use crate::state::Display;
        use smooth_core::config::{AtRest, StartAt};
        let sh = shared();
        let (mut ctx, mut st) = screen(1366., 768.);
        st.cfg.pill.at_rest = AtRest::Nothing;
        st.cfg.search.start_at = StartAt::Apps;
        st.cfg.status.calendar = true;
        st.cfg.bar.all_screens = true;
        st.cfg.bar.put(Island::Clock, Some(Zone::Right));
        st.displays = [(1, "one"), (2, "two")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.cfg.bar.on_screen("two", |s| s.without.push(Island::Clock));
        for (monitor, clock) in [(1, Island::Clock), (2, Island::Status)] {
            ctx.monitor = monitor;
            for edge in [Edge::Top, Edge::Bottom] {
                st.cfg.bar.edge = edge;
                for (what, island) in [(What::Calendar, clock), (What::Start, Island::Apps)] {
                    assert_eq!(grows_from(&st, &what, monitor), Some(island));
                    let size = crate::views::size(&st, &sh, ctx, &what);
                    let row = islands(&st, &sh, &mut ctx, Some((island, size)));
                    assert!(!row.iter().any(|x| x.0 == Island::Pill));
                    let r = row.iter().find(|x| x.0 == island).unwrap().1;
                    assert_eq!((r.w, r.h), size);
                    assert!(r.x >= 0. && r.y >= 0. && r.right() <= ctx.w && r.bottom() <= ctx.h);
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::PILL_H - 10.0);
        }
    }
    #[test]
    fn hidden_clock_keeps_its_place_without_moving_apps() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1366., 768.);
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            for zone in [None, Some(Zone::Left), Some(Zone::Right)] {
                st.cfg.bar.put(Island::Clock, zone);
                let original = islands(&st, &sh, &mut ctx, None);
                let mut hidden = original.clone();
                hidden_clock(&st, &sh, ctx, &mut hidden);
                assert_eq!(hidden[..original.len()], original);
                let mut clocks = hidden.iter().filter(|(i, _)| *i == Island::Clock);
                let (_, r) = clocks.next().unwrap();
                assert!(r.x >= 0. && r.right() <= ctx.w && r.y >= 0. && r.bottom() <= ctx.h);
                assert!(clocks.next().is_none());
                if zone.is_none() {
                    let status = original.iter().find(|(i, _)| *i == Island::Status).unwrap().1;
                    assert_eq!(r.cy(), status.cy());
                }
            }
        }
    }
    #[test]
    fn the_button_for_the_desktop_goes_to_the_corner() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.4, 864.0);
        let before = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.put(Island::ShowDesktop, Some(Zone::Right));
        let mut after = islands(&st, &sh, &mut ctx, None);
        let (i, r) = after.pop().unwrap();
        assert_eq!((i, r.w, r.h), (Island::ShowDesktop, bar::H, bar::H));
        assert!((ctx.w - MARGIN - 1.0..=ctx.w - MARGIN).contains(&r.right()));
        assert_eq!(after, before, "the others do not make room for it");
        // It gives way to a panel that needs its place.
        for (w, stays) in [(300.0, true), (1500.0, false)] {
            let v = islands(&st, &sh, &mut ctx, Some((Island::Pill, (w, 500.0))));
            assert_eq!(v.iter().any(|(i, _)| *i == Island::ShowDesktop), stays);
        }
        // Without room to stand apart it follows the others.
        let w = before.last().unwrap().1.right() - before[0].1.x + 2.0 * MARGIN + GAP + bar::H;
        let v = islands(&st, &sh, &mut screen(w, 864.0).0, None);
        assert_eq!(v[v.len() - 2].1.right() + GAP, v[v.len() - 1].1.x);
    }
    /// Start and the apps on the left, what tells something on the right, the pill in between.
    fn spread(st: &mut State) {
        st.cfg.bar.order = vec![Island::Pill];
        st.cfg.bar.left = vec![Island::Apps];
        st.cfg.bar.right = vec![Island::Disk, Island::Memory, Island::Cpu, Island::Status, Island::ShowDesktop];
        st.tasks = (0..12).map(|i| smooth_core::tasks::Task { id: i.to_string(), pinned: true, ..Default::default() }).collect();
    }
    #[test]
    fn full_width_yields_to_a_panel_without_changing_app_capacity() {
        let sh = shared();
        let (mut ctx, mut st) = screen(2560., 1440.);
        spread(&mut st);
        let initial = islands(&st, &sh, &mut ctx, None);
        let count = ctx.apps;
        st.cfg.bar.wide = true;
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            let row = islands(&st, &sh, &mut ctx, None);
            assert!(row[0].1.w > initial[0].1.w);
            for kind in [Island::Pill, Island::Status] {
                let open = islands(&st, &sh, &mut ctx, Some((kind, (460., 480.))));
                assert_eq!(ctx.apps, count);
                assert_eq!(open.len(), initial.len());
                assert_eq!(open.iter().find(|p| p.0 == kind).unwrap().1.w, 460.);
                assert!(open[0].1.w < row[0].1.w);
                assert_eq!(open[0].1.x, st.cfg.bar.distance);
                assert_eq!(open.last().unwrap().1.right(), ctx.w - st.cfg.bar.distance);
                assert!(open.windows(2).all(|pair| pair[1].1.x - pair[0].1.right() == GAP));
            }
            // When even the compact row cannot fit, don't expand it before grow().
            let large = Some((Island::Pill, (1900., 480.)));
            let wide = islands(&st, &sh, &mut ctx, large);
            st.cfg.bar.wide = false;
            assert_eq!(wide, islands(&st, &sh, &mut ctx, large));
            st.cfg.bar.wide = true;
        }
    }
    #[test]
    fn the_pill_stays_put_as_apps_open_and_close() {
        let sh = shared();
        for width in [1536., 2048.] {
            let (mut ctx, mut st) = screen(width, 1152.);
            st.cfg.bar.order = vec![Island::Apps, Island::Pill, Island::Tray, Island::Status];
            st.cfg.bar.center_pill = true;
            for n in 0..9 {
                let row = islands(&st, &sh, &mut ctx, None);
                let pill = row.iter().find(|p| p.0 == Island::Pill).unwrap().1;
                assert_eq!(pill.cx(), width / 2.);
                assert!(row.windows(2).all(|p| (p[1].1.x - p[0].1.right() - GAP).abs() < 0.01));
                st.tasks.push(smooth_core::tasks::Task { id: n.to_string(), pinned: true, ..Default::default() });
            }
            st.cfg.pill.visible = false;
            let hidden = islands(&st, &sh, &mut ctx, None);
            st.cfg.bar.center_pill = false;
            assert_eq!(hidden, islands(&st, &sh, &mut ctx, None));
        }
    }
    #[test]
    fn packing_the_middle_respects_centered_screens_and_opens_towards_free_space() {
        let sh = shared();
        let (mut ctx, mut st) = screen(2560., 1440.);
        spread(&mut st);
        st.displays = (0..2).map(|monitor| crate::state::Display { monitor, key: monitor.to_string(), name: monitor.to_string(), mirrors: vec![] }).collect();
        st.cfg.bar.on_screen("1", |s| s.layout = ScreenLayout::Center);
        for align in [Zone::Left, Zone::Right] {
            st.cfg.bar.middle_align = align;
            ctx.monitor = 0;
            let rest = islands(&st, &sh, &mut ctx, None);
            let panel = islands(&st, &sh, &mut ctx, Some((Island::Pill, (456., 500.))));
            for v in [&rest, &panel] {
                let i = if align == Zone::Left { 0 } else { 1 };
                assert_eq!(v[i].1.right() + GAP, v[i + 1].1.x);
                assert_eq!(v.len(), rest.len());
            }
            ctx.monitor = 1;
            let centered = islands(&st, &sh, &mut ctx, None);
            assert!((centered[0].1.x - (ctx.w - centered.last().unwrap().1.right())).abs() <= 1.);
            assert_eq!(alone(&st, ctx, 60.), 1250.);
        }
    }

    #[test]
    fn islands_keep_to_their_ends_on_every_screen() {
        let sh = shared();
        for (w, h) in [(2560.0, 1440.0), (1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0), (960.0, 540.0), (720.0, 1280.0)] {
            for edge in [Edge::Bottom, Edge::Top] {
                let (mut ctx, mut st) = screen(w, h);
                spread(&mut st);
                st.cfg.bar.edge = edge;
                for grown in [None, Some((Island::Status, (384.0, 500.0))), Some((Island::Pill, (456.0, 500.0))), Some((Island::Apps, (600.0, 500.0)))] {
                    let v = islands(&st, &sh, &mut ctx, grown);
                    assert!(v.windows(2).all(|p| p[0].1.right() + GAP <= p[1].1.x + 0.01), "{v:?} on {w}");
                    assert!(v.iter().all(|(_, r)| r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= 0.0 && r.bottom() <= h), "{v:?} on {w}");
                    if grown.is_none() {
                        assert_eq!((v[0].0, v[0].1.x), (Island::Apps, MARGIN));
                        assert_eq!(v.last().unwrap().1.right(), w - MARGIN);
                        for must in [Island::Pill, Island::Status, Island::Apps] {
                            assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
                        }
                    }
                }
                // The room between the pill and the right-hand group depends on font metrics.
                if w >= 1920.0 {
                    let rest = islands(&st, &sh, &mut ctx, None);
                    assert!((rest[1].1.cx() - w / 2.0).abs() <= 1.0, "{rest:?}");
                    let status = rest.iter().find(|(i, _)| *i == Island::Status).unwrap().1;
                    let limit = status.w + rest[2].1.x - rest[1].1.right() - GAP;
                    for width in [384.0, limit, limit + 3.0] {
                        let open = islands(&st, &sh, &mut ctx, Some((Island::Status, (width, 500.0))));
                        // The apps stay put. Once the gap runs out, the pill moves
                        // by exactly the missing width, not by the entire expansion.
                        assert_eq!(open[0], rest[0]);
                        let (kind, pill) = rest[1];
                        assert_eq!(open[1], (kind, pill.offset(-(width - limit).max(0.0), 0.0)), "panel {width}, limit {limit}");
                        assert!(open[1].1.right() + GAP <= open[2].1.x);
                    }
                }
            }
        }
    }
    #[test]
    fn what_is_clicked_stays_longer_than_what_is_read() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1000.0, 900.0);
        spread(&mut st);
        let v = islands(&st, &sh, &mut ctx, None);
        let on = |i| v.iter().any(|x| x.0 == i);
        assert!(on(Island::ShowDesktop) && !on(Island::Cpu), "{v:?}");
    }
    #[test]
    fn an_open_panel_stays_where_it_is_when_its_row_grows() {
        let sh = shared();
        for right in [false, true] {
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            if right {
                spread(&mut st);
            }
            let open = Some((Island::Status, (384.0, 500.0)));
            let was = islands(&st, &sh, &mut ctx, open);
            let x = was.iter().find(|p| p.0 == Island::Status).unwrap().1.x;
            st.cfg.bar.put(Island::Network, Some(if right { Zone::Right } else { Zone::Middle }));
            let mut now = islands(&st, &sh, &mut ctx, open);
            hold(&st, ctx, &mut now, Island::Status, x);
            assert_eq!(now.iter().find(|p| p.0 == Island::Status).unwrap().1.x, x);
            assert!(now.windows(2).all(|p| p[0].1.right() + GAP <= p[1].1.x + 0.01), "{now:?}");
        }
    }
    #[test]
    fn detached_start_does_not_leave_an_empty_apps_island() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1366., 768.);
        st.cfg.bar.put(Island::Start, Some(Zone::Left));
        let row = islands(&st, &sh, &mut ctx, None);
        assert!(row.iter().any(|p| p.0 == Island::Start && p.1.w == bar::H));
        assert!(!row.iter().any(|p| p.0 == Island::Apps));
        assert!(!no_room(&st, &sh, ctx).contains(&Island::Apps));
        st.cfg.bar.recycle_bin = true;
        assert!(islands(&st, &sh, &mut ctx, None).iter().any(|p| p.0 == Island::Apps));
        st.cfg.bar.split = true;
        assert_eq!(st.cfg.bar.edge_for(Island::Start), Edge::Bottom);
        st.cfg.bar.put(Island::Start, None);
        st.cfg.bar.recycle_bin = false;
        assert!(islands(&st, &sh, &mut ctx, None).iter().any(|p| p.0 == Island::Apps));
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        for (standalone, pinned) in [(false, false), (false, true), (true, true)] {
            st.tasks = pinned.then(|| smooth_core::tasks::Task { id: "pinned".into(), pinned: true, ..Default::default() }).into_iter().collect();
            st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| standalone || *i != Island::Start).collect();
            for w in [1920.0, 1366.0, 1080.0, 800.0] {
                let mut ctx = screen(w, 900.0).0;
                let v = islands(&st, &sh, &mut ctx, None);
                assert_eq!(ctx.apps, usize::from(pinned));
                assert_eq!(v.iter().any(|i| i.0 == Island::Start), standalone);
                for must in [Island::Pill, Island::Status, Island::Apps] {
                    assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
                }
                let (first, last) = (v[0].1, v[v.len() - 1].1);
                assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
            }
        }
    }
    #[test]
    fn an_open_widget_survives_a_tighter_bar() {
        let sh = shared();
        for i in [Island::Cpu, Island::Ai, Island::Wallpaper] {
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            st.cfg.bar.order = vec![Island::Apps, Island::Pill, i, Island::Status];
            let row = islands(&st, &sh, &mut ctx, None);
            // Just too narrow for the button at rest.
            let margin = st.cfg.bar.distance;
            ctx.w = row.last().unwrap().1.right() - row[0].1.x + 2.0 * margin - 1.0;
            assert!(no_room(&st, &sh, ctx).contains(&i));
            let size = crate::views::widgets::size(&st, ctx, &What::Widget(i));
            let open = islands(&st, &sh, &mut ctx, Some((i, size)));
            let panel = open.iter().find(|p| p.0 == i).unwrap().1;
            assert_eq!((panel.w, panel.h), size);
            assert!(panel.x >= margin && panel.right() <= ctx.w - margin);
        }
    }
    #[test]
    fn moved_settings_stay_on_the_screen() {
        let (ctx, _) = screen(1366.0, 768.0);
        let (r, by) = aside(ctx, (880.0, 620.0), (0.0, 0.0));
        assert_eq!((r, by), (middle(ctx, (880.0, 620.0)), (0.0, 0.0)));
        let (r, by) = aside(ctx, (880.0, 620.0), (5000.0, -5000.0));
        assert_eq!((r.right(), r.y), (ctx.w - MARGIN, MARGIN));
        assert_eq!(aside(ctx, (880.0, 620.0), by).0, r, "it is remembered as far as it got");
        let grip = (0.75, 0.25);
        let size = (880.0, 620.0);
        let at = (940.0, 200.0);
        let (r, _) = aside(ctx, size, sheet_offset(ctx, size, at, grip));
        assert_eq!((r.x + grip.0 * r.w, r.y + grip.1 * r.h), at);
        let (smaller, _) = screen(800., 600.);
        let size = (776., 510.);
        let (r, _) = aside(smaller, size, sheet_offset(smaller, size, (0., 200.), grip));
        assert_eq!((r.x, r.bottom()), (MARGIN, 583.));
        assert!(r.right() <= smaller.w - MARGIN);
    }
    #[test]
    fn titles_stand_next_to_the_icons_while_there_is_room() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        (st.cfg.bar.several, st.cfg.bar.titles) = (smooth_core::config::Several::Apart, true);
        let mut wide = |n: isize, on| {
            st.tasks = vec![smooth_core::tasks::Task { id: "a".into(), windows: (1..=n).collect(), pinned: true }];
            st.cfg.bar.titles = on;
            let all = islands(&st, &sh, &mut ctx, None);
            (all.iter().find(|i| i.0 == Island::Apps).unwrap().1.w, ctx.apps)
        };
        assert_eq!((wide(3, true).0 - wide(3, false).0, wide(3, true).1), (390.0, 3));
        assert!(wide(9, true).0 > wide(9, false).0 + 300.0, "narrower ones");
        assert_eq!(wide(24, true), wide(24, false), "too many to read any");
        st.cfg.bar.titles = true;
        st.tasks.push(smooth_core::tasks::Task { id: "b".into(), windows: vec![25], pinned: true });
        st.cfg.bar.folders = vec![smooth_core::start::Folder { id: 1, name: "Work".into(), apps: vec!["a".into(), "b".into()] }];
        let titles = |st: &State, mut ctx: Ctx| {
            islands(st, &sh, &mut ctx, None);
            bar::app_widths(st, &sh, ctx, &st.tasks_on(ctx.monitor), ctx.w).1
        };
        assert!(titles(&st, ctx).is_empty());
        st.tasks.push(smooth_core::tasks::Task { id: "c".into(), windows: vec![26], pinned: false });
        assert_eq!(titles(&st, ctx), [0., 130.]);
    }
    #[test]
    fn window_titles_respect_the_pill_slot_and_expanding_panels() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920., 1080.);
        st.cfg.bar.order = vec![Island::Apps, Island::Pill, Island::Status];
        st.cfg.bar.left.clear();
        st.cfg.bar.right.clear();
        st.cfg.bar.wide = false;
        st.cfg.bar.several = smooth_core::config::Several::Apart;
        st.cfg.bar.titles = true;
        st.cfg.pill.at_rest = smooth_core::config::AtRest::Dot;
        st.cfg.pill.reserve_width = true;
        st.tasks = vec![smooth_core::tasks::Task { id: "notes".into(), windows: (1..=12).collect(), pinned: true }];
        let dot = islands(&st, &sh, &mut ctx, None);
        assert_eq!(ctx.apps, 12);
        let width = dot[0].1.w;
        assert!(width > 12. * (st.cfg.bar.icon_spacing + 44.));
        st.track = Some(crate::state::tests::track("player", true));
        let playing = islands(&st, &sh, &mut ctx, None);
        assert!(playing[1].1.w > dot[1].1.w);
        assert_eq!((playing[0], playing[2]), (dot[0], dot[2]));
        for kind in [Island::Pill, Island::Status] {
            let open = islands(&st, &sh, &mut ctx, Some((kind, (640., 400.))));
            assert_eq!(ctx.apps, 12);
            assert_eq!(open.len(), 3);
            assert!(open.iter().all(|(_, r)| r.x >= 0. && r.right() <= ctx.w));
            assert!(open.windows(2).all(|p| p[0].1.right() <= p[1].1.x));
            assert!(open[0].1.w < width);
            assert_eq!(open.iter().find(|p| p.0 == kind).unwrap().1.w, 640.);
        }
    }
    #[test]
    fn titles_spend_only_the_space_left_by_the_actual_row() {
        use smooth_core::tasks::Task;
        let sh = shared();
        let (mut ctx, mut st) = screen(3840. / 1.25, 2160. / 1.25);
        st.cfg.bar.put(Island::Apps, Some(Zone::Left));
        st.cfg.bar.several = smooth_core::config::Several::Apart;
        st.cfg.bar.separate_pins = true;
        st.cfg.bar.icon_spacing = 42.;
        st.cfg.bar.wide = false;
        st.tasks = ["a", "b"].map(|id| Task { id: id.into(), pinned: true, ..Default::default() }).into();
        st.tasks.push(Task { id: "notes".into(), windows: (1..=16).collect(), pinned: false });
        for screen_width in [3072., 1366., 900.] {
            ctx.w = screen_width;
            st.cfg.bar.titles = false;
            let original = islands(&st, &sh, &mut ctx, None);
            let count = ctx.apps;
            st.cfg.bar.titles = true;
            let row = islands(&st, &sh, &mut ctx, None);
            assert_eq!(ctx.apps, count);
            assert!(row.iter().map(|p| p.0).eq(original.iter().map(|p| p.0)));
            assert!(row.windows(2).all(|p| p[0].1.right() <= p[1].1.x));
            assert!(row.iter().all(|(_, r)| r.x >= 0. && r.right() <= ctx.w));
            let width = row.iter().find(|p| p.0 == Island::Apps).unwrap().1.w;
            let (painted, titles) = bar::app_widths(&st, &sh, ctx, &st.tasks_on(ctx.monitor), width);
            assert_eq!(painted, width);
            if screen_width == 3072. {
                assert_eq!(count, 18);
                assert_eq!(titles.iter().filter(|w| **w >= 44.).count(), 16);
                assert_eq!(&titles[..2], &[0., 0.]);
            } else {
                assert!(titles.is_empty());
            }
        }
    }
    #[test]
    fn split_rows_have_independent_capacity_and_restore_the_single_bar() {
        use smooth_core::config::Hide;
        let sh = shared();
        for (w, h) in [(600., 480.), (1280., 720.), (1920., 1080.)] {
            let (mut ctx, mut st) = screen(w, h);
            st.tasks = (1..64).map(|n| smooth_core::tasks::Task { id: n.to_string(), windows: vec![n], pinned: false }).collect();
            st.cfg.bar.edge = Edge::Top;
            st.cfg.bar.backing = Backing::Off;
            st.cfg.bar.hide = Hide::Always;
            st.cfg.bar.on_screen("side", |s| {
                s.without.extend([Island::Apps, Island::TaskView]);
                s.hide = Some(Hide::Covered);
            });
            let single = islands(&st, &sh, &mut ctx, None);
            let count = ctx.apps;
            st.cfg.bar.split = true;
            assert_eq!(st.cfg.bar.hide_on("side"), Hide::Never);
            assert_eq!(st.cfg.bar.edges_on("side").collect::<Vec<_>>(), [Edge::Top]);
            assert_eq!(st.cfg.bar.edges_on("main").collect::<Vec<_>>(), [Edge::Bottom, Edge::Top]);
            let both = islands(&st, &sh, &mut ctx, None);
            assert!(ctx.apps > count);
            let apps = |places: &[(Island, Rect)]| places.iter().find(|p| p.0 == Island::Apps).unwrap().1;
            let lower = apps(&both);
            assert!(lower.y >= h - strip(&st));
            let (frame, radius) = dock_frame(&st, ctx, &both).unwrap();
            assert!((frame.cx() - w / 2.).abs() <= 1. && radius > 0.);
            assert!(frame.x > 0. && frame.right() < w && frame.bottom() <= h);
            assert!(reserved_on(&st, ctx, 1.25, Edge::Top) < reserved_on(&st, ctx, 1.25, Edge::Bottom));
            let view = both.iter().find(|p| p.0 == Island::TaskView).unwrap().1;
            assert_eq!(view.y, lower.y);
            assert!(view.right() + GAP <= lower.x);
            for (i, r) in both.iter().filter(|p| !matches!(p.0, Island::Apps | Island::TaskView)) {
                assert!(r.bottom() <= bar::pill_rest(&st), "{i:?} {r:?}");
                let panel = popover(&st, ctx, *r, (384., 900.));
                assert!(panel.y >= bar::pill_rest(&st) && panel.bottom() < frame.y);
            }
            let mut grown = islands(&st, &sh, &mut ctx, Some((Island::Status, (384., 300.))));
            hold(&st, ctx, &mut grown, Island::Status, 24.);
            assert_eq!(apps(&grown), lower);
            st.cfg.bar.split = false;
            assert_eq!(islands(&st, &sh, &mut ctx, None), single);
            assert_eq!(st.cfg.bar.hide_on("side"), Hide::Covered);
            assert_eq!(st.cfg.bar.effective_backing(), Backing::Off);
        }
    }
    #[test]
    fn knows_when_there_are_more_apps() {
        let sh = shared();
        let (ctx, mut st) = screen(1366.0, 768.0);
        let task = |n: usize| smooth_core::tasks::Task { id: n.to_string(), windows: vec![n as isize], pinned: false };
        st.tasks = (1..40).map(task).collect();
        assert!(more_apps(&st, &sh, ctx));
        // Their windows were closed while the panel with the rest was open.
        st.tasks.truncate(4);
        assert!(!more_apps(&st, &sh, ctx));
    }
    #[test]
    fn panels_follow_their_island() {
        let sh = shared();
        let (mut ctx, st) = screen(1920.0, 1080.0);
        let open = islands(&st, &sh, &mut ctx, Some((Island::Pill, (640.0, 615.0))));
        let rest = islands(&st, &sh, &mut ctx, None);
        let at = |places: &[(Island, Rect)], i| places.iter().find(|p| p.0 == i).unwrap().1;
        for (what, i) in [(What::Weather, Island::Status), (What::Widget(Island::Cpu), Island::Cpu)] {
            let (old, new) = (at(&open, i), at(&rest, i));
            assert_ne!(old, new, "an open panel moves its neighbours");
            assert_eq!(anchored(&what, old, &rest), new);
            assert_eq!(anchored(&what, old, &[]), old);
        }
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        assert_eq!(anchored(&What::Widget(Island::Apps), button, &rest), button);
    }

    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
    #[test]
    fn first_disk_reading_does_not_move_the_neighbours() {
        use smooth_core::config::Meters;
        let sh = shared();
        let (mut ctx, mut st) = screen(1920., 1080.);
        st.cfg.bar.order = vec![Island::Disk, Island::Cpu, Island::Pill];
        st.cfg.bar.disk = DiskShows::Free;
        for (mode, combine) in [(Meters::Full, false), (Meters::Tight, false), (Meters::Compact, false), (Meters::Number, false), (Meters::Full, true)] {
            st.cfg.bar.meters = mode;
            st.cfg.bar.combine = combine;
            st.stats.disks.clear();
            let waiting = islands(&st, &sh, &mut ctx, None);
            assert!(waiting.iter().any(|(i, _)| *i == Island::Disk));
            for free in [0, 296 << 30, (88 << 30) + (1 << 29)] {
                st.stats.disks = vec![Disk { letter: 'C', free, total: 500 << 30, ..Default::default() }];
                assert_eq!(islands(&st, &sh, &mut ctx, None), waiting, "{mode:?}, combined: {combine}, free: {free}");
            }
        }
    }
    #[test]
    fn a_full_load_moves_nothing() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.order = vec![Island::Memory, Island::Cpu, Island::Disk, Island::Status, Island::Pill];
        st.cfg.bar.disk = DiskShows::Activity;
        let mut row = |percent: u8| {
            let v = percent as f32 / 100.0;
            st.stats = Stats { cpu: v, mem_used: percent as u64, mem_total: 100, disks: vec![Disk { busy: v, ..Default::default() }], ..Default::default() };
            st.battery = Some(Battery { percent, charging: false, plugged: true, saver: false, minutes: None });
            islands(&st, &sh, &mut ctx, None)
        };
        let before = row(99);
        assert_eq!(before.len(), 5);
        assert_eq!(row(100), before);
    }
    #[test]
    fn menu_follows_an_island_when_a_panel_closes() {
        let sh = shared();
        for order in [vec![Island::Status, Island::Pill, Island::Apps], vec![Island::Apps, Island::Pill, Island::Status]] {
            let (mut ctx, mut st) = screen(2560.0, 1440.0);
            st.cfg.bar.order = order;
            let open = islands(&st, &sh, &mut ctx, Some((Island::Pill, (640.0, 615.0))));
            let rest = islands(&st, &sh, &mut ctx, None);
            let old = open.iter().find(|(i, _)| *i == Island::Apps).unwrap().1;
            let new = rest.iter().find(|(i, _)| *i == Island::Apps).unwrap().1;
            assert_ne!(old.x, new.x);
            let click = old.x + 24.0;
            assert_eq!(follow_island(click, old, new), new.x + 24.0);
            assert_eq!(follow_island(new.x + 24.0, new, new), new.x + 24.0);
        }
    }
    #[test]
    fn what_finds_no_room_is_told() {
        let sh = shared();
        let (ctx, mut st) = screen(2560.0, 1440.0);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(no_room(&st, &sh, ctx), [], "an empty group of tray icons does not count");
        st.cfg.bar.order = Island::ALL.to_vec();
        let lost = no_room(&st, &sh, screen(800.0, 600.0).0);
        assert!(lost.contains(&Island::Github) && lost.iter().all(|i| !i.fixed() && *i != Island::Tray), "{lost:?}");
    }
    #[test]
    fn explorer_can_deepen_the_glass_but_not_its_reservation() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920., 1080.);
        st.cfg.bar.distance = 0.;
        st.cfg.bar.strip_distance = None;
        for edge in [Edge::Top, Edge::Bottom] {
            let top = edge == Edge::Top;
            st.cfg.bar.edge = edge;
            for (scale, request) in [(1.25 * 0.95, 55), (1.25 * 0.70, 40)] {
                st.cfg.bar.backing = Backing::Always;
                st.kept.insert(ctx.monitor, Measured { edge, pixels: 60, scale });
                assert_eq!(reserved(&st, ctx, scale), request);
                assert_eq!(band(&st, 1, edge), strip(&st));
                assert_eq!(band(&st, ctx.monitor, if top { Edge::Bottom } else { Edge::Top }), strip(&st));
                let depth = 60. / scale;
                assert_eq!(band(&st, ctx.monitor, edge), depth);
                let row = islands(&st, &sh, &mut ctx, None);
                let from = row.iter().find(|(i, _)| *i == Island::Apps).unwrap().1;
                let cy = if top { from.cy() } else { ctx.h - from.cy() };
                assert!((cy * scale - 30.).abs() < 0.001);
                let size = (320., 160.);
                let c = if top { Corner::TopIsland } else { Corner::BottomRight };
                for r in [popover(&st, ctx, from, size), above(&st, ctx, from, size, 4.), at(&st, ctx, 300., from.cy(), size), corner(&st, ctx, c, size, true, [])] {
                    assert!(if top { r.y >= depth } else { r.bottom() <= ctx.h - depth }, "{edge:?}: {r:?}");
                }
                st.cfg.bar.backing = Backing::Filled;
                assert_eq!(deepest(&st, ctx.monitor), strip(&st));
                st.filled.insert(ctx.monitor);
                assert_eq!(deepest(&st, ctx.monitor), depth);
                st.filled.clear();
                st.cfg.bar.backing = Backing::Off;
                assert_eq!(deepest(&st, ctx.monitor), strip(&st));
            }
        }
    }
    #[test]
    fn changing_the_background_does_not_push_islands_or_panels_sideways() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920., 1080.);
        spread(&mut st);
        st.cfg.bar.backing = Backing::Filled;
        for edge in [Edge::Bottom, Edge::Top] {
            st.cfg.bar.edge = edge;
            for gap in [0., 8., 24.] {
                st.cfg.bar.distance = gap;
                st.cfg.bar.strip_distance = None;
                let normal = islands_on(&st, &sh, &mut ctx, None, false);
                assert_eq!(normal, islands_on(&st, &sh, &mut ctx, None, true));
                st.cfg.bar.strip_distance = Some(24. - gap);
                for grown in [None, Some((Island::Pill, (456., 500.)))] {
                    let floating = islands_on(&st, &sh, &mut ctx, grown, false);
                    let backed = islands_on(&st, &sh, &mut ctx, grown, true);
                    assert_eq!(floating.len(), backed.len());
                    for ((i, a), (j, b)) in floating.iter().zip(&backed) {
                        assert_eq!((i, a.x, a.w, a.h), (j, b.x, b.w, b.h));
                        let distance = |r: &Rect| if edge == Edge::Bottom { ctx.h - r.bottom() } else { r.y };
                        assert_eq!(distance(b) - distance(a), 24. - 2. * gap);
                        if *i == Island::Pill {
                            assert_eq!((distance(a), distance(b)), (gap, 24. - gap));
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn the_bar_keeps_its_distance() {
        let sh = shared();
        for distance in [0.0, 8.0, 24.0] {
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            st.cfg.bar.arrange(smooth_core::config::Layout::Windows);
            st.cfg.bar.distance = distance;
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let v = islands(&st, &sh, &mut ctx, None);
                let pill = v.iter().find(|i| i.0 == Island::Pill).unwrap().1;
                let gap = if edge == Edge::Bottom { ctx.h - pill.bottom() } else { pill.y };
                assert_eq!((gap, v[0].1.x, ctx.w - v[v.len() - 1].1.right()), (distance, distance, distance));
                assert_eq!(strip(&st) - gap - pill.h, distance.min(4.), "the windows end just above it");
            }
        }
    }
}
