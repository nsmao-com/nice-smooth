//! A piece of glass: backdrop, tint, rim, shadow and content that all follow one shape.
//!
//! The shape is five numbers in one property set. Springs run on those numbers inside the
//! compositor, and everything else is an expression of them, so no part can lag behind another.
use crate::effect::Effect;
use crate::gfx::Gfx;
use smooth_motion::{Animated, Spring};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub fn ui_color(c: Color) -> windows::UI::Color {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: q(c.a), R: q(c.r), G: q(c.g), B: q(c.b) }
}
pub fn single(v: f32) -> Result<IReference<f32>> {
    PropertyValue::CreateSingle(v)?.cast()
}
pub fn span(d: Duration) -> TimeSpan {
    TimeSpan { Duration: (d.as_nanos() / 100) as i64 }
}

/// How the glass is made; shared by all pieces on one screen.
#[derive(Clone)]
pub enum Backdrop {
    /// What is behind the window, blurred live by the compositor.
    Live,
    /// The wallpaper, blurred once. Placed at the origin of the overlay.
    Wallpaper(CompositionBrush),
    Solid,
}

pub struct Shadow {
    pub strength: f32,
    pub round: f32,
    pub size: f32,
    pub offset: f32,
    pub colour: Color,
}

pub struct GlassStyle {
    pub backdrop: Backdrop,
    /// None at all, if nobody wants one.
    shadow: Option<CompositionNineGridBrush>,
    shadow_reach: f32,
    /// How far down it falls; less than nothing is up.
    shadow_drop: f32,
    frost_radius: f32,
}

impl GlassStyle {
    /// `round`: 1 for a shadow of round corners, 0 for one of square ones.
    pub fn new(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, (strength, round): (f32, f32), up: bool) -> Result<GlassStyle> {
        Self::with_shadow(gfx, backdrop, scale, Shadow { strength, round, size: 1.0, offset: 6.0, colour: Color::BLACK }, up)
    }

    /// Physical margin required by the shadow outside the glass.
    pub fn shadow_margin(&self) -> f32 {
        if self.shadow.is_some() {
            self.shadow_reach + self.shadow_drop.abs()
        } else {
            0.0
        }
    }

    pub fn with_shadow(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, spec: Shadow, up: bool) -> Result<GlassStyle> {
        let Shadow { strength, round, size, offset, colour } = spec;
        let frost_radius = (34.0 * scale).round() * 0.6;
        let (reach, corner) = ((34.0 * scale * size).round(), (22.0 * scale * round).round());
        let make = || -> Result<CompositionNineGridBrush> {
            let inset = reach + corner;
            let n = (inset * 2.0) as u32 + 2;
            let px = shadow_pixels(n, n, reach, corner, strength, colour);
            let layer = gfx.layer()?;
            layer.paint(n as f32, n as f32, 1.0, |p| p.raw(n, n, &px))?;
            layer.stretch()?;
            let nine = gfx.compositor.CreateNineGridBrush()?;
            nine.SetInsets(inset)?;
            nine.SetSource(layer.brush())?;
            Ok(nine)
        };
        let shadow = if strength > 0.0 { Some(make()?) } else { None };
        let drop = (offset * scale).round();
        Ok(GlassStyle { backdrop, shadow, shadow_reach: reach, shadow_drop: if up { -drop } else { drop }, frost_radius })
    }
}

// An offset exposes the inside of the mask. Never darken it further than
// the contact edge, even under translucent glass or a neighbouring tooltip.
fn shadow_alpha(distance: f32, reach: f32, strength: f32) -> f32 {
    if reach <= 0.0 || distance >= reach || strength <= 0.0 {
        return 0.0;
    }
    let falloff = |span: f32| {
        let t = (1.0 - distance.max(0.0) / span).max(0.0);
        t * t * (3.0 - 2.0 * t)
    };
    (0.16 * falloff(reach) + 0.06 * falloff((reach * 0.25).max(1.0))) * strength.min(1.0)
}

/// A square nine-grid source for the compositor, or the whole rectangle for offline renders.
pub fn shadow_pixels(w: u32, h: u32, reach: f32, corner: f32, strength: f32, colour: Color) -> Vec<u8> {
    let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
    let corner = corner.clamp(0.0, (cx.min(cy) - reach).max(0.0));
    let (bx, by) = (cx - reach - corner, cy - reach - corner);
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        let qy = (y as f32 + 0.5 - cy).abs() - by;
        for x in 0..w {
            let qx = (x as f32 + 0.5 - cx).abs() - bx;
            let d = if qx > 0.0 && qy > 0.0 { qx.hypot(qy) } else { qx.max(qy) } - corner;
            let a = shadow_alpha(d, reach, strength);
            // The raw layer expects premultiplied BGRA.
            let channel = |v: f32| (v * a * 255.0).round() as u8;
            out.extend_from_slice(&[channel(colour.b), channel(colour.g), channel(colour.r), channel(1.0)]);
        }
    }
    out
}

/// Where a piece of glass is, in physical pixels of its overlay. `ax`/`ay` say which point of it
/// stays put while it grows: `(0.5, 1.0)` is the middle of the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
}

pub struct Glass {
    gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    props: CompositionPropertySet,
    backdrop: SpriteVisual,
    tint: SpriteVisual,
    /// Hardly a trace of white, and only while the glass is drawn anew.
    veil: SpriteVisual,
    shadow: SpriteVisual,
    rim: ShapeVisual,
    /// Clipped to the shape; its origin is the overlay's origin.
    pub content: ContainerVisual,
    /// Not clipped; its origin is the overlay's origin too.
    pub above: ContainerVisual,
    anchor: Cell<(f32, f32)>,
    values: RefCell<[Animated; 5]>,
    visible: Cell<bool>,
    pressed: Cell<bool>,
    background_opacity: Cell<f32>,
    shadow_opacity: Cell<f32>,
    lifted: Cell<f32>,
    fade_until: Cell<Option<Instant>>,
    /// Blurs what other glass of the same window shows underneath.
    frost: RefCell<Option<SpriteVisual>>,
}

const NAMES: [&HSTRING; 5] = [h!("px"), h!("py"), h!("w"), h!("h"), h!("r")];

impl Glass {
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Glass> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in NAMES.iter().chain(&[h!("ax"), h!("ay")]) {
            props.InsertScalar(n, 0.0)?;
        }
        props.InsertScalar(h!("stroke"), 1.0)?;
        let expr = |e: &HSTRING| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(e)?;
            x.SetReferenceParameter(h!("g"), &props)?;
            Ok(x)
        };
        const POS: &str = "Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay)";
        let pos2 = expr(&HSTRING::from(POS))?;
        let pos3 = expr(&HSTRING::from("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?;
        let size = expr(h!("Vector2(g.w, g.h)"))?;
        // Leave one physical pixel between arcs, even during a width spring.
        // Coincident endpoints can leave a hairline down the middle of a capsule.
        let corner = "Min(g.r, Max(Min(g.w, g.h) * 0.5 - 0.5, 0))";
        let radius = expr(&HSTRING::from(format!("Vector2({corner}, {corner})")))?;

        let geo = c.CreateRoundedRectangleGeometry()?;
        geo.StartAnimation(h!("Offset"), &pos2)?;
        geo.StartAnimation(h!("Size"), &size)?;
        geo.StartAnimation(h!("CornerRadius"), &radius)?;

        let root = c.CreateContainerVisual()?;
        let shadow = c.CreateSpriteVisual()?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
        let (backdrop, tint, veil) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        veil.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 1, R: 255, G: 255, B: 255 })?)?;
        veil.SetOpacity(0.0)?;
        for v in [&backdrop, &tint, &veil] {
            v.StartAnimation(h!("Offset"), &pos3)?;
            v.StartAnimation(h!("Size"), &size)?;
            body.Children()?.InsertAtTop(v)?;
        }
        let content = c.CreateContainerVisual()?;
        body.Children()?.InsertAtTop(&content)?;
        let above = c.CreateContainerVisual()?;

        let rim = c.CreateShapeVisual()?;
        rim.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        let line = c.CreateRoundedRectangleGeometry()?;
        line.StartAnimation(h!("Offset"), &expr(h!("Vector2(g.px - g.w * g.ax + g.stroke * 0.5, g.py - g.h * g.ay + g.stroke * 0.5)"))?)?;
        line.StartAnimation(h!("Size"), &expr(h!("Vector2(Max(g.w - g.stroke, 0), Max(g.h - g.stroke, 0))"))?)?;
        let inset = format!("Max({corner} - g.stroke * 0.5, 0)");
        line.StartAnimation(h!("CornerRadius"), &expr(&HSTRING::from(format!("Vector2({inset}, {inset})")))?)?;
        let shape = c.CreateSpriteShapeWithGeometry(&line)?;
        shape.SetStrokeThickness(1.0)?;
        rim.Shapes()?.Append(&shape)?;

        let kids = root.Children()?;
        kids.InsertAtTop(&shadow)?;
        kids.InsertAtTop(&body)?;
        kids.InsertAtTop(&rim)?;
        kids.InsertAtTop(&above)?;
        root.SetIsVisible(false)?;
        Ok(Glass {
            gfx: gfx.clone(),
            root,
            props,
            backdrop,
            tint,
            veil,
            shadow,
            rim,
            content,
            above,
            anchor: Cell::new((0.0, 0.0)),
            values: RefCell::new([Animated::new(0.0); 5]),
            visible: Cell::new(false),
            pressed: Cell::new(false),
            background_opacity: Cell::new(1.0),
            shadow_opacity: Cell::new(1.0),
            lifted: Cell::new(0.0),
            fade_until: Cell::new(None),
            frost: RefCell::new(None),
        })
    }

    /// For glass that lies on other glass. The live backdrop only knows what is behind the window, so
    /// without this the text underneath would shine through. Call it before `style`.
    pub fn over(&self) -> Result<()> {
        let v = self.gfx.compositor.CreateSpriteVisual()?;
        v.StartAnimation(h!("Offset"), &self.expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
        v.StartAnimation(h!("Size"), &self.expr(h!("Vector2(g.w, g.h)"))?)?;
        self.backdrop.Parent()?.Children()?.InsertAbove(&v, &self.backdrop)?;
        self.frost.replace(Some(v));
        Ok(())
    }
    /// A formula in which `g` is the shape.
    fn expr(&self, e: &HSTRING) -> Result<ExpressionAnimation> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(e)?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        Ok(x)
    }

    pub fn style(&self, s: &GlassStyle, p: &Palette) -> Result<()> {
        let c = &self.gfx.compositor;
        match &s.backdrop {
            Backdrop::Live => {
                if let Ok(behind) = c.CreateHostBackdropBrush() {
                    // Raw blur washes colours out; put some life back.
                    let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
                    let fx = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, if p.dark { 1.55 } else { 1.35 });
                    let brush = c.CreateEffectFactory(&fx)?.CreateBrush()?;
                    brush.SetSourceParameter(h!("behind"), &behind)?;
                    self.backdrop.SetBrush(&brush)?;
                } else {
                    self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?;
                }
            }
            Backdrop::Wallpaper(b) => self.backdrop.SetBrush(b)?,
            Backdrop::Solid => self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?,
        }
        if let Some(f) = &*self.frost.borrow() {
            let live = matches!(s.backdrop, Backdrop::Live);
            if live {
                let src = CompositionEffectSourceParameter::Create(h!("below"))?;
                let brush = c.CreateEffectFactory(&Effect::blur(src.cast::<IGraphicsEffectSource>()?, s.frost_radius))?.CreateBrush()?;
                brush.SetSourceParameter(h!("below"), &c.CreateBackdropBrush()?)?;
                f.SetBrush(&brush)?;
            }
            f.SetIsVisible(live)?;
        }
        // The wallpaper is drawn as if the sprite were the whole screen.
        let expr = |e: &HSTRING| self.expr(e);
        if let Backdrop::Wallpaper(_) = s.backdrop {
            self.backdrop.StopAnimation(h!("Offset"))?;
            self.backdrop.StopAnimation(h!("Size"))?;
            self.backdrop.SetOffset(Vector3::default())?;
            self.backdrop.SetSize(self.rim.Size()?)?;
        } else {
            self.backdrop.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
            self.backdrop.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
        }
        let tint = c.CreateLinearGradientBrush()?;
        tint.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        tint.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        tint.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(p.tint.0))?)?;
        tint.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(p.tint.1))?)?;
        self.tint.SetBrush(&tint)?;

        let rim = c.CreateLinearGradientBrush()?;
        rim.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        rim.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(p.rim.0))?)?;
        rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(p.rim.1))?)?;
        let line = self.rim.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?;
        line.SetStrokeBrush(&rim)?;
        self.props.InsertScalar(h!("stroke"), p.rim_width)?;
        line.SetStrokeThickness(p.rim_width)?;

        let Some(shadow) = &s.shadow else { return self.shadow.SetBrush(None::<&CompositionBrush>) };
        self.shadow.SetBrush(shadow)?;
        let r = s.shadow_reach;
        self.shadow.StartAnimation(h!("Offset"), &expr(&HSTRING::from(format!("Vector3(g.px - g.w * g.ax - {r}, g.py - g.h * g.ay - {}, 0)", r - s.shadow_drop)))?)?;
        self.shadow.StartAnimation(h!("Size"), &expr(&HSTRING::from(format!("Vector2(g.w + {}, g.h + {})", r * 2.0, r * 2.0)))?)
    }

    pub fn resize_overlay(&self, w: f32, h: f32) -> Result<()> {
        let s = Vector2 { X: w, Y: h };
        self.rim.SetSize(s)?;
        self.content.Parent()?.cast::<Visual>()?.SetSize(s)
    }

    /// Tie content of size `w`×`h` to the resting point: while the glass grows from its bottom
    /// edge the content stays on that edge and is only uncovered.
    pub fn pin(&self, v: &ContainerVisual, w: f32, h: f32) -> Result<()> {
        v.SetSize(Vector2 { X: w, Y: h })?;
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(g.px - {w} * g.ax, g.py - {h} * g.ay, 0)")))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("Offset"), &x)
    }

    fn numbers(&self, s: Shape) -> [f32; 5] {
        let (ax, ay) = self.anchor.get();
        [s.rect.x + s.rect.w * ax, s.rect.y + s.rect.h * ay, s.rect.w, s.rect.h, s.radius]
    }

    /// Change the resting point without moving anything.
    pub fn set_anchor(&self, ax: f32, ay: f32) -> Result<()> {
        if self.anchor.get() == (ax, ay) {
            return Ok(());
        }
        let now = Instant::now();
        let shape = self.shape(now);
        self.anchor.set((ax, ay));
        self.props.InsertScalar(h!("ax"), ax)?;
        self.props.InsertScalar(h!("ay"), ay)?;
        self.move_to(shape, None)
    }

    /// Head for a shape. `None` jumps there.
    pub fn move_to(&self, s: Shape, spring: Option<Spring>) -> Result<()> {
        let now = Instant::now();
        let target = self.numbers(s);
        let mut vals = self.values.borrow_mut();
        for (i, a) in vals.iter_mut().enumerate() {
            if a.target() == target[i] && (spring.is_some() || a.settled(now)) {
                continue;
            }
            drive(&self.gfx.compositor, &self.props, NAMES[i], a, target[i], spring, now)?;
        }
        Ok(())
    }
    /// Put what has arrived where it belongs once more. A spring that runs while the screen is off can get
    /// stuck on its way, and nothing tells.
    pub fn settle(&self) -> Result<()> {
        let now = Instant::now();
        for (a, name) in self.values.borrow_mut().iter_mut().zip(NAMES) {
            if a.settled(now) {
                let to = a.target();
                drive(&self.gfx.compositor, &self.props, name, a, to, None, now)?;
            }
        }
        Ok(())
    }
    /// Where it is on screen right now.
    pub fn shape(&self, now: Instant) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].value(now));
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn target(&self) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].target());
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    /// How long until nothing of it is more than a pixel from where it belongs.
    pub fn left(&self, now: Instant) -> Duration {
        self.values.borrow().iter().map(|v| v.left(now, 1.0)).max().unwrap_or_default()
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.values.borrow().iter().all(|v| v.settled(now))
    }
    pub fn visible(&self) -> bool {
        self.visible.get()
    }
    pub fn show(&self) -> Result<()> {
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, None, 1.0, Duration::ZERO, Duration::ZERO)?;
        scale(&self.root, None, 1.0, None, Duration::ZERO)
    }
    pub fn hide(&self) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(None);
        self.root.SetIsVisible(false)
    }
    /// Have all of it drawn again for a moment. Windows keeps the blur it has until something in front of
    /// it changes, even one that was made while other glass was open.
    pub fn freshen(&self) -> Result<()> {
        fade(&self.veil, Some(1.0), 0.0, Duration::from_millis(1500), Duration::ZERO)
    }
    /// Only what is in it can be seen, because it lies on glass that is there for several.
    pub fn bare(&self, on: bool, time: Duration) -> Result<()> {
        self.bare_with_shadow(on, 1.0, time)
    }
    /// A bare island has no shadow. Otherwise the shadow can fade independently of the glass.
    pub fn bare_with_shadow(&self, on: bool, shadow: f32, time: Duration) -> Result<()> {
        self.background(if on { 0.0 } else { 1.0 }, shadow, time)
    }
    /// Leave content and hit targets alone while the glass fades.
    pub fn background(&self, opacity: f32, shadow: f32, time: Duration) -> Result<()> {
        let opacity = opacity.clamp(0.0, 1.0);
        let target = (shadow * opacity).clamp(0.0, 1.0);
        if self.shadow_opacity.replace(target) != target {
            fade(&self.shadow, None, target, time, Duration::ZERO)?;
        }
        if self.background_opacity.replace(opacity) == opacity {
            return Ok(());
        }
        let parts: [Visual; 3] = [self.backdrop.cast()?, self.tint.cast()?, self.rim.cast()?];
        parts.iter().try_for_each(|v| fade(v, None, opacity, time, Duration::ZERO))
    }
    /// It ends where windows begin, so it throws no shadow on them.
    pub fn flat(&self) -> Result<()> {
        self.shadow.SetIsVisible(false)
    }
    /// Give way a little under the finger.
    pub fn press(&self, down: bool, on: Option<Spring>) -> Result<()> {
        if self.pressed.replace(down) == down {
            return Ok(());
        }
        let r = self.target().rect;
        self.root.SetCenterPoint(Vector3 { X: r.cx(), Y: r.cy(), Z: 0.0 })?;
        scale(&self.root, None, if down { 0.955 } else { 1.0 }, on, Duration::ZERO)
    }
    /// Rise towards the pointer by `dy` pixels; 0 to lie down again.
    pub fn lift(&self, dy: f32, on: Option<Spring>) -> Result<()> {
        if self.lifted.replace(dy) == dy {
            return Ok(());
        }
        go(&self.root, h!("Offset.Y"), None, dy, on, Duration::ZERO)
    }
    /// The point that stays while the glass grows, for expressions about it.
    pub(crate) fn rest(&self, v: &Visual) -> Result<()> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(h!("Vector3(g.px, g.py, 0)"))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("CenterPoint"), &x)
    }
    pub fn anchor(&self) -> (f32, f32) {
        self.anchor.get()
    }
    /// Fade and scale in from the point nearest its owner.
    pub fn pop_in(&self, from: (f32, f32), time: Duration) -> Result<()> {
        self.show()?;
        if time.is_zero() {
            return Ok(());
        }
        self.root.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        fade(&self.root, Some(0.0), 1.0, time, Duration::ZERO)?;
        zoom(&self.root, Some(0.93), 1.0, time)
    }
    pub fn pop_out(&self, time: Duration) -> Result<()> {
        if time.is_zero() || !self.visible() {
            return self.hide();
        }
        self.fade_out(time)?;
        zoom(&self.root, None, 0.96, time)
    }
    /// A full panel recedes to its opening scale before the glass disappears.
    pub fn dismiss(&self, time: Duration) -> Result<()> {
        if time.is_zero() || !self.visible() {
            return self.hide();
        }
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        fade_late(&self.root, 0.0, time, Duration::ZERO)?;
        zoom(&self.root, None, 0.93, time)
    }
    /// Appear in place. On its way out it turns around where it is.
    pub fn fade_in(&self, time: Duration) -> Result<()> {
        let from = (!self.leaving()).then_some(0.0);
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, from, 1.0, time, Duration::ZERO)
    }
    pub fn fade_out(&self, time: Duration) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        fade(&self.root, None, 0.0, time, Duration::ZERO)
    }
    /// On its way out, but still to be seen.
    pub fn leaving(&self) -> bool {
        self.fade_until.get().is_some()
    }
    /// Finish a `pop_out`. Returns when to call again.
    pub fn tick(&self, now: Instant) -> Result<Option<Instant>> {
        match self.fade_until.get() {
            Some(t) if now >= t => self.hide().map(|_| None),
            other => Ok(other),
        }
    }
}

// Windows 10 can keep posting a message per frame after a spring is at rest.
// Keep the object alive until the final write, so its address cannot be reused.
#[derive(Default)]
struct Springs {
    pending: HashMap<(usize, HSTRING), (CompositionObject, Instant, f32)>,
    earliest: Option<Instant>,
}
thread_local! { static SPRINGS: RefCell<Springs> = RefCell::new(Springs::default()); }

fn remember(o: CompositionObject, name: &HSTRING, spring: Spring, target: f32, delay: Duration) {
    // Allow for the extra linear factor in critically damped motion, even on a 4K display.
    let end = Instant::now() + delay + Duration::from_secs_f32(spring.settle(0.000_001));
    SPRINGS.with_borrow_mut(|s| {
        s.pending.insert((o.as_raw() as usize, name.clone()), (o, end, target));
        s.earliest = Some(s.earliest.map_or(end, |t| t.min(end)));
    });
}

pub(crate) fn replaced(o: &CompositionObject, name: &HSTRING) {
    SPRINGS.with_borrow_mut(|s| {
        if !s.pending.is_empty() {
            s.pending.remove(&(o.as_raw() as usize, name.clone()));
            if s.pending.is_empty() {
                s.earliest = None;
            }
        }
    });
}

/// Complete due springs on their owning UI thread. No per-frame timer.
pub fn settle_springs(now: Instant) -> Option<Instant> {
    SPRINGS.with_borrow_mut(|s| {
        if s.earliest.is_some_and(|end| end <= now) {
            s.earliest = None;
            s.pending.retain(|(_, name), (o, end, target)| {
                if *end <= now {
                    let _ = write_scalar(o, name, *target);
                    false
                } else {
                    s.earliest = Some(s.earliest.map_or(*end, |t| t.min(*end)));
                    true
                }
            });
        }
        s.earliest
    })
}

pub fn clear_springs() {
    SPRINGS.with_borrow_mut(|s| *s = Springs::default());
}

/// Run one number on a spring in the compositor, starting from where it is and how fast it moves.
pub fn drive(c: &Compositor, props: &CompositionPropertySet, name: &HSTRING, a: &mut Animated, target: f32, spring: Option<Spring>, now: Instant) -> Result<()> {
    let from = a.value(now);
    let v = a.go(now, target, spring);
    match spring {
        Some(s) if !a.settled(now) => {
            let x = c.CreateSpringScalarAnimation()?;
            x.SetDampingRatio(s.zeta)?;
            x.SetPeriod(span(s.period()))?;
            x.SetInitialValue(&single(from)?)?;
            x.SetInitialVelocity(v)?;
            x.SetFinalValue(&single(target)?)?;
            props.StartAnimation(name, &x)?;
            remember(props.cast()?, name, s, target, Duration::ZERO);
            Ok(())
        }
        _ => {
            props.InsertScalar(name, target)?;
            put(props, name, target)
        }
    }
}

pub fn fade(v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    fade_by(ease, v, from, to, time, delay)
}
/// Stays in sight for most of the time, for what should be seen leaving.
pub fn fade_late(v: &impl Interface, to: f32, time: Duration, delay: Duration) -> Result<()> {
    fade_by(|c| c.CreateCubicBezierEasingFunction(Vector2 { X: 0.4, Y: 0.0 }, Vector2 { X: 0.85, Y: 1.0 }), v, None, to, time, delay)
}
fn fade_by(ease: impl Fn(&Compositor) -> Result<CubicBezierEasingFunction>, v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    if time.is_zero() {
        v.SetOpacity(to)?;
        return put(&v, h!("Opacity"), to);
    }
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time))?;
    if !delay.is_zero() {
        a.SetDelayTime(span(delay))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    v.StartAnimation(h!("Opacity"), &a)
}

/// Both sides of a visual's size, each animated on its own: other movements touch only one of them.
const SIDES: [&HSTRING; 2] = [h!("Scale.X"), h!("Scale.Y")];

pub fn zoom(v: &impl Interface, from: Option<f32>, to: f32, time: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time.max(Duration::from_millis(1))))?;
    let o: CompositionObject = v.cast()?;
    SIDES.iter().try_for_each(|n| {
        o.StartAnimation(n, &a)?;
        replaced(&o, n);
        Ok(())
    })
}

/// Set one number of something that may be moving, at once. An animation surely takes the place of
/// the one before. A value set after stopping that one can get lost, because the compositor skips
/// what it believes to be there already and does not know where the animation has got to.
pub fn put(o: &impl Interface, name: &HSTRING, v: f32) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    write_scalar(&o, name, v)?;
    replaced(&o, name);
    Ok(())
}

fn write_scalar(o: &CompositionObject, name: &HSTRING, v: f32) -> Result<()> {
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(span(Duration::from_millis(1)))?;
    o.StartAnimation(name, &a)
}

/// Send one number of something to a value: on a spring that starts from where it is, as fast as it
/// moves, or from `from`; without a spring at once. It sets out `after` a while.
pub fn go(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    // A spring without a way to go would not even start, and leave everything as it is.
    let Some(s) = on.filter(|_| from != Some(to)) else {
        return put(o, name, to);
    };
    spring_to(o, name, from, to, s, after, None)
}

pub(crate) fn spring_to(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, s: Spring, after: Duration, velocity: Option<f32>) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let a = o.Compositor()?.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetFinalValue(&single(to)?)?;
    if let Some(f) = from {
        a.SetInitialValue(&single(f)?)?;
    }
    if let Some(speed) = velocity {
        a.SetInitialVelocity(speed)?;
    }
    if !after.is_zero() {
        a.SetDelayTime(span(after))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    o.StartAnimation(name, &a)?;
    remember(o, name, s, to, after);
    Ok(())
}
pub fn scale(v: &impl Interface, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    SIDES.iter().try_for_each(|n| go(v, n, from, to, on, after))
}

/// Quick start, long soft landing.
pub fn ease(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1.0 }, Vector2 { X: 0.3, Y: 1.0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::WinRT::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    #[test]
    fn an_offset_shadow_cannot_reveal_a_second_dark_silhouette() {
        for reach in [17., 34., 68., 102.] {
            let peak = shadow_alpha(0., reach, 1.);
            assert!((0.18..=0.23).contains(&peak));
            assert_eq!(shadow_alpha(-18., reach, 1.), peak);
            assert_eq!(shadow_alpha(0., reach, 0.), 0.);
            assert_eq!(shadow_alpha(reach, reach, 1.), 0.);
            let mut last = peak;
            for step in 1..=100 {
                let d = reach * step as f32 / 100.;
                let a = shadow_alpha(d, reach, 1.);
                assert!(a >= 0. && a <= last);
                assert!((shadow_alpha(d, reach, 0.5) - a * 0.5).abs() < 1e-6);
                last = a;
            }
        }
    }

    #[test]
    fn the_nine_grid_and_the_full_preview_share_edges_and_premultiplied_colour() {
        let red = smooth_shapes::color::rgb(0xff0000);
        for (reach, corner) in [(17, 0), (34, 22), (68, 33)] {
            let n = 2 * (reach + corner) + 2;
            let source = shadow_pixels(n, n, reach as f32, corner as f32, 1., red);
            let preview = shadow_pixels(n + 80, n + 12, reach as f32, corner as f32, 1., red);
            for y in 0..n {
                for x in 0..n {
                    let a = ((y * n + x) * 4) as usize;
                    let row = if y < n / 2 { y } else { y + 12 };
                    let col = if x < n / 2 { x } else { x + 80 };
                    let b = ((row * (n + 80) + col) * 4) as usize;
                    assert_eq!(&source[a..a + 4], &preview[b..b + 4]);
                    assert_eq!(&source[a..a + 3], &[0, 0, source[a + 3]]);
                }
            }
            let max = source.as_chunks::<4>().0.iter().map(|p| p[3]).max().unwrap();
            assert_eq!(max, 56);
            assert!(source[..4 * n as usize].iter().all(|&v| v == 0));
        }
    }

    // Pump the compositor on this test thread without opening a window.
    fn messages(ms: u32) -> usize {
        unsafe {
            let timer = SetTimer(None, 0, ms, None);
            assert_ne!(timer, 0);
            let mut m = MSG::default();
            let mut count = 0;
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message == WM_TIMER && m.hwnd.0.is_null() && m.wParam.0 == timer {
                    break;
                }
                DispatchMessageW(&m);
                count += 1;
            }
            KillTimer(None, timer).unwrap();
            count
        }
    }

    #[test]
    #[ignore = "requires an interactive Windows compositor"]
    fn a_settled_spring_leaves_the_message_loop_idle() -> Result<()> {
        let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(options)? };
        let c = Compositor::new()?;
        let v = c.CreateContainerVisual()?;
        let spring = Spring::new(24., 0.8);
        go(&v, h!("Offset.X"), Some(200.), 0., Some(spring), Duration::ZERO)?;
        let end = settle_springs(Instant::now()).unwrap();
        messages(1200);
        assert!(end <= Instant::now());
        assert_eq!(settle_springs(Instant::now()), None);
        messages(100);
        let idle = messages(500);
        assert!(idle < 6, "{idle} messages while idle");
        Ok(())
    }

    #[test]
    fn spring_completion_respects_delays_retargeting_and_keyframes() -> Result<()> {
        let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(options)? };
        let c = Compositor::new()?;
        let v: Visual = c.CreateContainerVisual()?.cast()?;
        let s = Spring::new(20., 0.8);
        let x = h!("Offset.X");
        go(&v, x, Some(100.), 0., Some(s), Duration::ZERO)?;
        let first = settle_springs(Instant::now()).unwrap();
        go(&v, x, None, 80., Some(s), Duration::from_secs(2))?;
        let second = settle_springs(first).unwrap();
        assert!(second >= first + Duration::from_secs(2));
        assert_eq!(SPRINGS.with_borrow(|s| s.pending.len()), 1);
        crate::parts::push(&v, 40., 20., s)?;
        scale(&v, None, 2., Some(s), Duration::ZERO)?;
        assert_eq!(SPRINGS.with_borrow(|s| s.pending.len()), 4);
        crate::play::hop(&v, 12., Duration::from_millis(250))?;
        assert_eq!(SPRINGS.with_borrow(|s| s.pending.len()), 1);
        put(&v, x, 42.)?;
        assert_eq!(settle_springs(Instant::now()), None);
        crate::play::dip(&v, 10., Some(s))?;
        zoom(&v, None, 0.95, Duration::from_millis(150))?;
        assert_eq!(SPRINGS.with_borrow(|s| s.pending.len()), 1);
        assert_eq!(settle_springs(second), None);
        Ok(())
    }
}
