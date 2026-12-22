//! Look shared by the Top view and the Field view: palette, canvas, distance floor and the
//! screen-space markers. World positions are mapped by a `WorldMap`, so both views run the same
//! painting code; numbers and icons are always upright, and directions are computed in world
//! space before they are projected. Layout (radius, badge rectangle, handle positions) is passed
//! in by the caller, which owns the matching hit testing.

use crate::camera::Projection;
use crate::directivity_view;
use crate::stage_geom::{self as geom, Handle, Hit, SourceHandles, Transform};
use egui::epaint::Mesh;
use egui::{vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use stage_core::Source;
use std::f32::consts::{PI, TAU};

pub const CANVAS_EDGE: Color32 = Color32::from_rgb(0x0b, 0x0f, 0x16);
pub const CANVAS_CENTRE: Color32 = Color32::from_rgb(0x1f, 0x30, 0x41);
pub const SOURCE: Color32 = Color32::from_rgb(0xff, 0xc0, 0x64);
/// Replaces `SOURCE` on a muted source; selection stays amber.
const SOURCE_MUTED: Color32 = Color32::from_rgb(0x89, 0x96, 0xa6);
pub const LISTENER: Color32 = Color32::from_rgb(0x5e, 0xe0, 0xd8);
pub const TOOLBAR_BG: Color32 = Color32::from_rgb(0x19, 0x1f, 0x29);
pub const BORDER: Color32 = Color32::from_rgb(0x35, 0x42, 0x53);
pub const TEXT: Color32 = Color32::from_rgb(0xe5, 0xed, 0xf5);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0xa4, 0xb5, 0xc8);

/// Marker body and badge fill. The markers carry their own dark fill so that rings, ticks and
/// the gradient never show through them.
const MARKER_FILL: Color32 = Color32::from_rgb(19, 25, 33);
const INK: Color32 = Color32::from_rgb(152, 189, 218);

/// The canvas gradient reaches `CANVAS_GLOW_SCALE` of the canvas size from the centre, so it
/// has faded out at the nearest edge and only the corners show the pure edge colour.
const CANVAS_GLOW_SCALE: f32 = 0.55;
const GLOW_SEGMENTS: usize = 64;
const GLOW_RINGS: usize = 20;

const RING_STROKE: f32 = 1.6;
const SELECTION_GAP: f32 = 5.;
const SNAP_MARK_GAP: f32 = 3.;
const SNAP_MARK_LEN: f32 = 6.;
const GLOW_RADIUS: (f32, f32) = (40., 58.);
const GLOW_ALPHA: f32 = 160.;
/// Below 1, lifts quiet and mid levels so a source at a typical mix level visibly glows.
const GLOW_CURVE: f32 = 0.7;
const OUTLINE_ALPHA: u8 = 150;

const FAN_PX: f32 = 100.;
const FAN_EXTENT_M: (f32, f32) = (1.4, 4.5);
const FAN_HALF_ANGLE: f32 = 0.55;
const FAN_ROWS: usize = 20;
const FAN_COLS: usize = 40;
const FAN_RIM_ROW: usize = 16;
/// Two markers closer than this many pixels make the scene crowded.
const CROWD_PX: f32 = 56.;
const CROWDED_DIM: f32 = 0.4;

const FLOOR_RADIUS: f32 = 16.;
const FLOOR_FALLBACK_PX_PER_METRE: f32 = 20.;
const MIN_RING_PX: f32 = 11.;
const MIN_LABEL_PX: f32 = 44.;
const MIN_TICK_PX: f32 = 7.;
const LONG_TICK_PX: f32 = 7.;
const SHORT_TICK_PX: f32 = 3.;
const RING_SEGMENTS: usize = 192;
const TICK_COUNTS: [usize; 3] = [72, 36, 12];
const GRID_DOT_MIN_PX: f32 = 14.;

const LETTER_GAP: f32 = 9.;
const LETTER_FONT: f32 = 12.;
const GUIDE_ALPHA: u8 = 120;
const LEADER_ALPHA: u8 = 160;
const ANCHOR_DOT: f32 = 1.8;
const NUMBER_FONT_RATIO: f32 = 0.93;
const BADGE_FONT: f32 = 13.;
const BADGE_CORNER: f32 = 5.;
/// Side of the `M` glyph's box, and the gap it cuts into a muted marker's rim.
const MUTE_GLYPH: f32 = 7.;
const MUTE_GLYPH_STROKE: f32 = 1.4;
/// Opacity of a muted source's body; its selection ring stays opaque.
pub const MUTED_OPACITY: f32 = 0.6;
const MUTE_NOTCH: Vec2 = vec2(12., 10.);
const HEADBAND_RATIO: f32 = 0.48;
const CUP_OFFSET: Vec2 = vec2(0.4, 0.19);
const CUP_SIZE: Vec2 = vec2(0.25, 0.47);
const FLOOR_LABEL_RISE: f32 = 11.;
const FLOOR_LABEL_FONT: f32 = 11.;

pub fn tint(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

fn fade(c: Color32, alpha: f32) -> Color32 {
    tint(c, alpha.clamp(0., 255.) as u8)
}

/// What a view must offer to the markers: where a world point lands on screen and how many
/// world metres one pixel covers there.
pub trait WorldMap {
    fn map(&self, p: [f32; 3]) -> Option<Pos2>;
    fn metres_per_px(&self, p: [f32; 3]) -> Option<f32>;
}

impl WorldMap for Transform {
    fn map(&self, p: [f32; 3]) -> Option<Pos2> {
        let (x, y) = self.to_screen((p[0], p[1]));
        Some(Pos2::new(x, y))
    }

    fn metres_per_px(&self, _: [f32; 3]) -> Option<f32> {
        Some(1. / self.length(1.))
    }
}

impl WorldMap for Projection {
    fn map(&self, p: [f32; 3]) -> Option<Pos2> {
        self.project(p).map(|((x, y), _)| Pos2::new(x, y))
    }

    fn metres_per_px(&self, p: [f32; 3]) -> Option<f32> {
        self.project(p)
            .map(|(_, depth)| Projection::metres_per_pixel(self, depth))
    }
}

/// Interaction state of a marker. `glow_level` (0..1) is the halo of the source's level meter.
#[derive(Clone, Copy, Debug, Default)]
pub struct MarkerStyle {
    pub selected: bool,
    pub hovered: bool,
    pub muted: bool,
    pub glow_level: f32,
}

pub fn source_color(muted: bool) -> Color32 {
    if muted {
        SOURCE_MUTED
    } else {
        SOURCE
    }
}

/// Soft bell that reaches 0 at `t = 1` with zero slope, so the edge of a gradient never shows.
fn bell(t: f32) -> f32 {
    let q = 1. - t * t;
    q * q
}

/// Radial gradient in a single mesh with `GLOW_RINGS` rings; `colour_at(t)` is the vertex colour
/// at the radius share `t`.
fn radial(p: &Painter, c: Pos2, size: Vec2, colour_at: impl Fn(f32) -> Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(c, colour_at(0.));
    let n = GLOW_SEGMENTS as u32;
    for j in 0..GLOW_RINGS as u32 {
        let t = (j + 1) as f32 / GLOW_RINGS as f32;
        let colour = colour_at(t);
        for i in 0..n {
            let angle = i as f32 * TAU / n as f32;
            m.colored_vertex(c + Vec2::angled(angle) * size * t, colour);
            let k = 1 + j * n + i;
            let next = 1 + j * n + (i + 1) % n;
            if j == 0 {
                m.add_triangle(0, k, next);
            } else {
                m.add_triangle(k - n, k, next);
                m.add_triangle(k - n, next, next - n);
            }
        }
    }
    p.add(egui::Shape::mesh(m));
}

pub fn glow(p: &Painter, c: Pos2, size: Vec2, color: Color32, alpha: u8) {
    radial(p, c, size, |t| fade(color, bell(t) * f32::from(alpha)));
}

/// Dark canvas with a soft lighter area around the centre of `rect`. The gradient is opaque and
/// ends in the edge colour, so it has no visible boundary against the fill.
pub fn paint_canvas(p: &Painter, rect: Rect) {
    p.rect_filled(rect, 0., CANVAS_EDGE);
    radial(p, rect.center(), rect.size() * CANVAS_GLOW_SCALE, |t| {
        CANVAS_EDGE.lerp_to_gamma(CANVAS_CENTRE, bell(t))
    });
}

fn floor_point(map: &dyn WorldMap, r: f32, angle: f32) -> Option<Pos2> {
    map.map([angle.cos() * r, angle.sin() * r, 0.])
}

fn px_per_metre(map: &dyn WorldMap) -> f32 {
    map.metres_per_px([0.; 3])
        .filter(|m| *m > 0.)
        .map_or(FLOOR_FALLBACK_PX_PER_METRE, |m| 1. / m)
}

/// Smallest `first * 2^k` metres that spans at least `min_px` pixels.
fn thinned_step(first: f32, px_per_metre: f32, min_px: f32) -> f32 {
    let mut step = first;
    while step * px_per_metre < min_px && step < FLOOR_RADIUS {
        step *= 2.;
    }
    step
}

/// Ticks around a ring of `radius_px`: the finest division whose ticks stay `MIN_TICK_PX` apart.
fn tick_count(radius_px: f32) -> usize {
    TICK_COUNTS
        .into_iter()
        .find(|&n| TAU * radius_px / n as f32 >= MIN_TICK_PX)
        .unwrap_or(TICK_COUNTS[TICK_COUNTS.len() - 1])
}

fn paint_ring(p: &Painter, map: &dyn WorldMap, r: f32, stroke: Stroke) {
    let mut run: Vec<Pos2> = Vec::new();
    for i in 0..=RING_SEGMENTS {
        match floor_point(map, r, TAU * i as f32 / RING_SEGMENTS as f32) {
            Some(q) => run.push(q),
            None => flush(p, &mut run, stroke),
        }
    }
    flush(p, &mut run, stroke);
}

fn flush(p: &Painter, run: &mut Vec<Pos2>, stroke: Stroke) {
    if run.len() > 1 {
        p.add(egui::Shape::line(std::mem::take(run), stroke));
    } else {
        run.clear();
    }
}

fn paint_ticks(p: &Painter, map: &dyn WorldMap, r: f32, ppm: f32, alpha: f32) {
    let count = tick_count(r * ppm);
    let stroke = Stroke::new(1., fade(INK, alpha));
    for i in 0..count {
        let angle = TAU * i as f32 / count as f32;
        let px = if i % (count / 12) == 0 {
            LONG_TICK_PX
        } else {
            SHORT_TICK_PX
        };
        if let (Some(a), Some(b)) = (
            floor_point(map, r, angle),
            floor_point(map, r - px / ppm, angle),
        ) {
            p.line_segment([a, b], stroke);
        }
    }
}

/// Rings every 2 m measured from the stage origin, ticks on every 4 m, and distance labels along
/// the direction `label_angle` (radians from +x). Rings, ticks and labels thin out together when
/// the scale shrinks.
pub fn paint_floor(p: &Painter, map: &dyn WorldMap, label_angle: f32) {
    let ppm = px_per_metre(map);
    let step = thinned_step(2., ppm, MIN_RING_PX);
    let major_every = step.max(4.);
    for k in 1..=(FLOOR_RADIUS / step) as usize {
        let r = k as f32 * step;
        let major = r % major_every == 0.;
        let alpha = if major { 65. - r * 2.5 } else { 32. - r * 1.5 };
        paint_ring(p, map, r, Stroke::new(1., fade(INK, alpha)));
        if major {
            paint_ticks(p, map, r, ppm, alpha * 1.7);
        }
    }
    if let Some(c) = map.map([0.; 3]) {
        for d in [vec2(5., 0.), vec2(0., 5.)] {
            p.line_segment([c - d, c + d], Stroke::new(1., fade(INK, 180.)));
        }
    }
    let clip = p.clip_rect().shrink(22.);
    let label_step = thinned_step(4., ppm, MIN_LABEL_PX);
    for k in 1..=(FLOOR_RADIUS / label_step) as usize {
        let r = k as f32 * label_step;
        if let Some(q) = floor_point(map, r, label_angle).filter(|q| clip.contains(*q)) {
            p.text(
                q + vec2(0., -FLOOR_LABEL_RISE),
                Align2::CENTER_CENTER,
                format!("{r:.0} m"),
                FontId::monospace(FLOOR_LABEL_FONT),
                fade(INK, 175.),
            );
        }
    }
}

/// Faint dots along the four axes; they give the perspective floor a sense of scale.
pub fn paint_axis_dots(p: &Painter, map: &dyn WorldMap) {
    for i in 0..4 {
        let a = TAU * i as f32 / 4.;
        for n in 1..32u8 {
            if let Some(q) = floor_point(map, f32::from(n) * 0.5, a) {
                let radius = if n % 2 == 0 { 1.25 } else { 0.7 };
                p.circle_filled(q, radius, tint(INK, 105 - 2 * n));
            }
        }
    }
}

/// Snap helper points of `spacing` metres inside the world rectangle `bounds`, coarsened when
/// they would be crowded.
pub fn paint_grid_dots(
    p: &Painter,
    map: &dyn WorldMap,
    spacing: f32,
    bounds: (geom::Pt, geom::Pt),
) {
    let ppm = px_per_metre(map);
    let step = geom::visible_spacing(spacing, ppm * geom::MIN_GRID_PIXELS / GRID_DOT_MIN_PX);
    let clip = p.clip_rect().expand(2.);
    let (lo, hi) = bounds;
    let xs = geom::grid_lines(lo.0.max(-FLOOR_RADIUS), hi.0.min(FLOOR_RADIUS), step);
    let ys = geom::grid_lines(lo.1.max(-FLOOR_RADIUS), hi.1.min(FLOOR_RADIUS), step);
    let colour = tint(INK, 60);
    for &x in &xs {
        for &y in &ys {
            if let Some(q) = map.map([x, y, 0.]).filter(|q| clip.contains(*q)) {
                p.circle_filled(q, 0.9, colour);
            }
        }
    }
}

/// Marks the grid point an object is being snapped to. It is painted above the markers and
/// reaches beyond the selection ring, which would otherwise cover it: the dragged object sits
/// exactly on that point.
pub fn paint_snap_highlight(p: &Painter, map: &dyn WorldMap, at: geom::Pt) {
    let Some(c) = map.map([at.0, at.1, 0.]) else {
        return;
    };
    let inner = geom::MARKER_RADIUS + SELECTION_GAP + SNAP_MARK_GAP;
    let stroke = Stroke::new(1.4, tint(SOURCE, 220));
    for i in 0..4 {
        let d = Vec2::angled(TAU * i as f32 / 4.);
        p.line_segment([c + d * inner, c + d * (inner + SNAP_MARK_LEN)], stroke);
    }
}

/// Whether any two markers sit closer than `CROWD_PX`.
pub fn is_crowded(points: &[Pos2]) -> bool {
    points
        .iter()
        .enumerate()
        .any(|(i, a)| points[i + 1..].iter().any(|b| a.distance(*b) < CROWD_PX))
}

/// Fan length in world metres: about `FAN_PX` pixels, within sane metric bounds.
pub fn fan_extent_m(map: &dyn WorldMap, at: [f32; 3]) -> f32 {
    map.metres_per_px(at).map_or(FAN_EXTENT_M.0, |m| {
        (m * FAN_PX).clamp(FAN_EXTENT_M.0, FAN_EXTENT_M.1)
    })
}

/// A short sector that shows which way an object faces. It never stands for range or gain.
#[derive(Clone, Copy, Debug)]
pub struct Fan {
    pub origin: [f32; 3],
    /// Degrees clockwise from world +y.
    pub heading_deg: f32,
    pub color: Color32,
    pub active: bool,
    /// Recedes behind the fans of sources that sound.
    pub muted: bool,
    /// Scales the alpha; below 1 when the scene is crowded.
    pub dim: f32,
}

/// World heading of a source's mouth: it faces away from the back axis that yaw turns.
pub fn source_heading(yaw_deg: f32) -> f32 {
    yaw_deg + 180.
}

pub fn dim_for(crowded: bool, active: bool) -> f32 {
    if crowded && !active {
        CROWDED_DIM
    } else {
        1.
    }
}

/// Paints the fan; vertices that fail to project (behind the camera) only drop their own cells.
pub fn paint_yaw_fan(p: &Painter, map: &dyn WorldMap, fan: &Fan) {
    let extent = fan_extent_m(map, fan.origin);
    let cols = FAN_COLS + 1;
    let (peak, rim_alpha) = match (fan.muted, fan.active) {
        (false, true) => (140., 175.),
        (false, false) => (83., 92.),
        (true, true) => (48., 100.),
        (true, false) => (32., 72.),
    };
    let peak = peak * fan.dim;
    let mut mesh = Mesh::default();
    let mut ok = vec![true; (FAN_ROWS + 1) * cols];
    let mut rim: Vec<Option<Pos2>> = Vec::new();
    for j in 0..=FAN_ROWS {
        let t = j as f32 / FAN_ROWS as f32;
        for i in 0..cols {
            let u = i as f32 / (FAN_COLS / 2) as f32 - 1.;
            let a = fan.heading_deg.to_radians() + u * FAN_HALF_ANGLE;
            let d = extent * t;
            let at = [
                fan.origin[0] + d * a.sin(),
                fan.origin[1] + d * a.cos(),
                fan.origin[2],
            ];
            let q = map.map(at);
            let s = 1. - t;
            let alpha = s * s * (3. - 2. * s) * (1. - u * u * 0.82) * peak;
            mesh.colored_vertex(q.unwrap_or(Pos2::ZERO), fade(fan.color, alpha));
            ok[j * cols + i] = q.is_some();
            if j == FAN_RIM_ROW {
                rim.push(q);
            }
        }
    }
    for j in 1..=FAN_ROWS {
        for i in 1..cols {
            let k = j * cols + i;
            let corners = [k - cols - 1, k - 1, k, k - cols];
            if corners.iter().all(|&c| ok[c]) {
                let [a, b, c, d] = corners.map(|c| c as u32);
                mesh.add_triangle(a, b, c);
                mesh.add_triangle(a, c, d);
            }
        }
    }
    p.add(egui::Shape::mesh(mesh));
    let stroke = Stroke::new(1.2, fade(fan.color, rim_alpha * fan.dim));
    let mut run = Vec::new();
    for q in rim {
        match q {
            Some(q) => run.push(q),
            None => flush(p, &mut run, stroke),
        }
    }
    flush(p, &mut run, stroke);
}

/// Level halo of a marker: a single soft gradient, absent at level 0. It is wide, so every
/// marker's underlay goes below every disc: otherwise one object's halo would wash over its
/// neighbours. Selection is shown by the ring only, never by a second halo.
pub fn paint_underlay(p: &Painter, c: Pos2, color: Color32, style: MarkerStyle) {
    let level = style.glow_level.clamp(0., 1.).powf(GLOW_CURVE);
    if level > 0. {
        let size = GLOW_RADIUS.0 + (GLOW_RADIUS.1 - GLOW_RADIUS.0) * level;
        glow(p, c, Vec2::splat(size), color, (level * GLOW_ALPHA) as u8);
    }
}

/// Outline of the source's HF directivity on the plane at its height. The on-screen size is
/// fixed in pixels at the source and the points are placed in the world, so the Field view
/// shows it in perspective.
pub fn paint_directivity_outline(p: &Painter, map: &dyn WorldMap, src: &Source) {
    let origin = [src.x, src.y, src.z];
    let Some(mpp) = map.metres_per_px(origin) else {
        return;
    };
    let stroke = Stroke::new(1.2, tint(SOURCE, OUTLINE_ALPHA));
    let mut run = Vec::new();
    for (angle, radius_px) in directivity_view::outline(src) {
        let (s, c) = angle.to_radians().sin_cos();
        let d = radius_px * mpp;
        match map.map([origin[0] + d * s, origin[1] + d * c, origin[2]]) {
            Some(q) => run.push(q),
            None => flush(p, &mut run, stroke),
        }
    }
    flush(p, &mut run, stroke);
}

fn paint_disc(p: &Painter, c: Pos2, r: f32, color: Color32, style: MarkerStyle) {
    if style.selected || style.hovered {
        let alpha = if style.selected { 200 } else { 115 };
        p.circle_stroke(c, r + SELECTION_GAP, Stroke::new(1.2, tint(color, alpha)));
    }
    p.circle(
        c,
        r,
        if style.selected { color } else { MARKER_FILL },
        Stroke::new(RING_STROKE, color),
    );
}

/// Colours of a muted source's marker or number box: a slate body that lights up a little with
/// hover and selection but never turns amber, which stands for a source that sounds.
#[derive(Clone, Copy, Debug)]
pub struct MutedLook {
    pub fill: Color32,
    pub edge: Color32,
    pub ink: Color32,
}

pub fn muted_look(style: MarkerStyle) -> MutedLook {
    if style.selected {
        MutedLook {
            fill: Color32::from_rgb(0x39, 0x46, 0x55),
            edge: TEXT_MUTED,
            ink: Color32::from_rgb(0xf0, 0xf4, 0xf8),
        }
    } else if style.hovered {
        MutedLook {
            fill: Color32::from_rgb(0x22, 0x2d, 0x3a),
            edge: SOURCE_MUTED,
            ink: Color32::from_rgb(0xdb, 0xe3, 0xec),
        }
    } else {
        MutedLook {
            fill: MARKER_FILL,
            edge: SOURCE_MUTED,
            ink: Color32::from_rgb(0xc1, 0xcb, 0xd6),
        }
    }
}

/// The `M` of a muted source, drawn as strokes: at this size a font glyph turns to mush. It
/// keeps mute from resting on colour alone.
pub fn paint_mute_glyph(p: &Painter, c: Pos2, color: Color32) {
    let h = MUTE_GLYPH * 0.5;
    let points = [(-h, h), (-h, -h), (0., h * 0.4), (h, -h), (h, h)];
    p.add(egui::Shape::line(
        points.map(|(x, y)| c + vec2(x, y)).to_vec(),
        Stroke::new(MUTE_GLYPH_STROKE, color),
    ));
}

fn paint_muted_source(p: &Painter, c: Pos2, r: f32, number: usize, style: MarkerStyle) {
    let look = muted_look(style);
    if style.selected || style.hovered {
        let (width, alpha) = if style.selected {
            (1.6, 230)
        } else {
            (1.2, 140)
        };
        p.circle_stroke(
            c,
            r + SELECTION_GAP,
            Stroke::new(width, tint(SOURCE, alpha)),
        );
    }
    let mut p = p.clone();
    p.multiply_opacity(MUTED_OPACITY);
    p.circle(c, r, look.fill, Stroke::new(RING_STROKE, look.edge));
    let top = c - vec2(0., r - 1.);
    p.rect_filled(Rect::from_center_size(top, MUTE_NOTCH), 2., look.fill);
    paint_mute_glyph(&p, top, look.ink);
    p.text(
        c + vec2(0., 1.),
        Align2::CENTER_CENTER,
        format!("{number:02}"),
        FontId::monospace(r * NUMBER_FONT_RATIO),
        look.ink,
    );
}

/// Source marker: numbered disc, filled when selected, ringed when selected or hovered. A muted
/// one is slate with an `M` set into its rim. `paint_underlay` goes first.
pub fn paint_source_marker(p: &Painter, c: Pos2, r: f32, number: usize, style: MarkerStyle) {
    if style.muted {
        return paint_muted_source(p, c, r, number, style);
    }
    paint_disc(p, c, r, SOURCE, style);
    let fg = if style.selected { CANVAS_EDGE } else { SOURCE };
    p.text(
        c,
        Align2::CENTER_CENTER,
        format!("{number:02}"),
        FontId::monospace(r * NUMBER_FONT_RATIO),
        fg,
    );
}

/// Listener marker: headphone glyph on a disc, with its `L1 · ST` / `L2 · BI` badge in `badge`;
/// a compact badge shows `L2` alone.
pub fn paint_listener_marker(
    p: &Painter,
    c: Pos2,
    r: f32,
    badge: geom::BadgeSlot,
    index: usize,
    binaural: bool,
    style: MarkerStyle,
) {
    paint_disc(p, c, r, LISTENER, style);
    let fg = if style.selected {
        CANVAS_EDGE
    } else {
        LISTENER
    };
    let band: Vec<Pos2> = (0..=20)
        .map(|i| c + Vec2::angled(TAU * (0.5 + i as f32 / 40.)) * r * HEADBAND_RATIO)
        .collect();
    p.add(egui::Shape::line(band, Stroke::new(1.8, fg)));
    for sign in [-1., 1.] {
        p.rect_filled(
            Rect::from_center_size(
                c + vec2(sign * CUP_OFFSET.x, CUP_OFFSET.y) * r,
                CUP_SIZE * r,
            ),
            2.,
            fg,
        );
    }
    let compact = badge.compact;
    let badge = Rect::from_min_max(pos(badge.rect.0), pos(badge.rect.1));
    p.rect(
        badge,
        BADGE_CORNER,
        MARKER_FILL,
        Stroke::new(1., tint(LISTENER, 90)),
        StrokeKind::Inside,
    );
    let text = if compact {
        format!("L{}", index + 1)
    } else {
        let mode = if binaural { "BI" } else { "ST" };
        format!("L{} · {mode}", index + 1)
    };
    p.text(
        badge.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::monospace(BADGE_FONT),
        LISTENER,
    );
}

fn pos(p: geom::Pt) -> Pos2 {
    Pos2::new(p.0, p.1)
}

/// Where a line from a marker's centre `c` towards `to` leaves its disc of radius `r`; `None`
/// when `to` lies inside. Lines start there because a muted marker is translucent.
pub fn leave_marker(c: Pos2, r: f32, to: Pos2) -> Option<Pos2> {
    (c.distance(to) > r).then(|| c + (to - c).normalized() * r)
}

/// Thin lines from the marker to every handle. A pushed handle also gets a dot at the point it
/// stands for, unless the marker covers that point.
pub fn paint_source_guides(p: &Painter, h: &SourceHandles) {
    let stroke = Stroke::new(1., tint(SOURCE, GUIDE_ALPHA));
    let c = pos(h.centre);
    let r = geom::MARKER_RADIUS;
    let line_to = |end: Pos2| {
        if let Some(start) = leave_marker(c, r, end) {
            p.line_segment([start, end], stroke);
        }
    };
    for spot in &h.resize {
        line_to(pos(spot.pos));
        if spot.pushed {
            let anchor = pos(spot.anchor);
            let end = pos(spot.pos);
            let rim = leave_marker(c, r, end).unwrap_or(end);
            let covered = leave_marker(c, r, anchor).is_none();
            p.line_segment(
                [end, if covered { rim } else { anchor }],
                Stroke::new(1., tint(SOURCE, LEADER_ALPHA)),
            );
            if !covered {
                p.circle_filled(anchor, ANCHOR_DOT, SOURCE);
            }
        }
    }
    line_to(pos(h.rotate));
}

fn paint_handle_square(p: &Painter, c: Pos2, hot: bool) {
    let rect = Rect::from_center_size(c, Vec2::splat(geom::HANDLE_HALF * 2.));
    let fill = if hot { SOURCE } else { MARKER_FILL };
    p.rect(
        rect,
        1.5,
        fill,
        Stroke::new(1.4, SOURCE),
        StrokeKind::Inside,
    );
}

fn paint_handle_circle(p: &Painter, c: Pos2, hot: bool) {
    let fill = if hot { SOURCE } else { MARKER_FILL };
    p.circle(c, geom::HANDLE_HALF + 0.5, fill, Stroke::new(1.4, SOURCE));
}

/// Handles and L / R letters of the selected source, painted above every marker. `hot` is the
/// hit under the pointer.
pub fn paint_source_handles(p: &Painter, h: &SourceHandles, hot: Option<Hit>) {
    for (spot, handle) in h.resize.iter().zip(Handle::ALL) {
        let is_hot = matches!(hot, Some(Hit::SourceHandle(_, hh)) if hh == handle);
        paint_handle_square(p, pos(spot.pos), is_hot);
    }
    paint_handle_circle(p, pos(h.rotate), matches!(hot, Some(Hit::SourceRotate(_))));
    let c = pos(h.centre);
    for (spot, label) in [(&h.resize[0], "L"), (&h.resize[1], "R")] {
        let out = (pos(spot.pos) - c).normalized();
        p.text(
            pos(spot.pos) + out * (geom::HANDLE_HALF + LETTER_GAP),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(LETTER_FONT),
            SOURCE,
        );
    }
}

/// Rotate handle of the selected Listener with its line from the selection ring.
pub fn paint_listener_rotate(p: &Painter, c: Pos2, handle: Pos2, hot: bool) {
    let rim = c + (handle - c).normalized() * (geom::MARKER_RADIUS + SELECTION_GAP);
    p.line_segment([rim, handle], Stroke::new(1., tint(LISTENER, GUIDE_ALPHA)));
    let fill = if hot { LISTENER } else { MARKER_FILL };
    p.circle(
        handle,
        geom::HANDLE_HALF + 0.5,
        fill,
        Stroke::new(1.4, LISTENER),
    );
}

/// Heading used to pick the label axis so that distance labels stay legible: the horizontal
/// direction away from the camera's side of the stage.
pub fn label_angle_for_eye(eye: [f32; 3]) -> f32 {
    eye[0].atan2(-eye[1]) + PI
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;

    #[test]
    fn markers_closer_than_the_crowd_distance_make_the_scene_crowded() {
        let at = |x: f32| Pos2::new(x, 0.);
        assert!(!is_crowded(&[]));
        assert!(!is_crowded(&[at(0.), at(CROWD_PX + 1.)]));
        assert!(is_crowded(&[at(0.), at(100.), at(CROWD_PX - 1.)]));
    }

    #[test]
    fn lines_leave_a_marker_at_its_rim() {
        let c = Pos2::new(10., 10.);
        let end = Pos2::new(10., 40.);
        assert_eq!(leave_marker(c, 17., end), Some(Pos2::new(10., 27.)));
        assert_eq!(leave_marker(c, 17., Pos2::new(20., 10.)), None);
        assert_eq!(leave_marker(c, 17., c), None);
    }

    #[test]
    fn crowding_only_dims_what_is_not_selected() {
        assert_eq!(dim_for(false, false), 1.);
        assert_eq!(dim_for(true, true), 1.);
        assert!(dim_for(true, false) < 1.);
    }

    #[test]
    fn rings_and_labels_thin_out_as_the_scale_shrinks() {
        assert_eq!(thinned_step(2., 30., MIN_RING_PX), 2.);
        assert_eq!(thinned_step(2., 4., MIN_RING_PX), 4.);
        assert_eq!(thinned_step(2., 1., MIN_RING_PX), FLOOR_RADIUS);
        assert_eq!(thinned_step(4., 12., MIN_LABEL_PX), 4.);
        assert_eq!(thinned_step(4., 8., MIN_LABEL_PX), 8.);
    }

    #[test]
    fn ticks_are_dropped_before_they_touch() {
        assert_eq!(tick_count(200.), 72);
        assert_eq!(tick_count(100.), 72);
        assert_eq!(tick_count(80.), 36);
        assert_eq!(tick_count(50.), 36);
        assert_eq!(tick_count(30.), 12);
    }

    #[test]
    fn top_and_field_share_the_world_map() {
        let tf = Transform::fit((0., 0., 340., 340.));
        let p = tf.map([1., 2., 5.]).unwrap();
        assert_eq!(p, Pos2::new(180., 150.));
        assert_eq!(tf.metres_per_px([0.; 3]), Some(0.1));
        let proj = Projection::new(Camera::default(), (0., 0., 900., 500.));
        let c = proj.map([0.; 3]).unwrap();
        assert!((c.x - 450.).abs() < 1e-3 && c.y.is_finite());
        assert!(proj.metres_per_px([0.; 3]).unwrap() > 0.);
        assert_eq!(proj.map([0., -1000., 0.]), None);
    }

    #[test]
    fn a_source_heading_is_opposite_to_its_back_axis() {
        assert_eq!(source_heading(0.), 180.);
        assert_eq!(source_heading(-10.), 170.);
    }
}
