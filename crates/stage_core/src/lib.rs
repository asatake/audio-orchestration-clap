//! Stage geometry, stereo panning and binaural rendering for Orchestration Stage, run on fixed
//! internal blocks. Pure computation with no plugin framework dependency.

mod binaural;
#[cfg(all(test, feature = "embedded"))]
mod binaural_tests;
mod directivity;
#[cfg(all(test, feature = "embedded"))]
mod directivity_tests;
mod engine;
#[cfg(all(test, feature = "embedded"))]
mod engine_binaural_tests;
pub mod hrtf;
mod hrtf_bank;
#[cfg(all(test, feature = "embedded"))]
mod hrtf_bank_tests;
pub mod minphase;
mod mixer;
mod scene;
#[cfg(test)]
mod test_util;

pub use directivity::{Shelf, CORNER_HZ, MAX_ATTENUATION_DB};
pub use engine::{Engine, BLOCK};
pub use hrtf_bank::HrtfBank;
pub use mixer::Mixer;
pub use scene::{
    compute_binaural, compute_gains, BinauralCell, BinauralTargets, GainMatrix, Listener, Scene,
    Source, StereoGains, NUM_LISTENERS, NUM_SOURCES, R_REF,
};
