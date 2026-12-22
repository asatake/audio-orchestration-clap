//! Pointer interaction driven through the real UI, headless: events go in through
//! `egui::RawInput` and parameter gestures are checked on the host side of the context.

use super::{param_addr, DirectContext, Gestures};
use crate::camera::Projection;
use crate::editor::{StageApp, EDITOR_SIZE};
use crate::mute_bar::{mute_bar, CELL_RECTS};
use crate::params::{StageParams, ViewMode};
use crate::stage_geom::{self as geom, Handle, Shape, Target};
use crate::stage_view::scene_slots;
use crate::toolbar::DIR_RECT;
use egui::{
    pos2, vec2, Event, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, Rect,
    TouchPhase,
};
use nice_plug::prelude::*;
use nice_plug_core::context::gui::GuiContext;
use nice_plug_core::params::internals::ParamPtr;
use std::sync::Arc;

const PRIMARY: PointerButton = PointerButton::Primary;

struct Rig {
    ctx: egui::Context,
    app: StageApp,
    params: Arc<StageParams>,
    host: Arc<DirectContext>,
    gui: GuiContext,
    time: f64,
    dt: f64,
    mods: Modifiers,
    pointer: Pos2,
}

impl Rig {
    fn new() -> Self {
        let host = Arc::new(DirectContext::default());
        let params = Arc::new(StageParams::default());
        let mut rig = Self {
            ctx: egui::Context::default(),
            app: StageApp::for_preview(params.clone()),
            params,
            gui: GuiContext::new(host.clone()),
            host,
            time: 0.0,
            dt: 1.0 / 60.0,
            mods: Modifiers::NONE,
            pointer: Pos2::ZERO,
        };
        rig.idle(3);
        rig
    }

    fn frame(&mut self, mut events: Vec<Event>) {
        self.time += self.dt;
        events.insert(0, Event::ModifiersChanged(self.mods));
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(EDITOR_SIZE.0, EDITOR_SIZE.1),
            )),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let setter = self.gui.param_setter();
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| app.draw(ui, &setter));
        out.textures_delta.clear();
    }

    fn idle(&mut self, frames: usize) {
        for _ in 0..frames {
            self.frame(Vec::new());
        }
    }

    fn move_to(&mut self, p: Pos2) {
        self.pointer = p;
        self.frame(vec![Event::PointerMoved(p)]);
    }

    fn button(&mut self, button: PointerButton, pressed: bool) {
        let event = Event::PointerButton {
            pos: self.pointer,
            button,
            pressed,
            modifiers: self.mods,
        };
        self.frame(vec![event]);
    }

    fn press(&mut self, button: PointerButton) {
        self.button(button, true);
    }

    fn release(&mut self, button: PointerButton) {
        self.button(button, false);
        self.idle(2);
    }

    fn click(&mut self, at: Pos2) {
        self.move_to(at);
        self.press(PRIMARY);
        self.release(PRIMARY);
    }

    /// Moves to `to` in `steps` equal steps, one frame each.
    fn drag_to(&mut self, to: Pos2, steps: usize) {
        let from = self.pointer;
        for i in 1..=steps {
            self.move_to(from + (to - from) * (i as f32 / steps as f32));
        }
    }

    fn canvas() -> Rect {
        StageApp::test_canvas()
    }

    fn top_tf(&mut self) -> geom::Transform {
        self.app.view.top_transform(Self::canvas())
    }

    fn top_screen(&mut self, world: (f32, f32)) -> Pos2 {
        let (x, y) = self.top_tf().to_screen(world);
        pos2(x, y)
    }

    fn proj(&self) -> Projection {
        let c = Self::canvas();
        Projection::new(
            self.params.camera(),
            (c.left(), c.top(), c.width(), c.height()),
        )
    }

    fn set_value(&self, param: &FloatParam, v: f32) {
        let setter = self.gui.param_setter();
        setter.begin_set_parameter(param);
        setter.set_parameter(param, v);
        setter.end_set_parameter(param);
    }

    fn set_on(&self, param: &BoolParam, v: bool) {
        let setter = self.gui.param_setter();
        setter.begin_set_parameter(param);
        setter.set_parameter(param, v);
        setter.end_set_parameter(param);
    }

    /// Forgets the gestures of scene setup so only the interaction under test is counted.
    fn reset_gestures(&self) {
        self.host.gestures.lock().unwrap().clear();
    }

    fn gestures(&self, param: &FloatParam) -> Gestures {
        let addr = param_addr(ParamPtr::FloatParam(param));
        self.host
            .gestures
            .lock()
            .unwrap()
            .get(&addr)
            .copied()
            .unwrap_or_default()
    }

    fn bool_gestures(&self, param: &BoolParam) -> Gestures {
        let addr = param_addr(ParamPtr::BoolParam(param));
        self.host
            .gestures
            .lock()
            .unwrap()
            .get(&addr)
            .copied()
            .unwrap_or_default()
    }

    fn touched(&self) -> usize {
        self.host.gestures.lock().unwrap().len()
    }

    /// Every begin has its end, and no parameter was ever opened twice at once.
    fn assert_balanced(&self) {
        for (addr, g) in self.host.gestures.lock().unwrap().iter() {
            assert_eq!(g.begins, g.ends, "unbalanced gesture on {addr:#x}: {g:?}");
            assert_eq!(g.open, 0, "gesture left open on {addr:#x}: {g:?}");
            assert!(g.max_open <= 1, "nested gesture on {addr:#x}: {g:?}");
        }
    }

    fn selected_shape(&self, i: usize) -> Shape {
        let s = &self.params.sources[i];
        Shape {
            x: s.x.value(),
            y: s.y.value(),
            w: s.w.value(),
            d: s.d.value(),
            yaw_deg: s.yaw.value(),
        }
    }
}

const ONE_PAIR: Gestures = Gestures {
    begins: 1,
    ends: 1,
    open: 0,
    max_open: 1,
};

fn snapped(v: f32, grid: f32) -> f32 {
    (v / grid).round() * grid
}

fn assert_close(a: f32, b: f32, tol: f32) {
    assert!((a - b).abs() <= tol, "{a} != {b} (tol {tol})");
}

#[test]
fn top_body_drag_moves_by_the_dragged_distance_snapped() {
    let mut r = Rig::new();
    let tf = r.top_tf();
    let start = r.top_screen((0.0, 4.0));
    let end = start + vec2(40.0, -24.0);
    r.move_to(start);
    r.press(PRIMARY);
    r.drag_to(end, 8);
    r.release(PRIMARY);

    let (w0, w1) = (tf.to_world((start.x, start.y)), tf.to_world((end.x, end.y)));
    let s = &r.params.sources[0];
    assert_close(s.x.value(), snapped(w1.0 - w0.0, 0.5), 1e-3);
    assert_close(s.y.value(), snapped(4.0 + w1.1 - w0.1, 0.5), 1e-3);
    assert!(s.x.value() != 0.0 || s.y.value() != 4.0, "nothing moved");
    assert_eq!(r.gestures(&s.x), ONE_PAIR);
    assert_eq!(r.gestures(&s.y), ONE_PAIR);
    assert_eq!(r.touched(), 2);
    r.assert_balanced();
}

#[test]
fn top_body_drag_with_alt_is_not_snapped() {
    let mut r = Rig::new();
    let tf = r.top_tf();
    let start = r.top_screen((0.0, 4.0));
    let end = start + vec2(13.0, 7.0);
    r.mods = Modifiers::ALT;
    r.move_to(start);
    r.press(PRIMARY);
    r.drag_to(end, 6);
    r.release(PRIMARY);

    let (w0, w1) = (tf.to_world((start.x, start.y)), tf.to_world((end.x, end.y)));
    let s = &r.params.sources[0];
    assert_close(s.x.value(), w1.0 - w0.0, 0.02);
    assert_close(s.y.value(), 4.0 + w1.1 - w0.1, 0.02);
    assert!(snapped(s.x.value(), 0.5) != s.x.value());
    assert_eq!(r.gestures(&s.x), ONE_PAIR);
    assert_eq!(r.gestures(&s.y), ONE_PAIR);
    r.assert_balanced();
}

fn small_selected_source(r: &mut Rig) {
    let s = &r.params.sources[0];
    r.set_value(&s.w, 0.5);
    r.set_value(&s.d, 0.5);
    r.app.view.selected = Some(Target::Source(0));
    r.idle(2);
    r.reset_gestures();
}

fn right_handle(r: &mut Rig) -> Pos2 {
    let tf = r.top_tf();
    let spot = geom::handle_spot(&tf, &r.selected_shape(0), Handle::Right);
    assert!(spot.pushed, "the handle of a small source is pushed out");
    pos2(spot.pos.0, spot.pos.1)
}

#[test]
fn pressing_a_pushed_handle_without_moving_keeps_the_size() {
    let mut r = Rig::new();
    small_selected_source(&mut r);
    let handle = right_handle(&mut r);
    r.move_to(handle);
    r.press(PRIMARY);
    r.dt = 0.1;
    r.idle(10);
    r.release(PRIMARY);

    let s = &r.params.sources[0];
    assert_close(s.w.value(), 0.5, 1e-4);
    assert_close(s.d.value(), 0.5, 1e-4);
    r.assert_balanced();
}

#[test]
fn unsnapped_jitter_on_a_pushed_handle_keeps_the_size_nearly() {
    let mut r = Rig::new();
    small_selected_source(&mut r);
    let handle = right_handle(&mut r);
    r.mods = Modifiers::ALT;
    r.move_to(handle);
    r.press(PRIMARY);
    r.move_to(handle + vec2(1.0, 0.0));
    r.dt = 0.1;
    r.idle(10);
    r.release(PRIMARY);

    assert_close(r.params.sources[0].w.value(), 0.5, 0.15);
    r.assert_balanced();
}

#[test]
fn dragging_a_pushed_handle_outward_grows_the_width() {
    let mut r = Rig::new();
    small_selected_source(&mut r);
    let handle = right_handle(&mut r);
    r.move_to(handle);
    r.press(PRIMARY);
    r.drag_to(handle + vec2(40.0, 0.0), 8);
    r.release(PRIMARY);

    let s = &r.params.sources[0];
    assert!(s.w.value() > 0.9, "width {}", s.w.value());
    assert_close(s.d.value(), 0.5, 1e-4);
    assert_eq!(r.gestures(&s.w), ONE_PAIR);
    assert_eq!(r.gestures(&s.d), Gestures::default());
    r.assert_balanced();
}

fn select_with_dir(r: &mut Rig, dir: f32) -> Pos2 {
    r.set_value(&r.params.sources[0].directivity, dir);
    r.app.view.selected = Some(Target::Source(0));
    r.idle(2);
    r.reset_gestures();
    DIR_RECT
        .with(|c| c.get())
        .expect("the footer shows the Dir cell")
        .center()
}

#[test]
fn footer_dir_drag_changes_half_a_percent_per_pixel() {
    let mut r = Rig::new();
    let at = select_with_dir(&mut r, 0.5);
    r.move_to(at);
    r.press(PRIMARY);
    r.drag_to(at + vec2(20.0, 0.0), 5);
    r.release(PRIMARY);

    let dir = &r.params.sources[0].directivity;
    assert_close(dir.value(), 0.6, 1e-3);
    assert_eq!(r.gestures(dir), ONE_PAIR);
    r.assert_balanced();
}

#[test]
fn footer_dir_double_click_resets_to_default() {
    let mut r = Rig::new();
    let at = select_with_dir(&mut r, 0.5);
    r.move_to(at);
    r.press(PRIMARY);
    r.button(PRIMARY, false);
    r.press(PRIMARY);
    r.release(PRIMARY);

    let dir = &r.params.sources[0].directivity;
    assert_eq!(dir.value(), 0.0);
    assert_eq!(r.gestures(dir), ONE_PAIR);
    r.assert_balanced();
}

fn mute_button(source: usize) -> Option<Pos2> {
    CELL_RECTS.with(|c| {
        let cells = c.borrow();
        let cell = cells.iter().find(|(i, _)| *i == source);
        cell.map(|(_, rect)| rect.center())
    })
}

#[test]
fn a_mute_button_toggles_its_source_and_keeps_the_selection() {
    for mode in [ViewMode::Top, ViewMode::ThreeD] {
        let mut r = Rig::new();
        r.params.set_view_mode(mode);
        r.set_on(&r.params.sources[4].on, true);
        r.app.view.selected = Some(Target::Source(0));
        r.idle(2);
        r.reset_gestures();
        let at = mute_button(4).expect("an enabled source has a mute button");
        let params = r.params.clone();
        let mute = &params.sources[4].mute;

        r.click(at);
        assert!(mute.value());
        assert_eq!(r.bool_gestures(mute), ONE_PAIR);
        assert_eq!(r.touched(), 1);
        assert_eq!(r.app.view.selected, Some(Target::Source(0)));

        r.click(at);
        assert!(!mute.value());
        assert_eq!(r.touched(), 1);
        r.assert_balanced();
    }
}

#[test]
fn a_mute_bar_too_narrow_for_its_buttons_scrolls() {
    let host = Arc::new(DirectContext::default());
    let gui = GuiContext::new(host);
    let params = StageParams::default();
    for s in &params.sources {
        gui.param_setter().set_parameter(&s.on, true);
    }
    let bar = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 40.0));
    let ctx = egui::Context::default();
    let frame = |n: usize, events: Vec<Event>| {
        let input = egui::RawInput {
            screen_rect: Some(bar),
            time: Some(n as f64 / 60.0),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(bar));
            mute_bar(&mut ui, &gui.param_setter(), &params, None);
        });
        out.textures_delta.clear();
        CELL_RECTS.with(|c| c.borrow().last().expect("32 buttons").1)
    };
    frame(0, vec![Event::PointerMoved(bar.center())]);
    assert!(frame(1, Vec::new()).left() > bar.right());
    let wheel = Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -2000.0),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    };
    frame(2, vec![wheel]);
    for n in 3..60 {
        frame(n, Vec::new());
    }
    let last = frame(60, Vec::new());
    assert!(last.right() <= bar.right() + 0.5, "{last:?}");
}

#[test]
fn only_enabled_sources_have_a_mute_button() {
    let mut r = Rig::new();
    r.set_on(&r.params.sources[4].on, true);
    r.idle(2);
    let shown: Vec<usize> = CELL_RECTS.with(|c| c.borrow().iter().map(|(i, _)| *i).collect());
    assert_eq!(shown, [0, 4]);
}

#[test]
fn a_source_added_again_is_not_muted() {
    let mut r = Rig::new();
    let params = r.params.clone();
    let s = &params.sources[1];
    r.set_on(&s.mute, true);
    r.reset_gestures();
    r.app.view.add_source(&r.gui.param_setter(), &params);

    assert!(s.on.value());
    assert!(!s.mute.value());
    r.assert_balanced();
}

#[test]
fn adding_an_unmuted_source_sends_no_mute_gesture() {
    let mut r = Rig::new();
    let params = r.params.clone();
    r.reset_gestures();
    r.app.view.add_source(&r.gui.param_setter(), &params);

    let s = &params.sources[1];
    assert_eq!(r.bool_gestures(&s.on), ONE_PAIR);
    assert_eq!(r.bool_gestures(&s.mute), Gestures::default());
}

#[test]
fn clicking_a_listener_badge_toggles_binaural() {
    let mut r = Rig::new();
    let tf = r.top_tf();
    let (shapes, listeners) = scene_slots(&r.params);
    let _ = shapes;
    let badge = geom::top_badges(&tf, &listeners, None)[0].expect("listener 1 has a badge");
    let ((x0, y0), (x1, y1)) = badge.rect;
    let params = r.params.clone();
    let b = &params.listeners[0].binaural;
    assert!(!b.value());
    r.click(pos2((x0 + x1) * 0.5, (y0 + y1) * 0.5));

    assert!(b.value());
    assert_eq!(r.bool_gestures(b), ONE_PAIR);
    assert_eq!(r.app.view.selected, Some(Target::Listener(0)));
    r.assert_balanced();
}

fn start_body_drag(r: &mut Rig) -> Pos2 {
    let start = r.top_screen((0.0, 4.0));
    r.move_to(start);
    r.press(PRIMARY);
    r.drag_to(start + vec2(30.0, 0.0), 4);
    assert!(r.app.view.drag.is_some(), "the body drag is open");
    start
}

#[test]
fn switching_view_mode_mid_drag_ends_the_gesture() {
    let mut r = Rig::new();
    let start = start_body_drag(&mut r);
    let x = r.params.sources[0].x.value();
    r.params.set_view_mode(ViewMode::ThreeD);
    r.idle(1);

    assert!(r.app.view.drag.is_none());
    r.assert_balanced();
    assert_eq!(r.gestures(&r.params.sources[0].x), ONE_PAIR);
    r.drag_to(start + vec2(80.0, 40.0), 4);
    assert_eq!(r.params.sources[0].x.value(), x);
    r.release(PRIMARY);
    r.assert_balanced();
    assert_eq!(r.gestures(&r.params.sources[0].x), ONE_PAIR);
}

#[test]
fn releasing_outside_the_canvas_ends_the_gesture() {
    for outside in [pos2(450.0, 590.0), pos2(2000.0, 2000.0)] {
        let mut r = Rig::new();
        start_body_drag(&mut r);
        r.drag_to(outside, 4);
        r.release(PRIMARY);

        assert!(r.app.view.drag.is_none());
        assert_eq!(r.gestures(&r.params.sources[0].x), ONE_PAIR);
        r.assert_balanced();
    }
}

#[test]
fn changing_the_selection_mid_dir_drag_ends_the_gesture() {
    let mut r = Rig::new();
    r.set_on(&r.params.sources[1].on, true);
    let at = select_with_dir(&mut r, 0.5);
    r.move_to(at);
    r.press(PRIMARY);
    r.drag_to(at + vec2(10.0, 0.0), 3);
    let params = r.params.clone();
    let dir = &params.sources[0].directivity;
    assert_eq!(r.gestures(dir).open, 1);

    r.app.view.selected = Some(Target::Source(1));
    r.idle(1);
    assert_eq!(r.gestures(dir), ONE_PAIR);
    r.assert_balanced();

    let value = dir.value();
    r.drag_to(at + vec2(60.0, 0.0), 3);
    r.release(PRIMARY);
    assert_eq!(dir.value(), value);
    assert_eq!(
        r.gestures(&r.params.sources[1].directivity),
        Gestures::default()
    );
    r.assert_balanced();
}

fn empty_spot(r: &mut Rig) -> Pos2 {
    let tf = r.top_tf();
    let spot = pos2(Rig::canvas().left() + 60.0, Rig::canvas().center().y);
    let (shapes, listeners) = scene_slots(&r.params);
    assert!(geom::hit_test(
        &tf,
        &shapes,
        &listeners,
        r.app.view.selected,
        (spot.x, spot.y)
    )
    .is_none());
    spot
}

#[test]
fn dragging_empty_canvas_pans_without_touching_params() {
    let mut r = Rig::new();
    assert!(r.app.view.viewport.zoom > 1.0, "panning needs room");
    let before = r.top_screen((0.0, 0.0));
    let spot = empty_spot(&mut r);
    r.move_to(spot);
    r.press(PRIMARY);
    r.drag_to(spot + vec2(30.0, 12.0), 6);
    r.release(PRIMARY);

    let after = r.top_screen((0.0, 0.0));
    // The movement that tips the press over egui's drag threshold is not part of the pan.
    assert!((15.0..=30.0).contains(&(after.x - before.x)), "{after:?}");
    assert!((6.0..=12.0).contains(&(after.y - before.y)), "{after:?}");
    assert_eq!(r.touched(), 0);
}

#[test]
fn scrolling_over_the_canvas_zooms() {
    let mut r = Rig::new();
    let zoom = r.app.view.viewport.zoom;
    r.move_to(Rig::canvas().center());
    let wheel = Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, -60.0),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    };
    r.frame(vec![wheel]);
    r.idle(10);
    let out = r.app.view.viewport.zoom;
    r.frame(vec![Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 120.0),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    }]);
    r.idle(10);
    let back = r.app.view.viewport.zoom;

    assert_ne!(out, zoom, "scrolling one way changes the zoom");
    assert_ne!(back, out, "scrolling the other way changes it again");
    assert_eq!(r.touched(), 0);
}

#[test]
fn clicking_empty_canvas_deselects() {
    let mut r = Rig::new();
    r.app.view.selected = Some(Target::Source(0));
    r.idle(1);
    let spot = empty_spot(&mut r);
    r.click(spot);

    assert_eq!(r.app.view.selected, None);
    assert_eq!(r.touched(), 0);
}

fn field_rig(solids: bool) -> Rig {
    let mut r = Rig::new();
    r.params.set_view_mode(ViewMode::ThreeD);
    r.app.view.show_solids = solids;
    r.idle(3);
    r
}

#[test]
fn field_body_drag_moves_x_and_y() {
    for solids in [false, true] {
        let mut r = field_rig(solids);
        let (c, _) = r
            .proj()
            .project([0.0, 4.0, 0.0])
            .expect("in front of the camera");
        let start = pos2(c.0, c.1);
        r.move_to(start);
        r.press(PRIMARY);
        r.drag_to(start + vec2(40.0, 15.0), 8);
        r.release(PRIMARY);

        let s = &r.params.sources[0];
        assert!(s.x.value() != 0.0 || s.y.value() != 4.0, "nothing moved");
        assert_eq!(r.gestures(&s.x), ONE_PAIR);
        assert_eq!(r.gestures(&s.y), ONE_PAIR);
        assert_eq!(r.touched(), 2);
        r.assert_balanced();
    }
}

#[test]
fn field_drag_on_empty_space_orbits_the_camera() {
    let mut r = field_rig(false);
    let before = r.params.camera();
    let spot = Rig::canvas().min + vec2(50.0, 50.0);
    r.move_to(spot);
    r.press(PRIMARY);
    r.drag_to(spot + vec2(50.0, 0.0), 5);
    r.release(PRIMARY);

    assert_ne!(r.params.camera().azimuth_deg, before.azimuth_deg);
    assert_eq!(r.touched(), 0);
}
