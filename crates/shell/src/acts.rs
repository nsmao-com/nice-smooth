//! Doing what was asked for.
use crate::app::{App, Tick};
use crate::jobs;
use crate::overlay::{floats, grows_from, Slot};
use crate::state::*;
use crate::surface::{Poke, STEP};
use crate::views::topic;
use crate::win;
use smooth_core::config::{Edge, Island, Several, Tool, Tools};
use smooth_core::edit::TextBox;
use smooth_core::folders;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::start::{Folder, StartPins, Tile};
use smooth_core::stash::StashKind;
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::{feeds, quickadd, Rect};
use smooth_platform::{apps, audio, clipboard, desks, media, net, notify, power, stats, taskbar, tray, util, wallpaper, wins};
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT;

#[derive(PartialEq)]
enum Launch {
    App,
    Start(isize),
    Bar(isize),
    Admin,
}

#[derive(Debug, PartialEq, Eq)]
enum WindowClick {
    Bring(isize),
    Minimize(isize),
    MinimizeGroup,
    RestoreGroupOrBring(isize),
}

/// A modal question takes precedence even over cycling or hiding a group.
fn app_click(windows: &[isize], active: Option<isize>, several: Several, needs_answer: impl FnOnce(isize) -> bool, bring: impl FnOnce(isize) -> bool) -> WindowClick {
    let active = active.filter(|h| windows.contains(h));
    if let Some(h) = active.filter(|h| needs_answer(*h)) {
        return WindowClick::Bring(h);
    }
    let group = several == Several::Minimize;
    let target = match active {
        Some(h) if group => h,
        Some(_) => windows[windows.len() - 1],
        None => windows[0],
    };
    if bring(target) {
        WindowClick::Bring(target)
    } else if group && windows.len() > 1 {
        if active.is_some() {
            WindowClick::MinimizeGroup
        } else {
            WindowClick::RestoreGroupOrBring(target)
        }
    } else if active.is_some() && windows.len() == 1 {
        WindowClick::Minimize(target)
    } else {
        WindowClick::Bring(target)
    }
}

#[test]
fn a_pending_question_never_hides_or_moves_the_active_owner() {
    for mode in [Several::Next, Several::Minimize, Several::Apart, Several::Show] {
        for list in [&[8][..], &[7, 8, 9]] {
            assert_eq!(app_click(list, Some(8), mode, |h| h == 8, |_| panic!()), WindowClick::Bring(8));
        }
    }
    assert_eq!(app_click(&[7], Some(8), Several::Next, |_| panic!(), |_| false), WindowClick::Bring(7));
}

#[test]
fn clicked_screen_brings_an_active_window_instead_of_minimising_it() {
    fn window_click(windows: &[isize], active: Option<isize>, several: Several, bring: impl FnOnce(isize) -> bool) -> WindowClick {
        app_click(windows, active, several, |_| false, bring)
    }
    for mode in [Several::Next, Several::Minimize, Several::Apart, Several::Show] {
        assert_eq!(window_click(&[7], Some(7), mode, |_| true), WindowClick::Bring(7));
        assert_eq!(window_click(&[7], Some(7), mode, |_| false), WindowClick::Minimize(7));
        assert_eq!(window_click(&[7], None, mode, |_| false), WindowClick::Bring(7));
    }
    assert_eq!(window_click(&[7, 8, 9], Some(2), Several::Next, |_| false), WindowClick::Bring(7));
    assert_eq!(window_click(&[7, 8, 9], Some(7), Several::Next, |h| h == 9), WindowClick::Bring(9));
    assert_eq!(window_click(&[7, 8, 9], Some(7), Several::Next, |_| false), WindowClick::Bring(9));
    assert_eq!(window_click(&[7, 8, 9], Some(8), Several::Minimize, |h| h == 8), WindowClick::Bring(8));
    assert_eq!(window_click(&[7, 8, 9], Some(8), Several::Minimize, |_| false), WindowClick::MinimizeGroup);
    assert_eq!(window_click(&[7, 8, 9], Some(2), Several::Minimize, |_| false), WindowClick::RestoreGroupOrBring(7));
    assert_eq!(window_click(&[7, 8, 9], None, Several::Minimize, |_| true), WindowClick::Bring(7));
}

fn desk_target(now: isize, by: isize, count: isize, wrap: bool) -> isize {
    if count <= 1 {
        return now;
    }
    if wrap {
        (now + by).rem_euclid(count)
    } else {
        (now + by).clamp(0, count - 1)
    }
}

#[test]
fn wrapping_desktops_is_optional_and_preserves_direct_jumps() {
    assert_eq!(desk_target(0, -1, 3, false), 0);
    assert_eq!(desk_target(0, -1, 3, true), 2);
    assert_eq!(desk_target(2, 1, 3, true), 0);
    assert_eq!(desk_target(2, 1, 3, false), 2);
    assert_eq!(desk_target(0, 1, 1, true), 0);
    assert_eq!(desk_target(4, -3, 6, true), 1);
}

pub(crate) fn wechat(target: &str) -> bool {
    let path = std::path::Path::new(target);
    path.is_absolute() && path.file_name().and_then(|n| n.to_str()).is_some_and(|name| name.eq_ignore_ascii_case("Weixin.exe") || name.eq_ignore_ascii_case("WeChat.exe"))
}

pub(crate) fn chat_target<'a>(st: &'a State, id: &'a str) -> Option<&'a str> {
    let target = match st.app(id) {
        Some(app) if app.shared || app.uninstall_only => return None,
        Some(app) if !app.target.is_empty() => &app.target,
        _ => id,
    };
    (wechat(target) && st.profile(id).is_none()).then_some(target)
}

/// A normal click on WeChat should reopen its background instance, not start a new login.
/// Never guess an account from the icon's title or from a matching file name alone.
fn chat_icon(target: &str, icons: impl Iterator<Item = (usize, String)>) -> Option<usize> {
    if !wechat(target) {
        return None;
    }
    let mut matches = icons.filter(|(_, exe)| exe.eq_ignore_ascii_case(target));
    let (index, _) = matches.next()?;
    matches.next().is_none().then_some(index)
}

fn has_visible_chat_window(mut windows: impl Iterator<Item = (bool, bool)>) -> bool {
    windows.any(|(snapshot_minimized, live_minimized)| !snapshot_minimized && !live_minimized)
}

#[test]
fn chat_uses_only_a_unique_tray_owner_from_the_same_install() {
    let target = r"C:\Tencent\Weixin.exe";
    let icons = || [(0, r"D:\Tencent\Weixin.exe".into()), (3, r"C:\TENCENT\weixin.exe".into())].into_iter();
    assert_eq!(chat_icon(target, icons()), Some(3));
    assert_eq!(chat_icon(target, icons().take(1)), None);
    assert_eq!(chat_icon(target, icons().chain([(5, target.into())])), None);
    for (path, expected) in [(r"C:\Apps\WeChat.exe", Some(2)), ("WeChat.exe", None), (r"C:\Apps\WeChatAppEx.exe", None), (r"C:\Apps\other.exe", None)] {
        assert_eq!(chat_icon(path, [(2, path.into())].into_iter()), expected);
    }
}

#[test]
fn a_hidden_chat_window_does_not_block_its_tray_restore() {
    assert!(!has_visible_chat_window([(true, true), (true, false)].into_iter()));
    assert!(!has_visible_chat_window([(true, false)].into_iter()));
    assert!(has_visible_chat_window([(false, false), (true, true)].into_iter()));
    assert!(!has_visible_chat_window(std::iter::empty()));
}

/// Where an action was started.
#[derive(Clone, Copy)]
pub struct At {
    pub monitor: isize,
    pub slot: Slot,
    pub from: Rect,
    pub x: f32,
    pub y: f32,
}

/// Only the callback point moves. Shell_NotifyIconGetRect still reports the actual icon.
fn tray_anchor(point: (f32, f32), bar: Option<Edge>, height: f32, strip: f32) -> (f32, f32) {
    match bar {
        Some(Edge::Top) => (point.0, point.1.max(strip)),
        Some(Edge::Bottom) => (point.0, point.1.min(height - strip)),
        None => point,
    }
}

#[test]
fn tray_menu_avoids_the_local_strip_without_moving_panel_clicks() {
    assert_eq!(tray_anchor((55., 12.), Some(Edge::Top), 900., 58.), (55., 58.));
    assert_eq!(tray_anchor((55., 880.), Some(Edge::Bottom), 900., 58.), (55., 842.));
    assert_eq!(tray_anchor((55., 20.), None, 900., 58.), (55., 20.));
}

fn launch_tool(tools: &Tools, target: &str) -> Option<(Tool, String)> {
    if target.starts_with("shell:") {
        tools.chosen(Tool::Files)?;
        let folder = apps::start_folder(target)?;
        return Tool::of(folder.to_str()?, true);
    }
    Tool::of(target, std::path::Path::new(target).is_dir())
}

#[test]
fn custom_file_manager_gets_the_real_start_path() {
    let mut tools = Tools::default();
    for alias in ["shell:Downloads", "shell:Personal", "shell:My Pictures"] {
        tools.file_manager.clear();
        assert_eq!(launch_tool(&tools, alias), None);
        tools.file_manager = "Files.exe".into();
        let expected = apps::start_folder(alias).and_then(|p| Tool::of(p.to_str()?, true));
        assert_eq!(launch_tool(&tools, alias), expected);
    }
    assert_eq!(launch_tool(&tools, "shell:AppsFolder"), None);
    assert_eq!(launch_tool(&tools, "ms-settings:display"), Some((Tool::Settings, "ms-settings:display".into())));
}

/// Open an address, a file or a program, or what stands in for it. Takes a while, so call it on its own thread.
pub fn launch(tools: &Tools, target: &str) {
    open_target(tools, target);
}
fn open_target(tools: &Tools, target: &str) -> bool {
    if let Some((t, words)) = launch_tool(tools, target) {
        // One that is gone leaves the work to Windows again.
        if let Some(p) = tools.chosen(t).filter(|p| std::path::Path::new(p).is_file()) {
            return util::run(p, &words, false);
        }
    }
    util::open(target)
}

/// A card can open one destination, never an argument string. Recheck at
/// click time in case the settings file changed or a program was removed.
fn limit_target(target: &str, local_file: impl FnOnce(char, &str) -> bool) -> bool {
    if target.contains(['"', '<', '>']) || target.contains(char::is_control) {
        return false;
    }
    if target.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://")) {
        let authority = target[8..].split(['/', '?', '#']).next().unwrap_or_default();
        return !target.contains(['\\', ' ']) && !authority.contains('@') && smooth_core::search::as_url(target).is_some();
    }
    let [drive, b':', b'\\', ..] = target.as_bytes() else { return false };
    drive.is_ascii_alphabetic() && !target[3..].contains([':', '/', '*', '?', '|']) && target.to_ascii_lowercase().ends_with(".exe") && local_file(char::from(drive.to_ascii_uppercase()), target)
}

fn can_open_limit(target: &str) -> bool {
    limit_target(target, |drive, path| stats::fixed_drive(drive) && std::path::Path::new(path).is_file())
}

#[test]
fn limit_cards_accept_only_https_or_one_existing_local_program() {
    let valid = |s| limit_target(s, |drive, p| drive == 'C' && p == r"C:\Program Files\Client.exe");
    assert!(valid("https://example.org/billing?view=week") && valid(r"C:\Program Files\Client.exe"));
    for s in [
        "http://example.org",
        "https:///missing",
        "https://name:pass@example.org",
        "https://example.org/ --arg",
        "https://example.org/\"x",
        "file:///c:/app.exe",
        "ms-settings:display",
        r"\\host\share\p.exe",
        r"\\?\C:\tool.exe",
        r"C:\tool.exe:stream.exe",
        r"C:\run.bat",
        r"C:\tool.exe --arg",
        "app.exe",
        "",
    ] {
        assert!(!limit_target(s, |_, _| true), "{s}");
    }
    assert!(!valid(r"C:\missing.exe"));
}

/// Whether an entry of a menu is done at once, without a window or a panel that would want the keyboard.
fn brings_nothing(a: &Act) -> bool {
    matches!(
        a,
        Act::None
            | Act::Pin(_)
            | Act::Unpin(_)
            | Act::MovePin(..)
            | Act::BarOut(_)
            | Act::BarUngroup(_)
            | Act::BarGroup(_, Tile::Folder(_))
            | Act::StartPin(..)
            | Act::ResetIcon(_)
            | Act::ResetName(_)
            | Act::HideApp(_)
            | Act::CloseApp(_)
            | Act::EndTask(..)
            | Act::EndProcess(..)
            | Act::EndProgram(_)
            | Act::Set(_)
            | Act::Timer(_)
            | Act::ClearTimers
            | Act::Only(_)
            | Act::RestartExplorer
            | Act::Keyboard(_)
    )
}

impl App {
    /// Switch something of the network on or off. Answers from before that do not count.
    fn switch(&mut self, c: net::Cmd) {
        self.switched += 1;
        let _ = self.to.net.send(c);
    }
    pub fn run_dialog(&mut self) {
        if self.st.cfg.general.run_key && !self.game && !self.run.trial {
            return self.key(smooth_platform::keys::Key::Run);
        }
        self.close(false);
        util::thread("run", || {
            taskbar::run_dialog();
        });
    }
    pub fn recall_run(&mut self, older: bool) {
        self.browse_runs(|history, draft| history.recall(draft, older));
    }
    fn browse_runs(&mut self, change: impl FnOnce(&mut RunHistory, &str) -> Option<String>) {
        if self.panel() != Some(&What::Run) || self.composing() || !self.st.run_history.visible(self.st.monitor, &self.st) {
            return;
        }
        let draft = self.st.draft(Field::Run).to_owned();
        if let Some(line) = change(&mut self.st.run_history, &draft) {
            self.st.drafts.insert(Field::Run, TextBox::new(&line));
            self.show_focus(None);
            self.set_field(Some(Field::Run));
            self.dirty |= topic::EDIT;
        }
    }
    pub fn show_desktop(&mut self) {
        self.close(false);
        if !self.desktop.toggle() {
            self.say(tr("Show desktop"), tr("That did not work"));
        }
    }
    /// Does something with the virtual desktops, or says that Windows did not take it.
    fn at_desks(&mut self, done: impl FnOnce() -> bool) {
        self.close(false);
        if !self.run.hands_off && !done() {
            self.say(tr("Virtual desktops"), tr("That did not work"));
        }
    }
    /// Wheel and corner gestures can optionally wrap at the first and last desktop.
    pub fn next_desk(&mut self, by: isize) {
        let now = self.st.desks.shown as isize;
        let to = desk_target(now, by, self.st.desks.all.len() as isize, self.st.cfg.bar.wrap_desks);
        if to != now {
            self.at_desks(|| desks::go(to - now));
        }
    }
    pub fn act(&mut self, a: Act, at: At) {
        if matches!(at.slot, Slot::Bar(_) | Slot::Note) && !matches!(a, Act::EndPreview) {
            self.park_settings();
        }
        if at.slot == Slot::Flyout && self.shown.flyout.is_none() {
            return;
        }
        if at.slot == Slot::Menu && self.shown.flyout.is_some() && crate::views::menu::is_power_row(&a) {
            self.cancel(Tick::PowerMenu);
            return;
        }
        // A menu is gone once something was chosen from it.
        let jump_app = match (&a, self.shown.menu.as_ref().map(|p| &p.what)) {
            (Act::Jump(..), Some(What::Menu(Menu::App(id)))) => Some(id.clone()),
            _ => None,
        };
        let chosen = matches!(at.slot, Slot::Menu | Slot::Flyout) && !matches!(a, Act::RefreshFonts | Act::Field(Field::Font));
        if chosen {
            self.close_menu();
        }
        let done = chosen && brings_nothing(&a);
        match a {
            Act::None | Act::TrayHideTarget | Act::Slide(_) => {}
            Act::Open(What::Menu(m)) => {
                let mut x = at.x;
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if let Slot::Bar(i) = at.slot {
                    if self.shown.panel.as_ref().is_some_and(|p| p.monitor != at.monitor || grows_from(&self.st, &p.what, p.monitor) != Some(i)) {
                        let was = self.screen(at.monitor).and_then(|s| s.island(i));
                        // The keyboard goes back to the same window, only later.
                        let before = self.before;
                        self.close(false);
                        self.before = before;
                        if let Some((was, is)) = was.zip(self.screen(at.monitor).and_then(|s| s.resting_island(&self.st, i))) {
                            x = crate::layout::follow_island(x, was, is);
                        }
                    }
                }
                self.open_menu(What::Menu(m), at.monitor, x, at.y)
            }
            // It must not take the keyboard from whatever the screenshot is for.
            Act::Open(What::Shot) => self.open_soft(What::Shot, at.monitor, at.from),
            Act::Open(What::Quick(Quick::Bluetooth)) => {
                self.st.toast.take_if(|t| t.to == To::DeviceBattery);
                self.dirty |= topic::NOTES;
                self.open(What::Quick(Quick::Bluetooth), Some(at.monitor), None);
            }
            Act::SettingsPage(page) => {
                self.st.drafts.remove(&Field::Find);
                self.open(What::Settings(page), Some(at.monitor), None);
                self.st.settings_group = self.st.last_group(page);
            }
            Act::OpenSettingsGroup(page, group) => {
                self.st.drafts.remove(&Field::Find);
                self.st.only = None;
                self.open(What::Settings(page), Some(at.monitor), None);
                self.st.choose_group(page, group);
            }
            Act::Configure(i) => {
                // A screen override can hide a component, but cannot change its placement.
                self.st.only = None;
                self.open(What::Settings(Page::Islands), Some(at.monitor), None);
                self.st.settings_island = Some(i);
            }
            Act::Open(w) => {
                let from = matches!(w, What::Windows(_)).then_some(at.from);
                self.open(w, Some(at.monitor), from)
            }
            Act::Toggle(What::Start) if self.st.cfg.search.windows_start => {
                self.close(false);
                taskbar::open_start();
            }
            Act::Toggle(w) => {
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    let from = (floats(&self.st, &w) || matches!(w, What::Widget(smooth_core::config::Island::Apps))).then_some(at.from);
                    self.open(w, Some(at.monitor), from)
                }
            }
            Act::Close => self.close(true),
            // The menu has the keyboard at the moment.
            Act::Keyboard(id) => self.type_with(if self.before != 0 { self.before } else { wins::foreground() }, id),

            Act::App(id) if (at.slot == Slot::Bar(Island::Apps) || at.slot == Slot::Pop && matches!(self.panel(), Some(What::BarFolder(_)))) && self.st.opens_here(&id, at.monitor) => {
                self.launch(id, Launch::Bar(at.monitor))
            }
            Act::App(id) if at.slot == Slot::Bar(Island::Apps) && self.st.cfg.bar.several == Several::Show && self.windows_of(&id, at.monitor).len() > 1 => {
                let w = What::Windows(id);
                // Those that pointing has brought stay with the first click.
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    self.open(w, Some(at.monitor), Some(at.from))
                }
            }
            Act::App(id)
                if at.slot == Slot::Pop
                    && matches!(self.panel(), Some(What::BarFolder(_)))
                    && matches!(self.st.cfg.bar.several, Several::Show | Several::Apart)
                    && self.windows_of(&id, at.monitor).len() > 1 =>
            {
                let from = self.shown.panel.as_ref().map(|p| p.from);
                self.open(What::Windows(id), Some(at.monitor), from)
            }
            Act::App(id) => self.app(&id, at),
            Act::Seek(key, to) => {
                if let Some(t) = self.st.track.as_mut().filter(|t| t.seekable(key)) {
                    (t.position, t.at) = (to, Instant::now());
                    let _ = self.to.media.send(media::Cmd::Seek(key, to));
                    self.dirty |= topic::MEDIA;
                }
            }
            Act::MusicSource => {
                if self.st.pill(at.monitor) == Pill::Media {
                    let target = self.st.music().and_then(|t| crate::views::home::player_target(&self.st, &t.app));
                    self.act(target.unwrap_or_else(|| Act::Toggle(self.st.music_panel())), at);
                }
            }
            Act::Playing(id) => {
                let own: Vec<(isize, &str)> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| (w.hwnd, w.title.as_str())).collect();
                let song = self.st.track.as_ref().map_or("", |t| &t.title);
                self.bring(&id, smooth_core::tasks::playing(song, &own, self.st.active));
            }
            Act::One(id, w) => self.turn_to(&self.st.icon_of(&id, w), &[w], at.monitor, Several::Apart),
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), Some(at.from)),
            Act::Launch(id) | Act::StartTile(Tile::App(id)) => self.open_from_start(id, at),
            Act::Admin(id) => self.launch(id, Launch::Admin),
            Act::Jump(exe, args) => {
                let placement = jump_app.and_then(|id| self.expect_on(&id, at.monitor, false));
                let link = self.link.clone();
                self.expect();
                self.close(false);
                util::thread("launch", move || {
                    let opened = util::run(&exe, &args, false);
                    if let Some(request) = placement {
                        link.send(jobs::Msg::LaunchResult(request, opened, Some(exe)));
                    }
                });
            }
            Act::NewWindow(id) => self.launch(id, Launch::Bar(at.monitor)),
            Act::Pin(id) => {
                let screen = self.st.pins_of(at.monitor).map(str::to_owned);
                let mut v = self.st.pins_on(at.monitor).to_vec();
                if !v.contains(&id) {
                    v.push(id.clone());
                }
                let profile = self.st.profile(&id).cloned();
                self.set(|c| {
                    c.bar.set_pins(screen.as_deref(), v);
                    c.bar.hidden_apps.retain(|h| *h != id);
                    c.bar.profiles.extend(profile.map(|p| (id, p)));
                });
            }
            Act::Unpin(id) => {
                let screen = self.st.pins_of(at.monitor).map(str::to_owned);
                let mut v = self.st.pins_on(at.monitor).to_vec();
                v.retain(|p| *p != id);
                self.set(|c| c.bar.set_pins(screen.as_deref(), v));
            }
            Act::MovePin(id, from, to) => self.move_pin(id, from, to),
            Act::StartPin(id, on) => {
                self.arrange(|p| p.set_pin(&id, on));
            }
            Act::StartTile(Tile::Folder(id)) => self.show_folder(Some(id)),
            Act::RenameApp(id) => {
                self.show_folder(None);
                let mut name = TextBox::new(&self.st.start_name(&id));
                name.select_all();
                self.st.edit_app = Some(id);
                self.st.drafts.insert(Field::AppName, name);
                self.set_field(Some(Field::AppName));
            }
            Act::CancelAppName => {
                self.show_focus(None);
                self.set_field(Some(Field::Search));
            }
            Act::ResetName(id) => self.set(|c| {
                c.search.aliases.remove(&id);
            }),
            Act::EditSection(id) => {
                let Some(section) = self.st.start_pins().sections().into_iter().find(|g| g.id == id) else { return };
                self.show_focus(None);
                let mut name = TextBox::new(&section.name);
                name.select_all();
                self.st.edit_section = Some(id);
                self.st.drafts.insert(Field::SectionName, name);
                self.set_field(Some(Field::SectionName));
                self.dirty |= topic::SEARCH;
            }
            Act::CancelSection => self.end_section_edit(),
            Act::ShiftSection(id, by) => {
                self.show_focus(None);
                self.arrange(|pins| pins.move_section(id, by));
                self.st.reveal_section = Some(id);
            }
            Act::RemoveSection(id) => {
                self.show_focus(None);
                self.arrange(|pins| pins.remove_section(id));
            }
            Act::PlaceSection(tile, id) => {
                self.arrange(|pins| {
                    pins.place(&tile, id, usize::MAX);
                });
            }
            Act::EditFolder(id) => {
                self.show_folder(Some(id));
                let Some(f) = self.st.start_folder() else { return };
                let mut name = TextBox::new(&f.name);
                name.select_all();
                self.st.drafts.insert(Field::FolderName, name);
                self.set_field(Some(Field::FolderName));
            }
            Act::BarGroup(id, onto) => self.group_on_bar(&id, &onto, at.monitor),
            Act::BarOut(id) => {
                let mut all = self.st.cfg.bar.folders.clone();
                folders::take_out(&mut all, &mut self.st.order, &id);
                self.regroup(all, at.monitor, None);
            }
            Act::BarUngroup(id) => {
                let mut all = self.st.cfg.bar.folders.clone();
                all.retain(|f| f.id != id);
                self.regroup(all, at.monitor, None);
            }
            Act::NameBarFolder(id) => self.name_bar_folder(id, at.monitor),
            Act::TakePins => jobs::start_pins(&self.link),
            Act::AppFolder(name) => {
                if !self.st.open_folders.remove(&name) {
                    self.st.open_folders.insert(name);
                }
                self.dirty |= topic::VIEW;
            }
            Act::Letter(l) => self.go_to_letter(at.monitor, l, false),
            Act::Ungroup(id) => self.arrange(|p| p.ungroup(id)),
            Act::Group(app, with) => self.arrange(|p| {
                p.group(&Tile::App(app), &with, tr("New folder"));
            }),
            Act::MoveOut(id, app) => self.arrange(|p| {
                p.move_out(id, &app);
            }),
            Act::Uninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    if matches!(a.remove, Remove::Package(_)) {
                        self.say(&tr("Uninstalling {}").replace("{}", &a.name), "");
                    }
                    jobs::uninstall(&self.link, a);
                }
            }
            Act::HideApp(id) => {
                let profile = self.st.profile(&id).cloned();
                self.set(|c| {
                    c.bar.hidden_apps.push(id.clone());
                    for folder in &mut c.bar.folders {
                        folder.apps.retain(|a| *a != id);
                    }
                    c.bar.profiles.extend(profile.map(|p| (id, p)));
                });
            }
            Act::ChooseIcon(id) => self.file_dialog().choose_icon(id),
            Act::ShortcutProperties(id) => {
                let Some(app) = self.st.app(&id).cloned() else { return };
                self.expect();
                self.close(false);
                let link = self.link.clone();
                util::thread("shortcut-properties", move || {
                    let Some(path) = app.shortcut_file() else {
                        return link.send(jobs::Msg::NotOpened(tr("No unique matching shortcut").into()));
                    };
                    if util::show_properties(&path) {
                        link.send(jobs::Msg::AppsChanged);
                    } else {
                        link.send(jobs::Msg::NotOpened(app.name));
                    }
                });
            }
            Act::ResetIcon(id) => self.set(|c| {
                c.bar.icons.remove(&id);
                if id == crate::views::bar::START {
                    c.bar.start_button = smooth_core::config::StartButton::Smooth;
                }
            }),
            Act::CloseApp(id) => {
                for h in self.windows_of(&id, at.monitor) {
                    wins::close(h);
                }
            }
            Act::EndTask(id, target, single) => {
                let window = self.st.end_window(&id, at.monitor, single.then_some(target.hwnd));
                if !window.is_some_and(|w| target.end_if_current(w.hwnd, w.pid, &w.exe)) {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&id));
                }
            }
            Act::EndProcess(id, target) => {
                let icon = self.st.tray.iter().find(|i| i.id() == id && i.available());
                if !icon.is_some_and(|i| target.end_if_current(i.hwnd, tray::owner_pid(i), &i.owner_exe)) {
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::PauseProcesses => {
                self.st.process_list.paused ^= true;
                if !self.st.process_list.paused {
                    self.later(Tick::Stats, 0);
                }
                self.dirty |= topic::VIEW;
            }
            Act::ProcessFilter(apps) => {
                self.st.process_list.apps_only = apps;
                self.dirty |= topic::VIEW;
            }
            Act::SortProcesses(sort) => {
                self.st.process_list.sort = sort;
                self.dirty |= topic::VIEW;
            }
            Act::SwitchProgram(p) => {
                if let Some(h) = self.st.program_window(&p, |w| wins::foreground_app_pid(w.hwnd) == w.pid && stats::current_owner(&p, w.pid)) {
                    self.activate_choice(h);
                    self.close(false);
                } else if !chosen {
                    self.open_menu(What::Menu(Menu::Program(p)), at.monitor, at.x, at.y);
                } else {
                    self.leave_menu();
                    self.say(tr("That did not work"), &self.st.app_name(&p.exe));
                }
            }
            Act::ProgramTray(p, expected) => {
                if let Some(index) = self.program_tray(&p, Some(expected)) {
                    self.tray_icon(index, at, tray::Click::Right);
                    return;
                }
                self.leave_menu();
            }
            Act::EndProgram(p) => {
                if !stats::end(&p) {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&p.exe));
                }
                self.later(Tick::Stats, 200);
            }
            Act::Window(h) => {
                if self.shown.window_preview(&self.st).is_some_and(|(_, m, slot)| m == at.monitor && slot == at.slot) {
                    self.move_clicked(h, at.monitor);
                }
                // A preview click names the exact window the user chose. Some
                // remote-control apps expose a manager and a desktop window in
                // one group; do not let activation redirect that choice to the
                // group's last-active owner.
                self.activate_preview(h);
                self.close(false);
            }
            Act::ShowDesktop => self.show_desktop(),
            Act::ToggleDesktopIcons => {
                self.close(false);
                if !self.run.hands_off {
                    let link = self.link.clone();
                    let label = tr("Toggle desktop icons");
                    if !util::try_thread("desktop icons", move || {
                        if util::toggle_desktop_icons().is_err() {
                            link.send(jobs::Msg::NotOpened(label.into()));
                        }
                    }) {
                        self.say(tr("That did not work"), label);
                    }
                }
            }
            Act::Desktop(n) if n == self.st.desks.shown => self.at_desks(desks::task_view),
            Act::Desktop(n) => self.next_desk(n as isize - self.st.desks.shown as isize),
            Act::NewDesktop => self.at_desks(desks::add),
            Act::CloseDesktop => self.at_desks(desks::close),
            Act::TaskView => self.at_desks(desks::task_view),
            Act::SearchButton => {
                use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LWIN, VK_S};
                self.close(true);
                if let Some(path) = self.st.cfg.tools.chosen(Tool::Search) {
                    let (path, link) = (path.to_owned(), self.link.clone());
                    util::thread("search", move || {
                        if !std::path::Path::new(&path).is_file() || !util::run(&path, "", false) {
                            link.send(jobs::Msg::NotOpened(path));
                        }
                    });
                } else if !smooth_platform::keys::shortcut(&[VK_LWIN], VK_S) {
                    self.say(tr("Search"), tr("Windows did not allow it"));
                }
            }
            Act::SwitchWindows => self.switch_from_bar(at.monitor),
            Act::TouchKeyboard => {
                let link = self.link.clone();
                util::thread("touch keyboard", move || {
                    if !smooth_platform::keyboard::toggle_touch() {
                        link.send(jobs::Msg::TouchKeyboardFailed);
                    }
                });
            }
            Act::EmptyRecycleBin => {
                self.expect();
                self.close(false);
                let link = self.link.clone();
                util::thread("empty bin", move || {
                    util::empty_recycle_bin();
                    link.send(jobs::Msg::BinChanged);
                });
            }
            Act::Eject(n) => {
                if let Some(d) = self.st.drives.iter().find(|d| d.number == n && !self.st.ejecting.contains(&n)).cloned() {
                    self.st.ejecting.push(n);
                    self.dirty |= topic::POWER;
                    jobs::eject(&self.link, d);
                }
            }
            Act::CloseWindow(h) => self.close_window(h),
            Act::Minimize(h, pid) => {
                self.end_peek();
                self.hide_tip();
                if !self.run.hands_off && self.st.wins.iter().any(|w| w.hwnd == h && w.pid == pid && !w.minimized) {
                    if !wins::minimize_preview(h, pid) {
                        self.say(tr("Minimize"), tr("Windows did not allow it"));
                    }
                    self.after(Tick::Windows, 150);
                }
            }
            Act::Topmost(h, pid, above) => {
                self.end_peek();
                self.hide_tip();
                if !self.run.hands_off && self.st.wins.iter().any(|w| w.hwnd == h && w.pid == pid) {
                    if !wins::set_topmost(h, pid, above) {
                        self.say(tr("Always on top"), tr("Windows did not allow it"));
                    }
                    self.after(Tick::Windows, 150);
                }
            }
            Act::PreviewPage(page) => self.turn_preview(page),
            Act::RetryLyrics => self.retry_lyrics(),

            Act::Media(c) => {
                if c == media::Cmd::Toggle {
                    // Do not wait for the player to answer.
                    if let Some(t) = &mut self.st.track {
                        (t.position, t.at, t.playing) = (t.now(), Instant::now(), !t.playing);
                        if let Some(k) = &mut self.st.keys {
                            k.hold = true;
                        }
                        self.dirty |= topic::MEDIA;
                    }
                }
                let _ = self.to.media.send(c);
            }
            Act::Timer(s) => self.countdown(s),
            Act::ClearTimers => {
                self.st.recent_timers.clear();
                self.unsaved.recent_timers = true;
                self.after(Tick::Save, 500);
                self.dirty |= topic::TIMER;
            }
            Act::RestartTimer => {
                if let Some(t) = &mut self.st.timer {
                    t.restart();
                    self.timer_changed();
                }
            }
            Act::Focus => self.timer(Timer::focus(&self.st.cfg.home)),
            Act::Stopwatch => self.timer(Timer::up(Duration::ZERO)),
            Act::TimerPause => {
                if let Some(t) = &mut self.st.timer {
                    if t.paused.is_some() {
                        t.go_on();
                    } else {
                        t.paused = Some(t.left());
                    }
                }
                self.timer_changed();
            }
            Act::TimerStop => {
                self.clear_timer_alert();
                self.st.timer = None;
                self.timer_changed();
            }

            Act::Join(link) => {
                if let Some(t) = self.st.toast.as_ref().filter(|t| matches!(&t.to, To::Event(Some(url)) if url == &link)) {
                    self.dismiss(t.note.id);
                }
                self.act(Act::Url(link), at);
            }
            Act::Snooze => {
                if let Some(Toast { to: To::Timer(focus, rounds), .. }) = self.st.toast {
                    self.timer(Timer { rounds, ..Timer::new(5 * 60, focus) });
                }
            }
            Act::Tab(t) => {
                self.st.picks.clear();
                self.set_field(None);
                self.st.reading_id = None;
                self.st.read_todo(None);
                self.st.tab = t;
                if self.screen(at.monitor).is_some_and(|s| crate::views::crowded_out(&self.st, s.ctx)) {
                    self.st.month = false;
                }
                self.dirty |= topic::VIEW;
            }
            Act::SettingsGroup(group) => {
                self.set_field(None);
                if let Some(&What::Settings(page)) = self.panel() {
                    self.st.choose_group(page, group);
                }
                self.dirty |= topic::VIEW;
            }
            Act::Only(key) => {
                self.st.settings_group = 0;
                self.st.only = key;
                self.dirty |= topic::VIEW;
            }
            Act::Paste(id) => self.paste(id),
            Act::PastePicks => self.deliver_picks(true),
            Act::CopyPicks => self.deliver_picks(false),
            Act::ClearPicks => {
                self.st.picks.clear();
                self.dirty |= topic::VIEW;
            }
            Act::StashCopy(id) => self.copy_item(id),
            Act::ReadQr(id) => self.read_qr(id),
            Act::QrBack => self.qr_back(),
            Act::QrCopy => {
                if let Some(text) = self.st.qr.as_ref().and_then(QrScan::text) {
                    let copied = self.copy_code(text);
                    if let Some(scan) = &mut self.st.qr {
                        scan.copied = Some(copied);
                    }
                    self.dirty |= topic::VIEW;
                }
            }
            Act::QrOpen => {
                if let Some(url) = self.st.qr.as_ref().and_then(QrScan::web) {
                    self.act(Act::Url(url.into()), at);
                }
            }
            Act::Words(path) => {
                self.close(true);
                jobs::words(&self.link, path);
            }
            Act::Peek => self.peek(),
            Act::WindowsClips => {
                use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LWIN, VK_V};
                // Restore the paste target. Our keyboard hook ignores shortcuts marked OURS.
                self.close(true);
                if !smooth_platform::keys::shortcut(&[VK_LWIN], VK_V) {
                    self.say(tr("Windows clipboard history"), tr("Windows did not allow it"));
                }
            }
            Act::Sort(s) => self.sort_clips(s),
            Act::EmojiGroup(group) => {
                self.st.emoji.group = group;
                self.first_clip();
            }
            Act::InsertEmoji(id) => self.insert_emoji(id),
            Act::Edit(p) => self.draw_on(p),
            Act::StashPin(id) => {
                if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true;
                }
                self.forget_pictures(vec![]);
            }
            Act::StashDelete(id) => {
                let gone = self.st.stash.remove(id);
                self.forget_pictures(gone);
            }
            Act::StashClear => {
                let gone = self.st.stash.clear();
                self.forget_pictures(gone);
            }
            Act::TodoDone(i) => {
                if let Some(t) = self.st.todos.get_mut(i) {
                    t.done ^= true;
                }
                self.todos_changed();
            }
            Act::TodoDelete(i) => {
                self.st.delete_todo(i);
                self.todos_changed();
            }
            Act::ReadTodo(i) => {
                self.show_focus(None);
                self.set_field(None);
                self.st.read_todo(i);
                self.dirty |= topic::LISTS;
            }
            Act::EditTodo(edit) => {
                self.show_focus(None);
                self.st.edit_todo(edit);
                self.set_field(self.st.editing_todo().then_some(Field::TodoEdit));
                self.dirty |= topic::LISTS;
            }
            Act::CopyTodo => {
                if let Some(text) = self.st.todo_detail().map(str::to_owned) {
                    let copied = self.copy_code(&text);
                    self.say(if copied { tr("Copied") } else { tr("That did not work") }, "");
                }
            }
            Act::OpenSessions => {
                self.st.folded.remove(tr("Local AI sessions"));
                self.open(What::Widget(Island::Ai), Some(at.monitor), None);
            }
            Act::ReadSession(id) => {
                self.st.read_sessions(&[id]);
                self.dirty |= topic::NOTES | topic::LIMITS;
            }
            Act::ReadSessions(ids) => {
                self.st.read_sessions(&ids);
                self.dirty |= topic::NOTES | topic::LIMITS;
            }
            Act::CopySession(id) => {
                if let Some(event) = self.st.sessions.get(id).filter(|e| !e.message.is_empty()) {
                    let copied = self.copy_code(&event.message);
                    self.say(if copied { tr("Copied") } else { tr("That did not work") }, "");
                }
            }
            Act::CloseSessionNotice(key) => {
                self.st.toast.take_if(|t| matches!(&t.to, To::LocalSession(k) if *k == key));
                self.dirty |= topic::NOTES;
            }
            Act::LocalSession(id) => {
                let Some(event) = self.st.sessions.get(id) else { return };
                let target = self.st.session_target(event).unwrap_or(Act::OpenSessions);
                self.st.toast.take_if(|t| t.to == To::LocalSession(id));
                self.dirty |= topic::NOTES;
                self.act(target, at);
            }
            Act::Agent(id) => {
                if self.st.toast.as_ref().is_some_and(|t| t.to == To::Thread(id.clone())) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
                if let Some(link) = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::link(&r, &id)) {
                    self.act(Act::Url(link), at);
                }
            }
            Act::PreviewNotice => {
                // Do not replace a live message, snooze button or download.
                if self.st.toast.as_ref().is_none_or(|t| t.to == To::Preview) && self.st.code.is_none() && !self.st.waiting() {
                    let corner = self.st.cfg.alerts.card;
                    if corner == smooth_core::config::Corner::TopIsland {
                        self.say(tr("Top island"), tr("Only appears for notifications"));
                    } else {
                        self.say(tr("Preview"), crate::views::settings::card_position(corner));
                    }
                    if let Some(t) = self.st.toast.as_mut() {
                        t.to = To::Preview;
                        self.notice_sound(true);
                    }
                }
            }
            Act::EndPreview => {
                self.st.end_preview();
                self.dirty |= topic::NOTES;
            }
            Act::ReadNote(id) => {
                if matches!(at.slot, Slot::Note | Slot::Bar(Island::Pill)) {
                    let Some(id) = id.filter(|id| self.st.notes.iter().any(|n| n.id == *id)) else { return };
                    if !self.st.read_banner(id) {
                        return;
                    }
                    let panel = if self.st.cfg.home.notifications { What::Home } else { What::Widget(Island::Notifications) };
                    self.open(panel, Some(at.monitor), None);
                }
                self.set_field(None);
                self.st.tab = Tab::Notes;
                self.st.reading_id = id.filter(|id| self.st.notes.iter().any(|n| n.id == *id));
                self.dirty |= topic::NOTES;
            }
            Act::CopyNote(id) => {
                if let Some(n) = self.st.reading().filter(|n| n.id == id) {
                    let text = [n.title.as_str(), n.body.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
                    // Notifications can include login codes. Keep the copy out of synced history and banners.
                    let copied = self.copy_code(&text);
                    self.say(if copied { tr("Copied") } else { tr("That did not work") }, "");
                }
            }
            Act::NoteOpen(id) => {
                let note = self.st.note(id).cloned();
                // After a while of focus: to the break that has begun, and to what came in the meantime.
                let home = self.st.toast.as_ref().is_some_and(|t| t.note.id == id && matches!(t.to, To::BreakDone | To::Timer(true, _) | To::Timer(_, Some(_))));
                self.dismiss(id);
                match note {
                    _ if home => self.open(What::Home, Some(at.monitor), None),
                    Some(notify::Note { link: Some(l), .. }) => self.act(Act::Url(l), at),
                    Some(n) if n.tray.as_ref().is_some_and(tray::balloon_clicked) => {
                        // Not every program listens. Then its window has to do.
                        let front = wins::foreground();
                        let there = n.tray.as_ref().is_some_and(|i| tray::owner_pid(i) == tray::window_pid(front));
                        if !n.aumid.is_empty() && !there {
                            self.unanswered = Some((self.st.sender(&n), front));
                            self.later(Tick::Answer, 1000);
                        }
                    }
                    Some(n) if !n.aumid.is_empty() => self.show(&self.st.sender(&n)),
                    _ => {}
                }
            }
            Act::NoteDismiss(id) => self.dismiss(id),
            Act::NotesDismiss(ids) => ids.into_iter().for_each(|id| self.dismiss(id)),
            Act::Unfold(from) => {
                if !self.st.unfolded.remove(&from) {
                    self.st.unfolded.insert(from);
                }
                self.dirty |= topic::NOTES;
            }
            Act::UnfoldAll(open) => {
                self.st.unfold_all(open);
                self.dirty |= topic::NOTES;
            }
            Act::NotesClear => {
                if self.st.notes.iter().any(|n| n.windows_id().is_some()) {
                    self.to.notes(notify::Cmd::Clear);
                }
                self.st.notes.clear();
                self.st.unfolded.clear();
                self.st.prune_notices(&[]);
                self.st.reading_id = None;
                self.st.toast = None;
                self.dirty |= topic::NOTES;
            }
            Act::CopyCode => {
                if let Some(c) = self.st.code.clone() {
                    if self.copy_code(&c.digits) {
                        self.st.code = Some(Code { copied: true, until: Instant::now() + Duration::from_millis(1800), ..c });
                        self.dirty |= topic::PILL;
                    }
                }
            }

            Act::Year(y) => {
                if self.st.year.is_none() {
                    self.set_field(None);
                    self.show_focus(None);
                }
                self.st.year = Some(y.clamp(1, 9999));
                self.st.refresh_year();
                self.dirty |= topic::VIEW;
            }
            Act::Day(d) => {
                if self.st.year.take().is_some() {
                    self.show_focus(None);
                }
                self.st.day = d;
                self.dirty |= topic::VIEW;
            }
            Act::Forecast(n) => {
                self.st.forecast = n;
                self.dirty |= topic::VIEW;
            }
            Act::Month => {
                // The one for a to-do may have to leave.
                self.set_field(None);
                self.st.month ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::EventDelete(i) => {
                if i < self.st.own.len() {
                    self.st.own.remove(i);
                }
                self.events_changed();
            }
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i) => {
                if let Some(h) = self.st.results.get(i).cloned() {
                    self.chose(&h);
                    self.act(h.act, at);
                }
            }

            Act::Session(s) => {
                // As in Windows, Shift with Restart leads to the recovery options.
                let shift = win::held(VK_SHIFT);
                self.close(false);
                self.save_now();
                match s {
                    Session::Lock => util::session::lock(),
                    Session::Sleep => util::session::sleep(),
                    Session::Hibernate => util::session::hibernate(),
                    Session::SignOut => util::session::sign_out(),
                    Session::Restart => util::session::restart(shift),
                    Session::ShutDown => util::session::shut_down(),
                }
            }

            Act::Wifi(on) => {
                self.st.net.wifi = Some(on);
                self.switch(net::Cmd::WifiPower(on));
                if on {
                    self.after(Tick::Rescan, 0);
                }
                self.dirty |= topic::NET;
            }
            Act::RefreshWifi => self.after(Tick::Rescan, 0),
            Act::RefreshBluetooth => {
                self.refresh_hub();
                if self.st.net.bluetooth == Some(true) && !self.st.refreshing_devices() {
                    let request = self.st.device_request.wrapping_add(1);
                    if self.to.net.send(net::Cmd::RefreshDevices(request)).is_ok() {
                        self.st.device_request = request;
                        self.dirty |= topic::NET;
                        self.after(Tick::Rescan, 10_000);
                    }
                }
            }
            Act::Airplane(on) => {
                self.st.net.airplane = Some(on);
                if on {
                    for x in [&mut self.st.net.wifi, &mut self.st.net.bluetooth] {
                        *x = x.map(|_| false);
                    }
                }
                self.switch(net::Cmd::Airplane(on));
                self.dirty |= topic::NET;
            }
            Act::Hotspot(on) => {
                self.st.net.hotspot = Some(on);
                self.switch(net::Cmd::Hotspot(on));
                self.dirty |= topic::NET;
            }
            Act::Vpn(name, on) => {
                let _ = self.to.net.send(net::Cmd::Vpn(name, on));
            }
            Act::Night(on) => {
                self.st.night = Some(on);
                // Windows may miss one of two changes made at the same time.
                self.later(Tick::Night, 150);
                self.dirty |= topic::POWER;
            }
            Act::AllDark(on) => {
                self.st.all_dark = on;
                util::thread("dark mode", move || util::set_all_dark(on));
                self.dirty |= topic::POWER;
            }
            Act::Bluetooth(on) => {
                self.st.forget_device = None;
                self.st.net.bluetooth = Some(on);
                self.switch(net::Cmd::BluetoothPower(on));
                self.dirty |= topic::NET;
            }
            Act::Device(id, connect) => {
                if self.st.removing_device != Some(id) {
                    let _ = self.to.net.send(net::Cmd::Ask(id, connect));
                }
            }
            Act::AskUnpair(id) => {
                self.st.forget_device = id.filter(|&id| self.st.can_forget_device(id));
                self.dirty |= topic::NET;
            }
            Act::Unpair(id) => {
                if self.panel() == Some(&What::Quick(Quick::Bluetooth)) && self.st.confirm_unpair(id) {
                    jobs::unpair(&self.link, id);
                    self.dirty |= topic::NET;
                }
            }
            Act::Connect(ssid, ask) => {
                (self.st.wifi_open, self.st.wifi_forget, self.st.wifi_show) = (None, None, false);
                if ask {
                    self.st.drafts.insert(Field::WifiPassword, TextBox::default());
                    self.st.wifi_ask = Some(ssid);
                    self.set_field(Some(Field::WifiPassword));
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.wifi_ask = None;
                    let cmd = if self.st.net.blocked { net::Cmd::ConnectProfile(ssid) } else { net::Cmd::Connect(ssid, None) };
                    let _ = self.to.net.send(cmd);
                }
            }
            Act::Network(ssid) => {
                let open = (self.st.wifi_open.as_ref() != Some(&ssid)).then_some(ssid);
                self.set_field(None);
                self.forget_password();
                self.st.wifi_open = open;
                self.dirty |= topic::VIEW;
            }
            Act::Disconnect(ssid, profile) => {
                self.st.wifi_open = None;
                self.dirty |= topic::VIEW;
                let _ = self.to.net.send(net::Cmd::Disconnect(ssid, profile));
            }
            Act::ShowPassword => {
                self.st.wifi_show ^= true;
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::AskForget(ssid) => {
                self.st.wifi_forget = ssid;
                self.dirty |= topic::VIEW;
            }
            Act::Forget(ssid) => {
                if self.st.wifi_forget.as_ref() != Some(&ssid) {
                    return;
                }
                (self.st.wifi_open, self.st.wifi_forget) = (None, None);
                self.dirty |= topic::VIEW;
                if let Some(row) = self.st.net.networks.iter().find(|w| w.known && w.ssid == ssid) {
                    let _ = self.to.net.send(net::Cmd::Forget(ssid, row.profile.clone()));
                }
            }
            Act::Output(id) => {
                self.st.cancel_restore();
                self.st.preset_error = None;
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::NewPreset => {
                if self.st.begin_preset() {
                    self.show_focus(None);
                    self.set_field(Some(Field::PresetName));
                }
                self.dirty |= topic::VIEW;
            }
            Act::CancelPreset => {
                self.show_focus(None);
                self.set_field(None);
                self.st.cancel_preset();
                self.dirty |= topic::VIEW;
            }
            Act::PresetMute => {
                if let Some(p) = &mut self.st.preset_draft {
                    p.mute_mic ^= true;
                    self.dirty |= topic::VIEW;
                }
            }
            Act::AskPresetRemoval(name) => {
                self.st.remove_preset = name;
                self.dirty |= topic::VIEW;
            }
            Act::RemovePreset(name) => {
                if self.st.remove_preset.take().as_ref() == Some(&name) {
                    self.set(|c| c.quick.sound_presets.retain(|p| p.name != name));
                }
                self.dirty |= topic::VIEW;
            }
            Act::UsePreset(name) => {
                let Some(p) = self.st.cfg.quick.sound_preset(&name).cloned() else { return };
                self.st.remove_preset = None;
                self.st.preset_error = None;
                if self.st.sound.output(&p.output).is_none() {
                    self.st.preset_error = Some(tr("Not available"));
                } else {
                    self.st.cancel_restore();
                    if self.to.audio.send(audio::Cmd::Preset(p)).is_err() {
                        self.st.preset_error = Some(tr("That did not work"));
                    }
                }
                if let Some(error) = self.st.preset_error {
                    self.say(&name, error);
                }
                self.dirty |= topic::VIEW;
            }
            Act::RestoreOutput(until) => {
                if let Some(back) = self.st.take_restore(until, std::time::Instant::now()) {
                    let _ = self.to.audio.send(audio::Cmd::Restore(back));
                }
                self.dirty |= topic::PILL;
            }
            Act::Mixer => {
                self.st.mixer ^= true;
                self.dirty |= topic::SOUND;
            }
            Act::Mute => {
                self.st.sound.muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.dirty |= topic::SOUND;
            }
            // Shown only once it is true: somebody relies on not being heard.
            Act::Quiet(on) => {
                let _ = self.to.audio.send(audio::Cmd::MuteMicrophones(on));
            }
            Act::MuteApp(exe, on) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| audio::same_program(&s.exe, &exe)) {
                    s.muted = on;
                }
                let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, on));
                self.dirty |= topic::SOUND;
            }
            Act::Mode(m) => {
                self.st.mode = Some(m);
                let _ = self.to.power.send(power::Pick::Mode(m));
                self.dirty |= topic::POWER;
            }
            Act::Plan(id) => {
                self.st.plans.iter_mut().for_each(|p| p.active = p.id == id);
                let _ = self.to.power.send(power::Pick::Plan(id));
                self.dirty |= topic::POWER;
            }

            Act::RefreshTray => {
                if !self.st.tray_refreshing && self.st.replaces_taskbar() {
                    if tray::refresh(self.st.tray.clone()) {
                        self.st.tray_refreshing = true;
                        self.later(Tick::TrayRefresh, 2500);
                        self.dirty |= topic::TRAY | topic::VIEW;
                    } else {
                        self.say(tr("Tray icons"), tr("That did not work"));
                    }
                }
            }
            Act::Tray(i) => {
                let Some(icon) = self.st.tray.get(i).map(tray::Icon::id) else { return };
                let again = self.tray_click.take().is_some_and(|(k, t)| k == icon && t.elapsed() < tray::double_click_time());
                if !again {
                    self.tray_click = Some((icon, Instant::now()));
                    self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
                }
                self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
            }
            Act::TrayMenu(i) => {
                if at.slot == Slot::Bar(Island::Apps) {
                    self.close(false);
                }
                self.tray_icon(i, at, tray::Click::Right);
            }
            Act::AppTrayMenu(id, expected) => {
                // The list may have been reordered, or the window reused, since the menu opened.
                if let Some(index) = self.live_tray(&id, Some(expected)) {
                    self.tray_icon(index, at, tray::Click::Right);
                    return;
                }
                // The target went away, so no native menu will take the keyboard.
                self.leave_menu();
            }

            Act::Wallpaper(p) => {
                let Some(g) = &self.st.gallery else { return };
                if self.st.wall_applying || self.st.monitor != at.monitor || !g.visible(self.st.wall_page).contains(&p) {
                    return;
                }
                let (link, request, device) = (self.link.clone(), self.st.wall_request, g.device.clone());
                self.st.wall_applying = util::try_thread("set wallpaper", move || {
                    let ok = wallpaper::set(&p, &device);
                    link.send(jobs::Msg::WallpaperApplied(request, p, ok));
                });
                if !self.st.wall_applying {
                    self.say(tr("That did not work"), tr("Wallpaper"));
                }
            }
            Act::WallpaperPage(page) => self.wall_page(page),
            Act::ResetWallpaperFolder => self.set(|cfg| cfg.look.wallpaper_folder.clear()),
            Act::ChooseWallpaperFolder | Act::ImportWallpaper => {
                let folder = self.st.cfg.look.wallpaper_folder.clone();
                self.file_dialog().wallpaper(self.panel_turn, at.monitor, folder, matches!(a, Act::ImportWallpaper));
            }
            Act::ScreenDay(d) => {
                self.st.screen_day = d.clamp(-59, 0);
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::RunDialog => self.run_dialog(),
            Act::EarlierRun => self.recall_run(true),
            Act::ForgetRun => self.browse_runs(RunHistory::forget),
            Act::ClearRuns => {
                self.st.run_history.clear();
                self.show_focus(None);
                self.set_field(Some(Field::Run));
                self.dirty |= topic::EDIT;
            }
            Act::Terminal(admin) => {
                self.expect();
                self.close(false);
                util::thread("terminal", move || {
                    // Where Windows has no terminal of its own, there is PowerShell.
                    let own = std::env::var("LOCALAPPDATA").map(|d| d + r"\Microsoft\WindowsApps\wt.exe").ok().filter(|p| std::fs::symlink_metadata(p).is_ok());
                    util::run(&own.unwrap_or_else(|| util::system(r"WindowsPowerShell\v1.0\powershell.exe")), "", admin);
                });
            }
            Act::Url(u) => {
                let placement = if self.panel() == Some(&What::Start) && self.st.recent.iter().any(|(_, path)| path == &u) { self.expect_on("", at.monitor, false) } else { None };
                let link = self.link.clone();
                self.expect();
                self.close(false);
                let shot = u.starts_with("ms-screenclip:");
                let tools = self.st.cfg.tools.clone();
                util::thread("open", move || {
                    if shot {
                        // Our own panel should not be in the picture.
                        std::thread::sleep(Duration::from_millis(350));
                    }
                    let opened = open_target(&tools, &u);
                    if let Some(request) = placement {
                        let program = apps::document_program(&u);
                        link.send(jobs::Msg::LaunchResult(request, opened && program.is_some(), program));
                    }
                });
            }
            Act::Unlist(p) => {
                self.st.recent.retain(|r| !r.1.eq_ignore_ascii_case(&p));
                self.dirty |= topic::SEARCH;
                jobs::forget_recent(&self.link, p);
            }
            Act::Reveal(p) => {
                self.expect();
                self.close(false);
                let tools = self.st.cfg.tools.clone();
                // How to select a file is different in every program, so another one shows the folder.
                util::thread("open", move || match std::path::Path::new(&p).parent().and_then(|d| d.to_str()) {
                    Some(d) if tools.chosen(Tool::Files).is_some() => launch(&tools, d),
                    _ => util::reveal(&p),
                });
            }
            Act::Copy(t) => {
                if self.copy(&t) {
                    self.close(true);
                    self.say(tr("Copied"), &t);
                }
            }
            Act::RefreshCalendars => {
                if !self.st.refreshing_calendars && !self.st.cfg.feeds.calendars.is_empty() {
                    self.later(Tick::Calendars, 0);
                }
            }
            Act::CalendarColour(hex) => {
                self.st.calendar_colour = hex;
                self.dirty |= topic::VIEW;
            }
            Act::Town(t) => {
                self.st.drafts.insert(Field::Town, TextBox::default());
                self.set_field(None);
                self.set(|c| c.weather.town = Some(t));
            }
            Act::Set(f) => self.set(|c| f(c)),
            Act::Autostart(on) => {
                if let Err(e) = crate::install::set_autostart(on) {
                    self.say(tr("That did not work"), &e.message());
                }
                self.st.autostart = crate::install::autostart();
                self.dirty |= topic::VIEW;
            }
            Act::Install => {
                if let Err(e) = crate::install::begin() {
                    self.say(tr("That did not work"), &e.message());
                }
            }
            Act::ChooseTimerSound => self.file_dialog().choose_timer_sound(),
            Act::PreviewTimerSound => {
                if audio::ring(&self.st.cfg.home.timer_sound) {
                    self.later(Tick::StopRing, 3000);
                } else {
                    self.say(tr("Timer sound"), tr("That did not work"));
                }
            }
            Act::ChooseTool(t) => self.file_dialog().choose_tool(t),
            Act::ChooseClipboardExclusion => self.file_dialog().choose_clipboard_exclusion(),
            Act::KeepSettings => self.file_dialog().keep_settings(self.st.cfg.clone()),
            Act::LoadSettings => self.file_dialog().load_settings(),
            Act::RefreshLimits => self.refresh_limits(true),
            Act::StyleIsland(island) => {
                self.st.style_island = island;
                self.dirty |= topic::VIEW;
            }
            Act::RefreshFonts => {
                self.reload_fonts();
                self.gfx.shared.set_family(&self.st.cfg.look.font);
            }
            Act::EditLimit(id) => {
                self.set_field(None);
                self.show_focus(None);
                self.st.drafts.remove(&Field::LimitOpen);
                self.st.edit_limit = id;
                if let Some(id) = &self.st.edit_limit {
                    let mut draft = TextBox::new(self.st.cfg.ai.open.get(id).map_or("", String::as_str));
                    draft.select_all();
                    self.st.drafts.insert(Field::LimitOpen, draft);
                    self.set_field(Some(Field::LimitOpen));
                }
                self.dirty |= topic::VIEW;
            }
            Act::OpenLimit(id) => {
                let Some(target) = self.st.cfg.ai.open.get(&id).cloned() else { return };
                if can_open_limit(&target) {
                    self.act(Act::Url(target), at);
                } else {
                    self.say(tr("That did not work"), tr("Open link"));
                }
            }
            Act::MagpiePanel => {
                if self.st.cfg.ai.magpie {
                    self.close(false);
                    jobs::magpie_panel(&self.link);
                }
            }
            Act::Trend(key, zoom) => {
                self.st.trend = Some((key, zoom)).filter(|v| Some(*v) != self.st.trend);
                self.dirty |= topic::LIMITS;
            }
            Act::FoldPlans(name) => {
                if !self.st.folded.remove(&name) {
                    self.st.folded.insert(name);
                }
                self.dirty |= topic::LIMITS;
            }
            Act::Period(period) => {
                self.st.period = period;
                self.dirty |= topic::LIMITS;
            }
            Act::ResetTraffic => {
                self.st.usage.reset_session();
                self.dirty |= topic::TRAFFIC;
            }
            Act::Usage => {
                if self.st.cfg.ai.magpie && !self.st.reporting {
                    self.st.reporting = true;
                    jobs::report(&self.link);
                    self.dirty |= topic::LIMITS;
                }
            }
            Act::ApplyRoute(id, action) => {
                if self.st.cfg.ai.magpie && !self.st.routing {
                    self.st.routing = true;
                    jobs::apply_route(&self.link, id, action);
                    self.dirty |= topic::LIMITS;
                }
            }
            Act::MagpieRoutes => {
                if self.st.cfg.ai.magpie && !self.st.routing {
                    if self.st.routes.take().is_none() {
                        self.st.routing = true;
                        jobs::routes(&self.link);
                    }
                    self.dirty |= topic::LIMITS;
                }
            }
            Act::Claude(to) => {
                let done = if to == Claude::Code { crate::install::claude_setup() } else { crate::install::claude_undo() };
                match &done {
                    Ok(()) if to == Claude::Code => self.say("Claude Code", tr("Connected. The limits appear after its next answer.")),
                    Ok(()) => {}
                    Err(e) => self.say(tr("That did not work"), e),
                }
                if done.is_ok() || to == Claude::Off {
                    self.set(|c| c.ai.claude = to != Claude::Off);
                }
                self.after(Tick::Limits, 0);
                self.st.claude_ready = crate::install::claude_ready();
                self.dirty |= topic::VIEW | topic::LIMITS;
            }
            Act::LookForUpdate => self.look_for_update(),
            Act::Update => {
                if let (Some(r), false) = (self.st.update.newer().cloned(), self.st.update.busy()) {
                    self.st.update.stage = Stage::Fetching(0.0);
                    self.dirty |= topic::UPDATE;
                    crate::update::fetch(&self.link, r, crate::restart_arg(self.run.trial, self.st.keep_taskbar));
                }
            }
            Act::ColorPicker => {
                self.close(false);
                crate::pick::colour(&self.link);
            }
            Act::Quit => self.quit(),
            Act::RestartExplorer => util::thread("explorer", || {
                let mut pids: Vec<u32> = taskbar::explorer_bars().into_iter().map(wins::pid).collect();
                pids.dedup();
                for p in pids {
                    wins::end(p);
                }
                // Windows usually starts it again by itself.
                std::thread::sleep(Duration::from_secs(3));
                if taskbar::explorer_bars().is_empty() {
                    util::restore_explorer();
                }
            }),
        }
        if done {
            self.leave_menu();
        }
    }

    pub fn windows_of(&self, id: &str, monitor: isize) -> Vec<isize> {
        self.st.windows_on(id, monitor).iter().map(|w| w.hwnd).collect()
    }
    fn open_from_start(&mut self, id: String, at: At) {
        if let Some(target) = chat_target(&self.st, &id) {
            let windows = self.windows_of(&id, at.monitor);
            if let Some(w) = smooth_core::tasks::to_show(&windows, self.st.active) {
                return self.bring(&id, Some(w));
            }
            if let Some(index) = self.chat_tray(&id, target) {
                return self.restore_chat(&id, at, index);
            }
        }
        self.launch(id, Launch::Start(at.monitor));
    }
    fn chat_tray(&self, id: &str, target: &str) -> Option<usize> {
        if self.run.hands_off {
            return None;
        }
        // A chat client can leave a hidden shell window in the task list while
        // its logged-in instance lives behind the tray icon. Treat only a
        // visible window as a reason to launch/activate the normal app path;
        // otherwise clicking the bar should restore that existing session.
        let visible = self
            .st
            .wins
            .iter()
            .filter(|w| self.st.owner.get(&w.hwnd).is_some_and(|owner| owner == id))
            .map(|w| (w.minimized, wins::minimized(w.hwnd)));
        if has_visible_chat_window(visible) {
            return None;
        }
        let icons = self.st.tray.iter().enumerate().filter(|(_, i)| i.available() && tray::reachable(i));
        chat_icon(target, icons.filter_map(|(index, i)| Some((index, util::process_path(tray::owner_pid(i))?))))
    }
    fn restore_chat(&mut self, id: &str, at: At, index: usize) {
        if let Some(request) = self.expect_on(id, at.monitor, false) {
            self.link.send(jobs::Msg::LaunchResult(request, true, None));
        }
        self.close(false);
        self.poke(id, Poke::Hop(STEP));
        self.tray_icon(index, at, tray::Click::Double);
    }
    /// A click on an app: start it, bring it forward, put it away, or go to its next window.
    fn app(&mut self, id: &str, at: At) {
        let w = self.windows_of(id, at.monitor);
        if at.slot == Slot::Bar(Island::Apps) && (w.is_empty() || w.iter().all(|h| wins::minimized(*h))) {
            if let Some(index) = chat_target(&self.st, id).and_then(|target| self.chat_tray(id, target)) {
                return self.restore_chat(id, at, index);
            }
        }
        if w.is_empty() {
            return self.launch(id.to_string(), Launch::Bar(at.monitor));
        }
        let button = at.slot == Slot::Bar(Island::Apps) || at.slot == Slot::Pop && matches!(self.panel(), Some(What::BarFolder(_) | What::Widget(Island::Apps)));
        self.turn_to(id, &w, at.monitor, if button { self.st.cfg.bar.several } else { Several::Next });
    }
    /// Even if Windows refuses a move, a click on another screen should not
    /// minimise the very window the user is asking to bring over.
    fn move_clicked(&self, h: isize, monitor: isize) -> bool {
        if self.run.hands_off || self.st.cfg.bar.open_on_screen != smooth_core::config::OpenOnScreen::All {
            return false;
        }
        let Some(id) = self.st.owner.get(&h) else { return false };
        let Some(w) = self.st.wins.iter().find(|w| w.hwnd == h) else { return false };
        if !self.st.route_launch(id, monitor) || wins::monitor_of(h) == monitor {
            return false;
        }
        if let Some(screen) = self.screen(monitor) {
            wins::move_to_monitor(w, &screen.m);
        }
        true
    }
    /// The same for some windows, front to back, and the picture they share.
    fn turn_to(&mut self, id: &str, w: &[isize], monitor: isize, several: Several) {
        let active = Some(self.st.active).filter(|h| w.contains(h) && !wins::minimized(*h));
        let click = app_click(w, active, several, wins::needs_answer, |h| self.move_clicked(h, monitor));
        if matches!(click, WindowClick::MinimizeGroup | WindowClick::RestoreGroupOrBring(_)) && !self.run.hands_off {
            let minimize = click == WindowClick::MinimizeGroup;
            self.end_peek();
            if let Some(ok) = self.minimized_groups.group(&self.st.windows_on(id, monitor), minimize) {
                self.close(false);
                self.poke(id, if minimize { Poke::Dip } else { Poke::Hop(STEP) });
                if !ok {
                    self.say(&self.st.app_name(id), tr("Windows did not allow it"));
                }
                return;
            }
        }
        match click {
            WindowClick::Minimize(target) => {
                self.close(false);
                self.poke(id, Poke::Dip);
                if !self.run.hands_off {
                    wins::minimize(target);
                }
            }
            WindowClick::MinimizeGroup => self.close(false),
            WindowClick::Bring(target) | WindowClick::RestoreGroupOrBring(target) => {
                self.activate_choice(target);
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
            }
        }
    }
    /// A click on something an app said: bring it forward. Unlike a click on its icon, this never puts it away.
    pub fn show(&mut self, id: &str) {
        // On whatever screen it is.
        let of = |mine: &dyn Fn(&str) -> bool| self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd).is_some_and(|o| mine(o))).map(|w| w.hwnd).collect::<Vec<_>>();
        let mut all = of(&|o| o == id);
        if all.is_empty() {
            // A browser does not say which of its profiles it was.
            all = of(&|o| smooth_core::tasks::is_profile(o, id));
        }
        self.bring(id, smooth_core::tasks::to_show(&all, self.st.active));
    }
    fn bring(&mut self, id: &str, window: Option<isize>) {
        let Some(w) = window else {
            return self.launch(id.to_string(), Launch::App);
        };
        self.activate_choice(w);
        self.close(false);
        self.poke(&self.st.icon_of(id, w), Poke::Hop(STEP));
    }
    fn launch(&mut self, id: String, how: Launch) {
        self.expect();
        self.close(false);
        self.starts(&id);
        let admin = how == Launch::Admin;
        let profile = if matches!(how, Launch::Bar(_)) { self.st.bar_profile(&id) } else { self.st.profile(&id) }.cloned();
        let (link, name) = (self.link.clone(), self.st.app_name(&id));
        let placement = match how {
            Launch::Bar(monitor) => self.expect_on(&id, monitor, true),
            Launch::Start(monitor) => self.expect_on(&id, monitor, false),
            _ => None,
        };
        // Keep the desktop shell's environment and privilege boundary, including
        // profile arguments and pinned shortcuts. Place only the resulting window.
        let target = if matches!(how, Launch::Bar(_)) { self.st.pin_file(&id).unwrap_or(&id).to_string() } else { id };
        util::thread("launch", move || {
            let opened = if let Some(p) = profile {
                let (program, args) = p.start();
                util::run(&program, &args, admin)
            } else {
                apps::launch(&target, admin)
            };
            if let Some(request) = placement {
                link.send(jobs::Msg::LaunchResult(request, opened, None));
            }
            if !opened && !admin {
                link.send(jobs::Msg::NotOpened(name));
            }
        });
    }
    /// Files were dropped on an app: it opens them.
    pub fn open_files(&mut self, id: String, files: Vec<String>, monitor: isize) {
        let placement = self.expect_on(&id, monitor, false);
        self.expect();
        self.close(false);
        self.starts(&id);
        let exe = self.st.wins.iter().find(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| w.exe.clone()).unwrap_or_default();
        let (link, name, profile) = (self.link.clone(), self.st.app_name(&id), self.st.bar_profile(&id).cloned());
        let target = self.st.pin_file(&id).unwrap_or(&id).to_string();
        util::thread("open", move || {
            let opened =
                if let Some((program, own)) = profile.map(|p| p.start()) { util::run(&program, &smooth_core::tasks::arguments(&own, &files), false) } else { apps::open_files(&target, &exe, &files) };
            if let Some(request) = placement {
                link.send(jobs::Msg::LaunchResult(request, opened, None));
            }
            if !opened {
                link.send(crate::jobs::Msg::NotOpened(name));
            }
        });
    }
    fn countdown(&mut self, secs: i64) {
        if self.st.cfg.home.timer_history && self.st.recent_timers.first() != Some(&secs) {
            self.st.recent_timers = timer_history(std::iter::once(secs).chain(self.st.recent_timers.iter().copied()));
            self.unsaved.recent_timers = true;
            self.after(Tick::Save, 500);
        }
        self.timer(Timer::new(secs, false));
    }
    fn clear_timer_alert(&mut self) {
        if self.st.toast.take_if(|t| matches!(t.to, To::Timer(..) | To::BreakDone)).is_some() {
            self.cancel(Tick::StopRing);
            audio::silence_ring();
            self.dirty |= topic::NOTES;
        }
    }
    fn timer(&mut self, t: Timer) {
        self.clear_timer_alert();
        if self.st.field == Some(Field::Timer) {
            self.set_field(None);
        }
        if t.focus && self.st.cfg.bar.auto_focus_layout {
            self.set(|c| c.bar.start_focus_layout());
        }
        self.st.timer = Some(t);
        self.timer_changed();
        if self.panel() == Some(&What::Start) {
            self.close(true);
        }
    }
    fn dismiss(&mut self, id: u64) {
        // Windows may have filed the message of a tray icon under a number of its own.
        let shown = self.st.toast.as_ref().map(|t| &t.note).filter(|n| n.id == 0 && id == 0);
        let filed = shown.and_then(|c| self.st.notes.iter().find(|n| n.windows_id().is_some() && self.st.same_message(c, n)));
        let remove = filed.map_or(id, |n| n.id);
        if remove != 0 {
            if let Some(windows) = self.st.remove_note(remove) {
                self.to.notes(notify::Cmd::Remove(windows));
            }
        }
        if self.st.reading().is_none() {
            self.st.reading_id = None;
        }
        if let Some(Toast { to: To::Timer(..) | To::BreakDone, .. }) = self.st.toast.take_if(|t| t.note.id == id) {
            self.cancel(Tick::StopRing);
            audio::silence_ring();
        }
        self.dirty |= topic::NOTES;
    }
    pub(crate) fn program_tray(&self, p: &stats::Process, expected: Option<tray::IconId>) -> Option<usize> {
        let index = self.live_tray(&p.exe, expected)?;
        stats::current_owner(p, tray::owner_pid(&self.st.tray[index])).then_some(index)
    }
    pub(crate) fn live_tray(&self, id: &str, expected: Option<tray::IconId>) -> Option<usize> {
        let index = self.st.app_tray_index(id).filter(|_| !self.run.hands_off)?;
        let icon = &self.st.tray[index];
        if expected.is_some_and(|e| icon.id() != e) || !tray::reachable(icon) {
            return None;
        }
        util::process_path(tray::owner_pid(icon))?.eq_ignore_ascii_case(&icon.owner_exe).then_some(index)
    }
    fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        if c != tray::Click::Left {
            self.tray_click = None;
            self.cancel(Tick::TrayClick);
        }
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i).cloned(), self.screen(at.monitor)) {
            // An open overflow panel may share the tray island's surface.
            let island = if at.slot == Slot::Bar(Island::Apps) { Island::Apps } else { Island::Tray };
            let edge = self.st.edge_for(at.monitor, island);
            let on_bar = screen.surface(at.slot).is_some_and(|s| s.what == What::Island(island));
            let point = tray_anchor((at.x, at.y), on_bar.then_some(edge), screen.ctx.h, crate::layout::band(&self.st, at.monitor, edge));
            let (x, y, place) = screen.on_desktop(point, at.from);
            // Some programs open their menu with the left button too.
            self.begin_tray_menu(screen.input, t.hwnd, tray::owner_pid(&t), c == tray::Click::Right);
            tray::click(&t, c, x, y, place);
        }
    }
    pub fn copy(&self, t: &str) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        clipboard::write(self.link_host(), &clipboard::Clip::Text(t.into()))
    }
    fn copy_code(&self, t: &str) -> bool {
        self.run.hands_off || clipboard::write_secret(self.link_host(), t)
    }
    /// Remember what was picked for what was typed.
    pub fn chose(&mut self, h: &Hit) {
        if let Some(what) = crate::search::habit(h) {
            let typed = self.st.draft(Field::Search).to_string();
            self.st.habits.learn(&typed, what, util::now());
            self.unsaved.habits = true;
            self.after(Tick::Save, 500);
        }
    }
    fn todos_changed(&mut self) {
        self.unsaved.todos = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    fn events_changed(&mut self) {
        self.st.refresh_year();
        self.unsaved.own = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::AGENDA;
    }

    fn end_section_edit(&mut self) {
        self.show_focus(None);
        self.st.edit_section = None;
        self.st.drafts.remove(&Field::SectionName);
        self.set_field(Some(Field::Search));
        self.dirty |= topic::SEARCH;
    }

    /// Change what is pinned in Start. From the first change on it has pins of its own.
    pub fn arrange(&mut self, f: impl FnOnce(&mut StartPins)) {
        let mut pins = self.st.start_pins();
        f(&mut pins);
        self.set(|c| c.bar.start_pins = Some(pins));
        if self.st.start_folder.is_some() && self.st.start_folder().is_none() {
            self.show_folder(None);
        }
    }
    /// Put an app of the bar into a folder, or make one of two apps. Whoever makes a folder may want to give it a name.
    pub fn group_on_bar(&mut self, app: &str, onto: &Tile, monitor: isize) {
        let exists = |id: &str| self.st.tasks.iter().any(|t| t.id == id);
        if !exists(app) || matches!(onto, Tile::App(id) if !exists(id)) {
            return;
        }
        let mut all = self.st.cfg.bar.folders.clone();
        let Some(id) = folders::group(&mut all, &mut self.st.order, app, onto, tr("New folder")) else { return };
        let fresh = self.st.bar_folder(id).is_none();
        self.regroup(all, monitor, Some(id));
        if fresh && self.st.bar_folder(id).is_some() {
            self.name_bar_folder(id, monitor);
        }
    }
    /// Other folders on the bar. What is in one is pinned.
    fn regroup(&mut self, all: Vec<Folder>, monitor: isize, target: Option<u32>) {
        let st = &self.st;
        let screen = st.pins_of(monitor).map(str::to_owned);
        let inside = |id: &String| target.is_some_and(|f| folders::holding(&all, id).is_some_and(|group| group.id == f));
        let pins = st.order.iter().filter(|o| st.pins_on(monitor).contains(o) || inside(o)).cloned().collect();
        let profiles: Vec<_> = st.order.iter().filter(|o| inside(o)).filter_map(|o| Some((o.clone(), st.profile(o)?.clone()))).collect();
        self.set(|c| {
            c.bar.set_pins(screen.as_deref(), pins);
            c.bar.folders = all;
            c.bar.profiles.extend(profiles);
        });
    }
    fn name_bar_folder(&mut self, id: u32, monitor: isize) {
        let w = What::BarFolder(id);
        if !self.is_open(&w, monitor) || self.soft {
            self.open(w, Some(monitor), None);
        }
        // Another name that is being typed is finished first.
        self.set_field(None);
        let Some(f) = self.st.bar_folder(id) else { return };
        let mut name = TextBox::new(&f.name);
        name.select_all();
        self.st.drafts.insert(Field::FolderName, name);
        self.st.naming = Some(id);
        self.set_field(Some(Field::FolderName));
    }
    pub fn show_folder(&mut self, id: Option<u32>) {
        self.show_focus(None);
        self.set_field(id.is_none().then_some(Field::Search));
        self.st.start_folder = id;
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.dirty |= topic::VIEW;
    }

    pub fn submit_run(&mut self, admin: bool) {
        let text = self.st.draft(Field::Run).trim().to_string();
        if text.is_empty() || self.composing() || self.panel() != Some(&What::Run) || self.run.hands_off {
            return;
        }
        let link = self.link.clone();
        let remember = self.st.cfg.general.run_key && !self.st.private_previews(self.st.monitor);
        let epoch = self.st.run_history.epoch;
        self.expect();
        self.close(false);
        util::thread("run", move || {
            if !apps::run_entry(&text, admin) {
                link.send(jobs::Msg::RunFinished(epoch, None));
            } else if remember {
                link.send(jobs::Msg::RunFinished(epoch, Some(text)));
            }
        });
    }

    /// Enter in a field, or the button next to it.
    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        let clear = |a: &mut App| {
            a.st.drafts.insert(f, TextBox::default());
            a.dirty |= topic::EDIT;
        };
        match f {
            Field::Search | Field::Filter | Field::Clips | Field::Emoji | Field::Find | Field::Font => {}
            Field::Run => self.submit_run(false),
            Field::FolderName => self.set_field(None),
            Field::AppName => {
                if self.composing() {
                    return;
                }
                if let Some(id) = self.st.edit_app.clone() {
                    let original = self.st.app_name(&id);
                    self.set(|c| c.search.rename(&id, &original, &text));
                    self.show_focus(None);
                    self.set_field(Some(Field::Search));
                }
            }
            Field::SectionName => {
                if text.is_empty() || self.composing() {
                    return;
                }
                if let Some(id) = self.st.edit_section {
                    let mut saved = None;
                    self.arrange(|pins| saved = pins.name_section(id, &text));
                    self.st.reveal_section = saved;
                    self.end_section_edit();
                }
            }
            Field::PresetName | Field::PresetVolume => {
                if self.composing() || self.st.preset_draft.is_none() {
                    return;
                }
                match self.st.preset_from_draft() {
                    Err(message) => self.st.preset_error = Some(message),
                    Ok(p) => {
                        self.show_focus(None);
                        self.set_field(None);
                        self.st.cancel_preset();
                        self.set(|c| c.quick.sound_presets.push(p));
                    }
                }
                self.dirty |= topic::VIEW;
            }
            Field::TodoEdit => {
                if !self.composing() && self.st.save_todo() {
                    self.show_focus(None);
                    self.set_field(None);
                    self.todos_changed();
                }
            }
            Field::Todo | Field::Agenda => {
                if self.composing() {
                    return;
                }
                let now = util::local_now();
                // On another day's page a day has to be named only to mean a different one.
                let page = if f == Field::Agenda { self.st.day } else { smooth_core::date::Date::of(now) };
                let Some(e) = quickadd::parse_at(&text, now, page) else { return };
                let day = e.day;
                match (f, e.minutes) {
                    (Field::Todo, None) => {
                        self.st.todos.push(Todo { text: e.title, done: false, day });
                        self.todos_changed();
                    }
                    (_, m) => {
                        self.st.own.push(OwnEvent { title: e.title, start: day.at(m.unwrap_or(0)), all_day: Some(m.is_none()) });
                        if m.is_some() && self.st.cfg.home.remind_minutes > 0 {
                            self.check_reminders();
                        }
                        self.events_changed();
                        if f == Field::Todo {
                            self.st.day = day;
                        }
                        self.written = Some(self.st.own.len() - 1);
                    }
                }
                clear(self);
            }
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text).filter(|_| !self.composing()) {
                    clear(self);
                    self.countdown(s);
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = self.st.wifi_ask.take() {
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, Some(self.st.draft(f).to_string())));
                }
                clear(self);
                self.st.wifi_show = false;
                self.set_field(None);
                self.dirty |= topic::VIEW;
            }
            Field::Town => {
                if let Some(t) = self.st.towns.first().cloned() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| c.weather.town = Some(t));
                }
            }
            Field::Calendar => {
                let from = text.trim().trim_matches('"').to_string();
                if let Some(url) = smooth_core::feeds::calendar(&from).or_else(|| smooth_core::feeds::calendar_file(&from)) {
                    clear(self);
                    self.set_field(None);
                    let colour = std::mem::take(&mut self.st.calendar_colour);
                    self.set(|c| c.feeds.subscribe(url, colour));
                } else if !from.is_empty() {
                    let path = from.contains('\\') || from.starts_with("file://") || (!from.contains("://") && from.contains('/'));
                    self.say(tr(if path { "There is no such file" } else { "Only addresses that start with https:// work" }), "");
                }
            }
            Field::Shortcut => {
                let path = text.trim_matches('"');
                if std::path::Path::new(path).is_absolute() && std::path::Path::new(path).exists() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.quick.shortcuts.iter().any(|p| p.eq_ignore_ascii_case(path)) && c.quick.shortcuts.len() < 4 {
                            c.quick.shortcuts.push(path.into());
                        }
                    });
                } else if !path.is_empty() {
                    self.say(tr("There is no such file"), "");
                }
            }
            Field::LimitOpen => {
                let Some(id) = self.st.edit_limit.clone() else { return };
                if self.composing() || !self.st.accounts.iter().any(|p| p.id == id) {
                    return;
                }
                let target = text.trim_matches('"');
                if !target.is_empty() && !can_open_limit(target) {
                    self.say(if target.contains("://") { tr("Only addresses that start with https:// work") } else { tr("There is no such file") }, r"https://… / C:\…\app.exe");
                    return;
                }
                self.set_field(None);
                self.st.edit_limit = None;
                self.st.drafts.remove(&f);
                self.set(|c| {
                    if target.is_empty() {
                        c.ai.open.remove(&id);
                    } else {
                        c.ai.open.insert(id, target.into());
                    }
                });
                self.dirty |= topic::VIEW;
            }
            Field::Limits => {
                let from = crate::jobs::limit_source(&text);
                if from.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if from.starts_with("https://") || std::path::Path::new(&from).is_file() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if crate::jobs::opencode_settings(from.as_ref()) {
                            c.ai.opencode = true;
                            c.ai.sources.retain(|s| *s != from);
                        }
                        if !c.ai.sources.contains(&from) {
                            c.ai.sources.push(from)
                        }
                    });
                } else if !from.is_empty() {
                    self.say(tr("There is no such file"), &from);
                }
            }
            Field::Name | Field::Words | Field::Accent | Field::BorderColour | Field::ShadowColour | Field::LyricColour | Field::Engine | Field::Github => self.set_field(None),
        }
    }
    /// Fields that hold a setting take effect when they are left.
    pub fn commit_field(&mut self) {
        let Some(f) = self.st.field else { return };
        let t = self.st.draft(f).trim().to_string();
        match f {
            Field::FolderName if self.st.naming.is_some() => {
                let id = self.st.naming.take();
                self.set(|c| {
                    if let Some(f) = c.bar.folders.iter_mut().find(|f| Some(f.id) == id && !t.is_empty()) {
                        f.name = t;
                    }
                });
            }
            Field::FolderName => {
                if let Some(id) = self.st.start_folder().map(|f| f.id) {
                    self.arrange(|p| p.rename(id, &t));
                }
            }
            Field::Name => self.set(|c| c.general.name = t),
            Field::Words => self.set(|c| c.pill.words = t),
            Field::Accent | Field::BorderColour | Field::ShadowColour | Field::LyricColour => {
                let digits = t.strip_prefix('#').unwrap_or(&t);
                let colour = smooth_core::color::Color::parse(digits).filter(|_| digits.bytes().all(|b| b.is_ascii_hexdigit()));
                if t.is_empty() || colour.is_some() {
                    let hex = colour.map(|c| c.hex()).unwrap_or_default();
                    if f == Field::BorderColour {
                        self.set(|c| c.look.border_colour = hex);
                    } else if f == Field::ShadowColour {
                        self.set(|c| c.look.shadow_colour = hex);
                    } else if f == Field::LyricColour {
                        self.set(|c| c.pill.lyric_colour = hex);
                    } else if !hex.is_empty() || self.st.cfg.look.accent != "windows" {
                        // Windows and Automatic both have an empty field. Focusing it alone changes nothing.
                        self.set(|c| c.look.accent = hex);
                    }
                } else if f == Field::BorderColour {
                    self.say(tr("Border colour"), tr("Enter #RRGGBB or clear to use the accent"));
                } else if f == Field::ShadowColour {
                    self.say(tr("Shadow colour"), tr("Enter #RRGGBB or clear to use black"));
                } else if f == Field::LyricColour {
                    self.say(tr("Lyric colour"), tr("Enter #RRGGBB or clear for normal text"));
                } else {
                    self.say(tr("Custom colour"), tr("Enter #RRGGBB or clear to follow the wallpaper"));
                }
                self.st.sync_accent();
            }
            Field::Engine => {
                let own = if t.is_empty() || t.contains("://") { t } else { format!("https://{t}") };
                self.set(|c| c.search.own = own)
            }
            Field::Github => {
                let name = feeds::github_user(&t).to_string();
                self.set(|c| c.feeds.github = name)
            }
            _ => {}
        }
    }

    /// The colour under the pointer, and the click that takes it.
    pub fn picked(&mut self, p: Option<(smooth_core::color::Color, i32, i32, bool)>) {
        self.shown.picker = None;
        self.dirty |= topic::VIEW;
        let Some((c, x, y, taken)) = p else { return };
        let hex = c.hex();
        if taken {
            self.copy(&hex);
            // Our own copies do not come by like those of others.
            if self.st.cfg.feeds.clipboard {
                self.keep(StashKind::Text(hex.clone()));
            }
            self.say(tr("Copied"), &hex);
        } else {
            self.cursor_tip(hex, x, y);
        }
    }

    /// To-dos ticked off before today have done their duty.
    pub fn tidy(&mut self) {
        let today = self.st.today();
        self.st.todos.retain(|t| !(t.done && t.day < today));
        let old = self.st.now - 90 * 86400;
        self.st.own.retain(|e| e.start > old);
    }
}
