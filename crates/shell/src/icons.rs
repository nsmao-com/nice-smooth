//! Where pictures come from. A key is an app id, a path, or one of these prefixes.
use smooth_platform::image::Pixels;
use smooth_platform::{apps, image, wins};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};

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

/// Slow; runs on a worker thread. `window` is one of the app's, if it has any.
pub fn load(key: &str, window: Option<isize>) -> Option<Pixels> {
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
        if window != Some(hwnd) || pid == 0 || smooth_platform::tray::window_pid(hwnd) != pid {
            return None;
        }
        let own = wins::icon(hwnd);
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
    let own = window.filter(|_| matches!(ext.as_str(), "exe" | "lnk") && !apps::has_icon(key)).and_then(wins::icon);
    let app = || apps::icon(key, SIZE.load(Relaxed), LIGHT.load(Relaxed));
    own.or_else(app).or_else(|| apps::sender_icon(key)).or_else(|| window.and_then(wins::icon)).map(round)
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
