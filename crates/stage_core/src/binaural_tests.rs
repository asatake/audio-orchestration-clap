use crate::binaural::BinauralRenderer;
use crate::engine::BLOCK;
use crate::hrtf::{embedded, Ear, HrtfSet};
use crate::hrtf_bank::HrtfBank;
use crate::minphase::{itd_samples, Fft};
use crate::scene::{compute_binaural, Listener, Scene, Source, NUM_LISTENERS, NUM_SOURCES};
use crate::test_util::noise;
use rustfft::num_complex::Complex;
use std::sync::Arc;

fn scene_with(src: Source, yaw: f32) -> Scene {
    let mut scene = Scene::default();
    scene.sources[0] = Source { on: true, ..src };
    scene.listeners[0] = Listener {
        on: true,
        binaural: true,
        yaw_deg: yaw,
        ..Listener::default()
    };
    scene
}

/// Renders listener 0 for a static scene. `left` feeds input L, `right` input R of source 0.
fn render(scene: &Scene, left: &[f32], right: &[f32]) -> [Vec<f32>; 2] {
    let bank = Arc::new(HrtfBank::new(embedded(), 48_000.0, None));
    let mut renderer = BinauralRenderer::new(bank);
    let targets = compute_binaural(scene);
    let mut out_l = Vec::new();
    let mut out_r = Vec::new();
    let silence = [[[0.0; BLOCK]; 2]; NUM_SOURCES];
    for (l, r) in left
        .as_chunks::<BLOCK>()
        .0
        .iter()
        .zip(right.as_chunks::<BLOCK>().0)
    {
        let mut input = Box::new([[[0.0; BLOCK]; 2]; NUM_SOURCES]);
        input[0][0].copy_from_slice(l);
        input[0][1].copy_from_slice(r);
        let mut output = [[[0.0; BLOCK]; 2]; NUM_LISTENERS];
        renderer.render_block(&targets, &input, [&silence, &silence], &mut output);
        out_l.extend_from_slice(&output[0][0]);
        out_r.extend_from_slice(&output[0][1]);
    }
    [out_l, out_r]
}

fn grid_direction(set: &HrtfSet, az: f32, el: f32) -> usize {
    let (dir, w) = set
        .weights(az, el)
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    assert!(w > 0.999, "({az}, {el}) is not on the grid");
    dir
}

/// Extra advance of the reference, so the ideal delay's pre-ringing at negative time stays
/// inside it instead of being cut off. The renderer's output is compared `PRE_DELAY` samples in.
const PRE_DELAY: usize = 256;

/// The pre-delay `HrtfBank` builds into every filter at 48 kHz.
const BANK_DELAY: f64 = 16.0;

/// Interaural delay law: exact below 1.5 kHz, whole samples above 6 kHz, raised cosine between.
fn delay_law(tau: f64, hz: f64) -> f64 {
    let t = ((hz - 1500.0) / (6000.0 - 1500.0)).clamp(0.0, 1.0);
    let blend = 0.5 * (1.0 - (std::f64::consts::PI * t).cos());
    tau + (tau.round() - tau) * blend
}

/// Both ears' responses of a grid direction with the stored ITD applied under `delay_law` and
/// the bank's pre-delay, on a long FFT so no wrap-around enters the reference.
fn reference_irs(set: &HrtfSet, dir: usize) -> [Vec<f64>; 2] {
    const N: usize = 16_384;
    let fft = Fft::new(N);
    let fs = f64::from(set.sample_rate);
    let tau = f64::from(set.itd(dir)) * fs;
    [Ear::Left, Ear::Right].map(|ear| {
        let ir: Vec<f64> = set.hrir(dir, ear).iter().map(|&v| f64::from(v)).collect();
        let lags = (ear == Ear::Right && tau > 0.0) || (ear == Ear::Left && tau < 0.0);
        let mut spec = fft.spectrum(&ir);
        for (k, v) in spec.iter_mut().enumerate() {
            let bin = if k <= N / 2 {
                k as f64
            } else {
                k as f64 - N as f64
            };
            let hz = bin.abs() * fs / N as f64;
            let delay =
                PRE_DELAY as f64 + BANK_DELAY + if lags { delay_law(tau.abs(), hz) } else { 0.0 };
            *v *= Complex::from_polar(1.0, -std::f64::consts::TAU * bin * delay / N as f64);
        }
        fft.inverse(&mut spec);
        spec.iter()
            .take(PRE_DELAY + 16 + 1024)
            .map(|c| c.re)
            .collect()
    })
}

fn convolve(x: &[f32], h: &[f64]) -> Vec<f64> {
    (0..x.len())
        .map(|n| {
            h.iter()
                .take(n + 1)
                .enumerate()
                .map(|(k, hk)| hk * f64::from(x[n - k]))
                .sum()
        })
        .collect()
}

fn error_db(got: &[f32], want: &[f64]) -> f64 {
    let err: f64 = got
        .iter()
        .zip(want)
        .map(|(&g, w)| (f64::from(g) - w).powi(2))
        .sum();
    let sig: f64 = want.iter().map(|w| w * w).sum();
    10.0 * (err / sig).log10()
}

#[test]
fn matches_time_domain_convolution_with_fractional_itd() {
    let set = embedded();
    let ring = set
        .ring_elevations_deg
        .iter()
        .copied()
        .min_by(|a, b| (a - 30.0).abs().total_cmp(&(b - 30.0).abs()))
        .unwrap();
    let (sin_e, cos_e) = ring.to_radians().sin_cos();
    let at = |x: f32, y: f32, z: f32, yaw_deg: f32| Source {
        x,
        y,
        z,
        w: 0.5,
        yaw_deg,
        ..Source::default()
    };
    // Each source's left endpoint sits exactly on a measured direction.
    let cases = [
        ("front", at(0.25, 5.0, 0.0, 0.0), 0.0),
        ("right", at(5.0, -0.25, 0.0, 90.0), 0.0),
        ("behind", at(0.25, -5.0, 0.0, 0.0), 0.0),
        ("above front", at(0.25, 5.0 * cos_e, 5.0 * sin_e, 0.0), 0.0),
        ("front, listener turned", at(5.25, 0.0, 0.0, 0.0), 90.0),
        ("right, listener turned", at(0.25, -5.0, 0.0, 0.0), 90.0),
    ];

    let mut worst = f64::NEG_INFINITY;
    let input = noise(11, 40 * BLOCK);
    let silence = vec![0.0; input.len()];
    for (name, src, yaw) in cases {
        let scene = scene_with(src, yaw);
        let cell = compute_binaural(&scene)[0][0].unwrap();
        assert!((cell.gain - 1.0).abs() < 1e-6, "{name}");
        let (az, el) = cell.dirs[0];
        let dir = grid_direction(set, az, el);

        let out = render(&scene, &input, &silence);
        let irs = reference_irs(set, dir);
        for (ear, ir) in irs.iter().enumerate() {
            let want = convolve(&input, ir);
            let err = error_db(&out[ear][..input.len() - PRE_DELAY], &want[PRE_DELAY..]);
            println!("{name} ear {ear}: {err:.1} dB");
            worst = worst.max(err);
        }
    }
    assert!(worst <= -50.0, "worst error {worst:.1} dB");
}

#[test]
fn low_frequency_interaural_lag_is_the_stored_model_with_fractional_itd() {
    let set = embedded();
    let fft = Fft::new(16_384);
    let to_f64 = |x: &[f32]| x.iter().map(|&v| f64::from(v)).collect::<Vec<_>>();
    let input = noise(12, 64 * BLOCK);
    for (name, src, az) in [
        (
            "right",
            Source {
                x: 5.0,
                w: 0.0,
                ..Source::default()
            },
            90.0,
        ),
        (
            "front",
            Source {
                y: 5.0,
                w: 0.0,
                ..Source::default()
            },
            0.0,
        ),
    ] {
        let [l, r] = render(&scene_with(src, 0.0), &input, &input);
        let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
        if az == 90.0 {
            assert!(energy(&r) > 1.5 * energy(&l), "{name}");
        }
        let measured = itd_samples(&to_f64(&l), &to_f64(&r), 48_000.0, &fft, 750.0, 1500.0, 72);

        let dir = grid_direction(set, az, 0.0);
        let tau = f64::from(set.itd(dir)) * 48_000.0;
        assert!(
            tau.fract().abs() > 0.2,
            "{name}: tau {tau} is not fractional"
        );
        let stored = [Ear::Left, Ear::Right].map(|ear| {
            set.hrir(dir, ear)
                .iter()
                .map(|&v| f64::from(v))
                .collect::<Vec<_>>()
        });
        let expected = itd_samples(&stored[0], &stored[1], 48_000.0, &fft, 750.0, 1500.0, 72) + tau;
        assert!(
            (measured - expected).abs() < 0.25,
            "{name}: {measured} vs {expected}"
        );
    }
}

#[test]
fn no_targets_render_nothing() {
    let silence = vec![0.0; 4 * BLOCK];
    let noisy = noise(13, 4 * BLOCK);
    let [l, r] = render(&Scene::default(), &noisy, &silence);
    assert!(l.iter().chain(&r).all(|&v| v == 0.0));
}
