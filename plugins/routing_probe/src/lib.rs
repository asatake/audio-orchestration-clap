use nice_plug::prelude::*;
use std::num::NonZeroU32;
use std::sync::Arc;

const NUM_SOURCES: usize = 32;
const NUM_AUX_INPUTS: usize = NUM_SOURCES - 1;
const AUX_INPUT_NAMES: [&str; NUM_AUX_INPUTS] = [
    "Src 2", "Src 3", "Src 4", "Src 5", "Src 6", "Src 7", "Src 8", "Src 9", "Src 10", "Src 11",
    "Src 12", "Src 13", "Src 14", "Src 15", "Src 16", "Src 17", "Src 18", "Src 19", "Src 20",
    "Src 21", "Src 22", "Src 23", "Src 24", "Src 25", "Src 26", "Src 27", "Src 28", "Src 29",
    "Src 30", "Src 31", "Src 32",
];

#[derive(Params)]
struct RoutingProbeParams {
    /// 0 sums every source; 1..=NUM_SOURCES selects a single source.
    #[id = "source"]
    source: IntParam,

    #[id = "gain"]
    gain: FloatParam,
}

impl Default for RoutingProbeParams {
    fn default() -> Self {
        Self {
            source: IntParam::new(
                "Source",
                0,
                IntRange::Linear {
                    min: 0,
                    max: NUM_SOURCES as i32,
                },
            )
            .with_value_to_string(Arc::new(|v| {
                if v == 0 {
                    "All".to_string()
                } else {
                    format!("Src {v}")
                }
            })),
            gain: FloatParam::new(
                "Gain",
                0.0,
                FloatRange::Linear {
                    min: -24.0,
                    max: 12.0,
                },
            )
            .with_unit(" dB")
            .with_step_size(0.1)
            .with_smoother(SmoothingStyle::Linear(20.0)),
        }
    }
}

/// The same probe is registered as an effect and as an instrument, because hosts may only expose
/// extra output ports for one of the two plugin kinds.
trait Variant: 'static + Send + Sync {
    const NAME: &'static str;
    const TAG: &'static str;
    const MIDI_INPUT: MidiConfig;
    const CLAP_ID: &'static str;
    const CLAP_FEATURES: &'static [ClapFeature];
    const VST3_CLASS_ID: [u8; 16];
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory];
}

struct Fx;
struct Inst;

impl Variant for Fx {
    const NAME: &'static str = "Orchestration Routing Probe";
    const TAG: &'static str = "FX";
    const MIDI_INPUT: MidiConfig = MidiConfig::None;
    const CLAP_ID: &'static str = "com.manomekun.orchestration-routing-probe";
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Stereo,
        ClapFeature::Mixing,
    ];
    const VST3_CLASS_ID: [u8; 16] = *b"OrchRoutingProbe";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Spatial];
}

impl Variant for Inst {
    const NAME: &'static str = "Orchestration Routing Probe (Inst)";
    const TAG: &'static str = "INST";
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const CLAP_ID: &'static str = "com.manomekun.orchestration-routing-probe-inst";
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Stereo,
        ClapFeature::Mixing,
    ];
    const VST3_CLASS_ID: [u8; 16] = *b"OrchRoutingPInst";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Spatial];
}

struct RoutingProbe<V: Variant> {
    params: Arc<RoutingProbeParams>,
    api: &'static str,
    /// Buffer shape seen in the last `process()` call: main channels, then channel count per aux
    /// input and aux output port (`u32::MAX` = port not provided).
    last_shape: [u32; 1 + NUM_AUX_INPUTS + 2],
    last_out_ptrs: [usize; 2],
    _variant: std::marker::PhantomData<V>,
}

impl<V: Variant> Default for RoutingProbe<V> {
    fn default() -> Self {
        Self {
            params: Arc::new(RoutingProbeParams::default()),
            api: "?",
            last_shape: [0; 1 + NUM_AUX_INPUTS + 2],
            last_out_ptrs: [0; 2],
            _variant: std::marker::PhantomData,
        }
    }
}

/// Appends a line to `~/Library/Logs/OrchestrationRoutingProbe.log`. A fixed file is used instead
/// of nice-plug's `NICE_LOG` because Studio Pro is launched from Finder without that env var.
fn diag(line: &str) {
    use std::io::Write;
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    let path = std::path::Path::new(&home).join("Library/Logs/OrchestrationRoutingProbe.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{line}");
    }
}

/// Reads one frame from `buf`, treating missing channels or samples as silence. A mono buffer
/// feeds both sides.
fn read_frame(buf: &Buffer, i: usize) -> (f32, f32) {
    let ch = buf.as_slice_immutable();
    let get = |c: usize| ch.get(c).and_then(|s| s.get(i)).copied().unwrap_or(0.0);
    let l = get(0);
    let r = if ch.len() > 1 { get(1) } else { l };
    (l, r)
}

fn write_frame(buf: &mut Buffer, i: usize, l: f32, r: f32) {
    for (c, ch) in buf.as_slice().iter_mut().enumerate() {
        if let Some(s) = ch.get_mut(i) {
            *s = match c {
                0 => l,
                1 => r,
                _ => 0.0,
            };
        }
    }
}

impl<V: Variant> Plugin for RoutingProbe<V> {
    const NAME: &'static str = V::NAME;
    const MIDI_INPUT: MidiConfig = V::MIDI_INPUT;
    const VENDOR: &'static str = "manomekun";
    const URL: &'static str = "https://github.com/manomekun";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        aux_input_ports: &[new_nonzero_u32(2); NUM_AUX_INPUTS],
        aux_output_ports: &[new_nonzero_u32(2); 2],
        names: PortNames {
            layout: None,
            main_input: Some("Src 1"),
            main_output: Some("Me 1"),
            aux_inputs: &AUX_INPUT_NAMES,
            aux_outputs: &["Me 2", "Me 3"],
        },
    }];

    type SysExMessage = ();
    type BackgroundTask = ();
    type Editor = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn activate(
        &mut self,
        audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.api = match context.plugin_api() {
            PluginApi::Clap => "CLAP",
            PluginApi::Vst3 => "VST3",
            _ => "other",
        };
        self.last_shape = [0; 1 + NUM_AUX_INPUTS + 2];
        self.last_out_ptrs = [0; 2];
        diag(&format!(
            "[{} {}] activate: main_in={:?} main_out={:?} aux_in={:?} aux_out={:?} sr={} max_block={}",
            self.api, V::TAG,
            audio_io_layout.main_input_channels,
            audio_io_layout.main_output_channels,
            audio_io_layout.aux_input_ports,
            audio_io_layout.aux_output_ports,
            buffer_config.sample_rate,
            buffer_config.max_buffer_size,
        ));
        true
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let mut shape = [u32::MAX; 1 + NUM_AUX_INPUTS + 2];
        shape[0] = buffer.channels() as u32;
        for n in 0..NUM_AUX_INPUTS {
            if let Some(b) = aux.inputs.get(n) {
                shape[1 + n] = b.channels() as u32;
            }
        }
        for n in 0..2 {
            if let Some(b) = aux.outputs.get(n) {
                shape[1 + NUM_AUX_INPUTS + n] = b.channels() as u32;
            }
        }
        // Hosts may swap a discard buffer for real storage when a port gets enabled without
        // changing channel counts, so the output pointers are part of the change signature.
        let out_ptrs: [usize; 2] = std::array::from_fn(|n| {
            aux.outputs
                .get(n)
                .and_then(|b| b.as_slice_immutable().first().map(|s| s.as_ptr() as usize))
                .unwrap_or(0)
        });
        if shape != self.last_shape || out_ptrs != self.last_out_ptrs {
            // Blocking file IO on the audio thread is tolerable here: it only happens when the
            // host changes the buffer layout, and this plugin exists only to observe that.
            self.last_shape = shape;
            self.last_out_ptrs = out_ptrs;
            diag(&format!(
                "[{} {}] process shape (main, aux_in x{}, aux_out x2; MAX = absent): {:?}",
                self.api,
                V::TAG,
                NUM_AUX_INPUTS,
                shape
            ));
            // Channel pointers reveal whether the host aliases output ports onto each other or
            // onto inputs, which would make Me 2 / Me 3 overwrite Me 1.
            let ptrs = |b: &Buffer| -> Vec<usize> {
                b.as_slice_immutable()
                    .iter()
                    .map(|s| s.as_ptr() as usize)
                    .collect()
            };
            diag(&format!(
                "[{} {}] ptrs main={:x?} aux_in0={:x?} aux_out={:x?}",
                self.api,
                V::TAG,
                ptrs(buffer),
                aux.inputs.first().map(|b| ptrs(b)),
                aux.outputs.iter().map(|b| ptrs(b)).collect::<Vec<_>>(),
            ));
        }

        let selected = match self.params.source.value() {
            0 => None,
            v => Some(v as usize - 1),
        };
        let samples = buffer.samples();

        for i in 0..samples {
            // Every input is read before any output of this frame is written because the host
            // may hand us the same memory for input and output.
            let (mut l, mut r) = (0.0, 0.0);
            let mut add = |n: usize, f: (f32, f32)| {
                if selected.is_none() || selected == Some(n) {
                    l += f.0;
                    r += f.1;
                }
            };
            add(0, read_frame(buffer, i));
            for n in 0..NUM_AUX_INPUTS {
                if let Some(b) = aux.inputs.get(n) {
                    add(n + 1, read_frame(b, i));
                }
            }

            let gain = util::db_to_gain(self.params.gain.smoothed.next());
            let (l, r) = (l * gain, r * gain);
            let mono = 0.5 * (l + r);

            write_frame(buffer, i, l, r);
            if let Some(b) = aux.outputs.get_mut(0) {
                write_frame(b, i, mono, 0.0);
            }
            if let Some(b) = aux.outputs.get_mut(1) {
                write_frame(b, i, 0.0, mono);
            }
        }

        ProcessStatus::Normal
    }
}

impl<V: Variant> ClapPlugin for RoutingProbe<V> {
    const CLAP_ID: &'static str = V::CLAP_ID;
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Probes multi-input / multi-output routing in a host");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = V::CLAP_FEATURES;
}

impl<V: Variant> Vst3Plugin for RoutingProbe<V> {
    const VST3_CLASS_ID: [u8; 16] = V::VST3_CLASS_ID;
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = V::VST3_SUBCATEGORIES;
}

nice_export_clap!(RoutingProbe<Fx>, RoutingProbe<Inst>);
nice_export_vst3!(RoutingProbe<Fx>, RoutingProbe<Inst>);
