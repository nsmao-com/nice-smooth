//! OpenCode Quota v6. Definitions describe limits, not remaining allowances.
use super::{moment, percentage, Plan, Value, Window};
use std::collections::BTreeMap;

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
