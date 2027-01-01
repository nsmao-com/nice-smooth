//! The mouse and the keyboard.
use crate::acts::At;
use crate::app::{App, Tick};
use crate::drop::{self, Does, Hint, Load};
use crate::jobs::Msg;
use crate::layout::row_layout;
use crate::overlay::{in_the_middle, Cargo, Panel, Side, Slot};
use crate::state::*;
use crate::surface::{DragIcon, Place, Poke, Pull};
use crate::ui::{g, Role};
use crate::uia::Ask;
use crate::views::topic;
use crate::win::{self, Button, Click, Ev, Pen, Touch};
use smooth_core::config::{Bar, General, Island, Scrolling, SearchCfg, TrayDrop, Wheel};
use smooth_core::edit::{Move, TextBox};
use smooth_core::finger::{self, Finger, Lift, Step, Under};
use smooth_core::folders;
use smooth_core::i18n::{plural, tr};
use smooth_core::layout::{drop_index, Item};
use smooth_core::start::{Drag, Target, Tile};
use smooth_core::{rect, Rect};
use smooth_platform::{apps, audio, clipboard, keys, taskbar, util, wins};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Fractional wheel motion belongs to one task button, even when the
/// buttons reorder under a stationary pointer.
#[derive(Default)]
pub struct AppTurn {
    target: Option<(isize, isize)>,
    partial: i32,
}

impl AppTurn {
    fn steps(&mut self, monitor: isize, hwnd: isize, delta: i32) -> i32 {
        let target = (monitor, hwnd);
        if self.target.replace(target) != Some(target) {
            self.partial = 0;
        }
        self.partial += delta;
        let steps = self.partial / 60;
        self.partial %= 60;
        steps
    }
}

/// A window-specific button can belong to a different executable from
/// the front window in its group. An empty path represents system sounds.
fn volume_window<'a>(windows: &[&'a wins::Win], one: Option<isize>) -> Option<&'a wins::Win> {
    windows.iter().copied().find(|w| one.is_none_or(|h| w.hwnd == h)).filter(|w| !w.exe.is_empty())
}

/// What the held mouse button is doing. Screens are given by their input window.
pub enum Grab {
    None,
    /// Pressed on a place; it counts when released on the same one.
    Press {
        win: isize,
        slot: Slot,
        place: Place,
        target: PressTarget,
        button: Button,
        /// Whether Shift was held.
        shift: bool,
        ctrl: bool,
        admin: bool,
        wait_for_double: bool,
        x: f32,
        y: f32,
        drag: Option<String>,
        pin: Option<Tile>,
        take: Option<u64>,
    },
    /// The slider and its hit box at the start of the drag.
    Slide(Slide, Rect),
    Text(Field, Slot),
    /// A list by the mark at its edge, and how far down the mark.
    Scroll(Slot, crate::surface::ScrollList, f32),
    /// An app being moved along the bar, by its picture.
    App(String, isize),
    /// A tile of Start, and its picture once it moves.
    Start {
        win: isize,
        slot: Slot,
        icon: Option<DragIcon>,
    },
    /// A tray icon on the pointer. `State::tray_drag` knows more.
    Tray,
    /// Pressed on an island where it has no button.
    Rim(Island, f32, f32),
    /// A click in the standalone player's background. A drag cancels it.
    Player(isize, Slot, f32, f32),
    /// An island being moved, and how far from its middle it is held.
    Island(Island, f32),
    /// A window hanging on the pointer by its picture.
    Window,
    /// Pressed beside the switcher, which is gone. Whoever lies there is not to get the release alone.
    Beside,
    /// The relative grip on Settings, independent of the screen which captured the mouse.
    Sheet((f32, f32)),
}

/// The barrel button can be released before the tip leaves the screen.
/// Keep the original button and never complete another pointer's stroke.
#[derive(Clone, Copy)]
pub struct Stroke {
    win: isize,
    pointer: u32,
    button: Button,
}

fn pen_event(stroke: &mut Option<Stroke>, h: isize, id: u32, action: Pen, x: i32, y: i32) -> Option<Ev> {
    if stroke.is_some_and(|s| (s.win, s.pointer) != (h, id)) {
        return None;
    }
    match action {
        Pen::Down(button) if stroke.is_none() => {
            *stroke = Some(Stroke { win: h, pointer: id, button });
            Some(Ev::Press(h, button, x, y, Click::Tap))
        }
        Pen::Move => Some(Ev::Move(h, x, y)),
        Pen::Up => Some(Ev::Release(h, stroke.take()?.button, x, y)),
        Pen::Lost => stroke.take().map(|_| Ev::Lost),
        Pen::Leave if stroke.is_none() => Some(Ev::Leave(h)),
        _ => None,
    }
}

/// Where something from another program can go when it rests on something of the bar.
#[derive(Debug, PartialEq)]
enum Reach {
    Window(isize),
    Page(usize),
    /// First something has to be chosen there: one of the windows of an app, or an app that had no room on the bar.
    Panel(What),
    Desktop,
}
fn reach(st: &State, monitor: isize, slot: Slot, act: &Act) -> Option<Reach> {
    match (slot, act) {
        (Slot::Bar(_) | Slot::Pop, Act::App(id)) => match st.windows_on(id, monitor)[..] {
            [] => None,
            [w] => Some(Reach::Window(w.hwnd)),
            _ => Some(Reach::Panel(What::Windows(id.clone()))),
        },
        (Slot::Bar(_), Act::Toggle(w @ What::Widget(Island::Apps))) | (Slot::Bar(_) | Slot::Pop, Act::Toggle(w @ What::BarFolder(_))) => Some(Reach::Panel(w.clone())),
        (Slot::Bar(_), Act::ShowDesktop) => Some(Reach::Desktop),
        (Slot::Pop | Slot::Sheet, Act::PreviewPage(page)) => Some(Reach::Page(*page)),
        (Slot::Pop | Slot::Sheet, Act::Window(w)) | (Slot::Bar(_) | Slot::Pop, Act::One(_, w)) => Some(Reach::Window(*w)),
        _ => None,
    }
}
/// What becomes of files that are let go there. The stash gets what has no such place.
#[derive(Debug, PartialEq)]
enum Goal {
    /// On the bar, behind this app or first of all.
    Pin(Option<String>, Option<String>),
    Open(String),
    Bin,
}

/// A finger, and what it came down on.
pub struct Touching {
    win: isize,
    finger: Finger,
    /// Where it came down, in pixels of the desktop.
    from: (i32, i32),
    on: Option<(Slot, Option<Place>)>,
    /// What it came down on is shown pressed.
    felt: bool,
}
/// How long what a finger has called stays without another touch: the bar from the edge, a panel that takes no keyboard.
pub const RESTS: Duration = Duration::from_secs(4);

/// Pointer travel that turns a click into a drag.
const APP_DRAG: f32 = 5.0;
/// How long an app rests on another one before the folder of the two shows.
const GROUP_DELAY: u64 = 220;
/// The same on the bar, where one passes over the others on the way to another place.
const REST_DELAY: u64 = 380;
const ISLAND_DRAG: f32 = 9.0;
const TAKE_DRAG: f32 = 6.0;
/// A click on a preview may be a hurried one.
const WINDOW_DRAG: f32 = 14.0;
/// How long the pill shows the volume or the brightness.
pub(crate) const LEVEL: Duration = Duration::from_millis(1500);

fn hover_start(search: &SearchCfg, slot: Slot, act: &Act) -> bool {
    search.start_on_hover && !search.windows_start && matches!(slot, Slot::Bar(Island::Apps | Island::Start)) && matches!(act, Act::Toggle(What::Start))
}

// Keep the chosen delay for entry, but switch before the previous preview's leave timer fires.
fn preview_wait(delay: u64, switching: bool) -> u64 {
    if switching {
        delay.min(60)
    } else {
        delay
    }
}

fn quick_hover(st: &State, slot: Slot, act: &Act) -> bool {
    st.cfg.quick.hover && slot == Slot::Bar(Island::Status) && matches!(act, Act::Toggle(What::Quick(Quick::Main)))
}

/// A panel may be floating or may have replaced the island in its bar slot.
/// A tooltip inside either presentation is not a request to leave it.
fn hover_content(panel: &Panel, monitor: isize, content: &What) -> bool {
    panel.monitor == monitor && (panel.what == *content || matches!((&panel.what, content), (What::Quick(_), What::Quick(_))))
}

/// Keep a hover panel alive while the pointer is over its glass, even when it
/// is between two controls. The page hit test quite correctly returns no spot
/// in that gap; it must not be treated as a request to close the panel.
fn hover_surface_contains(panel: &Panel, monitor: isize, content: &What, bounds: Rect, x: f32, y: f32) -> bool {
    hover_content(panel, monitor, content) && bounds.contains(x, y)
}

/// A floating screenshot leaves its trigger in the pill. During the resize
/// the old trigger can also briefly be outside the new input region.
fn shot_trigger(panel: &Panel, monitor: isize, slot: Option<Slot>, x: f32, y: f32) -> bool {
    panel.monitor == monitor
        && panel.what == What::Shot
        && match slot {
            Some(Slot::Bar(Island::Pill)) => true,
            None => panel.from.contains(x, y),
            _ => false,
        }
}

impl App {
    fn index(&self, win: isize) -> Option<usize> {
        self.screens.iter().position(|s| s.input == win)
    }

    pub fn input(&mut self, e: Ev) {
        // Mouse and pen share hit testing, dragging, and the press/release
        // identity checks. A pen reports its own position even in hover.
        let pen = matches!(e, Ev::Pen(..));
        let e = match e {
            Ev::Pen(h, id, action, x, y) => {
                if self.finger.is_some() || (self.pen.is_none() && (!matches!(self.grab, Grab::None) || self.index(h).is_none())) {
                    return;
                }
                let Some(event) = pen_event(&mut self.pen, h, id, action, x, y) else { return };
                if matches!(event, Ev::Lost | Ev::Leave(_)) {
                    if event == Ev::Lost {
                        win::capture(None);
                        self.let_go();
                    }
                    self.touched = None;
                    self.gone(h);
                    return;
                }
                self.touched = Some(((x, y), Instant::now()));
                self.last = (x, y);
                event
            }
            // A disappearing display can take the final pen message with it.
            // A fresh physical click must not be swallowed by a stale stroke.
            Ev::Press(..) | Ev::Touch(_, Touch::Down, ..) if self.pen.is_some() => {
                self.pen = None;
                win::capture(None);
                self.let_go();
                e
            }
            Ev::Move(..) | Ev::Leave(_) | Ev::Release(..) | Ev::Touch(..) if self.pen.is_some() => return,
            _ => e,
        };
        match e {
            // The pointer has not moved then, only what is under it.
            Ev::Move(..) | Ev::Leave(_) if self.finger.is_some() => {}
            Ev::Move(h, x, y) => {
                if !pen {
                    self.touched = None;
                }
                self.moved(h, x, y)
            }
            Ev::Leave(h) => {
                // Automatic checks only pretend to have a pointer, so Windows says it is not here.
                if matches!(self.grab, Grab::None) && !self.run.hands_off && !self.dropping {
                    if let Some(n) = self.index(h) {
                        let id = self.screens[n].m.id;
                        self.cancel(Tick::Reveal(id));
                        if self.revealed == Some(id) && self.st.cfg.bar.delays(Some(self.st.key(id))).0 > 0 {
                            self.after(Tick::Look, 0);
                        }
                        self.point(n, None);
                    }
                }
            }
            Ev::Press(h, b, x, y, click) => self.press(h, b, x, y, click),
            Ev::Release(h, b, x, y) => self.release(h, b, x, y),
            // Letting go ourselves also reports this, perhaps after the next press.
            Ev::Lost if !win::captured() => {
                self.pen = None;
                self.let_go();
            }
            Ev::Wheel(h, d, x, y) => self.wheel(h, d, x, y),
            Ev::Touch(h, t, x, y) => self.touch(h, t, x, y),
            // Somebody else may use it as well.
            Ev::Keyboard(h, at) if self.keyboard == Some(h) => self.make_room(h, at),
            Ev::Key(k, repeat) => self.key_down(k, repeat),
            Ev::Char(c) => self.typed(c),
            Ev::Ime(ime) => self.ime(ime),
            _ => {}
        }
    }

    // The mouse.

    /// The pointer moved on screen `n`; if the bar is away, see whether it is being called.
    fn at_the_edge(&mut self, n: usize, direct: bool) {
        let id = self.screens[n].m.id;
        // Explorer can slide up under a visible Smooth bar too. Check once
        // on entry and once after the edge animation, including file drags.
        let m = &self.screens[n].m;
        if (m.y + m.h - 3..m.y + m.h).contains(&self.last.1) && !self.waiting(Tick::CheckCover) {
            self.check_taskbar(true);
        }
        if !direct && self.st.cfg.bar.click_edge {
            return;
        }
        let tick = Tick::Reveal(id);
        // What is full screen has the edge to itself: a video has buttons there, and in a game the
        // pointer goes anywhere without being seen.
        if self.screens[n].side == Side::Here || self.covered.contains(&id) {
            return;
        }
        // While the bar is away, a panel in the middle of the screen hears the pointer too.
        if !self.at_edge(&self.screens[n]) {
            self.cancel(tick);
            return;
        }
        if !self.waiting(tick) && self.st.cfg.bar.edge_glow {
            let x = self.screens[n].point(self.last.0 - self.screens[n].m.x, 0).0;
            self.screens[n].touched(&self.st, self.motion, x);
        }
        // A click, touch or file drag should not pay the accidental-hover delay.
        let delay = if direct { 30 } else { self.st.cfg.bar.delays(Some(self.st.key(id))).1 };
        self.after(tick, delay.into());
    }
    fn moved(&mut self, h: isize, sx: i32, sy: i32) {
        let Some(n) = self.index(h) else { return };
        let pos = (sx, sy);
        self.last = pos;
        if self.switch_cursor.is_some() && pointer_moved(&mut self.switch_cursor, pos) && matches!(self.hover, Some((_, Slot::Sheet, _))) {
            // Re-evaluate hover if a synthetic move already cached the spot under the still cursor.
            self.hover = None;
        }
        if matches!(self.grab, Grab::Window) {
            return self.haul();
        }
        if let Grab::Sheet(grip) = self.grab {
            return self.drag_settings(pos, grip);
        }
        if self.screens[n].hiding_since.is_some() {
            self.after(Tick::Look, 0);
        }
        self.at_the_edge(n, false);
        let (x, y) = self.screens[n].desktop_point(sx, sy);
        match &self.grab {
            Grab::None => {
                self.point(n, Some((x, y)));
                self.point_clip();
            }
            Grab::Press { slot, place, x: px, y: py, take: Some(id), button: Button::Left, .. } => {
                if (x - px).hypot(y - py) > TAKE_DRAG {
                    let (id, slot, place, scale) = (*id, *slot, *place, self.screens[n].scale);
                    self.grab = Grab::None;
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                    self.point(n, None);
                    self.take_out(id, scale);
                }
            }
            Grab::Press { win, slot, place, x: px, y: py, pin: Some(pin), button: Button::Left, .. } => {
                if *win == h && (x - px).hypot(y - py) > APP_DRAG {
                    let (slot, place, pin) = (*slot, *place, pin.clone());
                    self.hide_tip();
                    self.feel(n, slot, place, None);
                    let icon = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.drag_icon(cx, &pin)).and_then(Result::ok);
                    self.point(n, None);
                    self.st.pin_drag = Drag::new(&self.st.start_pins(), self.st.start_folder, &pin);
                    self.grab = Grab::Start { win: h, slot, icon };
                    self.dirty |= topic::SEARCH;
                    self.drag_pin(n, x, y);
                }
            }
            Grab::Press { win, slot, place, x: px, y: py, drag, button, target, .. } => {
                let far = (x - px).hypot(y - py);
                if *button != Button::Left {
                    return;
                }
                match (slot, drag.clone()) {
                    // Start can be floating or expanded in place from the pill or the apps island.
                    (_, None)
                        if far > TAKE_DRAG
                            && *win == h
                            && !self.run.hands_off
                            && matches!(target, PressTarget::Launch(..))
                            && self.screens[n].surface(*slot).is_some_and(|s| s.what == What::Start) =>
                    {
                        let Some((spot, _)) = self.screens[n].spot(*slot, *place) else { return };
                        let Some(app) = start_drag(&self.st, &spot.act, &spot.label, target) else { return };
                        let load = crate::take::Load::Shortcut { id: app.id.clone(), name: app.name.clone() };
                        self.let_go();
                        win::capture(None);
                        self.point(n, None);
                        self.hide_tip();
                        if crate::take::start(&self.link, load) {
                            self.close(false);
                        }
                    }
                    (Slot::Bar(Island::Apps), Some(key)) if far > APP_DRAG && !self.st.cfg.bar.locked => {
                        let place = *place;
                        self.hide_tip();
                        self.feel(n, Slot::Bar(Island::Apps), place, None);
                        if !self.st.pin_screens().is_empty() {
                            let screen = &self.screens[n];
                            if let Some(id) = screen.spot(Slot::Bar(Island::Apps), place).and_then(|(p, _)| p.act.app()) {
                                self.st.app_drag = Some(AppDrag { id: id.clone(), from: screen.m.id, to: None, away: false, order: self.st.order.clone() });
                            }
                        }
                        self.grab = Grab::App(key, h);
                        self.drag_app(n, x, y);
                    }
                    (slot, Some(key)) if far > APP_DRAG && *slot != Slot::Bar(Island::Apps) && !self.st.cfg.bar.locked => {
                        let (slot, place) = (*slot, *place);
                        self.hide_tip();
                        self.squeeze(n, slot, false);
                        self.feel(n, slot, place, None);
                        self.point(n, None);
                        self.grab = Grab::Tray;
                        let pinned = slot == Slot::Bar(Island::Tray) && self.st.cfg.bar.tray_pins.contains(&key);
                        let visible = self.screens[n].surface(Slot::Bar(Island::Tray)).is_some_and(|s| s.page.out.spots.iter().any(|p| p.drag.as_ref() == Some(&key)));
                        self.st.tray_drag = Some(TrayDrag { key, pinned, overflow: !pinned && !visible, to: TrayDrop::Keep });
                        self.dirty |= topic::TRAY;
                        self.drag_tray();
                    }
                    (Slot::Bar(i), None) if far > ISLAND_DRAG && self.can_drag(n, *i) => {
                        let (i, place, px) = (*i, *place, *px);
                        self.squeeze(n, Slot::Bar(i), false);
                        self.feel(n, Slot::Bar(i), place, None);
                        self.take_island(n, i, px, x);
                    }
                    (Slot::Pop | Slot::Sheet, None) if far > WINDOW_DRAG && self.shown.window_preview(&self.st).is_some_and(|(_, _, at)| at == *slot) => {
                        let (slot, place, px, py) = (*slot, *place, *px, *py);
                        let Some((Act::Window(win), r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.act.clone(), r)) else { return };
                        if *target != press_target(&self.st, &Act::Window(win), "") {
                            return;
                        }
                        let home = self.screens[n].nest(&self.st).unwrap_or_default();
                        self.feel(n, slot, place, None);
                        self.close(false);
                        self.point(n, None);
                        // An earlier press does not count.
                        util::pressed(VK_ESCAPE);
                        self.grab = Grab::Window;
                        let (w, h) = crate::views::widgets::PREVIEW;
                        let grip = ((px - r.x) * w / r.w, (py - r.y) * h / r.h);
                        self.shown.cargo = Some(Cargo { win, at: self.last, grip, home, to: None });
                        self.haul();
                    }
                    _ => {}
                }
            }
            Grab::Slide(s, r) => {
                let (s, r) = (s.clone(), *r);
                self.slide_to(&s, slider_value(&s, r, x));
            }
            Grab::Text(f, slot) => {
                let (f, slot) = (*f, *slot);
                self.place_caret(n, slot, f, x, true);
            }
            Grab::Scroll(slot, list, d) => {
                self.scroll_to(n, *slot, *list, y - *d);
            }
            Grab::App(..) => self.drag_app(n, x, y),
            Grab::Player(_, _, px, py) => {
                if (x - px).hypot(y - py) > APP_DRAG {
                    self.grab = Grab::Beside;
                }
            }
            Grab::Start { .. } => self.drag_pin(n, x, y),
            Grab::Rim(i, px, py) => {
                if (x - px).hypot(y - py) > ISLAND_DRAG && self.can_drag(n, *i) {
                    self.take_island(n, *i, *px, x);
                }
            }
            Grab::Island(i, grip) => self.drag_island(n, *i, x - grip),
            Grab::Window | Grab::Sheet(_) | Grab::Beside => {}
            Grab::Tray => self.drag_tray(),
        }
    }

    fn drag_settings(&mut self, (sx, sy): (i32, i32), grip: (f32, f32)) {
        let Some(p) = self.shown.panel.as_ref().filter(|p| matches!(p.what, What::Settings(_))) else { return };
        let Some(n) = self.screens.iter().position(|s| {
            let m = &s.m;
            (m.x..m.x + m.w).contains(&sx) && (m.y..m.y + m.h).contains(&sy)
        }) else {
            return;
        };
        let dest = &self.screens[n];
        let id = dest.m.id;
        let at = dest.desktop_point(sx, sy);
        let size = crate::views::size(&self.st, &self.gfx.shared, dest.ctx, &p.what);
        let by = crate::layout::sheet_offset(dest.ctx, size, at, grip);
        if id != p.monitor {
            if self.game || self.covered.contains(&id) {
                return;
            }
            // Reparent the existing page, not a new Settings session: keep the query and edits.
            let scroll = self.st.settings_scroll.or_else(|| self.screen(p.monitor)?.surface(Slot::Settings).map(|s| s.page.body_scroll()));
            self.st.settings_at = crate::layout::aside(dest.ctx, size, by).1;
            self.st.settings_scroll = scroll;
            self.st.monitor = id;
            self.shown.panel.as_mut().unwrap().monitor = id;
            self.dirty |= topic::VIEW;
        } else {
            self.st.settings_at = self.screens[n].move_settings(&self.st, self.motion, by);
        }
    }

    /// The tray icon on the pointer follows it, and the others make room where it would go.
    fn drag_tray(&mut self) {
        let Some(d) = &self.st.tray_drag else { return };
        let (sx, sy) = self.last;
        let on = self.screens.iter().find(|s| (s.m.x..s.m.x + s.m.w).contains(&sx) && (s.m.y..s.m.y + s.m.h).contains(&sy));
        let to = on.map_or(TrayDrop::Keep, |s| s.tray_drop(&self.st, s.desktop_point(sx, sy), &d.key, d.pinned));
        let picture = self.st.tray.iter().position(|t| t.pin_key == d.key).and_then(|i| self.st.icon(&format!("tray:{i}")));
        if let Some(b) = picture {
            for s in &mut self.screens {
                let _ = s.hold(self.motion, &b, (24.0, 24.0), self.last, 0.0);
            }
        }
        // The one that has made room is under the pointer now, and is not asked to go back.
        let mine = matches!(&to, TrayDrop::Among(k) if *k == d.key);
        if let Some(d) = self.st.tray_drag.as_mut().filter(|d| d.to != to && !mine) {
            d.to = to;
            self.dirty |= topic::TRAY;
        }
    }
    fn drop_tray(&mut self, keep: bool) {
        for s in &mut self.screens {
            s.let_go(self.motion, true);
        }
        self.dirty |= topic::TRAY;
        let row: Vec<String> = self.st.tray_icons().into_iter().map(|i| self.st.tray[i].pin_key.clone()).collect();
        let Some(d) = self.st.tray_drag.take().filter(|_| !keep) else { return };
        self.set(|c| {
            d.pins(&mut c.bar);
            if matches!(d.to, TrayDrop::Among(_) | TrayDrop::Swap(_)) {
                c.bar.tray_order = smooth_core::layout::reorder(&c.bar.tray_order, &row);
            }
        });
    }
    /// Icons have come or gone: the one on the pointer may be among them, and a panel without any has nothing to show.
    pub fn check_tray(&mut self) {
        let missing = |key: &str| !self.st.tray.iter().any(|t| t.available() && t.pin_key == key);
        if self.st.tray_drag.as_ref().is_some_and(|d| missing(&d.key) || matches!(&d.to, TrayDrop::Swap(k) if missing(k))) {
            win::capture(None);
            self.let_go();
        }
        let empty = |s: &crate::overlay::Overlay| s.m.id == self.st.monitor && crate::views::bar::other_tray(&self.st, s.ctx).is_empty();
        if self.st.tray_drag.is_none() && self.panel() == Some(&What::Widget(Island::Tray)) && self.screens.iter().any(empty) {
            self.close(!self.soft);
        }
    }

    /// The window on the pointer follows it, and where it would go is marked.
    pub fn haul(&mut self) {
        let Some(mut c) = self.shown.cargo else { return };
        // The keyboard belongs to another program, so nobody tells us about its keys.
        self.later(Tick::Haul, 60);
        if util::pressed(VK_ESCAPE) || !wins::exists(c.win) {
            win::capture(None);
            return self.let_go();
        }
        c.at = self.last;
        let (x, y) = c.at;
        let glass = |s: &crate::overlay::Overlay| {
            let (x, y) = s.point(x - s.m.x, y - s.m.y);
            s.hit(&self.st, x, y).is_some() || s.on_band(&self.st, x, y)
        };
        let back = c.home.contains(x as f32, y as f32) || self.screens.iter().any(glass);
        c.to = if back { None } else { wins::landing(c.win, x, y) };
        self.shown.cargo = Some(c);
        if self.dirty == 0 {
            // Nothing else has changed, so there is no need to look at everything.
            self.aside();
            for s in &mut self.screens {
                if s.haul(&self.st, self.motion, Some(&c), 0).is_err() {
                    self.dirty |= topic::VIEW;
                }
            }
        }
    }
    fn drop_window(&mut self) {
        self.dirty |= topic::VIEW;
        let Some((win, to)) = self.shown.cargo.take().and_then(|c| Some((c.win, c.to?))) else { return };
        if wins::move_to(win, &to) {
            if !self.run.hands_off {
                wins::front(win);
            }
            self.after(Tick::Windows, 200);
        } else {
            self.say(tr("This window stays where it is"), tr("It runs as administrator, so Windows does not let others move it."));
        }
    }

    fn modal_allows(&self, slot: Slot) -> bool {
        if self.shown.menu.is_some() {
            slot == Slot::Menu || slot == Slot::Flyout && self.shown.flyout.is_some()
        } else {
            self.st.start_folder.is_none() || slot == Slot::Sheet
        }
    }

    pub fn close_flyout(&mut self) {
        self.cancel(Tick::PowerMenu);
        if self.shown.flyout.take().is_some() {
            if matches!(self.focus, Some((_, Slot::Flyout, _))) {
                self.show_focus(None);
            }
            self.dirty |= topic::VIEW;
        }
    }

    fn power_row(&self, win: isize, place: Place) -> Option<(usize, Rect)> {
        let n = self.index(win)?;
        let screen = &self.screens[n];
        let menu = self.shown.menu.as_ref()?;
        if menu.monitor != screen.m.id || menu.what != What::Menu(Menu::System) {
            return None;
        }
        let (s, r) = screen.spot(Slot::Menu, place)?;
        crate::views::menu::is_power_row(&s.act).then_some((n, r))
    }

    // Crossing the narrow gap must not close the child menu. Recheck the row
    // after the delay, since a keyboard shortcut or a click can replace it.
    pub fn power_menu_due(&mut self) {
        if self.shown.flyout.is_some() {
            self.close_flyout();
            return;
        }
        let Some((win, Slot::Menu, Some(place))) = self.hover else { return };
        if !matches!(self.grab, Grab::None) || self.finger.is_some() || self.dropping || keys::mouse_down() {
            return;
        }
        let Some((n, row)) = self.power_row(win, place) else { return };
        self.expand_power(n, row, Menu::Power);
    }

    fn expand_power(&mut self, n: usize, row: Rect, menu: Menu) -> bool {
        self.cancel(Tick::PowerMenu);
        let ctx = self.screens[n].ctx;
        self.st.can_hibernate = util::session::can_hibernate();
        let size = crate::views::menu::size(&self.st, &self.gfx.shared, ctx, &menu);
        let Some(from) = crate::views::menu::flyout(ctx, row, size) else { return false };
        self.show_focus(None);
        self.shown.flyout = Some(Panel { what: What::Menu(menu), monitor: ctx.monitor, from });
        self.dirty |= topic::VIEW;
        true
    }

    /// The pointer is at a point of screen `n`, or has left it.
    pub fn point(&mut self, n: usize, at: Option<(f32, f32)>) {
        let win = self.screens[n].input;
        self.drag_pager = self.drag_pager.filter(|(w, r)| self.dropping && *w == win && at.is_some_and(|(x, y)| r.contains(x, y)));
        let hit = at.and_then(|(x, y)| self.screens[n].hit(&self.st, x, y)).filter(|(s, _)| self.modal_allows(*s)).map(|(s, p)| (win, s, p));
        // A rounded panel can contain small gaps between its controls. Those
        // gaps have no `Spot`, but they are still inside the panel and should
        // not turn a hover into a leave event.
        if self.soft && !self.dropping && hit.is_none() && at.is_some_and(|(x, y)| self.pointer_in_panel_surface(n, x, y)) {
            self.pointer = at.map(|(x, y)| (win, x, y));
            self.cancel(Tick::Unhover);
            return;
        }
        self.pointer = at.map(|(x, y)| (win, x, y));
        let edge = hit.zip(at).and_then(|((h, s, _), (x, y))| self.screens[n].edge(s, x, y).map(|(list, _)| (h, s, list)));
        if edge != self.edge {
            for ((w, slot, list), on) in [(self.edge, false), (edge, true)].into_iter().filter_map(|(e, on)| Some((e?, on))) {
                if let Some(k) = self.index(w) {
                    let _ = self.screens[k].with(&self.st, self.motion, slot, |cx, s| s.page.hold(cx, list, on));
                }
            }
            self.edge = edge;
        }
        let over_apps = matches!(hit, Some((_, Slot::Bar(Island::Apps), _))) && self.is_island(n, Slot::Bar(Island::Apps));
        let lens = at.filter(|_| over_apps && self.st.cfg.bar.magnify && !self.st.cfg.bar.single_magnify && !self.motion.reduced).map(|(x, _)| (self.screens[n].m.id, x));
        if self.shown.lens.map(|p| p.0) != lens.map(|p| p.0) {
            self.dirty |= topic::LENS;
        } else if let Some((_, x)) = lens {
            // Also follow a fast move that lands directly on another icon.
            self.screens[n].lens_to(x);
        }
        self.shown.lens = lens;
        self.point_at_tray(n, hit, at);
        if hit == self.hover {
            return;
        }
        let was = std::mem::replace(&mut self.hover, hit);
        self.leave_start_hover();
        self.transient_hover();
        if self.st.cfg.bar.desktop_on_hover {
            self.desktop_buttons();
        }
        if self.shown.level.take().is_some() {
            self.dirty |= topic::VIEW;
        }
        self.app_turn = AppTurn::default();
        self.window_turn = 0;
        self.media_keys();
        // Another surface than before: that one loses its highlight.
        if let Some((w, slot, _)) = was.filter(|w| hit.is_none_or(|h| (h.0, h.1) != (w.0, w.1))) {
            if let Some(k) = self.index(w) {
                let _ = self.screens[k].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, None));
                if let Slot::Bar(i) = slot {
                    self.screens[k].lift(&self.st, i, false, self.motion);
                }
            }
        }
        if let Some((_, slot, place)) = hit {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
            if let (Slot::Bar(i), true) = (slot, was.is_none_or(|w| (w.0, w.1) != (win, slot))) {
                self.screens[n].lift(&self.st, i, true, self.motion);
            }
        }
        let spot = hit.and_then(|(_, s, p)| self.screens[n].spot(s, p?)).map(|(s, _)| s.clone());
        if self.shown.menu.as_ref().is_some_and(|m| m.what == What::Menu(Menu::System)) {
            let row = matches!(hit, Some((_, Slot::Menu, _))) && spot.as_ref().is_some_and(|s| crate::views::menu::is_power_row(&s.act));
            let child = matches!(hit, Some((_, Slot::Flyout, _)));
            self.cancel(Tick::PowerMenu);
            if let Some(ms) = power_delay(self.shown.flyout.is_some(), row, child) {
                self.after(Tick::PowerMenu, ms);
            }
        }
        win::text_cursor(spot.as_ref().is_some_and(|s| s.role == Role::Field));
        // Pointing chooses in the switcher only after the cursor has moved.
        if self.panel() == Some(&What::Switcher) && self.switch_cursor.is_none() {
            let over = spot.as_ref().and_then(|s| window_of(&s.act));
            if std::mem::replace(&mut self.st.pointed, over) != over {
                self.dirty |= topic::VIEW;
            }
            let chosen = over.filter(|_| !self.st.cfg.switcher.by_click);
            if let Some(i) = self.st.switch.iter().position(|x| Some(*x) == chosen).filter(|i| *i != self.st.switch_selected) {
                self.st.switch_selected = i;
                self.dirty |= topic::VIEW;
            }
        }
        self.previews(hit, spot.map(|s| (s.act, s.tip)));
        match peek_change(self.peeked, self.peek_target().map(|t| t.0), self.peek_panel_hovered()) {
            Peek::Wait => self.after(Tick::Peek, 400),
            Peek::Switch => self.peek_now(),
            Peek::End => self.end_peek(),
            // Between two previews the last one stays.
            Peek::Gap if !self.waiting(Tick::Peek) => self.after(Tick::Peek, 120),
            Peek::Gap => {}
            Peek::Keep => self.cancel(Tick::Peek),
        }
    }

    fn may_peek(&self) -> bool {
        self.st.cfg.bar.peek && !self.run.hands_off && self.shown.menu.is_none() && matches!(self.grab, Grab::None)
    }
    fn peek_panel_hovered(&self) -> bool {
        let Some((input, slot, _)) = self.hover else { return false };
        let Some(n) = self.index(input) else { return false };
        let monitor = self.screens[n].m.id;
        self.may_peek() && self.shown.window_preview(&self.st).is_some_and(|(_, m, at)| m == monitor && at == slot) && !self.st.private_previews(monitor)
    }
    // DWM reveals the original window on its own display, not inside the hovered card.
    fn may_peek_window(&self, h: isize) -> bool {
        self.peek_panel_hovered() && self.st.wins.iter().any(|w| w.hwnd == h && !self.st.private_previews(w.monitor))
    }
    /// Whether the pointer is still where window `h`, or the desktop, is shown whole.
    pub fn looks_at(&self, h: isize) -> bool {
        if h == 0 {
            self.peek_target().is_some_and(|t| t.0 == 0)
        } else {
            self.may_peek_window(h)
        }
    }

    fn peek_target(&self) -> Option<(isize, isize)> {
        if self.corner_peek.is_some() {
            return self.corner_preview();
        }
        let (input, slot, Some(place)) = self.hover.filter(|_| self.may_peek())? else { return None };
        let screen = &self.screens[self.index(input)?];
        match (slot, &screen.spot(slot, place)?.0.act) {
            (Slot::Bar(_), Act::ShowDesktop) if !self.is_hot_corner(screen) => Some((0, screen.show)),
            (Slot::Pop | Slot::Sheet, Act::Window(h) | Act::CloseWindow(h) | Act::Minimize(h, _) | Act::Topmost(h, _, _)) if self.may_peek_window(*h) && !wins::elsewhere(*h) => {
                Some((*h, screen.show))
            }
            _ => None,
        }
    }
    pub fn peek_now(&mut self) {
        self.cancel(Tick::Peek);
        if let Some(target) = self.peek_target() {
            if (target.0 == 0 || wins::exists(target.0)) && wins::peek(Some(target)) {
                self.peeked = Some(target.0);
                return;
            }
        }
        self.end_peek();
    }
    pub fn end_peek(&mut self) {
        self.cancel(Tick::Peek);
        self.corner_peek = None;
        if self.peeked.take().is_some() {
            wins::peek(None);
        }
    }

    /// Tell the owner of a tray icon that the pointer is on it, with every move, as the taskbar of Windows does.
    fn point_at_tray(&mut self, n: usize, hit: Option<(isize, Slot, Option<Place>)>, at: Option<(f32, f32)>) {
        let icon = hit.and_then(|(_, s, p)| self.screens[n].spot(s, p?)).and_then(|(s, r)| match s.act {
            Act::Tray(i) if !self.run.hands_off => Some((self.st.tray.get(i)?, r)),
            _ => None,
        });
        let (Some((icon, r)), Some((x, y))) = (icon, at) else { return self.tray_hover.end() };
        let (x, y, place) = self.screens[n].on_desktop((x, y), r);
        self.tray_hover.to(icon, x, y, place);
    }

    fn in_hover_panel(&self, n: usize, slot: Slot) -> bool {
        let screen = &self.screens[n];
        if slot == Slot::Sheet && self.st.more_preview.is_some() {
            return self.is_open(&What::Widget(Island::Apps), screen.m.id);
        }
        self.shown.panel.as_ref().is_some_and(|p| screen.surface(slot).is_some_and(|s| hover_content(p, screen.m.id, &s.what)))
    }

    /// The page hit test only returns controls. Use the surface bounds as a
    /// fallback for the empty gaps between controls so a hover panel remains
    /// open until the pointer actually leaves its glass.
    fn pointer_in_panel_surface(&self, n: usize, x: f32, y: f32) -> bool {
        let Some(panel) = self.shown.panel.as_ref() else { return false };
        let screen = &self.screens[n];
        let monitor = screen.m.id;
        screen.bar.iter().any(|(_, surface)| hover_surface_contains(panel, monitor, &surface.what, surface.bounds(), x, y))
            || [Slot::Pop, Slot::Sheet, Slot::Settings, Slot::Menu, Slot::Flyout, Slot::Note]
                .into_iter()
                .filter_map(|slot| screen.surface(slot))
                .any(|surface| hover_surface_contains(panel, monitor, &surface.what, surface.bounds(), x, y))
    }

    fn more_button(&self, slot: Slot, monitor: isize) -> bool {
        slot == Slot::Pop && self.is_open(&What::Widget(Island::Apps), monitor)
    }

    pub(crate) fn pointer_in_more_preview(&self) -> bool {
        let Some(p) = self.shown.panel.as_ref() else { return false };
        let Some(screen) = self.screen(p.monitor) else { return false };
        let (sx, sy) = self.pointer();
        let (x, y) = screen.desktop_point(sx, sy);
        match screen.hit(&self.st, x, y) {
            Some((Slot::Sheet, _)) => true,
            Some((Slot::Pop, Some(place))) => screen.spot(Slot::Pop, place).is_some_and(|(s, _)| self.st.more_target(&s.act)),
            _ => false,
        }
    }

    /// A resize can send a leave event without another move. Check the live
    /// position on the panel's screen before acting on the old dismissal.
    pub(crate) fn pointer_in_hover_panel(&mut self) -> bool {
        if self.touched.is_some() || self.dropping {
            return false;
        }
        let Some(panel) = self.shown.panel.as_ref() else { return false };
        let Some(n) = self.screens.iter().position(|s| s.m.id == panel.monitor) else { return false };
        let (sx, sy) = self.pointer();
        let screen = &self.screens[n];
        let (x, y) = screen.desktop_point(sx, sy);
        let slot = screen.hit(&self.st, x, y).map(|hit| hit.0);
        if !slot.is_some_and(|slot| self.in_hover_panel(n, slot)) {
            if !shot_trigger(panel, screen.m.id, slot, x, y) {
                return self.pointer_in_panel_surface(n, x, y);
            }
            if slot.is_none() {
                // No input window here to report a later mouse leave.
                self.after(Tick::Unhover, 260);
                return true;
            }
        }
        self.point(n, Some((x, y)));
        true
    }

    /// Tooltips, and pictures of an app's windows when pointing at it.
    fn previews(&mut self, hit: Option<(isize, Slot, Option<Place>)>, spot: Option<(Act, Option<String>)>) {
        self.hide_tip();
        let more = hit.is_some_and(|(win, slot, _)| self.index(win).is_some_and(|n| self.more_button(slot, self.screens[n].m.id)));
        if self.st.more_preview.is_some() {
            let retained = hit.is_some_and(|(_, slot, _)| slot == Slot::Sheet) || more && spot.as_ref().is_some_and(|(act, _)| self.st.more_target(act));
            if retained {
                self.cancel(Tick::LeaveMorePreview);
            } else {
                self.after(Tick::LeaveMorePreview, 260);
            }
        }
        if self.dropping {
            let to = hit.zip(spot).and_then(|((w, slot, _), s)| reach(&self.st, self.screens[self.index(w)?].m.id, slot, &s.0));
            if to.is_some() && self.drag_pager.is_none() {
                self.after(Tick::Tip, 450);
            }
            return;
        }
        // Whoever has just called the bar is still looking for something, not pointing at it.
        let calling = self.revealed.is_some() && self.screens.iter().any(|s| self.at_edge(s));
        let delay = u64::from(self.st.cfg.bar.preview_delay);
        if more && self.shown.menu.is_none() && self.finger.is_none() {
            self.cancel(Tick::Unhover);
            if let Some((act, _)) = &spot {
                if self.st.more_target(act) {
                    return;
                }
                if let Some(monitor) = self.shown.panel.as_ref().map(|p| p.monitor) {
                    if self.st.preview_target(act, monitor).is_some() {
                        self.after(Tick::Tip, preview_wait(delay, self.st.more_preview.is_some()));
                        return;
                    }
                    self.deferred_preview = matches!(act, Act::App(_) | Act::One(..));
                }
            }
        }
        let windows = match &spot {
            Some((act, _)) => {
                hit.filter(|h| matches!(h.1, Slot::Bar(_))).and_then(|h| self.index(h.0)).and_then(|n| self.st.preview_target(act, self.screens[n].m.id).map(|t| (t, self.screens[n].m.id)))
            }
            _ => None,
        };
        if !more {
            self.deferred_preview = matches!(hit, Some((_, Slot::Bar(Island::Apps), _))) && matches!(&spot, Some((Act::App(_) | Act::One(..), _))) && (windows.is_none() || !self.allows_preview());
        }
        // The pictures of its windows are what one points at an app for.
        let rest = match (calling, windows) {
            (true, _) => 1000,
            (_, Some(_)) => delay,
            _ => 450,
        };
        let quick = hit.zip(spot.as_ref()).is_some_and(|((_, slot, _), (act, _))| quick_hover(&self.st, slot, act) || hover_start(&self.st.cfg.search, slot, act));
        if self.soft {
            let over_it = hit.is_some_and(|(win, slot, _)| {
                self.index(win).is_some_and(|n| {
                    self.in_hover_panel(n, slot)
                        || self.shown.panel.as_ref().is_some_and(|p| p.monitor == self.screens[n].m.id && matches!(slot, Slot::Bar(i) if crate::overlay::panel_owner(&p.what) == Some(i)))
                })
            });
            match (windows, self.panel()) {
                (Some(((a, h), monitor)), Some(What::Windows(b))) if a == b && h == self.st.preview_one && self.is_open(&What::Windows(b.clone()), monitor) => self.cancel(Tick::Unhover),
                // Crossing from another hover panel (e.g. a screenshot) must also arm
                // the preview: closing it won't generate another pointer movement.
                (Some(_), panel) => {
                    let wait = if matches!(panel, Some(What::Windows(_))) { preview_wait(delay, true) } else { rest };
                    self.cancel(Tick::Unhover);
                    self.after(Tick::Tip, wait);
                }
                _ if over_it => self.cancel(Tick::Unhover),
                _ => self.after(Tick::Unhover, 260),
            }
            if windows.is_none() && (quick || spot.as_ref().is_some_and(|s| s.1.is_some())) {
                self.after(Tick::Tip, rest);
            }
        } else if self.shown.panel.is_none() && quick {
            self.after(Tick::Tip, rest);
        } else if self.shown.panel.is_none() && matches!(spot, Some((Act::Open(What::Shot), _))) {
            // Long enough for a pointer that only passes by.
            self.after(Tick::Tip, 140);
        } else if windows.is_some() && self.allows_preview() || windows.is_none() && spot.is_some_and(|s| s.1.is_some()) {
            self.after(Tick::Tip, rest);
        }
    }
    fn allows_preview(&self) -> bool {
        self.shown.menu.is_none() && (self.soft || can_preview(self.panel(), self.st.field))
    }
    pub fn hide_tip(&mut self) {
        self.deferred_preview = false;
        self.cancel(Tick::Tip);
        if self.shown.tip.take().is_some() {
            self.dirty |= topic::VIEW;
        }
    }
    /// What a bubble says can change while it is there, such as the speed an icon tells about. Returns whether it did.
    pub fn renew_tip(&mut self) -> bool {
        let Some(What::Tip(old)) = self.shown.tip.as_ref().map(|p| &p.what) else { return false };
        let now = self.hover.and_then(|(win, slot, place)| self.screens[self.index(win)?].spot(slot, place?)).and_then(|(s, r)| Some((s.tip.clone()?, r)));
        if now.as_ref().is_some_and(|(t, _)| t == old) {
            return false;
        }
        let tip = self.shown.tip.take();
        self.shown.tip = tip.zip(now).map(|(p, (t, from))| Panel { what: What::Tip(t), from, ..p });
        true
    }
    /// The pointer has rested on something long enough.
    pub fn show_tip(&mut self) {
        let Some((win, slot, Some(place))) = self.hover else { return };
        let Some(n) = self.index(win) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        self.deferred_preview = !self.dropping && slot == Slot::Bar(Island::Apps) && matches!(s.act, Act::App(_) | Act::One(..));
        if !matches!(self.grab, Grab::None) {
            return;
        }
        let mon = self.screens[n].m.id;
        if let Some(menu) = &self.shown.menu {
            // Only the pointed-at jump entry, never a bar preview behind a menu.
            if !self.dropping
                && slot == Slot::Menu
                && menu.monitor == mon
                && matches!(menu.what, What::Menu(Menu::App(_) | Menu::One(..)))
                && self.st.cfg.bar.jumps
                && !self.st.private_previews(mon)
                && matches!(s.act, Act::Jump(..))
            {
                if let Some(t) = s.tip {
                    self.shown.tip = Some(Panel { what: What::Tip(t), monitor: mon, from: r });
                    self.dirty |= topic::VIEW;
                }
            }
            return;
        }
        if self.dropping {
            // It comes forward, so that the file can be dropped there. Nothing is started or put away.
            match reach(&self.st, mon, slot, &s.act) {
                Some(Reach::Panel(w)) => self.open_soft(w, mon, r),
                Some(Reach::Page(page)) => {
                    self.drag_pager = Some((win, r));
                    self.turn_preview(page);
                }
                // The same button brings the windows back, so not a second time.
                Some(Reach::Desktop) => {
                    if !self.run.hands_off && self.st.wins.iter().any(|w| !w.minimized) && wins::behind_desktop().is_empty() {
                        self.show_desktop();
                    }
                }
                Some(Reach::Window(w)) => {
                    self.activate_choice(w);
                    self.close(false);
                }
                None => {}
            }
            return;
        }
        if hover_start(&self.st.cfg.search, slot, &s.act)
            && self.shown.panel.is_none()
            && self.finger.is_none()
            && !self.in_tray_menu()
            && !self.game
            && !self.fullscreen_game
            && !self.run.trial
            && !self.run.hands_off
        {
            // Recheck the actual hit after the dwell delay; the bar may have moved.
            let (sx, sy) = self.pointer();
            let (x, y) = self.screens[n].desktop_point(sx, sy);
            let before = wins::foreground();
            if self.screens[n].hit(&self.st, x, y) == Some((slot, Some(place))) && before != win && wins::fullscreen(before).is_none() {
                win::focus(win);
                if wins::foreground() == win {
                    self.start_hover = Some((win, before, r));
                }
            }
            return;
        }
        if self.more_button(slot, mon) && self.finger.is_none() {
            if let Some((id, one)) = self.st.preview_target(&s.act, mon) {
                self.cancel(Tick::LeaveMorePreview);
                self.end_peek();
                self.st.more_preview = Some(MorePreview { app: id.into(), x: r.cx() });
                self.st.preview_one = one;
                self.st.preview_page = 0;
                self.dirty |= topic::APPS | topic::VIEW;
                return;
            }
            self.deferred_preview = matches!(s.act, Act::App(_) | Act::One(..));
        }
        if matches!(slot, Slot::Bar(_)) {
            if matches!(&s.act, Act::Url(to) if to == crate::views::bar::BIN) {
                self.refresh_bin();
            }
            if let Some((id, one)) = self.st.preview_target(&s.act, mon) {
                if self.allows_preview() {
                    self.deferred_preview = false;
                    self.open_soft(What::Windows(id.into()), mon, r);
                    self.st.preview_one = one;
                    self.dirty |= topic::APPS;
                }
                return;
            }
        }
        if quick_hover(&self.st, slot, &s.act) && self.is_island(n, slot) {
            if self.shown.panel.is_none() && self.finger.is_none() && !self.in_tray_menu() {
                self.open_soft(What::Quick(Quick::Main), mon, r);
            }
            return;
        }
        if matches!(s.act, Act::Open(What::Shot)) && self.shown.panel.is_none() {
            return self.open_soft(What::Shot, mon, r);
        }
        if matches!(s.act, Act::Tray(_)) && self.tray_hover.rest() {
            return;
        }
        // An open panel says more than the bubble of an island, which would lie on top of it. One that has grown out of its
        // island is in the place of that, and what is in it still has something to say.
        let own = self.panel().and_then(|w| crate::overlay::grows_from(&self.st, w, mon));
        if matches!(slot, Slot::Bar(i) if own != Some(i)) && !self.soft && self.shown.panel.is_some() {
            return;
        }
        if let Some(t) = s.tip.filter(|t| !t.is_empty()) {
            // One inside it leaves it open, or nobody could reach its buttons.
            if self.soft && !self.in_hover_panel(n, slot) {
                self.close(false);
            }
            self.shown.tip = Some(Panel { what: What::Tip(t), monitor: mon, from: r });
            self.dirty |= topic::VIEW;
        }
    }

    fn activate_settings(&mut self, h: isize) {
        if self.shown.parked.is_some() {
            self.close(false);
            self.restore_settings();
        }
        if wins::foreground() != h {
            self.keep_open(h);
        }
    }

    fn press(&mut self, h: isize, button: Button, sx: i32, sy: i32, click: Click) {
        let previous = self.launch_click.take();
        let Some(n) = self.index(h) else { return };
        if let Some((_, before, _)) = self.start_hover.take() {
            self.before = before;
        }
        self.dropping = false;
        if matches!(self.grab, Grab::Window | Grab::Tray | Grab::Start { .. } | Grab::App(..)) {
            // Any other button means "never mind".
            win::capture(None);
            return self.let_go();
        }
        let (x, y) = self.screens[n].desktop_point(sx, sy);
        self.point(n, Some((x, y)));
        self.hide_tip();
        self.tray_hover.end();
        self.end_peek();
        self.show_focus(None);
        let hit = self.screens[n].hit(&self.st, x, y);
        self.cancel(Tick::PowerMenu);
        if let Some(menu) = self.shown.menu.as_ref().filter(|_| !matches!(hit, Some((Slot::Menu | Slot::Flyout, _)))) {
            let open = match &menu.what {
                What::Menu(Menu::App(id)) => Some(id.as_str()),
                _ => None,
            };
            let requested = match (button, hit) {
                (Button::Right, Some((slot @ Slot::Bar(Island::Apps), Some(place)))) => self.screens[n].spot(slot, place).and_then(|(spot, _)| match &spot.alt {
                    Act::Open(What::Menu(Menu::App(id))) => Some(id.as_str()),
                    _ => None,
                }),
                _ => None,
            };
            // Keep the keyboard until the release replaces the menu.
            if !smooth_core::tasks::switch_menu(open, requested) {
                return self.leave_menu();
            }
        }
        if beside(self.panel(), hit) {
            self.end_switch(true);
            win::capture(Some(h));
            self.grab = Grab::Beside;
            return;
        }
        let opened = self.opened.take().filter(|_| button == Button::Left && !self.soft && self.panel().is_some());
        let spot = hit.and_then(|(slot, place)| self.screens[n].spot(slot, place?));
        if self.panel() != Some(&What::Player) && opened.is_some_and(|(from, when)| clicked_again(from, self.pointer(), when.elapsed(), spot.is_none())) {
            return self.close(true);
        }
        // Dismiss only the top layer. The click must not launch an app behind the folder.
        if self.shown.menu.is_none() && self.st.start_folder.is_some() && !matches!(hit, Some((Slot::Sheet, _))) {
            return self.show_folder(None);
        }
        let Some((slot, place)) = hit else {
            // The edge click only reveals the bar. Never pass it on to the button that appears.
            if self.st.cfg.bar.click_edge && button == Button::Left && self.panel().is_none() {
                self.at_the_edge(n, true);
            }
            // Between the islands of a bar in one piece. Next to a panel this is outside, as anywhere else.
            if self.screens[n].on_band(&self.st, x, y) {
                if button == Button::Right {
                    self.open_menu(What::Menu(Menu::Bar), self.screens[n].m.id, x, y);
                } else if !self.panel().is_some_and(in_the_middle) {
                    self.close(true);
                }
            }
            return;
        };
        if slot == Slot::Settings {
            self.activate_settings(h);
        }
        if let Some((list, d)) = self.screens[n].edge(slot, x, y).filter(|_| button == Button::Left) {
            win::capture(Some(h));
            self.grab = Grab::Scroll(slot, list, d);
            return self.scroll_to(n, slot, list, y - d);
        }
        let Some((spot, r)) = place.and_then(|p| self.screens[n].spot(slot, p)).map(|(s, r)| (s.clone(), r)) else {
            if button == Button::Left && self.player_background(n, slot, x, y) {
                win::capture(Some(h));
                self.grab = Grab::Player(h, slot, x, y);
                return;
            }
            if let Some(r) = self.screens[n].surface(slot).filter(|_| slot == Slot::Settings && button == Button::Left).map(|s| s.rect) {
                self.resume_tray_input(h);
                self.set_field(None);
                win::capture(Some(h));
                self.grab = Grab::Sheet(((x - r.x) / r.w, (y - r.y) / r.h));
                return;
            }
            // On an empty part of the bar the right button still means the bar's menu.
            if self.is_island(n, slot) && button == Button::Right {
                if let Slot::Bar(i) = slot {
                    self.open_menu(What::Menu(Menu::BarIsland(i)), self.screens[n].m.id, x, y);
                }
            } else {
                self.set_field(self.home_field().filter(|f| *f != Field::Find));
                if let (Slot::Bar(i), Button::Left, true) = (slot, button, self.is_island(n, slot)) {
                    win::capture(Some(h));
                    self.grab = Grab::Rim(i, x, y);
                }
            }
            return;
        };
        let place = place.unwrap();
        if self.st.field == Some(Field::FolderName) && !matches!(spot.act, Act::Field(Field::FolderName)) {
            self.set_field(None);
        }
        // A tray right-click hands focus over on release, after the click is confirmed.
        if button != Button::Right || !matches!(spot.alt, Act::TrayMenu(_)) {
            self.resume_tray_input(h);
        }
        // Using a panel that opened by itself makes it stay, and gives it the keyboard.
        if self.soft && button == Button::Left && matches!(spot.act, Act::Field(_)) {
            self.keep_open(h);
        }
        // Back from another window to one of ours that stayed open.
        if slot == Slot::Sheet && matches!(self.panel(), Some(What::Welcome(_))) && wins::foreground() != h {
            self.keep_open(h);
        }
        win::capture(Some(h));
        self.grab = match (&spot.act, button) {
            (Act::Slide(s), Button::Left) => {
                if slot == Slot::Bar(Island::Pill) && self.is_island(n, slot) {
                    self.st.hold_level(true, Instant::now());
                }
                self.slide_to(s, slider_value(s, r, x));
                Grab::Slide(s.clone(), r)
            }
            (Act::Field(f), Button::Left) => {
                self.set_field(Some(*f));
                self.place_caret(n, slot, *f, x, win::held(VK_SHIFT));
                Grab::Text(*f, slot)
            }
            _ => {
                if button == Button::Left && matches!(slot, Slot::Bar(_)) {
                    self.squeeze(n, slot, true);
                }
                self.feel(n, slot, place, Some((x, y)));
                // Next to its icons the island of the tray is taken itself. What is below them is the edge of the screen and counts as the icon.
                let beside = slot == Slot::Bar(Island::Tray) && r.contains(x, y) && !r.center(24.0, 24.0).contains(x, y);
                let drag = spot.drag.clone().filter(|_| !beside);
                let pin = match &spot.act {
                    Act::StartTile(tile) => Some(tile.clone()),
                    _ => None,
                };
                let target = press_target(&self.st, &spot.act, &spot.label);
                let shift = win::held(VK_SHIFT);
                let ctrl = win::held(VK_CONTROL);
                let admin = shift && ctrl && !win::held(VK_MENU);
                let wait_for_double = button == Button::Left && !shift && slot == Slot::Bar(Island::Apps) && wait_for_launch(&self.st, &spot.act, self.screens[n].m.id, click, previous.as_ref());
                Grab::Press { win: h, slot, place, target, button, shift, ctrl, admin, wait_for_double, x, y, drag, pin, take: spot.take }
            }
        };
    }
    /// What was pressed gives way and lights up at that point; `None` when it is let go.
    fn feel(&mut self, n: usize, slot: Slot, place: Place, at: Option<(f32, f32)>) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            s.page.press(cx, place, at.map(|(x, y)| (x - s.rect.x, y - s.rect.y)))?;
            match s.page.spot(place).and_then(|p| p.pic.as_ref()) {
                Some(key) => s.page.poke(cx, key, if at.is_some() { Poke::Down } else { Poke::Up }),
                None => Ok(()),
            }
        });
    }
    fn player_background(&self, n: usize, slot: Slot, x: f32, y: f32) -> bool {
        let Some(f) = self.screens[n].surface(slot) else { return false };
        self.panel() == Some(&What::Player) && f.what == What::Player && f.local(x, y).is_some_and(|(x, y)| player_gap(&f.page.out, x, y))
    }
    /// A panel that has grown out of an island takes its place, but is not the bar.
    fn is_island(&self, n: usize, slot: Slot) -> bool {
        matches!(slot, Slot::Bar(_)) && matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(_)))
    }
    /// The glass gives way a little under the finger.
    fn squeeze(&mut self, n: usize, slot: Slot, down: bool) {
        let on = if down { self.motion.feedback() } else { self.motion.bounce() };
        let island = matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(i)) if *i != Island::Apps);
        // Letting go always counts, whatever the island has become since.
        if !down || island && !self.motion.reduced {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.glass.press(down, on));
        }
    }

    fn release(&mut self, h: isize, button: Button, sx: i32, sy: i32) {
        let Some(n) = self.index(h) else { return };
        // A fast drag can arrive as a press and a release without an intervening move.
        if matches!(self.grab, Grab::Window | Grab::Sheet(_) | Grab::Tray | Grab::Start { .. } | Grab::Press { pin: Some(_), button: Button::Left, .. }) || self.st.app_drag.is_some() {
            self.moved(h, sx, sy);
        }
        let (x, y) = self.screens[n].desktop_point(sx, sy);
        let monitor = self.screens[n].m.id;
        let grab = std::mem::replace(&mut self.grab, Grab::None);
        win::capture(None);
        match grab {
            Grab::Press { win, slot, place, target, button: b, shift, ctrl, admin, wait_for_double, pin, take, .. } if win == h && b == button => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
                let hit = self.screens[n].hit(&self.st, x, y);
                let Some((spot, from)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
                // The page may have changed in the meantime; then this is a different button.
                if hit != Some((slot, Some(place))) || take != spot.take || target != press_target(&self.st, &spot.act, &spot.label) {
                    return;
                }
                if pin.is_some() && !matches!(&spot.act, Act::StartTile(t) if Some(t) == pin.as_ref()) {
                    return;
                }
                let at = At { monitor, slot, from, x, y };
                match button {
                    Button::Left => {
                        if let Some(id) = take.filter(|_| (ctrl || shift) && matches!(place, Place::Body(_)) && matches!(spot.act, Act::Paste(_) | Act::StashCopy(_))) {
                            if self.soft {
                                self.keep_open(h);
                            }
                            return self.pick_clip(id, shift);
                        }
                        if wait_for_double {
                            if let Act::App(id) = spot.act {
                                self.launch_click = Some((monitor, id));
                            }
                            return;
                        }
                        let opens = matches!(spot.act, Act::Toggle(_));
                        let act = if admin { admin_click(&self.st, &spot.act) } else { None };
                        self.act(act.unwrap_or_else(|| spot.act.app().filter(|_| shift).cloned().map_or(spot.act, Act::NewWindow)), at);
                        self.opened = opens.then(|| (self.pointer(), Instant::now()));
                    }
                    Button::Right => {
                        // The menu is about this one, so the card next to the results should be too.
                        if let Act::Result(i) = spot.act {
                            self.st.selected = i;
                            self.dirty |= topic::SEARCH;
                        }
                        let act = match (&spot.alt, slot) {
                            (_, Slot::Bar(Island::Apps)) if self.st.cfg.bar.right_click_tray && !shift && !matches!(spot.alt, Act::None) => app_right_click(spot.alt, |id| self.live_tray(id, None)),
                            (Act::None, Slot::Bar(i)) if self.is_island(n, slot) => Act::Open(What::Menu(Menu::BarIsland(i))),
                            (Act::TrayMenu(i), _) if win::held(VK_SHIFT) => {
                                let Some(icon) = self.st.tray.get(*i) else { return };
                                let pid = smooth_platform::tray::owner_pid(icon);
                                let end = smooth_platform::stats::TaskTarget::identify(icon.hwnd, pid, &icon.owner_exe).map(|target| (icon.id(), target));
                                Act::Open(What::Menu(Menu::Tray(end, icon.pin_key.clone())))
                            }
                            _ => spot.alt,
                        };
                        self.act(act, at);
                    }
                    Button::Middle => match spot.act {
                        Act::App(id) if slot == Slot::Bar(Island::Apps) && self.st.cfg.bar.middle_click_closes => self.act(Act::CloseApp(id), at),
                        Act::One(_, w) if self.st.cfg.bar.middle_click_closes => self.act(Act::CloseWindow(w), at),
                        Act::App(id) | Act::One(id, _) => self.act(Act::NewWindow(id), at),
                        Act::Window(w) | Act::CloseWindow(w) => self.close_window(w),
                        _ => {}
                    },
                }
            }
            Grab::Press { slot, place, .. } => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
            }
            Grab::Slide(s, r) => {
                // A fast scrub can go straight from down to up, with no move.
                if button == Button::Left && matches!(s, Slide::Seek(_) | Slide::ScreenSize(_)) {
                    self.slide_to(&s, slider_value(&s, r, x));
                }
                self.slide_end(&s);
            }
            Grab::App(id, win) => {
                let release = (win == h && button == Button::Left).then_some((x, y));
                self.drop_app(n, &id, release);
            }
            Grab::Start { win, .. } => {
                self.cancel(Tick::StartGroup);
                self.dirty |= topic::SEARCH;
                if let Some(d) = self.st.pin_drag.take().filter(|d| win == h && button == Button::Left && d.folder == self.st.start_folder && self.panel() == Some(&What::Start)) {
                    let mut pins = self.st.start_pins();
                    if d.finish(&mut pins, tr("New folder")) {
                        self.arrange(|p| *p = pins);
                    }
                }
            }
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Window => self.drop_window(),
            Grab::Sheet(_) => {
                // Windows sends the release to the original input window even on a different screen.
                if let Some(p) = self.shown.panel.as_ref().filter(|p| matches!(p.what, What::Settings(_))) {
                    if let Some(dest) = self.screens.iter().position(|s| s.m.id == p.monitor && s.input != h) {
                        let target = &self.screens[dest];
                        if !self.run.hands_off && wins::foreground() == h {
                            win::focus(target.input);
                        }
                        self.point(dest, Some(target.desktop_point(sx, sy)));
                        return;
                    }
                }
            }
            Grab::Tray => self.drop_tray(false),
            Grab::Player(win, slot, px, py)
                if win == h && button == Button::Left && (x - px).hypot(y - py) <= APP_DRAG && self.screens[n].hit(&self.st, x, y) == Some((slot, None)) && self.player_background(n, slot, x, y) =>
            {
                self.close(true)
            }
            _ => {}
        }
        // What was pressed may have taken the bar off this screen.
        if let Some(n) = self.screens.iter().position(|s| s.m.id == monitor) {
            self.point(n, Some((x, y)));
        }
    }
    /// The button was released where we could not see it.
    pub fn let_go(&mut self) {
        match std::mem::replace(&mut self.grab, Grab::None) {
            Grab::None => {}
            Grab::Press { win, slot, place, .. } => {
                if let Some(n) = self.index(win) {
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                }
            }
            Grab::Slide(s, ..) => self.slide_end(&s),
            Grab::App(id, win) => {
                self.st.group_onto = None;
                if let Some(n) = self.index(win) {
                    self.drop_app(n, &id, None);
                } else {
                    self.finish_app_drag(false);
                }
            }
            Grab::Start { win, .. } => {
                self.cancel(Tick::StartGroup);
                self.st.pin_drag = None;
                self.dirty |= topic::SEARCH;
                if let Some(n) = self.index(win) {
                    self.point(n, None);
                }
            }
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Window => {
                self.shown.cargo = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Tray => self.drop_tray(true),
            Grab::Text(..) | Grab::Sheet(..) | Grab::Scroll(..) | Grab::Rim(..) | Grab::Player(..) | Grab::Beside => {}
        }
    }

    pub fn slide_to(&mut self, s: &Slide, v: f32) {
        match s {
            Slide::Volume => {
                if self.st.sound.muted && v > 0.0 {
                    let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                }
                (self.st.sound.volume, self.st.sound.muted) = (v, false);
                let _ = self.to.audio.send(audio::Cmd::Volume(v));
                self.dirty |= topic::SOUND;
            }
            Slide::App(exe) => {
                for x in self.st.sound.sessions.iter_mut().filter(|x| audio::same_program(&x.exe, exe)) {
                    (x.volume, x.muted) = (v, v <= 0.001);
                }
                let _ = self.to.audio.send(audio::Cmd::Session(exe.clone(), v));
                self.dirty |= topic::SOUND;
            }
            Slide::Brightness(_) | Slide::Display(_) => {
                let all = self.st.cfg.quick.all_screens;
                if self.st.light_target().is_some_and(|m| s.changes_display(m, all)) {
                    if let Some((level, _)) = &mut self.st.light {
                        *level = v;
                        self.dirty |= topic::PILL;
                    }
                }
                for x in self.st.screens.iter_mut().filter(|x| s.changes_display(x.monitor, all)) {
                    x.level = v;
                    let _ = self.to.light.send(smooth_platform::power::Cmd::Set(x.monitor, v));
                }
                self.dirty |= topic::SOUND;
                self.later(Tick::ReadLight, 400);
            }
            Slide::Seek(key) => {
                if let Some(t) = self.st.track.as_mut().filter(|t| t.seekable(*key)) {
                    (t.position, t.at) = (t.duration * v as f64, Instant::now());
                    self.dirty |= topic::MEDIA;
                }
            }
            Slide::Distance => self.set(|c| c.bar.distance = (Bar::DISTANCE_MAX * v).round()),
            Slide::HideDelay(key) => self.set(|c| c.bar.set_hide_delay(key.as_deref(), (Bar::HIDE_DELAY_MAX as f32 * v / 50.0).round() as u16 * 50)),
            Slide::ShowDelay(key) => self.set(|c| c.bar.set_show_delay(key.as_deref(), (Bar::SHOW_DELAY_MAX as f32 * v / 10.0).round() as u16 * 10)),
            Slide::StripGap => self.set(|c| c.bar.strip_distance = Some((Bar::DISTANCE_MAX * v).round())),
            // The slider itself would be another one in the middle of being dragged.
            Slide::Size => {
                self.st.size = Some(General::size_at(v));
                self.dirty |= topic::VIEW;
            }
            Slide::ScreenSize(key) => {
                let size = General::SIZE_MIN + (General::SIZE_MAX - General::SIZE_MIN) * v.clamp(0., 1.);
                self.st.screen_scale = Some((key.clone(), size.round() as u8));
                self.dirty |= topic::VIEW;
            }
            Slide::Tint => self.set(|c| c.look.tint = (10.0 + (85.0 * v).round()) / 100.0),
            Slide::IslandGap => self.set(|c| c.bar.island_gap = (Bar::ISLAND_GAP_MAX as f32 * v).round() as u8),
            Slide::BorderWidth => self.set(|c| c.look.border_width = 1 + (3.0 * v).round() as u8),
            Slide::Colour => self.set(|c| c.look.colour = (100.0 * v).round() as u8),
            Slide::BarShadow => self.set(|c| c.bar.shadow = (100.0 * v).round() as u8),
            Slide::HoverStrength => self.set(|c| c.bar.set_hover_strength((100.0 * v).round() as u8)),
            Slide::KeptOpacity => self.set(|c| c.bar.kept_opacity = (100.0 * v).round() as u8),
            Slide::PreviewDelay => self.set(|c| c.bar.preview_delay = (Bar::PREVIEW_DELAY_MAX as f32 * v / 50.0).round() as u16 * 50),
            Slide::PreviewSize => self.set(|c| c.bar.preview_size = 50 + (250.0 * v).round() as u16),
            Slide::Growth => self.set(|c| c.bar.growth = ((Bar::GROWTH_MIN + (Bar::GROWTH_MAX - Bar::GROWTH_MIN) * v) * 20.0).round() / 20.0),
            Slide::Recent => self.set(|c| c.bar.recent = (Bar::RECENT_MAX as f32 * v).round() as u8),
            Slide::Shadows => self.set(|c| c.look.shadows = (v * 20.0).round() * 5.0),
            Slide::ShadowSize => self.set(|c| c.look.shadow_size = 0.5 + (v * 30.0).round() / 20.0),
            Slide::ShadowOffset => self.set(|c| c.look.shadow_offset = (v * 24.0).round() as i8 - 12),
            Slide::LyricOffset => self.set(|c| c.pill.lyric_offset = ((v * 60.).round() as i16 - 30) * 100),
            Slide::StartY => self.set(|c| c.search.start_y = (v * 200. - 100.).round() as i8),
            Slide::StartHeight => self.set(|c| c.search.start_height = SearchCfg::height_at(v)),
            Slide::Corners => self.set(|c| c.look.corners = (v * 20.0).round() * 5.0),
            Slide::BarText => self.set(|c| c.bar.text_size = Bar::TEXT_MIN + ((Bar::TEXT_MAX - Bar::TEXT_MIN) as f32 * v / 5.).round() as u8 * 5),
            Slide::IconSize => self.set(|c| c.bar.icon_size = (Bar::ICON_SIZE_MIN + (Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN) * v).round()),
            Slide::IconSpacing => self.set(|c| c.bar.icon_spacing = (Bar::SPACING_MIN + (Bar::SPACING_MAX - Bar::SPACING_MIN) * v).round()),
        }
    }
    fn slide_end(&mut self, s: &Slide) {
        if self.st.level_held {
            self.transient_hover();
        }
        match (s, &self.st.track) {
            // A song is moved once, when the finger lifts.
            (Slide::Seek(key), Some(t)) if t.seekable(*key) => {
                let _ = self.to.media.send(smooth_platform::media::Cmd::Seek(*key, t.position));
            }
            // And so are the windows that end above the bar.
            (Slide::Size, _) => self.later(Tick::Settled, 300),
            (Slide::ScreenSize(key), _) => {
                if let Some((_, size)) = self.st.screen_scale.take().filter(|(k, _)| k == key) {
                    self.set(|c| c.bar.on_screen(key, |s| s.size = size));
                }
            }
            (Slide::Volume, _) if self.st.cfg.quick.chime => {
                let _ = self.to.audio.send(audio::Cmd::Chime);
            }
            _ => {}
        }
    }

    fn drag_pin(&mut self, n: usize, x: f32, y: f32) {
        let Grab::Start { win, slot, icon } = &self.grab else { return };
        let screen = &self.screens[n];
        if screen.input != *win {
            return;
        }
        let Some(s) = screen.surface(*slot) else { return };
        if let Some(icon) = icon {
            icon.move_to(x - s.rect.x, y - s.rect.y, screen.scale);
        }
        let cell = s.page.pin_cell(x - s.rect.x, y - s.rect.y);
        let outside = self.st.start_folder.is_some() && !s.rect.contains(x, y) && screen.hit(&self.st, x, y).is_some_and(|(slot, _)| screen.surface(slot).is_some_and(|s| s.what == What::Start));
        let Some(d) = &mut self.st.pin_drag else { return };
        let old = (d.gap, d.target);
        d.aim(cell, outside);
        if old == (d.gap, d.target) {
            return;
        }
        let target = d.target;
        if let Some(icon) = icon.as_ref().filter(|_| matches!(old.1, Target::Group(_)) != matches!(target, Target::Group(_))) {
            icon.grouping(matches!(target, Target::Group(_)), self.motion);
        }
        self.cancel(Tick::StartGroup);
        if matches!(target, Target::Wait(_)) {
            self.after(Tick::StartGroup, GROUP_DELAY);
        }
        self.dirty |= topic::SEARCH;
    }

    pub fn arm_start_group(&mut self) {
        if let (Grab::App(..), Some(onto)) = (&self.grab, &mut self.st.group_onto) {
            onto.1 = true;
            self.dirty |= topic::APPS;
            return;
        }
        let Grab::Start { icon, .. } = &self.grab else { return };
        let Some(d) = self.st.pin_drag.as_mut().filter(|d| matches!(d.target, Target::Wait(_))) else { return };
        d.arm();
        if let Some(icon) = icon {
            icon.grouping(true, self.motion);
        }
        self.dirty |= topic::SEARCH;
    }

    fn drag_app(&mut self, n: usize, x: f32, y: f32) {
        let Grab::App(key, _) = &self.grab else { return };
        let key = key.clone();
        if self.st.app_drag.is_some() {
            let (sx, sy) = self.last;
            let on = self.screens.iter().position(|s| (s.m.x..s.m.x + s.m.w).contains(&sx) && (s.m.y..s.m.y + s.m.h).contains(&sy));
            if let Some(over) = on.filter(|o| *o != n && self.st.pins_of(self.screens[*o].m.id) != self.st.pins_of(self.screens[n].m.id)) {
                return self.drag_app_over(n, over);
            }
            if let Some(d) = self.st.app_drag.as_mut().filter(|d| d.away) {
                d.away = false;
                d.to = None;
                self.st.order.clone_from(&d.order);
                for s in &mut self.screens {
                    s.let_go(self.motion, true);
                }
                self.windows();
                self.dirty |= topic::APPS;
                return;
            }
        }
        let scale = self.screens[n].scale;
        let Some(s) = self.screens[n].surface(Slot::Bar(Island::Apps)) else { return };
        let mut all: Vec<_> = s.page.out.spots.iter().filter_map(|p| Some((p, p.drag.as_ref()?, p.act.button()?))).collect();
        if self.st.cfg.bar.separate_pins {
            let Some((_, _, id)) = all.iter().find(|c| *c.1 == key) else { return };
            let pinned = |id: &str| folders::of_key(id).is_some() || self.st.pins_on(self.screens[n].m.id).iter().any(|p| p == id);
            let group = pinned(id);
            all.retain(|(_, _, id)| pinned(id) == group);
        }
        let Some(from) = all.iter().position(|c| *c.1 == key) else { return };
        let row: Vec<_> = all.iter().map(|(p, _, _)| p.r.cx() + s.rect.x).collect();
        let held = self.st.group_onto.as_ref().filter(|g| g.1).and_then(|g| all.iter().position(|c| *c.1 == g.0));
        let to = if folders::of_key(&all[from].2).is_some() || !s.rect.contains(x, y) { Ok(drop_index(&row, from, x)) } else { folders::aim(&row, from, x, held) };
        let onto = to.err().filter(|&i| all[i].2 != all[from].2).map(|i| all[i].1.clone());
        let shift = to.ok().filter(|&i| all[i].2 != all[from].2).map(|i| (all[from].2.clone(), all[i].2.clone()));
        // Not over the Start button or another island.
        let at = x.clamp(row[0], row[row.len() - 1]) - s.rect.x;
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| s.page.carry(&key, at, scale));
        if self.st.group_onto.as_ref().map(|g| &g.0) != onto.as_ref() {
            self.cancel(Tick::StartGroup);
            if self.st.group_onto.take().is_some_and(|g| g.1) {
                self.dirty |= topic::APPS;
            }
            if let Some(id) = onto {
                self.st.group_onto = Some((id, false));
                self.after(Tick::StartGroup, REST_DELAY);
            }
        }
        if shift.is_some_and(|(from, to)| folders::shift(&mut self.st.order, &self.st.cfg.bar.folders, &from, &to)) {
            self.windows();
        }
    }
    fn drag_app_over(&mut self, n: usize, over: usize) {
        self.cancel(Tick::StartGroup);
        self.st.group_onto = None;
        self.at_the_edge(over, true);
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| s.page.held = None);
        let Some(d) = &self.st.app_drag else { return };
        let s = &self.screens[over];
        let drop = s.app_drop(&self.st, s.desktop_point(self.last.0, self.last.1), &d.id);
        let to = drop.as_ref().map(|_| s.m.id);
        let mut order = d.order.clone();
        if let Some(after) = drop {
            smooth_core::tasks::put(&mut order, std::slice::from_ref(&d.id), after.as_deref());
        }
        if let Some(b) = self.st.icon(&d.id) {
            let size = self.st.cfg.bar.icon_size;
            for s in &mut self.screens {
                let _ = s.hold(self.motion, &b, (size, size), self.last, 0.);
            }
        }
        if !d.away || d.to != to || order != self.st.order {
            let d = self.st.app_drag.as_mut().unwrap();
            d.away = true;
            d.to = to;
            self.st.order = order;
            self.windows();
            self.dirty |= topic::APPS;
        }
    }
    fn finish_app_drag(&mut self, release: bool) -> bool {
        let Some(d) = self.st.app_drag.take() else { return false };
        if !d.away && release {
            return false;
        }
        for s in &mut self.screens {
            s.let_go(self.motion, true);
        }
        self.dirty |= topic::APPS;
        if let Some(to) = d.to.filter(|_| release) {
            self.move_pin(d.id, d.from, to);
        } else {
            self.st.order = d.order;
            self.windows();
        }
        true
    }
    pub fn move_pin(&mut self, id: String, from: isize, to: isize) {
        let st = &self.st;
        if !st.bars.contains(&from) || !st.bars.contains(&to) || st.pins_of(from) == st.pins_of(to) {
            return;
        }
        let changes = [from, to].map(|m| (st.pins_of(m).map(str::to_owned), st.pins_moved(m, &id, from, to), st.pins_on(m)));
        let changes: Vec<_> = changes.into_iter().filter(|(_, pins, old)| pins != old).map(|(key, pins, _)| (key, pins)).collect();
        let profile = st.profile(&id).cloned();
        self.set(|c| {
            for (key, pins) in changes {
                c.bar.set_pins(key.as_deref(), pins);
            }
            c.bar.profiles.extend(profile.map(|p| (id, p)));
        });
    }
    fn drop_app(&mut self, n: usize, key: &str, release: Option<(f32, f32)>) {
        self.cancel(Tick::StartGroup);
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| s.page.held = None);
        if self.finish_app_drag(release.is_some()) {
            return;
        }
        // A window button may disappear or move between the timer and button-up.
        let group = self.st.group_onto.take().and_then(|(target, ready)| {
            let (x, y) = release?;
            let s = self.screens[n].surface(Slot::Bar(Island::Apps))?;
            let find = |key: &str| s.page.out.spots.iter().find(|p| p.drag.as_deref() == Some(key));
            let source = find(key)?;
            let dest = find(&target)?;
            if !dest.r.offset(s.rect.x, s.rect.y).contains(x, y) {
                return None;
            }
            let app = source.act.app()?.clone();
            let onto = dest.act.button()?;
            let passed = (dest.r.cx() - source.r.cx()) * (x - s.rect.x - dest.r.cx()) > 0.;
            (ready || passed).then_some((app, onto, ready))
        });
        self.dirty |= topic::APPS;
        if let Some((app, onto, ready)) = group {
            if ready {
                let tile = folders::of_key(&onto).map_or(Tile::App(onto), Tile::Folder);
                return self.group_on_bar(&app, &tile, self.screens[n].m.id);
            }
            // A quick pass over the centre is still an ordinary reorder.
            if folders::shift(&mut self.st.order, &self.st.cfg.bar.folders, &app, &onto) {
                self.windows();
            }
        }
        let st = &self.st;
        let changed: Vec<_> = st
            .bars
            .iter()
            .filter_map(|&m| {
                let pins: Vec<_> = st.order.iter().filter(|o| st.pins_on(m).contains(o)).cloned().collect();
                (pins != st.pins_on(m)).then(|| (st.pins_of(m).map(str::to_owned), pins))
            })
            .collect();
        if !changed.is_empty() {
            self.set(|c| changed.into_iter().for_each(|(key, pins)| c.bar.set_pins(key.as_deref(), pins)));
        }
    }
    /// Can this island be dragged now? The settings may stay open meanwhile: they are what says that it can.
    fn can_drag(&self, n: usize, i: Island) -> bool {
        i != Island::AppMenu
            && !(i == Island::Pill && self.st.cfg.pill.detached())
            && !self.st.cfg.bar.locked
            && self.screens[n].side == Side::Here
            && self.is_island(n, Slot::Bar(i))
            && (self.soft || self.panel().is_none_or(in_the_middle))
    }
    /// Take an island that was pressed at `px`; it stays under the pointer the way it was taken.
    fn take_island(&mut self, n: usize, i: Island, px: f32, x: f32) {
        let Some(r) = self.screens[n].island(i) else { return };
        let grip = px - r.cx();
        self.hide_tip();
        if self.soft {
            self.close(false);
        }
        self.grab = Grab::Island(i, grip);
        self.drag_island(n, i, x - grip);
    }
    /// The island is held with its middle at `x`, and the others make room where it would go.
    fn drag_island(&mut self, n: usize, i: Island, x: f32) {
        self.shown.held = Some((self.screens[n].m.id, i, x));
        self.dirty |= topic::VIEW;
        let (s, bar) = (&self.screens[n], &self.st.cfg.bar);
        // What has found no room on this screen keeps its place next to the others.
        let edge = self.st.edge_for(s.m.id, i);
        let same_row = |k| !(k == Island::Pill && self.st.cfg.pill.detached()) && self.st.edge_for(s.m.id, k) == edge;
        if bar.dock() {
            // The dock merges saved rows. Use actual neighbouring centres, not the
            // single-bar positions, and insert in the neighbour's saved row.
            let row: Vec<_> = s.bar.iter().filter(|b| b.0 != Island::AppMenu && same_row(b.0)).collect();
            let Some(from) = row.iter().position(|b| b.0 == i) else { return };
            let to = drop_index(&row.iter().map(|b| b.1.rect.cx()).collect::<Vec<_>>(), from, x);
            if to != from {
                let target = row[to].0;
                if let Some(zone) = bar.zone(target) {
                    let after = if to > from { Some(target) } else { bar.row(zone).iter().take_while(|k| **k != target).copied().last() };
                    self.set(|c| c.bar.move_to(i, zone, after));
                }
            }
            return;
        }
        let mut rows = Bar::ZONES.map(|z| s.bar.iter().filter(|b| same_row(b.0) && bar.zone(b.0) == Some(z)).map(|b| Item { kind: b.0, w: b.1.rect.w }).collect::<Vec<_>>());
        crate::layout::reserve_pill(&self.st, s.ctx, rows.iter_mut().flatten());
        let Some(now) = rows.iter().enumerate().find_map(|(z, r)| Some((z, r.iter().position(|k| k.kind == i)?))) else { return };
        let held = rows[now.0][now.1];
        let others = rows.map(|r| r.into_iter().filter(|k| k.kind != i).collect::<Vec<_>>());
        let to = row_layout(&self.st, s.ctx).drop_around([&others[0], &others[1], &others[2]], held, x, now, |k| bar.center_pill && k == Island::Pill);
        if to != now {
            let after = to.1.checked_sub(1).map(|k| others[to.0][k].kind);
            self.set(|c| c.bar.move_to(i, Bar::ZONES[to.0], after));
        }
    }

    fn scroll_to(&mut self, n: usize, slot: Slot, list: crate::surface::ScrollList, y: f32) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let what = s.what.clone();
            s.page.drag(cx, &what, list, y - s.rect.y)
        });
    }
    pub fn turn_preview(&mut self, page: usize) {
        self.end_peek();
        self.hide_tip();
        self.st.preview_page = page;
        self.dirty |= topic::APPS;
    }
    fn preview_key(&mut self, key: VIRTUAL_KEY) -> bool {
        let Some((id, _, slot)) = self.shown.window_preview(&self.st) else { return false };
        let Some((n, at)) = self.front().filter(|(_, at)| *at == slot) else { return false };
        let ctx = self.screens[n].ctx;
        let windows = self.st.previews_on(id, ctx.monitor);
        let (page, pages, count) = crate::views::widgets::preview_range_for(&self.st, ctx, id, windows.len());
        let target = if let Some(to) = preview_destination(key, page, pages) {
            if to == page && matches!(key, VK_PRIOR | VK_NEXT) {
                return true;
            }
            if key == VK_END {
                windows.len().saturating_sub(1)
            } else {
                to * count
            }
        } else {
            let current = match self.focus {
                None => None,
                Some((w, slot, p)) => {
                    // Tab still reaches each title button and the player controls.
                    let Some(PreviewControl::Window(h)) = self.preview_control(w, slot, p) else { return false };
                    windows.iter().position(|win| win.hwnd == h)
                }
            };
            let cols = crate::views::widgets::preview_grid(&self.st, ctx, windows.len()).0;
            current.map_or(page * count, |at| preview_neighbor(key, at, cols, windows.len()))
        };
        let Some(h) = windows.get(target).map(|win| win.hwnd) else { return false };
        let to = target / count;
        if to != page {
            self.show_focus(None);
            self.turn_preview(to);
            self.focus_preview = Some(h);
        } else {
            self.focus_card(n, at, h);
        }
        true
    }
    fn focus_card(&mut self, n: usize, slot: Slot, h: isize) {
        let Some(s) = self.screens[n].surface(slot) else { return };
        if let Some(place) = preview_place(s.page.out.spots.iter().map(|spot| &spot.act), PreviewControl::Window(h)) {
            self.focus_on(n, slot, place);
        }
    }
    fn wheel(&mut self, h: isize, turn: win::Wheel, sx: i32, sy: i32) {
        let Some(n) = self.index(h) else { return };
        let (x, y) = self.screens[n].desktop_point(sx, sy);
        let Some((slot, place)) = self.screens[n].hit(&self.st, x, y) else { return };
        if !self.modal_allows(slot) {
            return;
        }
        // Not those in a list, which has to scroll on when one of them comes along.
        let over = place.filter(|p| matches!(p, Place::Chrome(_))).and_then(|p| Some(self.screens[n].spot(slot, p)?.0.act.clone()));
        if matches!(self.grab, Grab::None) && !self.dropping {
            if let Some((id, _, at)) = self.shown.window_preview(&self.st) {
                if slot == at {
                    let (page, pages, _) = crate::views::widgets::preview_range(&self.st, self.screens[n].ctx, id);
                    if pages > 1 {
                        let steps = self.window_steps(turn.delta);
                        let to = page.saturating_add_signed(-(steps as isize)).min(pages - 1);
                        if to != page {
                            self.turn_preview(to);
                        }
                        return;
                    }
                }
            }
            if self.panel() == Some(&What::Widget(Island::Wallpaper)) && self.front() == Some((n, slot)) {
                let steps = self.window_steps(turn.delta);
                let last = self.st.gallery.as_ref().map_or(0, |g| g.pages().saturating_sub(1));
                self.wall_page(self.st.wall_page.saturating_add_signed(-(steps as isize)).min(last));
                return;
            }
            if slot == Slot::Sheet && self.panel() == Some(&What::Switcher) {
                let by = switch_turn(&mut self.switch_steps, turn, Instant::now());
                if by != 0 && !self.st.switch.is_empty() {
                    // If the cards reflow, the one under the stationary pointer
                    // must not undo a deliberate wheel choice.
                    if !self.st.cfg.switcher.by_click {
                        self.switch_cursor = Some((sx, sy));
                        self.st.pointed = None;
                    }
                    self.choose(by);
                }
                return;
            }
            if self.st.cfg.bar.wheel == Wheel::Windows && slot == Slot::Bar(Island::Apps) && matches!(self.panel(), None | Some(What::Windows(_) | What::Settings(_))) {
                if let Some(Act::App(id)) = &over {
                    let steps = self.window_steps(turn.delta);
                    if let Some(w) = self.st.wheel_target(id, self.screens[n].m.id, steps) {
                        self.hide_tip();
                        self.park_settings();
                        self.activate_choice(w);
                        self.close(false);
                    }
                    return;
                }
            }
        }
        let island = self.screens[n].surface(slot).and_then(|s| if let What::Island(i) = s.what { Some(i) } else { None });
        let keyboard = place.and_then(|p| self.screens[n].spot(slot, p)).is_some_and(|(s, _)| matches!(s.act, Act::Open(What::Menu(Menu::Keyboard))));
        // A visible level owns the entire pill, including its number and margins.
        // A panel that grew from it still handles its own sliders and lists.
        let ctx = self.screens[n].ctx;
        let pill = (island == Some(Island::Pill)).then(|| self.st.pill(ctx.monitor));
        let shortcut = matches!(island, Some(Island::Pill | Island::Status)) && !keyboard && win::held(VK_SHIFT);
        if pill == Some(Pill::Light) || shortcut || island == Some(Island::Brightness) {
            let target = if pill == Some(Pill::Light) { self.st.light_target().zip(self.st.light.map(|l| l.0)) } else { crate::views::quick::brightness(&self.st, ctx).map(|s| (s.monitor, s.level)) };
            if let Some((monitor, level)) = target {
                let now = Instant::now();
                let steps = self.steps.turn(turn.delta, turn.fine, now);
                if steps != 0 {
                    let v = (level + steps as f32 * 0.05).clamp(0., 1.);
                    if island != Some(Island::Brightness) && self.st.cfg.pill.visible && (self.st.cfg.pill.brightness || pill == Some(Pill::Light)) {
                        self.st.hush();
                        self.st.light = Some((v, now + LEVEL));
                        self.st.light_monitor = Some(monitor);
                        self.shown.level = None;
                        self.dirty |= topic::PILL;
                    }
                    self.slide_to(&Slide::Brightness(monitor), v);
                }
            }
            return;
        }
        if pill == Some(Pill::Volume) {
            return self.turn_volume(turn.delta);
        }
        if let Some(Act::Slide(s)) = over {
            if let Some(v) = self.stands(&s) {
                self.turned += turn.delta;
                let steps = self.turned / 60;
                if steps != 0 {
                    self.turned -= steps * 60;
                    self.slide_to(&s, (v + steps as f32 / 100.0).clamp(0.0, 1.0));
                }
                return;
            }
        }
        let act = place.filter(|_| matches!(slot, Slot::Bar(_))).and_then(|p| self.screens[n].spot(slot, p)).map(|(s, r)| (&s.act, r));
        match act {
            // The program may turn something itself while the pointer is on its icon.
            Some((Act::Tray(_), _)) => return,
            Some((act, from)) if self.st.cfg.bar.wheel != Wheel::Nothing => {
                if let Some((id, one)) = preview_owner(act) {
                    return self.wheel_over(id, one, self.screens[n].m.id, from, turn.delta);
                }
            }
            _ => {}
        }
        if island == Some(Island::Desktops) || island.is_some() && !keyboard && self.st.cfg.bar.scrolling == Scrolling::Desktops {
            // Down is on to the next one, as in a list.
            let steps = self.steps.turn(turn.delta, turn.fine, Instant::now());
            return self.next_desk(-steps as isize);
        }
        if matches!(island, Some(Island::Pill | Island::Status)) {
            let monitor = self.screens[n].m.id;
            if island == Some(Island::Pill) && self.st.cfg.pill.player_wheel && self.st.pill(monitor) == Pill::Media {
                if let Some(cmd) = self.st.turn_player(monitor, turn.delta, Instant::now()) {
                    self.shown.level = None;
                    let _ = self.to.audio.send(cmd);
                }
                return;
            }
            // Fine wheels send many small steps.
            if keyboard {
                self.turned += turn.delta;
                let steps = self.turned / 120;
                if steps != 0 {
                    self.turned -= steps * 120;
                    self.next_layout(-steps);
                }
                return;
            }
            return self.turn_volume(turn.delta);
        }
        let leaves = self.screens[n].surface(slot).filter(|s| s.page.out.leaves.zip(s.local(x, y)).is_some_and(|(r, (x, y))| r.contains(x, y)));
        if let Some(whole) = leaves.map(|s| s.what == What::Calendar || self.st.month) {
            self.turned += turn.delta;
            let steps = self.turned / 120;
            if steps != 0 {
                self.turned -= steps * 120;
                if let Some(y) = self.st.year.filter(|_| self.panel() == Some(&What::Calendar)) {
                    return self.act(Act::Year(y - steps), self.keyboard());
                }
                self.st.day = self.st.leaf(-steps as i64, whole);
                self.dirty |= topic::VIEW;
            }
            return;
        }
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let (what, at) = (s.what.clone(), s.local(x, y));
            s.page.scroll(cx, &what, at, turn)
        });
        self.hover = None;
        if matches!(self.grab, Grab::Start { .. }) {
            self.drag_pin(n, x, y);
        } else {
            self.point(n, Some((x, y)));
            self.point_clip();
        }
    }
    /// Keep partial touchpad steps separate from the volume and calendar controls.
    fn window_steps(&mut self, delta: i32) -> i32 {
        self.window_turn += delta;
        let steps = self.window_turn / 120;
        self.window_turn %= 120;
        steps
    }
    /// The wheel over an app of the bar.
    fn wheel_over(&mut self, id: String, one: Option<isize>, monitor: isize, from: Rect, delta: i32) {
        if self.st.cfg.bar.wheel == Wheel::Volume {
            if let Some(w) = volume_window(&self.st.windows_on(&id, monitor), one) {
                let steps = self.app_turn.steps(monitor, w.hwnd, delta);
                if steps == 0 {
                    return;
                }
                let level = self.shown.level.as_ref().filter(|v| audio::same_program(&v.exe, &w.exe) && v.monitor == monitor && v.from == from && v.until > Instant::now()).and_then(|v| v.level);
                self.shown.level = Some(crate::overlay::AppLevel { exe: w.exe.clone(), monitor, from, level, until: Instant::now() + LEVEL });
                let _ = self.to.audio.send(audio::Cmd::SessionStep(w.exe.clone(), steps));
            }
            return;
        }
        let steps = self.window_steps(delta);
        let all = self.windows_of(&id, monitor);
        if steps == 0 || all.is_empty() {
            return;
        }
        // A window takes a moment to come forward, and a touchpad does not wait for it.
        let last = self.flipped.map(|(h, t)| (h, t.elapsed().as_millis()));
        if last.is_some_and(|l| l.1 < 120) {
            return;
        }
        let now = last.filter(|l| l.1 < 600).map_or(self.st.active, |l| l.0);
        // A separate button can also be the only window of its app.
        let to = if all.len() == 1 {
            all[0]
        } else if let Some(h) = self.st.wheel_from(&id, monitor, steps, now) {
            h
        } else {
            return;
        };
        if to != now && !self.run.hands_off {
            self.park_settings();
            self.activate_choice(to);
            self.close(false);
            self.flipped = Some((to, Instant::now()));
        }
    }
    /// Where a slider stands, if the wheel may turn it.
    fn stands(&self, s: &Slide) -> Option<f32> {
        match s {
            Slide::Volume => Some(self.st.sound.volume),
            Slide::Brightness(m) | Slide::Display(m) => self.st.screens.iter().find(|x| x.monitor == *m).map(|x| x.level),
            Slide::App(exe) => self.st.sound.sessions.iter().find(|x| audio::same_program(&x.exe, exe)).map(|x| x.volume),
            _ => None,
        }
    }
    /// Scroll Start to the apps with a letter. `keys`: the keyboard goes along.
    pub fn go_to_letter(&mut self, monitor: isize, l: char, keys: bool) {
        let Some(n) = self.screens.iter().position(|s| s.m.id == monitor) else { return };
        let Some(y) = crate::views::start::letters(&self.st, self.screens[n].ctx).into_iter().find(|x| x.0 == l).map(|x| x.1) else { return };
        let is_start = |s: &Slot| self.screens[n].surface(*s).is_some_and(|s| s.what == What::Start);
        let Some(slot) = [Slot::Sheet, Slot::Pop, Slot::Bar(Island::Pill), Slot::Bar(Island::Apps)].into_iter().find(is_start) else { return };
        let first = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.jump(cx, &What::Start, y));
        if let (Some(Ok(Some(p))), true) = (first, keys) {
            self.focus_on(n, slot, p);
        }
    }
    fn turn_volume(&mut self, delta: i32) {
        self.turned += delta;
        let steps = self.turned / 60;
        if steps != 0 {
            self.turned -= steps * 60;
            self.volume(steps);
        }
    }
    /// Louder or quieter, and show how much.
    pub fn volume(&mut self, steps: i32) {
        let _ = self.to.audio.send(audio::Cmd::Step(steps));
        self.st.sound.volume = (self.st.sound.volume + steps as f32 / 100.0).clamp(0.0, 1.0);
        if steps > 0 {
            self.st.sound.muted = false;
        }
        self.volume_shown();
    }
    pub fn volume_shown(&mut self) {
        self.st.hush();
        self.st.volume_until = Some(Instant::now() + LEVEL);
        self.shown.level = None;
        self.dirty |= topic::SOUND | topic::PILL;
    }
    pub fn brightness_shown(&mut self, percent: u8) {
        self.st.hush();
        self.st.light = Some((percent as f32 / 100.0, Instant::now() + LEVEL));
        self.dirty |= topic::PILL;
    }

    // Text.

    /// The field that has the caret when nothing else does.
    fn home_field(&self) -> Option<Field> {
        if self.font_menu() {
            return Some(Field::Font);
        }
        match self.panel()? {
            What::Start if self.st.start_folder.is_some() => None,
            What::Start if self.st.edit_app.is_some() => Some(Field::AppName),
            What::Start => Some(Field::Search),
            What::Run => Some(Field::Run),
            What::Clips if self.st.qr.is_none() && !self.st.private_previews(self.st.monitor) => Some(self.st.clip_field()),
            What::Settings(_) => Some(Field::Find),
            _ => None,
        }
    }
    pub fn leave_start_hover(&mut self) {
        if let Some((input, before, _)) = self.start_hover.take() {
            if wins::foreground() == input && wins::exists(before) {
                wins::activate(before);
            }
        }
    }
    fn open_start_on_input(&mut self) {
        let Some((input, _, from)) = self.start_hover else { return };
        if let Some(n) = self.index(input).filter(|_| wins::foreground() == input && self.shown.menu.is_none() && self.shown.panel.is_none()) {
            self.open(What::Start, Some(self.screens[n].m.id), Some(from));
        } else {
            self.leave_start_hover();
        }
    }
    pub(crate) fn composing(&self) -> bool {
        self.st.field.and_then(|f| self.st.drafts.get(&f)).is_some_and(TextBox::composing)
    }
    fn cancel_ime(&mut self) {
        if let Some(f) = self.st.field {
            if let Some(t) = self.st.drafts.get_mut(&f) {
                if t.preedit.take().is_some() {
                    self.dirty |= topic::EDIT;
                }
            }
        }
        if let Some((n, _)) = self.front() {
            win::cancel_ime(self.screens[n].input);
        }
    }
    pub fn set_field(&mut self, f: Option<Field>) {
        if matches!(f, Some(Field::Search | Field::SectionName | Field::FolderName)) && self.st.edit_app.take().is_some() {
            self.st.drafts.remove(&Field::AppName);
            self.dirty |= topic::SEARCH;
        }
        if f == Some(Field::Search) && self.st.edit_section.take().is_some() {
            self.st.drafts.remove(&Field::SectionName);
            self.dirty |= topic::SEARCH;
        }
        if self.st.field == f {
            return;
        }
        self.cancel_ime();
        self.commit_field();
        self.st.field = f;
        if let Some(f) = f {
            self.st.drafts.entry(f).or_default();
        } else if let Some(h) = self.keyboard.take() {
            let _ = win::keyboard(h, false);
            self.make_room(h, None);
        }
        self.dirty |= topic::EDIT;
    }
    fn place_caret(&mut self, n: usize, slot: Slot, f: Field, x: f32, select: bool) {
        if self.composing() {
            self.cancel_ime();
        }
        let Some((left, size)) = self.screens[n].surface(slot).and_then(|s| s.page.edit(f).map(|(r, q)| (r.x + s.rect.x, q))) else { return };
        let sh = self.gfx.shared.clone();
        let masked = self.st.masked(f);
        let Some(t) = self.st.drafts.get_mut(&f) else { return };
        let shown = if masked { "•".repeat(t.len()) } else { t.text.clone() };
        t.place(sh.char_at(&shown, size, 400, x - left), select);
        self.dirty |= topic::EDIT;
    }
    /// Typing into a field; `true` when it changed the text.
    fn edit_key(&mut self, f: Field, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let host = self.link_host();
        let t = self.st.drafts.entry(f).or_default();
        let before = t.text.clone();
        match k {
            VK_LEFT => t.go(if ctrl { Move::WordLeft } else { Move::Left }, shift),
            VK_RIGHT => t.go(if ctrl { Move::WordRight } else { Move::Right }, shift),
            VK_HOME => t.go(Move::Start, shift),
            VK_END => t.go(Move::End, shift),
            VK_BACK => t.delete(if ctrl { Move::WordLeft } else { Move::Left }),
            VK_DELETE => t.delete(if ctrl { Move::WordRight } else { Move::Right }),
            VK_A if ctrl => t.select_all(),
            VK_C | VK_X | VK_INSERT if ctrl => {
                let s = t.selected();
                // A password is never copied out.
                if !s.is_empty() && f != Field::WifiPassword {
                    clipboard::write(host, &clipboard::Clip::Text(s));
                    if k == VK_X {
                        t.insert("");
                    }
                }
            }
            VK_V if ctrl => {
                if let Some(s) = clipboard::read_text(host) {
                    t.insert(&s);
                }
            }
            _ => return false,
        }
        self.dirty |= topic::EDIT;
        self.st.drafts[&f].text != before
    }
    pub fn ime(&mut self, ime: win::Ime) {
        if self.shown.menu.is_some() && !self.font_menu() {
            return;
        }
        if matches!(&ime, win::Ime::Preedit(text, _) | win::Ime::Commit(text) if !text.is_empty()) {
            self.open_start_on_input();
        }
        if self.st.field.is_none() {
            self.set_field(self.home_field());
        }
        let Some(f) = self.st.field else { return };
        self.show_focus(None);
        match ime {
            win::Ime::Preedit(s, cursor) => {
                self.st.drafts.entry(f).or_default().set_preedit(&s, cursor);
                self.dirty |= topic::EDIT;
            }
            win::Ime::Commit(s) => {
                let changed = !s.is_empty();
                self.st.drafts.entry(f).or_default().commit_preedit(&s);
                self.dirty |= topic::EDIT;
                if changed {
                    self.edited(f);
                }
            }
            win::Ime::End => {
                if let Some(t) = self.st.drafts.get_mut(&f) {
                    if t.preedit.take().is_some() {
                        self.dirty |= topic::EDIT;
                    }
                }
            }
        }
    }
    pub fn typed(&mut self, c: char) {
        if self.key_used || c.is_control() || win::held(VK_CONTROL) && !win::held(VK_MENU) {
            return;
        }
        if !c.is_whitespace() {
            self.open_start_on_input();
        }
        if let Some(m) = self.shown.menu.as_ref().filter(|m| m.what != What::Menu(Menu::Fonts)) {
            let (letters, monitor) = (m.what == What::Menu(Menu::Letters), m.monitor);
            let l = if letters { smooth_core::applist::heading(c.encode_utf8(&mut [0; 4])) } else { c.to_uppercase().next().unwrap_or(c) };
            if letters && self.screen(monitor).is_some_and(|s| crate::views::start::letters(&self.st, s.ctx).iter().any(|x| x.0 == l)) {
                self.close_menu();
                self.go_to_letter(monitor, l, true);
            } else if !letters {
                self.menu_letter(l);
            }
            return;
        }
        if self.st.field.is_none() {
            self.set_field(self.home_field());
        }
        let Some(f) = self.st.field else { return };
        self.show_focus(None);
        self.st.drafts.entry(f).or_default().insert(c.encode_utf8(&mut [0; 4]));
        self.dirty |= topic::EDIT;
        self.edited(f);
    }
    /// The text of a field is different now.
    pub fn edited(&mut self, f: Field) {
        match f {
            Field::PresetName | Field::PresetVolume => self.st.preset_error = None,
            Field::Run => self.st.run_history.reset(),
            Field::Search => {
                (self.st.results, self.st.selected) = (crate::search::results(&self.st, self.st.draft(f)), 0);
                self.reveal = true;
                let delay = if smooth_platform::files::address(self.st.draft(f)).is_some() { 0 } else { 120 };
                self.later(Tick::Files, delay);
                self.dirty |= topic::SEARCH;
            }
            Field::Town => self.later(Tick::Towns, 350),
            Field::Filter => self.filter_switcher(),
            Field::Clips => self.first_clip(),
            Field::Emoji => {
                self.st.emoji.group = 0;
                self.first_clip();
            }
            _ => {}
        }
    }

    /// Only reach a search field on the front surface. In particular, don't
    /// cancel an in-place rename or reach through a menu or privacy cover.
    fn focus_search(&mut self) {
        let Some(field @ (Field::Search | Field::Find | Field::Font | Field::Clips | Field::Emoji)) = self.home_field() else { return };
        if self.st.edit_section.is_some() || self.st.naming.is_some() || self.st.edit_app.is_some() {
            return;
        }
        let Some((n, slot)) = self.front() else { return };
        if !self.screens[n].surface(slot).is_some_and(|s| s.page.edit(field).is_some()) {
            return;
        }
        self.show_focus(None);
        self.set_field(Some(field));
        self.st.drafts.entry(field).or_default().select_all();
        self.dirty |= topic::EDIT;
        self.key_used = true;
    }

    // The keyboard.

    fn key_down(&mut self, k: u16, repeat: bool) {
        let k = VIRTUAL_KEY(k);
        self.key_used = false;
        if matches!(self.grab, Grab::Start { .. }) {
            self.key_used = true;
            if k == VK_ESCAPE {
                win::capture(None);
                self.let_go();
            }
            return;
        }
        if self.composing() {
            return;
        }
        let (ctrl, shift) = (win::held(VK_CONTROL), win::held(VK_SHIFT));
        if self.start_hover.is_some() {
            if k == VK_ESCAPE {
                self.leave_start_hover();
                return;
            }
            if ctrl && k == VK_V && !win::held(VK_MENU) {
                self.open_start_on_input();
            }
        }
        if self.shown.panel.is_none() && self.shown.menu.is_none() {
            return;
        }
        let menu = self.shown.menu.is_some();
        if !menu && self.switch_button && self.panel() == Some(&What::Switcher) {
            // The button never arms the low-level Alt hook. An actual Alt+Tab
            // chord, if enabled, still owns its own events and release.
            if !keys::SWITCHING.load(Relaxed) && !win::held(VK_MENU) && !win::held(VK_LWIN) && !win::held(VK_RWIN) {
                self.key_used = true;
                self.switch_cursor = Some(self.pointer());
                self.st.pointed = None;
                if k == VK_TAB && !ctrl {
                    self.choose(if shift { -1 } else { 1 });
                } else if k == VK_DELETE || ctrl && k == VK_W {
                    if !repeat && !self.run.hands_off {
                        self.switch_key(VK_DELETE);
                    }
                } else if !ctrl {
                    self.switch_key(k);
                }
            }
            return;
        }
        let system = self.shown.menu.as_ref().is_some_and(|m| m.what == What::Menu(Menu::System));
        if system {
            self.cancel(Tick::PowerMenu);
        }
        let power = self.shown.flyout.as_ref().or(self.shown.menu.as_ref()).filter(|p| p.what == What::Menu(Menu::PowerKeys));
        let modified = (system || power.is_some()) && (ctrl || shift || win::held(VK_MENU) || win::held(VK_LWIN) || win::held(VK_RWIN));
        if let Some(p) = power {
            let Some((ctx, input)) = self.screen(p.monitor).map(|s| (s.ctx, s.input)) else { return };
            if let Some(session) = crate::views::menu::power_key(&self.st, ctx, &p.what, k.0, repeat, modified) {
                self.key_used = true;
                if wins::foreground() == input && !self.run.hands_off {
                    let slot = if self.shown.flyout.is_some() { Slot::Flyout } else { Slot::Menu };
                    self.act(Act::Session(session), At { monitor: p.monitor, slot, ..self.keyboard() });
                }
                return;
            }
            if repeat && (VK_A.0..=VK_Z.0).contains(&k.0) {
                self.key_used = true;
                return;
            }
        }
        if system && system_access(self.shown.flyout.as_ref().map(|p| &p.what), repeat, modified) && self.system_key(k.0) {
            // Do not send the matching character into a newly opened search field.
            self.key_used = true;
            return;
        }
        let fonts = self.font_menu();
        let letters = self.shown.menu.as_ref().is_some_and(|m| m.what == What::Menu(Menu::Letters));
        if ctrl && k == VK_F && !shift && !win::held(VK_MENU) && !win::held(VK_LWIN) && !win::held(VK_RWIN) && (!menu || fonts) {
            return self.focus_search();
        }
        if let Some(y) = self.st.year.filter(|_| !menu && self.panel() == Some(&What::Calendar)) {
            match k {
                VK_ESCAPE => return self.act(Act::Day(self.st.day), self.keyboard()),
                VK_PRIOR => return self.act(Act::Year(y - 1), self.keyboard()),
                VK_NEXT => return self.act(Act::Year(y + 1), self.keyboard()),
                _ => {}
            }
        }
        let searching = self.panel() == Some(&What::Start) && self.st.edit_app.is_none() && !self.st.draft(Field::Search).trim().is_empty();
        if matches!(k, VK_UP | VK_DOWN) && !menu && !searching && !ctrl && !shift && self.panel() == Some(&What::Start) && self.st.field == Some(Field::Search) && self.st.start_folder.is_none() {
            if let Some((n, slot)) = self.front() {
                if let Some(s) = self.screens[n].surface(slot).filter(|s| s.what == What::Start) {
                    let current = self.focus.map(|f| f.2);
                    if let Some(p) = start_wrap(&s.page.out.spots, current, k) {
                        self.focus_on(n, slot, p);
                        return;
                    }
                }
            }
        }
        match k {
            VK_ESCAPE if !menu && self.st.more_preview.is_some() => {
                self.close_more_preview();
                return;
            }
            VK_PRIOR | VK_NEXT | VK_HOME | VK_END if !menu && !ctrl && !shift && self.panel() == Some(&What::Widget(Island::Wallpaper)) => {
                if let Some(to) = self.st.gallery.as_ref().and_then(|g| preview_destination(k, self.st.wall_page, g.pages())) {
                    self.wall_page(to);
                }
            }
            VK_PRIOR | VK_NEXT | VK_HOME | VK_END | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN if !menu && !self.soft && !ctrl && !shift && self.st.field.is_none() && self.preview_key(k) => return,
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN if ctrl && !menu && self.move_tile(k) => return,
            VK_ESCAPE if fonts && !self.st.draft(Field::Font).is_empty() => {
                self.show_focus(None);
                self.st.drafts.insert(Field::Font, TextBox::default());
                self.dirty |= topic::EDIT;
                return;
            }
            VK_ESCAPE | VK_LEFT if self.shown.flyout.is_some() => {
                self.close_flyout();
                if let Some((n, Slot::Menu)) = self.front() {
                    let parent = self.screens[n].surface(Slot::Menu).and_then(|s| s.page.out.spots.iter().position(|s| crate::views::menu::is_power_row(&s.act)));
                    if let Some(i) = parent {
                        self.focus_on(n, Slot::Menu, Place::Chrome(i));
                    }
                }
                return;
            }
            VK_RIGHT if system => {
                if let Some((win, Slot::Menu, p)) = self.focus {
                    if let Some((n, row)) = self.power_row(win, p) {
                        if !self.expand_power(n, row, Menu::Power) {
                            self.press_focus(false);
                        }
                    }
                }
                return;
            }
            VK_ESCAPE if menu => return self.leave_menu(),
            VK_ESCAPE if self.st.naming.take().is_some() => {
                self.st.drafts.remove(&Field::FolderName);
                return self.set_field(None);
            }
            VK_ESCAPE if self.st.edit_app.is_some() => return self.act(Act::CancelAppName, self.keyboard()),
            VK_ESCAPE if self.st.edit_section.is_some() => return self.act(Act::CancelSection, self.keyboard()),
            VK_ESCAPE if self.st.preset_draft.is_some() || self.st.remove_preset.is_some() => return self.act(Act::CancelPreset, self.keyboard()),
            VK_RETURN if fonts && self.focus.is_none() => {
                if let Some(act) = crate::views::menu::first_font(&self.st) {
                    self.close_menu();
                    self.act(act, self.keyboard());
                }
                return;
            }
            VK_BACK | VK_DELETE | VK_V | VK_A | VK_X if fonts && (ctrl || k == VK_BACK || k == VK_DELETE) => {
                self.show_focus(None);
                if self.edit_key(Field::Font, k, ctrl, shift) {
                    self.edited(Field::Font);
                }
                return;
            }
            VK_ESCAPE if self.st.start_folder.is_some() => {
                if self.st.field == Some(Field::FolderName) {
                    self.st.drafts.remove(&Field::FolderName);
                    return self.set_field(None);
                }
                return self.show_folder(None);
            }
            VK_ESCAPE if self.st.qr.is_some() && !self.st.private_previews(self.st.monitor) => return self.qr_back(),
            VK_ESCAPE if !self.st.picks.is_empty() => return self.act(Act::ClearPicks, self.keyboard()),
            VK_ESCAPE if self.st.peek && self.panel() == Some(&What::Clips) && !self.st.private_previews(self.st.monitor) => return self.peek(),
            VK_ESCAPE if matches!(self.panel(), Some(What::Home | What::Widget(Island::Todos))) && self.st.todo_detail().is_some() => {
                let action = if self.st.editing_todo() { Act::EditTodo(false) } else { Act::ReadTodo(None) };
                return self.act(action, self.keyboard());
            }
            VK_ESCAPE if matches!(self.panel(), Some(What::Home | What::Widget(Island::Notifications))) && self.st.reading().is_some() && !self.st.private_previews(self.st.monitor) => {
                self.st.reading_id = None;
                self.dirty |= topic::NOTES;
                return;
            }
            VK_ESCAPE => {
                match self.st.field {
                    Some(f) if !self.st.draft(f).is_empty() && matches!(f, Field::Search | Field::Filter | Field::Clips | Field::Emoji | Field::Find) => {
                        self.st.drafts.insert(f, TextBox::default());
                        self.dirty |= topic::EDIT;
                        self.edited(f);
                    }
                    Some(Field::WifiPassword) => {
                        self.set_field(None);
                        self.forget_password();
                        self.dirty |= topic::VIEW;
                    }
                    _ => self.close(true),
                }
                return;
            }
            _ if self.clips_key(k, ctrl, repeat) => return,
            VK_TAB => return self.step(if shift { -1 } else { 1 }),
            VK_DELETE if !menu && self.st.field == Some(Field::Run) && self.focus.is_none() && shift && !ctrl && self.st.run_history.recalled(self.st.draft(Field::Run)) => {
                if !repeat {
                    self.act(Act::ForgetRun, self.keyboard());
                }
                return;
            }
            VK_RETURN if !menu && self.st.field == Some(Field::Run) && self.focus.is_none() && ctrl && shift => {
                if !repeat && !win::held(VK_MENU) && !win::held(VK_LWIN) && !win::held(VK_RWIN) {
                    self.submit_run(true);
                }
                return;
            }
            VK_C if searching && !menu && self.focus.is_none() && ctrl && shift && !win::held(VK_MENU) => {
                if let Some(IconRef::File(path)) = self.st.results.get(self.st.selected).map(|h| &h.icon) {
                    if !repeat {
                        self.act(Act::Copy(path.clone()), self.keyboard());
                    }
                    return;
                }
            }
            VK_UP | VK_DOWN if !menu && self.st.field == Some(Field::Run) && self.focus.is_none() && !ctrl && !shift => return self.recall_run(k == VK_DOWN),
            VK_LEFT | VK_RIGHT if searching && !menu && !ctrl && !shift && self.search_side(k == VK_RIGHT) => return,
            VK_DOWN | VK_RETURN if !menu && !ctrl && !shift && self.focus.is_none() && self.st.field == Some(Field::Find) && !self.st.draft(Field::Find).trim().is_empty() => {
                // Focus a group link, never invoke the first matching setting.
                self.key_used = true;
                let Some((n, slot)) = self.front() else { return };
                let Some(s) = self.screens[n].surface(slot) else { return };
                if let Some(p) = s.page.order().into_iter().find(|p| s.page.spot(*p).is_some_and(|s| matches!(s.act, Act::OpenSettingsGroup(..)))) {
                    self.focus_on(n, slot, p);
                }
                return;
            }
            // The letters stand in rows, other menus are one column.
            VK_UP | VK_DOWN if fonts => return self.step_menu(k, true),
            VK_HOME | VK_END | VK_PRIOR | VK_NEXT if menu && !letters && !ctrl && !shift && (!fonts || self.focus.is_some() || matches!(k, VK_PRIOR | VK_NEXT)) => return self.step_menu(k, fonts),
            VK_UP | VK_DOWN if menu && !letters => return self.step(if k == VK_UP { -1 } else { 1 }),
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT if searching && !menu && self.focus.is_none() => {
                let page = self
                    .front()
                    .and_then(|(n, slot)| self.screens[n].surface(slot))
                    .filter(|s| s.what == What::Start)
                    .and_then(|s| s.page.out.body)
                    .map_or(crate::views::start::ROWS, |(r, _)| crate::views::start::page_rows(r.h));
                if let Some(index) = search_step(self.st.results.len(), self.st.selected, k, page) {
                    self.st.selected = index;
                    self.reveal = true;
                    self.dirty |= topic::SEARCH;
                }
                return;
            }
            VK_RETURN if system && self.focus.is_none() => return,
            VK_RETURN if self.focus.is_none() => {
                if searching {
                    let hit = self.st.results.get(self.st.selected).cloned();
                    if let Some(h) = hit {
                        self.chose(&h);
                        let admin = h.more.iter().find(|m| ctrl && matches!(m.2, Act::Admin(_))).map(|m| m.2.clone());
                        self.act(admin.unwrap_or(h.act), self.keyboard());
                    }
                } else if let Some(f) = self.st.field {
                    self.submit(f);
                } else if let Some(What::Welcome(n)) = self.panel() {
                    let next = if *n < 2 { Act::Open(What::Welcome(n + 1)) } else { Act::Close };
                    self.act(next, self.keyboard());
                }
                return;
            }
            VK_RETURN | VK_SPACE if self.focus.is_some() => {
                self.key_used = true;
                return self.press_focus(false);
            }
            VK_APPS | VK_F10 if (k == VK_APPS || shift) && !menu => return self.press_focus(true),
            _ => {}
        }
        if let (Some(f), None) = (self.st.field, self.focus) {
            if self.edit_key(f, k, ctrl, shift) {
                self.edited(f);
            }
            if !matches!(k, VK_UP | VK_DOWN) {
                return;
            }
        }
        match k {
            VK_LEFT | VK_RIGHT if self.nudge(k) => {}
            VK_HOME | VK_END if !menu && !ctrl && !shift && matches!(self.panel(), Some(What::Settings(_))) => {
                self.nudge(k);
            }
            VK_LEFT => self.go(-1.0, 0.0),
            VK_RIGHT => self.go(1.0, 0.0),
            VK_UP => self.go(0.0, -1.0),
            VK_DOWN => self.go(0.0, 1.0),
            _ => {}
        }
    }
    /// Ctrl and an arrow move the pin that has the focus.
    fn move_tile(&mut self, k: VIRTUAL_KEY) -> bool {
        let Some((w, slot, p)) = self.focus else { return false };
        let Some(n) = self.index(w) else { return false };
        let Some(Act::StartTile(tile)) = self.screens[n].spot(slot, p).map(|s| s.0.act.clone()) else { return false };
        let folder = self.st.start_folder;
        let row = crate::views::start::cols(&self.st, self.screens[n].ctx, folder.is_some()) as isize;
        let by = match k {
            VK_LEFT => -1,
            VK_RIGHT => 1,
            VK_UP => -row,
            _ => row,
        };
        self.arrange(|p| {
            if folder.is_none() && matches!(k, VK_UP | VK_DOWN) {
                p.shift_row(&tile, row as usize, k == VK_DOWN);
            } else {
                p.shift(folder, &tile, by);
            }
        });
        // The pins come first in the list, so the focus goes with it.
        let at = self.st.start_pins().tiles(folder).and_then(|t| t.iter().position(|t| *t == tile));
        self.focus = at.map(|i| (w, slot, Place::Body(i)));
        true
    }
    /// From the search field to the buttons of the selected result, and back. `false`: the arrow belongs to the text.
    fn search_side(&mut self, right: bool) -> bool {
        let Some((n, slot)) = self.front() else { return false };
        let Some(s) = self.screens[n].surface(slot) else { return false };
        let order = s.page.order();
        let open = order.iter().position(|p| s.page.spot(*p).is_some_and(|spot| opens_result(&spot.act, spot.role, self.st.selected)));
        let Some(open) = open else { return false };
        let focus = self.focus.filter(|f| f.1 == slot).and_then(|f| order.iter().position(|p| *p == f.2));
        if right {
            if focus.is_none() && !self.st.drafts.get(&Field::Search).is_some_and(at_end) {
                return false;
            }
            if focus.is_none_or(|i| i < open) {
                self.focus_on(n, slot, order[open]);
            }
        } else if focus.is_some_and(|i| i >= open) {
            self.show_focus(None);
            self.set_field(Some(Field::Search));
        } else {
            return false;
        }
        true
    }
    /// An action started from the keyboard happens on the open panel.
    pub fn keyboard(&self) -> At {
        let monitor = self.shown.panel.as_ref().map_or(self.st.monitor, |p| p.monitor);
        let r = self.screens.iter().find(|s| s.m.id == monitor).map(|s| s.anchor(&self.st)).unwrap_or_default();
        At { monitor, slot: Slot::Pop, from: r, x: r.cx(), y: r.y }
    }
    /// The surface that has the keyboard.
    pub fn front(&self) -> Option<(usize, Slot)> {
        let p = self.shown.menu.as_ref().or(self.shown.panel.as_ref())?;
        let n = self.screens.iter().position(|s| s.m.id == p.monitor)?;
        if self.shown.flyout.is_some() && self.screens[n].surface(Slot::Flyout).is_some() {
            return Some((n, Slot::Flyout));
        }
        if matches!(p.what, What::Settings(_)) {
            return Some((n, Slot::Settings));
        }
        let slot = [Slot::Menu, Slot::Sheet, Slot::Pop].into_iter().find(|s| self.screens[n].surface(*s).is_some());
        Some((n, slot.or_else(|| crate::overlay::grows_from(&self.st, &p.what, p.monitor).map(Slot::Bar))?))
    }
    /// Stay in font results; Tab also reaches the header buttons.
    fn step_menu(&mut self, key: VIRTUAL_KEY, fonts: bool) {
        let Some((n, slot @ (Slot::Menu | Slot::Flyout))) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let mut rows = s.page.order();
        if fonts {
            rows.retain(|p| matches!(p, Place::Body(_)));
        }
        let current = self.focus.filter(|f| f.1 == slot).and_then(|(_, _, p)| rows.iter().position(|row| *row == p));
        let page = s.page.out.body.map_or(rows.len(), |(r, _)| (r.h / crate::views::menu::ROW).floor().max(1.) as usize);
        let at = current.unwrap_or_else(|| if key == VK_DOWN { rows.len().saturating_sub(1) } else { 0 });
        if let Some(index) = search_step(rows.len(), at, key, page) {
            self.focus_on(n, slot, rows[index]);
        }
    }
    /// Move the focus along the reading order.
    fn step(&mut self, by: isize) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all = s.page.order();
        if all.is_empty() {
            return;
        }
        let now = self.focus.filter(|f| f.1 == slot).and_then(|f| all.iter().position(|p| *p == f.2));
        let next = match now {
            Some(i) => (i as isize + by).rem_euclid(all.len() as isize) as usize,
            None if by < 0 => all.len() - 1,
            // From a field to what comes after it.
            None => {
                let field = self.st.field.and_then(|f| all.iter().position(|p| matches!(s.page.spot(*p).map(|s| &s.act), Some(Act::Field(g)) if *g == f)));
                field.map_or(0, |i| (i + 1) % all.len())
            }
        };
        self.focus_on(n, slot, all[next]);
    }
    /// Move the focus to the nearest place in a direction.
    fn go(&mut self, dx: f32, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all: Vec<(Place, Rect)> = s.page.order().into_iter().filter_map(|p| Some((p, s.page.place(p)?))).collect();
        let here = match self.focus.filter(|f| f.1 == slot).and_then(|f| s.page.place(f.2)) {
            Some(r) => r,
            None => match self.st.field.and_then(|f| s.page.edit(f)) {
                Some((r, _)) => r,
                None => return self.step(1),
            },
        };
        let best = all
            .into_iter()
            .filter_map(|(p, r)| {
                let (ox, oy) = (r.cx() - here.cx(), r.cy() - here.cy());
                let (along, across) = if dx != 0.0 { (ox * dx, (oy.abs() - (r.h + here.h) / 2.0).max(0.0)) } else { (oy * dy, (ox.abs() - (r.w + here.w) / 2.0).max(0.0)) };
                let edge = if dx != 0.0 { along - (r.w + here.w) / 2.0 } else { along - (r.h + here.h) / 2.0 };
                (edge > -4.0 && along > 1.0).then(|| (p, edge.max(0.0) + across * 3.0 + if dx != 0.0 { oy.abs() } else { ox.abs() } * 0.2))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((p, _)) = best {
            self.focus_on(n, slot, p);
        }
    }
    /// Invoke the actual rendered row. Optional system tools may be missing.
    fn system_key(&mut self, key: u16) -> bool {
        let Some((n, Slot::Menu | Slot::Flyout)) = self.front() else { return false };
        let Some(menu) = self.screens[n].surface(Slot::Menu).filter(|s| s.what == What::Menu(Menu::System)) else { return false };
        let Some(i) = menu.page.out.spots.iter().position(|s| s.access_key.is_some_and(|k| k as u16 == key)) else { return false };
        self.close_flyout();
        let place = Place::Chrome(i);
        if let Some((_, row)) = self.power_row(self.screens[n].input, place) {
            if !self.expand_power(n, row, Menu::PowerKeys) {
                self.open_menu(What::Menu(Menu::PowerKeys), self.screens[n].m.id, row.x, row.bottom());
            }
            return true;
        }
        self.focus_on(n, Slot::Menu, place);
        self.press_focus(false);
        true
    }
    /// To the next entry of the menu that begins with a letter.
    fn menu_letter(&mut self, l: char) {
        let Some((n, slot @ (Slot::Menu | Slot::Flyout))) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let order = s.page.order();
        let from = self.focus.filter(|f| f.1 == slot).and_then(|f| order.iter().position(|p| *p == f.2)).map_or(0, |i| i + 1);
        let begins = |p: &&Place| s.page.spot(**p).is_some_and(|s| s.label.chars().next().is_some_and(|c| c.to_uppercase().next() == Some(l)));
        if let Some(p) = order[from..].iter().chain(&order[..from]).find(begins).copied() {
            self.focus_on(n, slot, p);
        }
    }
    fn focus_on(&mut self, n: usize, slot: Slot, p: Place) {
        let act = self.screens[n].spot(slot, p).map(|s| s.0.act.clone());
        if let Some(Act::Field(f)) = act {
            // A field shows its own caret.
            self.show_focus(None);
            self.set_field(Some(f));
            return;
        }
        if self.st.field.is_some() && self.st.field != self.home_field() {
            self.set_field(None);
        }
        self.show_focus(Some((self.screens[n].input, slot, p)));
    }
    pub fn desktop_buttons(&mut self) {
        for screen in &mut self.screens {
            let over = |win, slot| win == screen.input && slot == Slot::Bar(Island::ShowDesktop);
            let pointed = self.hover.is_some_and(|(w, s, _)| over(w, s))
                || self.focus.is_some_and(|(w, s, _)| over(w, s))
                || self.shown.held.is_some_and(|(m, i, _)| m == screen.m.id && i == Island::ShowDesktop);
            screen.desktop_button(self.st.cfg.bar.show_desktop_icon(pointed), self.motion);
        }
    }
    pub fn show_focus(&mut self, f: Option<(isize, Slot, Place)>) {
        if f.is_none() && self.focus.is_none() {
            return;
        }
        if let Some((w, slot, _)) = self.focus.filter(|o| f.is_none_or(|n| (n.0, n.1) != (o.0, o.1))) {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), None));
            }
        }
        self.focus = f;
        if self.st.cfg.bar.desktop_on_hover {
            self.desktop_buttons();
        }
        if let Some((w, slot, p)) = f {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), Some(p)));
                self.focus_name = self.screens[n].spot(slot, p).map(|s| s.0.label.clone()).unwrap_or_default();
            }
        }
        crate::uia::focused(self);
    }
    fn press_focus(&mut self, menu: bool) {
        let Some((w, slot, p)) = self.focus else { return };
        let Some(n) = self.index(w) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, p).map(|(s, r)| (s.clone(), r)) else { return };
        // Shift+F10 opens the normal menu, never the Shift+right click action (End task).
        let act = if menu { s.alt } else { s.act };
        if let Act::Letter(l) = act {
            self.close_menu();
            return self.go_to_letter(self.screens[n].m.id, l, true);
        }
        let (x, y) = if matches!(act, Act::Tray(_) | Act::TrayMenu(_) | Act::AppTrayMenu(..) | Act::ProgramTray(..)) { r.center_point() } else { (r.x, r.bottom()) };
        self.act(act, At { monitor: self.screens[n].m.id, slot, from: r, x, y });
    }
    /// Arrow keys on a slider change it.
    fn nudge(&mut self, key: VIRTUAL_KEY) -> bool {
        let Some((w, slot, p)) = self.focus else { return false };
        let Some(n) = self.index(w) else { return false };
        let Some((Act::Slide(s), v)) = self.screens[n].spot(slot, p).map(|(s, _)| (s.act.clone(), s.value)) else { return false };
        self.slide_to(&s, slider_key(&s, v, key));
        self.slide_end(&s);
        true
    }
    fn preview_control(&self, w: isize, slot: Slot, p: Place) -> Option<PreviewControl> {
        if !matches!(slot, Slot::Pop | Slot::Sheet) {
            return None;
        }
        let s = self.screens[self.index(w)?].surface(slot)?;
        if !matches!(s.what, What::Windows(_)) {
            return None;
        }
        preview_control(&s.page.spot(p)?.act)
    }
    pub(crate) fn preview_controls(&self) -> PreviewControls {
        // A neighbouring icon can slide into the same spot while the pointer is still.
        let app = self.hover.and_then(|(w, slot, p)| {
            if slot != Slot::Bar(Island::Apps) && !self.more_button(slot, self.screens[self.index(w)?].m.id) {
                return None;
            }
            preview_owner(&self.screens[self.index(w)?].spot(slot, p?)?.0.act)
        });
        PreviewControls { app, hover: self.hover.and_then(|(w, slot, p)| self.preview_control(w, slot, p?)), focus: self.focus.and_then(|(w, slot, p)| self.preview_control(w, slot, p)) }
    }
    /// After repainting: places have new numbers or are gone, and pages may be new.
    pub(crate) fn check_focus(&mut self, before: PreviewControls) {
        // An in-place repaint can put a different window (even with the same title) at this index.
        let after = self.preview_controls();
        if let (Some(target), Some((w, slot, _))) = (before.focus.filter(|c| Some(*c) != after.focus), self.focus) {
            let place = self.index(w).and_then(|n| {
                let s = self.screens[n].surface(slot).filter(|s| matches!(s.what, What::Windows(_)))?;
                preview_place(s.page.out.spots.iter().map(|spot| &spot.act), target)
            });
            self.show_focus(place.map(|p| (w, slot, p)));
        }
        // A list changed under its chrome: a place kept by number would be another control.
        let swapped: Vec<(isize, Slot)> = self.screens.iter_mut().flat_map(|s| s.swapped().into_iter().map(move |slot| (s.input, slot))).collect();
        if let Some((w, slot, p)) = self.focus.filter(|f| swapped.contains(&(f.0, f.1))) {
            // The tab that was pressed is still there, and the keyboard goes on from it.
            let name = self.index(w).and_then(|n| self.screens[n].spot(slot, p)).map(|s| s.0.label.as_str());
            if name != Some(self.focus_name.as_str()) {
                self.show_focus(None);
            }
        }
        if self.hover.is_some_and(|h| swapped.contains(&(h.0, h.1))) {
            self.hover = None;
        }
        if self.panel() == Some(&What::Switcher) && self.switch_cursor.is_none() {
            // Once a window has closed, there is another one at the same place.
            let over = self.hover.and_then(|(w, s, p)| window_of(&self.screens[self.index(w)?].spot(s, p?)?.0.act));
            if over != self.st.pointed {
                self.hover = None;
            }
        }
        let target = self.focus_preview.take();
        if let Some(h) = target.filter(|_| !self.soft && self.shown.window_preview(&self.st).is_some()) {
            if let Some((n, slot @ (Slot::Pop | Slot::Sheet))) = self.front() {
                self.focus_card(n, slot, h);
            }
        } else if std::mem::take(&mut self.focus_tray) && matches!(self.panel(), Some(What::Quick(Quick::Main) | What::Widget(Island::Tray))) && self.shown.menu.is_none() {
            if let Some((n, slot)) = self.front() {
                let p = self.screens[n].surface(slot).and_then(|s| first_tray(s.page.order().into_iter().filter_map(|p| Some((p, &s.page.spot(p)?.act)))));
                if let Some(p) = p {
                    self.focus_on(n, slot, p);
                }
            }
        } else if let Some((w, slot, p)) = self.focus {
            let there = self.index(w).is_some_and(|n| self.screens[n].spot(slot, p).is_some());
            self.show_focus(there.then_some((w, slot, p)));
        }
        if let (Some((w, x, y)), Grab::None) = (self.pointer, &self.grab) {
            if let Some(n) = self.index(w) {
                let over = self.hover;
                let hit = self.screens[n].hit(&self.st, x, y).map(|(s, p)| (w, s, p));
                let tray = hit.and_then(|(_, slot, place)| match self.screens[n].spot(slot, place?)?.0.act {
                    Act::Tray(i) => self.st.tray.get(i),
                    _ => None,
                });
                if hit == over && (before.hover != after.hover || before.app != after.app || self.tray_hover.changed(tray)) {
                    self.hover = None;
                    self.point(n, Some((x, y)));
                } else if hit == over {
                    if let Some((_, slot, place)) = over {
                        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
                        // A pinned app may gain its first window, or a menu may
                        // close, without the pointer ever leaving this button.
                        if self.deferred_preview && !self.dropping {
                            let screen = &self.screens[n];
                            let act = place.and_then(|p| screen.spot(slot, p)).map(|(s, _)| &s.act);
                            let allowed = self.allows_preview() || self.more_button(slot, screen.m.id) && self.shown.menu.is_none();
                            if let Some(act) = act.filter(|act| preview_ready(&self.st, screen.m.id, act, allowed)) {
                                self.previews(hit, Some((act.clone(), None)));
                            }
                        }
                    }
                } else {
                    self.point(n, Some((x, y)));
                }
            }
        }
        if self.st.field.is_some() {
            if let Some((n, slot)) = self.front() {
                let s = &self.screens[n];
                if let Some(r) = s.surface(slot).and_then(|f| Some(f.page.caret()?.offset(f.rect.x, f.rect.y))) {
                    let r = crate::surface::px(r, s.scale);
                    win::caret(s.input, r.x as i32 - s.input_bounds.0, r.y as i32 - s.input_bounds.1, r.h as i32);
                }
            }
        }
    }

    // Keys pressed anywhere, from the hook.

    pub fn key(&mut self, k: keys::Key) {
        use keys::Key;
        // After pointing, a keyboard choice still wins until the next real
        // pointer movement, even if filtering puts a new card under the cursor.
        if matches!(k, Key::Switch(_) | Key::SwitchApp(_) | Key::SwitchKey(_)) && self.panel() == Some(&What::Switcher) {
            self.switch_cursor = Some(self.pointer());
            self.st.pointed = None;
        }
        let toggle = |a: &mut App, w: What, any: bool| {
            let here = a.here();
            let open = a.shown.panel.as_ref().filter(|_| !a.soft).map(|p| (&p.what, p.monitor));
            match answer(open, &w, here, any) {
                Answer::Close => a.close(true),
                Answer::Open => a.open(w, Some(here), None),
                Answer::Move => {
                    // The keyboard goes back to the same window as before.
                    let before = a.before;
                    a.close(false);
                    a.before = before;
                    a.open(w, Some(here), None)
                }
            }
        };
        match k {
            Key::Language => self.check_keyboard(true),
            Key::Win => toggle(self, What::Start, true),
            Key::System => {
                let here = self.here();
                if self.shown.menu.as_ref().is_some_and(|m| m.what == What::Menu(Menu::System) && m.monitor == here) {
                    return self.leave_menu();
                }
                // The keyboard goes back to the same window as before.
                self.park_settings();
                let before = self.before;
                self.close(false);
                self.before = before;
                let from = self.screen(here).and_then(|s| {
                    let bar = s.surface(Slot::Bar(Island::Start)).or_else(|| s.surface(Slot::Bar(Island::Apps))).or_else(|| s.surface(Slot::Bar(Island::Pill)))?;
                    let button = bar.page.out.spots.iter().find(|b| matches!(b.act, Act::Toggle(What::Start)));
                    Some(button.map_or(bar.rect, |b| b.r.offset(bar.rect.x, bar.rect.y)))
                });
                if let Some(r) = from {
                    self.open_menu(What::Menu(Menu::System), here, r.cx(), r.cy());
                }
            }
            Key::Search => toggle(self, What::Start, false),
            Key::Run => toggle(self, What::Run, false),
            Key::Clips => toggle(self, What::Clips, false),
            Key::Sound => toggle(self, What::Quick(Quick::Sound), false),
            Key::BarProfile => self.set(|c| c.bar.select_layout(!c.bar.focus_layout)),
            Key::Bar => self.flip_bar(),
            Key::Quick => toggle(self, What::Quick(Quick::Main), false),
            Key::Notifications => {
                if self.screen(self.here()).is_some_and(|s| crate::views::crowded_out(&self.st, s.ctx)) {
                    self.st.month = false;
                }
                if self.panel() == Some(&What::Home) && self.st.tab != Tab::Notes {
                    self.set_field(None);
                    self.st.tab = Tab::Notes;
                    self.open(What::Home, Some(self.here()), None);
                } else {
                    self.st.tab = Tab::Notes;
                    toggle(self, What::Home, false);
                }
            }
            Key::Tray => {
                let here = self.here();
                let arrow = self.screens.iter().any(|s| s.m.id == here && !crate::views::bar::other_tray(&self.st, s.ctx).is_empty());
                self.open(if arrow { What::Widget(Island::Tray) } else { What::Quick(Quick::Main) }, Some(here), None);
                // The icons only have places once the panel has been painted.
                self.focus_tray = true;
            }
            Key::Desktop(n) => {
                self.desk_key = Some((n, Instant::now()));
                self.later(Tick::DeskKey, 40);
            }
            Key::AppMenu(n) => {
                let monitor = self.st.main;
                let Some(id) = self.st.buttons_on(monitor).get(n).map(|t| t.id.clone()) else { return };
                self.park_settings();
                let slot = Slot::Bar(Island::Apps);
                let Some(s) = self.screen(monitor) else { return };
                let from = s.surface(slot).map_or_else(
                    || s.anchor(&self.st),
                    |bar| {
                        let button = bar.page.out.spots.iter().find(|b| b.act.button().as_ref() == Some(&id));
                        button.map_or(bar.rect, |b| b.r.offset(bar.rect.x, bar.rect.y))
                    },
                );
                let menu = folders::of_key(&id).map_or(Menu::App(id), Menu::BarFolder);
                self.act(Act::Open(What::Menu(menu)), At { monitor, slot, from, x: from.cx(), y: from.cy() });
            }
            Key::App(n, _) | Key::AppAdmin(n) => {
                self.park_settings();
                // Counted along the bar of the main screen, whatever the others show.
                let at = At { monitor: self.st.main, ..self.keyboard() };
                if let Some(id) = self.st.buttons_on(at.monitor).get(n).map(|t| t.id.clone()) {
                    if let Some(f) = folders::of_key(&id) {
                        return self.act(Act::Toggle(What::BarFolder(f)), at);
                    }
                    let act = match k {
                        Key::AppAdmin(_) if !smooth_core::tasks::launcher_link(&id) => Act::Admin(id),
                        Key::App(_, true) => Act::NewWindow(id),
                        _ => Act::App(id),
                    };
                    self.act(act, at);
                }
            }
            Key::VolumeUp => self.volume(2),
            Key::VolumeDown => self.volume(-2),
            Key::Mute => {
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.st.sound.muted ^= true;
                self.volume_shown();
            }
            Key::Lock(label, on) => self.hint(g::KEYBOARD, if label == "Overtype" { tr("Overtype") } else { label }, if on { tr("On") } else { tr("Off") }),
            Key::Switch(back) | Key::SwitchApp(back) => {
                // Not the list that is left while typing: nothing may match that.
                if self.switch_all.is_empty() {
                    self.begin_switch(back, matches!(k, Key::SwitchApp(_)));
                } else {
                    self.choose(if back { -1 } else { 1 });
                }
            }
            Key::Native(k, shift) => self.native(VIRTUAL_KEY(k), shift),
            Key::SwitchKey(k) => self.switch_key(VIRTUAL_KEY(k)),
            Key::SwitchCancel => self.end_switch(false),
            Key::SwitchDone => {
                if self.yield_to_switcher() {
                    return;
                }
                let to = self.st.switch.get(self.st.switch_selected).copied();
                if let Some(h) = to {
                    self.activate_choice(h);
                }
                self.end_switch(to.is_none());
            }
        }
    }
    /// What Windows does with Win and a letter. Only asked for when Windows did not get to see the keys.
    fn native(&mut self, k: VIRTUAL_KEY, shift: bool) {
        let program = match k {
            VK_L => return util::session::lock(),
            VK_UP | VK_DOWN => return wins::resize(wins::foreground(), k == VK_UP),
            VK_LEFT | VK_RIGHT => {
                let (h, right) = (wins::foreground(), k == VK_RIGHT);
                // Not the desktop, which is a window too.
                if self.st.wins.iter().any(|w| w.hwnd == h) {
                    util::thread("move", move || if shift { wins::next_screen(h, right) } else { wins::halve(h, right) });
                }
                return;
            }
            VK_S if shift => "ms-screenclip:".into(),
            VK_G => "ms-gamebar:".into(),
            VK_I => "ms-settings:".into(),
            VK_P => util::system("DisplaySwitch.exe"),
            VK_E => util::files(),
            VK_R => return self.run_dialog(),
            VK_D | VK_M => return self.show_desktop(),
            _ => return,
        };
        self.close(false);
        let tools = self.st.cfg.tools.clone();
        util::thread("open", move || crate::acts::launch(&tools, &program));
    }
    /// Gather the windows to choose from. `same`: only those of the app in front.
    fn gather_switch(&mut self, monitor: isize, back: bool, same: bool) {
        use smooth_core::tasks::{begin, by_use, nearby};
        self.switch_steps = Default::default();
        self.windows();
        self.switch_on = monitor;
        let st = &mut self.st;
        let everywhere = st.cfg.switcher.desktops.includes_other_desktops(wins::all_desktops().1);
        let stacked: Vec<isize> = st.wins.iter().map(|w| w.hwnd).filter(|h| everywhere || !wins::elsewhere(*h)).collect();
        let mut list = by_use(&stacked, &self.recent);
        if same {
            let app = self.recent.first().and_then(|h| st.owner.get(h));
            list.retain(|h| app.is_some() && st.owner.get(h) == app);
        } else if st.cfg.switcher.this_screen {
            list = nearby(list, |h| st.wins.iter().any(|w| w.hwnd == h && w.monitor == self.switch_on));
        }
        let minimized = list.first().is_some_and(|h| wins::minimized(*h));
        st.switch_selected = begin(&list, &self.recent, minimized, back);
        st.switch = list.clone();
        self.switch_all = list;
        st.drafts.remove(&Field::Filter);
    }
    pub fn switch_from_bar(&mut self, monitor: isize) {
        if keys::SWITCHING.load(Relaxed) || self.panel() == Some(&What::Switcher) {
            return;
        }
        self.cancel(Tick::Switcher);
        self.gather_switch(monitor, false, false);
        self.switch_button = true;
        self.open(What::Switcher, Some(monitor), None);
    }
    fn begin_switch(&mut self, back: bool, same: bool) {
        self.gather_switch(self.here(), back, same);
        // Give a borderless game time to lower its window before Alt comes up.
        // Elsewhere a quick tap still switches without drawing a panel.
        if self.fullscreen_game && !self.run.hands_off && !self.switch_all.is_empty() {
            self.open_switcher();
        } else {
            self.after(Tick::Switcher, 90);
        }
    }
    fn choose(&mut self, by: isize) {
        let n = self.st.switch.len();
        if n > 0 {
            self.st.switch_selected = (self.st.switch_selected as isize + by).rem_euclid(n as isize) as usize;
            self.dirty |= topic::VIEW;
        }
    }
    pub fn open_switcher(&mut self) {
        if keys::SWITCHING.load(Relaxed) && !self.switch_all.is_empty() && !self.yield_to_switcher() {
            self.open(What::Switcher, Some(self.switch_on), None);
        }
    }
    pub fn yield_to_switcher(&mut self) -> bool {
        if self.switch_all.is_empty() || !wins::switcher_in_front(wins::foreground()) {
            return false;
        }
        self.end_switch(false);
        true
    }
    pub(crate) fn reset_shortcuts(&mut self) {
        keys::reset_chord();
        if self.panel() == Some(&What::Switcher) || !self.st.switch.is_empty() {
            self.end_switch(false);
        }
    }
    fn end_switch(&mut self, back: bool) {
        if self.panel() == Some(&What::Switcher) {
            self.close(back);
        } else {
            self.clear_switch();
        }
    }
    pub fn clear_switch(&mut self) {
        self.cancel(Tick::Switcher);
        self.switch_button = false;
        self.switch_cursor = None;
        keys::SWITCHING.store(false, Relaxed);
        self.st.switch.clear();
        self.st.switch_selected = 0;
        self.st.pointed = None;
        self.switch_all.clear();
    }
    /// Ask a window to close.
    pub fn close_window(&mut self, h: isize) {
        wins::close(h);
        self.after(Tick::Windows, 200);
        if self.shown.window_preview(&self.st).is_some() {
            // It may ask whether to save first, so its picture stays until it is really gone.
            return;
        }
        self.st.wins.retain(|x| x.hwnd != h);
        self.unlist(h);
        self.dirty |= topic::ALL;
    }
    /// A window that is gone leaves the switcher too.
    pub fn unlist(&mut self, h: isize) {
        if !self.switch_all.contains(&h) {
            return;
        }
        self.switch_all.retain(|x| *x != h);
        self.st.switch_selected = smooth_core::tasks::leave(&mut self.st.switch, self.st.switch_selected, h);
        self.dirty |= topic::VIEW;
        if self.switch_all.is_empty() {
            self.end_switch(true);
        }
    }
    fn switch_key(&mut self, k: VIRTUAL_KEY) {
        let filter = !self.st.draft(Field::Filter).is_empty();
        match k {
            VK_ESCAPE => return self.end_switch(true),
            VK_LEFT => return self.choose(-1),
            VK_RIGHT => return self.choose(1),
            VK_HOME | VK_END => {
                if let Some(i) = preview_destination(k, self.st.switch_selected, self.st.switch.len()) {
                    self.st.switch_selected = i;
                    self.dirty |= topic::VIEW;
                }
                return;
            }
            VK_UP | VK_DOWN => return self.go_switcher(if k == VK_UP { -1.0 } else { 1.0 }),
            VK_DELETE => {
                if let Some(h) = self.st.switch.get(self.st.switch_selected).copied() {
                    self.close_window(h);
                }
                return;
            }
            VK_RETURN => return self.key(keys::Key::SwitchDone),
            VIRTUAL_KEY(0x31..=0x39) if !filter => {
                let i = (k.0 - VK_1.0) as usize;
                if i < self.st.switch.len() {
                    self.st.switch_selected = i;
                    self.key(keys::Key::SwitchDone);
                }
                return;
            }
            VK_BACK => self.st.drafts.entry(Field::Filter).or_default().delete(Move::Left),
            _ => {
                let c = unsafe { char::from_u32(MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_CHAR) & 0xffff) };
                let Some(c) = c.filter(|c| c.is_alphanumeric() || *c == ' ') else { return };
                self.st.drafts.entry(Field::Filter).or_default().insert(&c.to_lowercase().to_string());
            }
        }
        self.filter_switcher();
    }
    /// One row up or down.
    fn go_switcher(&mut self, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let cards = s.page.out.spots.iter().filter_map(|s| match s.act {
            Act::Window(w) => Some((w, s.r)),
            _ => None,
        });
        let Some(&current) = self.st.switch.get(self.st.switch_selected) else { return };
        if let Some(i) = switch_row(cards, current, dy).and_then(|w| self.st.switch.iter().position(|h| *h == w)) {
            self.st.switch_selected = i;
            self.dirty |= topic::VIEW;
        }
    }
    fn filter_switcher(&mut self) {
        let q = self.st.draft(Field::Filter).trim().to_string();
        let matches = switch_filter(&q);
        let st = &self.st;
        let fits = |h: &isize| {
            let Some(w) = st.wins.iter().find(|w| w.hwnd == *h) else { return false };
            let app = st.owner.get(h).map(|o| st.app_name(o)).unwrap_or_default();
            let title = st.window_label(self.switch_on, w);
            matches(&app, &title)
        };
        let v: Vec<isize> = self.switch_all.iter().filter(|h| fits(h)).copied().collect();
        self.st.switch = v;
        self.st.switch_selected = 0;
        self.dirty |= topic::VIEW | topic::EDIT;
        if self.waiting(Tick::Switcher) {
            self.later(Tick::Switcher, 0);
        }
    }

    /// Put a panel that opened by itself under the user's control.
    fn keep_open(&mut self, h: isize) {
        self.soft = false;
        self.cancel(Tick::Unhover);
        if !self.run.hands_off {
            let front = wins::foreground();
            if !self.screens.iter().any(|s| s.input == front) {
                self.before = front;
            }
            win::focus(h);
        }
    }

    // A finger on a touch screen.

    /// It does what the mouse does, but is only there while it presses: nothing lights up before, no preview opens because
    /// it was lifted there, and moving it scrolls.
    fn touch(&mut self, h: isize, t: Touch, sx: i32, sy: i32) {
        let Some(n) = self.index(h) else { return };
        let (at, now) = (self.screens[n].desktop_point(sx, sy), Instant::now());
        if t != Touch::Lost {
            self.touched = Some(((sx, sy), now));
        }
        if t == Touch::Down {
            self.finger_lost();
            // The mouse is busy.
            if !matches!(self.grab, Grab::None) {
                return;
            }
            self.last = (sx, sy);
            self.at_the_edge(n, true);
            self.point(n, None);
            let on = self.screens[n].hit(&self.st, at.0, at.1);
            let spot = on.and_then(|(s, p)| self.screens[n].spot(s, p?)).map(|(s, _)| (matches!(s.act, Act::Slide(_)), s.take.is_some()));
            let under = match (on, spot) {
                (Some((slot, _)), _) if self.pull(n, slot, at, Pull::Stop) => Under::Moving,
                (_, Some((true, _))) => Under::Slider,
                // Windows only drags out of our windows what a mouse holds.
                (Some((slot, _)), Some((_, false)) | None) if self.is_island(n, slot) => Under::Bar,
                _ => Under::Page,
            };
            self.finger = Some(Touching { win: h, finger: Finger::down(under, at, now), from: (sx, sy), on, felt: false });
            if under != Under::Moving {
                self.finger_feels(Some(at));
                self.later(Tick::Hold, finger::HOLD.as_millis() as u64);
            }
            return;
        }
        let Some(f) = self.finger.as_mut().filter(|f| f.win == h) else { return };
        let (from, on) = (f.from, f.on);
        let start = self.screens[n].desktop_point(from.0, from.1);
        match t {
            Touch::Down => {}
            Touch::Lost => self.finger_lost(),
            Touch::Move => {
                let step = f.finger.moved(at, now);
                if !f.finger.resting() {
                    self.cancel(Tick::Hold);
                    self.finger_feels(None);
                }
                match step {
                    Step::Nothing => {}
                    Step::Take => {
                        self.press(h, Button::Left, from.0, from.1, Click::Tap);
                        self.moved(h, sx, sy);
                    }
                    Step::Follow => self.moved(h, sx, sy),
                    Step::Scroll(by) => _ = on.is_some_and(|(slot, _)| self.pull(n, slot, start, Pull::By(by))),
                }
            }
            Touch::Up => {
                let lift = f.finger.lift(now);
                self.cancel(Tick::Hold);
                self.finger_feels(None);
                self.finger = None;
                match lift {
                    Lift::Nothing => {}
                    Lift::Tap => {
                        let field = on.and_then(|(s, p)| self.screens[n].spot(s, p?)).is_some_and(|(s, _)| matches!(s.act, Act::Field(_)));
                        self.click(h, Button::Left, from);
                        if field && self.st.field.is_some() && !self.run.hands_off && win::keyboard(h, true).is_ok() {
                            self.keyboard = Some(h);
                        }
                    }
                    Lift::Drop => {
                        self.release(h, Button::Left, sx, sy);
                        self.gone(h);
                    }
                    Lift::Push(speed) => _ = on.is_some_and(|(slot, _)| self.pull(n, slot, start, Pull::Push(speed))),
                }
            }
        }
    }
    /// The finger has not moved for a while: what the right button would do, if that is anything.
    pub fn finger_held(&mut self) {
        let Some((win, from, on)) = self.finger.as_ref().filter(|f| f.finger.resting()).map(|f| (f.win, f.from, f.on)) else { return };
        let Some(n) = self.index(win) else { return };
        let menu = match on {
            Some((slot, place)) => self.is_island(n, slot) || place.and_then(|p| self.screens[n].spot(slot, p)).is_some_and(|(s, _)| !matches!(s.alt, Act::None)),
            None => {
                let (x, y) = self.screens[n].desktop_point(from.0, from.1);
                self.screens[n].on_band(&self.st, x, y)
            }
        };
        if menu {
            self.finger_feels(None);
            if let Some(f) = &mut self.finger {
                f.finger.spend();
            }
            self.click(win, Button::Right, from);
        }
    }
    fn finger_lost(&mut self) {
        let Some(f) = &self.finger else { return };
        let (win, dragging) = (f.win, f.finger.dragging());
        self.cancel(Tick::Hold);
        self.finger_feels(None);
        self.finger = None;
        if dragging {
            win::capture(None);
            self.let_go();
            self.gone(win);
        }
    }
    /// What is under the finger gives way at once, before it is known what the finger wants.
    fn finger_feels(&mut self, at: Option<(f32, f32)>) {
        let Some(f) = self.finger.as_mut().filter(|f| f.felt != at.is_some()) else { return };
        f.felt = at.is_some();
        let (win, Some((slot, Some(place)))) = (f.win, f.on) else { return };
        if let Some(n) = self.index(win) {
            self.feel(n, slot, place, at);
        }
    }
    fn click(&mut self, h: isize, button: Button, (x, y): (i32, i32)) {
        self.press(h, button, x, y, Click::Tap);
        self.release(h, button, x, y);
        self.gone(h);
    }
    /// Nobody is pointing any more.
    fn gone(&mut self, h: isize) {
        if let Some(n) = self.index(h) {
            self.point(n, None);
        }
        // What leaves with the pointer has none to wait for.
        if self.soft {
            self.later(Tick::Unhover, RESTS.as_millis() as u64);
        }
    }
    /// Returns whether there is a list, or with `Stop` whether one was still moving.
    fn pull(&mut self, n: usize, slot: Slot, (x, y): (f32, f32), does: Pull) -> bool {
        let done = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let (what, at) = (s.what.clone(), s.local(x, y));
            s.page.finger(cx, &what, at, does)
        });
        matches!(done, Some(Ok(true)))
    }
    /// The keyboard on the screen covers a part of it, or nothing any more.
    fn make_room(&mut self, h: isize, keyboard: Option<(i32, i32, i32, i32)>) {
        if let Some(n) = self.index(h) {
            self.screens[n].make_room(keyboard);
            self.dirty |= topic::VIEW;
        }
    }

    // Dragging from other programs.

    fn finish_file_drag(&mut self) {
        self.dropping = false;
        if self.replacing() {
            taskbar::cover();
            self.check_taskbar(true);
            // Explorer can finish its hand-off after DragLeave. A pending cover
            // for another reason must not swallow this trailing check.
            self.later(Tick::CoverAfterDrop, 700);
        }
        self.after(Tick::Unhover, 350);
    }

    pub fn dragged(&mut self, h: isize, load: Load, at: Option<(i32, i32)>) {
        // DragEnter/Leave and Drop need not cross the bottom three pixels.
        // Stop polling even when a display disappeared during the drag.
        let Some(n) = self.index(h) else {
            if at.is_none() {
                self.finish_file_drag();
            }
            return;
        };
        match at {
            Some((sx, sy)) => {
                if !self.dropping {
                    self.leave_start_hover();
                    // Explorer may briefly put its native taskbar back above the OLE
                    // drag target without sending a SHOW event. Cover it before the
                    // asynchronous work-area check starts polling.
                    if self.replacing() {
                        taskbar::cover();
                        self.check_taskbar(true);
                    }
                }
                self.last = (sx, sy);
                self.at_the_edge(n, true);
                let (x, y) = self.screens[n].desktop_point(sx, sy);
                self.dropping = true;
                self.point(n, Some((x, y)));
                drop::hint(self.goal(n, x, y, load).map(|g| match g {
                    Goal::Bin => Hint { does: Does::Move, text: tr("Recycle Bin").into() },
                    Goal::Pin(..) => Hint { does: Does::Link, text: tr("Pin to the bar").into() },
                    Goal::Open(id) => Hint { does: Does::Copy, text: tr("Open with {}").replace("{}", &self.st.app_name(&id)) },
                }));
                let on_pill = load != Load::Other && matches!(self.screens[n].hit(&self.st, x, y), Some((Slot::Bar(Island::Pill), _)));
                if on_pill && self.shown.panel.is_none() && self.st.cfg.home.stash {
                    (self.st.tab, self.st.day) = (Tab::Stash, self.st.today());
                    if let (m, Some(r)) = (self.screens[n].m.id, self.screens[n].island(Island::Pill)) {
                        self.open_soft(What::Home, m, r);
                    }
                }
                self.cancel(Tick::Unhover);
            }
            None => {
                self.cancel(Tick::Reveal(self.screens[n].m.id));
                self.point(n, None);
                self.finish_file_drag();
            }
        }
    }
    fn goal(&self, n: usize, x: f32, y: f32, load: Load) -> Option<Goal> {
        let (slot, place) = self.screens[n].hit(&self.st, x, y)?;
        let files = matches!(load, Load::Files | Load::Programs);
        let on = place.and_then(|p| self.screens[n].spot(slot, p)).map(|s| &s.0.act);
        if files && matches!(on, Some(Act::Url(to)) if to == crate::views::bar::BIN) {
            return Some(Goal::Bin);
        }
        if load == Load::Programs && slot == Slot::Bar(Island::Apps) && self.is_island(n, slot) && !self.st.cfg.bar.locked {
            let s = self.screens[n].surface(slot)?;
            let before = s.page.out.spots.iter().filter(|p| p.r.cx() + s.rect.x < x).filter_map(|p| match &p.act {
                Act::Toggle(What::BarFolder(f)) => self.st.bar_folder(*f)?.apps.last().cloned(),
                act => act.app().cloned(),
            });
            return Some(Goal::Pin(before.last(), self.st.pins_of(self.screens[n].m.id).map(str::to_owned)));
        }
        on?.app().filter(|id| files && apps::opens_files(id)).map(|id| Goal::Open(id.clone()))
    }
    fn recycle(&self, files: Vec<String>) {
        let name = std::path::Path::new(&files[0]).file_name().map_or(files[0].clone(), |n| n.to_string_lossy().into());
        let what = if files.len() == 1 { name } else { plural(files.len() as u64, "item", "items") };
        let link = self.link.clone();
        util::thread("recycle", move || {
            if util::recycle(&files) {
                link.send(Msg::Recycled(what));
            }
        });
    }
    pub fn dropped(&mut self, h: isize, load: Load, at: (i32, i32), files: Vec<String>, text: Option<String>) {
        use smooth_core::stash::StashKind;
        let goal = self.index(h).and_then(|n| {
            let (x, y) = self.screens[n].desktop_point(at.0, at.1);
            self.goal(n, x, y, load)
        });
        self.dragged(h, load, None);
        match goal.filter(|_| !files.is_empty()) {
            Some(Goal::Bin) => return self.recycle(files),
            Some(Goal::Open(id)) => {
                if let Some(n) = self.index(h) {
                    self.open_files(id, files, self.screens[n].m.id);
                }
                return;
            }
            Some(Goal::Pin(after, screen)) => {
                let link = self.link.clone();
                util::thread("shortcuts", move || link.send(Msg::Dropped(files.iter().map(|f| apps::shortcut(f)).collect(), after, screen)));
                return self.later(Tick::Unhover, 350);
            }
            None => {}
        }
        if !files.is_empty() {
            self.keep(StashKind::Files(files));
        } else if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
            self.keep(StashKind::Text(t));
        }
        self.later(Tick::Unhover, 1200);
    }
    /// Asked for by a screen reader.
    pub fn asked(&mut self, h: isize, id: usize, what: Ask) {
        let Some((slot, place)) = crate::uia::decode(id) else { return };
        if !self.modal_allows(slot) {
            return;
        }
        let Some(n) = self.index(h) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        if slot == Slot::Settings {
            self.activate_settings(h);
        }
        match (what, &s.act) {
            (Ask::Focus, _) => self.focus_on(n, slot, place),
            (Ask::Value(v), Act::Slide(x)) => {
                self.slide_to(x, v);
                self.slide_end(x);
            }
            (Ask::Text(t), Act::Field(f)) => {
                self.set_field(Some(*f));
                self.st.drafts.insert(*f, TextBox::new(&t));
                self.dirty |= topic::EDIT;
                self.edited(*f);
            }
            _ => self.act(s.act, At { monitor: self.screens[n].m.id, slot, from: r, x: r.x, y: r.bottom() }),
        }
    }

    /// Beside the pointer, far enough for its shadow not to change the colour being picked.
    pub fn cursor_tip(&mut self, text: String, x: i32, y: i32) {
        let id = util::monitor_at(x, y);
        let Some(s) = self.screens.iter().find(|s| s.m.id == id) else { return };
        let (ux, uy) = s.point(x - s.m.x, y - s.m.y);
        let side = if ux + 180.0 > s.ctx.w { -90.0 } else { 90.0 };
        self.shown.picker = Some(Panel { what: What::Tip(text), monitor: id, from: rect(ux + side - 20.0, uy + 10.0, 40.0, 20.0) });
        self.dirty |= topic::VIEW;
    }
}

/// Down goes forward. Windows can merge many fine deltas into one wheel event.
fn switch_turn(steps: &mut smooth_core::wheel::Steps, turn: win::Wheel, now: Instant) -> isize {
    -(steps.turn(turn.delta, turn.fine, now) as isize)
}

/// Only window cards participate, never the filter or a close button between two cards.
fn switch_row(cards: impl Iterator<Item = (isize, Rect)> + Clone, current: isize, dy: f32) -> Option<isize> {
    let (_, here) = cards.clone().find(|(w, _)| *w == current)?;
    let distance = |r: Rect| (r.y - here.y).abs() * 10.0 + (r.cx() - here.cx()).abs();
    cards.filter(|(_, r)| (r.y - here.y) * dy > 1.0).min_by(|a, b| distance(a.1).total_cmp(&distance(b.1))).map(|(w, _)| w)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PreviewControl {
    Window(isize),
    Close(isize),
    Minimize(isize, u32),
    Pin(isize, u32, bool),
    Page(usize),
    Media(smooth_platform::media::Cmd),
}

pub(crate) struct PreviewControls {
    app: Option<(String, Option<isize>)>,
    hover: Option<PreviewControl>,
    focus: Option<PreviewControl>,
}

fn slider_value(slide: &Slide, r: Rect, x: f32) -> f32 {
    // Thin tracks use the full width, even with a tall touch target.
    let inset = if matches!(slide, Slide::App(_) | Slide::Seek(_)) { 0.0 } else { r.h / 2.0 };
    ((x - r.x - inset) / (r.w - 2.0 * inset).max(1.0)).clamp(0.0, 1.0)
}

fn preview_owner(act: &Act) -> Option<(String, Option<isize>)> {
    match act {
        Act::App(id) => Some((id.clone(), None)),
        Act::One(id, h) => Some((id.clone(), Some(*h))),
        _ => None,
    }
}

fn preview_control(act: &Act) -> Option<PreviewControl> {
    match act {
        Act::Window(h) => Some(PreviewControl::Window(*h)),
        Act::CloseWindow(h) => Some(PreviewControl::Close(*h)),
        Act::Minimize(h, pid) => Some(PreviewControl::Minimize(*h, *pid)),
        Act::Topmost(h, pid, on) => Some(PreviewControl::Pin(*h, *pid, *on)),
        Act::PreviewPage(i) => Some(PreviewControl::Page(*i)),
        Act::Media(cmd) => Some(PreviewControl::Media(*cmd)),
        _ => None,
    }
}

fn preview_place<'a>(mut actions: impl Iterator<Item = &'a Act>, target: PreviewControl) -> Option<Place> {
    actions.position(|act| preview_control(act) == Some(target)).map(Place::Chrome)
}

/// Positions are in the whole sorted list, not the current page of buttons.
fn preview_neighbor(key: VIRTUAL_KEY, at: usize, cols: usize, len: usize) -> usize {
    match key {
        VK_LEFT => at.saturating_sub(1),
        VK_RIGHT if at + 1 < len => at + 1,
        VK_UP if at >= cols => at - cols,
        VK_DOWN if (at / cols + 1) * cols < len => (at + cols).min(len - 1),
        _ => at,
    }
}

fn preview_destination(key: VIRTUAL_KEY, page: usize, pages: usize) -> Option<usize> {
    let last = pages.checked_sub(1)?;
    match key {
        VK_PRIOR => Some(page.saturating_sub(1)),
        VK_NEXT => Some((page + 1).min(last)),
        VK_HOME => Some(0),
        VK_END => Some(last),
        _ => None,
    }
}

// A focused settings button or slider isn't an edit. Parking settings while a
// field is active, on the other hand, would interrupt typing or IME composition.
fn can_preview(panel: Option<&What>, field: Option<Field>) -> bool {
    panel.is_none() || matches!(panel, Some(What::Settings(_))) && field.is_none()
}

fn preview_ready(st: &State, monitor: isize, act: &Act, allowed: bool) -> bool {
    allowed && st.cfg.bar.previews != smooth_core::config::Previews::Never && st.preview_target(act, monitor).is_some()
}

/// What moving the pointer means for the window that is shown whole.
#[derive(Debug, PartialEq)]
enum Peek {
    Wait,
    Switch,
    Keep,
    Gap,
    End,
}

fn peek_change(current: Option<isize>, target: Option<isize>, inside: bool) -> Peek {
    match (current, target, inside) {
        (None, Some(_), _) => Peek::Wait,
        (Some(_), None, true) => Peek::Gap,
        (Some(_), None, false) => Peek::End,
        (Some(a), Some(b), _) if a != b => Peek::Switch,
        _ => Peek::Keep,
    }
}

fn at_end(t: &TextBox) -> bool {
    t.anchor == t.caret && t.caret == t.len()
}

/// The footer is drawn right-to-left and can have optional shortcuts.
/// Find the actual Power button rather than guessing a tab index.
fn start_wrap(spots: &[crate::ui::Spot], from: Option<Place>, key: VIRTUAL_KEY) -> Option<Place> {
    let power = spots.iter().position(|s| matches!(s.act, Act::Open(What::Menu(Menu::Power))))?;
    match (key, from) {
        (VK_UP, None) => Some(Place::Chrome(power)),
        (VK_DOWN, Some(Place::Chrome(i))) if spots.get(i)?.r.cy() == spots[power].r.cy() => spots.iter().position(|s| matches!(s.act, Act::Field(Field::Search))).map(Place::Chrome),
        _ => None,
    }
}

/// The result and the button that opens it have the same action, but different roles.
fn opens_result(act: &Act, role: Role, selected: usize) -> bool {
    role == Role::Button && matches!(act, Act::Result(i) if *i == selected)
}

/// Prepare the query once per keystroke. Only search the label the user can see.
fn switch_filter(q: &str) -> impl Fn(&str, &str) -> bool + '_ {
    use smooth_core::search::{other_layout, score, score_exact, Reading};
    let other = other_layout(q);
    let reading = Reading::new(q);
    move |app, label| {
        q.is_empty()
            || score(q, app).is_some()
            || score_exact(q, label).is_some()
            || other.as_deref().is_some_and(|o| score_exact(o, app).is_some() || score_exact(o, label).is_some())
            || reading.as_ref().is_some_and(|r| r.score(app).is_some() || r.score(label).is_some())
    }
}

/// A five-percent change can round back to the same discrete slider stop.
fn slider_key(slide: &Slide, value: f32, key: VIRTUAL_KEY) -> f32 {
    let step = match slide {
        Slide::ScreenSize(_) => 1. / (General::SIZE_MAX - General::SIZE_MIN),
        Slide::BorderWidth => 1. / 3.,
        Slide::Recent => 1. / Bar::RECENT_MAX as f32,
        Slide::BarText => 5. / (Bar::TEXT_MAX - Bar::TEXT_MIN) as f32,
        Slide::StartHeight => 1. / 13.,
        _ => 0.05,
    };
    match key {
        VK_HOME => 0.,
        VK_END => 1.,
        VK_LEFT => (value - step).max(0.),
        VK_RIGHT => (value + step).min(1.),
        _ => value,
    }
}

/// Arrow keys wrap; a page at either end stops there.
fn search_step(n: usize, at: usize, key: VIRTUAL_KEY, page: usize) -> Option<usize> {
    let last = n.checked_sub(1)?;
    let at = at.min(last);
    match key {
        VK_UP => Some(at.checked_sub(1).unwrap_or(last)),
        VK_DOWN => Some((at + 1) % n),
        VK_HOME => Some(0),
        VK_END => Some(last),
        VK_PRIOR => Some(at.saturating_sub(page)),
        VK_NEXT => Some((at + page).min(last)),
        _ => None,
    }
}

// Hover only reveals the power options. The first U still belongs to the
// parent, and only a subsequent key press can select a power action.
fn system_access(flyout: Option<&What>, repeat: bool, modified: bool) -> bool {
    !repeat && !modified && matches!(flyout, None | Some(What::Menu(Menu::Power)))
}

fn power_delay(open: bool, on_row: bool, in_child: bool) -> Option<u64> {
    match (open, on_row, in_child) {
        (false, true, false) => Some(300),
        (true, false, false) => Some(320),
        _ => None,
    }
}

/// A near miss on a control or the scrolling lyrics is not a request to close.
fn player_gap(out: &crate::ui::Out, x: f32, y: f32) -> bool {
    let near = |r: Rect| r.inset(-9., -9.).contains(x, y);
    !out.body.is_some_and(|(r, _)| near(r)) && !out.spots.iter().any(|s| near(s.r))
}

/// Consume clicks outside or between the tiles before releasing Alt can activate the selection.
fn beside(open: Option<&What>, hit: Option<(Slot, Option<Place>)>) -> bool {
    open == Some(&What::Switcher) && !matches!(hit, Some((Slot::Sheet, Some(_))))
}

/// Window titles and tooltips can change between button down and up. Match the
/// action as well as its owner: a close button must never inherit a card press.
#[derive(PartialEq)]
pub(crate) enum PressTarget {
    Section(u32, isize),
    Preview(PreviewControl, Option<u32>),
    App(String, Option<isize>),
    Launch(String, String),
    Program(String, Vec<smooth_core::stats::Instance>),
    Tray(smooth_platform::tray::IconId),
    Wifi(String, String, &'static str),
    Notice(u64, String),
    Emoji(usize),
    Label(String),
}

fn wait_for_launch(st: &State, act: &Act, monitor: isize, click: Click, previous: Option<&(isize, String)>) -> bool {
    let Act::App(id) = act else { return false };
    st.cfg.bar.double_click_launch && click != Click::Tap && !(click == Click::Double && previous.is_some_and(|(m, app)| *m == monitor && app == id)) && st.windows_on(id, monitor).is_empty()
}

fn app_right_click(menu: Act, live: impl FnOnce(&str) -> Option<usize>) -> Act {
    if let Act::Open(What::Menu(Menu::App(id) | Menu::One(id, _))) = &menu {
        if let Some(i) = live(id) {
            return Act::TrayMenu(i);
        }
    }
    menu
}

#[test]
fn direct_tray_click_preserves_the_window_menu_when_no_owner_matches() {
    for m in [Menu::App("Steam".into()), Menu::One("Steam".into(), 8)] {
        let menu = Act::Open(What::Menu(m));
        assert!(matches!(app_right_click(menu.clone(), |id| (id == "Steam").then_some(3)), Act::TrayMenu(3)));
        assert!(matches!(app_right_click(menu, |_| None), Act::Open(What::Menu(Menu::App(_) | Menu::One(_, 8)))));
    }
    assert!(matches!(app_right_click(Act::Open(What::Menu(Menu::System)), |_| panic!()), Act::Open(What::Menu(Menu::System))));
}

fn admin_click(st: &State, act: &Act) -> Option<Act> {
    match act {
        Act::App(id) | Act::One(id, _) | Act::NewWindow(id) | Act::Launch(id) | Act::StartTile(Tile::App(id)) if !smooth_core::tasks::launcher_link(id) => Some(Act::Admin(id.clone())),
        Act::Result(i) => st.results.get(*i)?.more.iter().find(|m| matches!(m.2, Act::Admin(_))).map(|m| m.2.clone()),
        _ => None,
    }
}

#[test]
fn admin_click_only_targets_app_launches() {
    let st = crate::ui::tests::state();
    for act in [Act::App("a".into()), Act::One("a".into(), 9), Act::Launch("a".into()), Act::StartTile(Tile::App("a".into())), Act::NewWindow("a".into())] {
        assert!(matches!(admin_click(&st, &act), Some(Act::Admin(id)) if id == "a"));
    }
    for act in [Act::App("steam:123".into()), Act::Result(usize::MAX), Act::Close, Act::Url("file".into())] {
        assert!(admin_click(&st, &act).is_none());
    }
}

fn start_launch<'a>(st: &'a State, act: &'a Act) -> Option<&'a str> {
    let action = if let Act::Result(index) = act { &st.results.get(*index)?.act } else { act };
    if let Act::Launch(id) = action {
        Some(id)
    } else {
        None
    }
}

/// Recheck both the row and its identity: a search may have finished since button down.
/// Pinned tiles use their own reorder gesture. Steam library URIs are not shell items.
fn start_drag<'a>(st: &'a State, act: &Act, label: &str, target: &PressTarget) -> Option<&'a apps::App> {
    let PressTarget::Launch(id, name) = target else { return None };
    if name != label || id.starts_with("steam:") || start_launch(st, act)? != id {
        return None;
    }
    st.app(id)
}

fn press_target(st: &State, act: &Act, label: &str) -> PressTarget {
    if let Some(id) = start_launch(st, act) {
        return PressTarget::Launch(id.to_owned(), label.into());
    }
    if let Some(Act::Admin(id)) = admin_click(st, act) {
        if !matches!(act, Act::App(_) | Act::One(..)) {
            return PressTarget::Launch(id, label.into());
        }
    }
    match act {
        Act::Disconnect(ssid, profile) => return PressTarget::Wifi(ssid.clone(), profile.clone(), "disconnect"),
        Act::Connect(ssid, _) | Act::Network(ssid) | Act::AskForget(Some(ssid)) | Act::Forget(ssid) => {
            let action = match act {
                Act::Connect(_, true) => "password",
                Act::Connect(_, false) => "connect",
                Act::Network(_) => "expand",
                Act::AskForget(_) => "confirm",
                _ => "forget",
            };
            let row = st.net.networks.iter().find(|w| w.ssid == *ssid);
            return PressTarget::Wifi(ssid.clone(), row.map(|w| w.profile.clone()).unwrap_or_default(), action);
        }
        Act::Toggle(What::BarFolder(id)) => return PressTarget::App(folders::key(*id), None),
        Act::NoteOpen(id) | Act::NoteDismiss(id) | Act::ReadNote(Some(id)) => return PressTarget::Notice(*id, label.into()),
        Act::InsertEmoji(id) => return PressTarget::Emoji(*id),
        Act::RemoveSection(id) => return PressTarget::Section(*id, 0),
        Act::ShiftSection(id, by) => return PressTarget::Section(*id, *by),
        // A live ranking can reorder two programs with identical display names mid-click.
        Act::SwitchProgram(p) | Act::Open(What::Menu(Menu::Program(p))) => return PressTarget::Program(p.exe.clone(), p.all.clone()),
        _ => {}
    }
    if let Some(control) = preview_control(act) {
        let pid = window_of(act).and_then(|h| st.wins.iter().find(|w| w.hwnd == h).map(|w| w.pid));
        return PressTarget::Preview(control, pid);
    }
    if let Some((id, h)) = preview_owner(act) {
        return PressTarget::App(id, h);
    }
    if let Act::Tray(i) = act {
        if let Some(icon) = st.tray.get(*i) {
            return PressTarget::Tray(icon.id());
        }
    }
    PressTarget::Label(label.to_owned())
}

#[test]
fn refreshing_wifi_cannot_transfer_a_press_to_another_profile_or_action() {
    let mut st = crate::ui::tests::state();
    st.net.networks = vec![smooth_platform::net::Wifi { ssid: "home".into(), profile: "home 1".into(), known: true, ..Default::default() }];
    let ask = Act::AskForget(Some("home".into()));
    let target = press_target(&st, &ask, "Forget");
    assert!(target != press_target(&st, &Act::Forget("home".into()), "Forget"));
    assert!(target != press_target(&st, &Act::AskForget(Some("office".into())), "Forget"));
    st.net.networks[0].profile = "home 2".into();
    assert!(target != press_target(&st, &ask, "Forget"));
}
#[test]
fn start_drag_keeps_the_pressed_identity_and_leaves_pins_alone() {
    let mut st = crate::ui::tests::state();
    st.apps = ["One", "Two", "steam://rungameid/123", r"C:\Games\Play.url"].into_iter().map(|id| apps::App { id: id.into(), name: "Play".into(), ..Default::default() }).collect();
    let first = Act::Launch("One".into());
    let target = press_target(&st, &first, "Play");
    assert_eq!(start_drag(&st, &first, "Play", &target).unwrap().id, "One");
    for action in [Act::Launch("Two".into()), Act::Result(usize::MAX), Act::StartTile(Tile::App("One".into())), Act::Url("One".into())] {
        assert!(start_drag(&st, &action, "Play", &target).is_none());
    }
    st.results = crate::search::results(&st, "Play");
    let index = st.results.iter().position(|r| matches!(&r.act, Act::Launch(id) if id == "One")).unwrap();
    assert!(start_drag(&st, &Act::Result(index), "Play", &target).is_some());
    st.results[index].act = Act::Launch("Two".into());
    assert!(start_drag(&st, &Act::Result(index), "Play", &target).is_none());
    for (id, supported) in [("steam://rungameid/123", false), (r"C:\Games\Play.url", true)] {
        let act = Act::Launch(id.into());
        assert_eq!(start_drag(&st, &act, "Play", &press_target(&st, &act, "Play")).is_some(), supported);
    }
}

/// The window a button is about.
fn window_of(act: &Act) -> Option<isize> {
    match act {
        Act::Window(h) | Act::CloseWindow(h) | Act::Minimize(h, _) | Act::Topmost(h, _, _) => Some(*h),
        _ => None,
    }
}

fn first_tray<'a>(mut spots: impl Iterator<Item = (Place, &'a Act)>) -> Option<Place> {
    spots.find_map(|(p, a)| matches!(a, Act::Tray(_)).then_some(p))
}

/// What a key for a panel does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Open,
    Close,
    /// What is open is on another screen than the pointer.
    Move,
}
/// `open`: the panel that is open and its screen. `any`: the key closes every panel, not only its own.
fn answer(open: Option<(&What, isize)>, key: &What, here: isize, any: bool) -> Answer {
    match open {
        Some((w, _)) if !any && w != key => Answer::Open,
        Some((_, screen)) if screen == here => Answer::Close,
        Some(_) => Answer::Move,
        None => Answer::Open,
    }
}

/// Whether a click is meant for the button that opened the panel, which may have grown over it: at once whatever is there now,
/// later only where there is nothing to click.
fn clicked_again(from: (i32, i32), at: (i32, i32), since: Duration, empty: bool) -> bool {
    !pointer_moved(&mut Some(from), at) && (empty || since < Duration::from_millis(500))
}

fn pointer_moved(origin: &mut Option<(i32, i32)>, at: (i32, i32)) -> bool {
    match *origin {
        Some(start) if (at.0 - start.0).abs().max((at.1 - start.1).abs()) <= 4 => false,
        Some(_) => {
            *origin = None;
            true
        }
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_start_wraps_from_search_to_power_and_back_without_triggering_it() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let ctx = screen(900.);
        for places in [false, true] {
            st.cfg.search.places = places;
            st.cfg.search.this_pc = !places;
            let out = easel.draw(&st, ctx, crate::views::start::size(&st, ctx), crate::views::start::draw);
            let Some(Place::Chrome(power)) = start_wrap(&out.spots, None, VK_UP) else { panic!() };
            assert!(matches!(out.spots[power].act, Act::Open(What::Menu(Menu::Power))));
            let Some(Place::Chrome(field)) = start_wrap(&out.spots, Some(Place::Chrome(power)), VK_DOWN) else { panic!() };
            assert!(matches!(out.spots[field].act, Act::Field(Field::Search)));
            assert!(start_wrap(&out.spots, Some(Place::Body(0)), VK_DOWN).is_none());
            assert!(start_wrap(&out.spots, None, VK_DOWN).is_none());
        }
        st.drafts.insert(Field::Search, TextBox::new("notes"));
        let results = easel.draw(&st, ctx, crate::views::start::size(&st, ctx), crate::views::start::draw);
        assert!(start_wrap(&results.spots, None, VK_UP).is_none());
    }

    #[test]
    fn hover_typing_requires_an_opted_in_smooth_start_button() {
        let start = Act::Toggle(What::Start);
        let mut search = SearchCfg::default();
        assert!(!hover_start(&search, Slot::Bar(Island::Apps), &start));
        search.start_on_hover = true;
        assert!(hover_start(&search, Slot::Bar(Island::Apps), &start));
        assert!(hover_start(&search, Slot::Bar(Island::Start), &start));
        assert!(!hover_start(&search, Slot::Menu, &start));
        assert!(!hover_start(&search, Slot::Bar(Island::Apps), &Act::Toggle(What::Home)));
        search.windows_start = true;
        assert!(!hover_start(&search, Slot::Bar(Island::Start), &start));
    }

    #[test]
    fn preview_transfers_beat_the_leave_timer_without_delaying_fast_settings() {
        for delay in [0, 30, 250, 1000] {
            assert_eq!(preview_wait(delay, false), delay);
            assert_eq!(preview_wait(delay, true), delay.min(60));
        }
    }
    #[test]
    fn previews_can_park_settings_but_not_an_edit_or_an_open_panel() {
        let settings = What::Settings(Page::Apps);
        assert!(can_preview(None, None));
        assert!(can_preview(Some(&settings), None));
        assert!(!can_preview(Some(&settings), Some(Field::Find)));
        assert!(!can_preview(Some(&settings), Some(Field::Font)));
        assert!(!can_preview(Some(&What::Start), None));
    }

    #[test]
    fn app_volume_never_follows_a_different_button_or_adjusts_system_sounds() {
        let win = |hwnd, exe: &str| wins::Win { hwnd, pid: 42, title: String::new(), aumid: String::new(), exe: exe.into(), topmost: false, minimized: false, monitor: 1 };
        let (first, second, unknown) = (win(1, "player.exe"), win(2, "helper.exe"), win(3, ""));
        let group = [&first, &second, &unknown];
        assert_eq!(volume_window(&group, None).unwrap().hwnd, 1);
        assert_eq!(volume_window(&group, Some(2)).unwrap().exe, "helper.exe");
        assert!(volume_window(&group, Some(3)).is_none());
        assert!(volume_window(&group, Some(4)).is_none());
        let mut turn = AppTurn::default();
        assert_eq!(turn.steps(1, 1, 40), 0);
        assert_eq!(turn.steps(1, 2, 40), 0);
        assert_eq!(turn.steps(2, 2, 40), 0);
        assert_eq!(turn.steps(2, 2, 20), 1);
        assert_eq!(turn.steps(2, 2, -120), -2);
    }

    #[test]
    fn slider_handles_follow_the_pointer_regardless_of_touch_height() {
        for scale in [1., 1.5, 2.] {
            for (s, h, pad) in [
                (Slide::App(String::new()), 32., 0.),
                (Slide::App(String::new()), 18., 0.),
                (Slide::Seek(1), 20., 0.),
                (Slide::Volume, 32., 16.),
                (Slide::Volume, 26., 13.),
                (Slide::Brightness(2), 26., 13.),
            ] {
                let r = rect(-40., 5., 200. * scale, h * scale);
                for v in [-0.25_f32, 0., 0.25, 0.75, 1., 1.25] {
                    let x = r.x + pad * scale + (r.w - 2. * pad * scale) * v;
                    assert_eq!(slider_value(&s, r, x), v.clamp(0., 1.));
                }
            }
        }
    }

    #[test]
    fn only_a_double_click_on_the_same_closed_app_launches_it_when_enabled() {
        let mut st = crate::ui::tests::state();
        let app = Act::App("Mail".into());
        let first = (1, "Mail".to_owned());
        assert!(!wait_for_launch(&st, &app, 1, Click::Mouse, None));
        st.cfg.bar.double_click_launch = true;
        assert!(wait_for_launch(&st, &app, 1, Click::Mouse, None));
        assert!(wait_for_launch(&st, &app, 1, Click::Mouse, Some(&first)));
        assert!(wait_for_launch(&st, &app, 1, Click::Double, None));
        assert!(wait_for_launch(&st, &app, 2, Click::Double, Some(&first)));
        assert!(wait_for_launch(&st, &Act::App("Other".into()), 1, Click::Double, Some(&first)));
        assert!(!wait_for_launch(&st, &app, 1, Click::Double, Some(&first)));
        assert!(!wait_for_launch(&st, &app, 1, Click::Tap, None));
        assert!(!wait_for_launch(&st, &Act::One("Mail".into(), 7), 1, Click::Mouse, None));
        st.wins.push(wins::Win { hwnd: 7, pid: 42, title: String::new(), aumid: String::new(), exe: String::new(), topmost: false, minimized: false, monitor: 1 });
        st.owner.insert(7, "Mail".into());
        assert!(!wait_for_launch(&st, &app, 1, Click::Mouse, None));
    }

    #[test]
    fn pen_strokes_keep_their_button_and_do_not_complete_after_capture_loss() {
        let mut stroke = None;
        let mut send = |h, id, p| pen_event(&mut stroke, h, id, p, -175, 40);
        assert_eq!(send(8, 1, Pen::Move), Some(Ev::Move(8, -175, 40)));
        assert_eq!(send(8, 1, Pen::Down(Button::Right)), Some(Ev::Press(8, Button::Right, -175, 40, Click::Tap)));
        assert_eq!(send(8, 2, Pen::Lost), None);
        assert_eq!(send(9, 1, Pen::Up), None);
        assert_eq!(send(8, 1, Pen::Up), Some(Ev::Release(8, Button::Right, -175, 40)));
        assert_eq!(send(8, 1, Pen::Up), None);
        assert_eq!(send(8, 2, Pen::Down(Button::Left)), Some(Ev::Press(8, Button::Left, -175, 40, Click::Tap)));
        assert_eq!(send(8, 2, Pen::Move), Some(Ev::Move(8, -175, 40)));
        assert_eq!(send(8, 2, Pen::Lost), Some(Ev::Lost));
        assert_eq!(send(8, 2, Pen::Up), None);
        assert_eq!(send(8, 2, Pen::Leave), Some(Ev::Leave(8)));
    }

    #[test]
    fn changing_titles_keep_clicks_but_replacements_and_other_controls_do_not() {
        let mut st = crate::ui::tests::state();
        st.wins = vec![wins::Win { hwnd: 7, pid: 42, title: String::new(), aumid: String::new(), exe: String::new(), topmost: false, minimized: false, monitor: 1 }];
        let held = press_target(&st, &Act::Window(7), "Video 0:01");
        assert!(press_target(&st, &Act::NoteDismiss(7), "Dismiss") != press_target(&st, &Act::NoteDismiss(8), "Dismiss"));
        assert!(held == press_target(&st, &Act::Window(7), "Video 0:02"));
        for action in [Act::Window(8), Act::CloseWindow(7), Act::Minimize(7, 42), Act::Topmost(7, 42, true)] {
            assert!(held != press_target(&st, &action, "Video 0:01"));
        }
        st.wins[0].pid = 43;
        assert!(held != press_target(&st, &Act::Window(7), "Video 0:01"));
        let app = press_target(&st, &Act::One("video".into(), 7), "Video");
        assert!(app == press_target(&st, &Act::One("video".into(), 7), "Playing"));
        assert!(app != press_target(&st, &Act::One("video".into(), 8), "Video"));
        assert!(press_target(&st, &Act::None, "A") != press_target(&st, &Act::None, "B"));
    }

    #[test]
    fn hover_quick_settings_only_from_the_status_button_when_enabled() {
        let mut st = crate::ui::tests::state();
        let status = Slot::Bar(Island::Status);
        let quick = Act::Toggle(What::Quick(Quick::Main));
        assert!(!quick_hover(&st, status, &quick));
        st.cfg.quick.hover = true;
        assert!(quick_hover(&st, status, &quick));
        assert!(!quick_hover(&st, Slot::Pop, &quick));
        assert!(!quick_hover(&st, status, &Act::Toggle(What::Calendar)));
        assert!(!quick_hover(&st, status, &Act::Toggle(What::Quick(Quick::Bluetooth))));
    }

    #[test]
    fn hover_quick_pages_share_the_open_panel_lifetime() {
        let panel = Panel { what: What::Quick(Quick::Main), monitor: 1, from: Rect::default() };
        assert!(hover_content(&panel, 1, &What::Quick(Quick::Wifi)));
        assert!(hover_content(&panel, 1, &What::Quick(Quick::Bluetooth)));
        assert!(!hover_content(&panel, 2, &What::Quick(Quick::Wifi)));
        assert!(!hover_content(&panel, 1, &What::Calendar));
    }

    #[test]
    fn hover_panel_surface_keeps_empty_gaps_inside_the_glass() {
        let panel = Panel { what: What::Quick(Quick::Main), monitor: 1, from: Rect::default() };
        let bounds = rect(100., 200., 240., 180.);
        assert!(hover_surface_contains(&panel, 1, &What::Quick(Quick::Wifi), bounds, 101., 201.));
        assert!(hover_surface_contains(&panel, 1, &What::Quick(Quick::Bluetooth), bounds, 339., 379.));
        assert!(!hover_surface_contains(&panel, 1, &What::Quick(Quick::Wifi), bounds, 99., 201.));
        assert!(!hover_surface_contains(&panel, 2, &What::Quick(Quick::Wifi), bounds, 101., 201.));
        assert!(!hover_surface_contains(&panel, 1, &What::Calendar, bounds, 101., 201.));
    }

    #[test]
    fn a_stationary_screenshot_trigger_survives_a_resize_leave() {
        let p = Panel { what: What::Shot, monitor: 2, from: rect(380., 710., 200., 42.) };
        assert!(shot_trigger(&p, 2, Some(Slot::Bar(Island::Pill)), 450., 730.));
        assert!(shot_trigger(&p, 2, None, 450., 730.));
        assert!(!shot_trigger(&p, 2, None, 350., 730.));
        assert!(!shot_trigger(&p, 1, None, 450., 730.));
        assert!(!shot_trigger(&p, 2, Some(Slot::Bar(Island::Apps)), 450., 730.));
        assert!(!shot_trigger(&Panel { what: What::Player, ..p }, 2, None, 450., 730.));
    }
    #[test]
    fn tips_on_screenshot_tools_and_tray_buttons_belong_to_the_open_panel() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, ctx, e) = (state(), screen(1152.), Easel::new());
        st.stash.push(smooth_core::stash::StashKind::Image("picture.png".into()), 0, None);
        st.shot = Some(Shot { id: st.stash.items[0].id, until: Instant::now(), away: false });
        st.cfg.bar.tray_arrow = false;
        let mut icon = smooth_platform::tray::Icon::default();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        for (what, island) in [(What::Shot, Island::Pill), (What::Quick(Quick::Main), Island::Status)] {
            let p = Panel { what: what.clone(), monitor: 1, from: Rect::default() };
            for floating in [true, false] {
                st.cfg.bar.floating_panels = floating;
                assert_eq!(crate::overlay::grows_from(&st, &what, 1), (!floating).then_some(island));
                let bounds = crate::views::size(&st, &e.gfx.shared, ctx, &what);
                let out = e.draw(&st, ctx, bounds, |ui| crate::views::draw(ui, &what));
                let button = out.spots.iter().find(|s| s.tip.is_some() && matches!(s.act, Act::Edit(_) | Act::Tray(0))).unwrap();
                assert!(button.r.bottom() <= bounds.1 && button.r.right() <= bounds.0);
                assert!(hover_content(&p, 1, &what));
                assert!(!hover_content(&p, 2, &what));
                assert!(!hover_content(&p, 1, &What::Island(island)));
                assert!(!hover_content(&p, 1, &What::Calendar));
            }
        }
    }

    #[test]
    fn a_stationary_hover_can_become_ready_without_changing_its_owner() {
        use smooth_core::config::Previews;
        let mut st = crate::ui::tests::state();
        let app = Act::App("sheet".into());
        st.cfg.bar.previews = Previews::Always;
        assert!(!preview_ready(&st, 1, &app, true));
        for hwnd in [1, 2] {
            st.owner.insert(hwnd, "sheet".into());
            st.wins.push(wins::Win { hwnd, title: String::new(), aumid: String::new(), exe: String::new(), pid: 1, topmost: false, minimized: false, monitor: 1 });
            assert!(!preview_ready(&st, 1, &app, false));
            assert!(preview_ready(&st, 1, &app, true));
            st.cfg.bar.previews = Previews::Several;
            assert_eq!(preview_ready(&st, 1, &app, true), hwnd == 2);
        }
        st.away.push(2);
        assert!(!preview_ready(&st, 1, &app, true));
        st.cfg.bar.previews = Previews::Never;
        assert!(!preview_ready(&st, 1, &app, true));
    }
    #[test]
    fn preview_focus_follows_the_action_not_its_position_or_title() {
        assert_ne!(preview_owner(&Act::App("a".into())), preview_owner(&Act::App("b".into())));
        assert_ne!(preview_owner(&Act::One("a".into(), 7)), preview_owner(&Act::One("a".into(), 8)));
        assert_ne!(preview_owner(&Act::App("a".into())), preview_owner(&Act::One("a".into(), 7)));
        assert_eq!(preview_owner(&Act::None), None);
        let close = preview_control(&Act::CloseWindow(7)).unwrap();
        let reordered = [Act::Window(8), Act::CloseWindow(8), Act::Window(7), Act::CloseWindow(7)];
        assert_ne!(preview_control(&reordered[1]), Some(close));
        assert_eq!(preview_place(reordered.iter(), close), Some(Place::Chrome(3)));
        assert_eq!(preview_place(reordered[..3].iter(), close), None);
        let minimize = preview_control(&Act::Minimize(7, 42)).unwrap();
        assert_eq!(preview_place(reordered.iter(), minimize), None);
        assert_ne!(preview_control(&Act::Minimize(7, 43)), Some(minimize));
        assert_ne!(preview_control(&Act::Topmost(7, 42, true)), preview_control(&Act::Topmost(7, 45, true)));
        assert_ne!(preview_control(&Act::Window(7)), preview_control(&Act::Window(8)));
    }

    #[test]
    fn hovering_power_does_not_swallow_or_arm_system_shortcuts() {
        for child in [None, Some(&What::Menu(Menu::Power))] {
            assert!(system_access(child, false, false));
            assert!(!system_access(child, true, false));
            assert!(!system_access(child, false, true));
        }
        assert!(!system_access(Some(&What::Menu(Menu::PowerKeys)), false, false));
        assert!(!system_access(Some(&What::Menu(Menu::Letters)), false, false));
    }

    #[test]
    fn power_hover_waits_and_crossing_into_the_child_cancels_dismissal() {
        assert_eq!(power_delay(false, true, false), Some(300));
        assert_eq!(power_delay(false, false, false), None);
        assert_eq!(power_delay(true, true, false), None);
        assert_eq!(power_delay(true, false, false), Some(320));
        assert_eq!(power_delay(true, false, true), None);
    }
    #[test]
    fn preview_keyboard_pages_stop_at_both_ends() {
        for (key, at, to) in [(VK_LEFT, 0, 0), (VK_UP, 1, 1), (VK_RIGHT, 7, 8), (VK_LEFT, 8, 7), (VK_UP, 9, 5), (VK_DOWN, 7, 9), (VK_DOWN, 8, 8), (VK_RIGHT, 9, 9)] {
            assert_eq!(preview_neighbor(key, at, 4, 10), to);
        }
        for (key, page, to) in [(VK_PRIOR, 0, 0), (VK_NEXT, 5, 5), (VK_PRIOR, 5, 4), (VK_NEXT, 2, 3), (VK_HOME, 4, 0), (VK_END, 1, 5)] {
            assert_eq!(preview_destination(key, page, 6), Some(to));
        }
        assert_eq!(preview_destination(VK_END, 0, 1), Some(0));
        assert_eq!(preview_destination(VK_RETURN, 1, 6), None);
    }

    #[test]
    fn switcher_rows_follow_windows_not_button_indices() {
        let cards = [(7, rect(10.0, 50.0, 80.0, 60.0)), (8, rect(100.0, 50.0, 80.0, 60.0)), (12, rect(90.0, 120.0, 80.0, 60.0))];
        assert_eq!(switch_row(cards.into_iter(), 8, 1.0), Some(12));
        assert_eq!(switch_row(cards.into_iter(), 12, -1.0), Some(8));
        assert_eq!(switch_row(cards.into_iter(), 7, -1.0), None);
        assert_eq!(switch_row(cards.into_iter(), 10, 1.0), None);
    }
    #[test]
    fn a_whole_window_shows_after_a_rest_and_changes_at_once() {
        assert_eq!(peek_change(None, Some(1), true), Peek::Wait);
        assert_eq!(peek_change(Some(1), Some(1), true), Peek::Keep);
        assert_eq!(peek_change(Some(1), None, true), Peek::Gap);
        assert_eq!(peek_change(Some(1), Some(2), true), Peek::Switch);
        assert_eq!(peek_change(Some(2), None, false), Peek::End);
        assert_eq!(peek_change(None, None, true), Peek::Keep);
        assert_eq!(peek_change(None, None, false), Peek::Keep);
    }
    #[test]
    fn discrete_slider_keys_reach_every_stop_in_both_directions() {
        for (s, stops) in [(Slide::BorderWidth, 3), (Slide::Recent, 5), (Slide::BarText, 9), (Slide::StartHeight, 13), (Slide::ScreenSize(String::new()), 80)] {
            for at in 0..=stops {
                let to = |k| (slider_key(&s, at as f32 / stops as f32, k) * stops as f32).round() as i32;
                assert_eq!(to(VK_LEFT), (at - 1).max(0));
                assert_eq!(to(VK_RIGHT), (at + 1).min(stops));
                assert_eq!(to(VK_HOME), 0);
                assert_eq!(to(VK_END), stops);
            }
        }
    }
    #[test]
    fn switcher_matches_readings_of_displayed_names() {
        assert!(switch_filter("wx")("微信", ""));
        assert!(switch_filter("weixin")("App", "微信"));
        assert!(!switch_filter("weixin")("App", "Window 1"));
        assert!(switch_filter("edge")("Microsoft Edge", ""));
        assert!(switch_filter("")("", ""));
    }
    #[test]
    fn search_moves_through_the_full_list() {
        let page = crate::views::start::page_rows;
        assert_eq!(search_step(30, 2, VK_NEXT, page(637.)), Some(14));
        assert_eq!(search_step(30, 20, VK_PRIOR, page(221.)), Some(16));
        let search_step = |n, at, key| search_step(n, at, key, crate::views::start::ROWS);
        assert_eq!(search_step(0, 0, VK_DOWN), None);
        assert_eq!(search_step(0, 0, VK_END), None);
        assert_eq!(search_step(22, 9, VK_HOME), Some(0));
        assert_eq!(search_step(22, 9, VK_END), Some(21));
        assert_eq!(search_step(22, 6, VK_DOWN), Some(7));
        assert_eq!(search_step(22, 0, VK_UP), Some(21));
        assert_eq!(search_step(22, 21, VK_DOWN), Some(0));
        assert_eq!(search_step(22, 7, VK_NEXT), Some(14));
        assert_eq!(search_step(22, 20, VK_NEXT), Some(21));
        assert_eq!(search_step(22, 3, VK_PRIOR), Some(0));
    }
    #[test]
    fn right_enters_the_selected_results_actions_only_after_editing() {
        let mut t = TextBox::new("докер");
        assert!(at_end(&t));
        t.go(Move::Left, false);
        assert!(!at_end(&t));
        t.go(Move::End, true);
        assert!(!at_end(&t));
        assert!(!opens_result(&Act::Result(1), Role::Radio(true), 1));
        assert!(!opens_result(&Act::Result(0), Role::Button, 1));
        assert!(opens_result(&Act::Result(1), Role::Button, 1));
    }

    #[test]
    fn standalone_player_leaves_room_to_miss_controls_and_scroll_lyrics() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(1440.));
        st.track = Some(crate::state::tests::track("player", true));
        let dims = crate::views::size(&st, &e.gfx.shared, ctx, &What::Player);
        let mut out = e.draw(&st, ctx, dims, |ui| crate::views::draw(ui, &What::Player));
        assert!(player_gap(&out, 1., 1.));
        assert!(!out.spots.is_empty());
        for s in &out.spots {
            assert!(!player_gap(&out, s.r.x - 8., s.r.cy()));
            assert!(!player_gap(&out, s.r.cx(), s.r.bottom() + 8.));
        }
        out.body = Some((rect(0., dims.1, 100., 80.), 300.));
        assert!(!player_gap(&out, 30., dims.1 + 40.));
    }
    #[test]
    fn a_second_click_closes_what_has_grown_over_the_button() {
        let (at, soon, later) = ((500, 300), Duration::from_millis(200), Duration::from_secs(3));
        assert!(clicked_again(at, (502, 299), soon, false) && clicked_again(at, at, later, true));
        assert!(!clicked_again(at, at, later, false), "by now it is meant for what is there");
        assert!(!clicked_again(at, (540, 300), soon, true));
    }

    #[test]
    fn a_dragged_file_brings_one_window_forward_or_offers_all() {
        let look = util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        (st.main, st.bars) = (1, vec![1, 2]);
        let (bar, app) = (Slot::Bar(Island::Apps), Act::App("a".into()));
        st.cfg.bar.previews = smooth_core::config::Previews::Never;
        assert_eq!(reach(&st, 1, bar, &app), None, "nothing is started");
        for hwnd in [1, 2] {
            st.owner.insert(hwnd, "a".into());
            st.wins.push(wins::Win { hwnd, title: String::new(), aumid: String::new(), exe: String::new(), pid: 1, topmost: false, minimized: false, monitor: hwnd });
        }
        assert_eq!(reach(&st, 1, bar, &app), Some(Reach::Panel(What::Windows("a".into()))));
        assert_eq!(reach(&st, 1, Slot::Pop, &Act::Window(2)), Some(Reach::Window(2)));
        assert_eq!(reach(&st, 1, Slot::Pop, &Act::CloseWindow(2)), None);
        for slot in [Slot::Pop, Slot::Sheet] {
            assert_eq!(reach(&st, 1, slot, &Act::PreviewPage(3)), Some(Reach::Page(3)));
            assert_eq!(reach(&st, 1, slot, &Act::Minimize(2, 1)), None);
        }
        assert_eq!(reach(&st, 1, bar, &Act::PreviewPage(1)), None);
        st.cfg.bar.apps_on = smooth_core::config::AppsOn::Own;
        assert_eq!(reach(&st, 1, bar, &app), Some(Reach::Window(1)));
        // Those without room on the bar come out, and the desktop.
        let more = What::Widget(Island::Apps);
        assert_eq!(reach(&st, 1, bar, &Act::Toggle(more.clone())), Some(Reach::Panel(more)));
        for slot in [bar, Slot::Pop] {
            assert_eq!(reach(&st, 1, slot, &Act::Toggle(What::BarFolder(3))), Some(Reach::Panel(What::BarFolder(3))));
        }
        assert_eq!(reach(&st, 1, Slot::Pop, &app), Some(Reach::Window(1)));
        assert_eq!(reach(&st, 1, Slot::Bar(Island::Status), &Act::ShowDesktop), Some(Reach::Desktop));
    }

    #[test]
    fn win_b_skips_controls_and_hidden_icons() {
        let controls = [(Place::Chrome(0), &Act::Wifi(true))];
        assert_eq!(first_tray(controls.into_iter()), None);
        let icons = [(Place::Chrome(1), &Act::Tray(3)), (Place::Chrome(2), &Act::Tray(6))];
        assert_eq!(first_tray(controls.into_iter().chain(icons)), Some(Place::Chrome(1)));
    }

    #[test]
    fn a_key_opens_its_panel_where_the_pointer_is() {
        let (start, home, clips) = (What::Start, What::Home, What::Clips);
        assert_eq!(answer(None, &start, 1, true), Answer::Open);
        assert_eq!(answer(Some((&start, 1)), &start, 1, true), Answer::Close);
        assert_eq!(answer(Some((&start, 1)), &start, 2, true), Answer::Move);
        // The Windows key closes whatever is open, but only on its own screen.
        assert_eq!(answer(Some((&home, 1)), &start, 1, true), Answer::Close);
        assert_eq!(answer(Some((&home, 1)), &start, 2, true), Answer::Move);
        assert_eq!(answer(Some((&start, 1)), &clips, 1, false), Answer::Open);
        assert_eq!(answer(Some((&clips, 1)), &clips, 2, false), Answer::Move);
    }

    #[test]
    fn blank_switcher_clicks_cancel_but_controls_keep_their_actions() {
        let switcher = Some(&What::Switcher);
        assert!(beside(switcher, None) && beside(switcher, Some((Slot::Bar(Island::Apps), Some(Place::Chrome(0))))));
        assert!(beside(switcher, Some((Slot::Sheet, None))), "padding, gaps and empty filter results");
        assert!(!beside(switcher, Some((Slot::Sheet, Some(Place::Chrome(0))))), "window tile or close button");
        assert!(!beside(Some(&What::Clips), Some((Slot::Sheet, None))));
        assert!(!beside(None, None) && !beside(Some(&What::Start), None));
    }
    #[test]
    fn switcher_counts_notches_but_not_touchpad_inertia() {
        let mut steps = smooth_core::wheel::Steps::default();
        let now = Instant::now();
        let mut turn = |delta, fine, ms| switch_turn(&mut steps, win::Wheel { delta, fine }, now + Duration::from_millis(ms));
        assert_eq!(turn(-240, false, 0), 2);
        assert_eq!(turn(120, false, 5), -1);
        assert_eq!(turn(-60, true, 10), 0);
        assert_eq!(turn(-60, true, 20), 1);
        assert_eq!(turn(-480, true, 30), 0);
        assert_eq!(turn(240, true, 40), -1);
        assert_eq!(turn(360, true, 300), -1);
    }
    #[test]
    fn switcher_ignores_still_cursor_until_it_moves() {
        let mut origin = Some((500, 300));
        assert!(!pointer_moved(&mut origin, (500, 300)));
        assert!(!pointer_moved(&mut origin, (504, 297)));
        assert_eq!(origin, Some((500, 300)));
        assert!(pointer_moved(&mut origin, (505, 300)));
        assert_eq!(origin, None);
        assert!(pointer_moved(&mut origin, (500, 300)));
    }
}
