//! A piece of glass together with what is in it. Painting happens only here; everything that
//! moves is handed to the compositor.
use crate::state::{Act, Field, State, Tab, What};
use crate::ui::{draw_sprite, Ctx, Drawn, Out, Spot, Sprite, Ui};
use crate::views;
use smooth_compose::glass::{fade, go, scale, zoom};
use smooth_compose::parts::{glide, push, soft_edges, Caret, Frame, Lens, Marquee, Verse, Wave};
use smooth_compose::play;
use smooth_compose::{Gfx, Glass, GlassStyle, Layer, Shape};
use smooth_core::color::Color;
use smooth_core::config::{Edge, Island};
use smooth_core::date::Date;
use smooth_core::start::{Target, Tile, Zone};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Spring};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// What painting needs to know.
pub struct Cx<'a> {
    pub gfx: &'a Rc<Gfx>,
    pub st: &'a State,
    pub motion: Motion,
    pub ctx: Ctx,
    pub scale: f32,
    pub lens: &'a Lens,
}

const TILE: f32 = 480.0;
/// Where strip `i` begins and how high it is. It ends on a whole pixel, or two strips would share one,
/// and what is translucent would show a line there.
fn strip(i: i32, total: f32, k: f32) -> (f32, f32) {
    let tile = tile(k);
    let y = i as f32 * tile;
    // A hair less than whole pixels, as layers round up.
    (y, (tile - 0.01 / k).min(total - y).max(1.0))
}
fn tile(k: f32) -> f32 {
    (TILE * k).round() / k
}
/// How long a list goes on after a finger has pushed it, in seconds: by then it has lost two thirds of its speed.
const PUSHED: f32 = 0.3;
/// How wide the edge is that a list can be dragged by.
const GRIP: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollList {
    Body,
    Day(Date),
}

pub fn thumb_position(height: f32, total: f32, offset: f32) -> (f32, f32) {
    let limit = (total - height).max(0.);
    let h = (height * height / total.max(1.)).max(24.).min(height);
    ((height - h) * offset.clamp(0., limit) / limit.max(f32::EPSILON), h)
}

pub fn px(r: Rect, k: f32) -> Rect {
    let (x, y) = ((r.x * k).round(), (r.y * k).round());
    rect(x, y, (r.right() * k).round() - x, (r.bottom() * k).round() - y)
}

/// One of the clickable places of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Chrome(usize),
    Body(usize),
    /// In the list of the day.
    Day(usize),
}

/// Leave four units around the icon for the folder's shadow.
const DRAG_SIZE: f32 = views::start::MAX_ICON_SIZE + 8.0;

/// One small layer follows the pointer without repainting the grid. Losing capture drops it too.
pub struct DragIcon {
    host: ContainerVisual,
    layer: Layer,
}

impl DragIcon {
    pub fn grouping(&self, on: bool, motion: Motion) {
        let _ = fade(&self.layer.visual, None, if on { 0.0 } else { 0.85 }, motion.content_in(), Duration::ZERO);
    }

    pub fn move_to(&self, x: f32, y: f32, scale: f32) {
        let half = DRAG_SIZE / 2.0;
        let _ = self.layer.visual.SetOffset(Vector3 { X: ((x - half) * scale).round(), Y: ((y - half - 10.0) * scale).round(), Z: 0.0 });
    }
}

impl Drop for DragIcon {
    fn drop(&mut self) {
        let _ = self.host.Children().and_then(|c| c.Remove(&self.layer.visual));
    }
}

/// The scrolled part. It is painted in strips, and only the ones near the view exist.
struct Body {
    clip: ContainerVisual,
    scroller: ContainerVisual,
    strips: BTreeMap<i32, Layer>,
    /// Only during a drag. The tile and its label travel together in the scroller.
    pins: HashMap<Tile, (Layer, Rect, bool)>,
    hover: Frame,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    /// The mark that shows how far down the list is.
    thumb: SpriteVisual,
    persistent: bool,
    /// The pointer is at it, so it stays in sight and can be dragged.
    held: bool,
    area: Rect,
    total: f32,
    scroll: f32,
    /// What was brought into the middle last.
    centre: Option<Rect>,
    /// A finger has pushed it: when, from where, how fast, and how it comes to rest.
    pushed: Option<(Instant, f32, f32, Spring)>,
    /// Whose list it is, if it is the list of a day.
    day: Option<Date>,
    out: Out,
}

/// What shows where the pointer is: a light, or a frame in a contrast theme.
fn hover(cx: &Cx, area: (f32, f32)) -> Result<Frame> {
    let pal = &cx.st.pal;
    match pal.edge {
        Some(_) => Frame::new(cx.gfx, area, (2.0 * cx.scale).round(), pal.accent),
        None => Frame::new(cx.gfx, area, 0.0, pal.glow),
    }
}

impl Body {
    fn new(cx: &Cx, host: &ContainerVisual, area: Rect, total: f32, day: Option<Date>) -> Result<Body> {
        let c = &cx.gfx.compositor;
        let k = cx.scale;
        let a = px(area, k);
        let clip = c.CreateContainerVisual()?;
        clip.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        clip.SetSize(Vector2 { X: a.w, Y: a.h })?;
        clip.SetClip(&c.CreateInsetClip()?)?;
        let scroller = c.CreateContainerVisual()?;
        clip.Children()?.InsertAtTop(&scroller)?;
        let hover = hover(cx, (a.w, total * k))?;
        scroller.Children()?.InsertAtTop(&hover.visual)?;
        let thumb = c.CreateSpriteVisual()?;
        thumb.SetBrush(&c.CreateColorBrushWithColor(smooth_compose::glass::ui_color(cx.st.pal.faint))?)?;
        let persistent = cx.st.cfg.look.scrollbars && total > area.h;
        thumb.SetOpacity(persistent as u8 as f32)?;
        clip.Children()?.InsertAtTop(&thumb)?;
        host.Children()?.InsertAtTop(&clip)?;
        Ok(Body {
            clip,
            scroller,
            strips: BTreeMap::new(),
            pins: HashMap::new(),
            hover,
            ring: None,
            focus: None,
            caret: None,
            thumb,
            persistent,
            held: false,
            area,
            total,
            scroll: 0.0,
            centre: None,
            pushed: None,
            day,
            out: Out::default(),
        })
    }
    fn paint(&mut self, cx: &Cx, w: &What, again: bool) -> Result<()> {
        let k = cx.scale;
        let tile = tile(k);
        let last = ((self.total / tile).ceil() as i32 - 1).max(0);
        // All that comes past on the way.
        let (top, end) = self.pushed.filter(|p| p.0.elapsed().as_secs() < 2).map_or((self.scroll, self.scroll), |p| (p.1.min(self.scroll), p.1.max(self.scroll)));
        let from = (((top - tile * 0.5) / tile).floor() as i32).clamp(0, last);
        let to = (((end + self.area.h + tile * 0.5) / tile).floor() as i32).clamp(0, last);
        let kids = self.scroller.Children()?;
        self.strips.retain(|i, l| {
            let keep = (from - !again as i32..=to + !again as i32).contains(i);
            if !keep {
                let _ = kids.Remove(&l.visual);
            }
            keep
        });
        for i in from..=to {
            if self.strips.contains_key(&i) && !again {
                continue;
            }
            let (y, h) = strip(i, self.total, k);
            let fresh = !self.strips.contains_key(&i);
            if fresh {
                self.strips.insert(i, cx.gfx.layer()?);
            }
            let l = &self.strips[&i];
            let out = &mut self.out;
            l.paint(self.area.w, h, k, |p| {
                p.inner(rect(0.0, -y, self.area.w, self.total), |p| {
                    let mut ui = Ui::new(p, cx.st, cx.ctx);
                    if self.day.is_some() {
                        views::day(&mut ui);
                    } else {
                        views::body(&mut ui, w);
                    }
                    *out = ui.out;
                })
            })?;
            if fresh {
                let top = (y * k).round();
                l.visual.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
                if self.limit() > 0.0 {
                    soft_edges(cx.gfx, l, &self.scroller.cast()?, top, self.area.h * k, self.total * k, 26.0 * k)?;
                }
                kids.InsertAtBottom(&l.visual)?;
            }
        }
        if !self.pins.is_empty() || !self.out.pin_cells.is_empty() && cx.st.pin_drag.is_some() {
            self.moving_pins(cx, w)?;
        }
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, (self.area.w * k, self.total * k), (2.0 * k).round(), cx.st.pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * k, cx.motion.follow(), Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    kids.Remove(&f.visual)?;
                }
            }
        }
        match (self.out.caret, &self.caret) {
            (Some(r), Some(c)) => c.place(px(r, k))?,
            (Some(r), None) => {
                let c = Caret::new(cx.gfx, cx.st.pal.accent)?;
                kids.InsertAtTop(&c.visual)?;
                c.place(px(r, k))?;
                self.caret = Some(c);
            }
            (None, _) => {
                if let Some(c) = self.caret.take() {
                    kids.Remove(&c.visual)?;
                }
            }
        }
        Ok(())
    }
    /// Keep in the middle what belongs there. A list that has only just come begins with it.
    fn middle(&mut self, cx: &Cx, w: &What) -> Result<()> {
        let before = std::mem::replace(&mut self.centre, self.out.centre);
        let Some(r) = self.centre.filter(|_| before != self.centre) else { return Ok(()) };
        let to = (r.cy() - self.area.h / 2.0).clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.scroll = to;
        self.paint(cx, w, false)?;
        let spring = cx.motion.follow().filter(|_| before.is_some()).map(|s| Spring::new(s.omega * 0.6, 1.0));
        glide(&self.scroller, 0.0, -(to * cx.scale).round(), spring)?;
        self.mark(cx.scale, spring)
    }
    fn moving_pins(&mut self, cx: &Cx, w: &What) -> Result<()> {
        let kids = self.scroller.Children()?;
        let mut old = std::mem::take(&mut self.pins);
        if let Some(d) = cx.st.pin_drag.as_ref().filter(|d| d.folder.is_some() == matches!(w, What::StartFolder(_))) {
            for (i, tile) in d.tiles.iter().enumerate() {
                if i == d.from {
                    continue;
                }
                let Some(&cell) = self.out.pin_cells.get(d.position(i)) else { continue };
                if cell.bottom() < self.scroll - cell.h || cell.y > self.scroll + self.area.h + cell.h {
                    continue;
                }
                let r = px(cell, cx.scale);
                let group = d.target == Target::Group(i);
                let previous = old.remove(tile);
                let fresh = previous.is_none();
                let (layer, prev, was_group) = match previous {
                    Some(l) => l,
                    None => {
                        let l = cx.gfx.layer()?;
                        kids.InsertAtTop(&l.visual)?;
                        let start = px(self.out.pin_cells.get(i).copied().unwrap_or(cell), cx.scale);
                        glide(&l.visual, start.x, start.y, None)?;
                        l.visual.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: r.h / 2.0, Z: 0.0 })?;
                        (l, start, false)
                    }
                };
                if fresh || was_group != group || layer.stale() || prev.w != r.w || prev.h != r.h {
                    layer.paint(cell.w, cell.h, cx.scale, |p| {
                        let ui = Ui::new(p, cx.st, cx.ctx);
                        views::start::paint_tile(&ui, ui.p.area(), tile, d.preview(i));
                    })?;
                }
                if prev != r {
                    glide(&layer.visual, r.x, r.y, cx.motion.follow())?;
                }
                if group && !was_group {
                    scale(&layer.visual, Some(0.62), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                    fade(&layer.visual, Some(0.45), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                }
                self.pins.insert(tile.clone(), (layer, r, group));
            }
        }
        for (layer, ..) in old.into_values() {
            kids.Remove(&layer.visual)?;
        }
        Ok(())
    }

    /// Scroll no further than it takes to see all of `r`.
    fn show(&mut self, cx: &Cx, w: &What, r: Rect) -> Result<()> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        // Clear of the edges, where everything fades. At the top the heading above it comes along.
        const EDGE: f32 = 24.0;
        if r.y < 60.0 {
            self.go(cx, w, 0.0, spring)
        } else if r.y - EDGE < self.scroll {
            self.go(cx, w, r.y - EDGE, spring)
        } else if r.bottom() + EDGE > self.scroll + self.area.h {
            self.go(cx, w, r.bottom() + EDGE - self.area.h, spring)
        } else {
            Ok(())
        }
    }
    fn limit(&self) -> f32 {
        (self.total - self.area.h).max(0.0)
    }
    /// Put the mark on the right edge where the scrolling has got to.
    fn mark(&self, k: f32, spring: Option<Spring>) -> Result<()> {
        let (y, h) = self.marked();
        let w = if self.held { 6.0 } else { 3.0 };
        self.thumb.SetSize(Vector2 { X: (w * k).round(), Y: h * k })?;
        glide(&self.thumb, ((self.area.w - w - 1.0) * k).round(), y * k, spring)
    }
    /// Where the mark is, and how long.
    fn marked(&self) -> (f32, f32) {
        thumb_position(self.area.h, self.total, self.scroll)
    }
    fn go(&mut self, cx: &Cx, w: &What, to: f32, spring: Option<Spring>) -> Result<()> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        (self.scroll, self.pushed) = (to, None);
        self.paint(cx, w, false)?;
        glide(&self.scroller, 0.0, -(to * cx.scale).round(), spring)?;
        self.mark(cx.scale, spring)?;
        self.glimpse(cx)
    }
    /// Go on as fast as a finger has pushed it, slower and slower, and no further than there is.
    fn push(&mut self, cx: &Cx, w: &What, speed: f32) -> Result<()> {
        let (was, to) = (self.scroll, (self.scroll + speed * PUSHED).clamp(0.0, self.limit()));
        if (to - was).abs() < 1.0 || cx.motion.reduced {
            return Ok(());
        }
        // With this one it neither jerks when the finger lifts nor runs over the end.
        let spring = Spring::new(speed / (to - was), 1.0);
        (self.scroll, self.pushed) = (to, Some((Instant::now(), was, speed, spring)));
        self.paint(cx, w, false)?;
        push(&self.scroller, -(to * cx.scale).round(), -speed * cx.scale, spring)?;
        self.mark(cx.scale, Some(spring))?;
        self.glimpse(cx)
    }
    /// A finger has come down on it. If it is still on its way, it stays where it is.
    fn stop(&mut self, cx: &Cx, w: &What) -> Result<bool> {
        let Some((since, from, speed, spring)) = self.pushed else { return Ok(false) };
        let at = spring.sample(from, speed, self.scroll, since.elapsed().as_secs_f32()).0;
        let far = (at - self.scroll).abs() > 2.0;
        if far {
            self.go(cx, w, at, None)?;
        }
        self.pushed = None;
        Ok(far)
    }
    /// Show for a moment where we are.
    fn glimpse(&self, cx: &Cx) -> Result<()> {
        if self.held || self.persistent {
            return Ok(());
        }
        let a = cx.gfx.compositor.CreateScalarKeyFrameAnimation()?;
        for (t, v) in [(0.1, 1.0), (0.6, 1.0), (1.0, 0.0)] {
            a.InsertKeyFrame(t, v)?;
        }
        a.SetDuration(smooth_compose::glass::span(Duration::from_millis(900)))?;
        self.thumb.StartAnimation(h!("Opacity"), &a)
    }
    /// Begin where the page before this one had got to.
    fn resume(&mut self, cx: &Cx, w: &What, at: f32) -> Result<()> {
        self.scroll = at.clamp(0.0, self.limit());
        self.paint(cx, w, false)?;
        glide(&self.scroller, 0.0, -(self.scroll * cx.scale).round(), None)?;
        self.mark(cx.scale, None)
    }
}

/// A sprite on screen. A picture has two parts: the outer one glides to its place and grows under
/// the pointer, the picture inside gives way and hops.
struct Live {
    sprite: Sprite,
    pic: Option<(ContainerVisual, Layer)>,
    dot: Option<Frame>,
    /// On the picture, and a part of it, so it grows and hops along. Painted apart, for it reaches over the edge.
    badge: Option<Layer>,
}
impl Live {
    fn wear(&mut self, cx: &Cx, s: &Sprite) -> Result<()> {
        let Some((_, l)) = &self.pic else { return Ok(()) };
        let Some(b) = &s.badge else {
            return self.badge.take().map_or(Ok(()), |old| l.visual.Children()?.Remove(&old.visual));
        };
        let new = self.badge.is_none();
        if new {
            let v = cx.gfx.layer()?;
            l.visual.Children()?.InsertAtTop(&v.visual)?;
            self.badge = Some(v);
        }
        let Some(v) = &self.badge else { return Ok(()) };
        let (k, at) = (cx.scale, b.place_on_bar(s.r, cx.st.edge_for(cx.ctx.monitor, Island::Apps)));
        if new || self.sprite.badge != s.badge || self.sprite.r.w != s.r.w || v.stale() {
            v.paint(at.w, at.h, k * 2.0, |p| b.draw(p, p.area()))?;
            v.stretch()?;
            v.visual.SetSize(Vector2 { X: at.w * k, Y: at.h * k })?;
        }
        v.visual.SetOffset(Vector3 { X: ((at.x - s.r.x) * k).round(), Y: ((at.y - s.r.y) * k).round(), Z: 0.0 })
    }
}

/// What a finger does to a list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pull {
    /// It has come down.
    Stop,
    By(f32),
    /// Lifted while it was moving this fast.
    Push(f32),
}

/// What can happen to a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Poke {
    Down,
    Up,
    /// So many units high.
    Hop(f32),
    Dip,
}
/// How far a hop goes when something opens, and when it only comes to the front.
pub const LEAP: f32 = 15.0;
pub const STEP: f32 = 6.0;

/// One content of the glass. Another panel is a new page fading in; another list under the
/// same chrome keeps this page and cross-fades only the list.
pub struct Page {
    root: ContainerVisual,
    above: ContainerVisual,
    chrome: Layer,
    size: Rect,
    body: Option<Body>,
    /// Return from a notification to the same part of the list.
    list_scroll: Option<(Tab, f32)>,
    /// The list of the day, which scrolls apart from the other one.
    day: Option<Body>,
    hover: Option<Frame>,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    wave: Option<(Rect, Color, Wave)>,
    marquee: Option<(Rect, String, Marquee)>,
    verse: Option<(Rect, String, Verse)>,
    sprites: HashMap<String, Live>,
    /// On their way out: from where to take them, and when.
    gone: Vec<(ContainerVisual, Visual, Instant)>,
    turned: bool,
    /// Follows the pointer, so it is not told where to be.
    pub held: Option<String>,
    zoomed: Option<String>,
    pub out: Out,
}

/// DWM draws live pictures above our visuals. Start just inside the selected
/// tile instead of gliding behind another picture on the way there.
fn ring_motion(at: Option<Rect>, target: Rect, k: f32, has_thumbs: bool, follow: Option<Spring>) -> (Option<Rect>, Option<Spring>) {
    if !has_thumbs {
        return (None, follow);
    }
    if follow.is_none() || at.is_none() || at == Some(target) || target.w.min(target.h) <= 10. * k {
        return (None, None);
    }
    (Some(target.inset(3. * k, 3. * k)), follow)
}

impl Page {
    fn new(cx: &Cx, glass: &Glass) -> Result<Page> {
        let c = &cx.gfx.compositor;
        let (root, above) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let chrome = cx.gfx.layer()?;
        root.Children()?.InsertAtTop(&chrome.visual)?;
        glass.content.Children()?.InsertAtTop(&root)?;
        glass.above.Children()?.InsertAtTop(&above)?;
        Ok(Page {
            root,
            above,
            chrome,
            size: Rect::default(),
            body: None,
            list_scroll: None,
            day: None,
            hover: None,
            ring: None,
            focus: None,
            caret: None,
            wave: None,
            marquee: None,
            verse: None,
            sprites: HashMap::new(),
            gone: vec![],
            turned: false,
            held: None,
            zoomed: None,
            out: Out::default(),
        })
    }

    fn drop_part(&self, v: &impl Interface) {
        if let Ok(v) = v.cast::<Visual>() {
            let _ = self.root.Children().and_then(|c| c.Remove(&v));
        }
    }

    /// The scrolled part a place is in.
    fn part(&self, p: Place) -> Option<&Body> {
        match p {
            Place::Chrome(_) => None,
            Place::Body(_) => self.body.as_ref(),
            Place::Day(_) => self.day.as_ref(),
        }
    }
    pub fn body_scroll(&self) -> f32 {
        self.body.as_ref().map_or(0.0, |b| b.scroll)
    }

    /// Put a scrolled part where the chrome has left room for it. It stays where it was scrolled to,
    /// unless it shows something else now.
    fn lay(&mut self, cx: &Cx, w: &What, was: Option<Body>, room: Option<(Rect, f32)>, day: Option<Date>, swap: bool) -> Result<Option<Body>> {
        let Some((area, total)) = room else {
            match was {
                Some(b) if swap => self.retire(cx, b)?,
                Some(b) => self.drop_part(&b.clip),
                None => {}
            }
            return Ok(None);
        };
        let mut b = match was {
            Some(b) if !swap && b.area == area && b.total == total && b.day == day && b.persistent == (cx.st.cfg.look.scrollbars && total > area.h) => b,
            was => {
                let mut b = Body::new(cx, &self.root, area, total, day)?;
                if swap {
                    let tab = match w {
                        What::Home => views::home::tab(cx.st),
                        What::Widget(Island::Notifications) => Some(Tab::Notes),
                        What::Widget(Island::Todos) => Some(Tab::Todo),
                        _ => None,
                    };
                    let reader = tab.filter(|t| match t {
                        Tab::Notes => cx.st.reading().is_some(),
                        Tab::Todo => cx.st.todo_detail().is_some(),
                        _ => false,
                    });
                    if let Some(t) = reader {
                        self.list_scroll = was.as_ref().map(|old| (t, old.scroll));
                    } else if let Some((_, y)) = self.list_scroll.take().filter(|(t, _)| Some(*t) == tab) {
                        b.scroll = y.clamp(0.0, b.limit());
                        glide(&b.scroller, 0.0, -(b.scroll * cx.scale).round(), None)?;
                    }
                    fade(&b.clip, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    if let Some(old) = was {
                        self.retire(cx, old)?;
                    }
                } else if let Some(old) = was {
                    self.drop_part(&old.clip);
                    b.scroll = if old.day == day { old.scroll.clamp(0.0, b.limit()) } else { 0.0 };
                    glide(&b.scroller, 0.0, -(b.scroll * cx.scale).round(), None)?;
                } else if let Some(y) = cx.st.settings_scroll.filter(|_| matches!(w, What::Settings(_))) {
                    b.scroll = y.clamp(0.0, b.limit());
                    glide(&b.scroller, 0.0, -(b.scroll * cx.scale).round(), None)?;
                }
                // It must be in its place before it is seen for the first time.
                b.mark(cx.scale, None)?;
                b
            }
        };
        b.paint(cx, w, true)?;
        if let Some(id) = cx.st.reveal_section.filter(|_| matches!(w, What::Start)) {
            if let Some(heading) = b.out.spots.iter().find(|s| matches!(s.act, Act::EditSection(n) if n == id)).map(|s| s.r) {
                b.show(cx, w, heading)?;
            }
        }
        b.middle(cx, w)?;
        Ok(Some(b))
    }

    /// The list that was there fades out under the new one, then goes.
    fn retire(&mut self, cx: &Cx, old: Body) -> Result<()> {
        let out = cx.motion.content_out();
        fade(&old.clip, None, 0.0, out, Duration::ZERO)?;
        self.gone.push((self.root.clone(), old.clip.cast()?, Instant::now() + out));
        Ok(())
    }

    /// `at`: the glass' target in units of the interface. `swap`: another list under the same
    /// chrome, so the list cross-fades and starts at its top, however alike the two lists are.
    fn paint(&mut self, cx: &Cx, glass: &Glass, w: &What, at: Rect, swap: bool) -> Result<()> {
        let k = cx.scale;
        let p = px(at, k);
        if (p.w, p.h) != (self.size.w, self.size.h) {
            self.size = p;
            glass.pin(&self.root, p.w, p.h)?;
            glass.pin(&self.above, p.w, p.h)?;
            // These are as large as the page.
            for f in [self.hover.take(), self.ring.take(), self.focus.take()].into_iter().flatten() {
                self.drop_part(&f.visual);
            }
        }
        // An island a little different: the new picture is there before the old one goes, so what is in both does not move.
        let soft = swap && matches!(w, What::Island(_)) && !cx.motion.content_in().is_zero();
        if soft {
            let new = cx.gfx.layer()?;
            self.root.Children()?.InsertAbove(&new.visual, &self.chrome.visual)?;
            let old = std::mem::replace(&mut self.chrome, new);
            fade(&self.chrome.visual, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
            self.part_out(cx, old.visual.cast()?, true)?;
        }
        let mut out = Out::default();
        self.chrome.paint(at.w, at.h, k, |p| {
            let mut ui = Ui::new(p, cx.st, cx.ctx);
            views::draw(&mut ui, w);
            out = ui.out;
        })?;
        self.out = out;
        self.parts(cx, soft)?;
        self.sprites(cx)?;
        let (body, day) = (self.body.take(), self.day.take());
        self.body = self.lay(cx, w, body, self.out.body, None, swap)?;
        self.day = self.lay(cx, w, day, self.out.day, Some(cx.st.day), false)?;
        if swap {
            // Places have new numbers: no frame may stay on the place it had.
            self.hover(cx, None)?;
            self.focus(cx, w, None)?;
        }
        Ok(())
    }

    /// Only on arrival, never when an icon finishes loading or the page repaints.
    fn pulse_card(&mut self, cx: &Cx, w: &What, at: Rect) -> Result<()> {
        use smooth_core::config::Corner;
        if *w != What::Note || !cx.st.cfg.alerts.pulse || matches!(cx.st.notice_corner(), Corner::Off | Corner::TopIsland) || cx.motion.reduced || cx.st.saving() || cx.st.pal.edge.is_some() {
            return Ok(());
        }
        let (p, k) = (self.size, cx.scale);
        let f = Frame::new(cx.gfx, (p.w, p.h), (2. * k).round(), cx.st.pal.accent)?;
        f.go_at_opacity(rect(0., 0., p.w, p.h), views::radius(cx.st, w, at.h) * k, None, Duration::ZERO, 0.65)?;
        let (fade, wait) = (Duration::from_millis(700), Duration::from_millis(200));
        f.hide_after(fade, wait)?;
        self.root.Children()?.InsertAtTop(&f.visual)?;
        self.gone.push((self.root.clone(), f.visual.cast()?, Instant::now() + wait + fade));
        Ok(())
    }
    /// Take a part away. `soft`: while another one comes in its place.
    fn part_out(&mut self, cx: &Cx, v: Visual, soft: bool) -> Result<()> {
        if !soft {
            self.drop_part(&v);
            return Ok(());
        }
        let time = cx.motion.content_in();
        fade(&v, None, 0.0, time, time.mul_f32(0.5))?;
        self.gone.push((self.root.clone(), v, Instant::now() + time.mul_f32(1.5)));
        Ok(())
    }

    fn parts(&mut self, cx: &Cx, soft: bool) -> Result<()> {
        let (k, pal, kids) = (cx.scale, &cx.st.pal, self.root.Children()?);
        let area = (self.size.w, self.size.h);
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, area, (2.0 * k).round(), pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                let frame = self.ring.as_ref().unwrap();
                let target = px(r, k);
                let (from, spring) = ring_motion(frame.at(), target, k, !self.out.thumbs.is_empty(), cx.motion.follow());
                frame.go_from(from, target, q * k, spring, Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    self.drop_part(&f.visual);
                }
            }
        }
        match self.out.wave {
            Some((r, c)) => {
                let r = px(r, k);
                match &mut self.wave {
                    Some((at, col, w)) if *at == r => {
                        if *col != c {
                            *col = c;
                            w.color(cx.gfx, c)?;
                        }
                    }
                    _ => {
                        if let Some(w) = self.wave.take() {
                            self.part_out(cx, w.2.visual.cast()?, soft)?;
                        }
                        let w = Wave::new(cx.gfx, r, c)?;
                        if soft {
                            fade(&w.visual, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        }
                        kids.InsertAtTop(&w.visual)?;
                        self.wave = Some((r, c, w));
                    }
                }
            }
            None => {
                if let Some(w) = self.wave.take() {
                    self.part_out(cx, w.2.visual.cast()?, soft)?;
                }
            }
        }
        match self.out.marquee.clone() {
            Some((r, t, s)) => {
                let r = px(r, k);
                if self.marquee.as_ref().is_none_or(|m| m.0 != r || m.1 != t) {
                    if let Some(m) = self.marquee.take() {
                        self.part_out(cx, m.2.visual.cast()?, soft)?;
                    }
                    let m = Marquee::new(cx.gfx, r, k, &t, s)?;
                    if soft {
                        fade(&m.visual, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    }
                    kids.InsertAtTop(&m.visual)?;
                    self.marquee = Some((r, t, m));
                }
            }
            None => {
                if let Some(m) = self.marquee.take() {
                    self.part_out(cx, m.2.visual.cast()?, soft)?;
                }
            }
        }
        match self.out.verse.clone() {
            Some((r, t, s)) => {
                let r = px(r, k);
                if self.verse.as_ref().is_none_or(|v| v.0 != r) {
                    if let Some(v) = self.verse.take() {
                        self.part_out(cx, v.2.visual.cast()?, soft)?;
                    }
                    let v = Verse::new(cx.gfx, r)?;
                    if soft {
                        fade(&v.visual, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    }
                    kids.InsertAtTop(&v.visual)?;
                    self.verse = Some((r, String::new(), v));
                }
                // Another theme writes the same words anew.
                let now = format!("{t}\n{:?}", s.color);
                if let Some(v) = self.verse.as_mut().filter(|v| v.1 != now) {
                    let (on, time) = cx.motion.verse();
                    v.2.show(cx.gfx, k, &t, s, on, time)?;
                    v.1 = now;
                }
            }
            None => {
                if let Some(v) = self.verse.take() {
                    self.part_out(cx, v.2.visual.cast()?, soft)?;
                }
            }
        }
        match self.out.caret {
            Some(r) => {
                if self.caret.is_none() {
                    let c = Caret::new(cx.gfx, pal.accent)?;
                    kids.InsertAtTop(&c.visual)?;
                    self.caret = Some(c);
                }
                self.caret.as_ref().unwrap().place(px(r, k))?;
            }
            None => {
                if let Some(c) = self.caret.take() {
                    self.drop_part(&c.visual);
                }
            }
        }
        Ok(())
    }

    /// Match the sprites on screen with the ones the view declared: move, change, add, remove.
    fn sprites(&mut self, cx: &Cx) -> Result<()> {
        let k = cx.scale;
        let kids = self.above.Children()?;
        let list = std::mem::take(&mut self.out.sprites);
        let first = self.sprites.is_empty();
        let mut old = std::mem::take(&mut self.sprites);
        // A single longer label can cover a neighbour at its old position.
        let is_title = |s: &Sprite| matches!(s.draw, Drawn::Title(..));
        let old_any = old.values().any(|l| is_title(&l.sprite));
        let new_any = list.iter().any(is_title);
        let resized = list.iter().filter(|s| is_title(s)).any(|s| old.get(&s.key).is_none_or(|l| l.sprite.r.w != s.r.w));
        let reflow = old_any != new_any || resized;
        let follow = cx.motion.follow().filter(|_| !reflow);
        for s in &list {
            let r = px(s.r, k);
            let was = old.remove(&s.key);
            let fresh = was.is_none();
            let mut live = was.unwrap_or(Live { sprite: s.clone(), pic: None, dot: None, badge: None });
            let q = r.h / 2.0;
            match &s.draw {
                Drawn::Dot(col) => {
                    if live.dot.is_none() {
                        let f = Frame::new(cx.gfx, (self.size.w * 4.0, self.size.h * 2.0), 0.0, *col)?;
                        kids.InsertAtBottom(&f.visual)?;
                        live.dot = Some(f);
                    }
                    let d = live.dot.as_ref().unwrap();
                    if live.sprite.draw != s.draw {
                        d.color(cx.gfx, *col)?;
                    }
                    d.go(r, q, follow, cx.motion.content_in())?;
                }
                _ => {
                    let changed = live.sprite.draw != s.draw || live.sprite.r.w != s.r.w || live.sprite.r.h != s.r.h;
                    if live.pic.is_none() {
                        let (holder, l) = (cx.gfx.compositor.CreateContainerVisual()?, cx.gfx.layer()?);
                        holder.Children()?.InsertAtTop(&l.visual)?;
                        kids.InsertAtTop(&holder)?;
                        live.pic = Some((holder, l));
                    }
                    let (holder, l) = live.pic.as_ref().unwrap();
                    if fresh || changed || l.stale() {
                        // Twice the pixels where the picture may grow.
                        let more = if s.magnify { 2.0 } else { 1.0 };
                        l.paint(s.r.w, s.r.h, k * more, |p| {
                            let a = p.area();
                            draw_sprite(p, &cx.st.pal, &s.draw, a)
                        })?;
                        l.stretch()?;
                        l.visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        holder.SetSize(Vector2 { X: r.w, Y: r.h })?;
                    }
                    if fresh || changed {
                        // It stands on the edge of the screen; the mark turns around its middle.
                        let edge = self.ground(cx, r.h);
                        let ground = if s.draw.turns() { r.h / 2.0 } else { edge };
                        l.visual.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: ground, Z: 0.0 })?;
                        if s.magnify {
                            let single = cx.st.cfg.bar.single_magnify;
                            holder.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: if single { r.h / 2.0 } else { edge }, Z: 0.0 })?;
                        }
                    }
                    if fresh && s.magnify && cx.st.cfg.bar.magnify && !cx.st.cfg.bar.single_magnify && !cx.motion.reduced {
                        cx.lens.attach(&holder.cast()?, 92.0 * k, cx.st.cfg.bar.grows())?;
                    }
                    if live.sprite.draw.turns() != s.draw.turns() || fresh && self.turned && s.draw.turns() {
                        let angle = if s.draw.turns() && self.turned { 90.0 } else { 0.0 };
                        go(&l.visual, h!("RotationAngleInDegrees"), None, angle, None, Duration::ZERO)?;
                    }
                    if self.held.as_deref() != Some(&s.key) {
                        glide(holder, r.x, r.y, follow.filter(|_| !fresh))?;
                    }
                    if fresh && !first {
                        fade(holder, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        if !matches!(s.draw, Drawn::Title(..)) {
                            scale(&l.visual, Some(0.35), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                        }
                    }
                }
            }
            live.wear(cx, s)?;
            live.sprite = s.clone();
            self.sprites.insert(s.key.clone(), live);
        }
        let out = cx.motion.popover();
        for (_, l) in old {
            let v: Visual = match (&l.pic, &l.dot) {
                (Some((holder, _)), _) if reflow || matches!(l.sprite.draw, Drawn::Title(..)) => {
                    kids.Remove(holder)?;
                    continue;
                }
                (Some((holder, l)), _) => {
                    zoom(&l.visual, None, 0.4, out)?;
                    holder.cast()?
                }
                (_, Some(d)) if reflow => {
                    kids.Remove(&d.visual)?;
                    continue;
                }
                (_, Some(d)) => d.visual.cast()?,
                _ => continue,
            };
            fade(&v, None, 0.0, out, Duration::ZERO)?;
            self.gone.push((self.above.clone(), v, Instant::now() + out));
        }
        self.out.sprites = list;
        self.zoomed = self.zoomed.take().filter(|key| self.sprites.contains_key(key));
        // New ones came in on top.
        self.raise_held()
    }
    fn raise_held(&self) -> Result<()> {
        if let Some((holder, _)) = self.held.as_ref().and_then(|k| self.sprites.get(k)?.pic.as_ref()) {
            let kids = self.above.Children()?;
            kids.Remove(holder)?;
            kids.InsertAtTop(holder)?;
        }
        Ok(())
    }
    /// Hold a sprite under the pointer, in front of the others.
    pub fn carry(&mut self, key: &str, x: f32, k: f32) -> Result<()> {
        if self.held.as_deref() != Some(key) {
            self.held = Some(key.into());
            self.raise_held()?;
        }
        if let Some((l, s)) = self.sprites.get(key).and_then(|l| Some((l.pic.as_ref()?, &l.sprite))) {
            glide(&l.0, ((x - s.r.w / 2.0) * k).round(), (s.r.y * k).round(), None)?;
        }
        Ok(())
    }

    /// The side of a picture that is towards the edge of the screen.
    fn ground(&self, cx: &Cx, h: f32) -> f32 {
        if cx.st.edge_for(cx.ctx.monitor, Island::Apps) == Edge::Bottom {
            h
        } else {
            0.0
        }
    }
    /// Let a picture feel what happened to it.
    pub fn poke(&self, cx: &Cx, key: &str, p: Poke) -> Result<()> {
        let Some((_, l)) = self.sprites.get(key).and_then(|l| l.pic.as_ref()) else { return Ok(()) };
        let up = if cx.st.edge_for(cx.ctx.monitor, Island::Apps) == Edge::Bottom { cx.scale } else { -cx.scale };
        let v: Visual = l.visual.cast()?;
        match p {
            _ if cx.motion.reduced => Ok(()),
            Poke::Down => scale(&v, None, 0.8, cx.motion.feedback(), Duration::ZERO),
            Poke::Up => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            Poke::Hop(_) if cx.motion.hop().is_zero() => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            // A smaller hop takes less time.
            Poke::Hop(high) => play::hop(&v, high * up, cx.motion.hop().mul_f32((high / LEAP).sqrt().min(1.0))),
            Poke::Dip => play::dip(&v, 7.0 * up, cx.motion.bounce()),
        }
    }
    /// The holder owns magnification; only its inner picture lands after a hop.
    pub fn settle_sprites(&self, k: f32) -> Result<()> {
        for live in self.sprites.values() {
            if let Some(dot) = &live.dot {
                dot.settle()?;
            }
            if let Some((holder, layer)) = &live.pic {
                if self.held.as_ref() == Some(&live.sprite.key) {
                    continue;
                }
                let r = px(live.sprite.r, k);
                glide(holder, r.x, r.y, None)?;
                if live.sprite.magnify {
                    play::land(&layer.visual.cast()?)?;
                }
            }
        }
        Ok(())
    }
    /// The pictures come out one after another, starting at the pointer. `x` is where that is on the page.
    pub fn emerge(&self, cx: &Cx, x: f32, after: Duration) -> Result<()> {
        let down = if cx.st.edge_for(cx.ctx.monitor, Island::Apps) == Edge::Bottom { 30.0 } else { -30.0 } * cx.scale;
        for l in self.sprites.values().filter(|l| l.sprite.magnify) {
            let Some((_, p)) = &l.pic else { continue };
            let far = (l.sprite.r.cx() - x).abs();
            let after = after + cx.motion.wave(far * 2.2);
            let on = cx.motion.emerge((1.0 - far / 400.0).max(0.0));
            go(&p.visual, h!("Offset.Y"), on.map(|_| down), 0.0, on, after)?;
            scale(&p.visual, on.map(|_| 0.3), 1.0, on, after)?;
        }
        Ok(())
    }
    /// The mark lies on its side while Start is open.
    pub fn turn(&mut self, cx: &Cx, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.turned, on) == on {
            return Ok(());
        }
        match self.sprites.values().find(|l| l.sprite.draw.turns()).and_then(|l| l.pic.as_ref()) {
            Some((_, l)) => go(&l.visual, h!("RotationAngleInDegrees"), None, if on { 90.0 } else { 0.0 }, cx.motion.panel(), Duration::ZERO),
            None => Ok(()),
        }
    }

    /// A place gives way under the finger and lights up from there; `None` when it is let go.
    pub fn press(&mut self, cx: &Cx, p: Place, at: Option<(f32, f32)>) -> Result<()> {
        let k = cx.scale;
        let frame = match p {
            Place::Chrome(_) => self.hover.as_ref(),
            _ => self.part(p).map(|b| &b.hover),
        };
        if let Some(f) = frame {
            let (by, on) = if at.is_some() { (2.0 * k, cx.motion.feedback()) } else { (0.0, cx.motion.bounce()) };
            f.squeeze(by, on)?;
        }
        let time = cx.motion.bloom();
        let Some(((x, y), (r, q))) = at.zip(self.spot(p).and_then(|s| Some((s.r, s.glow?)))).filter(|_| !time.is_zero()) else { return Ok(()) };
        let c = cx.st.pal.glow;
        let light = c.alpha((c.a * 3.2).min(0.5));
        // Above what is painted, below what moves.
        let (host, above, x, y): (_, Visual, _, _) = match self.part(p) {
            Some(b) => (b.scroller.clone(), b.hover.visual.cast()?, x - b.area.x, y - b.area.y + b.scroll),
            _ => (self.root.clone(), self.chrome.visual.cast()?, x, y),
        };
        let v = play::bloom(cx.gfx, px(r, k), q * k, (x * k, y * k), light, time)?;
        host.Children()?.InsertAbove(&v, &above)?;
        self.gone.push((host, v.cast()?, Instant::now() + time));
        Ok(())
    }

    pub fn drag_icon(&self, cx: &Cx, tile: &smooth_core::start::Tile) -> Result<DragIcon> {
        let layer = cx.gfx.layer()?;
        layer.paint(DRAG_SIZE, DRAG_SIZE, cx.scale, |p| views::start::drag_icon(&Ui::new(p, cx.st, cx.ctx), tile))?;
        layer.visual.SetOpacity(0.85)?;
        self.above.Children()?.InsertAtTop(&layer.visual)?;
        Ok(DragIcon { host: self.above.clone(), layer })
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        if let Some(w) = &self.wave {
            let _ = w.2.set(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.wave.is_some()
    }

    /// What is at a point of the page. Later spots lie on top of earlier ones.
    pub fn hit(&self, x: f32, y: f32) -> Option<Place> {
        for (b, place) in [(&self.body, Place::Body as fn(usize) -> Place), (&self.day, Place::Day)] {
            if let Some(b) = b.as_ref().filter(|b| b.area.contains(x, y)) {
                let (bx, by) = (x - b.area.x, y - b.area.y + b.scroll);
                return b.out.spots.iter().rposition(|s| s.hit(bx, by)).map(place);
            }
        }
        self.out.spots.iter().rposition(|s| s.hit(x, y)).map(Place::Chrome)
    }
    /// Grid position including the gutters, in the same coordinates as the painted cells.
    pub fn pin_cell(&self, x: f32, y: f32) -> Option<Zone> {
        let b = self.body.as_ref().filter(|b| b.area.contains(x, y))?;
        let (x, y) = (x - b.area.x, y - b.area.y + b.scroll);
        views::start::pin_zone(&b.out, x, y)
    }
    pub fn spot(&self, p: Place) -> Option<&Spot> {
        match p {
            Place::Chrome(i) => self.out.spots.get(i),
            Place::Body(i) | Place::Day(i) => self.part(p)?.out.spots.get(i),
        }
    }
    /// Where a spot is on the page, scrolling included.
    pub fn place(&self, p: Place) -> Option<Rect> {
        let r = self.spot(p)?.r;
        Some(self.part(p).map_or(r, |b| r.offset(b.area.x, b.area.y - b.scroll)))
    }
    /// Whether a place can be seen, or has been scrolled away. `r` is where it is on the page.
    pub fn in_view(&self, p: Place, r: Rect) -> bool {
        self.part(p).is_none_or(|b| r.bottom() > b.area.y + 2.0 && r.y < b.area.bottom() - 2.0)
    }
    /// All places in reading order: what is above a scrolled part, the part itself, the rest.
    pub fn order(&self) -> Vec<Place> {
        let mut chrome: Vec<usize> = (0..self.out.spots.len()).collect();
        let mut all = vec![];
        for (b, place) in [(&self.body, Place::Body as fn(usize) -> Place), (&self.day, Place::Day)] {
            let Some(b) = b else { continue };
            let (top, bottom) = chrome.into_iter().partition(|i| self.out.spots[*i].r.y < b.area.y);
            chrome = bottom;
            all.extend(Vec::into_iter(top).map(Place::Chrome).chain((0..b.out.spots.len()).map(place)));
        }
        all.extend(chrome.into_iter().map(Place::Chrome));
        all
    }
    /// The place of a field's text on the page and the size of its letters.
    pub fn edit(&self, f: Field) -> Option<(Rect, f32)> {
        let find = |o: &Out| o.edits.iter().find(|e| e.0 == f).map(|e| (e.1, e.2));
        find(&self.out).or_else(|| {
            let b = self.body.as_ref()?;
            find(&b.out).map(|(r, s)| (r.offset(b.area.x, b.area.y - b.scroll), s))
        })
    }
    /// The caret on the page, for input methods.
    pub fn caret(&self) -> Option<Rect> {
        self.out.caret.or_else(|| {
            let b = self.body.as_ref()?;
            b.out.caret.map(|r| r.offset(b.area.x, b.area.y - b.scroll))
        })
    }

    pub fn hover(&mut self, cx: &Cx, p: Option<Place>) -> Result<()> {
        let k = cx.scale;
        let bar = &cx.st.cfg.bar;
        if bar.single_magnify && bar.magnify && !cx.motion.reduced {
            // Hit testing uses the original button, never the animated visual.
            let key = p.and_then(|p| self.spot(p)?.pic.as_deref()).filter(|key| self.held.is_none() && self.sprites.get(*key).is_some_and(|s| s.sprite.magnify));
            if self.zoomed.as_deref() != key {
                let picture = |key: &str| self.sprites.get(key)?.pic.as_ref();
                if let Some((holder, _)) = self.zoomed.as_deref().and_then(picture) {
                    scale(holder, None, 1.0, cx.motion.feedback(), Duration::ZERO)?;
                }
                if let Some((holder, _)) = key.and_then(picture) {
                    let factor = views::bar::single_growth(bar);
                    scale(holder, None, factor, cx.motion.feedback(), Duration::ZERO)?;
                }
                self.zoomed = key.map(str::to_owned);
            }
        }
        let glow = p.and_then(|p| {
            let s = self.spot(p)?;
            // Start can be a standalone button without a draggable key.
            let custom_opacity = cx.st.pal.edge.is_none() && ((s.drag.is_some() && s.pic.is_some()) || s.pic.as_deref() == Some(views::bar::START));
            let opacity = if custom_opacity { bar.hover_strength() as f32 / 100.0 } else { 1.0 };
            (opacity > 0.).then_some((p, s.r, s.glow?, opacity))
        });
        let (time, spring) = (cx.motion.content_in().mul_f32(0.6), cx.motion.feedback());
        // Within a list the highlight slides, across the page it does not.
        let near = |f: &Frame, r: Rect| spring.filter(|_| cx.st.cfg.look.slide_hover && f.seen().is_some_and(|a| hover_neighbors(a, r)));
        match glow {
            Some((Place::Chrome(_), r, q, opacity)) => {
                if self.hover.is_none() {
                    let f = hover(cx, (self.size.w, self.size.h))?;
                    self.root.Children()?.InsertAbove(&f.visual, &self.chrome.visual)?;
                    self.hover = Some(f);
                }
                let f = self.hover.as_ref().unwrap();
                let r = px(r, k);
                f.go_at_opacity(r, q * k, near(f, r), time, opacity)?;
            }
            Some((p, r, q, opacity)) => {
                if let Some(b) = self.part(p) {
                    let r = px(r, k);
                    b.hover.go_at_opacity(r, q * k, near(&b.hover, r), time, opacity)?;
                }
            }
            None => {}
        }
        let on = glow.map(|g| g.0);
        // Over nothing it may only be on its way to the next one.
        let wait = if on.is_some() { Duration::ZERO } else { time.mul_f32(0.5) };
        if let Some(f) = self.hover.as_ref().filter(|_| !matches!(on, Some(Place::Chrome(_)))) {
            f.hide_after(time, wait)?;
        }
        if let Some(b) = self.body.as_ref().filter(|_| !matches!(on, Some(Place::Body(_)))) {
            b.hover.hide_after(time, wait)?;
        }
        if let Some(b) = self.day.as_ref().filter(|_| !matches!(on, Some(Place::Day(_)))) {
            b.hover.hide_after(time, wait)?;
        }
        Ok(())
    }

    /// The frame that shows where the keyboard is.
    pub fn focus(&mut self, cx: &Cx, w: &What, p: Option<Place>) -> Result<()> {
        if let Some(f) = &self.focus {
            f.hide(Duration::ZERO)?;
        }
        for f in [&self.body, &self.day].into_iter().flatten().filter_map(|b| b.focus.as_ref()) {
            f.hide(Duration::ZERO)?;
        }
        let Some((p, r, q)) = p.and_then(|p| self.spot(p).map(|s| (p, s.r, s.glow.unwrap_or(10.0)))) else { return Ok(()) };
        let k = cx.scale;
        let make = |w: f32, h: f32| Frame::new(cx.gfx, (w, h), (2.0 * k).round(), cx.st.pal.text);
        match p {
            Place::Chrome(_) => {
                if self.focus.is_none() {
                    let f = make(self.size.w, self.size.h)?;
                    self.root.Children()?.InsertAtTop(&f.visual)?;
                    self.focus = Some(f);
                }
                self.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)
            }
            Place::Body(_) | Place::Day(_) => {
                let Some(b) = (if matches!(p, Place::Day(_)) { &mut self.day } else { &mut self.body }) else { return Ok(()) };
                if b.focus.is_none() {
                    let f = make(b.area.w * k, b.total * k)?;
                    b.scroller.Children()?.InsertAtTop(&f.visual)?;
                    b.focus = Some(f);
                }
                b.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)?;
                b.show(cx, w, r)
            }
        }
    }

    /// Bring what is selected in the scrolled part into view.
    pub fn reveal(&mut self, cx: &Cx, w: &What) -> Result<()> {
        match self.body.as_mut().and_then(|b| Some((b.out.ring?.0, b))) {
            Some((r, b)) => b.show(cx, w, r),
            None => Ok(()),
        }
    }
    /// Scroll to a height in the list. Returns the first app from there on.
    pub fn jump(&mut self, cx: &Cx, w: &What, y: f32) -> Result<Option<Place>> {
        let Some(b) = &mut self.body else { return Ok(None) };
        b.go(cx, w, y, cx.motion.follow().map(|s| Spring::new(s.omega, 1.0)))?;
        Ok(b.out.spots.iter().position(|s| s.r.y >= y && matches!(s.act, Act::Launch(_) | Act::AppFolder(_))).map(Place::Body))
    }
    /// Bring row `i` of the list of the day into view.
    pub fn reveal_event(&mut self, cx: &Cx, w: &What, i: usize) -> Result<()> {
        match &mut self.day {
            Some(b) => b.show(cx, w, views::day_row(b.area.w, i)),
            None => Ok(()),
        }
    }
    /// Returns whether there was anything to scroll. The list of the day scrolls when the pointer is on it,
    /// the other one from anywhere on the page.
    pub fn scroll(&mut self, cx: &Cx, w: &What, at: Option<(f32, f32)>, turn: crate::win::Wheel) -> Result<bool> {
        // A touchpad brings its own momentum. With a spring on top the list would trail behind the fingers.
        let spring = cx.motion.follow().filter(|_| !turn.fine).map(|s| Spring::new(s.omega, 1.0));
        match self.list(at) {
            Some(b) => b.go(cx, w, b.scroll + turn.distance(crate::win::wheel_lines(), b.area.h), spring).map(|_| true),
            None => Ok(false),
        }
    }
    fn list(&mut self, at: Option<(f32, f32)>) -> Option<&mut Body> {
        let day = self.day.as_mut().filter(|b| b.limit() > 0.0 && at.is_some_and(|(x, y)| b.area.contains(x, y)));
        day.or(self.body.as_mut()).filter(|b| b.limit() > 0.0)
    }
    /// The same with a finger that came down at `at`.
    pub fn finger(&mut self, cx: &Cx, w: &What, at: Option<(f32, f32)>, does: Pull) -> Result<bool> {
        match (self.list(at), does) {
            (None, _) => Ok(false),
            (Some(b), Pull::Stop) => b.stop(cx, w),
            (Some(b), Pull::By(d)) => b.go(cx, w, b.scroll + d, None).map(|_| true),
            (Some(b), Pull::Push(speed)) => b.push(cx, w, speed).map(|_| true),
        }
    }
    /// The edge a list is dragged by, if that is where the point is: how far down the mark it is held.
    pub fn edge(&self, x: f32, y: f32) -> Option<(ScrollList, f32)> {
        let b = self.day.iter().chain(self.body.iter()).find(|b| b.limit() > 0.0 && b.area.contains(x, y))?;
        let ((top, h), down) = (b.marked(), y - b.area.y);
        let on = rect(b.area.right() - GRIP, b.area.y, GRIP, b.area.h).contains(x, y);
        on.then(|| (b.day.map_or(ScrollList::Body, ScrollList::Day), if (top..=top + h).contains(&down) { down - top } else { h / 2.0 }))
    }
    fn grabbed(&mut self, list: ScrollList) -> Option<&mut Body> {
        match list {
            ScrollList::Body => self.body.as_mut(),
            ScrollList::Day(day) => self.day.as_mut().filter(|b| b.day == Some(day)),
        }
        .filter(|b| b.limit() > 0.)
    }
    /// The pointer has come to that edge, or left it.
    pub fn hold(&mut self, cx: &Cx, list: ScrollList, on: bool) -> Result<()> {
        let Some(b) = self.grabbed(list) else { return Ok(()) };
        b.held = on;
        b.mark(cx.scale, None)?;
        if b.persistent {
            return Ok(());
        }
        fade(&b.thumb, None, on as u8 as f32, cx.motion.content_in(), Duration::ZERO)
    }
    /// Scroll until the mark is at `top`.
    pub fn drag(&mut self, cx: &Cx, w: &What, list: ScrollList, top: f32) -> Result<()> {
        let Some(b) = self.grabbed(list) else { return Ok(()) };
        let room = (b.area.h - b.marked().1).max(1.0);
        b.go(cx, w, (top - b.area.y) / room * b.limit(), None)
    }

    /// Let the glass start opening before revealing its contents.
    fn enter(&self, motion: Motion, (ax, ay): (f32, f32), delay: Duration) -> Result<()> {
        let into = motion.content_in();
        if !into.is_zero() {
            for v in [&self.root, &self.above] {
                fade(v, Some(0.0), 1.0, into, delay)?;
                v.SetCenterPoint(Vector3 { X: self.size.w * ax, Y: self.size.h * ay, Z: 0.0 })?;
                zoom(v, Some(0.95), 1.0, into * 3)?;
            }
        }
        Ok(())
    }
    fn collapse(&self, time: Duration) -> Result<()> {
        if time.is_zero() {
            return self.leave(time);
        }
        for v in [&self.root, &self.above] {
            smooth_compose::glass::fade_late(v, 0.0, time, Duration::ZERO)?;
            zoom(v, None, 0.95, time)?;
        }
        Ok(())
    }
    fn leave(&self, time: Duration) -> Result<()> {
        fade(&self.root, None, 0.0, time, Duration::ZERO)?;
        fade(&self.above, None, 0.0, time, Duration::ZERO)
    }
    fn remove(&self, glass: &Glass) {
        let _ = glass.content.Children().and_then(|c| c.Remove(&self.root));
        let _ = glass.above.Children().and_then(|c| c.Remove(&self.above));
    }
    fn tick(&mut self, now: Instant) -> Option<Instant> {
        // Touching the compositor without need would wake this thread again, forever.
        self.gone.retain(|(host, v, t)| {
            if now >= *t {
                let _ = host.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        self.gone.iter().map(|g| g.2).min()
    }
}

pub struct Surface {
    pub what: What,
    key: views::Key,
    /// The list under the chrome changed since anyone asked: places have new numbers.
    pub swapped: bool,
    pub glass: Glass,
    pub page: Page,
    old: Vec<(Page, Instant)>,
    /// Where it is or is heading, in units of the interface.
    pub rect: Rect,
    /// Expanded glass around a stationary app strip; the page stays pinned.
    pub surround: Option<Rect>,
}

impl Surface {
    /// `anchor`: the point that stays while the glass grows.
    pub fn new(cx: &Cx, style: &GlassStyle, overlay: (f32, f32), what: &What, r: Rect, anchor: (f32, f32)) -> Result<Surface> {
        let glass = Glass::new(cx.gfx, overlay)?;
        if matches!(what, What::Menu(_) | What::StartFolder(_)) {
            glass.over()?;
        }
        glass.style(style, &cx.st.glass_palette(what))?;
        glass.set_anchor(anchor.0, anchor.1)?;
        let mut s = Surface { what: what.clone(), key: views::key(cx.st, what, cx.ctx.monitor), swapped: false, page: Page::new(cx, &glass)?, glass, old: vec![], rect: r, surround: None };
        s.glass.move_to(s.shape(cx), None)?;
        s.page.paint(cx, &s.glass, what, r, false)?;
        s.page.pulse_card(cx, what, r)?;
        Ok(s)
    }
    pub fn bounds(&self) -> Rect {
        self.surround.unwrap_or(self.rect)
    }
    fn shape(&self, cx: &Cx) -> Shape {
        let bounds = self.bounds();
        Shape { rect: px(bounds, cx.scale), radius: views::radius(cx.st, &self.what, bounds.h) * cx.scale }
    }
    /// Find the icon on the current page, including its scroll offset and monitor scale.
    pub fn folder_icon(&self, id: u32, scale: f32, size: smooth_core::config::StartSize) -> Option<Shape> {
        let body = self.page.body.as_ref()?;
        let index = body.out.spots.iter().position(|s| matches!(s.act, Act::StartTile(Tile::Folder(f)) if f == id))?;
        let at = Place::Body(index);
        let icon = views::start::tile_icon(self.page.place(at)?, size);
        self.page.in_view(at, icon).then(|| Shape { rect: px(icon.offset(self.rect.x, self.rect.y), scale), radius: views::start::folder_radius(icon) * scale })
    }
    pub fn unfold(&self, cx: &Cx, icon: Option<Shape>) -> Result<()> {
        if self.glass.leaving() {
            // Reverse both fades and the shape spring without jumping back to the icon.
            for v in [&self.page.root, &self.page.above] {
                fade(v, None, 1.0, cx.motion.content_in(), Duration::ZERO)?;
            }
        } else {
            if let Some(from) = icon.filter(|_| !cx.motion.reduced) {
                self.glass.move_to(from, None)?;
            }
            self.page.enter(cx.motion, self.glass.anchor(), cx.motion.content_out() / 2)?;
        }
        self.glass.move_to(self.shape(cx), cx.motion.panel())?;
        self.glass.fade_in(cx.motion.content_in())
    }
    pub fn fold(&self, motion: Motion, icon: Option<Shape>) -> Result<()> {
        let out = motion.content_out();
        // When Start itself is going away, the icon is no longer there.
        let Some(to) = icon else { return self.glass.fade_out(out) };
        self.page.leave(out)?;
        self.glass.move_to(to, motion.retreat())?;
        self.glass.fade_out(self.glass.left(Instant::now()))
    }
    /// Show `what` at `r`. Paints only when `dirty` touches what is shown.
    pub fn update(&mut self, cx: &Cx, what: &What, r: Rect, dirty: u32, spring: Option<Spring>) -> Result<()> {
        let key = views::key(cx.st, what, cx.ctx.monitor);
        let sender_changed =
            matches!(what, What::Island(Island::Apps)) && cx.st.cfg.alerts.highlight_sender && (dirty & views::topic::NOTES != 0 || cx.st.toast.is_some() && dirty & views::topic::TIMER != 0);
        let mut change = views::change(&self.key, &key);
        let other = self.what != *what;
        let was_island = matches!(self.what, What::Island(_));
        let is_island = matches!(what, What::Island(_));
        let collapsing = !was_island && is_island;
        // The words of a bubble that stays where it is simply change.
        let stays = matches!(what, What::Tip(_)) && (self.rect.cx() - r.cx()).abs() < 1.0 && self.rect.y == r.y;
        if change == views::Change::InPlace && other && !stays && !views::flows(&self.what, what) {
            change = views::Change::Page;
        }
        self.what = what.clone();
        let sized = (px(r, cx.scale).w, px(r, cx.scale).h) != (self.page.size.w, self.page.size.h);
        if change == views::Change::Content {
            // The chrome is painted again where it stands; only the list cross-fades.
            self.key = key;
            self.swapped = true;
            self.page.paint(cx, &self.glass, what, r, true)?;
        } else if change == views::Change::Page {
            self.key = key;
            let ring = self.page.ring.as_ref().and_then(|f| f.at());
            let mut next = Page::new(cx, &self.glass)?;
            let mut fill = || -> Result<()> {
                // The selection frame crosses over from the old page.
                if let Some(at) = ring {
                    let f = Frame::new(cx.gfx, (px(r, cx.scale).w, px(r, cx.scale).h), (2.0 * cx.scale).round(), cx.st.pal.accent)?;
                    f.go(at, 12.0 * cx.scale, None, Duration::ZERO)?;
                    next.root.Children()?.InsertAtTop(&f.visual)?;
                    next.size = px(r, cx.scale);
                    self.glass.pin(&next.root, next.size.w, next.size.h)?;
                    self.glass.pin(&next.above, next.size.w, next.size.h)?;
                    next.ring = Some(f);
                }
                next.paint(cx, &self.glass, what, r, false)?;
                next.pulse_card(cx, what, r)
            };
            // Half a page must not stay behind.
            fill().inspect_err(|_| next.remove(&self.glass))?;
            // Reversing a transition should not leave a third page behind it.
            if is_island != was_island {
                self.discard_old();
            }
            let out = if collapsing { cx.motion.collapse() } else { cx.motion.content_out() };
            let delay = if collapsing { out * 3 / 4 } else { out / 2 };
            // The pages change places even if they do not move: one of them would stay for good.
            let entered = next.enter(cx.motion, self.glass.anchor(), delay);
            let was = std::mem::replace(&mut self.page, next);
            let left = if collapsing { was.collapse(out) } else { was.leave(out) };
            self.old.push((was, Instant::now() + out));
            entered.and(left)?;
        } else if sized || other || sender_changed || dirty & views::topics(what) != 0 {
            self.page.paint(cx, &self.glass, what, r, false)?;
        }
        self.rect = r;
        self.glass.move_to(self.shape(cx), spring)
    }
    pub fn discard_old(&mut self) {
        for (p, _) in self.old.drain(..) {
            p.remove(&self.glass);
        }
    }
    /// Colours or sizes changed: start over, without a transition.
    pub fn redo(&mut self, cx: &Cx, style: &GlassStyle) -> Result<()> {
        self.glass.style(style, &cx.st.glass_palette(&self.what))?;
        self.discard_old();
        let mut next = Page::new(cx, &self.glass)?;
        next.paint(cx, &self.glass, &self.what, self.rect, false).inspect_err(|_| next.remove(&self.glass))?;
        if let (Some(b), Some(old)) = (&mut next.body, &self.page.body) {
            b.resume(cx, &self.what, old.scroll).inspect_err(|_| next.remove(&self.glass))?;
        }
        if let (Some(b), Some(old)) = (&mut next.day, &self.page.day) {
            b.resume(cx, &self.what, old.scroll)?;
        }
        std::mem::replace(&mut self.page, next).remove(&self.glass);
        Ok(())
    }
    /// A point of the overlay as a point of the page, if it is on this glass.
    pub fn local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        self.rect.contains(x, y).then_some((x - self.rect.x, y - self.rect.y))
    }
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let glass = &self.glass;
        self.old.retain(|(p, t)| {
            if now >= *t {
                p.remove(glass);
            }
            now < *t
        });
        let a = self.glass.tick(now).ok().flatten();
        let b = self.page.tick(now);
        self.old.iter().map(|o| o.1).chain(a).chain(b).min()
    }
}

fn hover_neighbors(a: Rect, r: Rect) -> bool {
    // Rounding both edges in px can give equal logical slots widths one pixel apart.
    let dx = (a.cx() - r.cx()).abs();
    let dy = (a.cy() - r.cy()).abs();
    (a.w - r.w).abs() <= 1.0 && dx.min(dy) < 1.0 && dx.hypot(dy) < r.w.max(r.h) * 1.6
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_closing_panel_keeps_one_retiring_page_until_the_fade_ends() -> Result<()> {
        use crate::ui::tests::{screen, state, Easel};
        use smooth_core::config::Island;
        let (st, easel) = (state(), Easel::new());
        let gfx = &easel.gfx;
        let lens = Lens::new(gfx)?;
        let ctx = screen(900.);
        let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, 1., (0., 0.), false)?;
        let pill = What::Island(Island::Pill);
        let frame = |w: &What| {
            let (width, height) = views::size(&st, &gfx.shared, ctx, w);
            rect(960. - width / 2., 890. - height, width, height)
        };
        for reduced in [false, true] {
            let motion = Motion { reduced, ..Default::default() };
            let cx = Cx { gfx, st: &st, motion, ctx, scale: 1., lens: &lens };
            let mut s = Surface::new(&cx, &style, (ctx.w, ctx.h), &pill, frame(&pill), (0.5, 1.))?;
            for _ in 0..2 {
                s.update(&cx, &What::Home, frame(&What::Home), views::topic::VIEW, motion.panel())?;
                let before = Instant::now();
                s.update(&cx, &pill, frame(&pill), views::topic::VIEW, motion.retreat())?;
                assert_eq!(s.old.len(), 1);
                assert_eq!(s.what, pill);
                assert_eq!(s.glass.target().rect, px(frame(&pill), 1.));
                let until = s.old[0].1;
                assert!(until >= before + motion.collapse());
                if !reduced {
                    s.tick(until - Duration::from_millis(1));
                    assert_eq!(s.old.len(), 1);
                }
            }
            s.tick(Instant::now() + motion.collapse());
            assert!(s.old.is_empty());
            s.glass.pop_in((960., 890.), motion.popover())?;
            let before = Instant::now();
            s.glass.dismiss(motion.dismiss())?;
            assert_eq!(s.glass.leaving(), !reduced);
            if !reduced {
                let until = s.glass.tick(before)?.unwrap();
                assert!(until >= before + motion.dismiss());
                s.tick(until);
                assert!(!s.glass.leaving());
            }
        }
        Ok(())
    }

    #[test]
    fn wake_restores_island_and_icons_without_revealing_stowed_islands() -> Result<()> {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.tasks = vec![smooth_core::tasks::Task { id: "first".into(), pinned: true, windows: vec![1] }];
        let gfx = &easel.gfx;
        let lens = Lens::new(gfx)?;
        let ctx = Ctx { apps: 1, monitor: 1, ..screen(768.) };
        let what = What::Island(Island::Apps);
        let k = 1.5;
        let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, k, (0., 0.), false)?;
        let cx = Cx { gfx, st: &st, motion: Motion::default(), ctx, scale: k, lens: &lens };
        let (w, h) = views::size(&st, &gfx.shared, ctx, &what);
        let s = Surface::new(&cx, &style, (ctx.w * k, ctx.h * k), &what, rect(0., 0., w, h), (0.5, 0.5))?;
        let carrier = play::Carrier::new(gfx, &s.glass)?;
        let live = &s.page.sprites["first"];
        let (holder, layer) = live.pic.as_ref().unwrap();
        let views: [Visual; 2] = [carrier.visual.cast()?, layer.visual.cast()?];
        for v in &views {
            v.SetScale(Vector3 { X: 0.4, Y: 0.8, Z: 1. })?;
            v.SetOffset(Vector3 { X: 22., Y: 40., Z: 0. })?;
        }
        let dot = s.page.sprites.values().find_map(|l| l.dot.as_ref()).unwrap();
        let target = dot.at().unwrap();
        dot.go(target.offset(18., 0.), 2., None, Duration::ZERO)?;
        dot.go(target, 2., cx.motion.follow(), Duration::ZERO)?;
        assert!(smooth_compose::glass::settle_springs(Instant::now()).is_some());
        carrier.settle()?;
        s.page.settle_sprites(k)?;
        assert!(smooth_compose::glass::settle_springs(Instant::now()).is_none());
        for v in &views {
            let (scale, pos) = (v.Scale()?, v.Offset()?);
            assert_eq!((scale.X, scale.Y, pos.X, pos.Y), (1., 1., 0., 0.));
        }
        let r = px(live.sprite.r, k);
        assert_eq!((holder.Offset()?.X, holder.Offset()?.Y), (r.x, r.y));
        carrier.stow()?;
        carrier.settle()?;
        assert_eq!(carrier.visual.Opacity()?, 0.);
        Ok(())
    }

    #[test]
    fn card_outline_runs_once_and_releases_the_visual() -> Result<()> {
        use crate::state::{To, Toast};
        use crate::ui::tests::{screen, state, Easel};
        use smooth_core::config::{Corner, Saving};
        let (mut st, easel) = (state(), Easel::new());
        let gfx = &easel.gfx;
        let lens = Lens::new(gfx)?;
        let ctx = screen(768.);
        let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, 1., (0., 0.), false)?;
        let note = smooth_platform::notify::Note {
            id: 0,
            app: "Smooth".into(),
            aumid: String::new(),
            title: "Preview".into(),
            body: "Top center".into(),
            at: 0,
            face: None,
            link: None,
            source: None,
            tray: None,
            asks: false,
        };
        st.toast = Some(Toast::new(note, Instant::now() + Duration::from_secs(4), To::Preview));
        st.cfg.alerts.pulse = true;
        for (card, reduced, saving, expected) in
            [(Corner::TopCenter, false, Saving::Never, 1), (Corner::BottomCenter, true, Saving::Never, 0), (Corner::BottomLeft, false, Saving::Always, 0), (Corner::TopIsland, false, Saving::Never, 0)]
        {
            st.cfg.alerts.card = card;
            st.cfg.look.saving = saving;
            let cx = Cx { gfx, st: &st, motion: Motion { reduced, ..Default::default() }, ctx, scale: 1., lens: &lens };
            let (w, h) = views::size(&st, &gfx.shared, ctx, &What::Note);
            let r = rect(0., 0., w, h);
            let mut s = Surface::new(&cx, &style, (ctx.w, ctx.h), &What::Note, r, (0.5, 0.5))?;
            assert_eq!(s.page.gone.len(), expected);
            assert_eq!(s.page.out.spots.iter().filter(|p| matches!(p.act, Act::EndPreview)).count(), 2);
            s.update(&cx, &What::Note, r, views::topic::ICONS, None)?;
            assert_eq!(s.page.gone.len(), expected);
            assert!(s.page.tick(Instant::now() + Duration::from_secs(1)).is_none());
        }
        Ok(())
    }
    #[test]
    fn app_hover_background_is_independent_of_zoom_and_focus() -> Result<()> {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        assert!(st.cfg.bar.hover_background);
        st.cfg.bar.single_magnify = true;
        st.cfg.bar.magnify = true;
        st.tasks = vec![smooth_core::tasks::Task { id: "first".into(), pinned: true, ..Default::default() }];
        let gfx = &easel.gfx;
        let lens = Lens::new(gfx)?;
        let ctx = Ctx { apps: 1, monitor: 1, ..screen(768.) };
        let what = What::Island(Island::Apps);
        let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, 1., (0., 0.), false)?;
        st.cfg.bar.start_button = smooth_core::config::StartButton::Squares;
        for (background, strength, contrast) in [(true, 100, false), (true, 35, false), (true, 0, false), (false, 100, false), (false, 35, true)] {
            st.cfg.bar.hover_background = background;
            st.cfg.bar.hover_opacity = strength;
            st.pal.edge = contrast.then_some(st.pal.text);
            let cx = Cx { gfx, st: &st, motion: Motion { reduced: true, ..Default::default() }, ctx, scale: 1., lens: &lens };
            let (w, h) = views::size(&st, &gfx.shared, ctx, &what);
            let mut s = Surface::new(&cx, &style, (ctx.w, ctx.h), &what, rect(0., 0., w, h), (0.5, 0.5))?;
            let first = s.page.sprites["first"].sprite.r;
            let p = s.page.hit(first.cx(), first.cy()).unwrap();
            s.page.hover(&cx, Some(p))?;
            let opacity = if contrast {
                1.
            } else if background {
                strength as f32 / 100.
            } else {
                0.
            };
            let check = |s: &Surface| -> Result<()> {
                let f = s.page.hover.as_ref().filter(|f| f.at().is_some());
                assert_eq!(f.map(|f| f.visual.Opacity()).transpose()?.unwrap_or(0.), opacity);
                Ok(())
            };
            check(&s)?;
            let animated = Cx { motion: Motion::default(), ..cx };
            s.page.hover(&animated, Some(p))?;
            assert_eq!(s.page.zoomed.as_deref(), Some("first"));
            assert!(s.page.spot(p).unwrap().glow.is_some());
            s.page.focus(&cx, &what, Some(p))?;
            assert!(s.page.focus.as_ref().and_then(Frame::at).is_some());
            let start = What::Island(Island::Start);
            let (w, h) = views::size(&st, &gfx.shared, ctx, &start);
            let mut s = Surface::new(&cx, &style, (ctx.w, ctx.h), &start, rect(0., 0., w, h), (0.5, 0.5))?;
            let r = s.page.sprites[views::bar::START].sprite.r;
            let p = s.page.hit(r.cx(), r.cy()).unwrap();
            s.page.hover(&cx, Some(p))?;
            check(&s)?;
        }
        Ok(())
    }

    #[test]
    fn single_zoom_tracks_fixed_slots_and_leaves_the_gap_empty() -> Result<()> {
        use crate::ui::tests::{screen, state, Easel};
        use smooth_core::config::{Bar, Island};
        let (mut st, easel) = (state(), Easel::new());
        st.cfg.bar.single_magnify = true;
        st.cfg.bar.magnify = true;
        st.tasks = ["first", "second"].map(|id| smooth_core::tasks::Task { id: id.into(), pinned: true, ..Default::default() }).to_vec();
        let gfx = &easel.gfx;
        let lens = Lens::new(gfx)?;
        let ctx = Ctx { apps: 2, monitor: 1, ..screen(768.) };
        let what = What::Island(Island::Apps);
        for (scale, spacing) in [(1., Bar::SPACING_MIN), (1.5, Bar::SPACING_MAX)] {
            st.cfg.bar.icon_spacing = spacing;
            let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, scale, (0., 0.), false)?;
            let cx = Cx { gfx, st: &st, motion: Motion::default(), ctx, scale, lens: &lens };
            let (w, h) = views::size(&st, &gfx.shared, ctx, &what);
            let mut s = Surface::new(&cx, &style, (ctx.w * scale, ctx.h * scale), &what, rect(0., 0., w, h), (0.5, 0.5))?;
            let first = s.page.sprites["first"].sprite.r;
            let edge = first.cx() + spacing / 2.;
            for (x, expected) in [(edge - 2.5, Some("first")), (edge, None), (edge + 2.5, Some("second")), (first.cx(), Some("first")), (-1., None)] {
                let place = s.page.hit(x, first.cy());
                s.page.hover(&cx, place)?;
                assert_eq!(s.page.zoomed.as_deref(), expected);
                assert_eq!(s.page.hit(x, first.cy()), place);
                if let Some(key) = expected {
                    let item = &s.page.sprites[key];
                    let holder = &item.pic.as_ref().unwrap().0;
                    let pivot = holder.CenterPoint()?;
                    let r = px(item.sprite.r, scale);
                    assert_eq!((pivot.X, pivot.Y), (r.w / 2., r.h / 2.));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn resizing_the_start_icon_keeps_rotation_about_its_current_centre() -> Result<()> {
        use crate::ui::tests::{screen, state, Easel};
        use smooth_core::config::{Island, StartAt};
        let (mut st, easel) = (state(), Easel::new());
        st.cfg.search.start_at = StartAt::Middle;
        let gfx = &easel.gfx;
        let lens = Lens::new(gfx)?;
        let ctx = screen(768.);
        let what = What::Island(Island::Apps);
        for scale in [1., 1.25, 1.5] {
            let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, scale, (0., 0.), false)?;
            let mut current = None;
            for size in [32., 16., 25.] {
                st.cfg.bar.icon_size = size;
                let cx = Cx { gfx, st: &st, motion: Motion::default(), ctx, scale, lens: &lens };
                let (w, h) = views::size(&st, &gfx.shared, ctx, &what);
                let r = rect(0., 0., w, h);
                let s = match current.as_mut() {
                    None => current.insert(Surface::new(&cx, &style, (ctx.w * scale, ctx.h * scale), &what, r, (0.5, 0.5))?),
                    Some(s) => {
                        s.update(&cx, &what, r, views::topic::ALL, None)?;
                        s
                    }
                };
                s.page.turn(&cx, true)?;
                let item = &s.page.sprites[views::bar::START];
                let (holder, layer) = item.pic.as_ref().unwrap();
                let actual = px(item.sprite.r, scale);
                let pivot = layer.visual.CenterPoint()?;
                assert_eq!((pivot.X, pivot.Y), (actual.w / 2., actual.h / 2.));
                assert_eq!(holder.CenterPoint()?.X, actual.w / 2.);
            }
        }
        Ok(())
    }

    #[test]
    fn persistent_scrollbars_follow_drag_and_ignore_short_lists() -> Result<()> {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let gfx = &easel.gfx;
        let lens = Lens::new(gfx)?;
        let ctx = screen(650.);
        let what = What::Settings(crate::state::Page::Bar);
        for enabled in [false, true] {
            st.cfg.look.scrollbars = enabled;
            let cx = Cx { gfx, st: &st, motion: Motion::default(), ctx, scale: 1., lens: &lens };
            let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, 1., (0., 0.), false)?;
            let (w, h) = views::size(&st, &gfx.shared, ctx, &what);
            let mut s = Surface::new(&cx, &style, (ctx.w, ctx.h), &what, rect(0., 0., w, h), (0.5, 0.5))?;
            let b = s.page.body.as_ref().unwrap();
            let (r, limit) = (b.area, b.limit());
            assert!(limit > 0.);
            assert_eq!(b.thumb.Opacity()?, enabled as u8 as f32);
            let (list, d) = s.page.edge(r.right() - 2., r.y + 4.).unwrap();
            assert_eq!((list, d), (ScrollList::Body, 4.));
            s.page.hold(&cx, list, true)?;
            s.page.drag(&cx, &what, list, r.bottom())?;
            s.page.hold(&cx, list, false)?;
            assert_eq!(s.page.body_scroll(), limit);
            let b = s.page.body.as_ref().unwrap();
            if enabled {
                assert_eq!(b.thumb.Opacity()?, 1.);
            }
            let short = Body::new(&cx, &s.page.root, r, r.h, None)?;
            assert_eq!(short.thumb.Opacity()?, 0.);
            let day = ScrollList::Day(st.day);
            s.page.day = Some(Body::new(&cx, &s.page.root, r, r.h * 2., Some(st.day))?);
            assert_eq!(s.page.edge(r.right() - 1., r.y + 3.), Some((day, 3.)));
            assert!(s.page.grabbed(ScrollList::Day(Date::new(1900, 1, 1))).is_none());
            assert_eq!(s.page.grabbed(day).unwrap().scroll, 0.);
        }
        Ok(())
    }
    #[test]
    fn island_shortcut_scrolls_to_the_actual_controls_on_first_paint() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let gfx = &easel.gfx;
        let lens = Lens::new(gfx).unwrap();
        let ctx = screen(650.);
        let what = What::Settings(crate::state::Page::Islands);
        for (target, scale) in [(Island::Pill, 1.), (Island::Memory, 1.25), (Island::ShowDesktop, 1.5)] {
            st.settings_island = Some(target);
            let cx = Cx { gfx, st: &st, motion: Motion::default(), ctx, scale, lens: &lens };
            let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, scale, (0., 0.), false).unwrap();
            let (w, h) = views::size(&st, &gfx.shared, ctx, &what);
            let s = Surface::new(&cx, &style, (ctx.w * scale, ctx.h * scale), &what, rect(0., 0., w, h), (0.5, 0.5)).unwrap();
            let body = s.page.body.as_ref().unwrap();
            let row = body.out.centre.unwrap();
            assert!(row.y >= body.scroll && row.bottom() <= body.scroll + body.area.h);
            assert!(body.out.spots.iter().any(|s| s.detail == views::settings::island_name(target) && row.contains(s.r.cx(), s.r.cy())));
        }
    }
    #[test]
    fn settings_rebuild_restores_logical_scroll_before_paint_and_clamps_it() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let gfx = &easel.gfx;
        let lens = Lens::new(gfx).unwrap();
        let ctx = screen(650.0);
        let what = What::Settings(crate::state::Page::Bar);
        let paint = |st: &State, scale| {
            let cx = Cx { gfx, st, motion: Motion::default(), ctx, scale, lens: &lens };
            let style = GlassStyle::new(gfx, smooth_compose::Backdrop::Solid, scale, (0., 0.), false).unwrap();
            let (w, h) = views::size(st, &gfx.shared, ctx, &what);
            let s = Surface::new(&cx, &style, (ctx.w * scale, ctx.h * scale), &what, rect(0., 0., w, h), (0.5, 0.5)).unwrap();
            (s.page.body_scroll(), s.page.body.as_ref().unwrap().limit())
        };
        assert_eq!(paint(&st, 1.).0, 0.);
        st.settings_scroll = Some(136.);
        assert_eq!(paint(&st, 1.25).0, 136.);
        st.settings_scroll = Some(1e5);
        let (offset, limit) = paint(&st, 1.5);
        assert!(limit > 136. && offset == limit);
    }
    #[test]
    fn tray_hover_slides_in_both_directions_at_110_dpi() {
        let [a, b, c] = [5.0, 37.0, 69.0].map(|x| px(rect(x, 0.0, 32.0, 32.0), 110.0 / 96.0));
        for (from, to) in [(a, b), (b, a), (b, c), (c, b)] {
            assert!(hover_neighbors(from, to));
        }
        assert!(!hover_neighbors(a, c));
        assert!(!hover_neighbors(a, b.offset(0.0, 2.0)));
        assert!(!hover_neighbors(a, rect(b.x, b.y, a.w + 2.0, b.h)));
    }
    #[test]
    fn strips_meet_without_sharing_a_pixel() {
        for screen in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 3.0] {
            for size in [0.88, 1.0, 1.14, 1.3] {
                let k: f32 = screen * size;
                for i in 0..20 {
                    let (y, h) = strip(i, 1e5, k);
                    let next = strip(i + 1, 1e5, k).0;
                    assert_eq!((y * k).round() + (h * k).ceil(), (next * k).round(), "strip {i} at {k}");
                    assert!(((y * k) - (y * k).round()).abs() < 0.01);
                }
            }
        }
    }

    #[test]
    fn rapid_preview_selection_retargets_and_settles_the_compositor_frame() {
        use smooth_compose::glass::settle_springs;
        let easel = crate::ui::tests::Easel::new();
        let frame = Frame::new(&easel.gfx, (900., 600.), 2., crate::ui::tests::state().pal.accent).unwrap();
        let first = rect(20., 20., 320., 220.);
        let second = first.offset(330., 0.);
        let follow = Motion::default().follow();
        for target in [first, second, first, second] {
            let (from, spring) = ring_motion(frame.at(), target, 1., true, follow);
            frame.go_from(from, target, 16., spring, Duration::ZERO).unwrap();
            assert_eq!(frame.at(), Some(target));
        }
        assert!(settle_springs(Instant::now()).is_some());
        assert!(settle_springs(Instant::now() + Duration::from_secs(5)).is_none());
    }
    #[test]
    fn ring_moves_inside_the_selected_tile_without_crossing_live_previews() {
        let s = Some(Spring::new(18.0, 0.9));
        let prev = Some(rect(50., 40., 300., 200.));
        let next = rect(400., 40., 300., 200.);
        assert_eq!(ring_motion(prev, next, 1.5, false, s), (None, s));
        assert_eq!(ring_motion(prev, next, 1.5, true, s), (Some(next.inset(4.5, 4.5)), s));
        assert_eq!(ring_motion(prev, next, 1., true, None), (None, None));
        assert_eq!(ring_motion(None, next, 1., true, s), (None, None));
        assert_eq!(ring_motion(Some(next), next, 1., true, s), (None, None));
        assert_eq!(ring_motion(prev, rect(0., 0., 8., 8.), 1., true, s), (None, None));
    }
}
