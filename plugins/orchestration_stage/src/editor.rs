use crate::marker::{CANVAS_EDGE, TOOLBAR_BG};
use crate::meter::{GlowSmoother, SourceMeters};
use crate::mute_bar::{mute_bar, MUTE_BAR_H};
use crate::params::{StageParams, ViewMode};
use crate::stage_geom::Target;
use crate::stage_view::StageView;
use crate::toolbar::{end_dir_gesture, footer, toolbar, DirGesture};
use egui::{vec2, Ui};
use nice_plug::prelude::*;
use nice_plug_core::context::gui::GuiContext;
use nice_plug_core::editor::dpi::LogicalSize;
use nice_plug_egui::{
    create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, Frame, NiceEguiApp,
    RepaintNotifier,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const EDITOR_SIZE: (f32, f32) = (900.0, 600.0);

pub struct StageApp {
    params: Arc<StageParams>,
    gui: Option<GuiContext>,
    pub(crate) view: StageView,
    dir_gesture: Option<DirGesture>,
    meters: Arc<SourceMeters>,
    repaint: RepaintNotifier,
    glow: GlowSmoother,
    last_frame: Option<Instant>,
}

/// About 30 fps: enough for a 15 ms attack to read as a flash without keeping the editor busy.
/// It is also how quickly host parameter changes reach the editor.
const METER_REPAINT: Duration = Duration::from_millis(33);

pub fn create(
    params: Arc<StageParams>,
    meters: Arc<SourceMeters>,
    repaint: RepaintNotifier,
) -> Option<EguiEditor<StageApp>> {
    create_egui_editor(
        EguiEditorState::from_size(LogicalSize::new(EDITOR_SIZE.0, EDITOR_SIZE.1), 1.0),
        repaint.clone(),
        EguiNiceSettings::new()
            .with_tile("Orchestration Stage")
            .with_repaint_poll_interval(METER_REPAINT),
        StageApp {
            params,
            gui: None,
            view: StageView::default(),
            dir_gesture: None,
            meters,
            repaint,
            glow: GlowSmoother::default(),
            last_frame: None,
        },
    )
}

/// Enables the lowest disabled slot (`enable`) or disables the highest enabled one, keeping at
/// least `min_on` slots enabled.
fn step_slots<'a>(
    setter: &ParamSetter,
    slots: impl DoubleEndedIterator<Item = &'a BoolParam> + Clone,
    enable: bool,
    min_on: usize,
) {
    let on_count = slots.clone().filter(|on| on.value()).count();
    let target = if enable {
        slots.clone().find(|on| !on.value())
    } else if on_count > min_on {
        slots.rev().find(|on| on.value())
    } else {
        None
    };
    if let Some(on) = target {
        setter.begin_set_parameter(on);
        setter.set_parameter(on, enable);
        setter.end_set_parameter(on);
    }
}

/// Seconds since the previous frame. egui's `stable_dt` assumes a fixed 1/60 s whenever the last
/// frame did not request an immediate repaint, which is always the case with timed repaints.
fn frame_dt(last: Option<Instant>, now: Instant) -> f32 {
    last.map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f32())
}

const HEADER_H: f32 = 56.;
const FOOTER_H: f32 = 44.;

/// The stage canvas inside the editor area `r`, between header and mute bar.
fn canvas_rect(r: egui::Rect) -> egui::Rect {
    let mut canvas = r;
    canvas.min.y += HEADER_H;
    canvas.max.y -= MUTE_BAR_H + FOOTER_H;
    canvas
}

fn layout(ui: &mut Ui) -> (Ui, Ui, Ui, Ui) {
    let r = ui.available_rect_before_wrap();
    ui.painter().rect_filled(r, 0., TOOLBAR_BG);
    let canvas = canvas_rect(r);
    ui.painter().rect_filled(canvas, 0., CANVAS_EDGE);
    let row = |ui: &mut Ui, y: f32, h: f32| {
        let rect =
            egui::Rect::from_min_size(egui::pos2(r.left() + 16., y), vec2(r.width() - 32., h));
        ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        )
    };
    let header = row(ui, r.top(), HEADER_H);
    let mute_row = row(ui, canvas.bottom(), MUTE_BAR_H);
    let footer = row(ui, canvas.bottom() + MUTE_BAR_H, FOOTER_H);
    let mut stage = ui.new_child(egui::UiBuilder::new().max_rect(canvas));
    stage.set_clip_rect(ui.clip_rect().intersect(canvas));
    stage.visuals_mut().panel_fill = CANVAS_EDGE;
    ui.advance_cursor_after_rect(r);
    (header, stage, mute_row, footer)
}
impl NiceEguiApp for StageApp {
    fn build(
        &mut self,
        _egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        // Peaks recorded while no editor was open must not light the first frame.
        self.meters.clear();
        self.glow.reset();
        self.last_frame = None;
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut Frame) {
        let Some(gui) = self.gui.clone() else {
            return;
        };
        let setter = gui.param_setter();

        let now = Instant::now();
        let dt = frame_dt(self.last_frame, now);
        self.last_frame = Some(now);
        let peaks = std::array::from_fn(|i| self.meters.take(i));
        let audible = std::array::from_fn(|i| self.params.sources[i].is_audible());
        self.glow.step(dt, &peaks, &audible);
        self.view.glow = *self.glow.levels();
        // The audio thread only wakes the editor while there is signal; the fade-out after it
        // stops needs frames too.
        if self.glow.levels().iter().any(|&l| l > 0.0) {
            self.repaint.request_repaint();
        }
        self.draw(ui, &setter);
    }

    fn editor_closed(&mut self) {
        if let Some(gui) = &self.gui {
            let setter = gui.param_setter();
            self.view.cancel_drag(&setter, &self.params);
            end_dir_gesture(&setter, &self.params, &mut self.dir_gesture);
        }
        self.gui = None;
    }
}

impl StageApp {
    #[cfg(test)]
    pub(crate) fn test_canvas() -> egui::Rect {
        canvas_rect(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            vec2(EDITOR_SIZE.0, EDITOR_SIZE.1),
        ))
    }

    #[cfg(test)]
    pub(crate) fn for_preview(params: Arc<StageParams>) -> Self {
        Self {
            params,
            gui: None,
            view: StageView::default(),
            dir_gesture: None,
            meters: Arc::new(SourceMeters::default()),
            repaint: RepaintNotifier::new(),
            glow: GlowSmoother::default(),
            last_frame: None,
        }
    }

    pub(crate) fn draw(&mut self, ui: &mut Ui, setter: &ParamSetter) {
        let (mut header, mut stage, mut mute_row, mut footer_ui) = layout(ui);
        let actions = toolbar(&mut header, &self.params);
        debug_assert!(
            actions.spans.0 <= actions.spans.1,
            "toolbar sections overlap"
        );
        if let Some(enable) = actions.source {
            if enable {
                self.view.add_source(setter, &self.params)
            } else {
                self.view.remove_source(setter, &self.params)
            }
        }
        if let Some(enable) = actions.listener {
            step_slots(
                setter,
                self.params.listeners.iter().map(|l| &l.on),
                enable,
                1,
            );
        }
        if actions.mode != self.params.view_mode() {
            self.view.cancel_drag(setter, &self.params);
            self.params.set_view_mode(actions.mode);
        }
        match actions.mode {
            ViewMode::Top => self.view.show(&mut stage, setter, &self.params),
            ViewMode::ThreeD => self.view.show_3d(&mut stage, setter, &self.params),
        }
        let selected = match self.view.selected {
            Some(Target::Source(i)) => Some(i),
            _ => None,
        };
        mute_bar(&mut mute_row, setter, &self.params, selected);
        footer(
            &mut footer_ui,
            setter,
            &self.params,
            &mut self.view,
            &mut self.dir_gesture,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_frame_has_no_elapsed_time() {
        assert_eq!(frame_dt(None, Instant::now()), 0.0);
    }

    #[test]
    fn dt_is_the_real_time_between_frames() {
        let t0 = Instant::now();
        let dt = frame_dt(Some(t0), t0 + Duration::from_millis(33));
        assert!((dt - 0.033).abs() < 1e-4, "{dt}");
    }

    #[test]
    fn clock_going_backwards_gives_zero() {
        let t0 = Instant::now();
        assert_eq!(frame_dt(Some(t0 + Duration::from_secs(1)), t0), 0.0);
    }

    #[test]
    fn a_long_stall_is_clamped_by_the_smoother() {
        let t0 = Instant::now();
        let stall = frame_dt(Some(t0), t0 + Duration::from_secs(10));
        let (peaks, on) = ([1.0; 32], [true; 32]);
        let (mut a, mut b) = (GlowSmoother::default(), GlowSmoother::default());
        a.step(stall, &peaks, &on);
        b.step(0.1, &peaks, &on);
        assert_eq!(a.levels(), b.levels());
    }
}
