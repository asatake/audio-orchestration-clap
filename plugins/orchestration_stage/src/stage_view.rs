//! Interactive stage canvas. Geometry lives in `stage_geom`; this file turns pointer input into
//! parameter gestures and paints the result.

use crate::params::{
    StageParams, LISTENER_X_RANGE, LISTENER_Y_RANGE, SOURCE_SIZE_RANGE, SOURCE_X_RANGE,
    SOURCE_Y_RANGE,
};
use crate::stage_geom::{self as geom, Handle, Hit, MeGeom, Pt, Shape, Target, Transform};
use egui::{
    epaint::PathStroke, Align2, Color32, CursorIcon, FontId, Pos2, Sense, Stroke, Ui, Vec2,
};
use nice_plug::prelude::*;
use std::f32::consts::TAU;

const SOURCE_FILL: Color32 = Color32::from_rgb(0xff, 0xff, 0x99);
const LISTENER_FILL: Color32 = Color32::from_rgb(0x99, 0xcc, 0xff);
const SELECTION: Color32 = Color32::from_rgb(0xff, 0x8c, 0x00);
const HANDLE_SIZE: f32 = 4.0;

/// What the pointer is currently dragging. Every variant has had `begin_set_parameter` called on
/// the parameters it touches and must be closed with `end_drag`.
#[derive(Clone, Copy, Debug)]
enum Drag {
    Source { index: usize, grab: Pt },
    Handle { index: usize, handle: Handle },
    Listener { index: usize, grab: Pt },
}

#[derive(Default)]
pub struct StageView {
    pub selected: Option<usize>,
    drag: Option<Drag>,
}

fn pt(p: Pos2) -> Pt {
    (p.x, p.y)
}

fn pos(p: Pt) -> Pos2 {
    Pos2::new(p.0, p.1)
}

fn source_shape(params: &StageParams, i: usize) -> Option<Shape> {
    let s = &params.sources[i];
    s.on.value().then(|| Shape {
        x: s.x.value(),
        y: s.y.value(),
        w: s.w.value(),
        d: s.d.value(),
        yaw_deg: 0.0,
    })
}

fn listener_center(params: &StageParams, i: usize) -> Option<Pt> {
    let l = &params.listeners[i];
    l.on.value().then(|| (l.x.value(), l.y.value()))
}

fn set(setter: &ParamSetter, param: &FloatParam, value: f32) {
    setter.set_parameter(param, value);
}

fn begin_drag(setter: &ParamSetter, params: &StageParams, drag: Drag) {
    match drag {
        Drag::Source { index, .. } => {
            setter.begin_set_parameter(&params.sources[index].x);
            setter.begin_set_parameter(&params.sources[index].y);
        }
        Drag::Handle { index, handle } => {
            let s = &params.sources[index];
            setter.begin_set_parameter(if handle.is_horizontal() { &s.w } else { &s.d });
        }
        Drag::Listener { index, .. } => {
            setter.begin_set_parameter(&params.listeners[index].x);
            setter.begin_set_parameter(&params.listeners[index].y);
        }
    }
}

fn end_drag(setter: &ParamSetter, params: &StageParams, drag: Drag) {
    match drag {
        Drag::Source { index, .. } => {
            setter.end_set_parameter(&params.sources[index].x);
            setter.end_set_parameter(&params.sources[index].y);
        }
        Drag::Handle { index, handle } => {
            let s = &params.sources[index];
            setter.end_set_parameter(if handle.is_horizontal() { &s.w } else { &s.d });
        }
        Drag::Listener { index, .. } => {
            setter.end_set_parameter(&params.listeners[index].x);
            setter.end_set_parameter(&params.listeners[index].y);
        }
    }
}

fn apply_drag(
    setter: &ParamSetter,
    params: &StageParams,
    drag: Drag,
    pointer: Pt,
    grid: Option<f32>,
) {
    match drag {
        Drag::Source { index, grab } => {
            let (x, y) = geom::drag_to(pointer, grab, SOURCE_X_RANGE, SOURCE_Y_RANGE, grid);
            let s = &params.sources[index];
            set(setter, &s.x, x);
            set(setter, &s.y, y);
        }
        Drag::Handle { index, handle } => {
            let s = &params.sources[index];
            let center = (s.x.value(), s.y.value());
            let size = geom::resize(handle, center, pointer, 0.0, SOURCE_SIZE_RANGE, grid);
            set(
                setter,
                if handle.is_horizontal() { &s.w } else { &s.d },
                size,
            );
        }
        Drag::Listener { index, grab } => {
            let l = &params.listeners[index];
            let (x, y) = geom::drag_to(pointer, grab, LISTENER_X_RANGE, LISTENER_Y_RANGE, grid);
            set(setter, &l.x, x);
            set(setter, &l.y, y);
        }
    }
}

impl StageView {
    /// Closes a gesture that is still open, e.g. when the editor goes away mid-drag.
    pub fn cancel_drag(&mut self, setter: &ParamSetter, params: &StageParams) {
        if let Some(drag) = self.drag.take() {
            end_drag(setter, params, drag);
        }
    }

    /// Disables the selected source, or the highest enabled one when nothing is selected.
    pub fn remove_source(&mut self, setter: &ParamSetter, params: &StageParams) {
        let target = self
            .selected
            .filter(|&i| params.sources[i].on.value())
            .or_else(|| {
                (0..params.sources.len())
                    .rev()
                    .find(|&i| params.sources[i].on.value())
            });
        if let Some(i) = target {
            let on = &params.sources[i].on;
            setter.begin_set_parameter(on);
            setter.set_parameter(on, false);
            setter.end_set_parameter(on);
            if self.selected == Some(i) {
                self.selected = None;
            }
        }
    }

    /// Enables the lowest disabled source and places it near (0, 4), clear of other sources and
    /// enabled MEs.
    pub fn add_source(&mut self, setter: &ParamSetter, params: &StageParams) {
        let Some(i) = (0..params.sources.len()).find(|&i| !params.sources[i].on.value()) else {
            return;
        };
        let occupied: Vec<Pt> = (0..params.sources.len())
            .filter_map(|j| source_shape(params, j))
            .map(|s| (s.x, s.y))
            .chain((0..params.listeners.len()).filter_map(|j| listener_center(params, j)))
            .collect();
        let grid = params.snap_enabled().then(|| params.grid_spacing());
        let (x, y) = geom::free_spot(&occupied, SOURCE_X_RANGE, SOURCE_Y_RANGE, grid);
        let s = &params.sources[i];
        setter.begin_set_parameter(&s.x);
        setter.begin_set_parameter(&s.y);
        setter.begin_set_parameter(&s.on);
        setter.set_parameter(&s.x, x);
        setter.set_parameter(&s.y, y);
        setter.set_parameter(&s.on, true);
        setter.end_set_parameter(&s.on);
        setter.end_set_parameter(&s.y);
        setter.end_set_parameter(&s.x);
        self.selected = Some(i);
    }

    pub fn show(&mut self, ui: &mut Ui, setter: &ParamSetter, params: &StageParams) {
        let size = ui.available_size();
        let (response, painter) = ui.allocate_painter(size, Sense::click_and_drag());
        let rect = response.rect;
        let tf = Transform::fit((rect.left(), rect.top(), rect.width(), rect.height()));

        let shapes: Vec<Option<Shape>> = (0..params.sources.len())
            .map(|i| source_shape(params, i))
            .collect();
        let centers: Vec<Option<Pt>> = (0..params.listeners.len())
            .map(|i| listener_center(params, i))
            .collect();
        let mes: Vec<Option<MeGeom>> = centers
            .iter()
            .map(|c| c.map(|(x, y)| MeGeom { x, y, yaw_deg: 0.0 }))
            .collect();
        let selected = self.selected.map(Target::Source);
        if self.selected.is_some_and(|i| shapes[i].is_none()) {
            self.selected = None;
        }

        // The button state is checked directly: the pointer may be released outside the canvas
        // or the window, where the response would not report the end of the drag.
        let primary_down = ui.input(|i| i.pointer.primary_down());
        if !primary_down {
            self.cancel_drag(setter, params);
        }

        if response.drag_started() {
            let origin = ui.input(|i| i.pointer.press_origin());
            if let Some(origin) = origin.map(pt) {
                let world = tf.to_world(origin);
                let drag = match geom::hit_test(&tf, &shapes, &mes, selected, origin) {
                    Some(Hit::SourceHandle(index, handle)) => {
                        self.selected = Some(index);
                        Some(Drag::Handle { index, handle })
                    }
                    Some(Hit::Source(index)) => {
                        self.selected = Some(index);
                        let s = shapes[index].expect("hit sources are enabled");
                        Some(Drag::Source {
                            index,
                            grab: (world.0 - s.x, world.1 - s.y),
                        })
                    }
                    Some(Hit::Me(index)) => {
                        let c = centers[index].expect("hit listeners are enabled");
                        Some(Drag::Listener {
                            index,
                            grab: (world.0 - c.0, world.1 - c.1),
                        })
                    }
                    _ => None,
                };
                if let Some(drag) = drag {
                    begin_drag(setter, params, drag);
                    self.drag = Some(drag);
                }
            }
        }

        if let (Some(drag), Some(p)) = (self.drag, ui.input(|i| i.pointer.latest_pos())) {
            let alt = ui.input(|i| i.modifiers.alt);
            let grid =
                geom::snap_effective(params.snap_enabled(), alt).then(|| params.grid_spacing());
            apply_drag(setter, params, drag, tf.to_world(pt(p)), grid);
        }

        if response.clicked() {
            if let Some(p) = response.interact_pointer_pos().map(pt) {
                self.selected = match geom::hit_test(&tf, &shapes, &mes, selected, p) {
                    Some(Hit::SourceHandle(i, _) | Hit::Source(i)) => Some(i),
                    _ => None,
                };
            }
        }

        let hover = response
            .hover_pos()
            .map(pt)
            .filter(|_| self.drag.is_none())
            .map(|p| {
                (
                    geom::hit_test(&tf, &shapes, &mes, selected, p),
                    geom::hovered(&tf, &shapes, &mes, p),
                )
            });
        let cursor = match (self.drag, hover) {
            (Some(Drag::Handle { handle, .. }), _) => resize_cursor(handle),
            (Some(_), _) => CursorIcon::Grabbing,
            (None, Some((Some(Hit::SourceHandle(_, h)), _))) => resize_cursor(h),
            (None, Some((Some(Hit::Source(_) | Hit::Me(_)), _))) => CursorIcon::Grab,
            _ => CursorIcon::Default,
        };
        if cursor != CursorIcon::Default {
            ui.ctx().set_cursor_icon(cursor);
        }

        let hovered_source = hover.and_then(|(_, h)| match h {
            Some(Target::Source(i)) => Some(i),
            _ => None,
        });
        let handles_for = match self.drag {
            Some(Drag::Handle { index, .. } | Drag::Source { index, .. }) => Some(index),
            _ => hovered_source,
        };
        self.paint(&painter, &tf, params, &shapes, handles_for, rect);
    }

    fn paint(
        &self,
        painter: &egui::Painter,
        tf: &Transform,
        params: &StageParams,
        shapes: &[Option<Shape>],
        hovered: Option<usize>,
        rect: egui::Rect,
    ) {
        paint_grid(painter, tf, rect, params);

        let outline = PathStroke::new(1.0, Color32::BLACK);
        for (i, shape) in shapes.iter().enumerate() {
            let Some(shape) = shape else { continue };
            let center = pos(tf.to_screen((shape.x, shape.y)));
            let radii = Vec2::new(tf.length(shape.w) * 0.5, tf.length(shape.d) * 0.5);
            let stroke = if self.selected == Some(i) {
                PathStroke::new(2.5, SELECTION)
            } else {
                outline.clone()
            };
            painter.add(egui::Shape::convex_polygon(
                ellipse_points(center, radii),
                SOURCE_FILL,
                stroke,
            ));
            painter.text(
                center,
                Align2::CENTER_CENTER,
                format!("{}", i + 1),
                FontId::proportional(14.0),
                Color32::BLACK,
            );
        }
        // Handles go on top of every body so that they are never hidden by a neighbour.
        for i in [self.selected, hovered].into_iter().flatten() {
            let Some(shape) = shapes[i] else { continue };
            for handle in Handle::ALL {
                let c = pos(geom::handle_pos(tf, &shape, handle));
                let r = Vec2::splat(HANDLE_SIZE);
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        c + Vec2::new(-r.x, -r.y),
                        c + Vec2::new(r.x, -r.y),
                        c + Vec2::new(r.x, r.y),
                        c + Vec2::new(-r.x, r.y),
                    ],
                    Color32::WHITE,
                    PathStroke::new(1.0, Color32::BLACK),
                ));
            }
        }

        for i in 0..params.listeners.len() {
            let Some(c) = listener_center(params, i) else {
                continue;
            };
            let center = pos(tf.to_screen(c));
            painter.add(egui::Shape::convex_polygon(
                hexagon_points(center),
                LISTENER_FILL,
                outline.clone(),
            ));
            painter.text(
                center,
                Align2::CENTER_CENTER,
                format!("ME {}", i + 1),
                FontId::proportional(14.0),
                Color32::BLACK,
            );
        }
    }
}

fn paint_grid(painter: &egui::Painter, tf: &Transform, rect: egui::Rect, params: &StageParams) {
    let alpha = if params.snap_enabled() { 28 } else { 12 };
    let line = Stroke::new(1.0, Color32::from_white_alpha(alpha));
    let axis = Stroke::new(1.0, Color32::from_white_alpha(alpha * 2));
    let spacing = geom::visible_spacing(params.grid_spacing(), tf.length(1.0));
    let (x0, y1) = tf.to_world((rect.left(), rect.top()));
    let (x1, y0) = tf.to_world((rect.right(), rect.bottom()));
    for x in geom::grid_lines(x0, x1, spacing) {
        let sx = tf.to_screen((x, 0.0)).0;
        let stroke = if x == 0.0 { axis } else { line };
        painter.line_segment(
            [Pos2::new(sx, rect.top()), Pos2::new(sx, rect.bottom())],
            stroke,
        );
    }
    for y in geom::grid_lines(y0, y1, spacing) {
        let sy = tf.to_screen((0.0, y)).1;
        let stroke = if y == 0.0 { axis } else { line };
        painter.line_segment(
            [Pos2::new(rect.left(), sy), Pos2::new(rect.right(), sy)],
            stroke,
        );
    }
}

fn resize_cursor(handle: Handle) -> CursorIcon {
    if handle.is_horizontal() {
        CursorIcon::ResizeHorizontal
    } else {
        CursorIcon::ResizeVertical
    }
}

fn ellipse_points(center: Pos2, radii: Vec2) -> Vec<Pos2> {
    const SEGMENTS: usize = 48;
    (0..SEGMENTS)
        .map(|i| {
            let t = TAU * i as f32 / SEGMENTS as f32;
            center + Vec2::new(radii.x * t.cos(), radii.y * t.sin())
        })
        .collect()
}

fn hexagon_points(center: Pos2) -> Vec<Pos2> {
    let (rx, ry) = geom::ME_RADII;
    (0..6)
        .map(|i| {
            let t = TAU * i as f32 / 6.0;
            center + Vec2::new(rx * t.cos(), ry * t.sin())
        })
        .collect()
}
