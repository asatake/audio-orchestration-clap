use crate::directivity::{CORNER_HZ, MAX_ATTENUATION_DB};
use crate::engine::{Engine, BLOCK};
use crate::hrtf_bank::HrtfBank;
use crate::scene::{Listener, Scene, Source, NUM_LISTENERS};
use crate::test_util::noise;
use std::f32::consts::TAU;

const FS: f32 = 48_000.0;

fn engine() -> Engine {
    Engine::new(HrtfBank::shared(FS))
}

/// Source 0 at (0, 4) facing -y.
fn horn(yaw_deg: f32, dir: f32) -> Source {
    Source {
        on: true,
        x: 0.0,
        y: 4.0,
        w: 1.5,
        yaw_deg,
        dir,
        ..Source::default()
    }
}

/// Listener 0 renders in stereo and listener 1 in binaural, both at `(x, y)`.
fn scene_of(src: Source, x: f32, y: f32) -> Scene {
    let mut scene = Scene::default();
    scene.sources[0] = src;
    for (l, binaural) in [false, true].into_iter().enumerate() {
        scene.listeners[l] = Listener {
            on: true,
            x,
            y,
            binaural,
            ..Listener::default()
        };
    }
    scene
}

type Out = [Vec<f32>; 2 * NUM_LISTENERS];

/// Plays `block_input(b)` on both channels of source 0 for `blocks` internal blocks, with the
/// scene chosen per block.
fn play(
    blocks: usize,
    scene_at: impl Fn(usize) -> Scene,
    block_input: impl Fn(usize) -> Vec<f32>,
) -> Out {
    let mut engine = engine();
    let mut out: Out = std::array::from_fn(|_| Vec::new());
    for b in 0..blocks {
        let x = block_input(b);
        let mut bufs: Out = std::array::from_fn(|_| vec![0.0; BLOCK]);
        let [a, c, d, e, f, g] = &mut bufs;
        let mut outs = [
            [&mut a[..], &mut c[..]],
            [&mut d[..], &mut e[..]],
            [&mut f[..], &mut g[..]],
        ];
        engine.process(&scene_at(b), &[[&x[..], &x[..]]], &mut outs, BLOCK);
        for (o, b) in out.iter_mut().zip(&bufs) {
            o.extend_from_slice(b);
        }
    }
    out
}

fn sine(hz: f32) -> impl Fn(usize) -> Vec<f32> {
    move |b| {
        (0..BLOCK)
            .map(|i| 0.5 * (TAU * hz / FS * (b * BLOCK + i) as f32).sin())
            .collect()
    }
}

const WARMUP_BLOCKS: usize = 20;
/// 0.4 s: a whole number of cycles for every test frequency, so levels compare exactly.
const WINDOW_BLOCKS: usize = 150;

/// Steady-state RMS of stereo (listener 0) and binaural (listener 1), both channels pooled.
fn levels(scene: &Scene, hz: f32) -> [f32; 2] {
    let out = play(WARMUP_BLOCKS + WINDOW_BLOCKS, |_| scene.clone(), sine(hz));
    let rms = |l: usize| {
        let sum: f32 = out[2 * l..2 * l + 2]
            .iter()
            .flat_map(|ch| &ch[WARMUP_BLOCKS * BLOCK..])
            .map(|v| v * v)
            .sum();
        (sum / (2 * WINDOW_BLOCKS * BLOCK) as f32).sqrt()
    };
    [rms(0), rms(1)]
}

fn db(ratio: f32) -> f32 {
    20.0 * ratio.log10()
}

/// |S(√h)²| in dB at `hz` for an attenuation of `a_db`, from the filter's definition.
fn predicted_db(hz: f32, a_db: f32) -> f32 {
    use rustfft::num_complex::Complex;
    use std::f64::consts::PI;
    let g = 10f64.powf(-f64::from(a_db) / 40.0);
    let k = (PI * f64::from(CORNER_HZ) / f64::from(FS)).tan();
    let z1 = Complex::from_polar(1.0, -2.0 * PI * f64::from(hz) / f64::from(FS));
    let t = (1.0 - z1) / ((1.0 + k) + (k - 1.0) * z1);
    let s = 1.0 + 2.0 * (g - 1.0) * t + (g - 1.0) * (g - 1.0) * t * t;
    (20.0 * s.norm().log10()) as f32
}

/// (x, y) of a listener `beta` degrees off the axis of `horn(0, _)`, 8 m from the mouth.
fn listener_at(beta_deg: f32) -> (f32, f32) {
    let b = beta_deg.to_radians();
    (8.0 * b.sin(), 4.0 - 8.0 * b.cos())
}

const FREQS: [f32; 6] = [100.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

#[test]
fn on_axis_output_equals_the_output_without_directivity() {
    let inputs = |b: usize| noise(7 + b as u32, BLOCK);
    let cases = [
        // Default scene: yaw 0, listener on the -y side.
        (0.0, (0.0, -4.0)),
        // Yaw 90 turns the mouth towards -x.
        (90.0, (-8.0, 4.0)),
        // Listener at the mouth centre.
        (180.0, (0.0, 4.0)),
    ];
    for (yaw, (x, y)) in cases {
        let plain = play(12, |_| scene_of(horn(yaw, 0.0), x, y), inputs);
        let shaped = play(12, |_| scene_of(horn(yaw, 1.0), x, y), inputs);
        assert!(plain.iter().flatten().all(|v| v.is_finite()));
        assert!(plain[0].iter().any(|&v| v != 0.0));
        assert!(plain[2].iter().any(|&v| v != 0.0));
        assert_eq!(shaped, plain, "yaw {yaw}");
    }
}

#[test]
fn turning_the_horn_away_changes_the_output() {
    let inputs = |b: usize| noise(7 + b as u32, BLOCK);
    let (x, y) = (0.0, -4.0);
    let plain = play(12, |_| scene_of(horn(180.0, 0.0), x, y), inputs);
    let shaped = play(12, |_| scene_of(horn(180.0, 1.0), x, y), inputs);
    assert_ne!(shaped[0], plain[0]);
    assert_ne!(shaped[2], plain[2]);
}

#[test]
fn off_axis_keeps_lows_and_cuts_highs_as_the_shelf_predicts() {
    for beta in [45.0, 90.0, 180.0] {
        let (x, y) = listener_at(beta);
        let a_db = MAX_ATTENUATION_DB * (1.0 - f32::cos(beta.to_radians())) / 2.0;
        let mut previous = [f32::INFINITY; 2];
        for hz in FREQS {
            let base = levels(&scene_of(horn(0.0, 0.0), x, y), hz);
            let shaped = levels(&scene_of(horn(0.0, 1.0), x, y), hz);
            let expect = predicted_db(hz, a_db);
            for (mode, name) in ["stereo", "binaural"].iter().enumerate() {
                let change = db(shaped[mode] / base[mode]);
                assert!(
                    (change - expect).abs() < 0.25,
                    "{name} beta {beta} at {hz} Hz: {change} dB, expected {expect} dB"
                );
                assert!(
                    change <= previous[mode] + 0.05,
                    "{name} beta {beta} at {hz} Hz is not monotonic"
                );
                previous[mode] = change;
                if hz == 100.0 {
                    assert!(
                        change.abs() < 0.5,
                        "{name} beta {beta}: {change} dB at 100 Hz"
                    );
                }
            }
        }
    }
}

#[test]
fn highest_frequencies_lose_nearly_the_full_attenuation_straight_behind() {
    let (x, y) = listener_at(180.0);
    let base = levels(&scene_of(horn(0.0, 0.0), x, y), 16_000.0);
    let shaped = levels(&scene_of(horn(0.0, 1.0), x, y), 16_000.0);
    for mode in 0..2 {
        let change = db(shaped[mode] / base[mode]);
        assert!(change < -19.0 && change > -20.1, "{change} dB");
    }
}

#[test]
fn output_does_not_depend_on_host_block_size_with_directivity() {
    let scene = scene_of(horn(150.0, 0.8), 3.0, -2.0);
    let len = 1000;
    let a = noise(1, len);
    let b = noise(2, len);
    let run = |chunk: usize| {
        let mut engine = engine();
        let mut out: Out = std::array::from_fn(|_| vec![0.0; len]);
        let mut start = 0;
        while start < len {
            let end = (start + chunk).min(len);
            let [o0, o1, o2, o3, o4, o5] = &mut out;
            let mut outs = [
                [&mut o0[start..end], &mut o1[start..end]],
                [&mut o2[start..end], &mut o3[start..end]],
                [&mut o4[start..end], &mut o5[start..end]],
            ];
            engine.process(
                &scene,
                &[[&a[start..end], &b[start..end]]],
                &mut outs,
                end - start,
            );
            start = end;
        }
        out
    };
    let reference = run(len);
    assert!(reference[0].iter().any(|&v| v != 0.0));
    for chunk in [1, 37, 128, 300] {
        assert_eq!(run(chunk), reference, "chunk size {chunk}");
    }
}

fn max_step(out: &Out, listener: usize, from_block: usize) -> f32 {
    out[2 * listener..2 * listener + 2]
        .iter()
        .flat_map(|ch| {
            ch[from_block * BLOCK..]
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
        })
        .fold(0.0, f32::max)
}

#[test]
fn turning_the_horn_during_playback_does_not_click() {
    const BLOCKS: usize = 40;
    let hz = 4000.0;
    let turning = play(
        BLOCKS,
        |b| scene_of(horn(6.0 * b as f32, 1.0), 0.0, -4.0),
        sine(hz),
    );
    // The loudest held pose bounds the slope a sine of this frequency can have.
    let steady = [0.0, 90.0, 180.0].map(|yaw| {
        let held = play(BLOCKS, |_| scene_of(horn(yaw, 1.0), 0.0, -4.0), sine(hz));
        [max_step(&held, 0, 6), max_step(&held, 1, 6)]
    });
    for (listener, name) in ["stereo", "binaural"].iter().enumerate() {
        let worst = max_step(&turning, listener, 3);
        let limit = 1.5 * steady.iter().map(|s| s[listener]).fold(0.0, f32::max);
        assert!(
            worst <= limit,
            "{name}: largest step {worst} against {limit}"
        );
    }
}

#[test]
fn changing_only_the_directivity_during_playback_does_not_click() {
    const BLOCKS: usize = 40;
    let hz = 4000.0;
    let fading = play(
        BLOCKS,
        |b| scene_of(horn(180.0, (b as f32 / 30.0).min(1.0)), 0.0, -4.0),
        sine(hz),
    );
    let held = play(BLOCKS, |_| scene_of(horn(180.0, 0.0), 0.0, -4.0), sine(hz));
    for (listener, name) in ["stereo", "binaural"].iter().enumerate() {
        let worst = max_step(&fading, listener, 3);
        let limit = 1.5 * max_step(&held, listener, 6);
        assert!(
            worst <= limit,
            "{name}: largest step {worst} against {limit}"
        );
    }
}

#[test]
fn listener_at_the_mouth_centre_stays_finite() {
    let scene = scene_of(horn(180.0, 1.0), 0.0, 4.0);
    let out = play(10, |_| scene.clone(), |b| noise(b as u32, BLOCK));
    assert!(out.iter().flatten().all(|v| v.is_finite()));
}
