//! The VPN connections that are set up in Windows: which there are, and connecting them.
use crate::util::text;
use windows::core::{Interface, Result, GUID, HSTRING};
use windows::Networking::Vpn::*;
use windows::Win32::NetworkManagement::Rras::*;

pub const PAGE: &str = "ms-settings:network-vpn";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vpn {
    pub name: String,
    pub connected: bool,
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
        Some(Vpn { name: p.ProfileName().ok()?.to_string(), connected: state == Ok(VpnManagementConnectionStatus::Connected) })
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
    let book = phone_book();
    let readable = available && book.is_some();
    let active = connections().unwrap_or_default();
    for entry in book.into_iter().flatten() {
        let connected = active.iter().any(|c| entry.matches(c));
        merge(&mut out, Vpn { name: entry.name, connected });
    }
    // A live system VPN can be absent from both profile lists. Do not
    // mistake a similarly named Store profile for that connection.
    for name in active.iter().filter_map(own_vpn) {
        if !out.iter().any(|v| v.name.eq_ignore_ascii_case(&name)) {
            out.push(Vpn { name, connected: true });
        }
    }
    (readable || !out.is_empty()).then_some(out)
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
    let mut choices = phone_book().into_iter().flatten().filter(|e| e.name.eq_ignore_ascii_case(name));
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

fn entries() -> Option<Vec<RASENTRYNAMEW>> {
    let first = RASENTRYNAMEW { dwSize: size_of::<RASENTRYNAMEW>() as u32, ..Default::default() };
    records(first, |buf, bytes, n| unsafe { RasEnumEntriesW(None, None, Some(buf), bytes, n) })
}

fn phone_book() -> Option<Vec<Entry>> {
    let one = |item: RASENTRYNAMEW| {
        let name = text(&item.szEntryName);
        let path = text(&item.szPhonebookPath);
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
    for item in entries()? {
        match one(item) {
            Some(Some(entry)) => out.push(entry),
            Some(None) => {}
            None => readable = false,
        }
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
    fn personal_profiles_supplement_store_profiles_and_do_not_repeat_connections() {
        let item = |name: &str, connected| Vpn { name: name.into(), connected };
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
    #[ignore = "reads local Windows RAS lists without dialing"]
    fn windows_can_enumerate_phone_books_and_connections() {
        assert!(entries().is_some());
        assert!(connections().is_some());
    }
}
