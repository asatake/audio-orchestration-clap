//! Header toolbar and footer status bar shared by the Top and 3D views.

use crate::camera::Camera;
use crate::marker::{source_color, BORDER, CANVAS_EDGE, LISTENER, MUTE, SOURCE, TEXT, TEXT_MUTED};
use crate::params::{StageParams, ViewMode};
use crate::stage_geom::{Target, GRID_SPACINGS};
use crate::stage_view::StageView;
use egui::{
    pos2, vec2, Align, Align2, Color32, CursorIcon, FontId, Layout, Rect, Response, RichText,
    Sense, Stroke, Ui, Vec2,
};
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

const GROUP_H: f32 = 32.;
const GROUP_ROUNDING: f32 = 6.;
const CELL_INSET: f32 = 2.;
const CELL_ROUNDING: f32 = 4.;
const CELL_W: f32 = 30.;
const COUNT_W: f32 = 30.;
const SNAP_TOGGLE_W: f32 = 66.;
const SNAP_VALUE_W: f32 = 74.;
const MODE_CELL_W: f32 = 46.;
const SECTION_SEP_W: f32 = 17.;
const SEP_H: f32 = 28.;
const BRAND_MARK_W: f32 = 30.;
const TOOLBAR_FONT: f32 = 14.;
const BRAND_FONT: f32 = 17.;
const FOOTER_FONT: f32 = 13.;
const FOOTER_TITLE_FONT: f32 = 15.;
const FOOTER_CELL_H: f32 = 30.;

const GROUP_FILL: Color32 = Color32::from_rgb(0x12, 0x17, 0x1f);
const HOVER_FILL: Color32 = Color32::from_rgb(0x2a, 0x35, 0x45);
const PRESSED_FILL: Color32 = Color32::from_rgb(0x0b, 0x0f, 0x16);
const SELECTED_FILL: Color32 = Color32::from_rgb(0x1f, 0x4a, 0x4f);
const DISABLED_TEXT: Color32 = Color32::from_rgb(0x4d, 0x5b, 0x6c);

/// Footer columns: each label sits `LABEL_VALUE_GAP` before its value, which is left-aligned in a
/// cell sized for the longest value (`−16.00 m`, `−180°`, `100%`), so values never shift the
/// layout while dragging. Label cells are the label text plus that gap.
const FOOTER_TITLE_W: f32 = 92.;
const MUTE_W: f32 = 28.;
const FOOTER_GAP: f32 = 10.;
const LABEL_VALUE_GAP: f32 = 6.;
const FOOTER_AXIS_LABEL_W: f32 = 9. + LABEL_VALUE_GAP;
const FOOTER_YAW_LABEL_W: f32 = 25. + LABEL_VALUE_GAP;
const FOOTER_DIR_LABEL_W: f32 = 19. + LABEL_VALUE_GAP;
const COORD_CHARS: usize = 8;
const YAW_CHARS: usize = 5;
const DIR_CHARS: usize = 4;
const ZOOM_CHARS: usize = 5;
const ZOOM_PAD: f32 = 8.;
const ZOOM_BUTTON_W: f32 = 32.;
const RESET_W: f32 = 84.;
const SOLID_W: f32 = 44.;
const RIGHT_GAP: f32 = 6.;
const FIELD_ZOOM_GAP: f32 = 10.;
/// Space kept between the left details and the right controls before Dir is demoted to a tooltip.
const LEFT_RIGHT_MARGIN: f32 = 12.;

const ZOOM_IN: f32 = 1.25;
const ZOOM_OUT: f32 = 0.8;

/// Percent of directivity per pixel of horizontal drag.
const DIR_PER_PX: f32 = 0.005;

const MUTE_TOOLTIP: &str = "Mute this source for every Listener";
const DIR_TOOLTIP_TITLE: &str = "HF directivity · relative gain";
const DIR_TOOLTIP_BODY: &str = "High-frequency level off the source axis; 0% = equal in all \
                                directions. Not reach, loudness or reverb.\nDrag to change, \
                                double-click to reset.";

pub struct Actions {
    pub source: Option<bool>,
    pub listener: Option<bool>,
    pub mode: ViewMode,
    /// Right edge of the left sections and left edge of the mode switch.
    pub spans: (f32, f32),
}

/// An open edit gesture on a source's Directivity from the footer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirGesture {
    index: usize,
    start: f32,
}

/// Enabled state of a stepper's (minus, plus) buttons.
fn stepper_enabled(count: usize, min: usize, max: usize) -> (bool, bool) {
    (count > min, count < max)
}

/// Directivity (0..=1) after dragging `dx` pixels horizontally from `start`.
fn dir_from_drag(start: f32, dx: f32) -> f32 {
    (start + dx * DIR_PER_PX).clamp(0., 1.)
}

fn minus_sign(text: String) -> String {
    match text.strip_prefix('-') {
        Some(rest) if rest.chars().any(|c| c.is_ascii_digit() && c != '0') => format!("−{rest}"),
        Some(rest) => rest.to_string(),
        None => text,
    }
}

fn fmt_coord(v: f32) -> String {
    minus_sign(format!("{v:.2}")) + " m"
}

fn fmt_yaw(deg: f32) -> String {
    minus_sign(format!("{deg:.0}")) + "°"
}

fn fmt_percent(fraction: f32) -> String {
    format!("{:.0}%", fraction * 100.)
}

fn fmt_zoom(zoom: f32) -> String {
    format!("{:.0}%", zoom * 100.)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum CellState {
    Disabled,
    Pressed,
    Selected,
    Hover,
    Idle,
}

fn cell_state(enabled: bool, selected: bool, pressed: bool, hovered: bool) -> CellState {
    if !enabled {
        CellState::Disabled
    } else if pressed {
        CellState::Pressed
    } else if selected {
        CellState::Selected
    } else if hovered {
        CellState::Hover
    } else {
        CellState::Idle
    }
}

/// (fill, text) colours of a cell in `state`.
fn cell_colors(state: CellState) -> (Color32, Color32) {
    match state {
        CellState::Disabled => (Color32::TRANSPARENT, DISABLED_TEXT),
        CellState::Pressed => (PRESSED_FILL, TEXT),
        CellState::Selected => (SELECTED_FILL, LISTENER),
        CellState::Hover => (HOVER_FILL, TEXT),
        CellState::Idle => (Color32::TRANSPARENT, TEXT),
    }
}

fn paint_cell(ui: &Ui, rect: Rect, state: CellState) -> Color32 {
    let (fill, text) = cell_colors(state);
    ui.painter()
        .rect_filled(rect.shrink(CELL_INSET), CELL_ROUNDING, fill);
    text
}

fn interact(ui: &Ui, rect: Rect, name: &str, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let r = ui.interact(rect, ui.scope_id().with(name), sense);
    if enabled {
        r.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        r
    }
}

/// A clickable text cell occupying `rect`. Every cell is at least `GROUP_H`/`CELL_W` large.
fn cell_at(
    ui: &Ui,
    rect: Rect,
    name: &str,
    label: &str,
    enabled: bool,
    selected: bool,
) -> Response {
    let r = interact(ui, rect, name, enabled);
    let state = cell_state(
        enabled,
        selected,
        r.is_pointer_button_down_on(),
        r.hovered(),
    );
    let color = paint_cell(ui, rect, state);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(TOOLBAR_FONT),
        color,
    );
    r
}

fn button(ui: &mut Ui, name: &str, size: Vec2, label: &str, enabled: bool, selected: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    cell_at(ui, rect, name, label, enabled, selected).clicked()
}

fn group_frame(ui: &mut Ui, width: f32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(width, GROUP_H), Sense::hover());
    ui.painter().rect(
        rect,
        GROUP_ROUNDING,
        GROUP_FILL,
        Stroke::new(1., BORDER),
        egui::StrokeKind::Inside,
    );
    rect
}

fn split_left(rect: Rect, width: f32) -> (Rect, Rect) {
    let left = Rect::from_min_size(rect.min, vec2(width, rect.height()));
    let rest = Rect::from_min_max(pos2(rect.min.x + width, rect.min.y), rect.max);
    (left, rest)
}

fn divider(ui: &Ui, x: f32, rect: Rect) {
    ui.painter().vline(
        x,
        rect.top() + 6.0..=rect.bottom() - 6.0,
        Stroke::new(1., BORDER),
    );
}

fn section_separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(SECTION_SEP_W, GROUP_H), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.center().y - SEP_H / 2.0..=rect.center().y + SEP_H / 2.0,
        Stroke::new(1., BORDER),
    );
}

/// `− NN +` in one frame; returns `Some(true)` for plus, `Some(false)` for minus.
fn stepper(
    ui: &mut Ui,
    name: &str,
    label: &str,
    color: Color32,
    count: usize,
    min: usize,
    max: usize,
) -> Option<bool> {
    ui.label(RichText::new(label).size(TOOLBAR_FONT).color(color));
    let rect = group_frame(ui, CELL_W * 2. + COUNT_W);
    let (minus_ok, plus_ok) = stepper_enabled(count, min, max);
    let (minus_rect, rest) = split_left(rect, CELL_W);
    let (count_rect, plus_rect) = split_left(rest, COUNT_W);
    let minus = cell_at(ui, minus_rect, &format!("{name}-"), "−", minus_ok, false).clicked();
    ui.painter().text(
        count_rect.center(),
        Align2::CENTER_CENTER,
        format!("{count:02}"),
        FontId::monospace(TOOLBAR_FONT),
        TEXT,
    );
    let plus = cell_at(ui, plus_rect, &format!("{name}+"), "+", plus_ok, false).clicked();
    (minus || plus).then_some(plus)
}

fn brand(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(BRAND_MARK_W, GROUP_H), Sense::hover());
    for (i, h) in [5., 9., 13., 8., 4.].into_iter().enumerate() {
        let c = r.center() + vec2(i as f32 * 5. - 10., 0.);
        ui.painter().line_segment(
            [c - vec2(0., h), c + vec2(0., h)],
            Stroke::new(3., if i < 2 { SOURCE } else { LISTENER }),
        );
    }
    ui.label(
        RichText::new("Orchestration Stage")
            .size(BRAND_FONT)
            .strong()
            .color(TEXT),
    );
}

fn grid_label(spacing: f32) -> String {
    format!("{spacing} m")
}

fn paint_snap_dot(ui: &Ui, center: egui::Pos2, on: bool) {
    if on {
        ui.painter().circle_filled(center, 4., LISTENER);
    } else {
        ui.painter()
            .circle_stroke(center, 3.5, Stroke::new(1.5, TEXT_MUTED));
    }
}

fn snap_group(ui: &mut Ui, params: &StageParams) {
    let rect = group_frame(ui, SNAP_TOGGLE_W + 1. + SNAP_VALUE_W);
    let (toggle_rect, rest) = split_left(rect, SNAP_TOGGLE_W);
    divider(ui, rest.left(), rect);
    let value_rect = Rect::from_min_max(pos2(rest.left() + 1., rest.top()), rest.max);

    let snap = params.snap_enabled();
    let r = interact(ui, toggle_rect, "snap-toggle", true);
    let state = cell_state(true, false, r.is_pointer_button_down_on(), r.hovered());
    paint_cell(ui, toggle_rect, state);
    paint_snap_dot(
        ui,
        pos2(toggle_rect.left() + 16., toggle_rect.center().y),
        snap,
    );
    ui.painter().text(
        pos2(toggle_rect.left() + 28., toggle_rect.center().y),
        Align2::LEFT_CENTER,
        "Snap",
        FontId::proportional(TOOLBAR_FONT),
        if snap { TEXT } else { TEXT_MUTED },
    );
    if r.clicked() {
        params.snap_on.store(!snap, Ordering::Relaxed);
    }

    let mut grid = params.grid_index().min(GRID_SPACINGS.len() - 1);
    let r = interact(ui, value_rect, "snap-grid", true);
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&r));
    let state = cell_state(true, open, r.is_pointer_button_down_on(), r.hovered());
    let (_, text) = cell_colors(state);
    paint_cell(ui, value_rect, state);
    let text = if open { TEXT } else { text };
    ui.painter().text(
        pos2(value_rect.left() + 8., value_rect.center().y),
        Align2::LEFT_CENTER,
        grid_label(GRID_SPACINGS[grid]),
        FontId::monospace(TOOLBAR_FONT),
        text,
    );
    let c = pos2(value_rect.right() - 14., value_rect.center().y);
    ui.painter().add(egui::Shape::line(
        vec![c + vec2(-4., -2.), c + vec2(0., 2.), c + vec2(4., -2.)],
        Stroke::new(1.5, TEXT_MUTED),
    ));
    let before = grid;
    egui::Popup::menu(&r).width(SNAP_VALUE_W).show(|ui| {
        for (i, &spacing) in GRID_SPACINGS.iter().enumerate() {
            ui.selectable_value(&mut grid, i, grid_label(spacing));
        }
    });
    if grid != before {
        params.snap_grid.store(grid as u8, Ordering::Relaxed);
    }
}

fn mode_group(ui: &mut Ui, mode: &mut ViewMode) -> f32 {
    let rect = group_frame(ui, MODE_CELL_W * 2. + 2. * CELL_INSET);
    let inner = rect.shrink(CELL_INSET);
    let (top_rect, three_d_rect) = split_left(inner, MODE_CELL_W);
    if cell_at(
        ui,
        top_rect,
        "mode-top",
        "Top",
        true,
        *mode == ViewMode::Top,
    )
    .clicked()
    {
        *mode = ViewMode::Top;
    }
    if cell_at(
        ui,
        three_d_rect,
        "mode-3d",
        "3D",
        true,
        *mode == ViewMode::ThreeD,
    )
    .clicked()
    {
        *mode = ViewMode::ThreeD;
    }
    rect.left()
}

pub fn toolbar(ui: &mut Ui, params: &StageParams) -> Actions {
    ui.spacing_mut().item_spacing = vec2(4., 0.);
    brand(ui);
    section_separator(ui);
    let source = stepper(
        ui,
        "sources",
        "Sources",
        SOURCE,
        params.sources.iter().filter(|s| s.on.value()).count(),
        0,
        params.sources.len(),
    );
    section_separator(ui);
    let listener = stepper(
        ui,
        "listeners",
        "Listeners",
        LISTENER,
        params.listeners.iter().filter(|l| l.on.value()).count(),
        1,
        params.listeners.len(),
    );
    section_separator(ui);
    snap_group(ui, params);
    let left_end = ui.min_rect().right();
    let mut mode = params.view_mode();
    let mut mode_start = left_end;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        mode_start = mode_group(ui, &mut mode);
    });
    Actions {
        source,
        listener,
        mode,
        spans: (left_end, mode_start),
    }
}

fn mono_char_width(ui: &Ui) -> f32 {
    ui.painter()
        .layout_no_wrap("0".into(), FontId::monospace(FOOTER_FONT), TEXT)
        .size()
        .x
}

fn zoom_text_w(char_w: f32) -> f32 {
    ZOOM_CHARS as f32 * char_w + ZOOM_PAD
}

/// Width of the right-hand controls (zoom, reset and, in 3D, Field/Solid).
fn right_width(char_w: f32, three_d: bool) -> f32 {
    let zoom = ZOOM_BUTTON_W * 2. + zoom_text_w(char_w);
    let solids = if three_d {
        SOLID_W * 2. + FIELD_ZOOM_GAP
    } else {
        0.
    };
    solids + zoom + RIGHT_GAP + RESET_W
}

/// Width of the selection details; Dir is the last column.
fn left_width(char_w: f32, with_dir: bool) -> f32 {
    let coord = FOOTER_GAP + FOOTER_AXIS_LABEL_W + COORD_CHARS as f32 * char_w;
    let yaw = FOOTER_GAP + FOOTER_YAW_LABEL_W + YAW_CHARS as f32 * char_w;
    let dir = FOOTER_GAP + FOOTER_DIR_LABEL_W + DIR_CHARS as f32 * char_w;
    FOOTER_TITLE_W + MUTE_W + 3. * coord + yaw + if with_dir { dir } else { 0. }
}

/// Whether the Dir column fits next to the right controls in `total` pixels.
fn dir_fits(total: f32, char_w: f32, three_d: bool) -> bool {
    left_width(char_w, true) + LEFT_RIGHT_MARGIN + right_width(char_w, three_d) <= total
}

fn text_cell(ui: &mut Ui, width: f32, align: Align2, text: &str, font: FontId, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, FOOTER_CELL_H), Sense::hover());
    let anchor = match align {
        Align2::RIGHT_CENTER => rect.right_center(),
        _ => rect.left_center(),
    };
    ui.painter().text(anchor, align, text, font, color);
}

fn mono(ui: &mut Ui, width: f32, text: &str) {
    text_cell(
        ui,
        width,
        Align2::RIGHT_CENTER,
        text,
        FontId::monospace(FOOTER_FONT),
        TEXT,
    );
}

fn value(ui: &mut Ui, width: f32, text: &str) {
    text_cell(
        ui,
        width,
        Align2::LEFT_CENTER,
        text,
        FontId::monospace(FOOTER_FONT),
        TEXT,
    );
}

fn label(ui: &mut Ui, width: f32, text: &str) {
    text_cell(
        ui,
        width,
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(FOOTER_FONT),
        TEXT_MUTED,
    );
}

/// Ends the open Dir gesture, if any. Safe to call repeatedly.
pub fn end_dir_gesture(
    setter: &ParamSetter,
    params: &StageParams,
    gesture: &mut Option<DirGesture>,
) {
    if let Some(g) = gesture.take() {
        setter.end_set_parameter(&params.sources[g.index].directivity);
    }
}

#[cfg(test)]
thread_local! {
    /// Where the footer put the mute button in its last frame; `None` when it showed none.
    pub(crate) static MUTE_RECT: std::cell::Cell<Option<Rect>> =
        const { std::cell::Cell::new(None) };
    /// Where the Dir cell was laid out last, so tests can aim at it.
    pub(crate) static DIR_RECT: std::cell::Cell<Option<Rect>> = const { std::cell::Cell::new(None) };
}

/// Mute toggle of source `index`: outlined while off, filled while on.
fn mute_cell(ui: &mut Ui, setter: &ParamSetter, params: &StageParams, index: usize) {
    let param = &params.sources[index].mute;
    let (rect, _) = ui.allocate_exact_size(vec2(MUTE_W, FOOTER_CELL_H), Sense::hover());
    #[cfg(test)]
    MUTE_RECT.with(|c| c.set(Some(rect)));
    let r = interact(ui, rect, "mute", true).on_hover_text(MUTE_TOOLTIP);
    if r.clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, !param.value());
        setter.end_set_parameter(param);
    }

    let (fill, border, text) = if param.value() {
        (MUTE, MUTE, CANVAS_EDGE)
    } else {
        let state = cell_state(true, false, r.is_pointer_button_down_on(), r.hovered());
        let (fill, _) = cell_colors(state);
        (fill, BORDER, TEXT_MUTED)
    };
    ui.painter().rect(
        rect.shrink2(vec2(CELL_INSET, 2. * CELL_INSET)),
        CELL_ROUNDING,
        fill,
        Stroke::new(1., border),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "M",
        FontId::proportional(FOOTER_FONT),
        text,
    );
}

/// Draggable Dir value: one begin/end pair per drag, double-click resets to the default.
fn dir_cell(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &StageParams,
    index: usize,
    gesture: &mut Option<DirGesture>,
    char_w: f32,
) {
    let param = &params.sources[index].directivity;
    let width = FOOTER_DIR_LABEL_W + DIR_CHARS as f32 * char_w;
    let (rect, _) = ui.allocate_exact_size(vec2(width, FOOTER_CELL_H), Sense::hover());
    #[cfg(test)]
    DIR_RECT.with(|c| c.set(Some(rect)));
    let r = ui
        .interact(rect, ui.scope_id().with("dir"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal)
        .on_hover_ui(|ui| {
            ui.label(RichText::new(DIR_TOOLTIP_TITLE).strong());
            ui.label(DIR_TOOLTIP_BODY);
        });

    if r.drag_started() && gesture.is_none() {
        setter.begin_set_parameter(param);
        *gesture = Some(DirGesture {
            index,
            start: param.value(),
        });
    }
    if let Some(g) = *gesture {
        if r.dragged() {
            let dx = r.total_drag_delta().map_or(0., |d| d.x);
            setter.set_parameter(param, dir_from_drag(g.start, dx));
        } else {
            end_dir_gesture(setter, params, gesture);
        }
    } else if r.double_clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, param.default_plain_value());
        setter.end_set_parameter(param);
    }

    let hot = r.hovered() || r.dragged();
    let color = if hot { TEXT } else { TEXT_MUTED };
    ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        "Dir",
        FontId::proportional(FOOTER_FONT),
        color,
    );
    ui.painter().text(
        rect.left_center() + vec2(FOOTER_DIR_LABEL_W, 0.),
        Align2::LEFT_CENTER,
        fmt_percent(param.value()),
        FontId::monospace(FOOTER_FONT),
        TEXT,
    );
    if hot {
        ui.painter().hline(
            rect.left()..=rect.right(),
            rect.center().y + 9.,
            Stroke::new(1., BORDER),
        );
    }
}

const HINT_TOP: &str =
    "Drag to move · Right-drag for height · Scroll to zoom · Drag background to pan";
const HINT_3D: &str = "Drag to orbit · Scroll to zoom · Right-drag for height";

pub fn footer(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &StageParams,
    view: &mut StageView,
    gesture: &mut Option<DirGesture>,
) {
    let top = params.view_mode() == ViewMode::Top;
    let char_w = mono_char_width(ui);
    ui.spacing_mut().item_spacing = vec2(0., 0.);

    if let Some(g) = *gesture {
        let still_selected =
            view.selected == Some(Target::Source(g.index)) && params.sources[g.index].on.value();
        if !still_selected {
            end_dir_gesture(setter, params, gesture);
        }
    }

    let total = ui.available_width();
    let right_w = right_width(char_w, !top);
    let with_dir = dir_fits(total, char_w, !top);
    let left_w = (total - right_w - LEFT_RIGHT_MARGIN).max(0.);

    let selected = match view.selected {
        Some(Target::Source(i)) => {
            let s = &params.sources[i];
            Some((
                source_color(s.mute.value()),
                format!("Source {:02}", i + 1),
                s.x.value(),
                s.y.value(),
                s.z.value(),
                s.yaw.value(),
                Some(i),
            ))
        }
        Some(Target::Listener(i)) => {
            let l = &params.listeners[i];
            Some((
                LISTENER,
                format!("Listener {:02}", i + 1),
                l.x.value(),
                l.y.value(),
                l.z.value(),
                l.yaw.value(),
                None,
            ))
        }
        None => None,
    };

    #[cfg(test)]
    MUTE_RECT.with(|c| c.set(None));
    let mut dir_drawn = false;
    ui.allocate_ui_with_layout(
        vec2(left_w, ui.available_height()),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
            let Some((color, title, x, y, z, yaw, source)) = selected else {
                let hint = if top { HINT_TOP } else { HINT_3D };
                ui.add(
                    egui::Label::new(RichText::new(hint).size(FOOTER_FONT).color(TEXT_MUTED))
                        .truncate(),
                );
                return;
            };
            let title_text = RichText::new(title).color(color).size(FOOTER_TITLE_FONT);
            let title_r = ui.add_sized(
                [FOOTER_TITLE_W, FOOTER_CELL_H],
                egui::Label::new(title_text).selectable(false),
            );
            if let (Some(i), false) = (source, with_dir) {
                let dir = fmt_percent(params.sources[i].directivity.value());
                title_r.on_hover_text(format!("Dir {dir}\n{DIR_TOOLTIP_TITLE}"));
            }
            match source {
                Some(i) => mute_cell(ui, setter, params, i),
                // Keeps the columns in place when the selection moves to a Listener.
                None => ui.add_space(MUTE_W),
            }
            let value_w = COORD_CHARS as f32 * char_w;
            for (name, v) in [("X", x), ("Y", y), ("Z", z)] {
                ui.add_space(FOOTER_GAP);
                label(ui, FOOTER_AXIS_LABEL_W, name);
                value(ui, value_w, &fmt_coord(v));
            }
            ui.add_space(FOOTER_GAP);
            label(ui, FOOTER_YAW_LABEL_W, "Yaw");
            value(ui, YAW_CHARS as f32 * char_w, &fmt_yaw(yaw));
            if let (Some(i), true) = (source, with_dir) {
                ui.add_space(FOOTER_GAP);
                dir_cell(ui, setter, params, i, gesture, char_w);
                dir_drawn = true;
            }
        },
    );
    if gesture.is_some() && !dir_drawn {
        end_dir_gesture(setter, params, gesture);
    }

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let size = vec2(RESET_W, FOOTER_CELL_H);
        if button(ui, "reset", size, "Reset view", true, false) {
            if top {
                view.viewport = Default::default()
            } else {
                params.set_camera(Default::default())
            }
        }
        ui.add_space(RIGHT_GAP);
        let zoom_btn = vec2(ZOOM_BUTTON_W, FOOTER_CELL_H);
        let plus = button(ui, "zoom+", zoom_btn, "+", true, false);
        let zoom = if top {
            view.viewport.zoom
        } else {
            Camera::default().distance / params.camera().distance
        };
        mono(ui, zoom_text_w(char_w), &fmt_zoom(zoom));
        let minus = button(ui, "zoom-", zoom_btn, "−", true, false);
        if !top {
            ui.add_space(FIELD_ZOOM_GAP);
            let size = vec2(SOLID_W, FOOTER_CELL_H);
            if button(ui, "solid", size, "Solid", true, view.show_solids) {
                view.show_solids = true;
            }
            if button(ui, "field", size, "Field", true, !view.show_solids) {
                view.show_solids = false;
            }
        }
        if plus || minus {
            let factor = if plus { ZOOM_IN } else { ZOOM_OUT };
            if top {
                view.viewport.scale(factor, egui::Vec2::ZERO)
            } else {
                params.set_camera(params.camera().zoomed(0., factor))
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const GENEROUS_CHAR_W: f32 = 8.5;
    const FOOTER_W: f32 = 868.;

    #[test]
    fn stepper_disables_at_the_ends() {
        assert_eq!(stepper_enabled(0, 0, 4), (false, true));
        assert_eq!(stepper_enabled(2, 0, 4), (true, true));
        assert_eq!(stepper_enabled(4, 0, 4), (true, false));
        assert_eq!(stepper_enabled(1, 1, 2), (false, true));
    }

    #[test]
    fn dir_drag_maps_pixels_to_percent_and_clamps() {
        assert_eq!(dir_from_drag(0.5, 0.), 0.5);
        assert!((dir_from_drag(0.5, 10.) - 0.55).abs() < 1e-6);
        assert!((dir_from_drag(0.5, -20.) - 0.4).abs() < 1e-6);
        assert_eq!(dir_from_drag(0.9, 1000.), 1.);
        assert_eq!(dir_from_drag(0.1, -1000.), 0.);
    }

    #[test]
    fn coordinates_use_a_true_minus_and_hide_negative_zero() {
        assert_eq!(fmt_coord(-1.5), "−1.50 m");
        assert_eq!(fmt_coord(4.), "4.00 m");
        assert_eq!(fmt_coord(-0.001), "0.00 m");
        assert_eq!(fmt_yaw(-10.), "−10°");
        assert_eq!(fmt_yaw(-0.2), "0°");
        assert_eq!(fmt_percent(0.75), "75%");
        assert_eq!(fmt_zoom(2.18), "218%");
    }

    #[test]
    fn longest_values_fit_their_columns() {
        assert_eq!(fmt_coord(-16.).chars().count(), COORD_CHARS);
        assert_eq!(fmt_yaw(-180.).chars().count(), YAW_CHARS);
        assert_eq!(fmt_percent(1.).chars().count(), DIR_CHARS);
        assert!(fmt_zoom(10.).chars().count() <= ZOOM_CHARS);
    }

    #[test]
    fn details_and_controls_do_not_collide_in_either_mode() {
        for three_d in [false, true] {
            assert!(
                dir_fits(FOOTER_W, GENEROUS_CHAR_W, three_d),
                "Dir must fit in {FOOTER_W}px (3D: {three_d})"
            );
        }
        // Without Dir there is always room, even for a very wide monospace font.
        assert!(left_width(10., false) + right_width(10., true) < FOOTER_W);
    }

    #[test]
    fn dir_is_demoted_when_the_window_is_narrow() {
        assert!(!dir_fits(600., GENEROUS_CHAR_W, true));
    }

    #[test]
    fn cell_state_priority() {
        use CellState::*;
        assert_eq!(cell_state(false, true, true, true), Disabled);
        assert_eq!(cell_state(true, true, true, true), Pressed);
        assert_eq!(cell_state(true, true, false, true), Selected);
        assert_eq!(cell_state(true, false, false, true), Hover);
        assert_eq!(cell_state(true, false, false, false), Idle);
    }

    #[test]
    fn every_state_has_distinct_colors() {
        use CellState::*;
        let all = [Disabled, Pressed, Selected, Hover, Idle].map(cell_colors);
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn hit_areas_are_at_least_28px() {
        const { assert!(CELL_W >= 28. && GROUP_H >= 28. && FOOTER_CELL_H >= 28.) };
        const { assert!(MODE_CELL_W >= 28. && ZOOM_BUTTON_W >= 28. && SOLID_W >= 28.) };
        const { assert!(MUTE_W >= 28.) };
    }

    #[test]
    fn toolbar_sections_fit_without_overlap() {
        let ctx = egui::Context::default();
        let mut spans = (0., 0.);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let rect = Rect::from_min_size(pos2(16., 0.), vec2(FOOTER_W, 56.));
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            spans = toolbar(&mut child, &StageParams::default()).spans;
        });
        output.textures_delta.clear();
        assert!(
            spans.0 + 8. <= spans.1,
            "left sections end at {} but the mode switch starts at {}",
            spans.0,
            spans.1
        );
    }
}
