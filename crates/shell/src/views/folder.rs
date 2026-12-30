//! A folder of the bar: its name, and the apps in it to start them or bring them forward.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::rect;

const COLS: usize = 4;
const APP_W: f32 = 88.0;
const APP_H: f32 = 86.0;
const HEADER: f32 = 38.0;
const GAP: f32 = 6.0;
const PAD: f32 = 12.0;

pub fn size(st: &State, ctx: Ctx, id: u32) -> (f32, f32) {
    let n = st.in_folder(id, ctx.monitor).len().max(1);
    let cols = n.clamp(2, COLS);
    let rows = n.div_ceil(cols);
    let w = cols as f32 * APP_W + 2.0 * PAD;
    let h = (rows as f32 * APP_H + HEADER + GAP + 2.0 * PAD).min(ctx.h - 90.0);
    (w, h)
}

pub fn draw(ui: &mut Ui, id: u32) {
    let st = ui.st;
    let Some(f) = st.bar_folder(id) else { return };
    let mut a = ui.p.area().inset(PAD, PAD);
    let header = a.cut_top(HEADER);

    if st.field == Some(Field::FolderName) && st.naming == Some(id) {
        ui.field(header.inset(6.0, 2.0), Field::FolderName, tr("Folder name"), None, 14.5);
    } else {
        let text_w = ui.p.measure(&f.name, 14.5, 600);
        let max_w = (header.w - 4.0).max(76.0);
        let title = header.center((text_w + 28.0).clamp(76.0, max_w), 30.0);
        let inner = title.inset(12.0, 0.0);

        let s = ui.spot(title, &f.name, 9.0, Act::NameBarFolder(id));
        s.alt = Act::Open(What::Menu(Menu::BarFolder(id)));
        s.tip = Some(if text_w > inner.w { format!("{} · {}", f.name, tr("Rename")) } else { tr("Rename").into() });

        ui.center(&f.name, inner, 14.5, 600, ui.c.text);
    }

    a.cut_top(GAP);
    let items = st.in_folder(id, ui.ctx.monitor);
    let cols = items.len().clamp(2, COLS);
    let content_h = items.len().div_ceil(cols) as f32 * APP_H;
    ui.out.body = Some((a, content_h));
}

pub fn body(ui: &mut Ui, id: u32) {
    let st = ui.st;
    let mut a = ui.p.area();
    let items = st.in_folder(id, ui.ctx.monitor);
    let cols = items.len().clamp(2, COLS);

    for row in items.chunks(cols) {
        let line = a.cut_top(APP_H);
        let from = line.cx() - row.len() as f32 * APP_W * 0.5;

        for (i, t) in row.iter().enumerate() {
            let slot = rect(from + i as f32 * APP_W, line.y, APP_W, APP_H);
            let r = slot.inset(3.0, 2.0);

            let name = st.app_name(&t.id);
            let active = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let running = !t.windows.is_empty();
            let weight = if active { 600 } else { 400 };
            let label = rect(r.x + 5.0, r.y + 50.0, r.w - 10.0, 18.0);

            let truncated = ui.p.measure(&name, 12.5, weight) > label.w;
            let spot = ui.spot(r, &name, 9.0, Act::App(t.id.clone()));
            spot.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            if truncated {
                spot.tip = Some(name.clone());
            }

            if active {
                ui.chosen(r, 9.0, 0.18);
            }

            let icon = rect(r.cx() - 18.0, r.y + 10.0, 36.0, 36.0);
            ui.picture(&IconRef::Task(t.clone()), icon);
            if let Some(b) = st.badge(t) {
                b.draw(ui.p, b.place(icon));
            }

            ui.center(&name, label, 12.5, weight, ui.c.text);

            if alert || running {
                let (dot_w, dot_h, color) = if alert {
                    (5.0, 5.0, ui.c.warn)
                } else if active {
                    (12.0, 3.5, ui.c.accent)
                } else {
                    (4.0, 4.0, ui.c.text.alpha(0.45))
                };
                let dot = rect(r.cx() - dot_w * 0.5, r.y + r.h - 5.5 - dot_h * 0.5, dot_w, dot_h);
                ui.p.fill(dot, dot_h * 0.5, color);
            }
        }
    }
}
