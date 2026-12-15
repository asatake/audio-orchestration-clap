//! The HF directivity outline of a source, sampled from the same `Shelf` the audio uses.

use stage_core::{Listener, Shelf, Source};

/// Probe distance (m). Only the angle matters to the shelf, so any value works.
const PROBE_M: f32 = 1.0;
pub const SAMPLES: usize = 72;
/// Screen radius (logical px) of the outline at relative gain 0 and the extra radius at gain 1.
pub const BASE_PX: f32 = 28.0;
pub const SPAN_PX: f32 = 56.0;

/// High-frequency amplitude relative to on axis for a listener in the world direction
/// `(sin a, cos a)` (degrees, the heading convention of the yaw fans) at the source's height.
pub fn hf_gain(src: &Source, angle_deg: f32) -> f32 {
    let (s, c) = angle_deg.to_radians().sin_cos();
    let probe = Listener {
        on: true,
        x: src.x + PROBE_M * s,
        y: src.y + PROBE_M * c,
        z: src.z,
        ..Listener::default()
    };
    let shelf = Shelf::between(src, &probe);
    1.0 + shelf.c1 + shelf.c2
}

pub fn radius_px(gain: f32) -> f32 {
    BASE_PX + SPAN_PX * gain
}

/// Outline vertices as `(angle in degrees, radius in px)`; the last repeats the first.
pub fn outline(src: &Source) -> Vec<(f32, f32)> {
    (0..=SAMPLES)
        .map(|k| {
            let a = 360.0 * k as f32 / SAMPLES as f32;
            (a, radius_px(hf_gain(src, a)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marker::source_heading;

    fn src(dir: f32, yaw_deg: f32) -> Source {
        Source {
            on: true,
            x: 1.5,
            y: -2.0,
            z: 0.7,
            dir,
            yaw_deg,
            ..Source::default()
        }
    }

    fn db(g: f32) -> f32 {
        20.0 * g.log10()
    }

    #[test]
    fn full_directivity_front_side_back() {
        for yaw in [0.0, 37.0, -120.0] {
            let s = src(1.0, yaw);
            let front = source_heading(yaw);
            assert!((hf_gain(&s, front) - 1.0).abs() < 1e-3);
            for side in [front + 90.0, front - 90.0] {
                assert!((hf_gain(&s, side) - 10f32.powf(-10.0 / 20.0)).abs() < 1e-3);
            }
            assert!((hf_gain(&s, front + 180.0) - 10f32.powf(-20.0 / 20.0)).abs() < 1e-3);
        }
    }

    #[test]
    fn half_directivity_back_is_minus_10_db() {
        let s = src(0.5, 20.0);
        assert!((db(hf_gain(&s, source_heading(20.0) + 180.0)) + 10.0).abs() < 0.01);
    }

    #[test]
    fn zero_directivity_is_uniform() {
        let s = src(0.0, 55.0);
        assert!(outline(&s).iter().all(|&(_, r)| r == radius_px(1.0)));
        assert_eq!(radius_px(1.0), 84.0);
    }

    #[test]
    fn radius_maps_linearly() {
        assert_eq!(radius_px(0.0), 28.0);
        assert!((radius_px(0.5) - 56.0).abs() < 1e-6);
    }

    #[test]
    fn forward_matches_the_source_axis() {
        let yaw = 30.0_f32;
        let a = source_heading(yaw).to_radians();
        let (fx, fy) = (-yaw.to_radians().sin(), -yaw.to_radians().cos());
        assert!((a.sin() - fx).abs() < 1e-5 && (a.cos() - fy).abs() < 1e-5);
    }

    #[test]
    fn outline_closes_on_itself_and_is_widest_in_front() {
        let s = src(1.0, 0.0);
        let o = outline(&s);
        assert_eq!(o.len(), SAMPLES + 1);
        assert_eq!(o[0].1, o[SAMPLES].1);
        let widest = o.iter().map(|p| p.1).fold(0.0, f32::max);
        assert!((widest - radius_px(1.0)).abs() < 1e-3);
    }
}
