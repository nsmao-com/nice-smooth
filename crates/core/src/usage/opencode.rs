//! The official Go CLI response and the separate OpenCode Quota v6 plugin cache.
use super::{moment, percentage, Plan, Value, Window};
use crate::date::{Date, DAY};
use std::collections::BTreeMap;

/// `opencode api GET /api/experimental/usage/limits`. Percentages are used, not left.
pub fn go(bytes: &[u8], now: i64) -> Option<Plan> {
    let reply: Value = serde_json::from_slice(bytes).ok()?;
    let data = &reply["data"];
    let workspace = &data["workspace"];
    let id = workspace["id"].as_str()?.trim();
    if id.is_empty() || id.len() > 128 || id.contains(char::is_control) {
        return None;
    }
    let name = workspace["name"].as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 128 && !s.contains(char::is_control));
    let read = |key: &str| {
        let meter = &data["go"][key];
        let percent = meter["percent"].as_f64().filter(|p| (0.0..=100.0).contains(p))?;
        let used = if meter["limited"].as_bool()? { 100. } else { percent as f32 };
        let resets_at = meter["resetsAt"].as_i64()? / 1000;
        if resets_at <= now || resets_at > now + 32 * DAY {
            return None;
        }
        let length = match key {
            "rolling" => 5 * 3600,
            "weekly" => 7 * DAY,
            _ => {
                let end = Date::of(resets_at);
                (end.days() - end.add_months(-1).days()) * DAY
            }
        };
        Some(Window { seen: now, label: String::new(), used, resets_at, length })
    };
    let windows: Vec<_> = ["rolling", "weekly", "monthly"].into_iter().filter_map(read).collect();
    (!windows.is_empty()).then(|| Plan { id: format!("opencode-go:{id}"), maker: "OpenCode Go".into(), name: name.unwrap_or("OpenCode Go").into(), windows, seen: now, ..Default::default() })
}

#[test]
fn go_respects_the_workspace_and_individual_resets() {
    use crate::config::Number;
    let now = 1798725000;
    let mut reply = serde_json::json!({"data":{"workspace":{"id":"org_one","name":"Personal"},"go":{
        "rolling":{"percent":1,"limited":false,"resetsAt":1798726926000_i64},
        "weekly":{"percent":99.9,"limited":true,"resetsAt":1799020800000_i64},
        "monthly":{"percent":3,"limited":false,"resetsAt":1801288512000_i64}
    }}});
    let read = |v: &Value| go(&serde_json::to_vec(v).unwrap(), now);
    let plan = read(&reply).unwrap();
    assert_eq!((&*plan.id, &*plan.name), ("opencode-go:org_one", "Personal"));
    assert_eq!(plan.windows.len(), 3);
    assert_eq!(plan.windows[2].length, 31 * DAY);
    assert_eq!(plan.main(Number::Session, now).unwrap().used, 1.);
    assert_eq!(plan.main(Number::Week, now).unwrap().used, 100.);
    assert_eq!(plan.main(Number::Fullest, 1799020800).unwrap().used, 3.);
    assert!(plan.main(Number::Fullest, 1801288512).is_none());
    reply["data"]["workspace"]["id"] = "org_two".into();
    reply["data"]["go"]["rolling"]["percent"] = (-1).into();
    reply["data"]["go"]["weekly"]["resetsAt"] = (now * 1000).into();
    let other = read(&reply).unwrap();
    assert_ne!(other.id, plan.id);
    assert_eq!(other.windows, plan.windows[2..]);
    reply["data"]["workspace"] = Value::Null;
    assert!(read(&reply).is_none());
    for bytes in ["not JSON", r#"{"data":null}"#, r#"{"data":{"workspace":{"id":"org_one"},"budgets":[]}}"#] {
        assert!(go(bytes.as_bytes(), now).is_none());
    }
}

// Strip comments as whitespace, preserving slashes and escaped quotes inside strings.
pub(super) fn jsonc(text: &str) -> Option<Value> {
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    let mut json = String::with_capacity(text.len());
    let mut comma = None;
    while let Some(c) = chars.next() {
        if c == '/' {
            match chars.next()? {
                '/' => {
                    chars.find(|c| matches!(c, '\r' | '\n'));
                }
                '*' => loop {
                    if chars.next()? == '*' && chars.next_if_eq(&'/').is_some() {
                        break;
                    }
                },
                _ => return None,
            }
            json.push(' ');
            continue;
        }
        if matches!(c, ']' | '}') {
            if let Some(i) = comma.take() {
                json.truncate(i);
            }
        }
        if !c.is_ascii_whitespace() {
            comma = (c == ',').then_some(json.len());
        }
        json.push(c);
        if c == '"' {
            loop {
                let ch = chars.next()?;
                json.push(ch);
                match ch {
                    '"' => break,
                    '\\' => json.push(chars.next()?),
                    _ => (),
                }
            }
        }
    }
    serde_json::from_str(&json).ok()
}

const PROVIDER: &str = "quota-providers";

pub fn plans(config: &str, snapshot: &str, now: i64) -> Option<Vec<Plan>> {
    let config = jsonc(config)?;
    let providers = &config["providers"];
    if providers["off"].as_array().is_some_and(|ids| ids.iter().any(|id| id == PROVIDER)) {
        return None;
    }
    let snapshot: Value = serde_json::from_str(snapshot).ok()?;
    if snapshot["version"] != 2 {
        return None;
    }
    // Never fill holes from another identity's older cache.
    let (checked, entry) = snapshot["entries"]
        .as_object()?
        .iter()
        .filter(|(key, e)| key.starts_with("quota-providers|") && e["providerId"] == PROVIDER)
        .filter_map(|(_, e)| Some((e["checkedAtMs"].as_i64()?, e)))
        .max_by_key(|(time, _)| *time)?;
    let mut rows = BTreeMap::new();
    for item in entry["rows"].as_array()? {
        let row = &item["row"];
        if row["providerId"] == PROVIDER {
            if let Some(id) = row["id"].as_str().and_then(|id| id.strip_prefix("quota-providers.custom.")) {
                rows.insert(id, row);
            }
        }
    }
    let mut plans = vec![];
    for def in providers["custom"].as_array()? {
        if def["enabled"] == false || def["mode"] != "local-estimate" {
            continue;
        }
        let Some(id) = def["id"].as_str().filter(|s| !s.is_empty()) else { continue };
        let mut windows = vec![];
        for rule in def["windows"].as_array().into_iter().flatten() {
            let Some(key) = rule["id"].as_str() else { continue };
            for suffix in ["", "_budget"] {
                let Some(row) = rows.remove(format!("{id}.{key}{suffix}").as_str()) else { continue };
                let Some(left) = percentage(row, &["percentRemaining"]).filter(|n| *n <= 100.) else { continue };
                let seen = row["observedAtMs"].as_i64().or_else(|| entry["okAtMs"].as_i64()).unwrap_or(checked) / 1000;
                if seen <= 0 || row["expiresAtMs"].as_i64().is_some_and(|t| t / 1000 <= now) {
                    continue;
                }
                let reset = &row["resetsAt"];
                let resets_at = moment(reset).unwrap_or(0);
                if !reset.is_null() && resets_at <= now {
                    continue;
                }
                let length = moment(&row["windowStartedAt"]).filter(|t| *t > 0 && *t < resets_at).map_or(0, |t| resets_at - t);
                let label = row["label"].as_str().or_else(|| rule["label"].as_str()).unwrap_or(key);
                windows.push(Window { seen, label: label.into(), used: 100. - left.max(0.), resets_at, length });
            }
        }
        if let Some(seen) = windows.iter().map(|w| w.seen).max() {
            plans.push(Plan { id: format!("opencode:{id}"), maker: "OpenCode".into(), name: def["label"].as_str().unwrap_or(id).into(), windows, seen, ..Default::default() });
        }
    }
    Some(plans)
}
