//! Bluetooth devices: what each one is, and which of the batteries Windows knows belongs to it.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceKind {
    #[default]
    Other,
    Headphones,
    Speaker,
    Keyboard,
    Mouse,
    Gamepad,
    Phone,
}

impl DeviceKind {
    pub fn input(self) -> bool {
        matches!(self, Self::Keyboard | Self::Mouse | Self::Gamepad)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bluetooth {
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub kind: DeviceKind,
    /// Its number in Windows; 0 if it has none.
    pub container: u128,
    /// Whether it can be asked to connect. Whatever makes no sound decides that for itself.
    pub audio: bool,
}

/// One way a device is paired. Many are there twice, once for each sort of Bluetooth.
#[derive(Clone, Debug, Default)]
pub struct Paired {
    pub name: String,
    pub connected: bool,
    pub low_energy: bool,
    /// The same number on everything that belongs to one device; 0 if Windows does not know.
    pub container: u128,
    pub kind: DeviceKind,
}
/// A battery, with the name and the number of what it was found on.
#[derive(Clone, Debug, Default)]
pub struct Level {
    pub name: String,
    pub container: u128,
    pub percent: u8,
}

/// The kind of a device from the numbers it introduces itself with: its class, or its appearance with low energy.
pub fn kind(class: Option<(u16, u16)>, appearance: Option<u16>) -> DeviceKind {
    match class {
        Some((2, _)) => return DeviceKind::Phone,
        Some((4, 5 | 7 | 8 | 10)) => return DeviceKind::Speaker,
        Some((4, _)) => return DeviceKind::Headphones,
        // The upper two bits say keyboard or mouse. One that is both counts as a keyboard.
        Some((5, m)) if m & 0x10 != 0 => return DeviceKind::Keyboard,
        Some((5, m)) if m & 0x20 != 0 => return DeviceKind::Mouse,
        Some((5, m)) if matches!(m & 0xF, 1 | 2) => return DeviceKind::Gamepad,
        _ => {}
    }
    match appearance.unwrap_or(0) {
        0x040..=0x07F => DeviceKind::Phone,
        0x3C1 => DeviceKind::Keyboard,
        0x3C2 => DeviceKind::Mouse,
        0x3C3 | 0x3C4 => DeviceKind::Gamepad,
        0x840..=0x87F => DeviceKind::Speaker,
        0x940..=0x97F => DeviceKind::Headphones,
        _ => DeviceKind::Other,
    }
}

/// Every device once, those that are connected first. `sound` are the outputs and microphones that belong to one of them, and
/// whether each is there right now.
pub fn devices(paired: Vec<Paired>, levels: &[Level], sound: &[(u128, bool)]) -> Vec<Bluetooth> {
    // Group the physical endpoints first. A Classic headset can have a separate
    // LE endpoint for each ear, even when their names differ.
    let mut groups: Vec<Vec<Paired>> = vec![];
    for p in paired.into_iter().filter(|p| !p.name.is_empty()) {
        match groups.iter_mut().find(|g| p.container != 0 && g[0].container == p.container) {
            Some(g) => g.push(p),
            None => groups.push(vec![p]),
        }
    }
    // Some devices have a different number for each transport. Use a name
    // only when there is one unambiguous pair, never ahead of a container.
    for i in 0..groups.len() {
        let Some(first) = groups[i].first() else { continue };
        if !groups[i].iter().all(|p| p.low_energy == first.low_energy) {
            continue;
        }
        let mut others = groups.iter().enumerate().filter(|(j, g)| *j != i && g.iter().any(|p| p.name == first.name));
        let Some((j, g)) = others.next() else { continue };
        if j > i && others.next().is_none() && g.iter().all(|p| p.low_energy != first.low_energy) {
            let other = std::mem::take(&mut groups[j]);
            groups[i].extend(other);
        }
    }
    let mut all: Vec<_> = groups
        .into_iter()
        .filter(|g| !g.is_empty())
        .map(|ways| {
            let name = ways.iter().find(|p| !p.low_energy).unwrap_or(&ways[0]).name.clone();
            let connected = ways.iter().any(|p| p.connected);
            let kind = ways.iter().map(|p| p.kind).find(|k| *k != DeviceKind::Other).unwrap_or_default();
            (Bluetooth { name, connected, kind, ..Default::default() }, ways)
        })
        .collect();
    for (d, ways) in &mut all {
        let numbers = || ways.iter().map(|p| p.container).filter(|n| *n != 0);
        // A controller may have a headphone jack. A silent audio endpoint does
        // not disconnect the controller, nor can it connect it as a headset.
        if d.kind.input() {
            d.container = ways.iter().find(|p| p.connected && p.container != 0).map(|p| p.container).or(numbers().next()).unwrap_or(0);
            continue;
        }
        let ends: Vec<_> = sound.iter().filter(|e| numbers().any(|n| n == e.0)).collect();
        // The connect/disconnect command must go to the live transport.
        d.container = ends.iter().find(|e| e.1).or(ends.first()).map(|e| e.0).or(numbers().next()).unwrap_or(0);
        d.audio = !ends.is_empty();
        if d.audio {
            // Only the sound tells whether headphones are connected: the other half of them may stay with us without it.
            d.connected = ends.iter().any(|e| e.1);
        }
    }
    for (d, ways) in all.iter_mut().filter(|(d, _)| d.connected) {
        d.battery = levels.iter().filter(|l| l.percent <= 100 && l.container != 0 && ways.iter().any(|p| p.container == l.container)).map(|l| l.percent).min();
    }
    for l in levels.iter().filter(|l| l.percent <= 100) {
        // Some are only known by a name that begins like that of the device.
        let at = || {
            // A stale battery of a disconnected device must not be assigned to
            // another one of the same model. Consider both Classic and LE names.
            if l.container != 0 && all.iter().any(|(_, ways)| ways.iter().any(|p| p.container == l.container)) {
                return None;
            }
            let name = l.name.trim().to_lowercase();
            let mut best = None;
            let mut longest = 0;
            for (i, (d, ways)) in all.iter().enumerate().filter(|(_, (d, _))| d.connected) {
                for way in ways {
                    let prefix = way.name.trim().to_lowercase();
                    if prefix.is_empty() || !name.starts_with(&prefix) {
                        continue;
                    }
                    if prefix.len() > longest {
                        longest = prefix.len();
                        best = d.battery.is_none().then_some(i);
                    } else if prefix.len() == longest && best != Some(i) {
                        best = None;
                    }
                }
            }
            best
        };
        if let Some(i) = at() {
            all[i].0.battery = Some(l.percent);
        }
    }
    let mut all: Vec<Bluetooth> = all.into_iter().map(|(d, _)| d).collect();
    all.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    all
}

impl Bluetooth {
    pub fn alert_key(&self) -> String {
        if self.container == 0 {
            format!("name:{}", self.name.to_lowercase())
        } else {
            format!("bt:{:032x}", self.container)
        }
    }
}

/// Do not report every percentage point, reconnect or transient missing reading.
#[derive(Default)]
pub struct LowBatteries(std::collections::HashSet<String>);

impl LowBatteries {
    pub fn forget(&mut self, id: u128) {
        if id != 0 {
            self.0.remove(&format!("bt:{id:032x}"));
        }
    }

    pub fn observe<'a>(&mut self, devices: &'a [Bluetooth]) -> Vec<(&'a str, u8)> {
        self.observe_all(devices, &[], &[])
    }

    pub fn observe_all<'a>(&mut self, devices: &'a [Bluetooth], hub: &'a [Receiver], muted: &[String]) -> Vec<(&'a str, u8)> {
        let mut low = vec![];
        let native = devices.iter().filter(|d| d.connected).filter_map(|d| Some((d.alert_key(), d.name.as_str(), d.battery?, false)));
        let receivers = hub.iter().filter(|d| !d.asleep).map(|d| (d.alert_key.clone(), d.name.as_str(), d.percent, d.charging));
        for (key, name, value, charging) in native.chain(receivers).filter(|(_, _, v, _)| *v <= 100) {
            if value > crate::config::Status::LOW + 5 {
                self.0.remove(&key);
            } else if !charging && value <= crate::config::Status::LOW && !muted.contains(&key) && self.0.insert(key) {
                low.push((name, value));
            }
        }
        low.sort_by_key(|(_, v)| *v);
        low
    }
}

/// BatteryHub receivers are readings, not paired devices: no connect or unpair action.
#[derive(Debug, PartialEq)]
pub struct Receiver {
    pub alert_key: String,
    pub name: String,
    pub via: String,
    pub kind: DeviceKind,
    pub percent: u8,
    pub charging: bool,
    pub asleep: bool,
    pub measured_at: Option<i64>,
}

/// One snapshot from batteryhub-json. Windows already supplies the Bluetooth rows.
pub fn receivers(bytes: &[u8], now: i64) -> Option<Vec<Receiver>> {
    let rows: Vec<serde_json::Value> = serde_json::from_slice(bytes).ok()?;
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for row in &rows {
        let text = |key: &str| row[key].as_str().unwrap_or_default().trim();
        let (key, name, via) = (text("key"), text("name"), text("via"));
        if row["connected"] != true || key.is_empty() || name.is_empty() || via.to_ascii_lowercase().contains("bluetooth") {
            continue;
        }
        let Some(percent) = row["percent"].as_u64().filter(|&v| v <= 100) else { continue };
        let measured_at = row["measuredAt"].as_i64().filter(|&t| t > 0 && t <= now);
        if !seen.insert(key) {
            continue;
        }
        let kind = match text("kind") {
            "mouse" => DeviceKind::Mouse,
            "gamepad" => DeviceKind::Gamepad,
            "keyboard" => DeviceKind::Keyboard,
            "headset" => DeviceKind::Headphones,
            "phone" => DeviceKind::Phone,
            _ => DeviceKind::Other,
        };
        let stale = measured_at.zip(row["graceSec"].as_i64()).is_some_and(|(t, grace)| grace > 0 && now - t > grace);
        out.push(Receiver {
            alert_key: format!("hub:{key}"),
            name: name.split_whitespace().collect::<Vec<_>>().join(" "),
            via: via.into(),
            kind,
            percent: percent as u8,
            charging: row["charging"] == true,
            asleep: row["asleep"] == true || stale,
            measured_at,
        });
    }
    Some(out)
}

pub struct Charge<'a> {
    pub name: &'a str,
    pub kind: DeviceKind,
    pub percent: u8,
    pub charging: bool,
}

pub fn combined<'a>(devices: &'a [Bluetooth], receivers: &'a [Receiver]) -> Vec<Charge<'a>> {
    let mut all: Vec<_> = rings(devices).into_iter().map(|(d, percent)| Charge { name: &d.name, kind: d.kind, percent, charging: false }).collect();
    for d in receivers.iter().filter(|d| !d.asleep) {
        all.push(Charge { name: &d.name, kind: d.kind, percent: d.percent, charging: d.charging });
        if all.len() > 3 {
            let fullest = all.iter().enumerate().max_by_key(|(_, c)| (c.charging, c.percent)).unwrap().0;
            all.remove(fullest);
        }
    }
    all
}

/// Those with a ring on the bar. There is room for three, and what is nearly empty matters most.
pub fn rings(devices: &[Bluetooth]) -> Vec<(&Bluetooth, u8)> {
    let mut all: Vec<_> = devices.iter().filter(|d| d.connected).filter_map(|d| Some((d, d.battery?))).collect();
    while all.len() > 3 {
        let fullest = (0..all.len()).max_by_key(|i| all[*i].1).unwrap_or(0);
        all.remove(fullest);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn battery_hub_keeps_sleeping_receivers_out_of_the_live_rings() {
        let data = br#"[
            {"key":"compx:atk10c9","name":"ATK A9 Plus","via":"2.4 GHz receiver","kind":"mouse","connected":true,"percent":70,"measuredAt":100,"graceSec":1800},
            {"key":"compx:atk10c9","name":"ATK","connected":true,"percent":20},
            {"key":"pad","name":"8BitDo","kind":"gamepad","connected":true,"percent":5,"measuredAt":null},
            {"key":"keyboard","name":"Keys","connected":true,"percent":0,"charging":true},
            {"key":"stored","name":"Headset","connected":true,"percent":1,"asleep":true},
            {"key":"bt","name":"Bluetooth pad","via":"Bluetooth LE","connected":true,"percent":42},
            {"key":"gone","name":"Gone","connected":false,"percent":2},
            {"key":"invalid","name":"Bad","connected":true,"percent":255},
            {"key":"unknown","name":"Missing","connected":true}
        ]"#;
        let hub = receivers(data, 150).unwrap();
        assert_eq!(hub.len(), 4);
        assert_eq!(hub[0].kind, DeviceKind::Mouse);
        assert_eq!(hub[1].kind, DeviceKind::Gamepad);
        assert_eq!(combined(&[], &hub).iter().map(|r| r.percent).collect::<Vec<_>>(), [70, 5, 0]);
        let native = [Bluetooth { connected: true, battery: Some(40), ..Default::default() }];
        assert_eq!(combined(&native, &hub).iter().map(|r| r.percent).collect::<Vec<_>>(), [40, 70, 5]);
        assert!(receivers(data, 1901).unwrap()[0].asleep);
        let mut low = LowBatteries::default();
        let pad = Bluetooth { name: "8BitDo".into(), connected: true, battery: Some(14), container: 23, ..Default::default() };
        assert_eq!(low.observe_all(std::slice::from_ref(&pad), &hub, &[pad.alert_key()]), [("8BitDo", 5)]);
        assert_eq!(low.observe_all(&[pad], &hub, &[]), [("8BitDo", 14)]);
        let mut hub = hub;
        hub[1].percent = 27;
        hub[1].charging = true;
        assert!(low.observe_all(&[], &hub, &[]).is_empty());
        hub[1].percent = 4;
        hub[1].charging = false;
        assert!(low.observe_all(&[], &hub, &["hub:pad".into()]).is_empty());
        assert_eq!(low.observe_all(&[], &hub, &[]), [("8BitDo", 4)]);
        assert!(receivers(b"[]", 100).unwrap().is_empty());
        assert!(receivers(b"not json", 100).is_none());
    }
    #[test]
    fn device_warnings_survive_reconnections_until_charged_or_unpaired() {
        let mut low = LowBatteries::default();
        let pad = |container, connected, battery| Bluetooth { name: "Pad".into(), connected, battery, container, ..Default::default() };
        assert_eq!(low.observe(&[pad(1, true, Some(20)), pad(2, true, Some(5))]), [("Pad", 5), ("Pad", 20)]);
        for (on, v) in [(false, Some(90)), (true, None), (true, Some(25)), (true, Some(12)), (true, Some(26))] {
            assert!(low.observe(&[pad(1, on, v)]).is_empty());
        }
        assert_eq!(low.observe(&[pad(1, true, Some(9)), pad(2, true, Some(4))]), [("Pad", 9)]);
        low.forget(2);
        assert_eq!(low.observe(&[pad(2, true, Some(4))]), [("Pad", 4)]);
    }
    fn paired(name: &str, container: u128, low_energy: bool, connected: bool) -> Paired {
        Paired { name: name.into(), container, low_energy, connected, kind: DeviceKind::Other }
    }
    fn level(name: &str, container: u128, percent: u8) -> Level {
        Level { name: name.into(), container, percent }
    }
    fn found(paired: Vec<Paired>, levels: &[Level]) -> Vec<(String, bool, Option<u8>)> {
        devices(paired, levels, &[]).into_iter().map(|d| (d.name, d.connected, d.battery)).collect()
    }
    #[test]
    fn numbers_say_what_a_device_is() {
        assert_eq!([kind(Some((4, 1)), None), kind(Some((4, 6)), None), kind(Some((4, 5)), None)], [DeviceKind::Headphones, DeviceKind::Headphones, DeviceKind::Speaker]);
        assert_eq!(
            [kind(Some((5, 0x10)), None), kind(Some((5, 0x20)), None), kind(Some((5, 0x30)), None), kind(Some((5, 2)), None)],
            [DeviceKind::Keyboard, DeviceKind::Mouse, DeviceKind::Keyboard, DeviceKind::Gamepad]
        );
        assert_eq!(
            [kind(None, Some(0x3C2)), kind(Some((0, 0)), Some(0x941)), kind(None, Some(0x3C4)), kind(None, None)],
            [DeviceKind::Mouse, DeviceKind::Headphones, DeviceKind::Gamepad, DeviceKind::Other]
        );
    }
    #[test]
    fn a_device_paired_both_ways_is_one() {
        let v = found(vec![paired("Buds", 7, false, false), paired("LE_Buds", 7, true, true), paired("Pen", 0, false, true), paired("Pen", 0, true, false)], &[]);
        assert_eq!(v, [("Buds".into(), true, None), ("Pen".into(), true, None)]);
        let two = found(vec![paired("Pad", 1, false, true), paired("Pad", 2, false, true)], &[level("Pad", 2, 40), level("Pad", 1, 90)]);
        assert_eq!(two, [("Pad".into(), true, Some(90)), ("Pad".into(), true, Some(40))], "two of the same model");
    }
    #[test]
    fn both_ears_share_one_row_and_the_lower_charge() {
        let mut paired = vec![paired("Buds", 2, false, true), paired("Buds", 1, true, true), paired("Right", 1, true, true), paired("Buds", 1, false, true)];
        let mut levels = [level("Buds", 0, 1), level("Left", 1, 34), level("Right", 1, 72), level("Other", 1, 255)];
        for _ in 0..2 {
            let v = devices(paired.clone(), &levels, &[]);
            assert_eq!(v.len(), 2);
            assert_eq!(v.iter().find(|d| d.container == 1).unwrap().battery, Some(34));
            assert_eq!(v.iter().find(|d| d.container == 2).unwrap().battery, None);
            paired.reverse();
            levels.reverse();
        }
    }
    #[test]
    fn a_battery_finds_its_device() {
        let all = || vec![paired("Desk", 0, false, true), paired("Desk Mouse", 0, true, true), paired("Headphones", 5, false, true), paired("Old", 6, false, false)];
        let v = found(all(), &[level("Desk Mouse HID", 0, 30), level("Anything Hands-Free", 5, 80), level("Old", 6, 50), level("Desk", 0, 255)]);
        assert_eq!(v, [("Desk".into(), true, None), ("Desk Mouse".into(), true, Some(30)), ("Headphones".into(), true, Some(80)), ("Old".into(), false, None)]);
        let dual = vec![paired("Keys", 2, false, true), paired("LE Keys", 2, true, true)];
        assert_eq!(found(dual, &[level("le KEYS Battery", 0, 0)])[0].2, Some(0));
        let twins = vec![paired("Pad", 1, false, true), paired("Pad", 2, false, true), paired("Pad", 3, false, false)];
        let levels = [level("Pad", 1, 80), level("Pad", 0, 70), level("Pad", 3, 10)];
        assert_eq!(found(twins, &levels), [("Pad".into(), true, Some(80)), ("Pad".into(), true, None), ("Pad".into(), false, None)]);
    }
    #[test]
    fn a_controller_does_not_go_away_when_the_headphone_jack_is_empty() {
        for kind in [DeviceKind::Gamepad, DeviceKind::Mouse, DeviceKind::Keyboard] {
            let pad = Paired { kind, ..paired("Controller", 4, true, true) };
            let v = devices(vec![pad], &[level("", 4, 26)], &[(4, false)]);
            assert!(!v[0].audio);
            assert_eq!(rings(&v), [(&v[0], 26)]);
        }
    }
    #[test]
    fn headphones_are_connected_when_their_sound_is() {
        // Paired both ways, and one of them stays connected without any sound. The others have a number for each way.
        let all = vec![paired("Buds", 1, false, false), paired("Buds", 1, true, true), paired("Mouse", 2, true, true), paired("Big", 3, true, false), paired("Big", 4, false, true)];
        let v = devices(all, &[], &[(1, false), (1, false), (3, false), (4, false), (4, true), (0, true)]);
        assert_eq!(v.iter().map(|d| (d.container, d.audio, d.connected)).collect::<Vec<_>>(), [(4, true, true), (2, false, true), (1, true, false)]);
    }
    #[test]
    fn three_rings_at_most_and_never_without_the_emptiest() {
        let d = |name: &str, connected, battery| Bluetooth { name: name.into(), connected, battery, ..Default::default() };
        let all = [d("a", true, Some(90)), d("b", true, Some(12)), d("c", true, None), d("d", true, Some(100)), d("e", true, Some(50)), d("f", false, Some(1))];
        assert_eq!(rings(&all).iter().map(|(d, v)| (d.name.as_str(), *v)).collect::<Vec<_>>(), [("a", 90), ("b", 12), ("e", 50)]);
    }
}
