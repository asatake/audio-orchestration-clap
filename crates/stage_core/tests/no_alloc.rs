#![cfg(feature = "embedded")]

use stage_core::{Engine, HrtfBank, Listener, Scene, Source, BLOCK, NUM_LISTENERS, NUM_SOURCES};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Counting;

static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

fn note() {
    if COUNTING.load(Ordering::Relaxed) {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note();
        System.alloc(layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note();
        System.alloc_zeroed(layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note();
        System.realloc(ptr, layout, new_size)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// A scene that changes every call: sources move, listeners turn, modes and on/off flip.
fn scene_at(step: usize) -> Scene {
    let mut scene = Scene::default();
    let t = step as f32;
    for (i, src) in scene.sources.iter_mut().enumerate() {
        *src = Source {
            on: !(step / 3 + i).is_multiple_of(5),
            x: (i as f32 * 0.7 + t * 0.3).sin() * 9.0,
            y: (i as f32 * 1.3 - t * 0.2).cos() * 9.0,
            z: (i as f32 * 0.5).sin() * 3.0,
            w: 1.0 + (i % 4) as f32,
            yaw_deg: t * 7.0 + i as f32 * 11.0,
            dir: (i % 3) as f32 * 0.5,
            ..Source::default()
        };
    }
    for (k, lis) in scene.listeners.iter_mut().enumerate() {
        *lis = Listener {
            on: !(step / 7 + k).is_multiple_of(4),
            binaural: !(step / 5 + k).is_multiple_of(3),
            x: k as f32 * 2.0,
            y: -3.0,
            yaw_deg: t * 3.0 * (k + 1) as f32,
            ..Listener::default()
        };
    }
    scene
}

#[test]
fn processing_never_allocates() {
    let mut engine = Engine::new(HrtfBank::shared(48_000.0));
    let input: Vec<f32> = (0..300).map(|i| (i as f32 * 0.37).sin()).collect();
    let mut bufs: Vec<Vec<f32>> = vec![vec![0.0; 300]; NUM_LISTENERS * 2];
    // Warm up so lazily initialised statics inside std or the FFT backends are not counted.
    {
        let mut it = bufs.iter_mut();
        let mut next = || it.next().map(Vec::as_mut_slice).unwrap_or_default();
        let mut outs = [[next(), next()], [next(), next()], [next(), next()]];
        let inputs = [[&input[..], &input[..]]; NUM_SOURCES];
        engine.process(&scene_at(0), &inputs, &mut outs, 300);
    }

    let scenes: Vec<Scene> = (0..160).map(scene_at).collect();
    COUNTING.store(true, Ordering::SeqCst);
    for (step, scene) in scenes.iter().enumerate() {
        let chunk = [BLOCK, 37, 300, 1, 255][step % 5];
        let mut it = bufs.iter_mut();
        let mut next = || it.next().map(Vec::as_mut_slice).unwrap_or_default();
        let mut outs = [[next(), next()], [next(), next()], [next(), next()]];
        let inputs = [[&input[..], &input[..]]; NUM_SOURCES];
        engine.process(scene, &inputs, &mut outs, chunk);
        if step % 40 == 39 {
            engine.reset();
        }
    }
    COUNTING.store(false, Ordering::SeqCst);

    assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0);
    assert!(bufs.iter().flatten().all(|v| v.is_finite()));
}
