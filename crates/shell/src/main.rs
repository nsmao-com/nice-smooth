#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod acts;
mod app;
mod band;
mod clips;
mod drop;
mod guard;
mod icons;
mod input;
mod install;
mod jobs;
mod layout;
mod overlay;
mod pick;
mod render;
mod search;
mod start;
mod state;
mod surface;
mod take;
mod ui;
mod uia;
mod update;
mod views;
mod win;

use smooth_platform::{taskbar, util};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "smooth [--data-dir FOLDER] [option]
  --data-dir FOLDER  use a dedicated folder instead of SMOOTH_HOME or the default
  --print-data-dir   print the selected folder without starting Smooth
  (nothing)     start, or open the settings of the running copy
  --try         start beside the Windows taskbar: nothing is hidden, no keys are taken
  --keep-taskbar  keep the Windows taskbar for this session, with configured shortcuts
  --quit        end the running copy
  --agent-event [claude|codex]  relay one JSON event from stdin to the running copy
  --restore     bring the Windows taskbar back
  --install     copy to your programs, with a shortcut
  --uninstall   remove that copy
  --unicode-license  show the notice for emoji data
  --version";

/// How long to wait for Explorer where there is nothing else to do.
const PATIENCE: Duration = Duration::from_secs(2);
const KEEP_TASKBAR: &str = "--keep-taskbar";

fn restart_arg(trial: bool, keep_taskbar: bool) -> Option<&'static str> {
    if trial {
        Some("--try")
    } else {
        keep_taskbar.then_some(KEEP_TASKBAR)
    }
}

fn profile(args: &[String]) -> Result<(Option<std::path::PathBuf>, &[String]), &'static str> {
    let Some(first) = args.first() else { return Ok((None, args)) };
    let invalid = "Pass --data-dir once, before other options, with a dedicated folder.";
    let (folder, rest) = if first == "--data-dir" {
        (args.get(1).ok_or(invalid)?.as_str(), &args[2..])
    } else if let Some(folder) = first.strip_prefix("--data-dir=") {
        (folder, &args[1..])
    } else {
        if args.iter().any(|s| s == "--data-dir" || s.starts_with("--data-dir=")) {
            return Err(invalid);
        }
        return Ok((None, args));
    };
    if folder.trim().is_empty() || folder.starts_with("--") || folder.contains(['"', '\r', '\n']) || rest.iter().any(|s| s == "--data-dir" || s.starts_with("--data-dir=")) {
        return Err(invalid);
    }
    // Resolve once, before the guard, updater and installed copy can change working directory.
    let path = std::path::absolute(folder).map_err(|_| invalid)?;
    if path.file_name().is_none() || path.is_file() {
        return Err(invalid);
    }
    Ok((Some(path), rest))
}

#[test]
fn restarting_keeps_the_session_policy() {
    assert_eq!(restart_arg(false, false), None);
    assert_eq!(restart_arg(false, true), Some(KEEP_TASKBAR));
    assert_eq!(restart_arg(true, false), Some("--try"));
    assert_eq!(restart_arg(true, true), Some("--try"));
}

#[test]
fn profile_is_resolved_before_action_dispatch() {
    for action in ["--try", KEEP_TASKBAR, "--quit", "--restore", "--install", "--uninstall", "--agent-event", "--print-data-dir"] {
        let args = ["--data-dir", r".\My Smooth\资料", action].map(String::from);
        let (path, rest) = profile(&args).unwrap();
        assert_eq!(path.unwrap(), std::env::current_dir().unwrap().join(r"My Smooth\资料"));
        assert_eq!(rest, [action]);
    }
    assert_eq!(profile(&["--data-dir=My Smooth".into()]).unwrap().1.len(), 0);
    assert_eq!(profile(&["--try".into()]).unwrap().0, None);
    for arg in ["--data-dir", "--data-dir=", "--data-dir= ", r"--data-dir=C:\", "--data-dir=--quit"] {
        assert!(profile(&[arg.into()]).is_err());
    }
    for pair in [["--data-dir", "--quit"], ["--quit", "--data-dir=other"], ["--data-dir=one", "--data-dir=two"]] {
        assert!(profile(&pair.map(String::from)).is_err());
    }
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let (folder, args) = profile(&raw).unwrap_or_else(|message| {
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
        eprintln!("{message}");
        std::process::exit(2);
    });
    if let Some(dir) = folder {
        // The existing instance lock, message host, crash guard and update handover
        // already share SMOOTH_HOME. Only this process and its children see the override.
        std::env::set_var("SMOOTH_HOME", &dir);
        // Only persist a path from the command line, never pin a user's environment variable.
        std::env::set_var("SMOOTH_EXPLICIT_HOME", dir);
    }
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let first = arg(0);
    if first == "--agent-event" {
        use std::io::Read;
        let adapter = arg(1);
        let mut bytes = Vec::new();
        let ok = std::io::stdin().take(262145).read_to_end(&mut bytes).is_ok()
            && bytes.len() <= 262144
            && smooth_core::agents::SessionEvent::parse(&bytes, adapter, util::now()).is_some_and(|e| win::send_session(&e));
        // Hooks are observers. Never block an agent or emit a permission decision.
        if !ok && !matches!(adapter, "codex" | "claude") {
            std::process::exit(1);
        }
        return;
    }
    if matches!(first, "--render" | "--help" | "-h" | "/?" | "--version" | "--unicode-license" | "--print-data-dir") {
        // A program without a console can still write to the one it was started from.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    let end = |r: windows::core::Result<()>| {
        if let Err(e) = r {
            install::failed(&e);
            std::process::exit(1);
        }
    };
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    smooth_core::i18n::set_language(util::system_look().language);
    match first {
        "--print-data-dir" => println!("{}", util::data_dir().display()),
        "" | "--try" => run(first == "--try", false),
        KEEP_TASKBAR if args.len() == 2 && arg(1) == "--try" => run(true, false),
        KEEP_TASKBAR if args.len() == 1 => run(false, true),
        "--render" => {
            if let Err(e) = render::run(&args[1..]) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--guard" => guard::detach(arg(1).parse().unwrap_or(0), arg(2) == KEEP_TASKBAR),
        "--watch" => guard::watch(arg(1).parse().unwrap_or(0), arg(2) == KEEP_TASKBAR),
        "--handover" => update::hand_over(arg(1).parse().unwrap_or(0), arg(2), &args[3.min(args.len())..]),
        "--restore" => guard::give_back(),
        "--quit" => {
            // Come back only when it is gone, so that whatever follows can start a new one.
            if let Some(pid) = win::call(win::Call::Quit) {
                guard::ended(pid, Duration::from_secs(10));
            }
        }
        "--install" => end(install::install()),
        "--uninstall" => end(install::uninstall()),
        "--claude-statusline" => install::claude_line(),
        "--version" => println!("{} {}", smooth_core::APP, env!("CARGO_PKG_VERSION")),
        "--unicode-license" => print!("{}", smooth_core::emoji::LICENSE),
        "--help" | "-h" | "/?" => println!("{HELP}"),
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}

fn run(trial: bool, keep_taskbar: bool) {
    if std::env::var_os("SMOOTH_HOME").is_some() {
        let dir = util::data_dir();
        if let Err(e) = std::fs::create_dir_all(&dir) {
            install::failed(&windows::core::Error::new(windows::Win32::Foundation::E_FAIL, format!("{}: {e}", dir.display())));
            std::process::exit(1);
        }
    }
    let since = Instant::now();
    while !guard::alone() {
        // One that is about to end no longer answers. Then this one takes its place.
        if win::call(win::Call::Show).is_some() || since.elapsed() > Duration::from_secs(5) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let var = |k: &str| std::env::var(k).ok();
    let screens = var("SMOOTH_SCREEN").map_or(0, |s| s.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter(|n| *n < 32).fold(0, |bits, n| bits | 1 << n));
    let how = app::Run { trial, hands_off: var("SMOOTH_TEST").is_some(), screens };
    if !trial {
        if !keep_taskbar && !how.hands_off && smooth_platform::stats::running_mydock().is_some_and(|names| !install::allow_dock(&names)) {
            return;
        }
        // A copy that did not end properly may have left the taskbar hidden.
        taskbar::give_back(PATIENCE);
        guard::start(keep_taskbar);
        if !how.hands_off {
            install::mend_autostart();
        }
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let text = format!("{} {}\n{p}\n{}\n", smooth_core::APP, env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(util::data_dir().join("crash.txt"), text);
        before(p);
        panicked()
    }));
    if let Err(e) = app::start(how, keep_taskbar) {
        taskbar::give_back(PATIENCE);
        install::failed(&e);
        std::process::exit(1);
    }
}

/// Ends what cannot go on, without going back up the stack: the code for that would be a third of the program.
fn panicked() -> ! {
    // Our own threads have names, and each does one thing. That one stops then, the rest goes on.
    if std::thread::current().name().is_some_and(|n| n != "main") {
        util::end_thread();
    }
    smooth_core::store::finish_writing();
    taskbar::give_back(PATIENCE);
    util::end_process(guard::PANIC)
}
