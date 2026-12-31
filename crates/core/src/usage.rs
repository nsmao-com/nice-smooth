//! How much of an AI plan is used up, read from what the tools leave on this PC.
use crate::config::{Ai, Number, Seat};
use crate::date::{Date, DAY};
use serde_json::Value;
use std::collections::BTreeMap;

pub mod history;
pub mod magpie;
pub mod opencode;

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// Unix seconds for this individual reading; zero inherits the account timestamp.
    pub seen: i64,
    /// What is limited, when it is not simply everything: a model, a feature.
    pub label: String,
    /// Per cent.
    pub used: f32,
    /// Unix seconds; 0 when nobody said.
    pub resets_at: i64,
    pub length: i64,
}

/// One account somewhere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Stays the same from one reading to the next, whoever did the reading.
    pub id: String,
    pub name: String,
    /// Whose service it is; may be the same as the name.
    pub maker: String,
    pub windows: Vec<Window>,
    /// Custom reports can assign named limits to bar slots by position.
    pub file_order: bool,
    /// Additional pools and totals, shown in the panel but not used for alerts or rings.
    pub extras: Vec<Window>,
    /// Already formatted with its currency. Never a percentage.
    pub balance: String,
    /// Calendar amounts from a custom source, not a history of percentages.
    pub daily: Daily,
    /// When the numbers were written, Unix seconds.
    pub seen: i64,
    /// How often a limit can still be reset by hand.
    pub spare: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Daily {
    values: BTreeMap<Date, f64>,
    unit: String,
}

fn currency(account: &Value) -> String {
    ["currency", "unit"].into_iter().filter_map(|key| account[key].as_str()).find(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_alphabetic())).unwrap_or_default().to_ascii_uppercase()
}

impl Daily {
    fn read(account: &Value) -> Self {
        let Some(days) = account["days"].as_object() else { return Self::default() };
        let mut values = BTreeMap::new();
        for (key, value) in days {
            let Some(date) = Date::parse(key).filter(|d| key.len() == 10 && d.key() == *key) else { continue };
            let Some(amount) = value.as_f64().filter(|v| v.is_finite() && *v >= 0.) else { continue };
            values.insert(date, amount);
            if values.len() > 366 {
                values.pop_first();
            }
        }
        Self { values, unit: currency(account) }
    }

    /// Start at the first reading inside the fortnight, leaving missing days
    /// distinguishable from a measured zero. Use the user's local date.
    pub fn recent(&self, today: Date) -> Vec<(Date, Option<f64>)> {
        if self.values.is_empty() {
            return vec![];
        }
        let Some((&first, _)) = self.values.range(today.add(-13)..=today).next() else { return vec![] };
        (0..=today.days() - first.days())
            .map(|i| {
                let date = first.add(i);
                (date, self.values.get(&date).copied())
            })
            .collect()
    }
    pub fn amount(&self, n: f64) -> String {
        if self.unit.is_empty() {
            n.to_string()
        } else if n > 0. && n < 0.01 {
            format!("{n} {}", self.unit)
        } else {
            format!("{n:.2} {}", self.unit)
        }
    }
}

/// Something worth telling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    NearlyOut,
    Fresh,
}
const NEARLY: f32 = 90.0;

/// What happened between two readings of the same limit, in per cent.
pub fn turn(was: f32, is: f32) -> Option<Turn> {
    match (was >= NEARLY, is >= NEARLY) {
        (false, true) => Some(Turn::NearlyOut),
        (true, false) if is < was / 2.0 => Some(Turn::Fresh),
        _ => None,
    }
}

impl Window {
    fn read_at(&self, account: i64) -> i64 {
        if self.seen > 0 {
            self.seen
        } else {
            account
        }
    }
    /// The window as of `now`: after its reset nothing is used.
    pub fn current(&self, now: i64) -> Window {
        let over = self.resets_at > 0 && now >= self.resets_at;
        Window { used: if over { 0.0 } else { self.used }, ..self.clone() }
    }
    /// How much of its time has gone by, 0–1.
    pub fn gone(&self, now: i64) -> Option<f32> {
        let left = self.resets_at - now;
        (self.length > 0 && left > 0 && left <= self.length).then_some(1.0 - left as f32 / self.length as f32)
    }
    /// In how many seconds it will be used up, if things go on like this and that is before the reset.
    pub fn runs_out(&self, now: i64) -> Option<i64> {
        let left = self.resets_at - now;
        let gone = self.length - left;
        // The first moments of a window say little about the rest.
        if left <= 0 || gone <= self.length / 20 || self.used <= 1.0 {
            return None;
        }
        let empty = ((100.0 - self.used) * gone as f32 / self.used) as i64;
        (empty < left).then_some(empty.max(0))
    }
}

impl Plan {
    /// A cached gateway window past its reset is unknown, not a full allowance.
    pub fn available(&self, w: &Window, now: i64) -> bool {
        w.resets_at == 0 || w.resets_at > now || !["magpie:", "gemini:", "opencode:", "opencode-go:", "muse:"].iter().any(|prefix| self.id.starts_with(prefix))
    }

    /// The one number that stands for the whole plan.
    pub fn main(&self, which: Number, now: i64) -> Option<Window> {
        // A limit on everything says more than one on a single model.
        let named = self.windows.iter().all(|w| !w.label.is_empty());
        let mut from = self.windows.iter().filter(|w| (named || w.label.is_empty()) && self.available(w, now)).map(|w| w.current(now));
        match which {
            Number::Fullest => from.max_by(|a, b| a.used.total_cmp(&b.used)),
            Number::Session if self.file_order && named => from.next(),
            Number::Week if self.file_order && named => {
                let first = from.next();
                from.next().or(first)
            }
            Number::Session => from.min_by_key(|w| w.length),
            Number::Week => from.min_by_key(|w| (w.length - 7 * DAY).abs()),
        }
    }
}

/// New accounts keep discovery order behind the saved ones. Decide which
/// three services appear on the bar after applying the user's order.
fn positions<'a>(cfg: &'a Ai, plans: &'a [Plan]) -> impl Iterator<Item = (usize, &'a Plan, Seat)> {
    let mut ordered: Vec<_> = plans.iter().enumerate().collect();
    if !cfg.order.is_empty() {
        ordered.sort_by_key(|(_, p)| cfg.order.iter().position(|id| *id == p.id).unwrap_or(usize::MAX));
    }
    let mut makers: Vec<&str> = vec![];
    ordered.into_iter().map(move |(i, p)| {
        let first = !makers.contains(&p.maker.as_str());
        if first {
            makers.push(&p.maker);
        }
        let seat = cfg.accounts.get(&p.id).copied().unwrap_or(if first && makers.len() <= 3 { Seat::Bar } else { Seat::Panel });
        (i, p, seat)
    })
}

pub fn placed<'a>(cfg: &'a Ai, plans: &'a [Plan]) -> impl Iterator<Item = (&'a Plan, Seat)> {
    positions(cfg, plans).map(|(_, p, seat)| (p, seat))
}

/// Seats in input order for callers that iterate the original readings.
pub fn seats(cfg: &Ai, plans: &[Plan]) -> Vec<Seat> {
    let mut seats = vec![Seat::Panel; plans.len()];
    for (i, _, seat) in positions(cfg, plans) {
        seats[i] = seat;
    }
    seats
}

/// Keep the newest account metadata, but compare independent limits by their own
/// timestamps. A partial report must not erase a still-live session.
pub fn merge(all: Vec<Plan>) -> Vec<Plan> {
    let mut groups: Vec<Vec<Plan>> = vec![];
    for p in all {
        match groups.iter_mut().find(|g| g[0].id == p.id) {
            Some(g) => g.push(p),
            None => groups.push(vec![p]),
        }
    }
    groups
        .into_iter()
        .map(|mut group| {
            group.sort_by_key(|p| std::cmp::Reverse(p.seen));
            let mut reports = group.into_iter();
            let mut plan = reports.next().unwrap();
            for older in reports {
                // Match repeated labels by occurrence, just as history::key does.
                let mut matched = vec![false; plan.windows.len()];
                for mut other in older.windows {
                    let at = other.read_at(older.seen);
                    other.seen = at;
                    let same = plan.windows.iter().zip(&matched).position(|(w, taken)| !taken && w.label == other.label && w.length == other.length);
                    if let Some(i) = same {
                        matched[i] = true;
                        let w = &mut plan.windows[i];
                        if at > w.read_at(plan.seen) {
                            std::mem::swap(w, &mut other);
                        }
                        if w.resets_at == 0 && other.resets_at > w.read_at(plan.seen) {
                            w.resets_at = other.resets_at;
                        }
                    } else if other.resets_at > plan.seen {
                        plan.windows.push(other);
                    }
                }
            }
            plan
        })
        .collect()
}

fn num(v: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| v.get(k)).and_then(|x| x.as_f64().or_else(|| x.as_str()?.parse().ok())).filter(|n| n.is_finite())
}

/// Percentages are drawn as f32; a finite f64 can still overflow that type.
fn percentage(v: &Value, keys: &[&str]) -> Option<f32> {
    num(v, keys).map(|n| n as f32).filter(|n| n.is_finite())
}
/// Whole seconds, within reason: what is read may be anything.
fn secs(n: f64) -> i64 {
    n.clamp(0.0, 1e11) as i64
}
fn length(minutes: Option<f64>) -> i64 {
    secs(minutes.unwrap_or(0.0) * 60.0)
}
/// A moment as Unix seconds, or written out: `2026-12-26T17:50:51.000Z`.
fn moment(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_f64() {
        // Some count in thousandths.
        return Some(secs(if n > 1e11 { n / 1000.0 } else { n }));
    }
    let s = v.as_str()?;
    let day = Date::parse(s.get(..10)?)?;
    let part = |r: std::ops::Range<usize>| s.get(r).and_then(|x| x.parse::<i64>().ok());
    let mut t = day.days() * DAY;
    if s.len() > 10 {
        // In 12:30+05:30 the digits at 17..19 belong to the offset.
        let seconds = if s.as_bytes().get(16) == Some(&b':') { part(17..19)? } else { 0 };
        t += part(11..13)? * 3600 + part(14..16)? * 60 + seconds;
    }
    // ISO 8601 extended (+05:30) or basic (+0530, as emitted by %z).
    if let Some(i) = s.rfind(['+', '-']).filter(|i| *i >= 16) {
        let zone = &s[i + 1..];
        let hour = zone.get(..2)?;
        let minute = zone[2..].strip_prefix(':').unwrap_or(&zone[2..]);
        if minute.len() != 2 || !hour.bytes().chain(minute.bytes()).all(|b| b.is_ascii_digit()) {
            return None;
        }
        let (h, m) = (hour.parse::<i64>().ok()?, minute.parse::<i64>().ok()?);
        if h >= 24 || m >= 60 {
            return None;
        }
        let away = h * 3600 + m * 60;
        t -= if s.as_bytes()[i] == b'-' { -away } else { away };
    }
    Some(t)
}

/// Only the selected account, or the sole enabled one when no choice was
/// recorded. A missing quota is not permission to display a different account.
pub fn gemini_account(index: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Entry {
        id: String,
        #[serde(default)]
        disabled: bool,
        #[serde(default)]
        banned: bool,
    }
    #[derive(serde::Deserialize)]
    struct Index {
        current_account_id: Option<String>,
        #[serde(default)]
        accounts: Vec<Entry>,
    }
    let index: Index = serde_json::from_str(index).ok()?;
    let active = index.current_account_id.filter(|s| !s.is_empty());
    let id = if index.accounts.is_empty() {
        active?
    } else {
        let mut choices = index.accounts.into_iter().filter(|a| !a.disabled && !a.banned && active.as_ref().is_none_or(|id| *id == a.id));
        let first = choices.next()?;
        choices.next().is_none().then_some(first.id)?
    };
    // The ID becomes one Windows file stem; no path, device or stream names.
    if !(1..=128).contains(&id.len()) || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_') {
        return None;
    }
    let name = id.to_ascii_uppercase();
    let device = matches!(name.as_str(), "CON" | "AUX" | "NUL" | "PRN") || name.len() == 4 && (name.starts_with("COM") || name.starts_with("LPT")) && name.as_bytes()[3].is_ascii_digit();
    (!device).then_some(id)
}

/// Ignore the sign-in fields entirely. Session and week can be refreshed
/// independently and may share a group with non-Gemini buckets.
pub fn gemini(json: &str, id: &str, modified: i64) -> Option<Plan> {
    #[derive(serde::Deserialize)]
    struct Account {
        id: Option<String>,
        quota: Value,
        #[serde(default)]
        disabled: bool,
        #[serde(default)]
        banned: bool,
    }
    let account: Account = serde_json::from_str(json).ok()?;
    let q = account.quota;
    if account.disabled || account.banned || account.id.is_some_and(|s| s != id) || q["is_forbidden"] == true {
        return None;
    }
    let seen = moment(&q["last_updated"]).filter(|s| *s > 0).unwrap_or(modified);
    let mut periods = BTreeMap::<i64, Window>::new();
    for group in q["quota_groups"].as_array().into_iter().flatten() {
        let named = group["display_name"].as_str().is_some_and(|s| s.to_ascii_lowercase().contains("gemini"));
        for bucket in group["buckets"].as_array().into_iter().flatten() {
            let key = bucket["bucket_id"].as_str().unwrap_or_default().to_ascii_lowercase();
            if !key.starts_with("gemini") && !(named && key.is_empty()) {
                continue;
            }
            let period = match bucket["window"].as_str().unwrap_or_default().to_ascii_lowercase().as_str() {
                "5h" => 5 * 3600,
                "weekly" => 7 * DAY,
                "" if key.ends_with("-5h") => 5 * 3600,
                "" if key.ends_with("-weekly") => 7 * DAY,
                _ => continue,
            };
            let Some(left) = num(bucket, &["remaining_fraction"]).filter(|n| (0.0..=1.0).contains(n)) else { continue };
            let at = moment(&bucket["observed_at"]).filter(|t| *t > 0).unwrap_or(seen);
            if periods.get(&period).is_some_and(|old| old.seen >= at) {
                continue;
            }
            periods.insert(period, Window { seen: at, label: String::new(), length: period, used: ((1. - left) * 100.) as f32, resets_at: moment(&bucket["reset_time"]).unwrap_or(0) });
        }
    }
    let mut windows: Vec<_> = periods.into_values().collect();
    if windows.is_empty() {
        // Older caches only have per-model remaining percentages. Keep the
        // model name rather than inventing a five-hour or weekly reset.
        let model = |m: &Value| {
            let name = m["name"].as_str()?.trim();
            if !name.to_ascii_lowercase().starts_with("gemini") || name.len() > 96 || name.contains(char::is_control) {
                return None;
            }
            let left = percentage(m, &["percentage"]).filter(|p| (0.0..=100.0).contains(p))?;
            Some(Window { label: name.into(), used: 100. - left, length: 0, seen, resets_at: moment(&m["reset_time"]).unwrap_or(0) })
        };
        windows.push(q["models"].as_array()?.iter().filter_map(model).max_by(|a, b| a.used.total_cmp(&b.used))?);
    }
    let seen = windows.iter().map(|w| w.seen).max()?;
    Some(Plan { id: format!("gemini:{id}"), name: "Gemini".into(), maker: "Gemini".into(), windows, seen, ..Default::default() })
}

/// Muse reports percentages already, but uses milliseconds for both timestamps.
pub fn muse(bytes: &[u8], now: i64) -> Option<Plan> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    if v["schemaVersion"] != 1 {
        return None;
    }
    let a = v.get("allowance")?;
    let seen = a["asOfMs"].as_i64().map(|t| t / 1000).filter(|t| *t > 0).unwrap_or(now).min(now);
    let read = |key: &str, default| {
        let w = a.get(key)?;
        let used = w["usedPercent"].as_f64().filter(|u| (0.0..=100.0).contains(u))? as f32;
        let resets_at = w["resetsAtMs"].as_i64()? / 1000;
        let length = w["windowDurationMins"].as_i64().filter(|n| *n > 0).and_then(|n| n.checked_mul(60)).unwrap_or(default);
        (resets_at > now).then(|| Window { seen, label: String::new(), used, resets_at, length })
    };
    let windows: Vec<_> = [read("window", 5 * 3600), read("weekly", 7 * DAY)].into_iter().flatten().collect();
    (!windows.is_empty()).then(|| Plan { id: "muse:cli".into(), name: "Muse Code".into(), maker: "Muse".into(), windows, seen, ..Default::default() })
}

#[test]
fn muse_windows_expire_independently() {
    let json = br#"{"schemaVersion":1,"allowance":{"asOfMs":600000,"window":{"usedPercent":12,"resetsAtMs":700000},"weekly":{"usedPercent":3.5,"resetsAtMs":900000000}}}"#;
    let p = muse(json, 600).unwrap();
    assert_eq!(p.seen, 600);
    let session = p.main(Number::Session, 600).unwrap();
    assert_eq!((session.used, session.resets_at, session.length), (12., 700, 18000));
    assert_eq!(p.main(Number::Week, 600).unwrap().used, 3.5);
    assert_eq!(p.main(Number::Fullest, 700).unwrap().used, 3.5);
    assert!(p.main(Number::Fullest, 900000).is_none());
    assert!(muse(json, 900000).is_none());
    let partial = br#"{"schemaVersion":1,"allowance":{"asOfMs":800000,"window":{"usedPercent":101,"resetsAtMs":700000},"weekly":{"usedPercent":0,"resetsAtMs":900000000,"windowDurationMins":60}}}"#;
    let p = muse(partial, 600).unwrap();
    assert_eq!((p.windows.len(), p.windows[0].length, p.seen), (1, 3600, 600));
    assert!(muse(br#"{"schemaVersion":1,"allowance":{"window":{"usedPercent":22}}}"#, 600).is_none());
}

/// What Claude Code passes to a status line command on stdin.
pub fn claude(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let limits = v.get("rate_limits")?;
    let win = |k: &str, length: i64| {
        let w = limits.get(k)?;
        Some(Window { seen: 0, label: String::new(), used: percentage(w, &["used_percentage"])?, resets_at: secs(num(w, &["resets_at"])?), length })
    };
    let windows: Vec<_> = [win("five_hour", 5 * 3600), win("seven_day", 7 * DAY)].into_iter().flatten().collect();
    (!windows.is_empty()).then(|| Plan { id: "claude".into(), name: "Claude".into(), maker: "Claude".into(), windows, seen, ..Default::default() })
}

/// The time of a session file says little: what was written last can be about something else, and Windows may still show an
/// older time than what is in it already. So the readings themselves are compared.
pub fn newest_codex<T>(files: &[(i64, T)], signed_in: Option<i64>, read: impl Fn(&T) -> Option<Vec<u8>>) -> Option<Plan> {
    let mut best: Option<Plan> = None;
    for (at, file) in files {
        let Some(bytes) = read(file) else { continue };
        // File timestamps alone cannot establish which side of a sign-in a reading belongs to.
        let fallback = if signed_in.is_some() { 0 } else { *at };
        let Some(plan) = codex(&String::from_utf8_lossy(&bytes), fallback) else { continue };
        if signed_in.is_some_and(|t| plan.seen <= t) {
            continue;
        }
        if best.as_ref().is_none_or(|p| p.seen < plan.seen) {
            best = Some(plan);
        }
    }
    best
}
/// The history the Claude app keeps of the limits of the plan. It does not say when they start over, so a limit counts as over once all
/// of its time has gone by since.
pub fn claude_app(json: &str, now: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let (seen, last) = v.get("samples")?.as_array()?.iter().filter_map(|s| Some((secs(num(s, &["t"])? / 1000.0), s.get("u")?))).max_by_key(|s| s.0)?;
    let win = |k: &str, length: i64| {
        let used = num(last, &[k])?.clamp(0.0, 100.0) as f32;
        Some(Window { seen: 0, label: String::new(), used: if now - seen >= length { 0.0 } else { used }, resets_at: 0, length })
    };
    let windows: Vec<_> = [win("fh", 5 * 3600), win("sd", 7 * DAY)].into_iter().flatten().collect();
    (!windows.is_empty()).then(|| Plan { id: "claude".into(), name: "Claude".into(), maker: "Claude".into(), windows, seen, ..Default::default() })
}

/// The last limits recorded in a Codex session file (one JSON object per line).
pub fn codex(jsonl: &str, seen: i64) -> Option<Plan> {
    jsonl.lines().rev().filter(|l| l.contains("rate_limits")).find_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        if v.get("type").is_some_and(|t| t != "event_msg") || v.pointer("/payload/type").is_some_and(|t| t != "token_count") {
            return None;
        }
        let limits = v.pointer("/payload/rate_limits").or_else(|| v.get("rate_limits"))?;
        // Extra limits (for example, a single model) can follow the plan in the same session.
        if limits.get("limit_id").and_then(Value::as_str).is_some_and(|id| !id.is_empty() && id != "codex") {
            return None;
        }
        // Later writes to the session do not make this reading newer.
        let seen = v.get("timestamp").and_then(moment).unwrap_or(seen);
        let mut windows = vec![];
        for k in ["primary", "secondary"] {
            let Some(w) = limits.get(k).filter(|w| w.is_object()) else { continue };
            let Some(used) = percentage(w, &["used_percent", "usedPercent"]) else { continue };
            let long = num(w, &["window_minutes"]).map(|m| length(Some(m))).unwrap_or(if k == "primary" { 5 * 3600 } else { 7 * DAY });
            let resets_at = num(w, &["resets_at", "resetsAt", "reset_at"]).map(secs).or_else(|| num(w, &["resets_in_seconds"]).map(|t| seen + secs(t))).unwrap_or(0);
            windows.push(Window { seen: 0, label: String::new(), used, resets_at, length: long });
        }
        (!windows.is_empty()).then(|| Plan { id: "codex".into(), name: "Codex".into(), maker: "Codex".into(), windows, seen, ..Default::default() })
    })
}

/// One of the files in which T3 Code keeps what it knows about a provider.
pub fn t3(json: &str) -> Option<Plan> {
    t3_plan(&serde_json::from_str(json).ok()?)
}
fn t3_plan(v: &Value) -> Option<Plan> {
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
    if v.get("enabled").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let limits = v.get("usageLimits")?;
    let windows: Vec<_> = limits
        .get("windows")?
        .as_array()?
        .iter()
        .filter_map(|w| {
            let label = w.get("label").and_then(Value::as_str).unwrap_or_default();
            Some(Window {
                seen: w.get("checkedAt").and_then(moment).unwrap_or(0),
                label: if ["", "Session", "Weekly", "Monthly", "Overall"].contains(&label) { String::new() } else { label.into() },
                used: percentage(w, &["usedPercent"])?,
                resets_at: w.get("resetsAt").and_then(moment).unwrap_or(0),
                length: length(num(w, &["windowDurationMins"])),
            })
        })
        .collect();
    let (driver, instance) = (text("driver"), text("instanceId"));
    let maker = match driver {
        "claudeAgent" => "Claude".into(),
        "opencode" => "OpenCode".into(),
        d => crate::i18n::capital(d),
    };
    let id = match instance {
        "claudeAgent" => "claude",
        "" => driver,
        i => i,
    };
    if windows.is_empty() || id.is_empty() {
        return None;
    }
    Some(Plan {
        id: id.into(),
        name: if text("displayName").is_empty() { maker.clone() } else { text("displayName").into() },
        maker,
        windows,
        file_order: false,
        seen: limits.get("checkedAt").and_then(moment).unwrap_or(0),
        spare: limits.pointer("/resetCredits/availableCount").and_then(Value::as_u64).unwrap_or(0) as u32,
        balance: String::new(),
        extras: vec![],
        daily: Daily::default(),
    })
}

/// Numbers somebody writes down for us: one account, a list of them, or `{"accounts": […]}`.
/// `{"name": "…", "windows": [{"label": "…", "used": 42, "of": 100, "resets_at": …, "minutes": 10080}]}`
/// A formatted balance can accompany or replace windows. A group shares a default bar slot.
pub fn own(json: &str, from: &str, seen: i64) -> Vec<Plan> {
    let local = !from.starts_with("https://");
    let parsed = if local && std::path::Path::new(from).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("jsonc")) {
        opencode::jsonc(json)
    } else {
        serde_json::from_str(if local { json.trim_start_matches('\u{feff}') } else { json }).ok()
    };
    let Some(v) = parsed else { return vec![] };
    if let Some(p) = t3_plan(&v) {
        return vec![p];
    }
    let list = match v.get("accounts").unwrap_or(&v) {
        Value::Array(a) => a.clone(),
        one => vec![one.clone()],
    };
    let plan = |v: &Value| {
        let name = v.get("name")?.as_str()?.to_string();
        let one = |w: &Value| {
            let of = num(w, &["of"]).filter(|o| *o > 0.0).unwrap_or(100.0);
            Some(Window {
                seen: w.get("seen").and_then(moment).unwrap_or(0),
                label: w.get("label").and_then(Value::as_str).unwrap_or_default().trim().into(),
                used: (num(w, &["used"])? / of * 100.0).clamp(0.0, 100.0) as f32,
                resets_at: w.get("resets_at").and_then(moment).unwrap_or(0),
                length: length(num(w, &["minutes"])),
            })
        };
        let windows: Vec<_> = v["windows"].as_array().into_iter().flatten().filter_map(one).collect();
        let balance = custom_balance(v);
        let maker = v["group"].as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 96 && !s.contains(char::is_control)).unwrap_or(&name).to_string();
        let seen = v.get("seen").and_then(moment).unwrap_or(seen);
        let key = v["id"].as_str().filter(|id| (1..=128).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')));
        // Keep named accounts and explicit IDs in different namespaces even if the name equals the ID.
        let id = key.map_or_else(|| format!("{from}#{name}"), |key| format!("custom:{from}#{key}"));
        (!windows.is_empty() || !balance.is_empty()).then(|| Plan { id, maker, name, windows, file_order: true, balance, daily: Daily::read(v), seen, ..Default::default() })
    };
    list.iter().filter_map(plan).collect()
}

fn custom_balance(account: &Value) -> String {
    let v = &account["balance"];
    let value = if let Some(n) = v.as_number() {
        n.to_string()
    } else {
        let s = amount(v);
        if !s.trim().parse::<f64>().is_ok_and(f64::is_finite) {
            return s.into();
        }
        s.trim().to_owned()
    };
    let unit = currency(account);
    if value.len() > 32 {
        String::new()
    } else if unit.is_empty() {
        value
    } else {
        format!("{value} {unit}")
    }
}

fn amount(v: &Value) -> &str {
    v.as_str().filter(|s| s.len() <= 32 && s.bytes().any(|c| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || "., -+$¥€£₹₩₽".contains(c))).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn win(used: f32, resets_at: i64, length: i64) -> Window {
        Window { seen: 0, label: String::new(), used, resets_at, length }
    }
    #[test]
    fn gemini_account_is_unambiguous_and_always_a_safe_file_stem() {
        assert_eq!(gemini_account(r#"{"current_account_id":"work-2","accounts":[{"id":"home"},{"id":"work-2"}]}"#).as_deref(), Some("work-2"));
        assert_eq!(gemini_account(r#"{"accounts":[{"id":"off","disabled":true},{"id":"a"}]}"#).as_deref(), Some("a"));
        for input in [
            r#"{"accounts":[{"id":"A"},{"id":"B"}]}"#,
            r#"{"current_account_id":"b","accounts":[{"id":"b","banned":true},{"id":"a"}]}"#,
            r#"{"current_account_id":"../bad"}"#,
            r#"{"current_account_id":"CON"}"#,
            r#"{"current_account_id":"disk:stream"}"#,
        ] {
            assert_eq!(gemini_account(input), None);
        }
    }
    #[test]
    fn local_jsonc_limits_allow_comments_without_changing_remote_json_or_account_identity() {
        let file = r"C:\AI\plans.JSONC";
        let json = r#"{"accounts":[/* personal */{"name":"A // B","id":"team","windows":[
            {"used":1, "of":4,}, // one quarter
        ],},]}"#;
        let plans = own(&format!("\u{feff}{json}"), file, 42);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].name, "A // B");
        assert_eq!(plans[0].id, format!("custom:{file}#team"));
        assert_eq!(plans[0].windows[0].used, 25.);
        assert!(own(json, "https://example.org/usage.jsonc", 0).is_empty());
        assert!(own(json, "plans.json", 0).is_empty());
        assert!(own(&format!("{json}/*"), file, 0).is_empty());
        assert_eq!(own(&format!("\u{feff}{T3}"), "plans.json", 0), own(T3, "plans.json", 0));
    }
    #[test]
    fn opencode_uses_readings_not_configured_caps() {
        let config = r#"// local settings
        {"version":6, "providers":{"off":[], "custom":[
            {"id":"free","mode":"local-estimate","label":"DeepSeek // Free","windows":[{"id":"daily","requestLimit":400}, {"id":"unused"},]},
            /* hidden */ {"id":"other","enabled":false,"mode":"local-estimate","windows":[{"id":"daily"}]},
        ]}}"#;
        let state = r#"{"version":2,"entries":{
            "quota-providers|a":{"providerId":"quota-providers","checkedAtMs":1800000010000,"rows":[
                {"login":"free","row":{"id":"quota-providers.custom.free.daily","providerId":"quota-providers","label":"Daily requests","percentRemaining":62.5,"observedAtMs":1800000000000,"windowStartedAt":"2027-01-15T00:00:00Z","resetsAt":"2027-01-16T00:00:00Z"}},
                {"login":"other","row":{"id":"quota-providers.custom.other.daily","providerId":"quota-providers","percentRemaining":80}}
            ]},
            "quota-providers|b":{"providerId":"quota-providers","checkedAtMs":1799999999000,"rows":[]}
        }}"#;
        let read = |cfg: &str, text: &str| opencode::plans(cfg, text, 1800000020).unwrap_or_default();
        let plans = read(config, state);
        assert_eq!(plans.len(), 1);
        let p = &plans[0];
        assert_eq!((&*p.id, &*p.name, p.seen), ("opencode:free", "DeepSeek // Free", 1800000000));
        assert_eq!(p.windows.len(), 1);
        let w = &p.windows[0];
        assert_eq!((w.used, w.length), (37.5, DAY));
        assert!(p.main(Number::Fullest, w.resets_at).is_none());
        assert!(read(config, "{}").is_empty());
        assert!(read(config, &state.replace("62.5", "null")).is_empty());
        assert!(read(config, &state.replace("1799999999000", "1800000015000")).is_empty());
        assert!(read(&config.replace("[]", r#"["quota-providers"]"#), state).is_empty());
        assert!(read(&format!("{config}/*"), state).is_empty());
        assert_eq!(read(config, &state.replace("62.5", "0"))[0].windows[0].used, 100.);
    }
    #[test]
    fn gemini_buckets_keep_their_own_times_and_never_invent_a_reset() {
        let json = r#"{"id":"work","quota":{"last_updated":1800000000,"quota_groups":[
            {"display_name":"Gemini Models","buckets":[
                {"bucket_id":"gemini-weekly","remaining_fraction":0.75,"reset_time":"2027-01-18T08:00:00Z"},
                {"bucket_id":"3p-weekly","remaining_fraction":0.02,"observed_at":1800000030},
                {"bucket_id":"gemini-5h","remaining_fraction":"0.125","observed_at":1800000020000,"reset_time":1800000300}]},
            {"buckets":[{"bucket_id":"gemini-5h","remaining_fraction":0,"observed_at":1800000010}]}
        ]}}"#;
        let p = gemini(json, "work", 1).unwrap();
        assert_eq!(p.id, "gemini:work");
        assert_eq!(p.seen, 1800000020);
        assert_eq!(p.windows.len(), 2);
        assert_eq!((p.windows[0].used, p.windows[0].length), (87.5, 18000));
        assert_eq!((p.windows[1].used, p.windows[1].length, p.windows[1].seen), (25., 7 * DAY, 1800000000));
        assert_eq!(p.main(Number::Fullest, 1800000299).unwrap().used, 87.5);
        assert_eq!(p.main(Number::Fullest, 1800000300).unwrap().used, 25.);
        assert_eq!(p.main(Number::Fullest, 1900000000), None);
        assert_eq!(gemini(json, "other", 1), None);
        let old = r#"{"quota":{"models":[{"name":"claude","percentage":0},{"name":"gemini-pro","percentage":81},{"name":"gemini-flash","percentage":25}]}}"#;
        let plan = gemini(old, "a", 42).unwrap();
        assert_eq!(plan.windows[0].label, "gemini-flash");
        assert_eq!((plan.seen, plan.windows[0].used, plan.windows[0].length), (42, 75., 0));
        assert_ne!(plan.id, gemini(old, "b", 42).unwrap().id);
        for bad in ["", "{}", r#"{"quota":{"models":[{"name":"other","percentage":10}]}}"#, r#"{"quota":{"quota_groups":[{"buckets":[{"bucket_id":"gemini-5h","remaining_fraction":1.5}]}]}}"#] {
            assert!(gemini(bad, "a", 0).is_none());
        }
    }
    #[test]
    fn custom_ids_are_source_local_and_survive_a_rename() {
        let accounts = r#"[{"id":"team-1","name":"Work","balance":"$40"},{"id":"team_2","name":"Work","balance":"$20"},{"name":"team-1","balance":"$60"}]"#;
        let mut plans = own(accounts, "a", 1);
        let first = plans[0].id.clone();
        assert_ne!(first, own(accounts, "b", 1)[0].id);
        plans.extend(own(r#"{"id":"team-1","name":"Design","balance":"$30"}"#, "a", 2));
        let merged = merge(plans);
        assert_eq!(merged.len(), 3);
        assert_eq!((&merged[0].id, merged[0].name.as_str(), merged[0].balance.as_str()), (&first, "Design", "$30"));
        for id in ["", "a b", "a/b", "中文", &"x".repeat(129)] {
            let json = serde_json::json!({"id":id,"name":"Budget","balance":"$10"});
            assert_eq!(own(&json.to_string(), "a", 0)[0].id, "a#Budget");
        }
    }
    #[test]
    fn numeric_balances_and_daily_spending_share_the_unit_alias() {
        let accounts = r#"[{"name":"A","balance":3.3189,"unit":"usd","days":{"2026-12-01":1}},
            {"name":"B","balance":"-1.50","currency":"eur","unit":"USD"},
            {"name":"C","balance":"$8.00","unit":"USD"},
            {"name":"D","balance":0,"unit":"bad!"},{"name":"E","balance":"error 400","unit":"USD"},
            {"name":"F","balance":-12,"currency":"$","unit":"cny"}]"#;
        let plans = own(accounts, "local", 10);
        assert_eq!(plans[0].daily.amount(1.), "1.00 USD");
        assert_eq!(plans.iter().map(|p| p.balance.as_str()).collect::<Vec<_>>(), ["3.3189 USD", "-1.50 EUR", "$8.00", "0", "-12 CNY"]);
    }
    #[test]
    fn custom_balances_can_share_a_group_without_changing_identity() {
        let plans = own(r#"[{"name":"A","group":"Work","balance":"¥28.00"},{"name":"B","group":"Work","windows":[{"used":45}]},{"name":"Invalid","balance":"error 400"}]"#, "local", 10);
        assert_eq!(plans.len(), 2);
        assert_eq!(plans[0].balance, "¥28.00");
        assert_eq!(plans[0].id, "local#A");
        assert_eq!(plans[0].maker, plans[1].maker);
        assert!(plans[0].windows.is_empty());
    }
    #[test]
    fn ignores_nonfinite_custom_usage() {
        let json = r#"{"accounts":[{"name":"Phone","windows":[{"label":"Broken","used":"NaN"},{"label":"Battery","used":"42.5"}]},{"name":"Broken","windows":[{"used":"inf"},{"used":"-Infinity"}]}]}"#;
        let plans = own(json, "local.json", 100);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].name, "Phone");
        assert_eq!(plans[0].windows.len(), 1);
        assert_eq!(plans[0].windows[0].used, 42.5);
        assert_eq!(plans[0].main(Number::Fullest, 100).unwrap().used, 42.5);
    }
    #[test]
    fn ignores_unrepresentable_provider_usage() {
        let claude_json = r#"{"rate_limits":{"five_hour":{"used_percentage":"NaN","resets_at":1000},"seven_day":{"used_percentage":1e100,"resets_at":2000}}}"#;
        assert_eq!(claude(claude_json, 100), None);
        let codex_old = r#"{"payload":{"rate_limits":{"primary":{"used_percent":"12.5","resets_at":400}}}}"#;
        let codex_new = r#"{"payload":{"rate_limits":{"primary":{"used_percent":"inf","resets_at":600}}}}"#;
        assert_eq!(codex(&format!("{codex_old}\n{codex_new}"), 100).unwrap().windows, [win(12.5, 400, 18000)]);
        let t3_json = r#"{"driver":"cursor","usageLimits":{"windows":[{"label":"Weekly","usedPercent":1e100},{"label":"Session","usedPercent":"20"}]}}"#;
        let p = t3(t3_json).unwrap();
        assert_eq!(p.windows.len(), 1);
        assert_eq!(p.windows[0].used, 20.0);
    }
    #[test]
    fn reads_claude() {
        let p = claude(r#"{"model":{},"rate_limits":{"five_hour":{"used_percentage":34,"resets_at":1000},"seven_day":{"used_percentage":58.5,"resets_at":2000}}}"#, 5).unwrap();
        assert_eq!(p.windows, [win(34.0, 1000, 18000), win(58.5, 2000, 7 * DAY)]);
        assert_eq!(claude(r#"{"rate_limits":{}}"#, 0), None);
        assert_eq!(claude("nope", 0), None);
    }
    const APP: &str = r#"{"version":2,"samples":[{"t":100000000,"org":"a","u":{"fh":9,"sd":28}},{"t":101000000,"org":"a","u":{"fh":12,"sd":28}},{"t":99000000,"u":{}}]}"#;
    #[test]
    fn reads_the_claude_app() {
        let used = |now| claude_app(APP, now).unwrap().windows.iter().map(|w| w.used).collect::<Vec<_>>();
        let p = claude_app(APP, 101_000).unwrap();
        assert_eq!((p.id.as_str(), p.seen), ("claude", 101_000));
        assert_eq!(p.windows, [win(12.0, 0, 18000), win(28.0, 0, 7 * DAY)]);
        assert_eq!((used(101_000 + 17_999), used(101_000 + 18_000), used(101_000 + 7 * DAY)), (vec![12.0, 28.0], vec![0.0, 28.0], vec![0.0, 0.0]));
        for bad in ["", "[]", "{}", r#"{"samples":[]}"#, r#"{"samples":[{"t":1,"u":{}}]}"#, r#"{"samples":[{"t":"x","u":{"fh":1}}]}"#] {
            assert_eq!(claude_app(bad, 0), None, "{bad}");
        }
    }
    #[test]
    fn an_older_reading_can_know_when_it_starts_over() {
        let line = |resets: i64, seen| claude(&format!(r#"{{"rate_limits":{{"five_hour":{{"used_percentage":5,"resets_at":{resets}}}}}}}"#), seen).unwrap();
        let app = || claude_app(APP, 101_000).unwrap();
        for all in [vec![line(110_000, 95_000), app()], vec![app(), line(110_000, 95_000)]] {
            let m = merge(all);
            assert_eq!((m.len(), &m[0].windows[..]), (1, &[win(12.0, 110_000, 18000), win(28.0, 0, 7 * DAY)][..]));
        }
        assert_eq!(merge(vec![line(100_500, 95_000), app()])[0].windows[0].resets_at, 0, "that one was over before");
        assert_eq!(merge(vec![app(), line(120_000, 102_000)])[0].windows, [win(5.0, 120_000, 18000)], "a newer one counts whole");
    }
    #[test]
    fn codex_keeps_valid_siblings_in_the_latest_reading() {
        let old = r#"{"rate_limits":{"primary":{"used_percent":1}}}"#;
        for bad in ["null", r#""NaN""#, "{}", "1e100"] {
            let latest = |a: &str, b: &str| format!(r#"{{"rate_limits":{{"primary":{{"used_percent":{a},"resets_at":900}},"secondary":{{"usedPercent":{b},"resets_at":1000}}}}}}"#);
            assert_eq!(codex(&latest("23", bad), 10).unwrap().windows, [win(23., 900, 18000)]);
            assert_eq!(codex(&format!("{old}\n{}", latest(bad, "34")), 10).unwrap().windows, [win(34., 1000, 7 * DAY)]);
            assert!(codex(&latest(bad, bad), 10).is_none());
        }
    }
    #[test]
    fn reads_the_last_codex_line() {
        let f = "{\"payload\":{\"type\":\"token_count\",\"rate_limits\":{\"primary\":{\"used_percent\":10.0,\"window_minutes\":300,\"resets_at\":50}}}}\n{\"x\":1}\n{\"payload\":{\"rate_limits\":{\"primary\":{\"used_percent\":46.0,\"window_minutes\":300,\"resets_at\":99},\"secondary\":{\"used_percent\":61.0,\"window_minutes\":10080,\"resets_in_seconds\":10}}}}\nbroken rate_limits";
        assert_eq!(codex(f, 100).unwrap().windows, [win(46.0, 99, 18000), win(61.0, 110, 7 * DAY)]);
    }
    #[test]
    fn a_newer_reading_counts_even_in_a_file_that_looks_older() {
        let line = |at: i64, used: i64| format!(r#"{{"timestamp":{at},"payload":{{"type":"token_count","rate_limits":{{"primary":{{"used_percent":{used},"resets_at":700}}}}}}}}"#);
        let files = [(300, line(100, 10)), (50, line(200, 20))];
        for signed_in in [None, Some(150)] {
            let p = newest_codex(&files, signed_in, |s| Some(s.clone().into_bytes())).unwrap();
            assert_eq!((p.seen, p.windows[0].used), (200, 20.0));
        }
    }
    #[test]
    fn switching_accounts_waits_for_a_new_reading() {
        let line = r#"{"timestamp":90,"payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":99,"resets_at":700}}}}"#;
        let files = [(130, line), (119, line)];
        let read = |s: &&str| Some(s.as_bytes().to_vec());
        assert_eq!(newest_codex(&files, None, read).unwrap().seen, 90);
        assert_eq!(newest_codex(&files, Some(100), read), None);
        assert_eq!(newest_codex(&files, Some(90), read), None);
        let missing = line.replace(r#""timestamp":90,"#, "");
        assert_eq!(newest_codex(&[(130, missing.as_str())], Some(100), read), None);
        let fresh =
            r#"{"timestamp":115,"type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":53,"resets_at":700},"secondary":{"used_percent":8,"resets_at":800}}}}"#;
        let plan = newest_codex(&[(130, line), (119, fresh)], Some(100), read).unwrap();
        assert_eq!(plan.seen, 115);
        let ai = Ai::default();
        let left = |which| (ai.shown(plan.main(which, 120).unwrap().used / 100.0) * 100.0).round() as i32;
        assert_eq!((left(Number::Session), left(Number::Week)), (47, 92));
    }
    #[test]
    fn unrelated_session_events_are_not_usage_readings() {
        let quoted = r#"{"type":"response_item","payload":{"rate_limits":{"primary":{"used_percent":1,"resets_at":900}}}}"#;
        assert_eq!(codex(quoted, 135), None);
    }
    #[test]
    fn a_separate_limit_is_not_the_codex_plan() {
        let plan = r#"{"payload":{"rate_limits":{"limit_id":"codex","primary":{"used_percent":46,"resets_at":600}}}}"#;
        let other = r#"{"payload":{"rate_limits":{"limit_id":"codex_other","primary":{"used_percent":98,"resets_at":700}}}}"#;
        assert_eq!(codex(&format!("{plan}\n{other}"), 100).unwrap().windows, [win(46.0, 600, 18000)]);
        assert_eq!(codex(other, 100), None);
    }
    #[test]
    fn writing_to_a_session_does_not_refresh_its_limits() {
        let line = r#"{"timestamp":"1970-01-01T00:01:00.500Z","payload":{"rate_limits":{"primary":{"used_percent":80,"resets_in_seconds":30}}}}"#;
        let p = codex(line, 120).unwrap();
        assert_eq!(p.seen, 60);
        assert_eq!(p.windows, [win(80.0, 90, 18000)]);
        let files = [(120, Some(line.to_string())), (100, None), (80, Some(line.replace("01:00", "01:15"))), (70, None)];
        let newest = newest_codex(&files, None, |file| Some(file.as_ref()?.as_bytes().to_vec())).unwrap();
        assert_eq!((newest.seen, newest.windows[0].resets_at), (75, 105));
    }
    const T3: &str = r#"{"displayName":"Work","driver":"cursor","instanceId":"cursor_work","enabled":true,"auth":{"x":1},"usageLimits":{"checkedAt":"1970-01-02T00:00:10.500Z","windows":[
        {"id":"a","kind":"monthly","label":"Other Models","usedPercent":100,"resetsAt":"1970-01-03T01:00:00.000Z","windowDurationMins":44640},
        {"id":"t","kind":"monthly","label":"Overall","usedPercent":66.6,"resetsAt":"1970-01-03T01:00:00.000Z","windowDurationMins":44640}],"resetCredits":{"availableCount":2}}}"#;
    #[test]
    fn reads_t3_code() {
        let p = t3(T3).unwrap();
        assert_eq!((p.id.as_str(), p.name.as_str(), p.maker.as_str(), p.seen, p.spare), ("cursor_work", "Work", "Cursor", DAY + 10, 2));
        assert_eq!(p.windows[1], win(66.6, 2 * DAY + 3600, 44640 * 60));
        assert_eq!(p.main(Number::Fullest, 0).unwrap().used, 66.6, "one model being used up is not the whole plan");
        assert_eq!(t3(r#"{"driver":"claudeAgent","instanceId":"claudeAgent","usageLimits":{"windows":[{"label":"Weekly","usedPercent":3}]}}"#).unwrap().id, "claude");
        for bad in ["", "[]", "{}", r#"{"driver":"x","usageLimits":{"windows":[],"unavailable":{}}}"#, &T3.replace("true", "false")] {
            assert_eq!(t3(bad), None, "{bad}");
        }
    }
    #[test]
    fn custom_named_limits_follow_source_order_without_changing_their_periods() {
        let json = r#"{"name":"Budget","windows":[
            {"label":"Tokens","minutes":10080,"used":30,"resets_at":604800},
            {"label":"Credits","minutes":300,"used":50,"resets_at":18000},
            {"label":"Calls","minutes":1440,"used":90}]}"#;
        let mut p = merge(own(json, "https://example.org/report", 1)).remove(0);
        assert_eq!(p.main(Number::Session, 9000).unwrap(), p.windows[0]);
        assert_eq!(p.main(Number::Week, 9000).unwrap().gone(9000), Some(0.5));
        assert_eq!(p.main(Number::Week, 18000).unwrap().used, 0.);
        assert_eq!(p.main(Number::Fullest, 9000).unwrap().label, "Calls");
        let auto = Plan { file_order: false, ..p.clone() };
        assert_eq!(auto.main(Number::Session, 9000).unwrap(), p.windows[1]);
        assert_eq!(auto.main(Number::Week, 9000).unwrap(), p.windows[0]);
        p.windows.truncate(1);
        assert_eq!(p.main(Number::Week, 9000), p.main(Number::Session, 9000));
        let mixed = own(&json.replace("Tokens", " ").replace("Credits", ""), "limits.jsonc", 1).remove(0);
        assert_eq!(mixed.main(Number::Week, 9000).unwrap().used, 30.);
        assert_eq!(mixed.main(Number::Session, 9000).unwrap().used, 50.);
        assert_eq!(mixed.main(Number::Fullest, 9000).unwrap().used, 50.);
    }
    #[test]
    fn daily_usage_keeps_calendar_gaps_and_does_not_change_the_limit() {
        let a = own(
            r#"{"name":"Work","currency":"usd","windows":[{"used":2,"of":8}],
          "days":{"2026-03-01":0,"2026-02-27":1.2,"2026-02-28":-1,"2026-02-29":4,"2026-03-02":"x","2026-03-04":5,"2026-03-02Z":3}}"#,
            "file",
            1,
        )
        .remove(0);
        let date = Date::new(2026, 3, 2);
        assert_eq!(a.daily.recent(date), [(date.add(-3), Some(1.2)), (date.add(-2), None), (date.add(-1), Some(0.)), (date, None)]);
        assert!(a.daily.recent(date.add(16)).is_empty());
        assert_eq!(a.daily.amount(0.001), "0.001 USD");
        assert_eq!(a.daily.amount(1.2), "1.20 USD");
        assert_eq!(a.windows[0].used, 25.);
        let mut v = serde_json::json!({"days":{}});
        for i in 0..400 {
            v["days"][date.add(-i).key()] = i.into();
        }
        let daily = Daily::read(&v);
        assert_eq!(daily.values.len(), 366);
        assert_eq!(daily.recent(date).len(), 14);
        assert_eq!(daily.recent(date)[0].1, Some(13.));
    }
    #[test]
    fn reads_what_people_write() {
        let p = own(r#"[{"name":"Budget","windows":[{"label":"Tokens","used":5,"of":20,"resets_at":"1970-01-02","minutes":60}]},{"name":"empty","windows":[]},7]"#, "f", 9);
        assert_eq!((p.len(), p[0].id.as_str(), p[0].windows[0].used, p[0].windows[0].resets_at, p[0].seen), (1, "f#Budget", 25.0, DAY, 9));
        assert_eq!(own(r#"{"accounts":[{"name":"A","windows":[{"used":300}]}]}"#, "f", 0)[0].windows[0].used, 100.0);
        assert_eq!(own(T3, "f", 0)[0].id, "cursor_work");
        assert!(own("{", "f", 0).is_empty() && own("{}", "f", 0).is_empty());
    }
    #[test]
    fn knows_moments() {
        let m = |s: &str| moment(&Value::String(s.into()));
        assert_eq!(m("1970-01-01T02:00:00+02:00"), Some(0));
        assert_eq!(m("1970-01-01T05:30+05:30"), Some(0));
        assert_eq!(m("1970-01-01T05:30+0530"), Some(0));
        assert_eq!(m("1969-12-31T16:00:00-0800"), Some(0));
        assert_eq!(m("1970-01-01T05:30:07.250+0530"), Some(7));
        assert_eq!(m("1970-01-01T05:30:07+0560"), None);
        assert_eq!(m("1970-01-01T05:30:07-24:00"), None);
        assert_eq!(m("1970-01-01T05:30:07+0秒"), None);
        assert_eq!(m("1969-12-31T16:00-08:00"), Some(0));
        assert_eq!(m("1970-01-01T05:30:07+05:30"), Some(7));
        assert_eq!(m("1970-01-01T00:01Z"), Some(60));
        assert_eq!(m("1970-01-01T00:00:05.250Z"), Some(5));
        assert_eq!(moment(&serde_json::json!(1_700_000_000_000i64)), Some(1_700_000_000));
        assert_eq!((m("soon"), m("1970-01-01T"), m("ąęśćżźółnń")), (None, None, None));
    }
    #[test]
    fn limits_keep_their_own_times_across_partial_reports() {
        let reports = own(
            r#"[
            {"name":"Work","seen":300,"windows":[{"minutes":10080,"used":8,"seen":100},{"minutes":60,"used":3}]},
            {"name":"Work","seen":200,"windows":[{"minutes":300,"used":40,"resets_at":500},{"minutes":10080,"used":44}]},
            {"name":"Work","seen":150,"windows":[{"minutes":10080,"used":10,"resets_at":600},{"minutes":15,"used":75,"resets_at":300}]}
        ]"#,
            "local",
            0,
        );
        for all in [reports.clone(), reports.into_iter().rev().collect()] {
            let p = merge(all).pop().unwrap();
            let readings: Vec<_> = p.windows.iter().map(|w| (w.used, w.read_at(p.seen), w.resets_at)).collect();
            assert_eq!(readings, [(44., 200, 600), (3., 300, 0), (40., 200, 500)]);
            let mut history = history::History::default();
            history.observe(&p, 310, None);
            let week = &p.windows[0];
            assert_eq!(history.readings(history::key(&p, week, 0), 310, week, false), [(200, 44.)]);
        }
    }
    #[test]
    fn the_newest_reading_counts() {
        let p = |id: &str, seen| Plan { id: id.into(), seen, ..Default::default() };
        let m = merge(vec![p("a", 1), p("b", 5), p("a", 3), p("b", 2)]);
        assert_eq!(m.iter().map(|p| (p.id.as_str(), p.seen)).collect::<Vec<_>>(), [("a", 3), ("b", 5)]);
    }
    #[test]
    fn one_account_of_each_service_is_on_the_bar() {
        let p = |id: &str, maker: &str| Plan { id: id.into(), maker: maker.into(), ..Default::default() };
        let all = [p("a", "A"), p("a2", "A"), p("b", "B"), p("c", "C"), p("d", "D")];
        let mut cfg = Ai::default();
        assert_eq!(seats(&cfg, &all), [Seat::Bar, Seat::Panel, Seat::Bar, Seat::Bar, Seat::Panel]);
        cfg.accounts = [("a".to_string(), Seat::Hidden), ("a2".to_string(), Seat::Bar)].into();
        assert_eq!(seats(&cfg, &all)[..2], [Seat::Hidden, Seat::Bar]);
    }
    #[test]
    fn account_order_survives_refresh_and_keeps_offline_and_hidden_choices() {
        let p = |id: &str, maker: &str| Plan { id: id.into(), maker: maker.into(), ..Default::default() };
        let plans = [p("a", "A"), p("b", "B"), p("a2", "A"), p("c", "C"), p("d", "D")];
        let mut cfg = Ai { order: vec!["a".into(), "offline".into(), "a2".into()], ..Default::default() };
        cfg.accounts.insert("b".into(), Seat::Hidden);
        let ids = |cfg: &Ai| placed(cfg, &plans).map(|(p, _)| p.id.clone()).collect::<Vec<_>>();
        cfg.move_account(&ids(&cfg), 1, true);
        assert_eq!(cfg.order, ["a2", "offline", "a", "b", "c", "d"]);
        assert_eq!(seats(&cfg, &plans), [Seat::Panel, Seat::Hidden, Seat::Bar, Seat::Bar, Seat::Panel]);
        let copy: Ai = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert!(!Ai::default().refresh_needed(&copy));
        assert!(copy.refresh_needed(&Ai { magpie: true, ..Ai::default() }));
        assert_eq!(ids(&copy), ["a2", "a", "b", "c", "d"]);
        cfg.move_account(&ids(&cfg), 0, true);
        cfg.move_account(&ids(&cfg), 4, false);
        assert_eq!(cfg, copy);
        cfg.move_account(&ids(&cfg), 0, false);
        assert_eq!(ids(&cfg), ["a", "a2", "b", "c", "d"]);
    }
    #[test]
    fn predicts() {
        let w = win(80.0, 18000, 18000);
        assert!(w.runs_out(9000).is_some_and(|s| (s - 2250).abs() < 3));
        assert_eq!((w.current(18000).used, win(80.0, 0, 0).current(5).used), (0.0, 80.0));
        assert_eq!((w.gone(9000), w.gone(-1), w.gone(18000)), (Some(0.5), None, None));
        assert_eq!((win(30.0, 7 * DAY, 7 * DAY).runs_out(5 * DAY), win(9.0, 18000, 18000).runs_out(10), win(50.0, 0, 0).runs_out(5)), (None, None, None));
    }
    #[test]
    fn codex_keeps_usage_without_reset_time() {
        let older = r#"{"payload":{"rate_limits":{"primary":{"used_percent":12,"resets_at":400},"secondary":{"used_percent":22,"resets_at":800}}}}"#;
        let latest = r#"{"payload":{"rate_limits":{"primary":{"used_percent":91,"window_minutes":300,"resets_at":null},"secondary":{"used_percent":53,"window_minutes":10080,"resets_at":900}}}}"#;
        let plan = codex(&format!("{older}\n{latest}"), 100).unwrap();
        assert_eq!(plan.windows, [win(91.0, 0, 18000), win(53.0, 900, 7 * DAY)]);
        assert_eq!(plan.windows[0].current(1000).used, 91.0);
        assert_eq!(plan.windows[0].runs_out(100), None);
    }
    #[test]
    fn says_it_once() {
        assert_eq!([turn(89.0, 91.0), turn(91.0, 95.0), turn(95.0, 89.0), turn(95.0, 0.0), turn(0.0, 10.0)], [Some(Turn::NearlyOut), None, None, Some(Turn::Fresh), None]);
    }
}
