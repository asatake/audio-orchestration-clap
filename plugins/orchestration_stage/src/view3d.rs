//! 3D view: turns pointer input into camera and parameter gestures and paints the projected
//! scene. Projection and picking live in `camera` and `view3d_geom`.

use crate::camera::{Camera, Projection};
use crate::params::{
    StageParams, ViewMode, LISTENER_X_RANGE, LISTENER_Y_RANGE, SOURCE_X_RANGE, SOURCE_Y_RANGE,
};
use crate::stage_geom::{self as geom, Pt, Target};
use crate::stage_view::{
    apply_height, height_param, paint_badge, paint_body, paint_height_label, pos, pt, scene_slots,
    set, Drag, Snap, StageView, LISTENER_FILL, MARK_FILL, SOURCE_FILL, YAW_STEP_DEG,
};
use crate::view3d_geom::{self as scene, Hit3d, Item};
use egui::{epaint::PathStroke, Align2, Color32, CursorIcon, FontId, PointerButton, Pos2, Sense};
use egui::{Rect, Stroke, Ui};
use nice_plug::prelude::*;

/// Extent of the grid on the z = 0 plane (m), matching the parameter ranges.
const GRID_EXTENT: f32 = 16.0;
const ZOOM_EPSILON: f32 = 1e-4;
/// Label glyph height in world metres, bounded by `LABEL_FONT_RANGE` pixels.
const LABEL_METRES: f32 = 0.6;
const LABEL_FONT_RANGE: (f32, f32) = (9.0, 14.0);

fn xy_ranges(target: Target) -> ((f32, f32), (f32, f32)) {
    match target {
        Target::Source(_) => (SOURCE_X_RANGE, SOURCE_Y_RANGE),
        Target::Listener(_) => (LISTENER_X_RANGE, LISTENER_Y_RANGE),
    }
}

fn xy_params(params: &StageParams, target: Target) -> [&FloatParam; 2] {
    match target {
        Target::Source(i) => [&params.sources[i].x, &params.sources[i].y],
        Target::Listener(k) => [&params.listeners[k].x, &params.listeners[k].y],
    }
}

fn projection(camera: Camera, rect: Rect) -> Projection {
    Projection::new(
        camera,
        (rect.left(), rect.top(), rect.width(), rect.height()),
    )
}

fn press_drag(
    hit: Option<Hit3d>,
    origin: Pt,
    proj: &Projection,
    items: &[Item],
    params: &StageParams,
    button: PointerButton,
) -> Option<Drag> {
    let Some(Hit3d::Body(target)) = hit else {
        let empty = hit.is_none();
        return (empty && button == PointerButton::Primary).then(|| Drag::Orbit {
            start: params.camera(),
            press: origin,
        });
    };
    let item = items.iter().find(|i| i.target == target)?;
    if button == PointerButton::Secondary {
        return Some(Drag::Height {
            target,
            z0: height_param(params, target).value(),
            press_y: origin.1,
            metres_per_px: proj.metres_per_pixel(item.depth),
        });
    }
    let [x, y] = xy_params(params, target);
    let (hx, hy) = proj.ray_plane_z(origin, item.z)?;
    Some(Drag::Plane {
        target,
        grab: (hx - x.value(), hy - y.value()),
        z: item.z,
    })
}

fn apply_drag_3d(
    setter: &ParamSetter,
    params: &StageParams,
    proj: &Projection,
    drag: Drag,
    pointer: Pt,
    snap: Snap,
) {
    match drag {
        Drag::Orbit { start, press } => {
            let delta = (pointer.0 - press.0, pointer.1 - press.1);
            params.set_camera(start.orbited(delta));
        }
        Drag::Plane { target, grab, z } => {
            // A line of sight that misses the plane leaves the object where it is.
            let Some(hit) = proj.ray_plane_z(pointer, z) else {
                return;
            };
            let (xr, yr) = xy_ranges(target);
            let (nx, ny) = geom::drag_to(hit, grab, xr, yr, snap.grid);
            let [x, y] = xy_params(params, target);
            set(setter, x, nx);
            set(setter, y, ny);
        }
        Drag::Height { .. } => apply_height(setter, params, drag, pointer.1, snap),
        _ => {}
    }
}

fn toggle_binaural(setter: &ParamSetter, params: &StageParams, k: usize) {
    let b = &params.listeners[k].binaural;
    setter.begin_set_parameter(b);
    setter.set_parameter(b, !b.value());
    setter.end_set_parameter(b);
}

impl StageView {
    pub fn show_3d(&mut self, ui: &mut Ui, setter: &ParamSetter, params: &StageParams) {
        let size = ui.available_size();
        let (response, painter) = ui.allocate_painter(size, Sense::click_and_drag());
        let rect = response.rect;
        self.cancel_drag_from_other_view(setter, params, ViewMode::ThreeD);

        let (shapes, listeners) = scene_slots(params);
        let source_z: Vec<f32> = params.sources.iter().map(|s| s.z.value()).collect();
        let listener_z: Vec<f32> = params.listeners.iter().map(|l| l.z.value()).collect();
        self.drop_disabled_selection(&shapes, &listeners);

        // The button state is checked directly: the pointer may be released outside the canvas
        // or the window, where the response would not report the end of the drag.
        if let Some(button) = self.drag_button {
            if !ui.input(|i| i.pointer.button_down(button)) {
                self.cancel_drag(setter, params);
            }
        }

        if response.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            if scroll.abs() > ZOOM_EPSILON || (pinch - 1.0).abs() > ZOOM_EPSILON {
                params.set_camera(params.camera().zoomed(scroll, pinch));
            }
        }

        let proj = projection(params.camera(), rect);
        let items = scene::scene_items(&proj, &shapes, &listeners, &source_z, &listener_z);

        let started_by = [PointerButton::Primary, PointerButton::Secondary]
            .into_iter()
            .find(|&b| response.drag_started_by(b));
        if let (Some(button), None) = (started_by, self.drag) {
            if let Some(origin) = ui.input(|i| i.pointer.press_origin()).map(pt) {
                let hit = scene::hit_test(&items, origin);
                if let Some(hit) = hit {
                    self.selected = Some(hit.target());
                }
                if let Some(drag) = press_drag(hit, origin, &proj, &items, params, button) {
                    self.begin_gesture(setter, params, drag, button, ViewMode::ThreeD);
                }
            }
        }

        let alt = ui.input(|i| i.modifiers.alt);
        let snap_on = geom::snap_effective(params.snap_enabled(), alt);
        let snap = Snap {
            grid: snap_on.then(|| params.grid_spacing()),
            step: snap_on.then_some(YAW_STEP_DEG),
        };
        if let (Some(drag), Some(p)) = (self.drag, ui.input(|i| i.pointer.latest_pos())) {
            apply_drag_3d(setter, params, &proj, drag, pt(p), snap);
        }

        let clicked = [PointerButton::Primary, PointerButton::Secondary]
            .into_iter()
            .find(|&b| response.clicked_by(b));
        if let Some(button) = clicked {
            if let Some(p) = response.interact_pointer_pos().map(pt) {
                match scene::hit_test(&items, p) {
                    Some(Hit3d::Badge(k)) if button == PointerButton::Primary => {
                        toggle_binaural(setter, params, k);
                        self.selected = Some(Target::Listener(k));
                    }
                    Some(hit) => self.selected = Some(hit.target()),
                    None => self.selected = None,
                }
            }
        }
        if response.double_clicked_by(PointerButton::Primary) {
            let on_empty = response
                .interact_pointer_pos()
                .is_some_and(|p| scene::hit_test(&items, pt(p)).is_none());
            if on_empty {
                params.set_camera(Camera::default());
            }
        }

        // Orbit, zoom and reset moved the camera: paint and hover-test the new frame.
        let proj = projection(params.camera(), rect);
        let items = scene::scene_items(&proj, &shapes, &listeners, &source_z, &listener_z);

        let hover = response
            .hover_pos()
            .map(pt)
            .filter(|_| self.drag.is_none())
            .and_then(|p| scene::hit_test(&items, p));
        let cursor = match (self.drag, hover) {
            (Some(Drag::Height { .. }), _) => CursorIcon::ResizeVertical,
            (Some(_), _) => CursorIcon::Grabbing,
            (None, Some(Hit3d::Badge(_))) => CursorIcon::PointingHand,
            (None, Some(Hit3d::Body(_))) => CursorIcon::Grab,
            _ => CursorIcon::Default,
        };
        if cursor != CursorIcon::Default {
            ui.ctx().set_cursor_icon(cursor);
        }

        let height_target = match self.drag {
            Some(Drag::Height { target, .. }) => Some(target),
            _ => None,
        };
        paint_scene(
            &painter,
            &proj,
            &items,
            params,
            self.selected,
            height_target,
            hover.map(Hit3d::target),
        );
    }
}

fn paint_scene(
    painter: &egui::Painter,
    proj: &Projection,
    items: &[Item],
    params: &StageParams,
    selected: Option<Target>,
    height_target: Option<Target>,
    hovered: Option<Target>,
) {
    paint_grid(painter, proj, params);

    let shadow_fill = Color32::from_black_alpha(70);
    for item in items.iter().filter(|i| i.shadow.len() >= 3) {
        painter.add(egui::Shape::convex_polygon(
            item.shadow.iter().copied().map(pos).collect(),
            shadow_fill,
            PathStroke::NONE,
        ));
    }

    let stem = Stroke::new(1.0, Color32::from_white_alpha(110));
    for item in items {
        if let Some((a, b)) = item.stem {
            painter.line_segment([pos(a), pos(b)], stem);
        }
        let is_selected = selected == Some(item.target);
        let body: Vec<Pos2> = item.body.iter().copied().map(pos).collect();
        let fill = match item.target {
            Target::Source(_) => SOURCE_FILL,
            Target::Listener(_) => LISTENER_FILL,
        };
        if body.len() >= 3 {
            let bottom = body.iter().map(|p| p.y).fold(f32::MIN, f32::max);
            paint_body(painter, body, fill, is_selected, item.z < 0.0);
            let font = label_font_size(proj, item.depth);
            let label_bottom = paint_labels(painter, params, item, bottom, font);
            if height_target == Some(item.target) || (hovered == Some(item.target) && item.z != 0.0)
            {
                paint_height_label(
                    painter,
                    Pos2::new(item.centre.0, label_bottom + 3.0),
                    item.z,
                );
            }
        }
    }
}

/// Bodies are world-sized but text is in pixels, so the number shrinks with distance to stay
/// inside the disc; the floor keeps it readable at the far end of the zoom range.
fn label_font_size(proj: &Projection, depth: f32) -> f32 {
    (LABEL_METRES / proj.metres_per_pixel(depth)).clamp(LABEL_FONT_RANGE.0, LABEL_FONT_RANGE.1)
}

/// Paints the text, facing mark and badge of an item; returns the lowest screen y it occupies.
fn paint_labels(
    painter: &egui::Painter,
    params: &StageParams,
    item: &Item,
    body_bottom: f32,
    font: f32,
) -> f32 {
    let centre = pos(item.centre);
    let text = match item.target {
        Target::Source(i) => format!("{}", i + 1),
        Target::Listener(k) => format!("Listener {}", k + 1),
    };
    painter.text(
        centre,
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(font),
        Color32::BLACK,
    );
    let Target::Listener(k) = item.target else {
        return body_bottom;
    };
    if item.mark.len() >= 3 {
        painter.add(egui::Shape::convex_polygon(
            item.mark.iter().copied().map(pos).collect(),
            MARK_FILL,
            PathStroke::new(1.0, Color32::BLACK),
        ));
    }
    match item.badge {
        Some((min, max)) => {
            let badge = Rect::from_min_max(pos(min), pos(max));
            paint_badge(painter, badge, params.listeners[k].binaural.value());
            badge.bottom()
        }
        None => body_bottom,
    }
}

fn paint_grid(painter: &egui::Painter, proj: &Projection, params: &StageParams) {
    let alpha = if params.snap_enabled() { 28 } else { 12 };
    let line = Stroke::new(1.0, Color32::from_white_alpha(alpha));
    let axis_x = Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xd0, 0x58, 0x58, 120));
    let axis_y = Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x58, 0xb8, 0x68, 120));
    let spacing = geom::visible_spacing(params.grid_spacing(), proj.pixels_per_metre_at_origin());
    let lines = geom::grid_lines(-GRID_EXTENT, GRID_EXTENT, spacing);
    for &v in &lines {
        // Lines of constant x run along y, so x = 0 is the y axis.
        let along_y = [[v, -GRID_EXTENT, 0.0], [v, GRID_EXTENT, 0.0]];
        let along_x = [[-GRID_EXTENT, v, 0.0], [GRID_EXTENT, v, 0.0]];
        for (ends, axis) in [(along_y, axis_y), (along_x, axis_x)] {
            if let Some((a, b)) = proj.clip_segment(ends[0], ends[1]) {
                let stroke = if v == 0.0 { axis } else { line };
                painter.line_segment([pos(a), pos(b)], stroke);
            }
        }
    }
}
