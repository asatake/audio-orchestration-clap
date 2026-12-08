//! The solid horn of a source: a flared tube built from elliptical cross sections, and the
//! painter's-algorithm rendering of it through either view. No GUI dependency. Both views draw
//! the same mesh so that the shading of a horn agrees between them.

use crate::camera::{Projection, V3};
use crate::stage_geom::{Pt, Shape, Transform, HORN_CONE_SHARE, HORN_THROAT_RATIO};
use std::f32::consts::TAU;

/// Segments around each cross section. With 16, the points at angles 0 and pi are exactly the
/// mouth ends R and L, which are the audio endpoints.
pub const N_AROUND: usize = 16;
/// Largest full height of the mouth (m); a wide mouth stays low.
const MOUTH_HEIGHT_MAX: f32 = 1.0;
/// Fixed world light, normalised on use. It comes from the upper front-left so that the tops
/// of the horns are brighter than their sides.
const LIGHT: V3 = [-0.35, -0.45, 0.82];
const SHADE_AMBIENT: f32 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceKind {
    /// Flaring cone.
    Outer,
    /// Straight throat tube, painted darker.
    Throat,
    /// Closed back end of the throat.
    Cap,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    /// Convex polygon in world coordinates.
    pub points: Vec<V3>,
    /// Unit normal pointing away from the horn's axis (the cap's points away from the mouth).
    pub normal: V3,
    pub kind: FaceKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HornMesh {
    pub faces: Vec<Face>,
    /// The open end: the cross section at the mouth, starting at R and passing L at half way.
    pub mouth_ring: Vec<V3>,
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalized(v: V3) -> V3 {
    let len = dot(v, v).sqrt().max(f32::EPSILON);
    v.map(|c| c / len)
}

fn centroid(points: &[V3]) -> V3 {
    let n = points.len() as f32;
    let mut sum = [0.0; 3];
    for p in points {
        for (s, c) in sum.iter_mut().zip(p) {
            *s += c;
        }
    }
    sum.map(|s| s / n)
}

/// Builds the horn of `shape` with its axis at height `z`.
pub fn horn_mesh(shape: &Shape, z: f32) -> HornMesh {
    let (s, c) = shape.yaw_deg.to_radians().sin_cos();
    let uw = [c, -s, 0.0];
    let ud = [s, c, 0.0];
    let centre = [shape.x, shape.y, z];

    let half = shape.w * 0.5;
    let t = HORN_THROAT_RATIO * shape.w.min(2.0 * shape.d);
    let cone = HORN_CONE_SHARE * shape.d;
    let mouth_height = (shape.w * 0.5).min(MOUTH_HEIGHT_MAX);
    let throat_v = t.min(mouth_height * 0.5);
    // (axis distance, horizontal half-width, vertical half-height) of every cross section. The
    // squared falloff opens the cone up like a bell in both directions.
    let flare = |s: f32| {
        let k = (1.0 - s) * (1.0 - s);
        (
            cone * s,
            t + (half - t) * k,
            throat_v + (mouth_height * 0.5 - throat_v) * k,
        )
    };
    let mut sections: Vec<(f32, f32, f32)> =
        [0.0, 0.25, 0.5, 0.75, 1.0].into_iter().map(flare).collect();
    sections.push((shape.d, t, throat_v));

    let rings: Vec<Vec<V3>> = sections
        .iter()
        .map(|&(b, hw, hv)| {
            (0..N_AROUND)
                .map(|k| {
                    let phi = TAU * k as f32 / N_AROUND as f32;
                    let (sin, cos) = phi.sin_cos();
                    [
                        centre[0] + ud[0] * b + uw[0] * hw * cos,
                        centre[1] + ud[1] * b + uw[1] * hw * cos,
                        z + hv * sin,
                    ]
                })
                .collect()
        })
        .collect();

    let mut faces = Vec::with_capacity((rings.len() - 1) * N_AROUND + 1);
    for (row, pair) in rings.windows(2).enumerate() {
        let kind = if row + 2 == rings.len() {
            FaceKind::Throat
        } else {
            FaceKind::Outer
        };
        for k in 0..N_AROUND {
            let next = (k + 1) % N_AROUND;
            let points = vec![pair[0][k], pair[0][next], pair[1][next], pair[1][k]];
            let mid = centroid(&points);
            let along = dot(sub(mid, centre), ud);
            let on_axis = [
                centre[0] + ud[0] * along,
                centre[1] + ud[1] * along,
                centre[2],
            ];
            let mut normal =
                normalized(cross(sub(points[2], points[0]), sub(points[3], points[1])));
            if dot(normal, sub(mid, on_axis)) < 0.0 {
                normal = normal.map(|c| -c);
            }
            faces.push(Face {
                points,
                normal,
                kind,
            });
        }
    }
    faces.push(Face {
        points: rings[rings.len() - 1].clone(),
        normal: ud,
        kind: FaceKind::Cap,
    });
    HornMesh {
        faces,
        mouth_ring: rings[0].clone(),
    }
}

/// How a view turns world points into pixels and decides what faces it.
pub trait View {
    /// Projected polygon; points behind the viewer are clipped away.
    fn clip_project(&self, points: &[V3]) -> Vec<Pt>;
    /// Distance from the viewer; larger is farther.
    fn depth(&self, p: V3) -> f32;
    /// Whether a face with this normal at `at` turns its outer side towards the viewer.
    fn faces_viewer(&self, at: V3, normal: V3) -> bool;
}

/// The 3D view's perspective camera.
pub struct Perspective<'a>(pub &'a Projection);

impl View for Perspective<'_> {
    fn clip_project(&self, points: &[V3]) -> Vec<Pt> {
        self.0.clip_polygon(points)
    }

    fn depth(&self, p: V3) -> f32 {
        self.0.to_camera(p)[2]
    }

    fn faces_viewer(&self, at: V3, normal: V3) -> bool {
        dot(normal, sub(self.0.eye(), at)) > 0.0
    }
}

/// The top view: orthographic, looking straight down.
pub struct Top(pub Transform);

impl View for Top {
    fn clip_project(&self, points: &[V3]) -> Vec<Pt> {
        points
            .iter()
            .map(|p| self.0.to_screen((p[0], p[1])))
            .collect()
    }

    fn depth(&self, p: V3) -> f32 {
        -p[2]
    }

    fn faces_viewer(&self, _at: V3, normal: V3) -> bool {
        normal[2] > 0.0
    }
}

/// A face ready to paint.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintFace {
    pub points: Vec<Pt>,
    /// Brightness factor for the face's base colour; inner faces use their own fixed colours
    /// and carry 1.
    pub shade: f32,
    /// The outer side faces away from the viewer, so this is the inner surface seen through the
    /// mouth (or a face that the nearer ones cover).
    pub inside: bool,
    pub kind: FaceKind,
    pub depth: f32,
    /// Index into `HornMesh::faces`.
    pub index: usize,
}

/// Faces sorted far to near by the depth of their centroids. Every face is kept, including
/// those turned away; nearer ones paint over them, which is what shows the inside of the
/// open mouth.
pub fn render(mesh: &HornMesh, view: &impl View) -> Vec<PaintFace> {
    let light = normalized(LIGHT);
    let mut out: Vec<PaintFace> = mesh
        .faces
        .iter()
        .enumerate()
        .filter_map(|(index, face)| {
            let points = view.clip_project(&face.points);
            if points.len() < 3 {
                return None;
            }
            let mid = centroid(&face.points);
            let inside = !view.faces_viewer(mid, face.normal);
            let shade = if inside {
                1.0
            } else {
                SHADE_AMBIENT + (1.0 - SHADE_AMBIENT) * dot(face.normal, light).max(0.0)
            };
            Some(PaintFace {
                points,
                shade,
                inside,
                kind: face.kind,
                depth: view.depth(mid),
                index,
            })
        })
        .collect();
    out.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    out
}

/// Convex hull of the points (monotone chain), counter-clockwise on a y-up plane.
pub fn silhouette(points: &[Pt]) -> Vec<Pt> {
    let mut pts: Vec<Pt> = points.to_vec();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let half_hull = |order: &mut dyn Iterator<Item = Pt>| {
        let mut hull: Vec<Pt> = Vec::new();
        for p in order {
            while hull.len() >= 2 && turn(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
        hull
    };
    let mut hull = half_hull(&mut pts.iter().copied());
    hull.extend(half_hull(&mut pts.iter().rev().copied()));
    hull
}

/// Cross product of `oa` and `ob`; positive when `o`, `a`, `b` turn counter-clockwise.
fn turn(o: Pt, a: Pt, b: Pt) -> f32 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;

    const RECT: (f32, f32, f32, f32) = (0.0, 0.0, 900.0, 550.0);

    fn shape(w: f32, d: f32, yaw_deg: f32) -> Shape {
        Shape {
            x: 1.0,
            y: 2.0,
            w,
            d,
            yaw_deg,
        }
    }

    fn close(a: V3, b: V3) -> bool {
        a.iter().zip(b).all(|(p, q)| (p - q).abs() < 1e-4)
    }

    fn mouth_extent(mesh: &HornMesh) -> (f32, f32) {
        let zs = mesh.mouth_ring.iter().map(|p| p[2]);
        (
            zs.clone().fold(f32::MAX, f32::min),
            zs.fold(f32::MIN, f32::max),
        )
    }

    #[test]
    fn mouth_ring_passes_through_the_mouth_ends() {
        for yaw in [0.0f32, 90.0] {
            let s = shape(6.0, 4.0, yaw);
            let mesh = horn_mesh(&s, 0.5);
            assert_eq!(mesh.mouth_ring.len(), N_AROUND);
            let (sin, cos) = yaw.to_radians().sin_cos();
            let right = [s.x + 3.0 * cos, s.y - 3.0 * sin, 0.5];
            let left = [s.x - 3.0 * cos, s.y + 3.0 * sin, 0.5];
            assert!(close(mesh.mouth_ring[0], right));
            assert!(close(mesh.mouth_ring[N_AROUND / 2], left));
        }
    }

    #[test]
    fn mouth_is_half_as_tall_as_wide_up_to_one_metre() {
        let height = |w: f32| {
            let (lo, hi) = mouth_extent(&horn_mesh(&shape(w, 3.0, 0.0), 0.0));
            hi - lo
        };
        assert!((height(1.5) - 0.75).abs() < 1e-4);
        assert!((height(6.0) - 1.0).abs() < 1e-4);
        assert!((height(12.0) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn vertical_extent_never_exceeds_half_a_metre_from_the_axis() {
        for w in [0.5, 1.0, 3.0, 8.0, 12.0] {
            for d in [0.5, 1.0, 4.0, 12.0] {
                let mesh = horn_mesh(&shape(w, d, 30.0), 0.0);
                for face in &mesh.faces {
                    assert!(face.points.iter().all(|p| p[2].abs() <= 0.5 + 1e-4));
                }
            }
        }
    }

    #[test]
    fn the_horn_has_a_throat_end_cap_and_stays_within_the_depth() {
        let s = shape(4.0, 3.0, 0.0);
        let mesh = horn_mesh(&s, 0.0);
        assert_eq!(mesh.faces.len(), 5 * N_AROUND + 1);
        let cap = mesh.faces.last().unwrap();
        assert_eq!(cap.kind, FaceKind::Cap);
        assert!(cap.points.iter().all(|p| (p[1] - (s.y + 3.0)).abs() < 1e-4));
        assert_eq!(cap.normal, [0.0, 1.0, 0.0]);
        let throat = mesh
            .faces
            .iter()
            .filter(|f| f.kind == FaceKind::Throat)
            .count();
        assert_eq!(throat, N_AROUND);
    }

    #[test]
    fn outward_normals_point_away_from_the_axis() {
        for yaw in [0.0, 37.0, 90.0] {
            let s = shape(5.0, 3.0, yaw);
            let mesh = horn_mesh(&s, 1.0);
            let (sin, cos) = f32::to_radians(yaw).sin_cos();
            let ud = [sin, cos, 0.0];
            for face in mesh.faces.iter().filter(|f| f.kind != FaceKind::Cap) {
                let mid = centroid(&face.points);
                let from_centre = sub(mid, [s.x, s.y, 1.0]);
                let along = dot(from_centre, ud);
                let away = sub(from_centre, ud.map(|c| c * along));
                assert!(dot(face.normal, away) > 0.0);
                assert!((dot(face.normal, face.normal) - 1.0).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn top_view_shows_exactly_the_upward_faces_far_to_near() {
        let tf = Transform::fit(RECT);
        let mesh = horn_mesh(&shape(6.0, 4.0, 20.0), 0.0);
        let painted = render(&mesh, &Top(tf));
        assert_eq!(painted.len(), mesh.faces.len());
        for face in &painted {
            assert_eq!(face.inside, mesh.faces[face.index].normal[2] <= 0.0);
        }
        // The lower half is farther from a viewer above, so it is painted first.
        assert!(painted.windows(2).all(|w| w[0].depth >= w[1].depth));
        let first_visible = painted.iter().position(|f| !f.inside).unwrap();
        assert!(painted[..first_visible].iter().all(|f| f.inside));
    }

    #[test]
    fn shade_follows_the_light_and_inner_faces_are_flat() {
        let tf = Transform::fit(RECT);
        let mesh = horn_mesh(&shape(6.0, 4.0, 0.0), 0.0);
        let painted = render(&mesh, &Top(tf));
        let light = normalized(LIGHT);
        for face in painted.iter().filter(|f| !f.inside) {
            let n = mesh.faces[face.index].normal;
            let expected = 0.45 + 0.55 * dot(n, light).max(0.0);
            assert!((face.shade - expected).abs() < 1e-5);
            assert!(face.shade >= 0.45 && face.shade <= 1.0);
        }
        assert!(painted.iter().filter(|f| f.inside).all(|f| f.shade == 1.0));
        // Mirror faces of the same row differ only in how much they turn towards the light,
        // which comes from -x.
        let row = 2 * N_AROUND;
        let shade_of = |k: usize| painted.iter().find(|f| f.index == row + k).unwrap().shade;
        assert!(shade_of(6) > shade_of(1));
    }

    fn eye_view(azimuth_deg: f32) -> Projection {
        Projection::new(
            Camera {
                azimuth_deg,
                elevation_deg: 0.0,
                distance: 20.0,
            },
            RECT,
        )
    }

    #[test]
    fn looking_into_the_mouth_shows_the_inside_and_from_behind_it_stays_hidden() {
        let s = Shape {
            x: 0.0,
            y: 0.0,
            w: 4.0,
            d: 3.0,
            yaw_deg: 0.0,
        };
        let mesh = horn_mesh(&s, 0.0);
        // The mouth faces -y, where the default camera (azimuth 0) stands.
        let front = eye_view(0.0);
        let painted = render(&mesh, &Perspective(&front));
        assert!(painted.iter().any(|f| f.inside));
        // The cap is the inner end wall seen through the mouth.
        assert!(painted.iter().any(|f| f.inside && f.kind == FaceKind::Cap));

        let back = eye_view(180.0);
        let painted = render(&mesh, &Perspective(&back));
        let cap = painted.iter().find(|f| f.kind == FaceKind::Cap).unwrap();
        assert!(!cap.inside);
        // The nearest face is an outer one, so the mouth cannot be seen from this side.
        assert!(!painted.last().unwrap().inside);
        assert!(painted.windows(2).all(|w| w[0].depth >= w[1].depth));
    }

    #[test]
    fn silhouette_is_convex_and_contains_every_vertex() {
        let tf = Transform::fit(RECT);
        let mesh = horn_mesh(&shape(6.0, 4.0, 35.0), 0.0);
        let proj = eye_view(20.0);
        for painted in [render(&mesh, &Top(tf)), render(&mesh, &Perspective(&proj))] {
            let all: Vec<Pt> = painted.iter().flat_map(|f| f.points.clone()).collect();
            let hull = silhouette(&all);
            assert!(hull.len() >= 3);
            let cross_at = |i: usize, p: Pt| {
                let a = hull[i];
                let b = hull[(i + 1) % hull.len()];
                (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
            };
            // Counter-clockwise on a y-up plane means every turn has the same sign.
            for i in 0..hull.len() {
                let next = hull[(i + 2) % hull.len()];
                assert!(cross_at(i, next) > 0.0);
            }
            for &p in &all {
                assert!((0..hull.len()).all(|i| cross_at(i, p) >= -1e-2));
            }
        }
    }

    #[test]
    fn silhouette_of_degenerate_input_is_returned_as_is() {
        assert_eq!(silhouette(&[(1.0, 1.0)]), vec![(1.0, 1.0)]);
        assert_eq!(silhouette(&[(1.0, 1.0), (1.0, 1.0)]), vec![(1.0, 1.0)]);
        assert!(silhouette(&[]).is_empty());
    }
}
