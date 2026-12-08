//! Interactive stage canvas. Geometry lives in `stage_geom`; this file turns pointer input into
//! parameter gestures and paints the result.

use crate::camera::Camera;
use crate::params::{
    StageParams, ViewMode, LISTENER_X_RANGE, LISTENER_Y_RANGE, LISTENER_Z_RANGE, SOURCE_SIZE_RANGE,
    SOURCE_X_RANGE, SOURCE_Y_RANGE, SOURCE_Z_RANGE,
};
use crate::stage_geom::{self as geom, Handle, Hit, ListenerGeom, Pt, Shape, Target, Transform};
use egui::{
    epaint::PathStroke, Align2, Color32, CursorIcon, FontId, PointerButton, Pos2, Rect, Sense,
    Stroke, Ui, Vec2,
};
use nice_plug::prelude::*;
use std::f32::consts::TAU;

pub(crate) const SOURCE_FILL: Color32 = Color32::from_rgb(0xff, 0xff, 0x99);
pub(crate) const LISTENER_FILL: Color32 = Color32::from_rgb(0x99, 0xcc, 0xff);
pub(crate) const SELECTION: Color32 = Color32::from_rgb(0xff, 0x8c, 0x00);
pub(crate) const MARK_FILL: Color32 = Color32::from_rgb(0x1f, 0x3a, 0x6e);
pub(crate) const BADGE_STEREO: Color32 = Color32::from_rgb(0xd8, 0xd8, 0xd8);
pub(crate) const BADGE_BINAURAL: Color32 = Color32::from_rgb(0xff, 0xa0, 0x30);
pub(crate) const LABEL_GREY: Color32 = Color32::from_rgb(0x44, 0x44, 0x44);
const HANDLE_SIZE: f32 = 4.0;
pub(crate) const YAW_STEP_DEG: f32 = 15.0;

/// What the pointer is currently dragging. Every variant has had `begin_set_parameter` called on
/// the parameters it touches and must be closed with `end_drag`.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Drag {
    Source {
        index: usize,
        grab: Pt,
    },
    Handle {
        index: usize,
        handle: Handle,
    },
    SourceYaw {
        index: usize,
    },
    Listener {
        index: usize,
        grab: Pt,
    },
    ListenerYaw {
        index: usize,
    },
    Height {
        target: Target,
        z0: f32,
        press_y: f32,
        /// World metres per pixel of vertical travel, fixed when the drag starts.
        metres_per_px: f32,
    },
    /// 3D view: turns the camera; touches no parameter.
    Orbit {
        start: Camera,
        press: Pt,
    },
    /// 3D view: moves x and y on the horizontal plane at the object's height. `grab` is the
    /// offset of the pressed plane point from the object's centre.
    Plane {
        target: Target,
        grab: Pt,
        z: f32,
    },
}

#[derive(Default)]
pub struct StageView {
    pub selected: Option<Target>,
    pub(crate) drag: Option<Drag>,
    /// Button that opened `drag`; the gesture ends when this one is released.
    pub(crate) drag_button: Option<PointerButton>,
    /// View in which `drag` was started.
    drag_view: ViewMode,
}

pub(crate) fn pt(p: Pos2) -> Pt {
    (p.x, p.y)
}

pub(crate) fn pos(p: Pt) -> Pos2 {
    Pos2::new(p.0, p.1)
}

pub(crate) fn source_shape(params: &StageParams, i: usize) -> Option<Shape> {
    let s = &params.sources[i];
    s.on.value().then(|| Shape {
        x: s.x.value(),
        y: s.y.value(),
        w: s.w.value(),
        d: s.d.value(),
        yaw_deg: s.yaw.value(),
    })
}

pub(crate) fn listener_geom(params: &StageParams, i: usize) -> Option<ListenerGeom> {
    let l = &params.listeners[i];
    l.on.value().then(|| ListenerGeom {
        x: l.x.value(),
        y: l.y.value(),
        yaw_deg: l.yaw.value(),
    })
}

pub(crate) fn scene_slots(params: &StageParams) -> (Vec<Option<Shape>>, Vec<Option<ListenerGeom>>) {
    (
        (0..params.sources.len())
            .map(|i| source_shape(params, i))
            .collect(),
        (0..params.listeners.len())
            .map(|i| listener_geom(params, i))
            .collect(),
    )
}

pub(crate) fn set(setter: &ParamSetter, param: &FloatParam, value: f32) {
    setter.set_parameter(param, value);
}

pub(crate) fn height_param(params: &StageParams, target: Target) -> &FloatParam {
    match target {
        Target::Source(i) => &params.sources[i].z,
        Target::Listener(k) => &params.listeners[k].z,
    }
}

pub(crate) fn height_range(target: Target) -> (f32, f32) {
    match target {
        Target::Source(_) => SOURCE_Z_RANGE,
        Target::Listener(_) => LISTENER_Z_RANGE,
    }
}

fn drag_params(params: &StageParams, drag: Drag) -> Vec<&FloatParam> {
    match drag {
        Drag::Source { index, .. } => {
            vec![&params.sources[index].x, &params.sources[index].y]
        }
        Drag::Handle { index, handle } => {
            let s = &params.sources[index];
            vec![if handle.is_horizontal() { &s.w } else { &s.d }]
        }
        Drag::SourceYaw { index } => vec![&params.sources[index].yaw],
        Drag::Listener { index, .. } => {
            vec![&params.listeners[index].x, &params.listeners[index].y]
        }
        Drag::ListenerYaw { index } => vec![&params.listeners[index].yaw],
        Drag::Height { target, .. } => vec![height_param(params, target)],
        Drag::Plane { target, .. } => match target {
            Target::Source(i) => vec![&params.sources[i].x, &params.sources[i].y],
            Target::Listener(k) => vec![&params.listeners[k].x, &params.listeners[k].y],
        },
        Drag::Orbit { .. } => Vec::new(),
    }
}

pub(crate) fn begin_drag(setter: &ParamSetter, params: &StageParams, drag: Drag) {
    for p in drag_params(params, drag) {
        setter.begin_set_parameter(p);
    }
}

pub(crate) fn end_drag(setter: &ParamSetter, params: &StageParams, drag: Drag) {
    for p in drag_params(params, drag).into_iter().rev() {
        setter.end_set_parameter(p);
    }
}

/// Snap settings of the current frame: `grid` for positions, sizes and heights, `step` for yaw.
#[derive(Clone, Copy)]
pub(crate) struct Snap {
    pub grid: Option<f32>,
    pub step: Option<f32>,
}

fn apply_drag(
    setter: &ParamSetter,
    params: &StageParams,
    tf: &Transform,
    drag: Drag,
    pointer_screen: Pt,
    snap: Snap,
) {
    let pointer = tf.to_world(pointer_screen);
    match drag {
        Drag::Source { index, grab } => {
            let (x, y) = geom::drag_to(pointer, grab, SOURCE_X_RANGE, SOURCE_Y_RANGE, snap.grid);
            let s = &params.sources[index];
            set(setter, &s.x, x);
            set(setter, &s.y, y);
        }
        Drag::Handle { index, handle } => {
            let s = &params.sources[index];
            let center = (s.x.value(), s.y.value());
            let size = geom::resize(
                handle,
                center,
                pointer,
                s.yaw.value(),
                SOURCE_SIZE_RANGE,
                snap.grid,
            );
            set(
                setter,
                if handle.is_horizontal() { &s.w } else { &s.d },
                size,
            );
        }
        Drag::SourceYaw { index } => {
            let s = &params.sources[index];
            let centre = (s.x.value(), s.y.value());
            set(
                setter,
                &s.yaw,
                geom::yaw_from_pointer(centre, pointer, snap.step),
            );
        }
        Drag::Listener { index, grab } => {
            let l = &params.listeners[index];
            let (x, y) =
                geom::drag_to(pointer, grab, LISTENER_X_RANGE, LISTENER_Y_RANGE, snap.grid);
            set(setter, &l.x, x);
            set(setter, &l.y, y);
        }
        Drag::ListenerYaw { index } => {
            let l = &params.listeners[index];
            let centre = (l.x.value(), l.y.value());
            set(
                setter,
                &l.yaw,
                geom::yaw_from_pointer(centre, pointer, snap.step),
            );
        }
        Drag::Height { .. } => apply_height(setter, params, drag, pointer_screen.1, snap),
        Drag::Orbit { .. } | Drag::Plane { .. } => {}
    }
}

/// Applies a `Drag::Height` for the pointer's current screen y; other drags are ignored.
pub(crate) fn apply_height(
    setter: &ParamSetter,
    params: &StageParams,
    drag: Drag,
    pointer_y: f32,
    snap: Snap,
) {
    if let Drag::Height {
        target,
        z0,
        press_y,
        metres_per_px,
    } = drag
    {
        let z = geom::height_drag(
            z0,
            press_y,
            pointer_y,
            metres_per_px,
            height_range(target),
            snap.grid,
        );
        set(setter, height_param(params, target), z);
    }
}

fn start_drag(
    hit: Hit,
    origin: Pt,
    tf: &Transform,
    params: &StageParams,
    button: PointerButton,
) -> Option<Drag> {
    if button == PointerButton::Secondary {
        let target = hit.target();
        return Some(Drag::Height {
            target,
            z0: height_param(params, target).value(),
            press_y: origin.1,
            metres_per_px: 1.0 / tf.length(1.0),
        });
    }
    let world = tf.to_world(origin);
    match hit {
        Hit::SourceHandle(index, handle) => Some(Drag::Handle { index, handle }),
        Hit::SourceRotate(index) => Some(Drag::SourceYaw { index }),
        Hit::ListenerRotate(index) => Some(Drag::ListenerYaw { index }),
        Hit::Source(index) => {
            let s = &params.sources[index];
            Some(Drag::Source {
                index,
                grab: (world.0 - s.x.value(), world.1 - s.y.value()),
            })
        }
        Hit::Listener(index) => {
            let l = &params.listeners[index];
            Some(Drag::Listener {
                index,
                grab: (world.0 - l.x.value(), world.1 - l.y.value()),
            })
        }
        Hit::ListenerBadge(_) => None,
    }
}

impl StageView {
    /// Opens `drag`: calls `begin_set_parameter` on what it touches and remembers who owns it.
    pub(crate) fn begin_gesture(
        &mut self,
        setter: &ParamSetter,
        params: &StageParams,
        drag: Drag,
        button: PointerButton,
        view: ViewMode,
    ) {
        begin_drag(setter, params, drag);
        self.drag = Some(drag);
        self.drag_button = Some(button);
        self.drag_view = view;
    }

    /// Closes a gesture opened in another view; the drag state only makes sense for the geometry
    /// it was started with.
    pub(crate) fn cancel_drag_from_other_view(
        &mut self,
        setter: &ParamSetter,
        params: &StageParams,
        view: ViewMode,
    ) {
        if self.drag.is_some() && self.drag_view != view {
            self.cancel_drag(setter, params);
        }
    }

    /// Clears a selection that points at a disabled slot.
    pub(crate) fn drop_disabled_selection(
        &mut self,
        shapes: &[Option<Shape>],
        listeners: &[Option<ListenerGeom>],
    ) {
        let enabled = match self.selected {
            Some(Target::Source(i)) => shapes[i].is_some(),
            Some(Target::Listener(k)) => listeners[k].is_some(),
            None => true,
        };
        if !enabled {
            self.selected = None;
        }
    }

    /// Closes a gesture that is still open, e.g. when the editor goes away mid-drag.
    pub fn cancel_drag(&mut self, setter: &ParamSetter, params: &StageParams) {
        self.drag_button = None;
        if let Some(drag) = self.drag.take() {
            end_drag(setter, params, drag);
        }
    }

    /// Disables the selected source, or the highest enabled one when nothing is selected.
    pub fn remove_source(&mut self, setter: &ParamSetter, params: &StageParams) {
        let selected = match self.selected {
            Some(Target::Source(i)) => Some(i),
            _ => None,
        };
        let target = selected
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
            if self.selected == Some(Target::Source(i)) {
                self.selected = None;
            }
        }
    }

    /// Enables the lowest disabled source and places it near (0, 4), clear of other sources and
    /// enabled Listeners.
    pub fn add_source(&mut self, setter: &ParamSetter, params: &StageParams) {
        let Some(i) = (0..params.sources.len()).find(|&i| !params.sources[i].on.value()) else {
            return;
        };
        let occupied: Vec<Pt> = (0..params.sources.len())
            .filter_map(|j| source_shape(params, j))
            .map(|s| (s.x, s.y))
            .chain(
                (0..params.listeners.len())
                    .filter_map(|j| listener_geom(params, j))
                    .map(|m| (m.x, m.y)),
            )
            .collect();
        let grid = params.snap_enabled().then(|| params.grid_spacing());
        let (x, y) = geom::free_spot(&occupied, SOURCE_X_RANGE, SOURCE_Y_RANGE, grid);
        let s = &params.sources[i];
        setter.begin_set_parameter(&s.x);
        setter.begin_set_parameter(&s.y);
        setter.begin_set_parameter(&s.z);
        setter.begin_set_parameter(&s.yaw);
        setter.begin_set_parameter(&s.on);
        setter.set_parameter(&s.x, x);
        setter.set_parameter(&s.y, y);
        setter.set_parameter(&s.z, 0.0);
        setter.set_parameter(&s.yaw, 0.0);
        setter.set_parameter(&s.on, true);
        setter.end_set_parameter(&s.on);
        setter.end_set_parameter(&s.yaw);
        setter.end_set_parameter(&s.z);
        setter.end_set_parameter(&s.y);
        setter.end_set_parameter(&s.x);
        self.selected = Some(Target::Source(i));
    }

    pub fn show(&mut self, ui: &mut Ui, setter: &ParamSetter, params: &StageParams) {
        let size = ui.available_size();
        let (response, painter) = ui.allocate_painter(size, Sense::click_and_drag());
        let rect = response.rect;
        let tf = Transform::fit((rect.left(), rect.top(), rect.width(), rect.height()));
        self.cancel_drag_from_other_view(setter, params, ViewMode::Top);

        let (shapes, listeners) = scene_slots(params);
        self.drop_disabled_selection(&shapes, &listeners);

        // The button state is checked directly: the pointer may be released outside the canvas
        // or the window, where the response would not report the end of the drag.
        if let Some(button) = self.drag_button {
            if !ui.input(|i| i.pointer.button_down(button)) {
                self.cancel_drag(setter, params);
            }
        }

        let started_by = [PointerButton::Primary, PointerButton::Secondary]
            .into_iter()
            .find(|&b| response.drag_started_by(b));
        if let (Some(button), None) = (started_by, self.drag) {
            let origin = ui.input(|i| i.pointer.press_origin());
            if let Some(origin) = origin.map(pt) {
                if let Some(hit) = geom::hit_test(&tf, &shapes, &listeners, self.selected, origin) {
                    self.selected = Some(hit.target());
                    if let Some(drag) = start_drag(hit, origin, &tf, params, button) {
                        self.begin_gesture(setter, params, drag, button, ViewMode::Top);
                    }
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
            apply_drag(setter, params, &tf, drag, pt(p), snap);
        }

        let clicked = [PointerButton::Primary, PointerButton::Secondary]
            .into_iter()
            .find(|&b| response.clicked_by(b));
        if let Some(button) = clicked {
            if let Some(p) = response.interact_pointer_pos().map(pt) {
                match geom::hit_test(&tf, &shapes, &listeners, self.selected, p) {
                    Some(Hit::ListenerBadge(k)) if button == PointerButton::Primary => {
                        let b = &params.listeners[k].binaural;
                        setter.begin_set_parameter(b);
                        setter.set_parameter(b, !b.value());
                        setter.end_set_parameter(b);
                        self.selected = Some(Target::Listener(k));
                    }
                    hit => self.selected = hit.map(Hit::target),
                }
            }
        }

        let hover = response
            .hover_pos()
            .map(pt)
            .filter(|_| self.drag.is_none())
            .map(|p| {
                (
                    geom::hit_test(&tf, &shapes, &listeners, self.selected, p),
                    geom::hovered(&tf, &shapes, &listeners, p),
                )
            });
        let cursor = match (self.drag, hover) {
            (Some(Drag::Height { .. }), _) => CursorIcon::ResizeVertical,
            (Some(Drag::Handle { index, handle }), _) => {
                shapes[index].map_or(CursorIcon::Default, |s| resize_cursor(&tf, &s, handle))
            }
            (Some(_), _) => CursorIcon::Grabbing,
            (None, Some((Some(hit), _))) => match hit {
                Hit::SourceHandle(i, h) => {
                    shapes[i].map_or(CursorIcon::Default, |s| resize_cursor(&tf, &s, h))
                }
                Hit::ListenerBadge(_) => CursorIcon::PointingHand,
                _ => CursorIcon::Grab,
            },
            _ => CursorIcon::Default,
        };
        if cursor != CursorIcon::Default {
            ui.ctx().set_cursor_icon(cursor);
        }

        let height_target = match self.drag {
            Some(Drag::Height { target, .. }) => Some(target),
            _ => None,
        };
        let hovered = hover.and_then(|(_, h)| h);
        let live = match self.drag {
            Some(
                Drag::Handle { index, .. } | Drag::Source { index, .. } | Drag::SourceYaw { index },
            ) => Some(Target::Source(index)),
            Some(Drag::Listener { index, .. } | Drag::ListenerYaw { index }) => {
                Some(Target::Listener(index))
            }
            _ => hovered,
        };
        let ctx = PaintCtx {
            tf: &tf,
            params,
            shapes: &shapes,
            listeners: &listeners,
            selected: self.selected,
            live,
            height_target,
            hovered,
            rect,
        };
        paint(&painter, &ctx);
    }
}

struct PaintCtx<'a> {
    tf: &'a Transform,
    params: &'a StageParams,
    shapes: &'a [Option<Shape>],
    listeners: &'a [Option<ListenerGeom>],
    selected: Option<Target>,
    /// Object whose handles are drawn besides the selected one.
    live: Option<Target>,
    height_target: Option<Target>,
    hovered: Option<Target>,
    rect: Rect,
}

impl PaintCtx<'_> {
    fn shows_height(&self, target: Target, z: f32) -> bool {
        self.height_target == Some(target) || (self.hovered == Some(target) && z != 0.0)
    }
}

fn source_outline(tf: &Transform, shape: &Shape) -> Vec<Pos2> {
    const SEGMENTS: usize = 48;
    let c = tf.to_screen((shape.x, shape.y));
    let (uw, ud) = geom::screen_axes(shape.yaw_deg);
    let rx = tf.length(shape.w) * 0.5;
    let ry = tf.length(shape.d) * 0.5;
    (0..SEGMENTS)
        .map(|i| {
            let t = TAU * i as f32 / SEGMENTS as f32;
            let (a, b) = (rx * t.cos(), ry * t.sin());
            Pos2::new(c.0 + uw.0 * a + ud.0 * b, c.1 + uw.1 * a + ud.1 * b)
        })
        .collect()
}

fn translated(points: &[Pos2], by: Pt) -> Vec<Pos2> {
    points.iter().map(|p| *p + Vec2::new(by.0, by.1)).collect()
}

pub(crate) fn paint_body(
    painter: &egui::Painter,
    points: Vec<Pos2>,
    fill: Color32,
    selected: bool,
    dashed: bool,
) {
    let (width, color) = if selected {
        (2.5, SELECTION)
    } else {
        (1.0, Color32::BLACK)
    };
    if dashed {
        let mut closed = points.clone();
        closed.push(points[0]);
        painter.add(egui::Shape::convex_polygon(points, fill, PathStroke::NONE));
        painter.extend(egui::Shape::dashed_line(
            &closed,
            Stroke::new(width, color),
            5.0,
            3.0,
        ));
    } else {
        painter.add(egui::Shape::convex_polygon(
            points,
            fill,
            PathStroke::new(width, color),
        ));
    }
}

fn paint_handle_square(painter: &egui::Painter, c: Pos2) {
    let r = HANDLE_SIZE;
    painter.add(egui::Shape::convex_polygon(
        vec![
            c + Vec2::new(-r, -r),
            c + Vec2::new(r, -r),
            c + Vec2::new(r, r),
            c + Vec2::new(-r, r),
        ],
        Color32::WHITE,
        PathStroke::new(1.0, Color32::BLACK),
    ));
}

fn paint_rotate_circle(painter: &egui::Painter, c: Pos2) {
    painter.circle(
        c,
        HANDLE_SIZE + 1.0,
        Color32::WHITE,
        Stroke::new(1.0, Color32::BLACK),
    );
}

pub(crate) fn paint_badge(painter: &egui::Painter, badge: Rect, binaural: bool) {
    painter.rect(
        badge,
        2.0,
        if binaural {
            BADGE_BINAURAL
        } else {
            BADGE_STEREO
        },
        Stroke::new(1.0, Color32::BLACK),
        egui::StrokeKind::Inside,
    );
    painter.text(
        badge.center(),
        Align2::CENTER_CENTER,
        if binaural { "BI" } else { "ST" },
        FontId::proportional(11.0),
        Color32::BLACK,
    );
}

pub(crate) fn paint_height_label(painter: &egui::Painter, top: Pos2, z: f32) {
    painter.text(
        top,
        Align2::CENTER_TOP,
        format!("z {:+.2} m", z),
        FontId::proportional(11.0),
        Color32::from_gray(0xe0),
    );
}

fn paint(painter: &egui::Painter, ctx: &PaintCtx) {
    let tf = ctx.tf;
    let params = ctx.params;
    paint_grid(painter, tf, ctx.rect, params);

    let shadow_fill = Color32::from_black_alpha(70);
    let shadow_line = Stroke::new(1.0, Color32::from_black_alpha(110));
    let source_outlines: Vec<Option<Vec<Pos2>>> = ctx
        .shapes
        .iter()
        .map(|s| s.as_ref().map(|s| source_outline(tf, s)))
        .collect();

    for (i, shape) in ctx.shapes.iter().enumerate() {
        let (Some(shape), Some(points)) = (shape, &source_outlines[i]) else {
            continue;
        };
        let z = params.sources[i].z.value();
        if z != 0.0 {
            let off = geom::shadow_offset(tf, z);
            let c = pos(tf.to_screen((shape.x, shape.y)));
            painter.add(egui::Shape::convex_polygon(
                translated(points, off),
                shadow_fill,
                PathStroke::NONE,
            ));
            painter.line_segment([c, c + Vec2::new(off.0, off.1)], shadow_line);
        }
    }
    for (k, m) in ctx.listeners.iter().enumerate() {
        let Some(m) = m else { continue };
        let z = params.listeners[k].z.value();
        if z != 0.0 {
            let off = geom::shadow_offset(tf, z);
            let c = pos(tf.to_screen((m.x, m.y)));
            painter.add(egui::Shape::convex_polygon(
                hexagon_points(c + Vec2::new(off.0, off.1)),
                shadow_fill,
                PathStroke::NONE,
            ));
            painter.line_segment([c, c + Vec2::new(off.0, off.1)], shadow_line);
        }
    }

    for (i, shape) in ctx.shapes.iter().enumerate() {
        let (Some(shape), Some(points)) = (shape, &source_outlines[i]) else {
            continue;
        };
        let z = params.sources[i].z.value();
        let selected = ctx.selected == Some(Target::Source(i));
        paint_body(painter, points.clone(), SOURCE_FILL, selected, z < 0.0);
        let center = pos(tf.to_screen((shape.x, shape.y)));
        painter.text(
            center,
            Align2::CENTER_CENTER,
            format!("{}", i + 1),
            FontId::proportional(14.0),
            Color32::BLACK,
        );
        let (uw, _) = geom::screen_axes(shape.yaw_deg);
        // A minimum distance keeps the labels off the number when the ellipse is small.
        let along = (tf.length(shape.w) * 0.5 * 0.7).max(9.0);
        for (label, sign) in [("L", -1.0), ("R", 1.0)] {
            painter.text(
                center + Vec2::new(uw.0, uw.1) * (sign * along),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(10.0),
                LABEL_GREY,
            );
        }
        if ctx.shows_height(Target::Source(i), z) {
            let bottom = points.iter().map(|p| p.y).fold(f32::MIN, f32::max);
            paint_height_label(painter, Pos2::new(center.x, bottom + 3.0), z);
        }
    }

    // Handles go on top of every source body so that they are never hidden by a neighbour.
    let mut live_sources: Vec<usize> = Vec::new();
    for t in [ctx.selected, ctx.live].into_iter().flatten() {
        if let Target::Source(i) = t {
            if !live_sources.contains(&i) {
                live_sources.push(i);
            }
        }
    }
    for i in live_sources {
        let Some(shape) = ctx.shapes[i] else { continue };
        for handle in Handle::ALL {
            paint_handle_square(painter, pos(geom::handle_pos(tf, &shape, handle)));
        }
        let top = pos(geom::handle_pos(tf, &shape, Handle::Top));
        let rotate = pos(geom::rotate_handle_pos(tf, &shape));
        painter.line_segment([top, rotate], Stroke::new(1.0, Color32::BLACK));
        paint_rotate_circle(painter, rotate);
    }

    for (k, m) in ctx.listeners.iter().enumerate() {
        let Some(m) = m else { continue };
        let target = Target::Listener(k);
        let z = params.listeners[k].z.value();
        let centre_world = (m.x, m.y);
        let center = pos(tf.to_screen(centre_world));
        let selected = ctx.selected == Some(target);
        paint_body(
            painter,
            hexagon_points(center),
            LISTENER_FILL,
            selected,
            z < 0.0,
        );
        painter.text(
            center,
            Align2::CENTER_CENTER,
            format!("Listener {}", k + 1),
            FontId::proportional(14.0),
            Color32::BLACK,
        );
        let mark = geom::listener_mark_points(tf, centre_world, m.yaw_deg).map(pos);
        painter.add(egui::Shape::convex_polygon(
            mark.to_vec(),
            MARK_FILL,
            PathStroke::new(1.0, Color32::BLACK),
        ));
        if selected || ctx.live == Some(target) {
            paint_rotate_circle(
                painter,
                pos(geom::listener_rotate_handle_pos(
                    tf,
                    centre_world,
                    m.yaw_deg,
                )),
            );
        }
        let (min, max) = geom::listener_badge_rect(tf, centre_world);
        let badge = Rect::from_min_max(pos(min), pos(max));
        paint_badge(painter, badge, params.listeners[k].binaural.value());
        if ctx.shows_height(target, z) {
            paint_height_label(
                painter,
                Pos2::new(badge.center().x, badge.bottom() + 3.0),
                z,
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

/// The cursor follows the screen direction the handle moves along, which yaw can swap relative
/// to the handle's own axis.
fn resize_cursor(tf: &Transform, shape: &Shape, handle: Handle) -> CursorIcon {
    let c = tf.to_screen((shape.x, shape.y));
    let h = geom::handle_pos(tf, shape, handle);
    if (h.0 - c.0).abs() >= (h.1 - c.1).abs() {
        CursorIcon::ResizeHorizontal
    } else {
        CursorIcon::ResizeVertical
    }
}

fn hexagon_points(center: Pos2) -> Vec<Pos2> {
    let (rx, ry) = geom::LISTENER_RADII;
    (0..6)
        .map(|i| {
            let t = TAU * i as f32 / 6.0;
            center + Vec2::new(rx * t.cos(), ry * t.sin())
        })
        .collect()
}
