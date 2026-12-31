//! How fast bytes go through a network adapter that only counts them.
use crate::date::Date;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What an adapter has counted so far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Count {
    /// Which adapter it is. Each has counted since it was started, so two of them cannot be compared.
    pub adapter: u32,
    pub down: u64,
    pub up: u64,
}

impl Count {
    pub fn follows(self, last: Self) -> bool {
        self.adapter == last.adapter && self.down >= last.down && self.up >= last.up
    }
}

#[derive(Default)]
pub struct Flow {
    last: Option<Count>,
}
impl Flow {
    /// Bytes per second down and up, `secs` after the last time it was asked. `None` when there is no network.
    pub fn speed(&mut self, now: Option<Count>, secs: f64) -> (f64, f64) {
        let (down, up) = self.delta(now);
        let secs = secs.max(0.001);
        (down as f64 / secs, up as f64 / secs)
    }

    fn delta(&mut self, now: Option<Count>) -> (u64, u64) {
        let last = std::mem::replace(&mut self.last, now);
        let (Some(a), Some(b)) = (last, now) else { return (0, 0) };
        // Both counters belong to the same interface lifetime.
        if !b.follows(a) {
            return (0, 0);
        }
        (b.down - a.down, b.up - a.up)
    }
}

/// Daily bytes observed on the selected connection. Never persist adapter IDs or
/// counters: starting Smooth must not count traffic from before it was running.
#[derive(Default, Serialize, Deserialize)]
pub struct Usage {
    days: BTreeMap<i64, (u64, u64)>,
    #[serde(skip)]
    flow: Flow,
    #[serde(skip)]
    session: (u64, u64),
}
impl Usage {
    pub fn observe(&mut self, day: Date, count: Option<Count>) -> bool {
        let (down, up) = self.flow.delta(count);
        if (down, up) == (0, 0) {
            return false;
        }
        let today = day.days();
        let entry = self.days.entry(today).or_default();
        entry.0 = entry.0.saturating_add(down);
        entry.1 = entry.1.saturating_add(up);
        self.session.0 = self.session.0.saturating_add(down);
        self.session.1 = self.session.1.saturating_add(up);
        self.days.retain(|d, _| *d >= today - 30);
        true
    }

    pub fn session(&self) -> (u64, u64) {
        self.session
    }
    /// Leave the adapter baseline intact: resetting the session must not
    /// lose a sample from the day, week and month.
    pub fn reset_session(&mut self) {
        self.session = (0, 0);
    }
    /// Today and the previous six calendar days, independent of week boundaries.
    pub fn week(&self, today: Date) -> [(Date, u64, u64); 7] {
        std::array::from_fn(|i| {
            let day = today.add(i as i64 - 6);
            let (down, up) = self.days.get(&day.days()).copied().unwrap_or_default();
            (day, down, up)
        })
    }
    pub fn totals(&self, today: Date, monday: bool) -> [(u64, u64); 3] {
        [today, today.week_start(monday), Date { d: 1, ..today }]
            .map(|from| self.days.range(from.days()..=today.days()).fold((0u64, 0u64), |(down, up), (_, &(a, b))| (down.saturating_add(a), up.saturating_add(b))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn count(adapter: u32, down: u64, up: u64) -> Option<Count> {
        Some(Count { adapter, down, up })
    }
    #[test]
    fn usage_across_months_and_adapter_changes() {
        let mut u = Usage::default();
        let sun = Date::new(2026, 2, 1);
        assert!(!u.observe(sun.add(-1), count(1, 10000, 100)));
        assert!(u.observe(sun.add(-1), count(1, 10500, 200)));
        assert!(u.observe(sun, count(1, 10600, 210)));
        assert!(!u.observe(sun, count(2, 50000, 10000)));
        assert!(!u.observe(sun, count(2, 0, 0)));
        assert_eq!(u.totals(sun, true), [(100, 10), (600, 110), (100, 10)]);
        assert_eq!(u.totals(sun, false), [(100, 10); 3]);
        let mut loaded: Usage = serde_json::from_str(&serde_json::to_string(&u).unwrap()).unwrap();
        assert!(!loaded.observe(sun.add(1), count(2, 99000, 1000)));
        assert_eq!(loaded.totals(sun.add(1), true), [(0, 0), (0, 0), (100, 10)]);
        loaded.observe(sun.add(31), count(2, 99001, 1001));
        assert_eq!(loaded.days.len(), 1);
    }
    #[test]
    fn rolling_week_preserves_gaps_and_excludes_future_or_older_data() {
        let mut u = Usage::default();
        let today = Date::new(2027, 1, 2);
        for (offset, rx, tx) in [(-7, 800, 500), (-6, 123, 40), (0, 120, 23), (1, 600, 120)] {
            u.days.insert(today.add(offset).days(), (rx, tx));
        }
        let week = u.week(today);
        assert_eq!(week[0], (Date::new(2026, 12, 27), 123, 40));
        assert_eq!(week[5], (today.add(-1), 0, 0));
        assert_eq!(week[6], (today, 120, 23));
        assert_eq!(week.iter().map(|(_, rx, tx)| rx + tx).sum::<u64>(), 306);
    }
    #[test]
    fn session_totals_survive_midnight_but_not_a_reset_or_restart() {
        let mut u = Usage::default();
        let day = Date::new(2026, 2, 3);
        u.observe(day.add(-1), count(1, 300, 20));
        u.observe(day.add(-1), count(1, 400, 60));
        u.observe(day, count(1, 500, 90));
        u.observe(day, None);
        u.observe(day, count(2, 50000, 5000));
        assert_eq!(u.session(), (200, 70));
        u.reset_session();
        assert_eq!(u.session(), (0, 0));
        u.observe(day, count(2, 50025, 5010));
        assert_eq!(u.session(), (25, 10));
        assert_eq!(u.totals(day, true), [(125, 40), (225, 80), (225, 80)]);
        let saved = serde_json::to_string(&u).unwrap();
        assert!(!saved.contains("session"));
        let loaded: Usage = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.session(), (0, 0));
        assert_eq!(loaded.totals(day, true), u.totals(day, true));
    }
    #[test]
    fn bytes_between_two_looks() {
        let mut f = Flow::default();
        assert_eq!(f.speed(count(1, 5_000_000, 700), 2.0), (0.0, 0.0), "nothing to compare with yet");
        assert_eq!(f.speed(count(1, 5_003_000, 900), 2.0), (1500.0, 100.0));
        assert_eq!(f.speed(count(1, 10, 10), 2.0), (0.0, 0.0), "started again");
        assert_eq!(f.speed(count(1, 5, 5000), 2.0), (0.0, 0.0), "only one counter visibly reset");
        assert_eq!(f.speed(count(1, 25, 5010), 2.0), (10.0, 5.0));
    }
    #[test]
    fn no_spike_after_the_network_was_away_or_another_took_over() {
        let mut f = Flow::default();
        f.speed(count(1, 5_000_000_000, 700), 1.0);
        assert_eq!(f.speed(None, 1.0), (0.0, 0.0));
        assert_eq!(f.speed(count(1, 5_000_001_000, 700), 1.0), (0.0, 0.0), "back again");
        assert_eq!(f.speed(count(1, 5_000_002_000, 700), 1.0), (1000.0, 0.0));
        assert_eq!(f.speed(count(2, 9_000_000_000, 700), 1.0), (0.0, 0.0), "from the cable to Wi-Fi");
        assert_eq!(f.speed(count(2, 9_000_000_500, 700), 1.0), (500.0, 0.0));
    }
}
