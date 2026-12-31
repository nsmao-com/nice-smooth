//! Finding files through an index that is there already. Nothing is indexed here.
mod everything;
pub use everything::{ordered as everything_ordered, search as everything};
use std::borrow::Cow;
use std::path::Path;

use windows::core::*;
use windows::Storage::Search::*;
use windows::Storage::*;
use windows::Win32::Foundation::WAIT_OBJECT_0;
use windows::Win32::Storage::FileSystem::{FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE};
use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};

/// Reports whenever something in a folder is written, renamed or deleted; sleeps in between.
pub fn watch(dir: &std::path::Path, post: crate::Post<()>) {
    let dir = HSTRING::from(dir.as_os_str());
    crate::util::thread("files-watch", move || unsafe {
        let Ok(h) = FindFirstChangeNotificationW(&dir, false, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE) else { return };
        while WaitForSingleObject(h, INFINITE) == WAIT_OBJECT_0 {
            // Asked for again first, so that nothing is missed in between.
            let more = FindNextChangeNotification(h).is_ok();
            post(());
            if !more {
                break;
            }
        }
        let _ = FindCloseChangeNotification(h);
    });
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub name: String,
    pub path: String,
    pub folder: bool,
}

/// Explorer's Copy as path includes double quotes. Do not pass a path, even
/// an incomplete or unsupported one, to a search provider.
#[derive(Debug, PartialEq)]
pub enum Address<'a> {
    Local(Cow<'a, Path>),
    Share(Cow<'a, str>),
    Incomplete,
}

// Keep variable-shaped paths out of web and index queries even while typing.
// Only resolve well-known directories, never arbitrary environment values.
fn short_path(text: &str) -> Option<String> {
    let (root, tail) = if let Some(tail) = text.strip_prefix('~') { ("USERPROFILE", tail) } else { text.strip_prefix('%')?.split_once('%')? };
    if !tail.is_empty() && !tail.starts_with(['\\', '/']) {
        return None;
    }
    let allowed = ["USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "SYSTEMROOT", "WINDIR", "PROGRAMDATA", "PROGRAMFILES", "PROGRAMFILES(X86)", "PUBLIC"];
    let name = allowed.iter().find(|s| root.eq_ignore_ascii_case(s))?;
    let path = std::env::var(name).ok()?;
    Path::new(&path).is_absolute().then(|| if tail.is_empty() { path } else { format!("{}{tail}", path.trim_end_matches(['\\', '/'])) })
}

pub fn address(query: &str) -> Option<Address<'_>> {
    let raw = query.trim();
    let text = raw.trim_matches('"');
    let short = text.starts_with('%') || text == "~" || text.starts_with("~/") || text.starts_with("~\\");
    let text = if short {
        let Some(path) = short_path(text) else { return Some(Address::Incomplete) };
        Cow::Owned(path)
    } else {
        Cow::Borrowed(text)
    };
    let share = [r"\\", "//", r"\/", r"/\"].iter().any(|prefix| text.starts_with(prefix));
    if !share && !Path::new(text.as_ref()).is_absolute() {
        if short {
            return Some(Address::Incomplete);
        }
        return None;
    }
    if raw.starts_with('"') != raw.ends_with('"') || text.contains(['"', '\0', '\n', '\r']) {
        return Some(Address::Incomplete);
    }
    if share {
        // Never ask the shell for a network icon or probe a host while typing.
        let mut parts = text[2..].split(['/', '\\']);
        let server = parts.next()?;
        return Some(if matches!(server, "" | "." | "?" | "..") || parts.next().is_none_or(str::is_empty) { Address::Incomplete } else { Address::Share(text) });
    }
    Some(Address::Local(match text {
        Cow::Owned(path) => Cow::Owned(path.into()),
        Cow::Borrowed(path) => Cow::Borrowed(Path::new(path)),
    }))
}

pub fn by_path(path: &std::path::Path) -> Option<Hit> {
    let metadata = path.metadata().ok()?;
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
    Some(Hit { name, path: path.to_string_lossy().into_owned(), folder: metadata.is_dir() })
}

/// Files and folders under the user's profile whose name contains every word of `query`.
pub fn search(query: &str, max: usize) -> Result<Vec<Hit>> {
    let Some((home, names)) = home().zip(names(query)) else { return Ok(vec![]) };
    find(&home, &names, max)
}
/// The same everywhere else, for those who let Windows index more than their own folders. A disk it does not index has
/// nothing to say, and says so at once.
pub fn elsewhere(query: &str, max: usize) -> Vec<Hit> {
    let Some((home, names)) = home().zip(names(query)) else { return vec![] };
    let filter = format!("{names} AND NOT System.ItemPathDisplay:~<\"{home}\\\"");
    let mut out = vec![];
    for disk in crate::stats::fixed() {
        if out.len() < max {
            out.extend(find(&format!("{disk}:\\"), &filter, max - out.len()).unwrap_or_default());
        }
    }
    out
}

/// What programs keep for themselves, and shortcuts to apps, which are found as apps.
const OF_NO_USE: [&str; 5] = [r"\appdata\", r"\start menu\", r"\node_modules\", r"\.git\", r"\__pycache__\"];
fn of_use(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    !path.is_empty() && !OF_NO_USE.iter().any(|p| path.contains(p))
}

fn home() -> Option<String> {
    std::env::var("USERPROFILE").ok().filter(|h| !h.is_empty())
}
/// What was typed, without the signs that mean something in a question.
fn words(query: &str) -> impl Iterator<Item = String> + '_ {
    query.split_whitespace().map(|w| w.replace(['"', '*', '(', ')', ':', '\0'], "")).filter(|w| !w.is_empty())
}
/// The question to the index: every word somewhere in the name.
fn names(query: &str) -> Option<String> {
    let names = words(query).map(|w| format!("System.FileName:~=\"{w}\"")).collect::<Vec<_>>().join(" AND ");
    (!names.is_empty()).then_some(names)
}
fn find(dir: &str, filter: &str, max: usize) -> Result<Vec<Hit>> {
    let o = QueryOptions::new()?;
    o.SetFolderDepth(FolderDepth::Deep)?;
    o.SetIndexerOption(IndexerOption::OnlyUseIndexer)?;
    o.SetUserSearchFilter(&HSTRING::from(filter))?;
    let sort = o.SortOrder()?;
    sort.Clear()?;
    sort.Append(&SortEntry { PropertyName: h!("System.DateModified").clone(), AscendingOrder: false })?;
    let dir = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir))?.join()?;
    // More than needed, as the folders of programs can fill the first ones.
    let items = dir.CreateItemQueryWithOptions(&o)?.GetItemsAsync(0, 4 * max as u32)?.join()?;
    Ok(items
        .into_iter()
        .filter_map(|i| Some(Hit { name: i.Name().ok()?.to_string(), path: i.Path().ok()?.to_string(), folder: i.IsOfType(StorageItemTypes::Folder).unwrap_or(false) }))
        .filter(|h| of_use(&h.path))
        .take(max)
        .collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn leaves_out_what_programs_keep_for_themselves() {
        for p in [r"D:\app\node_modules\.bin\tsc.cmd", r"C:\Users\me\AppData\Local\Temp\x.txt", r"C:\repo\.git\HEAD", r"C:\py\__pycache__\a.pyc", ""] {
            assert!(!super::of_use(p), "{p}");
        }
        assert!([r"C:\Users\me\Desktop\.gitignore", r"C:\Users\me\Documents\node_modules.txt"].iter().all(|p| super::of_use(p)));
    }
}
