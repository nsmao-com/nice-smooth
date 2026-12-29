//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows_numerics::Matrix3x2;

type Shared = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Not in the documentation, but what the system's own window switcher is made of. Without it
/// the pictures still work, only their corners are square.
fn shared() -> Option<Shared> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Shared>(f))
    }
}

struct Tree {
    dev: IDCompositionDesktopDevice,
    host: IDCompositionVisual2,
    _target: IDCompositionTarget,
}

impl Tree {
    fn new(win: HWND) -> Option<Tree> {
        unsafe {
            (|| -> Result<Tree> {
                let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
                let _target = dev.CreateTargetForHwnd(win, true)?;
                let host = dev.CreateVisual()?;
                _target.SetRoot(&host)?;
                Ok(Tree { dev, host, _target })
            })()
            .ok()
        }
    }
    fn valid(&self) -> bool {
        unsafe {
            match self.dev.cast::<IDCompositionDevice>() {
                Ok(d) => d.CheckDeviceState().is_ok_and(|ok| ok.as_bool()),
                Err(_) => true,
            }
        }
    }
}

pub struct Thumbs {
    win: HWND,
    tree: Option<Tree>,
    shown: Vec<Pic>,
    /// The last list applied on the current tree, including windows DWM refused to register.
    wanted: Vec<(isize, Rect)>,
    retry: Retry,
}

/// DWM can report no size while a window is opening. A protected window may never be available.
#[derive(Default)]
struct Retry {
    attempts: usize,
    at: Option<Instant>,
    /// After the startup burst, only a real window/display event may trigger another probe.
    on_event: Option<Instant>,
}

impl Retry {
    fn failed(&mut self, now: Instant) {
        const BURST: [u64; 3] = [80, 240, 720];
        self.at = BURST.get(self.attempts).map(|ms| now + Duration::from_millis(*ms));
        // A slow application may have just finished opening. Give the first event a
        // chance, then throttle permanently unavailable sources without a polling timer.
        self.on_event = match self.attempts.cmp(&BURST.len()) {
            std::cmp::Ordering::Less => None,
            std::cmp::Ordering::Equal => Some(now),
            std::cmp::Ordering::Greater => Some(now + Duration::from_secs(5)),
        };
        self.attempts += 1;
    }
}

struct Pic {
    source: isize,
    source_size: (i32, i32),
    /// The place it was given, and the part of it that it fills.
    at: Rect,
    fills: Rect,
    id: isize,
    /// Only with rounded corners.
    page: Option<IDCompositionVisual2>,
}

#[derive(Debug, PartialEq)]
enum Recovery {
    /// Committed cleanly, or nothing needed DirectComposition.
    Done,
    /// Device failed on first try: drop it, build a fresh one, and try rounded thumbnails again.
    Rebuild,
    /// Still failing after a rebuild: drop it and fall back to plain DWM thumbnails.
    Plain,
}

fn after_commit(ok: bool, rebuilt: bool) -> Recovery {
    if ok {
        Recovery::Done
    } else if !rebuilt {
        Recovery::Rebuild
    } else {
        Recovery::Plain
    }
}

fn settled(tree_valid: bool, wanted: &[(isize, Rect)], list: &[(isize, Rect)]) -> bool {
    tree_valid && wanted == list
}

impl Thumbs {
    pub fn new(win: isize) -> Thumbs {
        Thumbs { win: HWND(win as _), tree: None, shown: vec![], wanted: vec![], retry: Retry::default() }
    }
    /// Whether the composition device, if created, is still valid.
    pub fn healthy(&self) -> bool {
        self.tree.as_ref().is_none_or(Tree::valid)
    }
    fn tree(&mut self) -> Option<&Tree> {
        if !self.healthy() {
            self.tree = None;
        }
        if self.tree.is_none() {
            self.tree = Tree::new(self.win);
        }
        self.tree.as_ref()
    }
    /// Whether this exact list has already been applied on a healthy device.
    pub fn shows(&self, list: &[(isize, Rect)]) -> bool {
        self.retry.at.is_none() && settled(self.healthy(), &self.wanted, list)
    }
    /// A source can resize or lose its DWM registration without moving the destination card.
    /// Check on window-list events, not every animation frame. Keep neighbouring pictures alive.
    pub fn invalidate_resized(&mut self) -> bool {
        self.invalidate_at(Instant::now())
    }
    fn drop_resized(&mut self) -> bool {
        let mut changed = false;
        for i in (0..self.shown.len()).rev() {
            let p = &self.shown[i];
            if !unsafe { DwmQueryThumbnailSourceSize(p.id) }.is_ok_and(|size| (size.cx, size.cy) == p.source_size) {
                let old = self.shown.swap_remove(i);
                self.drop_pic(old);
                changed = true;
            }
        }
        changed
    }
    fn invalidate_at(&mut self, now: Instant) -> bool {
        let changed = self.drop_resized();
        if changed {
            self.wanted.clear();
        } else if self.retry.on_event.is_some_and(|at| now >= at) {
            // A missing registration has no Pic to query. Reuse the normal apply path
            // so neighbouring thumbnails stay registered and keep their current positions.
            self.retry.on_event = None;
            self.retry.at = Some(now);
            return true;
        }
        changed
    }
    /// Drop the composition device so the next preview builds a fresh one after a display or DWM reset.
    pub fn recover(&mut self) {
        self.clear();
        self.tree = None;
    }
    /// Fit windows into their places, in pixels. Returns the next deadline for missing thumbnails only.
    pub fn show(&mut self, list: &[(isize, Rect)], radius: f32) -> Option<Instant> {
        self.show_at(list, radius, Instant::now())
    }
    fn show_at(&mut self, list: &[(isize, Rect)], radius: f32, now: Instant) -> Option<Instant> {
        if !self.healthy() {
            self.recover();
        }
        // Moving a dragged preview must not register a refused window on every mouse move.
        if !self.wanted.iter().map(|p| p.0).eq(list.iter().map(|p| p.0)) {
            self.retry = Retry::default();
        } else if self.retry.at.is_none_or(|at| now < at) && self.wanted == list {
            return self.retry.at;
        }
        let attempt = self.retry.at.map_or(self.retry.attempts == 0, |at| now >= at);
        // Resize notifications are coalesced while the overlay waits for this
        // deadline. Refresh stale neighbours without restarting the retry budget.
        if attempt && self.retry.at.is_some() {
            self.drop_resized();
        }
        // Rebuilding the device below must not restart the retry budget for the same windows.
        let attempts = self.retry.attempts;
        self.apply(list, radius, true, attempt);
        let mut rebuilt = false;
        loop {
            let ok = self.tree.as_ref().is_none_or(|t| unsafe { t.dev.Commit() }.is_ok());
            match after_commit(ok, rebuilt) {
                Recovery::Done => break,
                Recovery::Rebuild => {
                    rebuilt = true;
                    self.recover();
                    self.apply(list, radius, true, true);
                }
                Recovery::Plain => {
                    self.recover();
                    self.apply(list, radius, false, true);
                    break;
                }
            }
        }
        self.wanted.clear();
        self.wanted.extend_from_slice(list);
        if self.shown.len() == list.len() {
            self.retry = Retry::default();
        } else if attempt || rebuilt {
            self.retry.attempts = attempts;
            self.retry.failed(now);
        }
        self.retry.at
    }
    fn apply(&mut self, list: &[(isize, Rect)], radius: f32, rounded: bool, attempt: bool) {
        let mut old = std::mem::take(&mut self.shown);
        for (source, at) in list {
            // Starting over makes it blink, so one that has only moved is moved. Rounding to whole
            // pixels may have changed its size by one.
            if let Some(i) = old.iter().position(|p| p.source == *source) {
                let mut p = old.remove(i);
                if p.at == *at || ((p.at.w - at.w).abs() < 1.5 && (p.at.h - at.h).abs() < 1.5 && p.move_to(*at).is_ok()) {
                    self.shown.push(p);
                    continue;
                }
                self.drop_pic(p);
            } else if !attempt {
                continue;
            }
            let pic = self.add(*source, *at, radius, rounded);
            self.shown.extend(pic);
        }
        for p in old {
            self.drop_pic(p);
        }
    }
    /// While the popover moves, never leave an old thumbnail under another window's title.
    pub fn hide_stale(&mut self, list: &[(isize, Rect)]) {
        self.retry = Retry::default();
        self.wanted.clear();
        let mut changed = false;
        for i in (0..self.shown.len()).rev() {
            let p = &self.shown[i];
            if !list.contains(&(p.source, p.at)) {
                let p = self.shown.swap_remove(i);
                changed |= p.page.is_some();
                self.drop_pic(p);
            }
        }
        if let Some(t) = &self.tree {
            if !t.valid() || (changed && unsafe { t.dev.Commit() }.is_err()) {
                self.tree = None;
                for p in std::mem::take(&mut self.shown) {
                    self.drop_pic(p);
                }
            }
        }
    }
    pub fn clear(&mut self) {
        self.hide_stale(&[]);
    }
    fn drop_pic(&self, p: Pic) {
        unsafe {
            let _ = DwmUnregisterThumbnail(p.id);
            if let (Some(v), Some(t)) = (p.page, &self.tree) {
                let _ = t.host.RemoveVisual(&v);
            }
        }
    }
    fn add(&mut self, src: isize, at: Rect, radius: f32, rounded: bool) -> Option<Pic> {
        let win = self.win;
        let source = HWND(src as _);
        unsafe {
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 {
                let _ = DwmUnregisterThumbnail(plain);
                return None;
            }
            let source_size = (size.cx, size.cy);
            let (w, h) = (size.cx as f32, size.cy as f32);
            let k = (at.w / w).min(at.h / h).min(1.0);
            let q = at.center((w * k).round().max(1.0), (h * k).round().max(1.0));
            let q = rect(q.x.round(), q.y.round(), q.w, q.h);
            let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
            if rounded {
                if let (Some(f), Some(t)) = (shared(), self.tree()) {
                    const ENABLE_3D: u32 = 0x400_0000;
                    // Windows makes it small. Shrunk by the compositor, text loses whole rows of pixels.
                    let p = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                        rcDestination: RECT { left: 0, top: 0, right: q.w as i32, bottom: q.h as i32 },
                        rcSource: whole,
                        opacity: 255,
                        fVisible: true.into(),
                        ..Default::default()
                    };
                    let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
                    if f(win, source, 2, &p, t.dev.as_raw(), &mut v, &mut id).is_ok() && !v.is_null() {
                        let v = IUnknown::from_raw(v);
                        if let Ok(page) = place(t, &v, q, radius) {
                            let _ = DwmUnregisterThumbnail(plain);
                            return Some(Pic { source: src, source_size, at, fills: q, id, page: Some(page) });
                        }
                        let _ = DwmUnregisterThumbnail(id);
                    }
                }
            }
            let p = Pic { source: src, source_size, at, fills: q, id: plain, page: None };
            if p.put().is_err() {
                self.drop_pic(p);
                return None;
            }
            Some(p)
        }
    }
}

impl Pic {
    fn move_to(&mut self, at: Rect) -> Result<()> {
        let q = at.center(self.fills.w, self.fills.h);
        // Between two pixels it would be blurred.
        self.fills = rect(q.x.round(), q.y.round(), q.w, q.h);
        self.at = at;
        self.put()
    }
    fn put(&self) -> Result<()> {
        let q = self.fills;
        unsafe {
            match &self.page {
                Some(v) => v.SetTransform2(&Matrix3x2::translation(q.x, q.y)),
                None => {
                    let to = RECT { left: q.x as i32, top: q.y as i32, right: q.right() as i32, bottom: q.bottom() as i32 };
                    let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION, rcDestination: to, fVisible: true.into(), ..Default::default() };
                    DwmUpdateThumbnailProperties(self.id, &p)
                }
            }
        }
    }
}

fn place(t: &Tree, v: &IUnknown, at: Rect, radius: f32) -> Result<IDCompositionVisual2> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        let clip = t.dev.CreateRectangleClip()?;
        clip.SetLeft2(0.0)?;
        clip.SetTop2(0.0)?;
        clip.SetRight2(at.w)?;
        clip.SetBottom2(at.h)?;
        clip.SetTopLeftRadiusX2(radius)?;
        clip.SetTopLeftRadiusY2(radius)?;
        clip.SetTopRightRadiusX2(radius)?;
        clip.SetTopRightRadiusY2(radius)?;
        clip.SetBottomLeftRadiusX2(radius)?;
        clip.SetBottomLeftRadiusY2(radius)?;
        clip.SetBottomRightRadiusX2(radius)?;
        clip.SetBottomRightRadiusY2(radius)?;
        let page = t.dev.CreateVisual()?;
        page.SetTransform2(&Matrix3x2::translation(at.x, at.y))?;
        page.SetClip(&clip)?;
        page.AddVisual(&v, false, None)?;
        t.host.AddVisual(&page, false, None)?;
        Ok(page)
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_windows_event_rechecks_a_missing_picture_without_restarting_the_burst() {
        let mut thumbs = Thumbs::new(0);
        let t = Instant::now();
        let card = [(0, rect(0., 0., 100., 80.))];
        for ms in [0, 80, 320, 1040] {
            thumbs.show_at(&card, 9., t + Duration::from_millis(ms));
        }
        assert!(thumbs.shown.is_empty());
        assert!(thumbs.shows(&card));
        let late = t + Duration::from_secs(2);
        assert!(thumbs.invalidate_at(late), "a later window event never gives the refused card another chance");
        assert!(!thumbs.shows(&card));
        assert_eq!(thumbs.show_at(&card, 9., late), None);
        assert!(thumbs.shows(&card));
        assert!(!thumbs.invalidate_at(late + Duration::from_secs(4)));
        assert!(thumbs.invalidate_at(late + Duration::from_secs(5)));
        thumbs.clear();
        assert!(!thumbs.invalidate_at(late + Duration::from_secs(10)));
    }

    #[test]
    fn refused_thumbnails_retry_only_at_bounded_deadlines() {
        // Null source and destination cannot register with DWM; no live desktop window is involved.
        let mut thumbs = Thumbs::new(0);
        let t = Instant::now();
        let card = [(0, rect(0., 0., 100., 80.))];
        let moved = [(0, rect(7., 3., 100., 80.))];
        let at = |ms| t + Duration::from_millis(ms);
        assert_eq!(thumbs.show_at(&card, 9., t), Some(at(80)));
        assert!(!thumbs.shows(&card));
        assert_eq!(thumbs.show_at(&card, 9., at(40)), Some(at(80)));
        assert_eq!(thumbs.show_at(&moved, 9., at(60)), Some(at(80)));
        assert_eq!(thumbs.show_at(&moved, 9., at(80)), Some(at(320)));
        assert_eq!(thumbs.show_at(&moved, 9., at(320)), Some(at(1040)));
        assert_eq!(thumbs.show_at(&moved, 9., at(1040)), None);
        assert!(thumbs.shows(&moved));
        assert_eq!(thumbs.show_at(&card, 9., at(1200)), None);
        thumbs.recover();
        assert_eq!(thumbs.show_at(&card, 9., at(1300)), Some(at(1380)));
        thumbs.clear();
        assert_eq!(thumbs.show_at(&[], 9., at(1400)), None);
        assert!(thumbs.shows(&[]));
    }

    #[test]
    #[ignore = "requires an interactive Windows compositor"]
    fn live_thumbnail_survives_a_refused_neighbor_and_its_replacement() -> Result<()> {
        use windows::Win32::UI::WindowsAndMessaging::*;

        struct Hidden(HWND);
        impl Hidden {
            fn id(&self) -> isize {
                (self.0).0 as isize
            }
            fn new(side: i32) -> Result<Self> {
                unsafe {
                    let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
                    CreateWindowExW(ex, w!("STATIC"), None, WS_POPUP, 0, 0, side, side, None, None, None, None).map(Self)
                }
            }
        }
        impl Drop for Hidden {
            fn drop(&mut self) {
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }
        let host = Hidden::new(400)?;
        let ready = Hidden::new(200)?;
        let replacement = Hidden::new(240)?;
        // DWM uses a stock placeholder for a window which has never been shown.
        unsafe {
            SetWindowPos(replacement.0, None, -30000, -30000, 240, 240, SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
            DwmFlush()?;
        }
        let mut thumbs = Thumbs::new(host.id());
        // Simulate a target that becomes available only after the initial retries:
        // the same source HWND and card must recover without reopening the panel.
        let card = [(ready.id(), rect(0., 0., 100., 80.))];
        let mut delayed = Thumbs::new(0);
        let mut now = Instant::now();
        for _ in 0..3 {
            now = delayed.show_at(&card, 9., now).unwrap();
        }
        assert_eq!(delayed.show_at(&card, 9., now), None);
        assert!(delayed.shown.is_empty());
        delayed.win = host.0;
        assert!(delayed.invalidate_at(now));
        assert_eq!(delayed.show_at(&card, 9., now), None);
        assert_eq!(delayed.shown.len(), 1);
        assert!(!delayed.invalidate_at(now + Duration::from_secs(6)));
        drop(delayed);
        let mut list = [(ready.id(), rect(0., 0., 100., 80.)), (0, rect(110., 0., 100., 80.))];
        let retry = thumbs.show(&list, 9.).expect("invalid source should be retried");
        assert_eq!(thumbs.shown.len(), 1);
        let first = thumbs.shown[0].id;
        // During the retry delay the overlay defers resize checks. A healthy
        // neighbour can change shape before the next registration attempt.
        let mixed = [list[0], list[1], (replacement.id(), rect(220., 0., 100., 80.))];
        let mut pending = Thumbs::new(host.id());
        let due = pending.show(&mixed, 9.).unwrap();
        let kept = pending.shown[0].id;
        unsafe {
            SetWindowPos(replacement.0, None, 0, 0, 240, 120, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE)?;
            DwmFlush()?;
        }
        assert_eq!(pending.show_at(&mixed, 9., due), Some(due + Duration::from_millis(240)));
        assert_eq!(pending.shown[0].id, kept);
        assert_eq!(pending.shown[1].fills.h, 50.);
        drop(pending);
        unsafe {
            SetWindowPos(replacement.0, None, 0, 0, 240, 240, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE)?;
            DwmFlush()?;
        }
        let next = thumbs.show_at(&list, 9., retry).unwrap();
        let last = thumbs.show_at(&list, 9., next).unwrap();
        assert!(last > next && next > retry);
        assert_eq!(thumbs.show_at(&list, 9., last), None);
        assert!(thumbs.invalidate_at(last));
        assert_eq!(thumbs.show_at(&list, 9., last), None);
        assert_eq!(thumbs.shown.len(), 1);
        assert_eq!(thumbs.shown[0].id, first);
        list[1].0 = replacement.id();
        assert_eq!(thumbs.show(&list, 9.), None);
        assert_eq!(thumbs.shown.len(), 2);
        assert_eq!(thumbs.shown[0].id, first);
        (list[0].0, list[1].0) = (replacement.id(), ready.id());
        assert_eq!(thumbs.show(&list, 9.), None);
        assert_eq!(thumbs.shown[1].id, first);
        assert_eq!(thumbs.shown[1].at, list[1].1);
        assert!(thumbs.shown[1].fills.x >= list[1].1.x);
        assert!(!thumbs.invalidate_resized());
        unsafe { SetWindowPos(replacement.0, None, 0, 0, 300, 150, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE)? };
        unsafe { DwmFlush()? };
        let size = unsafe { DwmQueryThumbnailSourceSize(thumbs.shown[0].id)? };
        assert_eq!(size.cx, 2 * size.cy);
        assert!(thumbs.invalidate_resized());
        assert_eq!(thumbs.show(&list, 9.), None);
        assert_eq!(thumbs.shown[0].fills.h, 50.);
        assert_eq!(thumbs.shown[1].id, first);
        // One registration can go away even though the device and source window are alive.
        unsafe { DwmUnregisterThumbnail(thumbs.shown[0].id)? };
        assert!(thumbs.healthy());
        assert!(thumbs.invalidate_resized(), "stale registration left under a live title");
        assert!(!thumbs.shows(&list));
        assert_eq!(thumbs.show(&list, 9.), None);
        assert_eq!(thumbs.shown.len(), 2);
        assert_eq!(thumbs.shown[1].id, first);
        assert_eq!(unsafe { DwmQueryThumbnailSourceSize(thumbs.shown[0].id)? }.cx, size.cx);
        thumbs.recover();
        assert_eq!(thumbs.show(&list, 9.), None);
        assert_eq!(thumbs.shown.len(), 2);
        Ok(())
    }

    #[test]
    fn a_partial_reorder_keeps_only_cards_still_under_their_own_title() {
        let mut thumbs = Thumbs::new(0);
        let left = rect(0., 0., 100., 80.);
        let right = rect(108., 0., 100., 80.);
        let card = |source, at| Pic { source, source_size: (100, 80), at, fills: at, id: 0, page: None };
        thumbs.shown = vec![card(1, left), card(2, right)];
        thumbs.wanted = vec![(1, left), (2, right)];
        thumbs.hide_stale(&[(3, left), (2, right)]);
        assert_eq!(thumbs.shown.len(), 1);
        assert_eq!(thumbs.shown[0].source, 2);
        assert!(!thumbs.shows(&[(1, left), (2, right)]));
        thumbs.hide_stale(&[(2, left)]);
        assert!(thumbs.shown.is_empty());
    }

    #[test]
    fn commit_failure_rebuilds_once_then_falls_back_to_plain() {
        assert_eq!(after_commit(true, false), Recovery::Done);
        assert_eq!(after_commit(true, true), Recovery::Done);
        assert_eq!(after_commit(false, false), Recovery::Rebuild);
        assert_eq!(after_commit(false, true), Recovery::Plain);
    }

    #[test]
    fn settled_list_requires_a_healthy_device_and_matching_targets() {
        let a = [(1, rect(0.0, 0.0, 100.0, 60.0))];
        let b = [(2, rect(0.0, 0.0, 100.0, 60.0))];
        assert!(settled(true, &a, &a));
        assert!(!settled(false, &a, &a), "a lost device must rebuild even for the same list");
        assert!(!settled(true, &a, &b));
        assert!(!settled(true, &[], &a));
    }
}
