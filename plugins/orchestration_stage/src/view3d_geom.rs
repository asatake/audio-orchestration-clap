//! Scene geometry of the 3D view without any GUI dependency: projected outlines, paint order
//! and hit testing. Sources are horns and Listeners are rings, both lying flat at their own height.

use crate::camera::{Projection, V3};
use crate::horn_mesh::{self, PaintFace, Perspective, LISTENER_DIMS_3D};
use crate::stage_geom::{self as geom, ListenerGeom, Pt, Shape, Target, LISTENER_NAME_HEIGHT};
use std::f32::consts::TAU;

/// Pixel radius around an object's centre that always counts as the body, so far-away objects
/// stay grabbable.
pub const MIN_PICK_PX: f32 = 8.0;
const RING_SEGMENTS: usize = 32;
/// Pixels from a mouth end to its L / R letter.
const LETTER_OUTSET_PX: f32 = 9.0;
/// Pixels from the top of a horn's silhouette to the centre of its number badge.
const NUMBER_RISE_PX: f32 = 17.0;

/// One paintable and pickable object, projected for the current frame.
#[derive(Clone, Debug)]
pub struct Item {
    pub target: Target,
    pub depth: f32,
    pub centre: Pt,
    pub z: f32,
    /// Convex hull of the projected solid (horn, or ring with its facing mark). It is what
    /// selection outlines and hit testing use.
    pub body: Vec<Pt>,
    /// Same outline on the z = 0 plane; empty when `z` is 0.
    pub shadow: Vec<Pt>,
    /// Vertical line from the body down (or up) to the z = 0 plane.
    pub stem: Option<(Pt, Pt)>,
    /// Shaded faces of the solid, far to near.
    pub faces: Vec<PaintFace>,
    /// Closed rim of the horn's mouth; empty for Listeners.
    pub mouth: Vec<Pt>,
    /// Centre of a horn's number badge, above the top of its silhouette.
    pub number_at: Option<Pt>,
    /// Positions of the L and R letters, outside the mouth ends.
    pub letters_at: Option<(Pt, Pt)>,
    /// Projected disc inside a Listener's ring, painted in the canvas colour; empty for sources.
    pub hole: Vec<Pt>,
    /// Top centre of a Listener's name.
    pub name_top: Option<Pt>,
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

fn unit(v: Pt) -> Option<Pt> {
    let len = v.0.hypot(v.1);
    (len > 1e-3).then(|| (v.0 / len, v.1 / len))
}

/// Circle of `radius` around the Listener, as the ground shape of its shadow and the hole.
fn ring_outline(m: &ListenerGeom, radius: f32) -> Vec<(f32, f32)> {
    (0..RING_SEGMENTS)
        .map(|i| {
            let t = TAU * i as f32 / RING_SEGMENTS as f32;
            (m.x + radius * t.cos(), m.y + radius * t.sin())
        })
        .collect()
}

/// Projects `outline` at height `z`, and again at z = 0 with the stem when `z` is not 0.
fn body_shadow_stem(
    proj: &Projection,
    centre: V3,
    outline: &[(f32, f32)],
) -> (Vec<Pt>, Vec<Pt>, Option<(Pt, Pt)>) {
    let z = centre[2];
    let body = proj.clip_polygon(&at_height(outline, z));
    if z != 0.0 {
        (
            body,
            proj.clip_polygon(&at_height(outline, 0.0)),
            proj.clip_segment(centre, [centre[0], centre[1], 0.0]),
        )
    } else {
        (body, Vec::new(), None)
    }
}

fn source_item(proj: &Projection, i: usize, s: &Shape, z: f32) -> Option<Item> {
    let centre = [s.x, s.y, z];
    let (screen, depth) = proj.project(centre)?;
    let horn = geom::horn(s);
    // The ground hull gives the shadow its shape; the body is the hull of the solid itself.
    let (_, shadow, stem) = body_shadow_stem(proj, centre, &horn.hull);
    let mesh = horn_mesh::horn_mesh(s, z);
    let faces = horn_mesh::render(&mesh, &Perspective(proj));
    let all: Vec<Pt> = faces
        .iter()
        .flat_map(|f| f.points.iter().copied())
        .collect();
    let end = |p: Pt| proj.project([p.0, p.1, z]).map(|(q, _)| q);
    let (left, right) = (geom::mouth_end(s, -1.0), geom::mouth_end(s, 1.0));
    let letters_at = end(left).zip(end(right)).map(|(l, r)| {
        let dir = unit((r.0 - l.0, r.1 - l.1)).unwrap_or((1.0, 0.0));
        (
            (
                l.0 - dir.0 * LETTER_OUTSET_PX,
                l.1 - dir.1 * LETTER_OUTSET_PX,
            ),
            (
                r.0 + dir.0 * LETTER_OUTSET_PX,
                r.1 + dir.1 * LETTER_OUTSET_PX,
            ),
        )
    });
    let body = horn_mesh::silhouette(&all);
    let top = body.iter().map(|p| p.1).fold(f32::MAX, f32::min);
    Some(Item {
        target: Target::Source(i),
        depth,
        centre: screen,
        z,
        body,
        shadow,
        stem,
        faces,
        mouth: proj.clip_polygon(&mesh.mouth_ring),
        number_at: (!all.is_empty()).then_some((screen.0, top - NUMBER_RISE_PX)),
        letters_at,
        hole: Vec::new(),
        name_top: None,
        badge: None,
    })
}

fn listener_item(proj: &Projection, k: usize, m: &ListenerGeom, z: f32) -> Option<Item> {
    let centre = [m.x, m.y, z];
    let (screen, depth) = proj.project(centre)?;
    let dims = LISTENER_DIMS_3D;
    let (_, shadow, stem) = body_shadow_stem(proj, centre, &ring_outline(m, dims.ring));
    let mesh = horn_mesh::listener_mesh((m.x, m.y), z, m.yaw_deg, &dims);
    let faces = horn_mesh::render(&mesh, &Perspective(proj));
    let all: Vec<Pt> = faces
        .iter()
        .flat_map(|f| f.points.iter().copied())
        .collect();
    let body = horn_mesh::silhouette(&all);
    let lowest = body.iter().map(|p| p.1).fold(screen.1, f32::max);
    let labels = geom::listener_labels(screen.0, lowest, LISTENER_NAME_HEIGHT);
    let hole = ring_outline(m, dims.ring - dims.tube);
    Some(Item {
        target: Target::Listener(k),
        depth,
        centre: screen,
        z,
        body,
        shadow,
        stem,
        faces,
        mouth: Vec::new(),
        number_at: None,
        letters_at: None,
        hole: proj.clip_polygon(&at_height(&hole, z)),
        name_top: Some(labels.name_top),
        badge: Some(labels.badge),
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
    let sources = shapes
        .iter()
        .enumerate()
        .filter_map(|(i, s)| source_item(proj, i, &(*s)?, source_z[i]));
    let listeners = listeners
        .iter()
        .enumerate()
        .filter_map(|(k, m)| listener_item(proj, k, &(*m)?, listener_z[k]));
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

/// What the 3D view needs from a projected object to pick and drag it.
pub trait Pick {
    fn target(&self) -> Target;
    fn depth(&self) -> f32;
    /// Height of the object, the plane a drag moves it in.
    fn z(&self) -> f32;
    /// The hit this object answers at `p`, from what is drawn.
    fn pick(&self, p: Pt) -> Option<Hit3d>;
}

impl Pick for Item {
    fn target(&self) -> Target {
        self.target
    }

    fn depth(&self) -> f32 {
        self.depth
    }

    fn z(&self) -> f32 {
        self.z
    }

    fn pick(&self, p: Pt) -> Option<Hit3d> {
        if let (Some(rect), Target::Listener(k)) = (self.badge, self.target) {
            if geom::in_rect(p, rect) {
                return Some(Hit3d::Badge(k));
            }
        }
        let near_centre = (p.0 - self.centre.0).hypot(p.1 - self.centre.1) <= MIN_PICK_PX;
        (near_centre || contains(&self.body, p)).then_some(Hit3d::Body(self.target))
    }
}

/// Walks `items` (sorted far to near) from the nearest one and returns the first that answers.
pub fn hit_test<T: Pick>(items: &[T], p: Pt) -> Option<Hit3d> {
    items.iter().rev().find_map(|item| item.pick(p))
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

    fn centroid(points: &[Pt]) -> Pt {
        let n = points.len() as f32;
        (
            points.iter().map(|p| p.0).sum::<f32>() / n,
            points.iter().map(|p| p.1).sum::<f32>() / n,
        )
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
    fn badge_hangs_below_the_ring_and_is_hit_before_anything_behind_it() {
        let proj = Projection::new(camera(0.0, 30.0, 40.0), RECT);
        let listeners = [listener(0.0, 0.0)];
        let items = scene_items(&proj, &[], &listeners, &[], &[0.0]);
        let item = &items[0];
        let ring_bottom = item.body.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        let (min, max) = item.badge.unwrap();
        assert!((max.0 - min.0 - 34.0).abs() < 1e-3 && (max.1 - min.1 - 20.0).abs() < 1e-3);
        assert!(((min.0 + max.0) * 0.5 - item.centre.0).abs() < 1e-3);
        let name_top = item.name_top.unwrap();
        assert!(name_top.1 >= ring_bottom + 5.0 - 1e-3);
        assert!(min.1 >= name_top.1 + LISTENER_NAME_HEIGHT);
        let badge_centre = ((min.0 + max.0) * 0.5, (min.1 + max.1) * 0.5);
        assert_eq!(hit_test(&items, badge_centre), Some(Hit3d::Badge(0)));
        assert_eq!(
            hit_test(&items, item.centre),
            Some(Hit3d::Body(Target::Listener(0)))
        );

        // A source nearer to the camera that covers the badge hides it.
        let (x, y) = proj.ray_plane_z(badge_centre, 0.0).unwrap();
        let shapes = [Some(Shape {
            x,
            y,
            w: 6.0,
            d: 6.0,
            yaw_deg: 0.0,
        })];
        let items = scene_items(&proj, &shapes, &listeners, &[0.0], &[0.0]);
        assert_eq!(
            hit_test(&items, badge_centre),
            Some(Hit3d::Body(Target::Source(0)))
        );
    }

    #[test]
    fn a_mark_pointing_towards_the_camera_pushes_the_labels_down() {
        let proj = Projection::new(camera(0.0, 60.0, 40.0), RECT);
        let at = |yaw_deg: f32| {
            let m = Some(ListenerGeom {
                x: 0.0,
                y: 0.0,
                yaw_deg,
            });
            scene_items(&proj, &[], &[m], &[], &[0.0]).remove(0)
        };
        // Facing -y points down the screen; facing +y points up and leaves the ring lowest.
        let down = at(180.0);
        let up = at(0.0);
        assert!(down.name_top.unwrap().1 > up.name_top.unwrap().1);
        let lowest = |item: &Item| item.body.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        assert!((down.name_top.unwrap().1 - (lowest(&down) + 5.0)).abs() < 1e-3);
        assert!((up.name_top.unwrap().1 - (lowest(&up) + 5.0)).abs() < 1e-3);
        assert!(down.badge.unwrap().0 .1 > up.badge.unwrap().0 .1);
    }

    #[test]
    fn listener_solid_is_a_ring_with_a_hole_and_a_mark() {
        let proj = Projection::new(camera(0.0, 89.0, 40.0), RECT);
        let items = scene_items(&proj, &[], &[listener(0.0, 0.0)], &[], &[0.0]);
        let item = &items[0];
        let ppm = proj.pixels_per_metre_at_origin();
        let dist = |p: &Pt| (p.0 - item.centre.0).hypot(p.1 - item.centre.1);
        // The hull reaches the prism tip, and the hole is the disc inside the tube.
        let reach = LISTENER_DIMS_3D.tip_distance() * ppm;
        let farthest = item.body.iter().map(dist).fold(0.0, f32::max);
        assert!((farthest - reach).abs() < 0.05 * reach);
        let inner = (LISTENER_DIMS_3D.ring - LISTENER_DIMS_3D.tube) * ppm;
        assert_eq!(item.hole.len(), RING_SEGMENTS);
        assert!(item
            .hole
            .iter()
            .all(|p| (dist(p) - inner).abs() < 0.05 * inner));
        assert!(!item.faces.is_empty() && item.mouth.is_empty());
    }

    #[test]
    fn tiny_far_objects_are_pickable_within_the_minimum_radius() {
        let proj = Projection::new(camera(0.0, 30.0, 80.0), RECT);
        let shapes = [source(0.0, 0.0, 0.5)];
        let items = scene_items(&proj, &shapes, &[], &[0.0], &[]);
        let c = items[0].centre;
        assert!(contains(&items[0].body, centroid(&items[0].body)));
        let off = (c.0 + 7.0, c.1);
        assert!(!contains(&items[0].body, off));
        assert_eq!(hit_test(&items, off), Some(Hit3d::Body(Target::Source(0))));
        assert_eq!(hit_test(&items, (c.0 + 9.0, c.1)), None);
    }

    #[test]
    fn horn_is_hit_through_its_hull_behind_the_mouth_only() {
        let proj = Projection::new(camera(0.0, 89.0, 40.0), RECT);
        let shape = Shape {
            x: 0.0,
            y: 0.0,
            w: 4.0,
            d: 3.0,
            yaw_deg: 0.0,
        };
        let items = scene_items(&proj, &[Some(shape)], &[], &[0.0], &[]);
        let screen = |x: f32, y: f32| proj.project([x, y, 0.0]).unwrap().0;
        // Behind the mouth, in the cone but away from the centre.
        let inside = screen(1.0, 1.0);
        assert!((inside.1 - items[0].centre.1).abs() > MIN_PICK_PX);
        assert_eq!(
            hit_test(&items, inside),
            Some(Hit3d::Body(Target::Source(0)))
        );
        // The hull is narrow at the throat: beside it there is nothing, and neither in front
        // of the mouth.
        assert_eq!(hit_test(&items, screen(1.9, 2.9)), None);
        assert_eq!(hit_test(&items, screen(0.0, -1.5)), None);
        assert!(!items[0].faces.is_empty() && items[0].mouth.len() >= 3);
    }

    #[test]
    fn number_sits_above_the_horn_and_letters_beside_the_mouth() {
        let proj = Projection::new(camera(0.0, 89.0, 40.0), RECT);
        let shape = Shape {
            x: 0.0,
            y: 0.0,
            w: 4.0,
            d: 3.0,
            yaw_deg: 0.0,
        };
        let items = scene_items(&proj, &[Some(shape)], &[], &[0.0], &[]);
        let item = &items[0];
        let top = item.body.iter().map(|p| p.1).fold(f32::MAX, f32::min);
        let number = item.number_at.unwrap();
        assert!((number.0 - item.centre.0).abs() < 1e-2);
        assert!((top - number.1 - NUMBER_RISE_PX).abs() < 1e-2);
        let (l, r) = item.letters_at.unwrap();
        let left = proj.project([-2.0, 0.0, 0.0]).unwrap().0;
        let right = proj.project([2.0, 0.0, 0.0]).unwrap().0;
        assert!((left.0 - l.0 - LETTER_OUTSET_PX).abs() < 1e-2);
        assert!((r.0 - right.0 - LETTER_OUTSET_PX).abs() < 1e-2);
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
        let top = items[0]
            .body
            .iter()
            .copied()
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        // Facing +y is up the screen in a nearly top-down view, and the tip is the highest point.
        assert!(top.1 < items[0].centre.1);
        assert!((top.0 - items[0].centre.0).abs() < 4.0);
        let expected = LISTENER_DIMS_3D.tip_distance() * proj.pixels_per_metre_at_origin();
        assert!(((items[0].centre.1 - top.1) - expected).abs() < 0.05 * expected);
    }
}
