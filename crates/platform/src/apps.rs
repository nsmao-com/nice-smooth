//! Installed apps, their icons, and what is pinned to the Windows taskbar.
use crate::image::{self, Pixels};
use crate::util::{reg_bytes, reg_keys, reg_text, reg_u32, take};
use crate::Post;
use smooth_core::removal::{self, Entries, Entry, Remove};
use smooth_core::tasks::{Shortcut, EXPLORER};
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
};
use windows::Win32::Storage::Packaging::Appx::{GetStagedPackageOrigin, PackageOrigin, PackageOrigin_Inbox};
use windows::Win32::System::Com::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects, INFINITE};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    /// The name Windows knows it by, valid under `shell:AppsFolder`; a `steam:` link for games.
    pub id: String,
    pub name: String,
    /// Second search name for localized Windows apps, resolved off the UI thread.
    pub english: String,
    /// The program behind the shortcut, if there is one.
    pub target: String,
    /// That program starts other apps too, and only the arguments of the shortcut say which.
    pub shared: bool,
    /// Excluded from All apps, but still searchable and pinnable.
    pub uninstall_only: bool,
    /// The folder of a package or a game.
    pub place: String,
    /// The folder it is in, in the Start menu of Windows. Only found out when asked for.
    pub folder: String,
    pub remove: Remove,
}

// Inspect the command before own_targets clears shared Windows launchers.
// The label may be translated, or belong to a tool such as Revo Uninstaller.
fn uninstall_only(target: &str, args: &str) -> bool {
    let exe = target.rsplit(['\\', '/']).next().unwrap_or_default().to_ascii_lowercase();
    if matches!(exe.as_str(), "msiexec.exe" | "msiexec") {
        return args.split_ascii_whitespace().any(|arg| {
            let flag = arg.trim_matches('"').to_ascii_lowercase();
            matches!(flag.as_str(), "/x" | "-x" | "/uninstall" | "-uninstall") || flag.starts_with("/x{") || flag.starts_with("-x{")
        });
    }
    let Some(stem) = exe.strip_suffix(".exe") else { return false };
    matches!(stem, "uninstall" | "uninst" | "unins")
        || stem.ends_with("-uninst")
        || stem.ends_with("-uninstall")
        || stem.strip_prefix("unins").is_some_and(|n| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()))
}

fn prop(i: &IShellItem2, k: &PROPERTYKEY) -> String {
    unsafe { i.GetString(k).map(take).unwrap_or_default() }
}

/// Known to Windows by these names, but not to the bindings.
const fn package(pid: u32) -> PROPERTYKEY {
    PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid }
}
const PACKAGE_PLACE: PROPERTYKEY = package(15);
const PACKAGE_NAME: PROPERTYKEY = package(21);
/// The small picture of a package, as its manifest names it.
const PACKAGE_LOGO: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x86D40B4D_9069_443C_819A_2A54090DCCEC), pid: 2 };

/// Shortcuts that hand something to a common program, such as a prepared command prompt, must
/// not claim every window of that program. Where there are only such shortcuts, none of them can claim all
/// of its windows. The flag says whether the shortcut has arguments.
fn own_targets(v: Vec<(App, bool)>) -> Vec<App> {
    let windows = std::env::var("SystemRoot").unwrap_or_default().to_lowercase();
    let plain: std::collections::HashSet<String> = v.iter().filter(|a| !a.1).map(|a| a.0.target.to_lowercase()).collect();
    // A shortcut that is there twice is still one app.
    let mut names: std::collections::HashMap<String, std::collections::HashSet<String>> = Default::default();
    for (a, _) in v.iter().filter(|a| a.1) {
        names.entry(a.target.to_lowercase()).or_default().insert(a.name.to_lowercase());
    }
    v.into_iter()
        .map(|(mut a, args)| {
            let t = a.target.to_lowercase();
            if args && (t.starts_with(&windows) || plain.contains(&t)) {
                a.target.clear();
            }
            a.shared = args && !a.target.is_empty() && names[&t].len() > 1;
            a
        })
        .collect()
}

/// The shortcuts on the desktop, the user's own and those for everybody.
type DesktopLinks = Vec<(PathBuf, u64, u64)>;
fn shortcuts(dir: &Path) -> DesktopLinks {
    use std::os::windows::fs::MetadataExt;
    // DirEntry already carries these attributes on Windows. An icon or target
    // can change in place, with no rename and no change in the list of paths.
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let p = f.path();
            if !link_path(&p) {
                return None;
            }
            let m = f.metadata().ok()?;
            Some((p, m.last_write_time(), m.len()))
        })
        .collect();
    v.sort();
    v
}
fn desktops() -> impl Iterator<Item = PathBuf> {
    [&FOLDERID_Desktop, &FOLDERID_PublicDesktop].into_iter().filter_map(known_dir)
}
/// Many games put a shortcut there and none into the Start menu.
fn on_desktop(known: &[(App, bool)]) -> Vec<(App, bool)> {
    let names: std::collections::HashSet<_> = known.iter().map(|(a, _)| a.name.to_lowercase()).collect();
    let found = desktops().flat_map(|d| shortcuts(&d)).filter_map(|(path, _, _)| {
        // Resolve neither a shell item nor a URL file for a name that
        // new_ones would discard regardless of its target and arguments.
        let name = desktop_name(&path, &names)?;
        let id = path.to_string_lossy().into_owned();
        let app = App { name, ..Default::default() };
        if path.extension()?.eq_ignore_ascii_case("url") {
            return starts_a_game(&internet_shortcut(&path)?).then_some((App { id, ..app }, false));
        }
        let i = item(&id).ok()?.cast::<IShellItem2>().ok()?;
        let target = prop(&i, &PKEY_Link_TargetParsingPath);
        // Asking for a file on the network could wake a computer that sleeps.
        let program = target.to_lowercase().ends_with(".exe") && !target.starts_with("\\\\") && Path::new(&target).is_file();
        program.then(|| {
            let args = prop(&i, &PKEY_Link_Arguments);
            let uninstall_only = uninstall_only(&target, &args);
            (App { id, target, uninstall_only, ..app }, !args.is_empty())
        })
    });
    found.collect()
}

fn desktop_name(path: &Path, known: &std::collections::HashSet<String>) -> Option<String> {
    let name = path.file_stem()?.to_string_lossy();
    (name.is_empty() || !known.contains(&name.to_lowercase())).then(|| name.into_owned())
}
/// Launchers have addresses of their own, such as `com.epicgames.launcher://`. The games of Steam come from Steam.
fn starts_a_game(url: &str) -> bool {
    let link = url.lines().find_map(|l| l.trim().strip_prefix("URL=")).unwrap_or_default().to_lowercase();
    link.split_once("://").is_some_and(|(scheme, _)| !matches!(scheme, "" | "http" | "https" | "file" | "ftp" | "steam"))
}
/// Without those that go by the name of a known app, or only start the program of one.
fn new_ones(known: &[(App, bool)], found: Vec<(App, bool)>) -> Vec<(App, bool)> {
    let same = |a: &str, b: &str| !a.is_empty() && a.to_lowercase() == b.to_lowercase();
    let mut out: Vec<(App, bool)> = vec![];
    for (a, args) in found {
        if !known.iter().chain(&out).any(|(k, _)| same(&a.name, &k.name) || !args && same(&a.target, &k.target)) {
            out.push((a, args));
        }
    }
    out
}

struct StartLink {
    name: String,
    folder: Option<String>,
    path: PathBuf,
}

fn shortcut_label(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.trim().is_empty() && ext.eq_ignore_ascii_case("lnk") => stem,
        _ => name,
    }
}

fn link_name(parent: Option<&IShellItem>, path: &Path) -> Option<String> {
    let display = |i: IShellItem| unsafe { i.GetDisplayName(SIGDN_NORMALDISPLAY) }.map(take).ok();
    // Ask the folder directly instead of resolving every ancestor of each
    // shortcut. Keep the absolute path fallback for unusual shell namespaces.
    let relative = || {
        let name = HSTRING::from(path.file_name()?);
        let item = unsafe { SHCreateItemFromRelativeName(parent?, &name, None) }.ok()?;
        display(item)
    };
    relative().or_else(|| display(item(&path.to_string_lossy()).ok()?))
}

fn start_links(localized_only: bool) -> Vec<StartLink> {
    fn walk(at: &Path, folder: Option<&str>, depth: u32, skip: &[PathBuf], out: &mut Vec<StartLink>, localized_only: bool) {
        // Let the shell resolve localized names; never evaluate desktop.ini resources ourselves.
        let read_links = !localized_only || at.join("desktop.ini").is_file();
        let parent = std::cell::OnceCell::new();
        let shown = |p: &Path| link_name(parent.get_or_init(|| item(&at.to_string_lossy()).ok()).as_ref(), p);
        for f in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let p = f.path();
            if f.file_type().is_ok_and(|t| t.is_dir()) {
                if depth < 5 && !skip.contains(&p) {
                    // Windows shows one level: what is in a folder of a folder is in the first one.
                    let name = if localized_only { None } else { folder.map(str::to_string).or_else(|| shown(&p)) };
                    walk(&p, name.as_deref(), depth + 1, skip, out, localized_only);
                }
            } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("url") || read_links && ["lnk", "appref-ms"].iter().any(|x| e.eq_ignore_ascii_case(x))) {
                if let Some(mut name) = shown(&p) {
                    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                        name.truncate(shortcut_label(&name).len());
                    }
                    out.push(StartLink { name, folder: folder.map(str::to_string), path: p });
                }
            }
        }
    }
    // What starts with Windows is not in its list.
    let skip: Vec<PathBuf> = [&FOLDERID_Startup, &FOLDERID_CommonStartup].into_iter().filter_map(known_dir).collect();
    let mut out = vec![];
    for root in [&FOLDERID_CommonPrograms, &FOLDERID_Programs].into_iter().filter_map(known_dir) {
        walk(&root, None, 0, &skip, &mut out, localized_only);
    }
    out
}

// AppsFolder sometimes omits .url games. Keep the real link as the launch
// target so indexed searches, pins and the shortcut artwork agree.
fn add_game_links(apps: &mut Vec<App>, links: &[StartLink]) {
    let mut names: std::collections::HashSet<_> = apps.iter().map(|a| a.name.to_lowercase()).collect();
    for link in links {
        if !link.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("url")) || names.contains(&link.name.to_lowercase()) {
            continue;
        }
        let id = link.path.to_string_lossy();
        if !smooth_core::jumps::drive_path(&id) || !crate::stats::fixed_drive(id.chars().next().unwrap()) {
            continue;
        }
        let Some(text) = internet_shortcut(&link.path) else { continue };
        let Some(url) = internet_values(&text).find_map(|(key, value)| key.eq_ignore_ascii_case("URL").then_some(value)) else { continue };
        let Some((scheme, rest)) = url.split_once("://") else { continue };
        if rest.is_empty() || !matches!(scheme.to_ascii_lowercase().as_str(), "com.epicgames.launcher" | "goggalaxy" | "uplay" | "battlenet" | "origin" | "link2ea") {
            continue;
        }
        if !apps.iter().any(|a| a.id.eq_ignore_ascii_case(&id) || a.target == url) {
            names.insert(link.name.to_lowercase());
            apps.push(App { id: id.into_owned(), name: link.name.clone(), ..Default::default() });
        }
    }
}

pub fn start_catalogue(apps: &mut Vec<App>, folders: bool) {
    let links = start_links(!folders);
    add_game_links(apps, &links);
    apply_names(apps, folders, links);
}

pub fn start_names(apps: &mut [App], folders: bool) {
    apply_names(apps, folders, start_links(!folders));
}

fn apply_names(apps: &mut [App], folders: bool, links: Vec<StartLink>) {
    name_apps(apps, &links);
    if folders {
        let homes = smooth_core::applist::homes(links.into_iter().map(|l| (l.name, l.folder)).collect());
        for a in apps.iter_mut().filter(|a| !a.id.contains('!')) {
            a.folder = homes.get(&a.name.to_lowercase()).cloned().unwrap_or_default();
        }
    }
}

pub fn sort_into_folders(apps: &mut [App]) {
    start_names(apps, true);
}

fn name_apps(apps: &mut [App], links: &[StartLink]) {
    use smooth_core::search::english;
    let mut files = std::collections::HashMap::new();
    for link in links {
        let Some(file) = link.path.file_stem().and_then(|s| s.to_str()) else { continue };
        files
            .entry(link.name.to_lowercase())
            .and_modify(|old| {
                if *old != Some(file) {
                    *old = None;
                }
            })
            .or_insert(Some(file));
    }
    for a in apps {
        let file = (!a.id.contains('!')).then(|| files.get(&a.name.to_lowercase()).copied().flatten()).flatten();
        let name = english(&a.id).or_else(|| file.and_then(english)).or(file);
        a.english = name.filter(|n| !n.eq_ignore_ascii_case(&a.name)).unwrap_or_default().into();
    }
}

fn link_path(path: &Path) -> bool {
    path.is_absolute() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk") || e.eq_ignore_ascii_case("url"))
}

impl App {
    pub fn can_edit_shortcut(&self) -> bool {
        let path = Path::new(&self.id);
        if path.is_absolute() {
            return link_path(path);
        }
        !self.id.contains('!') && !self.id.starts_with(STEAM) && !self.target.is_empty()
    }

    /// Run on demand, off the input thread. AppsFolder gives us a virtual id,
    /// not the file to edit. Never open the executable or pick a duplicate by name.
    pub fn shortcut_file(&self) -> Option<PathBuf> {
        if !self.can_edit_shortcut() {
            return None;
        }
        let path = Path::new(&self.id);
        if link_path(path) {
            return path.is_file().then(|| path.to_owned());
        }
        let (target, args) = behind(&self.id);
        if target.is_empty() || !target.eq_ignore_ascii_case(&self.target) {
            return None;
        }
        matching_link(&self.name, &target, &args, start_links(false), behind)
    }
}

fn matching_link(name: &str, target: &str, args: &str, links: Vec<StartLink>, read: impl Fn(&str) -> (String, String)) -> Option<PathBuf> {
    let mut matches = links.into_iter().filter(|l| {
        if !link_path(&l.path) || !l.name.eq_ignore_ascii_case(name) {
            return false;
        }
        let (program, parameters) = read(&l.path.to_string_lossy());
        program.eq_ignore_ascii_case(target) && parameters == args
    });
    let one = matches.next()?;
    matches.next().is_none().then_some(one.path)
}

/// Everything in the Start menu's app list, and the programs on the desktop.
pub fn installed() -> Vec<App> {
    let read = || -> Result<Vec<(App, bool)>> {
        unsafe {
            let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let list: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            let mut out = vec![];
            loop {
                let mut one = [None];
                let mut n = 0;
                if list.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                    break;
                }
                let Some(i) = one[0].take() else { break };
                let Ok(id) = i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) else { continue };
                let Ok(name) = i.GetDisplayName(SIGDN_NORMALDISPLAY) else { continue };
                let i = i.cast::<IShellItem2>().ok();
                let get = |k| i.as_ref().map(|i| prop(i, k)).unwrap_or_default();
                let mut a = App { id: take(id), name: take(name), target: get(&PKEY_Link_TargetParsingPath), ..Default::default() };
                if a.id.contains('!') {
                    a.place = get(&PACKAGE_PLACE);
                    a.remove = removable(get(&PACKAGE_NAME));
                } else {
                    a.name.truncate(shortcut_label(&a.name).len());
                }
                let args = get(&PKEY_Link_Arguments);
                a.uninstall_only = !a.id.contains('!') && uninstall_only(&a.target, &args);
                out.push((a, !args.is_empty()));
            }
            Ok(out)
        }
    };
    let mut v = read().unwrap_or_default();
    v.extend(new_ones(&v, on_desktop(&v)));
    let mut v = own_targets(v);
    // Manuals and web links next to programs only get in the way.
    v.retain(|a| {
        let t = a.target.to_lowercase();
        !(t.starts_with("http") || a.id.starts_with("http") || [".url", ".chm", ".txt", ".pdf", ".html", ".htm", ".rtf"].iter().any(|e| t.ends_with(e)))
    });
    let entries = Entries::new(entries());
    let windows = std::env::var("SystemRoot").unwrap_or_default().to_lowercase() + "\\";
    for a in v.iter_mut().filter(|a| !a.id.contains('!')) {
        // What only starts a part of Windows can still have been installed.
        let own = a.target.get(1..3) == Some(":\\") && !a.target.to_lowercase().starts_with(&windows);
        a.remove = match (a.id.strip_prefix(STEAM), entries.find(&a.name, if own { &a.target } else { "" })) {
            (Some(n), _) => Remove::Steam(n.into()),
            (_, Some(e)) => Remove::Entry(e.clone()),
            _ if own => Remove::List,
            _ => Remove::No,
        };
    }
    with_explorer(v)
}
/// Windows can leave Explorer out of its list, and then a pin of it had neither a picture nor anything to start.
/// A list with nothing in it could not be read, and stays empty, as pins are only held against one that could.
fn with_explorer(mut v: Vec<App>) -> Vec<App> {
    if !v.is_empty() && !v.iter().any(|a| a.id.eq_ignore_ascii_case(EXPLORER)) {
        let target = crate::util::explorer();
        v.push(App { id: EXPLORER.into(), name: crate::wins::describe(&target), target, ..Default::default() });
    }
    v
}
fn removable(full: String) -> Remove {
    // Windows says no to these, although they come from the Store.
    let needed = ["Microsoft.SecHealthUI_", "Microsoft.DesktopAppInstaller_"].iter().any(|n| full.starts_with(n));
    let mut from = PackageOrigin::default();
    let known = !full.is_empty() && unsafe { GetStagedPackageOrigin(&HSTRING::from(&full), &mut from) }.is_ok();
    if known && !needed && from != PackageOrigin_Inbox {
        Remove::Package(full)
    } else {
        Remove::No
    }
}

const LISTS: [(HKEY, &str); 3] = [
    (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
];
/// What "Installed apps" in the settings of Windows lists, except packages.
fn entries() -> Vec<Entry> {
    let mut out = vec![];
    for (n, (root, list)) in LISTS.into_iter().enumerate() {
        for k in reg_keys(root, list) {
            let at = format!("{list}\\{k}");
            let text = |v| reg_text(root, &at, v).unwrap_or_default();
            let on = |v| reg_u32(root, &at, v) == Some(1);
            let name = text("DisplayName");
            if name.is_empty() || on("SystemComponent") || on("NoRemove") || !text("ParentKeyName").is_empty() {
                continue;
            }
            let mut command = removal::msi(&text("UninstallString"));
            if command.is_empty() && on("WindowsInstaller") {
                command = format!("MsiExec.exe /X{k}");
            }
            if !command.is_empty() {
                out.push(Entry { key: format!("{n}{k}"), name, place: text("InstallLocation"), icon: text("DisplayIcon"), command });
            }
        }
    }
    out
}
/// Whether an entry is still in the list.
pub fn listed(e: &Entry) -> bool {
    let list = e.key.get(..1).and_then(|n| LISTS.get(n.parse::<usize>().ok()?));
    list.is_some_and(|(root, list)| reg_text(*root, &format!("{list}\\{}", &e.key[1..]), "DisplayName").is_some())
}

/// Start whatever removes an app. `Ok(false)`: somebody has thought better of it.
/// A package is gone when this returns; everything else asks its own questions and takes its time.
pub fn uninstall(r: &Remove) -> std::result::Result<bool, String> {
    let (program, args) = match r {
        Remove::No | Remove::List => return Ok(false),
        Remove::Package(full) => {
            use windows::Management::Deployment::PackageManager;
            let gone = PackageManager::new().and_then(|m| m.RemovePackageAsync(&HSTRING::from(full))).and_then(|o| o.join());
            let error = gone.and_then(|d| Ok((d.ExtendedErrorCode()?, d.ErrorText()?))).map_err(|e| e.message())?;
            return if error.0.is_ok() { Ok(true) } else { Err(Error::from(error.0).message()) };
        }
        Remove::Steam(n) => (format!("steam://uninstall/{n}"), String::new()),
        Remove::Entry(e) => removal::split(&e.command, |p| Path::new(p).is_file()),
    };
    match crate::util::run_with_error(&program, &args, false) {
        Ok(()) => Ok(true),
        Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(false),
        Err(e) => Err(e.message()),
    }
}

const STEAM: &str = "steam://rungameid/";
fn steam_libs() -> Vec<PathBuf> {
    use smooth_core::feeds::vdf;
    let Some(root) = reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath") else { return vec![] };
    let mut libs = vec![PathBuf::from(&root)];
    if let Some(t) = crate::util::read(PathBuf::from(&root).join("steamapps/libraryfolders.vdf")) {
        libs.extend(vdf(&t, "path").into_iter().map(PathBuf::from));
    }
    let mut seen = std::collections::HashSet::new();
    libs.retain(|p| seen.insert(p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()));
    libs
}
/// Installed Steam games.
pub fn steam() -> Vec<App> {
    use smooth_core::feeds::vdf;
    let mut out: Vec<App> = vec![];
    let mut seen = std::collections::HashSet::new();
    for l in steam_libs() {
        for f in std::fs::read_dir(l.join("steamapps")).into_iter().flatten().flatten() {
            let n = f.file_name().to_string_lossy().into_owned();
            if !(n.starts_with("appmanifest_") && n.ends_with(".acf")) {
                continue;
            }
            let Some(t) = crate::util::read(f.path()) else { continue };
            if let (Some(id), Some(name)) = (vdf(&t, "appid").first(), vdf(&t, "name").first()) {
                if name.starts_with("Steamworks") || !seen.insert(id.to_string()) {
                    continue;
                }
                let place = vdf(&t, "installdir").first().map(|d| l.join("steamapps/common").join(d).to_string_lossy().replace('/', "\\")).unwrap_or_default();
                let remove = Remove::Steam(id.to_string());
                let id = format!("{STEAM}{id}");
                out.push(App { id, name: name.to_string(), place, remove, ..Default::default() });
            }
        }
    }
    out
}

fn item(id: &str) -> Result<IShellItem> {
    unsafe {
        let direct = id.contains(":\\") || id.starts_with("\\\\") || id.starts_with("::");
        let p = if direct { id.to_string() } else { format!("shell:AppsFolder\\{id}") };
        let listed = SHCreateItemFromParsingName(&HSTRING::from(p), None);
        listed.or_else(|e| if id == EXPLORER { SHCreateItemFromParsingName(&HSTRING::from(crate::util::explorer()), None) } else { Err(e) })
    }
}

/// Keep the AppsFolder identity (including Store apps and shortcuts with arguments).
/// Never substitute the executable of a shared launcher.
pub fn shortcut_drag(id: &str) -> Result<IDataObject> {
    unsafe { item(id)?.BindToHandler(None, &BHID_DataObject) }
}

/// The program behind a shortcut, and the arguments it is started with.
fn behind(id: &str) -> (String, String) {
    let Some(i) = item(id).ok().and_then(|i| i.cast::<IShellItem2>().ok()) else { return Default::default() };
    // Windows fills in `%windir%` and the like for a shortcut, but not for a program.
    let mut args = vec![0u16; 32_768];
    unsafe { ExpandEnvironmentStringsW(&HSTRING::from(prop(&i, &PKEY_Link_Arguments)), Some(&mut args)) };
    (prop(&i, &PKEY_Link_TargetParsingPath), crate::util::text(&args))
}

/// The best of the pictures in a folder that are meant to stand without a coloured plate, on a dark ground or a `light` one.
/// Their names tell them apart: `Logo.targetsize-48_altform-unplated.png`.
fn unplated<'a>(names: impl Iterator<Item = &'a str>, stem: &str, px: u32, light: bool) -> Option<&'a str> {
    let theme = if light { "theme-dark" } else { "theme-light" };
    let fits = names.filter_map(|n| {
        let low = n.to_lowercase();
        let marks: Vec<&str> = low.strip_prefix(&stem.to_lowercase())?.strip_prefix('.')?.strip_suffix(".png")?.split('_').collect();
        let other = marks.iter().any(|m| *m == theme || m.starts_with("contrast-") && *m != "contrast-standard");
        let number = |mark: &str| marks.iter().find_map(|m| m.strip_prefix(mark)?.parse::<u32>().ok());
        // Without a size of its own it is 44 pixels, times the scale.
        let size = number("targetsize-").unwrap_or_else(|| number("scale-").unwrap_or(100) * 44 / 100);
        // The smallest ones are too coarse to be better than a plate.
        // Light taskbars prefer the dedicated light variant, but packages often omit it.
        // In that case the regular unplated icon is still better than a coloured plate.
        let priority = if light && marks.contains(&"altform-lightunplated") {
            0
        } else if marks.contains(&"altform-unplated") {
            1
        } else {
            return None;
        };
        (!other && size >= 24).then_some((priority, size, n))
    });
    // The next bigger one, or else the biggest there is.
    fits.min_by_key(|(priority, size, _)| (*priority, if *size >= px { (0, *size) } else { (1, u32::MAX - size) })).map(|f| f.2)
}
/// The icon of a packaged app without the plate Windows puts behind it for the Start menu. Its own taskbar shows it like this.
fn bare(id: &str, px: i32, light: bool) -> Option<Pixels> {
    if !id.contains('!') || id.contains('\\') {
        return None;
    }
    let i: IShellItem2 = item(id).ok()?.cast().ok()?;
    let (logo, name) = (prop(&i, &PACKAGE_LOGO), prop(&i, &PACKAGE_NAME));
    if logo.is_empty() || name.is_empty() {
        return None;
    }
    // The manifest may name a place that only the index of the package knows.
    let mut buf = [0u16; 1024];
    let ask = format!("@{{{name}?ms-resource:///Files/{}}}", logo.replace('\\', "/"));
    let real = unsafe { SHLoadIndirectString(&HSTRING::from(ask), &mut buf, None) }.is_ok().then(|| PathBuf::from(crate::util::text(&buf)));
    // Pictures for a certain scale can be in a package of their own, and these in the main one.
    let main = Path::new(&prop(&i, &PACKAGE_PLACE)).join(&logo);
    real.into_iter().chain([main]).filter(|p| p.is_absolute()).find_map(|p| {
        let stem = p.file_name()?.to_str()?.split('.').next()?.to_string();
        let dir = p.parent()?;
        let names: Vec<String> = std::fs::read_dir(dir).ok()?.flatten().filter_map(|f| f.file_name().into_string().ok()).collect();
        let best = unplated(names.iter().map(String::as_str), &stem, px as u32, light)?;
        image::load(&dir.join(best).to_string_lossy(), px as u32).ok()
    })
}

fn internet_shortcut(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut bytes = vec![];
    std::fs::File::open(path).ok()?.take(65537).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 65536 {
        return None;
    }
    if let Some(wide) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let (units, tail) = wide.as_chunks::<2>();
        if !tail.is_empty() {
            return None;
        }
        return String::from_utf16(&units.iter().copied().map(u16::from_le_bytes).collect::<Vec<_>>()).ok();
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn internet_values(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut inside = false;
    text.trim_start_matches('\u{feff}').lines().map(str::trim).filter_map(move |line| {
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case("[InternetShortcut]");
            return None;
        }
        let (key, value) = line.split_once('=')?;
        inside.then_some((key.trim(), value.trim()))
    })
}

fn internet_icon(text: &str) -> Option<(&str, i32)> {
    let (mut file, mut index) = (None, 0);
    for (key, value) in internet_values(text) {
        if key.eq_ignore_ascii_case("IconFile") {
            file = Some(value.trim_matches('"'));
        } else if key.eq_ignore_ascii_case("IconIndex") {
            index = value.parse().ok()?;
        }
    }
    Some((file?, index))
}

// Game launchers often put the artwork on a shortcut rather than on the
// executable. A generic document from the shell counts as a successful load.
fn shortcut_icon(path: &str, px: i32) -> Option<Pixels> {
    let link = Path::new(path);
    if !link_path(link) || !smooth_core::jumps::drive_path(path) || !crate::stats::fixed_drive(path.chars().next()?) {
        return None;
    }
    if link.extension()?.eq_ignore_ascii_case("url") {
        let text = internet_shortcut(link)?;
        let (file, index) = internet_icon(&text)?;
        return jump_icon(&expand_run(file)?, index, px);
    }
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(path), STGM_READ).ok()?;
        let (mut file, mut index) = ([0u16; 4096], 0);
        if l.GetIconLocation(&mut file, &mut index).is_ok() && file[0] != 0 {
            if let Some(icon) = expand_run(&crate::util::text(&file)).and_then(|file| jump_icon(&file, index, px)) {
                return Some(icon);
            }
        }
        // Read the stored target without resolving or launching the shortcut.
        file.fill(0);
        l.GetPath(&mut file, std::ptr::null_mut(), 0).ok()?;
        jump_icon(&expand_run(&crate::util::text(&file))?, 0, px)
    }
}

/// The icon of an app id or of any file. `px` is the wanted size in pixels, `light` what it is to be seen on.
pub fn icon(id: &str, px: i32, light: bool) -> Option<Pixels> {
    if let Some(app) = id.strip_prefix(STEAM) {
        return steam_icon(app, px);
    }
    if let Some(p) = bare(id, px, light) {
        return Some(image::trim(p));
    }
    if let Some(p) = shortcut_icon(id, px) {
        return Some(p);
    }
    let program_icon = || known_program(id).and_then(|path| jump_icon(&path, 0, px));
    unsafe {
        let Ok(it) = item(id) else { return program_icon() };
        if !Path::new(id).is_absolute() {
            if let Some(p) = it.GetDisplayName(SIGDN_FILESYSPATH).ok().map(take).and_then(|file| shortcut_icon(&file, px)) {
                return Some(p);
            }
        }
        if let Some(p) = drawn(&it, px) {
            return Some(image::trim(p));
        }
        if let Some(icon) = program_icon() {
            return Some(icon);
        }
        let f: IShellItemImageFactory = it.cast().ok()?;
        let b = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_ICONONLY).ok()?;
        let p = image::from_hbitmap(b);
        let _ = DeleteObject(b.into());
        p.map(image::trim)
    }
}
/// Is there an icon in this program, or in what a shortcut names? Some only give one to their windows.
pub fn has_icon(path: &str) -> bool {
    let any = |p: PCWSTR| unsafe { ExtractIconExW(p, -1, None, None, 0) > 0 };
    if path.starts_with('{') && path.contains("}\\") && path.to_ascii_lowercase().ends_with(".exe") {
        return known_program(path)
            .is_some_and(|file| smooth_core::jumps::drive_path(&file) && file.chars().next().is_some_and(crate::stats::fixed_drive) && any(PCWSTR(HSTRING::from(file).as_ptr())));
    }
    if !path.to_lowercase().ends_with(".lnk") {
        return any(PCWSTR(HSTRING::from(path).as_ptr()));
    }
    let named = || unsafe {
        let x: IExtractIconW = item(path).ok()?.BindToHandler(None, &BHID_SFUIObject).ok()?;
        let (mut file, mut index, mut how) = ([0u16; 1024], 0, 0);
        x.GetIconLocation(GIL_FORSHELL, &mut file, &mut index, &mut how).ok()?;
        (how & GIL_NOTFILENAME == 0 && file[0] != 0 && any(PCWSTR(file.as_ptr()))).then_some(())
    };
    named().is_some() || any(PCWSTR(HSTRING::from(behind(path).0).as_ptr()))
}
/// The icon straight from the file it is in. The usual way leaves every icon it has touched in a
/// list of the shell's, at 256×256 and for as long as the process lives: 48 MB for all apps here.
fn drawn(it: &IShellItem, px: i32) -> Option<Pixels> {
    unsafe {
        let x: IExtractIconW = it.BindToHandler(None, &BHID_SFUIObject).ok()?;
        let (mut path, mut index, mut flags) = ([0u16; 1024], 0, 0);
        x.GetIconLocation(GIL_FORSHELL, &mut path, &mut index, &mut flags).ok()?;
        if flags & GIL_NOTFILENAME == 0 {
            return in_file(PCWSTR(path.as_ptr()), index, px);
        }
        let mut h = HICON::default();
        // Nothing comes back for a size the program does not have, and the usual way puts a frame around a small icon.
        for s in [px, 128, 64, 48, 32] {
            x.Extract(PCWSTR(path.as_ptr()), index as u32, Some(&mut h), None, s as u32).ok()?;
            if !h.is_invalid() {
                break;
            }
        }
        let p = image::from_hicon(h);
        let _ = DestroyIcon(h);
        p
    }
}
/// Resolve the shortcut's resource on the icon worker, never by launching
/// the target or asking the Shell to resolve a remote destination.
pub fn jump_icon(path: &str, index: i32, px: i32) -> Option<Pixels> {
    if !smooth_core::jumps::drive_path(path) || !crate::stats::fixed_drive(path.chars().next()?) {
        return None;
    }
    match Path::new(path).extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "exe" | "dll" | "ico" | "icl" => in_file(&HSTRING::from(path), index, px).map(image::trim),
        _ => None,
    }
}

fn in_file(path: impl Param<PCWSTR>, index: i32, px: i32) -> Option<Pixels> {
    unsafe {
        let mut h = HICON::default();
        SHDefExtractIconW(path, index, 0, Some(&mut h), None, px as u32).ok().ok()?;
        let p = image::from_hicon(h);
        let _ = DestroyIcon(h);
        p
    }
}
/// A small preview of a file: the picture itself, a page, a video frame, or else its icon.
pub fn preview(path: &str, px: i32) -> Option<Pixels> {
    if let Some(p) = shortcut_icon(path, px) {
        return Some(p);
    }
    unsafe {
        let f: IShellItemImageFactory = item(path).ok()?.cast().ok()?;
        let b = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_RESIZETOFIT).ok()?;
        let p = image::from_hbitmap(b);
        let _ = DeleteObject(b.into());
        p
    }
}
/// Open a file the way "Open with" does, in the program whose name has `part` in it. Newer versions of the Snipping
/// Tool take files in no other way.
fn open_with(path: &str, part: &str) -> bool {
    let (path, part) = (path.to_string(), part.to_string());
    // The handlers refuse to work on a thread that shares its objects with others.
    let own = std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let done = invoke(&path, &part).is_ok();
        if done {
            // Leaving at once would take the request along.
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        CoUninitialize();
        done
    });
    own.join().unwrap_or(false)
}
fn invoke(path: &str, part: &str) -> Result<()> {
    unsafe {
        let ext = path.rfind('.').map(|i| &path[i..]).unwrap_or_default();
        let all: IEnumAssocHandlers = SHAssocEnumHandlers(&HSTRING::from(ext), ASSOC_FILTER_NONE)?;
        loop {
            let (mut one, mut n) = ([None], 0);
            if all.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                return Err(E_FAIL.into());
            }
            let Some(h) = one[0].take() else { continue };
            if h.GetName().map(take).is_ok_and(|name| name.to_lowercase().contains(part)) {
                let data: IDataObject = item(path)?.BindToHandler(None, &BHID_DataObject)?;
                return h.Invoke(&data);
            }
        }
    }
}
/// Open a picture where it can be drawn on: in the Snipping Tool, or in whatever edits pictures here.
pub fn draw_on(path: &str) -> bool {
    unsafe {
        let snip = || -> Result<u32> {
            let m: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
            let one: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item(path)?)?;
            m.ActivateForFile(w!("Microsoft.ScreenSketch_8wekyb3d8bbwe!App"), &one, w!("open"))
        };
        // `ActivateForFile` comes second: with some versions it reports success and nothing opens.
        open_with(path, "screensketch") || snip().is_ok() || crate::util::edit(path)
    }
}
/// What a program that sends notifications calls itself; empty if nobody knows.
pub fn sender_name(id: &str) -> String {
    let key = format!(r"Software\Classes\AppUserModelId\{id}");
    let own = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| reg_text(root, &key, "DisplayName"));
    own.filter(|n| !n.is_empty() && !n.starts_with("ms-resource:") && !n.starts_with('@')).or_else(|| unsafe { item(id).ok()?.GetDisplayName(SIGDN_NORMALDISPLAY).ok().map(take) }).unwrap_or_default()
}
/// The picture a program registered for its notifications, when it is no app Windows knows.
pub fn sender_icon(id: &str) -> Option<Pixels> {
    let key = format!(r"Software\Classes\AppUserModelId\{id}");
    let path = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| reg_text(root, &key, "IconUri"))?;
    image::load(&path, 128).ok()
}
fn steam_icon(app: &str, px: i32) -> Option<Pixels> {
    // The picture in the library is a flat one, where the ground of the icon has become black.
    let own = LISTS.into_iter().find_map(|(root, list)| reg_text(root, &format!(r"{list}\Steam App {app}"), "DisplayIcon"));
    let own = own.filter(|f| Path::new(f).is_absolute() && f.to_lowercase().ends_with(".ico"));
    if let Some(p) = own.and_then(|f| in_file(&HSTRING::from(f), 0, px)) {
        return Some(image::trim(p));
    }
    let root = PathBuf::from(reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")?);
    let dir = root.join("appcache/librarycache").join(app);
    // Newer Steam keeps the square icon under a hashed name.
    let hashed = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()).find(|p| p.extension().is_some_and(|e| e == "jpg") && p.file_stem().is_some_and(|s| s.len() == 40));
    let old = root.join(format!("appcache/librarycache/{app}_icon.jpg"));
    let file = hashed.or(old.exists().then_some(old));
    match file {
        Some(f) => image::load(&f.to_string_lossy(), px as u32).ok(),
        None => icon(&root.join("steam.exe").to_string_lossy().replace('/', "\\"), px, false),
    }
}

/// Expand locally, never by handing the line to a command interpreter.
fn expand_run(value: &str) -> Option<String> {
    if !value.contains('%') {
        return Some(value.to_owned());
    }
    let input = HSTRING::from(value);
    let mut buf = vec![0u16; 32768];
    let n = unsafe { ExpandEnvironmentStringsW(&input, Some(&mut buf)) } as usize;
    if n == 0 || n > buf.len() {
        return None;
    }
    String::from_utf16(&buf[..n - 1]).ok()
}

fn run_parts(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if line.is_empty() || line.contains(['\0', '\r', '\n']) {
        return None;
    }
    // Keep URLs (including percent escapes) and shell: names intact.
    let uri = |s: &str| {
        s.split_once(':')
            .is_some_and(|(scheme, _)| scheme.len() > 1 && scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')))
    };
    let (target, args) = if let Some(quoted) = line.strip_prefix('"') {
        let (name, rest) = quoted.split_once('"')?;
        if name.trim().is_empty() || !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            return None;
        }
        (name, rest.trim_start())
    } else if uri(line) || line.starts_with(['\\', '/']) || line.as_bytes().get(1) == Some(&b':') || line.starts_with('%') {
        // Never guess where an unquoted path with spaces ends. In particular
        // C:\Program Files\... must not end up launching C:\Program.exe.
        (line, "")
    } else {
        line.split_once(char::is_whitespace).unwrap_or((line, ""))
    };
    let target = if uri(target) { target.to_owned() } else { expand_run(target)? };
    let args = args.trim_start();
    let args = if uri(args) { args.to_owned() } else { expand_run(args)? };
    (!target.trim().is_empty()).then_some((target, args))
}

pub fn run_entry(line: &str, admin: bool) -> bool {
    run_parts(line).is_some_and(|(target, args)| crate::util::run(&target, &args, admin))
}

pub fn launch(id: &str, admin: bool) -> bool {
    if smooth_core::tasks::launcher_link(id) {
        return crate::util::open(id);
    }
    let direct = id.contains(":\\");
    if admin && !direct {
        // Only a real program can be started as administrator.
        let (target, args) = behind(id);
        if !target.is_empty() {
            return crate::util::run(&target, &args, true);
        }
        return crate::util::run(&format!("shell:AppsFolder\\{id}"), "", true);
    }
    crate::util::run(&if direct { id.to_string() } else { format!("shell:AppsFolder\\{id}") }, "", admin) || id == EXPLORER && crate::util::run(&crate::util::explorer(), "", admin)
}

/// Whether files can be handed to it. A game of Steam is a link, and Explorer shows files but opens none itself.
pub fn opens_files(id: &str) -> bool {
    !smooth_core::tasks::launcher_link(id) && id != EXPLORER
}
/// Open files with an app. `exe` is what its windows belong to, for an app that Windows has no entry for.
pub fn open_files(id: &str, exe: &str, files: &[String]) -> bool {
    let args = |own: &str| smooth_core::tasks::arguments(own, files);
    // A program, or a shortcut, which adds its own arguments by itself.
    if id.contains(":\\") {
        return crate::util::run(id, &args(""), false);
    }
    if id.contains('!') {
        // It says yes to the usual way, but may open without the picture.
        if id.starts_with("Microsoft.ScreenSketch_") && files.iter().all(|f| open_with(f, "screensketch")) {
            return true;
        }
        return packaged(id, files, &args("")).is_ok();
    }
    let (target, own) = behind(id);
    if target.contains(":\\") {
        return crate::util::run(&target, &args(&own), false);
    }
    !exe.is_empty() && crate::util::run(exe, &args(""), false)
}
/// Apps from the Store get files from Windows, if they have said that they open such ones. The others may still
/// look at their arguments.
fn packaged(id: &str, files: &[String], args: &str) -> Result<()> {
    unsafe {
        let m: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
        let id = HSTRING::from(id);
        let open = || -> Result<u32> {
            let ids: Vec<_> = files.iter().map(|f| ILCreateFromPathW(&HSTRING::from(f))).filter(|p| !p.is_null()).collect();
            let all = SHCreateShellItemArrayFromIDLists(&ids.iter().map(|p| *p as *const _).collect::<Vec<_>>());
            ids.iter().for_each(|p| ILFree(Some(*p)));
            m.ActivateForFile(&id, &all?, w!("open"))
        };
        open().or_else(|_| m.ActivateApplication(&id, &HSTRING::from(args), AO_NONE)).map(|_| ())
    }
}

/// Programs and shortcuts, which somebody who drags them to the bar wants to have there.
pub fn starts_something(file: &str) -> bool {
    Path::new(file).extension().is_some_and(|e| ["exe", "lnk", "url", "appref-ms"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}
/// What is behind such a file. A program is its own shortcut.
pub fn shortcut(file: &str) -> Shortcut {
    let program = file.to_lowercase().ends_with(".exe").then(|| file.to_string());
    let read = || shortcut_of(&item(file).ok()?.cast().ok()?);
    program
        .map(|p| Shortcut { id: p.clone(), program: p, file: file.into(), ..Default::default() })
        .or_else(|| game_link(file))
        .or_else(read)
        .unwrap_or_else(|| Shortcut { file: file.into(), ..Default::default() })
}

const TASKBAND: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband";
/// What is pinned to the Windows taskbar, in its order.
pub fn taskbar_pins() -> Vec<Shortcut> {
    let blob = reg_bytes(HKEY_CURRENT_USER, TASKBAND, "Favorites").unwrap_or_default();
    let mut out: Vec<Shortcut> = vec![];
    let mut at = 0;
    // Records of: one byte, a length, an item id list. 0xFF ends them.
    while at + 5 <= blob.len() && blob[at] != 0xFF {
        let n = u32::from_le_bytes(blob[at + 1..at + 5].try_into().unwrap()) as usize;
        let Some(list) = blob.get(at + 5..at + 5 + n) else { break };
        if let Some(p) = pin(list) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
        at += 5 + n;
    }
    out
}
fn pin(list: &[u8]) -> Option<Shortcut> {
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    // Check the chain of lengths before letting the shell walk it.
    let mut at = 0;
    loop {
        let n = u16::from_le_bytes(list.get(at..at + 2)?.try_into().ok()?) as usize;
        if n == 0 {
            break;
        }
        if n < 2 {
            return None;
        }
        at += n;
    }
    shortcut_of(&unsafe { SHCreateItemFromIDList(list.as_ptr() as *const ITEMIDLIST) }.ok()?)
}
fn shortcut_of(i: &IShellItem2) -> Option<Shortcut> {
    let target = prop(i, &PKEY_Link_TargetParsingPath);
    let mut id = prop(i, &PKEY_AppUserModel_ID);
    if id.is_empty() {
        id = target.clone();
    }
    let file = unsafe { i.GetDisplayName(SIGDN_FILESYSPATH) }.map(take).unwrap_or_default();
    if id.is_empty() {
        id = file.clone();
    }
    let args = prop(i, &PKEY_Link_Arguments);
    let with_args = !args.trim().is_empty();
    let updated_app = Shortcut::updated_app(&target, &args);
    (!id.is_empty()).then_some(Shortcut { id, program: if with_args { String::new() } else { target }, file, with_args, updated_app })
}

/// What is pinned in the Start menu of Windows 11, through the command Windows itself has for writing that down.
/// Takes a second or two.
pub fn start_pins() -> Option<Vec<Shortcut>> {
    use smooth_core::start::{exported, Exported};
    let pins = exported(&start_layout()?)?;
    let found = pins.into_iter().filter_map(|p| match p {
        Exported::App(id) => item(&id).ok().map(|_| Shortcut { id, ..Default::default() }),
        Exported::Link(file) => {
            let mut b = vec![0u16; 32_768];
            unsafe { ExpandEnvironmentStringsW(&HSTRING::from(file), Some(&mut b)) };
            let file = crate::util::text(&b);
            game_link(&file).or_else(|| shortcut_of(&item(&file).ok()?.cast().ok()?))
        }
    });
    Some(found.collect())
}
/// A game is known by its link.
fn game_link(file: &str) -> Option<Shortcut> {
    let text = file.to_lowercase().ends_with(".url").then(|| internet_shortcut(Path::new(file)))??;
    Some(Shortcut { id: game(&text)?.into(), ..Default::default() })
}
fn game(shortcut: &str) -> Option<&str> {
    shortcut.lines().find_map(|l| l.strip_prefix("URL=")).map(str::trim).filter(|u| u.starts_with(STEAM))
}
fn start_layout() -> Option<String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let path = std::env::temp_dir().join(format!("smooth-{}-start.json", std::process::id()));
    let mut c = Command::new(crate::util::system(r"WindowsPowerShell\v1.0\powershell.exe"));
    // The path is not a part of the command, so nothing in it can be taken for one.
    c.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", "Export-StartLayout -Path $env:SMOOTH_LAYOUT"]).env("SMOOTH_LAYOUT", &path);
    let c = c.creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut p = c.spawn().ok()?;
    for _ in 0..200 {
        if !matches!(p.try_wait(), Ok(None)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    // It has long ended, or it never will.
    let _ = p.kill();
    let _ = p.wait();
    let json = crate::util::read(&path);
    let _ = std::fs::remove_file(path);
    json
}

/// Where Windows keeps a shortcut to each document that was opened.
fn recent_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Recent"))
}
fn recent_links(dir: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "lnk"))
}
/// Take a document off that list, as Windows does it: the shortcuts to it go, never the document.
pub fn forget_recent(path: &str) {
    if let Some(dir) = recent_dir() {
        forget(&dir, path);
    }
}
fn forget(dir: &Path, path: &str) {
    for f in recent_links(dir).filter(|f| link_target(&f.to_string_lossy()).is_some_and(|t| t.eq_ignore_ascii_case(path))) {
        let _ = std::fs::remove_file(f);
    }
}
/// Only a hint for matching the resulting window. The shell still opens the
/// document with its default verb; never run this program ourselves.
pub fn document_program(path: &str) -> Option<String> {
    let extension = Path::new(path).extension()?.to_str()?;
    let assoc = HSTRING::from(format!(".{extension}"));
    let mut buf = vec![0u16; 32768];
    let mut len = buf.len() as u32;
    unsafe {
        if AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, &assoc, PCWSTR::null(), Some(PWSTR(buf.as_mut_ptr())), &mut len) != S_OK {
            return None;
        }
    }
    let value = buf.get(..len as usize)?.strip_suffix(&[0])?;
    String::from_utf16(value).ok().filter(|s| !s.is_empty())
}

/// Recently used documents, newest first: name and full path.
pub fn recent(max: usize) -> Vec<(String, String)> {
    let Some(dir) = recent_dir() else { return vec![] };
    let mut v: Vec<_> = recent_links(&dir).filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f))).collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    let mut out: Vec<(String, String)> = vec![];
    for (_, p) in v.into_iter().take(max * 4) {
        if let Some(t) = link_target(&p.to_string_lossy()) {
            let path = Path::new(&t);
            // Do not wake a sleeping network share just to list it.
            if !t.starts_with("\\\\") && path.is_file() && !out.iter().any(|o| o.1 == t) {
                out.push((path.file_name().unwrap_or_default().to_string_lossy().into_owned(), t));
            }
        }
        if out.len() == max {
            break;
        }
    }
    out
}
fn link_target(lnk: &str) -> Option<String> {
    unsafe {
        let i: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(lnk), None).ok()?;
        Some(prop(&i, &PKEY_Link_TargetParsingPath)).filter(|t| !t.is_empty())
    }
}

/// Put a shortcut to a program in a folder.
pub fn write_link(at: &Path, exe: &str, args: &str, about: &str) -> Result<()> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(exe))?;
        l.SetArguments(&HSTRING::from(args))?;
        l.SetDescription(&HSTRING::from(about))?;
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_os_str()), true)
    }
}

enum Source {
    Dir(HANDLE),
    /// Files come and go there all day, so only the shortcuts among them are news.
    Desktop(HANDLE, PathBuf, DesktopLinks),
    Reg(HKEY, HANDLE),
}
impl Source {
    fn dir(path: &Path, subtree: bool) -> Option<Source> {
        Source::changes(path, subtree, subtree).map(Source::Dir)
    }
    fn desktop(path: PathBuf) -> Option<Source> {
        let h = Source::changes(&path, false, true)?;
        let there = shortcuts(&path);
        Some(Source::Desktop(h, path, there))
    }
    fn changes(path: &Path, subtree: bool, writes: bool) -> Option<HANDLE> {
        let mut flags = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
        if writes {
            flags |= FILE_NOTIFY_CHANGE_LAST_WRITE;
        }
        let h = unsafe { FindFirstChangeNotificationW(&HSTRING::from(path.as_os_str()), subtree, flags) }.ok()?;
        (!h.is_invalid()).then_some(h)
    }
    fn reg(root: HKEY, path: &str) -> Option<Source> {
        unsafe {
            let mut key = HKEY::default();
            RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_NOTIFY | KEY_READ, &mut key).ok().ok()?;
            let Ok(event) = CreateEventW(None, false, false, None) else {
                let _ = RegCloseKey(key);
                return None;
            };
            let s = Source::Reg(key, event);
            s.arm().then_some(s)
        }
    }
    fn handle(&self) -> HANDLE {
        match self {
            Source::Dir(h) | Source::Desktop(h, ..) | Source::Reg(_, h) => *h,
        }
    }
    /// Has something happened that matters?
    fn news(&mut self) -> bool {
        let Source::Desktop(_, path, was) = self else { return true };
        let now = shortcuts(path);
        std::mem::replace(was, now) != *was
    }
    fn arm(&self) -> bool {
        unsafe {
            match self {
                Source::Dir(h) | Source::Desktop(h, ..) => FindNextChangeNotification(*h).is_ok(),
                Source::Reg(key, event) => RegNotifyChangeKeyValue(*key, false, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, Some(*event), true).is_ok(),
            }
        }
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        unsafe {
            match self {
                Source::Dir(h) | Source::Desktop(h, ..) => {
                    let _ = FindCloseChangeNotification(*h);
                }
                Source::Reg(key, event) => {
                    // Cancel any pending notification on the key before closing its event handle.
                    let _ = RegCloseKey(*key);
                    let _ = CloseHandle(*event);
                }
            }
        }
    }
}

pub(crate) fn known_dir(id: &GUID) -> Option<PathBuf> {
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(take).filter(|p| !p.is_empty()).map(PathBuf::from) }
}

/// Start's folder shortcuts can point to redirected locations, including OneDrive.
pub fn start_folder(alias: &str) -> Option<PathBuf> {
    let id = match alias {
        "shell:Personal" => &FOLDERID_Documents,
        "shell:Downloads" => &FOLDERID_Downloads,
        "shell:My Pictures" => &FOLDERID_Pictures,
        _ => return None,
    };
    known_dir(id)
}

#[test]
fn start_folders_follow_windows_and_leave_other_shell_links_alone() {
    for (alias, id) in [("shell:Personal", FOLDERID_Documents), ("shell:Downloads", FOLDERID_Downloads), ("shell:My Pictures", FOLDERID_Pictures)] {
        assert_eq!(start_folder(alias), known_dir(&id));
    }
    assert_eq!(start_folder("shell:AppsFolder"), None);
    assert_eq!(start_folder("shell:Downloads\\other"), None);
}

/// Desktop toast IDs can start with a known-folder GUID before Start is indexed.
/// For identity comparisons only: never launch or probe a path supplied by a notification.
pub fn notification_path(id: &str) -> Option<std::borrow::Cow<'_, str>> {
    if !id.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("exe")) {
        return None;
    }
    if Path::new(id).is_absolute() {
        return Some(id.into());
    }
    known_program(id).map(Into::into)
}

/// Resolve only desktop executable IDs under known roots. Never treat an
/// arbitrary AppsFolder identity as a file name or follow a relative escape.
fn known_program(id: &str) -> Option<String> {
    let (root, rest) = id.strip_prefix('{')?.split_once("}\\")?;
    if !rest.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("exe")) || rest.split('\\').any(|part| part.trim_end_matches([' ', '.']).is_empty() || part.contains([':', '/', '\0'])) {
        return None;
    }
    static ROOTS: std::sync::OnceLock<Vec<(String, PathBuf)>> = std::sync::OnceLock::new();
    let roots = ROOTS.get_or_init(|| {
        [FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX64, FOLDERID_ProgramFilesX86, FOLDERID_LocalAppData, FOLDERID_System, FOLDERID_Windows]
            .iter()
            .filter_map(|id| Some((format!("{id:?}"), known_dir(id)?)))
            .collect()
    });
    let (_, path) = roots.iter().find(|(guid, _)| guid.eq_ignore_ascii_case(root))?;
    Some(path.join(rest).to_str()?.to_owned())
}

#[test]
fn notification_roots_are_limited_to_known_executable_locations() {
    let id = r"{905E63B6-C1BF-494E-B29C-65B732D3D21A}\Example\App.exe";
    let path = known_dir(&FOLDERID_ProgramFiles).unwrap().join(r"Example\App.exe");
    assert_eq!(notification_path(id).as_deref(), path.to_str());
    assert!(notification_path(&id.replace("Example", "..")).is_none());
    assert!(notification_path(&id.replace("905E", "905F")).is_none());
    assert!(notification_path("App.exe").is_none());
}
fn steam_dirs() -> Vec<PathBuf> {
    steam_libs().into_iter().map(|l| l.join("steamapps")).filter(|d| d.is_dir()).take(8).collect()
}

fn wait_loop(mut sources: Vec<Source>, stop: Option<HANDLE>, post: Post<()>) {
    while !sources.is_empty() {
        let mut handles: Vec<HANDLE> = sources.iter().map(Source::handle).collect();
        if let Some(s) = stop {
            handles.push(s);
        }
        let r = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
        let i = r.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        if i >= sources.len() {
            break;
        }
        let (goes_on, news) = (sources[i].arm(), sources[i].news());
        if !goes_on {
            sources.remove(i);
        }
        if news {
            post(());
        }
    }
}

/// Reports whenever apps are installed, removed or pinned to the taskbar; sleeps in between.
pub fn watch(post: Post<()>) {
    crate::util::thread("apps-watch", move || {
        let mut sources = vec![];
        for id in [&FOLDERID_StartMenu, &FOLDERID_CommonStartMenu] {
            if let Some(dir) = known_dir(id) {
                sources.extend(Source::dir(&dir, true));
            }
        }
        for dir in steam_dirs() {
            sources.extend(Source::dir(&dir, false));
        }
        sources.extend(desktops().filter_map(Source::desktop));
        const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
        for (root, path) in [(HKEY_CURRENT_USER, PACKAGES), (HKEY_CURRENT_USER, TASKBAND)].into_iter().chain(LISTS) {
            sources.extend(Source::reg(root, path));
        }
        wait_loop(sources, None, post);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn run_accepts_shell_targets_paths_and_arguments_without_interpreting_the_line() {
        for s in ["cmd", "notepad", "regedit", r"C:\Program Files\应用\tool.exe", r"\\server\shared folder\notes.txt", "shell:Common Start Menu", "https://example.org/a%20b?q=%TEMP%"] {
            assert_eq!(run_parts(s), Some((s.into(), String::new())));
        }
        for s in ["", " \"\" ", "\"unfinished", "a\0b", "foo\nbar", "\"name\"x"] {
            assert!(run_parts(s).is_none());
        }
        let temp = std::env::var("TEMP").unwrap();
        assert_eq!(run_parts("%TEMP%"), Some((temp.clone(), String::new())));
        assert_eq!(run_parts(r#"notepad "%TEMP%\a b.txt""#), Some(("notepad".into(), format!(r#""{temp}\a b.txt""#))));
        assert_eq!(run_parts(r#""C:\Program Files\app.exe"  a & b"#), Some((r"C:\Program Files\app.exe".into(), "a & b".into())));
    }
    #[test]
    fn relative_and_full_start_names_agree() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let root = std::env::temp_dir().join(format!("smooth-folders-{}", std::process::id()));
        let folder = root.join("工具 & Łódź");
        std::fs::create_dir_all(&folder).unwrap();
        let link = folder.join("工具 & Łódź.lnk");
        write_link(&link, &std::env::current_exe().unwrap().to_string_lossy(), "", "").unwrap();
        for path in [&folder, &link] {
            let parent = item(&path.parent().unwrap().to_string_lossy()).unwrap();
            let direct = link_name(None, path).unwrap();
            assert!(!direct.is_empty());
            assert_eq!(link_name(Some(&parent), path).unwrap(), direct);
        }
        std::fs::remove_file(link).unwrap();
        std::fs::remove_dir(folder).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn localized_names_are_unique_and_package_specific() {
        let app = |id: &str, name: &str| App { id: id.into(), name: name.into(), ..Default::default() };
        let link = |name: &str, file: &str| StartLink { name: name.into(), folder: None, path: PathBuf::from(file) };
        let mut apps =
            [app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "计算器"), app("cmd", "命令提示符"), app("other", "工具"), app("MicrosoftWindows.Client.CBS_cw5n1h2txyewy!Other", "命令提示符")];
        name_apps(&mut apps, &[link("命令提示符", "Command Prompt.lnk"), link("工具", "Tools.lnk"), link("工具", "Another.lnk")]);
        assert_eq!(apps.map(|a| a.english), ["Calculator", "Command Prompt", "", ""]);
    }
    #[test]
    fn shortcut_properties_require_one_matching_target_and_argument_list() {
        let link = |file: &str| StartLink { path: PathBuf::from(r"C:\Programs").join(file), folder: None, name: "Game".into() };
        let target = r"C:\Games\Launcher.exe";
        let read = |file: &str| (target.to_lowercase(), if file.ends_with("Other.lnk") { "two".into() } else { "one".into() });
        let find = |v| matching_link("Game", target, "one", v, read);
        assert_eq!(find(vec![link("Other.lnk"), link("Play.lnk")]), Some(link("Play.lnk").path));
        assert_eq!(find(vec![link("Play.lnk"), link("Copy.lnk")]), None);
        assert_eq!(find(vec![link("Other.lnk"), link("Play.exe")]), None);
        assert_eq!(matching_link("Game", "Other.exe", "one", vec![link("Play.lnk")], read), None);
        assert!(!App { id: "Package!Main".into(), target: target.into(), ..Default::default() }.can_edit_shortcut());
    }
    #[test]
    fn a_shortcut_with_arguments_does_not_own_the_program() {
        let a = |n: &str, t: &str| App { id: n.into(), name: n.into(), target: t.into(), ..Default::default() };
        let cmd = format!("{}\\system32\\cmd.exe", std::env::var("SystemRoot").unwrap());
        let v = own_targets(vec![(a("Build prompt", &cmd), true), (a("Mail", r"C:\B\brave.exe"), true), (a("Brave", r"C:\B\brave.exe"), false), (a("Discord", r"C:\D\Update.exe"), true)]);
        assert_eq!(v.iter().map(|a| a.target.is_empty()).collect::<Vec<_>>(), [true, true, false, false]);
        assert!(v.iter().all(|a| !a.shared));
    }
    #[test]
    fn apps_that_differ_only_in_their_arguments_share_a_program() {
        let a = |n: &str, t: &str| App { id: n.into(), name: n.into(), target: t.into(), ..Default::default() };
        let launcher = r"C:\O\Launcher.exe";
        let v = own_targets(vec![
            (a("Meta", launcher), true),
            (a("Guide", &launcher.to_uppercase()), true),
            (a("Discord", r"C:\D\Update.exe"), true),
            (a("Discord", r"C:\D\Update.exe"), true),
            (a("Notes", r"C:\N\notes.exe"), false),
            (a("Notes 2", r"C:\N\notes.exe"), false),
            (a("Package!App", ""), false),
        ]);
        assert_eq!(v.iter().map(|a| a.shared).collect::<Vec<_>>(), [true, true, false, false, false, false, false]);
        assert_eq!(v[0].target, launcher, "it can still be shown in its folder");
    }
    #[test]
    fn uninstall_shortcuts_are_identified_by_the_command_not_their_caption() {
        for exe in [r"C:\Tools\Unins000.EXE", "Uninstall.exe", "uninst.exe", "vcd-uninst.exe"] {
            assert!(uninstall_only(exe, ""));
        }
        for args in ["/quiet /X {ABC}", "/x{ABC}", "/UNINSTALL app.msi"] {
            assert!(uninstall_only(r"C:\Windows\System32\MsiExec.exe", args));
        }
        for exe in ["RevoUninstaller.exe", r"D:\Uninstall\manager.exe", "UninstallTool.exe", "uninsabc.exe", "app.exe"] {
            assert!(!uninstall_only(exe, "/x"));
        }
        assert!(!uninstall_only("msiexec.exe", "/i app.msi"));
    }
    #[test]
    fn duplicate_desktop_names_are_skipped_before_resolving_the_link() {
        let known = ["poczta".to_string(), "łódź".to_string()].into_iter().collect();
        let name = |file: &str| desktop_name(Path::new(file), &known);
        assert_eq!(name("Poczta.LNK"), None);
        assert_eq!(name("ŁÓDŹ.url"), None);
        assert_eq!(name("Poczta Pro.lnk").as_deref(), Some("Poczta Pro"));
        assert_eq!(name("Play.2.URL").as_deref(), Some("Play.2"));
    }
    #[test]
    fn the_desktop_adds_only_what_is_new() {
        let a = |n: &str, t: &str, args| (App { id: n.into(), name: n.into(), target: t.into(), ..Default::default() }, args);
        let known = [a("Launcher", r"D:\L\Launcher.exe", false), a("Mail", "", false)];
        let found = vec![
            a("Play the game", r"D:\G\Game.exe", false),
            a("Start it", r"d:\l\launcher.exe", false),
            a("mail", r"C:\M\m.exe", false),
            a("Another profile", r"D:\L\Launcher.exe", true),
            a("The game again", r"D:\G\Game.exe", false),
            a("A link", "", false),
        ];
        let names: Vec<_> = new_ones(&known, found).into_iter().map(|a| a.0.name).collect();
        assert_eq!(names, ["Play the game", "Another profile", "A link"]);
    }
    #[test]
    fn only_links_of_launchers_are_games() {
        assert!(starts_a_game("[InternetShortcut]\r\nIconIndex=0\r\nURL=com.epicgames.launcher://apps/x?action=launch\r\n"));
        for other in ["https://example.com", "HTTP://example.com", "file:///C:/a.exe", "steam://rungameid/1", "://x", r"C:\a.exe", ""] {
            assert!(!starts_a_game(&format!("[InternetShortcut]\nURL={other}")), "{other}");
        }
        assert!(!starts_a_game("BASEURL=game://x"));
    }
    #[test]
    fn other_files_on_the_desktop_are_no_news() {
        let dir = std::env::temp_dir().join(format!("smooth-desktop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Source::desktop(dir.clone()).unwrap();
        std::fs::write(dir.join("a.png"), "").unwrap();
        assert!(!s.news());
        std::fs::write(dir.join("Game.LNK"), "").unwrap();
        assert!(s.news() && !s.news());
        std::fs::write(dir.join("Game.LNK"), "different target").unwrap();
        assert!(s.news() && !s.news());
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn the_picture_without_a_plate() {
        let names = [
            "Logo.scale-200.png",
            "Logo.targetsize-48.png",
            "Logo.targetsize-16_altform-unplated.png",
            "Logo.targetsize-32_altform-unplated.png",
            "logo.targetsize-256_altform-unplated.png",
            "Logo.targetsize-64_altform-unplated_contrast-black.png",
            "Logo.targetsize-48_altform-lightunplated.png",
            "LogoBig.targetsize-64_altform-unplated.png",
        ];
        let best = |px, light| unplated(names.into_iter(), "Logo", px, light);
        assert_eq!(best(24, false), Some(names[3]));
        assert_eq!(best(64, false), Some(names[4]));
        assert_eq!(best(64, true), Some(names[6]));
        assert_eq!(unplated(names[..5].iter().copied(), "Logo", 64, true), Some(names[4]), "a regular icon is a useful fallback when the light variant is missing");
        assert_eq!(unplated(names[..4].iter().copied(), "Logo", 64, false), Some(names[3]));
        assert_eq!(unplated(names[..3].iter().copied(), "Logo", 64, false), None);
        let scaled = ["logo.scale-100_altform-unplated.png", "logo.scale-200_altform-unplated.png", "logo.scale-400_altform-unplated.png"];
        assert_eq!(unplated(scaled.into_iter(), "Logo", 64, false), Some(scaled[1]));
    }
    #[test]
    fn explorer_is_there_also_when_windows_does_not_list_it() {
        let v = with_explorer(with_explorer(vec![App::default()]));
        assert!(v.len() == 2 && v[1].id == EXPLORER && Path::new(&v[1].target).is_file());
        assert!(with_explorer(vec![]).is_empty());
        let listed = App { id: EXPLORER.to_lowercase(), ..Default::default() };
        assert_eq!(with_explorer(vec![listed.clone()]), [listed]);
    }
    #[test]
    fn programs_with_and_without_an_icon() {
        let system = r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe";
        assert_eq!(known_program(system).as_deref(), known_dir(&FOLDERID_System).unwrap().join("cmd.exe").to_str());
        assert!(has_icon(system));
        assert!(has_icon(&system.to_ascii_lowercase()));
        assert!(icon(system, 32, false).is_some());
        for path in [r"..\cmd.exe", r".. \cmd.exe", r"C:\cmd.exe", r"\server\cmd.exe", "cmd.lnk", "cmd.exe:cmd.exe"] {
            assert!(known_program(&system.replace("cmd.exe", path)).is_none());
        }
        assert!(has_icon(&format!("{}\\explorer.exe", std::env::var("SystemRoot").unwrap())));
        assert!(!has_icon(&std::env::current_exe().unwrap().to_string_lossy()), "tests are built without one");
    }
    #[test]
    fn only_the_final_shortcut_extension_is_hidden() {
        for (name, label) in [("音乐.v2.LnK", "音乐.v2"), ("a.lnk.lnk", "a.lnk"), ("foo.lnk.exe", "foo.lnk.exe"), (".lnk", ".lnk"), ("演示", "演示")] {
            assert_eq!(shortcut_label(name), label);
        }
    }
    #[test]
    fn a_shortcut_of_a_program_without_an_icon_has_none_either() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let windows = std::env::var("SystemRoot").unwrap();
        let dir = std::env::temp_dir().join(format!("smooth-link-icons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = std::env::current_exe().unwrap();
        let bare = dir.join("bare.lnk");
        write_link(&bare, &exe.to_string_lossy(), "", "").unwrap();
        let custom = dir.join("custom.lnk");
        write_link(&custom, &exe.to_string_lossy(), "", "").unwrap();
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            l.SetPath(&HSTRING::from(exe.as_os_str())).unwrap();
            l.SetIconLocation(&HSTRING::from(format!(r"{windows}\explorer.exe")), 0).unwrap();
            l.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(custom.as_os_str()), true).unwrap();
        }
        assert!(!has_icon(&bare.to_string_lossy()), "the program and its shortcut icon have none");
        assert!(has_icon(&custom.to_string_lossy()), "the shortcut names an icon of its own");
        let explorer = jump_icon(&format!(r"{windows}\explorer.exe"), 0, 64).unwrap();
        assert_eq!(shortcut_icon(&custom.to_string_lossy(), 64).as_ref(), Some(&explorer));
        let profile = dir.join("Work.LNK");
        write_link(&profile, &format!(r"{windows}\explorer.exe"), "/e", "").unwrap();
        assert_eq!(shortcut_icon(&profile.to_string_lossy(), 64).as_ref(), Some(&explorer));
        assert_eq!(preview(&profile.to_string_lossy(), 64).as_ref(), Some(&explorer));
        assert!(shortcut_icon(&bare.to_string_lossy(), 64).is_none());
        assert!(shortcut_icon(r"\\server\share\app.lnk", 64).is_none());
        let game = dir.join("Play.URL");
        let text = "\u{feff}[InternetShortcut]\r\nURL=com.epicgames.launcher://apps/x\r\nIconIndex=0\r\nIconFile=\"%SystemRoot%\\explorer.exe\"";
        std::fs::write(&game, text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()).unwrap();
        let web = dir.join("Guide.url");
        std::fs::write(&web, "[InternetShortcut]\nURL=https://example.org").unwrap();
        let links = [("Play", game.clone()), ("Guide", web)].map(|(name, path)| StartLink { name: name.into(), path, folder: Some("Games".into()) });
        let mut catalogue = Vec::new();
        add_game_links(&mut catalogue, &links);
        add_game_links(&mut catalogue, &links);
        assert_eq!(catalogue.len(), 1);
        assert_eq!(catalogue[0].id, game.to_string_lossy());
        assert!(!opens_files(&catalogue[0].id));
        apply_names(&mut catalogue, true, links.into());
        assert_eq!(catalogue[0].folder, "Games");
        let game = game.to_string_lossy();
        assert_eq!(icon(&game, 64, false).as_ref(), Some(&explorer));
        assert_eq!(preview(&game, 64).as_ref(), Some(&explorer));
        assert_eq!(internet_icon("[other]\nIconFile=a.ico"), None);
        assert_eq!(internet_icon("[InternetShortcut]\niconfile = C:\\A,B.ico\nIconIndex=-42\n[other]\nIconIndex=3"), Some((r"C:\A,B.ico", -42)));
        assert_eq!(internet_icon("[InternetShortcut]\nIconFile=a.ico\nICONINDEX=bad"), None);
        assert!(has_icon(&format!(r"{windows}\explorer.exe")));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_document_is_forgotten_but_not_deleted() {
        let dir = std::env::temp_dir().join(format!("smooth-recent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| {
            let p = dir.join(n);
            std::fs::write(&p, n).unwrap();
            p.to_string_lossy().into_owned()
        };
        let (plan, other, d) = (file("Plan.txt"), file("Plan.txt.bak"), dir.clone());
        let (done, wait) = std::sync::mpsc::channel();
        crate::util::thread("forget", move || {
            for (link, to) in [("Plan.lnk", &plan), ("Plan (2).lnk", &plan), ("Other.lnk", &other)] {
                write_link(&d.join(link), to, "", "").unwrap();
            }
            // As Windows writes it down: the temporary folder may have a short name here.
            let t = link_target(&d.join("Plan.lnk").to_string_lossy()).unwrap();
            forget(&d, &t.to_uppercase());
            done.send(()).unwrap();
        });
        let done = wait.recv_timeout(std::time::Duration::from_secs(20));
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).collect();
        left.sort();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(done, Ok(()));
        assert_eq!(left, ["Other.lnk", "Plan.txt", "Plan.txt.bak"]);
    }
    #[test]
    fn dir_watcher_hears_added_and_removed_shortcuts() {
        use std::sync::mpsc::channel;
        use std::time::Duration;
        use windows::Win32::System::Threading::SetEvent;
        let dir = std::env::temp_dir().join(format!("smooth-apps-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let stop = unsafe { CreateEventW(None, true, false, None) }.unwrap();
        let stop_raw = stop.0 as isize;
        let (tx, rx) = channel();
        let (ready_tx, ready_rx) = channel();
        let watch_dir = dir.clone();
        let handle = std::thread::spawn(move || {
            let src = Source::dir(&watch_dir, true).unwrap();
            let _ = ready_tx.send(());
            wait_loop(
                vec![src],
                Some(HANDLE(stop_raw as _)),
                std::sync::Arc::new(move |()| {
                    let _ = tx.send(());
                }),
            );
        });
        ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let file = dir.join("demo.lnk");
        std::fs::write(&file, b"x").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok(), "adding a shortcut notifies");
        while rx.try_recv().is_ok() {}
        std::fs::write(&file, b"new target").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok(), "editing a shortcut in place notifies");
        while rx.try_recv().is_ok() {}
        std::fs::remove_file(&file).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok(), "removing a shortcut notifies");
        unsafe {
            let _ = SetEvent(stop);
        }
        handle.join().unwrap();
        unsafe {
            let _ = CloseHandle(stop);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_shortcut_keeps_its_arguments() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let windows = std::env::var("SystemRoot").unwrap();
        let at = std::env::temp_dir().join(format!("smooth-arguments-{}.lnk", std::process::id()));
        write_link(&at, &format!(r"{windows}\System32\cmd.exe"), r#"/k dir "%SystemRoot%\Fonts""#, "").unwrap();
        let (target, args) = behind(&at.to_string_lossy());
        let app = App { id: at.to_string_lossy().into_owned(), ..Default::default() };
        assert_eq!(app.shortcut_file().as_ref(), Some(&at));
        let _ = std::fs::remove_file(&at);
        assert!(app.shortcut_file().is_none());
        assert_eq!(target.to_lowercase(), format!(r"{windows}\System32\cmd.exe").to_lowercase());
        assert_eq!(args, format!(r#"/k dir "{windows}\Fonts""#));
    }
}
