//! Source directivity as an off-axis high-frequency cut, built from two cascaded first-order
//! high shelves that share one fixed high-pass `t`. With `S(g) = 1 + (g - 1)·t`, the cascade
//! `S(√h)²` equals `1 + c1·t + c2·t²`, so a signal `x` needs only the fixed filters' outputs
//! `x1 = t(x)` and `x2 = t(x1)`; the angle only changes the gains `c1` and `c2`.

use crate::engine::BLOCK;
use crate::scene::{Listener, Source, NUM_SOURCES};

/// Corner of the shared high-pass `t`.
pub const CORNER_HZ: f32 = 1500.0;
/// High-frequency attenuation at 180 degrees off axis with full directivity.
pub const MAX_ATTENUATION_DB: f32 = 20.0;

/// Closer than this (m) to the mouth centre the direction is undefined and the listener counts
/// as on axis.
const MIN_DISTANCE: f64 = 1e-3;
/// Attenuations below this (dB) are treated as none. Rounding in the axis angle makes an
/// exactly on-axis listener come out a hair off axis for some yaws, and without the snap
/// those pairs would not reproduce the output without directivity bit for bit.
const MIN_ATTENUATION_DB: f64 = 1e-4;

/// Per-pair weights of the filtered terms: the contribution of an input `x` is
/// `x + c1·x1 + c2·x2`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shelf {
    pub c1: f32,
    pub c2: f32,
}

impl Shelf {
    /// No directivity; the filtered terms are skipped.
    pub const FLAT: Shelf = Shelf { c1: 0.0, c2: 0.0 };

    pub fn is_flat(&self) -> bool {
        self.c1 == 0.0 && self.c2 == 0.0
    }

    /// The shelf a listener hears from a source, from the angle between the horn's forward
    /// axis and the direction from the mouth centre to the listener.
    pub fn between(src: &Source, lis: &Listener) -> Self {
        if src.dir <= 0.0 {
            return Self::FLAT;
        }
        let (sin_a, cos_a) = f64::from(src.yaw_deg).to_radians().sin_cos();
        let v = [
            f64::from(lis.x) - f64::from(src.x),
            f64::from(lis.y) - f64::from(src.y),
            f64::from(lis.z) - f64::from(src.z),
        ];
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if len < MIN_DISTANCE {
            return Self::FLAT;
        }
        let cos_beta = ((-sin_a * v[0] - cos_a * v[1]) / len).clamp(-1.0, 1.0);
        let a =
            f64::from(src.dir.min(1.0)) * f64::from(MAX_ATTENUATION_DB) * (1.0 - cos_beta) * 0.5;
        // NaN comes from non-finite positions.
        if a.is_nan() || a < MIN_ATTENUATION_DB {
            return Self::FLAT;
        }
        // g = √h with h = 10^(-a/20).
        let g = 10f64.powf(-a / 40.0);
        Self {
            c1: (2.0 * (g - 1.0)) as f32,
            c2: ((g - 1.0) * (g - 1.0)) as f32,
        }
    }
}

/// `[source][input channel][sample]`
pub(crate) type Bands = [[[f32; BLOCK]; 2]; NUM_SOURCES];

#[derive(Clone, Copy, Default)]
struct Stage {
    x1: f32,
    y1: f32,
}

/// The fixed high-pass `t` applied twice to each source input channel, with state carried
/// across blocks. Only sources that need it run: the serial recursion over all 64 channels
/// adds about half again to a block's cost when no source uses directivity.
pub(crate) struct HighPass {
    b0: f32,
    a1: f32,
    /// `[source][input channel][stage]`
    state: Box<[[[Stage; 2]; 2]; NUM_SOURCES]>,
    wanted_before: [bool; NUM_SOURCES],
    ran_before: [bool; NUM_SOURCES],
}

impl HighPass {
    pub fn new(sample_rate: f32) -> Self {
        // Bilinear transform of s/(s + wc) with the corner prewarped to CORNER_HZ, which puts
        // the gain at exactly 1 at Nyquist.
        let k = (std::f64::consts::PI * f64::from(CORNER_HZ) / f64::from(sample_rate)).tan();
        Self {
            b0: (1.0 / (1.0 + k)) as f32,
            a1: ((k - 1.0) / (1.0 + k)) as f32,
            state: Box::new([[[Stage::default(); 2]; 2]; NUM_SOURCES]),
            wanted_before: [false; NUM_SOURCES],
            ran_before: [false; NUM_SOURCES],
        }
    }

    pub fn reset(&mut self) {
        self.state
            .iter_mut()
            .flatten()
            .flatten()
            .for_each(|s| *s = Stage::default());
        self.wanted_before = [false; NUM_SOURCES];
        self.ran_before = [false; NUM_SOURCES];
    }

    /// `high1 = t(input)` and `high2 = t(high1)` for the sources in `wanted`, plus one more
    /// block for sources that just left it: the mixer's gain ramp and the binaural crossfade
    /// still read the filtered signals while fading their terms out. Other sources get
    /// silence. A source that starts running again starts from a cleared state rather than
    /// from whatever input it last saw.
    pub fn process(
        &mut self,
        wanted: &[bool; NUM_SOURCES],
        input: &Bands,
        high1: &mut Bands,
        high2: &mut Bands,
    ) {
        let (b0, a1) = (self.b0, self.a1);
        for s in 0..NUM_SOURCES {
            let runs = wanted[s] || self.wanted_before[s];
            let state = &mut self.state[s];
            if runs && !self.ran_before[s] {
                *state = [[Stage::default(); 2]; 2];
            }
            for c in 0..2 {
                if runs {
                    run(b0, a1, &mut state[c][0], &input[s][c], &mut high1[s][c]);
                    run(b0, a1, &mut state[c][1], &high1[s][c], &mut high2[s][c]);
                } else {
                    high1[s][c].fill(0.0);
                    high2[s][c].fill(0.0);
                }
            }
            self.ran_before[s] = runs;
        }
        self.wanted_before = *wanted;
    }
}

fn run(b0: f32, a1: f32, st: &mut Stage, x: &[f32; BLOCK], y: &mut [f32; BLOCK]) {
    for (x, y) in x.iter().zip(y.iter_mut()) {
        let out = b0 * (x - st.x1) - a1 * st.y1;
        // Non-finite input must not poison the recursion for good.
        let out = if out.is_finite() { out } else { 0.0 };
        st.x1 = if x.is_finite() { *x } else { 0.0 };
        st.y1 = out;
        *y = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(yaw_deg: f32, dir: f32) -> Source {
        Source {
            on: true,
            x: 0.0,
            y: 4.0,
            yaw_deg,
            dir,
            ..Source::default()
        }
    }

    fn listener(x: f32, y: f32, z: f32) -> Listener {
        Listener {
            on: true,
            x,
            y,
            z,
            ..Listener::default()
        }
    }

    /// The shelf for a given off-axis angle at full directivity.
    fn shelf_at(beta_deg: f64) -> Shelf {
        let a = f64::from(MAX_ATTENUATION_DB) * (1.0 - beta_deg.to_radians().cos()) / 2.0;
        let h = 10f64.powf(-a / 40.0);
        Shelf {
            c1: (2.0 * (h - 1.0)) as f32,
            c2: ((h - 1.0) * (h - 1.0)) as f32,
        }
    }

    #[test]
    fn default_scene_listener_is_on_axis() {
        assert!(Shelf::between(&source(0.0, 1.0), &listener(0.0, -4.0, 0.0)).is_flat());
    }

    #[test]
    fn turned_quarter_turn_puts_the_minus_x_side_on_axis() {
        assert!(Shelf::between(&source(90.0, 1.0), &listener(-8.0, 4.0, 0.0)).is_flat());
    }

    #[test]
    fn turned_half_turn_puts_the_default_listener_directly_behind() {
        let shelf = Shelf::between(&source(180.0, 1.0), &listener(0.0, -4.0, 0.0));
        let expect = shelf_at(180.0);
        assert!((shelf.c1 - expect.c1).abs() < 1e-5, "{shelf:?}");
        assert!((shelf.c2 - expect.c2).abs() < 1e-5, "{shelf:?}");
    }

    #[test]
    fn a_listener_above_the_mouth_is_off_axis_by_a_right_angle() {
        let shelf = Shelf::between(&source(0.0, 1.0), &listener(0.0, 4.0, 3.0));
        let expect = shelf_at(90.0);
        assert!((shelf.c1 - expect.c1).abs() < 1e-5, "{shelf:?}");
        assert!((shelf.c2 - expect.c2).abs() < 1e-5, "{shelf:?}");
    }

    #[test]
    fn zero_directivity_is_flat_at_any_angle() {
        assert!(Shelf::between(&source(180.0, 0.0), &listener(0.0, -4.0, 0.0)).is_flat());
    }

    #[test]
    fn directivity_scales_the_attenuation() {
        let half = Shelf::between(&source(180.0, 0.5), &listener(0.0, -4.0, 0.0));
        let expect = {
            let h = 10f64.powf(-f64::from(MAX_ATTENUATION_DB) * 0.5 / 40.0);
            (2.0 * (h - 1.0)) as f32
        };
        assert!((half.c1 - expect).abs() < 1e-5);
    }

    #[test]
    fn listener_at_the_mouth_centre_counts_as_on_axis() {
        let shelf = Shelf::between(&source(180.0, 1.0), &listener(0.0, 4.0, 0.0));
        assert!(shelf.is_flat());
        let shelf = Shelf::between(&source(180.0, 1.0), &listener(0.0, 4.0005, 0.0));
        assert!(shelf.is_flat());
    }

    #[test]
    fn non_finite_positions_are_flat() {
        let shelf = Shelf::between(&source(0.0, 1.0), &listener(f32::NAN, 0.0, 0.0));
        assert!(shelf.is_flat());
    }

    /// Gain of the high-pass at `hz` after `stages` stages, from a steady sine.
    fn pass_gain(hz: f32, stages: usize) -> f32 {
        const FS: f32 = 48_000.0;
        let mut filter = HighPass::new(FS);
        let mut input: Box<Bands> = Box::new([[[0.0; BLOCK]; 2]; NUM_SOURCES]);
        let mut high = [input.clone(), input.clone()];
        let mut peak = 0.0f32;
        for b in 0..200 {
            for (i, x) in input[0][0].iter_mut().enumerate() {
                *x = (std::f32::consts::TAU * hz / FS * (b * BLOCK + i) as f32).sin();
            }
            let [h1, h2] = &mut high;
            filter.process(&[true; NUM_SOURCES], &input, h1, h2);
            if b >= 150 {
                let out = &high[stages - 1][0][0];
                peak = out.iter().fold(peak, |p, v| p.max(v.abs()));
            }
        }
        peak
    }

    #[test]
    fn high_pass_is_unity_at_nyquist_and_3_db_down_at_the_corner() {
        assert!((pass_gain(23_990.0, 1) - 1.0).abs() < 0.01);
        assert!((pass_gain(CORNER_HZ, 1) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01);
        assert!((pass_gain(CORNER_HZ, 2) - 0.5).abs() < 0.01);
        assert!(pass_gain(50.0, 1) < 0.05);
    }

    #[test]
    fn high_pass_state_survives_block_boundaries_and_clears_on_reset() {
        let mut filter = HighPass::new(48_000.0);
        let mut input: Box<Bands> = Box::new([[[0.0; BLOCK]; 2]; NUM_SOURCES]);
        let mut h1 = input.clone();
        let mut h2 = input.clone();
        input[3][1].fill(1.0);
        filter.process(&[true; NUM_SOURCES], &input, &mut h1, &mut h2);
        let first = h1[3][1][BLOCK - 1];
        filter.process(&[true; NUM_SOURCES], &input, &mut h1, &mut h2);
        // A step keeps decaying through the next block; a restarted filter would jump back up.
        assert!(h1[3][1][0] < first && h1[3][1][0] > 0.0);

        filter.reset();
        input[3][1].fill(0.0);
        filter.process(&[true; NUM_SOURCES], &input, &mut h1, &mut h2);
        assert!(h1.iter().flatten().flatten().all(|&v| v == 0.0));
    }

    #[test]
    fn non_finite_input_does_not_poison_the_state() {
        let mut filter = HighPass::new(48_000.0);
        let mut input: Box<Bands> = Box::new([[[0.0; BLOCK]; 2]; NUM_SOURCES]);
        let mut h1 = input.clone();
        let mut h2 = input.clone();
        input[0][0][5] = f32::NAN;
        input[0][0][9] = f32::INFINITY;
        filter.process(&[true; NUM_SOURCES], &input, &mut h1, &mut h2);
        input[0][0].fill(0.0);
        filter.process(&[true; NUM_SOURCES], &input, &mut h1, &mut h2);
        assert!(h1
            .iter()
            .chain(h2.iter())
            .flatten()
            .flatten()
            .all(|v| v.is_finite()));
    }

    #[test]
    fn only_wanted_sources_run_and_others_are_silent() {
        let mut filter = HighPass::new(48_000.0);
        let input: Box<Bands> = Box::new([[[1.0; BLOCK]; 2]; NUM_SOURCES]);
        let mut h1 = input.clone();
        let mut h2 = input.clone();
        let mut wanted = [false; NUM_SOURCES];
        wanted[2] = true;
        filter.process(&wanted, &input, &mut h1, &mut h2);
        assert!(h1[2][0][0] > 0.0 && h2[2][1][0] > 0.0);
        for s in (0..NUM_SOURCES).filter(|&s| s != 2) {
            assert!(h1[s]
                .iter()
                .chain(h2[s].iter())
                .flatten()
                .all(|&v| v == 0.0));
        }
    }

    #[test]
    fn a_source_keeps_running_for_one_block_after_it_is_no_longer_wanted() {
        let mut filter = HighPass::new(48_000.0);
        let input: Box<Bands> = Box::new([[[1.0; BLOCK]; 2]; NUM_SOURCES]);
        let mut h1 = input.clone();
        let mut h2 = input.clone();
        let mut wanted = [false; NUM_SOURCES];
        wanted[0] = true;
        filter.process(&wanted, &input, &mut h1, &mut h2);
        let last = h1[0][0][BLOCK - 1];
        wanted[0] = false;
        filter.process(&wanted, &input, &mut h1, &mut h2);
        assert!(h1[0][0][0] > 0.0 && h1[0][0][0] < last);
        filter.process(&wanted, &input, &mut h1, &mut h2);
        assert!(h1[0][0].iter().all(|&v| v == 0.0));
    }

    #[test]
    fn a_source_that_runs_again_starts_from_a_cleared_state() {
        let mut fresh = HighPass::new(48_000.0);
        let mut reused = HighPass::new(48_000.0);
        let mut input: Box<Bands> = Box::new([[[0.0; BLOCK]; 2]; NUM_SOURCES]);
        let mut h1 = input.clone();
        let mut h2 = input.clone();
        let (mut want, idle) = ([false; NUM_SOURCES], [false; NUM_SOURCES]);
        want[0] = true;

        input[0][0].fill(1.0);
        reused.process(&want, &input, &mut h1, &mut h2);
        reused.process(&idle, &input, &mut h1, &mut h2);
        reused.process(&idle, &input, &mut h1, &mut h2);

        input[0][0].fill(-0.5);
        reused.process(&want, &input, &mut h1, &mut h2);
        let got = h2[0][0];
        fresh.process(&want, &input, &mut h1, &mut h2);
        assert_eq!(got, h2[0][0]);
    }
}
