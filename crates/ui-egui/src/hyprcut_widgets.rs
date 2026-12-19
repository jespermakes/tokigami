//! Small egui helpers our panels drew with before upstream moved its panels onto the craft
//! framework and took these out of `widgets.rs` (merge of 16 Dec 2026).

use egui::Response;

/// Gives a drawn control a screen reader name, unless it already has one.
pub fn accessible_name(response: Response, name: impl Into<String>) -> Response {
    let name = name.into();
    if response.ctx.has_accesskit_node(response.id) {
        response.ctx.accesskit_node_builder(response.id, |node| {
            if node.label().is_none_or(|label| label.trim().is_empty()) {
                node.set_label(name);
            }
        });
    }
    response
}

/// A number field of a dialog.
pub fn number_drag<Num: egui::emath::Numeric>(value: &mut Num) -> egui::DragValue<'_> {
    egui::DragValue::new(value)
}

/// Escape closes a dialog only when no mouse button is held: with one held it cancels the drag.
pub fn escape_closes(ctx: &egui::Context) -> bool {
    crate::framework::escape_pressed(ctx) && !ctx.input(|i| i.pointer.any_down())
}

/// Where dialogs open: the centre of the app window.
pub fn dialog_center(ctx: &egui::Context) -> egui::Pos2 {
    ctx.content_rect().center()
}

/// A clip for tests: on screen from `x0` to `x1` px, at 100 px per second.
#[cfg(test)]
pub(crate) fn test_clip(id: u64, x0: f64, x1: f64) -> filmcraft_project::TrackItem {
    use filmcraft_time::Tick;
    filmcraft_project::TrackItem {
        id: filmcraft_project::ClipId(id),
        item: filmcraft_project::ItemId(1),
        name: format!("c{id}"),
        label: filmcraft_project::Label::Iris,
        custom_label_color: None,
        start: Tick::from_seconds_f64(x0 / 100.0),
        duration: Tick::from_seconds_f64((x1 - x0) / 100.0),
        source_in: Tick::ZERO,
        speed: 1.0,
        reverse: false,
        enabled: true,
        link: None,
        group: None,
        effects: Vec::new(),
        markers: Vec::new(),
        gain_db: 0.0,
        frame_hold: None,
        scale_to_frame: false,
        essential: None,
        multicam: None,
        time_interpolation: Default::default(),
        maintain_pitch: false,
        hold_filters: false,
        field_options: None,
        source_channels: Vec::new(),
        audio_stream: 0,
        graphic: None,
    }
}
