//! The solids of the stage: the horn of a source (a flared tube built from elliptical cross
//! sections) and the Listener (a torus with a prism marking where it faces), plus the
//! painter's-algorithm rendering of them through a `View`. No GUI dependency.

use crate::camera::{Projection, V3};
use crate::stage_geom::{Pt, Shape, HORN_CONE_SHARE, HORN_THROAT_RATIO};
#[cfg(test)]
use crate::stage_geom::{
    Transform, LISTENER_MARK_BASE, LISTENER_MARK_HALF_BASE, LISTENER_MARK_TIP, LISTENER_RING_RADIUS,
};
use std::f32::consts::TAU;

/// Segments around each cross section. With 16, the points at angles 0 and pi are exactly the
/// mouth ends R and L, which are the audio endpoints.
pub const N_AROUND: usize = 16;
/// The mouth is this many times as tall as it is wide, up to `MOUTH_HEIGHT_MAX` metres; the
/// cap keeps a wide mouth from towering over the stage.
const MOUTH_HEIGHT_RATIO: f32 = 0.8;
const MOUTH_HEIGHT_MAX: f32 = 1.5;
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
    /// Tube of a Listener's ring.
    Ring,
    /// Prism marking where a Listener faces.
    Mark,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    /// Convex polygon in world coordinates.
    pub points: Vec<V3>,
    /// Unit outward normal: away from the horn's axis (the cap's points away from the mouth),
    /// the ring's tube centre line or the prism's inside.
    pub normal: V3,
    pub kind: FaceKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SolidMesh {
    pub faces: Vec<Face>,
    /// The open end of a horn: the cross section at the mouth, starting at R and passing L at
    /// half way. Empty for Listeners.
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

/// Quad whose normal comes from its diagonals and is turned to point away from `from`, a
/// point on the inside of the solid near it.
fn outward_quad(points: Vec<V3>, from: V3, kind: FaceKind) -> Face {
    let mid = centroid(&points);
    let mut normal = normalized(cross(sub(points[2], points[0]), sub(points[3], points[1])));
    if dot(normal, sub(mid, from)) < 0.0 {
        normal = normal.map(|c| -c);
    }
    Face {
        points,
        normal,
        kind,
    }
}

/// Builds the horn of `shape` with its axis at height `z`.
pub fn horn_mesh(shape: &Shape, z: f32) -> SolidMesh {
    let (s, c) = shape.yaw_deg.to_radians().sin_cos();
    let uw = [c, -s, 0.0];
    let ud = [s, c, 0.0];
    let centre = [shape.x, shape.y, z];

    let half = shape.w * 0.5;
    let t = HORN_THROAT_RATIO * shape.w.min(2.0 * shape.d);
    let cone = HORN_CONE_SHARE * shape.d;
    let mouth_height = (shape.w * MOUTH_HEIGHT_RATIO).min(MOUTH_HEIGHT_MAX);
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
            let along = dot(sub(centroid(&points), centre), ud);
            let on_axis = [
                centre[0] + ud[0] * along,
                centre[1] + ud[1] * along,
                centre[2],
            ];
            faces.push(outward_quad(points, on_axis, kind));
        }
    }
    faces.push(Face {
        points: rings[rings.len() - 1].clone(),
        normal: ud,
        kind: FaceKind::Cap,
    });
    SolidMesh {
        faces,
        mouth_ring: rings[0].clone(),
    }
}

/// Sizes (m) of a Listener's solids: a torus of major radius `ring` and tube radius `tube`, and
/// a triangular prism whose base lies `gap` outside the torus and whose tip is `len` further.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListenerDims {
    pub ring: f32,
    pub tube: f32,
    pub gap: f32,
    pub half_base: f32,
    pub len: f32,
    pub thickness: f32,
}

/// Sizes in the 3D view, in world metres.
pub const LISTENER_DIMS_3D: ListenerDims = ListenerDims {
    ring: 0.6,
    tube: 0.12,
    gap: 0.04,
    half_base: 0.2,
    len: 0.35,
    thickness: 0.1,
};

/// Tube radius and prism thickness of the orthographic test view's fixed pixel sizes.
#[cfg(test)]
const TOP_TUBE_PX: f32 = 2.5;
#[cfg(test)]
const TOP_THICKNESS_PX: f32 = 2.0;

impl ListenerDims {
    /// Fixed pixel sizes of the orthographic test view converted to world units. The prism's base sits
    /// `LISTENER_MARK_BASE` and its tip `LISTENER_MARK_TIP` pixels outside the ring's centre
    /// line, where the labels and the rotate handle expect them.
    #[cfg(test)]
    pub fn top_view(metres_per_px: f32) -> Self {
        let px = |v: f32| v * metres_per_px;
        Self {
            ring: px(LISTENER_RING_RADIUS),
            tube: px(TOP_TUBE_PX),
            gap: px(LISTENER_MARK_BASE - TOP_TUBE_PX),
            half_base: px(LISTENER_MARK_HALF_BASE),
            len: px(LISTENER_MARK_TIP - LISTENER_MARK_BASE),
            thickness: px(TOP_THICKNESS_PX),
        }
    }

    /// Distance from the Listener's centre to the prism's tip.
    #[cfg(test)]
    pub fn tip_distance(&self) -> f32 {
        self.ring + self.tube + self.gap + self.len
    }
}

const RING_MAJOR_SEGMENTS: usize = 32;
const RING_TUBE_SEGMENTS: usize = 8;

/// A Listener at `centre` and height `z` facing `yaw_deg`: the ring's torus, then the prism.
pub fn listener_mesh(centre: Pt, z: f32, yaw_deg: f32, dims: &ListenerDims) -> SolidMesh {
    let mut faces = Vec::with_capacity(RING_MAJOR_SEGMENTS * RING_TUBE_SEGMENTS + 5);
    let ring_point = |i: usize, j: usize| {
        let theta = TAU * (i % RING_MAJOR_SEGMENTS) as f32 / RING_MAJOR_SEGMENTS as f32;
        let psi = TAU * (j % RING_TUBE_SEGMENTS) as f32 / RING_TUBE_SEGMENTS as f32;
        let (sin_t, cos_t) = theta.sin_cos();
        let (sin_p, cos_p) = psi.sin_cos();
        let radius = dims.ring + dims.tube * cos_p;
        [
            centre.0 + radius * cos_t,
            centre.1 + radius * sin_t,
            z + dims.tube * sin_p,
        ]
    };
    for i in 0..RING_MAJOR_SEGMENTS {
        let theta = TAU * (i as f32 + 0.5) / RING_MAJOR_SEGMENTS as f32;
        let tube_centre = [
            centre.0 + dims.ring * theta.cos(),
            centre.1 + dims.ring * theta.sin(),
            z,
        ];
        for j in 0..RING_TUBE_SEGMENTS {
            let points = vec![
                ring_point(i, j),
                ring_point(i + 1, j),
                ring_point(i + 1, j + 1),
                ring_point(i, j + 1),
            ];
            faces.push(outward_quad(points, tube_centre, FaceKind::Ring));
        }
    }

    let (sin, cos) = yaw_deg.to_radians().sin_cos();
    let (forward, side) = ([sin, cos], [cos, -sin]);
    let base = dims.ring + dims.tube + dims.gap;
    let at = |ahead: f32, across: f32, height: f32| {
        [
            centre.0 + forward[0] * ahead + side[0] * across,
            centre.1 + forward[1] * ahead + side[1] * across,
            height,
        ]
    };
    let triangle = |height: f32| {
        vec![
            at(base, -dims.half_base, height),
            at(base, dims.half_base, height),
            at(base + dims.len, 0.0, height),
        ]
    };
    let (top, bottom) = (
        triangle(z + dims.thickness * 0.5),
        triangle(z - dims.thickness * 0.5),
    );
    let inside = at(base + dims.len / 3.0, 0.0, z);
    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
        let points = vec![bottom[a], bottom[b], top[b], top[a]];
        faces.push(outward_quad(points, inside, FaceKind::Mark));
    }
    faces.push(Face {
        points: top,
        normal: [0.0, 0.0, 1.0],
        kind: FaceKind::Mark,
    });
    faces.push(Face {
        points: bottom,
        normal: [0.0, 0.0, -1.0],
        kind: FaceKind::Mark,
    });
    SolidMesh {
        faces,
        mouth_ring: Vec::new(),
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

/// Orthographic view straight down, used to check that `render` does not depend on the
/// projection.
#[cfg(test)]
pub struct Top(pub Transform);

#[cfg(test)]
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
    /// Index into `SolidMesh::faces`.
    pub index: usize,
}

/// Faces sorted far to near by the depth of their centroids. Every face is kept, including
/// those turned away; nearer ones paint over them, which is what shows the inside of the
/// open mouth.
pub fn render(mesh: &SolidMesh, view: &impl View) -> Vec<PaintFace> {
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

    fn mouth_extent(mesh: &SolidMesh) -> (f32, f32) {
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
    fn mouth_is_four_fifths_as_tall_as_wide_up_to_one_and_a_half_metres() {
        let height = |w: f32| {
            let (lo, hi) = mouth_extent(&horn_mesh(&shape(w, 3.0, 0.0), 0.0));
            hi - lo
        };
        assert!((height(1.5) - 1.2).abs() < 1e-4);
        assert!((height(3.0) - 1.5).abs() < 1e-4);
        assert!((height(12.0) - 1.5).abs() < 1e-4);
    }

    #[test]
    fn vertical_extent_never_exceeds_three_quarters_of_a_metre_from_the_axis() {
        for w in [0.5, 1.0, 3.0, 8.0, 12.0] {
            for d in [0.5, 1.0, 4.0, 12.0] {
                let mesh = horn_mesh(&shape(w, d, 30.0), 0.0);
                for face in &mesh.faces {
                    assert!(face.points.iter().all(|p| p[2].abs() <= 0.75 + 1e-4));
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
    fn torus_stays_within_the_tube_around_the_major_circle() {
        let dims = LISTENER_DIMS_3D;
        let mesh = listener_mesh((1.0, -2.0), 0.5, 40.0, &dims);
        let ring: Vec<&Face> = mesh
            .faces
            .iter()
            .filter(|f| f.kind == FaceKind::Ring)
            .collect();
        assert_eq!(ring.len(), RING_MAJOR_SEGMENTS * RING_TUBE_SEGMENTS);
        for face in &ring {
            for p in &face.points {
                let d = (p[0] - 1.0).hypot(p[1] + 2.0);
                assert!(d >= dims.ring - dims.tube - 1e-4 && d <= dims.ring + dims.tube + 1e-4);
                assert!((p[2] - 0.5).abs() <= dims.tube + 1e-4);
            }
            // Outward means away from the tube's centre line.
            let mid = centroid(&face.points);
            let radial = (mid[0] - 1.0).hypot(mid[1] + 2.0);
            let line = [
                1.0 + (mid[0] - 1.0) / radial * dims.ring,
                -2.0 + (mid[1] + 2.0) / radial * dims.ring,
                0.5,
            ];
            assert!(dot(face.normal, sub(mid, line)) > 0.0);
        }
    }

    #[test]
    fn top_view_of_the_listener_shows_the_upward_faces_far_to_near() {
        let tf = Transform::fit(RECT);
        let dims = ListenerDims::top_view(1.0 / tf.length(1.0));
        let mesh = listener_mesh((0.0, 0.0), 0.0, 0.0, &dims);
        let painted = render(&mesh, &Top(tf));
        assert_eq!(painted.len(), mesh.faces.len());
        for face in &painted {
            assert_eq!(face.inside, mesh.faces[face.index].normal[2] <= 0.0);
        }
        assert!(painted.windows(2).all(|w| w[0].depth >= w[1].depth));
        assert!(painted
            .iter()
            .any(|f| f.kind == FaceKind::Mark && !f.inside));
    }

    #[test]
    fn prism_tip_lies_ahead_of_the_ring_along_the_yaw() {
        let dims = LISTENER_DIMS_3D;
        for yaw in [0.0f32, 90.0, 200.0] {
            let mesh = listener_mesh((1.0, 2.0), 0.0, yaw, &dims);
            let (sin, cos) = yaw.to_radians().sin_cos();
            let reach = mesh
                .faces
                .iter()
                .filter(|f| f.kind == FaceKind::Mark)
                .flat_map(|f| f.points.iter())
                .map(|p| (p[0] - 1.0) * sin + (p[1] - 2.0) * cos)
                .fold(f32::MIN, f32::max);
            assert!((reach - (0.6 + 0.12 + 0.04 + 0.35)).abs() < 1e-4);
            assert!((reach - dims.tip_distance()).abs() < 1e-4);
            let marks = mesh.faces.iter().filter(|f| f.kind == FaceKind::Mark);
            assert_eq!(marks.count(), 5);
        }
    }

    #[test]
    fn top_view_sizes_keep_the_mark_where_the_labels_expect_it() {
        let tf = Transform::fit(RECT);
        let dims = ListenerDims::top_view(1.0 / tf.length(1.0));
        let px = tf.length(dims.tip_distance());
        assert!((px - (LISTENER_RING_RADIUS + LISTENER_MARK_TIP)).abs() < 1e-3);
        assert!((tf.length(dims.ring) - 13.0).abs() < 1e-3);
        assert!((tf.length(dims.ring + dims.tube + dims.gap) - 16.0).abs() < 1e-3);
        let mesh = listener_mesh((0.0, 0.0), 0.0, 0.0, &dims);
        let painted = render(&mesh, &Top(tf));
        let tip = painted
            .iter()
            .flat_map(|f| f.points.iter())
            .map(|p| tf.to_world(*p).1)
            .fold(f32::MIN, f32::max);
        let c = tf.to_screen((0.0, 0.0)).1;
        assert!((c - tf.to_screen((0.0, tip)).1 - 25.0).abs() < 1e-2);
    }

    #[test]
    fn silhouette_of_degenerate_input_is_returned_as_is() {
        assert_eq!(silhouette(&[(1.0, 1.0)]), vec![(1.0, 1.0)]);
        assert_eq!(silhouette(&[(1.0, 1.0), (1.0, 1.0)]), vec![(1.0, 1.0)]);
        assert!(silhouette(&[]).is_empty());
    }
}
