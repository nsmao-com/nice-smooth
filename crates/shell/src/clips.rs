//! What was copied: keeping it, choosing from it, putting it where the user was writing, and offering
//! a screenshot in the pill.
use crate::app::{file, App, Tick};
use crate::icons::BIG;
use crate::jobs::Copied;
use crate::overlay::Slot;
use crate::state::*;
use crate::surface::Place;
use crate::take::{self, Load};
use crate::ui::Ui;
use crate::views::{clips, topic};
use crate::win;
use smooth_compose::Bitmap;
use smooth_core::config::Island;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::secrets::looks_secret;
use smooth_core::stash::{is_shot, Picture, Sort, Stash, StashKind};
use smooth_platform::image::Pixels;
use smooth_platform::{apps, clipboard, keys, util, wins};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// On its way to where the user was writing.
pub struct Pasting {
    what: Delivery,
    to: isize,
    since: Instant,
    /// Since when that window has the keyboard.
    there: Option<Instant>,
}
enum Delivery {
    Pending { item: StashKind, pid: u32 },
    Ready { pid: u32, sequence: u32 },
    Emoji { id: usize, pid: u32 },
}

impl Pasting {
    /// Revalidate after waiting for the modifier keys. A window handle can be
    /// reused, and another copy can replace the clipboard during that wait.
    fn can_paste(&self, target: Option<u32>, front: isize, ours: bool, current: u32) -> bool {
        matches!(self.what, Delivery::Ready { pid, sequence } if target == Some(pid) && self.to == front && ours && sequence == current)
    }
}

#[test]
fn paste_stops_if_the_destination_or_clipboard_changed() {
    let mut paste = Pasting { what: Delivery::Ready { pid: 10, sequence: 15 }, to: 20, since: Instant::now(), there: None };
    assert!(paste.can_paste(Some(10), 20, true, 15));
    assert!(!paste.can_paste(Some(11), 20, true, 15));
    assert!(!paste.can_paste(None, 20, true, 15));
    assert!(!paste.can_paste(Some(10), 21, true, 15));
    assert!(!paste.can_paste(Some(10), 20, false, 15));
    assert!(!paste.can_paste(Some(10), 20, true, 16));
    paste.what = Delivery::Emoji { id: 1, pid: 10 };
    assert!(!paste.can_paste(Some(10), 20, true, 15));
}

/// The order of the clicks, independent of hover, pinning and new arrivals.
#[derive(Default)]
pub struct Picks {
    ids: Vec<u64>,
    anchor: Option<u64>,
}

impl Picks {
    pub fn clear(&mut self) {
        self.ids.clear();
        self.anchor = None;
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn number(&self, id: u64) -> Option<usize> {
        self.ids.iter().position(|&v| v == id).map(|n| n + 1)
    }

    fn retain(&mut self, visible: &[u64]) {
        self.ids.retain(|id| visible.contains(id));
        if self.anchor.is_some_and(|a| !self.ids.contains(&a)) {
            self.anchor = self.ids.last().copied();
        }
    }

    pub fn choose(&mut self, visible: &[u64], id: u64, range: bool) {
        let Some(end) = visible.iter().position(|&v| v == id) else { return };
        self.retain(visible);
        if range {
            if let Some(start) = self.anchor.and_then(|a| visible.iter().position(|&v| v == a)) {
                for step in 0..=start.abs_diff(end) {
                    let next = visible[if start <= end { start + step } else { start - step }];
                    if !self.ids.contains(&next) {
                        self.ids.push(next);
                    }
                }
                return;
            }
        }
        if let Some(n) = self.number(id) {
            self.ids.remove(n - 1);
            self.anchor = self.ids.last().copied();
        } else {
            self.ids.push(id);
            self.anchor = Some(id);
        }
    }

    pub fn mixed(&self, stash: &Stash) -> bool {
        let mut kinds = self.ids.iter().filter_map(|id| stash.get(*id)).map(|i| matches!(i.kind, StashKind::Text(_) | StashKind::Code { .. }));
        kinds.next().is_some_and(|first| kinds.any(|next| next != first))
    }

    // A single clipboard transaction: never silently discard part of a selection.
    fn contents(&self, stash: &Stash) -> Result<clipboard::Clip, &'static str> {
        let mut text = Vec::new();
        let mut files = Vec::new();
        let missing = "The file was moved or deleted";
        for id in &self.ids {
            match &stash.get(*id).ok_or(missing)?.kind {
                StashKind::Text(s) | StashKind::Code { code: s, .. } => text.push(s.as_str()),
                StashKind::Files(paths) if paths.is_empty() => return Err(missing),
                StashKind::Files(paths) => files.extend_from_slice(paths),
                StashKind::Image(path) => files.push(path.clone()),
            }
        }
        match (text.is_empty(), files.is_empty()) {
            (false, false) => Err("Select text separately from pictures and files"),
            (false, true) => Ok(clipboard::Clip::Text(text.join("\r\n"))),
            (true, false) if self.len() == 1 && matches!(stash.get(self.ids[0]).map(|i| &i.kind), Some(StashKind::Image(_))) => std::fs::read(&files[0]).map(clipboard::Clip::Png).map_err(|_| missing),
            (true, false) if files.iter().all(|p| std::path::Path::new(p).exists()) => Ok(clipboard::Clip::Files(files)),
            _ => Err(missing),
        }
    }
}

#[test]
fn selection_is_ordered_by_click_and_anchored_by_id() {
    let mut picks = Picks::default();
    let visible = [40, 8, 5, 12, 7];
    picks.choose(&visible, 8, false);
    picks.choose(&visible, 7, false);
    picks.choose(&visible, 8, true);
    assert_eq!(picks.ids, [8, 7, 12, 5]);
    picks.choose(&visible, 7, false);
    assert_eq!(picks.number(12), Some(2));
    picks.retain(&[42, 12, 8]);
    assert_eq!(picks.ids, [8, 12]);
    picks.choose(&[42, 12, 8], 42, true);
    assert_eq!(picks.ids, [8, 12, 42]);
    picks.clear();
    picks.choose(&visible, 5, true);
    assert_eq!(picks.ids, [5]);
}

#[test]
fn clipboard_groups_are_complete_and_do_not_add_history_entries() {
    let mut stash = Stash::default();
    for kind in [
        StashKind::Text("hello".into()),
        StashKind::Code { code: "1234".into(), from: String::new() },
        StashKind::Files(vec![env!("CARGO_MANIFEST_DIR").into()]),
        StashKind::Image(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml").into()),
        StashKind::Files(vec![String::new()]),
    ] {
        stash.push(kind, 0, None);
    }
    let batch = |ids: &[u64]| Picks { ids: ids.to_vec(), anchor: None }.contents(&stash);
    for (ids, mixed) in [([2, 1], false), ([4, 3], false), ([4, 1], true)] {
        assert_eq!(Picks { ids: ids.into(), anchor: None }.mixed(&stash), mixed);
    }
    assert!(matches!(batch(&[2, 1]), Ok(clipboard::Clip::Text(t)) if t == "1234\r\nhello"));
    assert!(matches!(batch(&[4, 3]), Ok(clipboard::Clip::Files(p)) if p.len() == 2 && p[0].ends_with("Cargo.toml")));
    for ids in [&[1, 3], &[4, 5], &[1, 99]] {
        assert!(batch(ids).is_err());
    }
    assert_eq!(stash.items.len(), 5);
}

fn paste_target(to: isize) -> Option<u32> {
    if to == 0 || !wins::exists(to) {
        return None;
    }
    let pid = wins::pid(util::hwnd(to));
    (pid != 0 && !wins::is_shell(pid) && (!wins::elevated(pid) || wins::elevated(std::process::id()))).then_some(pid)
}

/// Use the same filtered, pinned-first order as the panel, not the underlying history.
fn numbered_clip(st: &State, k: VIRTUAL_KEY) -> Option<u64> {
    if st.peek || st.sort == Sort::Emoji || !st.picks.is_empty() || !(VK_1.0..=VK_9.0).contains(&k.0) {
        return None;
    }
    st.clips.get((k.0 - VK_1.0) as usize).copied()
}

#[test]
fn clipboard_numbers_follow_filtered_order_without_disturbing_selections() {
    let mut st = crate::ui::tests::state();
    st.clips = vec![22, 6, 41, 30, 11, 2, 3, 4, 79, 5];
    st.drafts.insert(Field::Clips, TextBox::new("report"));
    st.selected = 3;
    assert_eq!(numbered_clip(&st, VK_1), Some(22));
    assert_eq!(numbered_clip(&st, VK_9), Some(79));
    assert_eq!(numbered_clip(&st, VK_0), None);
    st.clips.truncate(1);
    assert_eq!(numbered_clip(&st, VK_2), None);
    st.picks.choose(&st.clips, 22, false);
    assert_eq!(numbered_clip(&st, VK_1), None);
    st.picks.clear();
    st.peek = true;
    assert_eq!(numbered_clip(&st, VK_1), None);
    st.peek = false;
    st.sort = Sort::Emoji;
    assert_eq!(numbered_clip(&st, VK_1), None);
}

fn clip_step(st: &State, k: VIRTUAL_KEY, ctrl: bool) -> Option<usize> {
    let (n, row) = match st.sort {
        Sort::Pictures => (st.clips.len(), clips::COLS),
        Sort::Emoji => (st.emoji.results.len(), clips::EMOJI_COLS),
        _ => (st.clips.len(), 1),
    };
    let last = n.saturating_sub(1);
    let at = st.selected.min(last);
    Some(match k {
        VK_UP if at >= row => at - row,
        // The last row may be a short one.
        VK_DOWN if at / row < last / row => (at + row).min(last),
        VK_UP | VK_DOWN => at,
        VK_LEFT if row > 1 => at.saturating_sub(1),
        VK_RIGHT if row > 1 => (at + 1).min(last),
        VK_PRIOR => at.saturating_sub(row * clips::PAGE),
        VK_NEXT => (at + row * clips::PAGE).min(last),
        VK_HOME if ctrl => 0,
        VK_END if ctrl => last,
        _ => return None,
    })
}

#[test]
fn emoji_grid_follows_keys_without_replacing_the_clip_query() {
    let mut st = crate::ui::tests::state();
    st.drafts.insert(Field::Clips, TextBox::new("invoice"));
    st.sort = Sort::Emoji;
    st.find_emoji();
    for (key, expected) in [(VK_RIGHT, 1), (VK_DOWN, 11), (VK_LEFT, 10), (VK_UP, 0), (VK_NEXT, 60), (VK_PRIOR, 0)] {
        st.selected = clip_step(&st, key, false).unwrap();
        assert_eq!(st.selected, expected);
    }
    st.selected = 1889;
    assert_eq!(clip_step(&st, VK_DOWN, false), Some(1897));
    st.drafts.insert(st.clip_field(), TextBox::new("点赞"));
    st.find_emoji();
    assert_eq!(st.emoji.item(st.emoji.results[st.selected]).glyph, "👍");
    assert_eq!(clip_step(&st, VK_RIGHT, false), Some(0));
    st.sort = Sort::Files;
    assert_eq!(st.draft(st.clip_field()), "invoice");
    assert_eq!(clip_step(&st, VK_RIGHT, false), None);
    st.sort = Sort::Emoji;
    assert_eq!(st.draft(st.clip_field()), "点赞");
    assert_eq!(clip_step(&st, VK_DELETE, false), None);
}

/// On the pointer, on its way into another program.
pub struct Taking {
    id: u64,
    /// What hangs on the pointer, and how large.
    look: Rc<Bitmap>,
    pub size: (f32, f32),
    /// The picture itself, if it is one.
    face: Option<Rc<Bitmap>>,
    pub at: (i32, i32),
    when: Instant,
    /// How fast it goes to the right, in pixels a second, and how far it leans for that.
    speed: f32,
    lean: f32,
}
/// A picture that is about to fly into the pill, and from where.
pub struct Flight {
    pub picture: Rc<Bitmap>,
    pub at: (i32, i32),
    pub width: f32,
    /// It has not been seen yet.
    pub fresh: bool,
}
/// How long a screenshot stays after somebody looked at it, and after a drag that came to nothing.
const LINGER: Duration = Duration::from_millis(2500);
const AGAIN: Duration = Duration::from_secs(5);
/// The Snipping Tool tells about its screenshot too.
pub(crate) const SNIPPING: &str = "Microsoft.ScreenSketch_";
/// How many large pictures stay in memory while the list is open.
const LARGE: usize = 12;

/// What would stay forever: pictures whose list was lost, and files that were only half written.
pub fn sweep(stash: &Stash) {
    // Nothing at all on the list can also mean that it could not be read this time.
    let names = (!stash.items.is_empty()).then(|| smooth_core::stash::names(&stash.items));
    util::thread("sweep", move || {
        smooth_core::store::tidy(&util::data_dir());
        let Some(names) = names else { return };
        for p in smooth_core::stash::strays(&file("stash"), &names, &file("stash.bad"), std::time::SystemTime::now()) {
            for f in std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()) {
                if f.extension().is_some_and(|e| e == "png" || e == "tmp") {
                    let _ = std::fs::remove_file(f);
                }
            }
            // A folder with anything else in it stays.
            let _ = if p.is_dir() { std::fs::remove_dir(&p) } else { std::fs::remove_file(&p) };
        }
    });
}

impl App {
    /// Is this text to be on the list?
    fn remembers(&self, t: &str) -> bool {
        let f = &self.st.cfg.feeds;
        f.clipboard && !(f.skip_secrets && looks_secret(t))
    }
    /// Something was copied somewhere.
    pub fn copied(&mut self, c: Copied) {
        // A code that was just offered is already there.
        if let (StashKind::Text(t), Some(code)) = (&c.kind, &self.st.code) {
            if *t == code.digits {
                return;
            }
        }
        if !self.remembers(if let StashKind::Text(t) = &c.kind { t } else { "" }) {
            return;
        }
        let shot = c.picture.is_some_and(|p| p.shot);
        // Its editor copies after every stroke. Only the last version is worth keeping.
        let front = wins::foreground();
        let editing = shot && self.st.wins.iter().any(|w| w.hwnd == front && is_shot(&w.exe, None));
        if let Some(old) = self.sketch.take().filter(|_| editing) {
            if self.st.stash.items.first().is_some_and(|i| i.id == old && !i.pinned && i.kind != c.kind) {
                let gone = self.st.stash.remove(old);
                self.forget_pictures(gone);
            }
        }
        self.keep_as(c.kind, c.picture);
        let Some(id) = self.st.stash.items.first().map(|i| i.id) else { return };
        if editing {
            self.sketch = Some(id);
        } else if let Some(p) = c.small.filter(|_| shot) {
            self.offer(id, p);
        } else if !shot {
            // Only after the clipboard filters accepted it. No text, path or thumbnail.
            self.confirm_copy();
        }
    }
    /// A download is complete: offer it, to be opened or dragged away.
    pub fn downloaded(&mut self, d: smooth_platform::downloads::Download) {
        if !self.st.cfg.alerts.downloads || self.quiet() || !self.st.cfg.alerts.in_pill {
            return;
        }
        // Only what is in the list can be dragged out of it.
        if self.st.cfg.feeds.clipboard {
            self.keep(StashKind::Files(vec![d.path.clone()]));
        }
        let name = std::path::Path::new(&d.path).file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.say(&name, &format!("{} · {}", tr("Downloaded"), crate::ui::bytes(d.bytes)));
        if let Some(t) = &mut self.st.toast {
            t.to = To::File(d.path);
        }
    }
    pub fn keep(&mut self, k: StashKind) {
        self.keep_as(k, None);
    }
    fn keep_as(&mut self, k: StashKind, p: Option<Picture>) {
        let gone = self.st.stash.push(k, util::now(), p);
        self.forget_pictures(gone);
    }
    /// The list has changed, and these pictures are no longer in it.
    pub fn forget_pictures(&mut self, gone: Vec<String>) {
        let ours = file("stash");
        for p in gone {
            let path = std::path::Path::new(&p);
            if path.starts_with(&ours) {
                let mut icons = self.st.icons.borrow_mut();
                icons.remove(&format!("preview:{p}"));
                icons.remove(&format!("{BIG}{p}"));
                let _ = std::fs::remove_file(path);
                // Its folder goes with it; one that is not empty stays by itself.
                if let Some(dir) = path.parent().filter(|d| *d != ours) {
                    let _ = std::fs::remove_dir(dir);
                }
            }
        }
        if self.st.shot.is_some_and(|s| self.st.stash.get(s.id).is_none()) {
            self.drop_shot();
        }
        if self.st.qr.as_ref().is_some_and(|s| self.st.stash.get(s.source).is_none()) {
            self.qr_back();
        }
        if self.panel() == Some(&What::Clips) {
            self.list_clips();
        } else if !self.st.picks.is_empty() {
            self.st.picks.retain(&self.st.stash.items.iter().map(|i| i.id).collect::<Vec<_>>());
        }
        self.unsaved.stash = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    /// Let go of what is more or older than the settings allow. Not at once when the setting changes:
    /// whoever slips on the way to another choice has a moment to put it right.
    pub fn expire_clips(&mut self) {
        if let Some(gone) = self.st.stash.tidy(util::now(), self.st.cfg.feeds.forget_days) {
            self.forget_pictures(gone);
        }
    }
    /// Large pictures come in one by one while somebody goes through the list.
    pub fn thin_out(&mut self) {
        let shot = self.st.shot.and_then(|s| Some(format!("{BIG}{}", self.st.stash.get(s.id)?.face()?)));
        let open = matches!(self.panel(), Some(What::Clips | What::Shot));
        let mut icons = self.st.icons.borrow_mut();
        let n = icons.keys().filter(|k| k.starts_with(BIG)).count();
        if !open && n > 0 || n > LARGE {
            icons.retain(|k, _| !k.starts_with(BIG) || shot.as_ref() == Some(k));
        }
    }

    // The list.

    /// Look up what the list shows, and stay with what was selected.
    pub fn list_clips(&mut self) {
        let st = &mut self.st;
        // A clipboard update must not move the selected emoji.
        if st.sort == Sort::Emoji {
            return;
        }
        let on = st.clips.get(st.selected).copied();
        st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
        st.picks.retain(&st.clips);
        let at = on.and_then(|o| st.clips.iter().position(|c| *c == o));
        st.selected = at.unwrap_or(st.selected.min(st.clips.len().saturating_sub(1)));
        self.dirty |= topic::LISTS;
    }
    pub fn open_clips(&mut self) {
        self.st.drafts.insert(Field::Clips, TextBox::default());
        self.st.drafts.remove(&Field::Emoji);
        self.st.emoji.group = 0;
        self.st.now = util::local_now();
        self.sort_clips(Sort::All);
    }
    pub fn sort_clips(&mut self, s: Sort) {
        self.set_field(Some(if s == Sort::Emoji { Field::Emoji } else { Field::Clips }));
        self.st.sort = s;
        self.first_clip();
    }
    pub fn peek(&mut self) {
        self.st.picks.clear();
        self.st.peek = !self.st.peek && !self.st.clips.is_empty();
        // The list comes back where it was left.
        self.reveal = true;
        self.dirty |= topic::VIEW;
    }
    /// Another list: begin at its top.
    pub fn first_clip(&mut self) {
        self.st.picks.clear();
        self.st.peek = false;
        self.st.clips.clear();
        if self.st.sort == Sort::Emoji {
            self.st.find_emoji();
        } else {
            self.list_clips();
            self.st.selected = self.st.newest();
        }
        self.reveal = true;
        self.dirty |= topic::VIEW;
    }
    /// The pointer has moved: what it is on is selected.
    pub fn point_clip(&mut self) {
        if self.panel() != Some(&What::Clips) || self.shown.menu.is_some() {
            return;
        }
        let Some((h, slot, Some(place @ Place::Body(_)))) = self.hover else { return };
        let Some((spot, _)) = self.screens.iter().find(|s| s.input == h).and_then(|s| s.spot(slot, place)) else { return };
        let index = match spot.act {
            Act::Paste(id) => self.st.clips.iter().position(|c| *c == id),
            Act::InsertEmoji(id) => self.st.emoji.results.iter().position(|c| *c == id),
            _ => None,
        };
        if let Some(i) = index.filter(|i| *i != self.st.selected) {
            self.st.selected = i;
            self.dirty |= topic::VIEW;
        }
    }
    fn picking(&self) -> bool {
        if self.st.qr.is_some() || self.st.private_previews(self.st.monitor) || self.shown.menu.is_some() {
            return false;
        }
        match self.panel() {
            Some(What::Clips) => !self.st.peek && self.st.sort != Sort::Emoji,
            Some(What::Home) => crate::views::home::tab(&self.st) == Some(Tab::Stash),
            _ => false,
        }
    }

    pub fn pick_clip(&mut self, id: u64, range: bool) {
        if !self.picking() {
            return;
        }
        self.show_focus(None);
        if self.panel() == Some(&What::Home) {
            self.set_field(None);
            let visible: Vec<_> = self.st.stash.items.iter().map(|i| i.id).collect();
            self.st.picks.choose(&visible, id, range);
        } else {
            self.st.picks.choose(&self.st.clips, id, range);
        }
        self.dirty |= topic::VIEW;
    }

    /// The keyboard in the list; `false` when the key means nothing there.
    pub fn clips_key(&mut self, k: VIRTUAL_KEY, ctrl: bool, repeat: bool) -> bool {
        if !self.st.picks.is_empty() && self.focus.is_none() && self.picking() && matches!(self.st.field, None | Some(Field::Clips)) {
            let copy = k == VK_C && ctrl && self.st.field.and_then(|f| self.st.drafts.get(&f)).is_none_or(|t| t.selected().is_empty());
            if copy || k == VK_RETURN {
                self.deliver_picks(!ctrl);
                return true;
            }
        }
        if self.st.qr.is_some() || self.panel() != Some(&What::Clips) || self.focus.is_some() || self.shown.menu.is_some() || self.st.private_previews(self.st.monitor) {
            return false;
        }
        if ctrl && (VK_1.0..=VK_9.0).contains(&k.0) && ![VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(win::held) {
            self.key_used = true;
            if !repeat {
                if let Some(id) = numbered_clip(&self.st, k) {
                    self.act(Act::Paste(id), self.keyboard());
                }
            }
            return true;
        }
        if let Some(to) = clip_step(&self.st, k, ctrl) {
            self.st.selected = to;
            self.reveal = true;
            self.dirty |= topic::VIEW;
            return true;
        }
        if k == VK_TAB && ctrl {
            let i = Sort::ALL.iter().position(|s| *s == self.st.sort).unwrap_or(0);
            self.sort_clips(Sort::ALL[(i + 1) % Sort::ALL.len()]);
            return true;
        }
        if self.st.sort == Sort::Emoji {
            if k == VK_RETURN {
                if let Some(&id) = self.st.emoji.results.get(self.st.selected) {
                    self.insert_emoji(id);
                }
            }
            return k == VK_RETURN;
        }
        let Some(&id) = self.st.clips.get(self.st.selected) else { return false };
        let text = self.st.drafts.get(&Field::Clips);
        let act = match k {
            VK_RETURN if ctrl => Act::StashCopy(id),
            VK_RETURN => Act::Paste(id),
            VK_P if ctrl => Act::StashPin(id),
            VK_SPACE if !ctrl && self.st.draft(Field::Clips).is_empty() => Act::Peek,
            // These belong to the text of the search as long as they can do something there.
            VK_C if ctrl && text.is_none_or(|t| t.selected().is_empty()) => Act::StashCopy(id),
            VK_DELETE if text.is_none_or(|t| t.selected().is_empty() && t.caret == t.len()) => Act::StashDelete(id),
            _ => return false,
        };
        // Not also a character for the search.
        self.key_used = k == VK_SPACE;
        self.act(act, self.keyboard());
        true
    }

    // Using it.

    pub fn deliver_picks(&mut self, paste: bool) {
        if !self.picking() || self.st.picks.is_empty() || self.run.hands_off {
            return;
        }
        let clip = match self.st.picks.contents(&self.st.stash) {
            Ok(clip) => clip,
            Err(reason) => return self.say(tr("Stash"), tr(reason)),
        };
        let to = self.before();
        let target = paste.then(|| paste_target(to)).flatten().filter(|&pid| pid != std::process::id());
        // A combination can contain login codes. Keep it out of both histories and cloud sync.
        let written = match &clip {
            clipboard::Clip::Text(text) => clipboard::write_secret(self.link_host(), text),
            _ => clipboard::write(self.link_host(), &clip),
        };
        if !written {
            return self.say(tr("Stash"), tr("Windows did not allow it"));
        }
        let Some(pid) = target else {
            self.close(true);
            return self.say(tr("Copied"), if paste { tr("Ctrl+V puts it where you want it") } else { "" });
        };
        let sequence = clipboard::sequence();
        self.close(false);
        if paste_target(to) != Some(pid) || clipboard::owner() != self.link_host() {
            return;
        }
        wins::activate(to);
        // A combined paste may include codes. Require focus from the first tick.
        let now = Instant::now();
        self.pasting = Some(Pasting { what: Delivery::Ready { pid, sequence }, to, since: now, there: Some(now) });
        self.later(Tick::Paste, 0);
    }

    /// Put it on the clipboard, if it is still there.
    fn put(&mut self, k: &StashKind) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        let clip = match k {
            StashKind::Code { code, .. } => return clipboard::write_secret(self.link_host(), code),
            StashKind::Text(t) => Some(clipboard::Clip::Text(t.clone())),
            StashKind::Files(f) => Some(f.iter().filter(|f| std::path::Path::new(f).exists()).cloned().collect::<Vec<_>>()).filter(|f| !f.is_empty()).map(clipboard::Clip::Files),
            StashKind::Image(p) => std::fs::read(p).ok().map(clipboard::Clip::Png),
        };
        match clip {
            Some(c) => clipboard::write(self.link_host(), &c),
            None => {
                self.say(tr("It is no longer there"), tr("The file was moved or deleted"));
                false
            }
        }
    }
    pub fn copy_item(&mut self, id: u64) {
        let Some(k) = self.st.stash.get(id).map(|i| i.kind.clone()) else { return };
        if self.put(&k) {
            self.keep(k);
            self.close(true);
            self.say(tr("Copied"), "");
        }
    }
    pub fn read_qr(&mut self, source: u64) {
        if self.st.qr.is_some() || !matches!(self.panel(), Some(What::Clips | What::Shot | What::Home)) || self.st.private_previews(self.st.monitor) {
            return;
        }
        let Some(StashKind::Image(path)) = self.st.stash.get(source).map(|item| &item.kind) else { return };
        let path = path.clone();
        if self.panel() == Some(&What::Shot) {
            if self.st.shot.is_none_or(|s| s.id != source) {
                return;
            }
            // Keep an explicitly requested result open when the pointer leaves the screenshot.
            let from = self.shown.panel.as_ref().map(|p| p.from);
            self.open(What::Shot, None, from);
        } else {
            if self.panel() == Some(&What::Home) {
                self.open(What::Clips, None, None);
            }
            if let Some(n) = self.st.clips.iter().position(|id| *id == source) {
                self.st.selected = n;
            }
        }
        self.show_focus(None);
        self.set_field(None);
        let turn = crate::jobs::read_qr(&self.link, path);
        self.st.picks.clear();
        self.st.qr = Some(QrScan { source, turn, result: None, copied: None });
        self.dirty |= topic::VIEW;
    }
    pub fn qr_back(&mut self) {
        if self.st.qr.take().is_some() {
            self.show_focus(None);
            if self.panel() == Some(&What::Clips) && !self.st.private_previews(self.st.monitor) {
                self.set_field(Some(Field::Clips));
                self.reveal = true;
            }
            self.dirty |= topic::VIEW;
        }
    }
    /// Text was read from a picture.
    pub fn words(&mut self, found: Result<String, String>) {
        match found {
            Ok(t) if t.is_empty() => self.say(tr("No text in this picture"), ""),
            Ok(t) => {
                if self.copy(&t) {
                    self.say(tr("Text copied"), &t.split_whitespace().take(30).collect::<Vec<_>>().join(" "));
                    if self.remembers(&t) {
                        self.keep(StashKind::Text(t));
                    }
                }
            }
            Err(e) => self.say(tr("Windows could not read this picture"), &e),
        }
    }
    /// Copy it, go back to the window the user was in, and press Ctrl+V there.
    pub fn paste(&mut self, id: u64) {
        let Some(k) = self.st.stash.get(id).map(|i| i.kind.clone()) else { return };
        let to = self.before();
        // Windows does not pass keys on to a program that may do more than we may.
        let Some(pid) = paste_target(to).filter(|p| *p != std::process::id() && !self.run.hands_off) else {
            return self.copy_item(id);
        };
        // Moving up is for when nobody is looking any more.
        self.close(false);
        self.keep(k.clone());
        self.pasting = Some(Pasting { what: Delivery::Pending { item: k, pid }, to, since: Instant::now(), there: None });
        self.later(Tick::Paste, 0);
    }
    pub fn insert_emoji(&mut self, id: usize) {
        if self.run.hands_off || self.panel() != Some(&What::Clips) || self.st.sort != Sort::Emoji || !self.st.emoji.results.contains(&id) || self.st.private_previews(self.st.monitor) {
            return;
        }
        let to = self.before();
        let Some(pid) = paste_target(to).filter(|p| *p != std::process::id()) else {
            return self.say(tr("Emoji"), tr("Select a text field first"));
        };
        self.close(false);
        wins::activate(to);
        self.pasting = Some(Pasting { what: Delivery::Emoji { id, pid }, to, since: Instant::now(), there: None });
        self.later(Tick::Paste, 0);
    }
    /// The next step on the way. It waits for the keys that chose it to be released: an Enter that is
    /// still down would repeat in the other window, and in a chat that sends the message.
    pub fn go_on_pasting(&mut self) {
        let Some(mut p) = self.pasting.take() else { return };
        if let Delivery::Pending { ref item, pid } = p.what {
            if paste_target(p.to) != Some(pid) || !self.put(item) {
                return;
            }
            p.what = Delivery::Ready { pid, sequence: clipboard::sequence() };
            wins::activate(p.to);
        }
        if let Delivery::Ready { sequence, .. } = p.what {
            if clipboard::sequence() != sequence || clipboard::owner() != self.link_host() || keys::pasting_by_hand() {
                return;
            }
        }
        if p.since.elapsed() > Duration::from_secs(3) || !wins::exists(p.to) {
            if matches!(p.what, Delivery::Emoji { .. }) {
                return self.say(tr("Emoji"), tr("Select a text field first"));
            }
            return self.say(tr("Copied"), tr("Ctrl+V puts it where you want it"));
        }
        if wins::foreground() != p.to {
            // Allow the initial handoff, never resume a paste after focus moved away.
            if p.there.is_some() {
                return;
            }
        } else if keys::pasting_by_hand() {
            // The user was quicker. It is on the clipboard already, so pressing it again would paste it twice.
            return;
        } else {
            let there = *p.there.get_or_insert_with(Instant::now);
            // The window needs a moment to give the keyboard to the field that had it.
            if !keys::busy() && there.elapsed() >= Duration::from_millis(30) {
                if let Delivery::Emoji { id, pid } = p.what {
                    if paste_target(p.to) == Some(pid) && wins::foreground() == p.to && keys::insert_emoji(self.st.emoji.item(id).glyph) {
                        self.st.emoji.remember(id);
                    } else {
                        self.say(tr("Emoji"), tr("Windows did not allow it"));
                    }
                    return;
                }
                if p.can_paste(paste_target(p.to), wins::foreground(), clipboard::owner() == self.link_host(), clipboard::sequence()) {
                    keys::paste();
                }
                return;
            }
        }
        self.pasting = Some(p);
        self.after(Tick::Paste, 12);
    }

    // A screenshot on offer.

    fn offer(&mut self, id: u64, p: Pixels) {
        if !self.st.cfg.alerts.shots || self.game || self.quiet() {
            return;
        }
        let Some(path) = self.st.stash.get(id).and_then(|i| i.face()).map(str::to_string) else { return };
        let now = Instant::now();
        if !self.shots.accept(id, now) {
            return;
        }
        self.stop_flight();
        let b = Bitmap::new(p.w, p.h, p.bgra);
        self.st.icons.borrow_mut().insert(format!("{BIG}{path}"), Some(b.clone()));
        self.st.replace_snip_banner();
        // The old one makes room.
        if self.panel() == Some(&What::Shot) {
            self.close(false);
        }
        let away = !self.motion.flight().is_zero();
        let until = now + Duration::from_secs(self.st.cfg.alerts.seconds as u64) + self.motion.flight();
        self.st.shot = Some(Shot { id, until, away });
        self.flight = away.then(|| Flight { picture: b, at: self.pointer(), width: 230.0, fresh: true });
        self.dirty |= topic::PILL | topic::NOTES;
    }
    /// The pill knows where the picture goes, so off it flies.
    pub fn take_off(&mut self) {
        let Some(f) = self.flight.take() else { return };
        let m = util::monitor_at(f.at.0, f.at.1);
        let (st, motion) = (&self.st, self.motion);
        let time = self.screens.iter_mut().find(|s| s.m.id == m).and_then(|s| s.fly(st, motion, &f));
        // Switch from the moving picture to the thumbnail in the same compositor update.
        self.at(Tick::Land, Instant::now() + time.unwrap_or_default());
    }
    pub fn land(&mut self) {
        let Some(s) = self.st.shot.as_mut().filter(|s| s.away) else { return };
        s.away = false;
        self.dirty |= topic::PILL;
        for screen in &mut self.screens {
            if screen.end_flight() {
                screen.land(Island::Pill, self.motion);
            }
        }
    }

    fn stop_flight(&mut self) {
        self.cancel(Tick::Land);
        self.flight = None;
        for screen in &mut self.screens {
            screen.end_flight();
        }
    }

    /// Its time is up, unless somebody is busy with it.
    pub fn shot_expires(&mut self) {
        let now = Instant::now();
        let Some(s) = self.st.shot.filter(|s| s.until <= now) else { return };
        let looking = self.panel() == Some(&What::Shot) || self.taking.is_some() || matches!(self.hover, Some((_, Slot::Bar(Island::Pill), _)));
        if looking {
            self.st.shot = Some(Shot { until: now + LINGER, ..s });
        } else {
            self.drop_shot();
        }
    }
    pub fn drop_shot(&mut self) {
        if self.st.shot.take().is_some() {
            self.stop_flight();
            if self.panel() == Some(&What::Shot) {
                self.close(false);
            }
            self.dirty |= topic::PILL | topic::NOTES;
            self.thin_out();
        }
    }
    /// Is this the Snipping Tool telling what the pill already shows?
    pub fn told_by_shot(&self, aumid: &str) -> bool {
        aumid.starts_with(SNIPPING) && self.shots.recent(Instant::now())
    }
    pub fn draw_on(&mut self, path: String) {
        self.expect();
        self.close(false);
        self.drop_shot();
        util::thread("edit", move || {
            apps::draw_on(&path);
        });
    }

    // Dragging it into another program.

    pub fn take_out(&mut self, id: u64, scale: f32) {
        let Some(item) = self.st.stash.get(id).cloned() else { return };
        let load = match &item.kind {
            StashKind::Text(t) | StashKind::Code { code: t, .. } => Load::Text(t.clone()),
            StashKind::Files(f) => Load::Files(f.clone()),
            StashKind::Image(p) => Load::Files(vec![p.clone()]),
        };
        // What hangs on the pointer: the picture, or a scrap with the text or the name on it.
        let face = item.face().and_then(|p| [BIG, "preview:"].iter().find_map(|k| self.st.icons.borrow().get(&format!("{k}{p}")).cloned().flatten()));
        let (w, h) = match &face {
            Some(b) => {
                let k = (200.0 / b.w as f32).min(150.0 / b.h as f32).min(1.0);
                ((b.w as f32 * k).max(24.0), (b.h as f32 * k).max(24.0))
            }
            None => ((self.gfx.shared.measure(&clips::title(&item), 13.0, 400, None).0 + 62.0).clamp(90.0, 280.0), 44.0),
        };
        let (pw, ph) = ((w * scale).ceil() as u32, (h * scale).ceil() as u32);
        let (st, monitor) = (&self.st, self.st.monitor);
        let drawn = self.gfx.offscreen(pw, ph, scale, |p| {
            let a = p.area();
            match &face {
                Some(b) => {
                    p.image(b, a, 12.0, 1.0);
                    p.stroke(a, 12.0, 1.0, st.pal.line);
                }
                None => {
                    let mut ui = Ui::new(p, st, crate::ui::Ctx { apps: 0, monitor, w, h });
                    let c = ui.c;
                    ui.plate(a, 13.0, if c.dark { smooth_core::color::rgb(0x26262b) } else { smooth_core::color::rgb(0xf6f6f8) });
                    let mut r = a.inset(7.0, 7.0);
                    clips::tile(&ui, &item, r.cut_left(30.0), 9.0);
                    r.cut_left(9.0);
                    ui.text(&clips::title(&item), rect(r.x, r.y, r.w, r.h), 13.0, 400, c.text);
                    ui.out = Default::default();
                }
            }
        });
        let Ok(bgra) = drawn else { return };
        win::capture(None);
        // Back to the program the user came from, which is often where it goes.
        self.close(true);
        // It is on the pointer now, and no longer in the pill.
        if let Some(s) = self.st.shot.as_mut().filter(|s| s.id == id) {
            s.away = true;
            self.stop_flight();
            self.dirty |= topic::PILL;
        }
        self.taking = Some(Taking { id, look: Bitmap::new(pw, ph, bgra), size: (w, h), face, at: self.pointer(), when: Instant::now(), speed: 0.0, lean: 0.0 });
        self.aside();
        self.hang();
        if self.run.hands_off || !take::start(&self.link, load) {
            self.taken(false);
        }
    }
    /// The pointer goes somewhere with it.
    pub fn drag_on(&mut self) {
        let (at, calm) = (self.pointer(), self.motion.flight().is_zero());
        let Some(t) = self.taking.as_mut().filter(|t| t.at != at) else { return };
        let secs = t.when.elapsed().as_secs_f32().max(0.001);
        // Smoothed over some 50 ms, because single steps of a mouse say little.
        t.speed += ((at.0 - t.at.0) as f32 / secs - t.speed) * (secs / 0.05).min(1.0);
        let lean = if calm { 0.0 } else { (t.speed * -0.006).clamp(-10.0, 10.0) };
        // Small differences are not worth a new start of the spring.
        if (lean - t.lean).abs() > 1.0 {
            t.lean = lean;
        }
        let other = util::monitor_at(at.0, at.1) != util::monitor_at(t.at.0, t.at.1);
        (t.at, t.when) = (at, Instant::now());
        self.later(Tick::Level, 70);
        if other {
            self.aside();
        }
        self.hang();
    }
    /// The pointer has stopped.
    pub fn level(&mut self) {
        if let Some(t) = &mut self.taking {
            (t.speed, t.lean) = (0.0, 0.0);
            self.hang();
        }
    }
    fn hang(&mut self) {
        let Some(t) = &self.taking else { return };
        for s in &mut self.screens {
            if !self.st.private_previews(s.m.id) {
                let _ = s.hold(self.motion, &t.look, t.size, t.at, t.lean);
            }
        }
    }
    /// It was let go of, over a program that took it or not.
    pub fn taken(&mut self, yes: bool) {
        let Some(t) = self.taking.take() else { return };
        self.cancel(Tick::Level);
        let shot = self.st.shot.filter(|s| s.id == t.id);
        // A screenshot nobody wanted returns to the pill.
        let back = t.face.filter(|_| shot.is_some() && !yes && !self.motion.flight().is_zero());
        for s in &mut self.screens {
            s.let_go(self.motion, back.is_none());
        }
        if let Some(s) = shot {
            if yes {
                self.drop_shot();
            } else {
                self.st.shot = Some(Shot { until: Instant::now() + AGAIN, away: back.is_some(), ..s });
                self.flight = back.map(|picture| Flight { picture, at: self.pointer(), width: t.size.0, fresh: false });
                self.dirty |= topic::PILL | topic::NOTES;
            }
        }
        self.aside();
    }
}
