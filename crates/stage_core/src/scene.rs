use std::f32::consts::FRAC_PI_2;

pub const NUM_SOURCES: usize = 32;
pub const NUM_LISTENERS: usize = 3;

/// Distance (m) within which a source is not attenuated. It equals the distance from the default
/// ME position to the default position of source 1, so that source starts at unity gain.
pub const R_REF: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub on: bool,
    pub x: f32,
    pub y: f32,
    /// Ellipse width (m); sets how wide the stereo image is.
    pub w: f32,
    /// Ellipse depth (m); stored for the UI only, it does not affect the sound.
    pub d: f32,
    pub gain_db: f32,
}

impl Default for Source {
    fn default() -> Self {
        Self {
            on: false,
            x: 0.0,
            y: 0.0,
            w: 1.5,
            d: 1.5,
            gain_db: 0.0,
        }
    }
}

/// Listener at an absolute world position, always facing +y.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Listener {
    pub on: bool,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub sources: [Source; NUM_SOURCES],
    pub listeners: [Listener; NUM_LISTENERS],
    pub master_gain_db: f32,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            sources: [Source::default(); NUM_SOURCES],
            listeners: [Listener::default(); NUM_LISTENERS],
            master_gain_db: 0.0,
        }
    }
}

/// `[source][listener][input channel][output channel]`
pub type GainMatrix = [[[[f32; 2]; 2]; NUM_LISTENERS]; NUM_SOURCES];

pub(crate) const ZERO_MATRIX: GainMatrix = [[[[0.0; 2]; 2]; NUM_LISTENERS]; NUM_SOURCES];

fn db_to_gain(db: f32) -> f32 {
    10.0f32.powf(db / 20.0)
}

/// Constant-power pan for an angle in [-pi/2, pi/2] (left to right). Returns (left, right).
fn pan(angle: f32) -> (f32, f32) {
    let a = angle.clamp(-FRAC_PI_2, FRAC_PI_2);
    let p = (a / FRAC_PI_2 + 1.0) * 0.5 * FRAC_PI_2;
    (p.cos(), p.sin())
}

/// Mirrors an angle across the listener's left-right axis into [-pi/2, pi/2].
///
/// Stereo cannot convey front/back, so a point behind is heard where its mirror in front would
/// be. That keeps left/right correct and avoids sources snapping hard to one side as they pass
/// the listener.
fn fold(angle: f32) -> f32 {
    angle.sin().asin()
}

pub fn compute_gains(scene: &Scene) -> GainMatrix {
    let mut m = ZERO_MATRIX;
    let master = db_to_gain(scene.master_gain_db);
    for (src, row) in scene.sources.iter().zip(m.iter_mut()) {
        if !src.on {
            continue;
        }
        let src_gain = db_to_gain(src.gain_db) * master;
        for (lis, cell) in scene.listeners.iter().zip(row.iter_mut()) {
            if !lis.on {
                continue;
            }
            let dx = src.x - lis.x;
            let dy = src.y - lis.y;
            let r = dx.hypot(dy);
            let g = src_gain * R_REF / r.max(R_REF);
            // Input L sits on the ellipse's left (-x) edge and input R on its right edge, in world
            // terms, so every listener agrees which side of the drawn ellipse carries which
            // channel. The image width follows from the angle between the two edges.
            let half = src.w * 0.5;
            let (ll, lr) = pan(fold((dx - half).atan2(dy)));
            let (rl, rr) = pan(fold((dx + half).atan2(dy)));
            cell[0] = [g * ll, g * lr];
            cell[1] = [g * rl, g * rr];
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Listener 1 only, at (0, -4).
    fn scene_with(src: Source) -> Scene {
        let mut s = Scene::default();
        s.sources[0] = Source { on: true, ..src };
        s.listeners[0] = Listener {
            on: true,
            x: 0.0,
            y: -4.0,
        };
        s
    }

    fn gains(src: Source) -> [[f32; 2]; 2] {
        compute_gains(&scene_with(src))[0][0]
    }

    /// Output (left, right) for a mono signal feeding both input channels.
    fn mono_out(g: [[f32; 2]; 2]) -> (f32, f32) {
        (g[0][0] + g[1][0], g[0][1] + g[1][1])
    }

    #[test]
    fn pan_is_constant_power_across_angles() {
        for i in 0..=100 {
            let a = -FRAC_PI_2 + std::f32::consts::PI * i as f32 / 100.0;
            let (l, r) = pan(a);
            assert!((l * l + r * r - 1.0).abs() < 1e-5, "angle {a}");
        }
    }

    #[test]
    fn every_input_channel_keeps_constant_power() {
        for x in [-10.0, -3.0, 0.0, 2.0, 9.0] {
            let g = gains(Source {
                x,
                y: 3.0,
                w: 4.0,
                ..Source::default()
            });
            for ch in g {
                let p = ch[0] * ch[0] + ch[1] * ch[1];
                // Beyond the reference distance only the 1/r roll-off applies.
                let r = (x * x + 7.0f32 * 7.0).sqrt();
                let expect = (R_REF / r.max(R_REF)).powi(2);
                assert!((p - expect).abs() < 1e-4, "x {x}");
            }
        }
    }

    #[test]
    fn centre_source_ahead_is_equal_left_right() {
        let g = gains(Source {
            y: 6.0,
            w: 0.5,
            ..Source::default()
        });
        let (l, r) = mono_out(g);
        assert!((l - r).abs() < 1e-5);
        // Input L and R are mirror images of each other.
        assert!((g[0][0] - g[1][1]).abs() < 1e-5);
        assert!((g[0][1] - g[1][0]).abs() < 1e-5);
    }

    #[test]
    fn source_to_the_right_favours_right_output() {
        let (l, r) = mono_out(gains(Source {
            x: 6.0,
            y: 6.0,
            ..Source::default()
        }));
        assert!(r > l);
    }

    #[test]
    fn doubling_distance_beyond_reference_drops_6_db() {
        // y = 4 gives r = 8 m and y = 12 gives r = 16 m.
        let near = gains(Source {
            y: 4.0,
            w: 0.5,
            ..Source::default()
        });
        let far = gains(Source {
            y: 12.0,
            w: 0.5,
            ..Source::default()
        });
        // Compare channel amplitude, since panning differs slightly between the two spreads.
        let amp = |ch: [f32; 2]| (ch[0] * ch[0] + ch[1] * ch[1]).sqrt();
        let ratio = amp(far[0]) / amp(near[0]);
        assert!((ratio - 0.5).abs() < 1e-5, "ratio {ratio}");
    }

    #[test]
    fn within_reference_distance_is_unity() {
        // r = 3 m, inside R_REF.
        let g = gains(Source {
            y: -1.0,
            w: 0.5,
            ..Source::default()
        });
        for ch in g {
            let power = ch[0] * ch[0] + ch[1] * ch[1];
            assert!((power - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn wider_source_separates_hard_lr_input_more() {
        let sep = |w: f32| {
            let g = gains(Source {
                y: 6.0,
                w,
                ..Source::default()
            });
            // Hard-left input drives channel 0, hard-right channel 1.
            (g[0][0] - g[0][1]) + (g[1][1] - g[1][0])
        };
        assert!(sep(6.0) > sep(1.0));
        assert!(sep(1.0) > sep(0.5));
    }

    #[test]
    fn disabled_source_or_listener_is_silent() {
        let src = Source {
            y: 6.0,
            ..Source::default()
        };
        let mut scene = scene_with(src);
        scene.sources[0].on = false;
        assert_eq!(compute_gains(&scene)[0][0], [[0.0; 2]; 2]);

        let mut scene = scene_with(src);
        scene.listeners[0].on = false;
        assert_eq!(compute_gains(&scene)[0][0], [[0.0; 2]; 2]);
    }

    #[test]
    fn source_and_master_gain_are_applied() {
        let src = Source {
            y: 6.0,
            ..Source::default()
        };
        let base = gains(src);

        let quiet = gains(Source {
            gain_db: -6.0,
            ..src
        });
        assert!((quiet[0][0] / base[0][0] - db_to_gain(-6.0)).abs() < 1e-5);

        let mut scene = scene_with(src);
        scene.master_gain_db = -12.0;
        let g = compute_gains(&scene)[0][0];
        assert!((g[0][0] / base[0][0] - db_to_gain(-12.0)).abs() < 1e-5);
    }

    #[test]
    fn listener_position_is_absolute() {
        let mut scene = scene_with(Source {
            y: 6.0,
            ..Source::default()
        });
        // A listener to the right of the source hears it on the left.
        scene.listeners[0].x = 6.0;
        scene.listeners[0].y = -4.0;
        let (l, r) = mono_out(compute_gains(&scene)[0][0]);
        assert!(l > r);
    }

    #[test]
    fn source_directly_behind_is_centred() {
        let (l, r) = mono_out(gains(Source {
            y: -10.0,
            w: 0.5,
            ..Source::default()
        }));
        assert!((l - r).abs() < 1e-4, "l {l} r {r}");
    }

    #[test]
    fn source_behind_left_is_heard_on_the_left() {
        let (l, r) = mono_out(gains(Source {
            x: -6.0,
            y: -10.0,
            ..Source::default()
        }));
        assert!(l > r);
    }

    #[test]
    fn source_behind_matches_its_mirror_in_front() {
        for (x, w) in [(-6.0, 0.5), (3.0, 4.0), (-1.0, 8.0)] {
            // Listener is at y = -4, so y = -10 and y = 2 are mirrors across it.
            let behind = gains(Source {
                x,
                y: -10.0,
                w,
                ..Source::default()
            });
            let front = gains(Source {
                x,
                y: 2.0,
                w,
                ..Source::default()
            });
            for (b, f) in behind.iter().zip(front.iter()) {
                for (b, f) in b.iter().zip(f) {
                    assert!((b - f).abs() < 1e-4, "x {x} w {w}: {behind:?} vs {front:?}");
                }
            }
        }
    }

    #[test]
    fn wide_source_behind_keeps_constant_power() {
        let g = gains(Source {
            y: -5.0,
            w: 20.0,
            ..Source::default()
        });
        for ch in g {
            let p = ch[0] * ch[0] + ch[1] * ch[1];
            assert!((p - 1.0).abs() < 1e-4, "{p}");
        }
    }
}
