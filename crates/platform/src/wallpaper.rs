//! The desktop picture: which it is, what it looks like, and changing it.
use crate::image::{self, Pixels};
use crate::util::{take, thread};
use crate::Post;
use windows::core::*;
use windows::Win32::Foundation::{RECT, WAIT_OBJECT_0};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::*;

fn desktop() -> Result<IDesktopWallpaper> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
}

/// The screen at a point of the desktop, by the name this interface has for it.
fn monitor(d: &IDesktopWallpaper, x: i32, y: i32) -> Option<HSTRING> {
    unsafe {
        let all: Vec<HSTRING> = (0..d.GetMonitorDevicePathCount().ok()?).filter_map(|i| Some(HSTRING::from(take(d.GetMonitorDevicePathAt(i).ok()?)))).collect();
        let rects: Vec<RECT> = all.iter().map(|m| d.GetMonitorRECT(m).unwrap_or_default()).collect();
        rects.iter().position(|r| holds(r, x, y)).map(|i| all[i].clone())
    }
}
fn holds(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// The picture shown at a point of the desktop, or a plain colour if there is none.
pub enum Picture {
    File(String),
    Colour(u8, u8, u8),
}
pub fn current(x: i32, y: i32) -> Picture {
    let read = || -> Result<Picture> {
        unsafe {
            let d = desktop()?;
            let mut path = monitor(&d, x, y).and_then(|m| d.GetWallpaper(&m).ok()).map(take).unwrap_or_default();
            if path.is_empty() {
                path = d.GetWallpaper(PCWSTR::null()).map(take).unwrap_or_default();
            }
            if !path.is_empty() && std::path::Path::new(&path).is_file() {
                return Ok(Picture::File(path));
            }
            // Live wallpapers leave a copy of a frame here, and so does Windows itself.
            if let Some(a) = std::env::var_os("APPDATA") {
                let p = std::path::Path::new(&a).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
                if !path.is_empty() && p.is_file() {
                    return Ok(Picture::File(p.to_string_lossy().into_owned()));
                }
            }
            let c = d.GetBackgroundColor()?.0;
            Ok(Picture::Colour(c as u8, (c >> 8) as u8, (c >> 16) as u8))
        }
    };
    read().unwrap_or(Picture::Colour(20, 22, 30))
}

/// The desktop at `w`×`h`, cropped the way Windows fills the screen.
pub fn pixels(p: &Picture, w: u32, h: u32) -> Pixels {
    let plain = |r: u8, g: u8, b: u8| Pixels { w, h, bgra: [b, g, r, 255].repeat((w * h) as usize) };
    match p {
        Picture::Colour(r, g, b) => plain(*r, *g, *b),
        Picture::File(f) => match image::load(f, w.max(h) * 2) {
            Ok(i) => crop(&i, w, h),
            Err(_) => plain(20, 22, 30),
        },
    }
}
fn crop(i: &Pixels, w: u32, h: u32) -> Pixels {
    let k = (w as f32 / i.w as f32).max(h as f32 / i.h as f32);
    let (sw, sh) = ((w as f32 / k) as u32, (h as f32 / k) as u32);
    let (x, y) = ((i.w - sw.min(i.w)) / 2, (i.h - sh.min(i.h)) / 2);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for r in 0..h {
        let sy = (y + (r as f32 / k) as u32).min(i.h - 1);
        for c in 0..w {
            let sx = (x + (c as f32 / k) as u32).min(i.w - 1);
            let at = ((sy * i.w + sx) * 4) as usize;
            out.extend_from_slice(&i.bgra[at..at + 4]);
        }
    }
    Pixels { w, h, bgra: out }
}

/// Reports possible wallpaper changes. Slideshow changes are not broadcast reliably, but Windows writes
/// them to this registry key.
pub fn watch(post: Post<()>) {
    thread("desktop", move || unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!(r"Control Panel\Desktop"), None, KEY_NOTIFY, &mut k).is_err() {
            return;
        }
        let Ok(e) = CreateEventW(None, false, false, None) else { return };
        let arm = || RegNotifyChangeKeyValue(k, false, REG_NOTIFY_CHANGE_LAST_SET, Some(e), true).is_ok();
        if !arm() {
            return;
        }
        while WaitForSingleObject(e, INFINITE) == WAIT_OBJECT_0 {
            // One change is written in several steps, so wait for it to settle.
            loop {
                if !arm() {
                    return;
                }
                if WaitForSingleObject(e, 500) != WAIT_OBJECT_0 {
                    break;
                }
            }
            post(());
        }
    });
}

/// Resolve the device once at open time. Never pass Windows a null monitor:
/// a missing or disconnected screen must not change every desktop.
pub fn set(path: &str, device: &str) -> bool {
    !device.is_empty() && desktop().and_then(|d| unsafe { d.SetWallpaper(&HSTRING::from(device), &HSTRING::from(path)) }).is_ok()
}

#[derive(Default)]
pub struct Gallery {
    pub files: Vec<String>,
    pub current: String,
    pub device: String,
    pub unavailable: bool,
}

impl Gallery {
    const PAGE: usize = 9;

    pub fn pages(&self) -> usize {
        self.files.len().div_ceil(Self::PAGE)
    }

    pub fn visible(&self, page: usize) -> &[String] {
        self.files.chunks(Self::PAGE).nth(page).unwrap_or_default()
    }

    pub fn page_of(&self, file: &str) -> usize {
        self.files.iter().position(|p| p.eq_ignore_ascii_case(file)).unwrap_or(0) / Self::PAGE
    }
}

fn image_path(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "png", "bmp", "webp", "gif", "tif", "tiff", "jxl"].contains(&e.to_ascii_lowercase().as_str()))
}

fn pictures(dir: &std::path::Path) -> std::io::Result<Vec<String>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if image_path(&path) && entry.file_type().is_ok_and(|t| t.is_file()) {
            files.push(path.to_string_lossy().into_owned());
        }
    }
    files.sort();
    Ok(files)
}

/// Scan only the chosen directory. With no custom source retain the original
/// mix of neighbouring files, Pictures\Wallpapers and Windows backgrounds.
pub fn gallery(folder: &str, x: i32, y: i32) -> Gallery {
    use std::path::Path;
    let mut g = Gallery::default();
    if let Ok(d) = desktop() {
        if let Some(m) = monitor(&d, x, y) {
            g.device = m.to_string();
            g.current = unsafe { d.GetWallpaper(&m) }.map(take).unwrap_or_default();
        }
    }
    if !folder.is_empty() {
        match pictures(Path::new(folder)) {
            Ok(files) => g.files = files,
            Err(_) => g.unavailable = true,
        }
        return g;
    }
    let mut dirs = vec![];
    if !g.current.is_empty() {
        dirs.extend(Path::new(&g.current).parent().filter(|p| !p.ends_with("Themes")).map(Path::to_path_buf));
    }
    if let Some(h) = std::env::var_os("USERPROFILE") {
        dirs.push(Path::new(&h).join(r"Pictures\Wallpapers"));
    }
    if let Some(w) = std::env::var_os("WINDIR") {
        let web = Path::new(&w).join(r"Web\Wallpaper");
        dirs.extend(std::fs::read_dir(web).into_iter().flatten().flatten().map(|d| d.path()));
    }
    let mut seen = std::collections::HashSet::new();
    for dir in dirs {
        if seen.insert(dir.as_os_str().to_ascii_lowercase()) {
            g.files.extend(pictures(&dir).unwrap_or_default());
        }
    }
    g
}

pub fn choices(max: usize) -> Vec<String> {
    let mut files = gallery("", 0, 0).files;
    files.truncate(max);
    files
}

/// A failed or cancelled import never replaces an existing image.
pub fn import(folder: &str, file: &str) -> std::io::Result<String> {
    use std::fs::File;
    use std::io::{Error, ErrorKind};
    use std::path::Path;
    let (dir, src) = (Path::new(folder), Path::new(file));
    if !dir.is_absolute() || !image_path(src) || !src.is_file() || image::load(file, 32).is_err() {
        return Err(ErrorKind::InvalidInput.into());
    }
    let (Some(stem), Some(ext)) = (src.file_stem(), src.extension()) else { return Err(ErrorKind::InvalidInput.into()) };
    let mut input = File::open(src)?;
    for n in 1..=9999 {
        let mut name = stem.to_owned();
        if n > 1 {
            name.push(format!(" ({n})"));
        }
        name.push(".");
        name.push(ext);
        let path = dir.join(name);
        let mut output = match File::create_new(&path) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            result => result?,
        };
        if let Err(e) = std::io::copy(&mut input, &mut output).and_then(|_| output.sync_all()) {
            drop(output);
            let _ = std::fs::remove_file(&path);
            return Err(e);
        }
        return Ok(path.to_string_lossy().into_owned());
    }
    Err(Error::from(ErrorKind::AlreadyExists))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn importing_twice_preserves_the_existing_picture() {
        use std::fs;
        let source = concat!(env!("CARGO_MANIFEST_DIR"), "/../../film/src/discord.png");
        let dir = std::env::temp_dir().join(format!("Smooth-gallery-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
        let first = import(dir.to_str().unwrap(), source).unwrap();
        let second = import(dir.to_str().unwrap(), source).unwrap();
        unsafe { CoUninitialize() };
        assert!(second.ends_with("discord (2).png"));
        assert_eq!(pictures(&dir).unwrap().len(), 2);
        assert_eq!(fs::read(&first).unwrap(), fs::read(source).unwrap());
        assert_eq!(fs::read(&second).unwrap(), fs::read(&first).unwrap());
        fs::remove_file(first).unwrap();
        fs::remove_file(second).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn gallery_keeps_the_last_page_and_rejects_non_images() {
        let g = Gallery { files: (0..100).map(|i| format!("photo{i}.PNG")).collect(), ..Gallery::default() };
        assert_eq!(g.pages(), 12);
        assert_eq!(g.page_of("Photo99.png"), 11);
        assert_eq!(g.visible(11), ["photo99.PNG"]);
        assert!(g.visible(12).is_empty());
        assert!(image_path(std::path::Path::new("x.TiFf")));
        assert!(!image_path(std::path::Path::new("x.jpg.exe")));
        assert!(!set("ignored", ""));
    }

    #[test]
    fn a_point_belongs_to_one_screen() {
        // A main screen above two others, as Windows numbers the desktop.
        let screens = [(0, 0, 2560, 1440), (-640, 1440, 1280, 2520), (1280, 1440, 3200, 2520)].map(|(left, top, right, bottom)| RECT { left, top, right, bottom });
        let at = |x, y| screens.iter().enumerate().filter(|(_, r)| holds(r, x, y)).map(|(n, _)| n).collect::<Vec<_>>();
        assert_eq!([at(1280, 720), at(320, 1980), at(2240, 1980)], [[0], [1], [2]]);
        assert_eq!((at(1279, 1440), at(1280, 1440)), (vec![1], vec![2]), "the edge between two screens");
        assert!(at(-700, 0).is_empty());
    }
}
