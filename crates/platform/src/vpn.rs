//! Windows VPN profiles and active, read-only tunnels owned by other apps.
use crate::util::text;
use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};
use windows::core::{Interface, Result, GUID, HSTRING};
use windows::Networking::Vpn::*;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetUnicastIpAddressTable, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_PROP_VIRTUAL, IF_TYPE_TUNNEL, MIB_IF_ROW2, MIB_UNICASTIPADDRESS_ROW};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::Rras::*;
use windows::Win32::Networking::WinSock::{IpDadStatePreferred, AF_INET, AF_INET6, AF_UNSPEC};

pub const PAGE: &str = "ms-settings:network-vpn";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vpn {
    pub name: String,
    pub connected: bool,
    /// The adapter is up. Only its app knows how to control it.
    pub app: bool,
}

fn profiles() -> Result<(VpnManagementAgent, Vec<IVpnProfile>)> {
    let a = VpnManagementAgent::new()?;
    let all = a.GetProfilesAsync()?.join()?.into_iter().collect();
    Ok((a, all))
}
pub fn list() -> Vec<Vpn> {
    try_list().unwrap_or_default()
}
/// None when a failed read leaves us unable to tell whether any profiles exist.
pub(crate) fn try_list() -> Option<Vec<Vpn>> {
    let one = |p: &IVpnProfile| {
        // Those of apps from the Store have a type of their own.
        let state = p.cast::<VpnNativeProfile>().and_then(|p| p.ConnectionStatus()).or_else(|_| p.cast::<VpnPlugInProfile>()?.ConnectionStatus());
        Some(Vpn { name: p.ProfileName().ok()?.to_string(), connected: state == Ok(VpnManagementConnectionStatus::Connected), app: false })
    };
    let mut out = vec![];
    let winrt = profiles();
    let available = winrt.is_ok();
    if let Ok((_, all)) = winrt {
        for item in all.iter().filter_map(one) {
            merge(&mut out, item);
        }
    }
    // WinRT may omit personal L2TP and SSTP profiles, especially when running elevated.
    let active = connections();
    let book = phone_book(active.as_deref().unwrap_or_default());
    let readable = available && book.is_some() && active.is_some();
    let active = active.unwrap_or_default();
    for entry in book.into_iter().flatten() {
        let connected = active.iter().any(|c| entry.matches(c));
        merge(&mut out, Vpn { name: entry.name, connected, app: false });
    }
    // A live system VPN can be absent from both profile lists. Do not
    // mistake a similarly named Store profile for that connection.
    for name in active.iter().filter_map(own_vpn) {
        if !out.iter().any(|v| v.name.eq_ignore_ascii_case(&name)) {
            out.push(Vpn { name, connected: true, app: false });
        }
    }
    let mut tunnels = vec![];
    crate::stats::each_interface(|row| tunnels.extend(tunnel(row)));
    if !tunnels.is_empty() {
        if let Some(ids) = addressed() {
            add_tunnels(&mut out, tunnels, &ids);
        }
    }
    (readable || !out.is_empty()).then_some(out)
}

/// An alias alone is not evidence: a regular network card can be renamed "VPN".
fn tunnel(row: &MIB_IF_ROW2) -> Option<(u64, String)> {
    if row.OperStatus != IfOperStatusUp || !matches!(row.Type, IF_TYPE_PROP_VIRTUAL | IF_TYPE_ETHERNET_CSMACD | IF_TYPE_TUNNEL) {
        return None;
    }
    let driver = text(&row.Description).to_ascii_lowercase();
    let known = [
        "wireguard",
        "wintun",
        "tailscale",
        "openvpn",
        "tap-windows",
        "protonvpn",
        "cloudflare warp",
        "cisco anyconnect",
        "cisco secure client virtual miniport",
        "fortinet ssl vpn",
        "fortinet virtual ethernet",
        "globalprotect",
        "pangp virtual ethernet",
        "nordlynx",
    ];
    if !known.iter().any(|s| driver.contains(s)) {
        return None;
    }
    let name = text(&row.Alias);
    (!name.trim().is_empty() && !name.contains('*')).then_some((unsafe { row.InterfaceLuid.Value }, name))
}

fn usable(row: &MIB_UNICASTIPADDRESS_ROW) -> bool {
    if row.DadState != IpDadStatePreferred || row.ValidLifetime == 0 {
        return false;
    }
    // A disconnected virtual adapter can retain a self-assigned address.
    unsafe {
        match row.Address.si_family {
            AF_INET => {
                let ip = Ipv4Addr::from(row.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes());
                !ip.is_unspecified() && !ip.is_link_local() && !ip.is_loopback()
            }
            AF_INET6 => {
                let ip = Ipv6Addr::from(row.Address.Ipv6.sin6_addr.u.Byte);
                !ip.is_unspecified() && !ip.is_unicast_link_local() && !ip.is_loopback()
            }
            _ => false,
        }
    }
}

/// Keep only interface identifiers, never the addresses themselves.
fn addressed() -> Option<HashSet<u64>> {
    let mut table = std::ptr::null_mut();
    unsafe {
        if GetUnicastIpAddressTable(AF_UNSPEC, &mut table).is_err() || table.is_null() {
            return None;
        }
        let rows = std::slice::from_raw_parts((&raw const (*table).Table).cast::<MIB_UNICASTIPADDRESS_ROW>(), (*table).NumEntries as usize);
        let ids = rows.iter().filter(|row| usable(row)).map(|row| row.InterfaceLuid.Value).collect();
        FreeMibTable(table.cast());
        Some(ids)
    }
}

fn add_tunnels(out: &mut Vec<Vpn>, tunnels: Vec<(u64, String)>, addressed: &HashSet<u64>) {
    for (id, name) in tunnels {
        // Never turn an unrelated, disconnected Windows profile into a
        // disconnect button just because it has the same name as a tunnel.
        if addressed.contains(&id) && !out.iter().any(|v| v.connected && v.name.eq_ignore_ascii_case(&name)) {
            out.push(Vpn { name, connected: true, app: true });
        }
    }
}

/// With no profile GUID or phone book to check, only Windows' positive
/// identification of a named VPN owned by this user is sufficient.
fn own_vpn(c: &RASCONNW) -> Option<String> {
    let owner = RASCF_OwnerKnown | RASCF_OwnerMatch;
    if c.dwFlags & owner != owner || !text(&c.szDeviceType).eq_ignore_ascii_case("vpn") {
        return None;
    }
    let name = text(&c.szEntryName);
    (!name.trim().is_empty() && !name.starts_with('.')).then_some(name)
}

fn unlisted_connection(active: &[RASCONNW], name: &str) -> Option<HRASCONN> {
    let mut matching = active.iter().filter(|c| own_vpn(c).is_some_and(|n| n.eq_ignore_ascii_case(name)));
    let first = matching.next()?;
    matching.next().is_none().then_some(first.hrasconn)
}

fn merge(out: &mut Vec<Vpn>, item: Vpn) {
    if let Some(v) = out.iter_mut().find(|v| v.name.eq_ignore_ascii_case(&item.name)) {
        v.connected |= item.connected;
    } else {
        out.push(item);
    }
}
/// Whether that worked. It can take long, and somebody may have to approve it on a phone.
pub fn switch(name: &str, on: bool) -> bool {
    if let Ok((a, all)) = profiles() {
        let mut choices = all.into_iter().filter(|p| p.ProfileName().is_ok_and(|n| n.to_string().eq_ignore_ascii_case(name)));
        if let Some(p) = choices.next() {
            if choices.next().is_some() {
                return false;
            }
            let job = if on { a.ConnectProfileAsync(&p) } else { a.DisconnectProfileAsync(&p) };
            return job.and_then(|j| j.join()) == Ok(VpnManagementErrorStatus::Ok);
        }
    }
    // Resolve again at click time. Leave ambiguous profiles to Windows settings.
    let Some(all) = connections() else { return false };
    let mut choices = phone_book(&all).into_iter().flatten().filter(|e| e.name.eq_ignore_ascii_case(name));
    let Some(entry) = choices.next() else {
        // Never dial a name inferred from a previous connection.
        return !on && unlisted_connection(&all, name).is_some_and(disconnect);
    };
    if choices.next().is_some() {
        return false;
    }
    let mut active = all.iter().filter(|c| entry.matches(c));
    match (on, active.next(), active.next()) {
        (true, None, _) => {
            // Windows handles the prompt; a cancellation is not a reason to open Settings.
            let mut dlg = RASDIALDLG { dwSize: size_of::<RASDIALDLG>() as u32, ..Default::default() };
            let ok = unsafe { RasDialDlgW(&HSTRING::from(&entry.path), &HSTRING::from(&entry.name), None, &mut dlg) };
            ok.as_bool() || dlg.dwError == 0
        }
        (false, Some(c), None) => disconnect(c.hrasconn),
        (false, Some(_), Some(_)) => false,
        _ => true,
    }
}

// The handle may stay valid briefly. Wait on the dial worker, not the UI or the network sampler.
fn disconnect(handle: HRASCONN) -> bool {
    if unsafe { RasHangUpW(handle) } != 0 {
        return false;
    }
    let mut state = RASCONNSTATUSW { dwSize: size_of::<RASCONNSTATUSW>() as u32, ..Default::default() };
    for _ in 0..30 {
        if unsafe { RasGetConnectStatusW(handle, &mut state) } != 0 || state.rasconnstate == RASCS_Disconnected {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    true
}

struct Entry {
    name: String,
    path: String,
    id: GUID,
}
impl Entry {
    fn matches(&self, c: &RASCONNW) -> bool {
        if c.dwFlags & RASCF_OwnerKnown != 0 && c.dwFlags & RASCF_OwnerMatch == 0 {
            return false;
        }
        if self.id != GUID::zeroed() && c.guidEntry != GUID::zeroed() {
            return self.id == c.guidEntry;
        }
        !self.path.is_empty() && self.path.eq_ignore_ascii_case(&text(&c.szPhonebook)) && self.name.eq_ignore_ascii_case(&text(&c.szEntryName))
    }
}

// These RAS calls take a byte count and require dwSize on the first record on every attempt.
fn records<T: Copy>(first: T, mut read: impl FnMut(*mut T, &mut u32, &mut u32) -> u32) -> Option<Vec<T>> {
    let mut buf = vec![first];
    for _ in 0..3 {
        let mut bytes = u32::try_from(size_of_val(buf.as_slice())).ok()?;
        let mut count = 0;
        buf[0] = first;
        match read(buf.as_mut_ptr(), &mut bytes, &mut count) {
            0 if count as usize <= buf.len() => {
                buf.truncate(count as usize);
                return Some(buf);
            }
            ERROR_BUFFER_TOO_SMALL if bytes as usize > size_of_val(buf.as_slice()) => buf.resize((bytes as usize).div_ceil(size_of::<T>()), first),
            _ => return None,
        }
    }
    None
}

fn connections() -> Option<Vec<RASCONNW>> {
    let first = RASCONNW { dwSize: size_of::<RASCONNW>() as u32, ..Default::default() };
    records(first, |buf, bytes, n| unsafe { RasEnumConnectionsW(Some(buf), bytes, n) })
}

fn entries(path: Option<&str>) -> Option<Vec<RASENTRYNAMEW>> {
    let first = RASENTRYNAMEW { dwSize: size_of::<RASENTRYNAMEW>() as u32, ..Default::default() };
    match path {
        None => records(first, |buf, bytes, n| unsafe { RasEnumEntriesW(None, None, Some(buf), bytes, n) }),
        Some(path) => {
            let file = HSTRING::from(path);
            records(first, |buf, bytes, n| unsafe { RasEnumEntriesW(None, &file, Some(buf), bytes, n) })
        }
    }
}

// A custom phone book used by a live Windows VPN may be outside both
// default lists. Only inspect a local book reported for this user's VPN.
fn extra_books(active: &[RASCONNW], known: &[Entry]) -> Vec<String> {
    let mut books: Vec<String> = vec![];
    for c in active {
        if own_vpn(c).is_none() || known.iter().any(|e| e.matches(c)) {
            continue;
        }
        let path = text(&c.szPhonebook);
        let mut parts = std::path::Path::new(&path).components();
        let Some(std::path::Component::Prefix(p)) = parts.next() else { continue };
        if matches!(p.kind(), std::path::Prefix::Disk(_))
            && parts.next() == Some(std::path::Component::RootDir)
            && path.to_ascii_lowercase().ends_with(".pbk")
            && !books.iter().any(|s| s.eq_ignore_ascii_case(&path))
        {
            books.push(path);
        }
    }
    books
}

fn phone_book(active: &[RASCONNW]) -> Option<Vec<Entry>> {
    let one = |item: RASENTRYNAMEW, source: Option<&str>| {
        let name = text(&item.szEntryName);
        let path = source.map_or_else(|| text(&item.szPhonebookPath), str::to_owned);
        if name.is_empty() || path.is_empty() {
            return None;
        }
        let first = RASENTRYW { dwSize: size_of::<RASENTRYW>() as u32, ..Default::default() };
        // The record may have an additional list of alternate numbers after it.
        let info = records(first, |buf, bytes, n| {
            *n = 1;
            unsafe { RasGetEntryPropertiesW(&HSTRING::from(&path), &HSTRING::from(&name), Some(buf), bytes, None, None) }
        })?;
        let info = info.first()?;
        Some((info.dwType == RASET_Vpn).then_some(Entry { name, path, id: info.guidId }))
    };
    let mut out = vec![];
    let mut readable = true;
    let mut read = |out: &mut Vec<Entry>, source: Option<&str>| {
        let Some(items) = entries(source) else {
            readable = false;
            return;
        };
        for item in items {
            match one(item, source) {
                Some(Some(entry)) => {
                    if !out.iter().any(|e| e.path.eq_ignore_ascii_case(&entry.path) && e.name.eq_ignore_ascii_case(&entry.name)) {
                        out.push(entry);
                    }
                }
                Some(None) => {}
                None => readable = false,
            }
        }
    };
    read(&mut out, None);
    for path in extra_books(active, &out) {
        read(&mut out, Some(&path));
    }
    (readable || !out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_growing_phone_book_retries_in_bytes_and_returns_only_used_records() {
        let mut requests = vec![];
        let result = records(4u32, |_, bytes, count| {
            requests.push(*bytes);
            if *bytes < 12 {
                *bytes = 12;
                return ERROR_BUFFER_TOO_SMALL;
            }
            *count = 2;
            0
        });
        assert_eq!(requests, [4, 12]);
        assert_eq!(result, Some(vec![4, 4]));
        assert!(records(4u32, |_, _, _| 5).is_none());
        assert_eq!(records(4u32, |_, _, _| 0), Some(vec![]));
    }

    #[test]
    fn app_vpn_drivers_can_report_tunnel_or_ethernet_without_a_windows_profile() {
        let adapter = |kind, description: &str| {
            let mut row = MIB_IF_ROW2 { Type: kind, OperStatus: IfOperStatusUp, ..Default::default() };
            for (dst, c) in row.Alias.iter_mut().zip("VPN".encode_utf16()) {
                *dst = c;
            }
            for (dst, c) in row.Description.iter_mut().zip(description.encode_utf16()) {
                *dst = c;
            }
            tunnel(&row)
        };
        for driver in ["Cloudflare WARP Interface Tunnel", "WireGuard Tunnel", "Cisco AnyConnect Secure Mobility Client Virtual Miniport Adapter", "PANGP Virtual Ethernet Adapter"] {
            assert!(adapter(IF_TYPE_TUNNEL, driver).is_some());
            assert!(adapter(IF_TYPE_ETHERNET_CSMACD, driver).is_some());
        }
        for driver in ["WAN Miniport (SSTP)", "Microsoft Teredo Tunneling Adapter", "Hyper-V Virtual Ethernet Adapter", "Intel Ethernet"] {
            assert!(adapter(IF_TYPE_TUNNEL, driver).is_none());
            assert!(adapter(IF_TYPE_ETHERNET_CSMACD, driver).is_none());
        }
    }

    #[test]
    fn only_addressed_app_tunnels_are_shown_and_cannot_change_profiles() {
        let mut row = MIB_IF_ROW2 { Type: IF_TYPE_PROP_VIRTUAL, ..Default::default() };
        row.InterfaceLuid.Value = 7;
        for (dst, c) in row.Alias.iter_mut().zip("Office".encode_utf16()) {
            *dst = c;
        }
        for (dst, c) in row.Description.iter_mut().zip("WireGuard Tunnel".encode_utf16()) {
            *dst = c;
        }
        assert!(tunnel(&row).is_none());
        row.OperStatus = IfOperStatusUp;
        let candidate = tunnel(&row).unwrap();
        assert_eq!(candidate, (7, "Office".to_string()));
        row.Description.fill(0);
        assert!(tunnel(&row).is_none());
        let mut out = vec![Vpn { name: "OFFICE".into(), ..Default::default() }];
        add_tunnels(&mut out, vec![candidate.clone()], &HashSet::new());
        assert_eq!(out.len(), 1);
        add_tunnels(&mut out, vec![candidate, (7, "office".into())], &HashSet::from([7]));
        assert_eq!(out.len(), 2);
        assert!(!out[0].connected && !out[0].app);
        assert!(out[1].connected && out[1].app);
    }

    #[test]
    fn a_tunnel_needs_more_than_a_link_local_address() {
        let mut row = MIB_UNICASTIPADDRESS_ROW { DadState: IpDadStatePreferred, ValidLifetime: 300, ..Default::default() };
        row.Address.Ipv4.sin_family = AF_INET;
        for (bytes, expected) in [([0; 4], false), ([127, 0, 0, 1], false), ([169, 254, 10, 1], false), ([100, 64, 1, 2], true)] {
            row.Address.Ipv4.sin_addr.S_un.S_addr = u32::from_ne_bytes(bytes);
            assert_eq!(usable(&row), expected);
        }
        row.Address.Ipv6.sin6_family = AF_INET6;
        for (address, expected) in [("::", false), ("::1", false), ("fe80::1", false), ("fd00::2", true)] {
            row.Address.Ipv6.sin6_addr.u.Byte = address.parse::<Ipv6Addr>().unwrap().octets();
            assert_eq!(usable(&row), expected);
        }
        row.ValidLifetime = 0;
        assert!(!usable(&row));
    }

    #[test]
    fn personal_profiles_supplement_store_profiles_and_do_not_repeat_connections() {
        let item = |name: &str, connected| Vpn { name: name.into(), connected, app: false };
        let mut out = vec![item("Work", false), item("Store", true)];
        merge(&mut out, item("WORK", true));
        merge(&mut out, item("Home", false));
        merge(&mut out, item("Work", false));
        assert_eq!(out, [item("Work", true), item("Store", true), item("Home", false)]);
    }

    #[test]
    fn an_unlisted_vpn_needs_a_unique_connection_owned_by_this_user() {
        let mut c = RASCONNW::default();
        c.szEntryName[..4].copy_from_slice(&[87, 111, 114, 107]);
        c.szDeviceType[..3].copy_from_slice(&[86, 80, 78]);
        for flags in [0, RASCF_OwnerKnown, RASCF_OwnerMatch] {
            c.dwFlags = flags;
            assert!(own_vpn(&c).is_none());
        }
        c.dwFlags = RASCF_OwnerKnown | RASCF_OwnerMatch;
        assert_eq!(own_vpn(&c).as_deref(), Some("Work"));
        assert!(unlisted_connection(&[c], "work").is_some());
        assert!(unlisted_connection(&[c, c], "Work").is_none());
        assert!(unlisted_connection(&[c], "Personal").is_none());
        c.szEntryName[0] = b'.' as u16;
        assert!(own_vpn(&c).is_none());
        c.szEntryName[0] = b'W' as u16;
        c.szDeviceType.fill(0);
        assert!(own_vpn(&c).is_none());
    }

    #[test]
    fn equal_names_do_not_identify_another_users_connection() {
        let e = Entry { name: "VPN".into(), path: "personal.pbk".into(), id: GUID::from_u128(1) };
        let mut c = RASCONNW::default();
        c.szEntryName[..3].copy_from_slice(&[86, 80, 78]);
        assert!(!e.matches(&c));
        c.szPhonebook[..12].copy_from_slice(&e.path.encode_utf16().collect::<Vec<_>>());
        assert!(e.matches(&c));
        c.guidEntry = GUID::from_u128(2);
        assert!(!e.matches(&c));
        c.guidEntry = e.id;
        c.dwFlags = RASCF_OwnerKnown;
        assert!(!e.matches(&c));
        c.dwFlags |= RASCF_OwnerMatch;
        assert!(e.matches(&c));
    }

    #[test]
    fn custom_books_are_only_considered_once_for_unlisted_personal_vpns() {
        let vpn = |file: &str| {
            let mut c = RASCONNW { dwFlags: RASCF_OwnerKnown | RASCF_OwnerMatch, ..Default::default() };
            c.szEntryName[..4].copy_from_slice(&[87, 111, 114, 107]);
            c.szDeviceType[..3].copy_from_slice(&[86, 80, 78]);
            for (p, unit) in c.szPhonebook.iter_mut().zip(file.encode_utf16()) {
                *p = unit;
            }
            c
        };
        let path = r"C:\VPN\Personal.pbk";
        let c = vpn(path);
        let mut other = vpn(r"C:\other.pbk");
        other.dwFlags = RASCF_OwnerKnown;
        assert_eq!(extra_books(&[c, vpn(r"c:\vpn\personal.PBK"), other, vpn(r"\\server\vpn.pbk"), vpn("x.pbk"), vpn(r"C:\other.txt")], &[]), [path]);
        let known = Entry { name: "Work".into(), path: path.into(), id: GUID::zeroed() };
        assert!(extra_books(&[c], &[known]).is_empty());
    }

    #[test]
    #[ignore = "reads local Windows RAS lists without dialing"]
    fn windows_can_enumerate_phone_books_and_connections() {
        assert!(entries(None).is_some());
        assert!(connections().is_some());
        assert!(addressed().is_some());
    }
}
