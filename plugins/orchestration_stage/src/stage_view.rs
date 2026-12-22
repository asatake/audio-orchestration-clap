//! Interactive stage canvas. Geometry lives in `stage_geom`; this file turns pointer input into
//! parameter gestures and paints the result.

use crate::camera::Camera;
use crate::horn_mesh::{FaceKind, PaintFace};
use crate::marker::{self, MarkerStyle, CANVAS_EDGE, LISTENER, SOURCE};
use crate::params::{
    StageParams, ViewMode, LISTENER_X_RANGE, LISTENER_Y_RANGE, LISTENER_Z_RANGE, SOURCE_SIZE_RANGE,
    SOURCE_X_RANGE, SOURCE_Y_RANGE, SOURCE_Z_RANGE,
};
use crate::stage_geom::{
    self as geom, Handle, Hit, ListenerGeom, Pt, Shape, SourceHandles, Target, Transform,
};
use egui::{
    epaint::PathStroke, Align2, Color32, CursorIcon, FontId, PointerButton, Pos2, Rect, Sense,
    Stroke, Ui, Vec2,
};
use nice_plug::prelude::*;
use stage_core::NUM_SOURCES;

const SELECTION: Color32 = Color32::from_rgb(255, 246, 219);
/// Base colours of the horn before shading, and the fixed colours of its inner surfaces.
const HORN_OUTER: Color32 = Color32::from_rgb(255, 192, 100);
/// What `HORN_OUTER` becomes on a muted source.
const HORN_MUTED: Color32 = Color32::from_rgb(0x79, 0x87, 0x97);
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
/// Space for the `M` left of the number in a muted source's number box.
const MUTE_COLUMN_W: f32 = 14.;
const BADGE_STEREO: Color32 = Color32::from_rgb(32, 65, 72);
const BADGE_STEREO_TEXT: Color32 = Color32::from_rgb(150, 248, 240);
const BADGE_BINAURAL: Color32 = Color32::from_rgb(92, 72, 166);
pub(crate) const YAW_STEP_DEG: f32 = 15.0;

/// What the pointer is currently dragging. Every variant has had `begin_set_parameter` called on
/// the parameters it touches and must be closed with `end_drag`.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Drag {
    Source {
        index: usize,
        grab: Pt,
    },
    /// `grab` is the size the pointer read at the press minus the current size.
    Handle {
        index: usize,
        handle: Handle,
        grab: f32,
        /// Screen position of the press. Until the pointer leaves it the size stays as it is:
        /// snapping would otherwise push a size below the grid's minimum up to it on a press that
        /// egui has already turned into a drag by holding.
        press: Pt,
    },
    /// `grab` is the yaw the pointer read at the press minus the current yaw (degrees).
    SourceYaw {
        index: usize,
        grab: f32,
    },
    Listener {
        index: usize,
        grab: Pt,
    },
    ListenerYaw {
        index: usize,
        grab: f32,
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
    /// Smoothed glow level of each source, set by the app before every frame.
    pub glow: [f32; NUM_SOURCES],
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
        Drag::Handle { index, handle, .. } => {
            let s = &params.sources[index];
            vec![if handle.is_horizontal() { &s.w } else { &s.d }]
        }
        Drag::SourceYaw { index, .. } => vec![&params.sources[index].yaw],
        Drag::Listener { index, .. } => {
            vec![&params.listeners[index].x, &params.listeners[index].y]
        }
        Drag::ListenerYaw { index, .. } => vec![&params.listeners[index].yaw],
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
        Drag::Handle {
            index,
            handle,
            grab,
            press,
        } => {
            if pointer_screen == press {
                return;
            }
            let s = &params.sources[index];
            let center = (s.x.value(), s.y.value());
            let size = geom::resize_grabbed(
                handle,
                center,
                pointer,
                s.yaw.value(),
                grab,
                SOURCE_SIZE_RANGE,
                snap.grid,
            );
            set(
                setter,
                if handle.is_horizontal() { &s.w } else { &s.d },
                size,
            );
        }
        Drag::SourceYaw { index, grab } => {
            let s = &params.sources[index];
            let centre = (s.x.value(), s.y.value());
            set(
                setter,
                &s.yaw,
                geom::mouth_yaw_from_pointer_grabbed(centre, pointer, grab, snap.step),
            );
        }
        Drag::Listener { index, grab } => {
            let l = &params.listeners[index];
            let (x, y) =
                geom::drag_to(pointer, grab, LISTENER_X_RANGE, LISTENER_Y_RANGE, snap.grid);
            set(setter, &l.x, x);
            set(setter, &l.y, y);
        }
        Drag::ListenerYaw { index, grab } => {
            let l = &params.listeners[index];
            let centre = (l.x.value(), l.y.value());
            set(
                setter,
                &l.yaw,
                geom::yaw_from_pointer_grabbed(centre, pointer, grab, snap.step),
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
        Hit::SourceHandle(index, handle) => {
            let s = &params.sources[index];
            let current = if handle.is_horizontal() {
                s.w.value()
            } else {
                s.d.value()
            };
            let centre = (s.x.value(), s.y.value());
            let grab = geom::resize_grab(handle, centre, world, s.yaw.value(), current);
            Some(Drag::Handle {
                index,
                handle,
                grab,
                press: origin,
            })
        }
        Hit::SourceRotate(index) => {
            let s = &params.sources[index];
            let grab = geom::yaw_grab((s.x.value(), s.y.value()), world, s.yaw.value(), true);
            Some(Drag::SourceYaw { index, grab })
        }
        Hit::ListenerRotate(index) => {
            let l = &params.listeners[index];
            let grab = geom::yaw_grab((l.x.value(), l.y.value()), world, l.yaw.value(), false);
            Some(Drag::ListenerYaw { index, grab })
        }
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

    /// Enables the lowest disabled source, unmuted, and places it near (0, 4), clear of other
    /// sources and enabled Listeners.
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
        // Only when needed: a host recording automation would write a point for every gesture.
        if s.mute.value() {
            setter.begin_set_parameter(&s.mute);
            setter.set_parameter(&s.mute, false);
            setter.end_set_parameter(&s.mute);
        }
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

    /// The Top view's world-to-screen mapping for a canvas `rect`, as `show` computes it.
    #[cfg(test)]
    pub(crate) fn top_transform(&mut self, rect: Rect) -> Transform {
        self.viewport.transform(rect)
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

        let (shapes, listeners) = scene_slots(params);
        let hit = response
            .hover_pos()
            .map(pt)
            .filter(|_| self.drag.is_none())
            .and_then(|p| geom::hit_test(&tf, &shapes, &listeners, self.selected, p));
        let cursor = match (self.drag, hit) {
            (Some(Drag::Height { .. }), _) => CursorIcon::ResizeVertical,
            (Some(Drag::Handle { index, handle, .. }), _) => {
                shapes[index].map_or(CursorIcon::Default, |s| resize_cursor(&tf, &s, handle))
            }
            (Some(_), _) => CursorIcon::Grabbing,
            (None, Some(Hit::SourceHandle(i, h))) => {
                shapes[i].map_or(CursorIcon::Default, |s| resize_cursor(&tf, &s, h))
            }
            (None, Some(Hit::ListenerBadge(_))) => CursorIcon::PointingHand,
            (None, Some(_)) => CursorIcon::Grab,
            _ => CursorIcon::Default,
        };
        if cursor != CursorIcon::Default {
            ui.ctx().set_cursor_icon(cursor);
        }

        let height_target = match self.drag {
            Some(Drag::Height { target, .. }) => Some(target),
            _ => None,
        };
        let moving = match self.drag {
            Some(Drag::Source { index, .. }) => shapes[index].map(|s| (s.x, s.y)),
            Some(Drag::Listener { index, .. }) => listeners[index].map(|m| (m.x, m.y)),
            _ => None,
        };
        let ctx = PaintCtx {
            tf: &tf,
            params,
            shapes: &shapes,
            listeners: &listeners,
            selected: self.selected,
            grabbed: self.drag.and_then(drag_hit),
            hit,
            height_target,
            rect,
            snap_highlight: snap.grid.and(moving),
            glow: &self.glow,
        };
        paint(&painter, &ctx);
    }
}

/// The hit a gesture in progress holds on to, so that its handle stays highlighted.
fn drag_hit(drag: Drag) -> Option<Hit> {
    match drag {
        Drag::Handle { index, handle, .. } => Some(Hit::SourceHandle(index, handle)),
        Drag::SourceYaw { index, .. } => Some(Hit::SourceRotate(index)),
        Drag::ListenerYaw { index, .. } => Some(Hit::ListenerRotate(index)),
        _ => None,
    }
}

struct PaintCtx<'a> {
    tf: &'a Transform,
    params: &'a StageParams,
    shapes: &'a [Option<Shape>],
    listeners: &'a [Option<ListenerGeom>],
    selected: Option<Target>,
    /// Handle held by the drag in progress.
    grabbed: Option<Hit>,
    /// What the pointer rests on while no gesture runs.
    hit: Option<Hit>,
    height_target: Option<Target>,
    rect: Rect,
    /// Grid point (world) the dragged object snaps to.
    snap_highlight: Option<Pt>,
    glow: &'a [f32; NUM_SOURCES],
}

impl PaintCtx<'_> {
    fn hovered(&self) -> Option<Target> {
        self.hit.map(Hit::target)
    }

    fn hot(&self) -> Option<Hit> {
        self.grabbed.or(self.hit)
    }

    fn shows_height(&self, target: Target, z: f32) -> bool {
        self.height_target == Some(target) || (self.hovered() == Some(target) && z != 0.0)
    }

    fn style(&self, target: Target) -> MarkerStyle {
        MarkerStyle {
            selected: self.selected == Some(target),
            hovered: self.hovered() == Some(target),
            muted: match target {
                Target::Source(i) => self.params.sources[i].mute.value(),
                Target::Listener(_) => false,
            },
            glow_level: match target {
                Target::Source(i) => self.glow[i],
                Target::Listener(_) => 0.,
            },
        }
    }

    fn centre(&self, x: f32, y: f32) -> Pos2 {
        pos(self.tf.to_screen((x, y)))
    }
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

/// `color` of a sounding horn turned into the slate of a muted one, darker by the same steps so
/// that the shading survives.
fn slate(color: Color32) -> Color32 {
    let luma =
        |c: Color32| 0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b());
    shaded(HORN_MUTED, luma(color) / luma(HORN_OUTER))
}

/// All faces as one mesh. One mesh because adjacent anti-aliased polygons would leave hairline
/// seams between faces; a silhouette stroke then smooths the mesh's aliased edge.
fn paint_faces(
    painter: &egui::Painter,
    faces: &[PaintFace],
    color_of: impl Fn(&PaintFace) -> Color32,
) {
    let mut mesh = egui::epaint::Mesh::default();
    for face in faces {
        let color = color_of(face);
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
    style: MarkerStyle,
    dashed: bool,
) {
    let tone = |c: Color32| if style.muted { slate(c) } else { c };
    let outline_painter = painter;
    let mut body = painter.clone();
    if style.muted {
        body.multiply_opacity(marker::MUTED_OPACITY);
    }
    let painter = &body;
    paint_faces(painter, faces, |f| tone(face_color(f, style.selected)));
    let lip = Stroke::new(2., tone(HORN_LIP));
    // In Top the entire ring projects onto one segment. Stroking a closed,
    // collinear path can produce very long joins at the two ends.
    if mouth.len() == 2 {
        painter.line_segment([mouth[0], mouth[1]], lip);
    } else if mouth.len() > 2 {
        painter.add(egui::Shape::closed_line(mouth.to_vec(), lip));
    }
    paint_silhouette(painter, silhouette, dashed);
    if style.selected {
        let color = if style.muted { SOURCE } else { SELECTION };
        paint_outline(outline_painter, silhouette, Stroke::new(1.6, color), dashed);
    }
}

/// Boxed source number centred on `anchor`, `M 02` in slate when muted; returns its rectangle.
pub(crate) fn paint_number_badge(
    painter: &egui::Painter,
    anchor: Pos2,
    number: usize,
    font: f32,
    background: Color32,
    style: MarkerStyle,
) -> Rect {
    let (text_color, background, stroke) = if style.muted {
        let look = marker::muted_look(style);
        let stroke = if style.selected {
            Stroke::new(1.5, SOURCE)
        } else {
            Stroke::new(1., look.edge)
        };
        (look.ink, look.fill, stroke)
    } else if style.selected {
        (CANVAS_EDGE, SOURCE, Stroke::new(1.5, SOURCE))
    } else {
        (HORN_NUMBER, background, Stroke::new(1., HORN_NUMBER_STROKE))
    };
    let mute_w = if style.muted { MUTE_COLUMN_W } else { 0. };
    let galley = painter.layout_no_wrap(
        format!("{number:02}"),
        FontId::monospace(font.max(13.)),
        text_color,
    );
    let rect = Rect::from_center_size(anchor, galley.size() + Vec2::new(10.0 + mute_w, 5.0));
    painter.rect(rect, 4.0, background, stroke, egui::StrokeKind::Inside);
    let number_at = rect.center() + Vec2::new(mute_w * 0.5, 0.) - galley.size() * 0.5;
    painter.galley(number_at, galley, text_color);
    if style.muted {
        let divider = rect.left() + mute_w + 1.;
        painter.vline(
            divider,
            rect.top() + 4.0..=rect.bottom() - 4.0,
            Stroke::new(1., marker::tint(text_color, 80)),
        );
        let glyph = Pos2::new((rect.left() + divider) * 0.5 + 0.5, rect.center().y);
        marker::paint_mute_glyph(painter, glyph, text_color);
    }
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
    paint_faces(painter, faces, |f| face_color(f, selected));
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

/// Pixels between a marker's lower edge and its height label.
const HEIGHT_LABEL_GAP: f32 = 7.0;

fn world_bounds(tf: &Transform, rect: Rect) -> (Pt, Pt) {
    (
        tf.to_world((rect.left(), rect.bottom())),
        tf.to_world((rect.right(), rect.top())),
    )
}

fn paint_fans(painter: &egui::Painter, ctx: &PaintCtx, crowded: bool) {
    let fan = |x: f32, y: f32, heading_deg: f32, target: Target| {
        let (color, muted) = match target {
            Target::Source(i) => {
                let muted = ctx.params.sources[i].mute.value();
                (marker::source_color(muted), muted)
            }
            Target::Listener(_) => (LISTENER, false),
        };
        let active = ctx.selected == Some(target);
        marker::paint_yaw_fan(
            painter,
            ctx.tf,
            &marker::Fan {
                origin: [x, y, 0.],
                heading_deg,
                color,
                active,
                muted,
                dim: marker::dim_for(crowded, active),
            },
        );
    };
    for (i, s) in ctx.shapes.iter().enumerate() {
        if let Some(s) = s {
            fan(
                s.x,
                s.y,
                marker::source_heading(s.yaw_deg),
                Target::Source(i),
            );
        }
    }
    for (k, m) in ctx.listeners.iter().enumerate() {
        if let Some(m) = m {
            fan(m.x, m.y, m.yaw_deg, Target::Listener(k));
        }
    }
}

fn paint_height(
    painter: &egui::Painter,
    ctx: &PaintCtx,
    target: Target,
    z: f32,
    bottom: f32,
    x: f32,
) {
    if ctx.shows_height(target, z) {
        paint_height_label(painter, Pos2::new(x, bottom + HEIGHT_LABEL_GAP), z);
    }
}

fn paint_underlays(painter: &egui::Painter, ctx: &PaintCtx) {
    for (i, s) in ctx.shapes.iter().enumerate() {
        if let Some(s) = s {
            let style = ctx.style(Target::Source(i));
            marker::paint_underlay(painter, ctx.centre(s.x, s.y), SOURCE, style);
            if style.selected {
                marker::paint_directivity_outline(
                    painter,
                    ctx.tf,
                    &ctx.params.sources[i].to_source(),
                );
            }
        }
    }
    for (k, m) in ctx.listeners.iter().enumerate() {
        if let Some(m) = m {
            let style = ctx.style(Target::Listener(k));
            marker::paint_underlay(painter, ctx.centre(m.x, m.y), LISTENER, style);
        }
    }
}

fn paint_sources(painter: &egui::Painter, ctx: &PaintCtx) {
    for (i, shape) in ctx.shapes.iter().enumerate() {
        let Some(s) = shape else { continue };
        let c = ctx.centre(s.x, s.y);
        let target = Target::Source(i);
        marker::paint_source_marker(painter, c, geom::MARKER_RADIUS, i + 1, ctx.style(target));
        let z = ctx.params.sources[i].z.value();
        let bottom = c.y + geom::MARKER_RADIUS;
        paint_height(painter, ctx, target, z, bottom, c.x);
    }
}

fn paint_listeners(painter: &egui::Painter, ctx: &PaintCtx) {
    let badges = geom::top_badges(ctx.tf, ctx.listeners, ctx.selected);
    for (k, listener) in ctx.listeners.iter().enumerate() {
        let (Some(m), Some(slot)) = (listener, badges[k]) else {
            continue;
        };
        let target = Target::Listener(k);
        let c = ctx.centre(m.x, m.y);
        let badge = Rect::from_min_max(pos(slot.rect.0), pos(slot.rect.1));
        marker::paint_listener_marker(
            painter,
            c,
            geom::MARKER_RADIUS,
            slot,
            k,
            ctx.params.listeners[k].binaural.value(),
            ctx.style(target),
        );
        paint_height(
            painter,
            ctx,
            target,
            ctx.params.listeners[k].z.value(),
            badge.bottom(),
            c.x,
        );
    }
}

/// Handles of the selected object, above every marker.
fn paint_selected_handles(
    painter: &egui::Painter,
    ctx: &PaintCtx,
    handles: Option<&SourceHandles>,
) {
    let hot = ctx.hot();
    match (ctx.selected, handles) {
        (Some(Target::Source(_)), Some(h)) => marker::paint_source_handles(painter, h, hot),
        (Some(Target::Listener(k)), _) => {
            let Some(m) = ctx.listeners[k] else { return };
            let c = ctx.centre(m.x, m.y);
            let handle = pos(geom::listener_rotate_handle_pos(pt(c), m.yaw_deg));
            let is_hot = matches!(hot, Some(Hit::ListenerRotate(i)) if i == k);
            marker::paint_listener_rotate(painter, c, handle, is_hot);
        }
        _ => {}
    }
}

fn paint(painter: &egui::Painter, ctx: &PaintCtx) {
    let tf = ctx.tf;
    marker::paint_canvas(painter, ctx.rect);
    if ctx.params.snap_enabled() {
        marker::paint_grid_dots(
            painter,
            tf,
            ctx.params.grid_spacing(),
            world_bounds(tf, ctx.rect),
        );
    }
    marker::paint_floor(painter, tf, std::f32::consts::PI);

    let centres: Vec<Pos2> = ctx
        .shapes
        .iter()
        .flatten()
        .map(|s| (s.x, s.y))
        .chain(ctx.listeners.iter().flatten().map(|m| (m.x, m.y)))
        .map(|(x, y)| ctx.centre(x, y))
        .collect();
    paint_fans(painter, ctx, marker::is_crowded(&centres));

    let handles = match ctx.selected {
        Some(Target::Source(i)) => ctx.shapes[i].map(|s| geom::source_handles(tf, &s)),
        _ => None,
    };
    if let Some(h) = &handles {
        marker::paint_source_guides(painter, h);
    }
    paint_underlays(painter, ctx);
    paint_sources(painter, ctx);
    paint_listeners(painter, ctx);
    if let Some(at) = ctx.snap_highlight {
        marker::paint_snap_highlight(painter, tf, at);
    }
    paint_selected_handles(painter, ctx, handles.as_ref());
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
