//! Connection, Wi-Fi networks, Bluetooth.
use crate::vpn::{self, Vpn};
use crate::{headset, hotspot, Post};
pub use smooth_core::bluetooth::Bluetooth;
use smooth_core::bluetooth::{devices, kind, Level, Paired};
use smooth_core::hush::{out, Hush};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Devices::Radios::*;
use windows::Foundation::TypedEventHandler;
use windows::Networking::Connectivity::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::{
    CancelMibChangeNotify2, GetBestInterface, GetIfEntry2, NotifyRouteChange2, IF_TYPE_IEEE80211, MIB_IF_ROW2, MIB_IPFORWARD_ROW2, MIB_NOTIFICATION_TYPE,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::Networking::WinSock::AF_INET;
use windows::Win32::System::Registry::{RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Wifi {
    pub ssid: String,
    /// 0–100.
    pub signal: u32,
    pub secure: bool,
    pub known: bool,
    pub connected: bool,
    /// What Windows calls it; not always the name of the network.
    pub profile: String,
}
/// What a Bluetooth device was asked to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Asked {
    pub device: u128,
    pub connect: bool,
    /// It has not done it.
    pub failed: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessIssue {
    LocalOnly,
    /// Windows detected limited access. A portal is possible, not certain.
    Constrained,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Net {
    pub online: bool,
    pub issue: Option<AccessIssue>,
    /// Name of the connection; the network's name on Wi-Fi.
    pub name: String,
    pub wireless: bool,
    /// 0–4.
    pub bars: u8,
    /// `None`: this computer has no such radio.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    /// Whether everything that sends is off. `None`: nothing here does.
    pub airplane: Option<bool>,
    /// Airplane mode, chosen in Windows or here. Wi-Fi and Bluetooth can still be switched on in that of Windows.
    pub flight: bool,
    /// Whether the connection is shared, as far as that is watched.
    pub hotspot: Option<bool>,
    /// Also only those that are watched.
    pub vpns: Vec<Vpn>,
    pub vpn_unavailable: bool,
    /// The one that is being connected, or let go.
    pub dialing: Option<(String, bool)>,
    pub networks: Vec<Wifi>,
    pub scanning: bool,
    /// Windows wants the location permission before it lists networks.
    pub blocked: bool,
    /// The network that is being joined right now.
    pub joining: Option<String>,
    /// The network that could not be joined last time.
    pub failed: Option<String>,
    pub devices: Vec<Bluetooth>,
    /// Last manual refresh completed, even when exactly the same devices were found.
    pub device_refresh: u32,
    /// What they have not done yet, or not at all.
    pub asked: Vec<Asked>,
    /// How many times something was switched on or off here. What was read before the last of them is out of date.
    pub switched: u32,
}
impl Net {
    fn connectivity(&mut self, level: Option<NetworkConnectivityLevel>) {
        self.online = level == Some(NetworkConnectivityLevel::InternetAccess);
        self.issue = match level {
            Some(NetworkConnectivityLevel::ConstrainedInternetAccess) => Some(AccessIssue::Constrained),
            Some(NetworkConnectivityLevel::LocalAccess) => Some(AccessIssue::LocalOnly),
            _ => None,
        };
    }
    /// The default route may be Ethernet or a VPN. Never offer a login
    /// for a stale scan result or a different wireless profile.
    pub fn wifi_issue(&self, w: &Wifi) -> Option<AccessIssue> {
        let profile = if w.profile.is_empty() { &w.ssid } else { &w.profile };
        self.issue.filter(|_| self.wireless && w.connected && !self.name.is_empty() && self.name == *profile)
    }
    /// Leave the switches as they are shown, because this was read before one of them was used.
    pub fn keep_switches(&mut self, shown: &Net) {
        (self.wifi, self.bluetooth) = (shown.wifi, shown.bluetooth);
        (self.airplane, self.hotspot) = (shown.airplane, shown.hotspot);
    }
    pub fn asked(&self, d: &Bluetooth) -> Option<Asked> {
        self.asked.iter().find(|a| a.device == d.container).copied()
    }
    fn listed(&mut self, devices: Vec<Bluetooth>) {
        // Done, or it has come or gone by itself since.
        self.asked.retain(|a| !devices.iter().any(|d| d.container == a.device && d.connected == a.connect));
        self.devices = devices;
    }
    fn ask(&mut self, device: u128, connect: bool) {
        self.asked.retain(|a| a.device != device);
        self.asked.push(Asked { device, connect, failed: false });
    }
    /// It has not done it in time. A late answer to an earlier question changes nothing.
    fn in_vain(&mut self, device: u128, connect: bool) {
        for a in self.asked.iter_mut().filter(|a| a.device == device && a.connect == connect) {
            a.failed = true;
        }
    }
    fn join(&mut self, ssid: &str) {
        (self.joining, self.failed) = (Some(ssid.into()), None);
    }
    /// How joining went. A late answer about another network says nothing about the one that is being joined now.
    fn joined(&mut self, ssid: &str, ok: bool) {
        if self.joining.as_deref() == Some(ssid) {
            self.joining = None;
            self.failed = (!ok).then(|| ssid.into());
        }
    }
    /// That it could not be joined was about the password that is gone now.
    fn forgotten(&mut self, ssid: &str) {
        self.failed.take_if(|f| f == ssid);
    }
}

/// While Windows joins a network, and for some seconds after that, it lists little more than that one, even when a scan
/// has just ended. So a network only goes when it has been missing in a few scans, one every ten seconds.
const KEEP: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Seen(HashMap<String, (Instant, Entry)>);
impl Seen {
    /// What to show now that Windows has listed these.
    fn update(&mut self, list: Vec<Entry>, now: Instant) -> Vec<Wifi> {
        self.0.values_mut().for_each(|(_, e)| e.wifi.connected = false);
        self.0.extend(list.into_iter().map(|e| (e.wifi.ssid.clone(), (now, e))));
        self.0.retain(|_, (at, _)| now.duration_since(*at) < KEEP);
        let mut out: Vec<Wifi> = self.0.values().map(|(_, e)| e.wifi.clone()).collect();
        // The one in use first, then those that are saved, then the strongest.
        out.sort_by(|a, b| (!a.connected, !a.known, b.signal, &a.ssid).cmp(&(!b.connected, !b.known, a.signal, &b.ssid)));
        out
    }
    /// It may be missing from the next list, and then stays as it is here.
    fn forgotten(&mut self, ssid: &str) {
        if let Some((_, e)) = self.0.get_mut(ssid) {
            e.wifi.known = false;
        }
    }
}
/// What is read only while somebody looks at it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Watch {
    pub hotspot: bool,
    pub vpn: bool,
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    RouteChanged,
    /// Look around for Wi-Fi networks.
    Scan,
    Scanned(Instant),
    /// List paired Bluetooth devices.
    Devices,
    RefreshDevices(u32),
    /// Say when one of them connects or leaves.
    WatchDevices(bool),
    WifiPower(bool),
    BluetoothPower(bool),
    /// Switch off everything that sends, or bring back what was on.
    Airplane(bool),
    Hotspot(bool),
    /// Connect a VPN, or let it go.
    Vpn(String, bool),
    /// Whether that worked.
    Dialed(String, bool),
    Watch(Watch),
    /// Connect a paired device, or let it go.
    Ask(u128, bool),
    /// See whether it has done so; so many looks are left.
    Asked(u128, bool, u8),
    Connect(String, Option<String>),
    /// Connect by the exact saved profile name, which need not be an SSID.
    ConnectProfile(String),
    /// See whether joining this network has worked; so many looks are left, whether to forget on failure, and which attempt it was.
    Check(String, u8, bool, u32),
    /// Only disconnect the network that was on the selected row.
    Disconnect(String, String),
    /// Drop what Windows has saved about this network, and leave it.
    Forget(String, String),
}

fn radios() -> Vec<Radio> {
    Radio::GetRadiosAsync().and_then(|a| a.join()).map_or(vec![], |all| all.into_iter().collect())
}
fn sends(r: &Radio) -> bool {
    r.State().is_ok_and(|s| s == RadioState::On)
}
fn power(on: bool, which: impl Fn(&Radio) -> bool) {
    let _ = Radio::RequestAccessAsync().and_then(|a| a.join());
    for r in radios().iter().filter(|r| which(r)) {
        let _ = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|a| a.join());
    }
}
fn is(r: &Radio, kind: RadioKind) -> bool {
    r.Kind().is_ok_and(|k| k == kind)
}
/// Each with whether it is off.
fn resting(all: &[Radio]) -> Vec<(String, bool)> {
    all.iter().map(|r| (r.Name().unwrap_or_default().to_string(), !sends(r))).collect()
}

/// Where Windows keeps the airplane mode. There is no function that tells it.
const AIRPLANE: &str = r"SYSTEM\CurrentControlSet\Control\RadioManagement\SystemRadioState";
/// The radios tell of their own changes, but this one is written later, or alone when they were off already.
fn watch_airplane(tx: Sender<Cmd>) {
    crate::util::thread("airplane", move || unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(AIRPLANE), None, KEY_NOTIFY, &mut k).is_err() {
            return;
        }
        while RegNotifyChangeKeyValue(k, false, REG_NOTIFY_CHANGE_LAST_SET, None, false).is_ok() && tx.send(Cmd::Refresh).is_ok() {}
        let _ = RegCloseKey(k);
    });
}

struct RouteSignal {
    tx: Sender<Cmd>,
    queued: AtomicBool,
}

// A VPN can replace the default route with two /1 routes without an
// Internet connectivity change. Don't query the radios for each edit.
unsafe extern "system" fn route_changed(context: *const std::ffi::c_void, row: *const MIB_IPFORWARD_ROW2, _: MIB_NOTIFICATION_TYPE) {
    if row.is_null() || unsafe { (*row).DestinationPrefix.PrefixLength } > 1 {
        return;
    }
    let signal = unsafe { &*context.cast::<RouteSignal>() };
    if !signal.queued.swap(true, Ordering::Relaxed) {
        let _ = signal.tx.send(Cmd::RouteChanged);
    }
}

struct Routes {
    handle: HANDLE,
    signal: Arc<RouteSignal>,
}
impl Routes {
    fn watch(tx: Sender<Cmd>) -> Option<Self> {
        let signal = Arc::new(RouteSignal { tx, queued: AtomicBool::new(false) });
        let mut handle = HANDLE::default();
        if unsafe { NotifyRouteChange2(AF_INET, Some(route_changed), Arc::as_ptr(&signal).cast(), false, &mut handle) }.is_err() {
            return None;
        }
        Some(Self { handle, signal })
    }
}
impl Drop for Routes {
    fn drop(&mut self) {
        // Cancellation waits for callbacks. If it fails, Windows may still
        // reference the signal, so retain it until process exit.
        if unsafe { CancelMibChangeNotify2(self.handle) }.is_err() {
            std::mem::forget(self.signal.clone());
        }
    }
}

fn route() -> Option<MIB_IF_ROW2> {
    let mut row = MIB_IF_ROW2::default();
    unsafe {
        // Same local routing-table lookup as the traffic meter; no packet is sent.
        if GetBestInterface(u32::from_le_bytes([1, 1, 1, 1]), &mut row.InterfaceIndex) != 0 || GetIfEntry2(&mut row).is_err() {
            return None;
        }
    }
    (row.OperStatus == IfOperStatusUp).then_some(row)
}

fn status(n: &mut Net) {
    let profile = NetworkInformation::GetInternetConnectionProfile().ok();
    n.connectivity(profile.as_ref().and_then(|p| p.GetNetworkConnectivityLevel().ok()));
    let Some(mut p) = profile else {
        (n.name, n.wireless, n.bars) = (String::new(), false, 0);
        return;
    };
    // Keep Windows' assessment of Internet access and captive portals.
    // Only replace a stale online profile when the route identifies a different adapter.
    if let Some(row) = n.online.then(route).flatten() {
        let adapter = |p: &ConnectionProfile| p.NetworkAdapter().ok()?.NetworkAdapterId().ok();
        if adapter(&p).is_some_and(|id| id != row.InterfaceGuid) {
            let active = NetworkInformation::GetConnectionProfiles().ok().and_then(|all| {
                all.into_iter().find(|candidate| adapter(candidate) == Some(row.InterfaceGuid) && candidate.GetNetworkConnectivityLevel().is_ok_and(|l| l != NetworkConnectivityLevel::None))
            });
            if let Some(active) = active {
                p = active;
            } else {
                // Some virtual adapters never supply a WinRT profile.
                let alias = crate::util::text(&row.Alias);
                if !alias.is_empty() {
                    (n.name, n.wireless, n.bars) = (alias, row.Type == IF_TYPE_IEEE80211, 0);
                    return;
                }
            }
        }
    }
    n.wireless = p.IsWlanConnectionProfile().unwrap_or(false);
    n.name = p.ProfileName().map(|s| s.to_string()).unwrap_or_default();
    n.bars = p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(4).min(4);
}

struct Entry {
    wifi: Wifi,
    auth: DOT11_AUTH_ALGORITHM,
    cipher: DOT11_CIPHER_ALGORITHM,
}
impl Entry {
    /// Windows can list several profiles for one SSID. A stronger neighbour
    /// must not supply the profile for actions on the active connection.
    fn merge(&mut self, next: Entry) {
        if next.wifi.connected {
            *self = next;
        } else if !self.wifi.connected {
            let w = &mut self.wifi;
            if (!w.secure && next.wifi.secure) || (w.secure == next.wifi.secure && next.wifi.signal > w.signal) {
                self.auth = next.auth;
                self.cipher = next.cipher;
            }
            w.signal = w.signal.max(next.wifi.signal);
            w.known |= next.wifi.known;
            w.secure |= next.wifi.secure;
            if w.profile.is_empty() {
                w.profile = next.wifi.profile;
            }
        }
    }
}
fn still_connected(rows: &[Wifi], ssid: &str, profile: &str) -> bool {
    rows.iter().any(|w| w.connected && w.ssid == ssid && w.profile == profile)
}
fn profile_rows(names: impl IntoIterator<Item = String>, current: Option<&str>) -> Vec<Wifi> {
    let mut rows = Vec::new();
    for profile in names {
        if profile.is_empty() {
            continue;
        }
        let connected = current == Some(&profile);
        rows.push(Wifi { ssid: profile.clone(), profile, known: true, connected, ..Default::default() });
    }
    rows.sort_by_key(|w| !w.connected);
    rows
}

struct Wlan {
    handle: HANDLE,
    interface: GUID,
}
impl Wlan {
    fn open() -> Option<Wlan> {
        unsafe {
            let (mut v, mut h) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut v, &mut h) != 0 {
                return None;
            }
            let mut l = std::ptr::null_mut();
            let mut w = Wlan { handle: h, interface: GUID::zeroed() };
            if WlanEnumInterfaces(h, None, &mut l) != 0 || l.is_null() {
                return None;
            }
            let ifaces = std::slice::from_raw_parts((*l).InterfaceInfo.as_ptr(), (*l).dwNumberOfItems as usize);
            let picked = ifaces
                .iter()
                .find(|i| i.isState == wlan_interface_state_connected)
                .or_else(|| ifaces.iter().find(|i| i.isState != wlan_interface_state_not_ready))
                .or_else(|| ifaces.first())
                .map(|i| i.InterfaceGuid);
            WlanFreeMemory(l as _);
            picked.map(|interface| {
                w.interface = interface;
                w
            })
        }
    }
    fn entries(&self) -> std::result::Result<Vec<Entry>, u32> {
        unsafe {
            let mut l = std::ptr::null_mut();
            let r = WlanGetAvailableNetworkList(self.handle, &self.interface, 0, None, &mut l);
            if r != 0 || l.is_null() {
                return Err(r);
            }
            let mut out: Vec<Entry> = vec![];
            for n in std::slice::from_raw_parts((*l).Network.as_ptr(), (*l).dwNumberOfItems as usize) {
                let s = &n.dot11Ssid;
                let ssid = String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).into_owned();
                if ssid.is_empty() {
                    continue;
                }
                let w = Wifi {
                    ssid,
                    signal: n.wlanSignalQuality,
                    secure: n.bSecurityEnabled.as_bool(),
                    known: n.dwFlags & 2 != 0,
                    connected: n.dwFlags & 1 != 0,
                    profile: crate::util::text(&n.strProfileName),
                };
                let entry = Entry { wifi: w, auth: n.dot11DefaultAuthAlgorithm, cipher: n.dot11DefaultCipherAlgorithm };
                match out.iter_mut().find(|o| o.wifi.ssid == entry.wifi.ssid) {
                    Some(o) => o.merge(entry),
                    None => out.push(entry),
                }
            }
            WlanFreeMemory(l as _);
            Ok(out)
        }
    }
    // The default Internet connection might be a VPN or Ethernet. Only a
    // connected profile on this particular adapter can be disconnected here.
    fn current_profile(&self) -> Option<String> {
        NetworkInformation::GetConnectionProfiles().ok()?.into_iter().find_map(|profile| {
            if !profile.IsWlanConnectionProfile().ok()?
                || profile.GetNetworkConnectivityLevel().ok()? == NetworkConnectivityLevel::None
                || profile.NetworkAdapter().ok()?.NetworkAdapterId().ok()? != self.interface
            {
                return None;
            }
            Some(profile.ProfileName().ok()?.to_string())
        })
    }
    // Profile names only. No XML, passwords, scan results or signal estimates.
    fn saved(&self) -> Vec<Wifi> {
        let current = self.current_profile();
        unsafe {
            let mut list = std::ptr::null_mut();
            if WlanGetProfileList(self.handle, &self.interface, None, &mut list) != 0 || list.is_null() {
                return vec![];
            }
            let profiles = std::slice::from_raw_parts((*list).ProfileInfo.as_ptr(), (*list).dwNumberOfItems as usize);
            let rows = profile_rows(profiles.iter().map(|p| crate::util::text(&p.strProfileName)), current.as_deref());
            WlanFreeMemory(list.cast());
            rows
        }
    }
    // Never act on an entry retained for display after it vanished from Windows.
    fn action_rows(&self) -> Vec<Wifi> {
        match self.entries() {
            Ok(list) => list.into_iter().map(|e| e.wifi).collect(),
            Err(e) if e == ERROR_ACCESS_DENIED.0 => self.saved(),
            Err(_) => vec![],
        }
    }
    fn read(&self, net: &mut Net, seen: &mut Seen) {
        match self.entries() {
            Ok(l) => (net.networks, net.blocked) = (seen.update(l, Instant::now()), false),
            Err(e) if e == ERROR_ACCESS_DENIED.0 => {
                seen.0.clear();
                net.blocked = true;
                net.networks = self.saved();
            }
            Err(_) => {}
        }
    }
    /// `Some(forget_on_fail)` when a connection attempt started.
    fn connect(&self, ssid: &str, password: Option<&str>, seen: &Seen) -> Option<bool> {
        let entries = self.entries().unwrap_or_default();
        // Not in the list any more, but maybe only for a moment.
        let e = entries.iter().find(|e| e.wifi.ssid == ssid).or_else(|| seen.0.get(ssid).map(|(_, e)| e))?;
        let save = |xml: String, replace: bool| unsafe {
            let mut why = 0;
            WlanSetProfile(self.handle, &self.interface, 0, &HSTRING::from(xml), None, replace, None, &mut why) == 0
        };
        let (name, forget_on_fail) = match password {
            Some(p) => {
                let xml = profile_for(ssid, p, e.auth, e.cipher)?;
                if !save(xml, true) {
                    return None;
                }
                (ssid, !e.wifi.known)
            }
            None if e.wifi.known => (e.wifi.profile.as_str(), false),
            None if !e.wifi.secure => {
                let xml = profile_for(ssid, "", e.auth, e.cipher)?;
                if !save(xml, false) {
                    return None;
                }
                (ssid, false)
            }
            None => return None,
        };
        if !self.join_profile(name) {
            if forget_on_fail {
                self.forget(ssid);
            }
            return None;
        }
        Some(forget_on_fail)
    }
    fn join_profile(&self, name: &str) -> bool {
        let name = HSTRING::from(name);
        let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        unsafe { WlanConnect(self.handle, &self.interface, &c, None) == 0 }
    }
    /// `true` when it is gone.
    fn forget(&self, profile: &str) -> bool {
        unsafe { WlanDeleteProfile(self.handle, &self.interface, &HSTRING::from(profile), None) == 0 }
    }
}
impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.handle, None);
        }
    }
}

// WlanScan returns before Windows has a new list. Keep the handle until the
// answer, without holding up requests to join a network or switch Wi-Fi off.
struct Scan {
    // Dropped first: WlanCloseHandle waits for callbacks using `notice`.
    wlan: Wlan,
    notice: Arc<Notice>,
}
struct Notice {
    interface: GUID,
    until: Instant,
    tx: Sender<Cmd>,
}
unsafe extern "system" fn scanned(data: *mut L2_NOTIFICATION_DATA, context: *mut std::ffi::c_void) {
    let (Some(d), Some(n)) = (unsafe { data.as_ref() }, unsafe { context.cast::<Notice>().as_ref() }) else { return };
    if d.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM || d.InterfaceGuid != n.interface {
        return;
    }
    let code = WLAN_NOTIFICATION_ACM(d.NotificationCode as i32);
    if code == wlan_notification_acm_scan_complete || code == wlan_notification_acm_scan_fail {
        let _ = n.tx.send(Cmd::Scanned(n.until));
    }
}
impl Scan {
    fn start(wlan: Wlan, tx: Sender<Cmd>) -> Option<Self> {
        let notice = Arc::new(Notice { interface: wlan.interface, until: Instant::now() + Duration::from_secs(4), tx });
        let scan = Self { wlan, notice };
        let w = &scan.wlan;
        unsafe {
            // If notifications are unavailable the deadline still gives us one fresh read.
            WlanRegisterNotification(w.handle, WLAN_NOTIFICATION_SOURCE_ACM, false, Some(scanned), Some(Arc::as_ptr(&scan.notice).cast()), None, None);
            (WlanScan(w.handle, &w.interface, None, None, None) == 0).then_some(scan)
        }
    }
    fn next(rx: &Receiver<Cmd>, until: Option<Instant>) -> Option<Cmd> {
        let Some(until) = until else { return rx.recv().ok() };
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => Some(Cmd::Scanned(until)),
            Err(RecvTimeoutError::Disconnected) => None,
        }
    }
}

fn profile_for(ssid: &str, password: &str, auth: DOT11_AUTH_ALGORITHM, cipher: DOT11_CIPHER_ALGORITHM) -> Option<String> {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let enc = if cipher == DOT11_CIPHER_ALGO_TKIP { "TKIP" } else { "AES" };
    let (auth_name, enc_name, mode, has_key) = match auth {
        DOT11_AUTH_ALGO_80211_OPEN => ("open", "none", "manual", false),
        DOT11_AUTH_ALGO_WPA3_SAE => ("WPA3SAE", "AES", "auto", true),
        DOT11_AUTH_ALGO_RSNA_PSK => ("WPA2PSK", enc, "auto", true),
        DOT11_AUTH_ALGO_WPA_PSK => ("WPAPSK", enc, "auto", true),
        _ => return None,
    };
    if has_key && password.is_empty() {
        return None;
    }
    // 64 hexadecimal digits are the key itself, which is what a passphrase is turned into. WPA3 knows only passwords.
    let raw = auth != DOT11_AUTH_ALGO_WPA3_SAE && password.len() == 64 && password.bytes().all(|b| b.is_ascii_hexdigit());
    let kind = if raw { "networkKey" } else { "passPhrase" };
    let key = if has_key { format!("<sharedKey><keyType>{kind}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", esc(password)) } else { String::new() };
    // Anybody can put up an open network with the same name, so those are never joined unasked.
    let s = esc(ssid);
    // By the name alone Windows only finds networks with plain English letters in it.
    let hex: String = ssid.bytes().map(|b| format!("{b:02X}")).collect();
    Some(format!("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{s}</name><SSIDConfig><SSID><hex>{hex}</hex><name>{s}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security><authEncryption><authentication>{auth_name}</authentication><encryption>{enc_name}</encryption><useOneX>false</useOneX></authEncryption>{key}</security></MSM></WLANProfile>"))
}

const CONNECTED: &HSTRING = h!("System.Devices.Aep.IsConnected");
const PRESENT: &HSTRING = h!("System.Devices.Aep.IsPresent");
fn property<T: RuntimeType + 'static>(p: &windows_collections::IMapView<HSTRING, IInspectable>, name: &HSTRING) -> Option<T> {
    p.Lookup(name).ok()?.cast::<windows::Foundation::IReference<T>>().ok()?.Value().ok()
}
fn names(all: &[&HSTRING]) -> windows_collections::IIterable<HSTRING> {
    all.iter().map(|n| (*n).clone()).collect::<Vec<_>>().into()
}
/// Both sorts of Bluetooth, and which devices are paired with each.
fn sorts() -> [(bool, Result<HSTRING>); 2] {
    [(false, BluetoothDevice::GetDeviceSelectorFromPairingState(true)), (true, BluetoothLEDevice::GetDeviceSelectorFromPairingState(true))]
}

const CONTAINER: &HSTRING = h!("System.Devices.Aep.ContainerId");

/// Resolve the confirmed physical device again. Classic and LE can have
/// separate pairings, but a matching display name is never sufficient.
pub fn unpair(container: u128) -> Result<bool> {
    if container == 0 {
        return Ok(false);
    }
    let mut targets = vec![];
    for (_, selector) in sorts() {
        let all = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector?, &names(&[CONTAINER]))?.join()?;
        for d in all {
            if property::<GUID>(&d.Properties()?, CONTAINER).is_some_and(|g| g.to_u128() == container) {
                targets.push(d.Pairing()?);
            }
        }
    }
    for pairing in targets {
        let status = pairing.UnpairAsync()?.join()?.Status()?;
        if !matches!(status, DeviceUnpairingResultStatus::Unpaired | DeviceUnpairingResultStatus::AlreadyUnpaired) {
            return Ok(false);
        }
    }
    Ok(true)
}

// A previous radio can leave a second Classic pairing for one physical
// address. LE addresses can be private and rotate; leave those to containers.
fn classic_address(s: &str) -> Option<u64> {
    let mut digits = s.trim().to_owned();
    if digits.len() == 17 {
        let sep = digits.as_bytes()[2];
        if !matches!(sep, b':' | b'-') || !digits.bytes().enumerate().all(|(i, b)| (i % 3 == 2) == (b == sep)) {
            return None;
        }
        digits.retain(|c| c != sep as char);
    }
    if digits.len() != 12 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u64::from_str_radix(&digits, 16).ok()?;
    (n != 0 && n != 0xffff_ffff_ffff).then_some(n)
}

struct Endpoint {
    device: Paired,
    address: Option<u64>,
    present: Option<bool>,
}

fn endpoints(low_energy: bool, selector: Result<HSTRING>) -> Result<Vec<Endpoint>> {
    const MAJOR: &HSTRING = h!("System.Devices.Aep.Bluetooth.Cod.Major");
    const MINOR: &HSTRING = h!("System.Devices.Aep.Bluetooth.Cod.Minor");
    const APPEARANCE: &HSTRING = h!("System.Devices.Aep.Bluetooth.Le.Appearance");
    const ADDRESS: &HSTRING = h!("System.Devices.Aep.DeviceAddress");
    let all = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector?, &names(&[CONNECTED, PRESENT, ADDRESS, CONTAINER, MAJOR, MINOR, APPEARANCE]))?.join()?;
    let one = |d: DeviceInformation| {
        let p = d.Properties().ok()?;
        let class = property(&p, MAJOR).zip(property(&p, MINOR));
        let address = if low_energy { None } else { property::<HSTRING>(&p, ADDRESS).and_then(|s| classic_address(&s.to_string())) };
        Some(Endpoint {
            address,
            present: property(&p, PRESENT),
            device: Paired {
                name: d.Name().ok()?.to_string(),
                connected: property(&p, CONNECTED).unwrap_or(false),
                low_energy,
                container: property::<GUID>(&p, CONTAINER).map_or(0, |g| g.to_u128()),
                kind: kind(class, property(&p, APPEARANCE)),
            },
        })
    };
    Ok(all.into_iter().filter_map(one).collect())
}

#[derive(Default)]
struct Nodes {
    levels: Vec<Level>,
    present: HashMap<u128, bool>,
}

fn reconcile(all: Vec<Endpoint>, mut nodes: Nodes, sound: &[(u128, bool)]) -> Vec<Bluetooth> {
    let mut chosen: Vec<Endpoint> = vec![];
    let mut retired = vec![];
    let rank = |e: &Endpoint| {
        let c = e.device.container;
        let audio = c != 0 && !e.device.kind.input();
        (audio && sound.contains(&(c, true)), e.present != Some(false), e.present == Some(true), audio && sound.contains(&(c, false)), e.device.connected, c != 0)
    };
    for mut e in all.into_iter().filter(|e| !e.device.name.is_empty()) {
        let c = e.device.container;
        // Missing properties are common. Only an explicit absence overrides
        // a cached connection. Keep the pairing so it can still be reconnected.
        e.present = e.present.or_else(|| nodes.present.get(&c).copied());
        if e.present == Some(false) {
            e.device.connected = false;
            retired.push(c);
        }
        if let Some(old) = chosen.iter_mut().find(|other| e.address.is_some() && other.address == e.address) {
            if rank(&e) > rank(old) {
                std::mem::swap(old, &mut e);
            }
            retired.push(e.device.container);
        } else {
            chosen.push(e);
        }
    }
    // Don't let the name fallback give a discarded radio's charge to a
    // different headset. A shared container can still have a live LE node.
    nodes.levels.retain(|l| l.container == 0 || !retired.contains(&l.container) || chosen.iter().any(|e| e.device.container == l.container && e.present != Some(false)));
    devices(chosen.into_iter().map(|e| e.device).collect(), &nodes.levels, sound)
}

fn paired() -> Vec<Bluetooth> {
    let all: Vec<_> = sorts().into_iter().flat_map(|(le, s)| endpoints(le, s).unwrap_or_default()).collect();
    let sound: Vec<_> = headset::ends().iter().map(|e| (e.of, e.open)).collect();
    let read = all.iter().any(|e| e.device.connected || (e.device.container != 0 && sound.contains(&(e.device.container, true))));
    let nodes = if read { levels(BTH_NODES).unwrap_or_default() } else { Nodes::default() };
    let mut list = reconcile(all, nodes, &sound);
    fill_input_levels(&mut list, || levels(HID_NODES).unwrap_or_default().levels);
    list
}
const BTH_NODES: &HSTRING = h!("System.Devices.DeviceInstanceId:~<\"BTH\"");
const HID_NODES: &HSTRING = h!("System.Devices.DeviceInstanceId:~<\"HID\"");

/// HID children can carry the reading instead of the Bluetooth parent. Only
/// accept an exact container match; a USB mouse can have the same display name.
fn fill_input_levels(list: &mut [Bluetooth], read: impl FnOnce() -> Vec<Level>) {
    let missing = |d: &Bluetooth| d.connected && d.battery.is_none() && d.container != 0 && (d.kind.input() || d.kind == smooth_core::bluetooth::DeviceKind::Other);
    if !list.iter().any(missing) {
        return;
    }
    let levels = read();
    for d in list.iter_mut().filter(|d| missing(d)) {
        d.battery = levels.iter().find(|l| l.container == d.container && l.percent <= 100).map(|l| l.percent);
    }
}
/// What Windows knows about batteries hangs on the devices its drivers have made: of headsets, and of what has the battery
/// service, which it reads by itself. Nothing is asked of the device.
fn levels(selector: &HSTRING) -> Result<Nodes> {
    const BATTERY: &HSTRING = h!("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");
    const DEVICE: &HSTRING = h!("System.Devices.ContainerId");
    const HERE: &HSTRING = h!("System.Devices.Present");
    let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(selector, &names(&[BATTERY, DEVICE, HERE]), DeviceInformationKind::Device)?.join()?;
    let mut nodes = Nodes::default();
    for d in all {
        let Ok(p) = d.Properties() else { continue };
        let container = property::<GUID>(&p, DEVICE).map_or(0, |g| g.to_u128());
        let present = property::<bool>(&p, HERE);
        if container != 0 {
            // A single absent service does not make the whole device absent.
            *nodes.present.entry(container).or_default() |= present != Some(false);
        }
        if present == Some(false) {
            continue;
        }
        if let Some(percent) = property(&p, BATTERY) {
            nodes.levels.push(Level { percent, name: d.Name().unwrap_or_default().to_string(), container });
        }
    }
    Ok(nodes)
}
/// Says when a paired device connects or leaves, for as long as the watchers are kept.
fn watch_devices(changed: &Post<()>) -> Vec<DeviceWatcher> {
    let start = |selector: Result<HSTRING>| -> Result<DeviceWatcher> {
        let w = DeviceInformation::CreateWatcherAqsFilterAndAdditionalProperties(&selector?, &names(&[CONNECTED, PRESENT]))?;
        let (added, updated, removed) = (changed.clone(), changed.clone(), changed.clone());
        w.Added(&TypedEventHandler::new(move |w: windows::core::Ref<DeviceWatcher>, _| {
            // It begins with everything that is there already.
            if w.ok()?.Status()? != DeviceWatcherStatus::Started {
                added(());
            }
            Ok(())
        }))?;
        w.Updated(&TypedEventHandler::new(move |_, u: windows::core::Ref<DeviceInformationUpdate>| {
            // The strength of the signal is an update as well.
            let p = u.ok()?.Properties()?;
            if p.HasKey(CONNECTED)? || p.HasKey(PRESENT)? {
                updated(());
            }
            Ok(())
        }))?;
        w.Removed(&TypedEventHandler::new(move |_, _| {
            removed(());
            Ok(())
        }))?;
        w.Start()?;
        Ok(w)
    };
    sorts().into_iter().filter_map(|(_, s)| start(s).ok()).collect()
}

/// Tells apart the attempts to join a network: the looks after an older one go on while there is a newer one.
#[derive(Default)]
struct Attempts {
    count: u32,
    /// What the last one was for.
    ssid: String,
}
impl Attempts {
    fn begin(&mut self, ssid: &str) -> u32 {
        self.count += 1;
        self.ssid = ssid.into();
        self.count
    }
    fn latest(&self, n: u32) -> bool {
        n == self.count
    }
    /// The same network was tried once more, maybe with the right password now.
    fn repeated(&self, ssid: &str, n: u32) -> bool {
        !self.latest(n) && ssid == self.ssid
    }
}

/// `changed` hears of devices that come and go, while they are watched.
pub fn start(post: Post<Net>, changed: Post<()>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("network", move || {
        let send = own.clone();
        let _ = NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
            let _ = send.send(Cmd::Refresh);
            Ok(())
        }));
        for r in radios() {
            let send = own.clone();
            let _ = r.StateChanged(&TypedEventHandler::new(move |_, _| {
                let _ = send.send(Cmd::Refresh);
                Ok(())
            }));
            // Keep it: the event dies with the object.
            std::mem::forget(r);
        }
        watch_airplane(own.clone());
        let routes = Routes::watch(own.clone());
        let mut hush = Hush::default();
        let mut flight = false;
        let mut watch = Watch::default();
        let mut watchers: Vec<DeviceWatcher> = vec![];
        let mut net = Net::default();
        let mut seen = Seen::default();
        let mut pending: Option<Scan> = None;
        let mut last = None;
        let mut publish = |net: &Net| {
            if last.as_ref() != Some(net) {
                last = Some(net.clone());
                post(net.clone());
            }
        };
        let mut attempts = Attempts::default();
        let mut first = Some(Cmd::Refresh);
        while let Some(cmd) = first.take().or_else(|| Scan::next(&rx, pending.as_ref().map(|s| s.notice.until))) {
            if matches!(cmd, Cmd::RouteChanged) {
                if let Some(watcher) = &routes {
                    watcher.signal.queued.store(false, Ordering::Relaxed);
                }
                status(&mut net);
                publish(&net);
                continue;
            }
            let mut scan = matches!(cmd, Cmd::Scan) || net.blocked && matches!(cmd, Cmd::Refresh);
            let mut devices = matches!(cmd, Cmd::Devices);
            net.switched += matches!(cmd, Cmd::WifiPower(_) | Cmd::BluetoothPower(_) | Cmd::Airplane(_) | Cmd::Hotspot(_)) as u32;
            match cmd {
                Cmd::RefreshDevices(request) => {
                    devices = true;
                    net.device_refresh = request;
                }
                Cmd::Scanned(until) => {
                    // An answer can arrive just after its timeout, even during another scan.
                    if let Some(done) = pending.take_if(|s| s.notice.until == until) {
                        done.wlan.read(&mut net, &mut seen);
                    }
                }
                Cmd::WifiPower(on) => power(on, |r| is(r, RadioKind::WiFi)),
                Cmd::BluetoothPower(on) => {
                    power(on, |r| is(r, RadioKind::Bluetooth));
                    net.asked.clear();
                    devices = true;
                }
                Cmd::Hotspot(on) => {
                    if !hotspot::switch(on) {
                        // There it says what is missing.
                        crate::util::open(hotspot::PAGE);
                    }
                }
                Cmd::Vpn(name, on) => {
                    net.dialing = Some((name.clone(), on));
                    let own = own.clone();
                    crate::util::thread("vpn", move || {
                        let done = vpn::switch(&name, on);
                        let _ = own.send(Cmd::Dialed(name, done));
                    });
                }
                Cmd::Dialed(name, done) => {
                    net.dialing.take_if(|d| d.0 == name);
                    if !done {
                        // There Windows asks for the password, or says what is wrong.
                        crate::util::open(vpn::PAGE);
                    }
                }
                Cmd::Watch(w) => watch = w,
                Cmd::Airplane(on) => {
                    flight = on;
                    let list = hush.set(&resting(&radios()), on);
                    power(!on, |r| r.Name().is_ok_and(|n| list.contains(&n.to_string())));
                    net.asked.clear();
                    devices = true;
                }
                Cmd::Ask(device, connect) => {
                    net.ask(device, connect);
                    // The driver may keep us waiting for its answer.
                    post(net.clone());
                    let taken = headset::ask(device, connect);
                    later(&own, 600, Cmd::Asked(device, connect, if taken { 14 } else { 0 }));
                }
                Cmd::Asked(device, connect, left) => {
                    let done = headset::ends().iter().any(|e| e.of == device && e.open) == connect;
                    if !done && left > 0 {
                        later(&own, 800, Cmd::Asked(device, connect, left - 1));
                    } else {
                        if !done {
                            net.in_vain(device, connect);
                        }
                        devices = true;
                    }
                }
                Cmd::WatchDevices(on) => {
                    for w in std::mem::take(&mut watchers) {
                        let _ = w.Stop();
                    }
                    if on {
                        watchers = watch_devices(&changed);
                    }
                }
                Cmd::ConnectProfile(name) => {
                    net.join(&name);
                    let n = attempts.begin(&name);
                    if Wlan::open().is_some_and(|w| w.saved().iter().any(|p| p.profile == name) && w.join_profile(&name)) {
                        later(&own, 1500, Cmd::Check(name, 10, false, n));
                    } else {
                        net.joined(&name, false);
                    }
                    scan = true;
                }
                Cmd::Connect(ssid, pw) => {
                    net.join(&ssid);
                    let n = attempts.begin(&ssid);
                    match Wlan::open().and_then(|w| w.connect(&ssid, pw.as_deref(), &seen)) {
                        Some(forget_on_fail) => later(&own, 1500, Cmd::Check(ssid, 10, forget_on_fail, n)),
                        None => net.joined(&ssid, false),
                    }
                    later(&own, 2500, Cmd::Scan);
                }
                // Joining it once more has a password and looks of its own.
                Cmd::Check(ssid, _, _, n) if attempts.repeated(&ssid, n) => {}
                Cmd::Check(ssid, left, forget_on_fail, n) => {
                    if let Some(w) = Wlan::open() {
                        let on = match w.entries() {
                            Ok(list) => list.iter().any(|e| e.wifi.connected && (e.wifi.ssid == ssid || e.wifi.profile == ssid)),
                            Err(_) => w.current_profile().as_deref() == Some(&ssid),
                        };
                        if !on && left > 0 {
                            later(&own, 1500, Cmd::Check(ssid, left - 1, forget_on_fail, n));
                        } else {
                            // A wrong password must not stay, or nobody would be asked for the right one.
                            if !on && forget_on_fail {
                                w.forget(&ssid);
                            }
                            net.joined(&ssid, on);
                            // Just after joining Windows lists little more than this network. A scan from before does not help.
                            (pending, scan) = (None, true);
                        }
                    } else {
                        net.joined(&ssid, false);
                    }
                }
                Cmd::Disconnect(ssid, profile) => {
                    if let Some(w) = Wlan::open().filter(|w| still_connected(&w.action_rows(), &ssid, &profile)) {
                        unsafe { WlanDisconnect(w.handle, &w.interface, None) };
                    }
                    later(&own, 1000, Cmd::Scan);
                }
                Cmd::Forget(ssid, profile) => {
                    if let Some(w) = Wlan::open() {
                        let current = w.action_rows();
                        if let Some(n) = current.iter().find(|n| n.ssid == ssid && n.known && !profile.is_empty() && n.profile == profile) {
                            if w.forget(&profile) {
                                net.forgotten(&ssid);
                                seen.forgotten(&ssid);
                                if n.connected && w.current_profile().as_deref() == Some(&profile) {
                                    unsafe { WlanDisconnect(w.handle, &w.interface, None) };
                                }
                            }
                        }
                        w.read(&mut net, &mut seen);
                    }
                    later(&own, 1000, Cmd::Scan);
                }
                _ => {}
            }
            status(&mut net);
            let all = radios();
            let on = |k| all.iter().find(|r| is(r, k)).map(sends);
            (net.wifi, net.bluetooth, net.airplane) = (on(RadioKind::WiFi), on(RadioKind::Bluetooth), out(&resting(&all)));
            net.flight = flight && net.airplane == Some(true) || crate::util::reg_u32(HKEY_LOCAL_MACHINE, AIRPLANE, "") == Some(1);
            if watch.hotspot {
                net.hotspot = hotspot::get();
            }
            if watch.vpn {
                let vpns = vpn::try_list();
                net.vpn_unavailable = vpns.is_none();
                net.vpns = vpns.unwrap_or_default();
            }
            if net.wifi != Some(true) {
                pending = None;
                if net.blocked {
                    net.networks.clear();
                }
            } else if scan && pending.is_none() {
                if let Some(w) = Wlan::open() {
                    w.read(&mut net, &mut seen);
                    if !net.blocked {
                        pending = Scan::start(w, own.clone());
                    }
                }
            }
            net.scanning = pending.is_some();
            if net.bluetooth != Some(true) {
                net.listed(vec![]);
            } else if devices {
                net.listed(paired());
            }
            publish(&net);
        }
    });
    tx
}
fn later(tx: &Sender<Cmd>, ms: u64, c: Cmd) {
    let tx = tx.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        let _ = tx.send(c);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_subscription_releases_the_callback_after_cancel() {
        let (tx, _rx) = channel();
        let routes = Routes::watch(tx).unwrap();
        let signal = Arc::downgrade(&routes.signal);
        drop(routes);
        assert!(signal.upgrade().is_none());
    }

    #[test]
    fn only_default_and_split_routes_queue_one_refresh_until_consumed() {
        let (tx, rx) = channel();
        let signal = RouteSignal { tx, queued: AtomicBool::new(false) };
        let notify = |prefix| {
            let mut row = MIB_IPFORWARD_ROW2::default();
            row.DestinationPrefix.PrefixLength = prefix;
            unsafe { route_changed(std::ptr::from_ref(&signal).cast(), &row, MIB_NOTIFICATION_TYPE::default()) };
        };
        notify(24);
        assert!(rx.try_recv().is_err());
        notify(1);
        notify(0);
        assert!(matches!(rx.try_recv(), Ok(Cmd::RouteChanged)));
        assert!(rx.try_recv().is_err());
        signal.queued.store(false, Ordering::Relaxed);
        notify(0);
        assert!(matches!(rx.try_recv(), Ok(Cmd::RouteChanged)));
    }

    #[test]
    fn hid_is_only_consulted_for_missing_input_batteries() {
        use smooth_core::bluetooth::DeviceKind;
        let mouse = |container, battery| Bluetooth { container, name: "Mouse".into(), connected: true, kind: DeviceKind::Mouse, battery, ..Default::default() };
        let mut list = [mouse(0, None), mouse(1, Some(88)), Bluetooth { connected: false, ..mouse(2, None) }, mouse(3, None), mouse(4, None)];
        fill_input_levels(&mut list[..3], || panic!("no eligible device"));
        fill_input_levels(&mut list, || [(1, 12), (2, 22), (3, 255), (3, 0), (5, 64)].map(|(container, percent)| Level { container, name: "Mouse".into(), percent }).into());
        assert_eq!(list.map(|d| d.battery), [None, Some(88), None, Some(0), None]);
    }
    #[test]
    fn stale_radios_cannot_supply_a_connection_or_battery() {
        let address = classic_address("01:23:45:67:89:AB");
        assert_eq!(address, Some(0x0123_4567_89ab));
        assert_eq!(classic_address("01-23-45-67-89-ab"), address);
        assert_eq!(classic_address("0123456789ab"), address);
        for bad in ["", "000000000000", "ff:ff:ff:ff:ff:ff", "0:123:45:67:89:ab", "+123456789ab"] {
            assert_eq!(classic_address(bad), None);
        }
        let headset = |container, address, present| Endpoint { device: Paired { name: "Buds".into(), container, connected: true, ..Default::default() }, address, present };
        let old = || Nodes { present: HashMap::from([(1, false)]), levels: vec![Level { name: "Buds".into(), container: 1, percent: 90 }] };
        let v = reconcile(vec![headset(1, address, None), headset(2, address, Some(false))], old(), &[(2, false)]);
        assert_eq!(v.len(), 1);
        assert!(v[0].audio && v[0].container == 2);
        assert!(!v[0].connected && v[0].battery.is_none());
        for reverse in [true, false] {
            let mut all = vec![headset(1, address, None), headset(2, address, Some(true)), headset(3, Some(5), None)];
            if reverse {
                all.reverse();
            }
            let v = reconcile(all, old(), &[(1, false), (2, true)]);
            assert_eq!(v.len(), 2);
            assert!(v.iter().all(|d| d.connected && d.battery.is_none()));
            assert_eq!(v.iter().find(|d| d.audio).unwrap().container, 2);
        }
        let v = reconcile(vec![headset(1, None, None), headset(2, None, None)], old(), &[]);
        assert_eq!(v.len(), 2);
        assert!(v[0].connected && !v[1].connected);
    }
    #[test]
    #[ignore = "reads the Windows device catalog"]
    fn battery_selectors_are_accepted_by_windows() {
        let (tx, rx) = channel();
        crate::util::thread("battery selectors", move || {
            let _ = tx.send(([BTH_NODES, HID_NODES].map(|selector| levels(selector).is_ok()), sorts().map(|(le, s)| endpoints(le, s).is_ok())));
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(), ([true, true], [true, true]));
    }

    #[test]
    fn an_older_attempt_leaves_a_newer_one_alone() {
        let mut a = Attempts::default();
        let (home, cafe) = (a.begin("Home"), a.begin("Cafe"));
        assert!(a.latest(cafe) && !a.latest(home), "nobody is told about the network that was left");
        assert!(!a.repeated("Home", home), "but its wrong password goes");
        let again = a.begin("Home");
        assert!(a.repeated("Home", home) && !a.repeated("Home", again));
        assert!(!a.repeated("Cafe", cafe));
    }
    #[test]
    fn read_again_only_when_our_adapter_finishes_scanning() {
        let (tx, rx) = channel();
        let n = Notice { interface: GUID::from_u128(1), until: Instant::now(), tx };
        let notify = |interface, code: WLAN_NOTIFICATION_ACM| {
            let mut data = L2_NOTIFICATION_DATA { NotificationSource: WLAN_NOTIFICATION_SOURCE_ACM, NotificationCode: code.0 as u32, InterfaceGuid: interface, ..Default::default() };
            unsafe { scanned(&mut data, std::ptr::from_ref(&n).cast_mut().cast()) };
        };
        notify(GUID::from_u128(2), wlan_notification_acm_scan_complete);
        notify(n.interface, wlan_notification_acm_connection_complete);
        assert!(rx.try_recv().is_err());
        for code in [wlan_notification_acm_scan_complete, wlan_notification_acm_scan_fail] {
            notify(n.interface, code);
            assert!(matches!(rx.try_recv(), Ok(Cmd::Scanned(t)) if t == n.until));
        }
    }

    #[test]
    fn a_missing_notification_leaves_other_requests_free_and_still_updates_the_list() {
        let (tx, rx) = channel();
        tx.send(Cmd::Disconnect("Cafe".into(), "Cafe 2".into())).unwrap();
        assert!(matches!(Scan::next(&rx, Some(Instant::now() + Duration::from_secs(4))), Some(Cmd::Disconnect(..))));
        let until = Instant::now();
        assert!(matches!(Scan::next(&rx, Some(until)), Some(Cmd::Scanned(t)) if t == until));
    }
    #[test]
    fn names_are_also_given_as_bytes() {
        for (name, hex) in [("Cafe 1", "436166652031"), ("Eylül", "45796CC3BC6C"), ("Łódź", "C581C3B364C5BA"), ("Дом", "D094D0BED0BC"), ("家", "E5AEB6"), ("📱", "F09F93B1")] {
            let p = profile_for(name, "secret", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap();
            assert!(p.contains(&format!("<SSID><hex>{hex}</hex><name>{name}</name></SSID>")), "{name}");
        }
    }
    #[test]
    fn open_profile() {
        let p = profile_for("open", "", DOT11_AUTH_ALGO_80211_OPEN, DOT11_CIPHER_ALGO_NONE).unwrap();
        assert!(
            p.contains("<authentication>open</authentication>") && p.contains("<encryption>none</encryption>") && p.contains("<connectionMode>manual</connectionMode>") && !p.contains("sharedKey")
        );
    }
    #[test]
    fn wpa2_and_wpa_profiles() {
        let wpa2_aes = profile_for("home", "secret", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(
            wpa2_aes.contains("<authentication>WPA2PSK</authentication>")
                && wpa2_aes.contains("<encryption>AES</encryption>")
                && wpa2_aes.contains("<connectionMode>auto</connectionMode>")
                && wpa2_aes.contains("<keyMaterial>secret</keyMaterial>")
        );
        let wpa2_tkip = profile_for("home", "secret", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_TKIP).unwrap();
        assert!(wpa2_tkip.contains("<authentication>WPA2PSK</authentication>") && wpa2_tkip.contains("<encryption>TKIP</encryption>"));
        let wpa_aes = profile_for("old", "secret", DOT11_AUTH_ALGO_WPA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(wpa_aes.contains("<authentication>WPAPSK</authentication>") && wpa_aes.contains("<encryption>AES</encryption>"));
        let wpa_tkip = profile_for("old", "secret", DOT11_AUTH_ALGO_WPA_PSK, DOT11_CIPHER_ALGO_TKIP).unwrap();
        assert!(wpa_tkip.contains("<authentication>WPAPSK</authentication>") && wpa_tkip.contains("<encryption>TKIP</encryption>"));
    }
    #[test]
    fn wpa3_sae_profile() {
        let p = profile_for("modern", "secret", DOT11_AUTH_ALGO_WPA3_SAE, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(
            p.contains("<authentication>WPA3SAE</authentication>") && p.contains("<encryption>AES</encryption>") && p.contains("<connectionMode>auto</connectionMode>") && p.contains("<sharedKey>")
        );
    }
    #[test]
    fn a_key_in_hexadecimal_is_no_passphrase() {
        let kind = |key: &str, auth| {
            let p = profile_for("home", key, auth, DOT11_CIPHER_ALGO_CCMP).unwrap();
            p.split("<keyType>").nth(1).and_then(|t| t.split('<').next()).unwrap().to_string()
        };
        let key = "0123456789abcdefABCDEF0123456789".repeat(2);
        for auth in [DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA_PSK] {
            assert_eq!(kind(&key, auth), "networkKey");
            // The longest passphrase has 63 characters, and those may be digits too.
            assert_eq!(kind(&key[1..], auth), "passPhrase");
            assert_eq!(kind("secret", auth), "passPhrase");
        }
        // There a password can have any length, and Windows refuses anything else.
        assert_eq!(kind(&key, DOT11_AUTH_ALGO_WPA3_SAE), "passPhrase");
    }
    #[test]
    fn limited_access_follows_the_default_profile_and_clears_on_login() {
        let mut net = Net { name: "Guest 2".into(), wireless: true, ..Default::default() };
        let mut row = Wifi { ssid: "Guest".into(), profile: net.name.clone(), connected: true, ..Default::default() };
        net.connectivity(Some(NetworkConnectivityLevel::ConstrainedInternetAccess));
        assert_eq!(net.wifi_issue(&row), Some(AccessIssue::Constrained));
        assert!(!net.online);
        net.wireless = false;
        assert_eq!(net.wifi_issue(&row), None);
        net.wireless = true;
        row.profile = "Guest".into();
        assert_eq!(net.wifi_issue(&row), None);
        net.connectivity(Some(NetworkConnectivityLevel::LocalAccess));
        assert_eq!(net.issue, Some(AccessIssue::LocalOnly));
        net.connectivity(Some(NetworkConnectivityLevel::InternetAccess));
        assert!(net.online && net.issue.is_none());
        net.connectivity(None);
        assert!(!net.online && net.issue.is_none());
    }
    #[test]
    fn active_profile_wins_regardless_of_scan_order_and_stale_disconnects_do_nothing() {
        let entry = |connected| Entry {
            wifi: Wifi { ssid: "Cafe".into(), profile: if connected { "Cafe 2" } else { "Cafe" }.into(), connected, known: true, signal: if connected { 42 } else { 98 }, ..Default::default() },
            auth: DOT11_AUTH_ALGO_RSNA_PSK,
            cipher: DOT11_CIPHER_ALGO_CCMP,
        };
        for first in [true, false] {
            let mut e = entry(first);
            e.merge(entry(!first));
            assert_eq!(e.wifi, entry(true).wifi);
            let rows = [e.wifi];
            assert!(still_connected(&rows, "Cafe", "Cafe 2"));
            assert!(!still_connected(&rows, "Cafe", "Cafe"));
            assert!(!still_connected(&rows, "other", "Cafe 2"));
            assert!(!still_connected(&[entry(false).wifi], "Cafe", "Cafe"));
        }
    }
    #[test]
    fn saved_networks_keep_exact_profile_names_and_do_not_claim_a_signal() {
        let names = ["Office", "", "家里 2", "office"].map(String::from);
        let rows = profile_rows(names.clone(), Some("家里 2"));
        assert_eq!(rows.iter().map(|w| w.ssid.as_str()).collect::<Vec<_>>(), ["家里 2", "Office", "office"]);
        assert!(rows[0].connected && !rows[1].connected && !rows[2].connected);
        assert!(rows.iter().all(|w| w.known && w.profile == w.ssid && w.signal == 0 && !w.secure));
        assert!(profile_rows(names, None).iter().all(|w| !w.connected));
    }

    #[test]
    fn a_network_goes_only_when_it_is_missing_for_a_while() {
        let w = |ssid: &str, signal, connected| Wifi { ssid: ssid.into(), signal, connected, ..Default::default() };
        let e = |wifi| Entry { wifi, auth: DOT11_AUTH_ALGO_WPA3_SAE, cipher: DOT11_CIPHER_ALGO_CCMP };
        let (mut seen, start) = (Seen::default(), Instant::now());
        let at = |s| start + Duration::from_secs(s);
        seen.update(vec![e(w("far", 20, false)), e(w("old", 90, true)), e(w("new", 50, false))], at(0));
        // Joined another one, and Windows lists only that.
        for s in [2, 10, 29] {
            assert_eq!(seen.update(vec![e(w("new", 50, true))], at(s)), [w("new", 50, true), w("old", 90, false), w("far", 20, false)]);
        }
        // Those that are missing can still be joined, with the right kind of security.
        assert_eq!(seen.0["far"].1.auth, DOT11_AUTH_ALGO_WPA3_SAE);
        seen.update(vec![e(w("new", 50, true)), e(w("old", 80, false))], at(29));
        assert_eq!(seen.update(vec![e(w("new", 50, true))], at(31)), [w("new", 50, true), w("old", 80, false)]);
        // Nothing from an hour ago is shown when the panel opens again.
        assert_eq!(seen.update(vec![e(w("cafe", 40, false))], at(3600)), [w("cafe", 40, false)]);
    }

    #[test]
    fn a_forgotten_network_is_not_known_even_while_it_is_missing() {
        let mut seen = Seen::default();
        let wifi = Wifi { ssid: "home".into(), known: true, ..Default::default() };
        let now = Instant::now();
        seen.update(vec![Entry { wifi, auth: DOT11_AUTH_ALGO_RSNA_PSK, cipher: DOT11_CIPHER_ALGO_CCMP }], now);
        seen.forgotten("home");
        assert!(!seen.update(vec![], now)[0].known);
    }

    #[test]
    fn names_cannot_break_the_profile() {
        let p = profile_for("a<b>&\"c", "p&<w\">", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(p.contains("<name>a&lt;b&gt;&amp;&quot;c</name>") && p.contains("<keyMaterial>p&amp;&lt;w&quot;&gt;</keyMaterial>"));
    }
    #[test]
    fn enterprise_and_empty_password_rejected() {
        for auth in [DOT11_AUTH_ALGO_RSNA, DOT11_AUTH_ALGO_WPA, DOT11_AUTH_ALGO_WPA3, DOT11_AUTH_ALGO_WPA3_ENT, DOT11_AUTH_ALGO_WPA3_ENT_192] {
            assert!(profile_for("corp", "secret", auth, DOT11_CIPHER_ALGO_CCMP).is_none());
        }
        for auth in [DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA_PSK, DOT11_AUTH_ALGO_WPA3_SAE] {
            assert!(profile_for("home", "", auth, DOT11_CIPHER_ALGO_CCMP).is_none());
        }
    }
    #[test]
    fn a_device_is_asked_until_it_has_done_it() {
        let mut n = super::Net::default();
        let (mut a, b) = (Bluetooth { container: 1, ..Default::default() }, Bluetooth { container: 2, ..Default::default() });
        n.ask(a.container, true);
        assert!(n.asked(&a).is_some_and(|x| x.connect && !x.failed) && n.asked(&b).is_none());
        // The answer to a question from before.
        n.in_vain(a.container, false);
        assert!(!n.asked(&a).unwrap().failed);
        n.in_vain(a.container, true);
        assert!(n.asked(&a).unwrap().failed);
        // Switched on after all, and what has been done does not come back when it leaves.
        for connected in [true, false] {
            a.connected = connected;
            n.listed(vec![a.clone(), b.clone()]);
            assert!(n.asked(&a).is_none());
        }
        n.ask(a.container, false);
        assert!(n.asked(&a).is_some_and(|x| !x.connect && !x.failed) && n.asked.len() == 1);
    }
    #[test]
    fn a_late_answer_does_not_end_joining_another_network() {
        let mut n = super::Net::default();
        n.join("old");
        n.join("new");
        n.joined("old", false);
        assert_eq!((n.joining.as_deref(), n.failed.as_deref()), (Some("new"), None));
        n.joined("new", false);
        assert_eq!((n.joining.as_deref(), n.failed.as_deref()), (None, Some("new")));
        n.forgotten("old");
        assert_eq!(n.failed.as_deref(), Some("new"));
        n.forgotten("new");
        assert_eq!(n.failed, None);
        n.join("new");
        n.joined("new", false);
        n.join("new");
        assert_eq!(n.failed, None);
        n.joined("new", true);
        assert_eq!((n.joining, n.failed), (None, None));
    }
}
