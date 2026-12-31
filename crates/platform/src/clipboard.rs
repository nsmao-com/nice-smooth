//! Reading and writing the clipboard. Anything a password manager marks as secret is ignored.
use crate::image::Pixels;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Clip {
    Text(String),
    Files(Vec<String>),
    Image(Pixels),
    /// A picture as a PNG file has it, with whatever is transparent in it.
    Png(Vec<u8>),
}

struct Open;
impl Open {
    fn new(owner: isize) -> Option<Open> {
        Open::within(owner, 8)
    }
    fn within(owner: isize, tries: u32) -> Option<Open> {
        // Another program may be holding it for a moment.
        for _ in 0..tries {
            if unsafe { OpenClipboard(Some(crate::util::hwnd(owner))) }.is_ok() {
                return Some(Open);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// The window that last put something in.
pub fn owner() -> isize {
    unsafe { GetClipboardOwner() }.map_or(0, crate::util::id)
}
pub fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}
/// The program that window belongs to, if it can be told.
pub fn owner_program() -> Option<String> {
    program_of(owner())
}
fn program_of(source: isize) -> Option<String> {
    if source == 0 {
        return None;
    }
    crate::util::process_path(crate::wins::pid(crate::util::hwnd(source)))
}
/// Ask to be told, through `WM_CLIPBOARDUPDATE`, when the clipboard changes.
pub fn watch(h: isize) {
    unsafe {
        let _ = AddClipboardFormatListener(crate::util::hwnd(h));
    }
}

/// More than this is not something to keep a note of.
const LONGEST: usize = 200_000;
/// Nor are more files than this. A part of them would look like all, and long lists take Windows ever longer.
const MOST_FILES: u32 = 2_000;
/// The name under which programs leave a picture as a PNG file.
const PNG: PCWSTR = w!("PNG");

/// Text in a block of memory that another program filled, with or without a zero at its end.
/// # Safety
/// `g` must be a live handle.
pub unsafe fn text_in(g: HGLOBAL) -> Option<String> {
    decode_text(&unsafe { copy(g) }?)
}
fn decode_text(b: &[u8]) -> Option<String> {
    let t = crate::util::text(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>());
    (!t.trim().is_empty() && t.len() < LONGEST).then_some(t)
}
fn bytes(format: u32) -> Option<Vec<u8>> {
    unsafe { copy(HGLOBAL(GetClipboardData(format).ok()?.0)) }
}
unsafe fn copy(g: HGLOBAL) -> Option<Vec<u8>> {
    unsafe {
        let p = GlobalLock(g) as *const u8;
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p, GlobalSize(g)).to_vec();
        let _ = GlobalUnlock(g);
        Some(v)
    }
}

/// Only the text, for a field of ours. Whoever pastes means it, so secrets are read too, and a picture is not even looked at.
pub fn read_text(owner: isize) -> Option<String> {
    let data = {
        let _open = Open::new(owner)?;
        bytes(CF_UNICODETEXT.0 as u32)?
    };
    decode_text(&data)
}

/// A window for a thread to read with. Windows lets everyone in who names the same window, or none at
/// all, and whoever closes the clipboard first closes it for the others too.
pub fn reader() -> isize {
    unsafe { CreateWindowExW(Default::default(), w!("STATIC"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) }.map_or(0, crate::util::id)
}

/// Background history only. Check the source without opening the clipboard.
/// A new owner gets a separate update and must pass its own checks.
pub fn read_history(reader: isize, host: isize, last: &mut u32) -> Option<(Clip, String)> {
    read_history_except(reader, host, last, &[])
}

pub fn read_history_except(reader: isize, host: isize, last: &mut u32, excluded: &[String]) -> Option<(Clip, String)> {
    let source = owner();
    if source == host {
        return None;
    }
    let from = program_of(source).unwrap_or_default();
    if smooth_core::config::clipboard_excluded(&from, excluded) {
        return None;
    }
    read_from(reader, last, Some(source)).map(|clip| (clip, from))
}

/// For keeping, so secrets are left out.
pub fn read_changed(reader: isize, last: &mut u32) -> Option<Clip> {
    read_from(reader, last, None)
}

/// Delayed rendering can advance the sequence during capture. Save it before closing,
/// not after decoding, when another program may already have copied something new.
fn read_from(reader: isize, last: &mut u32, source: Option<isize>) -> Option<Clip> {
    let same_owner = || source.is_none_or(|expected| expected == owner());
    if !same_owner() {
        return None;
    }
    let (data, sequence) = capture_changed(
        *last,
        sequence,
        || Open::within(reader, 400),
        || {
            if !same_owner() || secret() {
                return None;
            }
            read_open()
        },
    )?;
    let clip = data.decode()?;
    *last = sequence;
    Some(clip)
}

fn capture_changed<G>(last: u32, sequence: impl Fn() -> u32, open: impl FnOnce() -> Option<G>, capture: impl FnOnce() -> Option<Captured>) -> Option<(Captured, u32)> {
    let changed = || {
        let n = sequence();
        n == 0 || n != last
    };
    if !changed() {
        return None;
    }
    let _guard = open()?;
    if !changed() {
        return None;
    }
    let data = capture()?;
    Some((data, sequence()))
}

fn has(format: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}
/// Check advertised formats only. Opening the clipboard here can prevent
/// Snipping Tool from completing its own save.
pub fn pending_picture() -> bool {
    !has(CF_UNICODETEXT.0 as u32) && !has(CF_HDROP.0 as u32) && (has(CF_DIB.0 as u32) || has(unsafe { RegisterClipboardFormatW(PNG) }))
}
fn secret() -> bool {
    let named = |name| Some(unsafe { RegisterClipboardFormatW(name) }).filter(|f| has(*f));
    named(w!("ExcludeClipboardContentFromMonitorProcessing")).is_some()
        || named(w!("Clipboard Viewer Ignore")).is_some()
        || named(w!("CanIncludeInClipboardHistory")).and_then(bytes).is_some_and(|b| b.first() == Some(&0))
        // A page cannot mark anything as secret, but Chrome, Edge and the like leave its address.
        || named(w!("Chromium internal source URL")).and_then(bytes).is_some_and(|b| from_passwords(&b))
}
/// Whether an address is a page of Google Password Manager.
fn from_passwords(url: &[u8]) -> bool {
    url.starts_with(b"https://passwords.google.com/")
}

/// Only owned data may cross the clipboard guard. HDROP handles must be read while open.
enum Captured {
    Ready(Clip),
    Text(Vec<u8>),
    Dib(Vec<u8>),
}
impl Captured {
    fn decode(self) -> Option<Clip> {
        match self {
            Self::Ready(c) => Some(c),
            Self::Text(b) => decode_text(&b).map(Clip::Text),
            Self::Dib(b) => dib(&b).map(Clip::Image),
        }
    }
}

fn read_open() -> Option<Captured> {
    unsafe {
        if has(CF_HDROP.0 as u32) {
            let d = HDROP(GetClipboardData(CF_HDROP.0 as u32).ok()?.0);
            let files = dropped(d);
            return (!files.is_empty()).then_some(Captured::Ready(Clip::Files(files)));
        }
        if has(CF_UNICODETEXT.0 as u32) {
            return bytes(CF_UNICODETEXT.0 as u32).map(Captured::Text);
        }
        // The usual bitmap knows nothing of transparency.
        let png = RegisterClipboardFormatW(PNG);
        if let Some(b) = has(png).then(|| bytes(png)).flatten().filter(|b| b.starts_with(b"\x89PNG\r\n\x1a\n")) {
            return Some(Captured::Ready(Clip::Png(b)));
        }
        if has(CF_DIB.0 as u32) {
            return bytes(CF_DIB.0 as u32).map(Captured::Dib);
        }
        None
    }
}

/// Paths carried by a drag or a file copy; none if there are too many.
pub fn dropped(d: HDROP) -> Vec<String> {
    unsafe {
        let n = DragQueryFileW(d, u32::MAX, None);
        if n > MOST_FILES {
            return vec![];
        }
        (0..n)
            .map(|i| {
                let mut b = vec![0u16; DragQueryFileW(d, i, None) as usize + 1];
                DragQueryFileW(d, i, Some(&mut b));
                crate::util::text(&b)
            })
            .collect()
    }
}

/// A device-independent bitmap. GDI converts every variant for us.
fn dib(b: &[u8]) -> Option<Pixels> {
    unsafe {
        if b.len() < size_of::<BITMAPINFOHEADER>() {
            return None;
        }
        let h = std::ptr::read_unaligned(b.as_ptr() as *const BITMAPINFOHEADER);
        let (w, rows) = (h.biWidth, h.biHeight.unsigned_abs());
        if h.biSize < 40 || w <= 0 || rows == 0 || w > 20_000 || rows > 20_000 || w as usize * rows as usize > crate::image::MOST_PIXELS || !matches!(h.biBitCount, 8 | 16 | 24 | 32) {
            return None;
        }
        let colors = if h.biBitCount <= 8 {
            if h.biClrUsed > 0 {
                h.biClrUsed.min(256)
            } else {
                1 << h.biBitCount
            }
        } else {
            h.biClrUsed.min(256)
        };
        let masks = if h.biCompression == BI_BITFIELDS.0 && h.biSize == 40 { 12 } else { 0 };
        let start = h.biSize as usize + masks + colors as usize * 4;
        let stride = (w as usize * h.biBitCount as usize).div_ceil(32) * 4;
        if b.len() < start + stride * rows as usize {
            return None;
        }
        let dc = GetDC(None);
        let bmp = CreateDIBitmap(dc, Some(&h), CBM_INIT as u32, Some(b.as_ptr().add(start) as _), Some(b.as_ptr() as *const BITMAPINFO), DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let p = crate::image::from_hbitmap(bmp);
        let _ = DeleteObject(bmp.into());
        let mut p = p?;
        p.bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|q| q[3] = 255);
        Some(p)
    }
}

/// The picture on white paper, from the bottom row up.
fn as_dib(p: &Pixels) -> Vec<u8> {
    let h = BITMAPINFOHEADER { biSize: 40, biWidth: p.w as i32, biHeight: p.h as i32, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let mut b = Vec::with_capacity(40 + p.bgra.len());
    b.extend_from_slice(unsafe { std::slice::from_raw_parts(&h as *const _ as *const u8, 40) });
    for row in p.bgra.chunks_exact(p.w as usize * 4).rev() {
        b.extend(row.as_chunks::<4>().0.iter().flat_map(|q| {
            let rest = 255 - q[3];
            [q[0].saturating_add(rest), q[1].saturating_add(rest), q[2].saturating_add(rest), 255]
        }));
    }
    b
}
fn put(format: u32, data: &[u8]) -> bool {
    unsafe {
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else { return false };
        let p = GlobalLock(g) as *mut u8;
        if p.is_null() {
            let _ = GlobalFree(Some(g));
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        let _ = GlobalUnlock(g);
        if SetClipboardData(format, Some(HANDLE(g.0))).is_ok() {
            true
        } else {
            let _ = GlobalFree(Some(g));
            false
        }
    }
}
pub fn write(owner: isize, c: &Clip) -> bool {
    write_as(owner, c, false)
}
/// The same for a login code or a password: it can be pasted, but Windows is asked not to keep it in its clipboard history
/// or send it to other devices, and other programs that keep what is copied are asked to leave it out.
pub fn write_secret(owner: isize, t: &str) -> bool {
    write_as(owner, &Clip::Text(t.into()), true)
}
fn write_as(owner: isize, c: &Clip, secret: bool) -> bool {
    unsafe {
        let Some(_open) = Open::new(owner) else { return false };
        let _ = EmptyClipboard();
        if secret {
            for name in [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("CanIncludeInClipboardHistory"), w!("CanUploadToCloudClipboard")] {
                // Better not copied than kept where nobody expects it.
                if !put(RegisterClipboardFormatW(name), &0u32.to_le_bytes()) {
                    return false;
                }
            }
        }
        match c {
            Clip::Text(t) => put(CF_UNICODETEXT.0 as u32, &t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>()),
            Clip::Files(f) => {
                // DROPFILES: offset 20, unicode names, a double zero at the end.
                let mut b = vec![0u8; 20];
                b[0] = 20;
                b[16] = 1;
                b.extend(f.iter().flat_map(|f| f.encode_utf16().chain([0])).chain([0]).flat_map(u16::to_le_bytes));
                put(CF_HDROP.0 as u32, &b)
            }
            Clip::Image(p) => put(CF_DIB.0 as u32, &as_dib(p)),
            // Both, because half of all programs know only one of them.
            Clip::Png(b) => {
                let plain = crate::image::decode(b, 0).is_ok_and(|p| put(CF_DIB.0 as u32, &as_dib(&p)));
                put(RegisterClipboardFormatW(PNG), b) || plain
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clip_sequence_is_captured_while_open_and_duplicates_do_not_reopen() {
        use std::cell::{Cell, RefCell};
        let sequence = Cell::new(10);
        let held = RefCell::new(());
        let opens = Cell::new(0);
        let open = || {
            opens.set(opens.get() + 1);
            Some(held.borrow_mut())
        };
        let capture = || {
            assert!(held.try_borrow().is_err());
            sequence.set(11);
            Some(Captured::Text("复制".encode_utf16().flat_map(u16::to_le_bytes).collect()))
        };
        let (data, last) = capture_changed(9, || sequence.get(), open, capture).unwrap();
        assert!(held.try_borrow().is_ok());
        assert_eq!(last, 11);
        assert_eq!(data.decode(), Some(Clip::Text("复制".into())));
        for _ in 0..1000 {
            assert!(capture_changed(last, || sequence.get(), open, capture).is_none());
        }
        assert_eq!(opens.get(), 1);
        sequence.set(12);
        assert!(capture_changed(
            last,
            || sequence.get(),
            || {
                sequence.set(11);
                open()
            },
            || panic!("stale after waiting")
        )
        .is_none());
        assert!(capture_changed(0, || 0, open, capture).is_some());
    }
    #[test]
    fn only_the_illustrator_executable_is_left_to_handle_delayed_copies() {
        let history_source = |program: &str| !smooth_core::config::clipboard_excluded(program, &[]);
        assert!(!history_source(r"C:\Adobe\Illustrator 2024\Illustrator.exe"));
        assert!(!history_source("ILLUSTRATOR.EXE"));
        for other in ["", r"C:\Illustrator.exe\app.exe", "MyIllustrator.exe", "Illustrator.exe.bak", "Photoshop.exe"] {
            assert!(history_source(other));
        }
    }
    #[test]
    fn pages_with_passwords_are_told_apart() {
        assert!(from_passwords(b"https://passwords.google.com/entry/1?x=2\0"));
        for other in ["https://www.google.com/search?q=passwords.google.com", "https://passwords.google.com.example.com/", "https://example.com/https://passwords.google.com/", ""] {
            assert!(!from_passwords(other.as_bytes()), "{other}");
        }
    }
    #[test]
    fn transparent_pictures_lie_on_white() {
        // Clear, half red (premultiplied), solid blue, above a row of black.
        let top = [[0, 0, 0, 0], [0, 0, 128, 128], [255, 0, 0, 255]];
        let p = Pixels { w: 3, h: 2, bgra: top.into_iter().chain([[0, 0, 0, 255]; 3]).flatten().collect() };
        let Some(Clip::Image(back)) = Captured::Dib(as_dib(&p)).decode() else { panic!() };
        let want = [[255, 255, 255, 255], [127, 127, 255, 255], [255, 0, 0, 255]];
        assert_eq!((back.w, back.h), (3, 2));
        assert_eq!(back.bgra, want.into_iter().chain([[0, 0, 0, 255]; 3]).flatten().collect::<Vec<u8>>());
    }
    #[test]
    fn many_files_are_kept_whole_or_not_at_all() {
        let kept = |n: u32| {
            let paths: Vec<String> = (0..n).map(|i| format!(r"C:\Trip\{i}.jpg")).collect();
            // DROPFILES, as in `write`.
            let mut b = vec![0u8; 20];
            b[0] = 20;
            b[16] = 1;
            b.extend(paths.iter().flat_map(|p| p.encode_utf16().chain([0])).chain([0]).flat_map(u16::to_le_bytes));
            unsafe {
                let g = GlobalAlloc(GMEM_FIXED, b.len()).unwrap();
                std::ptr::copy_nonoverlapping(b.as_ptr(), g.0 as *mut u8, b.len());
                let v = dropped(HDROP(g.0));
                let _ = GlobalFree(Some(g));
                (v == paths, v.len())
            }
        };
        assert_eq!(kept(800), (true, 800));
        assert_eq!(kept(MOST_FILES), (true, 2000));
        assert_eq!(kept(MOST_FILES + 1), (false, 0));
    }
}
