//! Magpie's local, kept quota readings and the human-readable "groups" listing.
//! Never carry account names, errors or model targets out of the parser.
use super::{moment, percentage, Plan, Value, Window, DAY};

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
    Some(Window { label: name.into(), used, resets_at, length })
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
    let balance = row["balance"].as_str().filter(|s| s.len() <= 32 && s.bytes().any(|c| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || "., -+$¥€£₹₩₽".contains(c))).unwrap_or("");
    if windows.is_empty() && balance.is_empty() {
        return None;
    }
    let name = row["name"].as_str().filter(|s| label(s)).unwrap_or(provider);
    Some(Plan { id: format!("magpie:{pin}"), name: name.into(), maker: "Magpie".into(), windows, extras, balance: balance.into(), seen, spare: 0 })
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
            if !label(name) || !slug(prefix) || !slug(id) || !slug(policy) || cols.next().is_some() {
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
            Some(Route { name: name.into(), policy: policy.into(), chain })
        })
        .collect()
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
    }
}
