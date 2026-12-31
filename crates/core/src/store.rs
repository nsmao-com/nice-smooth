//! Things the user keeps: to-dos, own events, screen time. Plain JSON files, written atomically.
use crate::date::Date;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, SendError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// Original files that could not be backed up. Never overwrite them without retrying.
static UNREAD: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);

/// UTF-8 or Windows Unicode (UTF-16LE with BOM). Only startup may use
/// the lossy recovery returned in Err, after saving a copy of the file.
pub fn text(bytes: &[u8]) -> Result<String, String> {
    if let Some(bytes) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let (pairs, tail) = bytes.as_chunks::<2>();
        let units: Vec<_> = pairs.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return match String::from_utf16(&units) {
            Ok(s) if tail.is_empty() => Ok(s),
            Ok(s) => Err(s),
            Err(_) => Err(String::from_utf16_lossy(&units)),
        };
    }
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    std::str::from_utf8(bytes).map(str::to_owned).map_err(|_| String::from_utf8_lossy(bytes).into_owned())
}

/// The text of a file, or `None` if there is no such file. What the program cannot read it would
/// replace with the next save, so a file that is busy is tried again, and one that is not proper
/// text is copied to `.bad` first.
pub fn read(path: &Path) -> Option<String> {
    for wait in [0, 50, 150, 400, 900] {
        std::thread::sleep(Duration::from_millis(wait));
        match std::fs::read(path) {
            Ok(b) => {
                return Some(text(&b).unwrap_or_else(|recovered| {
                    preserve(path, true);
                    recovered
                }));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => {}
        }
    }
    // Whoever holds it from being read mostly holds it from being moved as well. Then that is left for the next save.
    preserve(path, false);
    None
}

fn preserve(path: &Path, copy: bool) {
    let mut pending = UNREAD.lock().unwrap();
    if keep_bad(path, copy).is_ok() {
        pending.retain(|p| p != path);
    } else if !pending.iter().any(|p| p == path) {
        pending.push(path.into());
    }
}

/// Puts a file aside as `.bad`, with the time of now: it would keep its old one, and how long ago this happened matters.
fn keep_bad(path: &Path, copy: bool) -> std::io::Result<()> {
    let bad = path.with_extension("bad");
    if copy {
        std::fs::copy(path, &bad)?;
    } else {
        std::fs::rename(path, &bad)?;
    }
    let _ = std::fs::File::options().write(true).open(&bad).and_then(|f| f.set_modified(std::time::SystemTime::now()));
    Ok(())
}

/// Reads a file, or gives the default. A file that makes no sense is kept as `.bad`, also when most of it does:
/// of a list only the entries are left out that nobody can read.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Some(text) = read(path) else { return T::default() };
    if let Ok(all) = serde_json::from_str(&text) {
        return all;
    }
    let rest = serde_json::from_str(&text).ok().and_then(sound);
    preserve(path, rest.is_some());
    rest.unwrap_or_default()
}
/// What there is without the entries that do not fit, in the list itself or in the lists of an object.
fn sound<T: DeserializeOwned>(mut all: Value) -> Option<T> {
    let fits = |v: Value| serde_json::from_value::<T>(v).is_ok();
    match &mut all {
        Value::Array(list) => list.retain(|x| fits(Value::Array(vec![x.clone()]))),
        Value::Object(o) => {
            // Each entry is tried alone, next to what is no list.
            let mut rest = o.clone();
            rest.values_mut().filter_map(Value::as_array_mut).for_each(Vec::clear);
            for (key, list) in o.iter_mut().filter_map(|(k, v)| Some((k, v.as_array_mut()?))) {
                list.retain(|x| {
                    let mut one = rest.clone();
                    one.insert(key.clone(), Value::Array(vec![x.clone()]));
                    fits(Value::Object(one))
                });
            }
        }
        _ => {}
    }
    serde_json::from_value(all).ok()
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    write_atomic(path, serde_json::to_string_pretty(value)?.as_bytes())
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Every writer has a file of its own: several status lines may run at once.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".smooth.{}.{}.tmp", std::process::id(), NEXT.fetch_add(1, Relaxed)));
    let tmp = path.with_file_name(name);
    let done = write_beside(path, &tmp, bytes);
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}
fn write_beside(path: &Path, tmp: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::File::create(tmp)?;
    f.write_all(bytes)?;
    // Or a power cut could leave the new name with nothing behind it.
    f.sync_all()?;
    drop(f);
    let mut unread = UNREAD.lock().unwrap();
    if unread.iter().any(|p| p == path) {
        match keep_bad(path, false) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound || path.try_exists()? => return Err(e),
            _ => unread.retain(|p| p != path),
        }
    }
    drop(unread);
    std::fs::rename(tmp, path)
}
// A portable data folder may also contain downloads and other programs' scratch files.
fn interrupted_write(name: &str) -> bool {
    let mut parts = name.rsplitn(4, '.');
    if parts.next() != Some("tmp") || parts.next().and_then(|n| n.parse::<u64>().ok()).is_none() || parts.next().and_then(|n| n.parse::<u32>().ok()).is_none() {
        return false;
    }
    let Some(base) = parts.next() else { return false };
    // Older writers did not mark their temporary files.
    base.ends_with(".smooth")
        || matches!(
            base,
            "config.toml"
                | "todos.json"
                | "events.json"
                | "stash.json"
                | "screen.json"
                | "habits.json"
                | "taskbar.txt"
                | "timer.json"
                | "update.json"
                | "claude.json"
                | "claude-line.txt"
                | "data-usage.json"
                | "recent-timers.json"
                | "limit-history.json"
        )
}

/// What is left in our folder of writing that was cut short. Nobody writes for an hour.
pub fn tidy(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = || e.metadata().ok()?.modified().ok()?.elapsed().ok();
        if e.file_name().to_str().is_some_and(interrupted_write) && old().is_some_and(|d| d.as_secs() > 3600) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The writer of this program, for `finish_writing`.
static WRITER: OnceLock<Sender<Job>> = OnceLock::new();

/// Writes files one after the other on a thread of its own, so that nothing on the screen waits for the disk.
pub struct Writer(Sender<Job>);
enum Job {
    Write(PathBuf, Vec<u8>),
    /// Says when everything before it is done.
    Done(Sender<()>),
}
impl Writer {
    /// `failed` hears, on that thread, which file could not be written.
    pub fn new(failed: impl Fn(&Path) + Send + 'static) -> Writer {
        let (to, jobs) = channel();
        // Without the thread `write` does it by itself.
        let _ = std::thread::Builder::new().name("writer".into()).spawn(move || {
            for job in jobs {
                match job {
                    Job::Write(path, bytes) => {
                        if write_atomic(&path, &bytes).is_err() {
                            failed(&path);
                        }
                    }
                    Job::Done(to) => drop(to.send(())),
                }
            }
        });
        let _ = WRITER.set(to.clone());
        Writer(to)
    }
    /// An error here is one of the disk too: there was no thread to leave it to.
    pub fn write(&self, path: PathBuf, bytes: Vec<u8>) -> std::io::Result<()> {
        match self.0.send(Job::Write(path, bytes)) {
            Err(SendError(Job::Write(path, bytes))) => write_atomic(&path, &bytes),
            _ => Ok(()),
        }
    }
    pub fn save<T: Serialize>(&self, path: PathBuf, value: &T) -> std::io::Result<()> {
        self.write(path, serde_json::to_vec_pretty(value)?)
    }
    /// Wait until everything is written. For the end of the program.
    pub fn finish(&self) {
        finish(&self.0);
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        self.finish();
    }
}
fn finish(writer: &Sender<Job>) {
    let (to, done) = channel();
    if writer.send(Job::Done(to)).is_ok() {
        // A disk that sleeps needs a few seconds. One that is gone is no reason to stay forever.
        let _ = done.recv_timeout(Duration::from_secs(10));
    }
}
/// The same for a program that ends where it stands: also after a panic nothing that was to be written is lost.
pub fn finish_writing() {
    if let Some(w) = WRITER.get() {
        finish(w);
    }
}

/// A multi-round session keeps the durations chosen at the start, even during a five-minute extension.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FocusRounds {
    pub round: u8,
    pub count: u8,
    pub work: i64,
    pub rest: i64,
}
impl FocusRounds {
    pub fn next(mut self, focus: bool) -> Option<(Self, bool, i64)> {
        if !(2..=6).contains(&self.count) || !(1..=self.count).contains(&self.round) || !(60..=14400).contains(&self.work) || !(0..=3600).contains(&self.rest) {
            return None;
        }
        if focus && self.rest > 0 {
            Some((self, false, self.rest))
        } else if self.round < self.count {
            self.round += 1;
            Some((self, true, self.work))
        } else {
            None
        }
    }
}

/// A timer that outlives a restart of the program.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptTimer {
    pub total: i64,
    /// Milliseconds that were left when it was written down.
    pub left: i64,
    /// That moment, in seconds since 1970.
    pub at: i64,
    pub paused: bool,
    pub focus: bool,
    /// A single break has no round plan to distinguish it from a countdown.
    pub single_break: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rounds: Option<FocusRounds>,
}
impl KeptTimer {
    /// Skip stages that elapsed while Smooth was closed, without replaying their alarms.
    pub fn resume(mut self, utc: i64) -> Option<Self> {
        if self.total > 0 && !self.paused && self.rounds.is_some() {
            self.left = self.left.saturating_sub(utc.saturating_sub(self.at).max(0).saturating_mul(1000));
            while self.left <= 0 {
                let (rounds, focus, seconds) = self.rounds?.next(self.focus)?;
                self.rounds = Some(rounds);
                self.focus = focus;
                self.total = seconds;
                self.left += seconds * 1000;
            }
        } else {
            self.left = self.now(utc)?;
        }
        self.at = utc;
        Some(self)
    }
    /// Milliseconds left now, if it still runs, or passed for one that counts up.
    pub fn now(&self, utc: i64) -> Option<i64> {
        let gone = if self.paused { 0 } else { (utc - self.at).max(0) * 1000 };
        if self.total == 0 && self.at > 0 {
            return Some(self.left + gone);
        }
        Some(self.left - gone).filter(|l| self.total > 0 && *l > 0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Todo {
    pub text: String,
    #[serde(default)]
    pub done: bool,
    pub day: Date,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnEvent {
    pub title: String,
    pub start: i64,
    /// Older files use midnight for all-day entries. New entries can
    /// explicitly name 00:00 without changing the meaning of old files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_day: Option<bool>,
}

impl OwnEvent {
    pub fn is_all_day(&self) -> bool {
        self.all_day.unwrap_or_else(|| crate::date::minutes(self.start) == 0)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ScreenTime {
    /// Day → app → seconds.
    pub days: BTreeMap<String, BTreeMap<String, i64>>,
    /// Optional activation order for Start. No window titles or timestamps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_apps: Vec<String>,
}

impl ScreenTime {
    const RECENT_LIMIT: usize = 256;

    pub fn visit(&mut self, id: &str) -> bool {
        if id.is_empty() || self.recent_apps.first().is_some_and(|a| a == id) {
            return false;
        }
        self.recent_apps.retain(|a| a != id);
        self.recent_apps.insert(0, id.into());
        self.recent_apps.truncate(Self::RECENT_LIMIT);
        true
    }

    pub fn trim_visits(&mut self, search: &crate::config::SearchCfg) -> bool {
        let old = self.recent_apps.len();
        if search.remember_apps() {
            self.recent_apps.retain(|id| !search.hidden.contains(id));
            self.recent_apps.truncate(if search.recent_grid() { Self::RECENT_LIMIT } else { 40 });
        } else {
            self.recent_apps.clear();
        }
        old != self.recent_apps.len()
    }

    pub fn add(&mut self, day: Date, app: &str, secs: i64) {
        *self.days.entry(day.key()).or_default().entry(app.to_string()).or_default() += secs;
        let oldest = day.add(-60).key();
        self.days.retain(|k, _| *k >= oldest);
    }
    pub fn total(&self, day: Date) -> i64 {
        self.days.get(&day.key()).map_or(0, |d| d.values().sum())
    }
    /// All apps, those of the last day first, and of each day the most used.
    pub fn lately(&self) -> impl Iterator<Item = &str> {
        self.days.values().rev().flat_map(|day| {
            let mut v: Vec<_> = day.iter().collect();
            v.sort_by_key(|a| std::cmp::Reverse(a.1));
            v.into_iter().map(|a| a.0.as_str())
        })
    }
    pub fn top(&self, day: Date, n: usize) -> Vec<(String, i64)> {
        let mut v: Vec<_> = self.days.get(&day.key()).into_iter().flatten().map(|(a, s)| (a.clone(), *s)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v.truncate(n);
        v
    }
}

/// Smooth is removed and the settings stay: what nobody would miss goes, copies of what is elsewhere and notes of the program to itself.
pub fn forget(dir: &Path) {
    for f in ["claude.json", "crash.txt", "update.json", "timer.json", "recent-timers.json", "data-usage.json", "limit-history.json"] {
        let _ = std::fs::remove_file(dir.join(f));
    }
    let _ = std::fs::remove_dir_all(dir.join("calendars"));
    // Only goes if nothing is left in it.
    let _ = std::fs::remove_dir(dir);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visits_are_bounded_distinct_and_do_not_change_daily_totals() {
        let old = serde_json::json!({"days":{"2026-12-01":{"a":42}}});
        let mut s: ScreenTime = serde_json::from_value(old.clone()).unwrap();
        assert!(!s.visit(""));
        for i in 0..300 {
            assert!(s.visit(&i.to_string()));
        }
        assert!(s.visit("100"));
        assert!(!s.visit("100"));
        assert_eq!(s.recent_apps.len(), 256);
        assert_eq!(s.recent_apps[..2], ["100", "299"]);
        assert_eq!(s.recent_apps.iter().filter(|a| *a == "100").count(), 1);
        let mut search = crate::config::SearchCfg { recent_first: true, hidden: vec!["100".into()], ..Default::default() };
        assert!(s.trim_visits(&search));
        assert_eq!(s.recent_apps[0], "299");
        let saved = serde_json::to_string(&s).unwrap();
        let mut loaded: ScreenTime = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.recent_apps, s.recent_apps);
        search.recent_apps = true;
        assert!(!loaded.trim_visits(&search));
        assert_eq!(loaded.recent_apps.len(), 255);
        search.recent_first = false;
        assert!(loaded.trim_visits(&search));
        assert_eq!(loaded.recent_apps.len(), 40);
        assert_eq!(loaded.recent_apps[0], "299");
        search.recent_apps = false;
        assert!(loaded.trim_visits(&search));
        assert_eq!(serde_json::to_value(loaded).unwrap(), old);
    }
    #[test]
    fn midnight_and_legacy_appointments_survive_a_save() {
        let old = |start| serde_json::from_value::<OwnEvent>(serde_json::json!({"title":"Train","start":start})).unwrap();
        assert!(old(0).is_all_day());
        assert!(!old(3600).is_all_day());
        for all_day in [true, false] {
            let event = OwnEvent { all_day: Some(all_day), ..old(0) };
            let saved = serde_json::to_string(&event).unwrap();
            assert_eq!(serde_json::from_str::<OwnEvent>(&saved).unwrap().is_all_day(), all_day);
        }
    }
    #[test]
    fn the_last_of_many_writes_stays() {
        let dir = std::env::temp_dir().join(format!("smooth-writer-{}", std::process::id()));
        let (to, failed) = channel();
        let w = Writer::new(move |p| to.send(p.to_path_buf()).unwrap());
        for n in 0..20 {
            w.save(dir.join("a.json"), &n).unwrap();
        }
        w.write(dir.join("b.txt"), b"b".to_vec()).unwrap();
        w.finish();
        assert_eq!(load::<i32>(&dir.join("a.json")), 19);
        assert_eq!(read(&dir.join("b.txt")).as_deref(), Some("b"));
        assert!(failed.try_recv().is_err());
        // A file cannot be the folder of another.
        let bad = dir.join("b.txt").join("c.json");
        w.save(bad.clone(), &1).unwrap();
        w.finish();
        assert_eq!(failed.try_recv(), Ok(bad));
        // Going away waits too.
        w.save(dir.join("a.json"), &7).unwrap();
        drop(w);
        assert_eq!(load::<i32>(&dir.join("a.json")), 7);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_timer_goes_on() {
        let t = KeptTimer { total: 600, left: 90_000, at: 1000, paused: false, focus: true, ..Default::default() };
        assert_eq!((t.now(1002), t.now(990), t.now(1090)), (Some(88_000), Some(90_000), None));
        assert_eq!(KeptTimer { paused: true, ..t }.now(5000), Some(90_000));
        assert_eq!(KeptTimer::default().now(0), None);
        assert_eq!(KeptTimer { total: 0, ..t }.now(1002), Some(92_000), "a stopwatch has gone on");
    }
    #[test]
    fn forgets_only_what_is_not_the_users() {
        let dir = std::env::temp_dir().join(format!("smooth-forget-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("calendars")).unwrap();
        for f in ["claude.json", "crash.txt", "update.json", "calendars/a.ics", "config.toml", "todos.json"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        forget(&dir);
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["config.toml", "todos.json"]);
        left.iter().for_each(|f| std::fs::remove_file(dir.join(f)).unwrap());
        forget(&dir);
        assert!(!dir.exists(), "an empty folder is of no use to anyone");
    }
    #[test]
    fn blocked_backup_protects_the_original_until_a_save_can_preserve_it() {
        let p = std::env::temp_dir().join(format!("smooth-recovery-{}.json", std::process::id()));
        let bad = p.with_extension("bad");
        for (bytes, expected) in [(b"{oops".as_slice(), vec![]), (br#"[1,"two"]"#, vec![1]), (b"[3]\xff", vec![]), (b"\xff\xfe[\x004\x00]\x00!", vec![4])] {
            std::fs::create_dir(&bad).unwrap();
            std::fs::write(&p, bytes).unwrap();
            assert_eq!(load::<Vec<i32>>(&p), expected);
            for n in [5, 6] {
                assert!(save(&p, &[n]).is_err());
                assert_eq!(std::fs::read(&p).unwrap(), bytes);
            }
            std::fs::remove_dir(&bad).unwrap();
            save(&p, &[7]).unwrap();
            save(&p, &[8]).unwrap();
            assert_eq!(std::fs::read(&bad).unwrap(), bytes);
            assert_eq!(load::<Vec<i32>>(&p), [8]);
            std::fs::remove_file(&bad).unwrap();
            std::fs::remove_file(&p).unwrap();
        }
    }
    #[test]
    fn broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-test-{}.json", std::process::id()));
        std::fs::write(&p, "{oops").unwrap();
        let v: Vec<Todo> = load(&p);
        assert!(v.is_empty() && p.with_extension("bad").exists());
        save(&p, &vec![Todo { text: "x".into(), done: true, day: Date::new(2026, 1, 2) }]).unwrap();
        assert_eq!(load::<Vec<Todo>>(&p).len(), 1);
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(p.with_extension("bad"));
    }
    #[test]
    #[cfg(windows)]
    fn a_busy_file_is_not_replaced() {
        use std::os::windows::fs::OpenOptionsExt;
        let p = std::env::temp_dir().join(format!("smooth-busy-{}.json", std::process::id()));
        let bad = p.with_extension("bad");
        std::fs::write(&p, "[1,2,3]").unwrap();
        // As a backup or a virus scanner may hold it: nobody else can read it or move it.
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&p).unwrap();
        assert!(load::<Vec<i32>>(&p).is_empty());
        assert!(save(&p, &vec![4]).is_err() && !bad.exists());
        drop(held);
        save(&p, &vec![4]).unwrap();
        assert_eq!((std::fs::read_to_string(&bad).unwrap().as_str(), load::<Vec<i32>>(&p)), ("[1,2,3]", vec![4]));
        // Only once: from here on it is our own.
        save(&p, &vec![5]).unwrap();
        assert_eq!(std::fs::read_to_string(&bad).unwrap(), "[1,2,3]");
        let _ = (std::fs::remove_file(&p), std::fs::remove_file(&bad));
    }
    #[test]
    fn one_bad_entry_does_not_cost_the_list() {
        let p = std::env::temp_dir().join(format!("smooth-entry-{}.json", std::process::id()));
        let bad = p.with_extension("bad");
        let day = r#"{"y":2026,"m":12,"d":24}"#;
        std::fs::write(&p, format!(r#"[{{"text":"a","done":true,"day":{day}}},{{"text":"no day"}},{{"text":"b","day":{day}}},7]"#)).unwrap();
        let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(90 * 86400);
        std::fs::File::options().write(true).open(&p).unwrap().set_modified(long_ago).unwrap();
        let v: Vec<Todo> = load(&p);
        assert_eq!(v.iter().map(|t| (t.text.as_str(), t.done)).collect::<Vec<_>>(), [("a", true), ("b", false)]);
        assert!(p.exists() && bad.exists(), "what was left out is still somewhere");
        assert!(bad.metadata().unwrap().modified().unwrap() > long_ago + std::time::Duration::from_secs(86400), "it was put there now");
        std::fs::write(&p, r##"{"items":[{"id":1,"at":5,"pinned":true,"kind":{"Text":"a"}},{"id":2,"at":6,"pinned":false},{"id":3,"kind":{"Text":"c"}}]}"##).unwrap();
        let s: crate::stash::Stash = load(&p);
        assert_eq!(s.items.iter().map(|i| (i.id, i.pinned)).collect::<Vec<_>>(), [(1, true), (3, false)]);
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(&bad);
    }
    #[test]
    fn many_may_write_the_same_file() {
        let dir = std::env::temp_dir().join(format!("smooth-atomic-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        let p = dir.join("claude.json");
        let all: Vec<Vec<u8>> = (0..8).map(|i| vec![b'a' + i; 1 << 20]).collect();
        let start = std::sync::Barrier::new(all.len());
        std::thread::scope(|s| {
            for bytes in &all {
                s.spawn(|| {
                    start.wait();
                    // Windows may refuse one that comes at the very same moment, but never mixes two.
                    let _ = write_atomic(&p, bytes);
                });
            }
        });
        assert!(all.contains(&std::fs::read(&p).unwrap()));
        // A folder is in the way of the last step.
        assert!(write_atomic(&dir.join("folder"), b"x").is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "nothing is left behind");
        for (f, hours) in [("a.json.smooth.1.0.tmp", 2), ("b.json.smooth.2.0.tmp", 0), ("config.toml.1.0.tmp", 2), ("work.tmp", 2), ("notes.json.1.0.tmp", 2), ("config.toml.old.0.tmp", 2)] {
            let f = std::fs::File::create(dir.join(f)).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3600)).unwrap();
        }
        tidy(&dir);
        assert!(!dir.join("a.json.smooth.1.0.tmp").exists() && !dir.join("config.toml.1.0.tmp").exists() && p.exists());
        for kept in ["b.json.smooth.2.0.tmp", "work.tmp", "notes.json.1.0.tmp", "config.toml.old.0.tmp"] {
            assert!(dir.join(kept).exists(), "{kept}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn reads_what_editors_write() {
        let p = std::env::temp_dir().join(format!("smooth-read-{}.txt", std::process::id()));
        let bad = p.with_extension("bad");
        assert_eq!(read(&p), None);
        for (bytes, text, kept) in [(&b"\xef\xbb\xbf\xc5\xbb"[..], "Ż", false), (b"\xff\xfe\x7b\x01a\0", "Ża", false), (b"a = \xaf", "a = \u{fffd}", true)] {
            std::fs::write(&p, bytes).unwrap();
            assert_eq!((read(&p).as_deref(), bad.exists()), (Some(text), kept));
        }
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(&bad);
    }
    fn utf16(units: &[u16]) -> Vec<u8> {
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        bytes
    }
    #[test]
    fn edits_accept_unicode_but_not_a_partial_codepoint() {
        let cfg = "[bar]\nedge = 'top' # 顶部 🔔";
        let mut wide = utf16(&cfg.encode_utf16().collect::<Vec<_>>());
        let marked = [b"\xef\xbb\xbf".as_slice(), cfg.as_bytes()].concat();
        for bytes in [cfg.as_bytes(), &marked, &wide] {
            let decoded = text(bytes).unwrap();
            assert_eq!(decoded, cfg);
            assert_eq!(crate::config::Config::changed(&decoded).unwrap().bar.edge, crate::config::Edge::Top);
        }
        wide.pop();
        assert!(text(&wide).is_err());
        wide.pop();
        assert!(text(&wide).is_err());
        assert!(text(b"# \xff").is_err());
    }
    #[test]
    fn odd_utf16_byte_is_kept_before_the_next_save() {
        let p = std::env::temp_dir().join(format!("smooth-odd-utf16-{}.json", std::process::id()));
        let bad = p.with_extension("bad");
        let mut bytes = utf16(&"[1,2]".encode_utf16().collect::<Vec<_>>());
        bytes.push(0xff);
        std::fs::write(&p, &bytes).unwrap();
        assert_eq!(load::<Vec<i32>>(&p), [1, 2]);
        save(&p, &vec![3]).unwrap();
        assert_eq!(std::fs::read(&bad).unwrap(), bytes);
        std::fs::remove_file(p).unwrap();
        std::fs::remove_file(bad).unwrap();
    }
    #[test]
    fn unpaired_utf16_surrogate_is_kept_before_the_next_save() {
        let p = std::env::temp_dir().join(format!("smooth-surrogate-utf16-{}.json", std::process::id()));
        let bad = p.with_extension("bad");
        let bytes = utf16(&[b'[' as u16, b'"' as u16, 0xd800, b'"' as u16, b']' as u16]);
        std::fs::write(&p, &bytes).unwrap();
        assert_eq!(load::<Vec<String>>(&p), ["\u{fffd}"]);
        save(&p, &vec!["kept"]).unwrap();
        assert_eq!(std::fs::read(&bad).unwrap(), bytes);
        std::fs::remove_file(p).unwrap();
        std::fs::remove_file(bad).unwrap();
    }
    #[test]
    fn screen_time() {
        let mut s = ScreenTime::default();
        let d = Date::new(2026, 12, 24);
        s.add(d.add(-100), "Old", 5);
        s.add(d, "Edge", 60);
        s.add(d, "Notepad", 90);
        s.add(d, "Edge", 60);
        assert_eq!((s.total(d), s.top(d, 1)), (210, vec![("Edge".into(), 120)]));
        assert_eq!(s.days.len(), 1);
    }
}
