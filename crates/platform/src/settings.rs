//! Localized Windows Settings catalog. Based on fursonek/smooth #773 (p4c1f1cu5).
//! Only Settings page IDs are launchable; the catalog's executable deep links are never run.
use crate::util;
use smooth_core::search::plain;
use windows::core::HSTRING;
use windows::Win32::UI::Shell::{FOLDERID_Windows, SHLoadIndirectString};

pub const APP: &str = r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";

pub struct Setting {
    pub name: String,
    pub page: String,
    title: String,
    keywords: String,
}

impl Setting {
    /// The query is folded once per search, the catalog once per process.
    pub fn score(&self, q: &str) -> Option<i32> {
        if q.is_empty() {
            return None;
        }
        if self.title == q {
            return Some(940);
        }
        if self.title.starts_with(q) {
            return Some(730);
        }
        let mut words = q.split_whitespace();
        if words.clone().all(|w| self.title.contains(w)) {
            return Some(510);
        }
        if !q.chars().any(char::is_alphanumeric) || q.chars().nth(1).is_none() {
            return None;
        }
        words.all(|w| self.title.contains(w) || self.keywords.contains(w)).then_some(240)
    }
}

fn resource(key: &str) -> Option<String> {
    if !key.starts_with("@{windows?ms-resource://") {
        return None;
    }
    let mut buf = [0u16; 2048];
    unsafe { SHLoadIndirectString(&HSTRING::from(key), &mut buf, None) }.ok()?;
    let value = util::text(&buf);
    (!value.is_empty() && !value.starts_with('@')).then_some(value)
}

fn tag<'a>(element: &'a str, start: &str) -> Option<&'a str> {
    Some(element.split_once(start)?.1.split_once('<')?.0.trim())
}

fn parse(xml: &str, resolve: impl Fn(&str) -> Option<String>) -> Vec<Setting> {
    let mut seen = std::collections::HashSet::new();
    xml.split("</SearchableContent>")
        .filter_map(|item| {
            if item.contains("<DeepLink") {
                return None;
            }
            let id = tag(item, "<PageID>").or_else(|| tag(item, r#"<Node Type="Page">"#))?;
            let suffix = id.strip_prefix("SettingsPage")?;
            if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                return None;
            }
            let name = resolve(tag(item, "<Description>")?)?;
            if !seen.insert((id, name.clone())) {
                return None;
            }
            let keywords = tag(item, "<HighKeywords>").and_then(&resolve).unwrap_or_default();
            Some(Setting { title: plain(&name), name, page: id.into(), keywords: plain(&keywords) })
        })
        .collect()
}

/// Servicing updates can leave several versions of the same catalog.
pub fn all() -> Vec<Setting> {
    let Some(root) = crate::apps::known_dir(&FOLDERID_Windows) else { return vec![] };
    let dir = root.join(r"ImmersiveControlPanel\Settings");
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let n = f.file_name();
            let n = n.to_str()?;
            (n.starts_with("AllSystemSettings_") && n.ends_with(".xml")).then_some((f.metadata().ok()?.len(), f.path()))
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, path) in files {
        if let Ok(xml) = std::fs::read_to_string(path) {
            let items = parse(&xml, resource);
            if !items.is_empty() {
                return items;
            }
        }
    }
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_settings_pages_are_indexed() {
        let xml = r#"<SearchableContent><Node Type="Page">SettingsPageAbout</Node><Description>À propos du PC</Description><HighKeywords>Infos système</HighKeywords></SearchableContent>
            <SearchableContent><PageID>SettingsPageAbout</PageID><Description>À propos du PC</Description></SearchableContent>
            <SearchableContent><PageID>SettingsPageAbout</PageID><DeepLink>tool.exe</DeepLink><Description>Other</Description></SearchableContent>
            <SearchableContent><PageID>SettingsPageAbout &amp; app</PageID><Description>Wrong</Description></SearchableContent>"#;
        let items = parse(xml, |s| Some(s.into()));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].page, "SettingsPageAbout");
        assert!(items[0].score("a propos") > items[0].score("systeme"));
        assert!(items[0].score("pc systeme").is_some());
        assert!(items[0].score("pc keyboard").is_none());
    }

    #[test]
    #[ignore = "reads this Windows installation's Settings catalog"]
    fn installed_catalog_has_localized_pages() {
        let items = all();
        assert!(items.len() > 100, "only {} localized settings", items.len());
        for page in ["SettingsPageAbout", "SettingsPageClipboard", "SettingsPageGameMode"] {
            assert!(items.iter().any(|s| s.page == page && s.score(&plain(&s.name)).is_some()), "{page}");
        }
    }
}
