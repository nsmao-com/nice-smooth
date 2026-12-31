//! Where pictures come from. A key is an app id, a path, or one of these prefixes.
use smooth_platform::image::Pixels;
use smooth_platform::{apps, image, wins};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// A failed icon is cached like a pending load. Only invalidate that negative
/// entry at the deadline: painting decides whether the icon is still wanted.
#[derive(Default)]
pub struct Missing(std::collections::HashMap<String, (usize, Option<Instant>)>);

impl Missing {
    pub fn result(&mut self, key: &str, retry: bool, now: Instant) {
        if !retry {
            self.0.remove(key);
            return;
        }
        let (attempt, due) = self.0.entry(key.to_owned()).or_default();
        if due.is_none() {
            *due = [2, 8, 30, 120].get(*attempt).map(|&s| now + Duration::from_secs(s));
        }
    }

    pub fn next(&self) -> Option<Instant> {
        self.0.values().filter_map(|&(_, due)| due).min()
    }

    pub fn retain(&mut self, wanted: impl Fn(&str) -> bool) {
        self.0.retain(|key, _| wanted(key));
    }

    pub fn due(&mut self, now: Instant, mut invalidate: impl FnMut(&str)) {
        for (key, (attempt, due)) in &mut self.0 {
            if due.is_some_and(|t| t <= now) {
                *due = None;
                *attempt += 1;
                invalidate(key);
            }
        }
    }
}

#[test]
fn missing_icons_stop_after_success_removal_or_four_retries() {
    let mut m = Missing::default();
    let mut now = Instant::now();
    for key in ["loading", "closed", "gone"] {
        m.result(key, true, now);
    }
    m.result("loading", false, now);
    m.retain(|key| key != "closed");
    for delay in [2, 8, 30, 120] {
        let next = now + Duration::from_secs(delay);
        assert_eq!(m.next(), Some(next));
        m.due(next - Duration::from_millis(1), |_| panic!("early"));
        let mut expired = vec![];
        m.due(next, |key| expired.push(key.to_owned()));
        assert_eq!(expired, ["gone"]);
        assert_eq!(m.next(), None);
        now = next;
        m.result("gone", true, now);
    }
    assert_eq!(m.next(), None);
    m.result("gone", false, now);
    m.result("gone", true, now);
    assert_eq!(m.next(), Some(now + Duration::from_secs(2)));
}

/// Pixels of an app icon; depends on how fine the screens are.
pub static SIZE: AtomicI32 = AtomicI32::new(64);

/// Are they seen on a light ground? Some apps have another picture for it.
pub static LIGHT: AtomicBool = AtomicBool::new(false);

/// Do full squares get round corners?
pub static ROUND: AtomicBool = AtomicBool::new(false);

/// Pictures that came with notifications.
pub const FACE: &str = "face:";

/// Pictures to look at closely: only a few of them are kept.
pub const BIG: &str = "big:";

/// A single host (e.g. mmc.exe) can have several different console icons.
/// Never replace the cached picture of the process with that of one window.
pub fn window_key(w: &wins::Win, id: &str) -> String {
    format!("window:{}:{}:{id}", w.pid, w.hwnd)
}

pub fn window_source(key: &str) -> Option<(u32, isize, &str)> {
    let (pid, tail) = key.strip_prefix("window:")?.split_once(':')?;
    let (hwnd, id) = tail.split_once(':')?;
    Some((pid.parse().ok()?, hwnd.parse().ok()?, id))
}

fn preferred_icon(app: Option<Pixels>, own: Option<Pixels>) -> Option<Pixels> {
    let Some(own) = own.filter(|p| p.bgra.as_chunks::<4>().0.iter().any(|c| c[3] > 12)) else { return app };
    match app {
        Some(app) if !app.different_icon(&own) && app.w.min(app.h) >= own.w.min(own.h) => Some(app),
        _ => Some(own),
    }
}

/// A queued read may start after the window has closed. Never ask a new
/// occupant of the same handle for the old application's fallback picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub hwnd: isize,
    pub pid: u32,
}

impl From<&wins::Win> for Window {
    fn from(w: &wins::Win) -> Self {
        Self { hwnd: w.hwnd, pid: w.pid }
    }
}

impl Window {
    fn read(self) -> Option<Pixels> {
        let current = || self.pid != 0 && wins::foreground_app_pid(self.hwnd) == self.pid;
        if !current() {
            return None;
        }
        wins::icon(self.hwnd).filter(|_| current())
    }
}

/// Slow; runs on a worker thread. `window` is one of the app's, if it has any.
pub fn load(key: &str, window: Option<Window>) -> Option<Pixels> {
    if let Some(resource) = key.strip_prefix("jump-icon:") {
        let (index, path) = resource.split_once(':')?;
        return apps::jump_icon(path, index.parse().ok()?, SIZE.load(Relaxed));
    }
    if let Some(p) = key.strip_prefix("preview:") {
        return apps::preview(p, 256);
    }
    if let Some(p) = key.strip_prefix(BIG) {
        return image::load(p, crate::jobs::BIG).ok().or_else(|| apps::preview(p, 256));
    }
    if let Some(p) = key.strip_prefix("wall:") {
        return image::load(p, 280).ok();
    }
    if let Some(p) = key.strip_prefix(FACE) {
        return image::load(p, 128).ok();
    }
    if key.starts_with("tray:") || key.is_empty() {
        return None;
    }
    let round = |p| if ROUND.load(Relaxed) { image::round_off(p) } else { p };
    if let Some((pid, hwnd, id)) = window_source(key) {
        if window != Some(Window { hwnd, pid }) || pid == 0 {
            return None;
        }
        let own = window.and_then(Window::read);
        let app = || apps::icon(id, SIZE.load(Relaxed), LIGHT.load(Relaxed)).or_else(|| apps::sender_icon(id));
        // No icon resource: Windows would just give a generic document.
        if own.is_some() && id.contains(":\\") && !apps::has_icon(id) {
            return preferred_icon(None, own).map(round);
        }
        return preferred_icon(app(), own).map(round);
    }
    let ext = std::path::Path::new(key).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // An icon chosen by the user.
    if key.contains(":\\") && ["png", "jpg", "jpeg", "ico", "webp", "bmp"].contains(&ext.as_str()) {
        return image::load(key, SIZE.load(Relaxed).max(96) as u32).ok().map(round);
    }
    // Without an icon in the program Windows would only give a blank one.
    let own = window.filter(|_| matches!(ext.as_str(), "exe" | "lnk") && !apps::has_icon(key)).and_then(Window::read);
    let app = || apps::icon(key, SIZE.load(Relaxed), LIGHT.load(Relaxed));
    own.or_else(app).or_else(|| apps::sender_icon(key)).or_else(|| window.and_then(Window::read)).map(round)
}

#[test]
fn a_hosted_window_can_override_a_sharper_program_icon() {
    let solid = |n: u32, color: [u8; 4]| Pixels { w: n, h: n, bgra: color.repeat((n * n) as usize) };
    let host = solid(64, [0, 0, 255, 255]);
    let console = solid(16, [255, 0, 0, 255]);
    let choose = |own| preferred_icon(Some(host.clone()), own).unwrap();
    assert_eq!(choose(Some(console.clone())), console);
    assert_eq!(choose(Some(solid(16, [0, 0, 248, 255]))), host);
    assert_eq!(choose(Some(solid(32, [0; 4]))), host);
    assert_eq!(choose(None), host);
}
