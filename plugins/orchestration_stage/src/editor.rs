use crate::params::{StageParams, ViewMode};
use crate::stage_geom::GRID_SPACINGS;
use crate::stage_view::StageView;
use nice_plug::prelude::*;
use nice_plug_core::context::gui::GuiContext;
use nice_plug_core::editor::dpi::LogicalSize;
use nice_plug_egui::{
    create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, Frame, NiceEguiApp,
    RepaintNotifier,
};
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub const EDITOR_SIZE: (f32, f32) = (900.0, 600.0);

pub struct StageApp {
    params: Arc<StageParams>,
    gui: Option<GuiContext>,
    view: StageView,
}

pub fn create(params: Arc<StageParams>) -> Option<EguiEditor<StageApp>> {
    create_egui_editor(
        EguiEditorState::from_size(LogicalSize::new(EDITOR_SIZE.0, EDITOR_SIZE.1), 1.0),
        RepaintNotifier::new(),
        EguiNiceSettings::new().with_tile("Orchestration Stage"),
        StageApp {
            params,
            gui: None,
            view: StageView::default(),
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

fn grid_label(spacing: f32) -> String {
    format!("{spacing} m")
}

/// `-` / `+` button pair labelled with what it adds or removes.
fn stepper(ui: &mut egui::Ui, label: &str) -> Option<bool> {
    let mut step = None;
    ui.label(label);
    if ui.button("-").clicked() {
        step = Some(false);
    }
    if ui.button("+").clicked() {
        step = Some(true);
    }
    step
}

impl NiceEguiApp for StageApp {
    fn build(
        &mut self,
        _egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut Frame) {
        let Some(gui) = self.gui.clone() else {
            return;
        };
        let setter = gui.param_setter();

        ui.horizontal(|ui| {
            ui.heading("Orchestration Stage");
            ui.add_space(24.0);
            let mut snap_on = self.params.snap_enabled();
            if ui.toggle_value(&mut snap_on, "Snap").changed() {
                self.params.snap_on.store(snap_on, Ordering::Relaxed);
            }
            let mut grid = self.params.grid_index().min(GRID_SPACINGS.len() - 1);
            egui::ComboBox::from_id_salt("snap_grid")
                .selected_text(grid_label(GRID_SPACINGS[grid]))
                .show_ui(ui, |ui| {
                    for (i, &spacing) in GRID_SPACINGS.iter().enumerate() {
                        ui.selectable_value(&mut grid, i, grid_label(spacing));
                    }
                });
            self.params.snap_grid.store(grid as u8, Ordering::Relaxed);
            ui.add_space(24.0);
            if let Some(enable) = stepper(ui, "Sources") {
                if enable {
                    self.view.add_source(&setter, &self.params);
                } else {
                    self.view.remove_source(&setter, &self.params);
                }
            }
            ui.add_space(24.0);
            if let Some(enable) = stepper(ui, "Listeners") {
                let slots = self.params.listeners.iter().map(|l| &l.on);
                step_slots(&setter, slots, enable, 1);
            }
            ui.add_space(24.0);
            let mode = self.params.view_mode();
            let mut chosen = mode;
            ui.selectable_value(&mut chosen, ViewMode::Top, "Top");
            ui.selectable_value(&mut chosen, ViewMode::ThreeD, "3D");
            if chosen != mode {
                self.view.cancel_drag(&setter, &self.params);
                self.params.set_view_mode(chosen);
            }
        });
        ui.separator();
        match self.params.view_mode() {
            ViewMode::Top => self.view.show(ui, &setter, &self.params),
            ViewMode::ThreeD => self.view.show_3d(ui, &setter, &self.params),
        }
    }

    fn editor_closed(&mut self) {
        if let Some(gui) = &self.gui {
            self.view.cancel_drag(&gui.param_setter(), &self.params);
        }
        self.gui = None;
    }
}
