//! What was chosen for what was typed, so that the same letters bring the same thing next time.
use crate::search::plain;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Pick {
    typed: String,
    what: String,
    times: u32,
    /// Effective choices at the last pick. Older files only have times.
    #[serde(default)]
    weight: Option<f64>,
    /// Unix seconds.
    last: i64,
}

const HALF_LIFE: i64 = 14 * 86400;
impl Pick {
    fn strength(&self, now: i64) -> f64 {
        let elapsed = now.saturating_sub(self.last).max(0);
        let weight = self.weight.unwrap_or(self.times as f64).clamp(0., 3.);
        weight * (-(elapsed as f64) / HALF_LIFE as f64).exp2()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habits {
    picks: Vec<Pick>,
}

/// More than anyone types in earnest; the ones not used for the longest go first.
const MOST: usize = 400;
/// Nobody types more to find an app, and nothing that can be found has a longer name of its own.
const LONGEST: usize = 260;

/// Typed the same way whatever the capitals, accents and spaces.
fn same(typed: &str) -> String {
    typed.split_whitespace().map(plain).collect::<Vec<_>>().join(" ")
}

impl Habits {
    /// `what` was chosen after `typed`.
    pub fn learn(&mut self, typed: &str, what: &str, now: i64) {
        let typed = same(typed);
        if typed.is_empty() || what.is_empty() || typed.len().max(what.len()) > LONGEST {
            return;
        }
        // Don't revive old clicks at full strength on the first return.
        let mut found = false;
        for p in self.picks.iter_mut().filter(|p| p.typed == typed) {
            let weight = p.strength(now);
            if p.what == what {
                found = true;
                p.weight = Some((weight + 1.).min(3.));
                p.times = p.times.saturating_add(1);
            } else {
                p.weight = Some(weight * 0.5);
                p.times = p.times.div_ceil(2);
            }
            p.last = now;
        }
        self.picks.retain(|p| p.strength(now) >= 0.05);
        if !found {
            self.picks.push(Pick { typed, what: what.into(), times: 1, weight: Some(1.), last: now });
        }
        if self.picks.len() > MOST {
            self.picks.sort_by_key(|p| std::cmp::Reverse(p.last));
            self.picks.truncate(MOST);
        }
    }

    /// Relative to the last recorded choice when no clock is supplied.
    pub fn lifts(&self, typed: &str) -> HashMap<&str, i32> {
        self.lifts_at(typed, self.picks.iter().map(|p| p.last).max().unwrap_or_default())
    }

    /// Recent exact choices outweigh partial ones. A longer query is more
    /// specific, so an old shorter prefix has less say than the reverse.
    pub fn lifts_at(&self, typed: &str, now: i64) -> HashMap<&str, i32> {
        let typed = same(typed);
        let mut out = HashMap::new();
        if typed.is_empty() {
            return out;
        }
        let len = typed.chars().count() as f64;
        let exact = self.picks.iter().any(|p| p.typed == typed && p.strength(now) >= 0.5);
        for p in &self.picks {
            let factor = if p.typed == typed {
                1.
            } else if exact || p.typed.is_empty() {
                continue;
            } else if p.typed.starts_with(&typed) {
                0.85 * len / p.typed.chars().count() as f64
            } else if typed.starts_with(&p.typed) {
                0.3 * (p.typed.chars().count() as f64 / len).powi(2)
            } else {
                continue;
            };
            let weight = p.strength(now);
            let lift = ((120. * weight).min(30. + 90. * weight) * factor).round() as i32;
            if lift == 0 {
                continue;
            }
            let most = out.entry(p.what.as_str()).or_insert(lift);
            *most = lift.max(*most);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lift(h: &Habits, typed: &str, what: &str) -> i32 {
        h.lifts(typed).get(what).copied().unwrap_or(0)
    }
    #[test]
    fn what_was_chosen_comes_first_next_time() {
        let mut h = Habits::default();
        assert_eq!(lift(&h, "google", "chrome"), 0);
        h.learn("Google", "chrome", 1);
        assert_eq!((lift(&h, "google", "chrome"), lift(&h, "google", "drive")), (120, 0));
        // Fewer letters or more of them: probably the same wish, but less surely.
        assert_eq!((lift(&h, "goo", "chrome"), lift(&h, "google c", "chrome"), lift(&h, "gimp", "chrome")), (51, 20, 0));
        (2..5).for_each(|t| h.learn(" GOOGLE ", "chrome", t));
        assert_eq!(lift(&h, "google", "chrome"), 300);
    }
    #[test]
    fn a_change_of_mind_wins_soon() {
        let mut h = Habits::default();
        (0..9).for_each(|t| h.learn("co", "code", t));
        h.learn("co", "comet", 10);
        assert!(lift(&h, "co", "code") > lift(&h, "co", "comet"));
        (11..13).for_each(|t| h.learn("co", "comet", t));
        assert!(lift(&h, "co", "comet") > lift(&h, "co", "code"));
        // What was typed otherwise keeps its own answer.
        h.learn("cod", "code", 13);
        assert!(lift(&h, "cod", "code") > lift(&h, "cod", "comet"));
    }
    #[test]
    fn old_files_fade_and_relearning_does_not_restore_a_stale_lead() {
        let mut h: Habits = serde_json::from_str(r#"{"picks":[{"typed":"disk","what":"old","times":900,"last":100}]}"#).unwrap();
        assert_eq!(h.lifts_at("disk", 0)["old"], 300);
        assert_eq!(h.lifts_at("disk", 100 + HALF_LIFE)["old"], 165);
        let now = 100 + 12 * HALF_LIFE;
        assert!(h.lifts_at("disk", now).is_empty());
        h.learn("disk", "old", now);
        assert_eq!(h.lifts_at("disk", now)["old"], 120);
        let loaded: Habits = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
        assert_eq!(loaded.lifts_at("disk", now + HALF_LIFE)["old"], 60);
    }
    #[test]
    fn stale_exact_picks_do_not_hide_current_prefixes() {
        let mut h = Habits::default();
        h.learn("音乐", "old", 1);
        h.learn("音乐播放", "new", 10 * HALF_LIFE);
        assert_eq!(lift(&h, "音乐", "new"), 51);
        assert!(lift(&h, "音", "new") < lift(&h, "音乐", "new"));
        h.learn("音乐", "specific", 10 * HALF_LIFE);
        assert_eq!(lift(&h, "音乐", "new"), 0);
    }
    #[test]
    fn it_does_not_grow_without_end() {
        let mut h = Habits::default();
        (0..MOST as i64 + 50).for_each(|t| h.learn(&format!("q{t}"), "x", t));
        assert_eq!((lift(&h, "q0", "x"), lift(&h, &format!("q{}", MOST + 49), "x")), (0, 120));
        for typed in ["", "  ", &"q".repeat(LONGEST + 1)] {
            h.learn(typed, "x", 999);
        }
        assert_eq!(h.picks.len(), MOST);
        assert!(h.picks.iter().all(|p| p.last < 999));
    }
}
