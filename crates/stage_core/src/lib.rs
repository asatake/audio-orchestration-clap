//! Stage geometry, panning and block mixing for Orchestration Stage. Pure computation with no
//! plugin framework dependency.

mod engine;
pub mod hrtf;
mod mixer;
mod scene;

pub use engine::{Engine, BLOCK};
pub use mixer::Mixer;
pub use scene::{
    compute_gains, GainMatrix, Listener, Scene, Source, NUM_LISTENERS, NUM_SOURCES, R_REF,
};
