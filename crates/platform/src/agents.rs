//! T3 Code's threads and limits, the local Magpie gateway and optional BatteryHub reader.
use crate::sqlite::Db;
use crate::util::{read as text, reg_text, system, utf16};
use smooth_core::agents::Row;
use smooth_core::usage::magpie;
use std::ffi::CStr;
use std::fs::File;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

/// The folder of T3 Code.
pub fn root() -> Option<PathBuf> {
    std::env::var_os("T3CODE_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".t3")))
}
fn database(root: &Path) -> PathBuf {
    root.join(r"userdata\statev2.sqlite")
}

/// Changes whenever something was written, and costs next to nothing to ask for. `None` when T3 Code has
/// not been used on this computer.
pub fn stamp(root: &Path) -> Option<(u64, SystemTime)> {
    let db = database(root);
    // New entries go to a second file first, which is not there while the program is closed. The time
    // in the folder lags behind, only an open file tells the real one.
    let m = File::open(db.with_extension("sqlite-wal")).or_else(|_| File::open(&db)).ok()?.metadata().ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Only what has moved in the last days, and of a conversation nothing but its title.
const THREADS: &CStr = c"
SELECT t.thread_id, t.title,
  (SELECT p.title FROM projection_projects p WHERE p.project_id = t.project_id),
  CASE json_extract(t.payload_json, '$.lineage.relationshipToParent')
    WHEN 'subagent' THEN json_extract(t.payload_json, '$.lineage.parentThreadId') END,
  r.run_id, r.status,
  EXISTS (SELECT 1 FROM orchestration_v2_projection_runs q WHERE q.thread_id = t.thread_id AND q.status = 'queued'),
  (SELECT q.kind FROM orchestration_v2_projection_runtime_requests q
    WHERE q.thread_id = t.thread_id AND q.status = 'pending' AND q.kind <> 'auth_refresh'
    ORDER BY q.created_at DESC LIMIT 1),
  (SELECT json_extract(p.payload_json, '$.pendingBackgroundTasks') FROM orchestration_v2_projection_provider_threads p
    WHERE p.provider_thread_id = t.active_provider_thread_id)
FROM orchestration_v2_projection_threads t
LEFT JOIN orchestration_v2_projection_runs r ON r.run_id = (
  SELECT l.run_id FROM orchestration_v2_projection_runs l
  WHERE l.thread_id = t.thread_id AND l.status <> 'queued'
    -- Cancelling a message still in the queue does not stop the active run.
    AND CASE WHEN l.status = 'cancelled' AND json_valid(l.payload_json)
             THEN json_extract(l.payload_json, '$.startedAt') IS NOT NULL ELSE 1 END
  ORDER BY l.ordinal DESC LIMIT 1)
WHERE t.updated_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-' || ?1 || ' days')
  AND t.archived_at IS NULL AND t.deleted_at IS NULL";

/// `None` when there is no such database, or one of a version this does not understand.
pub fn read(root: &Path) -> Option<Vec<Row>> {
    let rows = Db::open(&database(root))?.rows(THREADS, 2)?;
    let row = |v: Vec<String>| {
        let [id, title, project, parent, run, status, queued, request, background] = <[String; 9]>::try_from(v).ok()?;
        Some(Row { id, title, project, parent, run, status, queued: queued == "1", request, background })
    };
    rows.into_iter().map(row).collect()
}

/// The address that shows a thread in T3 Code.
pub fn link(root: &Path, thread: &str) -> Option<String> {
    let env = text(root.join(r"userdata\environment-id"))?;
    let e = smooth_core::search::encode;
    Some(format!("t3code://threads/{}/{}", e(env.trim()), e(thread)))
}

/// The files in which T3 Code keeps the state of its providers, one for each. `None` when it has not been used on this
/// computer. Takes a moment when it works in WSL, and WSL is only asked when somebody wants to see it.
pub fn limits(wanted: bool) -> Option<Vec<String>> {
    let root = root()?;
    let wsl = text(root.join(r"userdata\desktop-settings.json")).and_then(|t| smooth_core::agents::wsl(&t));
    let here = if wsl.as_ref().is_some_and(|w| w.only) { None } else { files(&root.join("caches")) };
    let there = wsl.map(|w| if wanted { in_wsl(w.distro) } else { vec![] });
    (here.is_some() || there.is_some()).then(|| here.into_iter().chain(there).flatten().collect())
}
fn files(dir: &Path) -> Option<Vec<String>> {
    let mut v: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    v.sort();
    Some(v.iter().filter_map(text).collect())
}

/// Each file with a zero after it.
const CACHES: &str = r#"for f in "${T3CODE_HOME:-$HOME/.t3}"/caches/*.json; do cat "$f"; printf '\0'; done"#;
/// What was read there, and when it was last tried.
struct Kept {
    distro: String,
    files: Vec<String>,
    at: Instant,
}
/// Asked at most every five minutes, as it starts two programs.
fn in_wsl(distro: Option<String>) -> Vec<String> {
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
    let Some(distro) = distro.or_else(usual) else { return vec![] };
    let mut kept = KEPT.lock().unwrap();
    let mut files = match kept.take().filter(|k| k.distro == distro) {
        Some(k) if k.at.elapsed() < Duration::from_secs(290) => return kept.insert(k).files.clone(),
        Some(k) => k.files,
        None => vec![],
    };
    // To look into a distribution starts it. While it is off nothing changes there either.
    let runs = ask(&["--list", "--running", "--quiet"]).is_some_and(|b| utf16(&b).lines().any(|l| l.trim().eq_ignore_ascii_case(&distro)));
    if let Some(b) = runs.then(|| ask(&["-d", &distro, "--exec", "sh", "-c", CACHES])).flatten() {
        files = String::from_utf8_lossy(&b).split('\0').filter(|t| !t.is_empty()).map(String::from).collect();
    }
    kept.insert(Kept { distro, files, at: Instant::now() }).files.clone()
}
/// The distribution Windows takes when nobody says which.
fn usual() -> Option<String> {
    const LXSS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    let id = reg_text(HKEY_CURRENT_USER, LXSS, "DefaultDistribution")?;
    reg_text(HKEY_CURRENT_USER, &format!(r"{LXSS}\{id}"), "DistributionName")
}
/// What `wsl.exe` answers, if it does so in time, not at too great length, and all went well.
fn ask(args: &[&str]) -> Option<Vec<u8>> {
    // With that variable its own words would not be UTF-16.
    let mut c = Command::new(system("wsl.exe"));
    output(c.args(args).env_remove("WSL_UTF8"))
}

fn output(c: &mut Command) -> Option<Vec<u8>> {
    bounded_output(c, Duration::from_secs(10), 8 << 20)
}

fn bounded_output(c: &mut Command, timeout: Duration, most: u64) -> Option<Vec<u8>> {
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut p = c.creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    let deadline = Instant::now() + timeout;
    let out = p.stdout.take()?;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut b = vec![];
        let whole = out.take(most).read_to_end(&mut b).is_ok_and(|n| (n as u64) < most);
        let _ = tx.send(whole.then_some(b));
    });
    if let Some(bytes) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).ok().flatten() {
        // A program can close its output pipe before it exits.
        loop {
            match p.try_wait() {
                Ok(Some(status)) => return status.success().then_some(bytes),
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                _ => break,
            }
        }
    }
    let _ = p.kill();
    let _ = p.wait();
    None
}

fn local_cli(path: &str, names: &[&str]) -> bool {
    let p = Path::new(path);
    p.is_absolute() && !path.starts_with(['\\', '/']) && p.file_name().is_some_and(|n| names.iter().any(|name| n.eq_ignore_ascii_case(name)))
}

pub fn opencode_cli(path: &str) -> bool {
    local_cli(path, &["opencode.exe", "opencode-cli.exe"])
}

pub fn muse_cli(path: &str) -> bool {
    local_cli(path, &["muse.exe"])
}

pub fn muse(path: &str) -> Result<smooth_core::usage::Plan, &'static str> {
    if !muse_cli(path) || !Path::new(path).is_file() {
        return Err("Choose muse.exe to query your limits");
    }
    let mut cmd = Command::new(path);
    cmd.current_dir(system("")).args(["usage", "--json"]);
    let bytes = bounded_output(&mut cmd, Duration::from_secs(10), 256 << 10).ok_or("Could not query Muse Code. Check the CLI and sign-in.")?;
    smooth_core::usage::muse(&bytes, crate::util::now()).ok_or("No limits in there")
}

pub fn opencode_go(path: &str) -> Result<smooth_core::usage::Plan, &'static str> {
    if !opencode_cli(path) || !Path::new(path).is_file() {
        return Err("Choose opencode.exe or opencode-cli.exe to query your limits");
    }
    // Avoid inheriting a project's working directory. The CLI owns authentication.
    let mut cmd = Command::new(path);
    cmd.current_dir(system("")).args(["api", "GET", "/api/experimental/usage/limits"]);
    let bytes = bounded_output(&mut cmd, Duration::from_secs(10), 256 << 10).ok_or("Could not query OpenCode Go. Check the CLI and sign-in.")?;
    smooth_core::usage::opencode::go(&bytes, crate::util::now()).ok_or("No limits in there")
}

#[test]
fn limits_require_an_explicit_local_cli() {
    assert!(muse_cli(r"C:\Program Files\Muse.exe"));
    for path in ["muse.exe", r"\\host\share\muse.exe", "D:/muse.exe usage", "D:/muse.cmd", "D:/opencode.exe"] {
        assert!(!muse_cli(path));
    }
    for path in [r"C:\Program Files\OpenCode.exe", r"D:\Tools\opencode-cli.EXE"] {
        assert!(opencode_cli(path));
    }
    for path in ["opencode.exe", r"C:opencode.exe", r"\\host\share\opencode.exe", "C:/opencode.cmd", "D:/opencode.exe --help", "D:/opencode-desktop.exe"] {
        assert!(!opencode_cli(path));
    }
}

pub fn battery_reader(path: &str) -> bool {
    let p = Path::new(path);
    p.is_absolute() && !path.starts_with(['\\', '/']) && p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("batteryhub-json.exe"))
}

pub fn battery_hub(path: &str) -> Result<Vec<smooth_core::bluetooth::Receiver>, &'static str> {
    if !battery_reader(path) || !Path::new(path).is_file() {
        return Err("Choose batteryhub-json.exe for 2.4 GHz devices");
    }
    let bytes = bounded_output(&mut Command::new(path), Duration::from_secs(5), 256 << 10).ok_or("Could not read device batteries")?;
    smooth_core::bluetooth::receivers(&bytes, crate::util::now()).ok_or("Could not read device batteries")
}

#[test]
fn the_battery_reader_is_an_explicit_local_executable() {
    assert!(battery_reader(r"C:\Tools with spaces\BatteryHub-JSON.exe"));
    for p in ["batteryhub-json.exe", r"\batteryhub-json.exe", r"\\server\share\batteryhub-json.exe", r"C:\batteryhub-taskbar.exe", r"C:\batteryhub-json.exe.cmd"] {
        assert!(!battery_reader(p));
    }
}

fn gateway() -> Option<(PathBuf, u16)> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    let (pid, port) = magpie::gateway(&text(home.join(".config/magpie/gateway.json"))?)?;
    let exe = PathBuf::from(crate::util::process_path(pid)?);
    (exe.is_absolute() && exe.file_name()?.eq_ignore_ascii_case("magpie.exe")).then_some((exe, port))
}

pub fn magpie_limits() -> Option<magpie::Reading> {
    let (_, port) = gateway()?;
    magpie::quotas(&crate::web::magpie_quotas(port).ok()?, crate::util::now())
}

pub fn magpie_routes() -> Option<Vec<magpie::Route>> {
    let (exe, _) = gateway()?;
    let bytes = output(Command::new(exe).arg("groups"))?;
    Some(magpie::routes(std::str::from_utf8(&bytes).ok()?))
}

pub fn magpie_activity() -> Option<magpie::Activity> {
    let (_, port) = gateway()?;
    magpie::activity(&crate::web::magpie(port, windows::core::w!("/v1/magpie/concurrency")).ok()?)
}

pub fn magpie_report() -> Option<magpie::Report> {
    let (_, port) = gateway()?;
    let data = crate::web::magpie(port, windows::core::w!("/v1/magpie/usage/requests?period=30d&limit=1")).ok()?;
    magpie::report(&data, |day| {
        let path = windows::core::HSTRING::from(format!("/v1/magpie/usage/requests?period=all&day={day}&limit=1"));
        crate::web::magpie(port, windows::core::PCWSTR(path.as_ptr())).ok()
    })
}

pub fn apply_route(id: &str, action: &str) -> Option<()> {
    let (exe, _) = gateway()?;
    let bytes = output(Command::new(&exe).arg("groups"))?;
    let route = magpie::routes(std::str::from_utf8(&bytes).ok()?).into_iter().find(|r| r.id == id)?;
    output(Command::new(exe).args(route.args(action)?))?;
    Some(())
}

pub fn magpie_panel() -> bool {
    gateway().is_some_and(|(exe, _)| output(Command::new(exe).arg("panel")).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_runs_that_took_their_turn_can_replace_a_running_task() {
        // Project just the columns read by THREADS, without opening a user's database.
        let sample = r#"WITH
            projection_projects(project_id, title) AS (VALUES ('p','Project')),
            orchestration_v2_projection_threads(thread_id, title, project_id, payload_json, active_provider_thread_id, updated_at, archived_at, deleted_at) AS (
                SELECT column1, column1, 'p', '{}', '', '9999', NULL, NULL FROM (VALUES ('live'),('stopped'),('empty'),('waiting'))
            ),
            orchestration_v2_projection_runs(run_id, thread_id, ordinal, status, payload_json) AS (VALUES
                ('a','live',1,'running','{"startedAt":"T1"}'),
                ('b','live',2,'cancelled','{"startedAt":null}'),
                ('c','live',3,'cancelled','{}'),
                ('d','stopped',1,'completed','{"startedAt":"T1"}'),
                ('e','stopped',2,'cancelled','{"startedAt":"T2"}'),
                ('f','empty',1,'cancelled','{"startedAt":null}'),
                ('g','waiting',1,'running','{"startedAt":"T1"}'),
                ('h','waiting',2,'queued','{}')
            ),
            orchestration_v2_projection_runtime_requests(thread_id, kind, status, created_at) AS (VALUES
                ('waiting','user_input','pending',1), ('waiting','auth_refresh','pending',2)
            ),
            orchestration_v2_projection_provider_threads(provider_thread_id, payload_json) AS (VALUES ('p','{}'))
        "#;
        let query = std::ffi::CString::new([sample, THREADS.to_str().unwrap()].concat()).unwrap();
        let rows = Db::open(Path::new(":memory:")).unwrap().rows(&query, 2).unwrap();
        let run = |id| &rows.iter().find(|r| r[0] == id).unwrap()[4..8];
        assert_eq!(run("live"), ["a", "running", "0", ""]);
        assert_eq!(run("stopped"), ["e", "cancelled", "0", ""]);
        assert_eq!(run("empty"), ["", "", "0", ""]);
        assert_eq!(run("waiting"), ["g", "running", "1", "user_input"]);
    }

    #[test]
    #[ignore = "needs a running Magpie instance with cached quotas and routing groups"]
    fn local_magpie() {
        let reading = magpie_limits().expect("local gateway");
        let routes = magpie_routes().expect("groups");
        assert!(!reading.plans.is_empty() && !routes.is_empty());
        assert!(reading.total >= reading.plans.len());
        assert!(magpie_report().is_some());
        let _ = magpie_activity();
    }

    #[test]
    #[ignore = "needs a running Magpie gateway with two weeks of buckets and recent usage"]
    fn gateway_daily_provider_costs() {
        let report = magpie_report().expect("usage report");
        assert!(!report.costs.is_empty(), "no two-week series");
        for (name, days) in &report.costs {
            assert_eq!(days.len(), 14);
            let total = report.totals[magpie::FORTNIGHT][name].cost;
            let sum: f64 = days.iter().filter_map(|(_, v)| *v).sum();
            assert!((total - sum).abs() <= 1e-8 * total.max(1.));
        }
    }

    #[test]
    #[ignore = "needs T3 Code in WSL, and that it runs"]
    fn limits_come_out_of_wsl() {
        for v in [in_wsl(None), limits(true).unwrap()] {
            assert!(v.iter().any(|t| smooth_core::usage::t3(t).is_some()), "{} files", v.len());
        }
    }
}
