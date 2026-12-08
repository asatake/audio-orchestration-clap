//! Scene geometry of the 3D view without any GUI dependency: projected outlines, paint order
//! and hit testing. Sources and Listeners are horizontal discs at their own height.

use crate::camera::{Projection, V3};
use crate::stage_geom::{ListenerGeom, Pt, Shape, Target};
use std::f32::consts::TAU;

/// Circumradius (m) of the Listener hexagon. Like the top view, the hexagon is not rotated by yaw.
pub const LISTENER_HEX_RADIUS: f32 = 0.75;
/// Pixel radius around an object's centre that always counts as the body, so far-away objects
/// stay grabbable.
pub const MIN_PICK_PX: f32 = 8.0;
const ELLIPSE_SEGMENTS: usize = 48;
const MARK_HALF_BASE: f32 = 0.2;
const MARK_LENGTH: f32 = 0.35;
const BADGE_SIZE: Pt = (28.0, 16.0);
const BADGE_GAP: f32 = 4.0;

/// One paintable and pickable object, projected for the current frame.
#[derive(Clone, Debug)]
pub struct Item {
    pub target: Target,
    pub depth: f32,
    pub centre: Pt,
    pub z: f32,
    /// Projected, near-clipped outline (convex).
    pub body: Vec<Pt>,
    /// Same outline on the z = 0 plane; empty when `z` is 0.
    pub shadow: Vec<Pt>,
    /// Vertical line from the body down (or up) to the z = 0 plane.
    pub stem: Option<(Pt, Pt)>,
    /// Facing mark of a Listener; empty for sources.
    pub mark: Vec<Pt>,
    /// Screen rect `(min, max)` of a Listener's mode badge.
    pub badge: Option<(Pt, Pt)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit3d {
    /// Mode badge of Listener `k`.
    Badge(usize),
    Body(Target),
}

impl Hit3d {
    pub fn target(self) -> Target {
        match self {
            Hit3d::Badge(k) => Target::Listener(k),
            Hit3d::Body(t) => t,
        }
    }
}

fn at_height(points: &[(f32, f32)], z: f32) -> Vec<V3> {
    points.iter().map(|&(x, y)| [x, y, z]).collect()
}

fn ellipse_outline(shape: &Shape) -> Vec<(f32, f32)> {
    let (s, c) = shape.yaw_deg.to_radians().sin_cos();
    let (uw, ud) = ((c, -s), (s, c));
    let (rx, ry) = (shape.w * 0.5, shape.d * 0.5);
    (0..ELLIPSE_SEGMENTS)
        .map(|i| {
            let t = TAU * i as f32 / ELLIPSE_SEGMENTS as f32;
            let (a, b) = (rx * t.cos(), ry * t.sin());
            (shape.x + uw.0 * a + ud.0 * b, shape.y + uw.1 * a + ud.1 * b)
        })
        .collect()
}

fn hexagon_outline(m: &ListenerGeom) -> Vec<(f32, f32)> {
    (0..6)
        .map(|i| {
            let t = TAU * i as f32 / 6.0;
            (
                m.x + LISTENER_HEX_RADIUS * t.cos(),
                m.y + LISTENER_HEX_RADIUS * t.sin(),
            )
        })
        .collect()
}

/// Distance from the hexagon centre to its outline in the direction `angle` (radians from +x).
fn hexagon_radius_towards(angle: f32) -> f32 {
    let apothem = LISTENER_HEX_RADIUS * 30f32.to_radians().cos();
    // Vertices sit at multiples of 60 degrees, so edge normals sit halfway between them.
    let rel = angle.to_degrees().rem_euclid(60.0) - 30.0;
    apothem / rel.to_radians().cos()
}

/// Triangle in the Listener's plane: base on the hexagon outline along the facing direction, tip
/// pointing outwards.
fn mark_outline(m: &ListenerGeom) -> Vec<(f32, f32)> {
    let (s, c) = m.yaw_deg.to_radians().sin_cos();
    let f = (s, c);
    let side = (-f.1, f.0);
    let reach = hexagon_radius_towards(f.1.atan2(f.0));
    let base = (m.x + f.0 * reach, m.y + f.1 * reach);
    vec![
        (
            base.0 - side.0 * MARK_HALF_BASE,
            base.1 - side.1 * MARK_HALF_BASE,
        ),
        (
            base.0 + side.0 * MARK_HALF_BASE,
            base.1 + side.1 * MARK_HALF_BASE,
        ),
        (base.0 + f.0 * MARK_LENGTH, base.1 + f.1 * MARK_LENGTH),
    ]
}

fn build_item(
    proj: &Projection,
    target: Target,
    centre: V3,
    outline: &[(f32, f32)],
    mark: Option<&[(f32, f32)]>,
) -> Option<Item> {
    let (screen, depth) = proj.project(centre)?;
    let z = centre[2];
    let body = proj.clip_polygon(&at_height(outline, z));
    let (shadow, stem) = if z != 0.0 {
        (
            proj.clip_polygon(&at_height(outline, 0.0)),
            proj.clip_segment(centre, [centre[0], centre[1], 0.0]),
        )
    } else {
        (Vec::new(), None)
    };
    let badge = mark.map(|_| {
        let bottom = body.iter().map(|p| p.1).fold(screen.1, f32::max);
        let top = bottom + BADGE_GAP;
        (
            (screen.0 - BADGE_SIZE.0 * 0.5, top),
            (screen.0 + BADGE_SIZE.0 * 0.5, top + BADGE_SIZE.1),
        )
    });
    Some(Item {
        target,
        depth,
        centre: screen,
        z,
        body,
        shadow,
        stem,
        mark: mark.map_or_else(Vec::new, |m| proj.clip_polygon(&at_height(m, z))),
        badge,
    })
}

/// Every enabled object that is in front of the camera, sorted far to near by centre depth.
/// Ties keep sources before Listeners and lower indices before higher ones, so the later item is the
/// nearer one, as in the top view. `source_z` and `listener_z` hold the heights, indexed like the
/// shape slices.
pub fn scene_items(
    proj: &Projection,
    shapes: &[Option<Shape>],
    listeners: &[Option<ListenerGeom>],
    source_z: &[f32],
    listener_z: &[f32],
) -> Vec<Item> {
    let sources = shapes.iter().enumerate().filter_map(|(i, s)| {
        let s = (*s)?;
        build_item(
            proj,
            Target::Source(i),
            [s.x, s.y, source_z[i]],
            &ellipse_outline(&s),
            None,
        )
    });
    let listeners = listeners.iter().enumerate().filter_map(|(k, m)| {
        let m = (*m)?;
        build_item(
            proj,
            Target::Listener(k),
            [m.x, m.y, listener_z[k]],
            &hexagon_outline(&m),
            Some(&mark_outline(&m)),
        )
    });
    let mut items: Vec<Item> = sources.chain(listeners).collect();
    items.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    items
}

/// Winding-agnostic point-in-convex-polygon test.
fn contains(polygon: &[Pt], p: Pt) -> bool {
    if polygon.len() < 3 {
        return false;
    }
    let (mut pos, mut neg) = (false, false);
    for (i, a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        let cross = (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        pos |= cross > 0.0;
        neg |= cross < 0.0;
    }
    !(pos && neg)
}

fn in_rect(p: Pt, rect: (Pt, Pt)) -> bool {
    p.0 >= rect.0 .0 && p.0 <= rect.1 .0 && p.1 >= rect.0 .1 && p.1 <= rect.1 .1
}

/// Walks `items` (sorted far to near) from the nearest one: an item's badge first, then its
/// body or the pick radius around its centre.
pub fn hit_test(items: &[Item], p: Pt) -> Option<Hit3d> {
    items.iter().rev().find_map(|item| {
        if let (Some(rect), Target::Listener(k)) = (item.badge, item.target) {
            if in_rect(p, rect) {
                return Some(Hit3d::Badge(k));
            }
        }
        let near_centre = (p.0 - item.centre.0).hypot(p.1 - item.centre.1) <= MIN_PICK_PX;
        (near_centre || contains(&item.body, p)).then_some(Hit3d::Body(item.target))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;

    const RECT: (f32, f32, f32, f32) = (0.0, 0.0, 900.0, 550.0);

    fn camera(az: f32, el: f32, distance: f32) -> Camera {
        Camera {
            azimuth_deg: az,
            elevation_deg: el,
            distance,
        }
    }

    fn source(x: f32, y: f32, size: f32) -> Option<Shape> {
        Some(Shape {
            x,
            y,
            w: size,
            d: size,
            yaw_deg: 0.0,
        })
    }

    fn listener(x: f32, y: f32) -> Option<ListenerGeom> {
        Some(ListenerGeom { x, y, yaw_deg: 0.0 })
    }

    #[test]
    fn nearer_object_wins_where_two_overlap() {
        // Looking along +y, both sources project to the same pixels.
        let proj = Projection::new(camera(0.0, 0.0, 30.0), RECT);
        let shapes = [source(0.0, 5.0, 3.0), source(0.0, -5.0, 3.0)];
        let items = scene_items(&proj, &shapes, &[], &[0.0, 0.0], &[]);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].target, Target::Source(0));
        assert_eq!(
            hit_test(&items, items[0].centre),
            Some(Hit3d::Body(Target::Source(1)))
        );
    }

    #[test]
    fn badge_wins_over_its_own_body_and_near_bodies_win_over_far_badges() {
        let proj = Projection::new(camera(0.0, 30.0, 80.0), RECT);
        let listeners = [listener(0.0, 0.0)];
        let items = scene_items(&proj, &[], &listeners, &[], &[0.0]);
        let badge = items[0].badge.unwrap();
        let inside = ((badge.0 .0 + badge.1 .0) * 0.5, badge.0 .1 + 0.5);
        // The badge top lies inside the pick radius of the centre; the badge still wins.
        assert!((inside.1 - items[0].centre.1) < MIN_PICK_PX);
        assert_eq!(hit_test(&items, inside), Some(Hit3d::Badge(0)));
        assert_eq!(
            hit_test(&items, items[0].centre),
            Some(Hit3d::Body(Target::Listener(0)))
        );

        let proj = Projection::new(camera(0.0, 30.0, 40.0), RECT);
        let items = scene_items(&proj, &[], &listeners, &[], &[0.0]);
        let badge = items[0].badge.unwrap();
        let badge_centre = (
            (badge.0 .0 + badge.1 .0) * 0.5,
            (badge.0 .1 + badge.1 .1) * 0.5,
        );
        assert_eq!(hit_test(&items, badge_centre), Some(Hit3d::Badge(0)));

        // A source nearer to the camera that covers the badge hides it.
        let (x, y) = proj.ray_plane_z(badge_centre, 0.0).unwrap();
        let shapes = [source(x, y, 3.0)];
        let items = scene_items(&proj, &shapes, &listeners, &[0.0], &[0.0]);
        assert_eq!(
            hit_test(&items, badge_centre),
            Some(Hit3d::Body(Target::Source(0)))
        );
    }

    #[test]
    fn tiny_far_objects_are_pickable_within_the_minimum_radius() {
        let proj = Projection::new(camera(0.0, 30.0, 80.0), RECT);
        let shapes = [source(0.0, 0.0, 0.5)];
        let items = scene_items(&proj, &shapes, &[], &[0.0], &[]);
        let c = items[0].centre;
        assert!(contains(&items[0].body, c));
        let off = (c.0 + 7.0, c.1);
        assert!(!contains(&items[0].body, off));
        assert_eq!(hit_test(&items, off), Some(Hit3d::Body(Target::Source(0))));
        assert_eq!(hit_test(&items, (c.0 + 9.0, c.1)), None);
    }

    #[test]
    fn objects_behind_the_camera_are_dropped() {
        let proj = Projection::new(camera(0.0, 0.0, 10.0), RECT);
        let shapes = [source(0.0, -20.0, 3.0), source(0.0, 0.0, 3.0)];
        let items = scene_items(&proj, &shapes, &[listener(0.0, -30.0)], &[0.0, 0.0], &[0.0]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].target, Target::Source(1));
    }

    #[test]
    fn equal_depth_puts_listeners_and_higher_indices_in_front() {
        let proj = Projection::new(camera(0.0, 30.0, 40.0), RECT);
        let shapes = [source(-2.0, 0.0, 1.0), source(2.0, 0.0, 1.0)];
        let listeners = [listener(-2.0, 0.0), listener(2.0, 0.0)];
        let items = scene_items(&proj, &shapes, &listeners, &[0.0; 2], &[0.0; 2]);
        let order: Vec<Target> = items.iter().map(|i| i.target).collect();
        let pos = |t| order.iter().position(|&o| o == t).unwrap();
        assert!(pos(Target::Listener(0)) > pos(Target::Source(0)));
        assert!(pos(Target::Listener(1)) > pos(Target::Source(1)));
    }

    #[test]
    fn elevated_objects_get_a_stem_and_a_shadow() {
        let proj = Projection::new(camera(0.0, 30.0, 40.0), RECT);
        let shapes = [source(0.0, 0.0, 1.5), source(3.0, 0.0, 1.5)];
        let items = scene_items(&proj, &shapes, &[], &[2.0, 0.0], &[]);
        let lifted = items
            .iter()
            .find(|i| i.target == Target::Source(0))
            .unwrap();
        assert!(lifted.stem.is_some() && !lifted.shadow.is_empty());
        let grounded = items
            .iter()
            .find(|i| i.target == Target::Source(1))
            .unwrap();
        assert!(grounded.stem.is_none() && grounded.shadow.is_empty());
    }

    #[test]
    fn facing_mark_points_along_the_yaw() {
        let proj = Projection::new(camera(0.0, 89.0, 40.0), RECT);
        let listeners = [Some(ListenerGeom {
            x: 0.0,
            y: 0.0,
            yaw_deg: 0.0,
        })];
        let items = scene_items(&proj, &[], &listeners, &[], &[0.0]);
        let tip = items[0].mark[2];
        // Facing +y is up the screen in a nearly top-down view.
        assert!(tip.1 < items[0].centre.1);
        assert!((tip.0 - items[0].centre.0).abs() < 2.0);
    }

    #[test]
    fn hexagon_reach_is_the_circumradius_at_vertices_and_the_apothem_at_edges() {
        let apothem = LISTENER_HEX_RADIUS * 30f32.to_radians().cos();
        for deg in [0.0f32, 60.0, -120.0] {
            assert!((hexagon_radius_towards(deg.to_radians()) - LISTENER_HEX_RADIUS).abs() < 1e-5);
        }
        for deg in [30.0f32, 90.0, -150.0] {
            assert!((hexagon_radius_towards(deg.to_radians()) - apothem).abs() < 1e-5);
        }
    }
}
