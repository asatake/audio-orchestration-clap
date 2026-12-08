//! Stage geometry without any GUI dependency: world/screen transform, hit testing and the
//! arithmetic behind drags and resizes. World units are metres with y growing towards the
//! listeners' facing direction (up on screen); screen units are pixels with y growing downwards.

pub type Pt = (f32, f32);
pub type Range = (f32, f32);

/// Extent shown on the canvas along both axes (m). It matches the parameter ranges plus a margin
/// so that an object placed at the limit is still fully visible.
pub const VIEW: Range = (-17.0, 17.0);

/// Pixel radius of a resize handle's hit area.
pub const HANDLE_RADIUS: f32 = 6.0;
/// Pixels between a source's mouth centre and its rotate handle, in front of the mouth. It is the
/// usual handle gap plus a little more so that the handle clears the lip line.
pub const SOURCE_ROTATE_DISTANCE: f32 = 20.0;
/// Pixels between a Listener's facing mark and its rotate handle.
pub const ROTATE_HANDLE_GAP: f32 = 16.0;
/// Shadow displacement in world metres per metre of height.
pub const SHADOW_PER_METRE: f32 = 0.3;
/// Pixel radius of the Listener ring (fixed size, not scaled with the view).
pub const LISTENER_RING_RADIUS: f32 = 13.0;
/// The Listener body counts as hit this many pixels beyond the ring.
const LISTENER_HIT_PAD: f32 = 3.0;
const LISTENER_MARK_HALF_BASE: f32 = 6.0;
/// Distances from the ring's edge to the base and to the tip of the facing mark.
const LISTENER_MARK_BASE: f32 = 3.0;
const LISTENER_MARK_TIP: f32 = 12.0;
/// Gap between the lowest point of ring and facing mark and the top of the Listener name.
const LISTENER_NAME_GAP: f32 = 5.0;
/// Height of the 11 px Listener name; the badge sits below it.
pub const LISTENER_NAME_HEIGHT: f32 = 13.0;
/// Font size of the Listener name; `LISTENER_NAME_HEIGHT` is the line height reserved for it.
pub const LISTENER_NAME_FONT: f32 = 11.0;
pub const LISTENER_BADGE_SIZE: Pt = (34.0, 20.0);
const LISTENER_BADGE_GAP: f32 = 4.0;
/// Share of the horn depth taken by the flaring cone; the rest is the straight throat.
const HORN_CONE_SHARE: f32 = 0.75;
/// Throat half-width relative to the smaller of the mouth width and twice the depth.
const HORN_THROAT_RATIO: f32 = 0.2;
/// Minimum spacing (m) between a newly placed source and existing ones.
const PLACE_SPACING: f32 = 1.5;

pub fn clamp(v: f32, r: Range) -> f32 {
    v.clamp(r.0, r.1)
}

/// Uniform world-to-screen mapping: 1 m covers the same number of pixels along both axes.
#[derive(Clone, Copy, Debug)]
pub struct Transform {
    origin: Pt,
    scale: f32,
}

impl Transform {
    /// Fits the fixed `VIEW` square into the pixel rectangle `(left, top, width, height)`,
    /// centred. The scale depends only on the rectangle, never on the scene.
    pub fn fit(rect: (f32, f32, f32, f32)) -> Self {
        let (left, top, width, height) = rect;
        let span = VIEW.1 - VIEW.0;
        let scale = (width / span).min(height / span).max(f32::EPSILON);
        Self {
            origin: (left + width * 0.5, top + height * 0.5),
            scale,
        }
    }

    pub fn to_screen(self, p: Pt) -> Pt {
        (
            self.origin.0 + p.0 * self.scale,
            self.origin.1 - p.1 * self.scale,
        )
    }

    pub fn to_world(self, p: Pt) -> Pt {
        (
            (p.0 - self.origin.0) / self.scale,
            (self.origin.1 - p.1) / self.scale,
        )
    }

    pub fn length(&self, metres: f32) -> f32 {
        metres * self.scale
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// Left end of the mouth (input L).
    Left,
    /// Right end of the mouth (input R).
    Right,
    /// Throat end of the horn.
    Back,
}

impl Handle {
    pub const ALL: [Handle; 3] = [Handle::Left, Handle::Right, Handle::Back];

    /// True when the handle changes the width, false when it changes the depth.
    pub fn is_horizontal(self) -> bool {
        matches!(self, Handle::Left | Handle::Right)
    }
}

/// A source horn in world coordinates. `yaw_deg` turns it clockwise as seen from above; at 0 the
/// mouth faces -y and the throat lies towards +y. `w` is the mouth width and `d` the depth from
/// the mouth line (through the centre) to the throat end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub d: f32,
    pub yaw_deg: f32,
}

/// An enabled Listener in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListenerGeom {
    pub x: f32,
    pub y: f32,
    pub yaw_deg: f32,
}

/// A selectable object; also the selection type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Source(usize),
    Listener(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    SourceHandle(usize, Handle),
    SourceRotate(usize),
    ListenerRotate(usize),
    ListenerBadge(usize),
    Source(usize),
    Listener(usize),
}

impl Hit {
    pub fn target(self) -> Target {
        match self {
            Hit::SourceHandle(i, _) | Hit::SourceRotate(i) | Hit::Source(i) => Target::Source(i),
            Hit::ListenerRotate(i) | Hit::ListenerBadge(i) | Hit::Listener(i) => {
                Target::Listener(i)
            }
        }
    }
}

/// Wraps an angle in degrees into (-180, 180].
pub fn wrap_deg(deg: f32) -> f32 {
    let mut a = deg % 360.0;
    if a > 180.0 {
        a -= 360.0;
    } else if a <= -180.0 {
        a += 360.0;
    }
    a
}

/// Screen-space unit vectors of the width axis and the depth axis (world y is flipped).
pub fn screen_axes(yaw_deg: f32) -> (Pt, Pt) {
    let (s, c) = yaw_deg.to_radians().sin_cos();
    ((c, s), (s, -c))
}

/// Screen-space unit vector of a Listener's forward direction.
fn listener_forward(yaw_deg: f32) -> Pt {
    screen_axes(yaw_deg).1
}

fn offset(p: Pt, dir: Pt, dist: f32) -> Pt {
    (p.0 + dir.0 * dist, p.1 + dir.1 * dist)
}

/// Point of a source at local coordinates `(a, b)`: `a` along the width axis towards R, `b` along
/// the back axis towards the throat. World metres in, world metres out.
fn local_to_world(shape: &Shape, a: f32, b: f32) -> Pt {
    let (s, c) = shape.yaw_deg.to_radians().sin_cos();
    (shape.x + c * a + s * b, shape.y - s * a + c * b)
}

/// The horn of a source in world coordinates. The convex `hull` encloses everything and serves
/// hit testing, shadows and clipping; the other parts are what gets painted.
#[derive(Clone, Debug, PartialEq)]
pub struct Horn {
    /// Flared cone as four convex trapezoids, from the mouth towards the throat. Each is
    /// `[left near mouth, right near mouth, right near throat, left near throat]`.
    pub bands: [[Pt; 4]; 4],
    /// Straight throat rectangle behind the cone.
    pub throat: [Pt; 4],
    /// `[L, R, throat right, throat left]`.
    pub hull: [Pt; 4],
    /// Closed outline: L, left flare, throat back edge, right flare, R.
    pub outline: Vec<Pt>,
}

pub fn horn(shape: &Shape) -> Horn {
    let half = shape.w * 0.5;
    let t = HORN_THROAT_RATIO * shape.w.min(2.0 * shape.d);
    let cone = HORN_CONE_SHARE * shape.d;
    // Half-width after the fraction `s` of the cone; the squared falloff opens it up like a bell.
    let flare = |s: f32| (t + (half - t) * (1.0 - s) * (1.0 - s), cone * s);
    let at = |a: f32, b: f32| local_to_world(shape, a, b);
    let steps = [0.0, 0.25, 0.5, 0.75, 1.0].map(flare);
    let bands = std::array::from_fn(|i| {
        let ((h0, b0), (h1, b1)) = (steps[i], steps[i + 1]);
        [at(-h0, b0), at(h0, b0), at(h1, b1), at(-h1, b1)]
    });
    let mut outline: Vec<Pt> = steps.iter().map(|&(h, b)| at(-h, b)).collect();
    outline.push(at(-t, shape.d));
    outline.push(at(t, shape.d));
    outline.extend(steps.iter().rev().map(|&(h, b)| at(h, b)));
    Horn {
        bands,
        throat: [at(-t, cone), at(t, cone), at(t, shape.d), at(-t, shape.d)],
        hull: [
            at(-half, 0.0),
            at(half, 0.0),
            at(t, shape.d),
            at(-t, shape.d),
        ],
        outline,
    }
}

/// World position of the mouth end `L` (`sign` = -1) or `R` (`sign` = 1).
pub fn mouth_end(shape: &Shape, sign: f32) -> Pt {
    local_to_world(shape, sign * shape.w * 0.5, 0.0)
}

/// World position of the throat end on the back axis.
pub fn throat_end(shape: &Shape) -> Pt {
    local_to_world(shape, 0.0, shape.d)
}

pub fn handle_pos(tf: &Transform, shape: &Shape, handle: Handle) -> Pt {
    let world = match handle {
        Handle::Left => mouth_end(shape, -1.0),
        Handle::Right => mouth_end(shape, 1.0),
        Handle::Back => throat_end(shape),
    };
    tf.to_screen(world)
}

/// Screen position of a source's rotate handle: in front of the mouth, on the horn's axis.
pub fn rotate_handle_pos(tf: &Transform, shape: &Shape) -> Pt {
    let c = tf.to_screen((shape.x, shape.y));
    offset(c, screen_axes(shape.yaw_deg).1, -SOURCE_ROTATE_DISTANCE)
}

/// Screen position of a Listener's rotate handle, beyond the tip of its facing mark.
pub fn listener_rotate_handle_pos(centre: Pt, yaw_deg: f32) -> Pt {
    offset(
        centre,
        listener_forward(yaw_deg),
        LISTENER_RING_RADIUS + LISTENER_MARK_TIP + ROTATE_HANDLE_GAP,
    )
}

/// Screen triangle marking a Listener's facing, just outside the ring and pointing outwards.
pub fn listener_mark_points(centre: Pt, yaw_deg: f32) -> [Pt; 3] {
    let f = listener_forward(yaw_deg);
    let side = (-f.1, f.0);
    let base = offset(centre, f, LISTENER_RING_RADIUS + LISTENER_MARK_BASE);
    [
        offset(base, side, -LISTENER_MARK_HALF_BASE),
        offset(base, side, LISTENER_MARK_HALF_BASE),
        offset(centre, f, LISTENER_RING_RADIUS + LISTENER_MARK_TIP),
    ]
}

/// Where a Listener's name and mode badge sit, in screen pixels. Never rotated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListenerLabels {
    /// Top centre of the name.
    pub name_top: Pt,
    /// Mode badge `(min, max)`.
    pub badge: (Pt, Pt),
}

/// Name and badge stacked under `lowest_y`, the lowest screen y of ring and facing mark. Top and
/// 3D view share it so that painting and hit testing agree.
pub fn listener_labels(centre_x: f32, lowest_y: f32, name_height: f32) -> ListenerLabels {
    let name_top = lowest_y + LISTENER_NAME_GAP;
    let top = name_top + name_height + LISTENER_BADGE_GAP;
    ListenerLabels {
        name_top: (centre_x, name_top),
        badge: (
            (centre_x - LISTENER_BADGE_SIZE.0 * 0.5, top),
            (
                centre_x + LISTENER_BADGE_SIZE.0 * 0.5,
                top + LISTENER_BADGE_SIZE.1,
            ),
        ),
    }
}

/// Top-view labels of a Listener at screen position `centre`; a facing mark that reaches below
/// the ring pushes them down.
pub fn listener_layout(centre: Pt, yaw_deg: f32) -> ListenerLabels {
    let mark_bottom = listener_mark_points(centre, yaw_deg)
        .iter()
        .map(|p| p.1)
        .fold(f32::MIN, f32::max);
    let lowest = (centre.1 + LISTENER_RING_RADIUS).max(mark_bottom);
    listener_labels(centre.0, lowest, LISTENER_NAME_HEIGHT)
}

pub fn listener_badge_rect(centre: Pt, yaw_deg: f32) -> (Pt, Pt) {
    listener_layout(centre, yaw_deg).badge
}

fn in_rect(p: Pt, rect: (Pt, Pt)) -> bool {
    p.0 >= rect.0 .0 && p.0 <= rect.1 .0 && p.1 >= rect.0 .1 && p.1 <= rect.1 .1
}

fn near(p: Pt, q: Pt) -> bool {
    (p.0 - q.0).hypot(p.1 - q.1) <= HANDLE_RADIUS
}

fn distance_to_segment(p: Pt, a: Pt, b: Pt) -> f32 {
    let ab = (b.0 - a.0, b.1 - a.1);
    let len2 = ab.0 * ab.0 + ab.1 * ab.1;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * ab.0 + (p.1 - a.1) * ab.1) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.0 - (a.0 + ab.0 * t)).hypot(p.1 - (a.1 + ab.1 * t))
}

/// Whether `p` is inside the convex polygon or within `pad` pixels of its outline.
fn polygon_contains(polygon: &[Pt], p: Pt, pad: f32) -> bool {
    let (mut pos, mut neg) = (false, false);
    for (i, &a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        let cross = (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        pos |= cross > 0.0;
        neg |= cross < 0.0;
    }
    if !(pos && neg) {
        return true;
    }
    pad > 0.0
        && polygon
            .iter()
            .enumerate()
            .any(|(i, &a)| distance_to_segment(p, a, polygon[(i + 1) % polygon.len()]) <= pad)
}

/// The convex hull stands in for the horn, which lies inside it.
fn body_contains(tf: &Transform, shape: &Shape, p: Pt, pad: f32) -> bool {
    let hull = horn(shape).hull.map(|q| tf.to_screen(q));
    polygon_contains(&hull, p, pad)
}

fn handle_at(tf: &Transform, shape: &Shape, p: Pt) -> Option<Handle> {
    Handle::ALL
        .into_iter()
        .find(|&h| near(p, handle_pos(tf, shape, h)))
}

fn source_hovered(tf: &Transform, s: &Shape, p: Pt) -> bool {
    body_contains(tf, s, p, HANDLE_RADIUS)
        || handle_at(tf, s, p).is_some()
        || near(p, rotate_handle_pos(tf, s))
}

fn listener_body_contains(tf: &Transform, m: &ListenerGeom, p: Pt) -> bool {
    let c = tf.to_screen((m.x, m.y));
    (p.0 - c.0).hypot(p.1 - c.1) <= LISTENER_RING_RADIUS + LISTENER_HIT_PAD
}

fn listener_badge_hit(tf: &Transform, m: &ListenerGeom, p: Pt) -> bool {
    in_rect(p, listener_badge_rect(tf.to_screen((m.x, m.y)), m.yaw_deg))
}

fn listener_hovered(tf: &Transform, m: &ListenerGeom, p: Pt) -> bool {
    listener_body_contains(tf, m, p)
        || near(
            p,
            listener_rotate_handle_pos(tf.to_screen((m.x, m.y)), m.yaw_deg),
        )
        || listener_badge_hit(tf, m, p)
}

/// Topmost object whose hover region contains the pixel point. Paint order is every source by
/// index, then every Listener by index, so Listeners cover sources and higher indices cover lower ones.
pub fn hovered(
    tf: &Transform,
    shapes: &[Option<Shape>],
    listeners: &[Option<ListenerGeom>],
    p: Pt,
) -> Option<Target> {
    let listener = listeners
        .iter()
        .enumerate()
        .rev()
        .find(|(_, m)| m.is_some_and(|m| listener_hovered(tf, &m, p)))
        .map(|(i, _)| Target::Listener(i));
    listener.or_else(|| {
        shapes
            .iter()
            .enumerate()
            .rev()
            .find(|(_, s)| s.is_some_and(|s| source_hovered(tf, &s, p)))
            .map(|(i, _)| Target::Source(i))
    })
}

fn live_handle_hit(
    tf: &Transform,
    shapes: &[Option<Shape>],
    listeners: &[Option<ListenerGeom>],
    target: Target,
    p: Pt,
) -> Option<Hit> {
    match target {
        Target::Source(i) => {
            let s = shapes.get(i).copied().flatten()?;
            handle_at(tf, &s, p)
                .map(|h| Hit::SourceHandle(i, h))
                .or_else(|| near(p, rotate_handle_pos(tf, &s)).then_some(Hit::SourceRotate(i)))
        }
        Target::Listener(i) => {
            let m = listeners.get(i).copied().flatten()?;
            near(
                p,
                listener_rotate_handle_pos(tf.to_screen((m.x, m.y)), m.yaw_deg),
            )
            .then_some(Hit::ListenerRotate(i))
        }
    }
}

/// Resolves a pixel point to what a press there would grab. Handles are live only for the
/// selected and the hovered object (the ones that draw them) and win over every body; badges
/// are always live; bodies follow in reverse paint order.
pub fn hit_test(
    tf: &Transform,
    shapes: &[Option<Shape>],
    listeners: &[Option<ListenerGeom>],
    selected: Option<Target>,
    p: Pt,
) -> Option<Hit> {
    let hover = hovered(tf, shapes, listeners, p);
    for t in selected.into_iter().chain(hover) {
        if let Some(hit) = live_handle_hit(tf, shapes, listeners, t, p) {
            return Some(hit);
        }
    }
    if let Some(i) = listeners
        .iter()
        .enumerate()
        .rev()
        .find(|(_, m)| m.is_some_and(|m| listener_badge_hit(tf, &m, p)))
        .map(|(i, _)| i)
    {
        return Some(Hit::ListenerBadge(i));
    }
    listeners
        .iter()
        .enumerate()
        .rev()
        .find(|(_, m)| m.is_some_and(|m| listener_body_contains(tf, &m, p)))
        .map(|(i, _)| Hit::Listener(i))
        .or_else(|| {
            shapes
                .iter()
                .enumerate()
                .rev()
                .find(|(_, s)| s.is_some_and(|s| body_contains(tf, &s, p, 0.0)))
                .map(|(i, _)| Hit::Source(i))
        })
}

/// Yaw (degrees, clockwise from +y) that makes the front axis at `centre` point at `pointer`
/// (both world). Snapped to multiples of `step_deg` when given.
pub fn yaw_from_pointer(centre: Pt, pointer: Pt, step_deg: Option<f32>) -> f32 {
    let deg = (pointer.0 - centre.0)
        .atan2(pointer.1 - centre.1)
        .to_degrees();
    let deg = step_deg.map_or(deg, |s| (deg / s).round() * s);
    wrap_deg(deg)
}

/// Yaw that makes a source's mouth, which faces away from its back axis, point at `pointer`.
/// The snap applies to the final yaw so that snapped values stay multiples of the step.
pub fn mouth_yaw_from_pointer(centre: Pt, pointer: Pt, step_deg: Option<f32>) -> f32 {
    let deg = (pointer.0 - centre.0)
        .atan2(pointer.1 - centre.1)
        .to_degrees()
        + 180.0;
    let deg = step_deg.map_or(deg, |s| (deg / s).round() * s);
    wrap_deg(deg)
}

/// New height (m) for a vertical drag: moving up raises, `metres_per_px` converts the travel.
/// The snap applies to the resulting absolute height, like positions, not to the drag distance.
pub fn height_drag(
    z0: f32,
    press_screen_y: f32,
    pointer_screen_y: f32,
    metres_per_px: f32,
    range: Range,
    grid: Option<f32>,
) -> f32 {
    let z = z0 + (press_screen_y - pointer_screen_y) * metres_per_px;
    clamp(snap_opt(z, grid), range)
}

/// Screen offset of an object's ground shadow: positive heights push it down the screen.
pub fn shadow_offset(tf: &Transform, z: f32) -> Pt {
    (0.0, tf.length(z * SHADOW_PER_METRE))
}

/// Selectable grid spacings (m). The persisted setting is an index into this table.
pub const GRID_SPACINGS: [f32; 4] = [0.25, 0.5, 1.0, 2.0];
pub const DEFAULT_GRID_INDEX: usize = 1;
/// Grid lines closer than this many pixels are merged into coarser ones.
const MIN_GRID_PIXELS: f32 = 4.0;

/// Spacing for a persisted index; out-of-range values fall back to the default.
pub fn grid_spacing(index: usize) -> f32 {
    GRID_SPACINGS
        .get(index)
        .copied()
        .unwrap_or(GRID_SPACINGS[DEFAULT_GRID_INDEX])
}

/// Snapping is active when enabled, unless Alt is held to bypass it for the current drag.
pub fn snap_effective(snap_on: bool, alt: bool) -> bool {
    snap_on && !alt
}

/// Nearest multiple of `spacing`; grid lines sit on the world axes through the origin.
pub fn snap(v: f32, spacing: f32) -> f32 {
    (v / spacing).round() * spacing
}

fn snap_opt(v: f32, grid: Option<f32>) -> f32 {
    grid.map_or(v, |g| snap(v, g))
}

/// Smallest `spacing * 2^k` that is at least `MIN_GRID_PIXELS` wide on screen.
pub fn visible_spacing(spacing: f32, pixels_per_metre: f32) -> f32 {
    let mut s = spacing;
    while s * pixels_per_metre < MIN_GRID_PIXELS && s.is_finite() && s < 1e6 {
        s *= 2.0;
    }
    s
}

/// Multiples of `spacing` within `[min, max]`.
pub fn grid_lines(min: f32, max: f32, spacing: f32) -> Vec<f32> {
    let first = (min / spacing).ceil() as i32;
    let last = (max / spacing).floor() as i32;
    (first..=last).map(|i| i as f32 * spacing).collect()
}

/// New size (m) for a handle drag. The width is symmetric about the centre, so twice the
/// pointer's distance from it along the width axis; with a grid the half-width is a non-zero
/// multiple of it. The depth is the pointer's distance along the back axis, not doubled, because
/// the mouth line passes through the centre; with a grid it is a non-zero multiple of it, and a
/// pointer in front of the mouth gives the minimum.
pub fn resize(
    handle: Handle,
    center: Pt,
    pointer: Pt,
    yaw_deg: f32,
    range: Range,
    grid: Option<f32>,
) -> f32 {
    let (s, c) = yaw_deg.to_radians().sin_cos();
    let axis = if handle.is_horizontal() {
        (c, -s)
    } else {
        (s, c)
    };
    let along = (pointer.0 - center.0) * axis.0 + (pointer.1 - center.1) * axis.1;
    if handle.is_horizontal() {
        let half = along.abs();
        let half = grid.map_or(half, |g| snap(half, g).max(g));
        clamp(2.0 * half, range)
    } else {
        let depth = grid.map_or(along, |g| snap(along, g).max(g));
        clamp(depth, range)
    }
}

/// New position for a body drag: the grab offset is applied first, then the world position is
/// snapped, then clamped into the ranges.
pub fn drag_to(
    pointer: Pt,
    grab_offset: Pt,
    x_range: Range,
    y_range: Range,
    grid: Option<f32>,
) -> Pt {
    (
        clamp(snap_opt(pointer.0 - grab_offset.0, grid), x_range),
        clamp(snap_opt(pointer.1 - grab_offset.1, grid), y_range),
    )
}

/// Spot near (0, 4) that is not within `PLACE_SPACING` of an occupied position, found by
/// scanning rings outwards from there. With a grid every candidate is snapped to it.
pub fn free_spot(occupied: &[Pt], x_range: Range, y_range: Range, grid: Option<f32>) -> Pt {
    const CENTER: Pt = (0.0, 4.0);
    let free = |p: Pt| {
        occupied
            .iter()
            .all(|o| (o.0 - p.0).hypot(o.1 - p.1) >= PLACE_SPACING)
    };
    let center = (
        clamp(snap_opt(CENTER.0, grid), x_range),
        clamp(snap_opt(CENTER.1, grid), y_range),
    );
    if free(center) {
        return center;
    }
    for ring in 1..=8 {
        let radius = PLACE_SPACING * ring as f32;
        let steps = 8 * ring;
        for k in 0..steps {
            let a = std::f32::consts::TAU * k as f32 / steps as f32;
            let p = (
                clamp(snap_opt(CENTER.0 + radius * a.cos(), grid), x_range),
                clamp(snap_opt(CENTER.1 + radius * a.sin(), grid), y_range),
            );
            if free(p) {
                return p;
            }
        }
    }
    center
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: (f32, f32, f32, f32) = (10.0, 50.0, 880.0, 500.0);
    const X: Range = (-16.0, 16.0);
    const Y: Range = (-16.0, 16.0);

    fn tf() -> Transform {
        Transform::fit(RECT)
    }

    fn shape(x: f32, y: f32, w: f32, d: f32) -> Shape {
        rotated(x, y, w, d, 0.0)
    }

    #[test]
    fn world_screen_round_trip_is_identity() {
        let t = tf();
        for p in [(0.0, 0.0), (-16.0, 16.0), (7.3, -5.5)] {
            let q = t.to_world(t.to_screen(p));
            assert!((q.0 - p.0).abs() < 1e-3 && (q.1 - p.1).abs() < 1e-3);
        }
    }

    #[test]
    fn one_metre_spans_equal_pixels_on_both_axes() {
        let t = tf();
        let o = t.to_screen((0.0, 0.0));
        let dx = t.to_screen((1.0, 0.0)).0 - o.0;
        let dy = o.1 - t.to_screen((0.0, 1.0)).1;
        assert!((dx - dy).abs() < 1e-4);
        assert!((dx - t.length(1.0)).abs() < 1e-4);
    }

    #[test]
    fn view_is_centred_and_inside_the_rect() {
        let t = tf();
        let (left, top) = t.to_screen((VIEW.0, VIEW.1));
        let (right, bottom) = t.to_screen((VIEW.1, VIEW.0));
        assert!(left >= RECT.0 - 1e-3 && right <= RECT.0 + RECT.2 + 1e-3);
        assert!(top >= RECT.1 - 1e-3 && bottom <= RECT.1 + RECT.3 + 1e-3);
        let o = t.to_screen((0.0, 0.0));
        assert!((o.0 - (RECT.0 + RECT.2 * 0.5)).abs() < 1e-3);
        assert!((o.1 - (RECT.1 + RECT.3 * 0.5)).abs() < 1e-3);
    }

    #[test]
    fn scale_depends_only_on_the_rect() {
        let t = tf();
        let expected = (RECT.2 / (VIEW.1 - VIEW.0)).min(RECT.3 / (VIEW.1 - VIEW.0));
        assert!((t.length(1.0) - expected).abs() < 1e-4);
    }

    fn rotated(x: f32, y: f32, w: f32, d: f32, yaw_deg: f32) -> Shape {
        Shape {
            x,
            y,
            w,
            d,
            yaw_deg,
        }
    }

    fn listener(x: f32, y: f32, yaw_deg: f32) -> Option<ListenerGeom> {
        Some(ListenerGeom { x, y, yaw_deg })
    }

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    fn approx_pt(a: Pt, b: Pt) -> bool {
        approx(a.0, b.0) && approx(a.1, b.1)
    }

    #[test]
    fn handle_wins_over_body_of_a_higher_source() {
        let t = tf();
        let low = shape(0.0, 8.0, 6.0, 4.0);
        let high = shape(0.0, 8.0, 12.0, 12.0);
        let shapes = [Some(low), Some(high)];
        let p = handle_pos(&t, &low, Handle::Right);
        assert_eq!(
            hit_test(&t, &shapes, &[], Some(Target::Source(0)), p),
            Some(Hit::SourceHandle(0, Handle::Right))
        );
    }

    #[test]
    fn unselected_unhovered_handles_do_not_capture_clicks() {
        let t = tf();
        let a = shape(0.0, 8.0, 4.0, 4.0);
        let far = t.to_screen((9.0, 2.0));
        assert_eq!(
            hit_test(&t, &[Some(a)], &[], Some(Target::Source(0)), far),
            None
        );
    }

    #[test]
    fn topmost_source_wins_on_overlap() {
        let t = tf();
        let shapes = [
            Some(shape(0.0, 8.0, 4.0, 4.0)),
            None,
            Some(shape(0.5, 8.0, 4.0, 4.0)),
        ];
        let p = t.to_screen((0.0, 9.0));
        assert_eq!(hit_test(&t, &shapes, &[], None, p), Some(Hit::Source(2)));
    }

    #[test]
    fn empty_space_hits_nothing() {
        let t = tf();
        let shapes = [Some(shape(0.0, 8.0, 2.0, 2.0))];
        let listeners = [listener(0.0, -4.0, 0.0)];
        assert_eq!(
            hit_test(&t, &shapes, &listeners, None, t.to_screen((8.0, 2.0))),
            None
        );
    }

    #[test]
    fn listener_body_wins_over_an_overlapping_source_body() {
        let t = tf();
        let shapes = [Some(shape(0.0, 0.0, 8.0, 8.0))];
        let listeners = [listener(0.0, 0.0, 0.0)];
        let p = t.to_screen((0.0, 0.0));
        assert_eq!(
            hit_test(&t, &shapes, &listeners, None, p),
            Some(Hit::Listener(0))
        );
    }

    #[test]
    fn listener_hit_prefers_the_highest_slot() {
        let t = tf();
        let c = listener(0.0, -4.0, 0.0);
        let p = t.to_screen((0.0, -4.0));
        assert_eq!(
            hit_test(&t, &[], &[c, c, None], None, p),
            Some(Hit::Listener(1))
        );
        assert_eq!(hit_test(&t, &[], &[None, None, None], None, p), None);
    }

    #[test]
    fn badge_is_hit_even_when_nothing_is_selected_or_hovered_elsewhere() {
        let t = tf();
        let listeners = [listener(0.0, -4.0, 0.0)];
        let (min, max) = listener_badge_rect(t.to_screen((0.0, -4.0)), 0.0);
        let p = ((min.0 + max.0) * 0.5, (min.1 + max.1) * 0.5);
        assert_eq!(
            hit_test(&t, &[], &listeners, None, p),
            Some(Hit::ListenerBadge(0))
        );
    }

    #[test]
    fn badge_wins_over_a_source_body_beneath_it() {
        let t = tf();
        let shapes = [Some(shape(0.0, -4.0, 12.0, 12.0))];
        let listeners = [listener(0.0, -4.0, 0.0)];
        let (min, max) = listener_badge_rect(t.to_screen((0.0, -4.0)), 0.0);
        let p = ((min.0 + max.0) * 0.5, (min.1 + max.1) * 0.5);
        assert_eq!(
            hit_test(&t, &shapes, &listeners, None, p),
            Some(Hit::ListenerBadge(0))
        );
    }

    #[test]
    fn source_rotate_handle_is_live_only_when_selected_or_hovered() {
        let t = tf();
        let s = shape(0.0, 8.0, 4.0, 4.0);
        let shapes = [Some(s), Some(shape(8.0, 0.0, 2.0, 2.0))];
        let p = rotate_handle_pos(&t, &s);
        assert_eq!(
            hit_test(&t, &shapes, &[], Some(Target::Source(0)), p),
            Some(Hit::SourceRotate(0))
        );
        assert_eq!(
            hit_test(&t, &shapes, &[], Some(Target::Source(1)), p),
            Some(Hit::SourceRotate(0)),
            "hovering the handle region makes it live"
        );
        let beyond = (p.0, p.1 + 3.0 * HANDLE_RADIUS);
        assert_eq!(hit_test(&t, &shapes, &[], None, beyond), None);
    }

    #[test]
    fn pointer_on_an_unselected_rotate_handle_hovers_that_source() {
        let t = tf();
        let s = shape(0.0, 8.0, 4.0, 4.0);
        let p = rotate_handle_pos(&t, &s);
        assert!(!body_contains(&t, &s, p, HANDLE_RADIUS));
        assert_eq!(hovered(&t, &[Some(s)], &[], p), Some(Target::Source(0)));
        assert_eq!(
            hit_test(&t, &[Some(s)], &[], None, p),
            Some(Hit::SourceRotate(0))
        );
    }

    #[test]
    fn listener_rotate_handle_is_live_only_when_selected_or_hovered() {
        let t = tf();
        let listeners = [listener(0.0, -4.0, 0.0), listener(8.0, 0.0, 0.0)];
        let p = listener_rotate_handle_pos(t.to_screen((0.0, -4.0)), 0.0);
        assert_eq!(
            hit_test(&t, &[], &listeners, Some(Target::Listener(1)), p),
            Some(Hit::ListenerRotate(0)),
            "hovering the handle region makes it live"
        );
        assert_eq!(hovered(&t, &[], &listeners, p), Some(Target::Listener(0)));
        let far = (p.0, p.1 - 3.0 * HANDLE_RADIUS);
        assert_eq!(
            hit_test(&t, &[], &listeners, Some(Target::Listener(0)), far),
            None
        );
    }

    #[test]
    fn hovered_prefers_listeners_over_sources_and_higher_indices() {
        let t = tf();
        let shapes = [
            Some(shape(0.0, 0.0, 8.0, 8.0)),
            Some(shape(0.0, 0.0, 8.0, 8.0)),
        ];
        let p = t.to_screen((0.0, 0.0));
        assert_eq!(hovered(&t, &shapes, &[], p), Some(Target::Source(1)));
        assert_eq!(
            hovered(&t, &shapes, &[listener(0.0, 0.0, 0.0)], p),
            Some(Target::Listener(0))
        );
    }

    #[test]
    fn hit_target_maps_to_the_owning_object() {
        assert_eq!(
            Hit::SourceHandle(2, Handle::Back).target(),
            Target::Source(2)
        );
        assert_eq!(Hit::SourceRotate(1).target(), Target::Source(1));
        assert_eq!(Hit::Source(0).target(), Target::Source(0));
        assert_eq!(Hit::ListenerRotate(1).target(), Target::Listener(1));
        assert_eq!(Hit::ListenerBadge(0).target(), Target::Listener(0));
        assert_eq!(Hit::Listener(2).target(), Target::Listener(2));
    }

    #[test]
    fn horn_body_lies_behind_the_mouth_and_follows_the_yaw() {
        let t = tf();
        let upright = shape(0.0, 8.0, 6.0, 4.0);
        let turned = rotated(0.0, 8.0, 6.0, 4.0, 90.0);
        // Behind the mouth at yaw 0 is +y; at yaw 90 it is +x.
        let behind = t.to_screen((0.0, 9.0));
        let in_front = t.to_screen((0.0, 7.0));
        let to_the_right = t.to_screen((1.0, 8.0));
        assert!(body_contains(&t, &upright, behind, 0.0));
        assert!(!body_contains(&t, &upright, in_front, 0.0));
        assert!(!body_contains(&t, &turned, t.to_screen((0.0, 12.0)), 0.0));
        assert!(body_contains(&t, &turned, to_the_right, 0.0));
        assert!(!body_contains(&t, &turned, t.to_screen((-1.0, 8.0)), 0.0));
    }

    #[test]
    fn hull_is_narrow_at_the_throat_and_pad_grows_it() {
        let t = tf();
        let s = shape(0.0, 8.0, 8.0, 4.0);
        let near_throat = t.to_screen((2.0, 11.9));
        let near_mouth = t.to_screen((2.0, 8.5));
        assert!(!body_contains(&t, &s, near_throat, 0.0));
        assert!(body_contains(&t, &s, near_mouth, 0.0));
        assert!(body_contains(&t, &s, near_throat, 2.0 * t.length(1.0)));
    }

    #[test]
    fn horn_endpoints_and_throat_follow_the_yaw() {
        let s = rotated(1.0, 2.0, 6.0, 4.0, 0.0);
        let h = horn(&s);
        assert_eq!(h.hull[0], (-2.0, 2.0));
        assert_eq!(h.hull[1], (4.0, 2.0));
        assert!(approx_pt(throat_end(&s), (1.0, 6.0)));
        let s = rotated(1.0, 2.0, 6.0, 4.0, 90.0);
        let h = horn(&s);
        assert!(approx_pt(mouth_end(&s, -1.0), (1.0, 5.0)));
        assert!(approx_pt(mouth_end(&s, 1.0), (1.0, -1.0)));
        assert!(approx_pt(h.hull[0], (1.0, 5.0)));
        assert!(approx_pt(h.hull[1], (1.0, -1.0)));
        assert!(approx_pt(throat_end(&s), (5.0, 2.0)));
    }

    #[test]
    fn horn_proportions_flare_from_the_throat_to_the_mouth() {
        let s = rotated(0.0, 0.0, 6.0, 4.0, 0.0);
        let h = horn(&s);
        let t = 0.2 * 6.0f32.min(8.0);
        // The first band starts at the full mouth width, the last one ends at the throat width.
        assert!(approx_pt(h.bands[0][0], (-3.0, 0.0)));
        assert!(approx_pt(h.bands[0][1], (3.0, 0.0)));
        assert!(approx_pt(h.bands[3][2], (t, 3.0)));
        assert!(approx_pt(h.bands[3][3], (-t, 3.0)));
        assert!(approx_pt(h.throat[0], (-t, 3.0)));
        assert!(approx_pt(h.throat[2], (t, 4.0)));
        assert!(approx_pt(h.hull[2], (t, 4.0)));
        assert!(approx_pt(h.hull[3], (-t, 4.0)));
        // Bands are contiguous and their half-widths shrink monotonically.
        for i in 0..3 {
            assert_eq!(h.bands[i][2], h.bands[i + 1][1]);
            assert_eq!(h.bands[i][3], h.bands[i + 1][0]);
            assert!(h.bands[i][1].0 > h.bands[i + 1][1].0);
        }
        // The outline is closed by its caller: it starts at L and ends at R.
        assert_eq!(h.outline.first(), Some(&(-3.0, 0.0)));
        assert_eq!(h.outline.last(), Some(&(3.0, 0.0)));
        // A shallow horn keeps the throat narrow relative to its depth.
        let flat = horn(&rotated(0.0, 0.0, 6.0, 0.5, 0.0));
        assert!(approx_pt(flat.hull[2], (0.2, 0.5)));
    }

    #[test]
    fn source_handles_follow_the_yaw() {
        let t = tf();
        let s = rotated(0.0, 8.0, 6.0, 4.0, 90.0);
        let c = t.to_screen((0.0, 8.0));
        // L lies above the centre on screen (world +y) and R below at yaw 90.
        let left = handle_pos(&t, &s, Handle::Left);
        let right = handle_pos(&t, &s, Handle::Right);
        assert!(left.1 < c.1 && approx(left.0, c.0));
        assert!(right.1 > c.1 && approx(right.0, c.0));
        let back = handle_pos(&t, &s, Handle::Back);
        assert!(back.0 > c.0 && approx(back.1, c.1));
        assert!(approx(back.0 - c.0, t.length(4.0)));
        assert!(approx(c.1 - left.1, t.length(3.0)));
    }

    #[test]
    fn unrotated_source_handles_sit_on_the_screen_axes() {
        let t = tf();
        let s = shape(0.0, 8.0, 6.0, 4.0);
        let c = t.to_screen((0.0, 8.0));
        let back = handle_pos(&t, &s, Handle::Back);
        assert!(approx(back.0, c.0) && approx(c.1 - back.1, t.length(4.0)));
        let left = handle_pos(&t, &s, Handle::Left);
        assert!(approx(left.1, c.1) && approx(c.0 - left.0, t.length(3.0)));
        let right = handle_pos(&t, &s, Handle::Right);
        assert!(approx(right.1, c.1) && approx(right.0 - c.0, t.length(3.0)));
    }

    #[test]
    fn source_rotate_handle_sits_in_front_of_the_mouth() {
        let t = tf();
        for yaw in [0.0, 30.0, 135.0, -90.0] {
            let s = rotated(1.0, 6.0, 4.0, 3.0, yaw);
            let c = t.to_screen((1.0, 6.0));
            let r = rotate_handle_pos(&t, &s);
            assert!(approx((r.0 - c.0).hypot(r.1 - c.1), SOURCE_ROTATE_DISTANCE));
            // The handle is on the side opposite to the throat.
            let back = handle_pos(&t, &s, Handle::Back);
            let dot = (r.0 - c.0) * (back.0 - c.0) + (r.1 - c.1) * (back.1 - c.1);
            assert!(dot < 0.0);
        }
        let s = rotated(0.0, 0.0, 4.0, 3.0, 0.0);
        let c = t.to_screen((0.0, 0.0));
        let r = rotate_handle_pos(&t, &s);
        assert!(approx(r.0, c.0) && approx(r.1 - c.1, SOURCE_ROTATE_DISTANCE));
    }

    #[test]
    fn listener_direction_follows_yaw_on_screen() {
        let t = tf();
        let c = t.to_screen((0.0, -4.0));
        let tip = LISTENER_RING_RADIUS + LISTENER_MARK_TIP;
        let east = listener_rotate_handle_pos(c, 90.0);
        assert!(east.0 > c.0 && approx(east.1, c.1));
        let north = listener_rotate_handle_pos(c, 0.0);
        assert!(north.1 < c.1 && approx(north.0, c.0));
        assert!(approx(c.1 - north.1, tip + ROTATE_HANDLE_GAP));
        let mark = listener_mark_points(c, 90.0);
        assert!(mark.iter().all(|p| p.0 >= c.0 + LISTENER_RING_RADIUS));
        assert!(approx(mark[2].0, c.0 + tip));
        let mark = listener_mark_points(c, 0.0);
        assert!(approx(mark[2].1, c.1 - tip));
        assert!(approx(mark[0].1, c.1 - LISTENER_RING_RADIUS - 3.0));
        assert!(approx(mark[1].0 - mark[0].0, 2.0 * LISTENER_MARK_HALF_BASE));
    }

    #[test]
    fn listener_labels_stack_below_the_lowest_of_ring_and_mark() {
        let c = (100.0, 200.0);
        // Mark pointing up: the ring is the lowest part.
        let up = listener_layout(c, 0.0);
        let ring_bottom = c.1 + LISTENER_RING_RADIUS;
        assert!(approx(up.name_top.0, c.0));
        assert!(approx(up.name_top.1, ring_bottom + 5.0));
        let (min, max) = up.badge;
        assert!(approx(max.0 - min.0, 34.0) && approx(max.1 - min.1, 20.0));
        assert!(approx((min.0 + max.0) * 0.5, c.0));
        assert!(approx(min.1, up.name_top.1 + LISTENER_NAME_HEIGHT + 4.0));
        // Mark pointing down: it reaches below the ring and pushes name and badge down.
        let down = listener_layout(c, 180.0);
        let tip = c.1 + LISTENER_RING_RADIUS + LISTENER_MARK_TIP;
        assert!(approx(down.name_top.1, tip + 5.0));
        assert!(down.name_top.1 > up.name_top.1 && down.badge.0 .1 > up.badge.0 .1);
        assert!(down.badge.0 .1 > down.name_top.1);
        // Sideways marks stay within the ring's vertical extent.
        assert!(approx(
            listener_layout(c, 90.0).name_top.1,
            ring_bottom + 5.0
        ));
        assert_eq!(listener_badge_rect(c, 180.0), down.badge);
    }

    #[test]
    fn listener_body_is_the_ring_plus_a_margin() {
        let t = tf();
        let m = ListenerGeom {
            x: 0.0,
            y: -4.0,
            yaw_deg: 0.0,
        };
        let c = t.to_screen((m.x, m.y));
        assert!(listener_body_contains(&t, &m, (c.0 + 15.9, c.1)));
        assert!(!listener_body_contains(&t, &m, (c.0 + 16.2, c.1)));
    }

    #[test]
    fn yaw_from_pointer_points_the_front_axis_at_the_pointer() {
        let c = (1.0, 2.0);
        assert!(approx(yaw_from_pointer(c, (1.0, 5.0), None), 0.0));
        assert!(approx(yaw_from_pointer(c, (4.0, 2.0), None), 90.0));
        assert!(approx(yaw_from_pointer(c, (1.0, -1.0), None), 180.0));
        assert!(approx(yaw_from_pointer(c, (-2.0, 2.0), None), -90.0));
    }

    #[test]
    fn yaw_from_pointer_snaps_to_the_step_and_stays_wrapped() {
        let c = (0.0, 0.0);
        let at = |deg: f32| {
            let r = deg.to_radians();
            (r.sin(), r.cos())
        };
        assert!(approx(yaw_from_pointer(c, at(20.0), Some(15.0)), 15.0));
        assert!(approx(yaw_from_pointer(c, at(24.0), Some(15.0)), 30.0));
        assert!(approx(yaw_from_pointer(c, at(-170.0), Some(15.0)), -165.0));
        assert!(approx(yaw_from_pointer(c, at(178.0), Some(15.0)), 180.0));
        assert!(approx(
            yaw_from_pointer(c, (-1e-9, -1.0), Some(15.0)),
            180.0
        ));
    }

    #[test]
    fn wrap_deg_maps_into_minus_180_exclusive_to_180_inclusive() {
        assert_eq!(wrap_deg(180.0), 180.0);
        assert_eq!(wrap_deg(-180.0), 180.0);
        assert_eq!(wrap_deg(190.0), -170.0);
        assert_eq!(wrap_deg(-190.0), 170.0);
        assert_eq!(wrap_deg(720.0), 0.0);
        assert_eq!(wrap_deg(0.0), 0.0);
    }

    #[test]
    fn rotated_resize_projects_the_pointer_onto_the_handle_axis() {
        let c = (0.0, 5.0);
        let r = (0.5, 12.0);
        // At 90 degrees the width axis points down in the world.
        assert!(approx(
            resize(Handle::Right, c, (0.0, 2.0), 90.0, r, None),
            6.0
        ));
        assert!(approx(
            resize(Handle::Left, c, (0.0, 8.0), 90.0, r, None),
            6.0
        ));
        // The component across the axis is ignored.
        assert!(approx(
            resize(Handle::Right, c, (4.0, 2.0), 90.0, r, None),
            6.0
        ));
        // The back axis at 90 degrees points along +x.
        assert!(approx(
            resize(Handle::Back, c, (2.0, 5.0), 90.0, r, None),
            2.0
        ));
        let a = 45f32.to_radians();
        let p = (2.0 * a.cos(), 5.0 - 2.0 * a.sin());
        assert!(approx(resize(Handle::Right, c, p, 45.0, r, None), 4.0));
    }

    #[test]
    fn depth_is_the_distance_along_the_back_axis_and_not_doubled() {
        let c = (1.0, 5.0);
        let r = (0.5, 12.0);
        assert_eq!(resize(Handle::Back, c, (1.0, 8.0), 0.0, r, None), 3.0);
        assert_eq!(resize(Handle::Back, c, (1.0, 8.0), 0.0, r, Some(1.0)), 3.0);
        assert_eq!(resize(Handle::Back, c, (1.0, 99.0), 0.0, r, None), 12.0);
        // A pointer in front of the mouth gives the minimum, with or without a grid.
        assert_eq!(resize(Handle::Back, c, (1.0, 2.0), 0.0, r, None), 0.5);
        assert_eq!(resize(Handle::Back, c, (1.0, 2.0), 0.0, r, Some(1.0)), 1.0);
        assert_eq!(resize(Handle::Back, c, (1.0, 5.2), 0.0, r, Some(1.0)), 1.0);
        assert_eq!(resize(Handle::Back, c, (1.0, 6.6), 0.0, r, Some(1.0)), 2.0);
    }

    #[test]
    fn mouth_yaw_points_the_mouth_at_the_pointer() {
        let c = (1.0, 2.0);
        assert!(approx(mouth_yaw_from_pointer(c, (1.0, -3.0), None), 0.0));
        assert!(approx(mouth_yaw_from_pointer(c, (-4.0, 2.0), None), 90.0));
        assert!(approx(mouth_yaw_from_pointer(c, (1.0, 7.0), None), 180.0));
        assert!(approx(mouth_yaw_from_pointer(c, (6.0, 2.0), None), -90.0));
        // Snapping applies to the final yaw.
        let at = |deg: f32| {
            let r = (deg + 180.0).to_radians();
            (r.sin(), r.cos())
        };
        assert!(approx(
            mouth_yaw_from_pointer((0.0, 0.0), at(20.0), Some(15.0)),
            15.0
        ));
        assert!(approx(
            mouth_yaw_from_pointer((0.0, 0.0), at(-170.0), Some(15.0)),
            -165.0
        ));
        // The mouth then faces the pointer.
        let yaw = mouth_yaw_from_pointer(c, (4.0, -2.0), None);
        let s = rotated(c.0, c.1, 2.0, 2.0, yaw);
        let front = (s.x - (yaw.to_radians().sin()), s.y - yaw.to_radians().cos());
        let to_pointer = (3.0f32, -4.0f32);
        assert!((front.0 - c.0) * to_pointer.0 + (front.1 - c.1) * to_pointer.1 > 0.0);
    }

    #[test]
    fn rotated_resize_snaps_the_projected_half_extent() {
        let c = (0.0, 5.0);
        let r = (0.5, 12.0);
        let g = Some(1.0);
        assert!(approx(
            resize(Handle::Right, c, (0.0, 3.6), 90.0, r, g),
            2.0
        ));
        assert!(approx(
            resize(Handle::Right, c, (0.0, 3.4), 90.0, r, g),
            4.0
        ));
        assert!(approx(
            resize(Handle::Right, c, (7.0, 5.0), 90.0, r, g),
            2.0
        ));
        assert!(approx(
            resize(Handle::Right, c, (0.0, -30.0), 90.0, r, g),
            12.0
        ));
    }

    #[test]
    fn height_drag_rises_when_the_pointer_moves_up() {
        let t = tf();
        let px = t.length(1.0);
        let mpp = 1.0 / px;
        let range = (-5.0, 5.0);
        assert!(approx(
            height_drag(1.0, 100.0, 100.0, mpp, range, None),
            1.0
        ));
        assert!(approx(
            height_drag(1.0, 100.0, 100.0 - 2.0 * px, mpp, range, None),
            3.0
        ));
        assert!(approx(
            height_drag(1.0, 100.0, 100.0 + px, mpp, range, None),
            0.0
        ));
    }

    #[test]
    fn height_drag_snaps_the_absolute_height_and_clamps() {
        let t = tf();
        let px = t.length(1.0);
        let mpp = 1.0 / px;
        let range = (-5.0, 5.0);
        let g = Some(0.5);
        assert!(approx(
            height_drag(0.3, 100.0, 100.0 - 0.1 * px, mpp, range, g),
            0.5
        ));
        assert!(approx(
            height_drag(0.0, 100.0, 100.0 - 50.0 * px, mpp, range, g),
            5.0
        ));
        assert!(approx(
            height_drag(0.0, 100.0, 100.0 + 50.0 * px, mpp, range, g),
            -5.0
        ));
    }

    #[test]
    fn shadow_falls_below_for_positive_heights_and_above_for_negative() {
        let t = tf();
        assert!(shadow_offset(&t, 2.0).1 > 0.0);
        assert!(shadow_offset(&t, -2.0).1 < 0.0);
        assert_eq!(shadow_offset(&t, 0.0), (0.0, 0.0));
        assert!(approx(
            shadow_offset(&t, 2.0).1,
            t.length(2.0 * SHADOW_PER_METRE)
        ));
        assert_eq!(shadow_offset(&t, 1.0).0, 0.0);
    }

    #[test]
    fn width_resize_is_symmetric_about_the_centre_and_clamped() {
        let c = (1.0, 5.0);
        let r = (0.5, 12.0);
        assert_eq!(resize(Handle::Right, c, (3.0, 5.0), 0.0, r, None), 4.0);
        assert_eq!(resize(Handle::Left, c, (-1.0, 5.0), 0.0, r, None), 4.0);
        assert_eq!(resize(Handle::Right, c, (1.0, 5.0), 0.0, r, None), 0.5);
        assert_eq!(resize(Handle::Right, c, (30.0, 5.0), 0.0, r, None), 12.0);
    }

    #[test]
    fn drag_keeps_grab_offset_and_clamps_to_ranges() {
        assert_eq!(drag_to((3.0, 6.0), (0.5, -1.0), X, Y, None), (2.5, 7.0));
        assert_eq!(
            drag_to((50.0, -99.0), (0.0, 0.0), X, Y, None),
            (16.0, -16.0)
        );
    }

    #[test]
    fn free_spot_avoids_occupied_positions_and_stays_in_range() {
        assert_eq!(free_spot(&[], X, Y, None), (0.0, 4.0));
        let mut occupied: Vec<Pt> = vec![];
        for _ in 0..10 {
            let p = free_spot(&occupied, X, Y, None);
            assert!(occupied
                .iter()
                .all(|o| (o.0 - p.0).hypot(o.1 - p.1) >= PLACE_SPACING - 1e-4));
            assert!(p.0 >= X.0 && p.0 <= X.1 && p.1 >= Y.0 && p.1 <= Y.1);
            occupied.push(p);
        }
    }

    #[test]
    fn snap_rounds_to_nearest_grid_point_including_negatives_and_origin() {
        assert_eq!(snap(0.0, 0.5), 0.0);
        assert_eq!(snap(0.2, 0.5), 0.0);
        assert_eq!(snap(0.3, 0.5), 0.5);
        assert_eq!(snap(-0.3, 0.5), -0.5);
        assert_eq!(snap(-0.2, 0.5), 0.0);
        assert_eq!(snap(2.9, 2.0), 2.0);
        assert_eq!(snap(3.1, 2.0), 4.0);
        assert_eq!(snap(1.3, 0.25), 1.25);
    }

    #[test]
    fn body_drag_snaps_the_position_after_the_grab_offset() {
        let g = Some(1.0);
        assert_eq!(drag_to((3.4, 6.0), (0.5, -1.0), X, Y, g), (3.0, 7.0));
        assert_eq!(drag_to((3.6, 6.0), (0.5, -1.0), X, Y, g), (3.0, 7.0));
        assert_eq!(drag_to((3.9, 6.0), (0.0, 0.0), X, Y, g), (4.0, 6.0));
    }

    #[test]
    fn clamping_after_snap_stays_in_range() {
        let g = Some(2.0);
        assert_eq!(drag_to((50.0, -99.0), (0.0, 0.0), X, Y, g), (16.0, -16.0));
        assert_eq!(drag_to((15.2, 15.4), (0.0, 0.0), X, Y, g), (16.0, 16.0));
        // 16.5 is the nearest 0.5 multiple of 16.4 yet outside the range.
        assert_eq!(drag_to((16.4, 0.0), (0.0, 0.0), X, Y, Some(0.5)).0, 16.0);
        assert_eq!(
            resize(Handle::Right, (0.0, 0.0), (30.0, 0.0), 0.0, (0.5, 12.0), g),
            12.0
        );
    }

    #[test]
    fn negative_positions_snap_and_clamp_in_both_axes() {
        assert_eq!(
            drag_to((-1.3, -2.2), (0.0, 0.0), X, Y, Some(0.5)),
            (-1.5, -2.0)
        );
        assert_eq!(
            drag_to((-40.0, 20.0), (0.0, 0.0), X, Y, Some(1.0)),
            (-16.0, 16.0)
        );
        let (x, y) = drag_to((1.3, -5.2), (0.1, 0.2), X, Y, None);
        assert!((x - 1.2).abs() < 1e-5 && (y - -5.4).abs() < 1e-5);
    }

    #[test]
    fn resize_half_extent_snaps_to_multiples_and_never_below_one_spacing() {
        let c = (0.0, 5.0);
        let r = (0.5, 12.0);
        let g = Some(1.0);
        assert_eq!(resize(Handle::Right, c, (1.4, 5.0), 0.0, r, g), 2.0);
        assert_eq!(resize(Handle::Right, c, (1.6, 5.0), 0.0, r, g), 4.0);
        assert_eq!(resize(Handle::Left, c, (0.0, 5.0), 0.0, r, g), 2.0);
        assert_eq!(
            resize(Handle::Left, c, (-0.6, 5.0), 0.0, r, Some(0.25)),
            1.0
        );
        assert_eq!(resize(Handle::Back, c, (0.0, 7.4), 0.0, r, Some(0.25)), 2.5);
    }

    #[test]
    fn alt_only_disables_snapping() {
        assert!(snap_effective(true, false));
        assert!(!snap_effective(true, true));
        assert!(!snap_effective(false, false));
        assert!(!snap_effective(false, true));
    }

    #[test]
    fn spacing_lookup_falls_back_to_default_for_bad_index() {
        assert_eq!(grid_spacing(0), 0.25);
        assert_eq!(grid_spacing(3), 2.0);
        assert_eq!(grid_spacing(99), 0.5);
    }

    #[test]
    fn grid_lines_are_multiples_within_bounds_and_include_the_origin() {
        let lines = grid_lines(-1.1, 1.1, 0.5);
        assert_eq!(lines, vec![-1.0, -0.5, 0.0, 0.5, 1.0]);
    }

    #[test]
    fn dense_grid_is_coarsened_to_at_least_four_pixels() {
        assert_eq!(visible_spacing(0.25, 40.0), 0.25);
        assert_eq!(visible_spacing(0.25, 10.0), 0.5);
        assert_eq!(visible_spacing(0.25, 3.0), 2.0);
        assert!(visible_spacing(0.25, 1.0) * 1.0 >= 4.0);
    }

    #[test]
    fn placement_with_grid_lands_on_grid_points_and_keeps_separation() {
        for g in GRID_SPACINGS {
            let mut occupied: Vec<Pt> = vec![];
            for _ in 0..10 {
                let p = free_spot(&occupied, X, Y, Some(g));
                assert!(occupied
                    .iter()
                    .all(|o| (o.0 - p.0).hypot(o.1 - p.1) >= PLACE_SPACING - 1e-4));
                assert!((p.0 / g - (p.0 / g).round()).abs() < 1e-4);
                assert!((p.1 / g - (p.1 / g).round()).abs() < 1e-4);
                occupied.push(p);
            }
        }
    }
}
