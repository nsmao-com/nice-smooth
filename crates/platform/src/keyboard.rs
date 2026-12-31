//! The languages of the keyboard: which there are, which one the window in front is typed into with, and changing it.
use crate::util::{hwnd, text};
use crate::Post;
use smooth_core::keyboard::{label, next, sign, writes_two_ways, Choice, Layout, Profile};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const LAYOUTS: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts";

// InputPane.TryShow is for a focused text field inside Smooth. A taskbar tap
// should leave focus with the program the user wants to type into.
#[interface("37c994e7-432b-4834-a2f7-dce1f13b834b")]
unsafe trait ITipInvocation: IUnknown {
    fn toggle(&self, window: HWND) -> HRESULT;
}

fn touch_host() -> Result<ITipInvocation> {
    const UI_HOST_NO_LAUNCH: GUID = GUID::from_u128(0x4ce576fa_83dc_4f88_951c_9d0782b4e376);
    unsafe { CoCreateInstance(&UI_HOST_NO_LAUNCH, None, windows::Win32::System::Com::CLSCTX_ALL) }
}

fn tab_tip() -> Option<std::path::PathBuf> {
    let dir = crate::apps::known_dir(&windows::Win32::UI::Shell::FOLDERID_ProgramFilesCommon)?;
    let exe = dir.join(r"Microsoft Shared\ink\TabTip.exe");
    exe.is_file().then_some(exe)
}

/// Runs on a COM worker. On first use the broker may not yet be running.
pub fn toggle_touch() -> bool {
    use windows::Win32::UI::Shell::{FrameworkInputPane, IFrameworkInputPane};
    let toggle = |host: ITipInvocation| unsafe { host.toggle(GetDesktopWindow()).is_ok() };
    if let Ok(host) = touch_host() {
        return toggle(host);
    }
    if !tab_tip().and_then(|p| p.to_str().map(crate::util::open)).unwrap_or(false) {
        return false;
    }
    // Some versions display the keyboard on launch. Do not toggle it closed.
    let pane: Result<IFrameworkInputPane> = unsafe { CoCreateInstance(&FrameworkInputPane, None, CLSCTX_INPROC_SERVER) };
    for _ in 0..15 {
        std::thread::sleep(Duration::from_millis(100));
        if let Ok(ref p) = pane {
            if unsafe { p.Location() }.is_ok_and(|r| r.right > r.left && r.bottom > r.top) {
                return true;
            }
        }
        if let Ok(host) = touch_host() {
            return toggle(host);
        }
    }
    false
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    pub window: isize,
    pub layouts: Vec<Layout>,
    pub current: Choice,
    /// What an input method is writing.
    pub sign: Option<&'static str>,
    /// The window cannot be told what to type with. That is so with programs that run as administrator.
    pub refused: bool,
}
impl Now {
    pub fn layout(&self) -> Option<&Layout> {
        self.layouts.iter().find(|l| l.choice() == self.current).or_else(|| self.layouts.iter().find(|l| l.id == self.current.id))
    }
}

/// The numbers of the layouts the user can choose from. Quick enough to ask at any time.
pub fn ids() -> Vec<isize> {
    let mut all = [HKL::default(); 64];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut all)) };
    all[..n.clamp(0, 64) as usize].iter().map(|k| k.0 as isize).collect()
}

fn locale(id: isize, what: u32) -> String {
    let (mut name, mut b) = ([0u16; 85], [0u16; 128]);
    unsafe {
        if LCIDToLocaleName(id as u32 & 0xFFFF, Some(&mut name), 0) == 0 || GetLocaleInfoEx(PCWSTR(name.as_ptr()), what, Some(&mut b)) == 0 {
            return String::new();
        }
    }
    text(&b)
}
/// The key in the registry that belongs to a layout. Its number holds the end of the name, or a number given to
/// further keyboards of a language, or it is the whole name of an older input method.
fn key(id: isize) -> Option<String> {
    let (id, which) = (id as u32, id as u32 >> 16);
    match which >> 12 {
        0xE => Some(format!("{id:08x}")),
        0xF => crate::util::reg_keys(HKEY_LOCAL_MACHINE, LAYOUTS)
            .into_iter()
            .find(|k| crate::util::reg_text(HKEY_LOCAL_MACHINE, &format!(r"{LAYOUTS}\{k}"), "Layout Id").and_then(|v| u32::from_str_radix(&v, 16).ok()) == Some(which & 0xFFF)),
        _ => Some(format!("{which:08x}")),
    }
}
/// What tells two keyboards of one language apart, like “Polish (214)”.
fn keyboard(id: isize) -> Option<String> {
    let path = format!(r"{LAYOUTS}\{}", key(id)?);
    let mut b = [0u16; 256];
    let translated = unsafe {
        let mut k = HKEY::default();
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(&path), None, KEY_READ, &mut k).ok().ok()?;
        let r = RegLoadMUIStringW(k, w!("Layout Display Name"), Some(PWSTR(b.as_mut_ptr())), size_of_val(&b) as u32, None, 0, None);
        let _ = RegCloseKey(k);
        r.is_ok()
    };
    if translated {
        Some(text(&b))
    } else {
        crate::util::reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Text")
    }
}
// Use Windows' copy of ICU if available. Locale APIs alone translate into
// the Windows display language, which can differ from Smooth's.
fn translated_name(id: isize, alone: bool, display: &str) -> Option<String> {
    use std::ffi::CString;
    use std::sync::OnceLock;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    type Proc = unsafe extern "system" fn() -> isize;
    type Name = unsafe extern "C" fn(*const std::ffi::c_char, *const std::ffi::c_char, *mut u16, i32, *mut i32) -> i32;
    static NAMES: OnceLock<Option<(Name, Name)>> = OnceLock::new();
    let &(language, full) = NAMES
        .get_or_init(|| unsafe {
            let dll = LoadLibraryExW(w!("icu.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let language = GetProcAddress(dll, s!("uloc_getDisplayLanguage"))?;
            let full = GetProcAddress(dll, s!("uloc_getDisplayName"))?;
            Some((std::mem::transmute::<Proc, Name>(language), std::mem::transmute::<Proc, Name>(full)))
        })
        .as_ref()?;
    let source = CString::new(locale(id, LOCALE_SNAME)).ok()?;
    let target = CString::new(display).ok()?;
    if source.as_bytes().is_empty() {
        return None;
    }
    let name = if alone { language } else { full };
    let (mut out, mut status) = ([0u16; 256], 0);
    let n = unsafe { name(source.as_ptr(), target.as_ptr(), out.as_mut_ptr(), out.len() as i32, &mut status) };
    if status > 0 || n <= 0 || n as usize > out.len() {
        return None;
    }
    let value = String::from_utf16(&out[..n as usize]).ok()?;
    let mut chars = value.chars();
    let first = chars.next()?;
    if display.starts_with("tr") && first == 'i' {
        return Some(format!("İ{}", chars.as_str()));
    }
    Some(first.to_uppercase().chain(chars).collect())
}

fn list(ids: &[isize]) -> Vec<Layout> {
    let display = smooth_core::i18n::tag();
    let one = |id: isize| Layout { id, language: locale(id, LOCALE_SISO639LANGNAME), region: locale(id, LOCALE_SISO3166CTRYNAME), ..Default::default() };
    let mut all: Vec<Layout> = ids.iter().map(|i| one(*i)).collect();
    let named: Vec<(String, bool)> = all
        .iter()
        .map(|l| {
            let alone = all.iter().filter(|o| o.language == l.language).count() == 1;
            let twice = ids.iter().filter(|i| **i as u16 == l.id as u16).count() > 1;
            let name = translated_name(l.id, alone, display).unwrap_or_else(|| locale(l.id, if alone { LOCALE_SLOCALIZEDLANGUAGENAME } else { LOCALE_SLOCALIZEDDISPLAYNAME }));
            (name, twice)
        })
        .collect();
    for (l, (name, twice)) in all.iter_mut().zip(named) {
        let keys = if twice || name.is_empty() { keyboard(l.id) } else { None };
        l.name = [Some(name).filter(|n| !n.is_empty()), keys].into_iter().flatten().collect::<Vec<_>>().join(", ");
        if l.language.is_empty() {
            // A language Windows has no code for.
            l.language = l.name.chars().take(2).collect();
        }
    }
    label(&mut all);
    all
}

fn service(p: &TF_INPUTPROCESSORPROFILE) -> Profile {
    Profile { class: p.clsid.to_u128(), guid: p.guidProfile.to_u128() }
}

/// Keep ordinary layouts (including several regional keyboards), but don't repeat
/// the substitute keyboard Windows supplies behind a text service.
fn expand(all: &mut Vec<Layout>, profiles: &[TF_INPUTPROCESSORPROFILE], describe: impl Fn(&TF_INPUTPROCESSORPROFILE) -> Option<String>) {
    let mut extra = vec![];
    for p in profiles.iter().filter(|p| p.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR && p.catid == GUID_TFCAT_TIP_KEYBOARD && p.dwFlags & TF_IPP_FLAG_ENABLED != 0) {
        let mut same = all.iter().filter(|l| l.id as u16 == p.langid);
        let Some(base) = same.clone().find(|l| l.id == p.hklSubstitute.0 as isize).or_else(|| same.next()) else { continue };
        let key = service(p);
        if extra.iter().any(|l: &Layout| l.id as u16 == p.langid && l.profile == Some(key)) {
            continue;
        }
        let Some(name) = describe(p).filter(|s| !s.trim().is_empty()) else { continue };
        extra.push(Layout { profile: Some(key), name, ..base.clone() });
    }
    if extra.is_empty() {
        return;
    }
    let mut rows = vec![];
    for l in all.drain(..) {
        let plain = profiles.iter().any(|p| {
            p.dwProfileType == TF_PROFILETYPE_KEYBOARDLAYOUT && p.hkl.0 as isize == l.id && p.dwFlags & (TF_IPP_FLAG_ENABLED | TF_IPP_FLAG_SUBSTITUTEDBYINPUTPROCESSOR) == TF_IPP_FLAG_ENABLED
        });
        let matching = extra.iter().filter(|s| s.id == l.id);
        if plain || matching.clone().next().is_none() {
            rows.push(l.clone());
        }
        rows.extend(matching.cloned());
    }
    label(&mut rows);
    *all = rows;
}

/// COM objects stay on the keyboard worker, never in an action sent to the UI.
struct Services {
    manager: ITfInputProcessorProfileMgr,
    names: ITfInputProcessorProfiles,
}
impl Services {
    fn open() -> Result<Self> {
        let names: ITfInputProcessorProfiles = unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)? };
        Ok(Self { manager: names.cast()?, names })
    }
    fn populate(&self, all: &mut Vec<Layout>) -> Result<()> {
        let iter = unsafe { self.manager.EnumProfiles(0)? };
        let mut profiles = vec![];
        loop {
            let mut batch = [TF_INPUTPROCESSORPROFILE::default(); 16];
            let mut n = 0;
            unsafe { iter.Next(&mut batch, &mut n)? };
            profiles.extend_from_slice(&batch[..n as usize]);
            if n as usize != batch.len() {
                break;
            }
        }
        expand(all, &profiles, |p| unsafe { self.names.GetLanguageProfileDescription(&p.clsid, p.langid, &p.guidProfile).ok().map(|s| s.to_string()) });
        Ok(())
    }
    fn active(&self, id: isize) -> Option<Profile> {
        let mut p = TF_INPUTPROCESSORPROFILE::default();
        unsafe { self.manager.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut p).ok()? };
        (p.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR && p.langid == id as u16).then(|| service(&p))
    }
    fn activate(&self, to: Choice) -> bool {
        let (kind, class, profile, hkl) = match to.profile {
            Some(p) => (TF_PROFILETYPE_INPUTPROCESSOR, GUID::from_u128(p.class), GUID::from_u128(p.guid), HKL::default()),
            None => (TF_PROFILETYPE_KEYBOARDLAYOUT, GUID::default(), GUID::default(), HKL(to.id as _)),
        };
        // A thread-local switch would change only this worker. Never enable a disabled
        // profile or change the default in the registry.
        unsafe { self.manager.ActivateProfile(kind, to.id as u16, &class, &profile, hkl, TF_IPPMF_FORSESSION).is_ok() }
    }
}

fn current(rows: &[Layout], id: isize, active: Option<Profile>) -> Choice {
    if let Some(profile) = active {
        if let Some(row) = rows.iter().find(|l| l.id as u16 == id as u16 && l.profile == Some(profile)) {
            return row.choice();
        }
    }
    let mut same = rows.iter().filter(|l| l.id == id);
    if let Some(only) = same.next() {
        if same.next().is_none() {
            return only.choice();
        }
    }
    Choice { id, profile: None }
}

/// The part of a window that is typed into, and the thread whose keyboard counts there.
fn typed_into(h: HWND) -> (HWND, u32) {
    unsafe {
        let thread = |w| GetWindowThreadProcessId(w, None);
        let own = thread(h);
        if own == 0 {
            // It is gone. Asked about no thread, Windows would tell about whatever is in front.
            return (h, 0);
        }
        if crate::wins::class(h) == "ConsoleWindowClass" {
            // Windows says that a console belongs to the program in it, which has no keyboard. Whoever draws it has one,
            // and the window of the input method is theirs.
            let ime = ImmGetDefaultIMEWnd(h);
            return (h, thread(if ime.is_invalid() { h } else { ime }));
        }
        // Apps from the Store have a frame that belongs to somebody else.
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let focus = GetGUIThreadInfo(own, &mut i).ok().map(|_| i.hwndFocus).filter(|f| !f.is_invalid() && *f != h);
        let to = focus.or_else(|| FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None).ok()).unwrap_or(h);
        (to, thread(to))
    }
}
fn override_layout(value: &str, loaded: &[isize]) -> Option<isize> {
    let (language, klid) = value.split_once(':')?;
    if language.len() != 4 || klid.len() != 8 || !value.bytes().all(|b| b.is_ascii_hexdigit() || b == b':') {
        return None;
    }
    let lang = u16::from_str_radix(language, 16).ok()?;
    loaded.iter().copied().find(|&id| id as u16 == lang && key(id).is_some_and(|k| k.eq_ignore_ascii_case(klid)))
}

/// Only ask the new Run window, and only for an already loaded layout.
/// Don't activate a profile globally or guess at a TSF service GUID.
pub(crate) fn run_input(h: HWND) {
    let Some(value) = crate::util::reg_text(HKEY_CURRENT_USER, r"Control Panel\International\User Profile", "InputMethodOverride") else { return };
    let Some(id) = override_layout(&value, &ids()) else { return };
    let (part, thread) = typed_into(h);
    unsafe {
        if GetForegroundWindow() == h && (part == h || IsChild(h, part).as_bool()) && layout(thread).is_some_and(|old| old != id) {
            let _ = PostMessageW(Some(part), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(id));
        }
    }
}

fn layout(thread: u32) -> Option<isize> {
    let k = unsafe { GetKeyboardLayout(thread) };
    (thread != 0 && !k.is_invalid()).then_some(k.0 as isize)
}
/// Ask the input method of a window whether it is on, and how it writes. A program that hangs is not waited for.
fn mode(h: HWND) -> Option<(bool, u32)> {
    const OPEN: usize = 5;
    const MODE: usize = 1;
    unsafe {
        let ime = ImmGetDefaultIMEWnd(h);
        let ask = |what| {
            let mut answer = 0;
            let sent = SendMessageTimeoutW(ime, WM_IME_CONTROL, WPARAM(what), LPARAM(0), SMTO_ABORTIFHUNG, 100, Some(&mut answer));
            (sent.0 != 0).then_some(answer)
        };
        (!ime.is_invalid()).then_some(())?;
        Some((ask(OPEN)? != 0, ask(MODE)? as u32))
    }
}

/// Let a window type with another layout. False if it cannot be told.
fn choose(h: isize, to: Choice, services: Option<&Services>) -> bool {
    let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
    let h = hwnd(h);
    unsafe {
        // A menu of ours may only just be giving the keyboard back.
        for _ in 0..20 {
            if GetForegroundWindow() == h {
                break;
            }
            wait(25);
        }
        let (part, thread) = typed_into(h);
        let ask = |w| PostMessageW(Some(w), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(to.id)).is_ok();
        if let Some(services) = services {
            if thread == 0 || GetForegroundWindow() != h {
                return false;
            }
            if layout(thread).is_none_or(|id| id as u16 != to.id as u16) {
                if !ask(part) {
                    return false;
                }
                for n in 0..12 {
                    wait(25);
                    if layout(thread).is_some_and(|id| id as u16 == to.id as u16) {
                        break;
                    }
                    if n == 3 && part != h && GetForegroundWindow() == h {
                        ask(h);
                    }
                }
            }
            return GetForegroundWindow() == h && layout(thread).is_some_and(|id| id as u16 == to.id as u16) && services.activate(to);
        }
        if to.profile.is_some() {
            return false;
        }
        if !ask(part) {
            return false;
        }
        wait(80);
        // Some fields keep the question to themselves.
        part == h || layout(thread) == Some(to.id) || ask(h)
    }
}

pub enum Ask {
    /// See what this window is typed into with, once it had time to change.
    Look {
        window: isize,
        automatic: bool,
        case: bool,
    },
    /// A possible language or script switch, not a periodic check.
    Mode(isize),
    Refresh,
    Choose(isize, Choice),
    /// The layout so many places further.
    Next(isize, i32),
}
/// A newly focused window needs time to settle. Only a switch in a window we
/// already know should read immediately, before the next key can postpone it.
fn read_delays(now: &Now, window: isize, switching: bool) -> &'static [u64] {
    if !switching || window == 0 || now.window != window {
        &[60, 240]
    } else if writes_two_ways(now.current.id) {
        // An IME may take longer to report a change of script.
        &[0, 25, 80, 220]
    } else {
        &[0, 20, 40, 240]
    }
}

/// Tells what the keyboard types, whenever it is asked and something is new. Sleeps in between, and ends with the sender.
pub fn start(post: Post<Now>) -> Sender<Ask> {
    let (tx, rx) = channel();
    crate::util::thread("keyboard", move || {
        let mut now = Now::default();
        let services = Services::open().ok();
        let mut known = vec![];
        let mut rows: Vec<Layout> = vec![];
        let mut refresh = Instant::now();
        let (mut auto, mut show_case) = (false, false);
        let active = |rows: &[Layout], id| {
            let service = services.as_ref().filter(|_| rows.iter().any(|l| l.profile.is_some() && l.id as u16 == id as u16));
            current(rows, id, service.and_then(|s| s.active(id)))
        };
        let (mut window, mut looks): (isize, &[u64]) = (0, &[]);
        let mut mode_at: Option<Instant> = None;
        loop {
            let ask = match looks.first() {
                Some(ms) => {
                    let wait = Duration::from_millis(*ms);
                    rx.recv_timeout(mode_at.map_or(wait, |at| wait.saturating_sub(at.elapsed())))
                }
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let mut new = now.clone();
            match ask {
                Err(RecvTimeoutError::Disconnected) => return,
                Ok(ask) => {
                    let mode_key = matches!(ask, Ask::Mode(_));
                    let (h, to) = match ask {
                        Ask::Mode(h) => (h, None),
                        Ask::Look { window: h, automatic, case } => {
                            // Repeated focus notifications must not restart a pending read.
                            if !looks.is_empty() && h == window && automatic == auto && case == show_case {
                                continue;
                            }
                            auto = automatic;
                            show_case = case;
                            (h, None)
                        }
                        Ask::Refresh => {
                            refresh = Instant::now();
                            (window, None)
                        }
                        Ask::Choose(h, id) => (h, Some(id)),
                        Ask::Next(h, by) => {
                            let choices: Vec<_> = rows.iter().map(Layout::choice).collect();
                            (h, layout(typed_into(hwnd(h)).1).and_then(|id| next(&choices, active(&rows, id), by)))
                        }
                    };
                    window = h;
                    if let Some(choice) = to {
                        let tsf = services.as_ref().filter(|_| rows.iter().any(|l| l.id == choice.id && l.profile.is_some()));
                        new.refused = !rows.iter().any(|l| l.choice() == choice) || !choose(h, choice, tsf);
                    }
                    looks = read_delays(&now, window, mode_key || to.is_some());
                    // Fast retries are deadlines, not sleeps added to a slow IME reply.
                    mode_at = (looks[0] == 0).then(Instant::now);
                }
                Err(RecvTimeoutError::Timeout) => {
                    looks = &looks[1..];
                    if looks.is_empty() {
                        mode_at = None;
                    }
                    new.refused = false;
                    let (part, thread) = typed_into(hwnd(window));
                    // Nothing for a window that is gone, so nobody is asked about it either.
                    if let Some(k) = layout(thread) {
                        let mut all = ids();
                        if !all.contains(&k) {
                            all.push(k);
                        }
                        if known != all || Instant::now() >= refresh {
                            known = all;
                            rows = list(&known);
                            if let Some(s) = &services {
                                let _ = s.populate(&mut rows);
                            }
                            refresh = Instant::now() + Duration::from_secs(30);
                        }
                        if auto && rows.len() == 1 && !smooth_core::keyboard::show_single(k, show_case) {
                            new = Now::default();
                        } else {
                            let mode = if writes_two_ways(k) { mode(part) } else { None };
                            new.layouts.clone_from(&rows);
                            (new.window, new.current, new.sign) = (window, active(&rows, k), mode.and_then(|(on, bits)| sign(k, on, bits)));
                        }
                    }
                }
            }
            if new != now {
                now = new;
                post(now.clone());
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::id;
    #[test]
    fn fast_reads_only_follow_switches_in_the_confirmed_window() {
        let mut now = Now { window: 42, ..Default::default() };
        now.current.id = 0x409;
        assert_eq!(read_delays(&now, 42, true), [0, 20, 40, 240]);
        assert_eq!(read_delays(&now, 42, false), [60, 240]);
        assert_eq!(read_delays(&now, 7, true), [60, 240]);
        assert_eq!(read_delays(&Now::default(), 0, true), [60, 240]);
        now.current.id = 0x804;
        assert_eq!(read_delays(&now, 42, true), [0, 25, 80, 220]);
    }
    #[test]
    fn same_language_same_layout_and_same_mode_still_select_two_methods() {
        let id = 0x0804_0804;
        let method = |n| TF_INPUTPROCESSORPROFILE {
            dwProfileType: TF_PROFILETYPE_INPUTPROCESSOR,
            langid: id as u16,
            clsid: GUID::from_u128(50),
            guidProfile: GUID::from_u128(n),
            catid: GUID_TFCAT_TIP_KEYBOARD,
            dwFlags: TF_IPP_FLAG_ENABLED,
            ..Default::default()
        };
        let (a, b) = (method(1), method(2));
        let off = TF_INPUTPROCESSORPROFILE { dwFlags: 0, ..method(3) };
        let other = TF_INPUTPROCESSORPROFILE { catid: GUID::default(), ..method(4) };
        let substitute =
            TF_INPUTPROCESSORPROFILE { dwProfileType: TF_PROFILETYPE_KEYBOARDLAYOUT, hkl: HKL(id as _), dwFlags: TF_IPP_FLAG_ENABLED | TF_IPP_FLAG_SUBSTITUTEDBYINPUTPROCESSOR, ..Default::default() };
        let mut rows = list(&[id, 0x0409_0409]);
        expand(&mut rows, &[a, off, b, other, a, substitute], |p| Some(if *p == a { "拼音" } else { "五笔" }.into()));
        assert_eq!(rows.len(), 3);
        let choices: Vec<_> = rows.iter().map(Layout::choice).collect();
        let first = current(&rows, id, Some(service(&a)));
        let second = current(&rows, id, Some(service(&b)));
        assert_eq!(first.id, second.id);
        assert_eq!(next(&choices, first, 1), Some(second));
        assert_eq!(next(&choices, second, -1), Some(first));
        let mut now = Now { layouts: rows, current: first, sign: sign(id, true, 1), ..Default::default() };
        assert_eq!(now.layout().unwrap().name, "拼音");
        now.current = second;
        assert_eq!(now.layout().unwrap().name, "五笔");
        assert_eq!(now.sign, Some("中"));
        assert_eq!(now.layouts.iter().filter(|l| l.choice() == now.current).count(), 1);
        assert_eq!(current(&now.layouts, 0x0409_0409, Some(service(&a))), choices[2]);
        let mut ordinary = list(&[id]);
        let plain = TF_INPUTPROCESSORPROFILE { dwFlags: TF_IPP_FLAG_ENABLED, ..substitute };
        expand(&mut ordinary, &[a, plain], |_| Some("拼音".into()));
        assert_eq!(ordinary.len(), 2);
        assert_eq!(current(&ordinary, id, None), ordinary[0].choice());
    }
    #[test]
    #[ignore = "checks the touch keyboard installation without starting or toggling it"]
    fn touch_keyboard_is_installed() {
        let (tx, rx) = channel();
        crate::util::thread("inspect touch keyboard", move || {
            tx.send(touch_host().is_ok() || tab_tip().is_some()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_secs(10)).unwrap());
    }
    #[test]
    #[ignore = "reads the input services of an interactive Windows desktop"]
    fn installed_services_are_readable_on_the_keyboard_worker() {
        let (tx, rx) = channel();
        crate::util::thread("read input services", move || {
            let services = Services::open().unwrap();
            let mut rows = list(&ids());
            services.populate(&mut rows).unwrap();
            let mut p = TF_INPUTPROCESSORPROFILE::default();
            unsafe { services.manager.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut p).unwrap() };
            assert!(!rows.is_empty());
            assert!(rows.iter().all(|l| !l.name.is_empty()));
            if p.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR {
                assert!(rows.iter().any(|l| l.id as u16 == p.langid && l.profile == Some(service(&p))));
            } else {
                assert_eq!(p.dwProfileType, TF_PROFILETYPE_KEYBOARDLAYOUT);
            }
            tx.send(()).unwrap();
        });
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
    }
    #[test]
    fn languages_and_keyboards_have_names() {
        // Numbers are sign-extended; this is the international keyboard of the United States.
        let all = list(&[0x0409_0409, 0xF001_0409u32 as i32 as isize, 0x0415_0415]);
        assert_eq!(all.iter().map(|l| l.short.as_str()).collect::<Vec<_>>(), ["EN", "EN²", "PL"]);
        assert_eq!((all[2].language.as_str(), all[2].region.as_str()), ("pl", "PL"));
        assert!(!all[2].name.is_empty() && !all[2].name.contains(['(', ',']), "one word is enough for the only one: {}", all[2].name);
        assert!(all[0].name.contains(", ") && all[1].name.contains(", ") && all[0].name != all[1].name);
    }
    #[test]
    fn run_prefers_a_loaded_override_with_the_right_language() {
        let ids = [0x0409_0409, 0x0409_0809];
        assert_eq!(override_layout("0409:00000409", &ids), Some(ids[0]));
        assert_eq!(override_layout("0809:00000409", &ids), Some(ids[1]));
        for other in ["", "0409", "0409:0000040", "0409:{profile}", "0415:00000409", "0409:00010409"] {
            assert_eq!(override_layout(other, &ids), None);
        }
    }
    #[test]
    fn keyboard_language_names_follow_smooth() {
        if crate::util::build() >= 22000 {
            assert_eq!(translated_name(0x0409_0409, true, "en-US").as_deref(), Some("English"));
            assert_eq!(translated_name(0x0409_0409, true, "de-DE").as_deref(), Some("Englisch"));
            assert_eq!(translated_name(0x0415_0415, true, "en-US").as_deref(), Some("Polish"));
            assert_ne!(translated_name(0x0409_0409, false, "zh-CN"), translated_name(0x0809_0809, false, "zh-CN"));
        }
    }
    #[test]
    fn every_kind_of_layout_is_found_in_the_registry() {
        assert_eq!(key(0x0415_0415).as_deref(), Some("00000415"));
        assert_eq!(key(0xF001_0409u32 as i32 as isize).as_deref(), Some("00020409"));
        assert_eq!(key(0xE001_0411u32 as i32 as isize).as_deref(), Some("e0010411"));
    }
    #[test]
    fn a_window_that_is_gone_says_nothing() {
        let (part, thread) = typed_into(hwnd(0x7FFF_FFF0));
        assert_eq!((id(part), thread, layout(thread)), (0x7FFF_FFF0, 0, None));
        assert!(!ids().is_empty());
    }
}
