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
/// Pixel radii of the Listener hexagon (fixed size, not scaled with the view).
pub const LISTENER_RADII: (f32, f32) = (22.0, 17.6);
/// Pixels between a source's Top handle (or a Listener's outline) and its rotate handle.
pub const ROTATE_HANDLE_GAP: f32 = 16.0;
/// Shadow displacement in world metres per metre of height.
pub const SHADOW_PER_METRE: f32 = 0.3;
const LISTENER_MARK_HALF_BASE: f32 = 6.0;
const LISTENER_MARK_LENGTH: f32 = 10.0;
const LISTENER_BADGE_SIZE: Pt = (28.0, 16.0);
const LISTENER_BADGE_GAP: f32 = 4.0;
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
    Left,
    Right,
    Top,
    Bottom,
}

impl Handle {
    pub const ALL: [Handle; 4] = [Handle::Left, Handle::Right, Handle::Top, Handle::Bottom];

    /// True when the handle changes the width, false when it changes the depth.
    pub fn is_horizontal(self) -> bool {
        matches!(self, Handle::Left | Handle::Right)
    }
}

/// A source ellipse in world coordinates. `yaw_deg` turns it clockwise as seen from above.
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

pub fn handle_pos(tf: &Transform, shape: &Shape, handle: Handle) -> Pt {
    let c = tf.to_screen((shape.x, shape.y));
    let (uw, ud) = screen_axes(shape.yaw_deg);
    let rx = tf.length(shape.w) * 0.5;
    let ry = tf.length(shape.d) * 0.5;
    match handle {
        Handle::Left => offset(c, uw, -rx),
        Handle::Right => offset(c, uw, rx),
        Handle::Top => offset(c, ud, ry),
        Handle::Bottom => offset(c, ud, -ry),
    }
}

/// Screen position of a source's rotate handle, beyond the Top handle along the depth axis.
pub fn rotate_handle_pos(tf: &Transform, shape: &Shape) -> Pt {
    let top = handle_pos(tf, shape, Handle::Top);
    offset(top, screen_axes(shape.yaw_deg).1, ROTATE_HANDLE_GAP)
}

/// Screen position of a Listener's rotate handle, outside the hexagon along its forward direction.
pub fn listener_rotate_handle_pos(tf: &Transform, centre_world: Pt, yaw_deg: f32) -> Pt {
    offset(
        tf.to_screen(centre_world),
        listener_forward(yaw_deg),
        LISTENER_RADII.0 + ROTATE_HANDLE_GAP,
    )
}

/// Screen triangle marking a Listener's facing: base on the hexagon outline, tip pointing outwards.
pub fn listener_mark_points(tf: &Transform, centre_world: Pt, yaw_deg: f32) -> [Pt; 3] {
    let f = listener_forward(yaw_deg);
    let side = (-f.1, f.0);
    let base = offset(tf.to_screen(centre_world), f, LISTENER_RADII.0);
    [
        offset(base, side, -LISTENER_MARK_HALF_BASE),
        offset(base, side, LISTENER_MARK_HALF_BASE),
        offset(base, f, LISTENER_MARK_LENGTH),
    ]
}

/// Screen rect `(min, max)` of a Listener's mode badge, centred below the hexagon and never rotated.
pub fn listener_badge_rect(tf: &Transform, centre_world: Pt) -> (Pt, Pt) {
    let c = tf.to_screen(centre_world);
    let top = c.1 + LISTENER_RADII.1 + LISTENER_BADGE_GAP;
    (
        (c.0 - LISTENER_BADGE_SIZE.0 * 0.5, top),
        (
            c.0 + LISTENER_BADGE_SIZE.0 * 0.5,
            top + LISTENER_BADGE_SIZE.1,
        ),
    )
}

fn in_rect(p: Pt, rect: (Pt, Pt)) -> bool {
    p.0 >= rect.0 .0 && p.0 <= rect.1 .0 && p.1 >= rect.0 .1 && p.1 <= rect.1 .1
}

fn near(p: Pt, q: Pt) -> bool {
    (p.0 - q.0).hypot(p.1 - q.1) <= HANDLE_RADIUS
}

/// Whether the pixel point is inside the axis-aligned ellipse with the given pixel radii grown
/// by `pad`.
fn in_ellipse(p: Pt, center: Pt, radii: Pt, pad: f32) -> bool {
    let rx = radii.0 + pad;
    let ry = radii.1 + pad;
    let dx = (p.0 - center.0) / rx;
    let dy = (p.1 - center.1) / ry;
    dx * dx + dy * dy <= 1.0
}

/// The point is rotated into the ellipse's own frame so the test stays an axis-aligned one.
fn body_contains(tf: &Transform, shape: &Shape, p: Pt, pad: f32) -> bool {
    let c = tf.to_screen((shape.x, shape.y));
    let (uw, ud) = screen_axes(shape.yaw_deg);
    let d = (p.0 - c.0, p.1 - c.1);
    let local = (d.0 * uw.0 + d.1 * uw.1, d.0 * ud.0 + d.1 * ud.1);
    let radii = (tf.length(shape.w) * 0.5, tf.length(shape.d) * 0.5);
    in_ellipse(local, (0.0, 0.0), radii, pad)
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
    in_ellipse(p, tf.to_screen((m.x, m.y)), LISTENER_RADII, 0.0)
}

fn listener_hovered(tf: &Transform, m: &ListenerGeom, p: Pt) -> bool {
    listener_body_contains(tf, m, p)
        || near(p, listener_rotate_handle_pos(tf, (m.x, m.y), m.yaw_deg))
        || in_rect(p, listener_badge_rect(tf, (m.x, m.y)))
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
            near(p, listener_rotate_handle_pos(tf, (m.x, m.y), m.yaw_deg))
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
        .find(|(_, m)| m.is_some_and(|m| in_rect(p, listener_badge_rect(tf, (m.x, m.y)))))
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

/// New size (m) for a handle drag: symmetric about the centre, so twice the pointer's distance
/// from it along the handle's (rotated) axis. With a grid the half-extent is a non-zero
/// multiple of it.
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
    let half = ((pointer.0 - center.0) * axis.0 + (pointer.1 - center.1) * axis.1).abs();
    let half = grid.map_or(half, |g| snap(half, g).max(g));
    clamp(2.0 * half, range)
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
        let p = t.to_screen((0.0, 8.0));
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
        let (min, max) = listener_badge_rect(&t, (0.0, -4.0));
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
        let (min, max) = listener_badge_rect(&t, (0.0, -4.0));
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
        let beyond = (p.0, p.1 - 3.0 * HANDLE_RADIUS);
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
        let p = listener_rotate_handle_pos(&t, (0.0, -4.0), 0.0);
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
            Hit::SourceHandle(2, Handle::Top).target(),
            Target::Source(2)
        );
        assert_eq!(Hit::SourceRotate(1).target(), Target::Source(1));
        assert_eq!(Hit::Source(0).target(), Target::Source(0));
        assert_eq!(Hit::ListenerRotate(1).target(), Target::Listener(1));
        assert_eq!(Hit::ListenerBadge(0).target(), Target::Listener(0));
        assert_eq!(Hit::Listener(2).target(), Target::Listener(2));
    }

    #[test]
    fn rotated_body_contains_points_along_the_rotated_width_axis() {
        let t = tf();
        let upright = shape(0.0, 8.0, 6.0, 2.0);
        let turned = rotated(0.0, 8.0, 6.0, 2.0, 90.0);
        let p = t.to_screen((0.0, 8.0 - 2.5));
        assert!(!body_contains(&t, &upright, p, 0.0));
        assert!(body_contains(&t, &turned, p, 0.0));
        let q = t.to_screen((2.5, 8.0));
        assert!(body_contains(&t, &upright, q, 0.0));
        assert!(!body_contains(&t, &turned, q, 0.0));
    }

    #[test]
    fn source_handles_follow_the_yaw() {
        let t = tf();
        let s = rotated(0.0, 8.0, 6.0, 4.0, 90.0);
        let c = t.to_screen((0.0, 8.0));
        let left = handle_pos(&t, &s, Handle::Left);
        let right = handle_pos(&t, &s, Handle::Right);
        assert!(left.1 < c.1 && approx(left.0, c.0));
        assert!(right.1 > c.1 && approx(right.0, c.0));
        let top = handle_pos(&t, &s, Handle::Top);
        assert!(top.0 > c.0 && approx(top.1, c.1));
        assert!(approx(c.1 - left.1, t.length(3.0)));
    }

    #[test]
    fn unrotated_source_handles_sit_on_the_screen_axes() {
        let t = tf();
        let s = shape(0.0, 8.0, 6.0, 4.0);
        let c = t.to_screen((0.0, 8.0));
        let top = handle_pos(&t, &s, Handle::Top);
        assert!(approx(top.0, c.0) && approx(c.1 - top.1, t.length(2.0)));
        let left = handle_pos(&t, &s, Handle::Left);
        assert!(approx(left.1, c.1) && approx(c.0 - left.0, t.length(3.0)));
    }

    #[test]
    fn source_rotate_handle_sits_gap_pixels_beyond_the_top_handle() {
        let t = tf();
        for yaw in [0.0, 30.0, 135.0, -90.0] {
            let s = rotated(1.0, 6.0, 4.0, 3.0, yaw);
            let top = handle_pos(&t, &s, Handle::Top);
            let r = rotate_handle_pos(&t, &s);
            assert!(approx((r.0 - top.0).hypot(r.1 - top.1), ROTATE_HANDLE_GAP));
            let c = t.to_screen((1.0, 6.0));
            let to_top = (c.0 - top.0).hypot(c.1 - top.1);
            let to_r = (c.0 - r.0).hypot(c.1 - r.1);
            assert!(approx(to_r, to_top + ROTATE_HANDLE_GAP));
        }
    }

    #[test]
    fn listener_direction_follows_yaw_on_screen() {
        let t = tf();
        let c = t.to_screen((0.0, -4.0));
        let east = listener_rotate_handle_pos(&t, (0.0, -4.0), 90.0);
        assert!(east.0 > c.0 && approx(east.1, c.1));
        let north = listener_rotate_handle_pos(&t, (0.0, -4.0), 0.0);
        assert!(north.1 < c.1 && approx(north.0, c.0));
        assert!(approx(c.1 - north.1, LISTENER_RADII.0 + ROTATE_HANDLE_GAP));
        let mark = listener_mark_points(&t, (0.0, -4.0), 90.0);
        assert!(mark.iter().all(|p| p.0 >= c.0));
        assert!(approx(
            mark[2].0,
            c.0 + LISTENER_RADII.0 + LISTENER_MARK_LENGTH
        ));
        let mark = listener_mark_points(&t, (0.0, -4.0), 0.0);
        assert!(approx(
            mark[2].1,
            c.1 - LISTENER_RADII.0 - LISTENER_MARK_LENGTH
        ));
        assert!(approx(mark[1].0 - mark[0].0, 2.0 * LISTENER_MARK_HALF_BASE));
    }

    #[test]
    fn listener_badge_is_centred_below_the_hexagon_and_ignores_yaw() {
        let t = tf();
        let c = t.to_screen((2.0, -4.0));
        let (min, max) = listener_badge_rect(&t, (2.0, -4.0));
        assert!(approx(max.0 - min.0, 28.0) && approx(max.1 - min.1, 16.0));
        assert!(approx((min.0 + max.0) * 0.5, c.0));
        assert!(approx(min.1, c.1 + LISTENER_RADII.1 + 4.0));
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
        // The depth axis at 90 degrees points along +x.
        assert!(approx(
            resize(Handle::Top, c, (2.0, 5.0), 90.0, r, None),
            4.0
        ));
        let a = 45f32.to_radians();
        let p = (2.0 * a.cos(), 5.0 - 2.0 * a.sin());
        assert!(approx(resize(Handle::Right, c, p, 45.0, r, None), 4.0));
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
    fn resize_is_symmetric_about_the_centre_and_clamped() {
        let c = (1.0, 5.0);
        let r = (0.5, 12.0);
        assert_eq!(resize(Handle::Right, c, (3.0, 5.0), 0.0, r, None), 4.0);
        assert_eq!(resize(Handle::Left, c, (-1.0, 5.0), 0.0, r, None), 4.0);
        assert_eq!(resize(Handle::Top, c, (1.0, 6.5), 0.0, r, None), 3.0);
        assert_eq!(resize(Handle::Bottom, c, (1.0, 5.0), 0.0, r, None), 0.5);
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
        assert_eq!(resize(Handle::Top, c, (0.0, 5.1), 0.0, r, g), 2.0);
        assert_eq!(
            resize(Handle::Bottom, c, (0.0, 2.4), 0.0, r, Some(0.25)),
            5.0
        );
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
