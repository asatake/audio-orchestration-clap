//! Row of mute toggles between the canvas and the footer, one per enabled source. Markers
//! overlap on the stage once there are many sources; here each one always has its own button.

use crate::marker::{muted_look, paint_mute_glyph, MarkerStyle, BORDER, SOURCE, TEXT_MUTED};
use crate::params::StageParams;
use crate::toolbar::{GROUP_FILL, HOVER_FILL};
use egui::{pos2, vec2, Align2, CursorIcon, FontId, Rect, Sense, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;

pub const MUTE_BAR_H: f32 = 40.;
const LABEL_W: f32 = 36.;
const LABEL_FONT: f32 = 13.;
const CELL_H: f32 = 34.;
/// The narrow end lets all 32 sources fit the editor's width; below it the row scrolls.
const CELL_W: (f32, f32) = (26., 52.);
const CELL_GAP: f32 = 3.;
const CELL_ROUNDING: f32 = 4.;
const NUMBER_FONT: f32 = 12.;
/// Offsets of the `M` and the number from the centre of a muted source's button.
const GLYPH_DY: f32 = -7.;
const NUMBER_DY: f32 = 6.;

fn cell_width(available: f32, count: usize) -> f32 {
    (available / count.max(1) as f32).clamp(CELL_W.0, CELL_W.1)
}

#[cfg(test)]
thread_local! {
    /// Buttons of the last frame as (source index, rectangle), so tests can aim at them.
    pub(crate) static CELL_RECTS: std::cell::RefCell<Vec<(usize, Rect)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Clicking a button toggles that source's mute and leaves the selection alone.
pub fn mute_bar(ui: &mut Ui, setter: &ParamSetter, params: &StageParams, selected: Option<usize>) {
    #[cfg(test)]
    CELL_RECTS.with(|c| c.borrow_mut().clear());
    let area = ui.max_rect();
    ui.painter().text(
        area.left_center(),
        Align2::LEFT_CENTER,
        "Mute",
        FontId::proportional(LABEL_FONT),
        TEXT_MUTED,
    );
    let enabled: Vec<usize> = (0..params.sources.len())
        .filter(|&i| params.sources[i].on.value())
        .collect();
    let row = Rect::from_min_max(pos2(area.left() + LABEL_W, area.top()), area.max);
    let width = cell_width(row.width(), enabled.len());
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(row));
    // A plain mouse wheel has no horizontal axis.
    ui.style_mut().always_scroll_the_only_direction = true;
    egui::ScrollArea::horizontal()
        .auto_shrink(false)
        .show(&mut ui, |ui| {
            let size = vec2(width * enabled.len() as f32, MUTE_BAR_H);
            let (strip, _) = ui.allocate_exact_size(size, Sense::hover());
            for (n, &i) in enabled.iter().enumerate() {
                let centre = pos2(strip.left() + (n as f32 + 0.5) * width, strip.center().y);
                let rect = Rect::from_center_size(centre, vec2(width, CELL_H));
                mute_cell(ui, setter, params, i, rect, selected == Some(i));
            }
        });
}

fn mute_cell(
    ui: &Ui,
    setter: &ParamSetter,
    params: &StageParams,
    index: usize,
    rect: Rect,
    selected: bool,
) {
    #[cfg(test)]
    CELL_RECTS.with(|c| c.borrow_mut().push((index, rect)));
    let param = &params.sources[index].mute;
    let r = ui
        .interact(rect, ui.scope_id().with(("mute", index)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if r.clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, !param.value());
        setter.end_set_parameter(param);
    }

    let muted = param.value();
    let look = muted_look(MarkerStyle {
        selected: true,
        ..MarkerStyle::default()
    });
    let (fill, ink) = match (muted, r.hovered()) {
        (true, false) => (look.fill, look.ink),
        (true, true) => (look.fill.gamma_multiply(1.3), look.ink),
        (false, false) => (GROUP_FILL, SOURCE),
        (false, true) => (HOVER_FILL, SOURCE),
    };
    let edge = if selected {
        Stroke::new(1.5, SOURCE)
    } else {
        Stroke::new(1., BORDER)
    };
    ui.painter().rect(
        rect.shrink2(vec2(CELL_GAP * 0.5, CELL_GAP * 0.5)),
        CELL_ROUNDING,
        fill,
        edge,
        StrokeKind::Inside,
    );
    let mut number_at = rect.center();
    if muted {
        paint_mute_glyph(ui.painter(), number_at + vec2(0., GLYPH_DY), ink);
        number_at.y += NUMBER_DY;
    }
    ui.painter().text(
        number_at,
        Align2::CENTER_CENTER,
        format!("{:02}", index + 1),
        FontId::monospace(NUMBER_FONT),
        ink,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use stage_core::NUM_SOURCES;

    #[test]
    fn all_sources_fit_the_editor_without_scrolling() {
        let row = crate::editor::EDITOR_SIZE.0 - 32. - LABEL_W;
        assert!(cell_width(row, NUM_SOURCES) * NUM_SOURCES as f32 <= row);
    }

    #[test]
    fn buttons_stay_within_their_width_limits() {
        assert_eq!(cell_width(800., 0), CELL_W.1);
        assert_eq!(cell_width(800., 4), CELL_W.1);
        assert_eq!(cell_width(800., 20), 40.);
        assert_eq!(cell_width(300., NUM_SOURCES), CELL_W.0);
    }
}
