//! The Field look of the 3D view: screen-space markers anchored in world space over a distance
//! floor measured from the stage origin. The short fans indicate yaw only, never gain or
//! acoustic range. Picking tests exactly the circles and badges that are painted.

use super::{Scene, SceneState, Slots};
use crate::camera::Projection;
use crate::marker::{self, Fan, MarkerStyle, LISTENER};
use crate::params::StageParams;
use crate::stage_geom::{self as geom, Pt, Target};
use crate::stage_view::{paint_height_label, pos};
use crate::view3d_geom::{Hit3d, Pick};
use egui::{vec2, Color32, Painter, Pos2, Rect, Stroke};

/// Marker radius in pixels: about `RADIUS_METRES` of world, kept within a readable range.
const RADIUS_METRES: f32 = 0.58;
const RADIUS_PX: (f32, f32) = (12., 19.);
const STEM_ALPHA: u8 = 165;
const MUTED_STEM_ALPHA: u8 = 130;
const FOOT_RING_RADIUS: f32 = 5.3;
const FOOT_DOT_RADIUS: f32 = 2.3;
const FOOT_GLOW: egui::Vec2 = vec2(30., 13.);
const FOOT_MARGIN: f32 = 25.;
const HEIGHT_LABEL_GAP: f32 = 7.;

fn radius(depth: f32, proj: &Projection) -> f32 {
    (RADIUS_METRES / proj.metres_per_pixel(depth)).clamp(RADIUS_PX.0, RADIUS_PX.1)
}

/// One marker, projected for the current frame.
#[derive(Clone, Debug)]
pub(super) struct FieldItem {
    target: Target,
    /// Position in the world, from the frame's snapshot.
    world: [f32; 3],
    /// Degrees clockwise from +y that the fan points to.
    heading_deg: f32,
    centre: Pt,
    depth: f32,
    radius: f32,
    /// Mode badge of a Listener, as laid out for the frame, and its mode.
    badge: Option<geom::BadgeSlot>,
    binaural: bool,
    /// Vertical line from the marker to the z = 0 plane.
    stem: Option<(Pt, Pt)>,
}

impl Pick for FieldItem {
    fn target(&self) -> Target {
        self.target
    }

    fn depth(&self) -> f32 {
        self.depth
    }

    fn z(&self) -> f32 {
        self.world[2]
    }

    fn pick(&self, p: Pt) -> Option<Hit3d> {
        if let (Some(slot), Target::Listener(k)) = (self.badge, self.target) {
            if geom::in_rect(p, slot.rect) {
                return Some(Hit3d::Badge(k));
            }
        }
        let inside = (p.0 - self.centre.0).hypot(p.1 - self.centre.1) <= self.radius;
        inside.then_some(Hit3d::Body(self.target))
    }
}

fn item(proj: &Projection, target: Target, world: [f32; 3], heading_deg: f32) -> Option<FieldItem> {
    let (centre, depth) = proj.project(world)?;
    let radius = radius(depth, proj);
    let stem = if world[2] == 0. {
        None
    } else {
        proj.clip_segment(world, [world[0], world[1], 0.])
    };
    Some(FieldItem {
        target,
        world,
        heading_deg,
        centre,
        depth,
        radius,
        badge: None,
        binaural: false,
        stem,
    })
}

/// Every enabled marker in front of the camera, far to near.
pub(super) fn items(proj: &Projection, slots: &Slots) -> Vec<FieldItem> {
    let sources = slots.shapes.iter().enumerate().filter_map(|(i, s)| {
        let s = (*s)?;
        let world = [s.x, s.y, slots.source_z[i]];
        item(
            proj,
            Target::Source(i),
            world,
            marker::source_heading(s.yaw_deg),
        )
    });
    let listeners = slots.listeners.iter().enumerate().filter_map(|(k, m)| {
        let m = (*m)?;
        let world = [m.x, m.y, slots.listener_z[k]];
        let mut it = item(proj, Target::Listener(k), world, m.yaw_deg)?;
        it.binaural = slots.binaural[k];
        Some(it)
    });
    let mut items: Vec<FieldItem> = sources.chain(listeners).collect();
    let mut markers = vec![None; slots.listeners.len()];
    for it in &items {
        if let Target::Listener(k) = it.target {
            markers[k] = Some((it.centre, it.radius));
        }
    }
    let selected = match slots.selected {
        Some(Target::Listener(k)) => Some(k),
        _ => None,
    };
    let badges = geom::layout_badges(&markers, selected);
    for it in &mut items {
        if let Target::Listener(k) = it.target {
            it.badge = badges[k];
        }
    }
    items.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    items
}

fn color_of(target: Target, state: &SceneState) -> Color32 {
    match target {
        Target::Source(i) => marker::source_color(state.muted[i]),
        Target::Listener(_) => LISTENER,
    }
}

fn is_muted(target: Target, state: &SceneState) -> bool {
    matches!(target, Target::Source(i) if state.muted[i])
}

fn paint_stem(p: &Painter, item: &FieldItem, state: &SceneState) {
    let Some((_, b)) = item.stem else { return };
    let color = color_of(item.target, state);
    let muted = is_muted(item.target, state);
    let foot = pos(b);
    let near_marker = pos(item.centre).distance(foot) <= item.radius + 4.;
    if p.clip_rect().expand(FOOT_MARGIN).contains(foot) && !near_marker {
        if !muted {
            marker::glow(p, foot, FOOT_GLOW, color, 45);
        }
        p.circle_stroke(
            foot,
            FOOT_RING_RADIUS,
            Stroke::new(1., marker::tint(color, 120)),
        );
        p.circle_filled(foot, FOOT_DOT_RADIUS, color);
    }
    let stem_alpha = if muted { MUTED_STEM_ALPHA } else { STEM_ALPHA };
    let Some(start) = marker::leave_marker(pos(item.centre), item.radius, foot) else {
        return;
    };
    p.line_segment(
        [start, foot],
        Stroke::new(1., marker::tint(color, stem_alpha)),
    );
}

fn style_of(item: &FieldItem, state: &SceneState) -> MarkerStyle {
    MarkerStyle {
        selected: state.selected == Some(item.target),
        hovered: state.hovered == Some(item.target),
        muted: is_muted(item.target, state),
        glow_level: match item.target {
            Target::Source(i) => state.glow[i],
            Target::Listener(_) => 0.,
        },
    }
}

fn paint_marker(p: &Painter, item: &FieldItem, state: &SceneState) {
    let c = pos(item.centre);
    let style = style_of(item, state);
    let mut bottom = c.y + item.radius;
    match (item.target, item.badge) {
        (Target::Source(i), _) => {
            marker::paint_source_marker(p, c, item.radius, i + 1, style);
        }
        (Target::Listener(k), Some(slot)) => {
            let badge = Rect::from_min_max(pos(slot.rect.0), pos(slot.rect.1));
            marker::paint_listener_marker(p, c, item.radius, slot, k, item.binaural, style);
            bottom = badge.bottom();
        }
        (Target::Listener(_), None) => {}
    }
    let z = item.world[2];
    if state.height_target == Some(item.target) || (style.hovered && z != 0.) {
        paint_height_label(p, Pos2::new(c.x, bottom + HEIGHT_LABEL_GAP), z);
    }
}

pub(super) fn paint(
    p: &Painter,
    proj: &Projection,
    items: &[FieldItem],
    params: &StageParams,
    state: &SceneState,
) {
    marker::paint_canvas(p, p.clip_rect());
    marker::paint_floor(p, proj, marker::label_angle_for_eye(proj.eye()));
    marker::paint_axis_dots(p, proj);
    let centres: Vec<Pos2> = items.iter().map(|i| pos(i.centre)).collect();
    let crowded = marker::is_crowded(&centres);
    for item in items {
        paint_stem(p, item, state);
        let active = state.selected == Some(item.target);
        marker::paint_yaw_fan(
            p,
            proj,
            &Fan {
                origin: item.world,
                heading_deg: item.heading_deg,
                color: color_of(item.target, state),
                active,
                muted: is_muted(item.target, state),
                dim: marker::dim_for(crowded, active),
            },
        );
    }
    for item in items {
        marker::paint_underlay(
            p,
            pos(item.centre),
            color_of(item.target, state),
            style_of(item, state),
        );
        if let (Target::Source(i), true) = (item.target, state.selected == Some(item.target)) {
            marker::paint_directivity_outline(p, proj, &params.sources[i].to_source());
        }
    }
    for item in items {
        paint_marker(p, item, state);
    }
}

/// The Field look as a scene mode of the 3D view.
pub(super) struct Field;

impl Scene for Field {
    type Item = FieldItem;

    fn items(proj: &Projection, slots: &Slots) -> Vec<FieldItem> {
        items(proj, slots)
    }

    fn paint(
        painter: &Painter,
        proj: &Projection,
        items: &[FieldItem],
        params: &StageParams,
        state: &SceneState,
    ) {
        paint(painter, proj, items, params, state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use crate::stage_geom::{ListenerGeom, Shape};
    use crate::stage_view::pt;
    use crate::view3d_geom::hit_test;

    const RECT: (f32, f32, f32, f32) = (0., 0., 900., 500.);

    fn listener(x: f32, y: f32) -> Option<ListenerGeom> {
        Some(ListenerGeom { x, y, yaw_deg: 0. })
    }

    fn scene(proj: &Projection, listeners: &[Option<ListenerGeom>], z: &[f32]) -> Vec<FieldItem> {
        let slots = Slots {
            shapes: &[],
            listeners,
            source_z: &[],
            listener_z: z,
            binaural: &[false; 8],
            selected: None,
        };
        items(proj, &slots)
    }

    #[test]
    fn marker_and_badge_share_the_drawn_hit_regions() {
        let proj = Projection::new(Camera::default(), RECT);
        let scene = scene(&proj, &[None, listener(0., 0.)], &[0., 2.]);
        let m = &scene[0];
        assert_eq!(
            hit_test(&scene, m.centre),
            Some(Hit3d::Body(Target::Listener(1)))
        );
        assert!(m.stem.is_some());
        let (a, b) = m.badge.unwrap().rect;
        assert_eq!(
            hit_test(&scene, pt(pos(a).lerp(pos(b), 0.5))),
            Some(Hit3d::Badge(1))
        );
        assert_eq!(
            hit_test(&scene, (m.centre.0 + m.radius + 6., m.centre.1)),
            None
        );
        assert!(hit_test(&scene, (m.centre.0 + m.radius - 0.5, m.centre.1)).is_some());
    }

    #[test]
    fn crowded_field_badges_are_compacted_and_hit_where_drawn() {
        let proj = Projection::new(Camera::default(), RECT);
        let listeners = [listener(-0.5, 0.), listener(0., 0.), listener(0.5, 0.)];
        let slots = Slots {
            shapes: &[],
            listeners: &listeners,
            source_z: &[],
            listener_z: &[0.; 3],
            binaural: &[false; 3],
            selected: Some(Target::Listener(1)),
        };
        let scene = items(&proj, &slots);
        let badge = |k: usize| {
            scene
                .iter()
                .find(|i| i.target == Target::Listener(k))
                .and_then(|i| i.badge)
                .unwrap()
        };
        assert!(!badge(1).compact);
        assert!(badge(0).compact || badge(2).compact);
        for k in 0..3 {
            let (a, b) = badge(k).rect;
            let mid = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
            assert_eq!(hit_test(&scene, mid), Some(Hit3d::Badge(k)));
        }
    }

    #[test]
    fn closest_marker_wins_along_a_shared_ray() {
        let proj = Projection::new(
            Camera {
                elevation_deg: 0.,
                ..Camera::default()
            },
            RECT,
        );
        let scene = scene(
            &proj,
            &[listener(0., -2.), listener(0., 3.), listener(0., -60.)],
            &[0.; 3],
        );
        assert_eq!(scene.len(), 2);
        assert_eq!(
            hit_test(&scene, (450., 250.)),
            Some(Hit3d::Body(Target::Listener(0)))
        );
    }

    #[test]
    fn the_fan_follows_the_snapshot_heading() {
        let proj = Projection::new(Camera::default(), RECT);
        let slots = Slots {
            shapes: &[Some(Shape {
                x: 1.,
                y: 2.,
                w: 2.,
                d: 2.,
                yaw_deg: 30.,
            })],
            listeners: &[],
            source_z: &[1.5],
            listener_z: &[],
            binaural: &[],
            selected: None,
        };
        let scene = items(&proj, &slots);
        assert_eq!(scene[0].world, [1., 2., 1.5]);
        assert_eq!(scene[0].heading_deg, 210.);
    }
}
