//! A notification in a corner or a transient island at the top of the screen.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, TextStyle};
use smooth_core::color::Color;
use smooth_core::config::{Corner, Island};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const W: f32 = 360.0;
/// Where the words begin, and how wide they may be.
const X: f32 = 66.0;
const WORDS: f32 = W - X - 18.0;
/// Four lines.
const MOST: f32 = 68.0;
const FACE_SLOT: f32 = 62.0;
const CLOSE_SLOT: f32 = 46.0;
const TEXT_GAP: f32 = 6.0;
const MIN_ISLAND: f32 = 176.0;
pub(super) const ISLAND_H: f32 = 68.;
const SINGLE_H: f32 = 52.;

/// Row height, icon slot and dismiss slot. The buttons keep their hit sizes.
fn row_metrics(t: &Toast) -> (f32, f32, f32) {
    if t.note.body.trim().is_empty() {
        (SINGLE_H, 52., 40.)
    } else {
        (ISLAND_H, FACE_SLOT, CLOSE_SLOT)
    }
}

/// What it says, and where a click on it leads.
pub fn whole(t: &Toast) -> (String, Act) {
    let act = match &t.to {
        To::Preview => Act::EndPreview,
        To::Sender | To::Timer(..) | To::BreakDone | To::Event(_) => Act::NoteOpen(t.note.id),
        To::Thread(id) => Act::Agent(id.clone()),
        To::DeviceBattery => Act::Open(What::Quick(Quick::Bluetooth)),
        To::LocalSession(key) => Act::LocalSession(key.clone()),
        To::File(p) if smooth_core::downloads::starts_something(p) => Act::Reveal(p.clone()),
        To::File(p) => Act::Url(p.clone()),
        To::Update => Act::Open(What::Update),
    };
    (format!("{}: {}. {}", t.note.whole_sender(), t.note.title, t.note.body), act)
}
/// What else can be done about it: the words on the button, what they mean, and how wide it is.
pub fn extra(sh: &Shared, t: &Toast) -> Option<(String, &'static str, Act, f32)> {
    let (label, name, act) = match &t.to {
        To::Timer(..) => (format!("+5 {}", tr("min")), tr("Five more minutes"), Act::Snooze),
        To::BreakDone => (tr("Focus").into(), tr("Focus"), Act::Focus),
        To::Event(Some(link)) => (tr("Join").into(), tr("Join"), Act::Join(link.clone())),
        _ => return None,
    };
    let w = sh.measure(&label, 13.0, 600, None).0.ceil() + 24.0;
    Some((label, name, act, w))
}
/// Who it is from, or the file or the colour it is about.
pub fn face(ui: &mut Ui, t: &Toast, r: Rect) {
    if matches!(t.to, To::LocalSession(_)) {
        return ui.p.icon(g::CODE, r, 19.0, ui.c.text);
    }
    let n = &t.note;
    if let To::File(p) = &t.to {
        return ui.picture(&IconRef::File(p.clone()), r.center(32.0, 32.0));
    }
    match Color::parse(&n.body) {
        _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
        Some(picked) => ui.p.fill(r.center(30.0, 30.0), 9.0, picked),
        None if n.app == smooth_core::APP => super::welcome::mark(ui, r.center(26.0, 26.0)),
        None => ui.p.icon(g::BELL, r, 20.0, ui.c.dim),
    }
}

pub(super) fn can_read(st: &State, t: &Toast) -> bool {
    t.to == To::Sender && (st.cfg.home.notifications || st.cfg.bar.zone(Island::Notifications).is_some()) && st.notes.iter().any(|n| n.id == t.note.id)
}

/// Keep the trusted origin next to the title, whichever line it occupies.
pub(super) struct Summary<'a> {
    title: &'a str,
    source: Option<&'a str>,
    body: String,
    first: bool,
}
impl<'a> Summary<'a> {
    pub(super) fn new(t: &'a Toast, first: bool, island: bool) -> Self {
        let n = &t.note;
        let title = if n.title.trim().is_empty() { n.app.as_str() } else { n.title.as_str() };
        let source = n.source.as_deref().or_else(|| (island && !n.app.is_empty() && n.app != title).then_some(n.app.as_str()));
        let first = first && !n.body.trim().is_empty() && matches!(t.to, To::Sender | To::Thread(_) | To::LocalSession(_) | To::Preview);
        let body = if island {
            n.body.split_whitespace().collect::<Vec<_>>().join(" ")
        } else if n.body.is_empty() {
            n.app.clone()
        } else {
            n.body.replace('\n', " · ")
        };
        Self { title, source, body, first }
    }
    pub(super) fn width(&self, sh: &Shared, size: f32) -> f32 {
        let (head, sub) = ((size, 600), (12.5, 400));
        let ((ts, tw), (bs, bw)) = if self.first { (sub, head) } else { (head, sub) };
        let title = sh.measure(self.title, ts, tw, None).0.ceil() + 2.0;
        let line = self.source.map_or(title, |s| {
            let site = sh.measure(s, 11.5, 400, None).0.ceil() + 2.0;
            title + 8.0 + site
        });
        line.max(sh.measure(&self.body, bs, bw, None).0.ceil() + 2.0)
    }
    pub(super) fn draw(&self, ui: &Ui, head: Rect, sub: Rect, size: f32) {
        if self.first {
            ui.text(&self.body, head, size, 600, ui.c.text);
            ui.headline_styled(self.title, self.source, sub, 12.5, 400, ui.c.dim);
        } else {
            ui.headline(self.title, self.source, head, size);
            ui.text(&self.body, sub, 12.5, 400, ui.c.dim);
        }
    }
}

fn stack(st: &State, ctx: Ctx) -> impl Iterator<Item = Toast> + '_ {
    let now = std::time::Instant::now();
    let room = (ctx.h - crate::layout::deepest(st, ctx.monitor) - 24.).max(0.);
    let mut left = room - st.toast.as_ref().map_or(ISLAND_H, |t| row_metrics(t).0);
    st.stacked_notes(now).map(move |n| Toast::new(n.clone(), now, To::Sender)).take_while(move |t| {
        left -= row_metrics(t).0;
        left >= 0.
    })
}

struct Card {
    header: bool,
    title_y: f32,
    body_y: f32,
    body_h: f32,
    height: f32,
}

fn card(sh: &Shared, t: &Toast) -> Card {
    let n = &t.note;
    let (app, title) = (n.app.trim(), n.title.trim());
    let header = !app.is_empty() && !title.is_empty() && !app.eq_ignore_ascii_case(title);
    let body = !n.body.trim().is_empty();
    let body_h = if body { (sh.measure(&n.body, 12.5, 400, Some(WORDS)).1.ceil() + 1.).min(MOST) } else { 0. };
    let title_y = match (header, body) {
        (true, true) => 32.,
        (true, false) => 33.,
        (false, true) => 16.,
        (false, false) => 24.,
    };
    let body_y = if header { 54. } else { 40. };
    let height = (body_y + body_h + 14.).max(68.) + if extra(sh, t).is_some() { 40. } else { 0. };
    Card { header, title_y, body_y, body_h, height }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    if st.notice_corner() == Corner::TopIsland {
        let width = |t: &Toast| {
            let lines = Summary::new(t, st.cfg.alerts.message_first, true);
            let action = extra(sh, t).map_or_else(|| if matches!(t.to, To::File(_)) || can_read(st, t) { 36.0 } else { 0.0 }, |a| a.3.clamp(56.0, 128.0) + 8.0);
            let (_, face, close) = row_metrics(t);
            (face + close + TEXT_GAP + action + lines.width(sh, 14.0)).clamp(MIN_ISLAND, 468.0)
        };
        let mut w = st.toast.as_ref().map_or(MIN_ISLAND, width);
        let mut height = st.toast.as_ref().map_or(ISLAND_H, |t| row_metrics(t).0);
        for t in stack(st, ctx) {
            w = w.max(width(&t));
            height += row_metrics(&t).0;
        }
        return (w.min((ctx.w - 16.0).max(0.0)), height);
    }
    (W, st.toast.as_ref().map_or(68., |t| card(sh, t).height))
}
pub(super) fn sender_menu(t: &Toast) -> Option<Menu> {
    (t.to == To::Sender && !t.note.aumid.is_empty()).then(|| Menu::Notice(t.note.aumid.clone()))
}

fn dismiss(t: &Toast) -> Act {
    match &t.to {
        To::Preview => Act::EndPreview,
        To::LocalSession(k) => Act::CloseSessionNotice(k.clone()),
        _ => Act::NoteDismiss(t.note.id),
    }
}

pub fn draw(ui: &mut Ui) {
    let (st, c, a) = (ui.st, ui.c, ui.p.area());
    let Some(t) = &st.toast else { return };
    let n = &t.note;
    let (label, act) = whole(t);
    if st.notice_corner() == Corner::TopIsland {
        ui.c = st.glass_palette(&What::Note);
        let mut area = a;
        let first = area.cut_top(row_metrics(t).0);
        let spot = ui.spot(first, &label, super::radius(st, &What::Note, a.h), act);
        spot.take = super::bar::offered(st);
        if let Some(menu) = sender_menu(t) {
            spot.alt = Act::Open(What::Menu(menu));
        }
        island(ui, t, first);
        for next in stack(st, ui.ctx) {
            let height = row_metrics(&next).0;
            if area.h < height - 0.5 {
                break;
            }
            let row = area.cut_top(height);
            ui.p.fill(rect(row.x + FACE_SLOT, row.y, row.w - FACE_SLOT - CLOSE_SLOT, 1.), 0., ui.c.line);
            let (label, act) = whole(&next);
            let spot = ui.spot(row, &label, 24., act);
            if let Some(menu) = sender_menu(&next) {
                spot.alt = Act::Open(What::Menu(menu));
            }
            island(ui, &next, row);
        }
        return;
    }
    let spot = ui.spot(a, &label, super::radius(st, &What::Note, a.h), act);
    spot.take = super::bar::offered(st);
    if let Some(menu) = sender_menu(t) {
        spot.alt = Act::Open(What::Menu(menu));
    }
    face(ui, t, rect(16.0, 16.0, 36.0, 36.0));
    let readable = can_read(st, t);
    let card = card(ui.p.shared(), t);
    let buttons = if readable || matches!(t.to, To::File(_)) { 68. } else { 38. };
    let width = (a.w - X - buttons - 4.).max(0.);
    if card.header {
        ui.text(n.app.trim(), rect(X, card.title_y - 18., width, 16.), 11.5, 400, c.faint);
    }
    let title = if n.title.trim().is_empty() { n.app.trim() } else { n.title.trim() };
    ui.headline(title, n.source.as_deref(), rect(X, card.title_y, width, 20.), 13.5);
    if card.body_h > 0. {
        ui.p.text(&n.body, rect(X, card.body_y, WORDS, card.body_h), TextStyle { size: 12.5, weight: 400, align: Align::Left, color: c.dim, wrap: true });
    }
    if let Some((label, name, act, w)) = extra(ui.p.shared(), t) {
        ui.button(rect(a.w - w - 14.0, a.h - 42.0, w, 28.0), None, &label, Kind::Normal, act).label = name.into();
    }
    ui.icon_button(rect(a.w - 38.0, 8.0, 28.0, 28.0), g::CLOSE, tr("Dismiss"), dismiss(t));
    if let To::File(p) = &t.to {
        ui.icon_button(rect(a.w - 68.0, 8.0, 28.0, 28.0), g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()));
    } else if readable {
        ui.icon_button(rect(a.w - 68., 8., 28., 28.), g::DOWN, tr("Read full notification"), Act::ReadNote(Some(n.id)));
    }
}

fn island(ui: &mut Ui, t: &Toast, mut a: Rect) {
    let (c, n) = (ui.c, &t.note);

    let (_, face_slot, close_slot) = row_metrics(t);
    let left_slot = a.cut_left(face_slot);
    let side = (left_slot.h - 16.).min(42.);
    let icon_bg = left_slot.center(side, side);
    ui.p.fill(icon_bg, side / 2., c.card);
    ui.p.stroke(icon_bg, side / 2., 1.0, c.line);
    face(ui, t, icon_bg.center(34.0, 34.0));

    let close_slot = a.cut_right(close_slot);
    ui.icon_button(close_slot.center(28.0, 28.0), g::CLOSE, tr("Dismiss"), dismiss(t));

    if let Some((label, name, act, w)) = extra(ui.p.shared(), t) {
        let act_w = w.clamp(56.0, (a.w - 100.0).clamp(56.0, 128.0));
        let slot = a.cut_right(act_w + 8.0);
        let btn_r = rect(slot.x, slot.y + (slot.h - 30.0) * 0.5, act_w, 30.0);
        ui.button(btn_r, None, &label, Kind::Normal, act).label = name.into();
    } else if let To::File(p) = &t.to {
        let slot = a.cut_right(36.0);
        ui.icon_button(slot.center(28.0, 28.0), g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()));
    } else if can_read(ui.st, t) {
        let slot = a.cut_right(36.0);
        ui.icon_button(slot.center(28.0, 28.0), g::DOWN, tr("Read full notification"), Act::ReadNote(Some(n.id)));
    }

    a.cut_right(TEXT_GAP);

    let lines = Summary::new(t, ui.st.cfg.alerts.message_first, true);

    if lines.body.is_empty() {
        let head_r = rect(a.x, a.y + (a.h - 20.0) * 0.5, a.w, 20.0);
        ui.headline(lines.title, lines.source, head_r, 14.0);
    } else {
        let head_r = rect(a.x, a.y + 13.0, a.w, 20.0);
        let body_r = rect(a.x, head_r.bottom() + 2.0, a.w, 18.0);
        lines.draw(ui, head_r, body_r, 14.0);
    }
}

#[test]
fn corner_card_keeps_text_clear_of_actions() {
    let sh = smooth_compose::Gfx::fonts().unwrap();
    let note = smooth_platform::notify::Note {
        id: 1,
        app: "Mail".into(),
        aumid: String::new(),
        title: "Mail".into(),
        body: String::new(),
        at: 0,
        face: None,
        link: None,
        source: None,
        tray: None,
        asks: false,
    };
    let mut t = Toast::new(note, std::time::Instant::now(), To::Sender);
    assert_eq!(row_metrics(&t).0, SINGLE_H);
    t.note.source = Some("notifications.example.com".into());
    let summary = Summary::new(&t, false, true);
    let site = sh.measure(summary.source.unwrap(), 11.5, 400, None).0.ceil() + 2.;
    assert_eq!(summary.width(&sh, 14.), sh.measure("Mail", 14., 600, None).0.ceil() + 2. + 8. + site);
    t.note.source = None;
    assert!(!Summary::new(&t, true, true).first);
    t.note.body = "First\nsecond".into();
    assert_eq!(row_metrics(&t).0, ISLAND_H);
    let summary = Summary::new(&t, true, true);
    assert!(summary.first && summary.title == "Mail" && summary.body == "First second");
    assert!(!Summary::new(&t, false, true).first);
    t.note.body.clear();
    let short = card(&sh, &t);
    assert!(!short.header);
    assert_eq!(short.title_y + 10., short.height / 2.);
    t.note.app.clear();
    t.note.body = "Long message ".repeat(80);
    let plain = card(&sh, &t);
    assert_eq!(plain.body_y, 40.);
    assert_eq!(plain.body_h, MOST);
    t.note.app = "Calendar".into();
    t.to = To::Event(Some(String::new()));
    assert!(!Summary::new(&t, true, true).first);
    let meeting = card(&sh, &t);
    assert!(meeting.header && meeting.body_y >= meeting.title_y + 20.);
    assert!(meeting.body_y + meeting.body_h < meeting.height - 42.);
    t.note.body.clear();
    let reminder = card(&sh, &t);
    assert!(reminder.title_y + 20. < reminder.height - 42.);
    assert!(matches!(dismiss(&t), Act::NoteDismiss(1)));
    t.to = To::BreakDone;
    assert!(matches!(extra(&sh, &t).unwrap().2, Act::Focus));
    assert!(matches!(whole(&t).1, Act::NoteOpen(1)));
    t.to = To::Timer(false, None);
    assert!(matches!(extra(&sh, &t).unwrap().2, Act::Snooze));
    t.to = To::Preview;
    assert!(matches!((whole(&t).1, dismiss(&t)), (Act::EndPreview, Act::EndPreview)));
}
