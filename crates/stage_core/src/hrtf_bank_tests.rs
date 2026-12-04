use crate::hrtf::{embedded, Ear};
use crate::hrtf_bank::HrtfBank;
use crate::minphase::{itd_samples, Fft};
use std::sync::Arc;

const EARS: [Ear; 2] = [Ear::Left, Ear::Right];

#[test]
fn native_rate_keeps_the_stored_pairs_and_itd_behind_the_pre_delay() {
    let set = embedded();
    let bank = HrtfBank::new(set, 48_000.0, None);
    let d = bank.pre_delay();
    assert_eq!(d, 16);
    for dir in (0..set.direction_count()).step_by(37) {
        for ear in EARS {
            let ir = bank.impulse_response(dir, ear);
            assert!(ir[..d].iter().all(|v| v.abs() < 1e-5));
            for (got, want) in ir[d..].iter().zip(set.hrir(dir, ear)) {
                assert!((got - f64::from(*want)).abs() < 1e-5, "dir {dir}");
            }
            assert!(ir[d + set.taps..].iter().all(|v| v.abs() < 1e-5));
        }
        let want = set.itd(dir) * 48_000.0;
        assert!((bank.itd_samples(dir) - want).abs() < 1e-4);
    }
}

#[test]
fn pre_delay_is_the_same_time_at_every_rate() {
    let set = embedded();
    assert_eq!(HrtfBank::new(set, 96_000.0, None).pre_delay(), 32);
    assert_eq!(HrtfBank::new(set, 44_100.0, None).pre_delay(), 15);
}

#[test]
fn delay_law_blend_spans_the_two_corner_frequencies() {
    let set = embedded();
    let bank = HrtfBank::new(set, 48_000.0, None);
    let hz = |k: usize| k as f32 * 48_000.0 / bank.n_fft() as f32;
    let (blend, range) = (bank.rounding_blend(), bank.blend_bins());
    assert!(blend[..range.start].iter().all(|&b| b == 0.0));
    assert!(blend[range.end..].iter().all(|&b| b == 1.0));
    assert!(hz(range.start) > 1500.0 && hz(range.start - 1) <= 1500.0);
    assert!(hz(range.end) >= 6000.0 && hz(range.end - 1) < 6000.0);
    assert!(blend[range].windows(2).all(|w| w[1] > w[0]));
}

#[test]
fn max_taps_shortens_responses_and_fades_the_end() {
    let set = embedded();
    let bank = HrtfBank::new(set, 48_000.0, Some(88));
    let d = bank.pre_delay();
    for dir in (0..set.direction_count()).step_by(101) {
        for ear in EARS {
            let ir = bank.impulse_response(dir, ear);
            assert!(ir[d + 88..].iter().all(|v| v.abs() < 1e-5));
            let stored = f64::from(set.hrir(dir, ear)[87]);
            assert!(ir[d + 87].abs() <= stored.abs() * 0.01 + 1e-6);
        }
    }
}

/// Interaural lag in seconds of the pair plus the delay the bank applies on top.
fn total_lag_s(bank: &HrtfBank, dir: usize, fft: &Fft) -> f64 {
    let fs = f64::from(bank.sample_rate());
    let l = bank.impulse_response(dir, Ear::Left);
    let r = bank.impulse_response(dir, Ear::Right);
    let max_lag = (1.5e-3 * fs).round() as usize;
    let pair = itd_samples(&l, &r, fs, fft, 750.0, 1500.0, max_lag);
    (pair + f64::from(bank.itd_samples(dir))) / fs
}

fn check_lag_matches_native(rate: f32) {
    let set = embedded();
    let native = HrtfBank::new(set, 48_000.0, None);
    let bank = HrtfBank::new(set, rate, None);
    let fft = Fft::new(4096);
    let worst = (0..set.direction_count())
        .map(|d| ((total_lag_s(&bank, d, &fft) - total_lag_s(&native, d, &fft)) * 48_000.0).abs())
        .fold(0.0, f64::max);
    println!("{rate} Hz: worst lag error {worst:.3} samples at 48 kHz");
    assert!(worst < 0.5, "{rate} Hz: {worst}");
}

#[test]
fn rebuilt_pairs_keep_the_interaural_lag_at_44_1_khz() {
    check_lag_matches_native(44_100.0);
}

#[test]
fn rebuilt_pairs_keep_the_interaural_lag_at_96_khz() {
    check_lag_matches_native(96_000.0);
}

fn third_octave_db(ir: &[f64], fs: f64, fft: &Fft) -> Vec<f64> {
    let spec = fft.spectrum(ir);
    let mut centre = 100.0;
    let mut out = Vec::new();
    while centre * 2f64.powf(1.0 / 6.0) < 20_000.0 {
        let (lo, hi) = (
            centre * 2f64.powf(-1.0 / 6.0),
            centre * 2f64.powf(1.0 / 6.0),
        );
        let (mut p, mut n) = (0.0, 0);
        for (k, v) in spec.iter().enumerate().take(fft.n / 2) {
            let f = k as f64 * fs / fft.n as f64;
            if f >= lo && f < hi {
                p += v.norm_sqr();
                n += 1;
            }
        }
        out.push(10.0 * (p / n as f64).log10());
        centre *= 2f64.powf(1.0 / 3.0);
    }
    out
}

#[test]
fn rebuilt_responses_keep_the_third_octave_magnitude() {
    let set = embedded();
    let fft = Fft::new(4096);
    for rate in [44_100.0f32, 96_000.0] {
        let bank = HrtfBank::new(set, rate, None);
        let mut worst: f64 = 0.0;
        for dir in [0, 100, 793, 811, 829, 1081, 1300, 1585] {
            for ear in EARS {
                let stored: Vec<f64> = set.hrir(dir, ear).iter().map(|&v| f64::from(v)).collect();
                let want = third_octave_db(&stored, 48_000.0, &fft);
                let got = third_octave_db(&bank.impulse_response(dir, ear), f64::from(rate), &fft);
                for (g, w) in got.iter().zip(&want) {
                    worst = worst.max((g - w).abs());
                }
            }
        }
        println!("{rate} Hz: worst 1/3-octave error {worst:.2} dB");
        assert!(worst < 1.0, "{rate} Hz: {worst} dB");
    }
}

#[test]
fn shared_banks_are_cached_per_sample_rate() {
    let a = HrtfBank::shared(48_000.0);
    assert!(Arc::ptr_eq(&a, &HrtfBank::shared(48_000.0)));
    assert!(!Arc::ptr_eq(&a, &HrtfBank::shared(44_100.0)));
    assert_eq!(HrtfBank::shared(44_100.0).sample_rate(), 44_100.0);
}
