//! Binaural rendering by partitionless FFT convolution: one FFT per input channel, a spectral
//! multiply-add per (source, listener) pair, and one inverse FFT per listener ear.

use crate::directivity::{Bands, Shelf};
use crate::engine::BLOCK;
use crate::hrtf::Ear;
use crate::hrtf_bank::HrtfBank;
use crate::scene::{BinauralCell, BinauralTargets, NUM_LISTENERS, NUM_SOURCES};
use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::f64::consts::TAU;
use std::sync::Arc;

type C32 = Complex<f32>;

const EARS: [Ear; 2] = [Ear::Left, Ear::Right];

/// Filters of one (source, listener) pair, `[endpoint][ear][bin]` flattened.
struct Cell {
    current: Vec<C32>,
    /// Valid only while `was_active && changed`: the filter this block fades away from.
    previous: Vec<C32>,
    /// Directivity weights that go with `previous`; `params` already holds the new ones by the
    /// time the old side is rendered.
    previous_shelf: Shelf,
    params: Option<BinauralCell>,
    active: bool,
    was_active: bool,
    changed: bool,
}

pub struct BinauralRenderer {
    bank: Arc<HrtfBank>,
    n_fft: usize,
    bins: usize,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    scratch_forward: Vec<C32>,
    scratch_inverse: Vec<C32>,
    time_in: Vec<f32>,
    /// `[source][endpoint][bin]`
    input_spectra: Vec<C32>,
    /// The directivity high-pass outputs' spectra, `[band][source][endpoint][bin]`. Only the
    /// sources flagged in `needs_high` are current.
    high_spectra: Vec<C32>,
    /// `[source][listener]`
    cells: Vec<Cell>,
    acc_new: [Vec<C32>; 2],
    acc_old: [Vec<C32>; 2],
    y_new: [Vec<f32>; 2],
    y_old: [Vec<f32>; 2],
    /// Convolution tails that spill past the block, per listener and ear.
    overlap: [[Vec<f32>; 2]; NUM_LISTENERS],
    /// Blocks until a listener's overlap has decayed to nothing.
    tail_blocks: [usize; NUM_LISTENERS],
    /// False until the first block after `reset`, which applies its filters without a fade.
    primed: bool,
    /// Weight of the new filter per output sample of a crossfading block.
    fade: [f32; BLOCK],
}

impl BinauralRenderer {
    /// Allocates all buffers and FFT plans; must not be called on the audio thread.
    pub fn new(bank: Arc<HrtfBank>) -> Self {
        let n_fft = bank.n_fft();
        let bins = bank.bins();
        let mut planner = RealFftPlanner::<f32>::new();
        let forward = planner.plan_fft_forward(n_fft);
        let inverse = planner.plan_fft_inverse(n_fft);
        let zero_spec = || vec![C32::new(0.0, 0.0); bins];
        let zero_time = || vec![0.0f32; n_fft];
        let cells = (0..NUM_SOURCES * NUM_LISTENERS)
            .map(|_| Cell {
                current: vec![C32::new(0.0, 0.0); 4 * bins],
                previous: vec![C32::new(0.0, 0.0); 4 * bins],
                previous_shelf: Shelf::FLAT,
                params: None,
                active: false,
                was_active: false,
                changed: false,
            })
            .collect();
        Self {
            n_fft,
            bins,
            scratch_forward: forward.make_scratch_vec(),
            scratch_inverse: inverse.make_scratch_vec(),
            forward,
            inverse,
            time_in: zero_time(),
            input_spectra: vec![C32::new(0.0, 0.0); NUM_SOURCES * 2 * bins],
            high_spectra: vec![C32::new(0.0, 0.0); 2 * NUM_SOURCES * 2 * bins],
            cells,
            acc_new: [zero_spec(), zero_spec()],
            acc_old: [zero_spec(), zero_spec()],
            y_new: [zero_time(), zero_time()],
            y_old: [zero_time(), zero_time()],
            overlap: std::array::from_fn(|_| [vec![0.0; n_fft - BLOCK], vec![0.0; n_fft - BLOCK]]),
            tail_blocks: [0; NUM_LISTENERS],
            primed: false,
            fade: crossfade_ramp(bank.pre_delay()),
            bank,
        }
    }

    pub fn reset(&mut self) {
        for o in self.overlap.iter_mut().flatten() {
            o.fill(0.0);
        }
        for c in &mut self.cells {
            c.params = None;
        }
        self.tail_blocks = [0; NUM_LISTENERS];
        self.primed = false;
    }

    /// Adds the binaural mix of one block to `output`. Filters are rebuilt only for pairs whose
    /// parameters changed, and a listener with any changed pair crossfades from the previous
    /// filters to the new ones across the block. `high` holds `input` after the directivity
    /// high-pass once and twice; it is read only for sources with a non-flat shelf.
    pub fn render_block(
        &mut self,
        targets: &BinauralTargets,
        input: &Bands,
        high: [&Bands; 2],
        output: &mut [[[f32; BLOCK]; 2]; NUM_LISTENERS],
    ) {
        let bins = self.bins;

        let mut needs_spectrum = [false; NUM_SOURCES];
        let mut needs_high = [false; NUM_SOURCES];
        for (s, row) in targets.iter().enumerate() {
            for (l, &new) in row.iter().enumerate() {
                let cell = &mut self.cells[s * NUM_LISTENERS + l];
                cell.was_active = cell.params.is_some();
                cell.active = new.is_some();
                cell.changed = new != cell.params;
                needs_spectrum[s] |= cell.active || cell.was_active;
                // The old side of a crossfade still renders with the old shelf.
                let shaped = |p: Option<BinauralCell>| p.is_some_and(|p| !p.shelf.is_flat());
                needs_high[s] |= shaped(new) || shaped(cell.params);
            }
        }

        for (s, _) in needs_spectrum.iter().enumerate().filter(|(_, &n)| n) {
            for (c, channel) in input[s].iter().enumerate() {
                self.time_in[..BLOCK].copy_from_slice(channel);
                self.time_in[BLOCK..].fill(0.0);
                let dst = &mut self.input_spectra[(s * 2 + c) * bins..][..bins];
                if self
                    .forward
                    .process_with_scratch(&mut self.time_in, dst, &mut self.scratch_forward)
                    .is_err()
                {
                    dst.fill(C32::new(0.0, 0.0));
                }
            }
        }

        for (s, _) in needs_high.iter().enumerate().filter(|(_, &n)| n) {
            for (band, signals) in high.iter().enumerate() {
                for (c, channel) in signals[s].iter().enumerate() {
                    self.time_in[..BLOCK].copy_from_slice(channel);
                    self.time_in[BLOCK..].fill(0.0);
                    let dst =
                        &mut self.high_spectra[((band * NUM_SOURCES + s) * 2 + c) * bins..][..bins];
                    if self
                        .forward
                        .process_with_scratch(&mut self.time_in, dst, &mut self.scratch_forward)
                        .is_err()
                    {
                        dst.fill(C32::new(0.0, 0.0));
                    }
                }
            }
        }

        let scale = 1.0 / self.n_fft as f32;
        for (s, row) in targets.iter().enumerate() {
            for (l, &new) in row.iter().enumerate() {
                let cell = &mut self.cells[s * NUM_LISTENERS + l];
                if !cell.changed {
                    continue;
                }
                std::mem::swap(&mut cell.current, &mut cell.previous);
                cell.previous_shelf = cell.params.map_or(Shelf::FLAT, |p| p.shelf);
                if let Some(params) = new {
                    build_filter(&self.bank, &params, scale, &mut cell.current);
                }
                cell.params = new;
            }
        }

        for (l, out) in output.iter_mut().enumerate() {
            self.render_listener(l, out);
        }
        self.primed = true;
    }

    fn render_listener(&mut self, l: usize, out: &mut [[f32; BLOCK]; 2]) {
        let bins = self.bins;
        let cells = || (0..NUM_SOURCES).map(move |s| (s, s * NUM_LISTENERS + l));
        let active = cells().any(|(_, i)| self.cells[i].active);
        let was_active = cells().any(|(_, i)| self.cells[i].was_active);
        let crossfade = self.primed && cells().any(|(_, i)| self.cells[i].changed);

        if !active && !was_active && self.tail_blocks[l] == 0 {
            return;
        }

        for (ear, out_ear) in out.iter_mut().enumerate() {
            if active {
                let acc = &mut self.acc_new[ear];
                acc.fill(C32::new(0.0, 0.0));
                for (s, i) in cells() {
                    let cell = &self.cells[i];
                    if let Some(params) = cell.params.filter(|_| cell.active) {
                        let spectra = Spectra::new(&self.input_spectra, &self.high_spectra, bins);
                        accumulate(acc, &spectra, &cell.current, params.shelf, s, ear);
                    }
                }
                inverse_into(
                    &*self.inverse,
                    acc,
                    &mut self.y_new[ear],
                    &mut self.scratch_inverse,
                );
            } else {
                self.y_new[ear].fill(0.0);
            }

            if crossfade {
                let acc = &mut self.acc_old[ear];
                acc.fill(C32::new(0.0, 0.0));
                for (s, i) in cells() {
                    let cell = &self.cells[i];
                    // An unchanged pair did not swap, so its previous filter is its current one.
                    let (filter, shelf) = match (cell.changed, cell.was_active, cell.active) {
                        (true, true, _) => (&cell.previous, cell.previous_shelf),
                        (false, _, true) => match cell.params {
                            Some(p) => (&cell.current, p.shelf),
                            None => continue,
                        },
                        _ => continue,
                    };
                    let spectra = Spectra::new(&self.input_spectra, &self.high_spectra, bins);
                    accumulate(acc, &spectra, filter, shelf, s, ear);
                }
                inverse_into(
                    &*self.inverse,
                    acc,
                    &mut self.y_old[ear],
                    &mut self.scratch_inverse,
                );
            }

            let overlap = &mut self.overlap[l][ear];
            let (y_new, y_old) = (&self.y_new[ear], &self.y_old[ear]);
            for (n, o) in out_ear.iter_mut().enumerate() {
                let mix = if crossfade {
                    let f = self.fade[n];
                    (1.0 - f) * y_old[n] + f * y_new[n]
                } else {
                    y_new[n]
                };
                *o += overlap[n] + mix;
            }

            // The new filter's whole response takes over the tail, so the old filter's spill
            // past this block is dropped.
            let len = overlap.len();
            if len > BLOCK {
                overlap.copy_within(BLOCK.., 0);
                overlap[len - BLOCK..].fill(0.0);
            } else {
                overlap.fill(0.0);
            }
            for (o, y) in overlap.iter_mut().zip(&y_new[BLOCK..]) {
                *o += y;
            }
        }

        if active {
            self.tail_blocks[l] = (self.n_fft - BLOCK).div_ceil(BLOCK);
        } else {
            self.tail_blocks[l] = self.tail_blocks[l].saturating_sub(1);
        }
    }
}

/// Linear 0-to-1 ramp that starts where the filters' response to a block starts. Filters are
/// advanced by `pre_delay`, so the response to the block's first sample only appears there, and
/// a ramp running from sample 0 would step the output at that point.
fn crossfade_ramp(pre_delay: usize) -> [f32; BLOCK] {
    let span = (BLOCK - 1).saturating_sub(pre_delay).max(1) as f32;
    std::array::from_fn(|n| (n.saturating_sub(pre_delay) as f32 / span).min(1.0))
}

/// Input spectra of every source, plain and high-passed once and twice.
struct Spectra<'a> {
    plain: &'a [C32],
    high: &'a [C32],
    bins: usize,
}

impl<'a> Spectra<'a> {
    fn new(plain: &'a [C32], high: &'a [C32], bins: usize) -> Self {
        Self { plain, high, bins }
    }

    fn plain(&self, s: usize, e: usize) -> &'a [C32] {
        &self.plain[(s * 2 + e) * self.bins..][..self.bins]
    }

    fn high(&self, band: usize, s: usize, e: usize) -> &'a [C32] {
        &self.high[((band * NUM_SOURCES + s) * 2 + e) * self.bins..][..self.bins]
    }
}

/// `acc += F[endpoint][ear] * (X + c1 * X1 + c2 * X2)[source][endpoint]` for both endpoints. A
/// flat shelf takes the plain product so the output is unchanged without directivity.
fn accumulate(
    acc: &mut [C32],
    spectra: &Spectra,
    filter: &[C32],
    shelf: Shelf,
    s: usize,
    ear: usize,
) {
    let bins = spectra.bins;
    for e in 0..2 {
        let x = spectra.plain(s, e);
        let f = &filter[(e * 2 + ear) * bins..][..bins];
        if shelf.is_flat() {
            for ((a, x), f) in acc.iter_mut().zip(x).zip(f) {
                *a += x * f;
            }
        } else {
            let (x1, x2) = (spectra.high(0, s, e), spectra.high(1, s, e));
            for ((((a, x), x1), x2), f) in acc.iter_mut().zip(x).zip(x1).zip(x2).zip(f) {
                *a += (x + x1 * shelf.c1 + x2 * shelf.c2) * f;
            }
        }
    }
}

fn inverse_into(
    plan: &dyn ComplexToReal<f32>,
    spectrum: &mut [C32],
    time: &mut [f32],
    scratch: &mut [C32],
) {
    // The fractional-delay phase ramp makes Nyquist complex; a real signal has neither part
    // imaginary and the transform rejects anything else.
    spectrum[0].im = 0.0;
    if let Some(last) = spectrum.last_mut() {
        last.im = 0.0;
    }
    if plan.process_with_scratch(spectrum, time, scratch).is_err() {
        time.fill(0.0);
    }
}

/// Fills `out` with the pair's filters: each endpoint's interpolated HRTF per ear times the
/// gain, the lagging ear delayed by the interpolated ITD (see `delay_spectrum`). `scale` folds in the
/// inverse FFT's missing 1/N.
fn build_filter(bank: &HrtfBank, cell: &BinauralCell, scale: f32, out: &mut [C32]) {
    let bins = bank.bins();
    for (e, &(az, el)) in cell.dirs.iter().enumerate() {
        let weights = bank.weights(az, el);
        let itd: f32 = weights.iter().map(|&(d, w)| w * bank.itd_samples(d)).sum();
        let lagging = match itd {
            t if t > 0.0 => Some(1),
            t if t < 0.0 => Some(0),
            _ => None,
        };
        for (ear, &which) in EARS.iter().enumerate() {
            let dst = &mut out[(e * 2 + ear) * bins..][..bins];
            dst.fill(C32::new(0.0, 0.0));
            for &(d, w) in &weights {
                let g = w * cell.gain * scale;
                if g == 0.0 {
                    continue;
                }
                for (o, h) in dst.iter_mut().zip(bank.spectrum(d, which)) {
                    *o += h * g;
                }
            }
            if lagging == Some(ear) {
                delay_spectrum(dst, itd.abs(), bank);
            }
        }
    }
}

/// Delays a spectrum by the interaural delay law: exactly `tau` samples below the exact-delay
/// corner, `tau` rounded to whole samples above the rounding corner, blended in between. Where
/// the delay is constant per band, a running product replaces a sine and cosine per bin; it
/// stays accurate in f64 over the few hundred bins of a block-sized FFT.
fn delay_spectrum(spec: &mut [C32], tau: f32, bank: &HrtfBank) {
    let n_fft = bank.n_fft() as f64;
    let blend = bank.blend_bins();
    let rounded = f64::from(tau.round());
    let tau = f64::from(tau);
    let rotate = |bins: &mut [C32], first: usize, delay: f64| {
        let step = Complex::from_polar(1.0, -TAU * delay / n_fft);
        let mut phase = Complex::from_polar(1.0, -TAU * delay * first as f64 / n_fft);
        for v in bins {
            *v *= C32::new(phase.re as f32, phase.im as f32);
            phase *= step;
        }
    };
    let (low, rest) = spec.split_at_mut(blend.start);
    let (mid, high) = rest.split_at_mut(blend.len());
    rotate(low, 0, tau);
    for (v, (k, &b)) in mid
        .iter_mut()
        .zip(bank.rounding_blend().iter().enumerate().skip(blend.start))
    {
        let delay = tau + (rounded - tau) * f64::from(b);
        let phase = Complex::from_polar(1.0, -TAU * delay * k as f64 / n_fft);
        *v *= C32::new(phase.re as f32, phase.im as f32);
    }
    rotate(high, blend.end, rounded);
}
