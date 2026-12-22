mod camera;
mod directivity_view;
mod editor;
mod horn_mesh;
mod marker;
mod meter;
mod mute_bar;
mod params;
#[cfg(test)]
mod preview;
mod stage_geom;
mod stage_view;
mod toolbar;
mod view3d;
mod view3d_geom;

use meter::{block_peaks, SourceMeters};
use nice_plug::prelude::*;
use nice_plug_core::plugin::PluginState;
use nice_plug_egui::RepaintNotifier;
use params::{fill_missing_mutes, StageParams};
use stage_core::{Engine, HrtfBank, NUM_SOURCES};
use std::num::NonZeroU32;
use std::sync::Arc;

/// Every source is an auxiliary (sidechain) input: Studio Pro does not let tracks route into an
/// instrument's main input, and a main input would also pair with the main output so the host
/// labels Listener 1 as "Src 1".
const INPUT_NAMES: [&str; NUM_SOURCES] = [
    "Src 1", "Src 2", "Src 3", "Src 4", "Src 5", "Src 6", "Src 7", "Src 8", "Src 9", "Src 10",
    "Src 11", "Src 12", "Src 13", "Src 14", "Src 15", "Src 16", "Src 17", "Src 18", "Src 19",
    "Src 20", "Src 21", "Src 22", "Src 23", "Src 24", "Src 25", "Src 26", "Src 27", "Src 28",
    "Src 29", "Src 30", "Src 31", "Src 32",
];

struct OrchestrationStage {
    params: Arc<StageParams>,
    /// Built in `activate`, once the sample rate is known, with the sample rate it was built for.
    engine: Option<(f32, Engine)>,
    /// Input peaks for the editor's glow; shared with it.
    meters: Arc<SourceMeters>,
    /// Wakes the editor when there is signal. egui's own delayed repaint does not fire inside a
    /// host's window on macOS, so without this the glow only moved with the mouse.
    repaint: RepaintNotifier,
}

impl Default for OrchestrationStage {
    fn default() -> Self {
        Self {
            params: Arc::new(StageParams::default()),
            engine: None,
            meters: Arc::new(SourceMeters::default()),
            repaint: RepaintNotifier::new(),
        }
    }
}

/// Views a buffer's channels as a stereo pair of inputs; a mono buffer feeds both sides and
/// missing channels are silence.
fn stereo_in<'a>(chs: &'a [&mut [f32]]) -> [&'a [f32]; 2] {
    let l: &[f32] = chs.first().map_or(&[], |c| &**c);
    let r: &[f32] = chs.get(1).map_or(l, |c| &**c);
    [l, r]
}

/// Views a buffer's channels as a stereo pair of outputs; missing channels become empty slices,
/// which the engine skips.
fn stereo_out<'a>(chs: &'a mut [&mut [f32]]) -> [&'a mut [f32]; 2] {
    let mut it = chs.iter_mut();
    let l: &mut [f32] = it.next().map_or(&mut [], |c| &mut **c);
    let r: &mut [f32] = it.next().map_or(&mut [], |c| &mut **c);
    [l, r]
}

impl Plugin for OrchestrationStage {
    const NAME: &'static str = "Orchestration Stage";
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const VENDOR: &'static str = "asatake";
    const URL: &'static str = "https://github.com/asatake";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        aux_input_ports: &[new_nonzero_u32(2); NUM_SOURCES],
        aux_output_ports: &[new_nonzero_u32(2); 2],
        names: PortNames {
            layout: None,
            main_input: None,
            main_output: Some("Listener 1"),
            aux_inputs: &INPUT_NAMES,
            aux_outputs: &["Listener 2", "Listener 3"],
        },
    }];

    type SysExMessage = ();
    type BackgroundTask = ();
    type Editor = nice_plug_egui::EguiEditor<editor::StageApp>;

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(
            self.params.clone(),
            self.meters.clone(),
            self.repaint.clone(),
        )
    }

    fn filter_state(state: &mut PluginState) {
        fill_missing_mutes(state);
    }

    fn activate(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.meters.clear();
        let rate = buffer_config.sample_rate;
        let engine = match &mut self.engine {
            Some((built_for, engine)) if *built_for == rate => {
                engine.reset();
                engine
            }
            slot => &mut slot.insert((rate, Engine::new(HrtfBank::shared(rate)))).1,
        };
        context.set_latency_samples(engine.latency_samples());
        true
    }

    fn reset(&mut self) {
        self.meters.clear();
        if let Some((_, engine)) = &mut self.engine {
            engine.reset();
        }
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let samples = buffer.samples();

        let silence: &[f32] = &[];
        let mut inputs = [[silence; 2]; NUM_SOURCES];
        for (slot, port) in inputs.iter_mut().zip(aux.inputs.iter()) {
            *slot = stereo_in(port.as_slice_immutable());
        }

        let mut aux_out = aux.outputs.iter_mut();
        let listener2 = aux_out
            .next()
            .map_or([&mut [][..], &mut [][..]], |b| stereo_out(b.as_slice()));
        let listener3 = aux_out
            .next()
            .map_or([&mut [][..], &mut [][..]], |b| stereo_out(b.as_slice()));
        let listener1 = stereo_out(buffer.as_slice());
        let mut outputs = [listener1, listener2, listener3];
        let scene = self.params.to_scene();
        if block_peaks(&scene, &inputs, samples, &self.meters) {
            self.repaint.request_repaint();
        }
        match &mut self.engine {
            Some((_, engine)) => engine.process(&scene, &inputs, &mut outputs, samples),
            None => outputs.iter_mut().flatten().for_each(|ch| ch.fill(0.0)),
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for OrchestrationStage {
    const CLAP_ID: &'static str = "com.asatake.orchestration-stage";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Places up to 32 stereo sources on a stage and mixes them for up to 3 listeners");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Stereo,
        ClapFeature::Mixing,
    ];
}

impl Vst3Plugin for OrchestrationStage {
    const VST3_CLASS_ID: [u8; 16] = *b"OrchestraStageV1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Spatial];
}

#[cfg(test)]
mod tests {
    use super::*;
    use nice_plug_core::plugin::ParamValue;

    #[test]
    fn loading_a_state_goes_through_the_mute_migration() {
        let mut state = PluginState {
            version: "0.2.0".into(),
            params: Default::default(),
            fields: Default::default(),
        };
        OrchestrationStage::filter_state(&mut state);
        assert!(matches!(
            state.params.get("smute_1"),
            Some(ParamValue::Bool(false))
        ));
    }
}

nice_export_clap!(OrchestrationStage);
nice_export_vst3!(OrchestrationStage);
