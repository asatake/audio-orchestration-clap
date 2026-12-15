use crate::marker::{CANVAS_EDGE, TOOLBAR_BG};
use crate::meter::{GlowSmoother, SourceMeters};
use crate::params::{StageParams, ViewMode};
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
use std::time::Duration;

pub const EDITOR_SIZE: (f32, f32) = (900.0, 600.0);

pub struct StageApp {
    params: Arc<StageParams>,
    gui: Option<GuiContext>,
    pub(crate) view: StageView,
    dir_gesture: Option<DirGesture>,
    meters: Arc<SourceMeters>,
    glow: GlowSmoother,
}

/// About 30 fps: enough for a 15 ms attack to read as a flash without keeping the editor busy.
const METER_REPAINT: Duration = Duration::from_millis(33);

pub fn create(params: Arc<StageParams>, meters: Arc<SourceMeters>) -> Option<EguiEditor<StageApp>> {
    create_egui_editor(
        EguiEditorState::from_size(LogicalSize::new(EDITOR_SIZE.0, EDITOR_SIZE.1), 1.0),
        RepaintNotifier::new(),
        EguiNiceSettings::new().with_tile("Orchestration Stage"),
        StageApp {
            params,
            gui: None,
            view: StageView::default(),
            dir_gesture: None,
            meters,
            glow: GlowSmoother::default(),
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

fn layout(ui: &mut Ui) -> (Ui, Ui, Ui) {
    let r = ui.available_rect_before_wrap();
    ui.painter().rect_filled(r, 0., TOOLBAR_BG);
    let mut canvas = r;
    canvas.min.y += 56.;
    canvas.max.y -= 44.;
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
    let header = row(ui, r.top(), 56.);
    let footer = row(ui, canvas.bottom(), 44.);
    let mut stage = ui.new_child(egui::UiBuilder::new().max_rect(canvas));
    stage.set_clip_rect(ui.clip_rect().intersect(canvas));
    stage.visuals_mut().panel_fill = CANVAS_EDGE;
    ui.advance_cursor_after_rect(r);
    (header, stage, footer)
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
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut Frame) {
        let Some(gui) = self.gui.clone() else {
            return;
        };
        let setter = gui.param_setter();

        let dt = ui.input(|i| i.stable_dt);
        let peaks = std::array::from_fn(|i| self.meters.take(i));
        let enabled = std::array::from_fn(|i| self.params.sources[i].on.value());
        self.glow.step(dt, &peaks, &enabled);
        self.view.glow = *self.glow.levels();
        ui.ctx().request_repaint_after(METER_REPAINT);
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
    pub(crate) fn for_preview(params: Arc<StageParams>) -> Self {
        Self {
            params,
            gui: None,
            view: StageView::default(),
            dir_gesture: None,
            meters: Arc::new(SourceMeters::default()),
            glow: GlowSmoother::default(),
        }
    }

    pub(crate) fn draw(&mut self, ui: &mut Ui, setter: &ParamSetter) {
        let (mut header, mut stage, mut footer_ui) = layout(ui);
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
        footer(
            &mut footer_ui,
            setter,
            &self.params,
            &mut self.view,
            &mut self.dir_gesture,
        );
    }
}
