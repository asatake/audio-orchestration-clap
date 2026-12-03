use crate::stage_geom::{grid_spacing, DEFAULT_GRID_INDEX};
use nice_plug::prelude::*;
use stage_core::{Listener, Scene, Source, NUM_LISTENERS, NUM_SOURCES};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;

pub const SOURCE_X_RANGE: (f32, f32) = (-16.0, 16.0);
pub const SOURCE_Y_RANGE: (f32, f32) = (-16.0, 16.0);
pub const SOURCE_Z_RANGE: (f32, f32) = (-16.0, 16.0);
pub const SOURCE_SIZE_RANGE: (f32, f32) = (0.5, 12.0);
pub const LISTENER_X_RANGE: (f32, f32) = (-16.0, 16.0);
pub const LISTENER_Y_RANGE: (f32, f32) = (-16.0, 16.0);
pub const LISTENER_Z_RANGE: (f32, f32) = (-16.0, 16.0);
pub const YAW_RANGE: (f32, f32) = (-180.0, 180.0);
pub const GAIN_DB_RANGE: (f32, f32) = (-60.0, 12.0);

fn linear(range: (f32, f32)) -> FloatRange {
    FloatRange::Linear {
        min: range.0,
        max: range.1,
    }
}

/// Slot 1 sits at the centre; the others are spread on a two-row arc facing the listener so that
/// enabling more sources does not stack them on one point.
fn default_source_position(slot: usize) -> (f32, f32) {
    if slot == 0 {
        return (0.0, 4.0);
    }
    let i = (slot - 1) as f32;
    let last = (NUM_SOURCES - 2) as f32;
    let angle = (-80.0 + 160.0 * i / last).to_radians();
    let radius = if (slot - 1).is_multiple_of(2) {
        5.0
    } else {
        9.0
    };
    (radius * angle.sin(), 1.0 + radius * angle.cos())
}

#[derive(Params)]
pub struct SourceParams {
    #[id = "son"]
    pub on: BoolParam,
    #[id = "sx"]
    pub x: FloatParam,
    #[id = "sy"]
    pub y: FloatParam,
    #[id = "sz"]
    pub z: FloatParam,
    #[id = "sw"]
    pub w: FloatParam,
    #[id = "sd"]
    pub d: FloatParam,
    #[id = "syaw"]
    pub yaw: FloatParam,
    #[id = "sgain"]
    pub gain: FloatParam,
}

impl SourceParams {
    fn new(slot: usize) -> Self {
        let (x, y) = default_source_position(slot);
        Self {
            on: BoolParam::new("On", slot == 0),
            x: FloatParam::new("X", x, linear(SOURCE_X_RANGE))
                .with_unit(" m")
                .with_step_size(0.01),
            y: FloatParam::new("Y", y, linear(SOURCE_Y_RANGE))
                .with_unit(" m")
                .with_step_size(0.01),
            z: FloatParam::new("Z", 0.0, linear(SOURCE_Z_RANGE))
                .with_unit(" m")
                .with_step_size(0.01),
            w: FloatParam::new("Width", 1.5, linear(SOURCE_SIZE_RANGE))
                .with_unit(" m")
                .with_step_size(0.01),
            d: FloatParam::new("Depth", 1.5, linear(SOURCE_SIZE_RANGE))
                .with_unit(" m")
                .with_step_size(0.01),
            yaw: FloatParam::new("Yaw", 0.0, linear(YAW_RANGE))
                .with_unit("°")
                .with_step_size(0.1),
            gain: FloatParam::new("Gain", 0.0, linear(GAIN_DB_RANGE))
                .with_unit(" dB")
                .with_step_size(0.1),
        }
    }

    fn to_source(&self) -> Source {
        Source {
            on: self.on.value(),
            x: self.x.value(),
            y: self.y.value(),
            z: self.z.value(),
            w: self.w.value(),
            d: self.d.value(),
            yaw_deg: self.yaw.value(),
            gain_db: self.gain.value(),
        }
    }
}

#[derive(Params)]
pub struct ListenerParams {
    #[id = "lon"]
    pub on: BoolParam,
    #[id = "lpx"]
    pub x: FloatParam,
    #[id = "lpy"]
    pub y: FloatParam,
    #[id = "lpz"]
    pub z: FloatParam,
    #[id = "lyaw"]
    pub yaw: FloatParam,
    #[id = "lbin"]
    pub binaural: BoolParam,
}

/// ME 1 at the centre, ME 2 and ME 3 to its left and right.
fn default_listener_position(slot: usize) -> (f32, f32) {
    match slot {
        0 => (0.0, -4.0),
        1 => (-4.0, -4.0),
        _ => (4.0, -4.0),
    }
}

impl ListenerParams {
    fn new(slot: usize) -> Self {
        let (x, y) = default_listener_position(slot);
        Self {
            on: BoolParam::new("On", slot == 0),
            x: FloatParam::new("X", x, linear(LISTENER_X_RANGE))
                .with_unit(" m")
                .with_step_size(0.01),
            y: FloatParam::new("Y", y, linear(LISTENER_Y_RANGE))
                .with_unit(" m")
                .with_step_size(0.01),
            z: FloatParam::new("Z", 0.0, linear(LISTENER_Z_RANGE))
                .with_unit(" m")
                .with_step_size(0.01),
            yaw: FloatParam::new("Yaw", 0.0, linear(YAW_RANGE))
                .with_unit("°")
                .with_step_size(0.1),
            binaural: BoolParam::new("Binaural", false),
        }
    }

    fn to_listener(&self) -> Listener {
        Listener {
            on: self.on.value(),
            x: self.x.value(),
            y: self.y.value(),
            z: self.z.value(),
            yaw_deg: self.yaw.value(),
            binaural: self.binaural.value(),
        }
    }
}

#[derive(Params)]
pub struct StageParams {
    #[nested(array, group = "Source")]
    pub sources: [SourceParams; NUM_SOURCES],

    #[nested(array, group = "Me")]
    pub listeners: [ListenerParams; NUM_LISTENERS],

    #[id = "master"]
    pub master: FloatParam,

    /// Editor-only settings saved with the song; deliberately not automatable parameters.
    #[persist = "snap_on"]
    pub snap_on: Arc<AtomicBool>,

    /// Index into `stage_geom::GRID_SPACINGS`.
    #[persist = "snap_grid"]
    pub snap_grid: Arc<AtomicU8>,
}

impl Default for StageParams {
    fn default() -> Self {
        Self {
            sources: std::array::from_fn(SourceParams::new),
            listeners: std::array::from_fn(ListenerParams::new),
            master: FloatParam::new("Master", 0.0, linear(GAIN_DB_RANGE))
                .with_unit(" dB")
                .with_step_size(0.1),
            snap_on: Arc::new(AtomicBool::new(true)),
            snap_grid: Arc::new(AtomicU8::new(DEFAULT_GRID_INDEX as u8)),
        }
    }
}

impl StageParams {
    pub fn snap_enabled(&self) -> bool {
        self.snap_on.load(Ordering::Relaxed)
    }

    pub fn grid_index(&self) -> usize {
        self.snap_grid.load(Ordering::Relaxed) as usize
    }

    pub fn grid_spacing(&self) -> f32 {
        grid_spacing(self.grid_index())
    }

    pub fn to_scene(&self) -> Scene {
        Scene {
            sources: std::array::from_fn(|i| self.sources[i].to_source()),
            listeners: std::array::from_fn(|i| self.listeners[i].to_listener()),
            master_gain_db: self.master.value(),
        }
    }
}
