//! The pill's main panel: music, timer, things kept, the day.
use super::bar::{greeting, music_color};
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::config::HomeHeight;
use smooth_core::date::{countdown, minutes, part, Part};
use smooth_core::i18n::{capital, long_date, tr, weekday_short};
use smooth_core::stash::StashKind;
use smooth_core::{rect, Rect};

const W: f32 = 456.0;
const PAD: f32 = 18.0;
/// The list under the tabs, with three notifications in it, and with six.
const LIST: f32 = 186.0;
const LIST_MOST: f32 = 406.0;
/// Shorter than this a list is of no use.
const SHORT: f32 = 120.0;
/// A row in the list of the day, and how many of them show at once.
const EVENT: f32 = 40.0;
const EVENTS: usize = 4;
const DATE_ROW: f32 = 22.;

pub(super) fn extra_dates(st: &State, day: smooth_core::date::Date) -> impl Iterator<Item = (&'static str, String)> {
    let h = &st.cfg.home;
    [
        (tr("Chinese lunar calendar"), h.lunar.then(|| day.lunar(true)).flatten()),
        (tr("Civil Hijri"), h.hijri.then(|| day.civil_hijri()).flatten()),
        (tr("Bengali calendar"), h.bangla.then(|| day.bangla()).flatten()),
    ]
    .into_iter()
    .filter_map(|(label, date)| Some((label, date?)))
}

fn date_count(st: &State) -> usize {
    let h = &st.cfg.home;
    usize::from(h.lunar) + usize::from(h.hijri) + usize::from(h.bangla)
}
fn date_height(st: &State) -> f32 {
    match date_count(st) {
        0 => 0.,
        1 => 8. + DATE_ROW,
        _ => 8. + 2. * DATE_ROW,
    }
}

/// Everything except the weeks: title, alternate dates, weekday names, agenda and input.
fn calendar_frame(st: &State, events: usize) -> f32 {
    34. + date_height(st) + 22. + 8. + events as f32 * EVENT + 8. + 40.
}

fn tabs(st: &State) -> Vec<Tab> {
    let h = &st.cfg.home;
    [(h.stash, Tab::Stash), (h.todo, Tab::Todo), (h.notifications, Tab::Notes)].into_iter().filter(|t| t.0).map(|t| t.1).collect()
}
fn has_lyrics(st: &State) -> bool {
    st.cfg.pill.lyrics && st.music().is_some()
}
/// The tab on show; the chosen one may have been switched off.
pub(crate) fn tab(st: &State) -> Option<Tab> {
    // The words have their button where the song is.
    if st.tab == Tab::Lyrics && has_lyrics(st) {
        return Some(Tab::Lyrics);
    }
    let t = tabs(st);
    t.iter().copied().find(|x| *x == st.tab).or(t.first().copied())
}
fn weeks(st: &State) -> usize {
    if !st.month {
        return 1;
    }
    let first = smooth_core::date::Date::new(st.day.y, st.day.m, 1);
    let start = first.week_start(st.cfg.general.week_starts_monday);
    ((first.days() - start.days()) as usize + first.month_len() as usize).div_ceil(7)
}

/// What there is room for.
struct Parts {
    compact: bool,
    media: bool,
    timer: bool,
    /// How tall the list under the tabs is.
    list: Option<f32>,
    events: usize,
}
impl Parts {
    fn height(&self, st: &State, weeks: usize) -> f32 {
        let mut y = PAD + if self.compact { 0. } else { 50. + 12. };
        if self.media {
            y += 116.0 + 10.0;
        }
        if self.timer {
            y += 52.0 + 10.0;
        }
        if let Some(list) = self.list {
            // A single list needs no switch above it.
            y += if tabs(st).len() > 1 { 36.0 + 10.0 } else { 0.0 } + list + 10.0;
        }
        if st.cfg.home.calendar {
            y += calendar_frame(st, self.events) + weeks as f32 * 40.0 + PAD - 4.0;
        }
        y
    }
}
/// The field for a new event is at the very end. To keep it in reach on a low screen the day shows fewer events and the
/// list gets shorter. Keep at least one row in the weekly view, even between two fixed bars.
fn parts(st: &State, ctx: Ctx) -> Parts {
    let (h, room) = (&st.cfg.home, crate::layout::room(st, ctx));
    let mut p = Parts { compact: false, media: h.media && st.track.is_some(), timer: h.timer, list: tab(st).map(|_| SHORT), events: 1 };
    if h.calendar && st.month {
        // As for the longest month, so that nothing comes and goes from one to the next.
        let leaving: [fn(&mut Parts); 3] = [|p| p.list = None, |p| p.timer = false, |p| p.media = false];
        for leave in leaving {
            if p.height(st, 6) > room {
                leave(&mut p);
            }
        }
    }
    let weeks = weeks(st);
    if h.calendar && !st.month {
        // A weekly calendar must keep the tab list accessible even on short displays.
        if p.height(st, weeks) > room {
            p.media = false;
        }
        if p.height(st, weeks) > room {
            p.timer = false;
        }
    }
    p.compact = h.calendar && p.height(st, if st.month { WEEKS } else { weeks }) > room;
    let more = ((room - p.height(st, weeks)) / EVENT).max(0.0) as usize;
    p.events = st.agenda(st.day).len().min(EVENTS).min(1 + more).max(1);
    let most = SHORT + room - p.height(st, weeks);
    // A longer list leaves the bar free, and a little air above the panel.
    let limit = most - crate::layout::band(st, ctx.monitor, st.edge_for(ctx.monitor, smooth_core::config::Island::Pill)) - 16.0;
    p.list = p.list.map(|_| match h.height {
        _ if most < SHORT && p.compact => most.max(80.),
        HomeHeight::Compact => SHORT,
        HomeHeight::Normal => most.min(LIST).max(needs(st).min(LIST_MOST).min(limit)).max(SHORT),
        HomeHeight::Tall => most.min(LIST).max(limit).max(SHORT),
    });
    p
}
/// How tall the list has to be for all that waits there. The same for every tab, so that they stay where they are when
/// another one is chosen. What was copied is always a lot, and has a window of its own.
fn needs(st: &State) -> f32 {
    if st.reading().is_some() {
        return LIST_MOST;
    }
    tabs(st).into_iter().map(|t| if t == Tab::Stash { 0.0 } else { rows(st, t) as f32 * row_height(t) + if t == Tab::Todo { 42.0 } else { 34.0 } }).fold(0.0, f32::max)
}
/// Whether the whole month leaves no room for the lists.
pub fn crowded_out(st: &State, ctx: Ctx) -> bool {
    tab(st).is_some() && parts(st, ctx).list.is_none()
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let limit = if st.cfg.home.calendar { crate::layout::room(st, ctx) } else { ctx.h - 24. };
    (W, parts(st, ctx).height(st, weeks(st)).min(limit))
}

pub fn player_size(st: &State) -> (f32, f32) {
    (W, PAD * 2.0 + 116.0 + if tab(st) == Some(Tab::Lyrics) { 10.0 + LIST } else { 0.0 })
}
pub fn draw_player(ui: &mut Ui) {
    let mut a = ui.p.area().inset(PAD, PAD);
    media(ui, a.cut_top(116.0), true);
    a.cut_top(10.0);
    if tab(ui.st) == Some(Tab::Lyrics) {
        list(ui, a, Tab::Lyrics);
    }
}
fn no_words(ui: &mut Ui, list: Rect) {
    let st = ui.st;
    if st.music().is_some_and(|t| t.duration <= 0.) {
        return ui.empty(list, g::TEXT, tr("Waiting for playback time"), tr("Lyrics will sync when the player reports a duration"));
    }
    if st.lyrics_failed {
        let w = 148.0_f32.min(list.w);
        let fits = list.h >= 120. && w > 0.;
        let area = if fits { list.offset(0., -20.) } else { list };
        ui.empty(area, g::TEXT, tr("Could not load lyrics"), tr("Retrying in a minute"));
        if fits {
            let r = rect(list.cx() - w * 0.5, list.cy() + 24., w, 32.);
            ui.button(r, None, tr("Try again"), Kind::Normal, Act::RetryLyrics);
        }
        return;
    }
    // Until there is an answer it only says whose words they are going to be.
    let title = if st.lyrics.is_some() { tr("No lyrics for this song") } else { st.track.as_ref().map_or("", |t| &t.title) };
    ui.empty(list, g::TEXT, title, tr("They come from lrclib.net"));
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let parts = parts(st, ui.ctx);
    let mut a = ui.p.area().inset(PAD, PAD);
    if !parts.compact {
        let mut head = a.cut_top(50.0);
        a.cut_top(12.0);
        let set = head.cut_right(36.0);
        ui.icon_button(set.center(34.0, 34.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
        if let Some(r) = st.update.newer() {
            let b = head.cut_right(36.0).center(30.0, 30.0);
            ui.chosen(b, 15.0, 0.18);
            ui.p.icon(g::DOWNLOAD, b, 14.0, c.accent);
            ui.spot(b, &tr("Update to {}").replace("{}", &r.version.to_string()), 15.0, Act::Open(What::Update));
            head.cut_right(8.0);
        }
        let time = st.clock(minutes(st.now));
        let w = ui.p.measure(&time, 30.0, 600) + 6.0;
        ui.right(&time, head.cut_right(w), 30.0, 600, c.text);
        head.cut_right(10.0);
        if st.cfg.home.greeting {
            ui.text(&greeting(st), rect(head.x, head.y + 2.0, head.w, 26.0), 19.0, 600, c.text);
        }
        let date_y = if st.cfg.home.greeting { head.y + 28.0 } else { head.cy() - 9.0 };
        ui.text(&capital(&long_date(st.today())), rect(head.x, date_y, head.w, 18.0), 12.5, 400, c.dim);
    }

    if parts.media {
        media(ui, a.cut_top(116.0), false);
        a.cut_top(10.0);
    }
    if parts.timer {
        timer(ui, a.cut_top(52.0));
        a.cut_top(10.0);
    }
    if let (Some(on), Some(height)) = (tab(st), parts.list) {
        if tabs(st).len() > 1 {
            let items: Vec<_> = tabs(st)
                .into_iter()
                .map(|t| {
                    let (name, n) = match t {
                        Tab::Stash => (tr("Stash"), 0),
                        Tab::Todo => (tr("To do"), st.todos.iter().filter(|t| !t.done).count()),
                        Tab::Notes => (tr("Notifications"), st.unread()),
                        Tab::Lyrics => (tr("Lyrics"), 0),
                    };
                    (if n > 0 { format!("{name}  {n}") } else { name.to_string() }, t == on, Act::Tab(t))
                })
                .collect();
            ui.segments(a.cut_top(36.0), &items);
            a.cut_top(10.0);
        }
        list(ui, a.cut_top(height), on);
        a.cut_top(10.0);
    }
    if st.cfg.home.calendar {
        calendar(ui, a, parts.events, None, parts.compact);
    }
}

pub(super) fn list_height(st: &State, t: Tab) -> f32 {
    if t == Tab::Notes && st.reading().is_some() {
        return 460.;
    }
    let extra = if t == Tab::Todo { 42. } else { 34. };
    let n = rows(st, t);
    let height = if n == 0 { 150. } else { (n as f32 * row_height(t)).max(110.) };
    (36. + 36. + extra + height).min(460.)
}

pub(super) fn list(ui: &mut Ui, mut list: Rect, on: Tab) {
    let st = ui.st;
    if matches!(on, Tab::Stash | Tab::Notes) && st.private_previews(ui.ctx.monitor) {
        return super::protected(ui, list);
    }
    if on == Tab::Todo {
        if let Some(text) = st.todo_detail() {
            return todo_reader(ui, list, text);
        }
        ui.field(list.cut_bottom(36.0), Field::Todo, tr("Add a to-do"), Some(g::ADD), 13.0);
        list.cut_bottom(6.0);
    }
    let notes = (on == Tab::Notes).then(|| st.note_rows());
    let rows = notes.as_ref().map_or_else(|| rows(st, on), Vec::len);
    let reading = st.reading().filter(|_| on == Tab::Notes);
    if let Some(notes) = notes.filter(|_| rows > 0 && reading.is_none()) {
        let row = list.cut_top(28.0);
        list.cut_top(6.0);
        let clear = if notes.iter().any(|r| r.group.is_some()) {
            let cols = row.columns(2, 8.0);
            let open = notes.len() == st.notes.len();
            let label = if open { tr("Only the newest") } else { tr("Show all of them") };
            ui.button(cols[0], None, label, Kind::Quiet, Act::UnfoldAll(!open));
            cols[1]
        } else {
            row.center(200.0, 28.0)
        };
        ui.button(clear, Some(g::DELETE), tr("Clear everything"), Kind::Quiet, Act::NotesClear);
    }
    if on == Tab::Stash && rows > 0 {
        let row = list.cut_bottom(28.0);
        list.cut_bottom(6.0);
        if !st.picks.is_empty() {
            super::clips::batch_bar(ui, row);
        } else {
            let more = if st.stash.items.iter().any(|i| !i.pinned) {
                let buttons = row.columns(2, 8.0);
                ui.button(buttons[1], Some(g::DELETE), tr("Clear everything"), Kind::Quiet, Act::StashClear);
                buttons[0]
            } else {
                row.center(200.0, 28.0)
            };
            ui.button(more, None, tr("Show everything"), Kind::Quiet, Act::Open(What::Clips));
        }
    }
    if let Some(n) = reading {
        reader(ui, list, n);
    } else if rows == 0 {
        match on {
            Tab::Stash => ui.empty(list, g::STASH, tr("Nothing here yet"), tr("What you copy waits here for you")),
            Tab::Todo => ui.empty(list, g::TODO, tr("All done"), tr("Write down what you must not forget")),
            Tab::Notes if st.notes_denied => {
                ui.empty(rect(list.x, list.y, list.w, list.h - 40.0), g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
                let b = rect(list.cx() - 80.0, list.bottom() - 44.0, 160.0, 32.0);
                ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
            }
            Tab::Notes => ui.empty(list, g::BELL, tr("No notifications"), tr("Enjoy the quiet")),
            Tab::Lyrics => no_words(ui, list),
        }
    } else {
        let total = if on == Tab::Lyrics { lyric_layout(ui, list.w, false) } else { rows as f32 * row_height(on) };
        ui.out.body = Some((list, total));
    }
}

/// How many weeks the calendar of the clock shows: always as many as the longest month has, so that it stays as it is while
/// one turns its leaves.
const WEEKS: usize = 6;
fn month_events(st: &State, ctx: Ctx) -> (usize, f32) {
    let room = crate::layout::room(st, ctx);
    let rest = PAD + calendar_frame(st, 0) + WEEKS as f32 * 40.0 + PAD - 4.0;
    let most = ((room - rest) / EVENT).max(1.0) as usize;
    let n = st.agenda(st.day).len().clamp(1, EVENTS).min(most);
    (n, (rest + n as f32 * EVENT).min(room))
}
pub fn month_size(st: &State, ctx: Ctx) -> (f32, f32) {
    if st.year.is_some() {
        let room = crate::layout::room(st, ctx);
        let width = (ctx.w - 24.0).min(648.0);
        return (width, if width < 596.0 || room < 518.0 { room.min(308.0) } else { room.min(536.0) });
    }
    (384.0, month_events(st, ctx).1)
}
/// The month on its own, for the clock.
pub fn month(ui: &mut Ui) {
    let a = ui.p.area().inset(PAD, PAD);
    if let Some(y) = ui.st.year {
        return year(ui, a, y, &ui.st.year_marks);
    }
    calendar(ui, a, month_events(ui.st, ui.ctx).0, Some(WEEKS), false);
}

fn year(ui: &mut Ui, mut a: Rect, year: i32, marks: &[u32; 12]) {
    use smooth_core::date::Date;
    ui.out.leaves = Some(a);
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    let mon_first = st.cfg.general.week_starts_monday;

    let mut head = a.cut_top(34.0);
    let title = year.to_string();
    let mut t = head.cut_left(68.0).inset(0.0, 2.0);
    ui.spot(t, &title, 6.0, Act::Day(st.day));
    let ic = t.cut_right(16.0);
    ui.p.icon(g::UP, ic, 10.0, c.dim);
    ui.text(&title, t, 14.0, 600, c.text);

    let next_r = head.cut_right(28.0).center(28.0, 28.0);
    ui.icon_button(next_r, g::RIGHT, tr("Later"), Act::Year(year + 1));
    head.cut_right(4.0);
    let prev_r = head.cut_right(28.0).center(28.0, 28.0);
    ui.icon_button(prev_r, g::LEFT, tr("Earlier"), Act::Year(year - 1));
    head.cut_right(6.0);
    let today_r = head.cut_right(58.0).center(58.0, 28.0);
    ui.button(today_r, None, tr("Today"), Kind::Normal, Act::Day(today));

    a.cut_top(6.0);
    let compact = a.w < 560.0 || a.h < 442.0;
    let gap = 6.0;
    let row_h = ((a.h - gap * 2.0) / 3.0).max(28.0);
    let base_wk = Date::new(year, 1, 1).week_start(mon_first);
    let weekdays: [String; 7] = std::array::from_fn(|k| {
        let label = weekday_short(base_wk.add(k as i64).weekday()).trim_end_matches('.');
        label.trim_start_matches(['周', '週']).trim_start_matches("星期").chars().take(2).collect()
    });

    for row in 0..3usize {
        let row_r = rect(a.x, a.y + row as f32 * (row_h + gap), a.w, row_h);
        for (col, cell) in row_r.columns(4, 6.0).into_iter().enumerate() {
            let i = row * 4 + col;
            let m = (i + 1) as u8;
            let first = Date::new(year, m, 1);
            let on = st.day.y == year && st.day.m == m;
            let label = smooth_core::i18n::month_year(first);
            let target = st.month_in(year, m);

            ui.spot(cell, &label, 10.0, Act::Day(target)).role = Role::Radio(on);
            if on {
                ui.p.stroke(cell, 10.0, 1.5, c.accent);
            }

            let name = capital(smooth_core::i18n::month(m));
            let mark_bits = marks[i];

            if compact {
                let inner = cell.inset(4.0, 4.0);
                if mark_bits != 0 {
                    ui.p.circle(inner.cx(), inner.bottom() - 6.0, 2.0, c.accent);
                }
                ui.center(&name, inner, 13.0, if on { 600 } else { 500 }, if on { c.accent } else { c.text });
                continue;
            }

            let mut inner = cell.inset(6.0, 4.0);
            let m_head = inner.cut_top(16.0);
            ui.text(&name, m_head, 12.0, 600, if today.y == year && today.m == m { c.accent } else { c.text });

            let wk_row = inner.cut_top(13.0);
            for (k, wc) in wk_row.columns(7, 0.0).into_iter().enumerate() {
                ui.center(&weekdays[k], wc, 9.5, 500, c.faint);
            }

            let offset = (first.days() - first.week_start(mon_first).days()) as i32;
            let len = first.month_len() as i32;
            let dh = (inner.h / 6.0).max(12.0);

            for r_idx in 0..6usize {
                let dr = rect(inner.x, inner.y + r_idx as f32 * dh, inner.w, dh);
                for (c_idx, dc) in dr.columns(7, 0.0).into_iter().enumerate() {
                    let d = (r_idx * 7 + c_idx) as i32 - offset + 1;
                    if d < 1 || d > len {
                        continue;
                    }
                    let cur = Date::new(year, m, d as u8);
                    let is_today = cur == today;
                    let has_mark = (mark_bits & (1u32 << (d - 1))) != 0;

                    let fg = if is_today {
                        let rad = (dc.w.min(dc.h) * 0.46).clamp(6.5, 8.5);
                        ui.p.circle(dc.cx(), dc.cy() - 0.5, rad, c.accent);
                        c.on_accent
                    } else {
                        c.dim
                    };

                    let s = d.to_string();
                    let tr_box = rect(dc.x, dc.y - 1.0, dc.w, dc.h);
                    ui.center(&s, tr_box, 10.5, if is_today { 600 } else { 400 }, fg);

                    if has_mark {
                        let dot_c = if is_today { c.on_accent } else { c.accent };
                        ui.p.circle(dc.cx(), dc.bottom() - 1.5, 1.3, dot_c);
                    }
                }
            }
        }
    }
}

pub fn player_target(st: &State, source: &str) -> Option<Act> {
    if source.is_empty() {
        return None;
    }
    let windows = st.wins.iter().filter_map(|w| Some((st.owner.get(&w.hwnd)?.as_str(), w.aumid.as_str(), w.exe.as_str())));
    if let Some(id) = smooth_core::tasks::media_owner(source, windows) {
        return Some(Act::Playing(id.to_owned()));
    }
    let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
    let idx = smooth_core::tasks::media_app(source, &apps)?;
    Some(Act::Launch(st.apps[idx].id.clone()))
}

/// The name of a program that plays. Some go by a file, others by a number.
pub fn player_name(st: &State, source: &str) -> String {
    match player_target(st, source) {
        Some(Act::Playing(id) | Act::Launch(id)) => st.app_name(&id),
        _ => st.app_name(source),
    }
}

fn media(ui: &mut Ui, r: Rect, standalone: bool) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = &st.track else { return };
    let tint = music_color(st);
    let open = player_target(st, &t.app);
    ui.wash(r, 18.0, tint, 0.07);
    let mut a = r.inset(12.0, 12.0);
    let cover = a.cut_left(92.0);
    match &st.cover {
        Some(k) => ui.p.image(&k.1, cover, 13.0, 1.0),
        None => {
            ui.plate(cover, 13.0, c.track);
            ui.picture(&IconRef::App(t.app.clone()), cover.center(44.0, 44.0));
        }
    }
    if let Some(act) = &open {
        let s = ui.spot(cover, tr("Open"), 13.0, act.clone());
        s.detail = t.title.clone();
    }
    a.cut_left(14.0);
    let mut top = a.cut_top(40.0);
    if standalone {
        let btn = top.cut_right(28.0);
        top.cut_right(6.0);
        ui.icon_button(btn.center(28.0, 28.0), g::HOME, tr("Home panel"), Act::Open(What::Home));
    }
    if !t.app.is_empty() {
        let pinned = st.cfg.pill.pinned_player == t.app;
        let app = if pinned { String::new() } else { t.app.clone() };
        let pin_action = Act::Set(std::rc::Rc::new(move |c| c.pill.pinned_player.clone_from(&app)));
        let btn = top.cut_right(34.0).center(28.0, 28.0);
        if pinned {
            ui.p.fill(btn, 14.0, tint.alpha(0.3));
        }
        let (icon, tip) = if pinned { (g::UNPIN, tr("Unpin player")) } else { (g::PIN, tr("Pin player")) };
        ui.icon_button(btn, icon, tip, pin_action).role = Role::Toggle(pinned);
    }
    if t.sources > 1 {
        use smooth_platform::media::Cmd;
        // With a dot for each, one goes straight to the right one. A long row of them says nothing.
        let dots = if t.sources <= 5 { t.sources } else { 0 };
        let b = top.cut_right((dots as f32 * 13.0).max(30.0));
        ui.icon_button(rect(b.cx() - 14.0, b.y - 3.0, 28.0, 28.0), g::CAST, tr("Another player"), Act::Media(Cmd::Source(t.source.map_or(0, |i| (i + 1) % t.sources))));
        for i in 0..dots {
            let r = rect(b.cx() + (i as f32 - dots as f32 / 2.0) * 13.0, b.y + 25.0, 13.0, 15.0);
            let on = t.source == Some(i);
            ui.p.circle(r.cx(), r.cy(), if on { 3.0 } else { 2.5 }, if on { c.text } else { c.faint });
            let who = st.players.get(i).filter(|_| st.players.len() == t.sources).map(|p| player_name(st, &p.app));
            let s = ui.spot(r, who.as_deref().unwrap_or(tr("Another player")), 6.5, Act::Media(Cmd::Source(i)));
            s.role = Role::Toggle(on);
            s.tip = who;
        }
        top.cut_right(6.0);
    }
    if has_lyrics(st) {
        let on = tab(st) == Some(Tab::Lyrics);
        let b = top.cut_right(34.0);
        let b = rect(b.x, b.y - 3.0, 28.0, 28.0);
        if on {
            ui.p.fill(b, 14.0, tint.alpha(0.3));
        }
        let back = tabs(st).first().copied().unwrap_or_default();
        ui.icon_button(b, g::TEXT, tr("Lyrics"), Act::Tab(if on { back } else { Tab::Lyrics })).role = Role::Toggle(on);
    }
    let artist = if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist };
    ui.text(&t.title, rect(top.x, top.y, top.w, 21.0), 14.5, 600, c.text);
    ui.text(artist, rect(top.x, top.y + 20.0, top.w, 18.0), 12.5, 400, c.dim);
    if let Some(act) = open {
        let tw = ui.p.measure(&t.title, 14.5, 600).max(ui.p.measure(artist, 12.5, 400));
        let hit = rect(top.x - 4.0, top.y, (tw + 8.0).min(top.w + 4.0), top.h);
        let s = ui.spot(hit, tr("Open"), 8.0, act);
        s.detail = t.title.clone();
    }
    let mut keys = a.cut_bottom(32.0);
    let now = t.now();
    if t.duration > 0.0 {
        let whole = countdown(t.duration as i64);
        let w = ui.p.measure(&whole, 11.5, 400) + 10.0;
        let mut row = rect(a.x, a.y + 3.0, a.w, 14.0);
        ui.text(&countdown(now as i64), row.cut_left(w), 11.5, 400, c.dim);
        ui.right(&whole, row.cut_right(w), 11.5, 400, c.dim);
        let line = row;
        let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
        let v = (now / t.duration) as f32;
        ui.p.fill(bar, 2.0, c.track);
        ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, tint);
        if t.can_seek {
            ui.p.circle(bar.x + bar.w * v, bar.cy(), 5.0, tint.mix(c.text, 0.3));
            let hit = rect(line.x, a.y, line.w, a.h);
            let s = ui.spot(hit, tr("Position"), 0.0, Act::Slide(Slide::Seek(t.revision)));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
        }
    }
    use smooth_platform::media::{Cmd, Repeat};
    let toggle = |ui: &mut Ui, keys: &mut Rect, icon: char, label, on: bool, cmd: Cmd| {
        let btn = keys.cut_left(28.0).center(28.0, 28.0);
        if on {
            let bg = if ui.c.edge.is_some() { ui.c.track } else { tint.alpha(0.3) };
            ui.p.fill(btn, 14.0, bg);
        }
        ui.icon_button(btn, icon, label, Act::Media(cmd)).role = Role::Toggle(on);
    };
    if let Some(on) = t.shuffle {
        toggle(ui, &mut keys, g::SHUFFLE, tr("Shuffle"), on, Cmd::Shuffle(t.revision));
    }
    transport_keys(ui, keys.cut_left(128.0), t.playing, t.can_prev.then_some(Cmd::Prev), Some(Cmd::Toggle), t.can_next.then_some(Cmd::Next));
    if let Some(repeat) = t.repeat {
        let (icon, label, on) = match repeat {
            Repeat::Off => (g::REPEAT, tr("Repeat"), false),
            Repeat::All => (g::REPEAT, tr("Repeat"), true),
            Repeat::One => (g::REPEAT_ONE, tr("Repeat one song"), true),
        };
        toggle(ui, &mut keys, icon, label, on, Cmd::Repeat(t.revision));
    }
    keys.cut_left(if t.shuffle.is_some() || t.repeat.is_some() { 10.0 } else { 18.0 });
    loudness(ui, keys, &t.app);
}

/// The volume of the program that plays, not of the computer.
fn loudness(ui: &mut Ui, mut r: Rect, source: &str) {
    let (st, c) = (ui.st, ui.c);
    let (programs, place) = st.player_programs(source);
    let mixer = &st.sound.sessions;
    let found = smooth_core::tasks::media_audio(source, mixer.iter().map(|s| s.exe.as_str()), programs, place);
    let Some(s) = found.and_then(|exe| mixer.iter().find(|s| smooth_platform::audio::same_program(&s.exe, exe))) else { return };
    let (name, v) = (player_name(st, source), if s.muted { 0.0 } else { s.volume.clamp(0.0, 1.0) });
    let icon = ui.icon_button(
        r.cut_left(28.0).center(28.0, 28.0),
        if s.muted { g::MUTE } else { super::bar::loud(v) },
        &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }),
        Act::MuteApp(s.exe.clone(), !s.muted),
    );
    icon.role = Role::Toggle(s.muted);
    let line = rect(r.x + 4.0, r.y, r.w - 10.0, r.h);
    let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
    ui.p.fill(bar, 2.0, c.track);
    ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, c.dim);
    ui.p.circle(bar.x + bar.w * v, bar.cy(), 5.0, c.text);
    let spot = ui.spot(line, &format!("{}: {name}", tr("Volume")), 0.0, Act::Slide(Slide::App(s.exe.clone())));
    (spot.role, spot.glow, spot.value) = (Role::Slider, None, v);
    spot.tip = Some(format!("{name}, {}", super::bar::percent(v)));
}

pub(super) fn transport_keys(
    ui: &mut Ui,
    keys: Rect,
    playing: bool,
    prev: Option<smooth_platform::media::Cmd>,
    toggle: Option<smooth_platform::media::Cmd>,
    next: Option<smooth_platform::media::Cmd>,
) {
    let c = ui.c;
    let m = keys.center(128.0, 32.0);
    let [p, k, n] = [0.0, 48.0, 96.0].map(|x| rect(m.x + x, m.y, 32.0, 32.0));
    if let Some(cmd) = prev {
        ui.icon_button(p, g::PREV, tr("Previous"), Act::Media(cmd));
    }
    if let Some(cmd) = toggle {
        ui.p.circle(k.cx(), k.cy(), 16.0, c.text);
        let ink = match c.edge {
            Some(_) => c.solid,
            None if c.dark => smooth_core::color::rgb(0x111114),
            None => smooth_core::color::Color::WHITE,
        };
        ui.p.icon(if playing { g::PAUSE } else { g::PLAY }, k, 14.0, ink);
        ui.spot(k, if playing { tr("Pause") } else { tr("Play") }, 16.0, Act::Media(cmd));
    }
    if let Some(cmd) = next {
        ui.icon_button(n, g::NEXT, tr("Next"), Act::Media(cmd));
    }
}

fn timer(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(10.0, 9.0);
    if let Some(t) = &st.timer {
        let (time, full) = t.shown();
        let ring = a.cut_left(34.0);
        ui.p.ring(ring.cx(), ring.cy(), 13.0, 3.2, full, c.accent, c.track);
        a.cut_left(10.0);
        ui.text(&time, a.cut_left(86.0), 20.0, 600, c.text);
        ui.icon_button(a.cut_right(34.0), g::CLOSE, tr("End"), Act::TimerStop);
        a.cut_right(4.0);
        let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
        ui.icon_button(a.cut_right(34.0), gl, l, Act::TimerPause);
        let restart_label = if t.counts_up() { tr("Reset stopwatch") } else { tr("Restart timer") };
        ui.icon_button(a.cut_right(34.0), g::RESTART, restart_label, Act::RestartTimer);
        let round = t.round_label();
        let what = round.as_deref().unwrap_or_else(|| match t {
            t if t.focus && t.paused.is_some() => tr("Focus paused"),
            t if t.focus => tr("Focus: alerts are quiet"),
            t if t.counts_up() => tr("Stopwatch"),
            _ => tr("Timer"),
        });
        ui.text(what, a, 12.5, 400, c.dim);
        return;
    }
    let m = st.cfg.home.focus_minutes;
    let rounds = st.cfg.home.focus_rounds;
    let label = if rounds > 1 { format!("{m} × {rounds}") } else { format!("{} {m}", tr("Focus")) };
    let focus = a.cut_right((ui.p.measure(&label, 13.0, 600) + 40.0).max(118.0));
    let button = ui.button(focus, Some(g::FOCUS), &label, Kind::Primary, Act::Focus);
    if rounds > 1 {
        button.label = format!("{} {label}", tr("Focus"));
    }
    a.cut_right(8.0);
    // A time that was typed can be started without Enter too, and has more room.
    let history_w = if st.recent_timers.is_empty() { 0.0 } else { 28.0 };
    if st.drafts.get(&Field::Timer).is_some_and(|t| !t.composing() && smooth_core::quickadd::duration(&t.text).is_some()) {
        ui.icon_button(a.cut_right(34.0), g::PLAY, tr("Set a timer"), Act::Submit(Field::Timer));
    } else {
        let presets = st.cfg.home.timers.map(|n| {
            let label = format!("{n} {}", tr("min"));
            let w = (ui.p.measure(&label, 13.0, 600) + 24.0).max(55.0);
            (n, label, w)
        });
        let compact = presets[0].2 + presets[1].2 + 12.0 + history_w + 100.0 > a.w;
        for (n, label, w) in presets.into_iter().rev() {
            let accessible = format!("{} {label}", tr("Timer"));
            let (shown, width) = if compact { (format!("{n}:00"), 65.0) } else { (label, w) };
            ui.button(a.cut_right(width), None, &shown, Kind::Normal, Act::Timer(n * 60)).label = accessible;
            a.cut_right(6.0);
        }
    }
    if !st.recent_timers.is_empty() && a.w >= 128.0 {
        ui.icon_button(a.cut_right(28.0), g::CLOCK, tr("Recent timers"), Act::Open(What::Menu(Menu::Timers)));
    }
    ui.icon_button(a.cut_left(28.0), g::TIMER, tr("Stopwatch"), Act::Stopwatch);
    ui.spot(a, tr("Set a timer"), 10.0, Act::Field(Field::Timer)).role = Role::Field;
    let hint = tr("Timer: 1h 30…");
    let shown = if ui.p.measure(hint, 13.0, 400) + 10.0 > a.w { "05:00" } else { hint };
    ui.edit(a, Field::Timer, shown, 13.0);
}

fn rows(st: &State, t: Tab) -> usize {
    match t {
        Tab::Stash => st.stash.items.len(),
        Tab::Todo => st.todos.len(),
        Tab::Lyrics => st.lyrics.as_ref().map_or(0, |l| l.len()),
        Tab::Notes => st.note_rows().len(),
    }
}
fn row_height(t: Tab) -> f32 {
    match t {
        Tab::Stash => 46.0,
        Tab::Todo => 36.0,
        Tab::Notes => 62.0,
        Tab::Lyrics => 34.0,
    }
}
pub fn ago(st: &State, utc: i64) -> String {
    let s = (super::bar::utc(st) - utc).max(0);
    match s {
        0..=59 => tr("now").into(),
        60..=3599 => format!("{} {}", s / 60, tr("min")),
        3600..=86399 => format!("{} {}", s / 3600, tr("h")),
        _ => smooth_core::i18n::plural((s / 86400) as u64, "day", "days"),
    }
}

fn todo_reader(ui: &mut Ui, mut list: Rect, text: &str) {
    let mut bar = list.cut_bottom(36.);
    if ui.st.editing_todo() {
        let cancel_btn = bar.cut_right(32.).center(30., 30.);
        bar.cut_right(4.);
        let save_btn = bar.cut_right(32.).center(30., 30.);
        bar.cut_right(6.);
        ui.field(bar, Field::TodoEdit, tr("Edit"), Some(g::EDIT), 13.);
        ui.icon_button(save_btn, g::CHECK, tr("Save"), Act::Submit(Field::TodoEdit));
        ui.icon_button(cancel_btn, g::CLOSE, tr("Cancel"), Act::EditTodo(false));
    } else {
        let cols = bar.columns(3, 8.);
        ui.button(cols[0], Some(g::BACK), tr("Back"), Kind::Normal, Act::ReadTodo(None));
        ui.button(cols[1], Some(g::COPY), tr("Copy"), Kind::Normal, Act::CopyTodo);
        ui.button(cols[2], Some(g::EDIT), tr("Edit"), Kind::Normal, Act::EditTodo(true));
    }
    list.cut_bottom(6.);
    ui.out.body = Some((list, todo_layout(ui, text, list.w, false)));
}

fn todo_layout(ui: &Ui, text: &str, width: f32, paint: bool) -> f32 {
    let w = (width - 24.).max(1.);
    let h = ui.p.shared().measure(text, 14., 400, Some(w)).1.ceil() + 1.;
    if paint {
        ui.p.text(text, rect(12., 10., w, h), smooth_compose::TextStyle { size: 14., weight: 400, align: Align::Left, color: ui.c.text, wrap: true });
    }
    h + 20.
}

fn reader(ui: &mut Ui, mut list: Rect, n: &smooth_platform::notify::Note) {
    let has_sender = !n.aumid.is_empty();
    let cols = list.cut_bottom(32.0).columns(if has_sender { 3 } else { 2 }, 8.0);
    list.cut_bottom(6.0);
    ui.button(cols[0], Some(g::BACK), tr("Back"), Kind::Normal, Act::ReadNote(None));
    ui.button(cols[1], Some(g::COPY), tr("Copy"), Kind::Normal, Act::CopyNote(n.id));
    if has_sender {
        let muted = ui.st.sender_muted(&n.aumid);
        ui.button(cols[2], muted.then_some(g::CHECK), if muted { tr("Unmute") } else { tr("Mute") }, Kind::Normal, ui.st.toggle_mute(&n.aumid));
    }
    ui.out.body = Some((list, reader_layout(ui, n, list.w, false)));
}

/// Measure and paint the same paragraphs. Only the text scrolls, not Back or Copy.
fn reader_layout(ui: &Ui, n: &smooth_platform::notify::Note, width: f32, paint: bool) -> f32 {
    let inner = width - 24.0;
    let paragraph = |s: &str, x, y, w, size, weight, color| {
        let h = ui.p.shared().measure(s, size, weight, Some(w)).1.ceil() + 1.0;
        if paint {
            ui.p.text(s, rect(x, y, w, h), smooth_compose::TextStyle { size, weight, align: Align::Left, color, wrap: true });
        }
        h
    };
    let mut y = 10.0;
    if paint {
        ui.sender(n, rect(12.0, y, 18.0, 18.0));
    }
    y += paragraph(&n.whole_sender(), 38.0, y, inner - 26.0, 12.0, 500, ui.c.dim).max(18.0);
    if !n.title.is_empty() {
        y += 10.0;
        y += paragraph(&n.title, 12.0, y, inner, 15.0, 600, ui.c.text);
    }
    if !n.body.is_empty() {
        y += 8.0;
        y += paragraph(&n.body, 12.0, y, inner, 13.0, 400, ui.c.text);
    }
    y + 14.0
}

/// Keep the same row bounds for painting, following the current line and seeking.
/// A line becoming bold must not push its neighbours down.
fn lyric_layout(ui: &mut Ui, width: f32, paint: bool) -> f32 {
    let text_w = (width - 24.).max(1.);
    let now = ui.st.line();
    let seek = ui.st.track.as_ref().filter(|t| t.can_seek).map(|t| t.revision);
    let mut y = 0.;
    for (i, line) in ui.st.lyrics.as_deref().unwrap_or_default().iter().enumerate() {
        let words = if line.text.is_empty() { "♪" } else { &line.text };
        let height = |size, weight| ui.p.shared().measure_cached(words, size, weight, Some(text_w)).1.ceil();
        let (active, normal) = (height(14.5, 600), height(13.5, 400));
        let row = rect(0., y, width, (active.max(normal) + 14.).max(row_height(Tab::Lyrics)));
        if paint {
            if i == now.unwrap_or(0) {
                ui.out.centre = Some(row);
            }
            if let Some(key) = seek {
                ui.spot(row.inset(0., 1.), words, 10., Act::Seek(key, line.at));
            }
            let (size, weight, color, h) = if now == Some(i) { (14.5, 600, ui.st.lyric_ink(ui.c), active) } else { (13.5, 400, ui.c.dim, normal) };
            ui.p.text(words, rect(12., row.cy() - h * 0.5, text_w, h + 1.), smooth_compose::TextStyle { size, weight, align: Align::Left, color, wrap: true });
        }
        y = row.bottom();
    }
    y
}

pub fn body(ui: &mut Ui) {
    if let Some(t) = tab(ui.st) {
        list_body(ui, t);
    }
}

pub(super) fn list_body(ui: &mut Ui, t: Tab) {
    let (st, c) = (ui.st, ui.c);
    if matches!(t, Tab::Stash | Tab::Notes) && st.private_previews(ui.ctx.monitor) {
        return;
    }
    let mut a = ui.p.area();
    let h = row_height(t);
    match t {
        Tab::Stash => {
            for i in &st.stash.items {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let title = super::clips::title(i);
                let sub = if matches!(i.kind, StashKind::Code { .. }) { super::clips::about(i) } else { String::new() };
                let s = ui.spot(hit, &format!("{}: {title}", tr("Copy")), 12.0, Act::StashCopy(i.id));
                s.tip = Some(tr("Ctrl+click to select · Shift+click for a range").into());
                if !st.picks.is_empty() {
                    s.role = Role::Toggle(st.picks.number(i.id).is_some());
                }
                s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
                s.take = Some(i.id);
                r.cut_left(6.0);
                let icon = r.cut_left(34.0).center(34.0, 34.0);
                super::clips::tile(ui, i, icon, 9.0);
                super::clips::badge(ui, i.id, icon);
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Delete"), Act::StashDelete(i.id));
                if i.pinned {
                    ui.p.icon(g::PIN, r.cut_right(20.0), 12.0, c.accent);
                }
                ui.right(&ago(st, i.at), r.cut_right(58.0), 11.5, 400, c.faint);
                r.cut_right(8.0);
                if sub.is_empty() {
                    ui.text(&title, r, 13.0, 400, c.text);
                } else {
                    ui.text(&title, rect(r.x, r.y + 5.0, r.w, 20.0), 14.0, 600, c.text);
                    ui.text(&sub, rect(r.x, r.y + 24.0, r.w, 16.0), 11.5, 400, c.dim);
                }
            }
        }
        Tab::Todo => {
            if let Some(text) = st.todo_detail() {
                todo_layout(ui, text, a.w, true);
                return;
            }
            for (i, t) in st.todos.iter().enumerate() {
                let mut r = a.cut_top(h);
                let del_btn = r.cut_right(30.).center(26., 26.);
                let read_btn = r.cut_right(30.).center(26., 26.);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let s = ui.spot(hit, &t.text, 10.0, Act::TodoDone(i));
                s.role = Role::Toggle(t.done);
                r.cut_left(8.0);
                let b = r.cut_left(20.0).center(18.0, 18.0);
                if t.done {
                    ui.p.fill(b, 6.0, c.accent);
                    ui.p.icon(g::CHECK, b, 11.0, c.on_accent);
                } else {
                    ui.p.stroke(b, 6.0, 1.6, c.faint);
                }
                r.cut_left(10.0);
                r.cut_right(4.);
                ui.text(&t.text, r, 13.0, 400, if t.done { c.faint } else { c.text });
                ui.icon_button(read_btn, g::RIGHT, tr("Read full to-do"), Act::ReadTodo(Some(i)));
                ui.icon_button(del_btn, g::CLOSE, tr("Delete"), Act::TodoDelete(i));
            }
        }
        Tab::Lyrics => {
            lyric_layout(ui, a.w, true);
        }
        Tab::Notes => {
            if let Some(n) = st.reading() {
                reader_layout(ui, n, a.w, true);
                return;
            }
            let rows = st.note_rows();
            for (i, row) in rows.iter().enumerate() {
                if row.open && row.group.is_some() {
                    let n = 1 + row.behind.len();
                    ui.plate(rect(a.x, a.y + i as f32 * h + 1.0, a.w, n as f32 * h - 2.0), 12.0, c.card);
                }
            }
            for row in rows {
                let n = &st.notes[row.i];
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let spot = ui.spot(hit, &format!("{}: {}. {}", n.whole_sender(), n.title, n.body), 12.0, Act::NoteOpen(n.id));
                if !n.aumid.is_empty() {
                    spot.alt = Act::Open(What::Menu(Menu::Notice(n.aumid.clone())));
                }
                r.cut_left(8.0);
                ui.sender(n, r.cut_left(34.0).center(32.0, 32.0));
                r.cut_left(10.0);
                let actions = r.cut_right(30.0).center(28.0, 58.0);
                let close = rect(actions.x, actions.y, 28.0, 28.0);
                let expand = rect(actions.x, actions.y + 30.0, 28.0, 28.0);
                ui.icon_button(expand, g::DOWN, tr("Read full notification"), Act::ReadNote(Some(n.id))).detail = n.title.clone();
                if row.open || row.behind.is_empty() {
                    ui.icon_button(close, g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
                } else {
                    ui.icon_button(close, g::CLOSE, tr("Dismiss all"), Act::NotesDismiss(std::iter::once(n.id).chain(row.behind.iter().copied()).collect()));
                }
                ui.right(&ago(st, n.at), rect(r.right() - 60.0, r.y + 8.0, 56.0, 16.0), 11.5, 400, c.faint);
                ui.headline(&n.title, n.source.as_deref(), rect(r.x, r.y + 6.0, r.w - 64.0, 20.0), 13.0);
                let body = if n.body.is_empty() { n.app.clone() } else { n.body.replace('\n', " ") };
                let mut words = rect(r.x, r.y + 25.0, r.w, 32.0);
                if let Some(from) = row.group {
                    let b = words.cut_right(60.0);
                    let b = rect(b.x + 4.0, b.y + 3.0, 54.0, 24.0);
                    let label = if row.open { tr("Only the newest") } else { tr("Show all of them") };
                    ui.plate(b, 12.0, c.card);
                    ui.p.icon(if row.open { g::UP } else { g::DOWN }, rect(b.right() - 24.0, b.y, 20.0, b.h), 10.0, c.dim);
                    ui.right(&format!("+{}", row.behind.len()), rect(b.x, b.y, b.w - 26.0, b.h), 11.5, 600, c.dim);
                    ui.spot(b, label, 12.0, Act::Unfold(from)).detail = n.app.clone();
                }
                ui.p.text(&body, words, smooth_compose::TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
            }
        }
    }
}

/// `fixed`: so many weeks of the whole month, whatever is chosen for the panel of the pill.
fn calendar(ui: &mut Ui, mut a: Rect, events: usize, fixed: Option<usize>, compact: bool) {
    let (st, c) = (ui.st, ui.c);
    let (whole, weeks) = (fixed.is_some() || st.month, fixed.unwrap_or_else(|| weeks(st)));
    let monday = st.cfg.general.week_starts_monday;
    let today = st.today();
    let pitch = ((a.h + 4. - calendar_frame(st, events)) / weeks as f32).floor().clamp(26., 40.);
    ui.out.leaves = Some(rect(a.x, a.y, a.w, 34.0 + date_height(st) + 22.0 + weeks as f32 * pitch));
    let mut head = a.cut_top(34.0);
    if compact {
        let set = head.cut_right(34.);
        head.cut_right(6.);
        ui.icon_button(set.center(34., 34.), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    }
    let step = |n: i64| Act::Day(st.leaf(n, whole));
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Later"), step(1));
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Earlier"), step(-1));
    if st.day != today {
        ui.button(head.cut_right(68.0).inset(2.0, 3.0), None, tr("Today"), Kind::Normal, Act::Day(today));
    }
    let title = smooth_core::i18n::month_year(st.day);
    let w = ui.p.measure(&title, 14.0, 600) + 34.0;
    let mut t = head.cut_left(w);
    if fixed.is_none() {
        ui.spot(t.inset(-4.0, 3.0), tr("Whole month"), 9.0, Act::Month).role = Role::Toggle(st.month);
        ui.p.icon(if st.month { g::UP } else { g::DOWN }, t.cut_right(20.0), 10.0, c.dim);
    } else {
        ui.spot(t, &title, 6.0, Act::Year(st.day.y));
        ui.p.icon(g::DOWN, t.cut_right(16.0), 10.0, c.dim);
    }
    ui.text(&title, t, 14.0, 600, c.text);

    let mut selected = long_date(st.day);
    let count = date_count(st);
    if count > 0 {
        let mut dates = a.cut_top(date_height(st)).inset(0., if count == 3 { 0. } else { 4. });
        let row_h = dates.h / count as f32;
        for (label, value) in extra_dates(st, st.day) {
            let mut r = dates.cut_top(row_h).inset(6., 0.);
            let vw = (ui.p.measure(&value, 12.5, 600) + 12.).min(r.w * 0.65);
            let vr = r.cut_right(vw);
            ui.text(label, r, 12., 400, c.dim);
            ui.right(&value, vr, 12.5, 600, c.text);
            selected.push_str(&format!(", {label}: {value}"));
        }
    }
    let first = if whole { smooth_core::date::Date::new(st.day.y, st.day.m, 1) } else { st.day }.week_start(monday);
    let names = a.cut_top(22.0).columns(7, 4.0);
    for (i, r) in names.into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, 11.5, 400, c.faint);
    }
    for week in 0..weeks {
        for (i, r) in a.cut_top(pitch).inset(0.0, 1.0).columns(7, 4.0).into_iter().enumerate() {
            let d = first.add((week * 7 + i) as i64);
            let on = d == st.day;
            let side = pitch - 4.;
            let (q, radius) = (r.center(side, side), side / 3.);
            if on {
                ui.p.fill(q, radius, c.accent);
            } else if d == today {
                ui.p.stroke(q, radius, 1.5, c.accent);
            }
            let col = if on {
                c.on_accent
            } else if whole && d.m != st.day.m {
                c.faint
            } else {
                c.text
            };
            ui.center(&d.d.to_string(), rect(q.x, q.y - 1.0, q.w, q.h - 4.0), 13.5, 600, col);
            let marks: Vec<_> = st.marks(d).take(3).collect();
            for (k, &colour) in marks.iter().enumerate() {
                let x = q.cx() + (k as f32 - (marks.len() as f32 - 1.) / 2.) * 5.5;
                // Keep the dots clear of the numeral as rows shrink from 40 to 26.
                let y = q.bottom() - (3.5 + (q.h - 22.) * 3. / 14.);
                match colour {
                    Some(col) => {
                        if on {
                            ui.p.circle(x, y, 2.6, c.on_accent);
                        }
                        ui.p.circle(x, y, 1.8, col);
                    }
                    None => {
                        ui.p.circle(x, y, 1.8, if on { c.on_accent } else { c.accent });
                    }
                }
            }
            let label = if on { &selected } else { &long_date(d) };
            let holiday = st.holiday(d);
            if let Some((kind, _)) = holiday {
                let work = kind == smooth_core::ics::Holiday::Work;
                let b = rect(r.right() - 12., r.y, 12., 12.);
                let fg = if c.edge.is_some() {
                    c.text
                } else if work {
                    c.warn
                } else {
                    c.good
                };
                ui.p.fill(b, 3., c.solid);
                ui.center(if work { "班" } else { "休" }, b, 10., 600, fg);
            }
            let spot = ui.spot(if holiday.is_some() { r } else { q }, label, radius, Act::Day(d));
            spot.role = Role::Radio(on);
            if let Some((_, title)) = holiday {
                spot.detail = title.into();
                spot.tip = Some(title.into());
            }
        }
    }
    a.cut_top(8.0);
    let list = a.cut_top(events as f32 * EVENT);
    match st.agenda(st.day).len() {
        0 => ui.text(tr("Nothing planned"), list.inset(4.0, 0.0), 13.0, 400, c.dim),
        n => ui.out.day = Some((list, n as f32 * EVENT)),
    }
    a.cut_top(8.0);
    let hint = if st.day == today { tr("Add to today: lunch 13:00") } else { tr("Add to this day: lunch 13:00") };
    ui.field(a.cut_top(40.0), Field::Agenda, hint, Some(g::ADD), 13.0);
}

/// Where a row of the list of the day is.
pub fn day_row(w: f32, i: usize) -> Rect {
    rect(0.0, i as f32 * EVENT, w, EVENT)
}
/// The list of the day, which scrolls when it is long.
pub fn day(ui: &mut Ui) {
    let (st, c, w) = (ui.st, ui.c, ui.p.area().w);
    let list = st.agenda(st.day);
    let times: Vec<(bool, String)> = list
        .iter()
        .map(|(start, end, _, _, _, _, _)| match part(*start, *end, st.day) {
            Part::Whole => (true, tr("All day").into()),
            Part::From(m) => (false, st.clock(m)),
            Part::Until(m) => (false, format!("– {}", st.clock(m))),
        })
        .collect();
    // The titles stay in line, also behind a long time.
    let wide = times.iter().map(|t| ui.p.measure(&t.1, 12.5, 600) + 8.0).fold(62.0, f32::max);
    for (i, ((_, end, title, place, own, link, colour), (all_day, when))) in list.iter().zip(&times).enumerate() {
        let mut r = day_row(w, i).inset(0.0, 2.0);
        ui.plate(r, 11.0, c.card);
        let past = st.day < st.today() || !all_day && *end < st.now;
        ui.p.fill(
            rect(r.x + 7., r.y + 8., 3., r.h - 16.),
            1.5,
            match *colour {
                Some(col) => {
                    if past {
                        col.alpha(0.65)
                    } else {
                        col
                    }
                }
                None => {
                    if past {
                        c.faint
                    } else {
                        c.accent
                    }
                }
            },
        );
        r.cut_left(18.0);
        ui.text(when, r.cut_left(wide), 12.5, 600, c.dim);
        if let Some(k) = own {
            ui.icon_button(r.cut_right(32.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::EventDelete(*k));
        }
        if let Some(link) = link.as_ref().filter(|_| !past) {
            let w = ui.p.measure(tr("Join"), 12.5, 600) + 22.0;
            ui.button(r.cut_right(w + 5.0).center(w, 26.0), None, tr("Join"), Kind::Normal, Act::Join(link.clone())).detail = title.clone();
            r.cut_right(6.0);
        }
        let w = ui.p.measure(title, 13.0, 400).min(r.w);
        ui.text(title, r, 13.0, 400, if past { c.dim } else { c.text });
        if !place.is_empty() && r.w - w > 60.0 {
            ui.text(place, rect(r.x + w + 10.0, r.y, r.w - w - 18.0, r.h), 12.0, 400, c.faint);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    use smooth_platform::notify::Note;

    fn notes(n: u64) -> Vec<Note> {
        (1..=n).map(|id| Note { id, app: "Mail".into(), aumid: String::new(), title: "Hi".into(), body: String::new(), at: 0, face: None, link: None, source: None, tray: None, asks: false }).collect()
    }

    #[test]
    fn no_timeline_and_failed_lookups_have_distinct_recovery_paths() {
        let (mut st, easel) = (crate::ui::tests::state(), crate::ui::tests::Easel::new());
        st.cfg.pill.lyrics = true;
        st.cfg.pill.music = true;
        st.tab = Tab::Lyrics;
        let mut t = crate::state::tests::track("Player", true);
        t.duration = 0.;
        st.track = Some(t);
        let retry = |st: &State| {
            let out = easel.draw(st, crate::ui::tests::screen(900.), (420., 500.), draw_player);
            out.spots.iter().any(|s| matches!(s.act, Act::RetryLyrics))
        };
        assert!(st.needs_lyric_time() && !retry(&st));
        st.tab = Tab::Notes;
        assert!(!st.needs_lyric_time());
        st.tab = Tab::Lyrics;
        st.track.as_mut().unwrap().duration = 180.;
        assert!(!st.needs_lyric_time() && !retry(&st));
        st.lyrics_failed = true;
        assert!(retry(&st));
        st.lyrics_failed = false;
        st.lyrics = Some(vec![].into());
        assert!(!retry(&st));
    }
    #[test]
    fn wrapped_lyrics_keep_the_full_seek_target_and_stable_scroll_positions() {
        use smooth_core::lyrics::Line;
        let (mut st, e, ctx) = (state(), Easel::new(), screen(1080.));
        st.cfg.pill.lyrics = true;
        st.track = Some(crate::state::tests::track("Player.exe", false));
        st.tab = Tab::Lyrics;
        let words = "A long line that needs more than one row. ".repeat(4);
        st.lyrics = Some(vec![Line { at: 0., text: String::new() }, Line { at: 5., text: words.clone() }, Line { at: 12., text: "End".into() }].into());
        let draw = |st: &State| {
            let (area, total) = e.draw(st, ctx, player_size(st), draw_player).body.unwrap();
            assert_eq!(e.draw(st, ctx, size(st, ctx), super::draw).body.unwrap().1, total);
            let out = e.draw(st, ctx, (area.w, total), body);
            let target = out.spots.iter().find(|s| matches!(s.act, Act::Seek(1, 5.))).unwrap();
            assert_eq!(target.label, words);
            assert!(target.r.h > row_height(Tab::Lyrics) * 2.);
            assert!(out.spots.windows(2).all(|pair| pair[0].r.bottom() < pair[1].r.y));
            assert_eq!(out.spots.last().unwrap().r.bottom() + 1., total);
            (total, target.r, out.centre.unwrap())
        };
        let first = draw(&st);
        st.track.as_mut().unwrap().position = 6.;
        let second = draw(&st);
        assert_eq!((first.0, first.1), (second.0, second.1));
        assert_eq!(second.2.inset(0., 1.), second.1);
        let sh = &e.gfx.shared;
        assert!(sh.measure_cached(&words, 14.5, 600, Some(160.)).1 > sh.measure_cached(&words, 14.5, 600, Some(396.)).1);
    }
    #[test]
    fn seeking_uses_the_gap_between_the_details_and_the_controls() {
        let mut st = state();
        st.track = Some(crate::state::tests::track("Player.exe", false));
        let e = Easel::new();
        for standalone in [false, true] {
            let out = e.draw(&st, screen(1080.), (420., 116.), |ui| media(ui, rect(0., 0., 420., 116.), standalone));
            let s = out.spots.iter().find(|s| matches!(s.act, Act::Slide(Slide::Seek(1)))).unwrap();
            assert_eq!((s.r.y, s.r.h, s.r.bottom()), (52., 20., 72.));
            assert!(s.r.x > 118. && s.r.right() < 408.);
        }
    }
    #[test]
    fn playback_modes_follow_the_current_players_capabilities() {
        use smooth_platform::media::{Cmd, Repeat};
        let mut st = state();
        let e = Easel::new();
        let mut track = crate::state::tests::track("Player.exe", true);
        track.revision = 42;
        for shuffle in [None, Some(false), Some(true)] {
            for repeat in [None, Some(Repeat::Off), Some(Repeat::All), Some(Repeat::One)] {
                let old = track.clone();
                (track.shuffle, track.repeat) = (shuffle, repeat);
                assert_eq!(track == old, (shuffle, repeat) == (old.shuffle, old.repeat));
                st.track = Some(track.clone());
                let out = e.draw(&st, screen(1080.), player_size(&st), draw_player);
                let mode = |cmd| out.spots.iter().find(|s| matches!(s.act, Act::Media(c) if c == cmd)).map(|s| matches!(s.role, Role::Toggle(true)));
                assert_eq!(mode(Cmd::Shuffle(42)), shuffle);
                assert_eq!(mode(Cmd::Repeat(42)), repeat.map(|m| m != Repeat::Off));
                assert!(mode(Cmd::Toggle).is_some());
            }
        }
    }
    #[test]
    fn pinning_a_player_keeps_the_source_buttons_and_can_be_undone() {
        let easel = Easel::new();
        let mut st = state();
        let mut track = crate::state::tests::track("Player.exe", true);
        track.sources = 5;
        st.track = Some(track);
        for pinned in [false, true] {
            let out = easel.draw(&st, screen(1080.), player_size(&st), draw_player);
            let pin = out.spots.iter().find(|s| matches!(s.act, Act::Set(_))).unwrap();
            assert!(matches!(pin.role, Role::Toggle(on) if on == pinned));
            let sources = out.spots.iter().filter(|s| matches!(s.act, Act::Media(smooth_platform::media::Cmd::Source(_)))).collect::<Vec<_>>();
            assert_eq!(sources.len(), 6);
            assert!(sources.iter().all(|s| s.r.right() <= pin.r.x));
            let Act::Set(change) = &pin.act else { unreachable!() };
            change(&mut st.cfg);
            assert_eq!(st.cfg.pill.pinned_player, if pinned { "" } else { "Player.exe" });
        }
    }

    #[test]
    fn typed_timer_has_one_submit_and_no_composition_shortcut() {
        let easel = Easel::new();
        let (ctx, mut st) = (screen(1080.), state());
        st.recent_timers = vec![93];
        let paint = |st: &State| easel.draw(st, ctx, size(st, ctx), draw).spots;
        let idle = paint(&st);
        let field = idle.iter().find(|s| matches!(s.act, Act::Field(Field::Timer))).unwrap().r;
        let stopwatch = idle.iter().find(|s| matches!(s.act, Act::Stopwatch)).unwrap().r;
        let recent = idle.iter().find(|s| matches!(s.act, Act::Open(What::Menu(Menu::Timers)))).unwrap().r;
        assert!(stopwatch.right() <= field.x && field.right() <= recent.x);
        assert_eq!(idle.iter().filter(|s| matches!(s.act, Act::Timer(_))).count(), 2);
        st.cfg.home.timers = [120, 180];
        let wide = paint(&st);
        assert_eq!(wide.iter().filter(|s| matches!(s.act, Act::Timer(7200 | 10800))).count(), 2);
        assert!(wide.iter().any(|s| matches!(s.act, Act::Field(Field::Timer)) && s.r.w >= 70.0));
        st.field = Some(Field::Timer);
        st.drafts.insert(Field::Timer, smooth_core::edit::TextBox::new("1:33"));
        let typed = paint(&st);
        assert_eq!(typed.iter().filter(|s| matches!(s.act, Act::Submit(Field::Timer))).count(), 1);
        assert!(!typed.iter().any(|s| matches!(s.act, Act::Timer(_))));
        st.drafts.get_mut(&Field::Timer).unwrap().set_preedit("m", 1);
        assert!(!paint(&st).iter().any(|s| matches!(s.act, Act::Submit(Field::Timer) | Act::Timer(93))));
        st.timer = Some(Timer::new(90, false));
        assert!(paint(&st).iter().any(|s| matches!(s.act, Act::RestartTimer)));
    }
    #[test]
    fn dedicated_lists_work_with_the_home_tabs_turned_off() {
        use smooth_core::config::{Island, Zone};
        let easel = Easel::new();
        let (ctx, mut st) = (screen(580.), state());
        st.cfg.home.notifications = false;
        st.cfg.home.todo = false;
        st.cfg.bar.put(Island::Notifications, Some(Zone::Left));
        st.notes = notes(2);
        st.todos.push(smooth_core::store::Todo { text: "Task".into(), done: false, day: st.today() });
        let paint = |st: &State, i| {
            let w = What::Widget(i);
            let panel = easel.draw(st, ctx, crate::views::widgets::size(st, ctx, &w), |ui| crate::views::widgets::draw(ui, &w));
            let (r, h) = panel.body.unwrap();
            let list = easel.draw(st, ctx, (r.w, h), |ui| crate::views::body(ui, &w));
            (panel, list)
        };
        let (panel, list) = paint(&st, Island::Todos);
        assert!(panel.spots.iter().any(|s| matches!(s.act, Act::Field(Field::Todo))));
        assert!(list.spots.iter().any(|s| matches!(s.act, Act::TodoDone(0))));
        let (_, list) = paint(&st, Island::Notifications);
        assert!(list.spots.iter().any(|s| matches!(s.act, Act::ReadNote(Some(1)))));
        st.tab = Tab::Notes;
        st.reading_id = Some(1);
        assert_eq!(st.reading().unwrap().id, 1);
    }
    #[test]
    fn long_todos_read_and_edit_in_both_panels_without_toggling_or_losing_drafts() {
        use smooth_core::{config::Island, edit::TextBox, store::Todo};
        let (ctx, mut st, easel) = (screen(680.), state(), Easel::new());
        let day = st.today();
        let long = "Read this to the end. 先保留内容，第二行需要折行显示。\n".repeat(35);
        st.todos = vec![Todo { text: "First".into(), done: false, day }, Todo { text: long.clone(), done: true, day }];
        st.drafts.insert(Field::Todo, TextBox::new("New draft"));
        for w in [What::Home, What::Widget(Island::Todos)] {
            st.cfg.home.todo = w == What::Home;
            st.tab = if st.cfg.home.todo { Tab::Todo } else { Tab::Stash };
            let panel = |st: &State| {
                if w == What::Home {
                    easel.draw(st, ctx, size(st, ctx), draw)
                } else {
                    easel.draw(st, ctx, crate::views::widgets::size(st, ctx, &w), |ui| crate::views::widgets::draw(ui, &w))
                }
            };
            let list = easel.draw(&st, ctx, (350., 100.), |ui| crate::views::body(ui, &w));
            let read = list.spots.iter().find(|s| matches!(s.act, Act::ReadTodo(Some(1)))).unwrap();
            let toggle = list.spots.iter().find(|s| matches!(s.act, Act::TodoDone(1))).unwrap();
            assert!(toggle.r.right() <= read.r.x);
            let before = crate::views::key(&st, &w, 0);
            let list_area = panel(&st).body.unwrap().0;
            st.read_todo(Some(1));
            assert_eq!(crate::views::change(&before, &crate::views::key(&st, &w, 0)), crate::views::Change::Content);
            let out = panel(&st);
            let (r, h) = out.body.unwrap();
            assert_eq!(r, list_area);
            assert!(h > r.h && st.todo_detail() == Some(long.as_str()));
            assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::ReadTodo(None) | Act::CopyTodo | Act::EditTodo(true)) && s.r.y >= r.bottom()).count(), 3);
            st.edit_todo(true);
            assert_eq!(st.draft(Field::TodoEdit), long);
            let editing = panel(&st);
            assert!(editing.spots.iter().any(|s| matches!(s.act, Act::Submit(Field::TodoEdit))));
            st.drafts.get_mut(&Field::TodoEdit).unwrap().set("  ");
            assert!(!st.save_todo());
            st.edit_todo(false);
            assert_eq!(st.todo_detail(), Some(long.as_str()));
            st.read_todo(None);
        }
        st.read_todo(Some(1));
        st.edit_todo(true);
        st.delete_todo(0);
        let draft = st.drafts.get_mut(&Field::TodoEdit).unwrap();
        draft.set(" 12:00 Discuss ");
        draft.set_preedit("中", 1);
        assert!(!st.save_todo());
        st.drafts.get_mut(&Field::TodoEdit).unwrap().set(" 12:00 Discuss ");
        assert!(st.save_todo());
        assert_eq!(st.todo_detail(), Some("12:00 Discuss"));
        assert!(st.todos[0].done && st.todos[0].day == day);
        st.delete_todo(0);
        assert_eq!(st.reading_todo, None);
        assert_eq!(st.draft(Field::Todo), "New draft");
    }
    #[test]
    fn protected_home_hides_both_lists_and_an_already_open_message() {
        let (ctx, mut st, easel) = (screen(680.), state(), Easel::new());
        st.displays.push(Display { monitor: ctx.monitor, key: "tv".into(), name: "tv".into(), mirrors: vec![] });
        st.cfg.bar.on_screen("tv", |s| s.private_previews = true);
        st.notes = notes(2);
        st.stash.push(StashKind::Text("sensitive".into()), 0, None);
        for (tab, id) in [(Tab::Stash, None), (Tab::Notes, None), (Tab::Notes, Some(1))] {
            st.reading_id = id;
            let out = easel.draw(&st, ctx, (420., 200.), |ui| list(ui, ui.p.area(), tab));
            assert!(out.body.is_none() && out.spots.is_empty());
            let scroll = easel.draw(&st, ctx, (420., 200.), |ui| list_body(ui, tab));
            assert!(scroll.spots.is_empty());
        }
        st.cfg.bar.on_screen("tv", |s| s.private_previews = false);
        assert!(easel.draw(&st, ctx, (420., 200.), |ui| list(ui, ui.p.area(), Tab::Notes)).body.is_some());
    }
    #[test]
    fn reading_a_notification_keeps_the_list_and_scrolls_the_whole_message() {
        let easel = Easel::new();
        let (ctx, mut st) = (screen(680.0), state());
        st.tab = Tab::Notes;
        st.notes = notes(4);
        st.notes[1].app = "Calendar".into();
        st.notes[0].body = "Long first paragraph.\n第二段，保留换行。\n".repeat(15);
        let list = easel.draw(&st, ctx, (420.0, 186.0), body);
        let read = list.spots.iter().find(|s| matches!(s.act, Act::ReadNote(Some(1)))).unwrap();
        let hit = list.spots.iter().rfind(|s| s.r.contains(read.r.cx(), read.r.cy())).unwrap();
        assert!(matches!(hit.act, Act::ReadNote(Some(1))));
        assert!(list.spots.iter().any(|s| matches!(s.act, Act::NotesDismiss(_))));
        st.reading_id = Some(1);
        let out = easel.draw(&st, ctx, size(&st, ctx), draw);
        let (area, total) = out.body.unwrap();
        assert!(total > area.h * 3.0);
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::ReadNote(None)) && s.r.y >= area.bottom()));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::CopyNote(1)) && s.r.y >= area.bottom()));
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::NotesClear)));
        assert_eq!(st.unread(), 4);
        st.notes.remove(0);
        assert!(st.reading().is_none());
        assert!(easel.draw(&st, ctx, size(&st, ctx), draw).spots.iter().any(|s| matches!(s.act, Act::NotesClear)));
    }

    #[test]
    fn stash_actions_are_fixed_and_only_unpinned_items_can_be_cleared() {
        let (mut st, e, ctx) = (state(), Easel::new(), screen(660.));
        st.tab = Tab::Stash;
        st.cfg.home.height = HomeHeight::Compact;
        let paint = |st: &State| e.draw(st, ctx, size(st, ctx), draw);
        let clear = |out: &Out| out.spots.iter().find(|s| matches!(s.act, Act::StashClear)).map(|s| s.r);
        assert!(clear(&paint(&st)).is_none());
        for i in 0..24 {
            st.stash.push(StashKind::Text(format!("Text {i}")), i, None);
        }
        let out = paint(&st);
        let (area, total) = out.body.unwrap();
        assert!(total > area.h && clear(&out).unwrap().y >= area.bottom());
        assert!(clear(&e.draw(&st, ctx, (area.w, total), body)).is_none());
        for item in &mut st.stash.items {
            item.pinned = true;
        }
        let pinned = paint(&st);
        assert!(clear(&pinned).is_none());
        assert!(pinned.spots.iter().any(|s| matches!(s.act, Act::Open(What::Clips)) && s.r.y >= area.bottom()));
        let ids: Vec<_> = st.stash.items.iter().map(|i| i.id).collect();
        st.picks.choose(&ids, ids[2], false);
        st.picks.choose(&ids, ids[0], true);
        st.clips = ids;
        for out in [paint(&st), e.draw(&st, ctx, crate::views::clips::size(ctx), crate::views::clips::draw)] {
            let bottom = out.body.unwrap().0.bottom();
            let mut actions: Vec<_> = out.spots.iter().filter(|s| matches!(s.act, Act::CopyPicks | Act::PastePicks | Act::ClearPicks)).collect();
            actions.sort_by(|a, b| a.r.x.total_cmp(&b.r.x));
            assert_eq!(actions.len(), 3);
            assert!(actions.iter().all(|s| s.r.y >= bottom));
            assert!(actions.windows(2).all(|pair| pair[0].r.right() <= pair[1].r.x));
        }
    }
    #[test]
    fn many_notifications_do_not_push_the_button_to_clear_them_out_of_sight() {
        let easel = Easel::new();
        let mut st = state();
        st.tab = Tab::Notes;
        let clear = |out: &Out| out.spots.iter().find(|s| matches!(s.act, Act::NotesClear)).map(|s| s.r);
        let ctx = screen(1080.0);
        assert!(clear(&easel.draw(&st, ctx, size(&st, ctx), draw)).is_none(), "nothing to clear");
        st.notes = notes(5);
        let out = easel.draw(&st, ctx, size(&st, ctx), draw);
        let (list, total) = out.body.unwrap();
        assert!(clear(&out).unwrap().bottom() <= list.y);
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::UnfoldAll(_))));
        assert!(clear(&easel.draw(&st, ctx, (list.w, total), body)).is_none(), "one is enough");
    }
    #[test]
    fn older_ones_of_a_sender_wait_behind_the_newest() {
        let easel = Easel::new();
        let (ctx, mut st) = (screen(1080.0), state());
        st.tab = Tab::Notes;
        st.notes = notes(5);
        assert_eq!(st.note_rows().len(), 5, "one sender needs no group");
        st.notes[1].app = "Clock".into();
        let shown = |st: &State| easel.draw(st, ctx, (420.0, 400.0), body).spots.iter().filter_map(|s| if let Act::NoteOpen(id) = s.act { Some(id) } else { None }).collect::<Vec<_>>();
        assert_eq!(shown(&st), [1, 2]);
        let all = easel.draw(&st, ctx, (420.0, 400.0), body).spots.into_iter().find_map(|s| if let Act::NotesDismiss(ids) = s.act { Some(ids) } else { None });
        assert_eq!(all, Some(vec![1, 3, 4, 5]), "what cannot be seen goes as well");
        st.unfold_all(true);
        assert_eq!(shown(&st), [1, 3, 4, 5, 2]);
        st.notes[4].app = "Clock".into();
        assert_eq!(shown(&st), [1, 3, 4, 2]);
        for open in [true, false] {
            let out = easel.draw(&st, ctx, size(&st, ctx), draw);
            let toggle = out.spots.iter().find(|s| matches!(s.act, Act::UnfoldAll(v) if v == open)).unwrap();
            assert!(toggle.r.bottom() <= out.body.unwrap().0.y);
            st.unfold_all(open);
            assert_eq!(shown(&st), if open { vec![1, 3, 4, 2, 5] } else { vec![1, 2] });
        }
    }
    #[test]
    fn the_list_grows_with_what_waits_in_it() {
        let mut st = state();
        let list = |st: &State, h: f32| parts(st, screen(h)).list.unwrap();
        let few = size(&st, screen(1080.0)).1;
        assert_eq!(list(&st, 1080.0), LIST);
        st.notes = notes(5);
        let five = 5.0 * row_height(Tab::Notes) + 34.0;
        assert_eq!((list(&st, 1080.0), size(&st, screen(1080.0)).1), (five, few + five - LIST));
        st.tab = Tab::Notes;
        assert_eq!(list(&st, 1080.0), five, "the tabs stay where they are, whichever is chosen");
        st.notes = notes(40);
        assert_eq!(list(&st, 1080.0), LIST_MOST);
        assert_eq!(list(&st, 680.0), LIST, "a low screen keeps it as it was");
        st.cfg.home.height = HomeHeight::Compact;
        assert_eq!(list(&st, 1080.), SHORT);
        st.cfg.home.height = HomeHeight::Tall;
        st.notes.clear();
        assert!(list(&st, 1080.) > LIST_MOST);
        assert!(size(&st, screen(680.)).1 <= crate::layout::room(&st, screen(680.)));
    }
    #[test]
    fn every_event_of_a_full_day_can_be_reached() {
        let easel = Easel::new();
        let mut st = state();
        st.own = (8..15).map(|h| smooth_core::store::OwnEvent { title: "Lunch".into(), start: st.day.at(h * 60), all_day: None }).collect();
        let ctx = screen(1080.0);
        let (list, total) = easel.draw(&st, ctx, size(&st, ctx), draw).day.unwrap();
        assert_eq!((list.h, total), (4.0 * EVENT, 7.0 * EVENT));
        let rows = easel.draw(&st, ctx, (list.w, total), day).spots;
        assert_eq!(rows.iter().filter(|s| matches!(s.act, Act::EventDelete(_))).count(), 7);
    }
    #[test]
    fn the_clock_offers_twelve_named_months_without_changing_the_day() {
        let easel = Easel::new();
        let mut st = state();
        st.day = smooth_core::date::Date::new(2028, 1, 31);
        for ctx in [screen(1080.), Ctx { w: 480., ..screen(540.) }] {
            st.year = None;
            let normal = easel.draw(&st, ctx, month_size(&st, ctx), month);
            assert!(normal.spots.iter().any(|s| matches!(s.act, Act::Year(2028))));
            st.year = Some(2028);
            let bounds = month_size(&st, ctx);
            assert!(bounds.0 <= ctx.w && bounds.1 <= crate::layout::room(&st, ctx));
            let out = easel.draw(&st, ctx, bounds, month);
            let months: Vec<_> = out.spots.iter().filter(|s| matches!(s.role, Role::Radio(_))).collect();
            assert_eq!(months.len(), 12);
            for (i, spot) in months.iter().enumerate() {
                assert!(!spot.label.is_empty() && spot.r.bottom() <= bounds.1 && spot.r.right() <= bounds.0);
                assert!(matches!(spot.act, Act::Day(d) if d == st.month_in(2028, i as u8 + 1)));
            }
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Year(2027))));
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Year(2029))));
            assert!(out.day.is_none());
        }
    }
    #[test]
    fn alternate_dates_follow_the_selection_without_covering_the_agenda() {
        let (mut st, easel) = (state(), Easel::new());
        st.day = smooth_core::date::Date::new(2024, 4, 10);
        assert_eq!(date_height(&st), 0.);
        for (lunar, hijri, bangla) in [(true, false, false), (false, true, false), (false, false, true), (false, true, true), (true, true, true)] {
            (st.cfg.home.lunar, st.cfg.home.hijri, st.cfg.home.bangla) = (lunar, hijri, bangla);
            for (height, split) in [(1080., false), (540., false), (540., true)] {
                let ctx = screen(height);
                st.cfg.bar.split = split;
                for (home, whole) in [(false, true), (true, true), (true, false)] {
                    st.month = whole;
                    let bounds = if home { size(&st, ctx) } else { month_size(&st, ctx) };
                    let out = easel.draw(&st, ctx, bounds, if home { draw } else { month });
                    let chosen = out.spots.iter().find(|s| matches!(s.act, Act::Day(d) if d == st.day) && matches!(s.role, Role::Radio(true))).unwrap();
                    assert_eq!(chosen.label.contains("甲辰年 三月初二"), lunar);
                    assert_eq!(chosen.label.contains("1 Shawwal 1445"), hijri);
                    assert_eq!(chosen.label.contains("27 Chaitra 1430"), bangla);
                    let field = out.spots.iter().find(|s| matches!(s.act, Act::Field(Field::Agenda))).unwrap().r;
                    assert!(field.bottom() <= bounds.1 + 0.1 && field.h >= 36., "{field:?} in {bounds:?} home={home} whole={whole} split={split}");
                }
            }
        }
        st.day = st.day.add(4);
        assert!(extra_dates(&st, st.day).any(|(_, d)| d == "1 Boishakh 1431"));
    }
    #[test]
    fn the_month_of_the_clock_keeps_its_height() {
        let easel = Easel::new();
        let mut st = state();
        for h in [1080.0, 617.0, 540.0] {
            let ctx = screen(h);
            // Four, five and six weeks.
            let tall: Vec<f32> = [(2027, 2), (2026, 9), (2026, 8)]
                .map(|(y, m)| {
                    st.day = smooth_core::date::Date::new(y, m, 1);
                    month_size(&st, ctx).1
                })
                .into();
            assert!(tall.iter().all(|t| *t == tall[0] && *t <= crate::layout::room(&st, ctx)), "{tall:?} on {h}");
            let out = easel.draw(&st, ctx, month_size(&st, ctx), month);
            assert_eq!(out.spots.iter().filter(|s| matches!(s.role, Role::Radio(_))).count(), 42);
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Field(Field::Agenda)) && s.r.bottom() <= tall[0]));
        }
    }
    #[test]
    fn a_new_event_can_be_typed_on_a_low_screen() {
        let easel = Easel::new();
        let mut st = state();
        // Six weeks, and more on that day than is ever shown.
        st.day = smooth_core::date::Date::new(2026, 8, 14);
        st.own = (8..14).map(|h| smooth_core::store::OwnEvent { title: "Lunch".into(), start: st.day.at(h * 60), all_day: None }).collect();
        st.track = Some(smooth_platform::media::Track {
            revision: 1,
            app: String::new(),
            title: "Song".into(),
            artist: String::new(),
            cover: None,
            playing: false,
            rate: 1.,
            position: 0.0,
            duration: 60.0,
            at: std::time::Instant::now(),
            can_next: false,
            can_prev: false,
            can_seek: false,
            shuffle: None,
            repeat: None,
            source: Some(0),
            sources: 1,
        });
        // 1080 lines at 100, 125, 150, 175 and 200 %, and a small laptop.
        for h in [1080.0, 864.0, 768.0, 720.0, 617.0, 540.0] {
            for (month, floating) in [(false, false), (true, false), (false, true), (true, true)] {
                (st.month, st.cfg.bar.floating_panels) = (month, floating);
                let ctx = screen(h);
                assert!(month || !crowded_out(&st, ctx), "only the month takes the place of the list");
                let (w, tall) = size(&st, ctx);
                let field = easel.draw(&st, ctx, (w, tall), draw).spots.into_iter().find(|s| matches!(s.act, Act::Field(Field::Agenda))).unwrap().r;
                let room = crate::layout::room(&st, ctx);
                // Beside a floating bar the lowest screen cuts a little of its edge.
                assert!(field.h >= 36.0 && field.bottom() <= tall && field.bottom() - 8.0 <= room, "{field:?} in {tall} of {room} on {h}, month: {month}");
            }
        }
    }
}
