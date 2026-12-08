//! Orbit camera and perspective projection without any GUI dependency. World units are metres
//! (x right, y forward, z up); screen units are pixels with y growing downwards.

use crate::stage_geom::Pt;
use serde::{Deserialize, Serialize};

pub type V3 = [f32; 3];

pub const ELEVATION_RANGE: (f32, f32) = (-80.0, 89.0);
pub const DISTANCE_RANGE: (f32, f32) = (10.0, 80.0);
/// Vertical field of view, fitted to the shorter side of the canvas.
pub const FOV_Y_DEG: f32 = 45.0;
/// Distance (m) of the near plane along the view direction.
pub const NEAR: f32 = 0.1;
/// Degrees of orbit per pixel of drag.
pub const ORBIT_DEG_PER_PX: f32 = 0.4;
const ZOOM_PER_PX: f32 = 0.002;
/// Rays that hit a plane farther than this are treated as misses: a near-parallel ray would
/// otherwise move the dragged object to an arbitrary far point.
const MAX_HIT_DISTANCE: f32 = 1000.0;
const PARALLEL_EPSILON: f32 = 1e-4;

/// Camera looking at the world origin. `azimuth_deg` is the horizontal direction the camera
/// faces, clockwise from +y (the same convention as yaw), so 0 puts it on the -y side looking
/// towards +y.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub distance: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            azimuth_deg: 0.0,
            elevation_deg: 30.0,
            distance: 40.0,
        }
    }
}

fn finite_or(v: f32, default: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        default
    }
}

fn wrap_azimuth(deg: f32) -> f32 {
    let a = deg % 360.0;
    if a > 180.0 {
        a - 360.0
    } else if a <= -180.0 {
        a + 360.0
    } else {
        a
    }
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

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

impl Camera {
    /// Replaces non-finite fields by their defaults and brings every field into range.
    pub fn sanitized(self) -> Self {
        let d = Camera::default();
        Self {
            azimuth_deg: wrap_azimuth(finite_or(self.azimuth_deg, d.azimuth_deg)),
            elevation_deg: finite_or(self.elevation_deg, d.elevation_deg)
                .clamp(ELEVATION_RANGE.0, ELEVATION_RANGE.1),
            distance: finite_or(self.distance, d.distance)
                .clamp(DISTANCE_RANGE.0, DISTANCE_RANGE.1),
        }
    }

    /// `self` is the camera at the start of the drag; `drag_px` is the pointer travel since then.
    /// Dragging right turns the view clockwise seen from above, dragging down raises the camera.
    pub fn orbited(self, drag_px: (f32, f32)) -> Self {
        Self {
            azimuth_deg: self.azimuth_deg + drag_px.0 * ORBIT_DEG_PER_PX,
            elevation_deg: self.elevation_deg + drag_px.1 * ORBIT_DEG_PER_PX,
            distance: self.distance,
        }
        .sanitized()
    }

    /// Scroll up (positive `scroll_y_px`) and pinch-out (`pinch` > 1) bring the camera closer.
    pub fn zoomed(self, scroll_y_px: f32, pinch: f32) -> Self {
        let pinch = if pinch.is_finite() && pinch > 0.0 {
            pinch
        } else {
            1.0
        };
        // Clamped before `sanitized`, which would turn an overflowed (infinite) distance into the
        // default instead of the nearest limit.
        let distance = self.distance * (-scroll_y_px * ZOOM_PER_PX).exp() / pinch;
        Self {
            distance: distance.clamp(DISTANCE_RANGE.0, DISTANCE_RANGE.1),
            ..self
        }
        .sanitized()
    }

    /// `(forward, right, up)` unit vectors.
    fn basis(self) -> (V3, V3, V3) {
        let (sa, ca) = self.azimuth_deg.to_radians().sin_cos();
        let (se, ce) = self.elevation_deg.to_radians().sin_cos();
        let f = [ce * sa, ce * ca, -se];
        let r = [ca, -sa, 0.0];
        (f, r, cross(r, f))
    }
}

/// Camera plus canvas rectangle: maps world points to pixels and pixels to rays.
#[derive(Clone, Copy, Debug)]
pub struct Projection {
    eye: V3,
    forward: V3,
    right: V3,
    up: V3,
    centre: Pt,
    focal: f32,
    distance: f32,
}

impl Projection {
    /// `rect` is `(left, top, width, height)` in pixels.
    pub fn new(camera: Camera, rect: (f32, f32, f32, f32)) -> Self {
        let camera = camera.sanitized();
        let (left, top, width, height) = rect;
        let (forward, right, up) = camera.basis();
        let focal =
            ((width.min(height) * 0.5) / (FOV_Y_DEG.to_radians() * 0.5).tan()).max(f32::EPSILON);
        Self {
            eye: forward.map(|c| -camera.distance * c),
            forward,
            right,
            up,
            centre: (left + width * 0.5, top + height * 0.5),
            focal,
            distance: camera.distance,
        }
    }

    pub fn eye(&self) -> V3 {
        self.eye
    }

    /// Camera-space coordinates: x right, y up, z depth along the view direction.
    pub fn to_camera(self, p: V3) -> V3 {
        let v = sub(p, self.eye);
        [dot(v, self.right), dot(v, self.up), dot(v, self.forward)]
    }

    fn screen(&self, c: V3) -> Pt {
        (
            self.centre.0 + self.focal * c[0] / c[2],
            self.centre.1 - self.focal * c[1] / c[2],
        )
    }

    /// Screen position and depth, or `None` when the point is closer than the near plane.
    pub fn project(&self, p: V3) -> Option<(Pt, f32)> {
        let c = self.to_camera(p);
        (c[2] >= NEAR).then(|| (self.screen(c), c[2]))
    }

    /// Ray through a screen position: origin and unit direction.
    pub fn ray(&self, screen: Pt) -> (V3, V3) {
        let sx = (screen.0 - self.centre.0) / self.focal;
        let sy = (screen.1 - self.centre.1) / self.focal;
        let mut d = [0.0; 3];
        for (i, di) in d.iter_mut().enumerate() {
            *di = self.forward[i] + sx * self.right[i] - sy * self.up[i];
        }
        let len = dot(d, d).sqrt();
        (self.eye, d.map(|c| c / len))
    }

    /// World (x, y) where the ray through `screen` crosses the horizontal plane at height `z`.
    pub fn ray_plane_z(&self, screen: Pt, z: f32) -> Option<(f32, f32)> {
        let (o, d) = self.ray(screen);
        if d[2].abs() < PARALLEL_EPSILON {
            return None;
        }
        let t = (z - o[2]) / d[2];
        (t > NEAR && t <= MAX_HIT_DISTANCE).then(|| (o[0] + t * d[0], o[1] + t * d[1]))
    }

    /// World segment clipped at the near plane, then projected.
    pub fn clip_segment(&self, a: V3, b: V3) -> Option<(Pt, Pt)> {
        let (mut ca, mut cb) = (self.to_camera(a), self.to_camera(b));
        if ca[2] < NEAR && cb[2] < NEAR {
            return None;
        }
        if ca[2] < NEAR {
            ca = near_crossing(ca, cb);
        } else if cb[2] < NEAR {
            cb = near_crossing(cb, ca);
        }
        Some((self.screen(ca), self.screen(cb)))
    }

    /// Sutherland-Hodgman clip against the near plane, then projected. Empty when the whole
    /// polygon is behind it.
    pub fn clip_polygon(&self, points: &[V3]) -> Vec<Pt> {
        let cam: Vec<V3> = points.iter().map(|&p| self.to_camera(p)).collect();
        let mut out: Vec<V3> = Vec::with_capacity(cam.len() + 1);
        for (i, &cur) in cam.iter().enumerate() {
            let prev = cam[(i + cam.len() - 1) % cam.len()];
            let (cur_in, prev_in) = (cur[2] >= NEAR, prev[2] >= NEAR);
            if cur_in != prev_in {
                out.push(near_crossing(prev, cur));
            }
            if cur_in {
                out.push(cur);
            }
        }
        out.into_iter().map(|c| self.screen(c)).collect()
    }

    /// World metres covered by one pixel at `depth`.
    pub fn metres_per_pixel(&self, depth: f32) -> f32 {
        depth / self.focal
    }

    /// Scale at the world origin, used to coarsen the grid.
    pub fn pixels_per_metre_at_origin(&self) -> f32 {
        self.focal / self.distance
    }
}

/// Point where the segment `a`-`b` (camera space) crosses the near plane.
fn near_crossing(a: V3, b: V3) -> V3 {
    let t = (NEAR - a[2]) / (b[2] - a[2]);
    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), NEAR]
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: (f32, f32, f32, f32) = (10.0, 20.0, 900.0, 550.0);
    const CENTRE: Pt = (460.0, 295.0);

    fn proj(az: f32, el: f32, dist: f32) -> Projection {
        Projection::new(
            Camera {
                azimuth_deg: az,
                elevation_deg: el,
                distance: dist,
            },
            RECT,
        )
    }

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-2
    }

    #[test]
    fn default_camera_looks_towards_plus_y_from_above() {
        let p = Projection::new(Camera::default(), RECT);
        let (o, od) = p.project([0.0, 0.0, 0.0]).unwrap();
        assert!(approx(o.0, CENTRE.0) && approx(o.1, CENTRE.1));
        assert!(approx(od, 40.0));

        let (right, _) = p.project([1.0, 0.0, 0.0]).unwrap();
        assert!(right.0 > CENTRE.0);
        let (up, _) = p.project([0.0, 0.0, 1.0]).unwrap();
        assert!(up.1 < CENTRE.1);
        let (far, far_depth) = p.project([0.0, 5.0, 0.0]).unwrap();
        assert!(far.1 < CENTRE.1 && far_depth > od);
        let (near, near_depth) = p.project([0.0, -5.0, 0.0]).unwrap();
        assert!(near.1 > CENTRE.1 && near_depth < od);
    }

    #[test]
    fn facing_plus_x_puts_plus_y_on_the_left() {
        let p = proj(90.0, 30.0, 40.0);
        let (s, _) = p.project([0.0, 5.0, 0.0]).unwrap();
        assert!(s.0 < CENTRE.0);
        let (ahead, depth) = p.project([5.0, 0.0, 0.0]).unwrap();
        assert!(ahead.1 < CENTRE.1 && depth > 40.0);
    }

    #[test]
    fn ray_plane_recovers_projected_points() {
        for (az, el, dist) in [
            (0.0, 30.0, 40.0),
            (-135.0, 55.0, 20.0),
            (70.0, 10.0, 60.0),
            (180.0, 89.0, 12.0),
        ] {
            let p = proj(az, el, dist);
            for pt in [[3.0, -2.0, 0.0], [-7.5, 9.0, 2.5], [0.5, 4.0, -6.0]] {
                let Some((s, _)) = p.project(pt) else {
                    continue;
                };
                let (x, y) = p.ray_plane_z(s, pt[2]).unwrap();
                assert!(
                    approx(x, pt[0]) && approx(y, pt[1]),
                    "{az} {el} {dist} {pt:?} -> {x} {y}"
                );
            }
        }
    }

    #[test]
    fn ray_plane_misses_when_edge_on_or_behind() {
        let level = proj(0.0, 0.0, 40.0);
        assert_eq!(level.ray_plane_z(CENTRE, 0.0), None);

        // Looking down, a plane above the camera is behind the ray.
        let down = proj(0.0, 60.0, 20.0);
        assert_eq!(down.ray_plane_z(CENTRE, 100.0), None);
    }

    #[test]
    fn ray_plane_rejects_far_hits() {
        // The ray points a hair below horizontal: it does reach the plane, but kilometres away.
        let p = proj(0.0, 0.5, 40.0);
        assert_eq!(p.ray_plane_z((CENTRE.0, CENTRE.1 - 5.7), 0.0), None);
    }

    #[test]
    fn points_behind_the_camera_are_not_projected() {
        let p = proj(0.0, 0.0, 10.0);
        assert!(p.project([0.0, -20.0, 0.0]).is_none());
        assert!(p.project([0.0, -10.05, 0.0]).is_none());
        assert!(p.project([0.0, 0.0, 0.0]).is_some());
    }

    #[test]
    fn clip_segment_crossing_the_near_plane_stays_finite() {
        let p = proj(0.0, 0.0, 10.0);
        let (a, b) = p
            .clip_segment([-3.0, -30.0, 0.0], [-3.0, 10.0, 0.0])
            .unwrap();
        for v in [a.0, a.1, b.0, b.1] {
            assert!(v.is_finite());
        }
        let (a2, b2) = p
            .clip_segment([-3.0, 10.0, 0.0], [-3.0, -30.0, 0.0])
            .unwrap();
        assert_eq!((a2, b2), (b, a));
        assert!(p
            .clip_segment([0.0, -20.0, 0.0], [1.0, -30.0, 0.0])
            .is_none());
    }

    #[test]
    fn clip_polygon_handles_partial_and_full_occlusion() {
        let p = proj(0.0, 0.0, 10.0);
        let quad = |y0: f32, y1: f32| {
            [
                [-1.0, y0, -1.0],
                [1.0, y0, -1.0],
                [1.0, y1, 1.0],
                [-1.0, y1, 1.0],
            ]
        };
        let partial = p.clip_polygon(&quad(-30.0, 5.0));
        assert!(partial.len() >= 3);
        assert!(partial.iter().all(|s| s.0.is_finite() && s.1.is_finite()));
        assert!(p.clip_polygon(&quad(-30.0, -20.0)).is_empty());
        assert_eq!(p.clip_polygon(&quad(0.0, 5.0)).len(), 4);
    }

    #[test]
    fn sanitized_fixes_and_clamps_every_field() {
        let c = Camera {
            azimuth_deg: f32::NAN,
            elevation_deg: f32::INFINITY,
            distance: f32::NEG_INFINITY,
        }
        .sanitized();
        assert_eq!(c, Camera::default());

        let c = Camera {
            azimuth_deg: 190.0,
            elevation_deg: 200.0,
            distance: 1.0,
        }
        .sanitized();
        assert!(approx(c.azimuth_deg, -170.0));
        assert_eq!(c.elevation_deg, 89.0);
        assert_eq!(c.distance, 10.0);

        let wrapped = |azimuth_deg| {
            Camera {
                azimuth_deg,
                ..Camera::default()
            }
            .sanitized()
            .azimuth_deg
        };
        assert!(approx(wrapped(-180.0), 180.0));
        assert!(approx(wrapped(725.0), 5.0));
    }

    #[test]
    fn orbit_turns_with_the_pointer_and_clamps_elevation() {
        let start = Camera::default();
        let c = start.orbited((100.0, 0.0));
        assert!(approx(c.azimuth_deg, 40.0));
        assert_eq!(c.elevation_deg, start.elevation_deg);

        assert_eq!(start.orbited((0.0, 1000.0)).elevation_deg, 89.0);
        assert_eq!(start.orbited((0.0, -1000.0)).elevation_deg, -80.0);
        assert!(approx(start.orbited((1000.0, 0.0)).azimuth_deg, 40.0));
    }

    #[test]
    fn zoom_scales_the_distance_within_range() {
        let c = Camera::default();
        assert!(c.zoomed(100.0, 1.0).distance < c.distance);
        assert!(c.zoomed(-100.0, 1.0).distance > c.distance);
        assert!(c.zoomed(0.0, 2.0).distance < c.distance);
        assert_eq!(c.zoomed(1e6, 1.0).distance, 10.0);
        assert_eq!(c.zoomed(-1e6, 1.0).distance, 80.0);
        assert_eq!(c.zoomed(0.0, 0.0).distance, c.distance);
    }

    #[test]
    fn scale_helpers_follow_the_focal_length() {
        let p = Projection::new(Camera::default(), RECT);
        let ppm = p.pixels_per_metre_at_origin();
        assert!(approx(p.metres_per_pixel(40.0) * ppm, 1.0));
    }
}
