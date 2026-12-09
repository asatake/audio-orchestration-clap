//! CPU cost of the binaural engine: 32 sources and 3 binaural listeners at 48 kHz.
//!
//! Run with `cargo run --release -p stage_core --example bench_binaural`.

use stage_core::hrtf::embedded;
use stage_core::{Engine, HrtfBank, Listener, Scene, Source, BLOCK, NUM_LISTENERS, NUM_SOURCES};
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

const SAMPLE_RATE: f32 = 48_000.0;
const SECONDS: usize = 5;

fn scene(blocks_elapsed: usize, rotate: bool, dir: f32) -> Scene {
    let mut scene = Scene::default();
    for (i, src) in scene.sources.iter_mut().enumerate() {
        let a = i as f32 / NUM_SOURCES as f32 * std::f32::consts::TAU;
        *src = Source {
            on: true,
            x: 10.0 * a.sin(),
            y: 10.0 * a.cos(),
            z: 3.0 * (i % 5) as f32 - 6.0,
            w: 2.0,
            yaw_deg: 20.0 * i as f32,
            dir,
            ..Source::default()
        };
    }
    let turn = if rotate { blocks_elapsed as f32 } else { 0.0 };
    for (k, lis) in scene.listeners.iter_mut().enumerate() {
        *lis = Listener {
            on: true,
            binaural: true,
            x: 4.0 * (k as f32 - 1.0),
            y: 0.0,
            z: 0.0,
            yaw_deg: 30.0 * k as f32 + turn,
        };
    }
    scene
}

/// Returns the CPU time spent per second of audio, in percent of real time.
fn run(bank: &Arc<HrtfBank>, rotate: bool, dir: f32) -> f64 {
    let mut engine = Engine::new(Arc::clone(bank));
    let noise: Vec<f32> = (0..BLOCK * 64)
        .map(|i| ((i as u32).wrapping_mul(2_654_435_761) >> 8) as f32 / (1u32 << 23) as f32 - 1.0)
        .collect();
    let mut outs = vec![vec![0.0f32; BLOCK]; NUM_LISTENERS * 2];
    let blocks = SECONDS * SAMPLE_RATE as usize / BLOCK;

    let mut step = |b: usize, engine: &mut Engine| {
        let from = (b % 32) * BLOCK;
        let chunk = &noise[from..from + BLOCK];
        let inputs = [[chunk, chunk]; NUM_SOURCES];
        let mut it = outs.iter_mut();
        let mut next = || it.next().map(Vec::as_mut_slice).unwrap_or_default();
        let mut o = [[next(), next()], [next(), next()], [next(), next()]];
        engine.process(&scene(b, rotate, dir), &inputs, &mut o, BLOCK);
        black_box(&o);
    };

    for b in 0..32 {
        step(b, &mut engine);
    }
    let start = Instant::now();
    for b in 0..blocks {
        step(b, &mut engine);
    }
    let elapsed = start.elapsed().as_secs_f64();
    100.0 * elapsed / (blocks * BLOCK) as f64 * f64::from(SAMPLE_RATE)
}

fn main() {
    let set = embedded();
    for (label, max_taps) in [("128 taps", None), ("88 taps", Some(88))] {
        let bank = Arc::new(HrtfBank::new(set, SAMPLE_RATE, max_taps));
        println!("{label}: n_fft {}", bank.n_fft());
        for (case, dir) in [("no directivity", 0.0), ("full directivity", 1.0)] {
            println!("  {case}");
            println!(
                "    static scene:               {:6.2} % of real time",
                run(&bank, false, dir)
            );
            println!(
                "    every cell changes / block: {:6.2} % of real time",
                run(&bank, true, dir)
            );
        }
    }

    for rate in [44_100.0, 96_000.0] {
        let start = Instant::now();
        let bank = black_box(HrtfBank::new(set, rate, None));
        println!(
            "HrtfBank::new at {rate} Hz: {:.0} ms (n_fft {})",
            start.elapsed().as_secs_f64() * 1e3,
            bank.n_fft()
        );
    }
}
