//! All apps in Start: under letters, in the folders the Start menu of Windows has them in, and which letters there are.
use crate::search::{fold, plain, romanized, syllable};
use std::collections::{BTreeSet, HashMap};

/// Stable display order independent of the current language and recent usage.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Category {
    Productivity,
    Communication,
    Browsers,
    Creativity,
    Development,
    Entertainment,
    Tools,
    Other,
}

/// Match product names, not substrings of unrelated shortcuts (e.g. Word in
/// Password). Use the original shortcut name even when the user renamed it.
pub fn category(name: &str, english: &str, executable: &str, id: &str) -> Category {
    use Category::*;
    if crate::tasks::launcher_link(id) {
        return Entertainment;
    }
    for label in [name, english, executable] {
        let lower = label.to_ascii_lowercase();
        if lower.contains("visual studio") || lower.contains("android studio") || lower.contains("sublime text") || lower.contains("vs code") {
            return Development;
        }
        for word in lower.split(|c: char| !c.is_alphanumeric()) {
            let group = match word {
                "word" | "winword" | "excel" | "powerpoint" | "powerpnt" | "onenote" | "notion" | "obsidian" | "office" | "wps" | "libreoffice" | "acrobat" | "outlook" | "calendar" | "日历"
                | "日曆" | "便笺" | "便箋" => Productivity,
                "wechat" | "weixin" | "微信" | "企业微信" | "企業微信" | "qq" | "tim" | "telegram" | "discord" | "teams" | "slack" | "zoom" | "whatsapp" | "signal" | "skype" | "钉钉" | "飛書"
                | "飞书" | "腾讯会议" => Communication,
                "chrome" | "firefox" | "edge" | "msedge" | "brave" | "chromium" | "opera" | "vivaldi" | "librewolf" | "browser" | "浏览器" | "瀏覽器" => Browsers,
                "photoshop" | "illustrator" | "lightroom" | "premiere" | "figma" | "blender" | "inkscape" | "paint" | "mspaint" | "gimp" | "krita" | "capcut" | "clipchamp" | "canva" | "剪映"
                | "剪映专业版" | "画图" | "小畫家" => Creativity,
                "devenv" | "vscode" | "vscodium" | "cursor" | "windsurf" | "pycharm" | "webstorm" | "intellij" | "jetbrains" | "rider" | "rustrover" | "docker" | "postman" | "git" | "github"
                | "nodejs" | "python" | "powershell" | "terminal" | "终端" | "終端機" => Development,
                "spotify" | "steam" | "xbox" | "epicgameslauncher" | "games" | "music" | "vlc" | "netflix" | "youtube" | "bilibili" | "foobar2000" | "网易云音乐" | "酷狗音乐" | "哔哩哔哩"
                | "qq音乐" | "音乐" | "音樂" => Entertainment,
                "settings"
                | "calculator"
                | "notepad"
                | "explorer"
                | "snippingtool"
                | "taskmgr"
                | "powertoys"
                | "winrar"
                | "7zfm"
                | "everything"
                | "设置"
                | "設定"
                | "计算器"
                | "計算機"
                | "记事本"
                | "記事本"
                | "文件资源管理器"
                | "檔案總管"
                | "截图工具" => Tools,
                _ => continue,
            };
            return group;
        }
    }
    Other
}

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Letter(char),
    Folder {
        name: String,
        count: usize,
        open: bool,
    },
    /// The place in the list that was given, and whether it is shown inside a folder.
    App {
        at: usize,
        inside: bool,
    },
}

/// Keep the jump menu bounded: use syllabary rows and initial consonants
/// rather than one heading per kana, Hangul syllable or Han character.
pub fn heading(name: &str) -> char {
    let mut chars = name.trim_start().chars();
    let Some(c) = chars.next() else { return '#' };
    if let Some(p) = syllable(None, c, chars.next()) {
        return p.chars().next().unwrap_or('…').to_ascii_uppercase();
    }
    match c {
        'ぁ'..='お' | 'ァ'..='オ' | 'ゔ' | 'ヴ' => 'あ',
        'か'..='ご' | 'カ'..='ゴ' | 'ゕ' | 'ゖ' | 'ヵ' | 'ヶ' => 'か',
        'さ'..='ぞ' | 'サ'..='ゾ' => 'さ',
        'た'..='ど' | 'タ'..='ド' => 'た',
        'な'..='の' | 'ナ'..='ノ' => 'な',
        'は'..='ぽ' | 'ハ'..='ポ' => 'は',
        'ま'..='も' | 'マ'..='モ' => 'ま',
        'ゃ'..='よ' | 'ャ'..='ヨ' => 'や',
        'ら'..='ろ' | 'ラ'..='ロ' => 'ら',
        'ゎ'..='ん' | 'ヮ'..='ン' | 'ヷ'..='ヺ' => 'わ',
        '가'..='힣' => crate::search::initial(c),
        'ㄱ'..='ㅎ' => c,
        'æ' | 'Æ' => 'A',
        'œ' | 'Œ' => 'O',
        c if c.is_alphabetic() && (c as u32) < 0x2E80 => fold(c).to_uppercase().next().unwrap_or(c),
        c if c.is_alphabetic() => '…',
        _ => '#',
    }
}

/// Grid order and list order must agree. Keep this separate from folder
/// identity: two names with the same pronunciation can be different folders.
pub fn order(name: &str) -> (u8, char, String) {
    let name = name.trim_start();
    let letter = heading(name);
    let group = match letter {
        '#' => 0,
        '…' => 2,
        _ => 1,
    };
    (group, letter, plain(romanized(name, false).as_deref().unwrap_or(name)))
}
fn key(name: &str) -> String {
    name.trim_start().to_lowercase()
}

/// `apps` are names and folders. A folder with a single app would only be in the way of it.
pub fn rows(apps: &[(&str, &str)], open: &BTreeSet<String>) -> Vec<Row> {
    let mut folders: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, (_, f)) in apps.iter().enumerate().filter(|a| !a.1 .1.is_empty()) {
        folders.entry(key(f)).or_default().push(i);
    }
    folders.retain(|_, v| v.len() > 1);
    let alone = (0..apps.len()).filter(|&i| !folders.contains_key(&key(apps[i].1))).map(|i| (apps[i].0, vec![i], false));
    let mut top: Vec<(&str, Vec<usize>, bool)> = alone.collect();
    top.extend(folders.into_values().map(|v| (apps[v[0]].1, v, true)));
    top.sort_by_cached_key(|(name, v, _)| (order(name), v[0]));
    let (mut out, mut last) = (vec![], None);
    for (name, mut v, folder) in top {
        let l = heading(name);
        if last != Some(l) {
            last = Some(l);
            out.push(Row::Letter(l));
        }
        if folder {
            let open = open.contains(name);
            out.push(Row::Folder { name: name.into(), count: v.len(), open });
            if !open {
                continue;
            }
            v.sort_by_cached_key(|&i| (order(apps[i].0), i));
        }
        out.extend(v.into_iter().map(|at| Row::App { at, inside: folder }));
    }
    out
}

/// The letters names begin with, each once and with the place of its first name.
pub fn letters<'a>(names: impl Iterator<Item = &'a str>) -> Vec<(char, usize)> {
    let mut out: Vec<(char, usize)> = vec![];
    for (i, n) in names.enumerate() {
        let l = heading(n);
        if !out.iter().any(|o| o.0 == l) {
            out.push((l, i));
        }
    }
    out
}

/// Which folder an app is in, from the shortcuts in the Start menu: their names, and their folders if they are in one.
/// A name that is found in more than one place belongs to none of them.
pub fn homes(shortcuts: Vec<(String, Option<String>)>) -> HashMap<String, String> {
    let mut out: HashMap<String, Option<String>> = HashMap::new();
    for (name, folder) in shortcuts {
        out.entry(name.to_lowercase()).and_modify(|f| *f = f.take().filter(|f| Some(f) == folder.as_ref())).or_insert(folder);
    }
    out.into_iter().filter_map(|(name, folder)| Some((name, folder?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_categories_use_local_names_and_fall_back_to_other() {
        use Category::*;
        for (name, expected) in [
            ("Adobe Photoshop 2026", Creativity),
            ("剪映专业版", Creativity),
            ("Visual Studio Code", Development),
            ("Epic Games Launcher", Entertainment),
            ("微信", Communication),
            ("Password Manager", Other),
            ("Edgewood", Other),
        ] {
            assert_eq!(category(name, "", "", ""), expected);
        }
        assert_eq!(category("Spiel", "", "", "steam:123"), Entertainment);
        assert_eq!(category("Rechner", "Calculator", "", ""), Tools);
        assert_eq!(category("Navigator", "", "MSEdge", ""), Browsers);
    }

    fn show(apps: &[(&str, &str)], open: &[&str]) -> Vec<String> {
        let open = open.iter().map(|s| s.to_string()).collect();
        let line = |r| match r {
            Row::Letter(c) => format!("[{c}]"),
            Row::Folder { name, count, open } => format!("{}{name} {count}", if open { "v " } else { "> " }),
            Row::App { at, inside } => format!("{}{}", if inside { "  " } else { "" }, apps[at].0),
        };
        rows(apps, &open).into_iter().map(line).collect()
    }

    #[test]
    fn letters_and_folders() {
        let apps = [("Word", ""), ("ÁNYK", ""), ("Android Studio", "Android Studio"), ("Debuggable Package Manager", "Visual Studio"), ("7-Zip", "7-Zip"), ("Blend", "Visual Studio")];
        let closed = ["[#]", "7-Zip", "[A]", "Android Studio", "ÁNYK", "[V]", "> Visual Studio 2", "[W]", "Word"];
        assert_eq!(show(&apps, &[]), closed);
        assert_eq!(show(&apps, &["Visual Studio"])[6..9], ["v Visual Studio 2", "  Blend", "  Debuggable Package Manager"]);
        assert!(show(&[], &[]).is_empty());
    }
    #[test]
    fn other_writing() {
        assert_eq!(show(&[("微信", ""), ("Яндекс", ""), ("Zoom", ""), ("메모장", "")], &[]), ["[W]", "微信", "[Z]", "Zoom", "[Я]", "Яндекс", "[ㅁ]", "메모장"]);
        assert_eq!(show(&[("Wiz", ""), ("微信", ""), ("网盘", ""), ("Zoom", ""), ("重庆", ""), ("长安", "")], &[]), ["[C]", "长安", "重庆", "[W]", "网盘", "微信", "Wiz", "[Z]", "Zoom"]);
        assert_eq!(letters(["Æther", "Ä", "œuvre", "カメラ", "ゲーム", "かばん", "메모장", "메일", "힣"].into_iter()), [('A', 0), ('O', 2), ('か', 3), ('ㅁ', 6), ('ㅎ', 8)]);
    }
    #[test]
    fn locale_headings_keep_non_latin_apps_in_stable_groups() {
        assert_eq!(heading("中文"), 'Z');
        assert_eq!(heading("かな"), 'か');
        assert_eq!(heading("한글"), 'ㅎ');
        assert_eq!(heading("Русский"), 'Р');
        assert_eq!(heading("Éclair"), 'E');
        assert_eq!(heading("中文"), heading("中国"));
    }
    #[test]
    fn accents_identify_folders_but_case_does_not() {
        let apps = [("One", "Cafe"), ("Two", "CAFE"), ("Alpha", "Café"), ("Beta", "CAFÉ")];
        assert_eq!(show(&apps, &["Café"]), ["[C]", "> Cafe 2", "v Café 2", "  Alpha", "  Beta"]);
        assert_eq!(show(&apps[..3], &[]), ["[A]", "Alpha", "[C]", "> Cafe 2"]);
    }
    #[test]
    fn homophones_keep_their_own_folder_and_contents() {
        let apps = [("微信", "工具"), ("阿里", "工具"), ("B", "公举"), ("A", "公举")];
        assert_eq!(show(&apps, &["工具"]), ["[G]", "v 工具 2", "  阿里", "  微信", "> 公举 2"]);
    }
    #[test]
    fn every_app_is_there_once() {
        let apps = [("a", "X"), ("b", "x"), ("c", "Y"), ("a", ""), ("", ""), ("a", "X")];
        let open = ["X".to_string()].into();
        let mut at: Vec<usize> = rows(&apps, &open).iter().filter_map(|r| if let Row::App { at, .. } = r { Some(*at) } else { None }).collect();
        at.sort();
        assert_eq!(at, [0, 1, 2, 3, 4, 5]);
    }
    #[test]
    fn a_letter_leads_to_its_first_app() {
        assert_eq!(letters(["7-Zip", "9x", "Ägypten", "Audio", "Édith", "Яндекс", "微信", "메모장"].into_iter()), [('#', 0), ('A', 2), ('E', 4), ('Я', 5), ('W', 6), ('ㅁ', 7)]);
    }
    #[test]
    fn homes_of_apps() {
        let s = |n: &str, f: Option<&str>| (n.to_string(), f.map(str::to_string));
        let h = homes(vec![s("Excel", None), s("Blend", Some("VS")), s("blend", Some("VS")), s("Help", Some("VS")), s("Help", Some("Git")), s("Help", Some("Git")), s("Excel", Some("Office"))]);
        assert_eq!(h, [("blend".to_string(), "VS".to_string())].into());
    }
}
