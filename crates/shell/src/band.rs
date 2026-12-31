//! A decorative layer below the islands. Only reduced colours leave the sampling worker.
use crate::jobs::{Link, Msg};
use crate::{layout, state::State, ui::Ctx, views::bar};
use smooth_compose::{Bitmap, Painter};
use smooth_core::color::{rgb, Color};
use smooth_core::config::{BackingStyle, Edge, Island};
use smooth_core::{rect, Rect};
use smooth_platform::{image, util, wins};
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Tones {
    middle: Option<Color>,
    stops: Vec<(f32, Color)>,
}

fn similar(a: Color, b: Color) -> bool {
    (a.r - b.r).abs().max((a.g - b.g).abs()).max((a.b - b.b).abs()) <= 18. / 255.
}

impl Tones {
    fn read(image: &image::Pixels) -> Self {
        let w = image.w as usize;
        if w == 0 || image.h != image::EDGE_ROWS as u32 || image.bgra.len() != 4 * w * image::EDGE_ROWS as usize {
            return Self::default();
        }
        // Per-channel medians suppress text, borders and the occasional icon.
        let n = w.min(72);
        let mut sections = Vec::with_capacity(n);
        let mut values = Vec::new();
        for i in 0..n {
            let mut median = |channel: usize| {
                values.clear();
                for row in image.bgra.chunks_exact(w * 4) {
                    values.extend((i * w / n..(i + 1) * w / n).map(|x| row[4 * x + channel]));
                }
                let mid = values.len() / 2;
                *values.select_nth_unstable(mid).1 as u32
            };
            sections.push(rgb(median(2) << 16 | median(1) << 8 | median(0)));
        }
        let mut regions: Vec<(usize, usize, Color)> = Vec::new();
        let mut start = 0;
        while start < n {
            let mut end = start + 1;
            let mut colour = sections[start];
            while end < n && similar(colour, sections[end]) {
                colour = colour.mix(sections[end], 1. / (end - start + 1) as f32);
                end += 1;
            }
            // An accent between two pieces of the same pane must not move the pane boundary.
            let count = regions.len();
            if count >= 2 && (start - regions[count - 1].0) * 9 < n && similar(regions[count - 2].2, colour) {
                regions.pop();
                regions[count - 2].1 = end;
            } else {
                regions.push((start, end, colour));
            }
            start = end;
        }
        regions.retain(|(start, end, _)| (end - start) * 9 >= n);
        sections.sort_by_cached_key(|c| c.luminance().to_bits());
        let middle = sections[n / 2];
        let mut stops = Vec::new();
        // Divide small gaps at the midpoint, with one section of soft transition.
        if let Some(first) = regions.first() {
            stops.push((0., first.2));
            for pair in regions.windows(2) {
                let boundary = (pair[0].1 + pair[1].0) as f32 * 0.5;
                stops.push(((boundary - 0.5) / n as f32, pair[0].2));
                stops.push(((boundary + 0.5) / n as f32, pair[1].2));
            }
            stops.push((1., regions.last().unwrap().2));
        }
        Self { middle: Some(middle), stops }
    }
}

#[derive(PartialEq)]
pub struct Request {
    strip: RECT,
    windows: Vec<(isize, RECT)>,
}

impl Request {
    pub fn new(m: &util::Monitor, edge: Edge, band: Rect, windows: impl Iterator<Item = isize>) -> Option<Self> {
        let offset = match edge {
            Edge::Bottom => band.y as i32 - image::EDGE_ROWS,
            Edge::Top => band.bottom() as i32,
        };
        if offset < 0 || offset + image::EDGE_ROWS > m.h || m.w <= 0 {
            return None;
        }
        let top = m.y + offset;
        let strip = RECT { left: m.x, top, right: m.x + m.w, bottom: top + image::EDGE_ROWS };
        let windows: Vec<_> =
            windows.filter_map(|id| Some((id, wins::visible_frame(id)?))).filter(|(_, r)| r.left < strip.right && r.right > strip.left && r.top < strip.bottom && r.bottom > strip.top).collect();
        (!windows.is_empty()).then_some(Self { strip, windows })
    }
}

struct Pending {
    key: Arc<Request>,
    due: Option<Instant>,
    second: bool,
}

pub struct Sample {
    id: isize,
    key: Weak<Request>,
    tones: Tones,
}

#[derive(Default)]
pub struct Sampler {
    screens: HashMap<isize, Pending>,
    busy: bool,
}

impl Sampler {
    pub fn update(&mut self, requests: Vec<(isize, Request)>, now: Instant) {
        self.screens.retain(|id, _| requests.iter().any(|(m, _)| m == id));
        for (id, key) in requests {
            if self.screens.get(&id).is_some_and(|p| *p.key == key) {
                continue;
            }
            self.screens.insert(id, Pending { key: Arc::new(key), due: Some(now + Duration::from_millis(320)), second: false });
        }
    }

    pub fn next(&self) -> Option<Instant> {
        if self.busy {
            return None;
        }
        self.screens.values().filter_map(|p| p.due).min()
    }

    pub fn start(&mut self, link: &Link) {
        if self.busy {
            return;
        }
        let now = Instant::now();
        let Some((&id, p)) = self.screens.iter_mut().filter(|(_, p)| p.due.is_some_and(|t| t <= now)).min_by_key(|(_, p)| p.due) else {
            return;
        };
        p.due = None;
        let key = Arc::downgrade(&p.key);
        let r = p.key.strip;
        let out = link.clone();
        self.busy = util::try_thread("bar-edge", move || {
            let tones = if key.strong_count() != 0 { image::edge_pixels(r.left, r.top, r.right - r.left).as_ref().map(Tones::read).unwrap_or_default() } else { Tones::default() };
            out.send(Msg::Band(Sample { id, key, tones }));
        });
        if !self.busy {
            // Handle a failed dispatch like an unavailable sample; do not leave old colours behind.
            self.busy = true;
            link.send(Msg::Band(Sample { id, key: Arc::downgrade(&p.key), tones: Tones::default() }));
        }
    }

    pub fn finish(&mut self, sample: Sample, now: Instant) -> Option<(isize, Tones)> {
        self.busy = false;
        let p = self.screens.get_mut(&sample.id)?;
        // Compare identities, not just coordinates: A -> B -> A also invalidates the first A.
        if !sample.key.ptr_eq(&Arc::downgrade(&p.key)) {
            return None;
        }
        if !p.second {
            p.second = true;
            p.due = Some(now + Duration::from_millis(300));
        }
        Some((sample.id, sample.tones))
    }
}

#[derive(PartialEq)]
pub struct Art {
    style: BackingStyle,
    edge: Edge,
    tray: Option<Rect>,
    tones: Tones,
    pub area: Rect,
}

impl Art {
    pub fn new(st: &State, ctx: Ctx, edge: Edge, places: &[(Island, Rect)], tones: &Tones) -> Self {
        let style = st.cfg.bar.effective_style();
        let h = layout::band(st, ctx.monitor, edge);
        let area = rect(0., if edge == Edge::Bottom { ctx.h - h } else { 0. }, ctx.w, h);
        let tray = (style == BackingStyle::Dock)
            .then(|| {
                let mut items = places.iter().filter(|(i, _)| *i != Island::Pill || !st.cfg.pill.detached()).map(|(_, r)| r);
                let first = items.next()?;
                let (left, right) = items.fold((first.x, first.right()), |(l, r), b| (l.min(b.x), r.max(b.right())));
                let pad = (left - 2.).min(ctx.w - 2. - right).clamp(0., 8.);
                let x = left - pad;
                let width = right - left + 2. * pad;
                let gap = layout::bar_gap(st, ctx.monitor, edge, true);
                let height = bar::pill_rest(st);
                let y = if edge == Edge::Bottom { h - gap - height } else { gap };
                let top = (y - 4.).max(0.5);
                Some(rect(x, top, width, (y + height + 4.).min(h - 0.5) - top))
            })
            .flatten();
        Self { style, edge, tray, tones: tones.clone(), area }
    }

    pub fn paint(&self, p: &mut Painter, r: Rect, st: &State, wall: Option<(&Bitmap, Rect)>) {
        if st.solid_glass() {
            p.fill(r, 0., st.pal.solid);
            return;
        }
        let base = self.tones.middle.unwrap_or(st.pal.solid);
        match self.style {
            BackingStyle::Original => {}
            BackingStyle::Match if self.tones.stops.is_empty() => p.fill(r, 0., base),
            BackingStyle::Match => p.fill_gradient(r, 0., &self.tones.stops, true),
            BackingStyle::Fade | BackingStyle::Dock => {
                let (near, far) = (base.alpha(0.88), base.alpha(0.0));
                let stops = if self.edge == Edge::Top { [(0.0, far), (1.0, near)] } else { [(0.0, near), (1.0, far)] };
                p.fill_gradient(r, 0., &stops, false);
                if let Some(tray) = self.tray {
                    let rect = tray.offset(r.x, r.y);
                    let radius = (rect.w.min(rect.h) * 0.5 - 0.5).max(0.0);
                    let (fill, stroke) = if st.pal.dark { (Color::BLACK.alpha(0.42), Color::WHITE.alpha(0.12)) } else { (Color::WHITE.alpha(0.62), Color::BLACK.alpha(0.10)) };
                    p.fill(rect, radius, fill);
                    p.stroke(rect, radius, 1. / p.scale, stroke);
                }
            }
            BackingStyle::Frost => {
                if let Some((bg, area)) = wall {
                    p.clip(r);
                    p.image(bg, area, 0., 1.);
                    p.unclip();
                }
                p.fill(r, 0., st.pal.solid.alpha(if st.pal.dark { 0.56 } else { 0.64 }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_medians_keep_sidebars_but_drop_text_and_narrow_accents() {
        let mut bgra = Vec::new();
        for y in 0..9 {
            for x in 0..72 {
                let b = if y == 2 || x == 20 {
                    80
                } else if x < 18 {
                    0
                } else {
                    255
                };
                bgra.extend([b, b, b, 0]);
            }
        }
        let mut px = image::Pixels { w: 72, h: 9, bgra };
        let tones = Tones::read(&px);
        assert_eq!(tones.middle, Some(Color::WHITE));
        assert_eq!(tones.stops.len(), 4);
        assert_eq!(tones.stops[1].1, Color::BLACK);
        assert_eq!(tones.stops[2].1, Color::WHITE);
        assert!((tones.stops[1].0 - 0.25).abs() < 0.01);
        px.bgra.clear();
        assert_eq!(Tones::read(&px), Tones::default());
    }

    #[test]
    fn coalesce_per_screen_and_discard_old_results_even_after_returning() {
        let mut s = Sampler::default();
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let request = |x| (1, Request { strip: RECT { left: x, ..Default::default() }, windows: vec![] });
        let sample = |s: &Sampler| Sample { id: 1, key: Arc::downgrade(&s.screens[&1].key), tones: Tones::default() };
        s.update(vec![request(0)], now);
        s.update(vec![request(0)], at(150));
        assert_eq!(s.next(), Some(at(320)));
        let old = sample(&s);
        s.update(vec![request(2)], at(330));
        s.update(vec![request(0)], at(400));
        assert!(s.finish(old, at(401)).is_none());
        assert_eq!(s.next(), Some(at(720)));
        s.finish(sample(&s), at(730)).unwrap();
        assert_eq!(s.next(), Some(at(1030)));
        let last = sample(&s);
        s.update(vec![], at(1040));
        assert!(s.finish(last, at(1050)).is_none());
        assert!(s.next().is_none());
    }
}
