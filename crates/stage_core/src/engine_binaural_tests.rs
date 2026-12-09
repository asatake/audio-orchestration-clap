use crate::engine::{Engine, BLOCK};
use crate::hrtf_bank::HrtfBank;
use crate::scene::{Listener, Scene, Source, NUM_LISTENERS};
use crate::test_util::noise;
use std::f32::consts::TAU;

fn engine() -> Engine {
    Engine::new(HrtfBank::shared(48_000.0))
}

fn mixed_scene() -> Scene {
    let mut scene = Scene::default();
    for (i, (x, y)) in [(-3.0, 4.0), (4.0, 2.0), (1.0, -6.0)]
        .into_iter()
        .enumerate()
    {
        scene.sources[i] = Source {
            on: true,
            x,
            y,
            z: i as f32,
            w: 1.5,
            yaw_deg: 30.0 * i as f32,
            ..Source::default()
        };
    }
    scene.listeners[0] = Listener {
        on: true,
        binaural: true,
        ..Listener::default()
    };
    scene.listeners[1] = Listener {
        on: true,
        x: 5.0,
        ..Listener::default()
    };
    scene.listeners[2] = Listener {
        on: true,
        binaural: true,
        x: -2.0,
        yaw_deg: 70.0,
        ..Listener::default()
    };
    scene
}

type Out = [Vec<f32>; 2 * NUM_LISTENERS];

/// Feeds `inputs` (one stereo pair per source) through `engine` in host chunks of `chunk`.
fn run(
    engine: &mut Engine,
    scene: &Scene,
    inputs: &[[Vec<f32>; 2]],
    chunk: usize,
    prefill: f32,
) -> Out {
    let len = inputs.first().map_or(0, |i| i[0].len());
    let mut out: Out = std::array::from_fn(|_| vec![prefill; len]);
    let mut start = 0;
    while start < len {
        let end = (start + chunk).min(len);
        let ins: Vec<[&[f32]; 2]> = inputs
            .iter()
            .map(|i| [&i[0][start..end], &i[1][start..end]])
            .collect();
        let [a, b, c, d, e, f] = &mut out;
        let mut outs = [
            [&mut a[start..end], &mut b[start..end]],
            [&mut c[start..end], &mut d[start..end]],
            [&mut e[start..end], &mut f[start..end]],
        ];
        engine.process(scene, &ins, &mut outs, end - start);
        start = end;
    }
    out
}

fn noise_inputs(len: usize) -> Vec<[Vec<f32>; 2]> {
    (0..3)
        .map(|s| [noise(20 + s, len), noise(40 + s, len)])
        .collect()
}

#[test]
fn binaural_output_does_not_depend_on_host_block_size() {
    let scene = mixed_scene();
    let inputs = noise_inputs(1000);
    let reference = run(&mut engine(), &scene, &inputs, 1000, 0.0);
    assert!(reference[0].iter().any(|&v| v != 0.0));
    assert!(reference[4].iter().any(|&v| v != 0.0));
    for chunk in [1, 37, 128, 300] {
        let out = run(&mut engine(), &scene, &inputs, chunk, 0.0);
        assert_eq!(out, reference, "chunk size {chunk}");
    }
}

#[test]
fn binaural_outputs_are_never_read() {
    let scene = mixed_scene();
    let inputs = noise_inputs(1000);
    let out = run(&mut engine(), &scene, &inputs, 77, f32::NAN);
    assert!(out.iter().flatten().all(|v| v.is_finite()));
}

#[test]
fn binaural_response_starts_at_the_reported_latency() {
    const AT: usize = 5;
    let mut engine = engine();
    let latency = engine.latency_samples() as usize;
    assert_eq!(latency, BLOCK + 16);

    let mut scene = Scene::default();
    scene.sources[0] = Source {
        on: true,
        x: 3.0,
        y: 4.0,
        w: 0.0,
        ..Source::default()
    };
    scene.listeners[0] = Listener {
        on: true,
        binaural: true,
        ..Listener::default()
    };
    scene.listeners[1] = Listener {
        on: true,
        ..Listener::default()
    };
    let mut impulse = vec![0.0f32; 4 * BLOCK];
    impulse[AT] = 1.0;
    let silence = vec![0.0f32; impulse.len()];
    let inputs = vec![[impulse.clone(), impulse], [silence.clone(), silence]];
    let out = run(&mut engine, &scene, &inputs, BLOCK, 0.0);

    for ch in [&out[0], &out[1]] {
        let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
        assert!(energy(&ch[..latency + AT]) < 1e-4 * energy(ch));
    }
    // The stereo listener lines up with the binaural onset.
    let first = |ch: &[f32]| ch.iter().position(|&v| v != 0.0).unwrap();
    assert_eq!(first(&out[2]), latency + AT);
}

/// Stereo output of listener 0 for a sine on source 0, one `process` call per internal block
/// with the scene chosen by `scene_at(block)`.
fn sweep(blocks: usize, scene_at: impl Fn(usize) -> Scene) -> [Vec<f32>; 2] {
    let mut engine = engine();
    let mut out = [Vec::new(), Vec::new()];
    for b in 0..blocks {
        let sine: Vec<f32> = (0..BLOCK)
            .map(|i| 0.5 * (TAU * 440.0 / 48_000.0 * (b * BLOCK + i) as f32).sin())
            .collect();
        let silence = vec![0.0; BLOCK];
        let mut bufs: Out = std::array::from_fn(|_| vec![0.0; BLOCK]);
        let [a, c, d, e, f, g] = &mut bufs;
        let mut outs = [
            [&mut a[..], &mut c[..]],
            [&mut d[..], &mut e[..]],
            [&mut f[..], &mut g[..]],
        ];
        let inputs = [[&sine[..], &sine[..]], [&silence[..], &silence[..]]];
        engine.process(&scene_at(b), &inputs, &mut outs, BLOCK);
        out[0].extend_from_slice(&bufs[0]);
        out[1].extend_from_slice(&bufs[1]);
    }
    out
}

fn max_step(out: &[Vec<f32>; 2], from_block: usize) -> f32 {
    out.iter()
        .flat_map(|ch| {
            ch[from_block * BLOCK..]
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
        })
        .fold(0.0, f32::max)
}

fn scene_of(src: Source, lis: Listener) -> Scene {
    let mut scene = Scene::default();
    scene.sources[0] = src;
    scene.listeners[0] = lis;
    scene
}

const POS_A: Source = Source {
    on: true,
    x: 6.0,
    y: 5.0,
    z: 0.0,
    w: 1.0,
    d: 1.0,
    yaw_deg: 0.0,
    gain_db: 0.0,
    dir: 0.0,
};
const POS_B: Source = Source {
    x: -4.0,
    y: 6.0,
    z: 2.0,
    ..POS_A
};
const BINAURAL: Listener = Listener {
    on: true,
    x: 0.0,
    y: 0.0,
    z: 0.0,
    yaw_deg: 0.0,
    binaural: true,
};
const STEREO: Listener = Listener {
    binaural: false,
    ..BINAURAL
};

/// The largest step of a steadily held pose, so transitions are judged against the signal's
/// own slope rather than an absolute number.
fn steady_step(poses: &[(Source, Listener)]) -> f32 {
    poses
        .iter()
        .map(|&(src, lis)| max_step(&sweep(14, |_| scene_of(src, lis)), 6))
        .fold(0.0, f32::max)
}

fn assert_no_click(out: &[Vec<f32>; 2], steady: f32, what: &str) {
    let worst = max_step(out, 3);
    assert!(
        worst <= 1.5 * steady,
        "{what}: largest step {worst} against steady {steady}"
    );
}

#[test]
fn moving_the_listener_every_block_does_not_click() {
    let yaw = |b: usize| Listener {
        yaw_deg: 3.0 * b as f32,
        ..BINAURAL
    };
    let out = sweep(30, |b| scene_of(POS_A, yaw(b)));
    let steady = steady_step(&[(POS_A, yaw(0)), (POS_A, yaw(15)), (POS_A, yaw(29))]);
    assert_no_click(&out, steady, "yaw sweep");
}

#[test]
fn moving_the_source_every_block_does_not_click() {
    let at = |b: usize| Source {
        x: 6.0 - 0.4 * b as f32,
        y: 5.0 + 0.1 * b as f32,
        ..POS_A
    };
    let out = sweep(30, |b| scene_of(at(b), BINAURAL));
    let steady = steady_step(&[(at(0), BINAURAL), (at(15), BINAURAL), (at(29), BINAURAL)]);
    assert_no_click(&out, steady, "source sweep");
}

#[test]
fn source_switched_off_moved_and_on_again_does_not_click() {
    let out = sweep(30, |b| {
        let src = Source {
            on: !(8..16).contains(&b),
            ..if b < 12 { POS_A } else { POS_B }
        };
        scene_of(src, BINAURAL)
    });
    let steady = steady_step(&[(POS_A, BINAURAL), (POS_B, BINAURAL)]);
    assert_no_click(&out, steady, "off, moved, on");
}

#[test]
fn switching_a_listener_between_stereo_and_binaural_does_not_click() {
    let out = sweep(30, |b| {
        scene_of(
            POS_A,
            if (8..16).contains(&b) {
                BINAURAL
            } else {
                STEREO
            },
        )
    });
    let steady = steady_step(&[(POS_A, STEREO), (POS_A, BINAURAL)]);
    assert_no_click(&out, steady, "ST, BI, ST");
}

#[test]
fn switching_a_binaural_listener_off_fades_out_and_leaves_silence() {
    let out = sweep(30, |b| {
        scene_of(
            POS_A,
            Listener {
                on: b < 8,
                ..BINAURAL
            },
        )
    });
    let steady = steady_step(&[(POS_A, BINAURAL)]);
    assert_no_click(&out, steady, "listener off");
    // One block of latency, the fade block, then the convolution tail has to run out.
    let silent_from = 8 + 1 + 1 + 6;
    assert!(out[0][silent_from * BLOCK..].iter().all(|&v| v == 0.0));
    assert!(out[1][silent_from * BLOCK..].iter().all(|&v| v == 0.0));
}
