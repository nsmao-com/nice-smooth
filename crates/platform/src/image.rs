//! Pictures in and out of memory: icons, files, bitmaps.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Premultiplied BGRA.
#[derive(Clone, PartialEq)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}
impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}x{}", self.w, self.h)
    }
}

impl Pixels {
    pub fn rgba(&self) -> Vec<u8> {
        self.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect()
    }
    /// Shrink by averaging; used for colour extraction and blurring.
    pub fn shrink(&self, w: u32, h: u32) -> Pixels {
        let pixels = self.w as usize * self.h as usize;
        if pixels == 0 || pixels > MOST_PIXELS || pixels > self.bgra.len() / 4 {
            return Pixels { w: 0, h: 0, bgra: vec![] };
        }
        let (w, h) = (w.clamp(1, self.w), h.clamp(1, self.h));
        let edge = |at: u32, src: u32, dst: u32| (at as usize * src as usize / dst as usize) as u32;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let (y0, y1) = (edge(y, self.h, h), edge(y + 1, self.h, h));
            for x in 0..w {
                let (x0, x1) = (edge(x, self.w, w), edge(x + 1, self.w, w));
                let mut s = [0u64; 4];
                for yy in y0..y1 {
                    for p in self.bgra[((yy * self.w + x0) * 4) as usize..((yy * self.w + x1) * 4) as usize].as_chunks::<4>().0 {
                        for i in 0..4 {
                            s[i] += p[i] as u64;
                        }
                    }
                }
                let n = (y1 - y0) * (x1 - x0);
                out.extend(s.map(|v| (v / n as u64) as u8));
            }
        }
        Pixels { w, h, bgra: out }
    }
    /// Compare small area averages, including alpha. The same artwork at
    /// different sizes can have quite different antialiased edges.
    pub fn different_icon(&self, other: &Self) -> bool {
        let (w, h) = (8.min(self.w).min(other.w), 8.min(self.h).min(other.h));
        let (a, b) = (self.shrink(w, h), other.shrink(w, h));
        if a.bgra.is_empty() || a.bgra.len() != b.bgra.len() {
            return false;
        }
        let difference: usize = a.bgra.iter().zip(&b.bgra).map(|(x, y)| x.abs_diff(*y) as usize).sum();
        difference > 18 * a.bgra.len()
    }
    /// Three box passes: close to a Gaussian and fast.
    pub fn blur(&mut self, radius: usize) {
        let (w, h) = (self.w as usize, self.h as usize);
        if w == 0 || h == 0 || radius == 0 {
            return;
        }
        let mut tmp = vec![0u8; self.bgra.len()];
        let pass = |src: &[u8], dst: &mut [u8], n: usize, lines: usize, step: usize, line: usize| {
            for l in 0..lines {
                let at = |i: isize| l * line + (i.clamp(0, n as isize - 1) as usize) * step;
                for c in 0..4 {
                    let r = radius as isize;
                    let mut sum: u32 = (-r..=r).map(|i| src[at(i) + c] as u32).sum();
                    for i in 0..n as isize {
                        dst[at(i) + c] = (sum / (2 * r as u32 + 1)) as u8;
                        sum = sum + src[at(i + r + 1) + c] as u32 - src[at(i - r) + c] as u32;
                    }
                }
            }
        };
        for _ in 0..3 {
            pass(&self.bgra, &mut tmp, w, h, 4, w * 4);
            pass(&tmp, &mut self.bgra, h, w, w * 4, 4);
        }
    }
}

pub(crate) fn wic() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}
/// The most pixels one picture may have, which is half a gigabyte. A file of a few bytes can claim to be any size.
pub(crate) const MOST_PIXELS: usize = 128 << 20;
/// Room for so many pixels, or an error where the program would otherwise end.
fn room(w: u32, h: u32) -> Result<Vec<u8>> {
    let n = w as usize * h as usize;
    let mut b = vec![];
    if n > MOST_PIXELS || b.try_reserve_exact(n * 4).is_err() {
        return Err(E_OUTOFMEMORY.into());
    }
    b.resize(n * 4, 0);
    Ok(b)
}
fn copy_out(f: &IWICImagingFactory, src: &IWICBitmapSource, max: u32) -> Result<Pixels> {
    unsafe {
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 {
            return Err(E_FAIL.into());
        }
        let mut src = src.clone();
        if max > 0 && w.max(h) > max {
            let k = max as f64 / w.max(h) as f64;
            (w, h) = (((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1));
            let s = f.CreateBitmapScaler()?;
            s.Initialize(&src, w, h, WICBitmapInterpolationModeFant)?;
            src = s.cast()?;
        }
        let c = f.CreateFormatConverter()?;
        c.Initialize(&src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut bgra = room(w, h)?;
        c.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
        Ok(Pixels { w, h, bgra })
    }
}
/// Decode a picture file, scaled down so that its longer side is at most `max` (0: as it is).
pub fn load(path: &str, max: u32) -> Result<Pixels> {
    unsafe {
        let f = wic()?;
        let d = f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        // Icon files hold several sizes; take the biggest.
        let mut best: Option<(u32, IWICBitmapFrameDecode)> = None;
        for i in 0..d.GetFrameCount()?.min(16) {
            let fr = d.GetFrame(i)?;
            let (mut w, mut h) = (0, 0);
            fr.GetSize(&mut w, &mut h)?;
            if best.as_ref().is_none_or(|b| w > b.0) {
                best = Some((w, fr));
            }
        }
        let (_, fr) = best.ok_or(Error::from(E_FAIL))?;
        copy_out(&f, &fr.cast()?, max)
    }
}
pub fn decode(bytes: &[u8], max: u32) -> Result<Pixels> {
    unsafe {
        let f = wic()?;
        let s = f.CreateStream()?;
        s.InitializeFromMemory(bytes)?;
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        copy_out(&f, &d.GetFrame(0)?.cast()?, max)
    }
}
pub fn save_png(path: &std::path::Path, p: &Pixels) -> Result<()> {
    unsafe {
        let f = wic()?;
        let bmp = f.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppPBGRA, p.w * 4, &p.bgra)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&bmp, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let s = f.CreateStream()?;
        s.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
        let e = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        e.Initialize(&s, WICBitmapEncoderNoCache)?;
        let mut fr = None;
        e.CreateNewFrame(&mut fr, std::ptr::null_mut())?;
        let fr = fr.ok_or(Error::from(E_FAIL))?;
        fr.Initialize(None)?;
        fr.SetSize(p.w, p.h)?;
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        fr.SetPixelFormat(&mut fmt)?;
        fr.WriteSource(&c, std::ptr::null())?;
        fr.Commit()?;
        e.Commit()
    }
}

pub const EDGE_ROWS: i32 = 9;

/// Only the narrow strip facing the bar. Never include layered windows via CAPTUREBLT.
pub fn edge_pixels(x: i32, y: i32, width: i32) -> Option<Pixels> {
    if width <= 0 {
        return None;
    }
    unsafe {
        let display = GetDC(None);
        if display.is_invalid() {
            return None;
        }
        let dc = CreateCompatibleDC(Some(display));
        let mut pixels = None;
        if !dc.is_invalid() {
            let bitmap = CreateCompatibleBitmap(display, width, EDGE_ROWS);
            if !bitmap.is_invalid() {
                let previous = SelectObject(dc, bitmap.into());
                if !previous.is_invalid() {
                    let copied = BitBlt(dc, 0, 0, width, EDGE_ROWS, Some(display), x, y, SRCCOPY).is_ok();
                    SelectObject(dc, previous);
                    if copied {
                        pixels = from_hbitmap(bitmap);
                    }
                }
                let _ = DeleteObject(bitmap.into());
            }
            let _ = DeleteDC(dc);
        }
        ReleaseDC(None, display);
        pixels
    }
}

/// Pixels of a GDI bitmap. Frees nothing.
pub fn from_hbitmap(b: HBITMAP) -> Option<Pixels> {
    if b.is_invalid() {
        return None;
    }
    unsafe {
        let mut m = BITMAP::default();
        if GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut m as *mut _ as _)) == 0 || m.bmWidth <= 0 || m.bmHeight == 0 {
            return None;
        }
        let (w, h) = (m.bmWidth, m.bmHeight.checked_abs()?);
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bgra = room(w as u32, h as u32).ok()?;
        let dc = GetDC(None);
        let n = GetDIBits(dc, b, 0, h as u32, Some(bgra.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        (n == h).then_some(Pixels { w: w as u32, h: h as u32, bgra })
    }
}
fn premultiply(p: &mut Pixels) {
    for q in p.bgra.as_chunks_mut::<4>().0 {
        let a = q[3] as u32;
        for c in &mut q[..3] {
            *c = (*c as u32 * a / 255) as u8;
        }
    }
}
// A monochrome icon stacks AND above XOR. Inverting the background cannot
// be stored in BGRA; use white for that ink, as on a black background.
fn monochrome(mut mask: Pixels) -> Option<Pixels> {
    if mask.w == 0 || mask.h == 0 || !mask.h.is_multiple_of(2) || mask.w as usize * mask.h as usize != mask.bgra.len() / 4 {
        return None;
    }
    mask.h /= 2;
    let half = mask.bgra.len() / 2;
    let (and, xor) = mask.bgra.split_at_mut(half);
    for (a, x) in and.as_chunks_mut::<4>().0.iter_mut().zip(xor.as_chunks::<4>().0) {
        let alpha = if a[0] != 0 && x[0] == 0 { 0 } else { 255 };
        a.copy_from_slice(&[x[0], x[0], x[0], alpha]);
    }
    mask.bgra.truncate(half);
    Some(mask)
}
pub fn from_hicon(icon: HICON) -> Option<Pixels> {
    unsafe {
        let mut i = ICONINFO::default();
        GetIconInfo(icon, &mut i).ok()?;
        let color = from_hbitmap(i.hbmColor);
        let needs_mask = color.as_ref().is_none_or(|p| p.bgra.as_chunks::<4>().0.iter().all(|q| q[3] == 0));
        let mask = needs_mask.then(|| from_hbitmap(i.hbmMask)).flatten();
        for bitmap in [i.hbmColor, i.hbmMask] {
            if !bitmap.is_invalid() {
                let _ = DeleteObject(bitmap.into());
            }
        }
        if i.hbmColor.is_invalid() {
            return monochrome(mask?);
        }
        let mut p = color?;
        if needs_mask {
            // An old icon without alpha: the mask says what is transparent.
            let m = mask?;
            for (q, m) in p.bgra.as_chunks_mut::<4>().0.iter_mut().zip(m.bgra.as_chunks::<4>().0) {
                q[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
        premultiply(&mut p);
        Some(p)
    }
}
fn exchange(p: &Pixels) -> Pixels {
    let mut out = p.clone();
    for q in out.bgra.as_chunks_mut::<4>().0 {
        let (most, least) = (q[0].max(q[1]).max(q[2]) as i32, q[0].min(q[1]).min(q[2]) as i32);
        let a = (q[3] as i32).max(most);
        for c in &mut q[..3] {
            *c = (*c as i32 + a - most - least) as u8;
        }
    }
    out
}
/// A pale card can have a transparent margin, so measure its fill against the
/// alpha bounding box rather than the whole bitmap. Keep it unchanged when the
/// card is mostly light and contains its own dark or coloured artwork.
fn light_plate(p: &Pixels, all: u32, light: u32, dark: u32, colored: u32) -> bool {
    if p.w == 0 || p.h == 0 {
        return false;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (p.w, p.h, 0, 0);
    let mut seen = false;
    for (i, q) in p.bgra.as_chunks::<4>().0.iter().enumerate() {
        if q[3] == 0 {
            continue;
        }
        let (x, y) = (i as u32 % p.w, i as u32 / p.w);
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
        seen = true;
    }
    if !seen {
        return false;
    }
    let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
    // Small glyphs with a badge also have a dense alpha box; keep the
    // existing contrast path for those instead of calling them a card.
    if w < 12 || h < 12 {
        return false;
    }
    let area = u64::from(w) * u64::from(h);
    let filled = u64::from(all) * 100 >= area * 255 * 82;
    let pale = u64::from(light) * 100 >= u64::from(all) * 62;
    filled && pale && (dark + colored) * 20 > all
}
/// An icon drawn in black for a light taskbar, with light and dark exchanged; `None` for any other. Colours stay.
pub fn for_dark(p: &Pixels) -> Option<Pixels> {
    let (mut all, mut dark, mut light, mut seen) = (0u32, 0, 0, 0);
    for q in p.bgra.as_chunks::<4>().0 {
        let (a, most, least) = (q[3] as u32, q[0].max(q[1]).max(q[2]) as u32, q[0].min(q[1]).min(q[2]) as u32);
        all += a;
        dark += if most * 3 < a { a } else { 0 };
        light += if least * 5 > a * 3 { a } else { 0 };
        seen += if most * 5 > a * 2 { a } else { 0 };
    }
    // White on black can be seen already, and so can colours on a black tile. A tile fills most of the square.
    let tile = all / 255 * 10 > p.w * p.h * 7 && seen * 20 > all;
    if dark * 2 < all || light * 10 > all || tile || all == 0 {
        return None;
    }
    Some(exchange(p))
}
/// An icon drawn in white for a dark taskbar, with light and dark exchanged; `None` for any other. Colours stay.
pub fn for_light(p: &Pixels) -> Option<Pixels> {
    let (mut all, mut dark, mut light, mut colored) = (0u32, 0, 0, 0);
    for q in p.bgra.as_chunks::<4>().0 {
        let (a, most, least) = (q[3] as u32, q[0].max(q[1]).max(q[2]) as u32, q[0].min(q[1]).min(q[2]) as u32);
        all += a;
        dark += if most * 3 < a { a } else { 0 };
        light += if least * 5 > a * 3 { a } else { 0 };
        colored += if (most - least) * 6 > a { a } else { 0 };
    }
    // Tall documents leave transparent gutters even with a solid white
    // background. Require a contrasting mark so plain glyphs still invert.
    let area = p.w * p.h;
    let filled = all / 255 * 10 > area * 7 || (p.w.min(p.h) >= 8 && all / 255 * 2 > area);
    let tile = (filled && (dark + colored) * 20 > all) || light_plate(p, all, light, dark, colored);
    if light * 2 < all || dark * 10 > all || colored * 5 > all * 2 || tile || all == 0 {
        return None;
    }
    Some(exchange(p))
}
/// Trim transparent margins, so icons from different sources end up the same size.
/// Take the corners off a picture that fills its square. One with a shape of its own stays as it is.
pub fn round_off(mut p: Pixels) -> Pixels {
    let (w, h) = (p.w as usize, p.h as usize);
    let full = |x: usize, y: usize| p.bgra.get((y * w + x) * 4 + 3).is_some_and(|a| *a > 250);
    if w == 0 || h == 0 || ![(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].iter().all(|c| full(c.0, c.1)) {
        return p;
    }
    let r = w.min(h) as f32 * 0.22;
    for (i, q) in p.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        // How far it is inside the corner next to it.
        let deep = |at: usize, size: usize| r - (at as f32 + 0.5).min(size as f32 - at as f32 - 0.5);
        let (x, y) = (deep(i % w, w), deep(i / w, h));
        if x > 0.0 && y > 0.0 {
            let part = (r - x.hypot(y) + 0.5).clamp(0.0, 1.0);
            q.iter_mut().for_each(|v| *v = (*v as f32 * part).round() as u8);
        }
    }
    p
}
pub fn trim(p: Pixels) -> Pixels {
    let (w, h) = (p.w as usize, p.h as usize);
    let on = |x: usize, y: usize| p.bgra[(y * w + x) * 4 + 3] > 12;
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if on(x, y) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    if x1 <= x0 {
        return p;
    }
    // Keep it square and centred.
    let s = (x1 - x0).max(y1 - y0);
    if s * 100 >= w.max(h) * 92 {
        return p;
    }
    let (cx, cy) = (x0 + x1, y0 + y1);
    let mut out = vec![0u8; s * s * 4];
    for y in 0..s {
        for x in 0..s {
            let (sx, sy) = ((cx + 2 * x) as isize - s as isize, (cy + 2 * y) as isize - s as isize);
            let (sx, sy) = (sx / 2, sy / 2);
            if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                let i = (sy as usize * w + sx as usize) * 4;
                out[(y * s + x) * 4..][..4].copy_from_slice(&p.bgra[i..i + 4]);
            }
        }
    }
    Pixels { w: s as u32, h: s as u32, bgra: out }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icon_comparison_ignores_resolution_but_not_shape_or_colour() {
        let halves = |size: u32, a: [u8; 4], b: [u8; 4]| Pixels { w: size, h: size, bgra: (0..size * size).flat_map(|n| if n % size < size / 2 { a } else { b }).collect() };
        let (red, blue, clear) = ([0, 0, 255, 255], [255, 0, 0, 255], [0; 4]);
        let app = halves(64, red, clear);
        assert!(!app.different_icon(&halves(16, [0, 0, 240, 244], clear)));
        assert!(app.different_icon(&halves(32, blue, clear)));
        assert!(app.different_icon(&halves(16, clear, red)));
        assert!(!app.different_icon(&halves(0, red, clear)));
    }
    #[test]
    fn only_full_squares_lose_their_corners() {
        let alpha = |p: &Pixels, x: usize, y: usize| p.bgra[(y * 32 + x) * 4 + 3];
        let square = || Pixels { w: 32, h: 32, bgra: vec![255; 32 * 32 * 4] };
        let p = round_off(square());
        assert_eq!([(0, 0), (31, 0), (0, 31), (31, 31)].map(|(x, y)| alpha(&p, x, y)), [0; 4]);
        assert_eq!([(16, 0), (0, 16), (31, 16), (16, 31), (3, 3)].map(|(x, y)| alpha(&p, x, y)), [255; 5]);
        let mut shaped = square();
        shaped.bgra[3] = 0;
        assert_eq!(alpha(&round_off(shaped), 31, 0), 255);
    }
    #[test]
    fn trimming_keeps_the_drawing() {
        let mut p = Pixels { w: 32, h: 32, bgra: vec![0; 32 * 32 * 4] };
        for y in 12..20 {
            for x in 8..24 {
                p.bgra[(y * 32 + x) * 4 + 3] = 255;
            }
        }
        let t = trim(p);
        assert_eq!((t.w, t.h), (16, 16));
        assert_eq!(t.bgra.as_chunks::<4>().0.iter().filter(|q| q[3] == 255).count(), 8 * 16);
    }
    /// A picture of a few bytes that says it is this big, and has nothing in it.
    fn claims(w: u32, h: u32) -> Vec<u8> {
        let crc = |b: &[u8]| !b.iter().fold(!0u32, |c, x| (0..8).fold(c ^ *x as u32, |c, _| if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 }));
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let size = [w.to_be_bytes(), h.to_be_bytes()].concat();
        for (name, data) in [(b"IHDR", [&size[..], &[8, 6, 0, 0, 0]].concat()), (b"IDAT", vec![0x78, 0x9c, 3, 0, 0, 0, 0, 1]), (b"IEND", vec![])] {
            let body = [&name[..], &data[..]].concat();
            out.extend((data.len() as u32).to_be_bytes());
            out.extend(&body);
            out.extend(crc(&body).to_be_bytes());
        }
        out
    }
    #[test]
    fn a_small_file_cannot_ask_for_all_the_memory() {
        std::thread::spawn(|| {
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.unwrap();
            assert_eq!(decode(&claims(300, 200), 0).map(|p| (p.w, p.h, p.bgra.len())).unwrap(), (300, 200, 240_000));
            // The first was 1.6 GB, the second more than CopyPixels can be told.
            for (w, h) in [(20_000, 20_000), (34_000, 32_000)] {
                assert!(decode(&claims(w, h), 0).is_err(), "{w}x{h}");
            }
        })
        .join()
        .unwrap();
    }
    #[test]
    fn black_icons_turn_light_and_others_stay() {
        let icon = |v: &[[u8; 4]]| Pixels { w: v.len() as u32, h: 1, bgra: v.concat() };
        let (black, red, white, clear) = ([0, 0, 0, 255], [0, 0, 255, 255], [255; 4], [0; 4]);
        let lit = for_dark(&icon(&[black, black, black, red, clear, clear, [0, 0, 0, 100], [20, 20, 20, 255]])).unwrap();
        assert_eq!(lit.bgra.as_chunks::<4>().0, [white, white, white, red, clear, clear, [100; 4], [235, 235, 235, 255]]);
        assert!(for_dark(&icon(&[black, black, white])).is_none(), "a white drawing on black");
        assert!(for_dark(&icon(&[red, [255, 120, 0, 255], black])).is_none());
        assert!(for_dark(&icon(&[black, black, black, red])).is_none(), "a coloured drawing on a black tile");
        assert!(for_dark(&icon(&[clear, clear])).is_none() && for_dark(&icon(&[])).is_none());
    }
    #[test]
    fn white_icons_turn_dark_and_others_stay() {
        let icon = |v: &[[u8; 4]]| Pixels { w: v.len() as u32, h: 1, bgra: v.concat() };
        let (black, red, white, clear) = ([0, 0, 0, 255], [0, 0, 255, 255], [255; 4], [0; 4]);
        let dim = for_light(&icon(&[white, white, white, red, clear, clear, [100; 4], [235, 235, 235, 255]])).unwrap();
        assert_eq!(dim.bgra.as_chunks::<4>().0, [black, black, black, red, clear, clear, [0, 0, 0, 100], [20, 20, 20, 255]]);
        assert!(for_light(&icon(&[white, white, black])).is_none(), "a black drawing on white");
        assert!(for_light(&icon(&[red, [255, 120, 0, 255], white])).is_none());
        assert!(for_light(&icon(&[white, white, white, red])).is_none(), "a coloured drawing on a white tile");
        assert!(for_light(&icon(&[clear, clear])).is_none() && for_light(&icon(&[])).is_none());
        // A filled white rounded-square tile with a coloured centre stays untouched.
        let mut tile = Pixels { w: 16, h: 16, bgra: vec![0; 16 * 16 * 4] };
        for y in 1..15 {
            for x in 1..15 {
                let c = if (6..10).contains(&x) && (6..10).contains(&y) { [244, 133, 66, 255] } else { [250, 250, 250, 255] };
                tile.bgra[(y * 16 + x) * 4..][..4].copy_from_slice(&c);
            }
        }
        assert!(for_light(&tile).is_none(), "a white app tile with a coloured logo");
    }
    #[test]
    fn a_badged_document_is_not_a_white_tray_glyph() {
        let mut page = Pixels { w: 16, h: 16, bgra: vec![0; 16 * 16 * 4] };
        for y in 1..15 {
            for x in 3..13 {
                let pixel = if x >= 9 && y >= 11 { [32, 99, 232, 255] } else { [255; 4] };
                page.bgra[(y * 16 + x) * 4..][..4].copy_from_slice(&pixel);
            }
        }
        assert!(for_light(&page).is_none(), "keep the white page and its badge");
        let mut glyph = page.clone();
        for pixel in glyph.bgra.as_chunks_mut::<4>().0 {
            if pixel[3] == 255 {
                *pixel = [255; 4];
            }
        }
        assert!(for_light(&glyph).is_some(), "plain white still needs contrast");
        page.bgra[16 * 4..6 * 16 * 4].fill(0);
        assert!(for_light(&page).is_some(), "a small glyph with a badge still needs contrast");
        let mut card = Pixels { w: 32, h: 32, bgra: vec![0; 32 * 32 * 4] };
        for y in 6..26 {
            for x in 6..26 {
                let c = if (11..21).contains(&x) && (11..17).contains(&y) { [40, 70, 180, 255] } else { [248, 248, 248, 255] };
                card.bgra[(y * 32 + x) * 4..][..4].copy_from_slice(&c);
            }
        }
        assert!(for_light(&card).is_none(), "a pale card with its own drawing stays intact");
    }
    #[test]
    fn monochrome_icons_keep_their_ink_and_holes() {
        let bits = [0, 0, 255, 255, 0, 255, 0, 255];
        let icon = monochrome(Pixels { w: 4, h: 2, bgra: bits.map(|v| [v; 4]).concat() }).unwrap();
        assert_eq!((icon.w, icon.h), (4, 1));
        assert_eq!(icon.bgra.as_chunks::<4>().0, [[0, 0, 0, 255], [255; 4], [0; 4], [255; 4]]);
        assert!(monochrome(icon).is_none());
        assert!(from_hbitmap(HBITMAP::default()).is_none());
        for w in [0, 2, u32::MAX] {
            assert!(Pixels { w, h: 1, bgra: vec![0; 4] }.shrink(1, 1).bgra.is_empty());
        }
    }
    #[test]
    fn blur_keeps_brightness() {
        let mut p = Pixels { w: 40, h: 20, bgra: vec![100; 40 * 20 * 4] };
        p.blur(6);
        assert!(p.bgra.iter().all(|v| *v == 100));
        assert_eq!(p.shrink(4, 4).bgra, vec![100; 64]);
    }
}
