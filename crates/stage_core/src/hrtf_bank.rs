//! Frequency-domain HRTF set for the binaural renderer: every direction's minimum-phase HRIR
//! spectrum at the host sample rate, plus its interaural delay in samples.

use crate::engine::BLOCK;
use crate::hrtf::{Ear, HrtfSet};
use crate::minphase::{fade_tail, itd_samples, min_phase_from_magnitude, Fft, FADE_TAPS};
use realfft::num_complex::Complex;
use std::f64::consts::PI;
use std::ops::Range;

/// Resolution of the magnitude grid used when the sample rate differs from the stored set's.
const RESAMPLE_FFT: usize = 2048;

/// Smallest magnitude kept, relative to the peak, so the cepstrum's logarithm stays finite.
const MAGNITUDE_FLOOR: f64 = 1e-5;

/// The interaural delay follows its exact fractional value up to this frequency.
const DELAY_EXACT_HZ: f64 = 1500.0;

/// Above this frequency the interaural delay is rounded to whole samples.
const DELAY_ROUNDED_HZ: f64 = 6000.0;

/// Common advance of both ears, in samples at the set's own rate, that keeps the fractional
/// delay's pre-ringing on the causal side.
const PRE_DELAY_48K: f64 = 16.0;

/// Band of the cross-correlation that measures interaural lag.
const LAG_PASS_HZ: f64 = 750.0;
const LAG_STOP_HZ: f64 = 1500.0;
const LAG_MAX_S: f64 = 1.5e-3;

pub struct HrtfBank {
    /// Direction grid only; `weights` needs nothing but the ring layout.
    grid: HrtfSet,
    sample_rate: f32,
    n_fft: usize,
    pre_delay: usize,
    /// `[direction][ear][bin]`, `n_fft / 2 + 1` bins each, already advanced by `pre_delay`.
    spectra: Vec<Complex<f32>>,
    /// Per direction, in samples at `sample_rate`. Positive means the right ear lags.
    itd: Vec<f32>,
    /// Weight of the rounded delay per bin: 0 up to `DELAY_EXACT_HZ`, 1 from
    /// `DELAY_ROUNDED_HZ`, a raised cosine in between.
    rounding_blend: Vec<f32>,
    /// Bins strictly between the two corner frequencies.
    blend_bins: Range<usize>,
}

impl HrtfBank {
    /// Prepares `set` for `sample_rate`. Allocates heavily; call at initialisation only.
    ///
    /// At the set's own rate the stored minimum-phase pairs are used unchanged, because their
    /// stored ITD is only valid for exactly that pair. Other rates rebuild each response from
    /// its magnitude and measure the ITD again so that pair plus ITD keeps the stored model's
    /// low-frequency interaural lag. `max_taps` shortens the responses (for measuring what
    /// length is needed).
    pub fn new(set: &HrtfSet, sample_rate: f32, max_taps: Option<usize>) -> Self {
        let fs = f64::from(sample_rate);
        let src_fs = f64::from(set.sample_rate);
        let ratio = fs / src_fs;
        let same_rate = sample_rate == set.sample_rate;

        let base_taps = max_taps.map_or(set.taps, |m| m.clamp(1, set.taps));
        let truncated = base_taps < set.taps;
        let taps = if same_rate {
            base_taps
        } else {
            (base_taps as f64 * ratio).ceil() as usize
        };
        let pre_delay = (PRE_DELAY_48K * ratio).round() as usize;
        let fade = ((FADE_TAPS as f64 * ratio).round() as usize).clamp(1, taps);

        let resample = (!same_rate).then(|| Fft::new(RESAMPLE_FFT));
        let max_lag = (LAG_MAX_S * fs).round() as usize;
        let lag_fft = Fft::new((taps + 2 * max_lag).next_power_of_two());
        let src_lag_fft =
            Fft::new((set.taps + 2 * (LAG_MAX_S * src_fs).round() as usize).next_power_of_two());

        let dirs = set.direction_count();
        let mut irs: Vec<[Vec<f64>; 2]> = Vec::with_capacity(dirs);
        let mut itd = Vec::with_capacity(dirs);
        for dir in 0..dirs {
            let stored = [Ear::Left, Ear::Right].map(|ear| {
                set.hrir(dir, ear)
                    .iter()
                    .map(|&v| f64::from(v))
                    .collect::<Vec<f64>>()
            });
            let pair = stored.clone().map(|mut ir| {
                ir.truncate(base_taps);
                if truncated {
                    fade_tail(&mut ir, FADE_TAPS.min(base_taps));
                }
                match &resample {
                    Some(rf) => resample_min_phase(&ir, ratio, taps, fade, rf),
                    None => ir,
                }
            });
            let stored_itd = f64::from(set.itd(dir)) * src_fs;
            itd.push(if same_rate {
                stored_itd as f32
            } else {
                let lag = |l: &[f64], r: &[f64], fs, fft: &Fft, max_lag| {
                    itd_samples(l, r, fs, fft, LAG_PASS_HZ, LAG_STOP_HZ, max_lag)
                };
                let model = lag(
                    &stored[0],
                    &stored[1],
                    src_fs,
                    &src_lag_fft,
                    (LAG_MAX_S * src_fs).round() as usize,
                ) + stored_itd;
                (model * ratio - lag(&pair[0], &pair[1], fs, &lag_fft, max_lag)) as f32
            });
            irs.push(pair);
        }

        let max_itd = itd.iter().fold(0.0f32, |m, v| m.max(v.abs())).ceil() as usize;
        let n_fft = (BLOCK + taps - 1 + max_itd + pre_delay).next_power_of_two();
        let bins = n_fft / 2 + 1;

        let fft = Fft::new(n_fft);
        let mut spectra = Vec::with_capacity(dirs * 2 * bins);
        let mut shifted = vec![0.0; pre_delay];
        for ir in irs.iter().flatten() {
            shifted.truncate(pre_delay);
            shifted.extend_from_slice(ir);
            let spec = fft.spectrum(&shifted);
            spectra.extend(
                spec[..bins]
                    .iter()
                    .map(|c| Complex::new(c.re as f32, c.im as f32)),
            );
        }

        let bin_hz = fs / n_fft as f64;
        let start = (0..bins)
            .find(|&k| k as f64 * bin_hz > DELAY_EXACT_HZ)
            .unwrap_or(bins);
        let end = (0..bins)
            .find(|&k| k as f64 * bin_hz >= DELAY_ROUNDED_HZ)
            .unwrap_or(bins);
        let rounding_blend = (0..bins)
            .map(|k| {
                let f = k as f64 * bin_hz;
                let t =
                    ((f - DELAY_EXACT_HZ) / (DELAY_ROUNDED_HZ - DELAY_EXACT_HZ)).clamp(0.0, 1.0);
                (0.5 * (1.0 - (PI * t).cos())) as f32
            })
            .collect();

        Self {
            grid: HrtfSet {
                sample_rate: set.sample_rate,
                taps: set.taps,
                az_count: set.az_count,
                ring_elevations_deg: set.ring_elevations_deg.clone(),
                itd_s: Vec::new(),
                hrir: Vec::new(),
            },
            sample_rate,
            n_fft,
            pre_delay,
            spectra,
            itd,
            rounding_blend,
            blend_bins: start..end,
        }
    }

    /// The bank for the embedded data at `sample_rate`, built once per process and rate so
    /// re-activation and several plugin instances share it.
    #[cfg(feature = "embedded")]
    pub fn shared(sample_rate: f32) -> std::sync::Arc<Self> {
        use std::sync::{Arc, Mutex, PoisonError};
        static CACHE: Mutex<Vec<(u32, Arc<HrtfBank>)>> = Mutex::new(Vec::new());

        let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        let key = sample_rate.to_bits();
        if let Some((_, bank)) = cache.iter().find(|(k, _)| *k == key) {
            return Arc::clone(bank);
        }
        let bank = Arc::new(Self::new(crate::hrtf::embedded(), sample_rate, None));
        cache.push((key, Arc::clone(&bank)));
        bank
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn n_fft(&self) -> usize {
        self.n_fft
    }

    /// Samples both ears are advanced by inside every filter, and so the extra latency of the
    /// binaural path (the stereo path has to be delayed to match).
    pub fn pre_delay(&self) -> usize {
        self.pre_delay
    }

    /// Per-bin weight of the whole-sample delay in the interaural delay law.
    pub fn rounding_blend(&self) -> &[f32] {
        &self.rounding_blend
    }

    /// Bins where the blend is strictly between 0 and 1. Below them the delay is exact, above
    /// them it is rounded.
    pub fn blend_bins(&self) -> Range<usize> {
        self.blend_bins.clone()
    }

    pub fn bins(&self) -> usize {
        self.n_fft / 2 + 1
    }

    pub fn direction_count(&self) -> usize {
        self.itd.len()
    }

    pub fn spectrum(&self, dir: usize, ear: Ear) -> &[Complex<f32>] {
        let e = match ear {
            Ear::Left => 0,
            Ear::Right => 1,
        };
        let bins = self.bins();
        let start = (dir * 2 + e) * bins;
        &self.spectra[start..start + bins]
    }

    /// Interaural delay in samples at `sample_rate()`; positive means the right ear lags.
    pub fn itd_samples(&self, dir: usize) -> f32 {
        self.itd[dir]
    }

    /// See `HrtfSet::weights`.
    pub fn weights(&self, az_deg: f32, el_deg: f32) -> [(usize, f32); 3] {
        self.grid.weights(az_deg, el_deg)
    }

    /// The responses of `dir` as stored, `pre_delay` samples in, for tests.
    #[cfg(test)]
    pub(crate) fn impulse_response(&self, dir: usize, ear: Ear) -> Vec<f64> {
        let spec: Vec<Complex<f64>> = self
            .spectrum(dir, ear)
            .iter()
            .map(|c| Complex::new(f64::from(c.re), f64::from(c.im)))
            .collect();
        let n = self.n_fft;
        let mut full = spec.clone();
        full.extend((1..n / 2).rev().map(|k| spec[k].conj()));
        Fft::new(n).inverse(&mut full);
        full.iter().map(|c| c.re).collect()
    }
}

/// Minimum-phase response with `ir`'s magnitude on the new rate's frequency axis. `ratio` is
/// new rate over the source rate. Above the source's Nyquist the last magnitude is held.
fn resample_min_phase(ir: &[f64], ratio: f64, taps: usize, fade: usize, fft: &Fft) -> Vec<f64> {
    let m = fft.n;
    let half = m / 2;
    let src: Vec<f64> = fft.spectrum(ir)[..=half].iter().map(|c| c.norm()).collect();

    let mut mag = vec![0.0; m];
    for (k, v) in mag.iter_mut().enumerate().take(half + 1) {
        let p = k as f64 * ratio;
        *v = if p >= half as f64 {
            src[half]
        } else {
            let i = p.floor() as usize;
            let t = p - i as f64;
            src[i] * (1.0 - t) + src[i + 1] * t
        };
    }
    for k in 1..half {
        mag[m - k] = mag[k];
    }
    let peak = mag.iter().copied().fold(0.0, f64::max);
    for v in &mut mag {
        *v = v.max(peak * MAGNITUDE_FLOOR);
    }

    let mut h = min_phase_from_magnitude(&mag, fft);
    h.truncate(taps);
    fade_tail(&mut h, fade);
    h
}
