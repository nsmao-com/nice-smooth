//! One screen: its two windows, the islands and whatever is open above them.
use crate::band::{Art, Request, Tones};
use crate::clips::Flight;
use crate::layout;
use crate::state::*;
use crate::surface::{px, Cx, Place, Surface};
use crate::ui::{Ctx, Spot};
use crate::views;
use crate::win;
use smooth_compose::parts::{Frame, Lens};
use smooth_compose::play::{Away, Carrier, Held, Touch};
use smooth_compose::{Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Shape, Thumbs};
use smooth_core::color::Color;
use smooth_core::config::{Backing, BackingStyle, Corner, Edge, Island, LevelAt, StartAt, SwitcherAt, TrayDrop};
use smooth_core::{rect, Rect};
use smooth_motion::Motion;
use smooth_platform::taskbar::Strip;
use smooth_platform::tray;
use smooth_platform::util::Monitor;
use smooth_platform::wins::Landing;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::RECT;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// The three buttons of a window together, in pixels at 100 % scaling.
const BUTTONS: f32 = 138.0;

/// Pixels those buttons take on a screen. They follow its scaling, not the size chosen for the bar.
fn buttons(scale: f32, width: i32) -> i32 {
    ((BUTTONS * scale).round() as i32).min(width)
}

/// Something open on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub what: What,
    pub monitor: isize,
    /// What it belongs to: an island, a button, the point of a click.
    pub from: Rect,
}

/// A window taken from the bar by its picture, on its way to another place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cargo {
    pub win: isize,
    /// The pointer, on the desktop, and where on the picture it holds it, in units of the interface.
    pub at: (i32, i32),
    pub grip: (f32, f32),
    /// The part of the desktop where letting go puts it back.
    pub home: Rect,
    /// Where it goes when it is let go now, if anywhere.
    pub to: Option<Landing>,
}

/// Win+B can open the tray overflow instead of Quick settings. Keep the
/// original owner of each panel when the pill isn't used on this display.
pub fn quick_origin(st: &State, monitor: isize, what: &What) -> Island {
    if st.cfg.quick.at_pill && st.islands_on(monitor).any(|i| i == Island::Pill) {
        Island::Pill
    } else if *what == What::Widget(Island::Tray) {
        Island::Tray
    } else {
        Island::Status
    }
}

fn panel_anchor(st: &State, monitor: isize, p: &Panel, places: &[(Island, Rect)]) -> Rect {
    if matches!(p.what, What::Quick(_) | What::Widget(Island::Tray)) && quick_origin(st, monitor, &p.what) == Island::Pill {
        return places.iter().find(|p| p.0 == Island::Pill).map_or(p.from, |p| p.1);
    }
    layout::anchored(&p.what, p.from, places)
}

/// Which island a panel grows out of, if it does.
pub fn grows_from(st: &State, w: &What, monitor: isize) -> Option<Island> {
    if !st.cfg.bar.panels_float() {
        let separate = match w {
            What::Quick(_) | What::Widget(Island::Tray) => Some(quick_origin(st, monitor, w)),
            What::Start if st.cfg.search.start_at == StartAt::Apps => Some(Island::Apps),
            What::Calendar => Some(Island::Clock),
            What::Clips => Some(Island::Clipboard),
            _ => None,
        };
        if let Some(i) = separate.filter(|&i| st.islands_on(monitor).any(|shown| shown == i)) {
            return Some(i);
        }
    }
    panel_owner(w).filter(|_| !floats(st, w))
}
/// Whether a panel that could grow out of an island opens beside the bar instead. Start can do so on its own.
pub fn floats(st: &State, w: &What) -> bool {
    let start_floats = match st.cfg.search.start_at {
        StartAt::Pill => st.cfg.bar.split,
        StartAt::Apps => false,
        StartAt::Middle | StartAt::Button | StartAt::Dock | StartAt::Bottom => true,
    };
    matches!(w, What::Meters | What::Processes) || panel_owner(w).is_some() && (st.cfg.bar.panels_float() || *w == What::Start && start_floats)
}

/// The island that normally expands, even when the panel is set to float.
pub fn panel_owner(w: &What) -> Option<Island> {
    match w {
        What::Home | What::Player | What::Start | What::Code | What::Clips | What::Shot | What::Update => Some(Island::Pill),
        What::Quick(_) => Some(Island::Status),
        _ => layout::widget_owner(w),
    }
}
pub fn in_the_middle(w: &What) -> bool {
    matches!(w, What::Settings(_) | What::Welcome(_) | What::Switcher | What::Run)
}

/// Room around the bar for its shadow, for magnified apps and for the light where the pointer calls it.
const REACH: f32 = 40.0;
/// A few pixels of transparent hit area close the seams between neighbouring
/// islands without changing what is painted. This keeps edge clicks reliable
/// at fractional display scales and when the bar is magnified.
const EDGE_HIT_PAD: f32 = 4.0;

fn edge_hit_rect(r: Rect, width: f32, pad: f32) -> Rect {
    let left = (r.x - pad).max(0.0);
    let right = (r.right() + pad).min(width);
    rect(left, r.y, (right - left).max(0.0), r.h)
}

/// Tie what is drawn to the edge of the window that stays where it is when its height changes.
fn pin(desk: &ContainerVisual, edge: Edge, h: i32) -> Result<()> {
    let (part, y) = if edge == Edge::Bottom { (1.0, -h as f32) } else { (0.0, 0.0) };
    desk.SetRelativeOffsetAdjustment(Vector3 { X: 0.0, Y: part, Z: 0.0 })?;
    desk.SetOffset(Vector3 { X: 0.0, Y: y, Z: 0.0 })
}

/// How much of the bar a screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Here,
    /// Only the pill, because it has something to say.
    Pill,
    /// A non-interactive level indicator instead of the pill.
    Level {
        light: bool,
    },
    /// Only the clock, while the rest of the bar is hidden.
    Clock,
    /// User-selected islands, at their normal positions.
    Kept(u64),
    /// Nothing of it, but there is a panel in the middle of the screen.
    Panel,
    /// Nothing at all, and the window is gone too.
    Gone,
}

/// What decides about that.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    /// The bar is not wanted right now.
    pub away: bool,
    /// The pointer called it back.
    pub revealed: bool,
    /// Something belonging to the bar is open.
    pub used: bool,
    pub middle: bool,
    pub news: bool,
    pub clock: bool,
    pub kept: u64,
}
impl Side {
    pub fn kept(st: &State, monitor: isize) -> u64 {
        let bar = &st.cfg.bar;
        let kept = bar.kept_on(st.key(monitor));
        if bar.split || kept.is_empty() {
            return 0;
        }
        let meter = bar.combined() && st.visible_islands(monitor).any(|i| i.meter() && kept.contains(&i));
        st.islands_on(monitor).filter(|i| kept.contains(i) || meter && i.meter()).fold(0, |mask, i| mask | (1 << i as u32))
    }
    pub fn of(s: Scene) -> Side {
        match s {
            _ if !s.away || s.revealed || s.used => Side::Here,
            _ if s.kept != 0 => {
                let mut mask = s.kept;
                if s.news {
                    mask |= 1 << Island::Pill as u32;
                }
                if s.clock {
                    mask |= 1 << Island::Clock as u32;
                }
                Side::Kept(mask)
            }
            _ if s.news => Side::Pill,
            _ if s.clock => Side::Clock,
            _ if s.middle => Side::Panel,
            _ => Side::Gone,
        }
    }
    pub fn with_levels(self, st: &State, monitor: isize, full: bool) -> Side {
        if self != Side::Pill || !full || st.cfg.pill.levels == LevelAt::Pill || !st.cfg.bar.is_on(Island::Pill, st.key(monitor)) {
            return self;
        }
        match st.pill(monitor) {
            Pill::Volume => Side::Level { light: false },
            Pill::Light => Side::Level { light: true },
            _ => self,
        }
    }
    pub fn shows(self, i: Island) -> bool {
        match self {
            Side::Here => true,
            Side::Pill => i == Island::Pill,
            Side::Clock => i == Island::Clock,
            Side::Kept(mask) => mask & (1 << i as u32) != 0,
            Side::Level { .. } | Side::Panel | Side::Gone => false,
        }
    }
    fn kept_background(self, st: &State, monitor: isize, i: Island) -> f32 {
        if !matches!(self, Side::Kept(_) | Side::Clock) || !self.shows(i) || st.pal.edge.is_some() {
            return 1.;
        }
        // Temporary news and controls need a legible background even when
        // the user normally keeps a transparent pill on this monitor.
        if i == Island::Pill && !matches!(st.pill(monitor), Pill::Idle | Pill::Media) {
            return 1.;
        }
        st.cfg.bar.kept_opacity as f32 / 100.
    }
}

/// A wheel gesture belongs to the icon under the pointer, not the first
/// window that happens to share its executable on another display.
#[derive(Clone)]
pub struct AppLevel {
    pub exe: String,
    pub monitor: isize,
    pub from: Rect,
    pub level: Option<f32>,
    pub until: Instant,
}

impl AppLevel {
    fn tip(&self, monitor: isize, now: Instant, preview: Option<Rect>) -> Option<Panel> {
        if monitor != self.monitor || now >= self.until {
            return None;
        }
        // Keep the pictures and their close buttons clear.
        let from = preview.map_or(self.from, |r| rect(self.from.x, r.y, self.from.w, r.h));
        Some(Panel { monitor, from, what: views::bar::volume_tip(self.level?) })
    }
}

#[derive(Default, Clone)]
pub struct Shown {
    pub panel: Option<Panel>,
    /// Settings stays on its own screen while a taskbar panel owns the keyboard.
    pub parked: Option<Panel>,
    pub menu: Option<Panel>,
    pub flyout: Option<Panel>,
    pub tip: Option<Panel>,
    pub level: Option<AppLevel>,
    /// The colour preview outlives hover and the bar itself.
    pub picker: Option<Panel>,
    /// An island that is being dragged: on which screen, and where its middle is. On the others it only changes places.
    pub held: Option<(isize, Island, f32)>,
    /// Display and local pointer position over the app strip.
    pub lens: Option<(isize, f32)>,
    pub cargo: Option<Cargo>,
}

impl Shown {
    /// Only a panel anchored to this bar holds it open. Centred panels and
    /// the screenshot bubble work even with the other islands hidden.
    pub fn uses_bar(&self, monitor: isize) -> bool {
        match self.panel.as_ref().filter(|p| p.monitor == monitor) {
            Some(p) => !in_the_middle(&p.what) && p.what != What::Shot,
            None => self.menu.as_ref().is_some_and(|m| m.monitor == monitor),
        }
    }

    pub fn window_preview<'a>(&'a self, st: &'a State) -> Option<(&'a str, isize, Slot)> {
        let p = self.panel.as_ref()?;
        match &p.what {
            What::Windows(id) => Some((id, p.monitor, Slot::Pop)),
            What::Widget(Island::Apps) => Some((&st.more_preview.as_ref()?.app, p.monitor, Slot::Sheet)),
            _ => None,
        }
    }

    pub fn settings(&self) -> Option<&Panel> {
        self.parked.as_ref().or_else(|| self.panel.as_ref().filter(|p| matches!(p.what, What::Settings(_))))
    }

    pub fn park_settings(&mut self) {
        if self.panel.as_ref().is_some_and(|p| matches!(p.what, What::Settings(_))) {
            self.parked = self.panel.take();
        }
    }

    pub fn restore_settings(&mut self) -> Option<isize> {
        if self.panel.is_some() || self.menu.is_some() {
            return None;
        }
        let p = self.parked.take()?;
        let monitor = p.monitor;
        self.panel = Some(p);
        Some(monitor)
    }
}

/// The layers of a screen, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Flyout,
    Menu,
    Note,
    Sheet,
    Pop,
    Bar(Island),
    Settings,
}

/// How often to ask again for the same strip. Explorer may have its reasons, and asking moves maximised windows.
const STRIP_TRIES: u8 = 5;

/// Whether to ask Explorer for the strip once more. It gets a few tries, and all of them again once the strip has held.
fn ask_again(tries: &mut u8, lost: bool) -> bool {
    *tries = if lost { tries.saturating_add(1) } else { 0 };
    lost && *tries <= STRIP_TRIES
}

pub struct Overlay {
    pub m: Monitor,
    pub scale: f32,
    pub ctx: Ctx,
    pub show: isize,
    /// How much of the screen `show` covers, from the edge of the bar.
    show_h: i32,
    /// Holds everything at its place on the screen, whatever the height of `show`.
    desk: ContainerVisual,
    edge: Edge,
    /// How far the bar reaches from the edge, in units of the interface.
    depth: f32,
    pub input: isize,
    pub input_bounds: (i32, i32, i32, i32),
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    /// A point of glass above the bar, see `feel`.
    feeler: SpriteVisual,
    /// A separate piece of glass per active edge; the space between stays transparent.
    bands: [Option<Glass>; 2],
    decoration: Option<(Layer, Option<Art>)>,
    pub band_wall: Option<Rc<Bitmap>>,
    pub tones: Tones,
    dock: Option<Shape>,
    /// The thin line where a hidden bar is, and its colour.
    line: Option<(Frame, Color)>,
    /// The islands, and what opens above them.
    bars: ContainerVisual,
    panels: ContainerVisual,
    touch: Touch,
    style: GlassStyle,
    wall: Option<Layer>,
    lens: Lens,
    magnified: bool,
    thumbs: Thumbs,
    private_previews: bool,
    /// The opening zoom belongs to the popover, not to each page of its previews.
    preview_ready: Option<Instant>,
    thumbs_at: Option<Instant>,
    thumbs_for: Vec<(isize, Rect)>,
    strips: [Option<Strip>; 2],
    strip_at: Option<Instant>,
    strip_tries: u8,
    pub bar: Vec<(Island, Surface)>,
    desktop_hidden: bool,
    /// What takes each of them over the edge and back.
    carriers: Vec<(Island, Carrier)>,
    pop: Option<Surface>,
    sheet: Option<Surface>,
    settings: Option<Surface>,
    menu: Option<Surface>,
    flyout: Option<Surface>,
    note: Option<Surface>,
    tip: Option<Surface>,
    /// The picture under the pointer, and the outline and the shade of the place the window goes to.
    cargo: Option<Surface>,
    target: Option<[Frame; 2]>,
    leaving: Vec<(Surface, Option<Carrier>)>,
    /// Drag previews fading out after a drop, and when to remove them.
    fading_drags: Vec<(ContainerVisual, Instant)>,
    /// Only one screenshot can own the pill. Fading clipboard drags are independent.
    shot_flight: Option<ContainerVisual>,
    /// What is being dragged out of the stash.
    held: Option<Held>,
    region: Vec<(i32, i32, i32, i32, i32)>,
    pub side: Side,
    /// Start of the current uninterrupted request to leave this screen.
    pub hiding_since: Option<Instant>,
    /// The pill is out without the others, so it takes the middle of the screen.
    alone: bool,
    /// What was out of sight goes to its new place unseen.
    unseen: bool,
    /// Something is full screen here, and the edge belongs to it.
    kept_off: bool,
    /// Every click on this screen ends up with us.
    covers: bool,
    /// Pixels at the right end of that edge which are left to the buttons of a window.
    spared: i32,
    /// What a tray icon has opened, while this is to stay below it.
    guest: isize,
    hide_at: Option<Instant>,
    /// The showing window is gone from the screen.
    out: bool,
}

/// Start the maximised background just inside the strip. Its glass moves,
/// not the islands, their hit areas or the space reserved for windows.
fn folded_band(shape: Shape, scale: f32) -> Shape {
    let r = shape.rect;
    let inset = (r.w * 0.12).min(164. * scale);
    let (w, h) = (r.w - inset * 2., r.h * 0.75);
    Shape { rect: r.center(w, h), radius: w.min(h) * 0.5 }
}

impl Overlay {
    /// `covered`: something is full screen there, so it starts out of sight. `game`: as after `vanish`.
    pub fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor, covered: bool, game: bool) -> Result<Overlay> {
        let (show, input) = win::pair(m.x, m.y, m.w, m.h)?;
        Self::inside(gfx, st, m, show, input, covered, game).inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
    fn inside(gfx: &Rc<Gfx>, st: &State, m: &Monitor, show: isize, input: isize, covered: bool, game: bool) -> Result<Overlay> {
        let scale = m.scale * st.screen_size(m.id) / 100.0;
        let c = &gfx.compositor;
        // Not the topmost layer: live pictures of windows go above it.
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(show), false)? };
        let root = c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        target.SetRoot(&root)?;
        let desk = c.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&desk)?;
        let edge = st.edges_on(m.id).next().unwrap_or(st.cfg.bar.edge);
        pin(&desk, edge, m.h)?;
        let (bars, panels) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let touch = Touch::new(gfx, (620.0 * scale, 150.0 * scale), Self::glow(st))?;
        let feeler = c.CreateSpriteVisual()?;
        feeler.SetSize(Vector2 { X: 1.0, Y: 1.0 })?;
        // Keep the blur sample active but below half an 8-bit colour step.
        feeler.SetOpacity(1.0 / 1024.0)?;
        desk.Children()?.InsertAtTop(&feeler)?;
        desk.Children()?.InsertAtTop(&touch.visual)?;
        desk.Children()?.InsertAtTop(&bars)?;
        desk.Children()?.InsertAtTop(&panels)?;
        let o = Overlay {
            ctx: Ctx { apps: 0, monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale },
            m: m.clone(),
            scale,
            show,
            show_h: m.h,
            desk,
            edge,
            depth: layout::strip(st),
            input,
            input_bounds: (0, 0, 1, 1),
            gfx: gfx.clone(),
            _target: target,
            feeler,
            bands: [None, None],
            decoration: None,
            band_wall: None,
            tones: Tones::default(),
            dock: None,
            line: None,
            bars,
            panels,
            touch,
            style: Self::glass_style(gfx, Backdrop::Solid, scale, st, edge)?,
            wall: None,
            lens: Lens::new(gfx)?,
            magnified: false,
            thumbs: Thumbs::new(show),
            private_previews: st.private_previews(m.id),
            preview_ready: None,
            thumbs_at: None,
            thumbs_for: vec![],
            strips: [None, None],
            strip_at: None,
            strip_tries: 0,
            bar: vec![],
            desktop_hidden: false,
            carriers: vec![],
            pop: None,
            sheet: None,
            settings: None,
            menu: None,
            flyout: None,
            note: None,
            tip: None,
            cargo: None,
            target: None,
            leaving: vec![],
            fading_drags: vec![],
            shot_flight: None,
            held: None,
            region: vec![],
            side: if covered { Side::Gone } else { Side::Here },
            hiding_since: None,
            alone: false,
            unseen: false,
            kept_off: covered,
            covers: false,
            spared: 0,
            guest: 0,
            hide_at: None,
            out: false,
        };
        if !covered {
            win::visible(show, true);
        }
        if !game {
            win::visible(input, true);
        }
        Ok(o)
    }
    /// Where the icon of an app rests, in pixels of the desktop.
    pub fn icon(&self, id: &str) -> Option<[i16; 4]> {
        let bar = self.surface(Slot::Bar(Island::Apps)).filter(|_| self.side.shows(Island::Apps))?;
        let r = bar.page.out.sprites.iter().find(|s| s.key == id)?.r.offset(bar.rect.x, bar.rect.y);
        pixels(r, self.scale, (self.m.x, self.m.y))
    }
    fn glass_style(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, st: &State, edge: Edge) -> Result<GlassStyle> {
        GlassStyle::with_shadow(gfx, backdrop, scale, st.glass_shadow(), edge == Edge::Top)
    }
    fn glow(st: &State) -> Color {
        st.pal.accent.alpha(0.55)
    }
    /// Pixels of the window as units of the interface.
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }
    /// The keyboard on the screen covers this part of the desktop: everything moves above it.
    pub fn make_room(&mut self, keyboard: Option<(i32, i32, i32, i32)>) {
        let m = &self.m;
        let free = keyboard.map_or(m.h, |r| smooth_core::layout::above_keyboard((m.x, m.y, m.x + m.w, m.y + m.h), r));
        self.ctx.h = free as f32 / self.scale;
    }
    /// Pixels of the desktop as units of the interface on this screen.
    pub fn desktop_point(&self, sx: i32, sy: i32) -> (f32, f32) {
        self.point(sx - self.m.x, sy - self.m.y)
    }
    /// The other way round: a point, and the rectangle it is in.
    pub fn on_desktop(&self, at: (f32, f32), r: Rect) -> (i32, i32, RECT) {
        let point = |x: f32, y: f32| (self.m.x + (x * self.scale).round() as i32, self.m.y + (y * self.scale).round() as i32);
        let ((x, y), (left, top), (right, bottom)) = (point(at.0, at.1), point(r.x, r.y), point(r.right(), r.bottom()));
        (x, y, RECT { left, top, right, bottom })
    }

    /// Glass made of a blurred picture of the wallpaper; `None` for live blur or a plain colour.
    pub fn restyle(&mut self, st: &State, motion: Motion, solid: bool, wall: Option<&Rc<Bitmap>>) -> Result<()> {
        if let Some((_, cache)) = &mut self.decoration {
            *cache = None;
        }
        let backdrop = match wall {
            _ if solid => Backdrop::Solid,
            Some(b) => {
                let l = self.gfx.layer()?;
                l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0))?;
                l.stretch()?;
                let brush = l.brush().cast()?;
                self.wall = Some(l);
                Backdrop::Wallpaper(brush)
            }
            None => Backdrop::Live,
        };
        self.style = Self::glass_style(&self.gfx, backdrop, self.scale, st, self.edge)?;
        self.feel(st)?;
        let mut done = Ok(());
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        for s in self
            .bar
            .iter_mut()
            .map(|b| &mut b.1)
            .chain([&mut self.pop, &mut self.sheet, &mut self.settings, &mut self.menu, &mut self.flyout, &mut self.note, &mut self.tip, &mut self.cargo].into_iter().flatten())
        {
            // As in `refresh`, one that fails does not keep the others from it.
            done = done.and(s.redo(&cx, &self.style));
        }
        for b in self.bands.iter().flatten() {
            b.style(&self.style, &st.pal)?;
        }
        self.target = None;
        if let Some((l, _)) = self.line.take() {
            self.bars.Children()?.Remove(&l.visual)?;
        }
        done.and(self.touch.tint(Self::glow(st)))
    }

    /// Keep maximised windows off the bar.
    pub fn reserve(&mut self, st: &State, on: bool) {
        if !on {
            self.forget_strip();
            return;
        }
        // Explorer keys appbars by HWND. Register the two windows of this screen separately.
        let mut edges = st.edges_on(self.m.id);
        for (strip, hwnd) in self.strips.iter_mut().zip([self.show, self.input]) {
            if let Some(edge) = edges.next() {
                let height = layout::reserved_on(st, self.ctx, self.scale, edge);
                strip.get_or_insert_with(|| Strip::new(hwnd, win::STRIP)).set(&self.m, edge == Edge::Top, height);
            } else {
                *strip = None;
            }
        }
        self.strip_at = Some(Instant::now());
    }
    /// Reserve the strip again if Explorer dropped it from this screen's work area. As a new one, since the old one may still
    /// be on Explorer's list without counting.
    pub fn check_strip(&mut self, st: &State) {
        if self.strips[0].is_none() || self.strip_at.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        let Some(work) = smooth_platform::taskbar::work_area(self.m.id) else { return };
        let lost = st.edges_on(self.m.id).any(|edge| smooth_platform::taskbar::strip_uncovered(work, &self.m, edge == Edge::Top, layout::reserved_on(st, self.ctx, self.scale, edge)));
        if ask_again(&mut self.strip_tries, lost) {
            self.strips = [None, None];
            self.reserve(st, true);
        }
    }
    /// The part of the monitor the bar needs, down to the edge: `left, top, right, bottom`.
    pub fn area(&self, st: &State) -> (i32, i32, i32, i32) {
        let depth = layout::band(st, self.m.id, self.edge);
        let extent = if st.cfg.bar.dock() || depth > layout::strip(st) { depth } else { depth - 4.0 };
        let (m, h) = (&self.m, (extent * self.scale).round() as i32);
        match self.edge {
            Edge::Bottom => (m.x, m.y + m.h - h, m.x + m.w, m.y + m.h),
            Edge::Top => (m.x, m.y, m.x + m.w, m.y + h),
        }
    }
    pub fn forget_strip(&mut self) {
        self.strips = [None, None];
        self.strip_at = None;
        self.strip_tries = 0;
    }

    /// The bar is one piece now. What is full screen has nothing of the kind next to it.
    fn whole(&self, st: &State) -> bool {
        let wanted = match st.cfg.bar.effective_backing() {
            Backing::Off => false,
            Backing::Filled => st.filled.contains(&self.m.id),
            Backing::Always => !self.kept_off,
        };
        wanted && self.side == Side::Here && !st.cfg.pill.alone()
    }
    fn joined(&self, st: &State) -> bool {
        self.whole(st) && st.cfg.bar.effective_style() == BackingStyle::Original
    }
    pub fn edge_request(&self, st: &State, windows: impl Iterator<Item = isize>) -> Option<Request> {
        if !self.whole(st) || st.private_previews(self.m.id) {
            return None;
        }
        let edge = st.edges_on(self.m.id).next()?;
        Request::new(&self.m, edge, self.band_place(st, edge), windows)
    }
    fn decorate(&mut self, st: &State, places: &[(Island, Rect)]) -> Result<()> {
        if !self.whole(st) || self.joined(st) {
            if let Some((layer, _)) = self.decoration.take() {
                self.bars.Children()?.Remove(&layer.visual)?;
            }
            return Ok(());
        }
        let edge = st.edge_for(self.m.id, Island::Apps);
        let band = self.band_place(st, edge);
        let art = Art::new(st, self.ctx, edge, places, &self.tones);
        if self.decoration.is_none() {
            let layer = self.gfx.layer()?;
            self.bars.Children()?.InsertAtBottom(&layer.visual)?;
            self.decoration = Some((layer, None));
        }
        let (layer, cache) = self.decoration.as_mut().unwrap();
        if layer.stale() || cache.as_ref() != Some(&art) {
            let wall = self.band_wall.as_deref().map(|b| (b, rect(0., -art.area.y, self.ctx.w, self.ctx.h)));
            layer.visual.SetOffset(Vector3 { X: 0., Y: band.y, Z: 0. })?;
            layer.paint(band.w / self.scale, band.h / self.scale, self.scale, |p| art.paint(p, p.area(), st, wall))?;
            *cache = Some(art);
        }
        Ok(())
    }
    /// Match the physical boundary of the work area even when Explorer keeps more than requested.
    fn band_place(&self, st: &State, edge: Edge) -> Rect {
        let h = (layout::band(st, self.m.id, edge) * self.scale).round();
        let y = match edge {
            Edge::Top => 0.0,
            Edge::Bottom => self.m.h as f32 - h,
        };
        rect(0.0, y, self.m.w as f32, h)
    }
    fn band_shape(&self, st: &State, edge: Edge) -> Option<Shape> {
        if st.cfg.bar.dock() && edge == Edge::Bottom {
            self.dock
        } else {
            Some(Shape { rect: self.band_place(st, edge), radius: 0. })
        }
    }
    /// Is this point, in units of the interface, on the bar while that is one piece? There may be no island there.
    pub fn on_band(&self, st: &State, x: f32, y: f32) -> bool {
        self.joined(st) && st.edges_on(self.m.id).filter_map(|edge| self.band_shape(st, edge)).any(|s| s.rect.contains(x * self.scale, y * self.scale))
    }
    /// Live glass is blurred together with what lies around it, but only as far as there is glass in the same window. The
    /// islands would get brighter or darker whenever something opens above them, so a point of it lies there at all times.
    fn feel(&self, st: &State) -> Result<()> {
        let live = matches!(self.style.backdrop, Backdrop::Live) && self.side == Side::Here;
        if live {
            let (r, far) = (self.band_place(st, self.edge), (REACH - 2.0) * self.scale);
            let y = if self.edge == Edge::Bottom { r.y - far } else { r.bottom() + far };
            self.feeler.SetOffset(Vector3 { X: self.m.w as f32 / 2.0, Y: y.round(), Z: 0.0 })?;
            if let (Err(_), Ok(b)) = (self.feeler.Brush(), self.gfx.compositor.CreateHostBackdropBrush()) {
                self.feeler.SetBrush(&b)?;
            }
        }
        self.feeler.SetIsVisible(live)
    }
    /// One strip of glass with everything on it, or a piece for each island.
    fn unite(&mut self, st: &State, motion: Motion, held: Option<Island>) -> Result<()> {
        let (whole, time) = (self.joined(st), motion.popover());
        let mut used = 0;
        for (idx, edge) in st.edges_on(self.m.id).enumerate() {
            used = idx + 1;
            let shape = self.band_shape(st, edge);
            let visible = whole && shape.is_some();
            if visible && self.bands[idx].is_none() {
                let b = Glass::new(&self.gfx, (self.m.w as f32, self.m.h as f32))?;
                b.style(&self.style, &st.pal)?;
                self.bars.Children()?.InsertAtBottom(&b.root)?;
                self.bands[idx] = Some(b);
            }
            if let Some(b) = &self.bands[idx] {
                // Past the edges of the screen, so that its rim only shows towards the windows.
                const OVER: f32 = 4.0;
                if let Some(mut shape) = shape {
                    let shadow = if shape.radius > 0. {
                        st.cfg.bar.shadow as f32 / 100.
                    } else {
                        let r = shape.rect;
                        let y = if edge == Edge::Bottom { r.y } else { r.y - OVER };
                        shape.rect = rect(r.x - OVER, y, r.w + 2.0 * OVER, r.h + OVER);
                        0.
                    };
                    b.background(1., shadow, Duration::ZERO)?;
                    if st.cfg.bar.effective_backing() == Backing::Filled && self.side == Side::Here && !motion.reduced {
                        let folded = folded_band(shape, self.scale);
                        if visible && !b.visible() && !b.leaving() {
                            b.move_to(folded, None)?;
                        }
                        // A quick restore/maximise reverses the current spring in place.
                        b.move_to(if visible { shape } else { folded }, motion.retreat())?;
                    } else {
                        b.move_to(shape, None)?;
                    }
                }
                match (visible, b.visible()) {
                    (true, false) => b.fade_in(time)?,
                    (false, true) => b.fade_out(time)?,
                    _ => {}
                }
            }
        }
        for slot in &mut self.bands[used..] {
            if let Some(b) = slot.take() {
                self.bars.Children()?.Remove(&b.root)?;
            }
        }
        // Islands that are leaving stay as they are.
        if self.side != Side::Gone {
            for (i, s) in &self.bar {
                // A panel, a message that is higher than the strip and what hangs on the pointer have glass of their own.
                let flat = matches!(s.what, What::Island(_)) && s.rect.h <= views::bar::pill_rest(st) && held != Some(*i);
                let shadow = if matches!(s.what, What::Island(_)) { st.cfg.bar.shadow as f32 / 100.0 } else { 1.0 };
                let opacity = if whole && flat && !(*i == Island::Pill && st.cfg.pill.detached()) {
                    0.
                } else if flat {
                    self.side.kept_background(st, self.m.id, *i)
                } else {
                    1.
                };
                s.glass.background(opacity, shadow, time)?;
            }
        }
        Ok(())
    }

    /// Leave a thin line where the bar went, or take it away. The window stays with it.
    fn trace(&mut self, st: &State, motion: Motion) -> Result<()> {
        let (wanted, time) = (st.cfg.bar.line && !self.kept_off, motion.popover());
        if self.side == Side::Gone {
            if !wanted {
                self.hide_at = self.hide_at.or((!self.out).then(|| Instant::now() + time));
            } else if self.out {
                self.wake();
            } else {
                self.hide_at = None;
            }
        }
        if !wanted || self.side == Side::Here {
            return self.line.as_ref().map_or(Ok(()), |l| l.0.hide(time));
        }
        // The island that would turn amber is away, so the line does.
        let alert = st.tasks_on(self.m.id).iter().any(|t| st.alert(t));
        let color = if alert { st.pal.warn } else { st.pal.accent.alpha(0.8) };
        if self.line.is_none() {
            let f = Frame::new(&self.gfx, (self.m.w as f32, self.m.h as f32), 0.0, color)?;
            self.bars.Children()?.InsertAtBottom(&f.visual)?;
            self.line = Some((f, color));
        }
        let Some((line, was)) = &mut self.line else { return Ok(()) };
        if std::mem::replace(was, color) != color {
            line.color(&self.gfx, color)?;
        }
        // Where the pill comes out.
        const SIZE: (f32, f32) = (120.0, 3.0);
        let y = if st.edge_for(self.m.id, Island::Pill) == Edge::Bottom { self.ctx.h - 2.0 * SIZE.1 } else { SIZE.1 };
        line.go(px(rect(layout::alone(st, self.ctx, SIZE.0), y, SIZE.0, SIZE.1), self.scale), SIZE.1 * self.scale / 2.0, None, time)
    }

    /// Bring everything on this screen in line with the state.
    pub fn refresh(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        let sh = self.gfx.shared.clone();
        let monitor = self.m.id;
        let private = st.private_previews(monitor);
        let protecting = private && !self.private_previews;
        self.private_previews = private;
        if protecting {
            self.end_flight();
            self.let_go(motion, false);
            for (v, _) in self.fading_drags.drain(..) {
                let _ = self.panels.Children().and_then(|c| c.Remove(&v));
            }
            self.thumbs.clear();
            self.thumbs_at = None;
            self.thumbs_for.clear();
        }
        let mine = |p: &Option<Panel>| p.as_ref().filter(|p| p.monitor == monitor).cloned();
        let (panel, menu) = (mine(&shown.panel), mine(&shown.menu));
        let flyout = menu.as_ref().filter(|m| m.what == What::Menu(Menu::System)).and_then(|_| mine(&shown.flyout));
        // On a screen where its island is left out, a panel floats.
        let owner = |w: &What| grows_from(st, w, self.m.id).and_then(|o| st.islands_on(self.m.id).find(|i| *i == o || st.cfg.bar.combined() && o.meter() && i.meter()));
        let grown = panel.as_ref().and_then(|p| Some((owner(&p.what)?, views::size(st, &sh, self.ctx, &p.what))));
        let whole = self.whole(st);
        let mut places = layout::islands_on(st, &sh, &mut self.ctx, grown, whole);
        if self.side.shows(Island::Clock) && !self.side.shows(Island::Status) {
            layout::hidden_clock(st, &sh, self.ctx, &mut places);
        }
        // Adding a pin changes the width of the whole bar. Keep the switches under the pointer.
        if let Some(what @ What::Quick(Quick::Tray | Quick::Main)) = panel.as_ref().map(|p| &p.what) {
            let island = quick_origin(st, monitor, what);
            if let Some(x) = self.surface(Slot::Bar(island)).filter(|s| s.what == *what).map(|s| s.rect.x) {
                layout::hold(st, self.ctx, &mut places, island, x);
            }
        }
        if self.alone {
            if let Some(p) = places.iter_mut().find(|p| p.0 == Island::Pill) {
                p.1.x = layout::alone(st, self.ctx, p.1.w);
            }
        }
        self.dock = layout::dock_frame(st, self.ctx, &places).map(|(r, radius)| Shape { rect: px(r, self.scale), radius: radius * self.scale });
        self.decorate(st, &places)?;
        let held = shown.held.filter(|h| h.0 == self.m.id).map(|h| (h.1, h.2));
        if let Some((i, x)) = held {
            if let Some(p) = places.iter_mut().find(|p| p.0 == i) {
                p.1.x = (x - p.1.w / 2.0).clamp(0.0, (self.ctx.w - p.1.w).max(0.0));
            }
        }
        let card = self.card(st).map(|c| {
            let bar = self.side == Side::Here;
            let obstacle = places.iter().filter(|p| (!bar || p.0 == Island::Pill && st.cfg.pill.detached()) && self.side.shows(p.0)).map(|p| p.1);
            let from = layout::corner(st, self.ctx, c, views::size(st, &sh, self.ctx, &What::Note), bar, obstacle);
            Panel { what: What::Note, monitor, from }
        });
        let lens = shown
            .lens
            .filter(|(id, _)| {
                *id == monitor && self.side == Side::Here && st.cfg.bar.magnify && !st.cfg.bar.single_magnify && !motion.reduced && grown.is_none_or(|(i, _)| i != Island::Apps) && held.is_none()
            })
            .and_then(|(_, x)| places.iter().find(|(i, _)| *i == Island::Apps).map(|(_, r)| x - r.x));
        if let Some(x) = lens {
            self.lens.follow(x * self.scale)?;
        }
        let changing = self.magnified != lens.is_some();
        if changing {
            self.lens.strength(lens.is_some() as u8 as f32, motion.popover())?;
            self.magnified = lens.is_some();
        }
        let surround = if self.magnified && !whole && grown.is_none() {
            // The independent pill is appended after the bar, never a neighbour of an app.
            let n = places.len() - usize::from(st.cfg.pill.detached() && places.last().is_some_and(|p| p.0 == Island::Pill));
            layout::swell(&st.cfg.bar, st.edge_for(monitor, Island::Apps), self.ctx.w, &mut places[..n])
        } else {
            None
        };
        let primary = st.edges_on(monitor).next().unwrap_or(st.cfg.bar.edge);
        self.depth = layout::band(st, monitor, primary);
        if self.edge != primary {
            self.edge = primary;
            // The whole screen is the same from both edges.
            self.span(self.m.h);
            pin(&self.desk, self.edge, self.m.h)?;
        }
        let bottom = self.edge == Edge::Bottom;
        let edge = if bottom { (0.5, 1.0) } else { (0.5, 0.0) };
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let first = self.bar.is_empty();
        let unseen = std::mem::take(&mut self.unseen);

        // One island that cannot be painted must not take the others with it: each one stays known, or it could never be
        // taken away again. The first thing that went wrong is told at the end.
        let mut failed = Ok(());
        let mut note = |r: Result<()>| {
            if failed.is_ok() {
                failed = r;
            }
        };
        let mut shut = false;
        let mut old = std::mem::take(&mut self.bar);
        for (i, r) in &places {
            let bottom = st.edge_for(self.m.id, *i) == Edge::Bottom;
            let edge = if bottom { (0.5, 1.0) } else { (0.5, 0.0) };
            let what = panel.as_ref().map(|p| &p.what).filter(|_| grown.is_some_and(|(owner, _)| owner == *i)).cloned().unwrap_or(What::Island(*i));
            match old.iter().position(|b| b.0 == *i) {
                Some(k) => {
                    let (_, mut s) = old.remove(k);
                    let held = held.is_some_and(|h| h.0 == *i);
                    let opens = matches!(s.what, What::Island(_)) && !matches!(what, What::Island(_));
                    shut |= !matches!(s.what, What::Island(_)) && matches!(what, What::Island(_));
                    // Growing swings a little, going back does not.
                    let spring = match panel {
                        _ if held || unseen => None,
                        _ if changing && !opens && matches!(s.what, What::Island(_)) => motion.follow(),
                        None if r.w <= s.rect.w && r.h <= s.rect.h => motion.retreat(),
                        _ => motion.panel(),
                    };
                    let mut update = || -> Result<()> {
                        // It is raised in any case: when painting is tried again, it counts as open already.
                        if s.what != what && st.cfg.bar.styles.contains_key(i) {
                            s.glass.style(&self.style, &st.glass_palette(&what))?;
                        }
                        if *i == Island::Apps {
                            s.surround = surround;
                        }
                        let painted = s.update(&cx, &what, *r, dirty, spring);
                        if opens || held {
                            s.glass.lift(0.0, motion.feedback())?;
                            // Panels lie above the other islands.
                            if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                                self.bars.Children()?.Remove(&c.visual)?;
                                self.bars.Children()?.InsertAtTop(&c.visual)?;
                            }
                        }
                        if matches!(what, What::Island(Island::Apps | Island::Start)) {
                            s.page.turn(&cx, panel.as_ref().is_some_and(|p| p.what == What::Start))?;
                        }
                        painted
                    };
                    note(update());
                    self.bar.push((*i, s));
                }
                None => {
                    // Over the edge, as when it comes alone, once the others have begun to make room.
                    let slides = *i == Island::Pill && what == What::Island(*i);
                    let make = || -> Result<(Surface, Carrier)> {
                        let mut s = Surface::new(&cx, &self.style, size, &what, *r, edge)?;
                        if *i == Island::Apps && surround.is_some() {
                            s.surround = surround;
                            s.update(&cx, &what, *r, 0, motion.follow())?;
                        }
                        let c = Carrier::new(&self.gfx, &s.glass)?;
                        self.bars.Children()?.InsertAtTop(&c.visual)?;
                        Ok((s, c))
                    };
                    let enter = |s: &Surface, c: &Carrier| -> Result<()> {
                        if first || slides || !self.side.shows(*i) {
                            c.stow()?;
                            s.glass.show()?;
                            if !first && self.side.shows(*i) {
                                c.enter(Away { x: 0.0, y: self.below(st, *i), scale: 0.5 }, motion.emerge(0.4), motion.content_out(), motion.content_out())?;
                            }
                            return Ok(());
                        }
                        let from = if *i == Island::Pill { (r.cx() * self.scale, if bottom { r.bottom() } else { r.y } * self.scale) } else { px(*r, self.scale).center_point() };
                        s.glass.pop_in(from, motion.popover())
                    };
                    match make() {
                        Ok((s, c)) => {
                            note(enter(&s, &c));
                            if *i == Island::ShowDesktop {
                                self.desktop_hidden = !st.cfg.bar.show_desktop_icon(false);
                                if self.desktop_hidden {
                                    note(smooth_compose::glass::fade(&s.glass.root, None, 0.0, Duration::ZERO, Duration::ZERO));
                                }
                            }
                            self.carriers.push((*i, c));
                            self.bar.push((*i, s));
                        }
                        Err(e) => note(Err(e)),
                    }
                }
            }
        }
        if shut {
            self.freshen();
        }
        for (i, s) in old {
            note(s.glass.pop_out(motion.popover()));
            let c = self.carriers.iter().position(|c| c.0 == i).map(|k| self.carriers.remove(k).1);
            if let (Island::Pill, Some(c)) = (i, &c) {
                note(c.leave(Away { x: 0.0, y: self.below(st, i), scale: 0.72 }, motion.sink(), Duration::ZERO, motion.popover()));
            }
            self.leaving.push((s, c));
        }

        self.unite(st, motion, held.map(|h| h.0))?;
        self.trace(st, motion)?;
        self.feel(st)?;
        if first {
            self.carry(st, motion, None, true, |i| self.side.shows(i).then_some(true));
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };

        // Settings has its own layer below the bar, independent of the transient panels.
        let floating = |p: &Option<Panel>, sheet: bool| p.clone().filter(|p| grown.is_none() && in_the_middle(&p.what) == sheet).map(|p| Panel { from: panel_anchor(st, monitor, &p, &places), ..p });
        let apps = places.iter().find(|i| i.0 == Island::Apps && st.cfg.bar.magnify).map(|i| i.1);
        let at_bar = st.cfg.switcher.place == SwitcherAt::Bar && panel.as_ref().is_some_and(|p| p.what == What::Switcher);
        let is_centred = |w: &What| *w == What::Start && st.cfg.search.start_at == StartAt::Middle;
        let is_bottom = |w: &What| *w == What::Start && st.cfg.search.start_at == StartAt::Bottom;
        let more = panel.as_ref().filter(|p| p.what == What::Widget(Island::Apps)).zip(st.more_preview.as_ref());
        let rect_of = |p: &Panel| {
            let s = views::size(st, &sh, cx.ctx, &p.what);
            match &p.what {
                What::Settings(_) => layout::aside(cx.ctx, s, st.settings_at).0,
                What::Switcher if at_bar => layout::above(st, cx.ctx, rect(cx.ctx.w / 2.0, if bottom { cx.ctx.h } else { 0.0 }, 0.0, 0.0), s, 10.0),
                w if in_the_middle(w) => layout::middle(cx.ctx, s),
                w if is_centred(w) => views::start::middle(st, cx.ctx, s),
                w if is_bottom(w) => views::start::bottom(st, cx.ctx, s),
                What::StartFolder(_) => p.from.center(s.0, s.1),
                What::Note => p.from,
                What::Level { .. } => {
                    let mut r = rect(0., 0., cx.ctx.w, cx.ctx.h).center(s.0, s.1);
                    let (dx, dy) = (r.x.min(16.), r.y.min(16.));
                    match st.cfg.pill.levels {
                        LevelAt::Top => r.y = dy,
                        LevelAt::Bottom => r.y = cx.ctx.h - r.h - dy,
                        LevelAt::Left => r.x = dx,
                        LevelAt::Right => r.x = cx.ctx.w - r.w - dx,
                        LevelAt::Pill => {}
                    }
                    r
                }
                What::Windows(_) if more.is_some() => {
                    let (parent, preview) = more.unwrap();
                    layout::above_more(st, cx.ctx, parent.from, p.from, preview.x, s)
                }
                // The search box stays put when a shorter list would otherwise flip below the pointer.
                What::Menu(Menu::Fonts) => {
                    let mut r = layout::at(st, cx.ctx, p.from.x, p.from.y, (s.0, views::menu::font_height(cx.ctx)));
                    r.h = s.1;
                    r
                }
                What::Menu(Menu::Power | Menu::PowerKeys) if p.from.w > 0.0 => p.from,
                What::Menu(_) => layout::at(st, cx.ctx, p.from.x, p.from.y, s),
                // Magnified apps reach above the bar.
                What::Tip(_) => layout::above(st, cx.ctx, p.from, s, if apps.is_some_and(|a| a.contains(p.from.cx(), p.from.cy())) { 19.0 } else { 9.0 }),
                w if floats(st, w) => layout::floating(st, cx.ctx, w, p.from, s),
                _ => layout::above(st, cx.ctx, p.from, s, 10.0),
            }
        };
        // Start itself stays in the bar or the popover. Its folder gets the sheet above it.
        let mut sheet = floating(&panel, true).filter(|p| !matches!(p.what, What::Settings(_)));
        let settings = shown.settings().filter(|p| p.monitor == monitor).cloned();
        let mut folder_icon = None;
        if let Some(p) = panel.as_ref().filter(|p| p.what == What::Start) {
            if let Some(f) = st.start_folder() {
                let from = grown.and_then(|(i, _)| self.island(i)).unwrap_or_else(|| rect_of(p));
                sheet = Some(Panel { what: What::StartFolder(f.id), monitor: p.monitor, from });
            }
            // On close, the state no longer carries the id but the retiring sheet still does.
            let change = sheet.as_ref().map(|p| &p.what).xor(self.sheet.as_ref().map(|s| &s.what));
            if let Some(What::StartFolder(id)) = change {
                let parent = self.surface(grown.map_or(Slot::Pop, |(i, _)| Slot::Bar(i)));
                folder_icon = parent.and_then(|s| s.folder_icon(*id, self.scale, st.cfg.search.icon_size));
            }
        }
        let popover = floating(&panel, false);
        // More apps is always a popover. Reuse the sheet above it so DWM,
        // accessibility and hit-testing all see the same second surface.
        if let Some((parent, preview)) = more {
            sheet = Some(Panel { what: What::Windows(preview.app.clone()), monitor, from: rect_of(parent) });
        }
        let tip = mine(&shown.picker).or_else(|| {
            if let Side::Level { light } = self.side {
                return Some(Panel { monitor, from: rect(0., 0., 0., 0.), what: What::Level { light } });
            }
            if menu.is_none() && self.side.shows(Island::Pill) && matches!(grown, Some((Island::Pill, _))) {
                if let Some(&(_, from)) = places.iter().find(|p| p.0 == Island::Pill) {
                    if let Some(tip) = shown.level.as_ref().and_then(|v| v.tip(monitor, Instant::now(), Some(from))) {
                        return Some(tip);
                    }
                    // Start already draws system levels in its header.
                    if !matches!(panel.as_ref().map(|p| &p.what), Some(What::Start)) {
                        if let Some(what) = views::bar::level_tip(st, monitor) {
                            return Some(Panel { monitor, from, what });
                        }
                    }
                }
            }
            if self.side.shows(Island::Pill) && menu.is_none() && panel.is_none() {
                if let Some(what) = views::bar::player_tip(st, monitor) {
                    if let Some(&(_, from)) = places.iter().find(|p| p.0 == Island::Pill) {
                        return Some(Panel { monitor, from, what });
                    }
                }
            }
            if self.side.shows(Island::Apps) && menu.is_none() && panel.as_ref().is_none_or(|p| matches!(p.what, What::Windows(_))) {
                if let Some(tip) = shown.level.as_ref().and_then(|v| v.tip(self.m.id, Instant::now(), popover.as_ref().map(rect_of))) {
                    return Some(tip);
                }
            }
            mine(&shown.tip)
        });
        let pivot = |p: &Panel| if layout::from_bottom(st, cx.ctx, p.from.cy()) { (0.5, 1.0) } else { (0.5, 0.0) };
        // The search field stays at the same height while results grow below it.
        let grows = if popover.as_ref().is_some_and(|p| is_centred(&p.what)) {
            (0.5, 0.0)
        } else if popover.as_ref().is_some_and(|p| is_bottom(&p.what)) {
            (0.5, 1.0)
        } else {
            popover.as_ref().map_or(edge, pivot)
        };
        let tip_edge = tip.as_ref().map_or(edge, |p| if matches!(p.what, What::Level { .. }) { (0.5, 0.5) } else { pivot(p) });
        let note_anchor = if st.notice_corner() == Corner::TopIsland { (0.5, 0.0) } else { (0.5, 0.5) };
        let slots = [
            (&mut self.settings, settings, (0.5, 0.5)),
            (&mut self.pop, popover, grows),
            (&mut self.sheet, sheet, more.map_or(if at_bar { edge } else { (0.5, 0.5) }, |(p, _)| pivot(p))),
            (&mut self.menu, menu, (0.0, 0.0)),
            (&mut self.flyout, flyout, (0.0, 0.0)),
            (&mut self.note, card, note_anchor),
            (&mut self.tip, tip, tip_edge),
        ];
        for (slot, want, anchor) in slots {
            match (slot.as_mut(), want) {
                (Some(s), Some(p)) => {
                    let r = rect_of(&p);
                    if (p.what == What::Note || p.what == What::Start || s.what == What::Start) && s.glass.anchor() != anchor {
                        note(s.glass.set_anchor(anchor.0, anchor.1));
                        note(s.glass.style(&self.style, &st.glass_palette(&p.what)));
                    }
                    let jump = matches!(p.what, What::Menu(_)) && s.what != p.what;
                    // From one app to the next the pointer is waiting for the pictures.
                    let quick = s.what == p.what || matches!((&s.what, &p.what), (What::Windows(_), What::Windows(_)));
                    note(s.update(&cx, &p.what, r, dirty, if jump { None } else { motion.follow().filter(|_| quick).or(motion.panel()) }));
                }
                (None, Some(p)) => {
                    let r = rect_of(&p);
                    if matches!(p.what, What::StartFolder(_)) {
                        let mut make = || -> Result<Surface> {
                            let s = match self.leaving.iter().position(|(s, _)| s.what == p.what) {
                                Some(i) => {
                                    let mut s = self.leaving.remove(i).0;
                                    self.panels.Children()?.Remove(&s.glass.root)?;
                                    s.update(&cx, &p.what, r, views::topic::ALL, motion.panel())?;
                                    s
                                }
                                None => Surface::new(&cx, &self.style, size, &p.what, r, anchor)?,
                            };
                            self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                            s.unfold(&cx, folder_icon)?;
                            Ok(s)
                        };
                        match make() {
                            Ok(s) => *slot = Some(s),
                            Err(e) => note(Err(e)),
                        }
                        continue;
                    }
                    let make = || -> Result<Surface> {
                        let s = Surface::new(&cx, &self.style, size, &p.what, r, anchor)?;
                        if matches!(p.what, What::Settings(_)) {
                            self.desk.Children()?.InsertAtBottom(&s.glass.root)?
                        } else {
                            let all = self.panels.Children()?;
                            if p.what == What::Note {
                                all.InsertAtBottom(&s.glass.root)?
                            } else {
                                all.InsertAtTop(&s.glass.root)?
                            }
                        }
                        Ok(s)
                    };
                    let s = match make() {
                        Ok(s) => s,
                        Err(e) => {
                            note(Err(e));
                            continue;
                        }
                    };
                    let at = match &p.what {
                        What::Menu(_) => (p.from.x, p.from.y),
                        _ if is_centred(&p.what) => (r.cx(), r.y),
                        w if is_bottom(w) => (r.cx(), r.bottom()),
                        _ if anchor == (0.5, 0.5) => (r.cx(), r.cy()),
                        What::Switcher => (r.cx(), if bottom { r.bottom() } else { r.y }),
                        _ => (p.from.cx(), if anchor.1 == 1.0 { r.bottom() } else { r.y }),
                    };
                    // Alt+Tab has waited already, and somebody is waiting for it.
                    let time = if p.what == What::Switcher { motion.popover().mul_f32(0.4) } else { motion.popover() };
                    note(s.glass.pop_in((at.0 * self.scale, at.1 * self.scale), time));
                    if matches!(p.what, What::Windows(_)) {
                        self.preview_ready = Some(Instant::now() + time);
                    }
                    *slot = Some(s);
                }
                (Some(_), None) => {
                    let s = slot.take().unwrap();
                    note(match s.what {
                        What::StartFolder(_) => s.fold(motion, folder_icon),
                        What::Tip(_) | What::Level { .. } | What::Windows(_) | What::Menu(_) | What::Switcher => s.glass.pop_out(motion.popover().mul_f32(0.8)),
                        _ => s.glass.dismiss(motion.dismiss()),
                    });
                    self.leaving.push((s, None));
                }
                (None, None) => {}
            }
        }
        note(self.haul(st, motion, shown.cargo.as_ref(), dirty));
        // Never let an old title or a retiring Start page fade over a protected screen.
        if protecting {
            for (s, _) in &self.leaving {
                note(s.glass.hide());
            }
            for s in self
                .bar
                .iter_mut()
                .map(|b| &mut b.1)
                .chain([&mut self.pop, &mut self.sheet, &mut self.settings, &mut self.menu, &mut self.flyout, &mut self.tip, &mut self.cargo].into_iter().flatten())
            {
                s.discard_old();
            }
        }
        if self.cargo.is_none() {
            self.pictures(motion);
        }
        self.mask(st);
        failed
    }

    /// Take the settings along with the pointer, without a spring. Returns how far from the middle they are now.
    pub fn move_settings(&mut self, st: &State, motion: Motion, by: (f32, f32)) -> (f32, f32) {
        let Some(s) = self.settings.as_mut() else { return by };
        let (r, by) = layout::aside(self.ctx, (s.rect.w, s.rect.h), by);
        if r != s.rect {
            let what = s.what.clone();
            let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
            let _ = s.update(&cx, &what, r, 0, None);
            self.mask(st);
        }
        by
    }

    /// The placement of this screen's notification, if it has a card.
    pub fn card(&self, st: &State) -> Option<Corner> {
        st.card(self.m.id).filter(|_| !self.kept_off || st.cfg.alerts.over_full)
    }

    /// The picture of a carried window, if any of it is on this screen.
    fn carried(&self, c: &Cargo) -> Option<Rect> {
        let (x, y) = self.point(c.at.0 - self.m.x, c.at.1 - self.m.y);
        let (w, h) = views::widgets::PREVIEW;
        let r = rect(x - c.grip.0, y - c.grip.1, w, h);
        (r.right() > 0.0 && r.x < self.ctx.w && r.bottom() > 0.0 && r.y < self.ctx.h).then_some(r)
    }
    pub fn concerns(&self, c: &Cargo) -> bool {
        c.to.is_some_and(|l| l.monitor == self.m.id) || self.carried(c).is_some()
    }
    /// The pointer moves with a window, or without one again. Screens next to each other each show
    /// their part of the picture.
    pub fn haul(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, dirty: u32) -> Result<()> {
        if cargo.is_none() && self.cargo.is_none() && self.target.is_none() {
            return Ok(());
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let card = cargo.and_then(|c| Some((What::Carried(c.win), self.carried(c)?)));
        match (self.cargo.as_mut(), &card) {
            (Some(s), Some((what, r))) => s.update(&cx, what, *r, dirty, None)?,
            (None, Some((what, r))) => {
                // At once: it takes the place of what the pointer was on.
                let s = Surface::new(&cx, &self.style, size, what, *r, (0.0, 0.0))?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                let shown = s.glass.show();
                self.cargo = Some(s);
                shown?;
            }
            (Some(_), None) => {
                let s = self.cargo.take().unwrap();
                let gone = s.glass.pop_out(motion.popover());
                self.leaving.push((s, None));
                self.thumbs.clear();
                self.thumbs_at = None;
                self.thumbs_for.clear();
                gone?;
            }
            (None, None) => {}
        }
        if self.cargo.is_some() {
            self.show_pictures();
        }

        let k = self.scale;
        let to = cargo.and_then(|c| c.to).filter(|l| l.monitor == self.m.id).map(|l| l.seen.offset(-self.m.x as f32, -self.m.y as f32).inset(3.0 * k, 3.0 * k));
        match (to, &self.target) {
            (Some(to), t) => {
                if t.is_none() {
                    let accent = st.pal.accent;
                    let f = [Frame::new(&self.gfx, size, (2.0 * k).round(), accent)?, Frame::new(&self.gfx, size, 0.0, accent.alpha(0.12))?];
                    for f in &f {
                        self.panels.Children()?.InsertAtBottom(&f.visual)?;
                    }
                    self.target = Some(f);
                }
                for f in self.target.iter().flatten() {
                    // It opens out of the picture.
                    if let (None, Some((_, r))) = (f.at(), &card) {
                        f.go(px(*r, k), 15.0 * k, None, motion.popover())?;
                    }
                    f.go(to, 11.0 * k, motion.follow(), motion.popover())?;
                }
            }
            (None, Some(t)) => {
                for f in t {
                    f.hide(motion.popover())?;
                }
            }
            (None, None) => {}
        }
        Ok(())
    }
    /// The open popover and what is between it and the edge, on the desktop.
    pub fn nest(&self, st: &State) -> Option<Rect> {
        let r = self.sheet.as_ref().filter(|s| matches!(s.what, What::Windows(_))).or(self.pop.as_ref())?.rect;
        let r = if st.edge_for(self.m.id, Island::Apps) == Edge::Bottom { rect(r.x, r.y, r.w, self.ctx.h - r.y) } else { rect(r.x, 0.0, r.w, r.bottom()) };
        Some(px(r, self.scale).offset(self.m.x as f32, self.m.y as f32))
    }
    /// Drop the thumbnail composition device after a display or graphics reset and refresh any open preview.
    pub fn recover_thumbs(&mut self) {
        self.thumbs.recover();
        self.thumbs_for.clear();
        let list = self.wanted_pictures();
        if list.is_empty() {
            self.thumbs_at = None;
        } else {
            self.thumbs_for = list;
            self.thumbs_at = Some(Instant::now());
        }
    }
    /// After the screen was off: nothing may be left halfway.
    pub fn settle(&self, waking: bool) {
        for s in self.bar.iter().map(|b| &b.1).chain([&self.pop, &self.sheet, &self.settings, &self.menu, &self.flyout, &self.note, &self.tip, &self.cargo].into_iter().flatten()) {
            let _ = s.glass.settle();
        }
        if waking {
            for (i, c) in &self.carriers {
                if self.side.shows(*i) {
                    let _ = c.settle();
                }
            }
            for (i, s) in &self.bar {
                if self.side.shows(*i) && matches!(s.what, What::Island(_)) {
                    let _ = s.page.settle_sprites(self.scale);
                }
            }
        }
    }
    /// A display change or completed resize may change the crop without moving any cards.
    pub fn check_thumbs(&mut self) {
        if !self.thumbs.healthy() {
            self.recover_thumbs();
        } else if self.thumbs_at.is_none() && self.thumbs.invalidate_resized() {
            self.show_pictures();
        }
    }
    /// Live pictures of windows belong to the compositor, not to our glass, so they are placed by hand. They
    /// cannot travel with it: they go when it sets out, and come when it is there.
    fn pictures(&mut self, motion: Motion) {
        let list = self.wanted_pictures();
        let now = Instant::now();
        let there = self.pop.as_ref().map_or(Duration::ZERO, |s| s.glass.left(now));
        let delay = if self.sheet.is_some() {
            motion.content_out() / 2
        } else if matches!(self.pop.as_ref().map(|p| &p.what), Some(What::Windows(_))) {
            self.preview_ready.map_or(Duration::ZERO, |at| at.saturating_duration_since(now)).max(there)
        } else {
            motion.popover().max(there)
        };
        match plan_thumbs(&list, self.thumbs.shows(&list), self.thumbs_at, &self.thumbs_for, now, delay) {
            ThumbPlan::Clear => {
                self.thumbs.clear();
                self.thumbs_at = None;
                self.thumbs_for.clear();
            }
            ThumbPlan::Shown => {
                self.thumbs_at = None;
                self.thumbs_for.clear();
            }
            ThumbPlan::Keep => {}
            ThumbPlan::Now => self.apply_pictures(list),
            ThumbPlan::Wait(at) => {
                self.thumbs.hide_stale(&list);
                self.thumbs_for = list;
                self.thumbs_at = Some(at);
            }
        }
    }
    fn show_pictures(&mut self) {
        self.apply_pictures(self.wanted_pictures());
    }
    fn apply_pictures(&mut self, list: Vec<(isize, Rect)>) {
        self.thumbs_at = self.thumbs.show(&list, 9.0 * self.scale);
        if self.thumbs_at.is_some() {
            self.thumbs_for = list;
        } else {
            self.thumbs_for.clear();
        }
    }
    fn wanted_pictures(&self) -> Vec<(isize, Rect)> {
        if self.private_previews {
            return vec![];
        }
        let k = self.scale;
        [&self.sheet, &self.pop, &self.cargo].into_iter().flatten().flat_map(|s| s.page.out.thumbs.iter().map(move |(h, r)| (*h, px(r.offset(s.rect.x, s.rect.y), k)))).collect()
    }

    /// How thick the part of a hidden bar is that waits for the pointer.
    fn strip(&self) -> i32 {
        (2.0 * self.scale).round().max(2.0) as i32
    }

    /// Take clicks exactly where there is glass.
    fn mask(&mut self, st: &State) {
        let k = self.scale;
        let mut v: Vec<_> = vec![];
        if self.covers {
            v.push((0, 0, self.m.w, self.m.h, 0));
        }
        if self.side != Side::Here && !self.kept_off {
            // A thread at the edge brings the bar back.
            let strip = self.strip();
            for edge in st.edges_on(self.m.id) {
                let y = if edge == Edge::Bottom { self.m.h - strip } else { 0 };
                v.push((0, y, self.m.w - self.spared, y + strip, 0));
            }
        }
        if self.joined(st) {
            for shape in st.edges_on(self.m.id).filter_map(|edge| self.band_shape(st, edge)) {
                let r = shape.rect;
                v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, shape.radius.round() as i32));
            }
        }
        let resting: Vec<Rect> = self
            .bar
            .iter()
            .filter(|b| self.side.shows(b.0) && matches!(b.1.what, What::Island(_)) && !(b.0 == Island::Pill && st.cfg.pill.detached()))
            .map(|b| self.to_the_edge(st, b.1.bounds()))
            .collect();
        for r in resting {
            let r = px(r, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        for s in self.bar.iter().filter(|b| self.side.shows(b.0)).map(|b| &b.1).chain([&self.pop, &self.sheet, &self.settings, &self.note, &self.menu, &self.flyout].into_iter().flatten()) {
            let bounds = s.bounds();
            let r = px(bounds, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius(st, &s.what, bounds.h) * k) as i32));
        }
        if v != self.region {
            let bounds = smooth_core::layout::input_bounds(&v, self.m.w, self.m.h);
            if bounds != self.input_bounds {
                win::place(self.input, self.m.x + bounds.0, self.m.y + bounds.1, bounds.2, bounds.3);
                self.input_bounds = bounds;
            }
            win::region(self.input, (bounds.0, bounds.1), &v);
            self.region = v;
        }
    }

    /// The part between the middle of an island and the edge of the screen. It belongs to the island
    /// too: the edge is easy to hit, and the pointer is there when it has called the bar. The first and the last one
    /// have all of their corner.
    fn to_the_edge(&self, st: &State, r: Rect) -> Rect {
        // The corner target must still reach the screen edge on the inward step.
        let margin = st.cfg.bar.distance + 1.0 + st.pixel_shift(self.m.id).0.abs();
        let left = if r.x < margin { 0.0 } else { r.x };
        let right = if r.right() > self.ctx.w - margin { self.ctx.w } else { r.right() };
        let r = edge_hit_rect(rect(left, r.y, right - left, r.h), self.ctx.w, EDGE_HIT_PAD);
        if layout::from_bottom(st, self.ctx, r.cy()) {
            rect(r.x, r.cy(), r.w, self.ctx.h - r.cy())
        } else {
            rect(r.x, 0.0, r.w, r.cy())
        }
    }

    /// The places whose list changed under its chrome since anyone asked.
    pub fn swapped(&mut self) -> Vec<Slot> {
        let mut out = vec![];
        for (i, s) in &mut self.bar {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Bar(*i));
            }
        }
        for (slot, s) in [
            (Slot::Pop, &mut self.pop),
            (Slot::Sheet, &mut self.sheet),
            (Slot::Settings, &mut self.settings),
            (Slot::Menu, &mut self.menu),
            (Slot::Flyout, &mut self.flyout),
            (Slot::Note, &mut self.note),
        ] {
            if let Some(s) = s {
                if std::mem::take(&mut s.swapped) {
                    out.push(slot);
                }
            }
        }
        for s in [&mut self.tip, &mut self.cargo].into_iter().flatten() {
            s.swapped = false;
        }
        out
    }
    pub fn surface(&self, s: Slot) -> Option<&Surface> {
        match s {
            Slot::Menu => self.menu.as_ref(),
            Slot::Flyout => self.flyout.as_ref(),
            Slot::Note => self.note.as_ref(),
            Slot::Sheet => self.sheet.as_ref(),
            Slot::Settings => self.settings.as_ref(),
            Slot::Pop => self.pop.as_ref(),
            Slot::Bar(i) => self.bar.iter().find(|b| b.0 == i).map(|b| &b.1),
        }
    }
    /// Do something to a surface that may paint.
    pub fn with<R>(&mut self, st: &State, motion: Motion, s: Slot, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let surface = match s {
            Slot::Menu => self.menu.as_mut(),
            Slot::Flyout => self.flyout.as_mut(),
            Slot::Note => self.note.as_mut(),
            Slot::Sheet => self.sheet.as_mut(),
            Slot::Settings => self.settings.as_mut(),
            Slot::Pop => self.pop.as_mut(),
            Slot::Bar(i) => self.bar.iter_mut().find(|b| b.0 == i).map(|b| &mut b.1),
        }?;
        let scroll = surface.page.body_scroll();
        let result = f(&cx, surface);
        // Wheel, touch, scrollbar and keyboard can move a grid without repainting the bar.
        if scroll != surface.page.body_scroll() && matches!(surface.what, What::Quick(Quick::Main) | What::Widget(Island::Tray)) {
            tray::place_icons(self.tray_places(st, true));
        }
        Some(result)
    }

    /// Use the same targets and conversion as hover and click, including a panel
    /// that expanded out of an island instead of opening as a separate popover.
    pub fn tray_places<'a>(&'a self, st: &'a State, panel: bool) -> impl Iterator<Item = (&'a tray::Icon, RECT)> {
        let bars = self.bar.iter().filter(|(island, _)| self.side.shows(*island)).map(|(_, f)| f);
        let target = move |f: &&Surface| matches!((panel, &f.what), (false, What::Island(Island::Tray)) | (true, What::Quick(Quick::Main) | What::Widget(Island::Tray)));
        bars.chain(&self.pop).filter(target).flat_map(move |f| {
            f.page.order().into_iter().filter_map(move |p| {
                let spot = f.page.spot(p)?;
                let Act::Tray(index) = spot.act else { return None };
                let icon = st.tray.get(index)?;
                let r = f.page.place(p)?;
                if !f.page.in_view(p, r) || spot.drag.as_deref() != Some(icon.pin_key.as_str()) {
                    return None;
                }
                Some((icon, self.on_desktop((0., 0.), r.offset(f.rect.x, f.rect.y)).2))
            })
        })
    }
    /// The islands on one edge. A split bar must not take drops in the space between its two rows.
    fn extent(&self, st: &State, island: Island) -> Option<Rect> {
        let islands = self.bar.iter().filter(|b| self.side.shows(b.0) && matches!(b.1.what, What::Island(_)) && st.edge_for(self.m.id, b.0) == st.edge_for(self.m.id, island)).map(|b| b.1.rect);
        islands.reduce(|a, r| rect(a.x.min(r.x), a.y.min(r.y), a.right().max(r.right()) - a.x.min(r.x), a.bottom().max(r.bottom()) - a.y.min(r.y)))
    }
    pub fn app_drop(&self, st: &State, (x, y): (f32, f32), id: &str) -> Option<Option<String>> {
        self.extent(st, Island::Apps).filter(|r| r.inset(-12., -12.).contains(x, y))?;
        let Some(apps) = self.surface(Slot::Bar(Island::Apps)) else {
            return st.islands_on(self.m.id).any(|i| i == Island::Apps).then_some(None);
        };
        if !matches!(apps.what, What::Island(Island::Apps)) {
            return None;
        }
        let before = apps.page.out.spots.iter().filter(|p| p.r.cx() + apps.rect.x < x).filter_map(|p| match &p.act {
            Act::Toggle(What::BarFolder(f)) => st.bar_folder(*f)?.apps.last().cloned(),
            act => act.app().filter(|a| *a != id).cloned(),
        });
        Some(before.last())
    }
    /// Where a tray icon goes that is let go at this point. `pinned`: it was taken from the bar.
    pub fn tray_drop(&self, st: &State, (x, y): (f32, f32), key: &str, pinned: bool) -> TrayDrop {
        // Open panels are not the bar, even where they lie on it.
        let panels = [&self.menu, &self.sheet, &self.pop].into_iter().flatten().chain(self.bar.iter().map(|b| &b.1).filter(|s| !matches!(s.what, What::Island(_))));
        if let Some(s) = panels.into_iter().find(|s| s.rect.contains(x, y)) {
            let (x, y) = (x - s.rect.x, y - s.rect.y);
            if let Some(place) = s.page.hit(x, y) {
                let Some(spot) = s.page.spot(place) else { return TrayDrop::Keep };
                if matches!(spot.act, Act::TrayHideTarget) {
                    return TrayDrop::Hide;
                }
                let Some(target) = spot.drag.as_deref() else { return TrayDrop::Keep };
                let centre = s.page.place(place).is_some_and(|r| r.inset(r.w * 0.22, r.h * 0.22).contains(x, y));
                return st.tray_drag.as_ref().map_or(TrayDrop::Keep, |drag| drag.over_panel(&st.cfg.bar, target, centre));
            }
            let edge = s.page.out.spots.iter().find(|p| p.drag.is_some() && p.r.inset(-2.0, -2.0).contains(x, y));
            return edge.and_then(|p| p.drag.clone()).map_or(TrayDrop::Keep, TrayDrop::Among);
        }
        let Some(all) = self.extent(st, Island::Tray) else { return TrayDrop::Keep };
        if !all.inset(-12.0, -12.0).contains(x, y) {
            return if pinned { TrayDrop::Out } else { TrayDrop::Keep };
        }
        let others: Vec<&String> = st.cfg.bar.tray_pins.iter().filter(|k| *k != key && st.tray.iter().any(|t| t.available() && t.pin_key == **k)).collect();
        // Without pins there is no place of their own yet, so the whole bar takes it.
        if others.is_empty() {
            return if pinned { TrayDrop::Keep } else { TrayDrop::Pin(None) };
        }
        let Some(tray) = self.surface(Slot::Bar(Island::Tray)).filter(|s| s.rect.inset(-14.0, -14.0).contains(x, y)) else { return TrayDrop::Keep };
        // Keep the edges for insertion. The preview replaces the target with a gap
        // bearing the dragged icon's key, so keep that exchange while over it.
        if let Some(d) = st.tray_drag.as_ref().filter(|d| d.overflow) {
            for spot in &tray.page.out.spots {
                let Some(target) = &spot.drag else { continue };
                if spot.r.inset(spot.r.w * 0.22, 0.0).contains(x - tray.rect.x, y - tray.rect.y) {
                    if target != key && st.cfg.bar.tray_pins.contains(target) {
                        return TrayDrop::Swap(target.clone());
                    }
                    if matches!(d.to, TrayDrop::Swap(_)) {
                        return d.to.clone();
                    }
                }
            }
        }
        // The gap for the one on the pointer does not count.
        let centres = tray.page.out.spots.iter().filter_map(|p| Some((p.drag.as_ref()?, p.r.cx() + tray.rect.x))).filter(|p| p.0 != key);
        TrayDrop::Pin(centres.filter(|p| p.1 > x).map(|p| p.0.clone()).next())
    }
    /// What is at a point, from the top layer down.
    pub fn hit(&self, st: &State, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        let mut slots = vec![Slot::Flyout, Slot::Menu, Slot::Sheet, Slot::Pop, Slot::Note];
        // An open panel covers its neighbours.
        let (open, rest): (Vec<_>, Vec<_>) = self.bar.iter().filter(|b| self.side.shows(b.0)).partition(|b| !matches!(b.1.what, What::Island(_)));
        slots.extend(open.into_iter().chain(rest).map(|b| Slot::Bar(b.0)));
        slots.push(Slot::Settings);
        slots.into_iter().find_map(|s| {
            let f = self.surface(s)?;
            let below = || {
                if !matches!(f.what, What::Island(_)) || s == Slot::Bar(Island::Pill) && st.cfg.pill.detached() || !self.to_the_edge(st, f.bounds()).contains(x, y) {
                    return None;
                }
                // Out in the corner it is the button next to it that is meant.
                let inside = f.rect.h / 2.0;
                let lx = if f.rect.x <= x && x < f.rect.right() { x - f.rect.x } else { (x - f.rect.x).clamp(inside, (f.rect.w - inside).max(inside)) };
                Some((lx, inside))
            };
            // The raised part of a magnified icon still belongs to its
            // original slot. The extra glass on either end is just padding.
            let (lx, ly) = if f.surround.is_some_and(|r| r.contains(x, y)) { (x - f.rect.x, f.rect.h / 2.) } else { f.local(x, y).or_else(below)? };
            Some((s, f.page.hit(lx, ly)))
        })
    }
    pub fn spot(&self, s: Slot, p: Place) -> Option<(&Spot, Rect)> {
        let f = self.surface(s)?;
        Some((f.page.spot(p)?, f.page.place(p)?.offset(f.rect.x, f.rect.y)))
    }
    /// Whether a list can be dragged by its edge there, and how far down the mark that is.
    pub fn edge(&self, s: Slot, x: f32, y: f32) -> Option<(crate::surface::ScrollList, f32)> {
        let f = self.surface(s)?;
        f.page.edge(x - f.rect.x, y - f.rect.y)
    }
    pub fn island(&self, i: Island) -> Option<Rect> {
        self.bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)
    }
    pub fn pointed_music_width(&self, st: &State, slot: Slot) -> Option<(isize, f32)> {
        let cfg = &st.cfg.pill;
        if cfg.compact || cfg.cover_only || !self.side.shows(Island::Pill) || !matches!(self.surface(slot)?.what, What::Island(_)) || st.pill(self.m.id) != Pill::Media {
            return None;
        }
        let pill = self.surface(Slot::Bar(Island::Pill)).filter(|p| p.what == What::Island(Island::Pill))?;
        Some((self.m.id, st.music_width(self.m.id).unwrap_or(pill.rect.w)))
    }
    /// Where an island goes once no panel is open on the bar.
    pub fn resting_island(&self, st: &State, i: Island) -> Option<Rect> {
        let mut ctx = self.ctx;
        layout::islands_on(st, &self.gfx.shared, &mut ctx, None, self.whole(st)).into_iter().find(|(k, _)| *k == i).map(|(_, r)| r)
    }

    /// The pill, or its place at the edge while it is not on the bar.
    pub fn anchor(&self, st: &State) -> Rect {
        let edge = st.edge_for(self.m.id, Island::Pill);
        let gap = layout::bar_gap(st, self.m.id, edge, self.whole(st));
        let y = if edge == Edge::Bottom { self.ctx.h - gap } else { gap };
        self.island(Island::Pill).unwrap_or(rect(layout::alone(st, self.ctx, 0.0), y, 0.0, 0.0))
    }

    pub fn lens_to(&self, x: f32) {
        let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
        let _ = self.lens.follow((x - left) * self.scale);
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        for (_, s) in &self.bar {
            s.page.levels(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.bar.iter().any(|b| self.side.shows(b.0) && b.1.page.has_wave())
    }

    /// How far an island goes to be over the edge of the screen.
    fn below(&self, st: &State, i: Island) -> f32 {
        let edge = st.edge_for(self.m.id, i);
        let extra = layout::band(st, self.m.id, edge) - layout::strip_on(st, edge);
        let offset = if i == Island::Pill && st.cfg.pill.detached() { layout::band(st, self.m.id, Edge::Top) } else { 0. };
        let far = (68.0 + st.cfg.bar.clearance() + extra + offset) * self.scale;
        if edge == Edge::Bottom {
            far
        } else {
            -far
        }
    }
    /// Send islands over the edge (`false`) or bring them back (`true`), in a wave that starts at
    /// `from`, a place along the bar, or ends there. Returns how long the last one is on its way.
    fn carry(&self, st: &State, motion: Motion, from: Option<f32>, initial: bool, which: impl Fn(Island) -> Option<bool>) -> Duration {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let x = from.unwrap_or(self.ctx.w / 2.0);
        // The pill alone comes out from below itself.
        let far = |r: Rect| if self.alone { 0.0 } else { (r.x - x).max(x - r.right()).max(0.0) };
        let list: Vec<_> = self.bar.iter().filter_map(|(i, s)| Some((*i, s, &self.carriers.iter().find(|c| c.0 == *i)?.1, which(*i)?))).collect();
        let (first, last) = list.iter().map(|l| far(l.1.rect)).fold((f32::MAX, 0.0f32), |a, f| (a.0.min(f), a.1.max(f)));
        let mut longest = Duration::ZERO;
        for (i, s, c, on) in list {
            let dy = self.below(st, i);
            let f = far(s.rect);
            // Gathered under the pointer, from where they spread out.
            let pull = if self.alone { 0.0 } else { ((x - s.rect.cx()) * 0.24).clamp(-150.0, 150.0) * self.scale };
            let _ = if on {
                let after = motion.wave(f - first);
                // On reveal the carrier already moves the glass, dots and pictures together.
                if initial && i == Island::Apps {
                    let _ = s.page.emerge(&cx, x - s.rect.x, after);
                }
                // What grows from less swings further, so the place of the pointer stands out.
                let near = (1.0 - f / 600.0).max(0.0);
                c.enter(Away { x: pull, y: dy, scale: 0.66 - 0.36 * near }, motion.emerge(near), after, motion.content_out())
            } else {
                // The furthest go first, the last one is where the pointer was.
                let after = motion.wave((last - f) * 0.4);
                longest = longest.max(after);
                c.leave(Away { x: pull * 0.6, y: dy, scale: 0.72 }, motion.sink(), after, motion.sinking())
            };
        }
        longest + motion.sinking()
    }

    /// Step aside, or come back. `from`: where along the bar the pointer is, if it is on this screen.
    pub fn step_aside(&mut self, st: &State, motion: Motion, side: Side, from: Option<f32>) {
        let was = std::mem::replace(&mut self.side, side);
        if was == side {
            return;
        }
        if side.shows(Island::Pill) {
            let alone = side == Side::Pill;
            self.unseen |= !was.shows(Island::Pill) && self.alone != alone;
            self.alone = alone;
        }
        let time = self.carry(st, motion, from, false, |i| Some(side.shows(i)).filter(|on| *on != was.shows(i)));
        if side == Side::Gone {
            // Gone from the screen altogether, so the system can hand it to the video or the game.
            self.hide_at = Some(Instant::now() + time + Duration::from_millis(60));
            if !self.kept_off {
                self.lift_up([self.input]);
            }
        } else if was == Side::Gone {
            self.wake();
        }
        self.mask(st);
    }
    fn wake(&mut self) {
        self.hide_at = None;
        self.out = false;
        win::visible(self.show, true);
        self.lift_up([self.show, self.input]);
    }
    /// Leave the edge to what is full screen: neither the pointer nor clicks end up with us there.
    /// Returns whether that is news.
    pub fn keep_off(&mut self, st: &State, on: bool) -> bool {
        let news = std::mem::replace(&mut self.kept_off, on) != on;
        if news {
            self.mask(st);
            // Fullscreen and auto-hide can both be Gone. In that case no
            // side transition wakes the input window after the game leaves.
            if !on && self.side != Side::Here {
                self.lift_up([self.input]);
            }
        }
        news
    }
    /// Take the clicks of the whole screen, or only those on what is there. At once, and not with the next picture: what
    /// lies below must never be out of reach for longer than there is something to close.
    pub fn cover(&mut self, st: &State, on: bool) {
        if std::mem::replace(&mut self.covers, on) != on {
            if on {
                self.lift_up([self.input]);
            }
            self.mask(st);
        }
    }
    /// The part of the strip at the top that lies over the buttons of a window in the right corner.
    pub fn corner(&self) -> (i32, i32, i32, i32) {
        let (m, w) = (&self.m, buttons(self.m.scale, self.m.w));
        (m.x + m.w - w, m.y, m.x + m.w, m.y + self.strip())
    }
    /// Leave that corner to the window there, so its buttons can be pointed at and clicked.
    pub fn spare(&mut self, st: &State, on: bool) {
        let w = if on { buttons(self.m.scale, self.m.w) } else { 0 };
        if std::mem::replace(&mut self.spared, w) != w {
            self.mask(st);
        }
    }
    /// Is this place along the desktop in a corner that was left? A bar that is out has all of its edge.
    pub fn spares(&self, x: i32) -> bool {
        self.side != Side::Here && x >= self.m.x + self.m.w - self.spared
    }
    /// The pointer touches the edge where the bar is hidden: answer at once.
    pub fn touched(&mut self, st: &State, motion: Motion, x: f32) {
        self.touched_for(st, x, motion.bloom());
    }
    pub fn touched_for(&mut self, st: &State, x: f32, time: Duration) {
        if time.is_zero() || self.side == Side::Here || self.kept_off {
            return;
        }
        // With a line there the window is up anyway, and stays.
        if self.side == Side::Gone && (self.out || self.hide_at.is_some()) {
            self.wake();
            self.hide_at = Some(Instant::now() + time);
        }
        let _ = self.touch.at(x * self.scale, if st.edge_for(self.m.id, Island::Pill) == Edge::Bottom { self.m.h as f32 } else { 0.0 }, time);
    }
    /// Only fade the visual: the region, hover peek and keyboard actions stay live.
    pub fn desktop_button(&mut self, reveal: bool, motion: Motion) {
        let hidden = !reveal;
        if self.desktop_hidden == hidden {
            return;
        }
        let Some(s) = self.surface(Slot::Bar(Island::ShowDesktop)) else { return };
        let opacity = if reveal { 1.0 } else { 0.0 };
        if smooth_compose::glass::fade(&s.glass.root, None, opacity, motion.content_in(), Duration::ZERO).is_ok() {
            self.desktop_hidden = hidden;
        }
    }
    /// An island rises to meet the pointer.
    pub fn lift(&self, st: &State, i: Island, up: bool, motion: Motion) {
        let Some(s) = self.surface(Slot::Bar(i)).filter(|s| i != Island::Apps && (!up || matches!(s.what, What::Island(_)))) else { return };
        let dy = if st.edge_for(self.m.id, i) == Edge::Bottom { -3.0 } else { 3.0 } * self.scale;
        let _ = s.glass.lift(if up && !motion.reduced { dy.round() } else { 0.0 }, motion.follow());
    }
    /// Would something of this size show here, with the pointer there on the desktop?
    pub fn touches(&self, (w, h): (f32, f32), at: (i32, i32)) -> bool {
        // As it leans, it takes a little more.
        let (x, y, r) = (at.0 - self.m.x, at.1 - self.m.y, (w.max(h) * self.scale) as i32 + 40);
        x > -r && x < self.m.w + r && y > -r && y < self.m.h + r
    }
    /// Something of the stash hangs on the pointer. Screens next to each other show their part of it.
    pub fn hold(&mut self, motion: Motion, b: &Bitmap, size: (f32, f32), at: (i32, i32), lean: f32) -> Result<()> {
        let k = self.scale;
        if self.held.is_none() {
            if !self.touches(size, at) {
                return Ok(());
            }
            let (w, h) = ((size.0 * k).round(), (size.1 * k).round());
            // By its lower part, so that the place it goes to can be seen.
            let v = Held::new(&self.gfx, b, (w, h), (w / 2.0, h * 0.86), k, motion.follow())?;
            self.panels.Children()?.InsertAtTop(&v.root)?;
            self.held = Some(v);
            // Over windows that stay on top as well.
            self.raise();
        }
        let v = self.held.as_ref().unwrap();
        v.at((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32)?;
        v.lean(lean, motion.swing())
    }
    /// The button is up. What was held goes into the program below, or is gone at once.
    pub fn let_go(&mut self, motion: Motion, gently: bool) {
        let Some(v) = self.held.take() else { return };
        let time = if gently { motion.popover() } else { Duration::ZERO };
        if !time.is_zero() {
            let _ = v.leave(motion.retreat(), time);
        }
        self.fading_drags.push((v.root, Instant::now() + time));
    }
    pub fn end_flight(&mut self) -> bool {
        let Some(v) = self.shot_flight.take() else { return false };
        let _ = self.panels.Children().and_then(|c| c.Remove(&v));
        true
    }
    /// The picture of a screenshot flies from the pointer into the pill. Says when it is there; `None`
    /// if it cannot go.
    pub fn fly(&mut self, st: &State, motion: Motion, f: &Flight) -> Option<Duration> {
        if st.pill(self.m.id) != Pill::Shot {
            return None;
        }
        let (b, at) = (&f.picture, f.at);
        let time = motion.flight();
        let k = self.scale;
        let pill = self.surface(Slot::Bar(Island::Pill)).filter(|s| !time.is_zero() && self.side.shows(Island::Pill) && matches!(s.what, What::Island(_)))?.rect;
        let to = px(views::bar::shot_place(st)?.offset(pill.x, pill.y), k);
        // As large as the pointer can hold, and all of it on the screen.
        let w = (f.width * k).min(self.m.w as f32 / 3.0);
        let h = w * to.h / to.w;
        let on = |at: i32, size: f32, all: i32| (at as f32 - size / 2.0).clamp(12.0 * k, (all as f32 - size - 12.0 * k).max(12.0 * k));
        let from = rect(on(at.0 - self.m.x, w, self.m.w), on(at.1 - self.m.y, h, self.m.h), w, h);
        let v = smooth_compose::play::fly(&self.gfx, b, k, from, to, views::bar::SHOT_ROUND * k, f.fresh, time).ok()?;
        self.panels.Children().and_then(|c| c.InsertAtTop(&v)).ok()?;
        self.shot_flight = Some(v);
        Some(time)
    }
    /// Something has landed in an island: it gives way for a moment.
    pub fn land(&self, i: Island, motion: Motion) {
        if let Some(s) = self.surface(Slot::Bar(i)).filter(|_| !motion.reduced && self.side.shows(i)) {
            let _ = s.glass.press(true, None).and_then(|_| s.glass.press(false, motion.bounce()));
        }
    }
    /// For games: not even the thread at the edge stays.
    pub fn vanish(&self, gone: bool) {
        win::visible(self.input, !gone);
    }

    fn show_y(&self) -> i32 {
        self.m.y + if self.edge == Edge::Bottom { self.m.h - self.show_h } else { 0 }
    }
    /// Windows can move both HWNDs to a temporary desktop during sleep and restore
    /// the original monitor before we sample it. The cached layout still looks correct.
    pub fn restore_geometry(&self) -> bool {
        let m = &self.m;
        let show = (m.x, self.show_y(), m.w, self.show_h);
        let (x, y, w, h) = self.input_bounds;
        let input = (m.x + x, m.y + y, w, h);
        let moved = win::bounds(self.show) != Some(show);
        let shifted = win::bounds(self.input) != Some(input);
        if moved {
            win::place(self.show, show.0, show.1, show.2, show.3);
        }
        if shifted {
            win::place(self.input, input.0, input.1, w, h);
            win::region(self.input, (x, y), &self.region);
        }
        moved || shifted
    }
    fn span(&mut self, h: i32) {
        if h != self.show_h {
            self.show_h = h;
            win::place(self.show, self.m.x, self.show_y(), self.m.w, h);
        }
    }
    /// Cover no more of the screen than what is drawn needs. Whoever lets you pick a window, like the Snipping Tool,
    /// takes the topmost one under the pointer, and would find nothing but ours. Returns when to look again.
    fn fit(&mut self, now: Instant) -> Option<Instant> {
        let open = [&self.pop, &self.sheet, &self.settings, &self.menu, &self.flyout, &self.note, &self.tip, &self.cargo].into_iter().any(|s| s.is_some())
            || self.bar.iter().any(|b| !matches!(b.1.what, What::Island(_)))
            || !self.leaving.is_empty()
            || !self.fading_drags.is_empty()
            || self.shot_flight.is_some()
            || self.held.is_some()
            || self.target.iter().flatten().any(|f| f.at().is_some());
        let tallest = self.bar.iter().map(|b| if self.edge == Edge::Bottom { self.ctx.h - b.1.rect.y } else { b.1.rect.bottom() }).fold(self.depth, f32::max);
        let margin = (REACH * self.scale).max(self.style.shadow_margin());
        let rest = (!open && self.bands[1].is_none()).then(|| (tallest * self.scale + margin).ceil() as i32);
        let left = self.bar.iter().map(|b| b.1.glass.left(now)).max().unwrap_or_default();
        let h = |still| smooth_core::layout::show_height(self.show_h, rest, self.m.h, still);
        let (to, then) = (h(left.is_zero()), h(true));
        self.span(to);
        (to != then).then(|| now + left)
    }

    /// What was open is gone, but the blur of the islands may still be the one from before.
    fn freshen(&self) {
        if matches!(self.style.backdrop, Backdrop::Live) {
            for (_, s) in &self.bar {
                let _ = s.glass.freshen();
            }
        }
    }
    /// Finish what was scheduled. Returns when to look again.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut soon = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        for s in self
            .bar
            .iter_mut()
            .map(|b| &mut b.1)
            .chain([&mut self.pop, &mut self.sheet, &mut self.settings, &mut self.menu, &mut self.flyout, &mut self.note, &mut self.tip, &mut self.cargo].into_iter().flatten())
        {
            soon(s.tick(now));
        }
        for band in self.bands.iter().flatten() {
            soon(band.tick(now).ok().flatten());
        }
        let mut gone = false;
        self.leaving.retain_mut(|(s, c)| {
            let t = s.tick(now);
            soon(t);
            // A surface on its way out lives until its glass is hidden.
            let keep = s.glass.leaving();
            if !keep {
                // Tips come and go all the time, and are too small for it.
                gone |= !matches!(s.what, What::Tip(_));
                let _ = match c {
                    Some(c) => self.bars.Children().and_then(|k| k.Remove(&c.visual)),
                    None if matches!(s.what, What::Settings(_)) => self.desk.Children().and_then(|k| k.Remove(&s.glass.root)),
                    None => self.panels.Children().and_then(|k| k.Remove(&s.glass.root)),
                };
            }
            keep
        });
        if gone {
            self.freshen();
        }
        if self.thumbs_at.is_some_and(|t| now >= t) {
            self.show_pictures();
        }
        soon(self.thumbs_at);
        let panels = &self.panels;
        self.fading_drags.retain(|(v, t)| {
            if now >= *t {
                let _ = panels.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        soon(self.fading_drags.iter().map(|f| f.1).min());
        if self.hide_at.is_some_and(|t| now >= t) {
            self.hide_at = None;
            self.out = true;
            win::visible(self.show, false);
        }
        soon(self.hide_at);
        soon(self.fit(now));
        next
    }
    pub fn raise(&self) {
        let show = (!self.out).then_some(self.show);
        let input = (self.side != Side::Gone || !self.kept_off).then_some(self.input);
        self.lift_up(show.into_iter().chain(input));
    }
    fn lift_up(&self, layers: impl IntoIterator<Item = isize>) {
        // A snip can outlive the activation event. Don't let an auto-hide
        // transition or an input-only raise steal the next selection click.
        if smooth_platform::wins::capture_above(self.show, &self.m) {
            return;
        }
        let guest = self.guest != 0 && smooth_platform::wins::exists(self.guest);
        for h in layers {
            if guest {
                win::below(h, self.guest);
            } else {
                win::raise(h);
            }
        }
    }
    /// Stay below this window, or go on top again (0).
    pub fn make_way(&mut self, guest: isize) {
        if std::mem::replace(&mut self.guest, guest) != guest {
            self.raise();
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.thumbs.clear();
        self.forget_strip();
        crate::uia::forget(self.input);
        crate::drop::refuse(self.input);
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

#[derive(Debug, PartialEq)]
enum ThumbPlan {
    Clear,
    Shown,
    Keep,
    Now,
    Wait(Instant),
}

/// Decide whether live window previews need a new reveal timer. Repeated refreshes while a popover
/// is still opening must keep the first deadline instead of pushing it forward indefinitely.
fn plan_thumbs(list: &[(isize, Rect)], shown: bool, pending_at: Option<Instant>, pending_for: &[(isize, Rect)], now: Instant, delay: Duration) -> ThumbPlan {
    if list.is_empty() {
        return ThumbPlan::Clear;
    }
    if shown {
        return ThumbPlan::Shown;
    }
    if pending_at.is_some() && pending_for == list {
        return ThumbPlan::Keep;
    }
    if delay.is_zero() {
        return ThumbPlan::Now;
    }
    ThumbPlan::Wait(now + delay)
}

/// A place on a screen as pixels of the desktop, the short numbers Windows wants for it.
fn pixels(r: Rect, scale: f32, (x, y): (i32, i32)) -> Option<[i16; 4]> {
    let at = |from: i32, v: f32| i16::try_from(from + (v * scale).round() as i32).ok();
    Some([at(x, r.x)?, at(y, r.y)?, at(x, r.right())?, at(y, r.bottom())?])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edge_hit_rect_bridges_small_gaps_without_leaving_the_screen() {
        let r = edge_hit_rect(rect(10., 20., 30., 40.), 36., 4.);
        assert_eq!(r, rect(6., 20., 30., 40.));
        let left = edge_hit_rect(rect(1., 0., 10., 5.), 36., 4.);
        assert_eq!(left.x, 0.);
        assert_eq!(left.right(), 15.);
        let right = edge_hit_rect(rect(30., 0., 10., 5.), 36., 4.);
        assert_eq!(right.right(), 36.);
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn emoji_cells_survive_scrolling_and_switching_back_to_clipboard() -> Result<()> {
        use crate::state::Field;
        use crate::ui::tests::{state, Easel};
        use smooth_core::{edit::TextBox, stash::Sort};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        (st.main, st.monitor, st.bars) = (1, 1, vec![1]);
        st.cfg.bar.floating_panels = true;
        st.drafts.insert(Field::Clips, TextBox::new("receipt"));
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1680, h: 1050, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        let motion = Motion { reduced: true, ..Default::default() };
        let shown = Shown { panel: Some(Panel { what: What::Clips, monitor: 1, from: rect(480., 630., 160., 40.) }), ..Default::default() };
        let refresh = |s: &mut Overlay, st: &State| s.refresh(st, motion, &shown, views::topic::ALL);
        let hit = |s: &Overlay, st: &State, p| {
            let (_, r) = s.spot(Slot::Pop, p).unwrap();
            assert_eq!(s.hit(st, r.cx(), r.cy()), Some((Slot::Pop, Some(p))));
        };
        refresh(&mut s, &st)?;
        let tab = s.surface(Slot::Pop).unwrap().page.out.spots.iter().position(|b| matches!(b.act, Act::Sort(Sort::Emoji))).unwrap();
        hit(&s, &st, Place::Chrome(tab));
        st.sort = Sort::Emoji;
        st.field = Some(st.clip_field());
        st.find_emoji();
        for index in [0, st.emoji.results.len() - 1] {
            st.selected = index;
            refresh(&mut s, &st)?;
            s.with(&st, motion, Slot::Pop, |cx, panel| panel.page.reveal(cx, &What::Clips)).unwrap()?;
            hit(&s, &st, Place::Body(index));
            assert!(matches!(s.spot(Slot::Pop, Place::Body(index)).unwrap().0.act, Act::InsertEmoji(id) if id == st.emoji.results[index]));
        }
        st.drafts.insert(Field::Emoji, TextBox::new("点赞"));
        st.find_emoji();
        refresh(&mut s, &st)?;
        hit(&s, &st, Place::Body(0));
        assert!(matches!(s.spot(Slot::Pop, Place::Body(0)).unwrap().0.act, Act::InsertEmoji(id) if st.emoji.item(id).glyph == "👍"));
        st.sort = Sort::Texts;
        st.field = Some(st.clip_field());
        refresh(&mut s, &st)?;
        assert_eq!(st.draft(st.clip_field()), "receipt");
        assert!(s.spot(Slot::Pop, Place::Body(0)).is_none());
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn bar_folder_members_and_rename_are_clickable_on_both_edges() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        (st.main, st.monitor, st.bars) = (1, 1, vec![1]);
        let apps: Vec<String> = ["a", "b", "c"].map(String::from).into();
        st.cfg.bar.pins = Some(apps.clone());
        st.tasks = smooth_core::tasks::arrange(&mut st.order, &apps, &[], &[]);
        st.cfg.bar.folders = vec![smooth_core::start::Folder { id: 1, name: "Work".into(), apps }];
        st.cfg.bar.order = vec![Island::Apps];
        st.cfg.bar.left.clear();
        st.cfg.bar.right.clear();
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1200, h: 720, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        let motion = Motion { reduced: true, ..Default::default() };
        for edge in [Edge::Bottom, Edge::Top] {
            st.cfg.bar.edge = edge;
            let mut shown = Shown::default();
            s.refresh(&st, motion, &shown, views::topic::ALL)?;
            let bar = s.surface(Slot::Bar(Island::Apps)).unwrap();
            let b = bar.page.out.spots.iter().find(|b| matches!(b.act, Act::Toggle(What::BarFolder(1)))).unwrap();
            assert!(matches!(b.alt, Act::Open(What::Menu(Menu::BarFolder(1)))));
            assert_eq!(b.drag.as_deref(), Some("folder:1"));
            let from = b.r.offset(bar.rect.x, bar.rect.y);
            assert_eq!(s.app_drop(&st, (from.right(), from.cy()), "other"), Some(Some("c".into())));
            assert_eq!(s.app_drop(&st, (from.x, from.cy()), "other"), Some(None));
            assert_eq!(s.app_drop(&st, (from.cx(), from.cy() + 100.), "other"), None);
            shown.panel = Some(Panel { what: What::BarFolder(1), monitor: 1, from });
            s.refresh(&st, motion, &shown, views::topic::VIEW)?;
            let panel = s.surface(Slot::Pop).unwrap().rect;
            assert!(if edge == Edge::Bottom { panel.bottom() < from.y } else { panel.y > from.bottom() });
            let hit = |x, y| {
                let (Slot::Pop, Some(p)) = s.hit(&st, x, y).unwrap() else { panic!("missing folder hit") };
                s.spot(Slot::Pop, p).unwrap().0
            };
            assert!(matches!(hit(panel.cx(), panel.y + 30.).act, Act::NameBarFolder(1)));
            for (i, name) in ["a", "b", "c"].iter().enumerate() {
                let spot = hit(panel.cx() + (i as f32 - 1.) * 88., panel.cy() + 20.);
                assert!(matches!(&spot.act,Act::App(id) if id == name));
                assert!(matches!(&spot.alt,Act::Open(What::Menu(Menu::App(id))) if id == name));
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn more_apps_and_window_cards_have_independent_hit_targets() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        use smooth_core::tasks::Task;
        use smooth_platform::wins::Win;
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.bar.order = vec![Island::Apps];
        st.cfg.bar.left.clear();
        st.cfg.bar.right.clear();
        for i in 1..=36 {
            let id = format!("App {i}");
            st.tasks.push(Task { id: id.clone(), windows: vec![i], pinned: true });
            st.owner.insert(i, id.clone());
            st.wins.push(Win { hwnd: i, title: id, exe: String::new(), aumid: String::new(), topmost: false, minimized: false, pid: 2, monitor: 1 });
        }
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1200, h: 720, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        let motion = Motion { reduced: true, ..Default::default() };
        for edge in [Edge::Bottom, Edge::Top] {
            st.cfg.bar.edge = edge;
            let mut shown = Shown::default();
            s.refresh(&st, motion, &shown, views::topic::ALL)?;
            let apps = s.surface(Slot::Bar(Island::Apps)).unwrap();
            let button = apps.page.out.spots.iter().find(|b| matches!(b.act, Act::Toggle(What::Widget(Island::Apps)))).unwrap();
            shown.panel = Some(Panel { what: What::Widget(Island::Apps), monitor: 1, from: button.r.offset(apps.rect.x, apps.rect.y) });
            s.refresh(&st, motion, &shown, views::topic::VIEW)?;
            let grid = s.surface(Slot::Pop).unwrap().rect;
            let (x, y) = (grid.x + 33., grid.y + 32.);
            let (Slot::Pop, Some(place)) = s.hit(&st, x, y).unwrap() else { panic!("missing overflow button") };
            let Act::App(id) = &s.spot(Slot::Pop, place).unwrap().0.act else { panic!("wrong target") };
            let h = st.windows_on(id, 1)[0].hwnd;
            st.more_preview = Some(MorePreview { app: id.clone(), x });
            st.preview_aspects.insert(h, 0.6);
            s.refresh(&st, motion, &shown, views::topic::VIEW | views::topic::APPS)?;
            assert_eq!(s.hit(&st, x, y), Some((Slot::Pop, Some(place))));
            assert_eq!(s.surface(Slot::Pop).unwrap().rect, grid);
            let sheet = s.surface(Slot::Sheet).unwrap();
            let card = sheet.rect;
            assert!(card.y >= 0. && card.bottom() <= s.ctx.h && card.right() <= s.ctx.w);
            assert!(if edge == Edge::Bottom { card.bottom() < grid.y } else { card.y > grid.bottom() });
            let (Slot::Sheet, Some(target)) = s.hit(&st, card.cx(), card.cy()).unwrap() else { panic!("missing window card") };
            assert!(matches!(s.spot(Slot::Sheet, target).unwrap().0.act, Act::Window(w) if w == h));
            assert!(s.wanted_pictures().iter().any(|p| p.0 == h));
            st.more_preview = None;
            s.refresh(&st, motion, &shown, views::topic::VIEW)?;
            assert!(s.surface(Slot::Sheet).is_none() && s.wanted_pictures().is_empty());
            assert_eq!(s.hit(&st, x, y), Some((Slot::Pop, Some(place))));
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn transparent_desktop_button_keeps_its_original_click_target() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.bar.right = vec![Island::ShowDesktop];
        st.cfg.bar.desktop_invisible = true;
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1440, h: 900, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        let motion = Motion { reduced: true, ..Default::default() };
        s.side = Side::Here;
        s.refresh(&st, motion, &Shown::default(), views::topic::ALL)?;
        let rect = s.island(Island::ShowDesktop).unwrap();
        assert!(s.desktop_hidden);
        for (hover, invisible, pointed, hidden) in [(false, true, true, true), (false, false, false, false), (true, false, false, true), (true, false, true, false)] {
            st.cfg.bar.desktop_on_hover = hover;
            st.cfg.bar.desktop_invisible = invisible;
            s.desktop_button(st.cfg.bar.show_desktop_icon(pointed), motion);
            assert_eq!(s.desktop_hidden, hidden);
            assert_eq!(s.island(Island::ShowDesktop), Some(rect));
            let (slot, Some(place)) = s.hit(&st, rect.cx(), rect.cy()).unwrap() else { panic!() };
            assert!(matches!(s.spot(slot, place).unwrap().0.act, Act::ShowDesktop));
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn oled_clock_ticks_move_the_hit_map_and_keep_both_corners_clickable() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.bar.pixel_shift = true;
        st.cfg.bar.order = vec![Island::Pill, Island::Apps];
        st.cfg.bar.left = vec![Island::Status];
        st.cfg.bar.right = vec![Island::ShowDesktop];
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1440, h: 900, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        let refresh = |s: &mut Overlay, st: &State, dirty| s.refresh(st, Motion { reduced: true, ..Default::default() }, &Shown::default(), dirty);
        refresh(&mut s, &st, views::topic::ALL)?;
        let start = s.island(Island::Apps).unwrap();
        for step in 1..=8 {
            st.pixel_step = step;
            refresh(&mut s, &st, views::topic::CLOCK | views::topic::AGENDA)?;
            let (x, y) = st.pixel_shift(1);
            assert_eq!(s.island(Island::Apps), Some(start.offset(x, y)));
            for (x, i) in [(0., Island::Status), (s.ctx.w - 0.5, Island::ShowDesktop)] {
                assert_eq!(s.hit(&st, x, s.ctx.h - 0.5).map(|p| p.0), Some(Slot::Bar(i)));
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn player_wheel_keeps_controls_in_place_on_either_edge() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.pill.player_wheel = true;
        st.cfg.pill.always_keys = true;
        st.cfg.pill.progress = true;
        st.track = Some(crate::state::tests::track("Player.exe", true));
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1920, h: 1200, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        let refresh = |s: &mut Overlay, st: &State, dirty| s.refresh(st, Motion { reduced: true, ..Default::default() }, &Shown::default(), dirty);
        let buttons = |s: &Overlay| {
            let pill = s.surface(Slot::Bar(Island::Pill)).unwrap();
            pill.page.out.spots.iter().filter(|p| matches!(p.act, Act::Media(_))).map(|p| p.r.offset(pill.rect.x, pill.rect.y)).collect::<Vec<_>>()
        };
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            refresh(&mut s, &st, views::topic::ALL)?;
            let before = buttons(&s);
            assert_eq!(before.len(), 3);
            let now = Instant::now();
            st.turn_player(1, 120, now);
            st.confirm_player(now, Some(0.54));
            refresh(&mut s, &st, views::topic::PILL)?;
            assert_eq!(s.tip.as_ref().unwrap().what, views::bar::volume_tip(0.54));
            assert_eq!(buttons(&s), before);
            for r in before {
                assert!(matches!(s.hit(&st, r.cx(), r.cy()), Some((Slot::Bar(Island::Pill), Some(_)))));
            }
            st.player_wheel.as_mut().unwrap().until = Instant::now();
            refresh(&mut s, &st, views::topic::PILL)?;
            assert!(s.tip.is_none());
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn song_changes_hold_the_pointed_app_until_the_pointer_leaves() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.bar.order = vec![Island::Status, Island::Pill, Island::Apps];
        st.cfg.pill.lyrics = true;
        st.track = Some(crate::state::tests::track("player", true));
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1440, h: 900, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        let refresh = |s: &mut Overlay, st: &State, dirty| s.refresh(st, Motion::default(), &Shown::default(), dirty);
        refresh(&mut s, &st, views::topic::ALL)?;
        let apps = s.surface(Slot::Bar(Island::Apps)).unwrap();
        let before = apps.rect;
        let x = before.x + apps.page.out.spots[0].r.cx();
        let target = s.hit(&st, x, before.cy()).unwrap();
        assert!(matches!(target, (Slot::Bar(Island::Apps), Some(_))));
        st.held_music = s.pointed_music_width(&st, target.0);
        assert!(st.held_music.is_some());
        st.track.as_mut().unwrap().title = "Long title ".repeat(10);
        refresh(&mut s, &st, views::topic::MEDIA)?;
        assert_eq!(s.island(Island::Apps), Some(before));
        st.lyrics = Some([smooth_core::lyrics::Line { at: 0., text: "Line".into() }].into());
        refresh(&mut s, &st, views::topic::MEDIA)?;
        assert_eq!(s.hit(&st, x, before.cy()), Some(target));
        assert_eq!(s.island(Island::Apps), Some(before));
        st.held_music = None;
        refresh(&mut s, &st, views::topic::PILL)?;
        assert_ne!(s.island(Island::Apps), Some(before));
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn revealing_apps_moves_only_the_carrier_after_startup() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        use smooth_compose::glass::settle_springs;
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.tasks = vec![smooth_core::tasks::Task { id: "Notes".into(), pinned: true, windows: vec![1] }];
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1440, h: 900, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        let motion = Motion::default();
        s.refresh(&st, motion, &Shown::default(), views::topic::ALL)?;
        let carrier = &s.carriers.iter().find(|c| c.0 == Island::Apps).unwrap().1;
        for (initial, from) in [(true, None), (false, None), (false, Some(200.))] {
            settle_springs(Instant::now() + Duration::from_secs(30));
            carrier.stow()?;
            s.carry(&st, motion, from, initial, |i| (i == Island::Apps).then_some(true));
            assert!(settle_springs(Instant::now()).is_some());
            carrier.settle()?;
            // Only the first entrance may leave staggered picture springs behind.
            assert_eq!(settle_springs(Instant::now()).is_some(), initial);
        }
        Ok(())
    }

    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn app_glass_grows_around_the_same_click_targets() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.bar.backing = Backing::Off;
        st.cfg.bar.magnify = true;
        st.cfg.bar.order = vec![Island::Cpu, Island::Apps, Island::Memory];
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1440, h: 900, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        let motion = Motion::default();
        // Exercise the visible layout without showing either test window.
        s.side = Side::Here;
        let slot = Slot::Bar(Island::Apps);
        for edge in [Edge::Bottom, Edge::Top] {
            st.cfg.bar.edge = edge;
            st.cfg.look.border_width = if edge == Edge::Top { 4 } else { 1 };
            st.cfg.look.shadow_size = 2.0;
            st.cfg.look.shadow_offset = -12;
            st.cfg.look.border = smooth_core::config::Border::Colour;
            st.colour();
            let mut shown = Shown::default();
            s.restyle(&st, motion, false, None)?;
            assert_eq!(s.style.shadow_margin(), 80.0 * s.scale);
            s.refresh(&st, motion, &shown, views::topic::ALL)?;
            let opacity = s.feeler.Opacity()?;
            assert!(s.feeler.IsVisible()? && opacity > 0. && opacity * 255. < 0.5);
            assert!(s.feeler.Brush().is_ok());
            let apps = s.surface(slot).unwrap();
            let before = apps.rect;
            let start = apps.page.out.spots[0].r;
            let x = before.x + start.cx();
            let hit = s.hit(&st, x, before.cy());
            assert!(matches!(hit, Some((Slot::Bar(Island::Apps), Some(_)))));
            let cpu = s.island(Island::Cpu).unwrap();
            shown.lens = Some((1, x));
            s.refresh(&st, motion, &shown, views::topic::LENS)?;
            let apps = s.surface(slot).unwrap();
            let after = apps.bounds();
            assert_eq!(apps.rect, before);
            assert!(after.w > before.w && after.h > before.h);
            assert_eq!(apps.glass.target().rect, px(after, s.scale));
            assert!(s.island(Island::Cpu).unwrap().x < cpu.x);
            assert_eq!(s.hit(&st, x, before.cy()), hit);
            let raised = if edge == Edge::Bottom { before.y - 1. } else { before.bottom() + 1. };
            assert_eq!(s.hit(&st, x, raised), hit);
            s.refresh(&st, motion, &shown, views::topic::CLOCK)?;
            assert_eq!(s.surface(slot).unwrap().bounds(), after);
            // Crossing from a magnified icon to its preview must not
            // retarget the popover when the neighbouring islands return.
            shown.panel = Some(Panel { what: What::Windows("Notes".into()), monitor: 1, from: start.offset(before.x, before.y) });
            s.refresh(&st, motion, &shown, views::topic::VIEW)?;
            let preview = s.surface(Slot::Pop).unwrap().rect;
            shown.lens = None;
            s.refresh(&st, motion, &shown, views::topic::LENS)?;
            assert_eq!(s.surface(Slot::Pop).unwrap().rect, preview);
            assert_eq!(s.hit(&st, preview.cx(), preview.cy()).unwrap().0, Slot::Pop);
            assert_eq!(s.surface(slot).unwrap().bounds(), before);
            assert_eq!(s.island(Island::Cpu), Some(cpu));
            shown.panel = None;
            shown.lens = Some((1, x));
            s.refresh(&st, Motion { reduced: true, ..motion }, &shown, views::topic::LENS)?;
            assert_eq!(s.surface(slot).unwrap().bounds(), before);
            st.cfg.bar.magnify = false;
            s.refresh(&st, motion, &shown, views::topic::ALL)?;
            assert_eq!(s.surface(slot).unwrap().bounds(), before);
            st.cfg.bar.magnify = true;
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn wake_repairs_displaced_windows_even_when_the_monitor_is_unchanged() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: -200, w: 1440, h: 900, scale: 1.5, primary: false };
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
            s.side = Side::Here;
            s.refresh(&st, Motion::default(), &Shown::default(), views::topic::ALL)?;
            s.span(170);
            let before = (win::bounds(s.show), win::bounds(s.input));
            assert_eq!(before.0, Some((m.x, if edge == Edge::Top { m.y } else { m.y + 730 }, m.w, 170)));
            win::place(s.show, m.x + 230, m.y, 640, 100);
            win::place(s.input, m.x, m.y + 20, 400, 25);
            assert!(s.restore_geometry());
            assert_eq!((win::bounds(s.show), win::bounds(s.input)), before);
            assert!(!s.restore_geometry());
            // The monitor and both HWNDs can be correct before the compositor
            // resumes, while the buttons still look like vertical slivers.
            let apps = s.surface(Slot::Bar(Island::Apps)).unwrap();
            let button = apps.page.out.spots[0].r.offset(apps.rect.x, apps.rect.y);
            let hit = s.hit(&st, button.cx(), button.cy());
            assert!(matches!(hit, Some((Slot::Bar(Island::Apps), Some(_)))));
            let carrier = &s.carriers.iter().find(|c| c.0 == Island::Apps).unwrap().1;
            carrier.visual.SetScale(Vector3 { X: 0.04, Y: 1., Z: 1. })?;
            s.settle(false);
            assert_eq!(carrier.visual.Scale()?.X, 0.04);
            s.settle(true);
            assert_eq!(carrier.visual.Scale()?.X, 1.);
            assert_eq!(s.hit(&st, button.cx(), button.cy()), hit);
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn maximised_background_unfolds_without_moving_the_bar() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.bar.backing = Backing::Filled;
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1440, h: 900, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        s.keep_off(&st, false);
        let motion = Motion::default();
        st.filled.insert(1);
        s.unite(&st, motion, None)?;
        let band = s.bands[0].as_ref().unwrap();
        let full = band.target();
        let folded = folded_band(full, s.scale);
        assert!(band.visible() && full.rect.w >= m.w as f32 && full.radius == 0.);
        assert!(folded.rect.w < full.rect.w && folded.radius > 0.);
        assert!((full.rect.cx() - folded.rect.cx()).abs() < 0.01);
        st.filled.clear();
        s.unite(&st, motion, None)?;
        let band = s.bands[0].as_ref().unwrap();
        assert!(band.leaving() && (band.target().rect.w - folded.rect.w).abs() < 0.01);
        st.filled.insert(1);
        s.unite(&st, Motion { reduced: true, ..motion }, None)?;
        let band = s.bands[0].as_ref().unwrap();
        assert!(band.visible() && !band.leaving());
        assert_eq!(band.shape(Instant::now()).rect.w, full.rect.w);
        let y = s.ctx.h - 2.;
        assert!(s.on_band(&st, 100., y));
        let shown = Shown::default();
        for style in [BackingStyle::Match, BackingStyle::Fade, BackingStyle::Frost, BackingStyle::Dock] {
            st.cfg.bar.backing_style = style;
            s.refresh(&st, Motion { reduced: true, ..motion }, &shown, views::topic::ALL)?;
            assert!(s.whole(&st) && !s.on_band(&st, 100., y));
            assert!(s.decoration.is_some());
            let apps = s.surface(Slot::Bar(Island::Apps)).unwrap().rect;
            assert_eq!(s.hit(&st, apps.cx(), apps.cy()).unwrap().0, Slot::Bar(Island::Apps));
        }
        st.filled.clear();
        s.refresh(&st, motion, &shown, views::topic::ALL)?;
        assert!(s.decoration.is_none());
        Ok(())
    }

    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn detached_pill_has_its_own_hit_area_and_anchor() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        use smooth_core::config::{AtRest, Backing, PillPlace};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.bar.edge = Edge::Bottom;
        st.cfg.bar.backing = Backing::Always;
        st.cfg.pill.at_rest = AtRest::Greeting;
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1440, h: 900, scale: 1.5, primary: true };
        for position in [PillPlace::Top, PillPlace::Only] {
            st.cfg.pill.position = position;
            let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
            s.side = Side::Here;
            s.keep_off(&st, false);
            s.refresh(&st, Motion::default(), &Shown::default(), views::topic::ALL)?;
            let pill = s.surface(Slot::Bar(Island::Pill)).unwrap();
            let r = pill.rect;
            assert_eq!(pill.glass.anchor(), (0.5, 0.));
            assert_eq!(s.hit(&st, r.cx(), r.cy()).unwrap().0, Slot::Bar(Island::Pill));
            assert!(s.hit(&st, r.cx(), r.y - 2.).is_none());
            assert!(s.hit(&st, r.cx(), s.ctx.h * 0.5).is_none());
            assert_eq!(s.surface(Slot::Bar(Island::Apps)).is_some(), position == PillPlace::Top);
            assert_eq!(s.whole(&st), position == PillPlace::Top);
            st.cfg.pill.over_full = true;
            s.keep_off(&st, true);
            let side = Side::of(Scene { away: true, news: st.keep_fullscreen_pill(1, false), ..Default::default() });
            assert_eq!(side, Side::Pill);
            let motion = Motion { reduced: true, ..Default::default() };
            s.step_aside(&st, motion, side, None);
            s.refresh(&st, motion, &Shown::default(), views::topic::ALL)?;
            let top = s.island(Island::Pill).unwrap();
            assert!((top.cx() - s.ctx.w * 0.5).abs() <= 1.);
            assert_eq!(s.hit(&st, top.cx(), top.cy()).unwrap().0, Slot::Bar(Island::Pill));
            assert!(s.hit(&st, top.cx(), s.ctx.h - 1.).is_none() && !s.whole(&st));
        }
        Ok(())
    }

    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn top_island_releases_its_hit_region_when_the_message_expires() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.bar.edge = Edge::Bottom;
        st.cfg.alerts.card = Corner::TopIsland;
        st.cfg.home.notifications = true;
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1440, h: 900, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        let refresh = |s: &mut Overlay, st: &State| s.refresh(st, Motion::default(), &Shown::default(), views::topic::ALL);
        refresh(&mut s, &st)?;
        let (x, y) = (s.ctx.w / 2., 40.);
        assert!(s.hit(&st, x, y).is_none());
        let note = smooth_platform::notify::Note {
            id: 7,
            app: "Mail".into(),
            aumid: String::new(),
            title: "Hello".into(),
            body: "One\nTwo".into(),
            at: 0,
            face: None,
            link: None,
            source: None,
            tray: None,
            asks: false,
        };
        st.notes.push(note.clone());
        st.toast = Some(Toast::new(note, Instant::now() + Duration::from_secs(60), To::Sender));
        // The simulated screen starts covered by a full-screen game.
        assert_eq!(s.card(&st), None);
        st.cfg.alerts.over_full = true;
        assert_eq!(s.card(&st), Some(Corner::TopIsland));
        st.cfg.alerts.over_full = false;
        s.keep_off(&st, false);
        let resting = s.region.clone();
        // A notice routed to another display must leave no input area here.
        st.told_on = Some(2);
        refresh(&mut s, &st)?;
        assert_eq!(s.region, resting);
        assert!(s.hit(&st, x, y).is_none());
        st.told_on = Some(1);
        refresh(&mut s, &st)?;
        assert_ne!(s.region, resting);
        assert_eq!(s.hit(&st, x, y).unwrap().0, Slot::Note);
        let card = s.surface(Slot::Note).unwrap();
        assert_eq!(card.glass.anchor(), (0.5, 0.0));
        let read = card.page.out.spots.iter().find(|b| matches!(b.act, Act::ReadNote(Some(7)))).unwrap();
        let close = card.page.out.spots.iter().find(|b| matches!(b.act, Act::NoteDismiss(7))).unwrap();
        assert!(read.r.right() < close.r.x);
        st.cfg.alerts.in_pill = true;
        st.cfg.alerts.stack = true;
        let now = Instant::now();
        for id in [8, 9, 10] {
            st.notes.push(smooth_platform::notify::Note { id, title: format!("Message {id}"), ..st.notes[0].clone() });
            st.wait_for_notice(id, now, true);
        }
        refresh(&mut s, &st)?;
        let stacked = s.surface(Slot::Note).unwrap();
        let spots = &stacked.page.out.spots;
        let rows: Vec<_> = spots.iter().filter_map(|b| if let Act::NoteOpen(id) = b.act { Some(id) } else { None }).collect();
        assert_eq!(rows, [7, 8, 9]);
        for id in rows {
            let body = spots.iter().find(|b| matches!(b.act, Act::NoteOpen(i) if i==id)).unwrap();
            let read = spots.iter().find(|b| matches!(b.act,Act::ReadNote(Some(i)) if i==id)).unwrap();
            let dismiss = spots.iter().find(|b| matches!(b.act,Act::NoteDismiss(i) if i==id)).unwrap();
            assert!(body.r.contains(read.r.cx(), read.r.cy()) && body.r.contains(dismiss.r.cx(), dismiss.r.cy()));
            assert!(read.r.right() < dismiss.r.x);
        }
        assert!(!st.read_banner(10));
        assert!(st.read_banner(8));
        assert_eq!(st.toast.as_ref().unwrap().note.id, 7);
        assert_eq!(st.stacked_notes(now).map(|n| n.id).collect::<Vec<_>>(), [9, 10]);
        st.remove_note(9);
        assert_eq!(st.stacked_notes(now).map(|n| n.id).collect::<Vec<_>>(), [10]);
        assert!(st.stacked_notes(now + Duration::from_secs(31)).next().is_none());
        st.set_windows_notes(vec![st.notes[0].clone()]);
        refresh(&mut s, &st)?;
        assert_eq!(s.surface(Slot::Note).unwrap().page.out.spots.len(), 3);
        let now = Instant::now();
        let t = st.toast.as_mut().unwrap();
        t.until = now;
        t.hold(true, now - Duration::from_secs(4));
        refresh(&mut s, &st)?;
        assert_eq!(s.hit(&st, x, y).unwrap().0, Slot::Note);
        let t = st.toast.as_mut().unwrap();
        assert_eq!(t.hold(false, now), Some(now + Duration::from_secs(4)));
        t.until = now;
        refresh(&mut s, &st)?;
        assert!(s.note.is_none() && s.hit(&st, x, y).is_none());
        assert_eq!(s.region, resting);
        assert_eq!(st.notes.len(), 1);
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn level_pill_controls_hit_the_drawn_slider_not_home() -> Result<()> {
        use crate::state::Slide;
        use crate::ui::tests::{state, Easel};
        use crate::ui::Role;
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1920, h: 1200, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        let refresh = |s: &mut Overlay, st: &State| s.refresh(st, Motion { reduced: true, ..Default::default() }, &Shown::default(), views::topic::ALL);
        let until = Instant::now() + Duration::from_secs(60);
        let slot = Slot::Bar(Island::Pill);
        st.screens = vec![smooth_platform::power::Screen { monitor: 2, level: 0.5, panel: true }];
        st.cfg.pill.at_rest = smooth_core::config::AtRest::Words;
        for words in ["Quick controls", "Hi"] {
            st.cfg.pill.words = words.into();
            for edge in [Edge::Top, Edge::Bottom] {
                st.cfg.bar.edge = edge;
                let mut previous = None;
                for light in [false, true] {
                    st.volume_until = (!light).then_some(until);
                    st.light = light.then_some((0.5, until));
                    st.sound.volume = 0.5;
                    st.sound.muted = false;
                    refresh(&mut s, &st)?;
                    let pill = s.surface(slot).unwrap();
                    if let Some(r) = previous {
                        assert_eq!(pill.rect, r);
                    }
                    previous = Some(pill.rect);
                    let spots = &pill.page.out.spots;
                    assert!(matches!(spots[0].act, Act::None));
                    assert_eq!(spots.iter().any(|p| matches!(p.act, Act::Mute)), !light);
                    let slider = spots.iter().find(|p| p.role == Role::Slider).unwrap();
                    assert_eq!(slider.value, 0.5);
                    assert_eq!(slider.r.h, 26.);
                    assert!(slider.r.w >= 48.);
                    if let Some(mute) = spots.iter().find(|p| matches!(p.act, Act::Mute)) {
                        assert!(mute.r.right() <= slider.r.x);
                    }
                    for spot in &spots[1..] {
                        let r = spot.r.offset(pill.rect.x, pill.rect.y);
                        let Some((hit, Some(place))) = s.hit(&st, r.cx(), r.cy()) else { panic!() };
                        assert_eq!(hit, slot);
                        let actual = s.spot(hit, place).unwrap().0;
                        match spot.role {
                            Role::Slider if light => assert!(matches!(actual.act, Act::Slide(Slide::Brightness(2)))),
                            Role::Slider => assert!(matches!(actual.act, Act::Slide(Slide::Volume))),
                            _ => assert!(matches!(actual.act, Act::Mute)),
                        }
                    }
                }
            }
        }
        st.screens.clear();
        refresh(&mut s, &st)?;
        assert_eq!(s.surface(slot).unwrap().page.out.spots.len(), 1);
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn full_screen_levels_keep_every_edge_free_for_the_player() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1920, h: 1200, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        s.keep_off(&st, true);
        let motion = Motion { reduced: true, ..Default::default() };
        let until = Instant::now() + Duration::from_secs(60);
        st.volume_until = Some(until);
        assert_eq!(Side::Pill.with_levels(&st, 1, true), Side::Pill);
        for edge in [LevelAt::Top, LevelAt::Bottom, LevelAt::Left, LevelAt::Right] {
            st.cfg.pill.levels = edge;
            for light in [false, true] {
                st.volume_until = (!light).then_some(until);
                st.light = light.then_some((1., until));
                assert_eq!(Side::Pill.with_levels(&st, 1, false), Side::Pill);
                assert_eq!(Side::Here.with_levels(&st, 1, true), Side::Here);
                let side = Side::Pill.with_levels(&st, 1, true);
                assert_eq!(side, Side::Level { light });
                s.step_aside(&st, motion, side, None);
                s.refresh(&st, motion, &Shown::default(), views::topic::ALL)?;
                let hud = s.tip.as_ref().unwrap();
                assert_eq!(hud.what, What::Level { light });
                let r = hud.rect;
                let (w, h) = (s.ctx.w, s.ctx.h);
                let expected = match edge {
                    LevelAt::Top => rect((w - 246.) / 2., 16., 246., 46.),
                    LevelAt::Bottom => rect((w - 246.) / 2., h - 62., 246., 46.),
                    LevelAt::Left => rect(16., (h - 210.) / 2., 46., 210.),
                    LevelAt::Right => rect(w - 62., (h - 210.) / 2., 46., 210.),
                    LevelAt::Pill => unreachable!(),
                };
                assert_eq!(r, expected);
                assert!(s.region.is_empty() && s.hit(&st, r.cx(), r.cy()).is_none());
            }
        }
        st.light = None;
        assert_eq!(Side::Pill.with_levels(&st, 1, true), Side::Pill);
        s.step_aside(&st, motion, Side::Gone, None);
        s.refresh(&st, motion, &Shown::default(), views::topic::ALL)?;
        assert!(s.tip.is_none());
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn expanded_pill_levels_follow_the_panel_and_expire() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.bar.floating_panels = false;
        st.cfg.bar.split = false;
        st.cfg.search.start_at = StartAt::Pill;
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1920, h: 1200, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        s.keep_off(&st, false);
        let motion = Motion { reduced: true, ..Default::default() };
        let from = rect(120., 10., 40., 40.);
        let mut shown = Shown { panel: Some(Panel { what: What::Home, monitor: 1, from }), ..Default::default() };
        let until = Instant::now() + Duration::from_secs(60);
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            st.sound.volume = 0.62;
            st.sound.muted = false;
            st.volume_until = Some(until);
            st.light = Some((0.34, until));
            s.refresh(&st, motion, &shown, views::topic::ALL)?;
            let tip = s.tip.as_ref().unwrap();
            assert_eq!(tip.what, views::bar::volume_tip(0.62));
            let panel = s.island(Island::Pill).unwrap();
            assert!((panel.cx() - tip.rect.cx()).abs() <= 1.);
            assert!(tip.rect.y >= 0. && tip.rect.bottom() <= s.ctx.h);
            assert!(if edge == Edge::Top { tip.rect.y >= panel.bottom() } else { tip.rect.bottom() <= panel.y });
            st.sound.muted = true;
            s.refresh(&st, motion, &shown, views::topic::ALL)?;
            assert_eq!(s.tip.as_ref().unwrap().what, views::bar::volume_tip(0.));
            st.volume_until = Some(Instant::now());
            s.refresh(&st, motion, &shown, views::topic::ALL)?;
            assert!(matches!(&s.tip.as_ref().unwrap().what, What::Tip(t) if t.contains("34%")));
            st.light = None;
            s.refresh(&st, motion, &shown, views::topic::ALL)?;
            assert!(s.tip.is_none());
        }
        st.volume_until = Some(until);
        shown.panel.as_mut().unwrap().what = What::Start;
        s.refresh(&st, motion, &shown, views::topic::ALL)?;
        assert!(s.tip.is_none());
        shown.level = Some(AppLevel { exe: "editor".into(), monitor: 1, from, level: Some(0.4), until });
        s.refresh(&st, motion, &shown, views::topic::ALL)?;
        assert_eq!(s.tip.as_ref().unwrap().what, views::bar::volume_tip(0.4));
        shown.level = None;
        shown.panel.as_mut().unwrap().what = What::Home;
        st.cfg.bar.floating_panels = true;
        s.refresh(&st, motion, &shown, views::topic::ALL)?;
        assert!(s.tip.is_none());
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn run_sheet_keeps_the_field_and_history_buttons_clickable_on_a_scaled_display() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.field = Some(Field::Run);
        st.run_history.remember(0, "notepad".into());
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1920, h: 1200, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        s.keep_off(&st, false);
        let panel = Some(Panel { what: What::Run, monitor: 1, from: rect(0., 0., 0., 0.) });
        s.refresh(&st, Motion { reduced: true, ..Default::default() }, &Shown { panel, ..Default::default() }, views::topic::ALL)?;
        let sheet = s.surface(Slot::Sheet).unwrap();
        assert_eq!(sheet.rect, layout::middle(s.ctx, (480., 172.)));
        let places = sheet.page.order();
        assert_eq!(places.len(), 5);
        for place in places {
            let r = s.spot(Slot::Sheet, place).unwrap().1;
            assert_eq!(s.hit(&st, r.cx(), r.cy()), Some((Slot::Sheet, Some(place))));
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn centered_floating_panels_hit_the_middle_of_their_own_screen() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.bar.floating_panels = true;
        st.cfg.search.start_at = StartAt::Dock;
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1920, h: 1200, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        s.keep_off(&st, false);
        let motion = Motion { reduced: true, ..Default::default() };
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            for what in [What::Home, What::Start] {
                let from = rect(120., if edge == Edge::Top { 10. } else { s.ctx.h - 50. }, 40., 40.);
                let shown = Shown { panel: Some(Panel { what, monitor: 1, from }), ..Default::default() };
                s.refresh(&st, motion, &shown, views::topic::ALL)?;
                let panel = s.surface(Slot::Pop).unwrap().rect;
                assert!((panel.cx() - s.ctx.w * 0.5).abs() <= 1.);
                assert_eq!(s.hit(&st, panel.cx(), panel.cy()).map(|p| p.0), Some(Slot::Pop));
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn kept_apps_stay_interactive_at_rest() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.bar.toggle_keep(Island::Apps);
        st.cfg.bar.kept_opacity = 0;
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1440, h: 900, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        let motion = Motion::default();
        s.side = Side::Here;
        s.keep_off(&st, false);
        s.refresh(&st, motion, &Shown::default(), views::topic::ALL)?;
        let apps = s.island(Island::Apps).unwrap();
        let status = s.island(Island::Status).unwrap();
        let scene = Scene { away: true, kept: Side::kept(&st, 1), ..Default::default() };
        s.step_aside(&st, motion, Side::of(scene), None);
        s.refresh(&st, motion, &Shown::default(), views::topic::ALL)?;
        assert_eq!(s.hit(&st, apps.cx(), apps.cy()).map(|p| p.0), Some(Slot::Bar(Island::Apps)));
        assert!(s.hit(&st, status.cx(), status.cy()).is_none());
        s.step_aside(&st, motion, Side::of(Scene { revealed: true, ..scene }), None);
        assert_eq!(s.hit(&st, status.cx(), status.cy()).map(|p| p.0), Some(Slot::Bar(Island::Status)));
        // A second display can keep the opposite component on the opposite edge.
        st.displays = [(1, "desk"), (2, "tv")].map(|(monitor, k)| crate::state::Display { monitor, key: k.into(), name: k.into(), mirrors: vec![] }).into();
        st.bars.push(2);
        st.cfg.bar.on_screen("tv", |local| {
            local.edge = Some(Edge::Top);
            local.keep_visible = Some(vec![Island::Status]);
        });
        let tv = Monitor { id: 2, x: -26000, primary: false, ..m };
        let mut second = Overlay::new(&easel.gfx, &st, &tv, true, true)?;
        second.keep_off(&st, false);
        second.side = Side::of(Scene { kept: Side::kept(&st, 2), ..scene });
        second.refresh(&st, motion, &Shown::default(), views::topic::ALL)?;
        let clock = second.island(Island::Status).unwrap();
        assert!(clock.cy() < second.ctx.h / 2. && apps.cy() > s.ctx.h / 2.);
        assert_eq!(second.hit(&st, clock.cx(), clock.cy()).map(|p| p.0), Some(Slot::Bar(Island::Status)));
        assert!(!second.side.shows(Island::Apps));
        assert_eq!(Side::kept(&st, 1), scene.kept);
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn split_bar_hit_regions_leave_the_desktop_free() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.bar.split = true;
        st.cfg.bar.edge = Edge::Top;
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1440, h: 900, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        let motion = Motion::default();
        s.side = Side::Here;
        s.keep_off(&st, false);
        s.refresh(&st, motion, &Shown::default(), views::topic::ALL)?;
        let dock = s.dock.unwrap().rect;
        assert!(dock.x > 0. && dock.right() < m.w as f32 && dock.bottom() < m.h as f32);
        assert!(s.on_band(&st, dock.cx() / s.scale, dock.cy() / s.scale));
        assert!(!s.on_band(&st, 1., dock.cy() / s.scale));
        assert!(s.region.iter().all(|r| r.3 < m.h / 2 || r.0 > 0 && r.2 < m.w));
        st.cfg.bar.classic_split = true;
        s.refresh(&st, motion, &Shown::default(), views::topic::ALL)?;
        assert!(s.on_band(&st, 1., 1.) && s.on_band(&st, 1., s.ctx.h - 1.));
        assert!(!s.on_band(&st, 1., s.ctx.h / 2.));
        let requested = layout::reserved(&st, s.ctx, s.scale);
        let pixels = requested + 24;
        let room = layout::popover_room(&st, s.ctx);
        st.cfg.bar.reserve_space = false;
        st.kept.insert(m.id, layout::Measured { edge: Edge::Top, pixels, scale: s.scale });
        s.refresh(&st, motion, &Shown::default(), views::topic::VIEW)?;
        assert_eq!(s.band_place(&st, Edge::Top).h, pixels as f32);
        assert_eq!(s.band_place(&st, Edge::Bottom).h, requested as f32);
        assert_eq!(layout::reserved(&st, s.ctx, s.scale), requested);
        assert!((room - layout::popover_room(&st, s.ctx) - 24. / s.scale).abs() < 1.);
        let y = (pixels - 1) as f32 / s.scale;
        assert!(s.on_band(&st, 1., y) && !s.on_band(&st, 1., s.ctx.h - y));
        assert!(s.region.iter().all(|r| r.3 < m.h / 2 || r.1 > m.h / 2));
        for (i, y) in [(Island::Status, 0.), (Island::Apps, s.ctx.h - 1.)] {
            let x = s.island(i).unwrap().cx();
            assert_eq!(s.hit(&st, x, y).map(|p| p.0), Some(Slot::Bar(i)));
            assert!(s.hit(&st, x, s.ctx.h / 2.).is_none());
        }
        s.keep_off(&st, true);
        s.step_aside(&st, motion, Side::Gone, None);
        assert!(s.region.is_empty());
        s.vanish(true);
        s.vanish(false);
        assert!(s.keep_off(&st, false));
        assert_eq!(s.side, Side::Gone);
        assert!(s.region.iter().any(|r| r.1 == 0 && r.3 == s.strip()));
        assert!(s.region.iter().any(|r| r.1 == m.h - s.strip() && r.3 == m.h));
        assert!(!s.keep_off(&st, false));
        Ok(())
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn fullscreen_edge_leaves_player_controls_clickable_until_revealed() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.cfg.bar.fullscreen_edge = true;
        st.bars = vec![1];
        st.monitor = 1;
        win::register()?;
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1366, h: 768, scale: 1., primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        let motion = Motion::default();
        s.refresh(&st, motion, &Shown::default(), views::topic::ALL)?;
        assert!(s.region.is_empty());
        let side = |revealed| Side::of(Scene { away: true, revealed, ..Default::default() });
        s.step_aside(&st, motion, side(true), Some(640.));
        assert_eq!(s.side, Side::Here);
        assert!(!s.region.is_empty());
        s.step_aside(&st, motion, side(false), None);
        assert_eq!(s.side, Side::Gone);
        assert!(s.region.is_empty());
        Ok(())
    }

    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn settings_stay_interactive_behind_previews_and_move_to_a_scaled_screen() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        // Hidden windows: neither takes input nor reserves space on the actual desktop.
        let left = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1366, h: 768, scale: 1., primary: true };
        let right = Monitor { id: 2, x: left.x + left.w, w: 1440, h: 900, scale: 1.5, primary: false, ..left.clone() };
        let mut a = Overlay::new(&easel.gfx, &st, &left, true, true)?;
        let mut b = Overlay::new(&easel.gfx, &st, &right, true, true)?;
        st.bars = vec![1, 2];
        st.monitor = 1;
        st.settings_scroll = Some(136.);
        let settings = Panel { what: What::Settings(Page::Bar), monitor: 1, from: Rect::default() };
        let mut shown = Shown { panel: Some(settings.clone()), ..Default::default() };
        let draw = |s: &mut Overlay, st: &State, shown: &Shown| s.refresh(st, Motion::default(), shown, views::topic::ALL);
        draw(&mut a, &st, &shown)?;
        let offset = |s: &Overlay| s.surface(Slot::Settings).unwrap().page.body_scroll();
        assert_eq!(offset(&a), 136.);
        st.settings_scroll = None;
        shown.park_settings();
        shown.panel = Some(Panel { what: What::Windows("Notes".into()), monitor: 1, from: rect(620., 720., 32., 32.) });
        draw(&mut a, &st, &shown)?;
        let preview = a.surface(Slot::Pop).unwrap().rect;
        let page = a.surface(Slot::Settings).unwrap().rect;
        assert!(page.contains(preview.cx(), preview.cy()));
        assert_eq!(a.hit(&st, preview.cx(), preview.cy()).unwrap().0, Slot::Pop);
        assert_eq!(a.hit(&st, page.cx(), page.y + 10.).unwrap().0, Slot::Settings);
        assert_eq!(offset(&a), 136.);
        shown.panel = None;
        assert_eq!(shown.restore_settings(), Some(1));
        st.settings_scroll = Some(offset(&a));
        st.monitor = 2;
        shown.panel = Some(Panel { monitor: 2, ..settings });
        draw(&mut a, &st, &shown)?;
        draw(&mut b, &st, &shown)?;
        assert!(a.surface(Slot::Settings).is_none());
        assert_eq!(offset(&b), 136.);
        let r = b.surface(Slot::Settings).unwrap().rect;
        assert!(r.right() <= b.ctx.w && r.bottom() <= b.ctx.h);
        Ok(())
    }

    #[test]
    fn app_volume_floats_on_the_pointed_screen_and_clears_the_preview() {
        let now = Instant::now();
        let from = rect(500., 730., 36., 32.);
        let mut v = AppLevel { exe: "browser".into(), monitor: 2, from, level: None, until: now + Duration::from_secs(1) };
        assert!(v.tip(2, now, None).is_none());
        v.level = Some(0.4);
        assert!(v.tip(1, now, None).is_none());
        assert!(v.tip(2, v.until, None).is_none());
        let tip = v.tip(2, now, None).unwrap();
        assert_eq!(tip.from, from);
        assert!(matches!(tip.what, What::Tip(t) if t.contains("40%")));
        let preview = rect(380., 530., 360., 184.);
        let above = v.tip(2, now, Some(preview)).unwrap().from;
        assert_eq!((above.cx(), above.y, above.bottom()), (from.cx(), preview.y, preview.bottom()));
    }
    #[test]
    fn an_icon_has_a_place_on_the_desktop() {
        let icon = rect(300.0, 20.0, 24.0, 24.0);
        assert_eq!(pixels(icon, 1.25, (-1920, 120)), Some([-1545, 145, -1515, 175]));
        assert_eq!(pixels(icon, 1.5, (0, -1080)), Some([450, -1050, 486, -1014]));
        assert_eq!(pixels(icon, 1.0, (32700, 0)), None, "never at the other end of the desktop");
    }
    #[test]
    fn a_lost_strip_is_asked_for_a_few_times_only() {
        let mut tries = 0;
        assert!(!ask_again(&mut tries, false));
        let asked = (0..600).filter(|_| ask_again(&mut tries, true)).count();
        assert_eq!(asked, STRIP_TRIES as usize);
        // It is back, so the next loss is a new one.
        assert!(!ask_again(&mut tries, false));
        assert!(ask_again(&mut tries, true));
    }
    #[test]
    fn the_buttons_of_a_window_follow_the_scaling_of_its_screen() {
        assert_eq!([1.0, 1.25, 1.5, 2.0].map(|k| buttons(k, 3840)), [138, 173, 207, 276]);
        assert_eq!(buttons(2.0, 200), 200);
    }
    #[test]
    fn refreshes_do_not_starve_pending_window_previews() {
        let t0 = Instant::now();
        let delay = Duration::from_millis(180);
        let a = [(1, rect(10.0, 20.0, 160.0, 90.0))];
        let b = [(2, rect(10.0, 20.0, 160.0, 90.0))];

        assert_eq!(plan_thumbs(&a, false, None, &[], t0, delay), ThumbPlan::Wait(t0 + delay));
        // Another refresh arrives before the reveal deadline: keep the original deadline.
        assert_eq!(plan_thumbs(&a, false, Some(t0 + delay), &a, t0 + Duration::from_millis(80), delay), ThumbPlan::Keep);
        // Paging on stationary glass need not wait for another opening animation. DWM retries still do.
        assert_eq!(plan_thumbs(&b, false, Some(t0 + delay), &a, t0, Duration::ZERO), ThumbPlan::Now);
        assert_eq!(plan_thumbs(&a, false, Some(t0 + delay), &a, t0, Duration::ZERO), ThumbPlan::Keep);
        // Once shown on a healthy device, no extra timer is armed.
        assert_eq!(plan_thumbs(&a, true, None, &[], t0 + delay, delay), ThumbPlan::Shown);
        // Switching to another app reschedules for the new target.
        assert_eq!(plan_thumbs(&b, false, Some(t0 + delay), &a, t0 + Duration::from_millis(100), delay), ThumbPlan::Wait(t0 + Duration::from_millis(100) + delay));
        // If the preview device is lost (`shown == false`), a refresh schedules recovery immediately.
        assert_eq!(plan_thumbs(&a, false, None, &[], t0 + Duration::from_secs(5), delay), ThumbPlan::Wait(t0 + Duration::from_secs(5) + delay));
        assert_eq!(plan_thumbs(&[], false, Some(t0 + delay), &a, t0, delay), ThumbPlan::Clear);
    }
    #[test]
    fn quick_origin_follows_pill_without_moving_start_or_weather() {
        let mut st = crate::ui::tests::state();
        st.cfg.quick.at_pill = true;
        st.cfg.search.start_at = StartAt::Apps;
        for page in [Quick::Main, Quick::Sound, Quick::Wifi, Quick::Tray] {
            assert_eq!(grows_from(&st, &What::Quick(page), 1), Some(Island::Pill));
        }
        assert_eq!(grows_from(&st, &What::Weather, 1), Some(Island::Status));
        assert_eq!(grows_from(&st, &What::Start, 1), Some(Island::Apps));
        st.cfg.bar.split = true;
        assert_eq!(grows_from(&st, &What::Quick(Quick::Main), 1), None);
        assert_eq!(quick_origin(&st, 1, &What::Quick(Quick::Main)), Island::Pill);
        st.cfg.bar.split = false;
        st.cfg.bar.put(Island::Pill, None);
        assert_eq!(quick_origin(&st, 1, &What::Quick(Quick::Main)), Island::Status);
    }
    #[test]
    fn tray_overflow_uses_the_pill_for_both_floating_and_expanding_panels() {
        let mut st = crate::ui::tests::state();
        let pill = rect(620., 8., 80., 40.);
        let tray = rect(1160., 700., 80., 40.);
        let places = [(Island::Pill, pill), (Island::Tray, tray)];
        let panel = Panel { monitor: 1, what: What::Widget(Island::Tray), from: tray };
        st.cfg.bar.tray_arrow = true;
        for (enabled, owner, r) in [(false, Island::Tray, tray), (true, Island::Pill, pill)] {
            st.cfg.quick.at_pill = enabled;
            st.cfg.bar.floating_panels = false;
            assert_eq!(grows_from(&st, &panel.what, 1), Some(owner));
            st.cfg.bar.floating_panels = true;
            assert_eq!(grows_from(&st, &panel.what, 1), None);
            assert_eq!(panel_anchor(&st, 1, &panel, &places), r);
        }
        st.cfg.bar.put(Island::Pill, None);
        assert_eq!(panel_anchor(&st, 1, &panel, &places), tray);
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn tray_overflow_at_pill_keeps_keyboard_and_pointer_targets_together() -> Result<()> {
        use crate::ui::tests::{state, Easel};
        use smooth_core::config::{AtRest, PillPlace};
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        st.bars = vec![1];
        st.monitor = 1;
        st.cfg.quick.at_pill = true;
        st.cfg.bar.tray_arrow = true;
        st.cfg.bar.edge = Edge::Bottom;
        st.cfg.pill.at_rest = AtRest::Greeting;
        let mut icon = smooth_platform::tray::Icon::default();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray = vec![icon; 4];
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1920, h: 1200, scale: 1.5, primary: true };
        let motion = Motion { reduced: true, ..Default::default() };
        for (position, floating, split) in [(PillPlace::Bar, false, false), (PillPlace::Top, true, false), (PillPlace::Bar, false, true)] {
            st.cfg.pill.position = position;
            st.cfg.bar.floating_panels = floating;
            st.cfg.bar.split = split;
            let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
            s.side = Side::Here;
            s.keep_off(&st, false);
            s.refresh(&st, motion, &Shown::default(), views::topic::ALL)?;
            let from = s.island(Island::Pill).unwrap();
            let panel = Some(Panel { what: What::Widget(Island::Tray), monitor: 1, from });
            let shown = Shown { panel, ..Default::default() };
            s.refresh(&st, motion, &shown, views::topic::ALL)?;
            let slot = if floating || split { Slot::Pop } else { Slot::Bar(Island::Pill) };
            let tray = s.surface(slot).unwrap();
            assert_eq!(tray.what, What::Widget(Island::Tray));
            if slot == Slot::Pop {
                assert!((tray.rect.cx() - from.cx()).abs() <= 1.);
                assert!(tray.rect.y >= from.bottom());
            }
            let p = tray.page.order().into_iter().find(|&p| matches!(tray.page.spot(p).unwrap().act, Act::Tray(_))).unwrap();
            let r = s.spot(slot, p).unwrap().1;
            assert_eq!(s.hit(&st, r.cx(), r.cy()), Some((slot, Some(p))));
            let targets: Vec<_> = s.tray_places(&st, true).collect();
            assert_eq!(targets.len(), 4);
            let bounds = targets[0].1;
            assert_eq!(bounds, s.on_desktop((r.cx(), r.cy()), r).2);
            assert!(bounds.left < 0);
            assert_eq!((bounds.right - bounds.left, bounds.bottom - bounds.top), (57, 57));
            let before = tray.rect;
            st.tray_drag = Some(TrayDrag { key: "chat".into(), pinned: false, overflow: true, to: TrayDrop::Keep });
            s.refresh(&st, motion, &shown, views::topic::TRAY)?;
            let tray = s.surface(slot).unwrap();
            assert_eq!(tray.rect, before);
            let hide = tray.page.out.spots.iter().find(|p| matches!(p.act, Act::TrayHideTarget)).unwrap().r;
            let target = (before.x + hide.cx(), before.y + hide.cy());
            assert_eq!(s.tray_drop(&st, target, "chat", false), TrayDrop::Hide);
            assert_ne!(s.tray_drop(&st, (r.cx(), r.cy()), "chat", false), TrayDrop::Hide);
            st.tray_drag = None;
        }
        Ok(())
    }
    #[test]
    fn floating_panels_leave_their_islands_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for floating in [false, true, false] {
            st.cfg.bar.floating_panels = floating;
            for what in [What::Start, What::Home, What::Player, What::Clips, What::Code, What::Shot, What::Update] {
                assert_eq!(grows_from(&st, &what, 0), (!floating).then_some(Island::Pill));
            }
            for what in [What::Quick(Quick::Main), What::Weather] {
                assert_eq!(grows_from(&st, &what, 0), (!floating).then_some(Island::Status));
            }
            for i in [Island::Memory, Island::Cpu, Island::Gpu, Island::Disk, Island::Network, Island::Ai, Island::Github, Island::ScreenTime, Island::Wallpaper] {
                assert_eq!(grows_from(&st, &What::Widget(i), 0), (!floating).then_some(i), "{i:?}");
            }
            assert_eq!(grows_from(&st, &What::Widget(Island::Apps), 0), None);
            assert_eq!(grows_from(&st, &What::Windows("app".into()), 0), None);
        }
    }
    #[test]
    #[ignore = "needs the Windows desktop compositor"]
    fn centred_start_keeps_the_search_field_still_during_resize() -> Result<()> {
        use crate::state::Field;
        use crate::ui::tests::{state, Easel};
        use smooth_core::edit::TextBox;
        let (mut st, easel) = (state(), Easel::new());
        win::register()?;
        (st.main, st.monitor, st.bars) = (1, 1, vec![1]);
        st.cfg.bar.edge = Edge::Bottom;
        st.cfg.bar.floating_panels = true;
        st.cfg.search.start_at = StartAt::Middle;
        st.taskbar_pins = (0..20).map(|i| i.to_string()).collect();
        let m = Monitor { id: 1, name: String::new(), x: -28000, y: 0, w: 1920, h: 1200, scale: 1.5, primary: true };
        let mut s = Overlay::new(&easel.gfx, &st, &m, true, true)?;
        s.side = Side::Here;
        let motion = Motion::default();
        let refresh = |s: &mut Overlay, st: &State, what| {
            let panel = Some(Panel { what, monitor: 1, from: rect(20., 740., 36., 40.) });
            s.refresh(st, motion, &Shown { panel, ..Default::default() }, views::topic::ALL)
        };
        refresh(&mut s, &st, What::Start)?;
        let start = s.surface(Slot::Pop).unwrap();
        assert_eq!(start.glass.anchor(), (0.5, 0.0));
        let original = start.glass.target().rect;
        let centre = start.glass.root.CenterPoint()?;
        assert!((centre.X - original.cx()).abs() <= 1. && (centre.Y - original.y).abs() <= 1.);
        st.drafts.insert(Field::Search, TextBox::new("notes"));
        refresh(&mut s, &st, What::Start)?;
        let glass = &s.surface(Slot::Pop).unwrap().glass;
        assert_ne!(glass.target().rect.h, original.h);
        for ms in [0, 16, 48, 100, 250, 500] {
            let r = glass.shape(Instant::now() + Duration::from_millis(ms)).rect;
            assert!((r.y - original.y).abs() <= 1. && (r.cx() - original.cx()).abs() <= 1., "{r:?}");
        }
        refresh(&mut s, &st, What::Home)?;
        assert_eq!(s.surface(Slot::Pop).unwrap().glass.anchor(), (0.5, 1.0));
        refresh(&mut s, &st, What::Start)?;
        assert_eq!(s.surface(Slot::Pop).unwrap().glass.anchor(), (0.5, 0.0));
        st.cfg.search.start_at = StartAt::Button;
        refresh(&mut s, &st, What::Start)?;
        assert_eq!(s.surface(Slot::Pop).unwrap().glass.anchor(), (0.5, 1.0));
        st.cfg.search.start_at = StartAt::Bottom;
        st.cfg.bar.edge = Edge::Top;
        st.drafts.clear();
        refresh(&mut s, &st, What::Start)?;
        let before = s.surface(Slot::Pop).unwrap().glass.target().rect;
        // Glass targets are physical pixels, including the scaled bottom inset.
        assert!((before.cx() - m.w as f32 / 2.).abs() <= 1., "{before:?}");
        assert!((before.bottom() - (m.h as f32 - 12. * m.scale)).abs() <= 1., "{before:?}");
        st.drafts.insert(Field::Search, TextBox::new("notes"));
        refresh(&mut s, &st, What::Start)?;
        let glass = &s.surface(Slot::Pop).unwrap().glass;
        assert_eq!(glass.anchor(), (0.5, 1.));
        let after = glass.target().rect;
        assert_ne!(before.h, after.h);
        assert!((before.bottom() - after.bottom()).abs() <= 1. && (before.cx() - after.cx()).abs() <= 1.);
        Ok(())
    }
    #[test]
    fn start_opens_where_it_is_told_to() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for floating in [false, true] {
            st.cfg.bar.floating_panels = floating;
            for at in [StartAt::Pill, StartAt::Middle, StartAt::Button, StartAt::Apps, StartAt::Dock, StartAt::Bottom] {
                st.cfg.search.start_at = at;
                let owner = match (floating, at) {
                    (false, StartAt::Apps) => Some(Island::Apps),
                    (false, StartAt::Pill) => Some(Island::Pill),
                    _ => None,
                };
                assert_eq!(grows_from(&st, &What::Start, 0), owner);
                assert_eq!(floats(&st, &What::Start), owner.is_none());
                assert_eq!(floats(&st, &What::Home), floating, "the others do not care");
            }
        }
    }
    #[test]
    fn the_bar_leaves_only_when_nobody_needs_it() {
        let away = Scene { away: true, ..Default::default() };
        assert_eq!(Side::of(Scene { news: true, middle: true, ..Default::default() }), Side::Here);
        assert_eq!(Side::of(away), Side::Gone);
        assert_eq!(Side::of(Scene { revealed: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { used: true, news: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { news: true, middle: true, ..away }), Side::Pill);
        assert_eq!(Side::of(Scene { middle: true, ..away }), Side::Panel);
        assert!(Side::Pill.shows(Island::Pill) && !Side::Pill.shows(Island::Apps));
        let clock = Scene { clock: true, ..away };
        assert_eq!(Side::of(clock), Side::Clock);
        assert!(Side::Clock.shows(Island::Clock) && !Side::Clock.shows(Island::Status));
        assert_eq!(Side::of(Scene { news: true, ..clock }), Side::Pill);
        assert_eq!(Side::of(Scene { revealed: true, ..clock }), Side::Here);
        let mut st = crate::ui::tests::state();
        let bar = &mut st.cfg.bar;
        bar.toggle_keep(Island::Apps);
        bar.toggle_keep(Island::Status);
        let scene = Scene { kept: Side::kept(&st, 1), ..away };
        let side = Side::of(scene);
        assert!(side.shows(Island::Apps) && side.shows(Island::Status) && !side.shows(Island::Pill));
        st.cfg.bar.kept_opacity = 35;
        assert_eq!(side.kept_background(&st, 1, Island::Apps), 0.35);
        assert_eq!(Side::Clock.kept_background(&st, 1, Island::Clock), 0.35);
        assert_eq!(Side::Here.kept_background(&st, 1, Island::Apps), 1.);
        assert_eq!(Side::Pill.kept_background(&st, 1, Island::Pill), 1.);
        st.cfg.bar.kept_opacity = 0;
        assert_eq!(side.kept_background(&st, 1, Island::Status), 0.);
        assert!(Side::of(Scene { news: true, ..scene }).shows(Island::Pill));
        assert_eq!(Side::of(Scene { used: true, ..scene }), Side::Here);
        st.cfg.bar.split = true;
        assert_eq!(Side::kept(&st, 1), 0);
    }
}
