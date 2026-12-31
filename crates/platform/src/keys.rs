//! The keys the shell answers instead of Windows. The hook has a thread to itself: whatever the
//! rest of the program does, typing stays immediate.
use crate::Post;
use smooth_core::config::WinShortcut;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering::Relaxed};
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// The Windows key on its own.
    Win,
    /// Win+1…9, counted from 0; with Shift: a new window.
    App(usize, bool),
    /// Win+Ctrl+Shift+1…9 requests the standard administrator launch.
    AppAdmin(usize),
    /// Alt+Win+1…9: the same menu as a right click.
    AppMenu(usize),
    /// Ctrl+Win+1…9, counted from 0.
    Desktop(usize),
    BarProfile,
    Quick,
    /// Win+X: the tools of the system.
    System,
    /// Win+N: the notifications in the home panel.
    Notifications,
    Tray,
    Search,
    /// Win+V: what was copied.
    Clips,
    /// Win+T: toggle taskbar visibility.
    Bar,
    Run,
    /// Ctrl+Win+V: the volume of each app, and where the sound goes.
    Sound,
    /// Alt+Tab pressed; true goes backwards.
    Switch(bool),
    /// The same with the key above Tab, for the windows of one app.
    SwitchApp(bool),
    /// Alt released: go to the chosen window.
    SwitchDone,
    /// Windows opened its own list. Do not activate a second window.
    SwitchCancel,
    /// A key pressed while the switcher is open.
    SwitchKey(u16),
    VolumeUp,
    VolumeDown,
    Mute,
    /// Keys that may have changed the language of the keyboard, or how its input method writes.
    Language,
    /// Key label and the toggle state Windows will remember.
    Lock(&'static str, bool),
    /// A shortcut that belongs to Windows, but Windows did not get to see it. With Shift?
    Native(u16, bool),
}

/// Handle standalone Win while leaving Win combinations to Windows.
pub static WIN_ONLY: AtomicBool = AtomicBool::new(false);
/// The foreground window that covered a screen on the last shell check.
pub static FULLSCREEN: AtomicIsize = AtomicIsize::new(0);
pub static WIN: AtomicBool = AtomicBool::new(false);
pub static PASS_THROUGH: AtomicU32 = AtomicU32::new(0);
pub static DESK_KEYS: AtomicBool = AtomicBool::new(false);
pub static PROFILE_KEY: AtomicU8 = AtomicU8::new(0);
pub fn profile_vk(key: smooth_core::config::ProfileKey) -> u8 {
    use smooth_core::config::ProfileKey;
    match key {
        ProfileKey::Off => 0,
        ProfileKey::F9 => VK_F9.0 as u8,
        ProfileKey::F10 => VK_F10.0 as u8,
        ProfileKey::F11 => VK_F11.0 as u8,
    }
}
/// Win alone and Ctrl+Esc open the Start menu of Windows, so they are left to it.
pub static THEIR_START: AtomicBool = AtomicBool::new(false);
pub static ALT_TAB: AtomicBool = AtomicBool::new(false);
/// Alt and the key above Tab.
pub static SAME_APP: AtomicBool = AtomicBool::new(false);
pub static VOLUME: AtomicBool = AtomicBool::new(false);
pub static CLIPS: AtomicBool = AtomicBool::new(false);
pub static BAR: AtomicBool = AtomicBool::new(false);
pub static RUN: AtomicBool = AtomicBool::new(false);
pub static SEARCH: AtomicBool = AtomicBool::new(false);
pub static NOTES: AtomicBool = AtomicBool::new(false);
/// Whether anybody wants to know of `Key::Language`: 1 for another language, 2 also for another way to write the same one.
pub static LANGUAGE: AtomicU8 = AtomicU8::new(0);
/// Whether anybody wants to know of `Key::Lock`.
pub static LOCKS: AtomicBool = AtomicBool::new(false);
/// Set by the shell while the window switcher is open.
pub static SWITCHING: AtomicBool = AtomicBool::new(false);
static RESET_CHORD: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
/// When keys for a screenshot were pressed last, in milliseconds since the start of Windows; 0 for never.
static SNIP: AtomicU64 = AtomicU64::new(0);

/// Seconds since keys for a screenshot were pressed: Print Screen or Win+Shift+S.
pub fn since_snip() -> Option<u64> {
    let t = SNIP.load(Relaxed);
    (t != 0).then(|| unsafe { GetTickCount64() }.saturating_sub(t) / 1000)
}

const SHIFTS: [VIRTUAL_KEY; 3] = [VK_LSHIFT, VK_RSHIFT, VK_SHIFT];

/// What to do with one key event. No system calls, so it can be tested.
#[derive(Debug)]
struct Machine {
    win: bool,
    /// By a finger, not by a program.
    by_hand: bool,
    /// One physical Start tap may be replayed by a remapper just after release.
    last_tap: Option<(u16, u32)>,
    /// Windows itself has seen a Win key held during this press.
    win_async: bool,
    /// Hardware timestamp of Win, or the last window positioning shortcut while hidden.
    win_at: u32,
    /// Something else was pressed while Win was down, and Windows saw it.
    used: bool,
    /// Something was pressed and we kept it, so Windows thinks Win was pressed alone.
    kept: bool,
    /// Ctrl, Alt or Shift was held too, as at the beginning of a shortcut. Then letting go of Win does not mean Start.
    with: bool,
    alt: bool,
    /// Alt as Windows held it before this event. A remapping tool may swallow the Alt that we saw and send Win instead.
    held_alt: bool,
    shift: bool,
    /// Windows itself has seen a Shift key held during this press, and when that began.
    shift_async: bool,
    shift_at: u32,
    alt_kept: bool,
    /// Alt+Tab went to Windows, and so does every Tab until Alt is let go.
    alt_left: bool,
    /// A lower hook saw this switch key while we checked for a deferred Alt.
    forwarded: Option<u16>,
    /// Windows does not know that Win is down, see `On::deaf`.
    hidden: bool,
    down: [bool; 256],
    /// Keys whose press never got to Windows.
    eaten: [bool; 256],
    /// Keep a repeated number out of the desktop or menu it just opened.
    held_digits: [bool; 9],
    /// Toggle bits before the first press of Caps, Num and Scroll Lock.
    locks: [Option<bool>; 3],
}
impl Default for Machine {
    fn default() -> Self {
        Self {
            win: false,
            by_hand: false,
            last_tap: None,
            win_async: false,
            win_at: 0,
            used: false,
            kept: false,
            with: false,
            alt: false,
            held_alt: false,
            shift: false,
            shift_async: false,
            shift_at: 0,
            alt_kept: false,
            alt_left: false,
            forwarded: None,
            hidden: false,
            down: [false; 256],
            eaten: [false; 256],
            held_digits: [false; 9],
            locks: [None; 3],
        }
    }
}
#[derive(Debug, PartialEq, Default)]
struct Verdict {
    swallow: bool,
    /// Slip a meaningless key in, so that releasing Win or Alt does not count as pressing it alone.
    mask: bool,
    key: Option<Key>,
}
struct On {
    pass_through: u32,
    desk_keys: bool,
    profile_key: u8,
    win_only: bool,
    fullscreen: bool,
    win: bool,
    their_start: bool,
    alt_tab: bool,
    volume: bool,
    clips: bool,
    bar: bool,
    run: bool,
    search: bool,
    notes: bool,
    switching: bool,
    /// This is the key above Tab, and Alt with it is ours. What it types depends on the keyboard.
    above_tab: bool,
    /// Windows refuses the keys we would slip in. Some games see to that, even while they are minimised. Then the only
    /// way to keep its Start menu closed is not to tell it about Win at all.
    deaf: bool,
    /// What is in front gives way to nobody but Windows.
    locked: bool,
}

impl On {
    fn takes(&self, key: WinShortcut) -> bool {
        self.win && self.pass_through & key.bit() == 0
    }
}

/// The modifiers as Windows sees them.
#[derive(Clone, Copy)]
struct Held {
    win: bool,
    alt: bool,
    shift: bool,
    ctrl: bool,
}

impl Machine {
    fn yield_switcher(&mut self) {
        self.alt_left = self.alt;
        self.alt_kept = false;
    }
    /// PowerToys can hold back Alt until its next key. Only ask on the first
    /// switch press, before agree() would discard an apparently stale Alt.
    fn check_alt(&self, vk: u16, h: Held, on: &On) -> bool {
        self.alt && !h.alt && !self.win && !h.win && !on.switching && !on.locked && !self.down[vk as usize & 255] && (vk == VK_TAB.0 && on.alt_tab || on.above_tab && !h.ctrl)
    }

    /// Some releases never arrive: after Win+L they go to the lock screen, and a program
    /// running as administrator keeps its keys to itself. Without this the letters typed next
    /// would be taken for shortcuts.
    fn agree(&mut self, vk: u16, h: Held, now: u32) {
        let win = matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN);
        self.held_alt = h.alt;
        if matches!(VIRTUAL_KEY(vk), VK_LMENU | VK_RMENU | VK_MENU | VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LCONTROL | VK_RCONTROL | VK_CONTROL) {
            // These change with this very event.
            return;
        }
        if self.win && !win && self.hidden {
            // Windows never saw Win. Ordinary typing must not keep a lost press alive.
            if now.wrapping_sub(self.win_at) >= 5000 {
                (self.win, self.used, self.hidden) = (false, true, false);
                self.down[VK_LWIN.0 as usize] = false;
                self.down[VK_RWIN.0 as usize] = false;
            }
        } else if self.win && !win {
            if h.win {
                self.win_async = true;
            } else if self.win_async || self.used || now.wrapping_sub(self.win_at) >= 2000 {
                self.used = true;
                self.win = false;
                self.win_async = false;
                self.down[VK_LWIN.0 as usize] = false;
                self.down[VK_RWIN.0 as usize] = false;
            }
        }
        self.alt &= h.alt;
        // After a quick press Windows may hear of Shift only later than we do.
        self.shift_async |= h.shift;
        self.shift = h.shift || self.shift && !self.shift_async && now.wrapping_sub(self.shift_at) < 2000;
        if !self.shift {
            for v in SHIFTS {
                self.down[v.0 as usize] = false;
            }
        }
        if !h.ctrl {
            self.down[VK_LCONTROL.0 as usize] = false;
            self.down[VK_RCONTROL.0 as usize] = false;
            self.down[VK_CONTROL.0 as usize] = false;
        }
    }
    /// A release has to go where the press went. If Windows saw one and not the other, the key
    /// would stay down for every program.
    fn step(&mut self, vk: u16, down: bool, on: &On, now: u32, injected: bool) -> Verdict {
        let i = vk as usize & 255;
        if down && (!injected || !matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN)) {
            self.last_tap = None;
        }
        if matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN) {
            // Whoever keeps Win back for a moment sends it again while the finger is still on it. Without a finger on it,
            // it is a press like any other: from a remote desktop, or the button of a mouse.
            if injected && (self.win && self.by_hand || !down && !self.down[i]) {
                return Verdict::default();
            }
            if down && !self.win {
                self.by_hand = !injected;
            }
        }
        let was = std::mem::replace(&mut self.down[i], down);
        // If Ctrl or Win was released first, don't send the held F-key to the foreground app.
        if down && was && self.eaten[i] && (VK_F9.0..=VK_F11.0).contains(&vk) {
            return Verdict { swallow: true, ..Default::default() };
        }
        // The modifiers can be released before the digit.
        if (0x31..=0x39).contains(&vk) {
            let digit = &mut self.held_digits[i - 0x31];
            if !down {
                *digit = false;
            } else if was && *digit {
                return Verdict { swallow: true, ..Default::default() };
            }
        }
        let mut out = self.decide(vk, down, was, injected, on, now);
        if let Some(Key::Desktop(n) | Key::AppMenu(n) | Key::AppAdmin(n)) = out.key {
            self.held_digits[n] = true;
        }
        if !down {
            out.swallow = std::mem::take(&mut self.eaten[i]);
        } else if !out.swallow {
            self.eaten[i] = false;
        } else if !was {
            self.eaten[i] = true;
        }
        out
    }
    fn decide(&mut self, vk: u16, down: bool, was: bool, injected: bool, on: &On, now: u32) -> Verdict {
        let v = VIRTUAL_KEY(vk);
        let mut out = Verdict::default();
        match v {
            VK_LWIN | VK_RWIN => {
                if down {
                    if !was && !self.win {
                        let with = self.alt || self.shift || self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize];
                        (self.win, self.win_async, self.used, self.with, self.kept, self.win_at) = (true, false, false, with, false, now);
                        self.hidden = on.deaf && !on.their_start && (on.win || on.win_only);
                    }
                    if self.hidden {
                        self.win_at = now;
                        out.swallow = true;
                    }
                } else if !self.down[VK_LWIN.0 as usize] && !self.down[VK_RWIN.0 as usize] {
                    self.win_async = false;
                    let active = std::mem::replace(&mut self.win, false);
                    // Still holding an Alt that came after Win, even one whose press passed for a repeat above.
                    self.used |= self.held_alt && !self.with;
                    // In a game Ctrl or Shift is often held for the game itself.
                    if active && !self.used && (self.kept || !on.their_start && (on.win_only || on.win && !self.with)) {
                        // Again, for those who hold Win back and give it to Windows only after the other key.
                        out.mask = true;
                        if !self.kept && !self.with {
                            // Still mask the Windows menu for an echo. A second
                            // physical tap or a standalone injected Win is real.
                            let replay = replay_tap(&mut self.last_tap, vk, now, injected);
                            if !replay {
                                out.key = Some(Key::Win);
                                if !injected && self.by_hand {
                                    self.last_tap = Some((vk, now));
                                }
                            }
                        }
                    }
                }
                return out;
            }
            VK_LMENU | VK_RMENU | VK_MENU => {
                if !down {
                    if on.switching {
                        out.key = Some(Key::SwitchDone);
                    }
                    out.mask = std::mem::take(&mut self.alt_kept);
                    self.alt_left = false;
                }
                self.alt = down;
                // Not for the release or the repeats of an Alt that Windows never saw.
                self.used |= self.win && (self.held_alt || down && (injected || !was));
                return out;
            }
            VK_LSHIFT | VK_RSHIFT | VK_SHIFT => {
                if down && !self.shift {
                    (self.shift_async, self.shift_at) = (false, now);
                }
                // The other one may still be held.
                self.shift = SHIFTS.iter().any(|v| self.down[v.0 as usize]);
                self.with |= self.win && down;
                return out;
            }
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => {
                self.used |= self.win && down;
                return out;
            }
            _ => {}
        }
        // Together with another key they can be the shortcut of a program, and Windows takes them for the volume if nobody does.
        let plain = !self.win && !self.alt && !self.shift && ![VK_LCONTROL, VK_RCONTROL, VK_CONTROL].iter().any(|v| self.down[v.0 as usize]);
        // A held shortcut must not turn into plain volume repeats when Ctrl is released first.
        if on.volume && plain && (!was || self.eaten[vk as usize & 255]) {
            let k = match v {
                VK_VOLUME_UP => Some(Key::VolumeUp),
                VK_VOLUME_DOWN => Some(Key::VolumeDown),
                VK_VOLUME_MUTE => Some(Key::Mute),
                _ => None,
            };
            if let Some(k) = k {
                return Verdict { swallow: true, mask: false, key: (down && !(was && k == Key::Mute)).then_some(k) };
            }
        }
        if v == VK_TAB && self.alt && !self.win && on.alt_tab {
            self.alt_left |= on.locked;
            if self.alt_left {
                return out;
            }
            self.alt_kept = true;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::Switch(self.shift)) };
        }
        // Not with AltGr, which is Ctrl and Alt together: it types.
        if on.above_tab && self.alt && !self.win && !self.down[VK_LCONTROL.0 as usize] && !self.down[VK_RCONTROL.0 as usize] {
            // Windows has no such key, and our switcher would not be seen.
            if on.locked || self.alt_left {
                return out;
            }
            // Its release alone may belong to a press from before Alt.
            self.alt_kept |= down;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::SwitchApp(self.shift)) };
        }
        // Ctrl+Esc is the standard Windows fallback for Start; Ctrl+Shift+Esc stays Task Manager.
        if (on.win || on.win_only) && !on.their_start && v == VK_ESCAPE && !self.win && !self.alt && !self.shift && (self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize]) {
            return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Win) };
        }
        if on.switching && self.alt {
            self.alt_kept = true;
            // AltGr is Ctrl and Alt together, and types.
            let ctrl = self.down[VK_RCONTROL.0 as usize] || self.down[VK_LCONTROL.0 as usize] && !self.down[VK_RMENU.0 as usize];
            // Ctrl+W closes a window here as it does a tab elsewhere.
            let k = if v == VK_W && ctrl { VK_DELETE } else { v };
            // Holding the key does not close one after the other.
            return Verdict { swallow: true, mask: false, key: (down && !(was && k == VK_DELETE)).then_some(Key::SwitchKey(k.0)) };
        }
        if self.win {
            // The projection flyout can take P down but leave P up to us. Let the release
            // through, and mask Start on Win up just as for a shortcut we kept ourselves.
            if !down && !was && !on.their_start && (on.win_only || on.win && !self.with) {
                self.kept = true;
                return out;
            }
            let ctrl = self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize];
            if self.alt && !ctrl && !self.shift && on.takes(WinShortcut::AppMenu) && (0x31..=0x39).contains(&vk) {
                self.kept = true;
                self.alt_kept = true;
                return Verdict { swallow: true, mask: down && !was, key: (down && !was).then_some(Key::AppMenu((vk - 0x31) as usize)) };
            }
            if ctrl && !self.alt && self.shift && on.takes(WinShortcut::Admin) && (0x31..=0x39).contains(&vk) {
                self.kept = true;
                return Verdict { swallow: true, mask: down && !was, key: (down && !was).then_some(Key::AppAdmin((vk - 0x31) as usize)) };
            }
            if ctrl && !self.alt && !self.shift && on.profile_key != 0 && vk == u16::from(on.profile_key) && down && !was {
                self.kept = true;
                return Verdict { swallow: true, mask: true, key: Some(Key::BarProfile) };
            }
            if ctrl && !self.alt && !self.shift && on.desk_keys && (0x31..=0x39).contains(&vk) {
                self.kept = true;
                return Verdict { swallow: true, mask: down && !was, key: (down && !was).then_some(Key::Desktop((vk - 0x31) as usize)) };
            }
            if !self.alt && ctrl && !self.shift && vk == 0x56 && on.takes(WinShortcut::Sound) {
                self.kept = true;
                return Verdict { swallow: true, mask: down && !was, key: (down && !was).then_some(Key::Sound) };
            }
            if !self.alt && !ctrl {
                let k = match vk {
                    0x56 if on.clips && !self.shift => Some(Key::Clips),
                    0x54 if on.bar && !self.shift => Some(Key::Bar),
                    0x52 if on.run && !self.shift => Some(Key::Run),
                    0x31..=0x39 if on.takes(if self.shift { WinShortcut::NewWindow } else { WinShortcut::App }) => Some(Key::App(vk as usize - 0x31, self.shift)),
                    0x41 if !self.shift && on.takes(WinShortcut::Quick) => Some(Key::Quick),
                    0x42 if !self.shift && on.takes(WinShortcut::Tray) => Some(Key::Tray),
                    0x58 if !self.shift && on.takes(WinShortcut::System) => Some(Key::System),
                    0x4E if on.notes && !self.shift && on.takes(WinShortcut::Notifications) => Some(Key::Notifications),
                    // Win+Shift+S is a screenshot and stays with Windows.
                    0x53 | 0x51 if on.win && on.search && !self.shift => Some(Key::Search),
                    _ => None,
                };
                if let Some(k) = k {
                    self.kept = true;
                    // At once: under load the release of Win may get to Windows without us.
                    return Verdict { swallow: true, mask: down && !was, key: (down && !was).then_some(k) };
                }
            }
            if down {
                self.used = true;
            }
            if self.hidden {
                let alone = !self.alt && !self.down[VK_LCONTROL.0 as usize] && !self.down[VK_RCONTROL.0 as usize];
                if alone && native(v, self.shift) {
                    // A sequence of window moves can outlast the timeout. Letters (even
                    // those that double as shortcuts) are not evidence Win is still held.
                    if down && matches!(v, VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT) {
                        self.win_at = now;
                    }
                    return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Native(vk, self.shift)) };
                }
            }
        }
        out
    }
}

/// Consume only the injected Win event that matches the physical tap we just
/// handed to Windows.  Remappers can emit the other Win key in the same burst;
/// that event must not erase the pending replay marker or the real tap may open
/// Start twice.
fn replay_tap(last: &mut Option<(u16, u32)>, vk: u16, now: u32, injected: bool) -> bool {
    if !injected || !last.is_some_and(|(key, at)| key == vk && now.wrapping_sub(at) <= 100) {
        return false;
    }
    *last = None;
    true
}

/// Whether Windows may type differently after this key. `h` is from before it. Nobody has to be right here: whoever is told
/// looks for themselves.
fn may_change_language(vk: u16, down: bool, h: Held, modes: bool) -> bool {
    let several = [h.win, h.alt, h.shift, h.ctrl].iter().filter(|x| **x).count() > 1;
    match VIRTUAL_KEY(vk) {
        // Win+Space changes it when Win is let go.
        VK_LWIN | VK_RWIN => !down,
        // Input methods can use either Shift or Ctrl alone to switch scripts.
        VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LCONTROL | VK_RCONTROL | VK_CONTROL => !down && (several || modes),
        VK_LMENU | VK_RMENU | VK_MENU => !down && several,
        VK_SPACE => !down && (h.win || modes && (h.ctrl || h.shift)),
        // The key above Tab does it in Thailand.
        VK_OEM_3 => !down,
        VK_CAPITAL => !down,
        // Keys for input methods. Some of them are never let go, as far as Windows says.
        VIRTUAL_KEY(0x15..=0x1A | 0x1C..=0x1F | 0xF0..=0xF6) => down && modes,
        _ => false,
    }
}

/// The shortcuts of Windows that the shell can carry out by itself.
fn native(v: VIRTUAL_KEY, shift: bool) -> bool {
    if shift {
        matches!(v, VK_S | VK_LEFT | VK_RIGHT)
    } else {
        matches!(v, VK_D | VK_E | VK_G | VK_I | VK_L | VK_M | VK_P | VK_R | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT)
    }
}

thread_local! {
    static STATE: RefCell<(Machine, Option<Post<Key>>)> = RefCell::new((Machine::default(), None));
}

/// A session transition can take every outstanding key release away from the hook.
pub fn reset_chord() {
    SWITCHING.store(false, Relaxed);
    RESET_CHORD.store(true, Relaxed);
}

fn begin_event() {
    if RESET_CHORD.load(Relaxed) && RESET_CHORD.swap(false, Relaxed) {
        STATE.with_borrow_mut(|(m, _)| *m = Machine::default());
    }
}

const OURS: usize = 0x534d_4f4f;

/// Windows did not take the last key that we slipped in, see `On::deaf`.
static REFUSED: AtomicBool = AtomicBool::new(false);

/// Whether to try out if Windows takes our keys before it sees Win. Other programs see that key too, and some lose the next
/// letter over it. So only in full screen, or after Windows has refused a key.
fn should_probe_deaf(vk: u16, down: bool, win_held: bool, other_mod_held: bool, on: &On, refused: bool) -> bool {
    down && matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN) && !win_held && !on.their_start && (on.win_only || on.win && (refused || on.fullscreen) && !other_mod_held)
}

/// False if Windows did not take it.
fn mask_key() -> bool {
    const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    let taken = unsafe { SendInput(&[press(NOTHING, false), press(NOTHING, true)], size_of::<INPUT>() as i32) == 2 };
    REFUSED.store(!taken, Relaxed);
    taken
}

fn press(v: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { Default::default() };
    if matches!(v, VK_LEFT | VK_RIGHT | VK_LWIN) {
        // Without this the arrows are those of the number pad.
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: v, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() } } }
}
/// A shortcut from the first key down to the last one up.
fn strokes(with: &[VIRTUAL_KEY], key: VIRTUAL_KEY) -> Vec<(VIRTUAL_KEY, bool)> {
    let down = with.iter().map(|k| (*k, false));
    down.chain([(key, false), (key, true)]).chain(with.iter().rev().map(|k| (*k, true))).collect()
}
/// Press a shortcut of Windows for the user. `false` if Windows does not take it, as while a program that runs as administrator
/// is in front, or if a key is held that would make another one of it.
pub fn shortcut(with: &[VIRTUAL_KEY], key: VIRTUAL_KEY) -> bool {
    if modifiers_held() {
        return false;
    }
    // All at once, so that no key can stay down, whatever happens to us in between.
    let all = strokes(with, key);
    let send = |s: &[(VIRTUAL_KEY, bool)]| unsafe { SendInput(&s.iter().map(|(k, up)| press(*k, *up)).collect::<Vec<_>>(), size_of::<INPUT>() as i32) } as usize;
    let sent = send(&all);
    if (1..all.len()).contains(&sent) {
        send(&all[with.len() + 1..]);
    }
    sent == all.len()
}
pub fn modifiers_held() -> bool {
    held(&[VK_LWIN, VK_RWIN, VK_SHIFT, VK_CONTROL, VK_MENU])
}
pub fn mouse_down() -> bool {
    held(&[VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2])
}
fn held(keys: &[VIRTUAL_KEY]) -> bool {
    keys.iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}
/// Press Ctrl+Esc for the user. False if Windows did not take it.
pub(crate) fn ctrl_esc() -> bool {
    unsafe { SendInput(&[press(VK_CONTROL, false), press(VK_ESCAPE, false), press(VK_ESCAPE, true), press(VK_CONTROL, true)], size_of::<INPUT>() as i32) == 4 }
}
/// Keep UTF-16 surrogate pairs, variation selectors and joiners in order.
fn unicode_events(glyph: &str) -> Vec<INPUT> {
    glyph
        .encode_utf16()
        .flat_map(|unit| {
            [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP]
                .map(|flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: unit, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() } } })
        })
        .collect()
}
/// Insert a selected emoji without putting it on the clipboard.
pub fn insert_emoji(glyph: &str) -> bool {
    let events = unicode_events(glyph);
    !events.is_empty() && unsafe { SendInput(&events, size_of::<INPUT>() as i32) as usize == events.len() }
}
/// Press Ctrl+V for the user.
pub fn paste() {
    unsafe {
        SendInput(&[press(VK_CONTROL, false), press(VK_V, false), press(VK_V, true), press(VK_CONTROL, true)], size_of::<INPUT>() as i32);
    }
}
/// The right to come to the front a moment later, when a program that runs as administrator may be there: Windows takes no
/// input from us then. It lets whoever's hotkey is pressed come forward, so one is pressed that is on no keyboard.
pub struct Right;
impl Right {
    pub fn earn() -> Right {
        const NOWHERE: VIRTUAL_KEY = VIRTUAL_KEY(0x97);
        unsafe {
            // Ctrl may still be down, from Ctrl+Esc.
            for (id, with) in [(1, Default::default()), (2, MOD_CONTROL)] {
                let _ = RegisterHotKey(None, id, with, NOWHERE.0 as u32);
            }
            SendInput(&[press(NOWHERE, false), press(NOWHERE, true)], size_of::<INPUT>() as i32);
        }
        Right
    }
}
impl Drop for Right {
    fn drop(&mut self) {
        for id in [1, 2] {
            let _ = unsafe { UnregisterHotKey(None, id) };
        }
    }
}
/// Is something held down that would turn Ctrl+V into something else, or Enter, which would repeat?
pub fn busy() -> bool {
    held(&[VK_LWIN, VK_RWIN, VK_SHIFT, VK_CONTROL, VK_MENU, VK_RETURN, VK_V])
}

/// Is the user pressing Ctrl+V right now?
pub fn pasting_by_hand() -> bool {
    [VK_CONTROL, VK_V].iter().all(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}

impl Machine {
    // A later hook may consume the press or substitute another key. Only the
    // toggle bit seen at release tells us what Windows actually did.
    fn lock_change(&mut self, key: VIRTUAL_KEY, down: bool, held: bool, modifiers: Held, on: bool) -> Option<Key> {
        let before = match key {
            VK_CAPITAL => &mut self.locks[0],
            VK_NUMLOCK => &mut self.locks[1],
            VK_SCROLL => &mut self.locks[2],
            // Insert is an app command, not a system lock.
            VK_INSERT if down && !held => return Some(Key::Lock(lock_hint(key, modifiers)?, !on)),
            _ => return None,
        };
        if down {
            if !held {
                *before = lock_hint(key, modifiers).map(|_| on);
            }
            return None;
        }
        let was = before.take()?;
        (was != on).then_some(Key::Lock(lock_hint(key, modifiers)?, on))
    }
}

fn lock_hint(key: VIRTUAL_KEY, h: Held) -> Option<&'static str> {
    match key {
        VK_CAPITAL => Some("Caps Lock"),
        VK_NUMLOCK => Some("Num Lock"),
        VK_SCROLL | VK_INSERT if h.ctrl || h.shift || h.alt || h.win => None,
        VK_SCROLL => Some("Scroll Lock"),
        VK_INSERT => Some("Overtype"),
        _ => None,
    }
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let mut forwarded = None;
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != OURS {
                begin_event();
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let injected = k.flags.contains(LLKHF_INJECTED);
                let mut on = On {
                    pass_through: PASS_THROUGH.load(Relaxed),
                    desk_keys: DESK_KEYS.load(Relaxed),
                    profile_key: PROFILE_KEY.load(Relaxed),
                    win_only: WIN_ONLY.load(Relaxed),
                    fullscreen: false,
                    win: WIN.load(Relaxed),
                    their_start: THEIR_START.load(Relaxed),
                    alt_tab: ALT_TAB.load(Relaxed),
                    volume: VOLUME.load(Relaxed),
                    clips: CLIPS.load(Relaxed),
                    bar: BAR.load(Relaxed),
                    run: RUN.load(Relaxed),
                    search: SEARCH.load(Relaxed),
                    notes: NOTES.load(Relaxed),
                    switching: SWITCHING.load(Relaxed),
                    // By its place on the keyboard.
                    above_tab: k.scanCode == 0x29 && !k.flags.contains(LLKHF_EXTENDED) && SAME_APP.load(Relaxed),
                    deaf: false,
                    locked: false,
                };
                let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
                let vk = k.vkCode as u16;
                let v = VIRTUAL_KEY(vk);
                if down && matches!(v, VK_LWIN | VK_RWIN) && on.win && !on.their_start {
                    let full = FULLSCREEN.load(Relaxed);
                    on.fullscreen = full != 0 && full == crate::wins::foreground();
                }
                if v == VK_SNAPSHOT || down && v == VK_S && held(VK_SHIFT) && (held(VK_LWIN) || held(VK_RWIN)) {
                    SNIP.store(GetTickCount64(), Relaxed);
                }
                let modifiers = || Held { win: held(VK_LWIN) || held(VK_RWIN), alt: held(VK_MENU), shift: held(VK_SHIFT), ctrl: held(VK_CONTROL) };
                let mut h = modifiers();
                if matches!(v, VK_CAPITAL | VK_NUMLOCK | VK_SCROLL | VK_INSERT) {
                    let on = GetKeyState(v.0 as i32) & 1 != 0;
                    STATE.with_borrow_mut(|(m, post)| {
                        if !LOCKS.load(Relaxed) {
                            m.locks = [None; 3];
                        } else if let (Some(p), Some(key)) = (post.as_ref(), m.lock_change(v, down, held(v), h, on)) {
                            p(key);
                        }
                    });
                }
                // A remapper or Windows can start its own switcher after our
                // first Tab. Leave this chord to it, including the Alt release.
                if (on.switching || h.alt && STATE.with_borrow(|(m, _)| m.alt_kept)) && crate::wins::switcher_in_front(crate::wins::foreground()) {
                    STATE.with_borrow_mut(|(m, post)| {
                        m.yield_switcher();
                        if on.switching {
                            on.switching = false;
                            SWITCHING.store(false, Relaxed);
                            if let Some(p) = post {
                                p(Key::SwitchCancel);
                            }
                        }
                    });
                }
                on.locked = (v == VK_TAB && on.alt_tab || on.above_tab) && down && !on.switching && crate::wins::front_is_locked();
                if down && !injected && STATE.with_borrow(|(m, _)| m.check_alt(vk, h, &on)) {
                    // No STATE borrow may span this call: the other hook can send Alt synchronously.
                    let next = CallNextHookEx(None, code, w, l);
                    if next.0 != 0 {
                        return next;
                    }
                    forwarded = Some(next);
                    h = modifiers();
                }
                let language = LANGUAGE.load(Relaxed);
                if language > 0 && may_change_language(vk, down, h, language > 1) {
                    STATE.with_borrow(|(_, post)| post.iter().for_each(|p| p(Key::Language)));
                }
                let probe = STATE.with_borrow_mut(|(m, post)| {
                    m.agree(vk, h, k.time);
                    if on.switching && !m.alt && !h.alt {
                        // Alt was released where we could not see it.
                        SWITCHING.store(false, Relaxed);
                        if let Some(p) = post.as_ref() {
                            p(Key::SwitchDone);
                        }
                    }
                    let other_mod = h.ctrl || h.alt || h.shift || m.alt || m.shift || m.down[VK_LCONTROL.0 as usize] || m.down[VK_RCONTROL.0 as usize];
                    should_probe_deaf(vk, down, m.win, other_mod, &on, REFUSED.load(Relaxed))
                });
                // Tried out before it matters: once Windows has seen Win it is too late.
                on.deaf = probe && !mask_key();
                let (v, release) = STATE.with_borrow_mut(|(m, _)| {
                    let v = m.step(vk, down, &on, k.time, injected);
                    if forwarded.is_some() && v.swallow {
                        m.forwarded = Some(vk);
                    }
                    let release = !down && m.forwarded == Some(vk);
                    if release {
                        m.forwarded = None;
                    }
                    (v, release)
                });
                if v.key == Some(Key::Native(VK_S.0, true)) {
                    SNIP.store(GetTickCount64(), Relaxed);
                }
                // First of all: what the shell does with the key may bring a program to the front that runs as administrator,
                // and with that in front Windows takes no keys from us.
                if v.mask {
                    mask_key();
                }
                if let Some(key) = v.key {
                    // Before the shell gets to it, so the next key already goes to the switcher.
                    if matches!(key, Key::Switch(_) | Key::SwitchApp(_)) {
                        SWITCHING.store(true, Relaxed);
                    }
                    STATE.with_borrow(|(_, post)| {
                        if let Some(p) = post {
                            p(key);
                        }
                    });
                }
                if v.swallow {
                    if release {
                        CallNextHookEx(None, code, w, l);
                    }
                    return LRESULT(1);
                }
            }
        }
        forwarded.unwrap_or_else(|| CallNextHookEx(None, code, w, l))
    }
}

/// Install the hook. Does nothing if it is already there. If Windows refuses, the next call tries again.
pub fn start(post: Post<Key>) {
    if THREAD.load(Relaxed) != 0 {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    crate::util::thread("keys", move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        STATE.set((Machine::default(), Some(post)));
        let Ok(h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) else { return };
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let _ = tx.send(());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {}
        let _ = UnhookWindowsHookEx(h);
        THREAD.store(0, Relaxed);
    });
    let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
}
/// Remove the hook entirely.
pub fn stop() {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        for _ in 0..50 {
            if THREAD.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        SWITCHING.store(false, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: On = On {
        pass_through: 0,
        desk_keys: false,
        profile_key: 0,
        win_only: false,
        fullscreen: false,
        win: true,
        their_start: false,
        alt_tab: true,
        volume: true,
        clips: true,
        bar: true,
        run: false,
        search: true,
        notes: true,
        switching: false,
        above_tab: false,
        deaf: false,
        locked: false,
    };

    #[test]
    fn lock_hints_follow_the_observed_change_not_the_physical_key() {
        let mut m = Machine::default();
        let plain = Held { win: false, alt: false, ctrl: false, shift: false };
        for (key, label) in [(VK_CAPITAL, "Caps Lock"), (VK_NUMLOCK, "Num Lock"), (VK_SCROLL, "Scroll Lock")] {
            for on in [false, true] {
                assert_eq!(m.lock_change(key, true, false, plain, on), None);
                assert_eq!(m.lock_change(key, false, false, plain, on), None);
                assert_eq!(m.lock_change(key, true, false, plain, on), None);
                assert_eq!(m.lock_change(key, true, true, plain, !on), None);
                assert_eq!(m.lock_change(key, false, true, plain, !on), Some(Key::Lock(label, !on)));
                assert_eq!(m.lock_change(key, false, false, plain, on), None);
            }
        }
        assert_eq!(m.lock_change(VK_INSERT, true, false, plain, false), Some(Key::Lock("Overtype", true)));
    }
    #[test]
    fn insert_and_scroll_shortcuts_are_not_lock_changes() {
        let plain = Held { win: false, alt: false, ctrl: false, shift: false };
        assert_eq!(lock_hint(VK_INSERT, plain), Some("Overtype"));
        assert_eq!(lock_hint(VK_SCROLL, plain), Some("Scroll Lock"));
        for h in [Held { ctrl: true, ..plain }, Held { shift: true, ..plain }, Held { alt: true, ..plain }, Held { win: true, ..plain }] {
            assert_eq!(lock_hint(VK_INSERT, h), None);
            assert_eq!(lock_hint(VK_SCROLL, h), None);
            assert_eq!(lock_hint(VK_CAPITAL, h), Some("Caps Lock"));
            assert_eq!(lock_hint(VK_NUMLOCK, h), Some("Num Lock"));
        }
    }
    #[test]
    fn profile_shortcut_only_takes_its_selected_chord_once() {
        use smooth_core::config::ProfileKey;
        assert_eq!(profile_vk(ProfileKey::Off), 0);
        for option in [ProfileKey::F9, ProfileKey::F10, ProfileKey::F11] {
            let vk = u16::from(profile_vk(option));
            let on = On { win: false, profile_key: profile_vk(option), ..ALL };
            for (a, b) in [(VK_LCONTROL.0, LWIN), (LWIN, VK_RCONTROL.0)] {
                let chord = [(a, true), (b, true), (vk, true), (vk, true), (a, false), (b, false), (vk, true), (vk, false), (vk, true)];
                let v = run(&mut Machine::default(), &on, &chord);
                assert_eq!(v.iter().filter_map(|v| v.key).collect::<Vec<_>>(), [Key::BarProfile]);
                assert!(v[2].mask && v[2].swallow && v[3].swallow && v[6].swallow && v[7].swallow && !v[8].swallow);
                assert!(!run(&mut Machine::default(), &ALL, &chord)[2].swallow);
            }
            for modifier in [VK_LSHIFT, VK_LMENU] {
                let v = run(&mut Machine::default(), &on, &[(LWIN, true), (VK_LCONTROL.0, true), (modifier.0, true), (vk, true)]);
                assert!(!v[3].swallow);
            }
        }
    }
    #[test]
    fn desk_numbers_are_opt_in_and_never_repeat() {
        let chord = [(VK_LCONTROL.0, true), (LWIN, true), (0x39, true), (0x39, true), (0x39, false), (LWIN, false), (VK_LCONTROL.0, false)];
        let off = run(&mut Machine::default(), &ALL, &chord);
        assert!(!off[2].swallow);
        let on = On { win: false, desk_keys: true, ..ALL };
        let v = run(&mut Machine::default(), &on, &chord);
        assert_eq!(v.iter().filter_map(|v| v.key).collect::<Vec<_>>(), [Key::Desktop(8)]);
        assert!(v[2..5].iter().all(|v| v.swallow));
        assert!(!v[5].swallow && !v[6].swallow);
        let v = run(&mut Machine::default(), &on, &[(LWIN, true), (VK_RCONTROL.0, true), (0x31, true), (LWIN, false), (VK_RCONTROL.0, false), (0x31, true), (0x31, false), (0x31, true)]);
        assert_eq!(v[2].key, Some(Key::Desktop(0)));
        assert!(v[5].swallow && v[6].swallow && !v[7].swallow);
        let v = run(&mut Machine::default(), &On { win: true, ..on }, &[(LWIN, true), (0x31, true), (LWIN, false), (0x31, true), (0x31, false)]);
        assert_eq!(v[1].key, Some(Key::App(0, false)));
        assert!(!v[3].swallow && !v[4].swallow);
    }
    fn run(m: &mut Machine, on: &On, keys: &[(u16, bool)]) -> Vec<Verdict> {
        keys.iter().map(|k| m.step(k.0, k.1, on, 0, false)).collect()
    }
    const LWIN: u16 = VK_LWIN.0;
    const ALT: u16 = VK_LMENU.0;
    const TAB: u16 = VK_TAB.0;

    #[test]
    fn playback_keys_reach_windows_even_with_the_volume_hook_enabled() {
        for key in [VK_MEDIA_PLAY_PAUSE, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP, VK_LAUNCH_MEDIA_SELECT] {
            let v = run(&mut Machine::default(), &ALL, &[(key.0, true), (key.0, true), (key.0, false)]);
            assert!(v.iter().all(|v| !v.swallow && v.key.is_none()));
        }
    }
    #[test]
    fn volume_keys_with_another_one_are_left_to_whoever_wants_them() {
        const UP: u16 = VK_VOLUME_UP.0;
        for with in [VK_LCONTROL, VK_RCONTROL, VK_CONTROL, VK_LSHIFT, VK_RSHIFT, VK_LMENU].map(|v| v.0) {
            let v = run(&mut Machine::default(), &ALL, &[(with, true), (UP, true), (UP, false), (with, false), (UP, true), (UP, false)]);
            assert_eq!(v.iter().map(|v| (v.swallow, v.key)).collect::<Vec<_>>()[1..3], [(false, None); 2], "{with:#x}");
            assert_eq!((v[4].swallow, v[4].key, v[5].swallow), (true, Some(Key::VolumeUp), true), "{with:#x}");
            let v = run(&mut Machine::default(), &ALL, &[(with, true), (UP, true), (with, false), (UP, true), (UP, false)]);
            assert!(v[3..].iter().all(|v| !v.swallow && v.key.is_none()));
        }
    }
    #[test]
    fn the_start_menu_of_windows_gets_its_keys() {
        const CTRL: u16 = VK_LCONTROL.0;
        const ESC: u16 = VK_ESCAPE.0;
        let theirs = On { their_start: true, ..ALL };
        for on in [&theirs, &On { their_start: true, deaf: true, ..ALL }, &On { their_start: true, win_only: true, win: false, ..ALL }] {
            for keys in [[(LWIN, true), (LWIN, false)].as_slice(), &[(CTRL, true), (ESC, true), (ESC, false), (CTRL, false)]] {
                assert!(run(&mut Machine::default(), on, keys).iter().all(|v| *v == Verdict::default()));
            }
        }
        // Win+A is still ours, and must not open it.
        let v = run(&mut Machine::default(), &theirs, &[(LWIN, true), (0x41, true), (0x41, false), (LWIN, false)]);
        assert_eq!((v[1].key, v[3].mask, v[3].key), (Some(Key::Quick), true, None));
    }
    #[test]
    fn emoji_input_preserves_joiners_and_pairs_without_clipboard_shortcuts() {
        let text = "❤️👩‍💻";
        let events = unicode_events(text);
        assert_eq!(events.len(), text.encode_utf16().count() * 2);
        for (pair, unit) in events.as_chunks::<2>().0.iter().zip(text.encode_utf16()) {
            for (event, flags) in pair.iter().zip([KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP]) {
                assert_eq!(event.r#type, INPUT_KEYBOARD);
                let key = unsafe { event.Anonymous.ki };
                assert_eq!((key.wVk.0, key.wScan, key.dwFlags, key.dwExtraInfo), (0, unit, flags, OURS));
            }
        }
    }
    #[test]
    fn projection_flyout_can_take_just_the_press_of_p() {
        const P: u16 = 0x50;
        for win in [LWIN, VK_RWIN.0] {
            for on in [ALL, On { win_only: true, win: false, ..ALL }] {
                let mut m = Machine::default();
                m.step(win, true, &on, 13419, false);
                assert_eq!(m.step(P, false, &on, 13560, false), Verdict::default());
                assert_eq!(m.step(win, false, &on, 13565, false), Verdict { mask: true, ..Default::default() });
                assert_eq!(run(&mut m, &on, &[(win, true), (win, false)])[1].key, Some(Key::Win));
                assert_eq!(run(&mut m, &on, &[(P, true), (win, true), (P, false), (win, false)])[3].key, Some(Key::Win));
            }
            for on in [On { their_start: true, ..ALL }, On { win: false, ..ALL }] {
                let v = run(&mut Machine::default(), &on, &[(win, true), (P, false), (win, false)]);
                assert!(v.iter().all(|v| *v == Verdict::default()));
            }
        }
    }
    #[test]
    fn win_alone_opens_start_and_hides_it_from_windows() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (LWIN, true), (LWIN, false)]);
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::Win) });
        assert!(v.iter().all(|v| !v.swallow));
    }
    #[test]
    fn a_mismatched_injected_win_does_not_consume_the_pending_tap() {
        let mut tap = Some((LWIN, 100));
        assert!(!replay_tap(&mut tap, VK_RWIN.0, 120, true));
        assert_eq!(tap, Some((LWIN, 100)));
        assert!(!replay_tap(&mut tap, LWIN, 201, true), "the replay window is only 100 ms");
        assert_eq!(tap, Some((LWIN, 100)));
        assert!(replay_tap(&mut tap, LWIN, 150, true));
        assert!(tap.is_none());
        assert!(!replay_tap(&mut tap, LWIN, 151, true));
    }
    #[test]
    fn only_some_keys_change_the_language() {
        let none = Held { win: false, alt: false, shift: false, ctrl: false };
        let shift = Held { shift: true, ..none };
        let says = |v: VIRTUAL_KEY, down, h, modes| may_change_language(v.0, down, h, modes);
        // Alt+Shift, Ctrl+Shift and Win+Space, when they are let go.
        for (v, h) in [(VK_LSHIFT, Held { alt: true, ..shift }), (VK_LMENU, Held { alt: true, ..shift }), (VK_LCONTROL, Held { ctrl: true, ..shift }), (VK_LWIN, Held { win: true, ..none })] {
            assert_eq!([says(v, true, h, false), says(v, false, h, false)], [false, true]);
        }
        // Capital letters are written all the time. Only an input method takes Shift for more.
        assert_eq!([says(VK_LSHIFT, false, shift, false), says(VK_LSHIFT, false, shift, true)], [false, true]);
        for ctrl in [VK_LCONTROL, VK_RCONTROL, VK_CONTROL] {
            let held = Held { ctrl: true, ..none };
            assert!(!says(ctrl, true, held, true));
            assert!(!says(ctrl, false, held, false));
            assert!(says(ctrl, false, held, true));
        }
        assert!(!says(VK_LMENU, false, Held { alt: true, ..none }, true));
        assert_eq!([says(VK_CAPITAL, true, none, false), says(VK_CAPITAL, false, none, false)], [false, true]);
        assert_eq!([says(VK_KANJI, true, none, false), says(VK_KANJI, true, none, true)], [false, true]);
        assert!(!says(VK_ESCAPE, true, none, true) && !says(VK_A, false, shift, true) && !says(VK_SPACE, false, none, true));
    }
    #[test]
    fn a_shortcut_lets_go_of_every_key() {
        let (ctrl, win) = (VK_LCONTROL, VK_LWIN);
        assert_eq!(strokes(&[win], VK_V), [(win, false), (VK_V, false), (VK_V, true), (win, true)]);
        assert_eq!(strokes(&[ctrl, win], VK_RIGHT), [(ctrl, false), (win, false), (VK_RIGHT, false), (VK_RIGHT, true), (win, true), (ctrl, true)]);
        assert_eq!(strokes(&[win], VK_TAB), [(win, false), (VK_TAB, false), (VK_TAB, true), (win, true)]);
    }
    #[test]
    fn windows_shortcuts_stay_with_windows() {
        // Win+E, Win+Shift+S
        for keys in [&[(LWIN, true), (0x45, true), (0x45, false), (LWIN, false)][..], &[(LWIN, true), (VK_LSHIFT.0, true), (0x53, true), (0x53, false), (VK_LSHIFT.0, false), (LWIN, false)]] {
            assert!(run(&mut Machine::default(), &ALL, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn game_mode_keeps_win_combinations_native() {
        let on = On { win_only: true, win: false, alt_tab: false, volume: false, clips: false, notes: false, ..ALL };
        for win in [LWIN, VK_RWIN.0] {
            let press = [(win, true), (win, false)];
            assert_eq!(run(&mut Machine::default(), &on, &press)[1], Verdict { swallow: false, mask: true, key: Some(Key::Win) });
            for key in [VK_A.0, VK_S.0, VK_V.0, VK_E.0, VK_1.0] {
                let chord = [(win, true), (key, true), (key, false), (win, false)];
                assert!(run(&mut Machine::default(), &on, &chord).iter().all(|v| *v == Verdict::default()));
            }
        }
        let keys = [(ALT, true), (TAB, true), (TAB, false), (ALT, false), (VK_VOLUME_UP.0, true), (VK_VOLUME_UP.0, false)];
        assert!(run(&mut Machine::default(), &on, &keys).iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn when_windows_takes_no_keys_from_us() {
        for on in [On { deaf: true, ..ALL }, On { deaf: true, win_only: true, win: false, clips: false, notes: false, ..ALL }] {
            // On its own: Windows hears nothing of it, so it cannot open its Start either.
            let v = run(&mut Machine::default(), &on, &[(LWIN, true), (LWIN, true), (LWIN, false)]);
            assert!(v.iter().all(|v| v.swallow));
            assert_eq!((v[0].key, v[1].key, v[2].key), (None, None, Some(Key::Win)));
            // What Windows would do with it is left to the shell, and what nobody can do goes to the game.
            let v = run(&mut Machine::default(), &on, &[(LWIN, true), (VK_E.0, true), (VK_E.0, false), (VK_W.0, true), (VK_W.0, false), (LWIN, false), (VK_E.0, true)]);
            assert_eq!((v[1].key, v[1].swallow, v[2].swallow), (Some(Key::Native(VK_E.0, false)), true, true));
            assert!(v[3..5].iter().all(|v| *v == Verdict::default()));
            assert_eq!((v[5].swallow, v[5].key), (true, None), "Start must not open afterwards");
            assert_eq!(v[6], Verdict::default());
        }
        let v = run(&mut Machine::default(), &On { deaf: true, ..ALL }, &[(LWIN, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!((v[1].key, v[3].key), (Some(Key::App(2, false)), None));
        // To a side, and with Shift to the next screen, whichever of the two is let go first.
        for arrow in [VK_LEFT.0, VK_RIGHT.0] {
            let on = On { deaf: true, ..ALL };
            let v = run(&mut Machine::default(), &on, &[(LWIN, true), (arrow, true), (arrow, true), (LWIN, false), (arrow, false), (arrow, true)]);
            assert_eq!((v[1].key, v[2].key, v[3].key), (Some(Key::Native(arrow, false)), None, None));
            assert!(v[..5].iter().all(|v| v.swallow) && v[5] == Verdict::default());
            let shift = VK_LSHIFT.0;
            let v = run(&mut Machine::default(), &on, &[(LWIN, true), (shift, true), (arrow, true), (shift, false), (arrow, false), (LWIN, false)]);
            assert_eq!((v[2].key, v[5].key), (Some(Key::Native(arrow, true)), None));
            assert!([0, 2, 4, 5].iter().all(|n| v[*n].swallow) && !v[1].swallow && !v[3].swallow, "Windows knows Shift and needs its release");
            // Where Windows takes our keys, it does all of it by itself.
            let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (arrow, true), (arrow, false), (LWIN, false)]);
            assert!(v.iter().all(|v| *v == Verdict::default()));
        }
        // Win left to Windows stays with Windows, whatever becomes of our keys.
        let v = run(&mut Machine::default(), &On { deaf: true, win: false, ..ALL }, &[(LWIN, true), (LWIN, false)]);
        assert!(v.iter().all(|v| !v.swallow && v.key.is_none()));
        // Several while it is held, although Windows says that it is not.
        let mut m = Machine::default();
        let on = On { deaf: true, ..ALL };
        let none = Held { win: false, alt: false, shift: false, ctrl: false };
        let mut at = |vk: u16, down: bool, now: u32| {
            m.agree(vk, none, now);
            m.step(vk, down, &on, now, false)
        };
        at(LWIN, true, 0);
        for t in [1000, 3000, 6000] {
            assert_eq!(at(VK_UP.0, true, t).key, Some(Key::Native(VK_UP.0, false)));
            at(VK_UP.0, false, t + 50);
        }
        assert_eq!(at(VK_E.0, true, 20_000), Verdict::default(), "nobody holds it for that long");
    }
    #[test]
    fn typing_does_not_renew_a_lost_hidden_win() {
        let on = On { deaf: true, ..ALL };
        let none = Held { win: false, alt: false, shift: false, ctrl: false };
        let mut m = Machine::default();
        let start = u32::MAX - 3500;
        let mut at = |vk: u16, down: bool, elapsed: u32| {
            let now = start.wrapping_add(elapsed);
            m.agree(vk, none, now);
            m.step(vk, down, &on, now, false)
        };
        assert!(at(LWIN, true, 0).swallow);
        assert!(at(LWIN, true, 1000).swallow);
        for t in [2000, 4000, 5500] {
            at(VK_W.0, true, t);
            at(VK_W.0, false, t + 10);
        }
        assert_eq!(at(VK_E.0, true, 5700).key, Some(Key::Native(VK_E.0, false)));
        assert!(at(VK_E.0, false, 5800).swallow);
        assert_eq!(at(VK_R.0, true, 6000), Verdict::default());
        assert_eq!(at(VK_R.0, false, 6100), Verdict::default());
    }
    #[test]
    fn session_change_forgets_swallowed_digits_and_function_keys_once() {
        let on = On { desk_keys: true, profile_key: VK_F9.0 as u8, ..ALL };
        let press = |vk| {
            begin_event();
            STATE.with_borrow_mut(|(m, _)| m.step(vk, true, &on, 0, false))
        };
        press(LWIN);
        press(VK_LCONTROL.0);
        assert_eq!(press(0x31).key, Some(Key::Desktop(0)));
        assert_eq!(press(VK_F9.0).key, Some(Key::BarProfile));
        reset_chord();
        assert_eq!(press(0x31), Verdict::default());
        assert_eq!(press(VK_F9.0), Verdict::default());
        press(ALT);
        assert_eq!(press(TAB).key, Some(Key::Switch(false)));
        STATE.set((Machine::default(), None));
    }
    #[test]
    fn a_deferred_alt_must_reach_windows_before_the_first_switch_is_taken() {
        let none = Held { win: false, alt: false, shift: false, ctrl: false };
        for (key, expected) in [(TAB, Key::Switch(false)), (VK_OEM_3.0, Key::SwitchApp(false))] {
            let on = On { above_tab: key != TAB, ..ALL };
            for arrives in [false, true] {
                let mut m = Machine::default();
                m.step(ALT, true, &ALL, 10, false);
                assert!(m.check_alt(key, none, &on));
                assert!(!m.check_alt(key, Held { alt: true, ..none }, &on));
                assert!(!m.check_alt(key, none, &On { locked: true, ..on }));
                assert!(!m.check_alt(key, none, &On { above_tab: false, alt_tab: false, ..on }));
                if key != TAB {
                    assert!(!m.check_alt(key, Held { ctrl: true, ..none }, &on));
                }
                if arrives {
                    m.step(ALT, true, &ALL, 11, true);
                }
                m.agree(key, Held { alt: arrives, ..none }, 12);
                let press = m.step(key, true, &on, 12, false);
                assert_eq!(press.key, arrives.then_some(expected));
                assert_eq!(press.swallow, arrives);
                assert!(!m.check_alt(key, none, &on));
                assert_eq!(m.step(key, false, &on, 13, false).swallow, arrives);
            }
        }
    }
    #[test]
    fn game_switcher_works_with_or_without_start() {
        for win_only in [false, true] {
            let on = On { win_only, win: false, volume: false, clips: false, notes: false, ..ALL };
            let mut m = Machine::default();
            let start = run(&mut m, &on, &[(ALT, true), (TAB, true)]);
            assert_eq!(start[1], Verdict { swallow: true, mask: false, key: Some(Key::Switch(false)) });
            let switching = On { switching: true, ..on };
            let next = run(&mut m, &switching, &[(TAB, false), (VK_LSHIFT.0, true), (TAB, true), (TAB, false), (VK_LSHIFT.0, false), (ALT, false)]);
            assert!(next[0].swallow);
            assert_eq!(next[2].key, Some(Key::Switch(true)));
            assert_eq!(next[5].key, Some(Key::SwitchDone));
        }
    }
    #[test]
    fn app_menu_uses_either_modifier_order_but_leaves_altgr_alone() {
        for (a, b) in [(LWIN, ALT), (ALT, LWIN)] {
            let chord = [(a, true), (b, true), (0x39, true), (b, false), (a, false), (0x39, true), (0x39, false)];
            let v = run(&mut Machine::default(), &ALL, &chord);
            assert_eq!(v.iter().filter_map(|v| v.key).collect::<Vec<_>>(), [Key::AppMenu(8)]);
            assert!(v[2].mask && v[2].swallow && v[5].swallow && v[6].swallow);
            assert!(!run(&mut Machine::default(), &On { win: false, ..ALL }, &chord)[2].swallow);
        }
        for extra in [VK_LCONTROL, VK_LSHIFT] {
            let v = run(&mut Machine::default(), &ALL, &[(extra.0, true), (VK_RMENU.0, true), (LWIN, true), (0x31, true)]);
            assert_eq!(v[3], Verdict::default());
        }
    }
    #[test]
    fn admin_chord_works_in_any_order_without_repeating() {
        let (w, c, s) = (LWIN, VK_LCONTROL.0, VK_LSHIFT.0);
        for [a, b, d] in [[w, c, s], [w, s, c], [c, w, s], [c, s, w], [s, w, c], [s, c, w]] {
            let chord = [(a, true), (b, true), (d, true), (0x39, true), (0x39, true), (d, false), (b, false), (a, false), (0x39, true), (0x39, false)];
            let v = run(&mut Machine::default(), &ALL, &chord);
            assert_eq!(v.iter().filter_map(|v| v.key).collect::<Vec<_>>(), [Key::AppAdmin(8)]);
            assert!(v[3].mask && v[4].swallow && v[8].swallow && v[9].swallow);
            assert!(!run(&mut Machine::default(), &On { win: false, ..ALL }, &chord)[3].swallow);
        }
        let v = run(&mut Machine::default(), &ALL, &[(c, true), (VK_RMENU.0, true), (s, true), (w, true), (0x31, true)]);
        assert_eq!(v[4], Verdict::default());
    }
    #[test]
    fn windows_exceptions_pass_the_entire_chord_but_not_start_or_other_bindings() {
        use WinShortcut::*;
        let shift = VK_LSHIFT.0;
        let ctrl = VK_LCONTROL.0;
        for (binding, chord) in [
            (App, vec![LWIN, 0x31]),
            (NewWindow, vec![shift, LWIN, 0x39]),
            (AppMenu, vec![LWIN, VK_LMENU.0, 0x32]),
            (Admin, vec![ctrl, LWIN, shift, 0x35]),
            (Quick, vec![LWIN, VK_A.0]),
            (Tray, vec![LWIN, VK_B.0]),
            (System, vec![LWIN, VK_X.0]),
            (Notifications, vec![LWIN, VK_N.0]),
            (Sound, vec![LWIN, ctrl, VK_V.0]),
        ] {
            let press = chord.iter().map(|&v| (v, true)).chain(chord.iter().rev().map(|&v| (v, false))).collect::<Vec<_>>();
            let on = On { pass_through: binding.bit(), ..ALL };
            let mut m = Machine::default();
            assert!(run(&mut m, &on, &press).iter().all(|v| *v == Verdict::default()), "{binding:?}");
            assert_eq!(run(&mut m, &on, &[(LWIN, true), (LWIN, false)])[1].key, Some(Key::Win));
            for key in WinShortcut::ALL {
                let other = On { pass_through: key.bit(), ..ALL };
                let handled = run(&mut Machine::default(), &other, &press);
                assert_eq!(handled[chord.len() - 1].swallow, *key != binding, "{binding:?}, {key:?}");
            }
        }
    }

    #[test]
    fn numbered_apps() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x33, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::App(2, false)) });
        assert_eq!(v[2], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None }, "start must not open afterwards");
    }
    #[test]
    fn win_x_opens_one_menu_and_no_start() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (VK_X.0, true), (VK_X.0, true), (VK_X.0, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::System) });
        assert!(v[2].swallow && v[3].swallow && v[2..].iter().all(|v| v.key.is_none()));
        assert_eq!(run(&mut Machine::default(), &On { win: false, ..ALL }, &[(LWIN, true), (VK_X.0, true)])[1], Verdict::default());
    }
    #[test]
    fn win_n_opens_notifications() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x4E, true), (0x4E, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::Notifications) });
        assert!(v[2].swallow);
        assert_eq!(v[3], Verdict { swallow: false, mask: true, key: None });
        // With nothing to show here, it stays with Windows.
        let v = run(&mut Machine::default(), &On { search: false, ..ALL }, &[(LWIN, true), (0x53, true), (0x53, false), (LWIN, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()), "Win+S is that of Windows");
        let v = run(&mut Machine::default(), &On { notes: false, ..ALL }, &[(LWIN, true), (0x4E, true), (0x4E, false), (LWIN, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn only_unmodified_win_r_is_taken_and_only_when_enabled() {
        let press = [(LWIN, true), (VK_R.0, true), (VK_R.0, true), (VK_R.0, false), (LWIN, false)];
        assert!(run(&mut Machine::default(), &ALL, &press)[1..4].iter().all(|v| *v == Verdict::default()));
        for win in [false, true] {
            let on = On { win, run: true, ..ALL };
            let v = run(&mut Machine::default(), &on, &press);
            assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::Run) });
            assert!(v[2].swallow && v[3].swallow && v[2..].iter().all(|v| v.key.is_none()));
            for modifier in [VK_LSHIFT.0, VK_LCONTROL.0, VK_LMENU.0] {
                let v = run(&mut Machine::default(), &on, &[(LWIN, true), (modifier, true), (VK_R.0, true)]);
                assert_eq!(v[2], Verdict::default());
            }
        }
    }
    #[test]
    fn win_t_is_optional_and_does_not_repeat_or_take_modified_chords() {
        let press = [(LWIN, true), (VK_T.0, true), (VK_T.0, true), (VK_T.0, false), (LWIN, false)];
        for on in [ALL, On { win: false, ..ALL }] {
            let v = run(&mut Machine::default(), &on, &press);
            assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::Bar) });
            assert!(v[2].swallow && v[3].swallow && v[2..].iter().all(|v| v.key.is_none()));
        }
        assert!(run(&mut Machine::default(), &On { bar: false, ..ALL }, &press)[1..4].iter().all(|v| *v == Verdict::default()));
        for modifier in [VK_LSHIFT.0, VK_LCONTROL.0, VK_LMENU.0] {
            let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (modifier, true), (VK_T.0, true)]);
            assert_eq!(v[2], Verdict::default());
        }
    }
    #[test]
    fn what_was_copied() {
        const V: u16 = 0x56;
        let press = [(LWIN, true), (V, true), (V, true), (V, false), (LWIN, false)];
        // With and without the Windows key itself; neither opens the Start menu of Windows afterwards.
        for on in [ALL, On { win: false, ..ALL }] {
            let v = run(&mut Machine::default(), &on, &press);
            assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::Clips) });
            assert_eq!((v[2].key, v[2].swallow, v[3].swallow), (None, true, true));
            assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None });
        }
        // Otherwise the list of Windows opens, and Win+Shift+V is somebody else's.
        for (on, keys) in [(On { clips: false, ..ALL }, &press[..]), (ALL, &[(LWIN, true), (VK_LSHIFT.0, true), (V, true), (V, false)])] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| *v == Verdict::default()));
        }
        // Nothing else is touched when only this is on.
        let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &[(LWIN, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn sound_shortcut() {
        const CTRL: u16 = VK_LCONTROL.0;
        const V: u16 = 0x56;
        // Ctrl then Win then V.
        let v = run(&mut Machine::default(), &ALL, &[(CTRL, true), (LWIN, true), (V, true), (V, true), (V, false), (LWIN, false), (CTRL, false)]);
        assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::Sound) });
        assert_eq!((v[3].key, v[3].swallow, v[4].swallow), (None, true, true));
        assert_eq!(v[5], Verdict { swallow: false, mask: true, key: None }, "start must not open afterwards");
        // Win then Ctrl then V.
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (CTRL, true), (V, true), (V, false), (CTRL, false), (LWIN, false)]);
        assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::Sound) });
        assert!(v[3].swallow);
        // Ctrl+Win+Shift+V and win: false stay with Windows.
        for (on, keys) in [
            (ALL, &[(CTRL, true), (LWIN, true), (VK_LSHIFT.0, true), (V, true), (V, false), (VK_LSHIFT.0, false), (LWIN, false), (CTRL, false)][..]),
            (On { win: false, ..ALL }, &[(CTRL, true), (LWIN, true), (V, true), (V, false), (LWIN, false), (CTRL, false)][..]),
        ] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn alt_tab() {
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(ALT, true), (TAB, true)]);
        assert_eq!(v[1].key, Some(Key::Switch(false)));
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(TAB, false), (0x31, true), (ALT, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::SwitchKey(0x31)) });
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::SwitchDone) });
    }
    #[test]
    fn alt_release_after_an_explicit_choice_does_not_switch_again() {
        let mut m = Machine::default();
        let on = On { switching: true, ..ALL };
        run(&mut m, &ALL, &[(ALT, true), (TAB, true)]);
        let choice = run(&mut m, &on, &[(TAB, false), (VK_RETURN.0, true)]);
        assert_eq!(choice[1].key, Some(Key::SwitchKey(VK_RETURN.0)));
        // The explicit choice has already closed the switcher.
        let released = run(&mut m, &ALL, &[(VK_RETURN.0, false), (ALT, false)]);
        assert!(released.iter().all(|v| v.key.is_none()));
        assert!(released[1].mask);
    }
    #[test]
    fn a_native_takeover_gets_the_rest_of_this_chord_but_not_the_next() {
        let mut m = Machine::default();
        assert_eq!(run(&mut m, &ALL, &[(ALT, true), (TAB, true)])[1].key, Some(Key::Switch(false)));
        m.yield_switcher();
        assert!(m.step(TAB, false, &ALL, 0, false).swallow, "release matches the press we already took");
        let above = On { above_tab: true, ..ALL };
        assert_eq!(m.step(VK_OEM_3.0, true, &above, 0, false), Verdict::default());
        assert_eq!(m.step(VK_OEM_3.0, false, &above, 0, false), Verdict::default());
        assert!(run(&mut m, &ALL, &[(TAB, true), (TAB, false), (ALT, false)]).iter().all(|v| *v == Verdict::default()));
        assert_eq!(run(&mut m, &ALL, &[(ALT, true), (TAB, true)])[1].key, Some(Key::Switch(false)));
    }
    #[test]
    fn alt_tab_is_left_to_windows_where_only_it_can_switch() {
        let mut m = Machine::default();
        let locked = On { locked: true, ..ALL };
        assert!(run(&mut m, &locked, &[(ALT, true), (TAB, true), (TAB, false)]).iter().all(|v| *v == Verdict::default()));
        let above = On { above_tab: true, ..locked };
        assert_eq!(m.step(VK_OEM_3.0, true, &above, 0, false), Verdict::default(), "and the key above Tab to the app");
        // The list of Windows is in front now.
        assert!(run(&mut m, &ALL, &[(TAB, true), (TAB, false), (ALT, false)]).iter().all(|v| *v == Verdict::default()));
        assert_eq!(run(&mut m, &ALL, &[(ALT, true), (TAB, true)])[1].key, Some(Key::Switch(false)));
    }
    #[test]
    fn alt_and_the_key_above_tab() {
        const KEY: u16 = VK_OEM_3.0;
        // `on.above_tab` is about one key, so each is typed with its own.
        let typed = |on: &On, keys: &[(u16, bool)]| {
            let (mut m, mut switching) = (Machine::default(), false);
            let one = |k: &(u16, bool)| {
                let v = m.step(k.0, k.1, &On { switching, above_tab: on.above_tab && k.0 == KEY, ..ALL }, 0, false);
                switching |= matches!(v.key, Some(Key::Switch(_) | Key::SwitchApp(_)));
                v
            };
            keys.iter().map(one).collect::<Vec<_>>()
        };
        let on = On { above_tab: true, ..ALL };
        let v = typed(&on, &[(ALT, true), (KEY, true), (KEY, false), (VK_LSHIFT.0, true), (KEY, true), (KEY, false), (VK_LSHIFT.0, false), (TAB, true), (TAB, false), (ALT, false)]);
        assert_eq!((v[1].key, v[4].key, v[7].key), (Some(Key::SwitchApp(false)), Some(Key::SwitchApp(true)), Some(Key::Switch(false))));
        assert!([1, 2, 4, 5].iter().all(|n| v[*n].swallow));
        assert_eq!(v[9], Verdict { swallow: false, mask: true, key: Some(Key::SwitchDone) });
        // Alt let go first: the release still goes where the press went.
        let v = typed(&on, &[(ALT, true), (KEY, true), (ALT, false), (KEY, false), (KEY, true), (KEY, false)]);
        assert!(v[3].swallow && v[4..] == [Verdict::default(), Verdict::default()]);
        // Pressed before Alt, on its own, with AltGr, with Win, or switched off, it is not ours.
        for (on, keys) in [
            (&on, &[(KEY, true), (ALT, true), (KEY, false), (ALT, false)][..]),
            (&on, &[(KEY, true), (KEY, false)]),
            (&on, &[(VK_LCONTROL.0, true), (VK_RMENU.0, true), (KEY, true), (KEY, false), (VK_LCONTROL.0, false), (VK_RMENU.0, false)]),
            (&on, &[(LWIN, true), (ALT, true), (KEY, true), (KEY, false), (ALT, false), (LWIN, false)]),
            (&ALL, &[(ALT, true), (KEY, true), (KEY, false), (ALT, false)]),
        ] {
            assert!(typed(on, keys).iter().all(|v| *v == Verdict::default()), "{keys:?}");
        }
    }
    #[test]
    fn ctrl_w_closes_a_window_in_the_switcher() {
        const CTRL: u16 = VK_LCONTROL.0;
        const W: u16 = VK_W.0;
        let on = On { switching: true, ..ALL };
        let close = Some(Key::SwitchKey(VK_DELETE.0));
        let mut m = Machine::default();
        run(&mut m, &ALL, &[(ALT, true), (TAB, true), (TAB, false)]);
        let v = run(&mut m, &on, &[(W, true), (W, false), (CTRL, true), (W, true), (W, true), (W, false), (CTRL, false), (W, true), (W, false), (ALT, false)]);
        assert_eq!((v[0].key, v[3].key, v[4].key, v[7].key), (Some(Key::SwitchKey(W)), close, None, Some(Key::SwitchKey(W))), "only with Ctrl, and once");
        assert!(v[3].swallow && v[4].swallow && v[5].swallow && !v[2].swallow && !v[6].swallow);
        assert_eq!(v[9].key, Some(Key::SwitchDone));
        let v = run(&mut m, &on, &[(ALT, true), (VK_DELETE.0, true), (VK_DELETE.0, true), (VK_DELETE.0, false), (VK_DELETE.0, true)]);
        assert_eq!((v[1].key, v[2].key, v[4].key), (close, None, close), "Delete does the same");
        // The keyboard sends Ctrl with AltGr.
        let mut m = Machine::default();
        run(&mut m, &ALL, &[(CTRL, true), (VK_RMENU.0, true), (TAB, true), (TAB, false)]);
        assert_eq!(run(&mut m, &on, &[(W, true)])[0].key, Some(Key::SwitchKey(W)));
    }
    #[test]
    fn releases_follow_their_presses() {
        const CTRL: u16 = VK_LCONTROL.0;
        const W: u16 = 0x57;
        let mut m = Machine::default();
        // AltGr is Ctrl and Alt together; W was held before.
        run(&mut m, &ALL, &[(W, true), (CTRL, true), (VK_RMENU.0, true), (TAB, true)]);
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(W, true), (W, false), (CTRL, false), (TAB, false), (0x31, true), (VK_RMENU.0, false)]);
        assert!(v[0].swallow, "repeats belong to the switcher");
        assert!(!v[1].swallow && !v[2].swallow, "Windows saw these go down");
        assert!(v[3].swallow, "and this one it did not");
        assert!(run(&mut m, &ALL, &[(0x31, false)])[0].swallow, "even when the switcher is gone");
        // Win+3, and Win is let go first: what repeats now is typed.
        let v = run(&mut m, &ALL, &[(LWIN, true), (0x33, true), (LWIN, false), (0x33, true), (0x33, false)]);
        assert!(v[1].swallow && !v[3].swallow && !v[4].swallow);
    }
    #[test]
    fn a_release_that_never_came() {
        let mut m = Machine::default();
        // Win+L; Win is let go on the lock screen.
        run(&mut m, &ALL, &[(LWIN, true), (0x4C, true)]);
        m.agree(0x41, Held { win: false, alt: false, shift: false, ctrl: false }, 100);
        assert_eq!(m.step(0x41, true, &ALL, 100, false), Verdict::default(), "just the letter a");
    }
    #[test]
    fn deferred_win_and_injected_replay_for_win_space() {
        let no_win = Held { win: false, alt: false, shift: false, ctrl: false };
        let mut m = Machine::default();
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict::default());
        m.agree(VK_SPACE.0, no_win, 110);
        assert_eq!(m.step(VK_SPACE.0, true, &ALL, 110, false), Verdict::default());
        // A downstream hook (e.g. PowerToys) re-injects Win down.
        assert_eq!(m.step(LWIN, true, &ALL, 110, true), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 220, false), Verdict::default());
        m.agree(VK_SPACE.0, no_win, 236);
        assert_eq!(m.step(VK_SPACE.0, false, &ALL, 236, false), Verdict::default());
    }
    #[test]
    fn deferred_win_and_injected_replay_for_win_v_passthrough_and_kept() {
        const V: u16 = 0x56;
        let no_win = Held { win: false, alt: false, shift: false, ctrl: false };

        // Passthrough (clips: false): system Win+V opens and releasing Win neither masks nor opens Start.
        let mut m = Machine::default();
        let off = On { clips: false, ..ALL };
        assert_eq!(m.step(LWIN, true, &off, 0, false), Verdict::default());
        m.agree(V, no_win, 200);
        assert_eq!(m.step(V, true, &off, 200, false), Verdict::default());
        assert_eq!(m.step(LWIN, true, &off, 200, true), Verdict::default());
        assert_eq!(m.step(V, false, &off, 300, false), Verdict::default());
        assert_eq!(m.step(LWIN, false, &off, 360, false), Verdict::default());

        // Kept (clips: true): Win+V is swallowed and emits Key::Clips; releasing Win only masks.
        let mut m = Machine::default();
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict::default());
        m.agree(V, no_win, 200);
        assert_eq!(m.step(V, true, &ALL, 200, false), Verdict { swallow: true, mask: true, key: Some(Key::Clips) });
        assert_eq!(m.step(LWIN, true, &ALL, 200, true), Verdict::default());
        assert_eq!(m.step(V, false, &ALL, 300, false), Verdict { swallow: true, mask: false, key: None });
        assert_eq!(m.step(LWIN, false, &ALL, 360, false), Verdict { swallow: false, mask: true, key: None });
    }
    #[test]
    fn only_an_immediate_injected_echo_of_the_same_start_tap_is_masked() {
        fn tap(m: &mut Machine, win: u16, at: u32, injected: bool) -> Option<Key> {
            m.step(win, true, &ALL, at.wrapping_sub(1), injected);
            let v = m.step(win, false, &ALL, at, injected);
            assert!(v.mask);
            v.key
        }
        let mut m = Machine::default();
        assert_eq!(tap(&mut m, LWIN, u32::MAX - 10, false), Some(Key::Win));
        assert_eq!(tap(&mut m, LWIN, 20, true), None);
        assert_eq!(tap(&mut m, LWIN, 30, true), Some(Key::Win));
        for (key, at, injected) in [(LWIN, 100, false), (LWIN, 125, false), (VK_RWIN.0, 140, true), (LWIN, 200, false), (LWIN, 301, true)] {
            assert_eq!(tap(&mut m, key, at, injected), Some(Key::Win));
        }
        assert_eq!(tap(&mut m, LWIN, 350, false), Some(Key::Win));
        m.step(VK_A.0, true, &ALL, 360, false);
        m.step(VK_A.0, false, &ALL, 370, false);
        assert_eq!(tap(&mut m, LWIN, 380, true), Some(Key::Win));
    }
    #[test]
    fn a_win_key_sent_by_a_program() {
        let mut m = Machine::default();
        let mut sent = |vk, down| m.step(vk, down, &ALL, 0, true);
        assert_eq!(sent(LWIN, true), Verdict::default());
        assert_eq!(sent(LWIN, false), Verdict { swallow: false, mask: true, key: Some(Key::Win) });
        sent(LWIN, true);
        assert_eq!(sent(0x56, true), Verdict { swallow: true, mask: true, key: Some(Key::Clips) });
        sent(0x56, false);
        assert_eq!(sent(LWIN, false), Verdict { swallow: false, mask: true, key: None });
        // The next one is by hand again, and only the finger ends it.
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 0, true), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 0, false).key, Some(Key::Win));
    }
    #[test]
    fn stray_win_release_does_not_open_start() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, false)]);
        assert_eq!(v[0], Verdict::default());
    }
    #[test]
    fn agree_clearing_win_suppresses_start_on_release() {
        let mut m = Machine::default();
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict::default());
        // After 2s without Windows reporting Win held, agree() clears win and marks used.
        m.agree(VK_SPACE.0, Held { win: false, alt: false, shift: false, ctrl: false }, 2500);
        assert_eq!(m.step(VK_SPACE.0, true, &ALL, 2500, false), Verdict::default());
        assert_eq!(m.step(VK_SPACE.0, false, &ALL, 2510, false), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 2520, false), Verdict::default());
    }
    #[test]
    fn both_win_keys_held() {
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(LWIN, true), (VK_RWIN.0, true), (0x33, true), (VK_RWIN.0, false), (LWIN, false)]);
        assert_eq!(v[0], Verdict::default());
        assert_eq!(v[1], Verdict::default());
        assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::App(2, false)) });
        assert_eq!(v[3], Verdict::default());
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None });
    }
    #[test]
    fn win_release_after_modifiers_or_without_press() {
        const CTRL: u16 = VK_LCONTROL.0;
        const SHIFT: u16 = VK_LSHIFT.0;
        // Modifiers held before Win, or Shift pressed with Win, must not open Start on Win release.
        for keys in [
            &[(CTRL, true), (LWIN, true), (LWIN, false), (CTRL, false)][..],
            &[(ALT, true), (LWIN, true), (LWIN, false), (ALT, false)][..],
            &[(SHIFT, true), (LWIN, true), (LWIN, false), (SHIFT, false)][..],
            &[(LWIN, true), (SHIFT, true), (SHIFT, false), (LWIN, false)][..],
        ] {
            assert!(run(&mut Machine::default(), &ALL, keys).iter().all(|v| !v.swallow && !v.mask && v.key.is_none()));
        }
        // Win+Shift+1 still launches a new window and masks Windows Start on release, in either modifier order.
        for keys in [
            &[(LWIN, true), (SHIFT, true), (0x31, true), (0x31, false), (SHIFT, false), (LWIN, false)][..],
            &[(SHIFT, true), (LWIN, true), (0x31, true), (0x31, false), (LWIN, false), (SHIFT, false)][..],
        ] {
            let v = run(&mut Machine::default(), &ALL, keys);
            assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::App(0, true)) });
            let release = v.iter().zip(keys).find(|(_, k)| *k == &(LWIN, false)).unwrap().0;
            assert_eq!(*release, Verdict { swallow: false, mask: true, key: None });
        }
        // Alt was let go where we could not see it, over a program running as administrator.
        let mut m = Machine::default();
        m.step(ALT, true, &ALL, 0, false);
        m.agree(LWIN, Held { win: false, alt: false, shift: false, ctrl: false }, 0);
        assert_eq!(run(&mut m, &ALL, &[(LWIN, true), (LWIN, false)])[1].key, Some(Key::Win));
    }
    #[test]
    fn ctrl_esc_opens_start() {
        const CTRL: u16 = VK_LCONTROL.0;
        const ESC: u16 = VK_ESCAPE.0;
        let v = run(&mut Machine::default(), &ALL, &[(CTRL, true), (ESC, true), (ESC, true), (ESC, false), (CTRL, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Win) });
        assert_eq!(v[2], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
        assert!(v[3].swallow && !v[4].swallow);
        // During a game too, where only Win alone is ours.
        let game = On { win_only: true, win: false, alt_tab: false, volume: false, clips: false, notes: false, ..ALL };
        let v = run(&mut Machine::default(), &game, &[(CTRL, true), (ESC, true), (ESC, false), (CTRL, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Win) });
        assert!(v[2].swallow && !v[3].swallow);
        let v = run(&mut Machine::default(), &game, &[(CTRL, true), (VK_LSHIFT.0, true), (ESC, true), (ESC, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
        // Ctrl+Shift+Esc stays Task Manager, and handing Win back to Windows leaves Ctrl+Esc alone.
        let v = run(&mut Machine::default(), &ALL, &[(CTRL, true), (VK_LSHIFT.0, true), (ESC, true), (ESC, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
        let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &[(CTRL, true), (ESC, true), (ESC, false), (CTRL, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn ctrl_win_in_either_order_emits_no_mask_or_key() {
        const CTRL: u16 = VK_LCONTROL.0;
        for on in [ALL, On { win: false, ..ALL }] {
            for keys in [
                &[(LWIN, true), (CTRL, true), (CTRL, false), (LWIN, false)][..],
                &[(LWIN, true), (CTRL, true), (LWIN, false), (CTRL, false)][..],
                &[(CTRL, true), (LWIN, true), (LWIN, false), (CTRL, false)][..],
                &[(CTRL, true), (LWIN, true), (CTRL, false), (LWIN, false)][..],
            ] {
                assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| *v == Verdict::default()));
            }
        }
    }
    #[test]
    fn fullscreen_without_stepping_aside_checks_before_the_first_win_press() {
        let full = On { fullscreen: true, ..ALL };
        for win in [LWIN, VK_RWIN.0] {
            assert!(should_probe_deaf(win, true, false, false, &full, false));
            assert!(!should_probe_deaf(win, true, false, true, &full, false));
            assert!(!should_probe_deaf(win, true, true, false, &full, false));
            assert!(!should_probe_deaf(win, false, false, false, &full, false));
            assert!(!should_probe_deaf(win, true, false, false, &On { their_start: true, ..full }, false));
            assert!(!should_probe_deaf(win, true, false, false, &On { win: false, ..full }, false));
            let rejected = On { deaf: true, ..full };
            let v = run(&mut Machine::default(), &rejected, &[(win, true), (win, false)]);
            assert!(v.iter().all(|v| v.swallow));
            assert_eq!((v[0].key, v[1].key), (None, Some(Key::Win)));
        }
    }
    #[test]
    fn no_key_is_tried_out_where_windows_takes_them() {
        let game = On { win_only: true, win: false, ..ALL };
        let off = On { win: false, ..ALL };
        for win in [LWIN, VK_RWIN.0] {
            // Win+Space on the desktop: nothing extra for the program that is typed into.
            assert!(!should_probe_deaf(win, true, false, false, &ALL, false));
            // After a game that is still running refused one.
            assert!(should_probe_deaf(win, true, false, false, &ALL, true));
            assert!(!should_probe_deaf(win, true, false, true, &ALL, true), "Ctrl+Win belongs to others");
            for refused in [false, true] {
                assert!(should_probe_deaf(win, true, false, false, &game, refused));
                assert!(should_probe_deaf(win, true, false, true, &game, refused), "Ctrl held for the game");
                assert!(!should_probe_deaf(win, true, false, false, &off, refused));
                for on in [&ALL, &game] {
                    assert!(!should_probe_deaf(win, true, true, false, on, refused), "held");
                    assert!(!should_probe_deaf(win, false, false, false, on, refused), "let go");
                }
            }
        }
        for other in [VK_LCONTROL.0, 0x41] {
            assert!(!should_probe_deaf(other, true, false, false, &game, true));
        }
    }
    #[test]
    fn win_with_ctrl_held_opens_nothing_in_a_game() {
        let game = On { win_only: true, win: false, ..ALL };
        let v = run(&mut Machine::default(), &game, &[(VK_LCONTROL.0, true), (LWIN, true), (LWIN, false), (VK_LCONTROL.0, false)]);
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: None });
    }
    #[test]
    fn alt_shift_tab_goes_backwards_whatever_windows_knows_of_shift() {
        let held = |shift| Held { win: false, alt: true, shift, ctrl: false };
        let tab = |m: &mut Machine, shift, now| {
            m.agree(TAB, held(shift), now);
            m.step(TAB, true, &ALL, now, false).key
        };
        let mut m = Machine::default();
        m.step(ALT, true, &ALL, 0, false);
        assert_eq!(tab(&mut m, true, 5), Some(Key::Switch(true)), "held since before we could see it");
        assert_eq!(tab(&mut m, false, 6), Some(Key::Switch(false)), "let go of where we could not see it");
        m.step(VK_LSHIFT.0, true, &ALL, 10, false);
        assert_eq!(tab(&mut m, false, 20), Some(Key::Switch(true)), "Windows is late");
        assert_eq!(tab(&mut m, false, 2500), Some(Key::Switch(false)), "but not that late");
    }
    #[test]
    fn letting_go_of_one_shift_leaves_the_other() {
        let mut m = Machine::default();
        let keys = [(ALT, true), (VK_LSHIFT.0, true), (VK_RSHIFT.0, true), (VK_RSHIFT.0, false), (TAB, true), (VK_LSHIFT.0, false), (TAB, true)];
        let v = run(&mut m, &ALL, &keys);
        assert_eq!((v[4].key, v[6].key), (Some(Key::Switch(true)), Some(Key::Switch(false))));
    }
    #[test]
    fn everything_off_changes_nothing() {
        let off = On { win: false, alt_tab: false, volume: false, clips: false, notes: false, ..ALL };
        let v = run(&mut Machine::default(), &off, &[(LWIN, true), (0x31, true), (0x56, true), (LWIN, false), (ALT, true), (TAB, true), (ALT, false), (VK_VOLUME_UP.0, true)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }

    // A remapping tool such as PowerToys that swaps Win and Alt, as on a Mac keyboard. A hook installed after the
    // tool's sees the key as it was typed, then what the tool sends in its place, and Windows never learns of the first.
    // The keys on the right may be swapped for the ones on the left, or for each other.
    const SWAPPED: [[(u16, u16); 4]; 2] = [[(LWIN, ALT), (ALT, LWIN), (VK_RWIN.0, ALT), (VK_RMENU.0, LWIN)], [(LWIN, ALT), (ALT, LWIN), (VK_RWIN.0, VK_RMENU.0), (VK_RMENU.0, VK_RWIN.0)]];
    #[derive(Clone, Copy, Debug)]
    enum Order {
        NoRemap,
        SmoothFirst,
        ToolFirst,
    }
    const BOTH: [Order; 2] = [Order::SmoothFirst, Order::ToolFirst];
    /// Types the keys; what the shell was told, and how often the Start menu of Windows would open.
    fn type_keys(order: Order, keys: &[(u16, bool)]) -> (Vec<Key>, usize) {
        let [left, same] = SWAPPED.map(|table| type_on(&table, order, keys));
        assert_eq!(left, same, "{order:?} {keys:?}: the right keys swapped for left or for right ones");
        left
    }
    fn type_on(table: &[(u16, u16)], order: Order, keys: &[(u16, bool)]) -> (Vec<Key>, usize) {
        let (mut m, mut system, mut on) = (Machine::default(), [false; 256], ALL);
        let (mut told, mut alone, mut starts, mut now) = (vec![], false, 0, 0);
        for &(typed, down) in keys {
            now += 10;
            let sent = match order {
                Order::NoRemap => typed,
                _ => table.iter().find(|s| s.0 == typed).map_or(typed, |s| s.1),
            };
            let mut see = |m: &mut Machine, vk: u16, injected: bool, system: &[bool; 256], on: &mut On| {
                let held = |k: &[VIRTUAL_KEY]| k.iter().any(|k| system[k.0 as usize]);
                m.agree(vk, Held { win: held(&[VK_LWIN, VK_RWIN]), alt: held(&[VK_LMENU, VK_RMENU]), shift: held(&[VK_LSHIFT]), ctrl: held(&[VK_LCONTROL]) }, now);
                let v = m.step(vk, down, on, now, injected);
                if let Some(k) = v.key {
                    on.switching = matches!(k, Key::Switch(_) | Key::SwitchKey(_));
                    told.push(k);
                }
                v
            };
            if matches!(order, Order::SmoothFirst) && sent != typed {
                assert!(!see(&mut m, typed, false, &system, &mut on).swallow);
            }
            let v = see(&mut m, sent, sent != typed, &system, &mut on);
            if v.mask {
                alone = false;
            }
            if v.swallow {
                continue;
            }
            if sent == LWIN || sent == VK_RWIN.0 {
                if !down {
                    starts += usize::from(std::mem::take(&mut alone));
                } else if !system[sent as usize] {
                    alone = !system[ALT as usize] && !system[VK_RMENU.0 as usize];
                }
            } else {
                alone = false;
            }
            system[sent as usize] = down;
        }
        (told, starts)
    }
    fn chord(keys: &[u16]) -> Vec<(u16, bool)> {
        keys.iter().map(|k| (*k, true)).chain(keys.iter().rev().map(|k| (*k, false))).collect()
    }
    /// The keys that act as Win once swapped, and those that act as Alt.
    const AS_WIN: [u16; 2] = [ALT, VK_RMENU.0];
    const AS_ALT: [u16; 2] = [LWIN, VK_RWIN.0];

    #[test]
    fn a_remapped_win_key_alone_opens_our_start() {
        for order in BOTH {
            for k in AS_WIN {
                assert_eq!(type_keys(order, &chord(&[k])), (vec![Key::Win], 0), "{order:?} {k}");
                // Held long enough to repeat.
                assert_eq!(type_keys(order, &[(k, true), (k, true), (k, true), (k, false)]), (vec![Key::Win], 0), "{order:?} {k} held");
            }
        }
    }
    #[test]
    fn shortcuts_with_a_remapped_win_key() {
        for order in BOTH {
            for k in AS_WIN {
                // The remapped key let go after and before the other one.
                for keys in [chord(&[k, 0x31]), vec![(k, true), (0x31, true), (k, false), (0x31, false)]] {
                    assert_eq!(type_keys(order, &keys), (vec![Key::App(0, false)], 0), "{order:?} {k}");
                }
                assert_eq!(type_keys(order, &chord(&[k, 0x45])), (vec![], 0), "{order:?} {k} E");
            }
        }
    }
    #[test]
    fn a_win_key_remapped_to_alt() {
        for order in BOTH {
            for k in AS_ALT {
                assert_eq!(type_keys(order, &chord(&[k])), (vec![], 0), "{order:?} {k}");
                assert_eq!(type_keys(order, &chord(&[k, TAB])), (vec![Key::Switch(false), Key::SwitchDone], 0), "{order:?} {k} Tab");
            }
        }
    }
    #[test]
    fn a_press_of_alt_after_a_lost_release_still_counts() {
        let none = Held { win: false, alt: false, shift: false, ctrl: false };
        let alt_held = Held { alt: true, ..none };
        // The Win key after it may be a real one, or one sent by a program, as for a button of a mouse.
        for (deaf, sent) in [(false, false), (false, true), (true, false), (true, true)] {
            for (win, alt) in [(LWIN, ALT), (LWIN, VK_RMENU.0), (VK_RWIN.0, ALT), (VK_RWIN.0, VK_RMENU.0)] {
                let on = On { deaf, ..ALL };
                let mut m = Machine::default();
                // Let go of where we could not see it, as over a program running as administrator.
                m.agree(alt, none, 0);
                m.step(alt, true, &on, 0, false);
                // Later: Win down, the same Alt down, Win up.
                m.agree(win, none, 5000);
                m.step(win, true, &on, 5000, sent);
                m.agree(alt, none, 5010);
                m.step(alt, true, &on, 5010, false);
                m.agree(win, alt_held, 5020);
                let v = m.step(win, false, &on, 5020, sent);
                assert_eq!((v.key, v.mask), (None, false), "deaf {deaf}, sent {sent}, Win {win}, Alt {alt}");
            }
        }
    }
    #[test]
    fn a_lost_release_does_not_hide_an_alt_that_a_tool_sends() {
        let none = Held { win: false, alt: false, shift: false, ctrl: false };
        let mut m = Machine::default();
        m.agree(ALT, none, 0);
        m.step(ALT, true, &ALL, 0, false);
        // Later the typed Win key, the Alt sent in its place, and Tab.
        m.agree(LWIN, none, 5000);
        m.step(LWIN, true, &ALL, 5000, false);
        m.agree(ALT, none, 5000);
        m.step(ALT, true, &ALL, 5000, true);
        m.agree(TAB, Held { alt: true, ..none }, 5010);
        assert_eq!(m.step(TAB, true, &ALL, 5010, false).key, Some(Key::Switch(false)));
    }
    #[test]
    fn real_win_and_alt_together_open_nothing() {
        // Also when both are remapped: what one key types, the tool sends for the other.
        for order in [Order::NoRemap, Order::SmoothFirst, Order::ToolFirst] {
            for keys in [[ALT, LWIN], [LWIN, ALT]] {
                let [a, b] = keys;
                assert_eq!(type_keys(order, &chord(&keys)), (vec![], 0), "{order:?} {keys:?}");
                assert_eq!(type_keys(order, &[(a, true), (b, true), (a, false), (b, false)]), (vec![], 0), "{order:?} {keys:?}");
            }
        }
        assert_eq!(type_keys(Order::NoRemap, &chord(&[LWIN])), (vec![Key::Win], 0));
    }
}
