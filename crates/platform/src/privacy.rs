//! Which programs are using the microphone or the camera right now, and whether others see the screen.
use crate::audio::Ears;
use crate::util::{Event, WatchKey};
use crate::Post;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, sync_channel, Sender, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::{GetSystemTimeAsFileTime, GetTickCount64};
use windows::Win32::System::Threading::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct InUse {
    /// Program paths or app ids.
    pub microphone: Vec<String>,
    pub camera: Vec<String>,
}
const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

fn children(path: &str) -> Vec<String> {
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, KEY_READ, &mut k).is_err() {
            return vec![];
        }
        let mut out = vec![];
        for i in 0.. {
            let (mut b, mut n) = ([0u16; 256], 256u32);
            if RegEnumKeyExW(k, i, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            out.push(String::from_utf16_lossy(&b[..n as usize]));
        }
        let _ = RegCloseKey(k);
        out
    }
}
/// Returns Windows startup time as a file time.
pub fn boot() -> u64 {
    let now = unsafe { GetSystemTimeAsFileTime() };
    ((now.dwHighDateTime as u64) << 32 | now.dwLowDateTime as u64).saturating_sub(unsafe { GetTickCount64() } * 10_000)
}
/// If a computer goes down while a program is watching, the end is never written.
fn open(start: Option<u64>, stop: Option<u64>, boot: u64) -> bool {
    start.is_some_and(|v| v > boot) && stop == Some(0)
}
fn using(what: &str) -> Vec<String> {
    let boot = boot();
    let base = format!("{STORE}\\{what}");
    let active = |p: &str| {
        let q = |n: &str| crate::util::reg_bytes(HKEY_CURRENT_USER, p, n).filter(|b| b.len() == 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
        open(q("LastUsedTimeStart"), q("LastUsedTimeStop"), boot)
    };
    let mut out: Vec<String> = children(&base).into_iter().filter(|c| c != "NonPackaged" && active(&format!("{base}\\{c}"))).collect();
    let desktop = format!("{base}\\NonPackaged");
    out.extend(children(&desktop).into_iter().filter(|c| active(&format!("{desktop}\\{c}"))).map(|c| c.replace('#', "\\")));
    out
}

/// Can others see the screen? Windows knows when a presentation goes on, when a second screen shows the same, and which
/// programs take the picture of the screen through it. Those that take it from the graphics card go unnoticed.
pub fn shared() -> bool {
    static CHECK: OnceLock<SyncSender<Sender<bool>>> = OnceLock::new();
    let worker = CHECK.get_or_init(|| {
        let (send, requests) = sync_channel::<Sender<bool>>(1);
        crate::util::thread("screen sharing", move || {
            for reply in requests {
                let shared = crate::wins::presenting() || crate::power::duplicated() || !using("graphicsCaptureProgrammatic").is_empty();
                let _ = reply.send(shared);
            }
        });
        send
    });
    shared_within(worker, Duration::from_millis(40))
}

// Explorer can stall for seconds when a video starts. A delayed "private"
// answer must never release a later message during a presentation.
fn shared_within(worker: &SyncSender<Sender<bool>>, budget: Duration) -> bool {
    let (reply, answer) = channel();
    worker.try_send(reply).is_err() || answer.recv_timeout(budget).unwrap_or(true)
}

/// The processes that get pictures from a camera.
type Watched = Arc<Mutex<Vec<u32>>>;

#[implement(IMFSensorActivitiesReportCallback)]
struct Report {
    seen: Watched,
    changed: Box<dyn Fn()>,
}
impl IMFSensorActivitiesReportCallback_Impl for Report_Impl {
    fn OnActivitiesReport(&self, r: Ref<IMFSensorActivitiesReport>) -> Result<()> {
        let r = r.ok()?;
        let mut users = vec![];
        unsafe {
            for camera in (0..r.GetCount()?).filter_map(|i| r.GetActivityReport(i).ok()) {
                let all = (0..camera.GetProcessCount().unwrap_or(0)).filter_map(|p| camera.GetProcessActivity(p).ok());
                users.extend(all.filter(|p| p.GetStreamingState().is_ok_and(|s| s.as_bool())).filter_map(|p| p.GetProcessId().ok()));
            }
        }
        // Each report names every camera in use, so one that was unplugged is gone from it.
        *self.seen.lock().unwrap() = users;
        (self.changed)();
        Ok(())
    }
}

/// Tracks which programs use a camera.
struct Eyes {
    monitor: IMFSensorActivityMonitor,
    seen: Watched,
}
impl Eyes {
    /// `changed` is called on other threads and must return at once. After it, ask `watching` again.
    fn new(changed: impl Fn() + 'static) -> Result<Eyes> {
        type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
        type Create = unsafe extern "system" fn(*mut core::ffi::c_void, *mut *mut core::ffi::c_void) -> HRESULT;
        let seen = Watched::default();
        let report: IMFSensorActivitiesReportCallback = Report { seen: seen.clone(), changed: Box::new(changed) }.into();
        unsafe {
            // Not a part of every Windows, and Smooth has to start without it.
            let find = |lib: PCWSTR, name: PCSTR| GetProcAddress(LoadLibraryExW(lib, None, LOAD_LIBRARY_SEARCH_SYSTEM32)?, name).ok_or_else(Error::from_thread);
            let startup: Startup = std::mem::transmute(find(w!("mfplat.dll"), s!("MFStartup"))?);
            let create: Create = std::mem::transmute(find(w!("mfsensorgroup.dll"), s!("MFCreateSensorActivityMonitor"))?);
            startup(MF_VERSION, MFSTARTUP_LITE).ok()?;
            let mut monitor = std::ptr::null_mut();
            create(report.as_raw(), &mut monitor).ok()?;
            let monitor = IMFSensorActivityMonitor::from_raw(monitor);
            monitor.Start()?;
            Ok(Eyes { monitor, seen })
        }
    }
    fn watching(&self) -> Vec<String> {
        let mut out: Vec<String> = self.seen.lock().unwrap().iter().filter_map(|p| crate::util::process_path(*p)).collect();
        out.sort();
        out.dedup();
        out
    }
}
impl Drop for Eyes {
    fn drop(&mut self) {
        let _ = unsafe { self.monitor.Stop() };
    }
}

pub struct Sessions {
    enabled: AtomicBool,
    changed: Event,
}
impl Sessions {
    pub fn set(&self, enabled: bool) {
        if self.enabled.swap(enabled, Ordering::AcqRel) != enabled {
            let _ = unsafe { SetEvent(self.changed.0) };
        }
    }
}

fn signal(event: Arc<Event>) -> impl Fn() {
    move || unsafe { drop(SetEvent(event.0)) }
}

struct Microphone {
    ears: Option<Ears>,
    records: Option<WatchKey>,
    event: Arc<Event>,
}
impl Microphone {
    fn new(sessions: bool) -> Option<Self> {
        // Each subscription owns its event. A late callback cannot signal the next one.
        let event = Arc::new(Event::new()?);
        let ears = sessions.then(|| Ears::new(signal(event.clone())).ok()).flatten();
        Some(Self { ears, records: None, event })
    }
    /// On a fresh profile the first microphone use can create the key. In
    /// that case only watch for new capabilities until the key exists.
    fn watch_records(&self) -> Option<WatchKey> {
        let path = format!(r"{STORE}\microphone");
        let arm = |key: &WatchKey, subtree: bool| unsafe {
            let changes = if subtree { REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET } else { REG_NOTIFY_CHANGE_NAME };
            RegNotifyChangeKeyValue(key.0, subtree, changes, Some(self.event.0), true).is_ok()
        };
        if let Some(key) = WatchKey::open(&path, KEY_NOTIFY) {
            return arm(&key, true).then_some(key);
        }
        let parent = WatchKey::open(STORE, KEY_NOTIFY).filter(|key| arm(key, false))?;
        // Creation may have raced the parent subscription. Closing the parent
        // signals its outstanding notification, so recheck on the next wake.
        if WatchKey::open(&path, KEY_NOTIFY).is_some() {
            return None;
        }
        Some(parent)
    }
    fn active(&mut self) -> Vec<String> {
        if let Some(ears) = &mut self.ears {
            return ears.recording();
        }
        self.records = self.watch_records();
        using("microphone")
    }
}

/// Reports now and on every change - sleeps in between.
pub fn watch(post: Post<InUse>) {
    watch_with_sessions(post, true);
}

pub fn watch_with_sessions(post: Post<InUse>, enabled: bool) -> Option<Arc<Sessions>> {
    let control = Arc::new(Sessions { enabled: AtomicBool::new(enabled), changed: Event::new()? });
    let mode = control.clone();
    crate::util::thread("privacy", move || unsafe {
        let Some(cam) = Event::new().map(Arc::new) else { return };
        let Some(mut mic) = Microphone::new(mode.enabled.load(Ordering::Acquire)) else { return };
        // Camera monitoring is independent of the microphone preference.
        let eyes = Eyes::new(signal(cam.clone())).ok();
        // Next to it is written down who asks for the place and much else, all the time.
        let store = [format!(r"{STORE}\webcam"), STORE.into()];
        let listed = if eyes.is_none() { store.iter().find_map(|p| WatchKey::open(p, KEY_NOTIFY | KEY_READ)) } else { None };
        let (mut now, mut last) = (InUse::default(), InUse::default());
        // A camera update must not refresh or reopen microphone sessions.
        let (mut seen, mut heard) = (true, true);
        loop {
            if seen {
                if listed.as_ref().is_some_and(|k| RegNotifyChangeKeyValue(k.0, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, Some(cam.0), true).is_err()) {
                    return;
                }
                now.camera = eyes.as_ref().map_or_else(|| using("webcam"), Eyes::watching);
            }
            if heard {
                now.microphone = mic.active();
            }
            // Windows' own parts are not worth an alert.
            for v in [&mut now.microphone, &mut now.camera] {
                v.retain(|p| !p.to_lowercase().contains("\\windows\\system32\\"));
            }
            if now != last {
                last = now.clone();
                post(now.clone());
            }
            let woke = WaitForMultipleObjects(&[mode.changed.0, cam.0, mic.event.0], false, INFINITE);
            if woke == WAIT_FAILED {
                return;
            }
            if woke == WAIT_OBJECT_0 {
                let Some(next) = Microphone::new(mode.enabled.load(Ordering::Acquire)) else { return };
                mic = next;
            }
            seen = woke.0 == WAIT_OBJECT_0.0 + 1;
            heard = !seen;
        }
    });
    Some(control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_only_never_opens_capture_sessions() {
        let mut mic = Microphone::new(false).unwrap();
        let _ = mic.active();
        assert!(mic.ears.is_none());
        let control = Sessions { enabled: AtomicBool::new(false), changed: Event::new().unwrap() };
        control.set(false);
        unsafe {
            assert_eq!(WaitForSingleObject(control.changed.0, 0), WAIT_TIMEOUT);
            control.set(true);
            assert_eq!(WaitForSingleObject(control.changed.0, 0), WAIT_OBJECT_0);
        }
    }
    #[test]
    fn slow_sharing_check_stays_quiet_and_never_reuses_a_late_answer() {
        let (worker, requests) = sync_channel(1);
        assert!(shared_within(&worker, Duration::ZERO));
        assert!(shared_within(&worker, Duration::ZERO));
        assert!(requests.recv().unwrap().send(false).is_err());
        assert!(requests.try_recv().is_err());
        let task = std::thread::spawn(move || {
            for result in [true, false] {
                requests.recv().unwrap().send(result).unwrap();
            }
        });
        assert!(shared_within(&worker, Duration::from_secs(2)));
        assert!(!shared_within(&worker, Duration::from_secs(2)));
        task.join().unwrap();
        assert!(shared_within(&worker, Duration::ZERO));
    }
    #[test]
    fn what_was_open_before_the_start_is_not_in_use() {
        assert!(open(Some(200), Some(0), 100));
        assert!(!open(Some(200), Some(300), 100));
        assert!(!open(Some(50), Some(0), 100));
        assert!(!open(None, Some(0), 100));
    }
}
