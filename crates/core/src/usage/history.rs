//! Local quota observations, never the account name, source URL or provider pin.
use super::{Plan, Window, DAY};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_AGE: i64 = 32 * DAY;
const LIMIT: usize = 512;

#[derive(Default, Serialize, Deserialize)]
pub struct History(BTreeMap<u64, Series>);

#[derive(Default, Serialize, Deserialize)]
struct Series {
    reset: i64,
    login: Option<i64>,
    readings: Vec<(i64, f32)>,
}

/// Stable local lookup, like the calendar cache. Separate identical window
/// labels within one plan, but do not depend on the order of the accounts.
pub fn key(p: &Plan, w: &Window, index: usize) -> u64 {
    // A missing session window must not make a weekly window change identity.
    let ordinal = p.windows.iter().chain(&p.extras).take(index).filter(|other| other.length == w.length && other.label == w.label).count();
    let bytes = p.id.bytes().chain([255]).chain(w.label.bytes()).chain([255]).chain(w.length.to_le_bytes()).chain((ordinal as u64).to_le_bytes());
    bytes.fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

fn span(w: &Window) -> i64 {
    if w.length > 0 {
        w.length.min(MAX_AGE)
    } else {
        MAX_AGE
    }
}

impl History {
    /// Only run on a new snapshot. A reset ends the series even if a cached
    /// reading of the previous period remains visible for a while.
    pub fn expire(&mut self, now: i64) -> bool {
        let mut changed = false;
        self.0.retain(|_, series| {
            let len = series.readings.len();
            let mut prev = 0;
            series.readings.retain(|&(at, used)| {
                let valid = at > prev && (now - MAX_AGE..=now).contains(&at) && (0.0..=100.).contains(&used);
                if valid {
                    prev = at;
                }
                valid
            });
            let keep = !series.readings.is_empty() && (series.reset == 0 || series.reset > now);
            changed |= !keep || len != series.readings.len();
            keep
        });
        changed
    }

    pub fn observe(&mut self, p: &Plan, now: i64, codex_since: Option<i64>) -> bool {
        let login = if p.id == "codex" { codex_since } else { None };
        let mut changed = false;
        for (i, w) in p.windows.iter().chain(&p.extras).enumerate() {
            let k = key(p, w, i);
            let seen = w.read_at(p.seen);
            let at = if seen > 0 { seen.min(now) } else { now };
            let reset = w.resets_at;
            if self.0.get(&k).is_some_and(|s| s.login == login && s.readings.last().is_some_and(|(t, _)| at < *t)) {
                continue;
            }
            if self.0.get(&k).is_some_and(|s| s.login != login || (s.reset != reset && reset != 0 && s.reset != 0)) {
                self.0.remove(&k);
                changed = true;
            }
            let mut from = now - span(w);
            if reset > 0 && w.length > 0 && reset - now <= w.length {
                from = from.max(reset - w.length);
            }
            if at < from || reset != 0 && reset <= now || !(0.0..=100.).contains(&w.used) || login.is_some_and(|t| at <= t) {
                continue;
            }
            if self.0.len() >= 128 && !self.0.contains_key(&k) {
                continue;
            }
            let s = self.0.entry(k).or_insert_with(|| Series { reset, login, readings: vec![] });
            if s.reset == 0 && reset > 0 {
                s.reset = reset;
                changed = true;
            }
            let samples = &mut s.readings;
            let before = samples.len();
            samples.retain(|(t, _)| *t >= from);
            changed |= samples.len() != before;
            let len = samples.len();
            if let Some((last, value)) = samples.last_mut() {
                if *value == w.used && (at == *last || seen == 0) {
                    continue;
                }
                // Keep the latest reading per bucket, not a write per poll.
                let bucket = (span(w) / LIMIT as i64).max(1);
                if at == *last || len > 1 && at / bucket == *last / bucket {
                    if *value != w.used {
                        (*last, *value) = (at, w.used);
                        changed = true;
                    }
                    continue;
                }
            }
            if samples.len() >= LIMIT {
                samples.drain(..=samples.len() - LIMIT);
            }
            samples.push((at, w.used));
            changed = true;
        }
        changed
    }

    pub fn readings(&self, key: u64, now: i64, w: &Window, zoom: bool) -> &[(i64, f32)] {
        let Some(series) = self.0.get(&key) else { return &[] };
        if series.reset > 0 && series.reset <= now || w.resets_at > 0 && w.resets_at <= now {
            return &[];
        }
        let since = now - if zoom { span(w).min(5 * 3600) } else { span(w) };
        let start = series.readings.partition_point(|(t, _)| *t < since);
        &series.readings[start..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekly_readings_survive_reordering_but_not_a_new_period() {
        let now = 20 * DAY;
        let w = Window { seen: 0, label: String::new(), used: 32., resets_at: now + DAY, length: 7 * DAY };
        let mut p = Plan { id: "local".into(), windows: vec![Window { length: 5 * 3600, ..w.clone() }, w], seen: now, ..Default::default() };
        let k = key(&p, &p.windows[1], 1);
        let mut h = History::default();
        h.observe(&p, now, None);
        p.windows.remove(0);
        assert_eq!(key(&p, &p.windows[0], 0), k);
        p.windows[0].resets_at += DAY;
        p.seen += 60;
        h.observe(&p, now + 60, None);
        assert_eq!(h.readings(k, now + 60, &p.windows[0], false), [(now + 60, 32.)]);
        assert!(h.expire(now + MAX_AGE + 61));
        assert!(h.0.is_empty());
    }

    #[test]
    fn account_changes_resets_and_old_snapshots_stay_separate() {
        let now = 9 * DAY;
        let w = Window { seen: 0, label: "Private".into(), used: 10., resets_at: now + DAY, length: 7 * DAY };
        let mut p = Plan { id: "codex".into(), windows: vec![w], seen: now - DAY, ..Default::default() };
        let k = key(&p, &p.windows[0], 0);
        let mut h = History::default();
        assert!(h.observe(&p, now, Some(1)));
        assert!(!h.observe(&p, now, Some(1)));
        p.seen = now;
        p.windows[0].used = 45.;
        assert!(h.observe(&p, now, Some(1)));
        let json = serde_json::to_string(&h).unwrap();
        assert!(!json.contains("Private") && !json.contains("codex"));
        let mut h: History = serde_json::from_str(&json).unwrap();
        assert_eq!(h.readings(k, now, &p.windows[0], false).len(), 2);
        assert_eq!(h.readings(k, now, &p.windows[0], true), [(now, 45.)]);
        p.seen -= 1;
        assert!(!h.observe(&p, now, Some(1)));
        assert!(h.observe(&p, now, Some(now - 30)));
        assert_eq!(h.readings(k, now, &p.windows[0], false).len(), 1);
        assert!(h.expire(now + DAY));
        assert!(!h.observe(&p, now + DAY, Some(now - 30)));
        assert!(h.0.is_empty());
    }
}
