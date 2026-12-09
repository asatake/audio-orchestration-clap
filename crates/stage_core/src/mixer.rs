use crate::scene::{StereoGains, NUM_LISTENERS, NUM_SOURCES, ZERO_GAINS};

/// Renders sources into listener mixes, ramping gains linearly from the previous block's target
/// to the new one so dragging a source does not click.
pub struct Mixer {
    current: StereoGains,
    target: StereoGains,
    /// The first target is applied immediately; ramping up from silence would fade in every
    /// time the plugin is activated.
    primed: bool,
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

impl Mixer {
    pub fn new() -> Self {
        Self {
            current: ZERO_GAINS,
            target: ZERO_GAINS,
            primed: false,
        }
    }

    /// Forgets the ramp history; the next target is applied without interpolation.
    pub fn reset(&mut self) {
        self.primed = false;
    }

    /// Sets the gains to reach at the end of the next block. The ramp starts from the previous
    /// target.
    pub fn set_target(&mut self, target: &StereoGains) {
        if self.primed {
            self.current = self.target;
        } else {
            self.current = *target;
            self.primed = true;
        }
        self.target = *target;
    }

    /// Mixes `inputs` (missing sources are silence) into `outputs`, overwriting the first
    /// `num_samples` samples of each. Outputs are never read, because the host may alias
    /// unused outputs onto one buffer. Slices shorter than `num_samples` are processed up to
    /// their length. The first sample uses the previous gains and the last uses the target.
    /// `high1` and `high2` are the directivity-filtered versions of `inputs`, weighted by the
    /// matching gain matrices.
    pub fn process(
        &mut self,
        inputs: &[[&[f32]; 2]],
        high1: &[[&[f32]; 2]],
        high2: &[[&[f32]; 2]],
        outputs: &mut [[&mut [f32]; 2]; NUM_LISTENERS],
        num_samples: usize,
    ) {
        for out in outputs.iter_mut().flat_map(|o| o.iter_mut()) {
            let n = num_samples.min(out.len());
            out[..n].fill(0.0);
        }

        let step = if num_samples > 1 {
            1.0 / (num_samples - 1) as f32
        } else {
            0.0
        };

        let bands = [
            (inputs, &self.current.direct, &self.target.direct),
            (high1, &self.current.high1, &self.target.high1),
            (high2, &self.current.high2, &self.target.high2),
        ];
        for (inputs, current, target) in bands {
            for (s, input) in inputs.iter().enumerate().take(NUM_SOURCES) {
                for (l, out) in outputs.iter_mut().enumerate() {
                    for (ic, inp) in input.iter().enumerate() {
                        for (oc, dst) in out.iter_mut().enumerate() {
                            let from = current[s][l][ic][oc];
                            let to = target[s][l][ic][oc];
                            if from == 0.0 && to == 0.0 {
                                continue;
                            }
                            let n = num_samples.min(inp.len()).min(dst.len());
                            if from == to {
                                for (d, x) in dst[..n].iter_mut().zip(&inp[..n]) {
                                    *d += x * to;
                                }
                            } else {
                                let delta = (to - from) * step;
                                for (i, (d, x)) in dst[..n].iter_mut().zip(&inp[..n]).enumerate() {
                                    *d += x * (from + delta * i as f32);
                                }
                            }
                        }
                    }
                }
            }
        }
        self.current = self.target;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: usize = 8;

    type Bufs = [Vec<f32>; 6];

    fn bufs(fill: f32) -> Bufs {
        std::array::from_fn(|_| vec![fill; N])
    }

    fn matrix_with(v: f32) -> StereoGains {
        let mut m = ZERO_GAINS;
        m.direct[0][0][0][0] = v;
        m
    }

    fn run(mixer: &mut Mixer, input: &[f32], out: &mut Bufs) {
        let inputs = [[input, input]];
        let [a, b, c, d, e, f] = out;
        let mut outputs = [
            [a.as_mut_slice(), b.as_mut_slice()],
            [c.as_mut_slice(), d.as_mut_slice()],
            [e.as_mut_slice(), f.as_mut_slice()],
        ];
        mixer.process(&inputs, &[], &[], &mut outputs, N);
    }

    #[test]
    fn gains_ramp_from_previous_to_target_across_block() {
        let mut mixer = Mixer::new();
        let ones = [1.0f32; N];
        let mut out = bufs(0.0);

        mixer.set_target(&matrix_with(0.25));
        run(&mut mixer, &ones, &mut out);
        assert!(out[0].iter().all(|&v| (v - 0.25).abs() < 1e-6));

        mixer.set_target(&matrix_with(1.0));
        run(&mut mixer, &ones, &mut out);
        assert!((out[0][0] - 0.25).abs() < 1e-6);
        assert!((out[0][N - 1] - 1.0).abs() < 1e-6);
        assert!(out[0].windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn first_target_is_applied_without_fade_in() {
        let mut mixer = Mixer::new();
        let mut out = bufs(0.0);
        mixer.set_target(&matrix_with(0.5));
        run(&mut mixer, &[1.0; N], &mut out);
        assert!((out[0][0] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn outputs_are_overwritten_and_never_read() {
        let mut mixer = Mixer::new();
        let mut out = bufs(f32::NAN);
        mixer.set_target(&matrix_with(0.5));
        run(&mut mixer, &[1.0; N], &mut out);
        assert!(out.iter().flatten().all(|v| v.is_finite()));
        assert!(out[1].iter().all(|&v| v == 0.0));
    }

    #[test]
    fn short_slices_are_tolerated_and_missing_inputs_are_silent() {
        let mut mixer = Mixer::new();
        mixer.set_target(&matrix_with(1.0));
        let short = [1.0f32; 3];
        let mut out = bufs(f32::NAN);
        let inputs = [[&short[..], &short[..]]];
        let [a, b, c, d, e, f] = &mut out;
        let mut outputs = [
            [a.as_mut_slice(), b.as_mut_slice()],
            [c.as_mut_slice(), d.as_mut_slice()],
            [e.as_mut_slice(), f.as_mut_slice()],
        ];
        mixer.process(&inputs, &[], &[], &mut outputs, N);
        assert_eq!(&out[0][..3], &[1.0; 3]);
        assert!(out[0][3..].iter().all(|&v| v == 0.0));

        let mut outputs = [
            [&mut [][..], &mut [][..]],
            [&mut [][..], &mut [][..]],
            [&mut [][..], &mut [][..]],
        ];
        mixer.process(&[], &[], &[], &mut outputs, N);
    }

    #[test]
    fn filtered_bands_are_weighted_and_ramped_like_the_direct_band() {
        let mut mixer = Mixer::new();
        let mut gains = matrix_with(1.0);
        gains.high1[0][0][0][0] = 0.5;
        gains.high2[0][0][0][0] = 0.25;
        mixer.set_target(&gains);
        let ones = [1.0f32; N];
        let twos = [2.0f32; N];
        let fours = [4.0f32; N];
        let mut out = bufs(0.0);
        let [a, b, c, d, e, f] = &mut out;
        let mut outputs = [
            [a.as_mut_slice(), b.as_mut_slice()],
            [c.as_mut_slice(), d.as_mut_slice()],
            [e.as_mut_slice(), f.as_mut_slice()],
        ];
        mixer.process(
            &[[&ones, &ones]],
            &[[&twos, &twos]],
            &[[&fours, &fours]],
            &mut outputs,
            N,
        );
        assert!(out[0].iter().all(|&v| (v - 3.0).abs() < 1e-6));

        mixer.set_target(&matrix_with(1.0));
        let [a, b, c, d, e, f] = &mut out;
        let mut outputs = [
            [a.as_mut_slice(), b.as_mut_slice()],
            [c.as_mut_slice(), d.as_mut_slice()],
            [e.as_mut_slice(), f.as_mut_slice()],
        ];
        mixer.process(
            &[[&ones, &ones]],
            &[[&twos, &twos]],
            &[[&fours, &fours]],
            &mut outputs,
            N,
        );
        assert!((out[0][0] - 3.0).abs() < 1e-6);
        assert!((out[0][N - 1] - 1.0).abs() < 1e-6);
    }
}
