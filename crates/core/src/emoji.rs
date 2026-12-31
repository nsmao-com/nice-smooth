//! Offline Win+V search. Unicode Emoji 15.1 and CLDR 45; see emoji/refresh.py.
use crate::{i18n, search::plain};

pub const LICENSE: &str = include_str!("emoji/LICENSE");
const GLYPHS: &str = include_str!(concat!(env!("OUT_DIR"), "/glyphs"));
pub const GROUPS: [(&str, &str); 11] = [
    ("🔎", "All"),
    ("🕘", "Recent"),
    ("😀", "Smileys"),
    ("👋", "People"),
    ("🐻", "Animals"),
    ("🍎", "Food"),
    ("🚗", "Travel"),
    ("⚽", "Activities"),
    ("💡", "Objects"),
    ("❤️", "Symbols"),
    ("🏁", "Flags"),
];

pub struct Entry {
    pub glyph: &'static str,
    pub name: String,
    group: usize,
    keywords: String,
}

impl Entry {
    /// Windows draws most regional flags as two letters. Add the local name.
    pub fn region(&self) -> Option<&str> {
        if self.group != 10 || !self.glyph.chars().all(|c| ('🇦'..='🇿').contains(&c)) {
            return None;
        }
        Some(self.name.split_once([':', '：']).map_or(self.name.as_str(), |(_, name)| name.trim()))
    }
}

/// IDs are positions in the immutable Unicode list, not IDs from the clipboard.
#[derive(Default)]
pub struct Picker {
    languages: Vec<&'static str>,
    entries: Vec<Entry>,
    recent: Vec<usize>,
    pub group: usize,
    pub results: Vec<usize>,
}

impl Picker {
    pub fn item(&self, id: usize) -> &Entry {
        &self.entries[id]
    }

    pub fn remember(&mut self, id: usize) {
        self.recent.retain(|i| *i != id);
        self.recent.insert(0, id);
        self.recent.truncate(30);
    }

    pub fn search(&mut self, query: &str) {
        let language = i18n::language_code();
        let languages: Vec<_> = std::iter::once(language).chain(i18n::input_locales().map(|l| l.code).filter(|&code| code != language)).collect();
        if languages != self.languages {
            self.load(languages);
        }
        self.filter(query);
    }

    fn load(&mut self, languages: Vec<&'static str>) {
        let tables: Vec<_> = languages
            .iter()
            .map(|code| {
                let bytes = miniz_oxide::inflate::decompress_to_vec(i18n::find(code).unwrap().emoji).expect("built-in emoji");
                String::from_utf8(bytes).expect("emoji annotations are UTF-8")
            })
            .collect();
        let mut rows: Vec<_> = tables.iter().map(|t| t.lines()).collect();
        self.entries = GLYPHS
            .lines()
            .map(|row| {
                let (group, glyph) = row.split_once('\t').unwrap();
                let mut terms = rows.iter_mut().map(|r| r.next().unwrap());
                let local = terms.next().unwrap();
                let name = local.split('|').next().unwrap().to_owned();
                let mut keywords = format!("{glyph}|{local}");
                for extra in terms {
                    keywords.push('|');
                    keywords.push_str(extra);
                }
                // Common chat terms that are missing from the formal CLDR names.
                keywords.push_str(match glyph {
                    "❤️" => "|爱心|愛心|红心|紅心|love",
                    "👍" => "|点赞|點讚|赞|讚|good",
                    "😂" => "|笑哭|哈哈|lol",
                    "🎉" => "|恭喜|庆祝|慶祝",
                    _ => "",
                });
                Entry { glyph, name, group: group.parse().unwrap(), keywords: plain(&keywords) }
            })
            .collect();
        self.languages = languages;
    }

    fn filter(&mut self, query: &str) {
        self.results.clear();
        if self.group == 1 {
            self.results.extend_from_slice(&self.recent);
        } else {
            self.results.extend(self.entries.iter().enumerate().filter(|(_, e)| self.group == 0 || self.group == e.group).map(|(id, _)| id));
        }
        let q = plain(query.trim());
        if !q.is_empty() {
            self.results.retain(|&id| q.split_whitespace().all(|term| self.entries[id].keywords.contains(term)));
            self.results.sort_by_cached_key(|&id| {
                let e = &self.entries[id];
                (e.glyph != q && plain(&e.name) != q, !e.keywords.split('|').any(|word| word == q), !matches!(e.glyph, "❤️" | "👍" | "😂" | "🎉"))
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn localized_names_and_english_tags_share_the_same_id() {
        let mut p = Picker::default();
        for language in i18n::locales() {
            p.load(vec![language.code, "en"]);
            assert_eq!(p.entries.len(), 1898);
            assert!(p.entries.iter().all(|e| !e.name.is_empty() && (2..GROUPS.len()).contains(&e.group)));
            p.filter("RED heart");
            assert!(p.results.iter().any(|&id| p.item(id).glyph == "❤️"));
        }
        p.load(vec!["zh-cn", "en", "ru"]);
        assert_eq!(p.entries.iter().find(|e| e.glyph == "🇨🇳").unwrap().region(), Some("中国"));
        for q in ["爱心", "сердце", "❤️", "red heart"] {
            p.filter(q);
            assert!(p.results.iter().any(|&id| p.item(id).name == "红心"));
        }
        p.filter("点赞");
        let id = p.results[0];
        assert_eq!(p.item(id).glyph, "👍");
        p.remember(id);
        p.remember(0);
        p.remember(id);
        p.group = 1;
        p.filter("");
        assert_eq!(p.results, [id, 0]);
        p.group = 2;
        p.filter("点赞");
        assert!(p.results.is_empty());
    }
}
