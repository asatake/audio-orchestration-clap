use crate::directivity::Shelf;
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
    /// Height (m) above the stage plane; in stereo it only affects distance attenuation.
    pub z: f32,
    /// Mouth width (m) from input L to input R; sets how wide the stereo image is.
    pub w: f32,
    /// Horn depth (m); stored for the UI only, it does not affect the sound.
    pub d: f32,
    /// Orientation in degrees, clockwise seen from above; 0 puts the mouth width axis along +x
    /// and the mouth facing -y.
    pub yaw_deg: f32,
    pub gain_db: f32,
    /// Directivity in 0..=1: how strongly high frequencies drop for listeners off the horn's
    /// axis. 0 radiates equally in every direction.
    pub dir: f32,
}

impl Default for Source {
    fn default() -> Self {
        Self {
            on: false,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.5,
            d: 1.5,
            yaw_deg: 0.0,
            gain_db: 0.0,
            dir: 0.0,
        }
    }
}

/// Listener at an absolute world position, facing `yaw_deg` clockwise from +y seen from above.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Listener {
    pub on: bool,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw_deg: f32,
    /// Selects the binaural renderer. `compute_gains` yields silence for such a listener and
    /// `compute_binaural` describes it instead.
    pub binaural: bool,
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

/// Stereo gains for an input `x` and its directivity-filtered versions `x1` and `x2` (see
/// `directivity`): the output is `direct·x + high1·x1 + high2·x2`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StereoGains {
    pub direct: GainMatrix,
    pub high1: GainMatrix,
    pub high2: GainMatrix,
}

pub(crate) const ZERO_GAINS: StereoGains = StereoGains {
    direct: ZERO_MATRIX,
    high1: ZERO_MATRIX,
    high2: ZERO_MATRIX,
};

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

/// Source geometry as one listener sees it.
struct Geometry {
    /// Vectors from the listener to input L's and input R's endpoints, as (right, forward, up)
    /// in the listener's frame.
    endpoints: [[f32; 3]; 2],
    /// Distance gain including source and master gain.
    gain: f32,
}

fn geometry(src: &Source, lis: &Listener, master: f32) -> Geometry {
    let dx = src.x - lis.x;
    let dy = src.y - lis.y;
    let dz = src.z - lis.z;
    let r = (dx * dx + dy * dy + dz * dz).sqrt();
    let gain = db_to_gain(src.gain_db) * master * R_REF / r.max(R_REF);
    // Input L sits on the horn's own left mouth end and input R on its right, defined by the
    // source's orientation rather than the listener's, so every listener agrees which side of
    // the drawn horn carries which channel. The image width follows from the angle between
    // the two ends.
    let (sin_a, cos_a) = src.yaw_deg.to_radians().sin_cos();
    let half = src.w * 0.5;
    let (ux, uy) = (half * cos_a, -half * sin_a);
    let (sin_p, cos_p) = lis.yaw_deg.to_radians().sin_cos();
    let frame = |vx: f32, vy: f32| [vx * cos_p - vy * sin_p, vx * sin_p + vy * cos_p, dz];
    Geometry {
        endpoints: [frame(dx - ux, dy - uy), frame(dx + ux, dy + uy)],
        gain,
    }
}

/// Stereo gains. Listeners in binaural mode get zeros here; `compute_binaural` covers them.
pub fn compute_gains(scene: &Scene) -> StereoGains {
    let mut m = ZERO_GAINS;
    let master = db_to_gain(scene.master_gain_db);
    for (s, src) in scene.sources.iter().enumerate() {
        if !src.on {
            continue;
        }
        for (l, lis) in scene.listeners.iter().enumerate() {
            if !lis.on || lis.binaural {
                continue;
            }
            let geo = geometry(src, lis, master);
            let azimuth = |[right, forward, _]: [f32; 3]| fold(right.atan2(forward));
            let (ll, lr) = pan(azimuth(geo.endpoints[0]));
            let (rl, rr) = pan(azimuth(geo.endpoints[1]));
            let direct = [
                [geo.gain * ll, geo.gain * lr],
                [geo.gain * rl, geo.gain * rr],
            ];
            m.direct[s][l] = direct;
            let shelf = Shelf::between(src, lis);
            if !shelf.is_flat() {
                let scaled = |k: f32| direct.map(|ch| ch.map(|g| g * k));
                m.high1[s][l] = scaled(shelf.c1);
                m.high2[s][l] = scaled(shelf.c2);
            }
        }
    }
    m
}

/// One active (source, binaural listener) pair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BinauralCell {
    pub gain: f32,
    /// `(azimuth, elevation)` in degrees of input L's and input R's endpoints, in the
    /// convention of `HrtfSet` (azimuth clockwise, 90 = right).
    pub dirs: [(f32, f32); 2],
    pub shelf: Shelf,
}

/// `[source][listener]`; `None` unless the source and listener are on and the listener is
/// binaural.
pub type BinauralTargets = [[Option<BinauralCell>; NUM_LISTENERS]; NUM_SOURCES];

pub fn compute_binaural(scene: &Scene) -> BinauralTargets {
    let mut t = [[None; NUM_LISTENERS]; NUM_SOURCES];
    let master = db_to_gain(scene.master_gain_db);
    for (src, row) in scene.sources.iter().zip(t.iter_mut()) {
        if !src.on {
            continue;
        }
        for (lis, cell) in scene.listeners.iter().zip(row.iter_mut()) {
            if !lis.on || !lis.binaural {
                continue;
            }
            let geo = geometry(src, lis, master);
            let dir = |[right, forward, up]: [f32; 3]| {
                (
                    right.atan2(forward).to_degrees(),
                    up.atan2(right.hypot(forward)).to_degrees(),
                )
            };
            *cell = Some(BinauralCell {
                gain: geo.gain,
                dirs: [dir(geo.endpoints[0]), dir(geo.endpoints[1])],
                shelf: Shelf::between(src, lis),
            });
        }
    }
    t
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
            ..Listener::default()
        };
        s
    }

    fn gains(src: Source) -> [[f32; 2]; 2] {
        compute_gains(&scene_with(src)).direct[0][0]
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
        assert_eq!(compute_gains(&scene).direct[0][0], [[0.0; 2]; 2]);

        let mut scene = scene_with(src);
        scene.listeners[0].on = false;
        assert_eq!(compute_gains(&scene).direct[0][0], [[0.0; 2]; 2]);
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
        let g = compute_gains(&scene).direct[0][0];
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
        let (l, r) = mono_out(compute_gains(&scene).direct[0][0]);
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

    #[test]
    fn binaural_listener_has_no_stereo_gains_and_a_binaural_cell() {
        let mut scene = scene_with(Source {
            y: 6.0,
            ..Source::default()
        });
        scene.listeners[0].binaural = true;
        assert_eq!(compute_gains(&scene).direct[0][0], [[0.0; 2]; 2]);
        let targets = compute_binaural(&scene);
        assert!(targets[0][0].is_some());
        assert!(targets[0][1].is_none());
        assert!(targets[1][0].is_none());

        scene.listeners[0].binaural = false;
        assert!(compute_binaural(&scene)[0][0].is_none());
        assert_ne!(compute_gains(&scene).direct[0][0], [[0.0; 2]; 2]);
    }

    #[test]
    fn binaural_cell_has_unfolded_directions_and_stereo_distance_gain() {
        let mut scene = Scene::default();
        scene.listeners[0] = Listener {
            on: true,
            binaural: true,
            ..Listener::default()
        };
        // Centre 5 m behind and 5 m above the listener, edges 1 m either side.
        scene.sources[0] = Source {
            on: true,
            x: 0.0,
            y: -5.0,
            z: 5.0,
            w: 2.0,
            ..Source::default()
        };
        let cell = compute_binaural(&scene)[0][0].unwrap();
        let (az_l, el_l) = cell.dirs[0];
        let (az_r, el_r) = cell.dirs[1];
        assert!(az_l.abs() > 90.0 && az_r.abs() > 90.0, "{az_l} {az_r}");
        assert!(az_l < 0.0 && az_r > 0.0, "{az_l} {az_r}");
        assert!((el_l - el_r).abs() < 1e-4);
        assert!(el_l > 30.0 && el_l < 45.0, "{el_l}");
        assert!((cell.gain - 1.0).abs() < 1e-6);

        scene.sources[0].y = -20.0;
        let far = compute_binaural(&scene)[0][0].unwrap();
        let r = (20.0f32 * 20.0 + 25.0).sqrt();
        assert!((far.gain - R_REF / r).abs() < 1e-5);
    }

    #[test]
    fn binaural_azimuth_follows_listener_yaw_clockwise() {
        let mut scene = Scene::default();
        scene.sources[0] = Source {
            on: true,
            x: 6.0,
            w: 0.0,
            ..Source::default()
        };
        scene.listeners[0] = Listener {
            on: true,
            binaural: true,
            ..Listener::default()
        };
        let az = |scene: &Scene| compute_binaural(scene)[0][0].unwrap().dirs[0].0;
        assert!((az(&scene) - 90.0).abs() < 1e-4);
        scene.listeners[0].yaw_deg = 90.0;
        assert!(az(&scene).abs() < 1e-4);
    }

    #[test]
    fn coincident_source_and_listener_faces_front() {
        let mut scene = Scene::default();
        scene.sources[0] = Source {
            on: true,
            w: 0.0,
            ..Source::default()
        };
        scene.listeners[0] = Listener {
            on: true,
            binaural: true,
            ..Listener::default()
        };
        let cell = compute_binaural(&scene)[0][0].unwrap();
        assert_eq!(cell.dirs, [(0.0, 0.0); 2]);
    }

    /// Gain matrix for one source and one listener given as full structs.
    fn pair(src: Source, lis: Listener) -> [[f32; 2]; 2] {
        let mut s = Scene::default();
        s.sources[0] = Source { on: true, ..src };
        s.listeners[0] = Listener { on: true, ..lis };
        compute_gains(&s).direct[0][0]
    }

    /// Rotates a world point clockwise (seen from above) about the origin.
    fn rot(x: f32, y: f32, deg: f32) -> (f32, f32) {
        let (s, c) = deg.to_radians().sin_cos();
        (x * c + y * s, -x * s + y * c)
    }

    #[test]
    fn listener_facing_plus_x_hears_plus_x_centred_and_plus_y_on_the_left() {
        let lis = Listener {
            yaw_deg: 90.0,
            ..Listener::default()
        };
        let ahead = pair(
            Source {
                x: 6.0,
                w: 0.5,
                ..Source::default()
            },
            lis,
        );
        let (l, r) = mono_out(ahead);
        assert!((l - r).abs() < 1e-4, "l {l} r {r}");

        let side = pair(
            Source {
                y: 6.0,
                w: 0.5,
                ..Source::default()
            },
            lis,
        );
        let (l, r) = mono_out(side);
        assert!(l > r, "l {l} r {r}");
    }

    #[test]
    fn rotating_the_whole_configuration_keeps_the_gain_matrix() {
        let src = Source {
            x: 3.0,
            y: 5.0,
            z: 2.0,
            w: 4.0,
            yaw_deg: 25.0,
            ..Source::default()
        };
        let lis = Listener {
            x: -2.0,
            y: -3.0,
            z: 1.0,
            yaw_deg: -40.0,
            ..Listener::default()
        };
        let base = pair(src, lis);
        for angle in [37.0, 90.0, -123.0, 200.0] {
            let (sx, sy) = rot(src.x, src.y, angle);
            let (lx, ly) = rot(lis.x, lis.y, angle);
            let turned = pair(
                Source {
                    x: sx,
                    y: sy,
                    yaw_deg: src.yaw_deg + angle,
                    ..src
                },
                Listener {
                    x: lx,
                    y: ly,
                    yaw_deg: lis.yaw_deg + angle,
                    ..lis
                },
            );
            for (a, b) in base.iter().flatten().zip(turned.iter().flatten()) {
                assert!(
                    (a - b).abs() < 1e-4,
                    "angle {angle}: {base:?} vs {turned:?}"
                );
            }
        }
    }

    #[test]
    fn raising_the_source_attenuates_by_3d_distance_only() {
        let amp = |ch: [f32; 2]| (ch[0] * ch[0] + ch[1] * ch[1]).sqrt();
        // Both sources are beyond R_REF: 3D distance 16 m versus 32 m.
        let near_z = (16.0f32 * 16.0 - 12.0 * 12.0).sqrt();
        let far_z = (32.0f32 * 32.0 - 12.0 * 12.0).sqrt();
        let at = |z: f32| {
            pair(
                Source {
                    y: 12.0,
                    z,
                    w: 0.5,
                    ..Source::default()
                },
                Listener::default(),
            )
        };
        let near = at(near_z);
        let far = at(far_z);
        let ratio = amp(far[0]) / amp(near[0]);
        assert!((ratio - 0.5).abs() < 1e-4, "ratio {ratio}");

        let (l, r) = mono_out(far);
        assert!((l - r).abs() < 1e-4, "l {l} r {r}");
    }

    #[test]
    fn listener_height_counts_towards_distance() {
        let src = Source {
            y: 12.0,
            w: 0.5,
            ..Source::default()
        };
        let lis = Listener::default();
        let base = pair(src, lis);

        let both_raised = pair(Source { z: 5.0, ..src }, Listener { z: 5.0, ..lis });
        for (a, b) in base.iter().flatten().zip(both_raised.iter().flatten()) {
            assert!((a - b).abs() < 1e-5, "{base:?} vs {both_raised:?}");
        }

        // Raising only the listener by 9 m moves it from 12 m to 15 m away.
        let raised = pair(src, Listener { z: 9.0, ..lis });
        let amp = |ch: [f32; 2]| (ch[0] * ch[0] + ch[1] * ch[1]).sqrt();
        let ratio = amp(raised[0]) / amp(base[0]);
        assert!((ratio - 12.0 / 15.0).abs() < 1e-4, "ratio {ratio}");
    }

    #[test]
    fn source_yaw_half_turn_swaps_input_channels() {
        let src = Source {
            y: 6.0,
            w: 4.0,
            ..Source::default()
        };
        let a = pair(src, Listener::default());
        let b = pair(
            Source {
                yaw_deg: 180.0,
                ..src
            },
            Listener::default(),
        );
        for o in 0..2 {
            assert!((a[0][o] - b[1][o]).abs() < 1e-4);
            assert!((a[1][o] - b[0][o]).abs() < 1e-4);
        }
        assert!(a[0][0] > a[0][1] && b[0][1] > b[0][0]);
    }

    #[test]
    fn source_turned_edge_on_seen_straight_ahead_has_no_width() {
        let g = pair(
            Source {
                y: 6.0,
                w: 4.0,
                yaw_deg: 90.0,
                ..Source::default()
            },
            Listener::default(),
        );
        for o in 0..2 {
            assert!((g[0][o] - g[1][o]).abs() < 1e-4, "{g:?}");
        }
    }

    #[test]
    fn turning_the_source_towards_a_side_facing_listener_restores_width() {
        let lis = Listener {
            yaw_deg: 90.0,
            ..Listener::default()
        };
        let sep = |yaw_deg: f32| {
            let g = pair(
                Source {
                    x: 6.0,
                    w: 4.0,
                    yaw_deg,
                    ..Source::default()
                },
                lis,
            );
            (g[0][0] - g[0][1]) + (g[1][1] - g[1][0])
        };
        // Yaw 0 puts both edges on this listener's line of sight.
        assert!(sep(0.0).abs() < 1e-4);
        // Yaw 90 puts the left edge at +y, which is this listener's left.
        assert!(sep(90.0) > 0.1);
    }
}
