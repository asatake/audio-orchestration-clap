//! Offscreen screenshots of the editor, rendered by a CPU rasterizer over egui's tessellated
//! meshes. Run manually:
//! `STAGE_PREVIEW_DIR=<dir> cargo test -p orchestration_stage --locked preview -- --ignored --nocapture`

use crate::camera::Camera;
use crate::editor::{StageApp, EDITOR_SIZE};
use crate::params::{StageParams, ViewMode};
use crate::stage_geom::Target;
use egui::epaint::Primitive;
use egui::{ColorImage, ImageData, Rect, TextureId};
use nice_plug::prelude::*;
use nice_plug_core::context::gui::{GuiContext, GuiContextInner};
use nice_plug_core::context::PluginApi;
use nice_plug_core::params::internals::ParamPtr;
use nice_plug_core::plugin::PluginState;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

const PPP: f32 = 2.0;

/// Begin/end bookkeeping of one parameter's edit gestures.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Gestures {
    begins: u32,
    ends: u32,
    open: u32,
    max_open: u32,
}

/// Applies parameter changes directly, with no host behind it, and records every gesture.
#[derive(Default)]
struct DirectContext {
    gestures: Mutex<HashMap<usize, Gestures>>,
}

fn param_addr(param: ParamPtr) -> usize {
    match param {
        ParamPtr::FloatParam(p) => p as usize,
        ParamPtr::IntParam(p) => p as usize,
        ParamPtr::BoolParam(p) => p as usize,
        ParamPtr::EnumParam(p) => p as usize,
    }
}

impl DirectContext {
    fn track(&self, param: ParamPtr, f: impl FnOnce(&mut Gestures)) {
        let mut map = self.gestures.lock().expect("gesture lock");
        f(map.entry(param_addr(param)).or_default());
    }
}

impl GuiContextInner for DirectContext {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Standalone
    }
    unsafe fn raw_begin_set_parameter(&self, param: ParamPtr) {
        self.track(param, |g| {
            g.begins += 1;
            g.open += 1;
            g.max_open = g.max_open.max(g.open);
        });
    }
    unsafe fn raw_set_parameter_normalized(&self, param: ParamPtr, normalized: f32) {
        // SAFETY: every `ParamPtr` here comes from a `StageParams` that outlives the call.
        unsafe { param._internal_set_normalized_value(normalized) };
    }
    unsafe fn raw_end_set_parameter(&self, param: ParamPtr) {
        self.track(param, |g| {
            g.ends += 1;
            g.open = g.open.saturating_sub(1);
        });
    }
    fn get_state(&self) -> PluginState {
        unimplemented!("the preview harness has no plugin state")
    }
    fn set_state(&self, _state: PluginState) {}
    fn request_restart(&self) {}
}

struct Image {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

fn sample(tex: &ColorImage, u: f32, v: f32) -> [f32; 4] {
    let [tw, th] = tex.size;
    let x = (u * tw as f32 - 0.5).clamp(0.0, tw as f32 - 1.0);
    let y = (v * th as f32 - 0.5).clamp(0.0, th as f32 - 1.0);
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(tw - 1), (y0 + 1).min(th - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let px = |x: usize, y: usize| {
        let c = tex.pixels[y * tw + x];
        [c.r(), c.g(), c.b(), c.a()].map(|v| v as f32 / 255.0)
    };
    let (a, b, c, d) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
    std::array::from_fn(|i| {
        let top = a[i] + (b[i] - a[i]) * fx;
        let bot = c[i] + (d[i] - c[i]) * fx;
        top + (bot - top) * fy
    })
}

fn is_top_left(a: [f32; 2], b: [f32; 2]) -> bool {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    dy < 0.0 || (dy == 0.0 && dx > 0.0)
}

fn raster_mesh(
    img: &mut Image,
    mesh: &egui::Mesh,
    clip: Rect,
    textures: &HashMap<TextureId, ColorImage>,
) {
    let tex = textures.get(&mesh.texture_id);
    let (x_lo, x_hi) = (
        (clip.min.x * PPP).max(0.0),
        (clip.max.x * PPP).min(img.w as f32),
    );
    let (y_lo, y_hi) = (
        (clip.min.y * PPP).max(0.0),
        (clip.max.y * PPP).min(img.h as f32),
    );
    for tri in mesh.indices.as_chunks::<3>().0 {
        let v = [0, 1, 2].map(|k| mesh.vertices[tri[k] as usize]);
        let p = v.map(|v| [v.pos.x * PPP, v.pos.y * PPP]);
        let area =
            (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
        if area == 0.0 {
            continue;
        }
        let sign = area.signum();
        let min_x = p.iter().map(|q| q[0]).fold(f32::MAX, f32::min).max(x_lo);
        let max_x = p.iter().map(|q| q[0]).fold(f32::MIN, f32::max).min(x_hi);
        let min_y = p.iter().map(|q| q[1]).fold(f32::MAX, f32::min).max(y_lo);
        let max_y = p.iter().map(|q| q[1]).fold(f32::MIN, f32::max).min(y_hi);
        for py in (min_y.floor() as i32).max(0)..(max_y.ceil() as i32) {
            for px in (min_x.floor() as i32).max(0)..(max_x.ceil() as i32) {
                let (cx, cy) = (px as f32 + 0.5, py as f32 + 0.5);
                if cx < x_lo || cx >= x_hi || cy < y_lo || cy >= y_hi {
                    continue;
                }
                let edge = |a: [f32; 2], b: [f32; 2]| {
                    (b[0] - a[0]) * (cy - a[1]) - (b[1] - a[1]) * (cx - a[0])
                };
                let mut w = [edge(p[1], p[2]), edge(p[2], p[0]), edge(p[0], p[1])];
                let edges = [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])];
                let mut inside = true;
                for k in 0..3 {
                    w[k] *= sign;
                    let (a, b) = if sign > 0.0 {
                        edges[k]
                    } else {
                        (edges[k].1, edges[k].0)
                    };
                    if w[k] < 0.0 || (w[k] == 0.0 && !is_top_left(a, b)) {
                        inside = false;
                    }
                }
                if !inside {
                    continue;
                }
                let inv = 1.0 / area.abs();
                let l = w.map(|x| x * inv);
                let mut src = [0.0f32; 4];
                let mut uv = [0.0f32; 2];
                for k in 0..3 {
                    let c = v[k].color;
                    let col = [c.r(), c.g(), c.b(), c.a()].map(|x| x as f32 / 255.0);
                    for (s, c) in src.iter_mut().zip(col) {
                        *s += c * l[k];
                    }
                    uv[0] += v[k].uv.x * l[k];
                    uv[1] += v[k].uv.y * l[k];
                }
                if let Some(t) = tex {
                    let t = sample(t, uv[0], uv[1]);
                    for (s, t) in src.iter_mut().zip(t) {
                        *s *= t;
                    }
                }
                let o = (py as usize * img.w + px as usize) * 3;
                let inv_a = 1.0 - src[3];
                for (k, s) in src.iter().take(3).enumerate() {
                    let d = img.rgb[o + k] as f32 / 255.0;
                    img.rgb[o + k] = ((s + d * inv_a).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
            }
        }
    }
}

fn apply_deltas(textures: &mut HashMap<TextureId, ColorImage>, delta: &mut egui::TexturesDelta) {
    for (id, deltas) in &delta.set {
        for d in deltas {
            let ImageData::Color(src) = &d.image;
            match d.pos {
                None => {
                    textures.insert(*id, (**src).clone());
                }
                Some([x0, y0]) => {
                    let Some(dst) = textures.get_mut(id) else {
                        continue;
                    };
                    for y in 0..src.size[1] {
                        for x in 0..src.size[0] {
                            dst.pixels[(y0 + y) * dst.size[0] + x0 + x] =
                                src.pixels[y * src.size[0] + x];
                        }
                    }
                }
            }
        }
    }
    for id in &delta.free {
        textures.remove(id);
    }
    delta.clear();
}

fn render(app: &mut StageApp, setter: &ParamSetter, glow: &[f32; 32]) -> Image {
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(PPP);
    let mut textures = HashMap::new();
    let mut last = None;
    for frame in 0..6 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(EDITOR_SIZE.0, EDITOR_SIZE.1),
            )),
            time: Some(frame as f64 / 60.0),
            ..Default::default()
        };
        app.view.glow = *glow;
        let mut out = ctx.run_ui(input, |ui| app.draw(ui, setter));
        apply_deltas(&mut textures, &mut out.textures_delta);
        last = Some(out);
        if frame == 0 {
            if let Some(zoom) = PENDING_ZOOM.with(|z| z.take()) {
                app.view.viewport.zoom = zoom;
            }
        }
    }
    let out = last.expect("at least one frame");
    let prims = ctx.tessellate(out.shapes, PPP);
    let (w, h) = (
        (EDITOR_SIZE.0 * PPP) as usize,
        (EDITOR_SIZE.1 * PPP) as usize,
    );
    let mut img = Image {
        w,
        h,
        rgb: vec![24; w * h * 3],
    };
    for p in &prims {
        if let Primitive::Mesh(mesh) = &p.primitive {
            raster_mesh(&mut img, mesh, p.clip_rect, &textures);
        }
    }
    img
}

thread_local! {
    /// The viewport frames itself on the first frame; a requested zoom must land after that.
    static PENDING_ZOOM: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend(data);
    out.extend(&body);
    out.extend(crc32(&body).to_be_bytes());
}

fn encode_png(img: &Image) -> Vec<u8> {
    let mut raw = Vec::with_capacity((img.w * 3 + 1) * img.h);
    for row in img.rgb.chunks(img.w * 3) {
        raw.push(0);
        raw.extend(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend(*b);
    }
    z.extend(adler32(&raw).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend((img.w as u32).to_be_bytes());
    ihdr.extend((img.h as u32).to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]);
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn set_f(setter: &ParamSetter, p: &FloatParam, v: f32) {
    setter.set_parameter(p, v);
}

fn set_b(setter: &ParamSetter, p: &BoolParam, v: bool) {
    setter.set_parameter(p, v);
}

#[derive(Clone, Copy)]
enum Look {
    Top,
    Field,
    Solid,
}

fn shoot(
    dir: &Path,
    name: &str,
    look: Look,
    params: &Arc<StageParams>,
    build: impl Fn(&mut StageApp, &ParamSetter) -> [f32; 32],
) {
    let gui = GuiContext::new(Arc::new(DirectContext::default()));
    let setter = gui.param_setter();
    let mut app = StageApp::for_preview(params.clone());
    let glow = build(&mut app, &setter);
    params.set_view_mode(match look {
        Look::Top => ViewMode::Top,
        _ => ViewMode::ThreeD,
    });
    app.view.show_solids = matches!(look, Look::Solid);
    let img = render(&mut app, &setter, &glow);
    let path = dir.join(name);
    std::fs::write(&path, encode_png(&img)).expect("write png");
    println!("wrote {}", path.display());
}

fn sample_scene(
    params: &Arc<StageParams>,
) -> impl Fn(&mut StageApp, &ParamSetter) -> [f32; 32] + '_ {
    move |app, setter| {
        let spots = [
            (-5.0, 2.0, 1.0, -27.0),
            (-1.5, 4.0, 2.5, -10.0),
            (2.0, 4.0, 1.5, 12.0),
            (5.5, 2.0, 0.0, 29.0),
        ];
        for (s, (x, y, z, yaw)) in params.sources.iter().zip(spots) {
            set_b(setter, &s.on, true);
            set_f(setter, &s.x, x);
            set_f(setter, &s.y, y);
            set_f(setter, &s.z, z);
            set_f(setter, &s.yaw, yaw);
        }
        set_f(setter, &params.sources[1].directivity, 0.75);
        set_b(setter, &params.sources[2].mute, true);
        let l = &params.listeners;
        set_b(setter, &l[0].on, true);
        set_f(setter, &l[0].x, 0.0);
        set_f(setter, &l[0].y, -4.0);
        set_b(setter, &l[1].on, true);
        set_b(setter, &l[1].binaural, true);
        set_f(setter, &l[1].x, -4.0);
        set_f(setter, &l[1].y, -4.0);
        set_b(setter, &l[2].on, false);
        app.view.selected = Some(Target::Source(1));
        params.set_camera(Camera {
            azimuth_deg: -19.0,
            elevation_deg: 37.0,
            distance: 20.0,
        });
        PENDING_ZOOM.with(|z| z.set(Some(2.18)));
        let mut glow = [0.0; 32];
        glow[..4].copy_from_slice(&[0.8, 0.6, 0.0, 0.7]);
        glow
    }
}

fn many_scene(params: &Arc<StageParams>) -> impl Fn(&mut StageApp, &ParamSetter) -> [f32; 32] + '_ {
    move |app, setter| {
        for s in &params.sources {
            set_b(setter, &s.on, true);
        }
        for l in &params.listeners {
            set_b(setter, &l.on, true);
        }
        set_f(setter, &params.listeners[2].z, -2.0);
        app.view.selected = Some(Target::Source(31));
        [0.0; 32]
    }
}

fn single_scene(
    params: &Arc<StageParams>,
) -> impl Fn(&mut StageApp, &ParamSetter) -> [f32; 32] + '_ {
    move |app, setter| {
        let s = &params.sources[0];
        set_f(setter, &s.w, 0.5);
        set_f(setter, &s.d, 0.5);
        set_f(setter, &s.directivity, 0.0);
        app.view.selected = Some(Target::Source(0));
        [0.0; 32]
    }
}

#[test]
#[ignore = "manual: needs STAGE_PREVIEW_DIR"]
fn preview_screenshots() {
    let Ok(dir) = std::env::var("STAGE_PREVIEW_DIR") else {
        println!("STAGE_PREVIEW_DIR is not set; skipping");
        return;
    };
    let dir = Path::new(&dir);
    std::fs::create_dir_all(dir).expect("create output dir");
    let fresh = || Arc::new(StageParams::default());

    for (name, look) in [
        ("sample_top.png", Look::Top),
        ("sample_field.png", Look::Field),
        ("sample_solid.png", Look::Solid),
    ] {
        let p = fresh();
        shoot(dir, name, look, &p, sample_scene(&p));
    }
    for (name, look) in [("many_top.png", Look::Top), ("many_field.png", Look::Field)] {
        let p = fresh();
        shoot(dir, name, look, &p, many_scene(&p));
    }
    let p = fresh();
    shoot(dir, "single_top.png", Look::Top, &p, single_scene(&p));
}

#[cfg(test)]
mod interaction;

#[test]
fn png_encoder_emits_valid_header_and_stored_blocks() {
    let img = Image {
        w: 2,
        h: 2,
        rgb: vec![255; 12],
    };
    let png = encode_png(&img);
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    assert_eq!(&png[12..16], b"IHDR");
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
}
