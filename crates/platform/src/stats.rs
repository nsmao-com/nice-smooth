//! Processor, memory, disks, network traffic, graphics cards. Read only while something shows them.
use crate::counters::Counters;
use crate::gpu::Cards;
pub use crate::gpu::Gpu;
use crate::util::{process_path, text};
use smooth_core::flow::{Count, Flow};
use smooth_core::stats::{entries, Entry, Sample};
pub use smooth_core::stats::{By, Instance, Process};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::{IfOperStatusNotPresent, IfOperStatusUp};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::DeviceIoControl;

#[derive(Debug, PartialEq)]
pub struct DriveHeat {
    pub celsius: i16,
    pub warning: Option<i16>,
    pub critical: Option<i16>,
    pub sensors: Vec<(u16, i16)>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Disk {
    pub letter: char,
    pub label: String,
    pub free: u64,
    pub total: u64,
    /// How much of the time the drive it is on was at work, 0–1.
    pub busy: f32,
    /// Read and write bytes/s, absent before two readings or without a counter.
    pub io: Option<[f64; 2]>,
    pub network: bool,
    pub physical: Option<u32>,
    pub heat: Option<Arc<DriveHeat>>,
}
impl Disk {
    /// As Explorer calls it.
    pub fn name(&self) -> String {
        let label = if self.network {
            smooth_core::i18n::tr("Network")
        } else if self.label.is_empty() {
            smooth_core::i18n::tr("Disk")
        } else {
            &self.label
        };
        format!("{label} ({}:)", self.letter)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Performance {
    pub processes: u32,
    pub threads: u32,
    pub handles: u32,
    pub committed: u64,
    pub limit: u64,
}

pub fn performance() -> Option<Performance> {
    let mut p = PERFORMANCE_INFORMATION::default();
    unsafe { GetPerformanceInfo(&mut p, size_of::<PERFORMANCE_INFORMATION>() as u32) }.ok()?;
    let bytes = |pages: usize| (pages as u64).saturating_mul(p.PageSize as u64);
    Some(Performance { processes: p.ProcessCount, threads: p.ThreadCount, handles: p.HandleCount, committed: bytes(p.CommitTotal), limit: bytes(p.CommitLimit) })
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stats {
    /// 0–1.
    pub cpu: f32,
    /// Idle and total ticks, also used between slow samples while the meter is hidden.
    pub cpu_ticks: (u64, u64),
    /// Seconds since Windows was started.
    pub uptime: i64,
    pub performance: Option<Performance>,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disks: Vec<Disk>,
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
    pub counters: Option<Count>,
    /// Negotiated receive and transmit rates in bits per second, not traffic.
    pub link_bps: Option<[u64; 2]>,
    /// The name of the network adapter that was asked for, if it is there.
    pub adapter: String,
    /// The one that stands for all comes first.
    pub gpus: Vec<Gpu>,
}
/// What is wanted besides the load of the processor, the memory and the traffic.
#[derive(Clone, Debug, Default)]
pub struct Ask {
    pub performance: bool,
    pub disks: bool,
    pub disk_activity: bool,
    pub disk_speed: bool,
    pub disk_temperature: bool,
    /// Query remote space only for a selected drive or while looking at all disks.
    pub remote_space: String,
    /// Which network adapter; empty for the one that leads to the internet.
    pub adapter: String,
    pub gpu: bool,
    pub graphics_card: String,
    pub celsius: bool,
    /// The programs that take the most of something, and which processes have a window.
    pub top: Option<(By, HashSet<u32>)>,
}

#[derive(Default)]
pub struct Sampler {
    cpu: (u64, u64),
    net: Flow,
    net_at: Option<Instant>,
    /// Idle time and clock of each drive, by its number.
    drives: HashMap<u32, (i64, i64)>,
    temperatures: HashMap<u32, (Instant, Option<Arc<DriveHeat>>)>,
    rates: Option<DiskRates>,
    mapped: HashMap<char, RemoteSpace>,
    /// How long each process worked, and its path, for `top()`.
    per_process: HashMap<Instance, (u64, String)>,
    answer: Vec<u64>,
    process_total: u64,
    top_at: Option<Instant>,
    cards: Option<Cards>,
    utility: Option<Utility>,
}

fn ft(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}
pub fn cpu_times() -> (u64, u64) {
    let (mut i, mut k, mut u) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u));
    }
    // Kernel time includes idle time.
    (ft(i), ft(k) + ft(u))
}

/// How much the processor got done, compared with its normal clock. That is what the Task Manager showed before Windows
/// 11 24H2, and with a clock above the normal one it is more than the time it was at work.
struct Utility {
    counters: Counters,
    was: (u64, u64),
}
static BY_UTILITY: LazyLock<bool> = LazyLock::new(|| crate::util::build() < 26100);
impl Utility {
    fn new() -> Option<Utility> {
        const PROCESSOR: GUID = GUID::from_u128(0xb4fc721a_0378_476f_89ba_a5a79f810b36);
        Some(Utility { counters: Counters::open(PROCESSOR, "_Total")?, was: (0, 0) })
    }
    fn load(&mut self) -> Option<f32> {
        let mut now = (0, 0);
        self.counters.read([26, 27], |_, [done, time]| now = (done, time))?;
        let was = std::mem::replace(&mut self.was, now);
        // The second one has only 32 bits, and starts over.
        let time = (now.1 as u32).wrapping_sub(was.1 as u32);
        (was.0 > 0 && time > 0).then(|| (now.0.saturating_sub(was.0) as f64 / time as f64 / 100.0).min(1.0) as f32)
    }
}

/// Used on its own when a hidden memory meter is the only one being watched.
pub fn memory() -> Option<(u64, u64)> {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some((m.ullTotalPhys.checked_sub(m.ullAvailPhys)?, m.ullTotalPhys))
}

impl Sampler {
    pub fn sample(&mut self, ask: &Ask) -> Stats {
        let (idle, total) = cpu_times();
        let (di, dt) = (idle.saturating_sub(self.cpu.0), total.saturating_sub(self.cpu.1));
        let first = self.cpu.1 == 0;
        self.cpu = (idle, total);
        if *BY_UTILITY && self.utility.is_none() {
            self.utility = Utility::new();
        }
        let time = if first || dt == 0 { 0.0 } else { 1.0 - di as f32 / dt as f32 };
        let cpu = self.utility.as_mut().and_then(Utility::load).unwrap_or(time);
        let (mem_used, mem_total) = memory().unwrap_or_default();
        let (traffic, adapter, link_bps) = traffic(&ask.adapter);
        let now = Instant::now();
        let secs = self.net_at.replace(now).map_or(0.0, |at| (now - at).as_secs_f64());
        let (down, up) = self.net.speed(traffic, secs);
        let mut list = if ask.disks { disks() } else { vec![] };
        self.mapped.retain(|letter, cache| cache.pending.is_some() || list.iter().any(|d| d.network && d.letter == *letter));
        for d in list.iter_mut().filter(|d| d.network) {
            if ask.remote_space == smooth_core::config::Bar::ALL_DRIVES || ask.remote_space == d.letter.to_string() {
                let cache = self.mapped.entry(d.letter).or_default();
                let letter = d.letter;
                if let Some((free, total)) = cache.poll(now, move || space(letter)) {
                    (d.free, d.total) = (free, total);
                }
            }
        }
        if ask.disk_speed && !list.is_empty() {
            if !self.rates.as_ref().is_some_and(|r| r.matches(&list)) {
                self.rates = DiskRates::new(&list);
            }
            if let Some(rates) = &mut self.rates {
                rates.collect(&mut list);
            }
        } else {
            self.rates = None;
        }
        if ask.disk_activity || ask.disk_temperature {
            for d in list.iter_mut().filter(|d| !d.network) {
                d.physical = drive(d.letter);
            }
        }
        if ask.disk_temperature {
            self.temperatures(&mut list, now, drive_heat);
        } else {
            self.temperatures.clear();
        }
        if ask.disk_activity && !list.is_empty() {
            self.activity(&mut list);
        } else {
            self.drives.clear();
        }
        if !ask.gpu {
            self.cards = None;
        }
        let gpus = if ask.gpu { self.cards.get_or_insert_default().sample(ask.celsius, &ask.graphics_card) } else { vec![] };
        let uptime = unsafe { GetTickCount64() } as i64 / 1000;
        let performance = if ask.performance { performance() } else { None };
        Stats { cpu, cpu_ticks: self.cpu, uptime, performance, mem_used, mem_total, disks: list, down, up, counters: traffic, adapter, link_bps, gpus }
    }
    /// Nobody looks any more: let go of what is held open.
    pub fn rest(&mut self) {
        self.net = Default::default();
        self.net_at = None;
        (self.cards, self.utility) = (None, None);
        self.rates = None;
        self.drives.clear();
        self.temperatures.clear();
        self.clear_top();
    }

    /// Share both readings and failed probes across partitions. Don't hammer
    /// older devices just because they have no temperature property.
    fn temperatures(&mut self, disks: &mut [Disk], now: Instant, read: impl Fn(u32) -> Option<DriveHeat>) {
        self.temperatures.retain(|n, (when, _)| now.duration_since(*when) < Duration::from_secs(10) && disks.iter().any(|d| d.physical == Some(*n)));
        for disk in disks.iter_mut().filter(|d| !d.network) {
            let Some(n) = disk.physical else { continue };
            disk.heat = self.temperatures.entry(n).or_insert_with(|| (now, read(n).map(Arc::new))).1.clone();
        }
    }

    /// Partitions of one drive share its activity, as in Task Manager.
    fn activity(&mut self, disks: &mut [Disk]) {
        let mut seen = std::collections::HashMap::new();
        for d in disks.iter_mut().filter(|d| !d.network) {
            let Some(n) = d.physical else { continue };
            let Some(now) = seen.get(&n).copied().or_else(|| drive_times(n)) else { continue };
            seen.insert(n, now);
            d.busy = self.drives.get(&n).map_or(0.0, |was| busy(*was, now));
        }
        self.drives = seen;
    }

    /// Drop cached per-process timings so reopening the widget starts fresh.
    pub fn clear_top(&mut self) {
        (self.per_process, self.answer) = Default::default();
        self.process_total = 0;
        self.top_at = None;
    }

    /// The hungriest programs, with the processes that work for them. `windows`: which have a window.
    pub fn top(&mut self, n: usize, by: By, windows: &HashSet<u32>) -> Vec<Process> {
        let now = Instant::now();
        // When the widget was closed (e.g. with no stats island on the bar), old deltas are stale.
        if self.top_at.is_some_and(|t| now.saturating_duration_since(t) > Duration::from_secs(5)) {
            self.clear_top();
        }
        let entries = self.processes();
        let (_, total) = cpu_times();
        let samples = self.process_samples(entries, total);
        // The first reading establishes a baseline. Sorting all-zero CPU
        // deltas by memory would briefly show the wrong programs.
        if self.top_at.replace(now).is_none() && by == By::Cpu {
            return vec![];
        }
        let gpu = |all: &[Instance]| self.cards.as_ref().map_or(0.0, |c| c.program(&all.iter().map(|i| i.pid).collect::<Vec<_>>()));
        smooth_core::stats::top(&samples, windows, n, by, gpu)
    }

    fn process_samples(&mut self, entries: Vec<Entry>, total: u64) -> Vec<Sample> {
        let elapsed = total.saturating_sub(self.process_total);
        let mut accounted = 0u64;
        let mut seen = HashMap::with_capacity(self.per_process.len());
        let mut samples = vec![];
        for e in entries {
            let old = self.per_process.remove(&e.id);
            let ticks = old.as_ref().map_or(0, |o| e.used.saturating_sub(o.0));
            accounted = accounted.saturating_add(ticks);
            // Idle contributes to the time available, but is not an app.
            if e.id.pid == 0 {
                seen.insert(e.id, (e.used, String::new()));
                continue;
            }
            // The path stays the same. Those of Windows itself keep it to themselves.
            let exe = old.map(|o| o.1).or_else(|| process_path(e.id.pid)).filter(|p| !p.is_empty()).unwrap_or(e.name);
            seen.insert(e.id, (e.used, exe.clone()));
            samples.push(Sample { id: e.id, parent: e.parent, exe, cpu: ticks as f32, memory: e.memory });
        }
        // The system clock and process snapshot are separate reads. In a short
        // interval the clock may not have advanced as far as the processes.
        // Keep the system total when it includes work by processes that exited.
        let interval = elapsed.max(accounted);
        if interval > 0 {
            for sample in &mut samples {
                sample.cpu /= interval as f32;
            }
        }
        self.per_process = seen;
        self.process_total = total;
        samples
    }
    /// All of them at once, also those that cannot be opened: a third of them on a normal computer.
    fn processes(&mut self) -> Vec<Entry> {
        const PROCESSES: i32 = 5;
        windows_core::link!("ntdll.dll" "system" fn NtQuerySystemInformation(what: i32, out: *mut u64, len: u32, needed: *mut u32) -> NTSTATUS);
        for _ in 0..4 {
            let (mut n, len) = (0, self.answer.len() * 8);
            match unsafe { NtQuerySystemInformation(PROCESSES, self.answer.as_mut_ptr(), len as u32, &mut n) } {
                STATUS_SUCCESS if n as usize <= len => {
                    let b = unsafe { std::slice::from_raw_parts(self.answer.as_ptr() as *const u8, n as usize) };
                    return entries(b, b.as_ptr() as usize);
                }
                // Some more may have started until the next try.
                STATUS_INFO_LENGTH_MISMATCH => self.answer.resize(n as usize / 8 + 8192, 0),
                _ => break,
            }
        }
        vec![]
    }
}

fn dock_name(name: &str) -> bool {
    ["dock_64.exe", "dock.exe", "mydock.exe"].iter().any(|candidate| name.eq_ignore_ascii_case(candidate))
}

// A generic dock.exe may belong to unrelated software. Check the product's
// installation folder or file description as well as the process image.
fn mydock_image(name: &str, path: &str, describe: impl FnOnce(&str) -> String) -> bool {
    let image = std::path::Path::new(path);
    if !dock_name(name) || !image.file_name().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case(name)) {
        return false;
    }
    let matches = |s: &str| s.eq_ignore_ascii_case("MyDockFinder") || s.eq_ignore_ascii_case("MyDock Finder");
    image.ancestors().skip(1).filter_map(|p| p.file_name()?.to_str()).any(matches) || matches(&describe(path))
}

/// One local check, before touching the Windows taskbar. A handover has a
/// watchdog waiting for a window and cannot wait for a modal question.
pub fn running_mydock() -> Option<String> {
    use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    let session = |pid| {
        let mut id = 0;
        unsafe { ProcessIdToSessionId(pid, &mut id) }.ok().map(|_| id)
    };
    let me = std::process::id();
    let here = session(me)?;
    let all = Sampler::default().processes();
    let parent = all.iter().find(|p| p.id.pid == me).map(|p| p.parent);
    if let Some(path) = parent.and_then(process_path) {
        if std::env::current_exe().is_ok_and(|exe| exe.with_extension("old.exe").to_string_lossy().eq_ignore_ascii_case(&path)) {
            return None;
        }
    }
    let mut names = vec![];
    for p in all {
        if dock_name(&p.name) && session(p.id.pid) == Some(here) && process_path(p.id.pid).is_some_and(|path| mydock_image(&p.name, &path, crate::wins::describe)) {
            names.push(p.name);
        }
    }
    names.sort_unstable();
    names.dedup();
    (!names.is_empty()).then(|| names.join(", "))
}

/// See [`smooth_core::stats::may_end`].
pub fn may_end(p: &Process) -> bool {
    let (windows, own) = (crate::util::explorer(), std::env::current_exe().unwrap_or_default());
    smooth_core::stats::may_end(p, windows.trim_end_matches("explorer.exe"), &own.to_string_lossy())
}
/// A row can outlive the sampled program. Do not match by PID alone or
/// redirect an action to a helper with a different executable.
pub fn current_owner(program: &Process, pid: u32) -> bool {
    let Some(instance) = program.all.iter().find(|i| i.pid == pid && i.started != 0) else { return false };
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let (mut start, mut b, mut c, mut d) = Default::default();
        let same =
            GetProcessTimes(handle, &mut start, &mut b, &mut c, &mut d).is_ok() && ft(start) == instance.started && process_path(pid).is_some_and(|path| path.eq_ignore_ascii_case(&program.exe));
        let _ = CloseHandle(handle);
        same
    }
}

/// A menu can outlive its window, and Windows can reuse both window and process numbers.
/// Keep the start time from when the menu opened, not from the later click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskTarget {
    pub hwnd: isize,
    instance: Instance,
}

impl TaskTarget {
    pub fn identify(hwnd: isize, pid: u32, exe: &str) -> Option<Self> {
        if hwnd == 0 || pid == std::process::id() || crate::wins::is_shell(pid) || !may_end(&Process { exe: exe.into(), window: true, ..Default::default() }) {
            return None;
        }
        unsafe {
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let (mut started, mut b, mut c, mut d) = Default::default();
            let mut critical = BOOL(1);
            let known = GetProcessTimes(p, &mut started, &mut b, &mut c, &mut d).is_ok()
                && ft(started) != 0
                && IsProcessCritical(p, &mut critical).is_ok()
                && !critical.as_bool()
                && process_path(pid).is_some_and(|path| path.eq_ignore_ascii_case(exe))
                && crate::wins::foreground_app_pid(hwnd) == pid;
            let _ = CloseHandle(p);
            known.then_some(Self { hwnd, instance: Instance { pid, started: ft(started) } })
        }
    }

    pub fn end_if_current(self, hwnd: isize, pid: u32, exe: &str) -> bool {
        self.hwnd == hwnd && self.instance.pid == pid && Self::identify(hwnd, pid, exe) == Some(self) && end_one(&self.instance)
    }
}

/// End a program and all that works for it. The list it comes from may be old by now. `false` if something is left.
pub fn end(p: &Process) -> bool {
    may_end(p) && p.all.iter().filter(|i| !end_one(i)).count() == 0
}
fn end_one(i: &Instance) -> bool {
    if crate::wins::is_shell(i.pid) || i.pid == std::process::id() {
        return false;
    }
    unsafe {
        let p = match OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, i.pid) {
            Ok(p) => p,
            // Helpers often leave with their app.
            Err(e) => return e.code() == ERROR_INVALID_PARAMETER.to_hresult(),
        };
        let (mut started, mut b, mut c, mut d) = Default::default();
        // Windows stops without one of those, whoever they belong to.
        let mut critical = BOOL(1);
        let known = GetProcessTimes(p, &mut started, &mut b, &mut c, &mut d).is_ok() && IsProcessCritical(p, &mut critical).is_ok();
        let gone = known && ft(started) != i.started;
        let done = gone || known && !critical.as_bool() && TerminateProcess(p, 1).is_ok();
        let _ = CloseHandle(p);
        done
    }
}

/// What one adapter has counted, and its name if it was asked for. All together would count twice: what goes through a
/// virtual one goes through a real one too.
fn traffic(adapter: &str) -> (Option<Count>, String, Option<[u64; 2]>) {
    let mut row = MIB_IF_ROW2::default();
    unsafe {
        let known = if adapter.is_empty() {
            GetBestInterface(u32::from_le_bytes([1, 1, 1, 1]), &mut row.InterfaceIndex) == 0
        } else {
            u128::from_str_radix(&adapter.replace('-', ""), 16).is_ok_and(|id| ConvertInterfaceGuidToLuid(&GUID::from_u128(id), &mut row.InterfaceLuid).is_ok())
        };
        if !known || GetIfEntry2(&mut row).is_err() || row.OperStatus == IfOperStatusNotPresent {
            return Default::default();
        }
    }
    let name = if adapter.is_empty() { String::new() } else { text(&row.Alias) };
    (Some(Count { adapter: row.InterfaceIndex, down: row.InOctets, up: row.OutOctets }), name, link_rates(&row))
}

fn link_rates(row: &MIB_IF_ROW2) -> Option<[u64; 2]> {
    let rates = [row.ReceiveLinkSpeed, row.TransmitLinkSpeed].map(|n| if n == u64::MAX { 0 } else { n });
    (row.OperStatus == IfOperStatusUp && rates != [0, 0]).then_some(rates)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Adapter {
    pub id: String,
    pub name: String,
}
/// The network adapters there are to choose from, by name.
pub fn adapters() -> Vec<Adapter> {
    let mut all = vec![];
    each_interface(|row| {
        let name = text(&row.Alias);
        // Windows marks the names of adapters it hides with a star.
        let real = !matches!(row.Type, IF_TYPE_SOFTWARE_LOOPBACK | IF_TYPE_TUNNEL) && row.OperStatus != IfOperStatusNotPresent;
        if real && !name.is_empty() && !name.contains('*') {
            all.push(Adapter { id: format!("{:?}", row.InterfaceGuid), name });
        }
    });
    all.sort_by_key(|a| a.name.to_lowercase());
    all
}

pub(crate) fn each_interface(mut visit: impl FnMut(&MIB_IF_ROW2)) {
    let mut table = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return;
        }
        for row in std::slice::from_raw_parts((&raw const (*table).Table).cast::<MIB_IF_ROW2>(), (*table).NumEntries as usize) {
            // Filters repeat the adapter underneath.
            if row.InterfaceAndOperStatusFlags._bitfield & 2 == 0 {
                visit(row);
            }
        }
        FreeMibTable(table.cast());
    }
}

/// The part of the time between two readings of (idle time, clock) that was not idle.
fn busy(was: (i64, i64), now: (i64, i64)) -> f32 {
    let (idle, time) = (now.0 - was.0, now.1 - was.1);
    if time <= 0 {
        return 0.0;
    }
    (1.0 - idle as f64 / time as f64).clamp(0.0, 1.0) as f32
}
/// Ask a drive something that needs no rights and does not wake it up.
pub(crate) fn ask<T: Default>(path: &str, code: u32) -> Option<T> {
    ask_with::<(), T>(path, code, None)
}
pub(crate) fn ask_with<Q, T: Default>(path: &str, code: u32, question: Option<&Q>) -> Option<T> {
    unsafe {
        let h = CreateFileW(&HSTRING::from(path), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
        let (mut out, mut n) = (T::default(), 0u32);
        let done =
            DeviceIoControl(h, code, question.map(|q| q as *const Q as _), question.map_or(0, |_| size_of::<Q>() as u32), Some(&mut out as *mut T as _), size_of::<T>() as u32, Some(&mut n), None);
        let _ = CloseHandle(h);
        done.ok().filter(|_| n as usize >= size_of::<T>()).map(|_| out)
    }
}
/// The number of the drive a letter is on. A volume over several drives has none.
pub(crate) fn drive(letter: char) -> Option<u32> {
    let d = ask::<STORAGE_DEVICE_NUMBER>(&format!(r"\\.\{letter}:"), IOCTL_STORAGE_GET_DEVICE_NUMBER)?;
    (d.DeviceType == FILE_DEVICE_DISK.0 && d.DeviceNumber != u32::MAX).then_some(d.DeviceNumber)
}

fn drive_heat(n: u32) -> Option<DriveHeat> {
    let path = HSTRING::from(format!(r"\\.\PhysicalDrive{n}"));
    let query = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceTemperatureProperty, QueryType: PropertyStandardQuery, ..Default::default() };
    let mut data = [0u8; 4096];
    let mut bytes = 0;
    unsafe {
        let h = CreateFileW(&path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
        let done = DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&query as *const _ as _),
            size_of::<STORAGE_PROPERTY_QUERY>() as _,
            Some(data.as_mut_ptr().cast()),
            data.len() as _,
            Some(&mut bytes),
            None,
        );
        let _ = CloseHandle(h);
        done.ok()?;
    }
    parse_heat(data.get(..bytes as usize)?)
}

/// The descriptor ends with a variable-length array. Read only the fields
/// we need, without casting possibly truncated driver output to Rust structs.
fn parse_heat(data: &[u8]) -> Option<DriveHeat> {
    use std::mem::offset_of;
    use STORAGE_TEMPERATURE_DATA_DESCRIPTOR as Header;
    use STORAGE_TEMPERATURE_INFO as Sensor;
    let word = |i: usize| data.get(i..i + 2).map(|b| i16::from_le_bytes([b[0], b[1]]));
    let count = word(offset_of!(Header, InfoCount))? as u16 as usize;
    let start = offset_of!(Header, TemperatureInfo);
    if data.len() < start + count * size_of::<Sensor>() {
        return None;
    }
    let mut sensors = Vec::new();
    for i in 0..count {
        let base = start + i * size_of::<Sensor>();
        let t = word(base + offset_of!(Sensor, Temperature))?;
        if t != STORAGE_TEMPERATURE_VALUE_NOT_REPORTED as i16 {
            sensors.push((word(base + offset_of!(Sensor, Index))? as u16, t));
        }
    }
    let celsius = sensors.iter().find(|s| s.0 == 0).or_else(|| sensors.iter().max_by_key(|s| s.1))?.1;
    let warning = word(offset_of!(Header, WarningTemperature)).filter(|t| *t > 0);
    let critical = word(offset_of!(Header, CriticalTemperature)).filter(|t| *t > 0);
    Some(DriveHeat { celsius, warning, critical, sensors })
}

fn drive_times(n: u32) -> Option<(i64, i64)> {
    ask::<DISK_PERFORMANCE>(&format!(r"\\.\PhysicalDrive{n}"), IOCTL_DISK_PERFORMANCE).map(|p| (p.IdleTime, p.QueryTime))
}

/// One PDH query per drive list, not per sample. Logical counters avoid
/// double-counting a physical disk with several drive letters.
struct DiskRates {
    query: PDH_HQUERY,
    drives: Vec<(char, bool, Option<[PDH_HCOUNTER; 2]>)>,
    primed: bool,
}

impl Drop for DiskRates {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

impl DiskRates {
    fn new(disks: &[Disk]) -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
            return None;
        }
        let counter = |letter, direction| {
            let path = HSTRING::from(format!(r"\LogicalDisk({letter}:)\Disk {direction} Bytes/sec"));
            let mut handle = PDH_HCOUNTER::default();
            (unsafe { PdhAddEnglishCounterW(query, &path, 0, &mut handle) } == 0).then_some(handle)
        };
        let drives = disks
            .iter()
            .map(|d| {
                let pair = counter(d.letter, "Read").zip(counter(d.letter, "Write")).map(|(r, w)| [r, w]);
                (d.letter, d.network, pair)
            })
            .collect();
        Some(Self { query, drives, primed: false })
    }

    fn matches(&self, disks: &[Disk]) -> bool {
        self.drives.iter().map(|d| (d.0, d.1)).eq(disks.iter().map(|d| (d.letter, d.network)))
    }

    fn collect(&mut self, disks: &mut [Disk]) {
        let ok = unsafe { PdhCollectQueryData(self.query) } == 0;
        let ready = std::mem::replace(&mut self.primed, ok) && ok;
        for (d, (_, _, pair)) in disks.iter_mut().zip(&self.drives) {
            d.io = pair.filter(|_| ready).and_then(|[read, write]| Some([rate(read)?, rate(write)?]));
        }
    }
}

fn rate(counter: PDH_HCOUNTER) -> Option<f64> {
    let mut value = PDH_FMT_COUNTERVALUE::default();
    if unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut value) } != 0 || !matches!(value.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) {
        return None;
    }
    let bytes = unsafe { value.Anonymous.doubleValue };
    (bytes.is_finite() && bytes >= 0.).then_some(bytes)
}

/// A disconnected share can take seconds to answer. Never wait for it in the
/// sampler, nor start another request for that drive while one is pending.
#[derive(Default)]
struct RemoteSpace {
    pending: Option<Receiver<Option<(u64, u64)>>>,
    checked: Option<Instant>,
    value: Option<(u64, u64)>,
}

impl RemoteSpace {
    fn poll(&mut self, now: Instant, read: impl FnOnce() -> Option<(u64, u64)> + Send + 'static) -> Option<(u64, u64)> {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    if self.checked.is_some_and(|t| now.saturating_duration_since(t) >= Duration::from_secs(60)) {
                        self.value = None;
                    }
                    return self.value;
                }
                result => self.value = result.ok().flatten(),
            }
            self.pending = None;
            self.checked = Some(now);
        }
        if self.checked.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(30)) {
            let (tx, rx) = channel();
            crate::util::thread("mapped disk space", move || {
                let _ = tx.send(read());
            });
            self.pending = Some(rx);
        }
        self.value
    }
}

pub(crate) const FIXED: u32 = 3;
const REMOTE: u32 = 4;

fn drive_type(letter: char) -> u32 {
    let kind = unsafe { GetDriveTypeW(&HSTRING::from(format!("{letter}:\\"))) };
    if kind == FIXED {
        // WebDAV can present itself as a fixed disk. Treat it like any other
        // mapped share before asking for space, walking files or opening it.
        let mut target = [0; 1024];
        let n = unsafe { QueryDosDeviceW(&HSTRING::from(format!("{letter}:")), Some(&mut target)) };
        if n > 0 && redirected(&text(&target)) {
            return REMOTE;
        }
    }
    kind
}

fn redirected(path: &str) -> bool {
    [r"\Device\WebDavRedirector", r"\Device\Mup", r"\Device\LanmanRedirector", r"\??\UNC"]
        .iter()
        .any(|prefix| path.get(..prefix.len()).is_some_and(|s| s.eq_ignore_ascii_case(prefix)) && matches!(path.as_bytes().get(prefix.len()), None | Some(b'\\')))
}

pub fn fixed_drive(letter: char) -> bool {
    drive_type(letter) == FIXED
}

fn drive_types() -> impl Iterator<Item = (char, u32)> {
    let mask = unsafe { GetLogicalDrives() };
    let letters = (0..26u32).filter(move |i| mask & (1 << i) != 0).map(|i| (b'A' + i as u8) as char);
    letters.map(|l| (l, drive_type(l)))
}
/// File search must not start traversing mapped shares.
pub(crate) fn fixed() -> Vec<char> {
    drive_types().filter_map(|(l, kind)| (kind == FIXED).then_some(l)).collect()
}
/// All logical letters and their raw Windows drive types. Eject detection needs
/// the raw removable/fixed classification before it checks the bus.
pub(crate) fn letters() -> Vec<(char, u32)> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u32)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (b'A' + i as u8) as char)
        .map(|l| (l, unsafe { GetDriveTypeW(&HSTRING::from(format!("{l}:\\"))) }))
        .collect()
}
fn space(letter: char) -> Option<(u64, u64)> {
    let root = HSTRING::from(format!("{letter}:\\"));
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None) }.ok()?;
    (total > 0).then_some((free, total))
}
pub fn disks() -> Vec<Disk> {
    let mut list = Vec::new();
    for (letter, kind) in drive_types() {
        if kind == REMOTE {
            list.push(Disk { letter, network: true, ..Default::default() });
        } else if kind == FIXED {
            let Some((free, total)) = space(letter) else { continue };
            let mut b = [0u16; 64];
            let root = HSTRING::from(format!("{letter}:\\"));
            let _ = unsafe { GetVolumeInformationW(&root, Some(&mut b), None, None, None, None) };
            list.push(Disk { letter, label: text(&b), free, total, ..Default::default() });
        }
    }
    // A mapped A: must not replace the default local drive.
    list.sort_by_key(|d| d.network);
    list
}
pub(crate) fn disk(letter: char) -> Option<Disk> {
    let root = HSTRING::from(format!("{letter}:\\"));
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None).ok()?; }
    let mut b = [0u16; 64];
    let _ = unsafe { GetVolumeInformationW(&root, Some(&mut b), None, None, None, None) };
    (total > 0).then(|| Disk { letter, label: text(&b), free, total, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redirected_volumes_are_not_local_even_when_advertised_as_fixed() {
        for path in [r"\Device\WebDavRedirector\;Z:0000\server", r"\DEVICE\MUP\server\share", r"\Device\LanmanRedirector\;Y:", r"\??\UNC\server\dir"] {
            assert!(redirected(path));
        }
        for path in [r"\Device\HarddiskVolume1", r"\??\D:\projects", r"\Device\Mupper", ""] {
            assert!(!redirected(path));
        }
    }
    #[test]
    fn storage_descriptor_requires_complete_readings_and_prefers_the_composite() {
        let mut data = [0u8; 24 + 3 * 16];
        data[8] = 85;
        data[10] = 70;
        data[12] = 3;
        data[24] = 1;
        data[26] = 63;
        data[42] = 51;
        data[56] = 2;
        data[59] = 128;
        let heat = parse_heat(&data).unwrap();
        assert_eq!((heat.celsius, heat.warning, heat.critical), (51, Some(70), Some(85)));
        assert_eq!(heat.sensors, [(1, 63), (0, 51)]);
        for len in 0..data.len() {
            assert!(parse_heat(&data[..len]).is_none());
        }
        data[42..44].copy_from_slice(&i16::MIN.to_le_bytes());
        assert_eq!(parse_heat(&data).unwrap().celsius, 63);
        data[26..28].copy_from_slice(&i16::MIN.to_le_bytes());
        assert!(parse_heat(&data).is_none());
    }

    #[test]
    fn temperatures_sample_a_physical_drive_once_and_expire_even_failed_reads() {
        let mut s = Sampler::default();
        let mut list = [0, 0, 1, 2].map(|n| Disk { physical: Some(n), network: n == 2, ..Default::default() });
        let calls = std::cell::Cell::new(0);
        let read = |n| {
            calls.set(calls.get() + 1);
            (n == 0).then(|| DriveHeat { celsius: 41, warning: None, critical: None, sensors: vec![(0, 41)] })
        };
        let now = Instant::now();
        for (elapsed, expected) in [(0, 2), (9, 2), (10, 4)] {
            s.temperatures(&mut list, now + Duration::from_secs(elapsed), read);
            assert_eq!(calls.get(), expected);
            assert!(Arc::ptr_eq(list[0].heat.as_ref().unwrap(), list[1].heat.as_ref().unwrap()));
            assert!(list[2].heat.is_none() && list[3].heat.is_none());
        }
        s.rest();
        assert!(s.temperatures.is_empty());
    }
    #[test]
    #[ignore = "requires local Windows logical disk performance counters"]
    fn logical_disk_rates_need_two_samples_and_reset_when_the_meter_closes() {
        let mut disks = [Disk { letter: 'C', ..Default::default() }];
        let mut rates = DiskRates::new(&disks).unwrap();
        rates.collect(&mut disks);
        assert_eq!(disks[0].io, None);
        std::thread::sleep(Duration::from_millis(1100));
        rates.collect(&mut disks);
        assert!(disks[0].io.unwrap().into_iter().all(|n| n.is_finite() && n >= 0.));
        disks[0].network = true;
        assert!(!rates.matches(&disks));
        let mut s = Sampler { rates: Some(rates), ..Default::default() };
        s.rest();
        assert!(s.rates.is_none());
    }
    #[test]
    fn a_slow_share_does_not_block_or_start_another_read() {
        let now = Instant::now();
        let (tx, rx) = channel();
        let mut cache = RemoteSpace { pending: Some(rx), ..Default::default() };
        assert_eq!(cache.poll(now, || unreachable!()), None);
        assert_eq!(cache.poll(now + Duration::from_secs(60), || unreachable!()), None);
        tx.send(Some((5, 10))).unwrap();
        assert_eq!(cache.poll(now, || unreachable!()), Some((5, 10)));
        assert_eq!(cache.poll(now + Duration::from_secs(29), || unreachable!()), Some((5, 10)));
        let (tx, rx) = channel();
        cache.pending = Some(rx);
        assert_eq!(cache.poll(now + Duration::from_secs(60), || unreachable!()), None);
        tx.send(None).unwrap();
        assert_eq!(cache.poll(now, || unreachable!()), None);
    }
    #[test]
    fn mydock_requires_a_known_main_image_and_product() {
        assert!(mydock_image("DOCK_64.exe", r"C:\Steam\steamapps\common\MyDockFinder\Dock_64.exe", |_| unreachable!()));
        assert!(mydock_image("MyDock.exe", r"C:\Tools\mydock.exe", |_| "MyDock Finder".into()));
        assert!(!mydock_image("dock.exe", r"C:\Tools\OtherDock\dock.exe", |_| "Dock".into()));
        assert!(!mydock_image("dock.exe", r"C:\MyDockFinderBackup\dock.exe", |_| "Dock".into()));
        assert!(!mydock_image("dock.exe", r"C:\MyDockFinder\helper.exe", |_| unreachable!()));
        assert!(!mydock_image("helper.exe", r"C:\MyDockFinder\helper.exe", |_| unreachable!()));
    }
    #[test]
    fn activity_is_the_time_not_idle() {
        assert_eq!(busy((0, 0), (75, 100)), 0.25);
        assert_eq!(busy((50, 100), (50, 200)), 1.0);
        // The two clocks are not read at the very same moment.
        assert_eq!(busy((0, 0), (101, 100)), 0.0);
        assert_eq!(busy((10, 100), (10, 100)), 0.0);
        // After a drive was taken out and another has its number.
        assert_eq!(busy((500, 900), (1, 2)), 0.0);
    }
    #[test]
    fn negotiated_rates_exclude_disconnected_and_unknown_links() {
        let mut row = MIB_IF_ROW2 { ReceiveLinkSpeed: 2_500_000_000, TransmitLinkSpeed: 100_000_000, ..Default::default() };
        assert_eq!(link_rates(&row), None);
        row.OperStatus = IfOperStatusUp;
        assert_eq!(link_rates(&row), Some([2_500_000_000, 100_000_000]));
        row.ReceiveLinkSpeed = u64::MAX;
        assert_eq!(link_rates(&row), Some([0, 100_000_000]));
        row.TransmitLinkSpeed = 0;
        assert_eq!(link_rates(&row), None);
    }
    #[test]
    fn every_adapter_to_choose_can_be_measured() {
        for a in adapters() {
            let (count, name, _) = traffic(&a.id);
            assert!(count.is_some() && name == a.name, "{}", a.id);
        }
        for gone in ["no adapter", "00000000-0000-0000-0000-000000000001"] {
            assert_eq!(traffic(gone), (None, String::new(), None), "never another one instead");
        }
    }
    #[test]
    fn performance_is_requested_only_for_open_panels_and_reports_bytes() {
        let mut sampler = Sampler::default();
        let info = sampler.sample(&Ask { performance: true, ..Default::default() }).performance.unwrap();
        assert!(info.processes > 0 && info.threads > 0 && info.handles > 0);
        assert!(info.committed > 0 && info.limit >= info.committed && info.limit >= 1 << 28);
        assert!(sampler.sample(&Ask::default()).performance.is_none());
    }
    #[test]
    fn process_times_can_advance_before_the_system_clock() {
        let mut s = Sampler::default();
        let entry = |pid, used| Entry { id: Instance { pid, started: 1 }, parent: 0, name: String::new(), memory: 0, used };
        s.process_total = 1000;
        for pid in 0..3 {
            s.per_process.insert(entry(pid, 0).id, (100, "app".into()));
        }
        let read = |s: &mut Sampler, total, idle, a, b| {
            let samples = s.process_samples(vec![entry(0, idle), entry(1, a), entry(2, b)], total);
            assert_eq!(samples.len(), 2);
            [samples[0].cpu, samples[1].cpu]
        };
        assert_eq!(read(&mut s, 1000, 100, 100, 100), [0., 0.]);
        assert_eq!(read(&mut s, 1000, 125, 125, 150), [0.25, 0.5]);
        assert_eq!(read(&mut s, 1020, 150, 175, 175), [0.5, 0.25]);
        assert_eq!(read(&mut s, 1220, 175, 225, 200), [0.25, 0.125]);
    }
    #[test]
    fn this_process_is_found_with_what_it_uses() {
        let mut s = Sampler::default();
        assert!(s.top(1, By::Cpu, &HashSet::new()).is_empty());
        assert_eq!(s.top(1, By::Cpu, &HashSet::new()).len(), 1);
        let me = std::process::id();
        let all = s.top(usize::MAX, By::Memory, &[me].into());
        let own = all.iter().find(|p| p.all.iter().any(|i| i.pid == me)).unwrap();
        assert!(current_owner(own, me));
        let mut stale = own.clone();
        stale.all.iter_mut().find(|i| i.pid == me).unwrap().started += 1;
        assert!(!current_owner(&stale, me));
        assert!(!current_owner(&Process { exe: "different.exe".into(), ..own.clone() }, me));
        assert!(own.window && own.memory > 100_000 && own.exe.starts_with(&std::env::current_exe().unwrap().to_string_lossy()[..3]), "{own:?}");
        assert!(all.iter().map(|p| p.cpu).sum::<f32>() < 1.5);
        s.clear_top();
        assert!(s.per_process.is_empty() && s.answer.is_empty() && s.process_total == 0 && s.top_at.is_none());
    }
    #[test]
    fn only_the_very_same_process_is_ended() {
        use std::os::windows::io::AsRawHandle;
        let mut child = std::process::Command::new(crate::util::system("ping.exe")).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let (mut a, mut b, mut c, mut d) = Default::default();
        unsafe { GetProcessTimes(HANDLE(child.as_raw_handle()), &mut a, &mut b, &mut c, &mut d) }.unwrap();
        let i = Instance { pid: child.id(), started: ft(a) };
        let owner = TaskTarget { hwnd: 1, instance: i };
        assert!(!owner.end_if_current(2, i.pid, "ping.exe"));
        assert!(!owner.end_if_current(1, std::process::id(), "ping.exe"));
        assert!(TaskTarget::identify(0, i.pid, "ping.exe").is_none());
        assert!(end_one(&Instance { started: i.started + 1, ..i }), "one that is gone counts as ended");
        assert!(child.try_wait().unwrap().is_none(), "but nobody else is");
        assert!(end_one(&i));
        assert!(!child.wait().unwrap().success());
        let me = Process { exe: std::env::current_exe().unwrap().to_string_lossy().into(), window: true, all: vec![i], ..Default::default() };
        assert!(!may_end(&me) && !end(&me));
    }
    #[test]
    #[ignore = "measures this computer"]
    fn what_a_list_costs() {
        let mut s = Sampler::default();
        for _ in 0..5 {
            let t = Instant::now();
            let v = s.top(8, By::Memory, &HashSet::new());
            println!("{:?} for {} processes: {:?}", t.elapsed(), s.per_process.len(), v.iter().map(|p| (p.memory >> 20, p.all.len())).collect::<Vec<_>>());
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    #[test]
    #[ignore = "measures this computer"]
    fn utility_goes_with_the_time() {
        let mut s = Sampler { utility: Utility::new(), ..Default::default() };
        for _ in 0..6 {
            let was = s.cpu;
            let t = Instant::now();
            let v = s.sample(&Ask::default()).cpu;
            println!("{v} of {}, {:?}", 1.0 - (s.cpu.0 - was.0) as f32 / (s.cpu.1 - was.1) as f32, t.elapsed());
            std::thread::sleep(Duration::from_millis(700));
        }
    }
    #[test]
    fn sample_skips_disks_and_clears_drive_history_when_unused() {
        let mut s = Sampler::default();
        s.drives.insert(0, (10, 20));
        let out = s.sample(&Ask::default());
        assert!(out.disks.is_empty());
        assert!(s.drives.is_empty());
    }
}
