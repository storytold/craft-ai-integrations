//! The suite's right-hand dock and ribbon placement. Hosts decide when the dock is
//! available, which document it serves and what (if anything) goes above the chat.
use crate::{Wingman, commands::ribbon_tile};
use egui::{Align, Color32, Id, Layout, Rect, Response, Ui, UiBuilder};

/// Reserve the right edge and restore keyboard focus to the launcher on close.
/// Keep `id` stable across frames so a user's resized width survives reopening.
/// `width_floor` is the smallest maximum width supported by this host's layout.
pub fn right(ui: &mut Ui, id: &'static str, width_floor: f32, fill: Color32, launcher: Option<Id>, content: impl FnOnce(&mut Ui) -> bool) -> bool {
    let max = (ui.available_width() * 0.65).max(width_floor);
    let closed = egui::Panel::right(id)
        .resizable(true)
        .min_size(195.0_f32.min(max))
        .default_size(330.0_f32.min(max))
        .max_size(max)
        .frame(egui::Frame::NONE.fill(fill).inner_margin(8))
        .show(ui, content)
        .inner;
    if closed && let Some(id) = launcher {
        ui.memory_mut(|m| m.request_focus(id));
        // Rebind on the next paint too: the closing click can surrender focus, and
        // responsive host chrome may give the launcher a different widget ID.
        let frame = ui.ctx().cumulative_frame_nr().saturating_add(1);
        let key = focus_key(ui);
        ui.data_mut(|data| data.insert_temp(key, frame));
        ui.ctx().request_repaint();
    }
    closed
}

fn focus_key(ui: &Ui) -> Id {
    Id::unique(("wingman-return-focus", ui.ctx().viewport_id()))
}

pub(crate) fn preserve_measured_focus(ui: &Ui, response: &Response, before: Option<Id>) {
    let key = response.id.with("wingman-measured-focus");
    let frame = ui.ctx().cumulative_frame_nr();
    if !response.enabled() && before == Some(response.id) {
        // Host toolbars can measure their children in a disabled UI before painting
        // the enabled instance. Only that same frame's enabled instance keeps focus.
        ui.data_mut(|data| data.insert_temp(key, frame));
    } else if response.enabled() && ui.data(|data| data.get_temp::<u64>(key)) == Some(frame) {
        if ui.memory(|m| m.focused().is_none_or(|id| id == response.id)) {
            response.request_focus();
        }
        ui.data_mut(|data| data.remove::<u64>(key));
    }
}

pub(crate) fn focus_launcher(ui: &Ui, response: &Response) {
    let key = focus_key(ui);
    let Some(frame) = ui.data(|data| data.get_temp::<u64>(key)) else { return };
    let now = ui.ctx().cumulative_frame_nr();
    if now == frame && response.enabled() && !ui.is_sizing_pass() {
        response.request_focus();
        ui.data_mut(|data| data.remove::<u64>(key));
    } else if now > frame {
        ui.data_mut(|data| data.remove::<u64>(key));
    }
}

fn launcher_key(ui: &Ui) -> Id {
    Id::unique(("wingman-launcher", ui.ctx().viewport_id()))
}

/// Hosts whose ribbon and pane render separately can recover this viewport's tile.
pub fn ribbon_id(ui: &Ui) -> Option<Id> {
    let key = launcher_key(ui);
    ui.data(|d| d.get_temp(key))
}

/// The same launcher in a host-managed flow, such as a title bar's trailing controls.
pub fn inline_tile(ui: &mut Ui, open: &mut bool, chat: &mut Wingman, label: &str, compact: bool) -> Response {
    let button = ribbon_tile(ui, open, label, compact);
    if button.clicked() && !*open {
        chat.close();
    }
    button
}

/// A centered launcher in a band already reserved by the host.
pub fn centered_tile(ui: &mut Ui, band: Rect, open: &mut bool, chat: &mut Wingman, label: &str, compact: bool) {
    let mut child = ui.new_child(UiBuilder::new().id_salt("wingman-ribbon").max_rect(band).layout(Layout::top_down(Align::Center)));
    let button = inline_tile(&mut child, open, chat, label, compact);
    let key = launcher_key(ui);
    ui.data_mut(|d| d.insert_temp(key, button.id));
}

/// Place the launcher at the trailing edge if the band has room. Return the
/// response for host automation/focus and the remaining band for other controls.
pub fn trailing_tile(ui: &mut Ui, band: Rect, open: &mut bool, chat: &mut Wingman, label: &str, compact: bool) -> Option<(Response, Rect)> {
    if band.width() < 128.0 {
        return None;
    }
    let mut child = ui.new_child(
        UiBuilder::new().id_salt("wingman-ribbon").max_rect(band.shrink2(egui::vec2(2., 1.))).layout(Layout::right_to_left(Align::Center)),
    );
    let button = inline_tile(&mut child, open, chat, label, compact);
    let remaining = Rect::from_min_max(band.min, egui::pos2(button.rect.left() - 6., band.bottom()));
    Some((button, remaining))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disabled_measurement_does_not_take_focus_from_the_enabled_launcher() {
        let ctx = egui::Context::default();
        let mut open = false;
        let mut id = None;
        let toolbar = Id::unique("measured-toolbar");
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let mut child = ui.new_child(UiBuilder::new().scope_id(toolbar));
            id = Some(ribbon_tile(&mut child, &mut open, "Wingman", true).id);
        });
        output.textures_delta.clear();
        ctx.memory_mut(|m| m.request_focus(id.unwrap()));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let mut measure = ui.new_child(UiBuilder::new().scope_id(toolbar));
            measure.disable();
            assert_eq!(ribbon_tile(&mut measure, &mut open, "Wingman", true).id, id.unwrap());
            let mut painted = ui.new_child(UiBuilder::new().scope_id(toolbar));
            assert_eq!(ribbon_tile(&mut painted, &mut open, "Wingman", true).id, id.unwrap());
        });
        output.textures_delta.clear();
        assert_eq!(ctx.memory(|m| m.focused()), id);
        let mut other = None;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let mut measure = ui.new_child(UiBuilder::new().scope_id(toolbar));
            measure.disable();
            ribbon_tile(&mut measure, &mut open, "Wingman", true);
            let button = ui.button("Another action");
            button.request_focus();
            other = Some(button.id);
            let mut painted = ui.new_child(UiBuilder::new().scope_id(toolbar));
            ribbon_tile(&mut painted, &mut open, "Wingman", true);
        });
        output.textures_delta.clear();
        assert_eq!(ctx.memory(|m| m.focused()), other);
    }

    #[test]
    fn closing_focus_follows_the_actual_launcher_after_responsive_relayout() {
        let ctx = egui::Context::default();
        let mut open = true;
        let mut first = None;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                first = Some(ui.push_id("before", |ui| ribbon_tile(ui, &mut open, "Wingman", true)).inner.id);
                assert!(right(ui, "test-wingman-dock", 1.0, ui.visuals().panel_fill, first, |_| true));
            });
        });
        output.textures_delta.clear();
        let mut second = None;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                second = Some(ui.push_id("after", |ui| ribbon_tile(ui, &mut open, "Wingman", true)).inner.id);
            });
        });
        output.textures_delta.clear();
        assert_ne!(first, second);
        assert_eq!(ctx.memory(|m| m.focused()), second);
    }
}
