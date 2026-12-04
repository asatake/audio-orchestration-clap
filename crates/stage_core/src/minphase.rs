//! Minimum-phase construction and interaural-lag estimation shared by the HRTF converter in
//! `xtask` and the sample-rate conversion of the embedded set. Everything runs in f64 and is
//! meant for initialisation, never the audio thread.

use rustfft::num_complex::Complex;
use rustfft::FftPlanner;
use std::f64::consts::PI;
use std::sync::Arc;

pub type C64 = Complex<f64>;

pub struct Fft {
    pub n: usize,
    forward: Arc<dyn rustfft::Fft<f64>>,
    inverse: Arc<dyn rustfft::Fft<f64>>,
}

impl Fft {
    pub fn new(n: usize) -> Self {
        let mut planner = FftPlanner::<f64>::new();
        Self {
            n,
            forward: planner.plan_fft_forward(n),
            inverse: planner.plan_fft_inverse(n),
        }
    }

    /// Zero-padded forward transform of a real signal.
    pub fn spectrum(&self, x: &[f64]) -> Vec<C64> {
        let mut buf: Vec<C64> = x
            .iter()
            .map(|&v| C64::new(v, 0.0))
            .chain(std::iter::repeat(C64::new(0.0, 0.0)))
            .take(self.n)
            .collect();
        self.forward.process(&mut buf);
        buf
    }

    pub fn forward(&self, buf: &mut [C64]) {
        self.forward.process(buf);
    }

    /// Normalised inverse transform (rustfft's is not).
    pub fn inverse(&self, buf: &mut [C64]) {
        self.inverse.process(buf);
        let s = 1.0 / self.n as f64;
        for v in buf {
            *v *= s;
        }
    }
}

/// Minimum-phase counterpart of `ir` (real cepstrum method), `fft.n` samples long. Magnitudes
/// below `floor_rel` of the peak are raised to it so ln() stays finite.
pub fn min_phase(ir: &[f64], fft: &Fft, floor_rel: f64) -> Vec<f64> {
    let spec = fft.spectrum(ir);
    let peak = spec.iter().map(|v| v.norm()).fold(0.0, f64::max);
    let floor = peak * floor_rel;
    let mag: Vec<f64> = spec.iter().map(|v| v.norm().max(floor)).collect();
    min_phase_from_magnitude(&mag, fft)
}

/// Minimum-phase impulse response, `fft.n` samples long, whose magnitude response is `mag`
/// (all `fft.n` bins, symmetric about Nyquist). Values are clamped to stay positive so ln()
/// is finite.
pub fn min_phase_from_magnitude(mag: &[f64], fft: &Fft) -> Vec<f64> {
    let n = fft.n;
    let mut cep: Vec<C64> = mag
        .iter()
        .map(|&m| C64::new(m.max(f64::MIN_POSITIVE).ln(), 0.0))
        .collect();
    fft.inverse(&mut cep);

    for (i, c) in cep.iter_mut().enumerate() {
        let w = match i {
            0 => 1.0,
            i if i < n / 2 => 2.0,
            i if i == n / 2 => 1.0,
            _ => 0.0,
        };
        *c = C64::new(c.re * w, 0.0);
    }
    fft.forward(&mut cep);
    let mut y: Vec<C64> = cep.iter().map(|v| v.exp()).collect();
    fft.inverse(&mut y);
    y.iter().map(|v| v.re).collect()
}

/// Length of the half-Hann fade closing a 48 kHz HRIR; other rates scale it with the rate.
pub const FADE_TAPS: usize = 16;

/// Half-Hann fade over the last `len` taps.
pub fn fade_tail(h: &mut [f64], len: usize) {
    let start = h.len() - len;
    for j in 0..len {
        h[start + j] *= 0.5 * (1.0 + (PI * (j + 1) as f64 / len as f64).cos());
    }
}

fn lowpass_gain(f: f64, pass_hz: f64, stop_hz: f64) -> f64 {
    if f <= pass_hz {
        1.0
    } else if f >= stop_hz {
        0.0
    } else {
        0.5 * (1.0 + (PI * (f - pass_hz) / (stop_hz - pass_hz)).cos())
    }
}

/// Delays `x` by `delay` samples (fractional, may be negative) as a phase ramp over the full
/// FFT length, which is how the plugin applies the stored ITD.
pub fn delay(x: &[f64], delay: f64, fft: &Fft) -> Vec<f64> {
    let n = fft.n;
    let mut s = fft.spectrum(x);
    for (k, v) in s.iter_mut().enumerate() {
        let bin = if k <= n / 2 {
            k as f64
        } else {
            k as f64 - n as f64
        };
        *v *= C64::from_polar(1.0, -2.0 * PI * bin * delay / n as f64);
    }
    fft.inverse(&mut s);
    s.iter().map(|v| v.re).collect()
}

/// Interaural delay in samples (positive when the right ear lags), from the peak of the
/// cross-correlation of both ears band-limited to `stop_hz`. Thresholding the onset instead is
/// unusable because the equalised SADIE responses ring before the main peak.
pub fn itd_samples(
    left: &[f64],
    right: &[f64],
    fs: f64,
    fft: &Fft,
    pass_hz: f64,
    stop_hz: f64,
    max_lag: usize,
) -> f64 {
    let n = fft.n;
    let l = fft.spectrum(left);
    let r = fft.spectrum(right);
    let mut cross: Vec<C64> = Vec::with_capacity(n);
    for k in 0..n {
        let f = k.min(n - k) as f64 * fs / n as f64;
        let g = lowpass_gain(f, pass_hz, stop_hz);
        // The gain applies to both ears, so it enters the product squared.
        cross.push(r[k] * l[k].conj() * (g * g));
    }
    fft.inverse(&mut cross);

    let at = |lag: isize| cross[lag.rem_euclid(n as isize) as usize].re;
    let max_lag = max_lag as isize;
    let best = (-max_lag..=max_lag)
        .max_by(|&a, &b| at(a).total_cmp(&at(b)))
        .unwrap_or(0);
    let (ym, y0, yp) = (at(best - 1), at(best), at(best + 1));
    let denom = ym - 2.0 * y0 + yp;
    let offset = if denom < 0.0 {
        (0.5 * (ym - yp) / denom).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    best as f64 + offset
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_phase_flips_a_max_phase_pair_of_taps() {
        let fft = Fft::new(4096);
        let h = min_phase(&[1.0, -2.0], &fft, 1e-5);
        for (got, want) in h.iter().zip([2.0, -1.0]) {
            assert!((got - want).abs() < 1e-6, "{got} vs {want}");
        }
        assert!(h[2..].iter().all(|v| v.abs() < 1e-6));
    }

    #[test]
    fn min_phase_moves_a_delayed_impulse_to_the_origin() {
        let fft = Fft::new(4096);
        let mut x = vec![0.0; 64];
        x[20] = 1.0;
        let h = min_phase(&x, &fft, 1e-5);
        assert!((h[0] - 1.0).abs() < 1e-6);
        assert!(h[1..].iter().all(|v| v.abs() < 1e-6));
    }

    #[test]
    fn itd_recovers_a_fractional_delay() {
        let fft = Fft::new(4096);
        let left: Vec<f64> = (0..200)
            .map(|i| {
                let t = (i as f64 - 100.0) / 6.0;
                (-t * t).exp() * (1.0 + 0.3 * (t * 1.7).sin())
            })
            .collect();
        for samples in [7.3, -7.3, 0.0, 39.4] {
            let right = delay(&left, samples, &fft);
            let got = itd_samples(&left, &right, 48_000.0, &fft, 750.0, 1500.0, 72);
            assert!((got - samples).abs() < 0.2, "{got} vs {samples}");
        }
    }
}
