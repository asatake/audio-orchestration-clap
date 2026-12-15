//! Interactive stage canvas. Geometry lives in `stage_geom`; this file turns pointer input into
//! parameter gestures and paints the result.

use crate::camera::Camera;
use crate::horn_mesh::{self, FaceKind, PaintFace};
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

pub(crate) const CANVAS: Color32 = Color32::from_rgb(16, 20, 28);
pub(crate) const SOURCE: Color32 = Color32::from_rgb(255, 192, 100);
pub(crate) const LISTENER: Color32 = Color32::from_rgb(94, 224, 216);
const SELECTION: Color32 = Color32::from_rgb(255, 246, 219);
/// Base colours of the horn before shading, and the fixed colours of its inner surfaces.
const HORN_OUTER: Color32 = Color32::from_rgb(255, 192, 100);
const HORN_THROAT: Color32 = Color32::from_rgb(208, 126, 50);
const HORN_CAP: Color32 = Color32::from_rgb(0x8a, 0x5a, 0x18);
const HORN_INNER_CONE: Color32 = Color32::from_rgb(147, 79, 30);
const HORN_INNER_THROAT: Color32 = Color32::from_rgb(73, 40, 23);
const HORN_LIP: Color32 = Color32::from_rgb(0xfd, 0xe9, 0xb0);
const HORN_LETTER: Color32 = Color32::from_rgb(0xf3, 0xd7, 0x9a);
const HORN_NUMBER: Color32 = Color32::from_rgb(0xf6, 0xc7, 0x5a);
const HORN_NUMBER_STROKE: Color32 = Color32::from_rgb(0xe0, 0xa4, 0x3a);
const LISTENER_RING: Color32 = Color32::from_rgb(94, 224, 216);
const LISTENER_MARK: Color32 = Color32::from_rgb(94, 224, 216);
const LISTENER_INNER: Color32 = Color32::from_rgb(0x1d, 0x4a, 0x55);
const LISTENER_NAME: Color32 = Color32::from_rgb(0xd6, 0xda, 0xe0);
const BADGE_STEREO: Color32 = Color32::from_rgb(32, 65, 72);
const BADGE_STEREO_TEXT: Color32 = Color32::from_rgb(150, 248, 240);
const BADGE_BINAURAL: Color32 = Color32::from_rgb(92, 72, 166);
/// Pixels from the mouth ends to the L / R letters, and from the throat to the number badge.
const LETTER_OUTSET: f32 = 9.0;
const LETTER_FRONT_OFFSET: f32 = 3.0;
pub(crate) const NUMBER_OUTSET: f32 = 20.0;
const RING_SEGMENTS: usize = 48;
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

pub(crate) struct Viewport {
    pub zoom: f32,
    offset: Vec2,
    panning: bool,
}
impl Default for Viewport {
    fn default() -> Self {
        Self {
            zoom: 1.,
            offset: Vec2::ZERO,
            panning: false,
        }
    }
}
impl Viewport {
    // Frame compact arrangements once. Moving an object must never move the camera.
    fn frame(&mut self, shapes: &[Option<Shape>], listeners: &[Option<ListenerGeom>]) {
        let extent = shapes
            .iter()
            .flatten()
            .flat_map(|s| geom::horn(s).hull)
            .chain(listeners.iter().flatten().map(|m| (m.x, m.y)))
            .map(|(x, y)| x.abs().max(y.abs()))
            .fold(0., f32::max);
        self.zoom = (11.5 / extent.max(1.)).clamp(1., 2.2);
    }

    pub fn scale(&mut self, factor: f32, anchor: Vec2) {
        let next = (self.zoom * factor).clamp(1., 6.);
        self.offset = anchor + (self.offset - anchor) * (next / self.zoom);
        self.zoom = next;
    }
    fn transform(&mut self, rect: Rect) -> Transform {
        let bound = rect.width().min(rect.height()) * 0.5 * (self.zoom - 1.);
        self.offset = self.offset.clamp(Vec2::splat(-bound), Vec2::splat(bound));
        let size = rect.size() * self.zoom;
        let min = rect.center() + self.offset - size * 0.5;
        Transform::fit((min.x, min.y, size.x, size.y))
    }
}
#[derive(Default)]
pub struct StageView {
    pub(crate) viewport: Viewport,
    framed: bool,
    pub(crate) show_solids: bool,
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
                geom::mouth_yaw_from_pointer(centre, pointer, snap.step),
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

        let (shapes, listeners) = scene_slots(params);
        if !self.framed {
            self.viewport.frame(&shapes, &listeners);
            self.framed = true;
        }
        if !response.dragged_by(PointerButton::Primary) {
            self.viewport.panning = false;
        }
        if self.drag.is_none() && !response.dragged() {
            if let Some(pointer) = response.hover_pos() {
                let factor = ui.input(|i| (i.smooth_scroll_delta.y * 0.002).exp() * i.zoom_delta());
                if factor != 1. {
                    self.viewport.scale(factor, pointer - rect.center());
                }
            }
        }
        let mut tf = self.viewport.transform(rect);
        self.cancel_drag_from_other_view(setter, params, ViewMode::Top);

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
                } else if button == PointerButton::Primary {
                    self.viewport.panning = true;
                }
            }
        }

        if self.viewport.panning {
            self.viewport.offset += response.drag_delta();
            tf = self.viewport.transform(rect);
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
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
            background: ui.visuals().panel_fill,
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
    /// Canvas colour, used to hide the grid behind rings and number badges.
    background: Color32,
}

impl PaintCtx<'_> {
    fn shows_height(&self, target: Target, z: f32) -> bool {
        self.height_target == Some(target) || (self.hovered == Some(target) && z != 0.0)
    }
}

fn translated(points: &[Pos2], by: Pt) -> Vec<Pos2> {
    points.iter().map(|p| *p + Vec2::new(by.0, by.1)).collect()
}

/// Strokes a closed outline, dashed for objects below the ground plane.
fn paint_outline(painter: &egui::Painter, points: &[Pos2], stroke: Stroke, dashed: bool) {
    if points.len() < 2 {
        return;
    }
    if dashed {
        let mut closed = points.to_vec();
        closed.push(points[0]);
        painter.extend(egui::Shape::dashed_line(&closed, stroke, 5.0, 3.0));
    } else {
        painter.add(egui::Shape::closed_line(points.to_vec(), stroke));
    }
}

fn shaded(color: Color32, shade: f32) -> Color32 {
    let scale = |c: u8| (f32::from(c) * shade).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(scale(color.r()), scale(color.g()), scale(color.b()))
}

/// Colour of a face; `selected` turns a Listener's ring orange, the prism keeps its cyan.
fn face_color(face: &PaintFace, selected: bool) -> Color32 {
    match (face.inside, face.kind) {
        (true, FaceKind::Outer) => HORN_INNER_CONE,
        (true, FaceKind::Throat | FaceKind::Cap) => HORN_INNER_THROAT,
        (true, FaceKind::Ring | FaceKind::Mark) => LISTENER_INNER,
        (false, FaceKind::Outer) => shaded(HORN_OUTER, face.shade),
        (false, FaceKind::Throat) => shaded(HORN_THROAT, face.shade),
        (false, FaceKind::Cap) => shaded(HORN_CAP, face.shade),
        (false, FaceKind::Ring) => {
            shaded(if selected { SELECTION } else { LISTENER_RING }, face.shade)
        }
        (false, FaceKind::Mark) => shaded(LISTENER_MARK, face.shade),
    }
}

/// All faces as one mesh. One mesh because adjacent anti-aliased polygons would leave hairline
/// seams between faces; a silhouette stroke then smooths the mesh's aliased edge.
fn paint_faces(painter: &egui::Painter, faces: &[PaintFace], selected: bool) {
    let mut mesh = egui::epaint::Mesh::default();
    for face in faces {
        let color = face_color(face, selected);
        let first = mesh.vertices.len() as u32;
        for &p in &face.points {
            mesh.colored_vertex(pos(p), color);
        }
        for i in 1..face.points.len() as u32 - 1 {
            mesh.add_triangle(first, first + i, first + i + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn paint_silhouette(painter: &egui::Painter, silhouette: &[Pos2], dashed: bool) {
    paint_outline(
        painter,
        silhouette,
        Stroke::new(1.0, Color32::from_black_alpha(110)),
        dashed,
    );
}

/// Paints a shaded horn: the faces, the rim of the mouth, and the silhouette.
pub(crate) fn paint_horn(
    painter: &egui::Painter,
    faces: &[PaintFace],
    mouth: &[Pos2],
    silhouette: &[Pos2],
    selected: bool,
    dashed: bool,
) {
    paint_faces(painter, faces, selected);
    // In Top the entire ring projects onto one segment. Stroking a closed,
    // collinear path can produce very long joins at the two ends.
    if mouth.len() == 2 {
        painter.line_segment([mouth[0], mouth[1]], Stroke::new(2., HORN_LIP));
    } else if mouth.len() > 2 {
        painter.add(egui::Shape::closed_line(
            mouth.to_vec(),
            Stroke::new(2.0, HORN_LIP),
        ));
    }
    paint_silhouette(painter, silhouette, dashed);
    if selected {
        paint_outline(painter, silhouette, Stroke::new(1.6, SELECTION), dashed);
    }
}

/// Boxed source number centred on `anchor`; returns its rectangle.
pub(crate) fn paint_number_badge(
    painter: &egui::Painter,
    anchor: Pos2,
    number: usize,
    font: f32,
    background: Color32,
    selected: bool,
) -> Rect {
    let text_color = if selected { CANVAS } else { HORN_NUMBER };
    let background = if selected { SOURCE } else { background };
    let galley = painter.layout_no_wrap(
        format!("{number:02}"),
        FontId::monospace(font.max(13.)),
        text_color,
    );
    let rect = Rect::from_center_size(anchor, galley.size() + Vec2::new(10.0, 5.0));
    let stroke = if selected {
        Stroke::new(1.5, SOURCE)
    } else {
        Stroke::new(1.0, HORN_NUMBER_STROKE)
    };
    painter.rect(rect, 4.0, background, stroke, egui::StrokeKind::Inside);
    painter.galley(rect.center() - galley.size() * 0.5, galley, text_color);
    rect
}

pub(crate) fn paint_letter(painter: &egui::Painter, at: Pos2, label: &str) {
    painter.text(
        at,
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        HORN_LETTER,
    );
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

/// Paints a Listener's solid. The disc inside the ring, `hole` in screen space, is painted in
/// the canvas colour first so that the grid does not show through the torus's hole.
pub(crate) fn paint_listener_solid(
    painter: &egui::Painter,
    faces: &[PaintFace],
    hole: Vec<Pos2>,
    background: Color32,
    silhouette: &[Pos2],
    selected: bool,
    dashed: bool,
) {
    if hole.len() >= 3 {
        painter.add(egui::Shape::convex_polygon(
            hole,
            background,
            PathStroke::NONE,
        ));
    }
    paint_faces(painter, faces, selected);
    paint_silhouette(painter, silhouette, dashed);
}

pub(crate) fn paint_listener_name(painter: &egui::Painter, top: Pos2, k: usize, font: f32) {
    painter.text(
        top,
        Align2::CENTER_TOP,
        format!("Listener {}", k + 1),
        FontId::proportional(font),
        LISTENER_NAME,
    );
}

pub(crate) fn paint_badge(painter: &egui::Painter, badge: Rect, binaural: bool) {
    let (fill, text) = if binaural {
        (BADGE_BINAURAL, Color32::WHITE)
    } else {
        (BADGE_STEREO, BADGE_STEREO_TEXT)
    };
    painter.rect(badge, 5.0, fill, Stroke::NONE, egui::StrokeKind::Inside);
    painter.text(
        badge.center(),
        Align2::CENTER_CENTER,
        if binaural { "BI" } else { "ST" },
        FontId::proportional(12.0),
        text,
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

fn circle_points(centre: Pos2, radius: f32) -> Vec<Pos2> {
    (0..RING_SEGMENTS)
        .map(|i| {
            let t = TAU * i as f32 / RING_SEGMENTS as f32;
            centre + Vec2::new(radius * t.cos(), radius * t.sin())
        })
        .collect()
}

/// A source's horn seen from above, mapped to screen pixels.
struct SourceScreen {
    faces: Vec<PaintFace>,

    hull: Vec<Pos2>,
    outline: Vec<Pos2>,
}

fn source_screen(tf: &Transform, shape: &Shape, z: f32) -> SourceScreen {
    let horn = geom::horn(shape);
    let mesh = horn_mesh::horn_mesh(shape, z);
    let map = |p: &Pt| pos(tf.to_screen(*p));
    SourceScreen {
        faces: horn_mesh::render(&mesh, &horn_mesh::Top(*tf)),
        hull: horn.hull.iter().map(map).collect(),
        // The outline follows the flare, which the convex hull would cut across.
        outline: horn.outline.iter().map(map).collect(),
    }
}

fn paint(painter: &egui::Painter, ctx: &PaintCtx) {
    let tf = ctx.tf;
    let params = ctx.params;
    paint_grid(painter, tf, ctx.rect, params);

    let shadow_fill = Color32::from_black_alpha(70);
    let shadow_line = Stroke::new(1.0, Color32::from_black_alpha(110));
    let screens: Vec<Option<SourceScreen>> = ctx
        .shapes
        .iter()
        .enumerate()
        .map(|(i, s)| {
            s.as_ref()
                .map(|s| source_screen(tf, s, params.sources[i].z.value()))
        })
        .collect();

    // Direction guides are screen-sized so they never represent a physical range.
    for (i, shape) in ctx.shapes.iter().enumerate() {
        if let Some(s) = shape {
            let c = pos(tf.to_screen((s.x, s.y)));
            let (_, d) = geom::screen_axes(s.yaw_deg);
            let forward = Vec2::new(-d.0, -d.1);
            let side = Vec2::new(forward.y, -forward.x);
            let active = ctx.selected == Some(Target::Source(i));
            for j in 0..3 {
                let radius = 33. + j as f32 * 10.;
                let pts = (0..=24)
                    .map(|n| {
                        let a = (n as f32 - 12.) * 0.045;
                        c + (forward * a.cos() + side * a.sin()) * radius
                    })
                    .collect();
                let alpha = if active { 155 - j * 40 } else { 76 - j * 22 };
                painter.add(egui::Shape::line(
                    pts,
                    Stroke::new(1.3, Color32::from_rgba_unmultiplied(255, 192, 100, alpha)),
                ));
            }
        }
    }
    for (i, shape) in ctx.shapes.iter().enumerate() {
        let (Some(shape), Some(screen)) = (shape, &screens[i]) else {
            continue;
        };
        let z = params.sources[i].z.value();
        if z != 0.0 {
            let off = geom::shadow_offset(tf, z);
            let c = pos(tf.to_screen((shape.x, shape.y)));
            painter.add(egui::Shape::convex_polygon(
                translated(&screen.hull, off),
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
            painter.circle_filled(
                c + Vec2::new(off.0, off.1),
                geom::LISTENER_RING_RADIUS,
                shadow_fill,
            );
            painter.line_segment([c, c + Vec2::new(off.0, off.1)], shadow_line);
        }
    }

    for (i, shape) in ctx.shapes.iter().enumerate() {
        let (Some(shape), Some(screen)) = (shape, &screens[i]) else {
            continue;
        };
        let z = params.sources[i].z.value();
        let selected = ctx.selected == Some(Target::Source(i));
        let centre = pos(tf.to_screen((shape.x, shape.y)));
        let end = |sign: f32| pos(tf.to_screen(geom::mouth_end(shape, sign)));
        let (left, right) = (end(-1.0), end(1.0));
        paint_horn(
            painter,
            &screen.faces,
            &[left, right],
            &screen.outline,
            selected,
            z < 0.0,
        );
        let (uw, ud) = geom::screen_axes(shape.yaw_deg);
        // Just outside the mouth ends, nudged towards the front so they clear the lip.
        if selected || ctx.live == Some(Target::Source(i)) {
            for (label, end, sign) in [("L", left, -1.0), ("R", right, 1.0)] {
                let shift = Vec2::new(
                    uw.0 * sign * LETTER_OUTSET - ud.0 * LETTER_FRONT_OFFSET,
                    uw.1 * sign * LETTER_OUTSET - ud.1 * LETTER_FRONT_OFFSET,
                );
                paint_letter(painter, end + shift, label);
            }
        }
        let throat = pos(tf.to_screen(geom::throat_end(shape)));
        let number = paint_number_badge(
            painter,
            throat + Vec2::new(ud.0, ud.1) * NUMBER_OUTSET,
            i + 1,
            13.0,
            ctx.background,
            selected,
        );
        if ctx.shows_height(Target::Source(i), z) && !selected {
            let body_bottom = screen.hull.iter().map(|p| p.y).fold(f32::MIN, f32::max);
            let (x, bottom) = if number.bottom() > body_bottom {
                (number.center().x, number.bottom())
            } else {
                (centre.x, body_bottom)
            };
            paint_height_label(painter, Pos2::new(x, bottom + 3.0), z);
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
        let mouth_centre = pos(tf.to_screen((shape.x, shape.y)));
        let rotate = pos(geom::rotate_handle_pos(tf, &shape));
        painter.line_segment([mouth_centre, rotate], Stroke::new(1.2, SOURCE));
        paint_rotate_circle(painter, rotate);
    }

    for (k, m) in ctx.listeners.iter().enumerate() {
        let Some(m) = m else { continue };
        let target = Target::Listener(k);
        let z = params.listeners[k].z.value();
        let centre = tf.to_screen((m.x, m.y));
        let selected = ctx.selected == Some(target);
        let dims = horn_mesh::ListenerDims::top_view(1.0 / tf.length(1.0));
        let faces = horn_mesh::render(
            &horn_mesh::listener_mesh((m.x, m.y), z, m.yaw_deg, &dims),
            &horn_mesh::Top(*tf),
        );
        let all: Vec<Pt> = faces
            .iter()
            .flat_map(|f| f.points.iter().copied())
            .collect();
        let silhouette: Vec<Pos2> = horn_mesh::silhouette(&all).into_iter().map(pos).collect();
        paint_listener_solid(
            painter,
            &faces,
            circle_points(
                pos(centre),
                geom::LISTENER_RING_RADIUS - tf.length(dims.tube),
            ),
            ctx.background,
            &silhouette,
            selected,
            z < 0.0,
        );
        painter.circle_filled(pos(centre), 3., LISTENER);
        if selected || ctx.live == Some(target) {
            paint_rotate_circle(
                painter,
                pos(geom::listener_rotate_handle_pos(centre, m.yaw_deg)),
            );
        }
        let labels = geom::listener_layout(centre, m.yaw_deg);
        paint_listener_name(painter, pos(labels.name_top), k, geom::LISTENER_NAME_FONT);
        let badge = Rect::from_min_max(pos(labels.badge.0), pos(labels.badge.1));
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
    let (x0, y1) = tf.to_world((rect.left(), rect.top()));
    let (x1, y0) = tf.to_world((rect.right(), rect.bottom()));
    let floor = Rect::from_two_pos(
        pos(tf.to_screen((-16., 16.))),
        pos(tf.to_screen((16., -16.))),
    );
    painter.rect_filled(floor, 0., Color32::from_rgb(21, 28, 39));
    let step = geom::visible_spacing(params.grid_spacing(), tf.length(1.) * 0.4);
    for (horizontal, lo, hi) in [(false, x0, x1), (true, y0, y1)] {
        for v in geom::grid_lines(lo.max(-16.), hi.min(16.), step) {
            let (a, b) = if horizontal {
                ((-16., v), (16., v))
            } else {
                ((v, -16.), (v, 16.))
            };
            painter.line_segment(
                [pos(tf.to_screen(a)), pos(tf.to_screen(b))],
                grid_stroke(v, params.snap_enabled()),
            );
        }
    }
    for (horizontal, lo, hi) in [(false, x0, x1), (true, y0, y1)] {
        for v in geom::grid_lines(
            lo.max(-16.),
            hi.min(16.),
            if tf.length(4.) < 50. { 8. } else { 4. },
        ) {
            let p = if horizontal {
                Pos2::new(floor.left().max(rect.left()) + 8., tf.to_screen((0., v)).1)
            } else {
                Pos2::new(tf.to_screen((v, 0.)).0, rect.top() + 8.)
            };
            if horizontal && (p.y < rect.top() + 24. || p.y > rect.bottom() - 9.) {
                continue;
            }
            if !horizontal && (p.x < rect.left() + 25. || p.x > rect.right() - 15.) {
                continue;
            }
            painter.text(
                p,
                if horizontal {
                    Align2::LEFT_CENTER
                } else {
                    Align2::CENTER_TOP
                },
                format!("{v:.0}"),
                FontId::monospace(12.),
                Color32::from_rgb(143, 160, 182),
            );
        }
    }
}

pub(crate) fn grid_stroke(v: f32, snap: bool) -> Stroke {
    let alpha = if v == 0. {
        92
    } else if v % 4. == 0. {
        37
    } else if snap {
        12
    } else {
        8
    };
    Stroke::new(1., Color32::from_rgba_unmultiplied(133, 163, 197, alpha))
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

#[cfg(test)]
mod viewport_tests {
    use super::*;

    #[test]
    fn zoom_anchors_pointer_and_reset_restores_origin() {
        let rect = Rect::from_min_size(Pos2::new(0., 56.), Vec2::new(900., 500.));
        let mut view = Viewport::default();
        let cursor = Pos2::new(510., 345.);
        let world = view.transform(rect).to_world(pt(cursor));
        view.scale(2., cursor - rect.center());
        assert!(pos(view.transform(rect).to_screen(world)).distance(cursor) < 0.001);
        view.offset += Vec2::new(90., 150.);
        view.scale(0.1, Vec2::ZERO);
        assert_eq!(view.zoom, 1.);
        assert_eq!(pos(view.transform(rect).to_screen((0., 0.))), rect.center());
    }

    #[test]
    fn initial_framing_keeps_distant_listeners_visible() {
        let mut view = Viewport::default();
        let mut listener = ListenerGeom {
            x: 0.,
            y: -4.,
            yaw_deg: 0.,
        };
        view.frame(&[], &[Some(listener)]);
        assert!(view.zoom > 1.);
        listener.y = 16.;
        view.frame(&[], &[Some(listener)]);
        assert_eq!(view.zoom, 1.);
    }
}
