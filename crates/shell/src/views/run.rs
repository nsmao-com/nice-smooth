//! A command field, isolated from Start search and its network providers.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;

pub fn draw(ui: &mut Ui) {
    let mut area = ui.p.area().inset(16.0, 18.0);
    let mut head = area.cut_top(24.0);
    ui.center("Win + R", head.cut_right(58.0), 12.0, 500, ui.c.dim);
    ui.text(tr("Run"), head, 16.0, 600, ui.c.text);
    area.cut_top(16.0);
    ui.field(area.cut_top(40.0), Field::Run, tr("Program, folder or URL"), Some(g::WINDOW), 15.0);

    let mut foot = area.cut_bottom(32.0);
    let width = (ui.p.measure(tr("Open"), 13., 600).max(ui.p.measure(tr("Cancel"), 13., 600)) + 28.).max(88.).min((foot.w - 84.) / 2.);
    ui.button(foot.cut_right(width), None, tr("Open"), Kind::Primary, Act::Submit(Field::Run));
    foot.cut_right(8.0);
    ui.button(foot.cut_right(width), None, tr("Cancel"), Kind::Normal, Act::Close);
    foot.cut_right(8.0);
    if ui.st.run_history.visible(ui.ctx.monitor, ui.st) {
        let label = format!("{} ↓", tr("Recent"));
        let w = ui.p.measure(&label, 13., 600) + 20.;
        if w <= foot.w - 36. {
            ui.button(foot.cut_left(w), None, &label, Kind::Quiet, Act::EarlierRun);
        } else {
            ui.icon_button(foot.cut_left(32.), g::DOWN, tr("Recent"), Act::EarlierRun).tip = Some(tr("Recent").into());
        }
        foot.cut_left(4.);
        let clear = tr("Clear run history");
        ui.icon_button(foot.cut_left(32.), g::DELETE, clear, Act::ClearRuns).tip = Some(clear.into());
    }
}
