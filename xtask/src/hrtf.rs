//! `cargo xtask hrtf`: converts a SADIE II SimpleFreeFieldHRIR SOFA file into the compact binary
//! that `stage_core::hrtf` embeds.

use anyhow::{bail, ensure, Context, Result};
use hdf5_pure::{AttrValue, File};
use stage_core::hrtf::HrtfSet;
use stage_core::minphase::{self, Fft, FADE_TAPS};
use std::path::{Path, PathBuf};

const N_FFT: usize = 4096;
const AZ_COUNT: usize = 72;
const DEFAULT_TAPS: usize = 128;
const DEFAULT_OUT: &str = "crates/stage_core/data/hrtf.bin";
const AZ_TOLERANCE_DEG: f64 = 1e-6;

const MAX_MIN_PHASE_ERR_DB: f64 = 0.1;
const MAX_TRUNCATION_ERR_DB: f64 = 1.5;
const MAX_ITD_S: f64 = 1.0e-3;
const MAX_ITD_JUMP_SAMPLES: f64 = 6.0;
const MAX_MODEL_LAG_ERR_SAMPLES: f64 = 0.5;

pub struct Args {
    sofa: PathBuf,
    taps: usize,
    out: Option<PathBuf>,
}

impl Args {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut args = args.into_iter();
        let mut sofa = None;
        let mut taps = DEFAULT_TAPS;
        let mut out = None;
        while let Some(a) = args.next() {
            match a.as_str() {
                "--taps" => {
                    taps = args
                        .next()
                        .context("--taps needs a value")?
                        .parse()
                        .context("--taps must be an integer")?;
                }
                "--out" => out = Some(PathBuf::from(args.next().context("--out needs a value")?)),
                _ if a.starts_with("--") => bail!("unknown option {a}"),
                _ if sofa.is_none() => sofa = Some(PathBuf::from(a)),
                _ => bail!("unexpected argument {a}"),
            }
        }
        ensure!(
            taps > FADE_TAPS && taps <= N_FFT / 2,
            "--taps must be in {}..={}",
            FADE_TAPS + 1,
            N_FFT / 2
        );
        Ok(Self {
            sofa: sofa.context("usage: cargo xtask hrtf <SOFA file> [--taps N] [--out PATH]")?,
            taps,
            out,
        })
    }
}

pub fn run(args: Args) -> Result<()> {
    // Resolved before the working directory moves to the workspace root.
    let sofa = args
        .sofa
        .canonicalize()
        .with_context(|| format!("cannot open {}", args.sofa.display()))?;
    let out = args.out.map(|p| std::path::absolute(&p)).transpose()?;
    nice_plug_xtask::chdir_workspace_root()?;
    let out = out.unwrap_or_else(|| PathBuf::from(DEFAULT_OUT));

    let source = Sofa::read(&sofa)?;
    let set = convert(&source, args.taps)?;

    let bytes = set.to_bytes();
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&out, &bytes).with_context(|| format!("cannot write {}", out.display()))?;
    let reread = HrtfSet::from_bytes(&std::fs::read(&out)?)?;
    ensure!(reread == set, "re-read data differs from what was written");
    println!(
        "wrote {} ({} directions, {} bytes)",
        out.display(),
        set.direction_count(),
        bytes.len()
    );
    Ok(())
}

struct Sofa {
    fs: f64,
    n: usize,
    ir: Vec<f64>,
    pos: Vec<f64>,
}

impl Sofa {
    fn read(path: &Path) -> Result<Self> {
        let f = File::open(path).context("not a readable HDF5/SOFA file")?;
        match f.root().attrs()?.get("SOFAConventions") {
            Some(AttrValue::String(s) | AttrValue::AsciiString(s))
                if s == "SimpleFreeFieldHRIR" => {}
            Some(AttrValue::StringSized { value, .. }) if value == "SimpleFreeFieldHRIR" => {}
            other => bail!("SOFAConventions is not SimpleFreeFieldHRIR: {other:?}"),
        }

        let ds = f.dataset("Data.IR")?;
        let shape = ds.shape()?;
        ensure!(
            shape.len() == 3 && shape[1] == 2,
            "Data.IR must have shape (M, 2, N), found {shape:?}"
        );
        let (m, n) = (shape[0] as usize, shape[2] as usize);
        let ir = ds.read_f64()?;
        ensure!(
            ir.len() == m * 2 * n,
            "Data.IR size does not match its shape"
        );

        let pos_ds = f.dataset("SourcePosition")?;
        let pos_shape = pos_ds.shape()?;
        ensure!(
            pos_shape == [m as u64, 3],
            "SourcePosition must have shape ({m}, 3), found {pos_shape:?}"
        );
        let pos = pos_ds.read_f64()?;

        let rates = f.dataset("Data.SamplingRate")?.read_f64()?;
        ensure!(rates.len() == 1, "Data.SamplingRate must be a scalar");
        ensure!(
            ir.iter().chain(&pos).all(|v| v.is_finite()),
            "non-finite value in the SOFA data"
        );
        Ok(Self {
            fs: rates[0],
            n,
            ir,
            pos,
        })
    }

    fn ear(&self, dir: usize, ear: usize) -> &[f64] {
        let start = (dir * 2 + ear) * self.n;
        &self.ir[start..start + self.n]
    }
}

struct Grid {
    nadir: usize,
    zenith: usize,
    /// Ring elevation (deg) and, per plugin azimuth index, the SOFA measurement index.
    rings: Vec<(f64, Vec<usize>)>,
}

fn build_grid(src: &Sofa) -> Result<Grid> {
    let m = src.pos.len() / 3;
    let (mut nadir, mut zenith) = (Vec::new(), Vec::new());
    let mut by_key: std::collections::BTreeMap<i64, Vec<usize>> = Default::default();
    for i in 0..m {
        let el = src.pos[i * 3 + 1];
        if (el + 90.0).abs() < 1e-6 {
            nadir.push(i);
        } else if (el - 90.0).abs() < 1e-6 {
            zenith.push(i);
        } else {
            by_key
                .entry((el * 1000.0).round() as i64)
                .or_default()
                .push(i);
        }
    }
    ensure!(
        nadir.len() == 1 && zenith.len() == 1,
        "expected exactly one nadir and one zenith measurement, found {} and {}",
        nadir.len(),
        zenith.len()
    );

    let step = 360.0 / AZ_COUNT as f64;
    let mut rings = Vec::new();
    for (key, members) in by_key {
        let mut lookup = Vec::with_capacity(AZ_COUNT);
        for k in 0..AZ_COUNT {
            let want = (360.0 - step * k as f64).rem_euclid(360.0);
            let found = members.iter().copied().find(|&i| {
                let d = (src.pos[i * 3] - want).rem_euclid(360.0);
                d.min(360.0 - d) < AZ_TOLERANCE_DEG
            });
            lookup.push(found.with_context(|| {
                format!(
                    "ring {:.3} deg has no measurement at SOFA azimuth {want}",
                    key as f64 / 1000.0
                )
            })?);
        }
        rings.push((key as f64 / 1000.0, lookup));
    }
    Ok(Grid {
        nadir: nadir[0],
        zenith: zenith[0],
        rings,
    })
}

#[derive(Default)]
struct Report {
    min_phase_err_db: f64,
    band_err_db: Vec<f64>,
    tail_db: f64,
}

struct Direction {
    left: Vec<f64>,
    right: Vec<f64>,
    /// Stored ITD in samples: the raw interaural lag minus the lag the min-phase pair already has.
    itd_samples: f64,
    lag_min: f64,
    /// Difference between the raw lag and the lag of the played model (min-phase pair with the
    /// stored ITD applied).
    model_err: f64,
}

fn convert(src: &Sofa, taps: usize) -> Result<HrtfSet> {
    ensure!(
        (8_000.0..=192_000.0).contains(&src.fs),
        "implausible sampling rate {}",
        src.fs
    );
    ensure!(
        src.n <= N_FFT / 2,
        "IR length {} too long for the FFT size",
        src.n
    );
    let grid = build_grid(src)?;
    let fft = Fft::new(N_FFT);
    let max_lag = (1.5e-3 * src.fs).round() as usize;

    let mut order = vec![grid.nadir];
    for (_, lookup) in &grid.rings {
        order.extend(lookup);
    }
    order.push(grid.zenith);

    let mut report = Report {
        tail_db: f64::NEG_INFINITY,
        ..Default::default()
    };
    let mut dirs = Vec::with_capacity(order.len());
    for &i in &order {
        let (l, r) = (src.ear(i, 0), src.ear(i, 1));
        let lag = |l: &[f64], r: &[f64]| {
            minphase::itd_samples(l, r, src.fs, &fft, 750.0, 1500.0, max_lag)
        };
        let lag_raw = lag(l, r);
        let left = process_ear(l, taps, &fft, src.fs, &mut report);
        let right = process_ear(r, taps, &fft, src.fs, &mut report);
        // Minimum-phase conversion keeps part of the interaural delay in the pair itself, so
        // only the remainder is stored; storing lag_raw would count that part twice.
        let lag_min = lag(&left, &right);
        let itd = lag_raw - lag_min;
        let model_err = lag(&left, &minphase::delay(&right, itd, &fft)) - lag_raw;
        dirs.push(Direction {
            left,
            right,
            itd_samples: itd,
            lag_min,
            model_err,
        });
    }

    check_and_print(&report, &dirs, &grid, src.fs, taps)?;

    let mut hrir = Vec::with_capacity(dirs.len() * 2 * taps);
    for d in &dirs {
        hrir.extend(d.left.iter().chain(&d.right).map(|&v| v as f32));
    }
    Ok(HrtfSet {
        sample_rate: src.fs as f32,
        taps,
        az_count: AZ_COUNT,
        ring_elevations_deg: grid.rings.iter().map(|(el, _)| *el as f32).collect(),
        itd_s: dirs
            .iter()
            .map(|d| (d.itd_samples / src.fs) as f32)
            .collect(),
        hrir,
    })
}

fn process_ear(ir: &[f64], taps: usize, fft: &Fft, fs: f64, report: &mut Report) -> Vec<f64> {
    let orig = fft.spectrum(ir);
    let peak = orig.iter().map(|v| v.norm()).fold(0.0, f64::max);
    let full = minphase::min_phase(ir, fft, 1e-5);

    let min_spec = fft.spectrum(&full);
    let bin_hz = fs / fft.n as f64;
    for k in 0..fft.n / 2 {
        let f = k as f64 * bin_hz;
        if (100.0..=16_000.0).contains(&f) && orig[k].norm() > peak * 1e-4 {
            let err = 20.0 * (min_spec[k].norm() / orig[k].norm()).log10();
            report.min_phase_err_db = report.min_phase_err_db.max(err.abs());
        }
    }

    let total: f64 = full.iter().map(|v| v * v).sum();
    let tail: f64 = full[taps..].iter().map(|v| v * v).sum();
    report.tail_db = report.tail_db.max(10.0 * (tail / total).max(1e-30).log10());

    let mut h = full[..taps].to_vec();
    minphase::fade_tail(&mut h, FADE_TAPS);

    let trunc_spec = fft.spectrum(&h);
    for centre in third_octave_centres() {
        let (lo, hi) = (
            centre * 2f64.powf(-1.0 / 6.0),
            centre * 2f64.powf(1.0 / 6.0),
        );
        let (mut p_orig, mut p_trunc, mut count) = (0.0, 0.0, 0);
        for k in 1..fft.n / 2 {
            let f = k as f64 * bin_hz;
            if f >= lo && f < hi {
                p_orig += orig[k].norm_sqr();
                p_trunc += trunc_spec[k].norm_sqr();
                count += 1;
            }
        }
        if count > 0 && p_orig > 0.0 {
            report
                .band_err_db
                .push((10.0 * (p_trunc / p_orig).log10()).abs());
        }
    }
    h
}

fn third_octave_centres() -> impl Iterator<Item = f64> {
    (-30..=30)
        .map(|k| 1000.0 * 2f64.powf(k as f64 / 3.0))
        .filter(|f| (100.0..=16_000.0).contains(f))
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * p).round() as usize]
}

fn check_and_print(
    report: &Report,
    dirs: &[Direction],
    grid: &Grid,
    fs: f64,
    taps: usize,
) -> Result<()> {
    let mut bands = report.band_err_db.clone();
    bands.sort_by(f64::total_cmp);
    ensure!(!bands.is_empty(), "no band comparisons were made");
    let (worst, p99, median) = (
        *bands.last().unwrap_or(&0.0),
        percentile(&bands, 0.99),
        percentile(&bands, 0.5),
    );

    // Direction order: nadir, rings in order, zenith.
    let index = |ring: usize, k: usize| 1 + ring * AZ_COUNT + k;
    let itd_ms = |i: usize| dirs[i].itd_samples / fs * 1e3;
    let max_itd_s = dirs
        .iter()
        .map(|d| d.itd_samples.abs() / fs)
        .fold(0.0, f64::max);

    let mut max_jump = 0.0f64;
    for ring in 0..grid.rings.len() {
        for k in 0..AZ_COUNT {
            let d = dirs[index(ring, k)].itd_samples
                - dirs[index(ring, (k + 1) % AZ_COUNT)].itd_samples;
            max_jump = max_jump.max(d.abs());
        }
    }

    let mut lag_min: Vec<f64> = dirs.iter().map(|d| d.lag_min.abs()).collect();
    lag_min.sort_by(f64::total_cmp);
    let worst_model_err = dirs.iter().map(|d| d.model_err.abs()).fold(0.0, f64::max);

    let equator = grid.rings.iter().position(|(el, _)| el.abs() < 1e-3);
    let equator = equator.context("no ring at elevation 0")?;
    let right = itd_ms(index(equator, AZ_COUNT / 4));
    let left = itd_ms(index(equator, 3 * AZ_COUNT / 4));
    let antisym = (0..AZ_COUNT)
        .map(|k| {
            (dirs[index(equator, k)].itd_samples
                + dirs[index(equator, (AZ_COUNT - k) % AZ_COUNT)].itd_samples)
                .abs()
        })
        .fold(0.0, f64::max);

    println!(
        "HRTF conversion report ({taps} taps, {} directions)",
        dirs.len()
    );
    println!(
        "  min-phase magnitude error (100 Hz-16 kHz): max {:.4} dB (limit {MAX_MIN_PHASE_ERR_DB})",
        report.min_phase_err_db
    );
    println!(
        "  truncation error (1/3-octave, power): worst {worst:.2} dB / p99 {p99:.2} dB / median {median:.2} dB (limit {MAX_TRUNCATION_ERR_DB})"
    );
    println!(
        "  tail energy beyond {taps} taps: worst {:.1} dB",
        report.tail_db
    );
    println!(
        "  ITD: max {:.3} ms (limit {:.1}); plugin az 90 el 0 {right:+.3} ms, az 270 el 0 {left:+.3} ms",
        max_itd_s * 1e3,
        MAX_ITD_S * 1e3
    );
    println!(
        "  interaural lag kept by the min-phase pair: worst {:.2} / median {:.2} samples (|lag|)",
        lag_min.last().unwrap_or(&0.0),
        percentile(&lag_min, 0.5)
    );
    println!(
        "  model lag (min-phase + stored ITD) vs raw: worst {worst_model_err:.3} samples (limit {MAX_MODEL_LAG_ERR_SAMPLES})"
    );
    println!(
        "  ITD max neighbour jump {max_jump:.2} samples (limit {MAX_ITD_JUMP_SAMPLES}); max antisymmetry error on el 0 {:.2} samples ({:.3} ms)",
        antisym,
        antisym / fs * 1e3
    );

    ensure!(
        report.min_phase_err_db < MAX_MIN_PHASE_ERR_DB,
        "minimum-phase magnitude error too large"
    );
    ensure!(worst <= MAX_TRUNCATION_ERR_DB, "truncation error too large");
    ensure!(max_itd_s <= MAX_ITD_S, "ITD exceeds {} ms", MAX_ITD_S * 1e3);
    ensure!(
        right < 0.0 && left > 0.0,
        "ITD sign is wrong: az 90 must be negative and az 270 positive"
    );
    ensure!(
        worst_model_err <= MAX_MODEL_LAG_ERR_SAMPLES,
        "model interaural lag deviates from the raw lag"
    );
    ensure!(
        max_jump <= MAX_ITD_JUMP_SAMPLES,
        "ITD jumps between neighbouring azimuths"
    );
    Ok(())
}
