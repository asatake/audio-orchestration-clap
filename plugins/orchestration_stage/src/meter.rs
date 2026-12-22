//! Per-source input level, handed from the audio thread to the editor without locks.

use stage_core::{Scene, NUM_SOURCES};
use std::sync::atomic::{AtomicU32, Ordering};

/// Floor of the glow scale: this level and anything below shows no light.
const FLOOR_DB: f32 = -60.0;
const ATTACK_S: f32 = 0.015;
const RELEASE_S: f32 = 0.28;
/// A long pause (window hidden, debugger) must not turn into one huge smoothing step.
const MAX_DT_S: f32 = 0.1;
/// Below this the glow is invisible; snapping to 0 lets the repaint-driven decay end.
const SNAP_TO_ZERO: f32 = 1e-3;

/// Peaks accumulated since the editor last took them.
pub struct SourceMeters {
    /// Bit patterns of non-negative finite `f32` order like the values, so `fetch_max` on the
    /// bits is a max on the peaks.
    peaks: [AtomicU32; NUM_SOURCES],
}

impl Default for SourceMeters {
    fn default() -> Self {
        Self {
            peaks: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }
}

impl SourceMeters {
    /// Audio thread. Non-finite, zero and negative peaks are ignored.
    pub fn record(&self, i: usize, peak: f32) {
        if peak.is_finite() && peak > 0.0 {
            self.peaks[i].fetch_max(peak.to_bits(), Ordering::Relaxed);
        }
    }

    /// Editor. The largest peak since the previous take; resets it.
    pub fn take(&self, i: usize) -> f32 {
        f32::from_bits(self.peaks[i].swap(0, Ordering::Relaxed))
    }

    pub fn clear(&self) {
        for p in &self.peaks {
            p.store(0, Ordering::Relaxed);
        }
    }
}

/// Largest finite magnitude in the first `samples` samples.
fn peak_of(channel: &[f32], samples: usize) -> f32 {
    channel
        .iter()
        .take(samples)
        .filter(|s| s.is_finite())
        .fold(0.0, |m, s| m.max(s.abs()))
}

/// Records each audible source's input peak times its linear gain. Taken before distance,
/// listener rendering and master gain. Returns whether any source had signal, so the caller can
/// wake the editor.
pub fn block_peaks(
    scene: &Scene,
    inputs: &[[&[f32]; 2]; NUM_SOURCES],
    samples: usize,
    meters: &SourceMeters,
) -> bool {
    let mut any = false;
    for (i, (source, input)) in scene.sources.iter().zip(inputs).enumerate() {
        if !source.on {
            continue;
        }
        let peak = peak_of(input[0], samples).max(peak_of(input[1], samples));
        if peak > 0.0 {
            meters.record(i, peak * 10f32.powf(source.gain_db / 20.0));
            any = true;
        }
    }
    any
}

/// Glow level 0..1 of a linear peak.
pub fn level_from_peak(peak: f32) -> f32 {
    if peak.is_nan() || peak <= 0.0 {
        return 0.0;
    }
    ((20.0 * peak.log10() - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0)
}

/// Attack/release smoothing of the glow on the editor's own clock, so the light also fades
/// when the host stops calling `process`.
#[derive(Clone, Debug)]
pub struct GlowSmoother {
    levels: [f32; NUM_SOURCES],
}

impl Default for GlowSmoother {
    fn default() -> Self {
        Self {
            levels: [0.0; NUM_SOURCES],
        }
    }
}

impl GlowSmoother {
    pub fn reset(&mut self) {
        self.levels = [0.0; NUM_SOURCES];
    }

    pub fn levels(&self) -> &[f32; NUM_SOURCES] {
        &self.levels
    }

    /// Advances by `dt` seconds toward the levels of `peaks`; sources not in `audible` go dark
    /// at once.
    pub fn step(&mut self, dt: f32, peaks: &[f32; NUM_SOURCES], audible: &[bool; NUM_SOURCES]) {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MAX_DT_S)
        } else {
            0.0
        };
        for ((level, &peak), &on) in self.levels.iter_mut().zip(peaks).zip(audible) {
            if !on {
                *level = 0.0;
                continue;
            }
            let target = level_from_peak(peak);
            let tau = if target > *level { ATTACK_S } else { RELEASE_S };
            *level += (target - *level) * (1.0 - (-dt / tau).exp());
            if *level < SNAP_TO_ZERO && target == 0.0 {
                *level = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SILENCE: &[f32] = &[];

    fn scene_with(on: &[usize], gain_db: f32) -> Scene {
        let mut s = Scene::default();
        for &i in on {
            s.sources[i].on = true;
            s.sources[i].gain_db = gain_db;
        }
        s
    }

    #[test]
    fn record_keeps_the_maximum_across_calls() {
        let m = SourceMeters::default();
        m.record(2, 0.3);
        m.record(2, 0.9);
        m.record(2, 0.5);
        assert_eq!(m.take(2), 0.9);
    }

    #[test]
    fn record_ignores_non_finite_and_non_positive() {
        let m = SourceMeters::default();
        m.record(0, 0.25);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0] {
            m.record(0, bad);
        }
        assert_eq!(m.take(0), 0.25);
    }

    #[test]
    fn take_returns_and_zeroes() {
        let m = SourceMeters::default();
        m.record(1, 0.5);
        assert_eq!(m.take(1), 0.5);
        assert_eq!(m.take(1), 0.0);
    }

    #[test]
    fn clear_drops_every_slot() {
        let m = SourceMeters::default();
        m.record(0, 0.5);
        m.record(NUM_SOURCES - 1, 0.5);
        m.clear();
        assert_eq!(m.take(0), 0.0);
        assert_eq!(m.take(NUM_SOURCES - 1), 0.0);
    }

    #[test]
    fn peak_skips_non_finite_and_respects_samples() {
        assert_eq!(peak_of(&[0.1, f32::NAN, -0.4, f32::INFINITY, 0.2], 5), 0.4);
        assert_eq!(peak_of(&[0.1, 0.2, 0.9], 2), 0.2);
        assert_eq!(peak_of(&[0.1], 100), 0.1);
        assert_eq!(peak_of(SILENCE, 8), 0.0);
        assert_eq!(peak_of(&[0.5], 0), 0.0);
    }

    #[test]
    fn block_peaks_takes_the_louder_channel_and_applies_linear_gain() {
        let scene = scene_with(&[0], -6.0);
        let l = [0.1, -0.2];
        let r = [0.8, 0.0];
        let mut inputs = [[SILENCE; 2]; NUM_SOURCES];
        inputs[0] = [&l, &r];
        let m = SourceMeters::default();
        block_peaks(&scene, &inputs, 2, &m);
        let expected = 0.8 * 10f32.powf(-6.0 / 20.0);
        assert!((m.take(0) - expected).abs() < 1e-6);
    }

    #[test]
    fn block_peaks_handles_mono_missing_and_empty_ports() {
        let scene = scene_with(&[0, 1, 2], 0.0);
        let mono = [0.5, 0.25];
        let mut inputs = [[SILENCE; 2]; NUM_SOURCES];
        inputs[0] = [&mono, &mono];
        inputs[1] = [&mono, SILENCE];
        let m = SourceMeters::default();
        assert!(block_peaks(&scene, &inputs, 2, &m));
        assert_eq!(m.take(0), 0.5);
        assert_eq!(m.take(1), 0.5);
        assert_eq!(m.take(2), 0.0);
        assert!(!block_peaks(&scene, &inputs, 0, &m));
        assert_eq!(m.take(0), 0.0);
    }

    #[test]
    fn block_peaks_ignores_disabled_sources_and_samples_past_the_block() {
        let mut scene = scene_with(&[0, 1], 0.0);
        scene.sources[1].on = false;
        let loud = [0.1, 0.9];
        let mut inputs = [[SILENCE; 2]; NUM_SOURCES];
        inputs[0] = [&loud, &loud];
        inputs[1] = [&loud, &loud];
        let m = SourceMeters::default();
        block_peaks(&scene, &inputs, 1, &m);
        assert_eq!(m.take(0), 0.1);
        assert_eq!(m.take(1), 0.0);
    }

    #[test]
    fn level_maps_minus_60_to_0_dbfs_onto_unit_range() {
        assert_eq!(level_from_peak(0.0), 0.0);
        assert_eq!(level_from_peak(f32::NAN), 0.0);
        assert_eq!(level_from_peak(1e-4), 0.0);
        assert_eq!(level_from_peak(4.0), 1.0);
        assert!((level_from_peak(0.1) - 2.0 / 3.0).abs() < 1e-4);
    }

    fn enabled() -> [bool; NUM_SOURCES] {
        [true; NUM_SOURCES]
    }

    fn peaks(v: f32) -> [f32; NUM_SOURCES] {
        [v; NUM_SOURCES]
    }

    #[test]
    fn attack_reaches_63_percent_in_one_time_constant() {
        let mut s = GlowSmoother::default();
        for _ in 0..15 {
            s.step(0.001, &peaks(1.0), &enabled());
        }
        let v = s.levels()[0];
        assert!((v - 0.632).abs() < 0.02, "{v}");
    }

    #[test]
    fn release_falls_below_threshold_within_a_second_and_a_half() {
        let mut s = GlowSmoother::default();
        for _ in 0..50 {
            s.step(0.01, &peaks(1.0), &enabled());
        }
        assert!(s.levels()[0] > 0.99);
        for _ in 0..150 {
            s.step(0.01, &peaks(0.0), &enabled());
        }
        assert!(s.levels()[0] < 0.01, "{}", s.levels()[0]);
    }

    #[test]
    fn silence_from_zero_stays_exactly_zero() {
        let mut s = GlowSmoother::default();
        s.step(0.033, &peaks(0.0), &enabled());
        assert_eq!(s.levels()[0], 0.0);
    }

    #[test]
    fn decay_ends_at_exactly_zero() {
        let mut s = GlowSmoother::default();
        s.step(0.1, &peaks(1.0), &enabled());
        for _ in 0..200 {
            s.step(0.1, &peaks(0.0), &enabled());
        }
        assert_eq!(s.levels()[0], 0.0);
    }

    #[test]
    fn dt_is_clamped() {
        let mut a = GlowSmoother::default();
        let mut b = GlowSmoother::default();
        a.step(60.0, &peaks(0.01), &enabled());
        b.step(MAX_DT_S, &peaks(0.01), &enabled());
        assert_eq!(a.levels()[0], b.levels()[0]);
        let mut c = GlowSmoother::default();
        c.step(f32::NAN, &peaks(1.0), &enabled());
        assert_eq!(c.levels()[0], 0.0);
    }

    #[test]
    fn disabled_sources_go_dark_immediately() {
        let mut s = GlowSmoother::default();
        s.step(0.1, &peaks(1.0), &enabled());
        let mut on = enabled();
        on[3] = false;
        s.step(0.001, &peaks(1.0), &on);
        assert_eq!(s.levels()[3], 0.0);
        assert!(s.levels()[2] > 0.0);
    }
}
