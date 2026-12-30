//! What programs offer in the menu of their button on the taskbar: recent folders, sites, things to do.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Jump {
    pub label: String,
    pub exe: String,
    pub args: String,
    pub icon: Option<(String, i32)>,
}

/// A drive-qualified file name, never a URI, device path or network share.
pub fn drive_path(s: &str) -> bool {
    matches!(s.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic()) && !s[2..].contains([':', '"', '<', '>', '|', '?', '*']) && !s.chars().any(char::is_control)
}

/// Show only an unambiguous target. Never display an application's command
/// line: a task can include switches, URLs or account-specific arguments.
pub fn destination<'a>(exe: &'a str, args: &'a str) -> Option<&'a str> {
    let args = args.trim();
    let path = if args.is_empty() {
        exe
    } else if let Some(quoted) = args.strip_prefix('"') {
        quoted.strip_suffix('"')?
    } else if !args.contains(char::is_whitespace) {
        args
    } else {
        return None;
    };
    drive_path(path).then_some(path)
}

impl Jump {
    pub fn picture(&self) -> Option<String> {
        let (path, index) = self.icon.as_ref().filter(|(p, _)| drive_path(p)).map_or((self.exe.as_str(), 0), |(p, index)| (p.as_str(), *index));
        drive_path(path).then(|| format!("jump-icon:{index}:{path}"))
    }
}
/// Without a title these are the tasks of the program, which stay the same.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub jumps: Vec<Jump>,
}

/// Windows names the file of a program after the CRC-64 of its id in capitals.
pub fn file_name(id: &str) -> String {
    let mut c = u64::MAX;
    for b in id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes) {
        c ^= b as u64;
        for _ in 0..8 {
            c = if c & 1 == 1 { c >> 1 ^ 0x92C6_4265_D321_39A4 } else { c >> 1 };
        }
    }
    format!("{c:x}.customDestinations-ms")
}

/// What fits in a menu: the program's own order, no more than `most` in all, without `known`, which the menu has already.
pub fn fit(groups: &[Group], most: usize, known: &[&str]) -> Vec<Group> {
    let mut left = most;
    let mut out: Vec<Group> = groups
        .iter()
        .map(|g| {
            let fresh = g.jumps.iter().filter(|j| !j.label.is_empty() && !(g.title.is_empty() && known.iter().any(|k| k.to_lowercase() == j.label.to_lowercase())));
            let jumps: Vec<_> = fresh.take(left).cloned().collect();
            left -= jumps.len();
            Group { title: g.title.clone(), jumps }
        })
        .collect();
    out.retain(|g| !g.jumps.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jump_paths_are_files_not_command_lines() {
        let exe = r"C:\Program Files\Editor.exe";
        assert_eq!(destination(exe, ""), Some(exe));
        assert_eq!(destination(exe, r#""D:\目录\one two.txt""#), Some(r"D:\目录\one two.txt"));
        assert_eq!(destination(exe, r"D:\one.txt"), Some(r"D:\one.txt"));
        for args in [r"--profile work", r#""D:\one" "D:\two""#, r"D:\one --token secret", r"\\host\share", r"\\?\C:\one", "https://example.org/", r"C:\one:stream"] {
            assert_eq!(destination(exe, args), None);
        }
        let mut entry = Jump { exe: exe.into(), icon: Some((r"C:\app\icons.dll".into(), -17)), ..Default::default() };
        assert_eq!(entry.picture().as_deref(), Some(r"jump-icon:-17:C:\app\icons.dll"));
        entry.icon = Some((r"\\server\share\icon.ico".into(), 0));
        assert_eq!(entry.picture().as_deref(), Some(r"jump-icon:0:C:\Program Files\Editor.exe"));
    }
    #[test]
    fn files_are_named_like_windows_does() {
        assert_eq!(file_name("Microsoft.VisualStudioCode"), "1ced32d74a95c7bc.customDestinations-ms");
        assert_eq!(file_name("chrome"), "5d696d521de238c3.customDestinations-ms");
    }
    #[test]
    fn a_menu_takes_what_fits() {
        let g = |title: &str, labels: &[&str]| Group { title: title.into(), jumps: labels.iter().map(|l| Jump { label: l.to_string(), ..Default::default() }).collect() };
        let all = [g("", &["New Window", "Agents"]), g("Recent", &["a", "", "New window", "b", "c"]), g("More", &["d"])];
        assert_eq!(fit(&all, 4, &["New window"]), [g("", &["Agents"]), g("Recent", &["a", "New window", "b"])]);
        assert_eq!(fit(&all, 0, &[]), []);
    }
}
