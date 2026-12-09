use crate::binaural::BinauralRenderer;
use crate::directivity::{Bands, HighPass};
use crate::hrtf_bank::HrtfBank;
use crate::mixer::Mixer;
use crate::scene::{compute_binaural, compute_gains, Scene, NUM_LISTENERS, NUM_SOURCES};
use std::sync::Arc;

/// Internal block length. Every render step works on exactly this many samples regardless of
/// the host block size.
pub const BLOCK: usize = 128;

type Fifo<const N: usize> = [[[f32; BLOCK]; 2]; N];

/// Renders stereo and binaural listeners on fixed blocks of [`BLOCK`] samples fed from the host
/// stream, so the host block size does not matter and the latency is always exactly
/// [`Engine::latency_samples`], whatever the listeners' modes.
pub struct Engine {
    mixer: Mixer,
    binaural: BinauralRenderer,
    input: Box<Fifo<NUM_SOURCES>>,
    high_pass: HighPass,
    /// The block's input passed through the directivity high-pass once and twice.
    high: Box<[Bands; 2]>,
    output: Box<Fifo<NUM_LISTENERS>>,
    /// Write position inside the current internal block; also the read position of the output
    /// FIFO, which holds the previous block's result.
    pos: usize,
    /// Delays the stereo mix by the binaural filters' pre-delay so both modes line up.
    stereo_delay: [[Vec<f32>; 2]; NUM_LISTENERS],
    stereo_delay_pos: usize,
}

impl Engine {
    /// Allocates the FIFOs and the renderer; must not be called on the audio thread.
    pub fn new(bank: Arc<HrtfBank>) -> Self {
        let delay = bank.pre_delay();
        Self {
            mixer: Mixer::new(),
            high_pass: HighPass::new(bank.sample_rate()),
            binaural: BinauralRenderer::new(bank),
            input: Box::new([[[0.0; BLOCK]; 2]; NUM_SOURCES]),
            high: Box::new([[[[0.0; BLOCK]; 2]; NUM_SOURCES]; 2]),
            output: Box::new([[[0.0; BLOCK]; 2]; NUM_LISTENERS]),
            pos: 0,
            stereo_delay: std::array::from_fn(|_| [vec![0.0; delay], vec![0.0; delay]]),
            stereo_delay_pos: 0,
        }
    }

    /// Samples between an input and the same sample's rendering in either mode: one internal
    /// block plus the binaural filters' pre-delay.
    pub fn latency_samples(&self) -> u32 {
        (BLOCK + self.stereo_delay[0][0].len()) as u32
    }

    pub fn reset(&mut self) {
        self.input.iter_mut().flatten().for_each(|c| c.fill(0.0));
        self.high
            .iter_mut()
            .flatten()
            .flatten()
            .for_each(|c| c.fill(0.0));
        self.high_pass.reset();
        self.output.iter_mut().flatten().for_each(|c| c.fill(0.0));
        self.pos = 0;
        self.stereo_delay
            .iter_mut()
            .flatten()
            .for_each(|d| d.fill(0.0));
        self.stereo_delay_pos = 0;
        self.mixer.reset();
        self.binaural.reset();
    }

    /// Same slice contract as `Mixer::process`: missing or short inputs are silence, outputs are
    /// only written, and empty output slices are skipped. The scene is sampled once per internal
    /// block.
    pub fn process(
        &mut self,
        scene: &Scene,
        inputs: &[[&[f32]; 2]],
        outputs: &mut [[&mut [f32]; 2]; NUM_LISTENERS],
        num_samples: usize,
    ) {
        let mut done = 0;
        while done < num_samples {
            let n = (BLOCK - self.pos).min(num_samples - done);
            let (from, to) = (self.pos, self.pos + n);

            // Inputs first: the host may alias an output onto an input buffer.
            for (s, fifo) in self.input.iter_mut().enumerate() {
                for (c, dst) in fifo.iter_mut().enumerate() {
                    let dst = &mut dst[from..to];
                    let src = inputs
                        .get(s)
                        .map_or(&[][..], |i| i[c])
                        .get(done..)
                        .unwrap_or(&[]);
                    let m = n.min(src.len());
                    dst[..m].copy_from_slice(&src[..m]);
                    dst[m..].fill(0.0);
                }
            }

            for (fifo, out) in self.output.iter().zip(outputs.iter_mut()) {
                for (src, dst) in fifo.iter().zip(out.iter_mut()) {
                    if let Some(dst) = dst.get_mut(done..) {
                        let m = n.min(dst.len());
                        dst[..m].copy_from_slice(&src[from..from + m]);
                    }
                }
            }

            self.pos = to;
            done += n;

            if self.pos == BLOCK {
                self.render_block(scene);
                self.pos = 0;
            }
        }
    }

    /// The mixer overwrites the output FIFO (binaural listeners get silence from it), then the
    /// binaural renderer adds to it.
    fn render_block(&mut self, scene: &Scene) {
        self.mixer.set_target(&compute_gains(scene));
        let [high1, high2] = &mut *self.high;
        let wanted = std::array::from_fn(|s| {
            let src = &scene.sources[s];
            src.on && src.dir > 0.0
        });
        self.high_pass.process(&wanted, &self.input, high1, high2);
        let inputs = slices(&self.input);
        let (high1_in, high2_in) = (slices(high1), slices(high2));
        let [[a0, a1], [b0, b1], [c0, c1]] = &mut *self.output;
        let mut outputs = [
            [&mut a0[..], &mut a1[..]],
            [&mut b0[..], &mut b1[..]],
            [&mut c0[..], &mut c1[..]],
        ];
        self.mixer
            .process(&inputs, &high1_in, &high2_in, &mut outputs, BLOCK);
        self.delay_stereo();
        self.binaural.render_block(
            &compute_binaural(scene),
            &self.input,
            [&self.high[0], &self.high[1]],
            &mut self.output,
        );
    }
}

fn slices(bands: &Bands) -> [[&[f32]; 2]; NUM_SOURCES] {
    std::array::from_fn(|s| [&bands[s][0][..], &bands[s][1][..]])
}

impl Engine {
    fn delay_stereo(&mut self) {
        let len = self.stereo_delay[0][0].len();
        if len == 0 {
            return;
        }
        for (line, block) in self
            .stereo_delay
            .iter_mut()
            .flatten()
            .zip(self.output.iter_mut().flatten())
        {
            let mut pos = self.stereo_delay_pos;
            for x in block.iter_mut() {
                std::mem::swap(x, &mut line[pos]);
                pos = (pos + 1) % len;
            }
        }
        self.stereo_delay_pos = (self.stereo_delay_pos + BLOCK) % len;
    }
}

#[cfg(all(test, feature = "embedded"))]
mod tests {
    use super::*;
    use crate::test_util::noise;

    fn new_engine() -> Engine {
        Engine::new(HrtfBank::shared(48_000.0))
    }

    const LEN: usize = 1000;

    fn scene() -> Scene {
        let mut scene = Scene::default();
        scene.sources[0].on = true;
        scene.sources[0].x = -3.0;
        scene.sources[1].on = true;
        scene.sources[1].x = 4.0;
        scene.sources[1].y = 2.0;
        scene.listeners[0].on = true;
        scene.listeners[1].on = true;
        scene.listeners[1].x = 5.0;
        scene
    }

    type Out = [Vec<f32>; 6];

    fn run(
        engine: &mut Engine,
        scene: &Scene,
        inputs: &[[&[f32]; 2]],
        len: usize,
        chunk: usize,
        prefill: f32,
    ) -> Out {
        let mut out: Out = std::array::from_fn(|_| vec![prefill; len]);
        let mut start = 0;
        while start < len {
            let end = (start + chunk).min(len);
            let ins: Vec<[&[f32]; 2]> = inputs
                .iter()
                .map(|i| {
                    [
                        &i[0][start.min(i[0].len())..],
                        &i[1][start.min(i[1].len())..],
                    ]
                })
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

    #[test]
    fn impulse_emerges_exactly_one_latency_later() {
        let lat = new_engine().latency_samples() as usize;
        let scene = scene();
        let gains = compute_gains(&scene).direct;
        let mut impulse = vec![0.0f32; 3 * BLOCK];
        impulse[10] = 1.0;
        let silence = vec![0.0f32; impulse.len()];
        let inputs = [[&silence[..], &silence[..]], [&impulse[..], &impulse[..]]];
        let mut engine = new_engine();
        let out = run(&mut engine, &scene, &inputs, impulse.len(), 64, 0.0);

        for l in 0..NUM_LISTENERS {
            for oc in 0..2 {
                let ch = &out[l * 2 + oc];
                let expected = gains[1][l][0][oc] + gains[1][l][1][oc];
                assert!(ch[..10 + lat].iter().all(|&v| v == 0.0));
                assert_eq!(ch[10 + lat], expected);
                assert!(ch[10 + lat + 1..].iter().all(|&v| v == 0.0));
            }
        }
        assert!(out[0][10 + lat] != 0.0);
    }

    #[test]
    fn output_does_not_depend_on_host_block_size() {
        let scene = scene();
        let a = noise(1, LEN);
        let b = noise(2, LEN);
        let inputs = [[&a[..], &b[..]], [&b[..], &a[..]]];
        let reference = run(&mut new_engine(), &scene, &inputs, LEN, LEN, 0.0);
        for chunk in [1, 37, 128, 300] {
            let out = run(&mut new_engine(), &scene, &inputs, LEN, chunk, 0.0);
            assert_eq!(out, reference, "chunk size {chunk}");
        }
    }

    #[test]
    fn static_scene_equals_mixer_delayed_by_the_latency() {
        let lat = new_engine().latency_samples() as usize;
        let scene = scene();
        let a = noise(3, LEN);
        let b = noise(4, LEN);
        let inputs = [[&a[..], &b[..]], [&b[..], &a[..]]];
        let out = run(&mut new_engine(), &scene, &inputs, LEN, 100, 0.0);

        let mut mixer = Mixer::new();
        mixer.set_target(&compute_gains(&scene));
        let mut expected: Out = std::array::from_fn(|_| vec![0.0; LEN]);
        let [e0, e1, e2, e3, e4, e5] = &mut expected;
        let mut outs = [
            [&mut e0[..], &mut e1[..]],
            [&mut e2[..], &mut e3[..]],
            [&mut e4[..], &mut e5[..]],
        ];
        mixer.process(&inputs, &[], &[], &mut outs, LEN);

        for (got, want) in out.iter().zip(&expected) {
            assert!(got[..lat].iter().all(|&v| v == 0.0));
            assert_eq!(got[lat..], want[..LEN - lat]);
        }
    }

    #[test]
    fn outputs_are_never_read() {
        let scene = scene();
        let a = noise(5, LEN);
        let inputs = [[&a[..], &a[..]]];
        let out = run(&mut new_engine(), &scene, &inputs, LEN, 77, f32::NAN);
        assert!(out.iter().flatten().all(|v| v.is_finite()));
    }

    #[test]
    fn missing_and_short_inputs_are_silent() {
        let lat = new_engine().latency_samples() as usize;
        let scene = scene();
        let short = [1.0f32; 50];
        let mut engine = new_engine();
        let out = run(&mut engine, &scene, &[], LEN, 200, 0.0);
        assert!(out.iter().flatten().all(|&v| v == 0.0));

        engine.reset();
        let inputs = [[&short[..], &short[..]]];
        let out = run(&mut engine, &scene, &inputs, LEN, 200, 0.0);
        let gains = compute_gains(&scene).direct;
        let expected = gains[0][0][0][0] + gains[0][0][1][0];
        assert_eq!(out[0][lat], expected);
        assert_eq!(out[0][lat + 49], expected);
        assert_eq!(out[0][lat + 50], 0.0);
        assert!(out[0][..lat].iter().all(|&v| v == 0.0));
    }

    #[test]
    fn reset_clears_pending_audio() {
        let scene = scene();
        let a = noise(6, BLOCK);
        let inputs = [[&a[..], &a[..]]];
        let mut engine = new_engine();
        run(&mut engine, &scene, &inputs, BLOCK, BLOCK, 0.0);
        engine.reset();
        let out = run(&mut engine, &scene, &[], 2 * BLOCK, BLOCK, 0.0);
        assert!(out.iter().flatten().all(|&v| v == 0.0));
    }

    #[test]
    fn empty_outputs_are_skipped_across_internal_block_boundaries() {
        let scene = scene();
        let input = noise(7, 300);
        let inputs = [[&input[..], &input[..]]];
        let mut me1 = [vec![0.0f32; 300], vec![0.0f32; 300]];
        let [l, r] = &mut me1;
        let mut outs = [
            [&mut l[..], &mut r[..]],
            [&mut [][..], &mut [][..]],
            [&mut [][..], &mut [][..]],
        ];
        let mut engine = new_engine();
        engine.process(&scene, &inputs, &mut outs, 300);
        assert!(me1[0][BLOCK..].iter().any(|&v| v != 0.0));
    }
}
