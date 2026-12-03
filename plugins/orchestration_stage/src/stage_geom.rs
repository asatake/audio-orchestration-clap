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
/// Pixel radii of the ME hexagon (fixed size, not scaled with the view).
pub const ME_RADII: (f32, f32) = (22.0, 17.6);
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

/// A source ellipse in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub d: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Handle(usize, Handle),
    Body(usize),
}

pub fn handle_pos(tf: &Transform, shape: &Shape, handle: Handle) -> Pt {
    let c = tf.to_screen((shape.x, shape.y));
    let rx = tf.length(shape.w) * 0.5;
    let ry = tf.length(shape.d) * 0.5;
    match handle {
        Handle::Left => (c.0 - rx, c.1),
        Handle::Right => (c.0 + rx, c.1),
        Handle::Top => (c.0, c.1 - ry),
        Handle::Bottom => (c.0, c.1 + ry),
    }
}

/// Whether the pixel point is inside the ellipse with the given pixel radii grown by `pad`.
fn in_ellipse(p: Pt, center: Pt, radii: Pt, pad: f32) -> bool {
    let rx = radii.0 + pad;
    let ry = radii.1 + pad;
    let dx = (p.0 - center.0) / rx;
    let dy = (p.1 - center.1) / ry;
    dx * dx + dy * dy <= 1.0
}

fn body_contains(tf: &Transform, shape: &Shape, p: Pt, pad: f32) -> bool {
    let radii = (tf.length(shape.w) * 0.5, tf.length(shape.d) * 0.5);
    in_ellipse(p, tf.to_screen((shape.x, shape.y)), radii, pad)
}

fn handle_at(tf: &Transform, shape: &Shape, p: Pt) -> Option<Handle> {
    Handle::ALL.into_iter().find(|&h| {
        let hp = handle_pos(tf, shape, h);
        (p.0 - hp.0).hypot(p.1 - hp.1) <= HANDLE_RADIUS
    })
}

/// Topmost source whose body, grown by the handle radius, contains the pixel point. Slots are
/// drawn in index order, so the highest index is on top.
pub fn hovered_source(tf: &Transform, shapes: &[Option<Shape>], p: Pt) -> Option<usize> {
    shapes
        .iter()
        .enumerate()
        .rev()
        .find(|(_, s)| s.is_some_and(|s| body_contains(tf, &s, p, HANDLE_RADIUS)))
        .map(|(i, _)| i)
}

/// Resolves a pixel point to a handle or a body. Handles are only live for the selected source
/// and the hovered one (the ones that draw them), and win over every body.
pub fn hit_test(
    tf: &Transform,
    shapes: &[Option<Shape>],
    selected: Option<usize>,
    p: Pt,
) -> Option<Hit> {
    let hovered = hovered_source(tf, shapes, p);
    for i in selected.into_iter().chain(hovered) {
        if let Some(h) = shapes
            .get(i)
            .copied()
            .flatten()
            .and_then(|s| handle_at(tf, &s, p))
        {
            return Some(Hit::Handle(i, h));
        }
    }
    shapes
        .iter()
        .enumerate()
        .rev()
        .find(|(_, s)| s.is_some_and(|s| body_contains(tf, &s, p, 0.0)))
        .map(|(i, _)| Hit::Body(i))
}

/// Topmost ME hexagon (approximated by an ellipse) under the pixel point. `centers` are world
/// positions of the enabled listeners.
pub fn hit_me(tf: &Transform, centers: &[Option<Pt>], p: Pt) -> Option<usize> {
    centers
        .iter()
        .enumerate()
        .rev()
        .find(|(_, c)| c.is_some_and(|c| in_ellipse(p, tf.to_screen(c), ME_RADII, 0.0)))
        .map(|(i, _)| i)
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
/// from it along the handle's axis. With a grid the half-extent is a non-zero multiple of it.
pub fn resize(handle: Handle, center: Pt, pointer: Pt, range: Range, grid: Option<f32>) -> f32 {
    let half = if handle.is_horizontal() {
        (pointer.0 - center.0).abs()
    } else {
        (pointer.1 - center.1).abs()
    };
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
        Shape { x, y, w, d }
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

    #[test]
    fn handle_wins_over_body_of_a_higher_source() {
        let t = tf();
        let low = shape(0.0, 8.0, 6.0, 4.0);
        let high = shape(0.0, 8.0, 12.0, 12.0);
        let shapes = [Some(low), Some(high)];
        let p = handle_pos(&t, &low, Handle::Right);
        assert_eq!(
            hit_test(&t, &shapes, Some(0), p),
            Some(Hit::Handle(0, Handle::Right))
        );
    }

    #[test]
    fn unselected_unhovered_handles_do_not_capture_clicks() {
        let t = tf();
        let a = shape(0.0, 8.0, 4.0, 4.0);
        let far = t.to_screen((9.0, 2.0));
        assert_eq!(hit_test(&t, &[Some(a)], Some(0), far), None);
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
        assert_eq!(hit_test(&t, &shapes, None, p), Some(Hit::Body(2)));
    }

    #[test]
    fn empty_space_hits_nothing() {
        let t = tf();
        let shapes = [Some(shape(0.0, 8.0, 2.0, 2.0))];
        assert_eq!(hit_test(&t, &shapes, None, t.to_screen((8.0, 2.0))), None);
    }

    #[test]
    fn resize_is_symmetric_about_the_centre_and_clamped() {
        let c = (1.0, 5.0);
        let r = (0.5, 12.0);
        assert_eq!(resize(Handle::Right, c, (3.0, 5.0), r, None), 4.0);
        assert_eq!(resize(Handle::Left, c, (-1.0, 5.0), r, None), 4.0);
        assert_eq!(resize(Handle::Top, c, (1.0, 6.5), r, None), 3.0);
        assert_eq!(resize(Handle::Bottom, c, (1.0, 5.0), r, None), 0.5);
        assert_eq!(resize(Handle::Right, c, (30.0, 5.0), r, None), 12.0);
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
    fn me_hit_prefers_the_highest_slot() {
        let t = tf();
        let c = Some((0.0, -4.0));
        assert_eq!(hit_me(&t, &[c, c, None], t.to_screen((0.0, -4.0))), Some(1));
        assert_eq!(
            hit_me(&t, &[None, None, None], t.to_screen((0.0, -4.0))),
            None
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
            resize(Handle::Right, (0.0, 0.0), (30.0, 0.0), (0.5, 12.0), g),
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
        assert_eq!(resize(Handle::Right, c, (1.4, 5.0), r, g), 2.0);
        assert_eq!(resize(Handle::Right, c, (1.6, 5.0), r, g), 4.0);
        assert_eq!(resize(Handle::Left, c, (0.0, 5.0), r, g), 2.0);
        assert_eq!(resize(Handle::Top, c, (0.0, 5.1), r, g), 2.0);
        assert_eq!(resize(Handle::Bottom, c, (0.0, 2.4), r, Some(0.25)), 5.0);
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
