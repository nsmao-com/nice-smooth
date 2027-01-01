//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::config::{AtRest, Bar, Config, DateShows, Engine, FileOrder, HotAction, Island};
use smooth_core::folders;
use smooth_core::i18n::tr;
use smooth_core::jumps;
use smooth_core::removal::{self, Remove};
use smooth_core::start::{Folder, Tile};
use smooth_core::stash::StashKind;
use smooth_core::{rect, Rect};
use smooth_platform::stats::{may_end, Process};
use smooth_platform::util;

struct Item {
    picture: Option<String>,
    key: Option<char>,
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
}
pub(crate) const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';
/// And one below it that says more.
const NOTE: char = '\u{1}';
const NOTE_H: f32 = 22.0;
/// Leaves the place of the icon empty.
const NONE: char = '\0';

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}
pub fn ending(st: &State, p: &Process) -> String {
    tr("End {}?").replace("{}", &st.app_name(&p.exe))
}
/// What can be done with a program from a list of the hungriest: nothing with most of what belongs to Windows.
pub fn program(p: &Process) -> Option<(Act, Act)> {
    if !p.exe.contains('\\') {
        return None;
    }
    let secondary = Act::Open(What::Menu(Menu::Program(p.clone())));
    let primary = if p.window { Act::SwitchProgram(p.clone()) } else { secondary.clone() };
    Some((primary, secondary))
}
fn font_items(st: &State) -> Vec<Option<Item>> {
    let now = st.cfg.look.font.as_str();
    let query = st.draft(Field::Font).trim().to_lowercase();
    let line = |name: &str, label: &str, selected: bool| {
        let chosen = name.to_string();
        let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| c.look.font = chosen.clone()));
        Some(Item { picture: None, key: None, glyph: if selected { g::CHECK } else { NONE }, label: label.into(), act, bad: false })
    };
    let mut rows = vec![];
    if query.is_empty() {
        rows.push(line("", tr("Like Windows"), now.is_empty()));
        // Keep the configured font visible even when it was uninstalled.
        if !now.is_empty() {
            rows.push(line(now, now, true));
        }
        if !st.fonts.is_empty() {
            rows.push(None);
        }
    }
    let words: Vec<_> = query.split_whitespace().collect();
    let reading = smooth_core::search::Reading::new(&query);
    let mut matches = vec![];
    for f in &st.fonts {
        let selected = !now.is_empty() && f.names().any(|name| name.eq_ignore_ascii_case(now));
        if query.is_empty() {
            if !selected {
                rows.push(line(&f.name, &f.name, false));
            }
            continue;
        }
        // Prefer the exact family even when the query used a different language.
        let rank = f
            .names()
            .filter_map(|name| {
                let name = name.to_lowercase();
                if name == query {
                    Some(0)
                } else if name.starts_with(&query) {
                    Some(1)
                } else if words.iter().all(|word| name.contains(word)) {
                    Some(2)
                } else {
                    reading.as_ref()?.score(&name).map(|_| 3)
                }
            })
            .min();
        if let Some(rank) = rank {
            matches.push((rank, line(&f.name, &f.name, selected)));
        }
    }
    matches.sort_by_key(|m| m.0);
    rows.extend(matches.into_iter().map(|m| m.1));
    rows
}

pub fn first_font(st: &State) -> Option<Act> {
    if st.draft(Field::Font).trim().is_empty() {
        return None;
    }
    font_items(st).into_iter().flatten().next().map(|i| i.act)
}

fn i(glyph: char, label: &str, act: Act) -> Option<Item> {
    Some(Item { picture: None, key: None, glyph, label: label.into(), act, bad: false })
}

fn icon_options(v: &mut Vec<Option<Item>>, st: &State, id: &str) {
    v.push(i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.into())));
    if st.cfg.bar.icons.contains_key(id) {
        v.push(i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.into())));
    }
}

fn configure(island: Island) -> Option<Item> {
    let label = tr("Configure {}").replace("{}", super::settings::island_name(island));
    i(g::SLIDERS, &label, Act::Configure(island))
}

fn group_action(tile: Tile) -> Option<Item> {
    i(g::APPS, tr("Move to group"), Act::Open(What::Menu(Menu::StartSections(tile))))
}

fn section_choices(tile: &Tile, groups: &[smooth_core::start::Section]) -> Vec<Option<Item>> {
    let mut items = Vec::with_capacity(groups.len() + usize::from(groups.len() > 1));
    for (idx, group) in groups.iter().enumerate() {
        if idx == 1 && groups[0].id == 0 {
            items.push(None);
        }
        let label = if group.id == 0 { tr("Pinned") } else { &group.name };
        items.push(i(g::APPS, label, Act::PlaceSection(tile.clone(), group.id)));
    }
    items
}

pub(super) fn visibility(id: &str, show: bool) -> Act {
    let id = id.to_owned();
    Act::Set(std::rc::Rc::new(move |c: &mut Config| {
        if show {
            c.search.hidden.retain(|x| *x != id);
        } else if !c.search.hidden.contains(&id) {
            c.search.hidden.push(id.clone());
        }
    }))
}

fn mute(st: &State, id: &str) -> Option<Item> {
    i(if st.sender_muted(id) { g::CHECK } else { NONE }, tr("Mute notifications"), st.toggle_mute(id))
}

/// The same operations as a drag, also available with the keyboard.
fn grouping(st: &State, id: &str, monitor: isize) -> Vec<(char, String, Act)> {
    let all = &st.cfg.bar.folders;
    if folders::holding(all, id).is_some() {
        return vec![(g::BACK, tr("Move out of folder").into(), Act::BarOut(id.into()))];
    }
    let row = st.buttons_on(monitor);
    let Some(at) = row.iter().position(|t| t.id == id) else { return vec![] };
    let into = |f: &Folder| (g::FOLDER, tr("Move to {}").replacen("{}", &f.name, 1), Act::BarGroup(id.into(), Tile::Folder(f.id)));
    let mut v: Vec<_> = all.iter().map(into).collect();
    let next = row[at + 1..].iter().chain(row[..at].iter().rev()).find(|t| folders::of_key(&t.id).is_none());
    if let Some(t) = next {
        v.push((g::ADD, tr("New folder with {}").replacen("{}", &st.app_name(&t.id), 1), Act::BarGroup(id.into(), Tile::App(t.id.clone()))));
    }
    v
}

fn items(st: &State, ctx: Ctx, m: &Menu) -> Vec<Option<Item>> {
    let bad = |glyph, label: &str, act| Some(Item { picture: None, key: None, glyph, label: label.into(), act, bad: true });
    let says = |glyph, label| Some(Item { picture: None, key: None, glyph, label, act: Act::None, bad: false });
    match m {
        Menu::Notice(id) => vec![mute(st, id), i(g::SETTINGS, tr("Notifications"), Act::Open(What::Settings(Page::Alerts)))],
        Menu::App(id) => {
            let pinned = st.pins_on(ctx.monitor).contains(id);
            let windows = st.windows_on(id, ctx.monitor).len();
            let open = windows > 0;
            let game = smooth_core::tasks::launcher_link(id);
            let mut v = vec![];
            // Above the rest, as on the taskbar of Windows. The other lines need about 400 pixels.
            let groups = grouping(st, id, ctx.monitor);
            let most = (((ctx.h - 480.0) / ROW) as usize).saturating_sub(groups.len()).clamp(3, 12);
            let jumps = if !st.cfg.bar.jumps || st.private_previews(ctx.monitor) { &[][..] } else { &st.jumps[..] };
            for group in jumps::fit(jumps, most, &["New window", tr("New window")]) {
                let glyph = if group.title.is_empty() { g::RIGHT } else { g::CLOCK };
                let title = if group.title.trim().is_empty() { tr("Tasks") } else { &group.title };
                v.push(i(QUESTION, title, Act::None));
                v.extend(group.jumps.into_iter().map(|j| Some(Item { picture: j.picture(), key: None, glyph, label: j.label, act: Act::Jump(j.exe, j.args), bad: false })));
                v.push(None);
            }
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::NewWindow(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if windows > 1 {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            if let Some(icon) = st.app_menu_tray {
                v.push(i(g::MORE, tr("Tray menu"), Act::AppTrayMenu(id.clone(), icon)));
            }
            v.push(None);
            v.push(if pinned { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            if pinned && !st.pin_screens().is_empty() {
                v.push(i(g::SCREEN, tr("Move to screen…"), Act::Open(What::Menu(Menu::PinTo(id.clone())))));
            }
            v.extend(groups.into_iter().map(|(glyph, label, act)| i(glyph, &label, act)));
            icon_options(&mut v, st, id);
            if !id.is_empty() {
                v.push(mute(st, id));
            }
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                if let Some((target, single)) = st.app_menu_target {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone(), target, single)));
                }
                // Last, where Windows has it.
                v.push(i(g::CLOSE, if windows > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
            }
            v
        }
        Menu::PinTo(id) => st
            .pin_screens()
            .into_iter()
            .map(|d| if st.pins_of(d.monitor) == st.pins_of(ctx.monitor) { i(g::CHECK, &d.name, Act::None) } else { i(NONE, &d.name, Act::MovePin(id.clone(), ctx.monitor, d.monitor)) })
            .collect(),
        Menu::One(id, window) => {
            let mut v = items(st, ctx, &Menu::App(id.clone()));
            if st.windows_on(id, ctx.monitor).len() > 1 {
                v.push(i(g::CLOSE, tr("Close window"), Act::CloseWindow(*window)));
            }
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            let start = st.start_pins();
            let tile = Tile::App(id.clone());
            if start.sections().len() > 1 && start.tiles(None).is_some_and(|tiles| tiles.contains(&tile)) {
                v.push(group_action(tile));
            }
            if let Some(f) = st.start_folder().filter(|f| f.apps.contains(id)) {
                v.push(i(g::BACK, tr("Move out of folder"), Act::MoveOut(f.id, id.clone())));
            } else if let Some(next) = start.neighbour(id) {
                // What dragging does, for the keyboard.
                v.extend(start.folders().take(4).map(|f| i(g::FOLDER, &tr("Move to {}").replacen("{}", &f.name, 1), Act::Group(id.clone(), Tile::Folder(f.id)))));
                v.push(i(g::ADD, &tr("New folder with {}").replacen("{}", &st.start_name(next), 1), Act::Group(id.clone(), Tile::App(next.into()))));
            }
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.push(i(g::EDIT, tr("Rename"), Act::RenameApp(id.clone())));
            if st.cfg.search.aliases.contains_key(id) {
                v.push(i(g::RESTART, tr("Original name"), Act::ResetName(id.clone())));
            }
            icon_options(&mut v, st, id);
            if st.app(id).is_some_and(|a| a.can_edit_shortcut()) {
                v.push(i(g::SETTINGS, tr("Shortcut properties…"), Act::ShortcutProperties(id.clone())));
            }
            if st.cfg.search.hidden.contains(id) {
                v.push(i(g::APPS, tr("Show again"), visibility(id, true)));
            } else if st.cfg.search.all_apps && st.app(id).is_some_and(|a| !a.uninstall_only) {
                v.push(i(g::HIDE, tr("Hide from All apps"), visibility(id, false)));
            }
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Letters => vec![],
        Menu::HiddenApps => st.cfg.search.hidden.iter().map(|id| i(g::APPS, &tr("Show {} again").replacen("{}", &st.start_name(id), 1), visibility(id, true))).collect(),
        Menu::StartSections(tile) => section_choices(tile, &st.start_pins().sections()),
        Menu::BarFolder(id) => {
            vec![i(g::FOLDER, tr("Open folder"), Act::Open(What::BarFolder(*id))), i(g::EDIT, tr("Rename"), Act::NameBarFolder(*id)), i(g::APPS, tr("Ungroup"), Act::BarUngroup(*id))]
        }
        Menu::StartFolder(id) => {
            let mut v = vec![i(g::FOLDER, tr("Open folder"), Act::StartTile(Tile::Folder(*id))), i(g::EDIT, tr("Rename"), Act::EditFolder(*id))];
            if st.start_pins().sections().len() > 1 {
                v.push(group_action(Tile::Folder(*id)));
            }
            v.push(i(g::APPS, tr("Ungroup"), Act::Ungroup(*id)));
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { picture: None, key: None, glyph: QUESTION, label: question(st, id), act: Act::None, bad: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::Program(p) => {
            let mut v = Vec::new();
            if p.window {
                v.push(i(g::WINDOW, tr("Switch windows"), Act::SwitchProgram(p.clone())));
            }
            if let Some(icon) = st.app_menu_tray {
                v.push(i(g::MORE, tr("Tray menu"), Act::ProgramTray(p.clone(), icon)));
            }
            v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.exe.clone())));
            if may_end(p) {
                v.extend([None, bad(g::STOP, tr("End task"), Act::Open(What::Menu(Menu::End(p.clone()))))]);
            }
            v
        }
        Menu::Reset(p) => {
            let (what, keys) = super::settings::reset(*p);
            let does = Act::Set(std::rc::Rc::new(move |c| *c = c.reset(&keys)));
            vec![says(QUESTION, what.into()), says(NOTE, tr("What you pinned, hid or named stays").into()), None, bad(g::RESTART, tr("Reset"), does), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::End(p) => {
            let lost = says(NOTE, tr("What is not saved in it is lost").into());
            vec![says(QUESTION, ending(st, p)), lost, None, bad(g::STOP, tr("End task"), Act::EndProgram(p.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))];
            // The search finds files that are on no list.
            if st.recent.iter().any(|r| r.1.eq_ignore_ascii_case(path)) {
                v.extend([None, i(g::CLOSE, tr("Remove from the list"), Act::Unlist(path.clone()))]);
            }
            v
        }
        Menu::KeepVisible(key) => {
            let bar = &st.cfg.bar;
            let mut v = vec![];
            let kept = if let Some(k) = key {
                let local = bar.screens.get(k).and_then(|s| s.keep_visible.as_deref());
                for (label, value) in [(tr("Automatic"), None), (tr("Off"), Some(Vec::new()))] {
                    let k = k.clone();
                    let mark = if local == value.as_deref() { g::CHECK } else { NONE };
                    v.push(i(mark, label, Act::Set(std::rc::Rc::new(move |c: &mut Config| c.bar.on_screen(&k, |s| s.keep_visible = value.clone())))));
                }
                v.push(None);
                bar.kept_on(k)
            } else {
                &bar.keep_visible
            };
            let enabled = bar.islands().filter(|i| key.as_ref().is_none_or(|k| bar.is_on(*i, k)));
            let disabled = kept.iter().copied().filter(|i| key.is_none() && bar.zone(*i).is_none());
            for island in enabled.chain(disabled) {
                let key = key.clone();
                v.push(i(
                    if kept.contains(&island) { g::CHECK } else { NONE },
                    super::settings::island_name(island),
                    Act::Set(std::rc::Rc::new(move |c: &mut Config| c.bar.toggle_keep_on(key.as_deref(), island))),
                ));
            }
            v
        }
        Menu::Bar | Menu::BarIsland(_) => {
            let mut v = vec![];
            if st.update.newer().is_some() {
                v = vec![i(g::DOWNLOAD, tr("Update Smooth"), Act::Open(What::Update)), None];
            }
            if !super::bar::opens_quick(st) {
                v.extend([i(g::WIFI[4], tr("Quick settings"), Act::Open(What::Quick(Quick::Main))), None]);
            }
            if let Menu::BarIsland(island) = m {
                if *island != Island::AppMenu {
                    v.push(configure(*island));
                }
                if let Some((page, group, label)) = super::settings::island_settings(*island) {
                    let action = Act::OpenSettingsGroup(page, group);
                    v.push(i(g::SETTINGS, label, action));
                }
                if !st.cfg.bar.split {
                    let island = *island;
                    let screen = st.key(ctx.monitor);
                    let key = st.cfg.bar.screens.get(screen).and_then(|s| s.keep_visible.as_ref()).map(|_| screen.to_owned());
                    v.push(i(
                        if st.cfg.bar.kept_on(screen).contains(&island) { g::CHECK } else { NONE },
                        tr("Keep visible when hidden"),
                        Act::Set(std::rc::Rc::new(move |c: &mut Config| c.bar.toggle_keep_on(key.as_deref(), island))),
                    ));
                }
            }
            v.extend([
                i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))),
                i(g::ISLANDS, tr("What is on the bar"), Act::Open(What::Settings(Page::Islands))),
                i(g::PICTURE, tr("Wallpaper"), Act::Open(What::Widget(Island::Wallpaper))),
                i(g::SCREEN, tr("Toggle desktop icons"), Act::ToggleDesktopIcons),
                i(if st.cfg.bar.focus_layout { g::CHECK } else { NONE }, tr("Focus layout"), Act::Set(std::rc::Rc::new(|c: &mut Config| c.bar.select_layout(!c.bar.focus_layout)))),
                None,
                i(g::APPS, tr("Processes"), Act::Open(What::Processes)),
                i(g::SPEED, tr("Task Manager"), Act::Url(smooth_platform::util::system("taskmgr.exe"))),
                i(g::RESTART, tr("Restart Explorer"), Act::RestartExplorer),
                None,
                i(g::CLOSE, tr("Quit"), Act::Quit),
            ]);
            v
        }
        Menu::Language => {
            let now = st.cfg.general.language.as_str();
            let line = |code: &str, label: &str| {
                let chosen = code.to_string();
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| c.general.language = chosen.clone()));
                i(if now == code { g::CHECK } else { NONE }, label, act)
            };
            let mut v = vec![line(smooth_core::i18n::AUTO, tr("Auto"))];
            v.extend(smooth_core::i18n::locales().iter().map(|l| line(l.code, l.name())));
            v
        }
        Menu::Fonts => font_items(st),
        Menu::OutputRule => {
            let item = |id: &str, label: &str| {
                let selected = st.cfg.pill.return_from == id;
                let id = id.to_string();
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| c.pill.return_from.clone_from(&id)));
                i(if selected { g::CHECK } else { NONE }, label, act)
            };
            std::iter::once(item("", tr("Off"))).chain(st.sound.devices.iter().map(|d| item(&d.id, &d.name))).collect()
        }
        Menu::PreviewOrder => super::settings::preview_orders(&st.cfg)
            .into_iter()
            .map(|(label, to, selected)| {
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| c.bar.preview_order = to));
                i(if selected { g::CHECK } else { NONE }, label, act)
            })
            .collect(),
        Menu::StartSize => super::settings::start_sizes(&st.cfg)
            .into_iter()
            .map(|(label, size, fixed, selected)| {
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| (c.search.start_size, c.search.fixed_start) = (size, fixed)));
                i(if selected { g::CHECK } else { NONE }, label, act)
            })
            .collect(),
        Menu::StartAt => super::settings::start_places(&st.cfg)
            .map(|(label, to, selected)| {
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| c.search.start_at = to));
                i(if selected { g::CHECK } else { NONE }, label, act)
            })
            .collect(),
        Menu::Timers => {
            st.recent_timers.iter().map(|&secs| i(g::TIMER, &smooth_core::i18n::exact(secs), Act::Timer(secs))).chain([None, bad(g::DELETE, tr("Clear timer history"), Act::ClearTimers)]).collect()
        }
        Menu::HotCorner(screen, n) => {
            let now = st.cfg.bar.corner_setting(screen.as_deref(), *n);
            screen
                .is_some()
                .then_some(None)
                .into_iter()
                .chain(HotAction::ALL.iter().copied().map(Some))
                .map(|v| {
                    let label = match v {
                        Some(action) => super::settings::hot_name(action),
                        None => tr("Automatic"),
                    };
                    let k = screen.clone();
                    let idx = *n;
                    i(if now == v { g::CHECK } else { NONE }, label, Act::Set(std::rc::Rc::new(move |c: &mut Config| c.bar.set_corner(k.as_deref(), idx, v))))
                })
                .collect()
        }
        Menu::StyleIsland => smooth_core::config::Island::ALL.iter().map(|&k| i(if k == st.style_island { g::CHECK } else { NONE }, super::settings::island_name(k), Act::StyleIsland(k))).collect(),
        Menu::FileOrder => FileOrder::ALL
            .iter()
            .copied()
            .map(|e| i(if st.cfg.search.file_order == e { g::CHECK } else { NONE }, super::settings::file_order_label(e), Act::Set(std::rc::Rc::new(move |c: &mut Config| c.search.file_order = e))))
            .collect(),
        Menu::Engine => {
            let now = st.cfg.search.engine;
            let line = |e: Engine, label: &str| i(if now == e { g::CHECK } else { NONE }, label, Act::Set(std::rc::Rc::new(move |c: &mut Config| c.search.engine = e)));
            Engine::KNOWN.iter().map(|k| line(k.0, k.1)).chain([None, line(Engine::Own, tr("Another one"))]).collect()
        }
        Menu::System => {
            use smooth_core::config::StartButton;
            let hot = |key, glyph, label: &str, act| Some(Item { picture: None, key: Some(key), glyph, label: label.into(), act, bad: false });
            let tools = [
                ('P', "Installed apps"),
                ('O', "Power options"),
                ('V', "Event Viewer"),
                ('Y', "About this PC"),
                ('M', "Device Manager"),
                ('W', "Network connections"),
                ('K', "Disk Management"),
                ('G', "Computer Management"),
            ];
            let mut v: Vec<_> = tools.into_iter().filter_map(|(key, name)| search::tool(name).map(|(g, l, a)| hot(key, g, l, a))).collect();
            v.extend([hot('I', g::CODE, tr("Terminal"), Act::Terminal(false)), hot('A', g::SHIELD, tr("Terminal (Admin)"), Act::Terminal(true)), None]);
            if st.cfg.bar.start_button != StartButton::Hidden {
                v.push(hot('C', g::PICTURE, tr("Change icon…"), Act::ChooseIcon(super::bar::START.into())));
                if matches!(st.cfg.bar.start_button, StartButton::Picture | StartButton::Squares) || st.cfg.bar.icons.contains_key(super::bar::START) {
                    v.push(hot('B', g::RESTART, tr("Original icon"), Act::ResetIcon(super::bar::START.into())));
                }
                v.push(None);
            }
            v.extend([
                hot('T', g::SPEED, tr("Task Manager"), Act::Url(util::system("taskmgr.exe"))),
                hot('N', g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
                hot('E', g::FOLDER, tr("File Explorer"), Act::Url(util::files())),
                hot('S', g::SEARCH, tr("Search"), Act::Open(What::Start)),
                hot('R', g::WINDOW, tr("Run"), Act::RunDialog),
                None,
                hot('U', g::POWER, tr("Shut down or sign out"), Act::Open(What::Menu(Menu::Power))),
                hot('D', g::HIDE, tr("Show desktop"), Act::ShowDesktop),
            ]);
            v
        }
        Menu::AlertScreen => st.notice_choices().into_iter().map(|(label, selected, act)| i(if selected { g::CHECK } else { NONE }, &label, act)).collect(),
        Menu::Screens => {
            let now = st.only().map(|d| &d.key);
            let line = |key: Option<&String>, label: &str| i(if now == key { g::CHECK } else { NONE }, label, Act::Only(key.cloned()));
            [line(None, tr("All screens"))].into_iter().chain(st.choice().iter().map(|d| line(Some(&d.key), &d.name))).collect()
        }
        Menu::Meters => {
            let current = st.cfg.bar.meter_mode();
            super::settings::meter_modes()
                .map(|(mode, label)| {
                    let act = Act::Set(std::rc::Rc::new(move |c| {
                        c.bar.combine = mode.is_none();
                        if let Some(m) = mode {
                            c.bar.meters = m;
                        }
                    }));
                    i(if current == mode { g::CHECK } else { NONE }, label, act)
                })
                .into()
        }
        Menu::WorldClock(index) => {
            let index = *index;
            let slots = &st.cfg.status.world;
            let mut zones: Vec<_> = smooth_platform::world::zones()
                .into_iter()
                .filter(|key| !slots.iter().enumerate().any(|(n, other)| n != index && other == key))
                .map(|key| (smooth_platform::world::label(key), key))
                .collect();
            zones.sort_unstable();
            zones.insert(0, (tr("Off").to_owned(), ""));
            zones
                .into_iter()
                .map(|(label, key)| {
                    let set = Act::Set(std::rc::Rc::new(move |c| c.status.world[index] = key.into()));
                    i(if slots[index] == key { g::CHECK } else { NONE }, &label, set)
                })
                .collect()
        }
        Menu::Date => {
            let line = |d: DateShows| {
                let act = Act::Set(std::rc::Rc::new(move |c: &mut smooth_core::config::Config| c.status.date = d));
                i(if st.cfg.status.date == d { g::CHECK } else { NONE }, &super::settings::date_name(st, d), act)
            };
            DateShows::ALL.iter().map(|d| line(*d)).collect()
        }
        Menu::Keyboard => {
            let now = &st.keyboard;
            let mut v: Vec<_> = now.layouts.iter().map(|l| i(if l.choice() == now.current { g::CHECK } else { NONE }, &l.name, Act::Keyboard(l.choice()))).collect();
            v.extend([None, i(g::SETTINGS, tr("Language settings"), Act::Url("ms-settings:regionlanguage".into()))]);
            v
        }
        Menu::AtRest => {
            let now = st.cfg.pill.at_rest;
            let line = |(which, label): (AtRest, &str)| i(if now == which { g::CHECK } else { NONE }, label, Act::Set(std::rc::Rc::new(move |c| c.pill.at_rest = which)));
            super::settings::at_rest().map(line).into()
        }
        Menu::Desktops => {
            let desks = &st.desks;
            let mut v: Vec<_> = (0..desks.all.len()).map(|n| i(if n == desks.shown { g::CHECK } else { NONE }, &super::bar::desk_name(st, n), Act::Desktop(n))).collect();
            v.extend([None, i(g::ADD, tr("New desktop"), Act::NewDesktop)]);
            if desks.all.len() > 1 {
                v.push(i(g::CLOSE, tr("Close desktop"), Act::CloseDesktop));
            }
            v.extend([i(g::TASK_VIEW, tr("Task View"), Act::TaskView), None, configure(Island::Desktops), i(g::ISLANDS, tr("What is on the bar"), Act::Open(What::Settings(Page::Islands)))]);
            v
        }
        Menu::Drive if st.cfg.bar.disk == smooth_core::config::DiskShows::Temperature => super::bar::temperature_choices(st)
            .into_iter()
            .map(|(to, name)| {
                let mark = if st.cfg.bar.temperature_drive == to { g::CHECK } else { NONE };
                i(mark, &name, Act::Set(std::rc::Rc::new(move |c| c.bar.temperature_drive = to.clone())))
            })
            .collect(),
        Menu::Drive => {
            let bar = &st.cfg.bar;
            let line = |to: String, label: &str, now| i(if now { g::CHECK } else { NONE }, label, Act::Set(std::rc::Rc::new(move |c| c.bar.drive = to.clone())));
            let shown = bar.drives(&st.stats.disks, |d| d.letter);
            let all = bar.drive == Bar::ALL_DRIVES;
            let mut v: Vec<_> = st.stats.disks.iter().map(|d| line(d.letter.into(), &d.name(), !all && shown.contains(d))).collect();
            v.push(line(Bar::ALL_DRIVES.into(), tr("All together"), all));
            v
        }
        Menu::RecycleBin => {
            vec![i(g::FOLDER, tr("Open"), Act::Url(super::bar::BIN.into())), configure(Island::RecycleBin), None, bad(g::DELETE, tr("Empty Recycle Bin"), Act::EmptyRecycleBin)]
        }
        Menu::Route(id) => {
            let mut items = vec![says(QUESTION, id.clone())];
            for action in ["codex", "claude", "order", "smart", "usage", "fast", "cheap"] {
                if action == "order" {
                    if !id.starts_with("group/") {
                        break;
                    }
                    items.push(None);
                }
                let label = super::settings::route_name(action);
                items.push(i(if matches!(action, "claude" | "codex") { g::BOLT } else { g::SETTINGS }, label, Act::Open(What::Menu(Menu::ConfirmRoute(id.clone(), action.into())))));
            }
            items
        }
        Menu::ConfirmRoute(id, action) => {
            let name = super::settings::route_name(action);
            let title = if matches!(action.as_str(), "claude" | "codex") { format!("{name} → {id}?") } else { format!("{id} → {name}?") };
            vec![says(QUESTION, title), None, i(g::CHECK, tr("Apply"), Act::ApplyRoute(id.clone(), action.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::AiDetail => {
            super::settings::details().into_iter().map(|(label, to)| i(if st.cfg.ai.detail == to { g::CHECK } else { NONE }, label, Act::Set(std::rc::Rc::new(move |c| c.ai.detail = to)))).collect()
        }
        Menu::GraphicsCard => {
            let now = &st.cfg.bar.graphics_card;
            let line = |name: &str, label: &str| {
                let to = name.to_string();
                i(if now == name { g::CHECK } else { NONE }, label, Act::Set(std::rc::Rc::new(move |c| c.bar.graphics_card = to.clone())))
            };
            let names: std::collections::BTreeSet<_> = st.stats.gpus.iter().map(|g| g.name.as_str()).collect();
            std::iter::once(line("", tr("Automatic"))).chain(names.into_iter().map(|name| line(name, name))).collect()
        }
        Menu::Adapter => {
            let now = &st.cfg.bar.adapter;
            let line = |id: &str, label: &str| {
                let to = id.to_string();
                i(if now == id { g::CHECK } else { NONE }, label, Act::Set(std::rc::Rc::new(move |c| c.bar.adapter = to.clone())))
            };
            std::iter::once(line("", tr("Automatic"))).chain(st.adapters.iter().map(|a| line(&a.id, &a.name))).collect()
        }
        Menu::Power | Menu::PowerKeys => {
            let mut v = vec![i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)), i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep))];
            if st.can_hibernate {
                v.push(i(g::HIBERNATE, tr("Hibernate"), Act::Session(Session::Hibernate)));
            }
            v.extend([
                i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
                None,
                i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
                i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
            ]);
            if *m == Menu::PowerKeys {
                for item in v.iter_mut().flatten() {
                    if let Act::Session(s) = item.act {
                        item.key = match s {
                            Session::Lock => None,
                            Session::Sleep => Some('S'),
                            Session::Hibernate => Some('H'),
                            Session::SignOut => Some('I'),
                            Session::Restart => Some('R'),
                            Session::ShutDown => Some('U'),
                        };
                    }
                }
            }
            v
        }
        Menu::Tray(target, key) => {
            let pinned = st.cfg.bar.tray_pins.contains(key);
            let (glyph, label) = if pinned { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = vec![i(glyph, label, super::quick::toggle_pin(key.clone())), i(g::HIDE, tr("Hide this icon"), super::quick::toggle_hidden(key.clone()))];
            if pinned {
                let label = super::quick::text_action(st.cfg.bar.tray_text.contains(key));
                rows.push(i(g::TEXT, label, super::quick::toggle_text(key.clone())));
            }
            if let Some((id, task)) = target {
                rows.push(bad(g::STOP, tr("End task"), Act::EndProcess(*id, *task)));
            }
            rows
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.color().is_some() => v.extend(x.color().into_iter().flat_map(|c| [c.css_rgb(), c.css_hsl()]).map(|t| i(g::COPY, &t, Act::Copy(t.clone())))),
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))]);
                    if st.reads == Some(true) {
                        v.push(i(g::TEXT, tr("Copy the text in it"), Act::Words(p.clone())));
                    }
                    v.push(i(g::QR, tr("Read QR code"), Act::ReadQr(*id)));
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            v
        }
    }
}

/// The letters stand in rows, so that they are close to each other.
const LETTER: f32 = 38.0;
const LETTERS: usize = 7;

fn letters(ui: &mut Ui) {
    let mut a = ui.p.area().inset(7.0, 7.0);
    let all = crate::views::start::letters(ui.st, ui.ctx);
    for row in all.chunks(LETTERS) {
        let mut line = a.cut_top(LETTER);
        for (l, _) in row {
            let (r, l) = (line.cut_left(LETTER), l.to_string());
            ui.spot(r.inset(1.0, 1.0), &l, 11.0, Act::Letter(l.chars().next().unwrap_or_default()));
            ui.center(&l, r, 14.0, 600, ui.c.text);
        }
    }
}

/// So much of a list without end is seen at once. The half row says that there is more.
const SEEN: f32 = 10.5 * ROW;
const FONT_HEAD: f32 = 64.0;
pub fn font_height(ctx: Ctx) -> f32 {
    14.0 + FONT_HEAD + SEEN.min((ctx.h - 140.0).max(2.0 * ROW))
}
fn scrolls(m: &Menu) -> bool {
    *m == Menu::Fonts
}
fn scroll_rows(m: &Menu, ctx: Ctx, items: &[Option<Item>]) -> bool {
    match m {
        Menu::StartApp(_) | Menu::WorldClock(_) => true,
        Menu::App(_) | Menu::One(..) => height(items, row_height(ctx, items)) > ctx.h - 104.,
        _ => false,
    }
}
fn tall(i: &Option<Item>, row: f32) -> f32 {
    match i {
        None => GAP,
        Some(i) if i.glyph == NOTE => NOTE_H,
        Some(_) => row,
    }
}
fn height(items: &[Option<Item>], row: f32) -> f32 {
    items.iter().map(|i| tall(i, row)).sum()
}
/// Less where a long menu would not fit above the bar otherwise.
fn row_height(ctx: Ctx, items: &[Option<Item>]) -> f32 {
    let rows = items.iter().flatten().count().max(1);
    let room = ctx.h - 90.0 - (items.len() - rows) as f32 * GAP;
    (room / rows as f32).floor().clamp(20.0, ROW)
}

pub fn is_power_row(act: &Act) -> bool {
    matches!(act, Act::Open(What::Menu(Menu::Power)))
}

/// A fast second press may arrive before the child menu's first paint.
/// Use the same commands and availability as its rows, never the parent's shortcuts.
pub fn power_key(st: &State, ctx: Ctx, menu: &What, key: u16, repeat: bool, modified: bool) -> Option<Session> {
    if repeat || modified || *menu != What::Menu(Menu::PowerKeys) {
        return None;
    }
    items(st, ctx, &Menu::PowerKeys).into_iter().flatten().find_map(|i| match i.act {
        Act::Session(s) if i.key.is_some_and(|k| k as u16 == key) => Some(s),
        _ => None,
    })
}

/// The row is inset seven units from either side of its parent. Never put a
/// session command under the pointer if there is no room for a second menu.
pub fn flyout(ctx: Ctx, from: Rect, size: (f32, f32)) -> Option<Rect> {
    const INSET: f32 = 7.;
    const GAP: f32 = 2.;
    const MARGIN: f32 = 8.;
    let (w, h) = size;
    if h > ctx.h - 2. * MARGIN {
        return None;
    }
    let right = from.right() + INSET + GAP;
    let left = from.x - INSET - GAP - w;
    let x = if right + w <= ctx.w - MARGIN {
        right
    } else if left >= MARGIN {
        left
    } else {
        return None;
    };
    Some(rect(x, (from.y - INSET).clamp(MARGIN, ctx.h - MARGIN - h), w, h))
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    if *m == Menu::Letters {
        let n = crate::views::start::letters(st, ctx).len().max(1);
        return (n.min(LETTERS) as f32 * LETTER + 14.0, n.div_ceil(LETTERS) as f32 * LETTER + 14.0);
    }
    let v = items(st, ctx, m);
    if matches!(m, Menu::StyleIsland | Menu::StartSections(_) | Menu::HiddenApps) {
        return (300., (14. + height(&v, ROW)).min(ctx.h - 90.));
    }
    if scrolls(m) {
        return (344.0, (14.0 + FONT_HEAD + height(&v, ROW).max(2.0 * ROW)).min(font_height(ctx)));
    }
    let w = v.iter().flatten().map(|i| match i.glyph {
        QUESTION => sh.measure(&i.label, 13.0, 600, None).0 - 28.0,
        NOTE => sh.measure(&i.label, 12.0, 400, None).0 - 28.0,
        _ if i.key.is_some() => sh.measure(&i.label, 13.0, 400, None).0 + 44.0,
        _ if is_power_row(&i.act) => sh.measure(&i.label, 13.0, 400, None).0 + 18.0,
        _ => sh.measure(&i.label, 13.0, 400, None).0,
    });
    let w = w.fold(120.0, f32::max).min(if matches!(m, Menu::App(_)) { 400.0 } else { 320.0 });
    let h = if scroll_rows(m, ctx, &v) { height(&v, ROW).min(ctx.h - 104.) } else { height(&v, row_height(ctx, &v)) };
    (w.ceil() + 68.0, h + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    if *m == Menu::Letters {
        return letters(ui);
    }
    let mut a = ui.p.area().inset(7.0, 7.0);
    let items = items(ui.st, ui.ctx, m);
    if matches!(m, Menu::StyleIsland | Menu::StartSections(_) | Menu::HiddenApps) || scroll_rows(m, ui.ctx, &items) {
        ui.out.body = Some((a, height(&items, ROW)));
        return;
    }
    if scrolls(m) {
        let mut head = a.cut_top(FONT_HEAD);
        let mut top = head.cut_top(36.0);
        let show_settings = ui.st.draft(Field::Font).trim().is_empty();
        let refresh = top.cut_right(36.0);
        top.cut_right(6.0);
        let store = top.cut_right(36.0);
        top.cut_right(6.0);
        let settings = show_settings.then(|| {
            let r = top.cut_right(36.0);
            top.cut_right(6.0);
            r
        });
        ui.field(top, Field::Font, tr("Search fonts"), Some(g::SEARCH), 13.0);
        ui.icon_button(store, g::DOWNLOAD, tr("Get more fonts"), Act::Url("ms-windows-store://search/?query=fonts".into()));
        if let Some(settings) = settings {
            ui.icon_button(settings, g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:fonts".into()));
        }
        ui.icon_button(refresh, g::REFRESH, tr("Refresh"), Act::RefreshFonts);
        let total = ui.st.fonts.len();
        let label = if show_settings { format!("{} · {total}", tr("Local fonts")) } else { format!("{} · {}/{total}", tr("Local fonts"), items.len()) };
        ui.text(&label, head.inset(6.0, 4.0), 12.0, 400, ui.c.dim);
        if items.is_empty() {
            ui.center(tr("Nothing found"), a, 13.0, 400, ui.c.dim);
        } else {
            ui.out.body = Some((a, height(&items, ROW)));
        }
        return;
    }
    let row = row_height(ui.ctx, &items);
    rows(ui, a, items, row, false);
}
/// The rows of a menu that scrolls.
pub fn body(ui: &mut Ui, m: &Menu) {
    rows(ui, ui.p.area(), items(ui.st, ui.ctx, m), ROW, *m == Menu::Fonts);
}
fn rows(ui: &mut Ui, mut a: Rect, items: Vec<Option<Item>>, row: f32, fonts: bool) {
    let c = ui.c;
    for i in items {
        let r = a.cut_top(tall(&i, row));
        let Some(i) = i else {
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        if i.glyph == NOTE {
            ui.text(&i.label, rect(r.x + 11.0, r.y - 5.0, r.w - 22.0, 18.0), 12.0, 400, c.dim);
            continue;
        }
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        let power = is_power_row(&i.act);
        let hint = match &i.act {
            Act::Jump(exe, args) => jumps::destination(exe, args).map(str::to_owned),
            _ => None,
        };
        let spot = ui.spot(r, &i.label, 11.0, i.act);
        spot.access_key = i.key;
        if let Some(h) = hint {
            spot.detail = h.clone();
            spot.tip = Some(h);
        } else if let Some(key) = i.key {
            spot.detail = key.to_string();
        }
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        let place = q.cut_left(16.0);
        if let Some(b) = i.picture.as_deref().and_then(|key| ui.st.icon(key)) {
            ui.p.image_fit(&b, place.center(16., 16.), 1.);
        } else if i.glyph != NONE {
            ui.p.icon(i.glyph, place, 14.0, if i.bad { c.bad } else { c.dim });
        }
        q.cut_left(12.0);
        if power {
            ui.p.icon(g::RIGHT, q.cut_right(18.0), 11.0, c.dim);
        }
        if let Some(k) = i.key {
            if !power {
                q.cut_right(18.0);
            }
            let kr = q.cut_right(18.0);
            ui.center(k.encode_utf8(&mut [0; 4]), kr, 12.0, 500, c.dim);
            q.cut_right(8.0);
        }
        if fonts && i.label != tr("Like Windows") {
            ui.p.sample(&i.label, q, Ui::style(14.0, 400, col, smooth_compose::Align::Left));
        } else {
            ui.text(&i.label, q, 13.0, 400, col);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn power_flyout_never_covers_its_trigger_or_starts_a_session() {
        use crate::ui::tests::{screen, state, Easel};
        let mut st = state();
        let ctx = screen(1080.);
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let e = Easel::new();
        let system = e.draw(&st, ctx, size(&st, &sh, ctx, &Menu::System), |ui| draw(ui, &Menu::System));
        assert_eq!(system.spots.iter().filter(|s| is_power_row(&s.act)).count(), 1);
        let mut keys = std::collections::HashSet::new();
        for row in &system.spots {
            let key = row.access_key.unwrap();
            assert!(keys.insert(key));
            assert_eq!(is_power_row(&row.act), key == 'U');
            assert_eq!(matches!(row.act, Act::Terminal(true)), key == 'A');
            assert_eq!(matches!(row.act, Act::RunDialog), key == 'R');
        }
        assert!("IATNESRUD".chars().all(|k| keys.contains(&k)));
        assert!(!system.spots.iter().any(|s| matches!(s.act, Act::Session(_))));
        for hibernate in [false, true] {
            st.can_hibernate = hibernate;
            let size = size(&st, &sh, ctx, &Menu::Power);
            let from = rect(30., ctx.h - 40., 260., 30.);
            let right = flyout(ctx, from, size).unwrap();
            assert!(right.x > from.right() + 7. && right.bottom() <= ctx.h - 8.);
            let from = rect(ctx.w - 280., 10., 260., 30.);
            let left = flyout(ctx, from, size).unwrap();
            assert!(left.right() < from.x - 7. && left.y >= 8.);
            assert!(flyout(Ctx { w: 360., ..ctx }, rect(30., 45., 240., 30.), size).is_none());
            let power = e.draw(&st, ctx, size, |ui| draw(ui, &Menu::Power));
            assert!(power.spots.iter().all(|row| row.access_key.is_none()));
            assert_eq!(power.spots.iter().filter(|s| matches!(s.act, Act::Session(_))).count(), 5 + usize::from(hibernate));
            let keyed = e.draw(&st, ctx, super::size(&st, &sh, ctx, &Menu::PowerKeys), |ui| draw(ui, &Menu::PowerKeys));
            let armed = What::Menu(Menu::PowerKeys);
            for (letter, session) in [('U', Session::ShutDown), ('R', Session::Restart), ('I', Session::SignOut), ('S', Session::Sleep), ('H', Session::Hibernate)] {
                let expected = (hibernate || session != Session::Hibernate).then_some(session);
                let key = letter as u16;
                assert_eq!(power_key(&st, ctx, &armed, key, false, false), expected);
                assert_eq!(power_key(&st, ctx, &armed, key, true, false), None);
                assert_eq!(power_key(&st, ctx, &armed, key, false, true), None);
                assert_eq!(power_key(&st, ctx, &What::Menu(Menu::Power), key, false, false), None);
                assert_eq!(power_key(&st, ctx, &What::Menu(Menu::System), key, false, false), None);
                assert_eq!(keyed.spots.iter().any(|s| s.access_key == Some(letter) && matches!(s.act, Act::Session(x) if x == session)), expected.is_some());
            }
        }
    }
    #[test]
    fn notification_destination_uses_the_display_key_and_can_return_to_auto() {
        let mut st = crate::ui::tests::state();
        st.displays = [(1, "a"), (2, "b"), (3, "no-bar")].map(|(monitor, key)| Display { monitor, key: key.into(), name: format!("Display {monitor}"), mirrors: vec![] }).into();
        st.bars = vec![1, 2];
        let menu = |st: &State| items(st, crate::ui::tests::screen(768.), &Menu::AlertScreen);
        let choices = menu(&st);
        assert_eq!(choices.len(), 6);
        let selected = choices[5].as_ref().unwrap();
        assert_eq!(selected.label, "Display 2");
        let Act::Set(change) = &selected.act else { panic!() };
        change(&mut st.cfg);
        st.cfg = Config::parse(&st.cfg.text().unwrap());
        assert_eq!(st.cfg.alerts.display, "b");
        let choices = menu(&st);
        assert_eq!(choices[5].as_ref().unwrap().glyph, g::CHECK);
        let Act::Set(change) = &choices[3].as_ref().unwrap().act else { panic!() };
        change(&mut st.cfg);
        st.cfg = Config::parse(&st.cfg.text().unwrap());
        assert!(st.cfg.alerts.display.is_empty());
        assert_eq!(st.cfg.alerts.screen, smooth_core::config::TellOn::Pointer);
        let choices = menu(&st);
        assert_eq!(choices[3].as_ref().unwrap().glyph, g::CHECK);
        let Act::Set(change) = &choices[2].as_ref().unwrap().act else { panic!() };
        change(&mut st.cfg);
        assert!(st.cfg.alerts.display.is_empty());
        assert_eq!(st.cfg.alerts.screen, smooth_core::config::TellOn::Used);
    }
    #[test]
    fn output_rule_selection_never_switches_the_device() {
        let mut st = crate::ui::tests::state();
        st.sound.devices = ["desk", "screen"].map(|id| smooth_platform::audio::Device { id: id.into(), name: id.into(), headphones: false }).into();
        st.sound.device = "desk".into();
        let before = st.sound.clone();
        for (index, id) in [(2, "screen"), (0, "")] {
            let choices = items(&st, crate::ui::tests::screen(768.), &Menu::OutputRule);
            let Act::Set(change) = &choices[index].as_ref().unwrap().act else { panic!() };
            change(&mut st.cfg);
            let saved = Config::parse(&st.cfg.text().unwrap());
            assert_eq!(saved.pill.return_from, id);
            assert_eq!(st.sound, before);
        }
    }
    #[test]
    fn notification_menu_toggles_the_same_mute_as_the_bar() {
        let mut st = crate::ui::tests::state();
        let ctx = crate::ui::tests::screen(1280.);
        let entry = |st: &State, menu| items(st, ctx, &menu).into_iter().flatten().find(|item| item.label == tr("Mute notifications")).unwrap();
        for (menu, checked) in [(Menu::Notice("Chat".into()), false), (Menu::App("Chat".into()), true)] {
            let item = entry(&st, menu);
            assert_eq!(item.glyph == g::CHECK, checked);
            let Act::Set(change) = item.act else { panic!() };
            change(&mut st.cfg);
            assert_ne!(st.sender_muted("Chat"), checked);
        }
    }
    #[test]
    fn world_clock_menu_selects_unique_zones_and_allows_removal() {
        let mut st = crate::ui::tests::state();
        let options = |st: &State, index| items(st, crate::ui::tests::screen(768.), &Menu::WorldClock(index)).into_iter().flatten().collect::<Vec<_>>();
        let first = options(&st, 0);
        let Act::Set(set) = &first[1].act else { panic!() };
        set(&mut st.cfg);
        assert!(!st.cfg.status.world[0].is_empty());
        assert_eq!(options(&st, 0)[1].glyph, g::CHECK);
        assert_eq!(options(&st, 1).len() + 1, first.len());
        let Act::Set(off) = &first[0].act else { panic!() };
        off(&mut st.cfg);
        assert_eq!(options(&st, 1).len(), first.len());
        assert!(st.cfg.status.world[0].is_empty());
    }
    #[test]
    fn island_shortcut_keeps_the_general_menu_and_native_actions() {
        let st = crate::ui::tests::state();
        let menu = |m| items(&st, crate::ui::tests::screen(768.), &m).into_iter().flatten().map(|row| row.act).collect::<Vec<_>>();
        assert!(!menu(Menu::Bar).iter().any(|a| matches!(a, Act::Configure(_))));
        assert!(menu(Menu::Bar).iter().any(|a| matches!(a, Act::ToggleDesktopIcons)));
        for m in [Menu::Bar, Menu::BarIsland(Island::Cpu)] {
            assert!(menu(m.clone()).iter().any(|a| matches!(a, Act::Open(What::Processes))));
            assert!(menu(m).iter().any(|a| matches!(a,Act::Url(path) if path.ends_with("taskmgr.exe"))));
        }
        assert!(menu(Menu::BarIsland(Island::Clock)).iter().any(|a| matches!(a, Act::OpenSettingsGroup(Page::Islands, _))));
        for island in Island::ALL {
            let actions = menu(Menu::BarIsland(*island));
            assert!(actions.iter().any(|a| matches!(a, Act::Configure(i) if i == island)));
            assert!(actions.iter().any(|a| matches!(a, Act::Open(What::Settings(Page::Islands)))));
        }
        assert!(menu(Menu::RecycleBin).iter().any(|a| matches!(a, Act::EmptyRecycleBin)));
        assert!(menu(Menu::Desktops).iter().any(|a| matches!(a, Act::TaskView)));
    }
    #[test]
    fn move_pin_offers_only_independent_bars() {
        let mut st = crate::ui::tests::state();
        let ctx = crate::ui::tests::screen(1080.);
        let (here, there) = (ctx.monitor, ctx.monitor + 1);
        (st.main, st.bars, st.cfg.bar.all_screens) = (here, vec![here, there], true);
        st.displays = [(here, "Desk"), (there, "TV")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.taskbar_pins = vec!["a".into()];
        let offers = |st: &State| items(st, ctx, &Menu::App("a".into())).iter().flatten().any(|i| matches!(&i.act, Act::Open(What::Menu(Menu::PinTo(_)))));
        assert!(!offers(&st));
        st.cfg.bar.apps_on = smooth_core::config::AppsOn::Own;
        assert!(offers(&st));
        let list: Vec<_> = items(&st, ctx, &Menu::PinTo("a".into())).into_iter().flatten().collect();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].glyph, g::CHECK);
        assert!(matches!(&list[1].act, Act::MovePin(id, from, to) if id == "a" && (*from, *to) == (here, there)));
    }
    #[test]
    fn preview_order_menu_round_trips_every_choice() {
        let mut st = crate::ui::tests::state();
        for (label, order, _) in super::super::settings::preview_orders(&st.cfg) {
            let choices = items(&st, crate::ui::tests::screen(768.), &Menu::PreviewOrder);
            assert_eq!(choices.iter().flatten().filter(|i| i.glyph == g::CHECK).count(), 1);
            let Act::Set(select) = &choices.iter().flatten().find(|i| i.label == label).unwrap().act else { panic!() };
            select(&mut st.cfg);
            st.cfg = Config::parse(&st.cfg.text().unwrap());
            assert_eq!(st.cfg.bar.preview_order, order);
        }
    }
    #[test]
    fn start_size_choices_round_trip_independently_of_icon_size() {
        use smooth_core::config::StartSize;
        let mut st = crate::ui::tests::state();
        st.cfg.search.icon_size = StartSize::Large;
        let choices = |st: &State| items(st, crate::ui::tests::screen(768.), &Menu::StartSize).into_iter().flatten().collect::<Vec<_>>();
        let entries = choices(&st);
        assert_eq!(entries.len(), 6);
        assert_eq!(entries[1].glyph, g::CHECK);
        for (index, entry) in entries.iter().enumerate().rev() {
            let Act::Set(select) = &entry.act else { panic!() };
            select(&mut st.cfg);
            st.cfg = Config::parse(&st.cfg.text().unwrap());
            assert_eq!(st.cfg.search.start_size, [StartSize::Small, StartSize::Normal, StartSize::Large][index % 3]);
            assert_eq!(st.cfg.search.fixed_start, index >= 3);
            assert_eq!(st.cfg.search.icon_size, StartSize::Large);
            let marked: Vec<_> = choices(&st).into_iter().filter(|e| e.glyph == g::CHECK).map(|e| e.label).collect();
            assert_eq!(marked, std::slice::from_ref(&entry.label));
        }
    }
    #[test]
    fn start_place_menu_respects_the_floating_override_without_losing_the_choice() {
        use smooth_core::config::StartAt;
        let mut st = crate::ui::tests::state();
        let choices = |st: &State| items(st, crate::ui::tests::screen(768.), &Menu::StartAt).into_iter().flatten().collect::<Vec<_>>();
        let entries = choices(&st);
        assert_eq!(entries.len(), 6);
        let Act::Set(bottom) = &entries.iter().find(|i| i.label == tr("Bottom center")).unwrap().act else { panic!() };
        bottom(&mut st.cfg);
        assert_eq!(Config::parse(&st.cfg.text().unwrap()).search.start_at, StartAt::Bottom);
        let Act::Set(select) = &entries.iter().find(|i| i.label == tr("Expand the apps bar")).unwrap().act else { panic!() };
        select(&mut st.cfg);
        st.cfg.repair();
        assert_eq!(st.cfg.search.start_at, StartAt::Apps);
        for floating in [false, true, false] {
            st.cfg.bar.floating_panels = floating;
            let menu = choices(&st);
            assert_eq!(menu.len(), if floating { 4 } else { 6 });
            assert!(menu.iter().any(|i| i.label == tr("Bottom center")));
            let selected: Vec<_> = menu.iter().filter(|x| x.glyph == g::CHECK).map(|x| x.label.as_str()).collect();
            assert_eq!(selected, [if floating { tr("Centered on the bar") } else { tr("Expand the apps bar") }]);
        }
    }

    #[test]
    fn choosing_a_meter_mode_replaces_the_legacy_override() {
        let mut st = crate::ui::tests::state();
        st.cfg = Config::parse("[bar]\ncombine = true\nmeters = 'compact'");
        assert_eq!(st.cfg.bar.meter_mode(), None);
        for (target, label) in super::super::settings::meter_modes().into_iter().rev() {
            let rows = items(&st, crate::ui::tests::screen(768.), &Menu::Meters);
            assert_eq!(rows.iter().flatten().filter(|i| i.glyph == g::CHECK).count(), 1);
            let Act::Set(change) = &rows.iter().flatten().find(|i| i.label == label).unwrap().act else { panic!() };
            change(&mut st.cfg);
            st.cfg = Config::parse(&st.cfg.text().unwrap());
            assert_eq!(st.cfg.bar.meter_mode(), target);
        }
    }
    #[test]
    fn keyboard_checks_the_service_not_just_the_layout() {
        use smooth_core::keyboard::{Layout, Profile};
        let mut st = crate::ui::tests::state();
        let method = |guid, name: &str| Layout { id: 0x0804_0804, name: name.into(), profile: Some(Profile { class: 5, guid }), ..Default::default() };
        st.keyboard.layouts = vec![method(1, "拼音"), method(2, "五笔")];
        for active in [0, 1] {
            st.keyboard.current = st.keyboard.layouts[active].choice();
            let rows = items(&st, crate::ui::tests::screen(768.), &Menu::Keyboard);
            for (index, layout) in st.keyboard.layouts.iter().enumerate() {
                let entry = rows[index].as_ref().unwrap();
                assert_eq!(entry.label, layout.name);
                assert_eq!(entry.glyph == g::CHECK, index == active);
                assert!(matches!(entry.act, Act::Keyboard(choice) if choice == layout.choice()));
            }
        }
    }

    #[test]
    fn disk_temperature_choice_does_not_change_the_space_drive() {
        let mut st = crate::ui::tests::state();
        let ctx = crate::ui::tests::screen(720.);
        st.stats.disks = ['C', 'D', 'Z'].map(|letter| smooth_platform::stats::Disk { letter, network: letter == 'Z', ..Default::default() }).into();
        st.cfg.bar.drive = "Z".into();
        st.cfg.bar.disk = smooth_core::config::DiskShows::Temperature;
        let rows = items(&st, ctx, &Menu::Drive);
        assert_eq!(rows.len(), 3);
        let Act::Set(select) = &rows[2].as_ref().unwrap().act else { panic!() };
        select(&mut st.cfg);
        let mut saved = Config::parse(&st.cfg.text().unwrap());
        assert_eq!(saved.bar.temperature_drive, "D");
        saved.bar.disk = smooth_core::config::DiskShows::Speed;
        assert_eq!(saved.bar.drive, "Z");
        assert_eq!(saved.reset(&super::super::settings::reset(Page::Islands).1).bar.temperature_drive, Bar::ALL_DRIVES);
    }
    #[test]
    fn timer_history_keeps_seconds_and_offers_clear_last() {
        let mut st = crate::ui::tests::state();
        st.recent_timers = vec![93, 3601];
        let rows = items(&st, crate::ui::tests::screen(1080.), &Menu::Timers);
        assert_eq!(rows[0].as_ref().unwrap().label, smooth_core::i18n::exact(93));
        assert!(matches!(rows[0].as_ref().unwrap().act, Act::Timer(93)));
        assert!(matches!(rows[1].as_ref().unwrap().act, Act::Timer(3601)));
        assert!(rows[2].is_none());
        assert!(matches!(rows[3].as_ref().unwrap().act, Act::ClearTimers));
    }
    #[test]
    fn start_button_menu_restores_only_a_custom_start_mark() {
        use smooth_core::config::StartButton;
        let mut st = crate::ui::tests::state();
        let ctx = crate::ui::tests::screen(720.);
        for button in [StartButton::Smooth, StartButton::Picture, StartButton::Squares, StartButton::Hidden] {
            st.cfg.bar.start_button = button;
            let rows = items(&st, ctx, &Menu::System);
            let mut keys = std::collections::HashSet::new();
            assert!(rows.iter().flatten().all(|item| keys.insert(item.key.unwrap())));
            let choose = rows.iter().flatten().any(|i| matches!(&i.act, Act::ChooseIcon(id) if id == super::super::bar::START));
            let reset = rows.iter().flatten().any(|i| matches!(&i.act, Act::ResetIcon(id) if id == super::super::bar::START));
            assert_eq!(choose, button != StartButton::Hidden);
            assert_eq!(reset, matches!(button, StartButton::Picture | StartButton::Squares));
        }
    }
    #[test]
    fn start_icon_options_use_the_same_shortcut_as_the_bar() {
        let mut st = crate::ui::tests::state();
        let ctx = crate::ui::tests::screen(600.);
        for menu in [Menu::StartApp("one".into()), Menu::App("one".into())] {
            st.cfg.bar.icons.clear();
            let before = items(&st, ctx, &menu);
            assert!(before.iter().flatten().any(|i| matches!(&i.act, Act::ChooseIcon(id) if id == "one")));
            assert!(!before.iter().flatten().any(|i| matches!(i.act, Act::ResetIcon(_))));
            st.cfg.bar.icons.insert("one".into(), "icon.png".into());
            assert!(items(&st, ctx, &menu).iter().flatten().any(|i| matches!(&i.act, Act::ResetIcon(id) if id == "one")));
        }
    }

    #[test]
    fn bar_folder_menu_keeps_every_destination_on_short_screens() {
        use smooth_core::tasks::Task;
        let mut st = crate::ui::tests::state();
        let ctx = crate::ui::tests::screen(480.);
        st.tasks = ["a", "b"].map(|id| Task { id: id.into(), windows: vec![], pinned: true }).into();
        let menu = Menu::App("a".into());
        assert!(items(&st, ctx, &menu).iter().flatten().any(|i| matches!(&i.act,Act::BarGroup(a, Tile::App(b)) if a=="a" && b=="b")));
        st.cfg.bar.folders = (1..=20).map(|id| Folder { id, name: id.to_string(), apps: vec![format!("x{id}"), format!("y{id}")] }).collect();
        let rows = items(&st, ctx, &menu);
        assert!(scroll_rows(&menu, ctx, &rows));
        assert!(rows.iter().flatten().any(|i| matches!(i.act, Act::BarGroup(_, Tile::Folder(20)))));
        st.cfg.bar.folders[0].apps.push("a".into());
        let groups = grouping(&st, "a", 0);
        assert!(matches!(&groups[..], [(_,_,Act::BarOut(id))] if id=="a"));
        let actions: Vec<_> = items(&st, ctx, &Menu::BarFolder(1)).into_iter().flatten().map(|i| i.act).collect();
        assert!(matches!(&actions[..], [Act::Open(What::BarFolder(1)), Act::NameBarFolder(1), Act::BarUngroup(1)]));
    }
    #[test]
    fn process_menu_keeps_the_selected_instance_and_does_not_launch_background_services() {
        let mut st = crate::ui::tests::state();
        let ctx = crate::ui::tests::screen(768.);
        let icon = smooth_platform::tray::IconId::Window(7, 4);
        st.app_menu_tray = Some(icon);
        let p = Process { exe: r"C:\Apps\Editor.exe".into(), window: true, ..Default::default() };
        let menu = Menu::Program(p.clone());
        let actions: Vec<_> = items(&st, ctx, &menu).into_iter().flatten().map(|i| i.act).collect();
        assert!(matches!(&actions[..], [Act::SwitchProgram(to), Act::ProgramTray(source, id), Act::Reveal(_), Act::Open(What::Menu(Menu::End(_)))] if *to == p && *source == p && *id == icon));
        st.app_menu_tray = None;
        let background = Process { window: false, ..p };
        assert!(matches!(program(&background), Some((Act::Open(What::Menu(Menu::Program(_))), _))));
        assert!(!items(&st, ctx, &Menu::Program(background)).iter().flatten().any(|i| matches!(i.act, Act::SwitchProgram(_) | Act::ProgramTray(..) | Act::Launch(_))));
    }
    #[test]
    fn app_and_window_menus_keep_the_original_tray_destination() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(768.));
        let icon = smooth_platform::tray::IconId::Window(42, 5);
        for menu in [Menu::App("editor".into()), Menu::One("editor".into(), 2)] {
            st.app_menu_tray = Some(icon);
            let out = e.draw(&st, ctx, size(&st, &e.gfx.shared, ctx, &menu), |ui| draw(ui, &menu));
            let entry = out.spots.iter().find(|s| s.label == tr("Tray menu")).unwrap();
            assert!(matches!(&entry.act, Act::AppTrayMenu(id, to) if id == "editor" && *to == icon));
            st.app_menu_tray = None;
            assert!(!items(&st, ctx, &menu).iter().flatten().any(|i| matches!(i.act, Act::AppTrayMenu(..))));
        }
    }

    #[test]
    fn jump_rows_show_the_destination_without_changing_launch_arguments() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(768.));
        let menu = Menu::App("editor".into());
        let path = format!(r"C:\{}report.txt", r"Shared Files\".repeat(12));
        let jump = jumps::Jump { exe: r"C:\Windows\explorer.exe".into(), label: "report.txt".into(), args: format!("\"{path}\""), icon: Some((r"C:\Windows\System32\shell32.dll".into(), 3)) };
        st.jumps.push(jumps::Group { title: String::new(), jumps: vec![jump.clone()] });
        let draw_menu = |st: &State| e.draw(st, ctx, size(st, &e.gfx.shared, ctx, &menu), |ui| draw(ui, &menu));
        assert_eq!(items(&st, ctx, &menu)[0].as_ref().unwrap().label, tr("Tasks"));
        let out = draw_menu(&st);
        let entry = out.spots.iter().find(|s| s.label == jump.label).unwrap();
        assert_eq!(entry.tip.as_ref(), Some(&path));
        assert_eq!(entry.detail, path);
        assert!(matches!(&entry.act, Act::Jump(x, a) if *x == jump.exe && *a == jump.args));
        assert!(st.wanted.borrow().contains(&jump.picture().unwrap()));
        let tip = What::Tip(path);
        let dim = crate::views::size(&st, &e.gfx.shared, ctx, &tip);
        assert!(dim.0 <= ctx.w && dim.1 > 30.);
        e.draw(&st, ctx, dim, |ui| crate::views::draw(ui, &tip));
        st.wanted.borrow_mut().clear();
        st.cfg.bar.jumps = false;
        assert!(!draw_menu(&st).spots.iter().any(|s| matches!(s.act, Act::Jump(..))));
        st.cfg.bar.jumps = true;
        st.displays.push(Display { monitor: ctx.monitor, key: "tv".into(), name: "TV".into(), mirrors: vec![] });
        st.cfg.bar.on_screen("tv", |s| s.private_previews = true);
        assert!(!draw_menu(&st).spots.iter().any(|s| matches!(s.act, Act::Jump(..))));
        assert!(st.wanted.borrow().is_empty());
    }
    #[test]
    fn per_screen_keep_menu_distinguishes_inherit_and_off() {
        let mut st = crate::ui::tests::state();
        let ctx = crate::ui::tests::screen(900.);
        st.displays = ["desk", "tv"].map(|k| Display { monitor: isize::from(k == "tv"), key: k.into(), name: k.into(), mirrors: vec![] }).into();
        st.cfg.bar.keep_visible = vec![Island::Status];
        st.cfg.bar.on_screen("tv", |s| s.without = vec![Island::Apps]);
        let menu = Menu::KeepVisible(Some("tv".into()));
        let press = |st: &mut State, label: &str| {
            let options = items(st, ctx, &menu);
            let Act::Set(set) = &options.iter().flatten().find(|i| i.label == label).unwrap().act else { panic!() };
            set(&mut st.cfg);
        };
        let choices = items(&st, ctx, &menu);
        assert!(!choices.iter().flatten().any(|i| i.label == super::super::settings::island_name(Island::Apps)));
        press(&mut st, super::super::settings::island_name(Island::Pill));
        assert_eq!(st.cfg.bar.kept_on("tv"), [Island::Status, Island::Pill]);
        assert_eq!(st.cfg.bar.kept_on("desk"), [Island::Status]);
        press(&mut st, tr("Off"));
        assert!(st.cfg.bar.kept_on("tv").is_empty());
        press(&mut st, tr("Automatic"));
        assert_eq!(st.cfg.bar.kept_on("tv"), [Island::Status]);
    }
    #[test]
    fn hiding_a_pinned_app_is_reversible_and_never_uninstalls_it() {
        let mut st = crate::ui::tests::state();
        let ctx = crate::ui::tests::screen(600.);
        st.apps = vec![smooth_platform::apps::App { id: "one".into(), name: "Alpha".into(), ..Default::default() }];
        st.cfg.bar.start_pins = Some(smooth_core::start::StartPins::from_bar(&["one".into()]));
        st.cfg.search.rename("one", "Alpha", "Work");
        let menu = items(&st, ctx, &Menu::StartApp("one".into()));
        let Act::Set(hide) = &menu.iter().flatten().find(|i| i.label == tr("Hide from All apps")).unwrap().act else { panic!() };
        hide(&mut st.cfg);
        hide(&mut st.cfg);
        assert_eq!(st.cfg.search.hidden, ["one"]);
        assert!(st.start_pins().contains("one"));
        assert!(crate::search::results(&st, "Work").iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "one")));
        let rows = items(&st, ctx, &Menu::HiddenApps);
        let row = rows[0].as_ref().unwrap();
        assert!(row.label.contains("Work"));
        let Act::Set(show) = &row.act else { panic!() };
        show(&mut st.cfg);
        assert!(st.cfg.search.hidden.is_empty());
        assert_eq!(st.start_name("one"), "Work");
    }

    #[test]
    fn start_section_menu_reaches_every_group_and_the_ungrouped_area() {
        let mut st = crate::ui::tests::state();
        let mut p = smooth_core::start::StartPins::from_bar(&["a".into(), "b".into(), "c".into()]);
        p.group(&Tile::App("b".into()), &Tile::App("c".into()), "Office");
        for n in 1..=20 {
            p.name_section(0, &format!("Group {n}"));
        }
        st.cfg.bar.start_pins = Some(p);
        let ctx = crate::ui::tests::screen(600.);
        for m in [Menu::StartApp("a".into()), Menu::StartFolder(1)] {
            let to = items(&st, ctx, &m)
                .into_iter()
                .flatten()
                .find_map(|i| match i.act {
                    Act::Open(What::Menu(menu @ Menu::StartSections(_))) => Some(menu),
                    _ => None,
                })
                .unwrap();
            let ids: Vec<_> = items(&st, ctx, &to)
                .into_iter()
                .flatten()
                .filter_map(|i| match i.act {
                    Act::PlaceSection(_, id) => Some(id),
                    _ => None,
                })
                .collect();
            assert_eq!(ids, (0..=20).collect::<Vec<_>>());
        }
    }
    #[test]
    fn hot_corner_menu_distinguishes_off_from_following_the_default() {
        let st = crate::ui::tests::state();
        let choose = |cfg: &mut Config, menu: Menu, label: &str| {
            let list = items(&st, crate::ui::tests::screen(1080.0), &menu);
            let item = list.iter().flatten().find(|i| i.label == label).unwrap();
            let Act::Set(change) = &item.act else { panic!() };
            change(cfg);
        };
        let mut cfg = Config::default();
        choose(&mut cfg, Menu::HotCorner(None, 3), tr("Show desktop"));
        let screen = Menu::HotCorner(Some("tv".into()), 3);
        choose(&mut cfg, screen.clone(), tr("Off"));
        assert_eq!(cfg.bar.corners_on("tv")[3], HotAction::Off);
        assert_eq!(cfg.bar.corners_on("main")[3], HotAction::Desktop);
        choose(&mut cfg, screen, tr("Automatic"));
        assert_eq!(cfg.bar.corners_on("tv")[3], HotAction::Desktop);
        assert!(!cfg.bar.screens.contains_key("tv"));
    }
    #[test]
    fn the_typeface_in_use_comes_first_and_only_once() {
        let mut st = crate::ui::tests::state();
        st.fonts = ["Arial", "Consolas", "Georgia"].map(|name| smooth_compose::painter::FontFamily { name: name.into(), aliases: vec![] }).into();
        let mut list = |font: &str| {
            st.cfg.look.font = font.into();
            let all = items(&st, crate::ui::tests::screen(1080.0), &Menu::Fonts);
            let chosen: Vec<_> = all.iter().flatten().filter(|i| i.glyph == g::CHECK).map(|i| i.label.clone()).collect();
            (chosen, all.into_iter().flatten().skip(1).map(|i| i.label).collect::<Vec<_>>())
        };
        assert_eq!(list(""), (vec!["Like Windows".into()], vec!["Arial".into(), "Consolas".into(), "Georgia".into()]));
        assert_eq!(list("georgia"), (vec!["georgia".into()], vec!["georgia".into(), "Arial".into(), "Consolas".into()]));
        assert_eq!(list("Gone").1.len(), 4, "one that is not there any more can be seen and left");
    }
    #[test]
    fn font_header_keeps_windows_settings_out_of_search_results() {
        use crate::ui::tests::{screen, state, Easel};
        let mut st = state();
        let ctx = screen(720.);
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let e = Easel::new();
        for query in ["", "Arial"] {
            st.drafts.insert(Field::Font, smooth_core::edit::TextBox::new(query));
            let out = e.draw(&st, ctx, size(&st, &sh, ctx, &Menu::Fonts), |ui| draw(ui, &Menu::Fonts));
            let field = out.spots.iter().find(|s| matches!(s.act, Act::Field(Field::Font))).unwrap();
            let refresh = out.spots.iter().find(|s| matches!(s.act, Act::RefreshFonts)).unwrap();
            let settings = out.spots.iter().find(|s| matches!(&s.act, Act::Url(u) if u == "ms-settings:fonts"));
            assert_eq!(settings.is_some(), query.is_empty());
            assert!(field.r.right() <= settings.unwrap_or(refresh).r.x);
            assert!(settings.is_none_or(|s| s.r.right() <= refresh.r.x));
        }
    }
    #[test]
    fn font_search_uses_aliases_without_duplicate_rows() {
        use smooth_compose::painter::FontFamily;
        use smooth_core::edit::TextBox;
        let mut st = crate::ui::tests::state();
        st.fonts = vec![
            FontFamily { name: "Family Sans".into(), aliases: vec![] },
            FontFamily { name: "微软雅黑".into(), aliases: vec!["Microsoft YaHei".into()] },
            FontFamily { name: "Sans".into(), aliases: vec![] },
        ];
        st.cfg.look.font = "Microsoft YaHei".into();
        assert_eq!(font_items(&st).iter().flatten().count(), 4);
        for q in [" 微软 ", "yaHEI", "microsoft  hei", "wryh", "weiruanyahei", "wei ruan ya hei"] {
            st.drafts.insert(Field::Font, TextBox::new(q));
            let results = font_items(&st);
            assert_eq!(results.len(), 1);
            assert_eq!(results[0].as_ref().unwrap().glyph, g::CHECK);
            let Some(Act::Set(select)) = first_font(&st) else { panic!() };
            select(&mut st.cfg);
            assert_eq!(st.cfg.look.font, "微软雅黑");
        }
        st.drafts.insert(Field::Font, TextBox::new("sans"));
        assert_eq!(font_items(&st)[0].as_ref().unwrap().label, "Sans");
        st.fonts.push(FontFamily { name: "WRYH".into(), aliases: vec![] });
        st.drafts.insert(Field::Font, TextBox::new("wryh"));
        assert_eq!(font_items(&st)[0].as_ref().unwrap().label, "WRYH");
        st.drafts.insert(Field::Font, TextBox::new("absent"));
        assert!(font_items(&st).is_empty() && first_font(&st).is_none());
    }
}
