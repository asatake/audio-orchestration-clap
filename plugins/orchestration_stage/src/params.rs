use crate::camera::Camera;
use crate::stage_geom::{grid_spacing, DEFAULT_GRID_INDEX};
use nice_plug::prelude::*;
use nice_plug_core::plugin::{ParamValue, PluginState};
use stage_core::{Listener, Scene, Source, NUM_LISTENERS, NUM_SOURCES};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, RwLock};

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
    #[id = "smute"]
    pub mute: BoolParam,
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
    #[id = "sdir"]
    pub directivity: FloatParam,
}

impl SourceParams {
    fn new(slot: usize) -> Self {
        let (x, y) = default_source_position(slot);
        Self {
            on: BoolParam::new("On", slot == 0),
            mute: BoolParam::new("Mute", false),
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
            directivity: FloatParam::new("Directivity", 0.0, linear((0.0, 1.0)))
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
        }
    }

    /// Enabled and not muted.
    pub fn is_audible(&self) -> bool {
        self.on.value() && !self.mute.value()
    }

    /// The renderer has no notion of mute: a muted source is off to it, which gives mute the
    /// same click-free fade as disabling the source.
    pub fn to_source(&self) -> Source {
        Source {
            on: self.is_audible(),
            x: self.x.value(),
            y: self.y.value(),
            z: self.z.value(),
            w: self.w.value(),
            d: self.d.value(),
            yaw_deg: self.yaw.value(),
            gain_db: self.gain.value(),
            dir: self.directivity.value(),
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

/// Listener 1 at the centre, Listener 2 and Listener 3 to its left and right.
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

    #[nested(array, group = "Listener")]
    pub listeners: [ListenerParams; NUM_LISTENERS],

    #[id = "master"]
    pub master: FloatParam,

    /// Editor-only settings saved with the song; deliberately not automatable parameters.
    #[persist = "snap_on"]
    pub snap_on: Arc<AtomicBool>,

    /// Index into `stage_geom::GRID_SPACINGS`.
    #[persist = "snap_grid"]
    pub snap_grid: Arc<AtomicU8>,

    /// 0 = top view, 1 = 3D view; see `ViewMode`.
    #[persist = "view_mode"]
    pub view_mode: Arc<AtomicU8>,

    #[persist = "camera"]
    pub camera: Arc<RwLock<Camera>>,
}

/// Unmutes the sources that `state` says nothing about. Loading a state only touches the
/// parameters it contains, so one saved before mute existed would leave the instance's current
/// mutes on and the preset partly silent.
pub fn fill_missing_mutes(state: &mut PluginState) {
    for n in 1..=NUM_SOURCES {
        state
            .params
            .entry(format!("smute_{n}"))
            .or_insert(ParamValue::Bool(false));
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    #[default]
    Top,
    ThreeD,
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
            view_mode: Arc::new(AtomicU8::new(0)),
            camera: Arc::new(RwLock::new(Camera::default())),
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

    /// An unknown stored value falls back to the top view.
    pub fn view_mode(&self) -> ViewMode {
        match self.view_mode.load(Ordering::Relaxed) {
            1 => ViewMode::ThreeD,
            _ => ViewMode::Top,
        }
    }

    pub fn set_view_mode(&self, mode: ViewMode) {
        let v = match mode {
            ViewMode::Top => 0,
            ViewMode::ThreeD => 1,
        };
        self.view_mode.store(v, Ordering::Relaxed);
    }

    /// The stored camera is host-supplied state, so it is sanitized on every read.
    pub fn camera(&self) -> Camera {
        // A poisoned lock still holds a plain `Copy` value that sanitizing can repair.
        let stored = *self.camera.read().unwrap_or_else(|e| e.into_inner());
        stored.sanitized()
    }

    pub fn set_camera(&self, camera: Camera) {
        *self.camera.write().unwrap_or_else(|e| e.into_inner()) = camera.sanitized();
    }

    pub fn to_scene(&self) -> Scene {
        Scene {
            sources: std::array::from_fn(|i| self.sources[i].to_source()),
            listeners: std::array::from_fn(|i| self.listeners[i].to_listener()),
            master_gain_db: self.master.value(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_mode_falls_back_to_top_for_unknown_values() {
        let p = StageParams::default();
        assert_eq!(p.view_mode(), ViewMode::Top);
        p.set_view_mode(ViewMode::ThreeD);
        assert_eq!(p.view_mode(), ViewMode::ThreeD);
        p.view_mode.store(200, Ordering::Relaxed);
        assert_eq!(p.view_mode(), ViewMode::Top);
    }

    #[test]
    fn a_source_sounds_only_when_enabled_and_not_muted() {
        for (on, mute, audible) in [
            (true, false, true),
            (true, true, false),
            (false, false, false),
            (false, true, false),
        ] {
            let mut p = StageParams::default();
            p.sources[0].on = BoolParam::new("On", on);
            p.sources[0].mute = BoolParam::new("Mute", mute);
            assert_eq!(p.to_scene().sources[0].on, audible, "on {on}, mute {mute}");
        }
    }

    fn state_with(params: &[(&str, ParamValue)]) -> PluginState {
        PluginState {
            version: String::new(),
            params: params
                .iter()
                .map(|(id, v)| (id.to_string(), v.clone()))
                .collect(),
            fields: Default::default(),
        }
    }

    fn is_bool(state: &PluginState, id: &str, expected: bool) -> bool {
        matches!(state.params.get(id), Some(ParamValue::Bool(v)) if *v == expected)
    }

    #[test]
    fn a_state_without_mutes_unmutes_every_source() {
        let mut state = state_with(&[("son_1", ParamValue::Bool(true))]);
        fill_missing_mutes(&mut state);
        let mutes: Vec<String> = StageParams::default()
            .param_map()
            .into_iter()
            .map(|(id, _, _)| id)
            .filter(|id| id.starts_with("smute"))
            .collect();
        assert_eq!(mutes.len(), NUM_SOURCES);
        for id in &mutes {
            assert!(is_bool(&state, id, false), "{id}");
        }
        assert!(is_bool(&state, "son_1", true));
        assert_eq!(state.params.len(), NUM_SOURCES + 1);
    }

    #[test]
    fn saved_mutes_are_kept() {
        let mut state = state_with(&[
            ("smute_3", ParamValue::Bool(true)),
            ("smute_4", ParamValue::Bool(false)),
        ]);
        fill_missing_mutes(&mut state);
        assert!(is_bool(&state, "smute_3", true));
        assert!(is_bool(&state, "smute_4", false));
    }

    #[test]
    fn no_source_starts_muted() {
        let p = StageParams::default();
        assert!(p.sources.iter().all(|s| !s.mute.value()));
    }

    #[test]
    fn camera_is_sanitized_on_write_and_read() {
        let p = StageParams::default();
        p.set_camera(Camera {
            azimuth_deg: 10.0,
            elevation_deg: 500.0,
            distance: 20.0,
        });
        assert_eq!(p.camera().elevation_deg, 89.0);
        *p.camera.write().unwrap() = Camera {
            azimuth_deg: f32::NAN,
            elevation_deg: 0.0,
            distance: 1000.0,
        };
        let c = p.camera();
        assert_eq!(c.azimuth_deg, 0.0);
        assert_eq!(c.distance, 80.0);
    }
}
