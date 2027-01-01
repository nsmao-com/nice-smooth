//! Quick settings: what the status island grows into.
use super::bar::{battery_color, device_color, device_glyph, draw_battery, net_glyph, percent, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Island, SoundPreset, Theme, Tile, TrayDrop};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::drives::Drive;
use smooth_platform::net::{AccessIssue, Bluetooth, Wifi};
use smooth_platform::power::Mode;
use smooth_platform::vpn;
use std::rc::Rc;

const W: f32 = 384.0;
const PAD: f32 = 16.0;
// Let the network redirect the user's browser. Never probe in the background.
const PORTAL: &str = "http://www.msftconnecttest.com/redirect";
// Phone Link's Instant Hotspot is offered by Windows, not by the WLAN scan.
const WINDOWS_WIFI: &str = "ms-availablenetworks:";
const PHONE_LINK: &str = "ms-settings:mobile-devices-addphone-direct";
const WIFI_SETTINGS: &str = "ms-settings:network-wifi";
const KNOWN_WIFI: &str = "ms-settings:network-wifisettings";
const TRAY_COLS: usize = 8;
const PRIVACY_ROW: f32 = 60.0;
/// Where Windows has its Bluetooth devices, and pairs new ones.
const DEVICES: &str = "ms-settings:bluetooth";

/// The icons in the quick settings themselves.
fn tray(st: &State) -> Vec<usize> {
    if st.cfg.bar.tray_arrow {
        vec![]
    } else {
        st.tray_icons()
    }
}
/// All that can be pinned, and last those that are hidden.
fn every_tray(st: &State) -> Vec<usize> {
    let hidden = |i: &usize| st.tray[*i].available() && st.cfg.bar.tray_hidden.contains(&st.tray[*i].pin_key);
    st.tray_icons().into_iter().chain((0..st.tray.len()).filter(hidden)).collect()
}

pub(super) fn tray_label(st: &State, i: usize) -> String {
    let tip = &st.tray[i].tip;
    if tip.is_empty() {
        tr("App in the background").to_string()
    } else {
        tip.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

pub(super) fn toggle_pin(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_pin(&key)))
}

pub(super) fn toggle_hidden(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_hidden(&key)))
}

pub(super) fn toggle_text(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_text(&key)))
}

pub(super) fn text_action(show: bool) -> &'static str {
    if show {
        tr("Hide text on the bar")
    } else {
        tr("Show text on the bar")
    }
}

pub(super) fn tray_icon(ui: &mut Ui, i: usize, q: Rect, cell: f32, show_text: bool) {
    let (tip, key) = (tray_label(ui.st, i), ui.st.tray[i].pin_key.clone());
    let mut r = q;
    let icon = if show_text { r.cut_left(cell) } else { r };
    let size = if cell <= 22.0 { 14.0 } else { 16.0 };
    if ui.st.tray_drag.as_ref().is_some_and(|d| d.key == key) {
        // It hangs on the pointer, and this is where it would go.
        ui.p.fill(q.center(q.w - 6.0, 26.0), 9.0, ui.c.track);
    } else {
        ui.picture(&IconRef::File(format!("tray:{i}")), icon.center(size, size));
        if show_text {
            r.cut_right(8.0);
            ui.text(&tip, r, 12.0 * ui.st.cfg.bar.text_scale(), 500, ui.c.text);
        }
    }
    let s = ui.spot(q, &tip, 11.0, Act::Tray(i));
    s.alt = Act::TrayMenu(i);
    s.tip = Some(tip);
    s.drag = Some(key);
}
fn tray_rows(ui: &mut Ui, a: &mut Rect, icons: &[usize], cols: usize) {
    for row in icons.chunks(cols) {
        for (i, r) in row.iter().zip(a.cut_top(42.0).columns(cols, 0.0)) {
            tray_icon(ui, *i, r.center(38.0, 38.0), 38.0, false);
        }
    }
}
/// How many of `n` stand next to each other behind the arrow: one row, or a block that is wider than high with as few gaps as can be.
fn across(n: usize) -> usize {
    if n <= 5 {
        return n.max(1);
    }
    (3..=6usize).filter(|c| (2..*c).contains(&n.div_ceil(*c))).min_by_key(|c| (n.next_multiple_of(*c) - n, n.div_ceil(*c))).unwrap_or(6)
}
#[test]
fn icons_behind_the_arrow_take_no_more_room_than_they_need() {
    let shape = |n: usize| (across(n), n.div_ceil(across(n)));
    assert_eq!([0, 1, 5, 6, 7, 11, 16, 20, 40].map(shape), [(1, 0), (1, 1), (5, 1), (3, 2), (4, 2), (6, 2), (6, 3), (5, 4), (6, 7)]);
    assert!((6..25).all(|n| n % across(n) != 1), "none is alone in the last row");
}
const TRAY_FOOT: f32 = 36.;
pub fn tray_size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = super::bar::other_tray(st, ctx).len().max(1);
    let height = n.div_ceil(across(n)) as f32 * 42.0 + 14.0;
    let room = crate::layout::popover_room(st, ctx).max(56.);
    let extra = if room >= 56. + TRAY_FOOT { TRAY_FOOT } else { 0. };
    ((across(n) as f32 * 42.0 + 14.0).max(140.), (height + extra).min(room))
}
pub fn tray_panel(ui: &mut Ui) {
    let icons = super::bar::other_tray(ui.st, ui.ctx);
    let mut a = ui.p.area().inset(7.0, 7.0);
    if a.h >= 42. + TRAY_FOOT {
        let mut bar = a.cut_bottom(TRAY_FOOT);
        bar.cut_top(4.);
        if let Some(d) = &ui.st.tray_drag {
            let label = tr("Hide this icon");
            let kind = if d.to == TrayDrop::Hide { Kind::Primary } else { Kind::Normal };
            let width = ui.p.measure(label, 13., 600);
            if width + 16. <= bar.w {
                ui.button(bar, (width + 38. <= bar.w).then_some(g::HIDE), label, kind, Act::TrayHideTarget);
            } else {
                ui.button(bar, Some(g::HIDE), "", kind, Act::TrayHideTarget).label = label.into();
            }
        } else {
            let pin = bar.cut_right(32.);
            bar.cut_right(4.);
            let label = tr("Memory");
            let act = Act::Open(What::Widget(Island::Memory));
            if ui.p.measure(label, 13., 600) + 38. <= bar.w {
                ui.button(bar, Some(g::MEMORY), label, Kind::Quiet, act);
            } else {
                ui.icon_button(bar, g::MEMORY, label, act);
            }
            ui.icon_button(pin, g::PIN, tr("Pin icons"), Act::Open(What::Quick(Quick::Tray)));
        }
    }
    let cols = across(icons.len());
    let height = icons.len().div_ceil(cols) as f32 * 42.;
    if height > a.h {
        ui.out.body = Some((a, height));
    } else {
        tray_rows(ui, &mut a, &icons, cols);
    }
}
pub fn tray_body(ui: &mut Ui) {
    let icons = super::bar::other_tray(ui.st, ui.ctx);
    let mut a = ui.p.area();
    tray_rows(ui, &mut a, &icons, across(icons.len()));
}
fn display_name(st: &State, monitor: isize) -> String {
    st.displays.iter().find(|d| d.monitor == monitor).map(|d| d.name.clone()).unwrap_or_else(|| {
        let n = st.screens.iter().position(|s| s.monitor == monitor).unwrap_or(0) + 1;
        tr("Screen {}").replace("{}", &n.to_string())
    })
}

pub(crate) fn brightness(st: &State, ctx: Ctx) -> Option<&smooth_platform::power::Screen> {
    let all = || st.screens.first().filter(|_| st.cfg.quick.all_screens);
    st.screens.iter().find(|s| s.monitor == ctx.monitor).or_else(all)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5, panel: false });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3, panel: true });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
    // Unless it is there for all of them.
    st.screens.pop();
    st.cfg.quick.all_screens = true;
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.5);
}

#[test]
fn one_click_does_not_cut_the_connection() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
    let mut st = State::new(Default::default(), look);
    let net = |ssid: &str, connected| Wifi { ssid: ssid.into(), secure: true, known: connected, connected, ..Default::default() };
    let (home, other) = (net("home", true), net("other", false));
    assert!(matches!(click(&st, &home), Some(Act::Network(s)) if s == "home"));
    assert!(matches!(click(&st, &other), Some(Act::Connect(s, true)) if s == "other"));
    st.wifi_open = Some("home".into());
    assert!(opened(&st, &home) && !opened(&st, &other));
    st.net.joining = Some("other".into());
    assert!(click(&st, &other).is_none());

    // A password is hidden until somebody wants to see it, and nothing else ever is.
    assert!(st.masked(Field::WifiPassword) && !st.masked(Field::Search));
    st.wifi_show = true;
    assert!(!st.masked(Field::WifiPassword));

    // One that could not be joined can be forgotten, if there is something to forget.
    (st.net.joining, st.wifi_open) = (None, None);
    assert!(!opened(&st, &other));
    let saved = Wifi { known: true, ..other };
    let mut next = st.net.clone();
    next.failed = Some("other".into());
    next.networks = vec![saved.clone()];
    st.sync_wifi_actions(&next);
    assert!(opened(&st, &saved));
    st.net = next.clone();
    st.wifi_open = None;
    st.sync_wifi_actions(&next);
    assert!(!opened(&st, &saved));
    st.wifi_open = Some("other".into());
    st.wifi_forget = st.wifi_open.clone();
    next.networks[0].profile = "replacement".into();
    st.sync_wifi_actions(&next);
    assert!(st.wifi_open.is_none() && st.wifi_forget.is_none());
    st.wifi_open = Some("other".into());
    st.net.joining = Some("other".into());
    assert!(!opened(&st, &saved));
}

/// How tiles look and what they are called.
pub fn tile(t: Tile) -> (char, &'static str) {
    match t {
        Tile::Network => (g::WIFI[4], tr("Network")),
        Tile::Bluetooth => (g::BLUETOOTH, "Bluetooth"),
        Tile::Sound => (g::SPEAKER, tr("Sound")),
        Tile::Power => (g::SPEED, tr("Power")),
        Tile::Vpn => (g::VPN, "VPN"),
        Tile::Quiet => (g::BELL, tr("Do not disturb")),
        Tile::Focus => (g::FOCUS, tr("Focus")),
        Tile::Theme => (g::BRUSH, tr("Theme")),
        Tile::Screenshot => (g::PICTURE, tr("Screenshot")),
        Tile::ColourPicker => (g::PICKER, tr("Colour picker")),
        Tile::NightLight => (g::NIGHT, tr("Night light")),
        Tile::DarkMode => (g::CONTRAST, tr("Dark mode")),
        Tile::Airplane => (g::AIRPLANE, tr("Airplane mode")),
        Tile::Hotspot => (g::HOTSPOT, tr("Hotspot")),
        Tile::BatterySaver => (g::LEAF, tr("Battery saver")),
        Tile::Microphones => (g::MIC_OFF, tr("Mute microphones")),
        Tile::Cast => (g::CAST, tr("Cast")),
        Tile::Accessibility => (g::ACCESS, tr("Accessibility")),
        Tile::Project => (g::SCREEN, tr("Project display")),
        Tile::Keyboard => (g::KEYBOARD, tr("On-screen keyboard")),
    }
}
/// Where a right click leads: to the page Windows has for it, or else to the list of tiles.
fn page(t: Tile) -> Act {
    let page = match t {
        Tile::Network => "ms-settings:network",
        Tile::Bluetooth => DEVICES,
        Tile::Sound | Tile::Microphones => "ms-settings:sound",
        Tile::Power => "ms-settings:powersleep",
        Tile::Vpn => vpn::PAGE,
        Tile::NightLight => "ms-settings:nightlight",
        Tile::DarkMode => "ms-settings:personalization-colors",
        Tile::Airplane => "ms-settings:network-airplanemode",
        Tile::Hotspot => smooth_platform::hotspot::PAGE,
        Tile::BatterySaver => "ms-settings:batterysaver",
        Tile::Accessibility => "ms-settings:easeofaccess",
        Tile::Project => "ms-settings:display",
        Tile::Keyboard => "ms-settings:easeofaccess-keyboard",
        _ => return Act::Open(What::Settings(Page::Quick)),
    };
    Act::Url(page.into())
}
/// Whether this computer has any use for it.
pub fn useful(st: &State, t: Tile) -> bool {
    t != Tile::BatterySaver || st.saver_status().is_some()
}
/// Those of one kind that are shown, in their order.
fn tiles(st: &State, wide: bool) -> Vec<Tile> {
    st.cfg.quick.tiles.iter().copied().filter(|t| st.cfg.quick.wide(*t) == wide && useful(st, *t)).collect()
}
const WIDE: (usize, f32) = (2, 62.0);
const SMALL: (usize, f32) = (4, 66.0);
/// What so many tiles take up, with the gap below them.
fn tiles_height(n: usize, (cols, h): (usize, f32)) -> f32 {
    match n.div_ceil(cols) {
        0 => 0.0,
        rows => rows as f32 * (h + 8.0) + 4.0,
    }
}
fn small_height(st: &State) -> f32 {
    tiles_height(tiles(st, false).len(), SMALL)
}

/// The drives that can be pulled out. With more of them there would be no room for the rest.
fn drives(st: &State) -> &[Drive] {
    let n = if st.cfg.quick.drives { st.drives.len().min(4) } else { 0 };
    &st.drives[..n]
}
fn drives_height(st: &State) -> f32 {
    drives(st).len() as f32 * 54.0
}
/// The icons in the background, and the last row.
fn foot_height(st: &State) -> f32 {
    match tray(st).len().div_ceil(TRAY_COLS) {
        0 => 36.0,
        rows => 28.0 + rows as f32 * 42.0 + 8.0 + 36.0,
    }
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Main if st.mixer => (PAD * 2. + 48. + 28. + session_height(st).min(6. * 56.) + 12. + foot_height(st)).min(620.),
        Quick::Main => {
            let sliders = if st.screens.is_empty() { 1.0 } else { 2.0 };
            let base = PAD * 2.0
                + tiles_height(tiles(st, true).len(), WIDE)
                + sliders * 48.0
                + small_height(st)
                + drives_height(st)
                + foot_height(st)
                + if st.cfg.quick.shortcuts.is_empty() { 0.0 } else { 44.0 };
            if base + PRIVACY_ROW <= ctx.h - 24.0 && st.displays.iter().any(|d| d.monitor == ctx.monitor) {
                base + PRIVACY_ROW
            } else {
                base
            }
        }
        Quick::Wifi | Quick::Bluetooth => 440.0,
        Quick::Displays => (PAD * 2.0 + 48.0 + 44.0 + st.screens.len() as f32 * 74.0).min(520.0),
        Quick::Vpn => (PAD * 2.0 + 48.0 + (st.net.vpns.len() as f32 * 48.0).max(150.0) + 46.0).min(440.0),
        Quick::Tray => (PAD * 2.0 + 48.0 + every_tray(st).len().max(1) as f32 * 46.0).min(500.0),
        Quick::Sound => (PAD * 2.0 + 48.0 + sound_height(st)).min(620.0),
        Quick::Power => {
            let above = if st.battery.is_some() { 76.0 } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 };
            let saver = if st.saver_status().is_some() { 48.0 } else { 0.0 };
            PAD * 2.0 + 48.0 + above + saver + 28.0 + (st.plans.len() as f32 * 42.0).min(260.0) + 44.0
        }
    };
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.p.area().inset(PAD, PAD);
    match q {
        Quick::Main => main(ui, a),
        Quick::Tray => {
            let mut a = a;
            let mut header = a;
            if ui.st.replaces_taskbar() {
                let mut top = header;
                let mut top = top.cut_top(36.0);
                if ui.st.tray_refreshing {
                    header.cut_right(104.);
                    ui.text(tr("Refreshing…"), top.cut_right(96.), 12., 400, ui.c.dim);
                } else {
                    header.cut_right(36.);
                    let r = top.cut_right(32.).center(28., 28.);
                    ui.icon_button(r, g::REFRESH, tr("Refresh"), Act::RefreshTray).tip = Some(tr("Refresh").into());
                }
            }
            head(ui, &mut header, tr("Show on the bar"), None);
            a.cut_top(48.);
            let n = every_tray(ui.st).len();
            if n == 0 {
                ui.center(tr("No tray icons"), a, 13.0, 400, ui.c.dim);
            } else {
                ui.out.body = Some((a, n as f32 * 46.0));
            }
        }
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Vpn => {
            let mut a = a;
            head(ui, &mut a, "VPN", None);
            ui.button(a.cut_bottom(36.0), Some(g::SETTINGS), tr("Windows settings"), Kind::Normal, page(Tile::Vpn));
            a.cut_bottom(10.0);
            let n = ui.st.net.vpns.len();
            if ui.st.net.vpn_unavailable {
                ui.empty(a, g::VPN, tr("Not available"), "");
            } else if n == 0 {
                ui.empty(a, g::VPN, tr("No VPN is set up"), "");
            } else {
                ui.out.body = Some((a, n as f32 * 48.0));
            }
        }
        Quick::Sound => {
            let mut a = a;
            let st = ui.st;
            sound_head(ui, &mut a, st.preset_draft.is_some(), st.sound.output(&st.sound.device).is_some());
            ui.out.body = Some((a, sound_height(st)));
        }
        Quick::Power => power(ui, a),
        Quick::Displays => {
            let mut a = a;
            head(ui, &mut a, tr("Display brightness"), None);
            let label = tr("One brightness slider for all screens");
            let mut r = a.cut_top(44.);
            ui.toggle(r, 12., 12., ui.st.cfg.quick.all_screens, label, Act::Set(Rc::new(|c| c.quick.all_screens ^= true)));
            r.cut_left(12.);
            r.cut_right(58.);
            ui.text(label, r, 13., 500, ui.c.text);
            ui.out.body = Some((a, ui.st.screens.len() as f32 * 74.));
        }
    }
}

fn sound_height(st: &State) -> f32 {
    if st.preset_draft.is_some() {
        return 224.;
    }
    let error = if st.preset_error.is_some() { 28. } else { 0. };
    error + st.cfg.quick.sound_presets.len() as f32 * 56. + 28. + st.sound.devices.len() as f32 * 44. + 44. + session_height(st)
}

fn preset_detail<'a>(st: &'a State, p: &'a SoundPreset) -> &'a str {
    st.sound.output(&p.output).map_or(&p.output_name, |d| &d.name)
}

fn sound_head(ui: &mut Ui, a: &mut Rect, adding: bool, available: bool) {
    let label = tr("New preset");
    let w = (ui.p.measure(label, 13., 600) + 48.).min(170.);
    let mut top = *a;
    let btn = top.cut_top(36.).cut_right(w);
    head(ui, a, tr("Sound"), None);
    if available && !adding {
        ui.button(btn, Some(g::ADD), label, Kind::Normal, Act::NewPreset);
    }
}

fn preset_card(ui: &mut Ui, mut r: Rect, p: &SoundPreset, available: bool, confirming: bool) {
    let c = ui.c;
    let detail = preset_detail(ui.st, p);
    ui.plate(r, 12., c.card);

    if confirming {
        let mut row = r.inset(12., 10.);
        let remove_label = tr("Remove");
        let cancel_label = tr("Cancel");
        let remove_w = (ui.p.measure(remove_label, 13., 600) + 24.).clamp(68., 112.);
        let cancel_w = (ui.p.measure(cancel_label, 13., 600) + 24.).clamp(64., 108.);

        let remove_r = row.cut_right(remove_w);
        row.cut_right(6.);
        let cancel_r = row.cut_right(cancel_w);
        row.cut_right(8.);

        ui.text(&p.name, row, 13., 600, c.text);
        ui.button(cancel_r, None, cancel_label, Kind::Normal, Act::AskPresetRemoval(None));
        ui.button(remove_r, None, remove_label, Kind::Primary, Act::RemovePreset(p.name.clone()));
        return;
    }

    let del_zone = r.cut_right(44.);

    if available {
        let spot = ui.spot(r, &p.name, 12., Act::UsePreset(p.name.clone()));
        let mut tip = detail.to_owned();
        if let Some(v) = p.volume {
            tip.push_str(&format!(" · {}", smooth_core::i18n::percent(v)));
        }
        if p.mute_mic {
            tip.push_str(&format!(" · {}", tr("Mute microphones")));
        }
        spot.detail = tip.clone();
        spot.tip = Some(tip);
    }

    let mut body = r.inset(12., 7.);
    let play_r = body.cut_left(18.);
    ui.p.icon(g::PLAY, play_r, 14., if available { c.accent } else { c.dim });
    body.cut_left(10.);

    let vol_text = p.volume.map(smooth_core::i18n::percent);
    let badge_w = vol_text.as_deref().map_or(0., |s| ui.p.measure(s, 12., 600) + 4.)
        + if p.mute_mic {
            if vol_text.is_some() {
                22.
            } else {
                16.
            }
        } else {
            0.
        };

    let draw_badges = |ui: &mut Ui, mut area: Rect| {
        if p.mute_mic {
            let mic_r = area.cut_right(16.);
            ui.p.icon(g::MIC_OFF, mic_r, 14., c.dim);
            if vol_text.is_some() {
                area.cut_right(6.);
            }
        }
        if let Some(ref s) = vol_text {
            ui.right(s, area, 12., 600, c.dim);
        }
    };

    if available && badge_w > 0. {
        let badges = body.cut_right(badge_w);
        body.cut_right(8.);
        draw_badges(ui, badges);
    }

    let mut top = body.cut_top(20.);
    let mut bot = body;

    if !available {
        let na = tr("Not available");
        let na_w = (ui.p.measure(na, 12., 500) + 4.).min(116.);
        let na_r = top.cut_right(na_w);
        top.cut_right(8.);
        ui.right(na, na_r, 12., 500, c.dim);

        if badge_w > 0. {
            let badges = bot.cut_right(badge_w);
            bot.cut_right(8.);
            draw_badges(ui, badges);
        }
    }

    ui.text(&p.name, top, 13., 600, if available { c.text } else { c.dim });
    ui.text(detail, bot, 12., 400, c.dim);

    ui.icon_button(del_zone.center(32., 32.), g::DELETE, tr("Remove"), Act::AskPresetRemoval(Some(p.name.clone())));
}

fn preset_editor(ui: &mut Ui, mut a: Rect, p: &SoundPreset, error: Option<&str>) {
    let c = ui.c;
    ui.plate(a, 12., c.card);
    a = a.inset(14., 14.);

    let mut actions = a.cut_bottom(36.);

    let mut dev = a.cut_top(24.);
    let spk_r = dev.cut_left(18.);
    ui.p.icon(g::SPEAKER, spk_r, 15., c.dim);
    dev.cut_left(8.);
    ui.text(&p.output_name, dev, 13., 600, c.text);

    a.cut_top(10.);
    let mut fields = a.cut_top(36.);
    let unit_r = fields.cut_right(16.);
    fields.cut_right(4.);
    let vol_r = fields.cut_right(100.);
    fields.cut_right(8.);
    ui.field(fields, Field::PresetName, tr("Preset name"), None, 13.);
    ui.field(vol_r, Field::PresetVolume, "0–100", None, 13.);
    ui.right("%", unit_r, 13., 500, c.dim);

    a.cut_top(8.);
    let hint_r = a.cut_top(18.);
    if let Some(err) = error {
        ui.text(err, hint_r, 12., 500, c.warn);
    } else {
        ui.text(tr("Leave volume blank to keep it"), hint_r, 12., 400, c.dim);
    }

    a.cut_top(10.);
    let toggle_r = a.cut_top(38.);
    let mute_label = tr("Mute microphones");
    ui.toggle(toggle_r, 8., 10., p.mute_mic, mute_label, Act::PresetMute);
    let mut mute_text_r = toggle_r.inset(10., 0.);
    mute_text_r.cut_right(52.);
    ui.text(mute_label, mute_text_r, 13., 400, c.text);

    let cancel_r = actions.cut_left(158.);
    actions.cut_left(8.);
    let save_r = actions;
    ui.button(cancel_r, None, tr("Cancel"), Kind::Normal, Act::CancelPreset);
    ui.button(save_r, None, tr("Save"), Kind::Primary, Act::Submit(Field::PresetName));
}

fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) {
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(Quick::Main)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        ui.toggle(h.cut_right(46.0), 0.0, 12.0, on, title, act);
    }
    ui.text(title, h, 15.0, 600, ui.c.text);
}

/// Keep the primary action, the settings shortcut and the details action in either size.
#[allow(clippy::too_many_arguments)]
fn face(ui: &mut Ui, r: Rect, t: Tile, glyph: char, title: &str, sub: &str, state: Option<bool>, act: Act, more: Option<Act>) {
    let label = if sub.is_empty() { title.to_string() } else { format!("{title}: {sub}") };
    let role = if matches!(act, Act::Open(_) | Act::Url(_)) { Role::Button } else { state.map_or(Role::Button, Role::Toggle) };
    let on = state == Some(true);
    let c = ui.c;
    if !ui.st.cfg.quick.wide(t) {
        small(ui, r, glyph, title, on);
        let s = ui.spot(r, &label, 15.0, act);
        s.role = role;
        s.alt = page(t);
        s.tip = (!sub.is_empty()).then_some(label);
        if let Some(m) = more {
            let mr = rect(r.right() - 26.0, r.y, 26.0, 28.0);
            let arrow = rect(r.right() - 20.0, r.y + 7.0, 14.0, 14.0);
            ui.p.icon(g::RIGHT, arrow, 9.5, if on { c.on_accent } else { c.dim });
            ui.spot(mr, &format!("{title}: {}", tr("more")), 10.0, m).alt = page(t);
        }
        return;
    }
    if on {
        ui.chosen(r, 17.0, 0.24);
    } else {
        ui.plate(r, 17.0, c.card);
    }
    let s = ui.spot(r, &label, 17.0, act);
    s.role = role;
    s.alt = page(t);
    let mut a = r.inset(11.0, 0.0);
    let i = a.cut_left(36.0).center(36.0, 36.0);
    ui.p.circle(i.cx(), i.cy(), 18.0, if on { c.accent } else { c.track });
    ui.p.icon(glyph, i, 16.0, if on { c.on_accent } else { c.text });
    a.cut_left(10.0);
    if let Some(m) = more {
        let b = a.cut_right(22.0);
        ui.p.icon(g::RIGHT, b, 11.0, c.dim);
        ui.spot(rect(b.x - 6.0, r.y, r.right() - b.x + 6.0, r.h), &format!("{title}: {}", tr("more")), 17.0, m);
    }
    if sub.is_empty() {
        ui.text(title, rect(a.x, a.cy() - 9.0, a.w, 18.0), 13.0, 600, c.text);
    } else {
        ui.text(title, rect(a.x, a.cy() - 18.0, a.w, 18.0), 13.0, 600, c.text);
        ui.text(sub, rect(a.x, a.cy() + 1.0, a.w, 16.0), 11.5, 400, c.dim);
    }
}

fn small(ui: &mut Ui, r: Rect, glyph: char, label: &str, lit: bool) {
    let c = ui.c;
    if lit {
        ui.p.fill(r, 15.0, c.accent);
    } else {
        ui.plate(r, 15.0, c.card);
    }
    ui.p.icon(glyph, rect(r.x, r.y + 9.0, r.w, 24.0), 17.0, if lit { c.on_accent } else { c.text });
    let name = rect(r.x + 2.0, r.bottom() - 25.0, r.w - 4.0, 16.0);
    // The same name as in the settings, or a shorter one where a language has no room for it.
    let short = if label == tr("Do not disturb") && ui.p.measure(label, 10.8, 400) > name.w { tr("Quiet") } else { label };
    // Some languages need a little more room. Smaller letters are a little wider in proportion.
    let size = (10.8 * (name.w - 1.0) / ui.p.measure(short, 10.8, 400)).clamp(9.6, 10.8);
    ui.center(short, name, size, 400, if lit { c.on_accent } else { c.dim });
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => tr("Efficiency"),
        Mode::Balanced => tr("Balanced"),
        Mode::Performance => tr("Performance"),
    }
}

fn draw_tile(ui: &mut Ui, r: Rect, t: Tile) {
    let st = ui.st;
    let n = &st.net;
    let open = |q: Quick| Act::Open(What::Quick(q));
    match t {
        Tile::Network => {
            let name = match n.issue {
                Some(issue) => super::bar::access_label(issue),
                None if n.name.is_empty() => tr("Not connected"),
                None => &n.name,
            };
            match n.wifi {
                Some(on) if n.wireless || n.name.is_empty() => {
                    face(ui, r, t, if on { net_glyph(st) } else { g::WIFI[0] }, "Wi-Fi", if on { name } else { tr("Off") }, Some(on), Act::Wifi(!on), Some(open(Quick::Wifi)))
                }
                w => {
                    let act = if w.is_some() { open(Quick::Wifi) } else { page(t) };
                    face(ui, r, t, net_glyph(st), tr("Network"), name, Some(n.online), act, w.map(|_| open(Quick::Wifi)))
                }
            }
        }
        Tile::Bluetooth => {
            let on = n.bluetooth.unwrap_or(false);
            // Of several the one that needs charging first.
            let device = n.devices.iter().filter(|d| d.connected).min_by_key(|d| d.battery.unwrap_or(u8::MAX));
            let device = device.map(|d| d.battery.map_or(d.name.clone(), |v| format!("{} · {}", smooth_core::i18n::percent(v), d.name)));
            let sub = match &device {
                _ if n.bluetooth.is_none() => tr("Not available"),
                _ if !on => tr("Off"),
                Some(d) => d,
                None => tr("On"),
            };
            face(ui, r, t, g::BLUETOOTH, "Bluetooth", sub, Some(on), Act::Bluetooth(!on), n.bluetooth.map(|_| open(Quick::Bluetooth)));
        }
        Tile::Sound => {
            let out = st.sound.devices.iter().find(|d| d.id == st.sound.device);
            let glyph = if out.is_some_and(|d| d.headphones) { g::HEADPHONES } else { g::SPEAKER };
            face(ui, r, t, glyph, tr("Sound"), out.map_or(tr("No output"), |d| &d.name), Some(!st.sound.muted && out.is_some()), Act::Mute, Some(open(Quick::Sound)));
        }
        Tile::Power => {
            let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
            let saver = st.saver_status() == Some(true);
            let sub = if saver { tr("Battery saver") } else { plan };
            face(ui, r, t, if saver { g::LEAF } else { g::SPEED }, tr("Power"), sub, Some(saver), open(Quick::Power), Some(open(Quick::Power)));
        }
        Tile::Vpn => {
            let on = n.vpns.iter().find(|v| v.connected);
            let sub = match &n.dialing {
                Some((_, connect)) => under_way(*connect),
                None if n.vpn_unavailable => tr("Not available"),
                None => on.map_or(tr("Not connected"), |v| &v.name),
            };
            face(ui, r, t, g::VPN, "VPN", sub, Some(on.is_some()), dial(st), Some(open(Quick::Vpn)));
        }
        _ => simple_tile(ui, r, t),
    }
}

fn simple_tile(ui: &mut Ui, r: Rect, t: Tile) {
    let (st, dark) = (ui.st, ui.c.dark);
    let (mut glyph, mut name) = tile(t);
    let (on, act) = match t {
        Tile::Quiet => (Some(st.cfg.alerts.do_not_disturb), Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true))),
        Tile::Focus => {
            let on = st.timer.as_ref().is_some_and(|t| t.focus || t.rounds.is_some());
            (Some(on), if on { Act::TimerStop } else { Act::Focus })
        }
        Tile::Theme => {
            name = if dark { tr("Dark") } else { tr("Light") };
            (Some(dark), Act::Set(Rc::new(move |c| c.look.theme = if dark { Theme::Light } else { Theme::Dark })))
        }
        Tile::Screenshot => (None, Act::Url("ms-screenclip:".into())),
        Tile::ColourPicker => (None, Act::ColorPicker),
        Tile::NightLight => (st.night, st.night.map_or(page(t), |on| Act::Night(!on))),
        Tile::DarkMode => (Some(st.all_dark), Act::AllDark(!st.all_dark)),
        Tile::Airplane => (st.net.airplane, st.net.airplane.map_or(page(t), |on| Act::Airplane(!on))),
        Tile::Hotspot => (st.net.hotspot, st.net.hotspot.map_or(page(t), |on| Act::Hotspot(!on))),
        // Windows lets nobody else switch it.
        Tile::BatterySaver => (st.saver_status(), page(t)),
        Tile::Microphones => {
            let quiet = st.sound.quiet == Some(true);
            (glyph, name) = if quiet { (g::MIC_OFF, tr("Muted")) } else { (g::MIC, tr("Microphone")) };
            (st.sound.quiet, st.sound.quiet.map_or(page(t), |on| Act::Quiet(!on)))
        }
        Tile::Cast => (None, Act::Url("ms-settings-connectabledevices:devicediscovery".into())),
        Tile::Accessibility => (None, page(t)),
        Tile::Project => (None, Act::Url(smooth_platform::util::system("DisplaySwitch.exe"))),
        Tile::Keyboard => (None, Act::Url(smooth_platform::util::system("osk.exe"))),
        _ => return,
    };
    let sub = if ui.st.cfg.quick.wide(t) { on.map_or("", |v| if v { tr("On") } else { tr("Off") }) } else { "" };
    face(ui, r, t, glyph, name, sub, on, act, None);
}

fn small_tiles(ui: &mut Ui, mut a: Rect) {
    for row in tiles(ui.st, false).chunks(SMALL.0) {
        for (t, r) in row.iter().zip(a.cut_top(SMALL.1).columns(SMALL.0, 8.0)) {
            draw_tile(ui, r, *t);
        }
        a.cut_top(8.0);
    }
}

/// What a slider is set to, at its end. The filled part may reach into the text, which changes its colour there.
fn level(ui: &mut Ui, r: Rect, v: f32, text: &str) {
    if !ui.st.cfg.quick.percent {
        return;
    }
    let (mut rest, c) = (r, ui.c);
    let full = rest.cut_left(r.h + (r.w - r.h) * v.clamp(0.0, 1.0));
    for (part, ink) in [(full, c.on_accent), (rest, c.text)] {
        ui.p.clip(part);
        ui.right(text, r.inset(14.0, 0.0), 12.5, 600, ink);
        ui.p.unclip();
    }
}

fn privacy(st: &State, monitor: isize) -> Option<(bool, Act)> {
    let screen = st.displays.iter().find(|d| d.monitor == monitor)?;
    let keys = screen.outputs().map(str::to_owned).collect::<Vec<_>>();
    let on = st.private_previews(monitor);
    let act = Act::Set(Rc::new(move |cfg| {
        for key in &keys {
            cfg.bar.on_screen(key, |s| s.private_previews = !on);
        }
    }));
    Some((on, act))
}

fn privacy_row(ui: &mut Ui, r: Rect, on: bool, act: Act) {
    let label = tr("Hide previews on this screen");
    let sub = tr("Smooth: windows, recents, clipboard and notifications");
    ui.plate(r, 12.0, ui.c.card);
    ui.p.icon(g::SHIELD, rect(r.x + 14.0, r.cy() - 8.0, 16.0, 16.0), 16.0, if on { ui.c.accent } else { ui.c.dim });
    let (x, w) = (r.x + 42.0, r.w - 106.0);
    ui.text(label, rect(x, r.y + 8.0, w, 18.0), 13.0, 600, ui.c.text);
    ui.text(sub, rect(x, r.y + 27.0, w, 16.0), 11.5, 400, ui.c.dim);
    ui.toggle(r, 10.0, 12.0, on, label, act);
}

fn wide_tiles(ui: &mut Ui, a: &mut Rect) {
    let all = tiles(ui.st, true);
    let mut area = a.cut_top(tiles_height(all.len(), WIDE));
    for row in all.chunks(WIDE.0) {
        // One without a neighbour has the row for itself.
        for (t, r) in row.iter().zip(area.cut_top(WIDE.1).columns(row.len(), 8.0)) {
            draw_tile(ui, r, *t);
        }
        area.cut_top(8.0);
    }
}

/// Let wide tiles scroll with small tiles first, then include the tray if
/// pinning it leaves less than one row. Keep the volume and footer fixed.
fn scrolling(st: &State, ctx: Ctx) -> (bool, bool) {
    if st.mixer {
        let foot = foot_height(st);
        let room = size(st, ctx, Quick::Main).1 - 2. * PAD - 48. - foot;
        return (false, foot > 36. && room < 28. + 56. + 12.);
    }
    let sliders = if st.screens.is_empty() { 48.0 } else { 96.0 };
    let shortcuts = if st.cfg.quick.shortcuts.is_empty() { 0.0 } else { 44.0 };
    let foot = foot_height(st);
    let room = ctx.h - 24.0 - 2.0 * PAD - foot - sliders - shortcuts;
    (tiles_height(tiles(st, true).len(), WIDE) + SMALL.1 > room, foot > 36. && room < SMALL.1)
}

fn tray_section(ui: &mut Ui, a: &mut Rect) {
    let icons = tray(ui.st);
    if !icons.is_empty() {
        let mut heading = a.cut_top(28.0).inset(4.0, 0.0);
        let label = tr("Pin icons");
        let width = ui.p.measure(label, 13.0, 600) + 40.0;
        ui.button(heading.cut_right(width), Some(g::PIN), label, Kind::Normal, Act::Open(What::Quick(Quick::Tray)));
        ui.text(tr("In the background"), heading, 12.5, 600, ui.c.dim);
        tray_rows(ui, a, &icons, TRAY_COLS);
        a.cut_top(8.0);
    }
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let (together, scroll_tray) = scrolling(st, ui.ctx);
    if !st.mixer && !together {
        wide_tiles(ui, &mut a);
    }
    if !st.mixer && !st.screens.is_empty() {
        let mut r = a.cut_top(38.);
        let displays = Act::Open(What::Quick(Quick::Displays));
        if let Some(s) = brightness(st, ui.ctx) {
            if st.screens.len() > 1 || s.monitor != ui.ctx.monitor {
                ui.icon_button(r.cut_right(38.), g::RIGHT, tr("Display brightness"), displays);
                r.cut_right(6.);
            }
            ui.slider(r, s.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(s.monitor));
            level(ui, r, s.level, &percent(s.level));
        } else {
            ui.button(r, Some(g::SUN), tr("Display brightness"), Kind::Normal, displays);
        }
        a.cut_top(10.0);
    }
    let mut volume = a.cut_top(38.0);
    let button = volume.cut_right(38.0);
    volume.cut_right(6.0);
    let loud = if st.sound.muted { 0.0 } else { st.sound.volume };
    ui.slider(volume, loud, Some(volume_glyph(st)), tr("Volume"), Slide::Volume).alt = Act::Open(What::Quick(Quick::Sound));
    level(ui, volume, loud, &if st.sound.muted { tr("Muted").to_string() } else { percent(loud) });
    a.cut_top(10.0);

    let label = tr("Volume mixer");
    let toggle = ui.icon_button(button, if st.mixer { g::UP } else { g::DOWN }, label, Act::Mixer);
    toggle.role = Role::Toggle(st.mixer);
    toggle.tip = Some(label.into());

    // In the mixer keep master volume above the scrolling sessions.
    let shortcuts = &st.cfg.quick.shortcuts;
    if !st.mixer && !shortcuts.is_empty() {
        for (path, r) in shortcuts.iter().zip(a.cut_top(36.0).columns(shortcuts.len(), 6.0)) {
            let name = std::path::Path::new(path).file_stem().and_then(|n| n.to_str()).unwrap_or(path);
            ui.button(r, None, name, Kind::Normal, Act::Url(path.clone())).tip = Some(path.clone());
        }
        a.cut_top(8.0);
    }
    let all = small_height(st) + if together { tiles_height(tiles(st, true).len(), WIDE) } else { 0.0 };
    let privacy = privacy(st, ui.ctx.monitor);
    let room = a.h - foot_height(st) - if scroll_tray { 0.0 } else { drives_height(st) };
    // Don't push an otherwise complete row of shortcuts below the fold.
    let full = !st.mixer && privacy.is_some() && room >= all + PRIVACY_ROW;
    let available = if scroll_tray {
        a.h - 36.
    } else if st.mixer {
        room
    } else {
        all.min(room - if full { PRIVACY_ROW } else { 0.0 })
    };
    let mut area = a.cut_top(available.max(0.));
    if scroll_tray {
        let content = if st.mixer { 28. + session_height(st) } else { all };
        ui.out.body = Some((area, content + foot_height(st) - 36.));
    } else if st.mixer {
        ui.text(label, area.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        area.cut_bottom(12.0);
        ui.out.body = Some((area, session_height(st)));
    } else if together || area.h < all - 1.0 {
        // A low screen has no room for all of them at once.
        area.cut_bottom(8.0);
        ui.out.body = Some((area, (all - 12.0).max(0.0)));
    } else {
        small_tiles(ui, area);
    }
    if !scroll_tray {
        for d in drives(st) {
            drive(ui, a.cut_top(46.0), d);
            a.cut_top(8.0);
        }
        tray_section(ui, &mut a);
    }
    let mut foot = a.cut_bottom(36.0);
    ui.icon_button(foot.cut_right(36.0), g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power)));
    ui.icon_button(foot.cut_right(36.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    ui.icon_button(foot.cut_right(36.0), g::LOCK, tr("Lock"), Act::Session(Session::Lock));
    if let Some((on, act)) = privacy {
        if full {
            privacy_row(ui, a.cut_top(52.0), on, act);
        } else {
            let r = foot.cut_right(36.0);
            if on {
                ui.chosen(r, 16.0, 0.18);
            }
            let label = tr("Hide previews on this screen");
            let s = ui.icon_button(r, g::SHIELD, label, act);
            s.role = Role::Toggle(on);
            s.tip = Some(format!("{label} · {}", tr("Smooth: windows, recents, clipboard and notifications")));
        }
    }
    if let Some(b) = &st.battery {
        let mut hit = foot;
        draw_battery(ui, foot.cut_left(24.0), 18.0, b, battery_color(b, &c, c.text));
        foot.cut_left(6.0);
        let left = b.minutes.map(|m| format!(" · {}", smooth_core::i18n::span(m as i64 * 60))).unwrap_or_default();
        let text = smooth_core::i18n::percent(b.percent) + &left;
        let w = ui.p.measure(&text, 12.5, 400) + 2.0;
        let spot = ui.spot(hit.cut_left(30. + w), tr("Power settings"), 12., Act::Open(What::Quick(Quick::Power)));
        spot.alt = page(Tile::Power);
        spot.tip = Some(tr("Power settings").into());
        ui.text(&text, foot.cut_left(w), 12.5, 400, c.dim);
        foot.cut_left(14.0);
    }
    if let Some(m) = st.in_use.microphone.first() {
        ui.p.icon(g::MIC, foot.cut_left(20.0), 14.0, c.warn);
        foot.cut_left(6.0);
        let name = st.app_name(m);
        let whole = tr("{} is listening").replace("{}", &name);
        // Next to the battery there is often only room for the name.
        ui.text(if ui.p.measure(&whole, 12.5, 400) <= foot.w { &whole } else { &name }, foot, 12.5, 400, c.dim);
    }
}

/// A click opens it, the button lets go of it.
fn drive(ui: &mut Ui, r: Rect, d: &Drive) {
    let c = ui.c;
    let (name, going) = (d.name(), ui.st.ejecting.contains(&d.number));
    let free = || d.free().map(|n| tr("{} free").replace("{}", &bytes(n))).unwrap_or_default();
    let sub = if going { tr("Ejecting…").into() } else { free() };
    ui.card(r);
    let mut q = r.inset(14.0, 0.0);
    ui.p.icon(g::USB, q.cut_left(20.0), 16.0, c.text);
    q.cut_left(12.0);
    let label = tr("Eject");
    let b = q.cut_right(ui.p.measure(label, 12.0, 600) + 24.0);
    let b = b.center(b.w, 28.0);
    q.cut_right(8.0);
    ui.text(&name, if sub.is_empty() { q } else { rect(q.x, q.y + 5.0, q.w, 19.0) }, 13.0, 600, c.text);
    ui.text(&sub, rect(q.x, q.y + 23.0, q.w, 16.0), 11.5, 400, c.dim);
    if let Some(first) = d.disks.first().filter(|_| !going) {
        ui.spot(r, &name, 16.0, Act::Url(format!("{}:\\", first.letter))).detail = sub;
        ui.plate(b, 10.0, c.track);
        ui.center(label, b, 12.0, 600, c.text);
        ui.spot(b, &format!("{label}: {name}"), 10.0, Act::Eject(d.number));
    }
}

/// What the battery is doing, in words.
pub fn battery(b: &smooth_platform::power::Battery) -> String {
    if b.charging {
        tr("Charging").to_string()
    } else if b.plugged {
        tr("Plugged in").to_string()
    } else {
        b.minutes.map_or(tr("On battery").to_string(), |m| tr("{} left").replace("{}", &smooth_core::i18n::span(m as i64 * 60)))
    }
}

fn refresh_button(ui: &mut Ui, foot: &mut Rect, busy: bool, act: Act) {
    let refresh = foot.cut_left(132.0);
    foot.cut_left(8.0);
    if busy {
        ui.button(refresh, None, tr("Refreshing…"), Kind::Quiet, Act::None).glow = None;
    } else {
        ui.button(refresh, Some(g::REFRESH), tr("Refresh"), Kind::Normal, act);
    }
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let mut foot = a.cut_bottom(36.0);
    if on {
        let refresh = foot.cut_left(36.);
        foot.cut_left(8.0);
        if st.net.scanning {
            ui.icon_button(refresh, g::REFRESH, tr("Refreshing…"), Act::None).glow = None;
        } else {
            ui.icon_button(refresh, g::REFRESH, tr("Refresh"), Act::RefreshWifi);
        }
        let settings = foot.cut_right(36.);
        foot.cut_right(8.);
        let phone = foot.cut_right(36.);
        foot.cut_right(8.);
        ui.button(foot, Some(g::HOTSPOT), tr("Windows networks"), Kind::Normal, Act::Url(WINDOWS_WIFI.into())).tip = Some(tr("Phone Link instant hotspot").into());
        ui.icon_button(phone, g::PHONE, "Phone Link", Act::Url(PHONE_LINK.into()));
        ui.icon_button(settings, g::SETTINGS, tr("Network settings"), Act::Url(WIFI_SETTINGS.into()));
    } else {
        ui.button(foot, Some(g::SETTINGS), tr("Network settings"), Kind::Normal, Act::Url(WIFI_SETTINGS.into()));
    }
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::WIFI[0], tr("Wi-Fi is off"), "");
    } else if st.net.blocked && st.net.networks.is_empty() {
        ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::PLACE, tr("Windows hides the network list"), tr("Allow location access for desktop apps"));
        ui.button(rect(a.cx() - 90.0, a.bottom() - 110.0, 180.0, 34.0), None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-location".into()));
    } else if st.net.networks.is_empty() {
        ui.empty(a, g::WIFI[4], tr("Looking for networks…"), "");
    } else {
        if st.net.blocked {
            let mut bar = a.cut_top(34.0);
            let btn = bar.cut_right(30.0);
            ui.icon_button(rect(btn.x, btn.cy() - 15.0, 30.0, 30.0), g::PLACE, tr("Allow location access for desktop apps"), Act::Url("ms-settings:privacy-location".into()));
            bar.cut_right(8.0);
            ui.text(tr("Saved networks"), bar, 13.0, 600, ui.c.dim);
        }
        let more = wifi_extra_rows(st);
        ui.out.body = Some((a, st.net.networks.len() as f32 * 48.0 + more as f32 * 46.0));
    }
}

/// What a click on a paired device does. Only headphones and speakers can be asked, and one that was asked is left alone
/// until it has answered. Windows knows more about the others.
fn device(st: &State, d: &Bluetooth) -> Option<Act> {
    match st.net.asked(d) {
        Some(a) if !a.failed => None,
        _ if d.audio => Some(Act::Device(d.container, !d.connected)),
        _ => Some(Act::Url(DEVICES.into())),
    }
}

/// Saved rows can be expanded without joining. A failed join still offers Forget.
fn opened(st: &State, w: &Wifi) -> bool {
    let is = |n: &Option<String>| n.as_deref() == Some(&w.ssid);
    !is(&st.net.joining) && (w.connected || w.known) && is(&st.wifi_open)
}

fn wifi_extra_rows(st: &State) -> usize {
    st.net.networks.iter().map(|w| usize::from(opened(st, w)) + usize::from(st.wifi_ask.as_deref() == Some(&w.ssid))).sum()
}

/// What a click on a network does. The one in use is not given up before somebody has seen what the button says,
/// and one that is being joined is left alone.
fn click(st: &State, w: &Wifi) -> Option<Act> {
    match () {
        _ if st.net.joining.as_deref() == Some(&w.ssid) => None,
        _ if w.connected || st.net.blocked => Some(Act::Network(w.ssid.clone())),
        _ => Some(Act::Connect(w.ssid.clone(), w.secure && !w.known)),
    }
}

/// What a click on the tile does: with a single VPN there is nothing to choose.
fn dial(st: &State) -> Act {
    let all = &st.net.vpns;
    let mut active = all.iter().filter(|v| v.connected);
    match (active.next(), all.as_slice()) {
        _ if st.net.dialing.is_some() => Act::Open(What::Quick(Quick::Vpn)),
        (Some(v), _) if v.app => Act::Open(What::Quick(Quick::Vpn)),
        (Some(_), _) if active.next().is_some() => Act::Open(What::Quick(Quick::Vpn)),
        (Some(v), _) => Act::Vpn(v.name.clone(), false),
        (_, [v]) => Act::Vpn(v.name.clone(), true),
        (_, []) => page(Tile::Vpn),
        _ => Act::Open(What::Quick(Quick::Vpn)),
    }
}

fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let mut foot = a.cut_bottom(36.0);
    if on || st.hub_enabled() {
        refresh_button(ui, &mut foot, on && st.refreshing_devices() || st.hub.busy, Act::RefreshBluetooth);
    }
    ui.button(foot, Some(g::ADD), tr("Devices"), Kind::Normal, Act::Url(DEVICES.into()));
    a.cut_bottom(10.0);
    if st.hub_enabled() {
        let mut h = st.hub.height();
        if on {
            h += 28.0 + st.net.devices.len() as f32 * 48.0;
            if st.forget_device.is_some() {
                h += 46.0;
            }
        }
        ui.out.body = Some((a, h));
    } else if !on {
        ui.empty(a, g::BLUETOOTH, tr("Bluetooth is off"), "");
    } else if st.net.devices.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("No paired devices"), "");
    } else {
        let extra = if st.forget_device.is_some() { 46.0 } else { 0.0 };
        ui.out.body = Some((a, st.net.devices.len() as f32 * 48.0 + extra));
    }
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Power"), None);
    if let Some(on) = st.saver_status() {
        let mut r = a.cut_top(38.);
        let state = if on { tr("On") } else { tr("Off") };
        ui.button(r, Some(g::LEAF), &format!("{}: {}", tr("Battery saver"), state), Kind::Normal, page(Tile::BatterySaver)).tip = Some(tr("Windows settings").into());
        r.cut_right(12.);
        ui.right("↗", r, 12.5, 600, c.dim);
        a.cut_top(10.);
    }
    if let Some(b) = &st.battery {
        let mut r = a.cut_top(64.0);
        a.cut_top(12.0);
        ui.card(r);
        r = r.inset(16.0, 0.0);
        let ring = r.cut_left(44.0);
        let col = battery_color(b, &c, c.good);
        ui.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, b.percent as f32 / 100.0, col, c.track);
        r.cut_left(12.0);
        ui.text(&smooth_core::i18n::percent(b.percent), rect(r.x, r.cy() - 21.0, r.w, 22.0), 17.0, 600, c.text);
        ui.text(&battery(b), rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
    }
    if let Some(m) = st.mode {
        ui.text(tr("Mode"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(12.0);
    }
    ui.text(tr("Plan"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    ui.button(a.cut_bottom(36.0), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
    a.cut_bottom(8.0);
    ui.out.body = Some((a, st.plans.len() as f32 * 42.0));
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act) {
    let c = ui.c;
    if on {
        ui.chosen(r, 12.0, 0.22);
    } else {
        ui.plate(r, 12.0, c.card);
    }
    let mut a = r.inset(14.0, 0.0);
    if on {
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, 13.0, if on { 600 } else { 400 }, c.text);
    ui.spot(r, label, 12.0, act).role = Role::Radio(on);
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Displays => {
            for s in &st.screens {
                let name = display_name(st, s.monitor);
                ui.text(&name, a.cut_top(28.), 12.5, 600, c.dim);
                let r = a.cut_top(38.);
                ui.slider(r, s.level, Some(g::SUN), &name, Slide::Display(s.monitor));
                level(ui, r, s.level, &percent(s.level));
                a.cut_top(8.);
            }
        }
        Quick::Tray => {
            for i in every_tray(st) {
                let r = a.cut_top(46.0).inset(0.0, 2.0);
                let key = st.tray[i].pin_key.clone();
                let label = tray_label(st, i);
                let on = st.cfg.bar.tray_pins.contains(&key);
                let hidden = st.cfg.bar.tray_hidden.contains(&key);
                ui.plate(r, 13.0, c.card);
                let mut row = r.inset(12.0, 0.0);
                if hidden {
                    let label = tr("Show again");
                    let w = ui.p.measure(label, 13.0, 600) + 24.0;
                    ui.button(row.cut_right(w).center(w, 28.0), None, label, Kind::Normal, toggle_hidden(key));
                    row.cut_right(8.0);
                } else {
                    ui.toggle(r, 12.0, 13.0, on, &label, toggle_pin(key.clone()));
                    row.cut_right(50.0);
                    if on {
                        let show = st.cfg.bar.tray_text.contains(&key);
                        let btn = row.cut_right(28.0).center(28.0, 28.0);
                        if show {
                            ui.plate(btn, 14.0, c.track);
                        }
                        ui.icon_button(btn, g::TEXT, text_action(show), toggle_text(key.clone())).role = Role::Toggle(show);
                        row.cut_right(4.0);
                    }
                    ui.icon_button(row.cut_right(28.0).center(28.0, 28.0), g::HIDE, tr("Hide this icon"), toggle_hidden(key)).tip = Some(tr("Hide this icon").into());
                    row.cut_right(6.0);
                }
                ui.picture(&IconRef::File(format!("tray:{i}")), row.cut_left(22.0).center(16.0, 16.0));
                row.cut_left(10.0);
                ui.text(&label, row, 13.0, 500, if hidden { c.dim } else { c.text });
            }
        }
        Quick::Wifi => {
            for w in &st.net.networks {
                let mut r = a.cut_top(48.0).inset(0.0, 2.0);
                let act = click(st, w);
                let joining = act.is_none();
                let warning = match st.net.wifi_issue(w) {
                    Some(AccessIssue::Constrained) if !joining => {
                        let bw = (ui.p.measure(tr("Sign in"), 12.0, 600) + 28.0).min(116.0);
                        let br = rect(r.right() - 6.0 - bw, r.cy() - 15.0, bw, 30.0);
                        r.cut_right(bw + 10.0);
                        ui.button(br, None, tr("Sign in"), Kind::Normal, Act::Url(PORTAL.into()));
                        Some(tr("Sign-in may be needed"))
                    }
                    Some(issue) if !joining => Some(super::bar::access_label(issue)),
                    _ => None,
                };
                if let Some(act) = act {
                    let spot = ui.spot(r, &w.ssid, 12.0, act);
                    spot.alt = if w.known || w.connected { Act::Network(w.ssid.clone()) } else { Act::Url(WIFI_SETTINGS.into()) };
                    spot.role = Role::Radio(w.connected);
                    if let Some(message) = warning {
                        spot.detail = message.into();
                    }
                }
                let mut r = r.inset(12.0, 0.0);
                let icon = if st.net.blocked {
                    if w.connected {
                        g::WIFI[4]
                    } else {
                        g::WIFI[0]
                    }
                } else {
                    g::WIFI[(w.signal as usize / 25).clamp(1, 4)]
                };
                ui.p.icon(icon, r.cut_left(20.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if joining {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    ui.text(tr("Connecting…"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else if w.connected {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    let (sub, col) = match warning {
                        Some(msg) => (msg, c.warn),
                        None => (tr("Connected"), c.dim),
                    };
                    ui.text(sub, rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, col);
                } else if st.net.failed.as_deref() == Some(&w.ssid) {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 400, c.text);
                    ui.text(tr("Could not connect"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.warn);
                } else {
                    ui.text(&w.ssid, r, 13.0, 400, c.text);
                }
                if opened(st, w) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    if st.wifi_forget.as_deref() == Some(&w.ssid) {
                        ui.button(f.cut_right(84.0), None, tr("Forget"), Kind::Primary, Act::Forget(w.ssid.clone()));
                        f.cut_right(8.0);
                        ui.button(f.cut_right(84.0), None, tr("Cancel"), Kind::Normal, Act::AskForget(None));
                        f.cut_right(8.0);
                        f.cut_left(12.0);
                        ui.text(tr("Forget this network?"), f, 13.0, 400, c.text);
                    } else {
                        let settings = f.cut_right(36.);
                        f.cut_right(8.);
                        let (label, url) = if w.known { (tr("Saved networks"), KNOWN_WIFI) } else { (tr("Network settings"), WIFI_SETTINGS) };
                        ui.icon_button(settings, g::SETTINGS, label, Act::Url(url.into()));
                        if w.connected {
                            let half = if w.known { (f.w - 8.0) / 2.0 } else { f.w };
                            ui.button(f.cut_left(half), None, tr("Disconnect"), Kind::Normal, Act::Disconnect(w.ssid.clone(), w.profile.clone()));
                            f.cut_left(8.0);
                        } else if w.known {
                            let half = (f.w - 8.0) * 0.5;
                            ui.button(f.cut_left(half), None, tr("Connect"), Kind::Primary, Act::Connect(w.ssid.clone(), false));
                            f.cut_left(8.0);
                        }
                        if w.known {
                            ui.button(f, None, tr("Forget"), Kind::Normal, Act::AskForget(Some(w.ssid.clone())));
                        }
                    }
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    ui.button(f.cut_right(90.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(4.0);
                    let eye = f.cut_right(34.0);
                    ui.icon_button(eye, if st.wifi_show { g::HIDE } else { g::SEE }, tr("Show password"), Act::ShowPassword).role = Role::Toggle(st.wifi_show);
                    f.cut_right(4.0);
                    ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), 13.0);
                }
            }
        }
        Quick::Bluetooth => {
            if st.hub_enabled() {
                let status = if st.hub.busy {
                    tr("Refreshing…").to_string()
                } else if let Some(err) = st.hub.error {
                    tr(err).to_string()
                } else if st.hub.devices.is_empty() {
                    tr("No wireless devices").to_string()
                } else {
                    st.hub.checked.map_or_else(String::new, |t| super::home::ago(st, super::bar::utc(st) - t.elapsed().as_secs() as i64))
                };
                let title = format!("BatteryHub · {status}");
                let col = if st.hub.error.is_some() { c.warn } else { c.dim };
                ui.text(&title, a.cut_top(28.).inset(12., 0.), 12.5, 600, col);
                for d in &st.hub.devices {
                    let mut parts = Vec::new();
                    if !d.via.is_empty() {
                        parts.push(d.via.clone());
                    }
                    if d.charging {
                        parts.push(tr("Charging").to_string());
                    }
                    if d.asleep {
                        parts.push(tr("Sleeping").to_string());
                    }
                    if let Some(at) = d.measured_at {
                        parts.push(super::home::ago(st, at));
                    }
                    let sub = parts.join(" · ");
                    let bat_color = if d.asleep {
                        c.dim
                    } else if d.charging {
                        c.good
                    } else {
                        device_color(d.percent, &c)
                    };
                    line(ui, a.cut_top(48.), (Tile::Bluetooth, device_glyph(d.kind)), &d.name, (&sub, c.dim), !d.asleep, Some((d.percent, bat_color)), None);
                }
                if st.net.bluetooth != Some(true) {
                    return;
                }
                let title = if st.net.devices.is_empty() { tr("No paired devices") } else { "Bluetooth" };
                ui.text(title, a.cut_top(28.0).inset(12.0, 0.0), 12.5, 600, c.dim);
            }
            for d in &st.net.devices {
                let confirming = st.forget_device == Some(d.container);
                let removing = st.removing_device == Some(d.container);
                let mut r = a.cut_top(48.0).inset(0.0, 2.0);
                let del = r.cut_right(32.0).inset(0.0, 6.0);
                r.cut_right(4.0);
                let (sub, col) = if removing {
                    (tr("Removing…"), c.dim)
                } else {
                    match st.net.asked(d) {
                        Some(a) if !a.failed => (under_way(a.connect), c.dim),
                        Some(a) => (if a.connect { tr("Could not connect") } else { tr("That did not work") }, c.warn),
                        None => (if d.connected { tr("Connected") } else { tr("Paired") }, c.dim),
                    }
                };
                let act = if confirming || removing { None } else { device(st, d) };
                let bat = d.battery.map(|b| (b, device_color(b, &c)));
                line(ui, r, (Tile::Bluetooth, device_glyph(d.kind)), &d.name, (sub, col), d.connected, bat, act);
                if confirming {
                    let mut f = a.cut_top(46.0).inset(0.0, 7.0);
                    ui.button(f.cut_right(84.0), None, tr("Cancel"), Kind::Normal, Act::AskUnpair(None));
                    f.cut_right(8.0);
                    ui.button(f.cut_right(84.0), None, tr("Forget"), Kind::Primary, Act::Unpair(d.container));
                    f.cut_right(8.0);
                    f.cut_left(12.0);
                    ui.text(tr("Forget this device?"), f, 13.0, 400, c.text);
                } else if st.can_forget_device(d.container) {
                    ui.icon_button(del, g::DELETE, &format!("{} {}", tr("Forget"), d.name), Act::AskUnpair(Some(d.container)));
                }
            }
        }
        Quick::Vpn => {
            for v in &st.net.vpns {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let (sub, act) = match &st.net.dialing {
                    _ if v.app => (tr("Active adapter · Managed by app"), None),
                    Some((name, connect)) if *name == v.name => (under_way(*connect), None),
                    _ => (if v.connected { tr("Connected") } else { tr("Not connected") }, Some(Act::Vpn(v.name.clone(), !v.connected))),
                };
                line(ui, r, (Tile::Vpn, g::VPN), &v.name, (sub, c.dim), v.connected, None, act);
            }
        }
        Quick::Sound => {
            if let Some(p) = &st.preset_draft {
                let error = if st.sound.output(&p.output).is_none() { Some(tr("Not available")) } else { st.preset_error };
                return preset_editor(ui, a, p, error);
            }
            if let Some(message) = st.preset_error {
                ui.text(message, a.cut_top(28.), 13., 500, c.warn);
            }
            for p in &st.cfg.quick.sound_presets {
                preset_card(ui, a.cut_top(56.).inset(0., 2.), p, st.sound.output(&p.output).is_some(), st.remove_preset.as_ref() == Some(&p.name));
            }
            // Windows also has spatial sound, and an output of its own for each app.
            part(ui, a.cut_top(28.0), tr("Play through"), "ms-settings:sound");
            for d in &st.sound.devices {
                let r = a.cut_top(44.0).inset(0.0, 2.0);
                choice(ui, r, &d.name, d.id == st.sound.device, Act::Output(d.id.clone()));
            }
            a.cut_top(12.0);
            part(ui, a.cut_top(28.0), tr("Apps"), "ms-settings:apps-volume");
            a.cut_top(4.0);
            sessions(ui, a);
        }
        Quick::Power => {
            for p in &st.plans {
                choice(ui, a.cut_top(42.0).inset(0.0, 2.0), &p.name, p.active, Act::Plan(p.id));
            }
        }
        Quick::Main => {
            let (together, scroll_tray) = scrolling(st, ui.ctx);
            if st.mixer {
                if scroll_tray {
                    ui.text(tr("Volume mixer"), a.cut_top(28.).inset(4., 0.), 12.5, 600, c.dim);
                }
                sessions(ui, a.cut_top(session_height(st)));
            } else {
                if together {
                    wide_tiles(ui, &mut a);
                }
                small_tiles(ui, a.cut_top(small_height(st)));
            }
            if scroll_tray {
                tray_section(ui, &mut a);
            }
        }
    }
}

/// A heading with the way to the page of Windows that can do more.
fn part(ui: &mut Ui, r: Rect, title: &str, page: &str) {
    let mut r = r.inset(4.0, 0.0);
    let more = tr("Windows settings");
    let b = ui.icon_button(r.cut_right(28.0).center(28.0, 28.0), g::SETTINGS, &format!("{title}: {more}"), Act::Url(page.into()));
    b.tip = Some(more.into());
    ui.text(title, r, 12.5, 600, ui.c.dim);
}

fn under_way(connect: bool) -> &'static str {
    if connect {
        tr("Connecting…")
    } else {
        tr("Disconnecting…")
    }
}
/// Something that can be connected, and how things stand. Without anything to do it is left alone.
#[allow(clippy::too_many_arguments)]
fn line(ui: &mut Ui, r: Rect, (t, glyph): (Tile, char), name: &str, (sub, col): (&str, smooth_core::color::Color), on: bool, battery: Option<(u8, smooth_core::color::Color)>, act: Option<Act>) {
    let c = ui.c;
    let mut q = r.inset(12.0, 0.0);
    ui.p.icon(glyph, q.cut_left(20.0), 15.0, if on { c.accent } else { c.dim });
    q.cut_left(12.0);
    match &act {
        Some(Act::Device(_, connect) | Act::Vpn(_, connect)) => {
            let label = if *connect { tr("Connect") } else { tr("Disconnect") };
            let b = q.cut_right(ui.p.measure(label, 12.0, 600) + 22.0);
            let b = b.center(b.w, 28.0);
            ui.plate(b, 10.0, c.track);
            ui.center(label, b, 12.0, 600, c.text);
        }
        Some(_) => ui.p.icon(g::RIGHT, q.cut_right(12.0), 11.0, c.faint),
        None => {}
    }
    if let Some((b, col)) = battery {
        q.cut_right(if act.is_some() { 10.0 } else { 0.0 });
        ui.right(&smooth_core::i18n::percent(b), q.cut_right(44.0), 12.5, 600, col);
    }
    q.cut_right(8.0);
    ui.text(name, rect(q.x, q.y + 4.0, q.w, 20.0), 13.0, 600, c.text);
    ui.text(sub, rect(q.x, q.y + 22.0, q.w, 16.0), 11.5, 400, col);
    if let Some(act) = act {
        let s = ui.spot(r, name, 12.0, act);
        s.detail = sub.into();
        s.alt = page(t);
    }
}

fn session_height(st: &State) -> f32 {
    st.sound.sessions.len().max(1) as f32 * 56.0
}

fn sessions(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if st.sound.sessions.is_empty() {
        ui.text(tr("Nothing is playing"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.faint);
    }
    for s in &st.sound.sessions {
        let mut r = a.cut_top(56.0).inset(4.0, 2.0);
        let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
        let i = r.cut_left(32.0).center(30.0, 30.0);
        if s.exe.is_empty() {
            ui.p.icon(g::SPEAKER, i, 18.0, c.dim);
        } else {
            ui.picture(&IconRef::App(s.exe.clone()), i);
        }
        ui.spot(i, &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 9.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
        r.cut_left(12.0);
        let mut top = r.cut_top(24.0);
        ui.right(&if s.muted { tr("Muted").to_string() } else { percent(s.volume) }, top.cut_right(64.0), 11.5, 400, c.dim);
        ui.text(&name, top, 12.5, 600, c.text);
        let mut line = r.cut_top(18.0);
        line.cut_right(3.0);
        let v = if s.muted { 0.0 } else { s.volume.clamp(0.0, 1.0) };
        let b = rect(line.x, line.cy() - 3.0, line.w, 6.0);
        ui.p.fill(b, 3.0, c.track);
        ui.p.fill(rect(b.x, b.y, (b.w * v).max(6.0), 6.0), 3.0, c.accent);
        ui.p.circle(b.x + b.w * v, b.cy(), 7.0, c.accent.mix(c.text, 0.35));
        let s = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_follow_endpoint_ids_across_screens_and_do_nothing_on_reconnect() {
        use crate::ui::tests::{screen, state, Easel};
        use smooth_core::edit::TextBox;
        use smooth_platform::audio::Device;
        let mut st = state();
        let easel = Easel::new();
        let spots = |st: &State, monitor| {
            let ctx = Ctx { monitor, ..screen(460.) };
            let mut panel = easel.draw(st, ctx, size(st, ctx, Quick::Sound), |ui| draw(ui, Quick::Sound));
            let (area, h) = panel.body.unwrap();
            let page = easel.draw(st, ctx, (area.w, h), |ui| body(ui, Quick::Sound));
            assert!(page.spots.iter().all(|s| s.r.bottom() <= h && s.r.right() <= area.w));
            panel.spots.extend(page.spots);
            panel.spots
        };
        st.sound.devices = ["usb", "hdmi"].map(|id| Device { id: id.into(), name: "Audio".into(), ..Default::default() }).into();
        st.sound.device = "usb".into();
        assert!(spots(&st, 1).iter().any(|s| matches!(s.act, Act::NewPreset)));
        assert!(st.begin_preset());
        st.sound.device = "hdmi".into();
        let editor = spots(&st, 1);
        for f in [Field::PresetName, Field::PresetVolume] {
            assert!(editor.iter().any(|s| matches!(s.act, Act::Field(field) if field == f)));
        }
        assert!(editor.iter().any(|s| matches!(s.act, Act::Submit(Field::PresetName))));
        assert!(st.preset_from_draft().is_err());
        st.drafts.insert(Field::PresetName, TextBox::new("  Desk  "));
        let p = st.preset_from_draft().unwrap();
        assert_eq!((&*p.name, &*p.output, p.volume, p.mute_mic), ("Desk", "usb", None, false));
        for (v, expected) in [("0", Some(0)), ("100", Some(100)), ("101", None), ("-1", None), ("1.5", None)] {
            st.drafts.insert(Field::PresetVolume, TextBox::new(v));
            assert_eq!(st.preset_from_draft().ok().and_then(|p| p.volume), expected);
        }
        st.drafts.remove(&Field::PresetVolume);
        let disconnected = st.sound.devices.remove(0);
        assert!(st.preset_from_draft().is_err());
        st.sound.devices.push(disconnected.clone());
        st.cfg.quick.sound_presets.push(p);
        assert!(st.preset_from_draft().is_err());
        st.cancel_preset();
        st.sound.devices.pop();
        let can_use = |st: &State, monitor| spots(st, monitor).iter().any(|s| matches!(&s.act,Act::UsePreset(name) if name=="Desk"));
        assert!(!can_use(&st, 1) && !can_use(&st, 2));
        st.sound.devices.push(disconnected);
        assert!(can_use(&st, 1) && can_use(&st, 2));
        assert_eq!(st.sound.device, "hdmi");
        st.remove_preset = Some("Desk".into());
        assert!(!can_use(&st, 2));
        assert!(spots(&st, 2).iter().any(|s| matches!(&s.act,Act::RemovePreset(name) if name=="Desk")));
    }
    #[test]
    fn privacy_toggle_targets_the_panel_and_keeps_layout_and_quiet_rules() {
        use crate::ui::tests::{screen, state, Easel};
        use smooth_core::config::{Hide, Island};
        let mut st = state();
        let easel = Easel::new();
        st.displays = [(1, "desk"), (2, "tv")].map(|(monitor, key)| Display { monitor, key: key.into(), name: key.into(), mirrors: vec![] }).into();
        st.monitor = 1;
        st.cfg.bar.on_screen("tv", |s| {
            s.hide = Some(Hide::Always);
            s.without.push(Island::Status);
        });
        st.cfg.alerts.do_not_disturb = true;
        st.cfg.search.recent = false;
        let before = st.cfg.clone();
        let toggle = |st: &mut State, monitor, h| {
            let ctx = Ctx { monitor, ..screen(h) };
            let sz = size(st, ctx, Quick::Main);
            let panel = easel.draw(st, ctx, sz, |ui| draw(ui, Quick::Main));
            let s = panel.spots.iter().find(|s| s.label == tr("Hide previews on this screen")).unwrap();
            assert!(matches!(s.role, Role::Toggle(v) if v == st.private_previews(monitor)));
            assert!(s.r.bottom() <= sz.1 && s.r.right() <= sz.0);
            let Act::Set(change) = &s.act else { panic!() };
            change(&mut st.cfg);
            st.cfg.repair();
        };
        toggle(&mut st, 2, 1080.);
        assert!(!st.private_previews(1) && st.private_previews(2));
        assert_eq!(crate::views::bar::shield_on(&st, 2), Some(Island::Apps));
        toggle(&mut st, 2, 460.);
        assert_eq!(st.cfg, before);
        toggle(&mut st, 2, 460.);
        // Windows reports a single logical desktop when the projector is mirrored.
        st.displays.pop();
        st.displays[0].mirrors.push("tv".into());
        assert!(st.private_previews(1));
        toggle(&mut st, 1, 1080.);
        assert_eq!(st.cfg, before);
        toggle(&mut st, 1, 1080.);
        assert!(st.cfg.bar.screens["desk"].private_previews && st.cfg.bar.screens["tv"].private_previews);
    }

    #[test]
    fn app_vpn_has_no_disconnect_button_or_tile_shortcut() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(540.));
        st.net.vpns = vec![vpn::Vpn { name: "Tunnel".into(), connected: true, app: true }];
        assert!(matches!(dial(&st), Act::Open(What::Quick(Quick::Vpn))));
        let buttons = |st: &State| {
            let (area, h) = e.draw(st, ctx, size(st, ctx, Quick::Vpn), |ui| draw(ui, Quick::Vpn)).body.unwrap();
            e.draw(st, ctx, (area.w, h), |ui| body(ui, Quick::Vpn))
                .spots
                .into_iter()
                .filter_map(|s| match s.act {
                    Act::Vpn(name, on) => Some((name, on)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert!(buttons(&st).is_empty());
        st.net.vpns.push(vpn::Vpn { name: "Office".into(), ..Default::default() });
        assert_eq!(buttons(&st), [("Office".to_string(), true)]);
        assert!(matches!(dial(&st), Act::Open(What::Quick(Quick::Vpn))));
    }
    #[test]
    fn the_vpn_tile_never_picks_between_active_connections() {
        let mut st = crate::ui::tests::state();
        st.net.vpns = ["Office", "Personal"].map(|name| vpn::Vpn { name: name.into(), connected: true, app: false }).into();
        assert!(matches!(dial(&st), Act::Open(What::Quick(Quick::Vpn))));
        st.net.vpns[0].connected = false;
        assert!(matches!(dial(&st), Act::Vpn(name, false) if name == "Personal"));
        st.net.vpns.pop();
        assert!(matches!(dial(&st), Act::Vpn(name, true) if name == "Office"));
    }

    #[test]
    fn a_disappearing_network_leaves_no_blank_password_row() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(540.));
        st.net.wifi = Some(true);
        st.net.networks = ["a", "b"].map(|name| Wifi { ssid: name.into(), secure: true, ..Default::default() }).into();
        st.wifi_ask = Some("b".into());
        let height = |st: &State| e.draw(st, ctx, size(st, ctx, Quick::Wifi), |ui| draw(ui, Quick::Wifi)).body.unwrap().1;
        assert_eq!(height(&st), 142.);
        st.net.networks.pop();
        assert_eq!(height(&st), 48.);
    }
    #[test]
    fn only_the_active_limited_wifi_has_a_separate_login_target() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.net.wifi = Some(true);
        st.net.wireless = true;
        st.net.name = "Hotel".into();
        st.net.networks = vec![Wifi { connected: true, ssid: "Hotel".into(), ..Default::default() }];
        let hits = |st: &State| easel.draw(st, screen(480.), (342., 48.), |ui| body(ui, Quick::Wifi)).spots;
        let login = |s: &&crate::ui::Spot| matches!(&s.act, Act::Url(url) if url == PORTAL);
        st.net.issue = Some(AccessIssue::Constrained);
        let rows = hits(&st);
        let button = rows.iter().find(login).unwrap();
        let row = rows.iter().find(|s| matches!(s.act, Act::Network(_))).unwrap();
        assert!(row.r.right() <= button.r.x && button.r.right() <= 342.);
        assert_eq!(row.detail, tr("Sign-in may be needed"));
        st.net.wireless = false;
        assert!(hits(&st).iter().find(login).is_none());
        st.net.wireless = true;
        st.net.issue = Some(AccessIssue::LocalOnly);
        assert!(hits(&st).iter().any(|s| s.detail == tr("No internet")));
        assert!(hits(&st).iter().find(login).is_none());
        st.net.issue = None;
        assert!(hits(&st).iter().find(login).is_none());
    }
    #[test]
    fn wifi_actions_keep_the_native_list_and_saved_profile_controls_separate() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, e, ctx) = (state(), Easel::new(), screen(540.));
        st.net.wifi = Some(true);
        st.net.networks = ["home", "work", "guest"].map(|ssid| Wifi { ssid: ssid.into(), known: ssid != "guest", connected: ssid == "home", secure: true, ..Default::default() }).into();
        let panel = |st: &State| e.draw(st, ctx, size(st, ctx, Quick::Wifi), |ui| draw(ui, Quick::Wifi));
        let rows = |st: &State| {
            let (area, height) = panel(st).body.unwrap();
            let page = e.draw(st, ctx, (area.w, height), |ui| body(ui, Quick::Wifi));
            assert!(page.spots.iter().all(|s| s.r.bottom() <= height && s.r.right() <= area.w));
            page.spots
        };
        for scanning in [true, false] {
            st.net.scanning = scanning;
            let p = panel(&st);
            for link in [WINDOWS_WIFI, PHONE_LINK, WIFI_SETTINGS] {
                assert!(p.spots.iter().any(|s| matches!(&s.act, Act::Url(u) if u == link)));
            }
            assert_eq!(p.spots.iter().any(|s| matches!(s.act, Act::RefreshWifi)), !scanning);
            assert!(!p.spots.iter().any(|s| matches!(s.act, Act::Hotspot(_))));
        }
        let buttons = rows(&st);
        let saved = buttons.iter().find(|s| s.label == "work").unwrap();
        assert!(matches!(&saved.act, Act::Connect(id, false) if id == "work"));
        assert!(matches!(&saved.alt, Act::Network(id) if id == "work"));
        assert!(buttons.iter().any(|s| s.label == "guest" && matches!(&s.alt, Act::Url(u) if u == WIFI_SETTINGS)));
        st.wifi_open = Some("work".into());
        let expanded = rows(&st);
        assert!(expanded.iter().any(|s| matches!(&s.act, Act::Url(u) if u == KNOWN_WIFI)));
        assert!(expanded.iter().any(|s| matches!(&s.act, Act::AskForget(Some(id)) if id == "work")));
        assert!(!expanded.iter().any(|s| matches!(s.act, Act::Forget(_) | Act::Disconnect(..))));
        st.net.joining = st.wifi_open.clone();
        assert!(!rows(&st).iter().any(|s| s.label == "work" || matches!(s.act, Act::AskForget(_))));
    }
    #[test]
    fn saved_wifi_rows_are_actionable_without_nearby_access() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel, ctx) = (state(), Easel::new(), screen(440.));
        st.net.wifi = Some(true);
        st.net.blocked = true;
        let panel = |st: &State| easel.draw(st, ctx, size(st, ctx, Quick::Wifi), |ui| draw(ui, Quick::Wifi));
        let empty = panel(&st);
        assert!(empty.body.is_none());
        assert!(empty.spots.iter().any(|s| matches!(&s.act, Act::Url(u) if u == "ms-availablenetworks:")));
        st.net.networks = ["current", "other"].map(|name| Wifi { ssid: name.into(), profile: name.into(), known: true, connected: name == "current", ..Default::default() }).into();
        let rows = |st: &State| {
            let p = panel(st);
            for link in ["ms-availablenetworks:", "ms-settings:network-wifi", "ms-settings:privacy-location"] {
                assert!(p.spots.iter().any(|s| matches!(&s.act, Act::Url(u) if u == link)));
            }
            let (area, height) = p.body.unwrap();
            let page = easel.draw(st, ctx, (area.w, height), |ui| body(ui, Quick::Wifi));
            assert!(page.spots.iter().all(|s| s.r.bottom() <= height && s.r.right() <= area.w));
            page.spots
        };
        assert_eq!(rows(&st).iter().filter(|s| matches!(s.act, Act::Network(_))).count(), 2);
        st.wifi_open = Some("other".into());
        assert!(rows(&st).iter().any(|s| matches!(&s.act, Act::Connect(name, false) if name == "other")));
        assert!(!rows(&st).iter().any(|s| matches!(s.act, Act::Disconnect(..) | Act::Forget(_))));
        st.wifi_forget = st.wifi_open.clone();
        assert!(rows(&st).iter().any(|s| matches!(&s.act, Act::Forget(name) if name == "other")));
        st.wifi_open = Some("current".into());
        assert!(rows(&st).iter().any(|s| matches!(&s.act, Act::Disconnect(id, profile) if id == "current" && profile == id)));
        st.net.wifi = Some(false);
        assert!(panel(&st).body.is_none());
    }

    #[test]
    fn battery_hub_works_without_a_bluetooth_radio_and_never_offers_pairing_a_receiver() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let ctx = screen(640.);
        st.net.bluetooth = None;
        st.cfg.tools.battery_hub = r"C:\Tools\batteryhub-json.exe".into();
        let panel = |st: &State| easel.draw(st, ctx, size(st, ctx, Quick::Bluetooth), |ui| draw(ui, Quick::Bluetooth));
        let refresh = |st: &State| panel(st).spots.iter().any(|s| matches!(s.act, Act::RefreshBluetooth));
        st.hub.busy = true;
        assert!(!refresh(&st));
        let data = br#"[{"key":"pad","kind":"gamepad","name":"Controller","connected":true,"percent":5}]"#;
        st.hub.finish(Ok(smooth_core::bluetooth::receivers(data, 0).unwrap()));
        assert!(refresh(&st));
        assert_eq!(st.battery_rings(false)[0].percent, 5);
        let (area, h) = panel(&st).body.unwrap();
        assert_eq!(h, 76.);
        let body = easel.draw(&st, ctx, (area.w, h), |ui| body(ui, Quick::Bluetooth));
        assert!(!body.spots.iter().any(|s| matches!(s.act, Act::Device(..) | Act::AskUnpair(_) | Act::Unpair(_))));
        st.net.bluetooth = Some(true);
        st.net.devices = vec![Bluetooth { name: "Keyboard".into(), container: 7, connected: true, battery: Some(50), ..Default::default() }];
        assert_eq!(panel(&st).body.unwrap().1, h + 28. + 48.);
        st.hub.finish(Err("Could not read device batteries"));
        assert!(refresh(&st) && st.battery_rings(false).is_empty());
        assert_eq!(st.battery_rings(true)[0].percent, 50);
        let reset = st.cfg.reset(super::super::settings::reset(Page::Islands).1.as_slice());
        assert!(reset.tools.battery_hub.is_empty());
    }

    #[test]
    fn bluetooth_refresh_waits_for_its_own_answer_and_leaves_pairing_available() {
        use crate::ui::tests::{screen, state, Easel};
        let mut st = state();
        let easel = Easel::new();
        let ctx = screen(640.);
        let button = |st: &State| {
            let panel = easel.draw(st, ctx, size(st, ctx, Quick::Bluetooth), |ui| draw(ui, Quick::Bluetooth));
            assert!(panel.spots.iter().any(|s| matches!(&s.act, Act::Url(u) if u == DEVICES)));
            panel.spots.iter().any(|s| matches!(s.act, Act::RefreshBluetooth))
        };
        st.net.bluetooth = Some(true);
        assert!(button(&st));
        st.device_request = 1;
        st.net.scanning = true;
        assert!(!button(&st));
        st.net.device_refresh = 1;
        assert!(button(&st));
        st.net.bluetooth = Some(false);
        assert!(!button(&st));
    }

    #[test]
    fn unpair_requires_a_unique_confirmed_device_even_after_a_refresh() {
        use crate::ui::tests::{screen, state, Easel};
        let mut st = state();
        let easel = Easel::new();
        let ctx = screen(640.);
        let list = |st: &State| easel.draw(st, ctx, (390., 260.), |ui| body(ui, Quick::Bluetooth));
        st.net.bluetooth = Some(true);
        st.net.devices = [7, 8, 0].map(|container| Bluetooth { name: "Headphones".into(), container, audio: true, ..Default::default() }).into();
        assert!(!st.confirm_unpair(7));
        let out = list(&st);
        assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::AskUnpair(Some(_)))).count(), 2);
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::Unpair(_))));
        st.forget_device = Some(7);
        st.net.devices.swap(0, 1);
        let out = list(&st);
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::AskUnpair(None))));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Unpair(7))));
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::Device(7, _))));
        assert!(!st.confirm_unpair(8));
        st.net.devices.push(st.net.devices[1].clone());
        assert!(!st.confirm_unpair(7));
        st.net.devices.pop();
        st.net.devices.remove(1);
        assert!(!st.confirm_unpair(7));
        st.forget_device = Some(8);
        assert!(st.confirm_unpair(8));
        assert!(!st.confirm_unpair(8));
        assert!(!list(&st).spots.iter().any(|s| matches!(s.act, Act::Device(8, _) | Act::AskUnpair(_) | Act::Unpair(_))));
    }

    #[test]
    fn every_paired_device_answers_a_click() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let (phones, mouse) = (Bluetooth { container: 1, audio: true, ..Default::default() }, Bluetooth { container: 2, ..Default::default() });
        assert!(matches!(device(&st, &phones), Some(Act::Device(1, true))));
        assert!(matches!(device(&st, &Bluetooth { connected: true, ..phones.clone() }), Some(Act::Device(_, false))));
        assert!(matches!(device(&st, &mouse), Some(Act::Url(u)) if u == DEVICES));
        let asked = |failed| vec![smooth_platform::net::Asked { device: 1, connect: true, failed }];
        st.net.asked = asked(false);
        assert!(device(&st, &phones).is_none() && device(&st, &mouse).is_some());
        st.net.asked = asked(true);
        assert!(matches!(device(&st, &phones), Some(Act::Device(_, true))));
    }
    #[test]
    fn display_sliders_target_their_own_screen_even_when_linked() {
        use crate::ui::tests::{screen, state, Easel};
        use smooth_platform::power::Screen;
        let mut st = state();
        let easel = Easel::new();
        let ctx = screen(600.);
        st.screens = vec![Screen { monitor: 1, level: 0.7, panel: false }, Screen { monitor: 2, level: 0.3, panel: true }];
        let main = easel.draw(&st, ctx, size(&st, ctx, Quick::Main), |ui| draw(ui, Quick::Main));
        assert!(main.spots.iter().any(|s| matches!(s.act, Act::Open(What::Quick(Quick::Displays)))));
        assert!(!main.spots.iter().any(|s| matches!(s.act, Act::Slide(Slide::Brightness(_)))));
        let panel = easel.draw(&st, ctx, size(&st, ctx, Quick::Displays), |ui| draw(ui, Quick::Displays));
        let Act::Set(link) = &panel.spots.iter().find(|s| matches!(s.act, Act::Set(_))).unwrap().act else { panic!() };
        link(&mut st.cfg);
        assert!(st.cfg.quick.all_screens && Slide::Brightness(1).changes_display(2, true));
        let (area, height) = panel.body.unwrap();
        let list = easel.draw(&st, ctx, (area.w, height), |ui| body(ui, Quick::Displays));
        assert_eq!(list.spots.len(), 2);
        for (spot, screen) in list.spots.iter().zip(&st.screens) {
            let Act::Slide(s) = &spot.act else { panic!() };
            assert_eq!(spot.value, screen.level);
            assert!(s.changes_display(screen.monitor, true));
            assert!(!s.changes_display(3 - screen.monitor, true));
        }
        assert!(!st.panel_brightness(85, Some(&Slide::Brightness(1))));
        assert!(st.panel_brightness(85, Some(&Slide::Display(1))));
        assert_eq!((st.screens[0].level, st.screens[1].level), (0.7, 0.85));
        assert!(!st.panel_brightness(20, Some(&Slide::Display(2))));
        st.screens.pop();
        assert!(!st.panel_brightness(20, None));
    }
    #[test]
    fn windows_saver_is_not_efficiency_mode_and_can_exist_without_a_battery() {
        use crate::ui::tests::{screen, state, Easel};
        let mut st = state();
        let easel = Easel::new();
        let ctx = screen(720.);
        st.mode = Some(Mode::Efficiency);
        assert_eq!(st.saver_status(), None);
        assert!(!useful(&st, Tile::BatterySaver));
        st.saver_sources = 2;
        assert_eq!(st.saver_status(), Some(false));
        st.saver = 2;
        assert_eq!(st.saver_status(), Some(true));
        let power = easel.draw(&st, ctx, size(&st, ctx, Quick::Power), |ui| draw(ui, Quick::Power));
        assert!(power.spots.iter().any(|s| matches!(&s.act, Act::Url(url) if url == "ms-settings:batterysaver")));
        st.battery = Some(smooth_platform::power::Battery { percent: 18, charging: false, plugged: false, saver: true, minutes: Some(55) });
        let main = easel.draw(&st, ctx, size(&st, ctx, Quick::Main), |ui| draw(ui, Quick::Main));
        assert!(main
            .spots
            .iter()
            .any(|s| matches!(s.act, Act::Open(What::Quick(Quick::Power))) && matches!(&s.alt, Act::Url(url) if url == "ms-settings:powersleep") && s.r.y > 0.5 * size(&st, ctx, Quick::Main).1));
    }
    #[test]
    fn a_missing_tray_can_be_refreshed_even_when_it_is_empty() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel, ctx) = (state(), Easel::new(), screen(420.));
        let button = |st: &State| {
            let panel = easel.draw(st, ctx, size(st, ctx, Quick::Tray), |ui| draw(ui, Quick::Tray));
            assert!(panel.body.is_none());
            panel.spots.iter().any(|s| matches!(s.act, Act::RefreshTray))
        };
        st.cfg.general.replace_taskbar = true;
        assert!(button(&st));
        st.keep_taskbar = true;
        assert!(!button(&st));
        st.keep_taskbar = false;
        st.tray_refreshing = true;
        assert!(!button(&st));
        st.tray_refreshing = false;
        st.cfg.general.replace_taskbar = false;
        assert!(!button(&st));
    }
    #[test]
    fn every_tray_row_is_reachable_on_short_screens() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel, ctx) = (state(), Easel::new(), screen(420.));
        let mut icon = smooth_platform::tray::Icon::default();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        for (arrow, mixer, count) in [(false, false, 41), (false, true, 41), (true, false, 97)] {
            st.cfg.bar.tray_arrow = arrow;
            st.mixer = mixer;
            st.tray = vec![icon.clone(); count];
            let panel = if arrow { tray_size(&st, ctx) } else { size(&st, ctx, Quick::Main) };
            assert!(panel.1 < ctx.h);
            let out = easel.draw(&st, ctx, panel, |ui| if arrow { tray_panel(ui) } else { draw(ui, Quick::Main) });
            let (area, height) = out.body.unwrap();
            assert!(area.h > 0. && area.h < height && area.bottom() <= panel.1);
            if arrow {
                assert!(out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Widget(Island::Memory))) && s.r.y > area.bottom()));
                assert!(out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Quick(Quick::Tray)))));
                st.tray_drag = Some(TrayDrag { key: "c".into(), pinned: false, overflow: true, to: TrayDrop::Hide });
                let dragging = easel.draw(&st, ctx, panel, tray_panel);
                assert_eq!(dragging.body, out.body);
                assert!(dragging.spots.iter().any(|s| matches!(s.act, Act::TrayHideTarget) && s.r.y > area.bottom()));
                st.tray_drag = None;
            }
            let rows = easel.draw(&st, ctx, (area.w, height), |ui| if arrow { tray_body(ui) } else { body(ui, Quick::Main) });
            let buttons: Vec<_> = rows.spots.iter().filter(|s| matches!(s.act, Act::Tray(_))).collect();
            assert_eq!(buttons.len(), count);
            for (i, s) in buttons.iter().enumerate() {
                assert!(s.r.bottom() <= height && s.r.y >= 0. && s.r.h == 38.);
                assert!(buttons[..i].iter().all(|b| b.r.right() <= s.r.x || b.r.bottom() <= s.r.y));
            }
        }
    }
    #[test]
    fn mixer_pins_master_volume_and_expands_the_session_list() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let closed = size(&st, ctx, Quick::Main);
        st.mixer = true;
        assert!(size(&st, ctx, Quick::Main).1 < closed.1);
        assert_eq!(session_height(&st), 56.0);
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: String::new(), volume: 0.5, muted: false, playing: true }; 10];
        let open = size(&st, ctx, Quick::Main);
        assert_eq!(session_height(&st), 560.0);
        let e = crate::ui::tests::Easel::new();
        let out = e.draw(&st, ctx, open, |ui| draw(ui, Quick::Main));
        let (area, total) = out.body.unwrap();
        let volume = out.spots.iter().find(|s| matches!(s.act, Act::Slide(Slide::Volume))).unwrap();
        assert_eq!(volume.r.y, PAD);
        assert!(area.y > volume.r.bottom() && area.h > small_height(&st) && area.h < total);
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Mixer)));
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::Mute | Act::Slide(Slide::Brightness(_)))));
    }
    #[test]
    fn compact_sound_still_opens_details_and_wide_hotspot_keeps_its_switch() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        st.cfg.quick.tiles = vec![Tile::Sound, Tile::Hotspot];
        st.cfg.quick.resize(Tile::Sound);
        st.cfg.quick.resize(Tile::Hotspot);
        st.net.hotspot = Some(false);
        let ctx = screen(720.);
        let out = easel.draw(&st, ctx, size(&st, ctx, Quick::Main), |ui| draw(ui, Quick::Main));
        let sound = out.spots.iter().find(|s| matches!(s.act, Act::Mute)).unwrap();
        let arrow = out.spots.iter().find(|s| matches!(s.act, Act::Open(What::Quick(Quick::Sound)))).unwrap();
        assert_eq!(sound.r.h, SMALL.1);
        assert!(arrow.r.x > sound.r.cx() && arrow.r.right() <= sound.r.right());
        assert!(matches!(&sound.alt, Act::Url(u) if u == "ms-settings:sound"));
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Hotspot(true)) && s.r.h == WIDE.1));
    }
    #[test]
    fn every_tile_can_share_one_size_on_short_screens() {
        use crate::ui::tests::{screen, state, Easel};
        let (mut st, easel) = (state(), Easel::new());
        let ctx = screen(420.);
        st.saver_sources = 2;
        st.cfg.quick.tiles = Tile::ALL.to_vec();
        for wide in [true, false] {
            st.cfg.quick.resized = Tile::ALL.iter().copied().filter(|t| t.wide() != wide).collect();
            let (w, h) = size(&st, ctx, Quick::Main);
            let out = easel.draw(&st, ctx, (w, h), |ui| draw(ui, Quick::Main));
            let (area, full) = out.body.unwrap();
            assert!(area.h > 0. && area.h < full && area.bottom() < h - PAD);
            let list = easel.draw(&st, ctx, (area.w, full), |ui| body(ui, Quick::Main));
            let height = if wide { WIDE.1 } else { SMALL.1 };
            assert_eq!(list.spots.iter().filter(|s| s.r.h == height && s.r.w > 60.).count(), Tile::ALL.len());
            assert!(list.spots.iter().all(|s| s.r.y >= 0. && s.r.bottom() <= full));
        }
    }
    #[test]
    fn every_tile_that_was_chosen_is_there_and_answers() {
        use crate::ui::tests::{screen, state, Easel};
        let easel = Easel::new();
        let mut st = state();
        st.battery = Some(smooth_platform::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: None });
        let ctx = screen(1080.0);
        for n in 0..=Tile::ALL.len() {
            st.cfg.quick.tiles = Tile::ALL[..n].to_vec();
            let (w, h) = size(&st, ctx, Quick::Main);
            let out = easel.draw(&st, ctx, (w, h), |ui| draw(ui, Quick::Main));
            // Whatever is chosen, the last row ends where the panel does.
            assert_eq!(out.spots.iter().map(|s| s.r.bottom()).fold(0.0, f32::max), h - PAD);
            let slider = out.spots.iter().find(|s| matches!(s.act, Act::Slide(Slide::Volume))).unwrap().r;
            let above = out.spots.iter().filter(|s| s.r.bottom() <= slider.y && s.r.w > 100.0).count();
            let below = out.spots.iter().filter(|s| s.r.y >= slider.bottom() && s.r.h == SMALL.1).count();
            let wide = Tile::ALL[..n].iter().filter(|t| t.wide()).count();
            assert_eq!((above, below), (wide, n - wide));
        }
        // On a low screen they are in a list, and the row below stays in reach.
        let ctx = screen(420.0);
        let (w, h) = size(&st, ctx, Quick::Main);
        let out = easel.draw(&st, ctx, (w, h), |ui| draw(ui, Quick::Main));
        assert_eq!(out.spots.last().unwrap().r.bottom(), h - PAD);
        let (area, whole) = out.body.unwrap();
        let list = easel.draw(&st, ctx, (area.w, whole), |ui| body(ui, Quick::Main));
        assert!(area.h < whole && list.spots.last().unwrap().r.bottom() == whole);
    }
}
