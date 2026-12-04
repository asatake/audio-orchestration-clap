//! HRTF data set: minimum-phase HRIRs plus interaural time differences on an elevation-ring
//! by azimuth grid. This module owns both the binary reader and writer so the converter in
//! `xtask` and the plugin cannot drift apart.

use std::fmt;

const MAGIC: [u8; 8] = *b"OSHRTF\0\0";
const VERSION: u32 = 1;
const HEADER_LEN: usize = 8 + 4 * 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ear {
    Left,
    Right,
}

/// Direction index order: 0 is the nadir, then each ring from the lowest elevation with azimuth
/// index `k` meaning plugin azimuth `k * 360 / az_count` degrees (clockwise seen from above,
/// 90 = right side), and the last index is the zenith.
#[derive(Clone, Debug, PartialEq)]
pub struct HrtfSet {
    pub sample_rate: f32,
    pub taps: usize,
    pub az_count: usize,
    /// Ascending and strictly inside (-90, 90); the poles are separate directions.
    pub ring_elevations_deg: Vec<f32>,
    /// Seconds per direction. Positive means the right ear lags.
    pub itd_s: Vec<f32>,
    /// Direction-major, then ear (left, right), then taps.
    pub hrir: Vec<f32>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HrtfFormatError {
    BadMagic,
    UnsupportedVersion(u32),
    Truncated,
    EmptyDimension,
    LengthMismatch { expected: usize, actual: usize },
    BadRingElevations,
    NonFinite,
}

impl fmt::Display for HrtfFormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic => write!(f, "bad magic"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported version {v}"),
            Self::Truncated => write!(f, "data shorter than the header"),
            Self::EmptyDimension => write!(f, "taps, az_count and ring_count must be non-zero"),
            Self::LengthMismatch { expected, actual } => {
                write!(f, "expected {expected} bytes, found {actual}")
            }
            Self::BadRingElevations => {
                write!(f, "ring elevations must be ascending and inside (-90, 90)")
            }
            Self::NonFinite => write!(f, "non-finite value"),
        }
    }
}

impl std::error::Error for HrtfFormatError {}

impl HrtfSet {
    pub fn direction_count(&self) -> usize {
        self.ring_elevations_deg.len() * self.az_count + 2
    }

    /// `(azimuth, elevation)` in degrees. Poles report azimuth 0.
    pub fn direction(&self, i: usize) -> (f32, f32) {
        if i == 0 {
            return (0.0, -90.0);
        }
        if i == self.direction_count() - 1 {
            return (0.0, 90.0);
        }
        let ring = (i - 1) / self.az_count;
        let k = (i - 1) % self.az_count;
        (
            k as f32 * 360.0 / self.az_count as f32,
            self.ring_elevations_deg[ring],
        )
    }

    pub fn hrir(&self, i: usize, ear: Ear) -> &[f32] {
        let e = match ear {
            Ear::Left => 0,
            Ear::Right => 1,
        };
        let start = (i * 2 + e) * self.taps;
        &self.hrir[start..start + self.taps]
    }

    pub fn itd(&self, i: usize) -> f32 {
        self.itd_s[i]
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(
            HEADER_LEN + 4 * (self.ring_elevations_deg.len() + self.itd_s.len() + self.hrir.len()),
        );
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&self.sample_rate.to_le_bytes());
        out.extend_from_slice(&(self.taps as u32).to_le_bytes());
        out.extend_from_slice(&(self.az_count as u32).to_le_bytes());
        out.extend_from_slice(&(self.ring_elevations_deg.len() as u32).to_le_bytes());
        for v in self
            .ring_elevations_deg
            .iter()
            .chain(&self.itd_s)
            .chain(&self.hrir)
        {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, HrtfFormatError> {
        if bytes.len() >= 8 && bytes[..8] != MAGIC {
            return Err(HrtfFormatError::BadMagic);
        }
        if bytes.len() < HEADER_LEN {
            return Err(HrtfFormatError::Truncated);
        }
        let u32_at =
            |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        let version = u32_at(8);
        if version != VERSION {
            return Err(HrtfFormatError::UnsupportedVersion(version));
        }
        let sample_rate = f32::from_bits(u32_at(12));
        let taps = u32_at(16) as usize;
        let az_count = u32_at(20) as usize;
        let ring_count = u32_at(24) as usize;
        if taps == 0 || az_count == 0 || ring_count == 0 {
            return Err(HrtfFormatError::EmptyDimension);
        }
        let expected =
            Self::byte_len(taps, az_count, ring_count).ok_or(HrtfFormatError::EmptyDimension)?;
        if bytes.len() != expected {
            return Err(HrtfFormatError::LengthMismatch {
                expected,
                actual: bytes.len(),
            });
        }
        let n_dirs = ring_count * az_count + 2;
        let mut floats = bytes[HEADER_LEN..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c));
        let ring_elevations_deg: Vec<f32> = floats.by_ref().take(ring_count).collect();
        let itd_s: Vec<f32> = floats.by_ref().take(n_dirs).collect();
        let hrir: Vec<f32> = floats.collect();

        let finite = |v: &[f32]| v.iter().all(|x| x.is_finite());
        if !sample_rate.is_finite()
            || sample_rate <= 0.0
            || !finite(&ring_elevations_deg)
            || !finite(&itd_s)
            || !finite(&hrir)
        {
            return Err(HrtfFormatError::NonFinite);
        }
        let in_range = ring_elevations_deg.iter().all(|&e| e > -90.0 && e < 90.0);
        let ascending = ring_elevations_deg.windows(2).all(|w| w[0] < w[1]);
        if !in_range || !ascending {
            return Err(HrtfFormatError::BadRingElevations);
        }
        Ok(Self {
            sample_rate,
            taps,
            az_count,
            ring_elevations_deg,
            itd_s,
            hrir,
        })
    }

    /// Total encoded size, or `None` on overflow (hostile headers).
    fn byte_len(taps: usize, az_count: usize, ring_count: usize) -> Option<usize> {
        let n_dirs = ring_count.checked_mul(az_count)?.checked_add(2)?;
        let floats = n_dirs
            .checked_mul(2)?
            .checked_mul(taps)?
            .checked_add(ring_count)?
            .checked_add(n_dirs)?;
        floats.checked_mul(4)?.checked_add(HEADER_LEN)
    }

    /// Barycentric weights of the three grid directions whose triangle contains `(az, el)`.
    /// The grid is a strip of quads between rings, split along one diagonal, plus a fan to each
    /// pole, so no search is needed. Weights are non-negative, sum to 1 and vary continuously.
    pub fn weights(&self, az_deg: f32, el_deg: f32) -> [(usize, f32); 3] {
        let n = self.az_count;
        let rings = self.ring_elevations_deg.len();
        let step = 360.0 / n as f32;
        let az = az_deg.rem_euclid(360.0);
        let el = el_deg.clamp(-90.0, 90.0);

        let scaled = az / step;
        let floor = scaled.floor();
        let k = (floor as usize) % n;
        let k1 = (k + 1) % n;
        // rem_euclid can round a tiny negative input up to exactly 360, making `scaled == n`.
        let u = (scaled - floor).clamp(0.0, 1.0);

        let idx = |ring: usize, k: usize| 1 + ring * n + k;
        let zenith = rings * n + 1;
        let els = &self.ring_elevations_deg;

        let top = els[rings - 1];
        if el > top {
            let t = ((el - top) / (90.0 - top)).clamp(0.0, 1.0);
            return [
                (idx(rings - 1, k), (1.0 - t) * (1.0 - u)),
                (idx(rings - 1, k1), (1.0 - t) * u),
                (zenith, t),
            ];
        }
        let bottom = els[0];
        if el < bottom {
            let t = ((bottom - el) / (bottom + 90.0)).clamp(0.0, 1.0);
            return [
                (idx(0, k), (1.0 - t) * (1.0 - u)),
                (idx(0, k1), (1.0 - t) * u),
                (0, t),
            ];
        }
        if rings == 1 {
            return [(idx(0, k), 1.0 - u), (idx(0, k1), u), (idx(0, k), 0.0)];
        }

        let i = els
            .partition_point(|&e| e <= el)
            .saturating_sub(1)
            .min(rings - 2);
        let t = ((el - els[i]) / (els[i + 1] - els[i])).clamp(0.0, 1.0);
        let (a, b, c, d) = (idx(i, k), idx(i, k1), idx(i + 1, k), idx(i + 1, k1));
        if u + t <= 1.0 {
            [(a, 1.0 - u - t), (b, u), (c, t)]
        } else {
            [(b, 1.0 - t), (c, 1.0 - u), (d, u + t - 1.0)]
        }
    }
}

#[cfg(feature = "embedded")]
pub fn embedded() -> &'static HrtfSet {
    static SET: std::sync::OnceLock<HrtfSet> = std::sync::OnceLock::new();
    SET.get_or_init(|| {
        HrtfSet::from_bytes(include_bytes!("../data/hrtf.bin"))
            .expect("embedded hrtf.bin is validated by `cargo xtask hrtf` when generated")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic() -> HrtfSet {
        let ring_elevations_deg = vec![-30.0, 0.0, 40.0];
        let (taps, az_count) = (4, 8);
        let n_dirs = ring_elevations_deg.len() * az_count + 2;
        HrtfSet {
            sample_rate: 48_000.0,
            taps,
            az_count,
            ring_elevations_deg,
            itd_s: (0..n_dirs).map(|i| i as f32 * 1e-5).collect(),
            hrir: (0..n_dirs * 2 * taps)
                .map(|i| i as f32 * 0.5 - 3.0)
                .collect(),
        }
    }

    fn weight_of(w: &[(usize, f32); 3], idx: usize) -> f32 {
        w.iter().filter(|&&(i, _)| i == idx).map(|&(_, x)| x).sum()
    }

    /// A per-direction scalar blended by the weights, to compare neighbouring queries.
    fn blend(set: &HrtfSet, az: f32, el: f32) -> f32 {
        set.weights(az, el)
            .iter()
            .map(|&(i, w)| w * (i as f32 * 0.37).sin())
            .sum()
    }

    #[test]
    fn bytes_round_trip() {
        let set = synthetic();
        assert_eq!(HrtfSet::from_bytes(&set.to_bytes()), Ok(set));
    }

    #[test]
    fn rejects_truncated_and_extended_data() {
        let bytes = synthetic().to_bytes();
        assert!(matches!(
            HrtfSet::from_bytes(&bytes[..bytes.len() - 1]),
            Err(HrtfFormatError::LengthMismatch { .. })
        ));
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(matches!(
            HrtfSet::from_bytes(&longer),
            Err(HrtfFormatError::LengthMismatch { .. })
        ));
        assert_eq!(
            HrtfSet::from_bytes(&bytes[..10]),
            Err(HrtfFormatError::Truncated)
        );
    }

    #[test]
    fn rejects_bad_magic_and_version() {
        let mut bytes = synthetic().to_bytes();
        bytes[0] = b'X';
        assert_eq!(HrtfSet::from_bytes(&bytes), Err(HrtfFormatError::BadMagic));
        let mut bytes = synthetic().to_bytes();
        bytes[8] = 2;
        assert_eq!(
            HrtfSet::from_bytes(&bytes),
            Err(HrtfFormatError::UnsupportedVersion(2))
        );
    }

    #[test]
    fn rejects_zero_dimensions() {
        let mut bytes = synthetic().to_bytes();
        bytes[16..20].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(
            HrtfSet::from_bytes(&bytes),
            Err(HrtfFormatError::EmptyDimension)
        );
    }

    #[test]
    fn rejects_bad_ring_elevations_and_non_finite_values() {
        let mut set = synthetic();
        set.ring_elevations_deg = vec![0.0, -30.0, 40.0];
        assert_eq!(
            HrtfSet::from_bytes(&set.to_bytes()),
            Err(HrtfFormatError::BadRingElevations)
        );
        let mut set = synthetic();
        set.ring_elevations_deg[2] = 90.0;
        assert_eq!(
            HrtfSet::from_bytes(&set.to_bytes()),
            Err(HrtfFormatError::BadRingElevations)
        );
        let mut set = synthetic();
        set.hrir[3] = f32::NAN;
        assert_eq!(
            HrtfSet::from_bytes(&set.to_bytes()),
            Err(HrtfFormatError::NonFinite)
        );
    }

    #[test]
    fn exact_grid_directions_get_full_weight() {
        let set = synthetic();
        for i in 0..set.direction_count() {
            let (az, el) = set.direction(i);
            let w = set.weights(az, el);
            assert!((weight_of(&w, i) - 1.0).abs() < 1e-5, "direction {i}");
        }
    }

    #[test]
    fn poles_get_full_weight_at_any_azimuth() {
        let set = synthetic();
        let zenith = set.direction_count() - 1;
        for az in [0.0, 17.0, 123.4, 359.0] {
            assert!((weight_of(&set.weights(az, 90.0), zenith) - 1.0).abs() < 1e-6);
            assert!((weight_of(&set.weights(az, -90.0), 0) - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn weights_are_non_negative_and_sum_to_one() {
        let set = synthetic();
        for az in (-400..800).step_by(7) {
            for el in (-100..=100).step_by(3) {
                let w = set.weights(az as f32 + 0.3, el as f32 + 0.1);
                assert!(w.iter().all(|&(_, x)| x >= -1e-6), "az {az} el {el}");
                let total: f32 = w.iter().map(|&(_, x)| x).sum();
                assert!((total - 1.0).abs() < 1e-5, "az {az} el {el}");
            }
        }
    }

    #[test]
    fn weights_are_continuous_across_wrap_and_ring_boundaries() {
        let set = synthetic();
        for el in [-80.0, -30.0, -10.0, 0.0, 20.0, 40.0, 70.0] {
            let d = (blend(&set, 359.9999, el) - blend(&set, 0.0, el)).abs();
            assert!(d < 1e-3, "wrap at el {el}: {d}");
        }
        for az in [0.0, 10.0, 22.5, 100.0, 300.0] {
            for ring_el in [-30.0, 0.0, 40.0] {
                let d = (blend(&set, az, ring_el - 1e-3) - blend(&set, az, ring_el + 1e-3)).abs();
                assert!(d < 1e-3, "ring {ring_el} at az {az}: {d}");
            }
        }
    }

    #[cfg(feature = "embedded")]
    mod embedded_data {
        use super::super::*;

        fn energy(x: &[f32]) -> f32 {
            x.iter().map(|v| v * v).sum()
        }

        fn nearest(set: &HrtfSet, az: f32, el: f32) -> usize {
            let w = set.weights(az, el);
            w.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0
        }

        #[test]
        fn has_the_expected_layout() {
            let set = embedded();
            assert_eq!(set.sample_rate, 48_000.0);
            assert_eq!(set.taps, 128);
            assert_eq!(set.az_count, 72);
            let expected = [
                -81.0, -75.0, -64.8, -60.0, -54.0, -45.0, -35.3, -30.0, -25.0, -17.5, -15.0, 0.0,
                15.0, 17.5, 25.0, 30.0, 35.3, 45.0, 54.0, 60.0, 64.8, 75.0,
            ];
            assert_eq!(set.ring_elevations_deg.len(), expected.len());
            for (a, b) in set.ring_elevations_deg.iter().zip(expected) {
                assert!((a - b).abs() < 1e-3, "{a} vs {b}");
            }
            assert_eq!(set.direction_count(), 22 * 72 + 2);
        }

        #[test]
        fn right_side_source_reaches_the_right_ear_first_and_louder() {
            let set = embedded();
            let i = nearest(set, 90.0, 0.0);
            let itd_ms = set.itd(i) * 1e3;
            assert!((-0.95..=-0.6).contains(&itd_ms), "{itd_ms}");
            assert!(energy(set.hrir(i, Ear::Right)) > energy(set.hrir(i, Ear::Left)));
        }

        #[test]
        fn left_side_source_reaches_the_left_ear_first_and_louder() {
            let set = embedded();
            let i = nearest(set, 270.0, 0.0);
            let itd_ms = set.itd(i) * 1e3;
            assert!((0.6..=0.95).contains(&itd_ms), "{itd_ms}");
            assert!(energy(set.hrir(i, Ear::Left)) > energy(set.hrir(i, Ear::Right)));
        }

        #[test]
        fn frontal_itd_is_nearly_zero() {
            let set = embedded();
            assert!(set.itd(nearest(set, 0.0, 0.0)).abs() * 1e3 < 0.05);
        }

        #[test]
        fn itd_is_antisymmetric_about_the_median_plane() {
            let set = embedded();
            for az in (5..180).step_by(5) {
                let a = set.itd(nearest(set, az as f32, 0.0));
                let b = set.itd(nearest(set, 360.0 - az as f32, 0.0));
                assert!((a + b).abs() * 1e3 < 0.1, "az {az}: {a} vs {b}");
            }
        }
    }
}
