//! Magpie's local, kept quota readings and the human-readable "groups" listing.
//! Only expose display labels and aggregates, never request bodies or account targets.
use super::{moment, percentage, Plan, Value, Window, DAY};
use crate::date::Date;
use std::collections::BTreeMap;

/// Only the port and process id are trusted as hints, never a URL or executable path.
pub fn gateway(json: &str) -> Option<(u32, u16)> {
    let v: Value = serde_json::from_str(json).ok()?;
    let port: u16 = v["addr"].as_str()?.strip_prefix("127.0.0.1:")?.parse().ok()?;
    let pid = u32::try_from(v["pid"].as_u64()?).ok()?;
    (port != 0 && pid != 0).then_some((pid, port))
}

pub struct Reading {
    pub plans: Vec<Plan>,
    pub total: usize,
    pub last: Option<String>,
}

fn slug(s: &str) -> bool {
    !s.is_empty() && s.len() <= 96 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn label(s: &str) -> bool {
    !s.is_empty() && s.len() <= 96 && s.chars().all(|c| c.is_alphanumeric() || " .:_-+()".contains(c))
}

fn window(w: &Value, now: i64) -> Option<Window> {
    if ["text", "balance", "unlimited"].iter().any(|k| !matches!(w.get(k), None | Some(Value::Null | Value::Bool(false)))) {
        return None;
    }
    let used = percentage(w, &["used"]).or_else(|| percentage(w, &["remaining"]).map(|n| 100.0 - n))?;
    let resets_at = match w.get("resetsAt") {
        None | Some(Value::Null) => 0,
        Some(t) => moment(t)?,
    };
    if !(0.0..=100.0).contains(&used) || (resets_at != 0 && resets_at <= now) {
        return None;
    }
    let name = w["name"].as_str().filter(|s| label(s)).unwrap_or("");
    let length = match name.to_ascii_lowercase().as_str() {
        "5 hours" => 5 * 3600,
        "1 day" | "daily" => DAY,
        "7 days" | "weekly" => 7 * DAY,
        "month" | "monthly" => 30 * DAY,
        _ => 0,
    };
    Some(Window { seen: 0, label: name.into(), used, resets_at, length })
}

fn account(row: &Value, now: i64) -> Option<Plan> {
    if ["error", "readError"].iter().any(|k| row.get(k).is_some_and(|e| !e.is_null() && e != "" && e != false)) {
        return None;
    }
    let pin = row["pin"].as_str()?;
    let (provider, suffix) = pin.split_once('/')?;
    if !slug(provider) || row["provider"] != provider || !matches!(suffix.len(), 10 | 16) || !suffix.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let seen = moment(&row["readAt"]).or_else(|| moment(&row["asOf"]))?;
    let mut windows = vec![];
    let mut extras = vec![];
    for w in row["windows"].as_array().into_iter().flatten() {
        if let Some(limit) = window(w, now) {
            if w["aside"] == true {
                extras.push(limit);
            } else {
                windows.push(limit);
            }
        }
    }
    let balance = super::amount(&row["balance"]);
    if windows.is_empty() && balance.is_empty() {
        return None;
    }
    let name = row["name"].as_str().filter(|s| label(s)).unwrap_or(provider);
    Some(Plan { id: format!("magpie:{pin}"), name: name.into(), maker: "Magpie".into(), windows, extras, balance: balance.into(), seen, ..Default::default() })
}

pub fn quotas(json: &str, now: i64) -> Option<Reading> {
    let v: Value = serde_json::from_str(json).ok()?;
    let rows = v["data"].as_array()?;
    let mut counts = std::collections::HashMap::new();
    for provider in rows.iter().filter_map(|r| r["provider"].as_str()) {
        *counts.entry(provider).or_insert(0) += 1;
    }
    let mut reading = Reading { plans: vec![], total: rows.len(), last: None };
    for row in rows {
        let Some(mut plan) = account(row, now) else { continue };
        if counts[row["provider"].as_str()?] > 1 {
            plan.name.push_str(" · ");
            plan.name.push_str(&plan.id[plan.id.len() - 4..]);
        }
        if row["last"] == true {
            reading.last = Some(plan.id.clone());
            reading.plans.insert(0, plan);
        } else {
            reading.plans.push(plan);
        }
    }
    Some(reading)
}

#[derive(Debug, Clone)]
pub struct Route {
    pub id: String,
    pub name: String,
    pub policy: String,
    pub chain: String,
}

pub fn routes(list: &str) -> Vec<Route> {
    list.lines()
        .filter_map(|line| {
            let mut cols = line.trim().split("  ").map(str::trim).filter(|s| !s.is_empty());
            let (name, group, policy, members) = (cols.next()?, cols.next()?, cols.next()?, cols.next()?);
            let (prefix, id) = group.split_once('/')?;
            if !label(name) || !matches!(prefix, "auto" | "group") || !slug(id) || id.starts_with('-') || !slug(policy) || cols.next().is_some() {
                return None;
            }
            let names: Option<Vec<_>> = members
                .split(['→', '·'])
                .map(|target| {
                    let (provider, _) = target.trim().split_once('/')?;
                    slug(provider).then(|| if target.contains("(not served:") { format!("{provider} ×") } else { provider.to_string() })
                })
                .collect();
            let chain = names?.join(if members.contains('→') { " → " } else { " · " });
            Some(Route { id: group.into(), name: name.into(), policy: policy.into(), chain })
        })
        .collect()
}

impl Route {
    /// Only a freshly enumerated group may be passed to the CLI.
    pub fn args(&self, action: &str) -> Option<Vec<String>> {
        let (prefix, id) = self.id.split_once('/')?;
        if !matches!(prefix, "group" | "auto") || !slug(id) || id.starts_with('-') {
            return None;
        }
        match action {
            "claude" | "codex" => Some(vec![action.into(), self.id.clone()]),
            "order" | "smart" | "usage" | "fast" | "cheap" if prefix == "group" => Some(vec!["group".into(), "set".into(), id.into(), format!("routing={action}")]),
            _ => None,
        }
    }
}

pub struct Activity {
    pub label: String,
    pub provider: String,
}

pub fn activity(json: &str) -> Option<Activity> {
    let data: Value = serde_json::from_str(json).ok()?;
    data["active"].as_array()?.iter().find_map(|a| {
        let model = a["model"].as_str()?.split('#').next()?;
        let provider = a["provider"].as_str()?;
        if !slug(provider) || model.len() > 96 || !model.split('/').all(slug) {
            return None;
        }
        let seconds = a["ms"].as_u64()? as f64 / 1000.;
        Some(Activity { label: format!("{} · {provider} · {seconds:.1}s", model.rsplit('/').next()?), provider: provider.into() })
    })
}

#[derive(Default)]
pub struct Total {
    pub tokens: u64,
    pub cost: f64,
    pub decoded: u64,
    pub ms: u64,
}
impl Total {
    pub fn speed(&self) -> Option<f64> {
        if self.ms == 0 {
            return None;
        }
        Some(1000. * self.decoded as f64 / self.ms as f64)
    }
}
#[derive(Default)]
pub struct Report {
    pub totals: [BTreeMap<String, Total>; 4],
    /// Provider-level costs. A gateway provider can serve several accounts;
    /// never attribute these numbers to just one of its pins.
    pub costs: BTreeMap<String, Vec<(Date, Option<f64>)>>,
}

pub const FORTNIGHT: usize = 3;

fn add(map: &mut BTreeMap<String, Total>, id: &str, row: &Value, tokens: u64) -> Option<()> {
    if !slug(id) || row["calls"].as_u64()? == 0 {
        return Some(());
    }
    let t = map.entry(id.into()).or_default();
    t.tokens = t.tokens.checked_add(tokens)?;
    t.cost += row["cost"].as_f64()?;
    if !t.cost.is_finite() {
        return None;
    }
    t.decoded = t.decoded.checked_add(row["decode_out"].as_u64().unwrap_or(0))?;
    t.ms = t.ms.checked_add(row["decode_ms"].as_u64().unwrap_or(0))?;
    Some(())
}

/// Optional history must not invalidate today's numbers if the gateway has
/// only a short series or an older bucket lacks provider details.
fn fortnight(days: &[Value], report: &mut Report) -> Option<()> {
    let days = days.get(days.len().checked_sub(14)?..)?;
    let mut totals = BTreeMap::new();
    let mut dates = vec![];
    for day in days {
        dates.push(Date::parse(day["time"].as_str()?)?);
        if let Some(rows) = day["by"]["provider"].as_object() {
            for (id, row) in rows {
                if row["cost"].as_f64().is_some_and(|v| v < 0.) {
                    return None;
                }
                add(&mut totals, id, row, row["tokens"].as_u64()?)?;
            }
        } else if day["calls"].as_u64() != Some(0) {
            return None;
        }
    }
    for id in totals.keys() {
        let costs = days
            .iter()
            .zip(&dates)
            .map(|(day, &date)| {
                let row = &day["by"]["provider"][id.as_str()];
                let cost = if row["calls"].as_u64().unwrap_or_default() == 0 { 0. } else { row["cost"].as_f64().unwrap_or_default() };
                (date, Some(cost))
            })
            .collect();
        report.costs.insert(id.clone(), costs);
    }
    report.totals[FORTNIGHT] = totals;
    Some(())
}

/// Daily buckets use the gateway's own local calendar, including across DST.
pub fn report(json: &str, first: impl FnOnce(String) -> Option<String>) -> Option<Report> {
    let data: Value = serde_json::from_str(json).ok()?;
    let days = data["series"].as_array()?;
    let today = Date::parse(days.last()?["time"].as_str()?)?;
    let month = Date::new(today.y, today.m, 1);
    let starts = [today, today.week_start(true), month];
    let mut report = Report::default();
    for (i, day) in days.iter().rev().enumerate() {
        let date = Date::parse(day["time"].as_str()?)?;
        if today.days() - date.days() != i as i64 {
            return None;
        }
        for (map, start) in report.totals.iter_mut().zip(starts) {
            if date < start {
                continue;
            }
            if let Some(rows) = day["by"]["provider"].as_object() {
                for (id, row) in rows {
                    add(map, id, row, row["tokens"].as_u64()?)?;
                }
            } else if day["calls"].as_u64().unwrap_or_default() > 0 {
                return None;
            }
        }
    }
    let needed = (today.days() - month.min(starts[1]).days() + 1) as usize;
    if days.len() < needed {
        // A 30-day series lacks the first day on the 31st.
        if days.len() != 30 || today.d != 31 {
            return None;
        }
        let key = month.key();
        let day: Value = serde_json::from_str(&first(key.clone())?).ok()?;
        if day["day"] != key {
            return None;
        }
        for row in day["by"]["provider"].as_array()? {
            let tokens = ["input", "output", "cache_read", "cache_write"].into_iter().try_fold(0u64, |n, k| n.checked_add(row[k].as_u64()?))?;
            add(&mut report.totals[2], row["id"].as_str()?, row, tokens)?;
        }
    }
    let _ = fortnight(days, &mut report);
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_a_local_gateway() {
        assert_eq!(gateway(r#"{"addr":"127.0.0.1:3456","pid":7}"#), Some((7, 3456)));
        for addr in ["127.0.0.1:0", "127.0.0.1:80/path", "192.168.1.1:3456", "127.0.0.1:80@host"] {
            assert!(gateway(&format!(r#"{{"addr":"{addr}","pid":7}}"#)).is_none());
        }
    }

    #[test]
    fn balances_and_stale_readings_are_not_percentages() {
        let read = quotas(
            r#"{"data":[
            {"provider":"a","pin":"a/0123456789","readAt":100,"balance":"$-1.25","name":"private@example.org"},
            {"provider":"b","pin":"b/1234567890","readAt":105,"last":true,"windows":[
                {"name":"7 days","remaining":24,"resetsAt":300},{"name":"re:Invent bonus","used":100,"aside":true},{"used":5,"resetsAt":120},{"unlimited":true,"used":0}]},
            {"provider":"c","pin":"c/0000000000","readAt":110,"readError":"offline","balance":"$20"},
            {"provider":"d","pin":"d/user@example.org","readAt":100,"balance":"$50"}
        ]}"#,
            200,
        )
        .unwrap();
        assert_eq!((read.total, read.plans.len()), (4, 2));
        let b = &read.plans[0];
        assert_eq!(read.last.as_ref(), Some(&b.id));
        assert_eq!(b.windows.len(), 1);
        assert_eq!(b.extras.len(), 1);
        assert_eq!(b.extras[0].label, "re:Invent bonus");
        assert_eq!(b.main(crate::config::Number::Fullest, 200).unwrap().used, 76.0);
        assert_eq!((b.windows[0].used, b.windows[0].length), (76.0, 7 * DAY));
        assert!(b.main(crate::config::Number::Week, 300).is_none());
        let a = &read.plans[1];
        assert!(a.windows.is_empty());
        assert_eq!((a.name.as_str(), a.balance.as_str()), ("a", "$-1.25"));
    }

    #[test]
    fn rules_keep_order_but_never_account_targets() {
        let rows = routes("  Model A    auto/a   order  first/model → second/user@example.org (not served: off)\nModel B  auto/b  smart  a/model · b/model\nother text");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].chain, "first → second ×");
        assert_eq!(rows[1].policy, "smart");
        assert_eq!(rows[1].chain, "a · b");
        assert_eq!(rows[0].args("codex").unwrap(), ["codex", "auto/a"]);
        assert!(rows[0].args("smart").is_none());
        let group = routes("A  group/main  order  a/b").remove(0);
        assert_eq!(group.args("usage").unwrap(), ["group", "set", "main", "routing=usage"]);
        assert!(group.args("rm").is_none());
        assert!(routes("A  group/--help  order  a/b").is_empty());
    }
    #[test]
    fn calendar_month_includes_the_first_and_activity_hides_pins() {
        let days: Vec<_> = (2..=31).map(|d| serde_json::json!({"time":format!("2026-12-{d:02}"),"by":{"provider":{"a":{"calls":1,"tokens":9,"cost":0.1}}}})).collect();
        let r = report(&serde_json::json!({"series":days}).to_string(), |key| {
            Some(serde_json::json!({"day":key,"by":{"provider":[{"id":"a","calls":1,"input":2,"output":1,"cache_read":2,"cache_write":1,"cost":0.2}]}}).to_string())
        })
        .unwrap();
        assert_eq!(r.totals.map(|m| m["a"].tokens), [9, 36, 276, 126]);
        assert_eq!(r.costs["a"][0], (Date::new(2026, 12, 18), Some(0.1)));
        let active = activity(r#"{"active":[{"model":"a/m#secret","provider":"a","ms":1200}]}"#).unwrap();
        assert_eq!(active.label, "m · a · 1.2s");
        assert_eq!(active.provider, "a");
        assert!(activity(r#"{"active":[]}"#).is_none());
    }

    #[test]
    fn provider_costs_cross_months_without_filling_unknown_history() {
        let today = Date::new(2027, 1, 2);
        let mut days: Vec<_> = (0..14).rev().map(|n| serde_json::json!({"time":today.add(-n).key(),"calls":0})).collect();
        for i in [0, 12, 13] {
            days[i]["calls"] = 1.into();
            days[i]["by"] = serde_json::json!({"provider":{"a":{"calls":1,"cost":0.25,"tokens":30}}});
        }
        let read = |days: &[Value]| report(&serde_json::json!({"series":days}).to_string(), |_| None).unwrap();
        let full = read(&days);
        assert_eq!(full.totals[2]["a"].cost, 0.5);
        assert_eq!(full.totals[FORTNIGHT]["a"].cost, 0.75);
        assert_eq!(full.costs["a"][1], (today.add(-12), Some(0.)));
        assert!(read(&days[1..]).costs.is_empty());
        days[0]["by"] = Value::Null;
        assert!(read(&days).costs.is_empty());
    }
}
