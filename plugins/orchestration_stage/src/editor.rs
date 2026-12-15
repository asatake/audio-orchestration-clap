use crate::params::{StageParams, ViewMode};
use crate::stage_geom::Target;
use crate::stage_geom::GRID_SPACINGS;
use crate::stage_view::StageView;
use crate::stage_view::{CANVAS, LISTENER, SOURCE};
use egui::{vec2, Color32, RichText, Stroke, Ui};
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

const BAR: Color32 = Color32::from_rgb(29, 34, 43);
const KEY: Color32 = Color32::from_rgb(46, 54, 67);
const TEXT: Color32 = Color32::from_rgb(238, 242, 248);
const MUTED: Color32 = Color32::from_rgb(170, 184, 201);

fn key(ui: &mut Ui, label: &str, width: f32, active: bool, enabled: bool) -> bool {
    let color = if active { CANVAS } else { TEXT };
    let button = egui::Button::new(RichText::new(label).size(14.).color(color))
        .min_size(vec2(width, 28.))
        .corner_radius(5.)
        .stroke(Stroke::NONE)
        .fill(if active { LISTENER } else { KEY });
    let r = ui
        .add_enabled(enabled, button)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.hovered() {
        ui.painter()
            .rect_stroke(r.rect, 5., Stroke::new(1., TEXT), egui::StrokeKind::Inside);
    }
    r.clicked()
}

fn stepper(
    ui: &mut Ui,
    label: &str,
    color: Color32,
    count: usize,
    min: usize,
    max: usize,
) -> Option<bool> {
    ui.label(RichText::new(label).size(14.).color(color));
    ui.add_space(3.);
    let minus = key(ui, "−", 28., false, count > min);
    ui.add_sized(
        [23., 28.],
        egui::Label::new(
            RichText::new(format!("{count:02}"))
                .monospace()
                .size(14.)
                .color(TEXT),
        ),
    );
    let plus = key(ui, "+", 28., false, count < max);
    (minus || plus).then_some(plus)
}

fn brand(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(30., 30.), egui::Sense::hover());
    for (i, h) in [5., 9., 13., 8., 4.].into_iter().enumerate() {
        let c = r.center() + vec2(i as f32 * 5. - 10., 0.);
        ui.painter().line_segment(
            [c - vec2(0., h), c + vec2(0., h)],
            Stroke::new(3., if i < 2 { SOURCE } else { LISTENER }),
        );
    }
    ui.add_space(4.);
    ui.label(
        RichText::new("Orchestration Stage")
            .size(18.)
            .strong()
            .color(TEXT),
    );
}

struct Actions {
    source: Option<bool>,
    listener: Option<bool>,
    mode: ViewMode,
}

fn toolbar(ui: &mut Ui, params: &StageParams) -> Actions {
    ui.spacing_mut().item_spacing = vec2(4., 0.);
    ui.spacing_mut().interact_size.y = 28.;
    ui.visuals_mut().widgets.inactive.weak_bg_fill = KEY;
    ui.visuals_mut().widgets.inactive.fg_stroke.color = TEXT;
    ui.visuals_mut().override_text_color = Some(TEXT);
    brand(ui);
    ui.add_space(24.);
    let source = stepper(
        ui,
        "Sources",
        SOURCE,
        params.sources.iter().filter(|s| s.on.value()).count(),
        0,
        params.sources.len(),
    );
    ui.add_space(15.);
    let listener = stepper(
        ui,
        "Listeners",
        LISTENER,
        params.listeners.iter().filter(|l| l.on.value()).count(),
        1,
        params.listeners.len(),
    );
    ui.add_space(24.);
    let snap = params.snap_enabled();
    if key(ui, "Snap", 55., snap, true) {
        params.snap_on.store(!snap, Ordering::Relaxed);
    }
    let mut grid = params.grid_index().min(GRID_SPACINGS.len() - 1);
    egui::ComboBox::from_id_salt("snap_grid")
        .width(76.)
        .selected_text(RichText::new(grid_label(GRID_SPACINGS[grid])).size(14.))
        .show_ui(ui, |ui| {
            for (i, &spacing) in GRID_SPACINGS.iter().enumerate() {
                ui.selectable_value(&mut grid, i, grid_label(spacing));
            }
        });
    params.snap_grid.store(grid as u8, Ordering::Relaxed);
    let mut mode = params.view_mode();
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if key(ui, "3D", 48., mode == ViewMode::ThreeD, true) {
            mode = ViewMode::ThreeD;
        }
        if key(ui, "Top", 48., mode == ViewMode::Top, true) {
            mode = ViewMode::Top;
        }
    });
    Actions {
        source,
        listener,
        mode,
    }
}

fn status(ui: &mut Ui, params: &StageParams, view: &mut StageView) {
    let top = params.view_mode() == ViewMode::Top;

    let info = match view.selected {
        Some(Target::Source(i)) => {
            let s = &params.sources[i];
            Some((
                SOURCE,
                format!("Source {:02}", i + 1),
                s.x.value(),
                s.y.value(),
                s.z.value(),
                s.yaw.value(),
            ))
        }
        Some(Target::Listener(i)) => {
            let l = &params.listeners[i];
            Some((
                LISTENER,
                format!("Listener {:02}", i + 1),
                l.x.value(),
                l.y.value(),
                l.z.value(),
                l.yaw.value(),
            ))
        }
        None => None,
    };
    if let Some((color, title, x, y, z, yaw)) = info {
        ui.label(RichText::new(title).color(color).size(15.));
        for (name, value) in [("X", x), ("Y", y), ("Z", z), ("Yaw", yaw)] {
            ui.add_space(11.);
            ui.label(RichText::new(name).color(MUTED).size(13.));
            let text = if name == "Yaw" {
                format!("{value:.1}°")
            } else {
                format!("{value:.2} m")
            };
            ui.label(RichText::new(text).monospace().color(TEXT).size(13.));
        }
    } else {
        let hint = if top {
            "Drag to move     /     Right-drag for height     /     Scroll to zoom     /     Drag background to pan"
        } else {
            "Drag to orbit     /     Scroll to zoom     /     Right-drag for height"
        };
        ui.label(RichText::new(hint).size(13.).color(MUTED));
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if key(ui, "Reset view", 88., false, true) {
            if top {
                view.viewport = Default::default()
            } else {
                params.set_camera(Default::default())
            }
        }
        let plus = key(ui, "+", 28., false, true);
        let zoom = if top {
            view.viewport.zoom
        } else {
            crate::camera::Camera::default().distance / params.camera().distance
        };
        ui.label(
            RichText::new(format!("{:3.0}%", zoom * 100.))
                .monospace()
                .size(13.)
                .color(TEXT),
        );
        let minus = key(ui, "−", 28., false, true);
        if !top {
            ui.add_space(10.);
            if key(ui, "Solid", 52., view.show_solids, true) {
                view.show_solids = true;
            }
            if key(ui, "Field", 52., !view.show_solids, true) {
                view.show_solids = false;
            }
        }
        if plus || minus {
            let factor = if plus { 1.25 } else { 0.8 };
            if top {
                view.viewport.scale(factor, egui::Vec2::ZERO)
            } else {
                params.set_camera(params.camera().zoomed(0., factor))
            }
        }
    });
}

fn layout(ui: &mut Ui) -> (Ui, Ui, Ui) {
    let r = ui.available_rect_before_wrap();
    ui.painter().rect_filled(r, 0., BAR);
    let mut canvas = r;
    canvas.min.y += 56.;
    canvas.max.y -= 44.;
    ui.painter().rect_filled(canvas, 0., CANVAS);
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
    stage.visuals_mut().panel_fill = CANVAS;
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
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut Frame) {
        let Some(gui) = self.gui.clone() else {
            return;
        };
        let setter = gui.param_setter();

        let (mut header, mut stage, mut footer) = layout(ui);
        let actions = toolbar(&mut header, &self.params);
        if let Some(enable) = actions.source {
            if enable {
                self.view.add_source(&setter, &self.params)
            } else {
                self.view.remove_source(&setter, &self.params)
            }
        }
        if let Some(enable) = actions.listener {
            step_slots(
                &setter,
                self.params.listeners.iter().map(|l| &l.on),
                enable,
                1,
            );
        }
        if actions.mode != self.params.view_mode() {
            self.view.cancel_drag(&setter, &self.params);
            self.params.set_view_mode(actions.mode);
        }
        match actions.mode {
            ViewMode::Top => self.view.show(&mut stage, &setter, &self.params),
            ViewMode::ThreeD => self.view.show_3d(&mut stage, &setter, &self.params),
        }
        status(&mut footer, &self.params, &mut self.view);
    }

    fn editor_closed(&mut self) {
        if let Some(gui) = &self.gui {
            self.view.cancel_drag(&gui.param_setter(), &self.params);
        }
        self.gui = None;
    }
}
