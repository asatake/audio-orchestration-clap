//! Stage geometry without any GUI dependency: world/screen transform, hit testing and the
//! arithmetic behind drags and resizes. World units are metres with y growing towards the
//! listeners' facing direction (up on screen); screen units are pixels with y growing downwards.

pub type Pt = (f32, f32);
pub type Range = (f32, f32);

/// Extent shown on the canvas along both axes (m). It matches the parameter ranges plus a margin
/// so that an object placed at the limit is still fully visible.
pub const VIEW: Range = (-17.0, 17.0);

/// Pixel radius of a source or Listener marker in the top view.
pub const MARKER_RADIUS: f32 = 17.0;
/// Half the side of a drawn resize handle, and the pixel radius of its hit area.
pub const HANDLE_HALF: f32 = 4.5;
pub const HANDLE_HIT_RADIUS: f32 = 7.0;
/// Closest a handle sits to its marker's centre: clear of the selection ring around the marker
/// and of the handle's own size.
pub const MIN_HANDLE_DISTANCE: f32 = MARKER_RADIUS + SELECTION_RING_GAP + HANDLE_HALF + 4.0;
/// Pixels between a marker's centre and its rotate handle, in front of it.
pub const ROTATE_DISTANCE: f32 = MIN_HANDLE_DISTANCE + 10.0;
const SELECTION_RING_GAP: f32 = 5.0;
/// Pixels kept between a Listener rotate handle's hit area and its own badge.
const ROTATE_BADGE_GAP: f32 = 2.0;
/// Half size of a Listener's mode badge and the pixels from the marker's edge to its centre.
const BADGE_HALF: Pt = (34.0, 11.0);
const BADGE_DROP: f32 = 18.0;
/// Half width of the compact badge that shows only `L2` when full badges would overlap.
const COMPACT_BADGE_HALF_W: f32 = 15.0;
/// Pixels between a nudged badge and the one it avoids.
const BADGE_NUDGE_GAP: f32 = 2.0;
const MAX_BADGE_NUDGES: usize = 3;
/// Pixel radius of the Listener ring in `horn_mesh::ListenerDims::top_view`.
#[cfg(test)]
pub const LISTENER_RING_RADIUS: f32 = 13.0;
#[cfg(test)]
pub const LISTENER_MARK_HALF_BASE: f32 = 6.0;
/// Distances from the ring's edge to the base and to the tip of the facing mark.
#[cfg(test)]
pub const LISTENER_MARK_BASE: f32 = 3.0;
#[cfg(test)]
pub const LISTENER_MARK_TIP: f32 = 12.0;
/// Gap between the lowest point of the Listener solid and the top of its name.
const LISTENER_NAME_GAP: f32 = 5.0;
/// Height of the 13 px Listener name; the badge sits below it.
pub const LISTENER_NAME_HEIGHT: f32 = 16.0;
/// Font size of the Listener name; `LISTENER_NAME_HEIGHT` is the line height reserved for it.
pub const LISTENER_NAME_FONT: f32 = 13.0;
pub const LISTENER_BADGE_SIZE: Pt = (34.0, 20.0);
const LISTENER_BADGE_GAP: f32 = 4.0;
/// Share of the horn depth taken by the flaring cone; the rest is the straight throat.
pub const HORN_CONE_SHARE: f32 = 0.75;
/// Throat half-width relative to the smaller of the mouth width and twice the depth.
pub const HORN_THROAT_RATIO: f32 = 0.25;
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

fn offset(p: Pt, dir: Pt, dist: f32) -> Pt {
    (p.0 + dir.0 * dist, p.1 + dir.1 * dist)
}

/// Point of a source at local coordinates `(a, b)`: `a` along the width axis towards R, `b` along
/// the back axis towards the throat. World metres in, world metres out.
fn local_to_world(shape: &Shape, a: f32, b: f32) -> Pt {
    let (s, c) = shape.yaw_deg.to_radians().sin_cos();
    (shape.x + c * a + s * b, shape.y - s * a + c * b)
}

/// The horn of a source seen from above, in world coordinates. The convex `hull` encloses
/// everything and serves shadows and framing; the `outline` follows the flare.
#[derive(Clone, Debug, PartialEq)]
pub struct Horn {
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
    let mut outline: Vec<Pt> = steps.iter().map(|&(h, b)| at(-h, b)).collect();
    outline.push(at(-t, shape.d));
    outline.push(at(t, shape.d));
    outline.extend(steps.iter().rev().map(|&(h, b)| at(h, b)));
    Horn {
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

/// Where a resize handle is drawn and grabbed (`pos`) and the point of the object it stands for
/// (`anchor`). They differ when the anchor lies too close to the marker for a handle to be
/// usable: the handle is then pushed out along its axis and a leader line joins the two.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandleSpot {
    pub pos: Pt,
    pub anchor: Pt,
    pub pushed: bool,
}

/// Everything shown for a selected source, in screen pixels: its centre, the three resize
/// handles in `Handle::ALL` order, and the rotate handle in front of the mouth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceHandles {
    pub centre: Pt,
    pub resize: [HandleSpot; 3],
    pub rotate: Pt,
}

/// Screen-space unit vector from the centre towards a handle's true point.
fn handle_axis(yaw_deg: f32, handle: Handle) -> Pt {
    let (width, back) = screen_axes(yaw_deg);
    match handle {
        Handle::Left => (-width.0, -width.1),
        Handle::Right => width,
        Handle::Back => back,
    }
}

pub fn handle_spot(tf: &Transform, shape: &Shape, handle: Handle) -> HandleSpot {
    let anchor = tf.to_screen(match handle {
        Handle::Left => mouth_end(shape, -1.0),
        Handle::Right => mouth_end(shape, 1.0),
        Handle::Back => throat_end(shape),
    });
    let centre = tf.to_screen((shape.x, shape.y));
    let reach = (anchor.0 - centre.0).hypot(anchor.1 - centre.1);
    if reach >= MIN_HANDLE_DISTANCE {
        return HandleSpot {
            pos: anchor,
            anchor,
            pushed: false,
        };
    }
    HandleSpot {
        pos: offset(
            centre,
            handle_axis(shape.yaw_deg, handle),
            MIN_HANDLE_DISTANCE,
        ),
        anchor,
        pushed: true,
    }
}

pub fn handle_pos(tf: &Transform, shape: &Shape, handle: Handle) -> Pt {
    handle_spot(tf, shape, handle).pos
}

/// Screen position of a source's rotate handle: in front of the mouth, on the horn's axis.
pub fn rotate_handle_pos(tf: &Transform, shape: &Shape) -> Pt {
    let c = tf.to_screen((shape.x, shape.y));
    offset(c, screen_axes(shape.yaw_deg).1, -ROTATE_DISTANCE)
}

pub fn source_handles(tf: &Transform, shape: &Shape) -> SourceHandles {
    SourceHandles {
        centre: tf.to_screen((shape.x, shape.y)),
        resize: Handle::ALL.map(|h| handle_spot(tf, shape, h)),
        rotate: rotate_handle_pos(tf, shape),
    }
}

/// Screen position of a Listener's rotate handle, in front of the marker. A selected Listener
/// always has its full badge below it, so facing down would put the handle on the badge and take
/// its clicks; the handle moves out past the badge's reach along the facing direction. The reach
/// varies continuously with yaw, so the handle slides rather than jumps while rotating.
pub fn listener_rotate_handle_pos(centre: Pt, yaw_deg: f32) -> Pt {
    let dir = screen_axes(yaw_deg).1;
    let (min, max) = marker_badge(centre, MARKER_RADIUS);
    let pad = HANDLE_HIT_RADIUS + ROTATE_BADGE_GAP;
    let reach = [
        (min.0 - pad, min.1 - pad),
        (max.0 + pad, min.1 - pad),
        (min.0 - pad, max.1 + pad),
        (max.0 + pad, max.1 + pad),
    ]
    .iter()
    .map(|q| (q.0 - centre.0) * dir.0 + (q.1 - centre.1) * dir.1)
    .fold(f32::MIN, f32::max);
    offset(centre, dir, ROTATE_DISTANCE.max(reach))
}

/// Mode badge `(min, max)` below a marker of `radius` pixels at `centre`. Never rotated; the top
/// and field views share it so that painting and hit testing agree.
pub fn marker_badge(centre: Pt, radius: f32) -> (Pt, Pt) {
    let middle = (centre.0, centre.1 + radius + BADGE_DROP);
    (
        (middle.0 - BADGE_HALF.0, middle.1 - BADGE_HALF.1),
        (middle.0 + BADGE_HALF.0, middle.1 + BADGE_HALF.1),
    )
}

/// A Listener's mode badge as laid out for the frame: its rect, and whether it dropped the mode
/// text to make room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BadgeSlot {
    pub rect: (Pt, Pt),
    pub compact: bool,
}

fn rects_overlap(a: (Pt, Pt), b: (Pt, Pt)) -> bool {
    a.0 .0 < b.1 .0 && b.0 .0 < a.1 .0 && a.0 .1 < b.1 .1 && b.0 .1 < a.1 .1
}

/// Lays out the badge of every Listener given as `(centre, radius)` per slot. The selected
/// Listener goes first and always keeps its full badge; the others, in slot order, shrink to a
/// compact badge and then step down until they clear the badges already placed. Painting and hit
/// testing both use this, so what is drawn is what is hit.
pub fn layout_badges(
    markers: &[Option<(Pt, f32)>],
    selected: Option<usize>,
) -> Vec<Option<BadgeSlot>> {
    let order = selected
        .into_iter()
        .chain((0..markers.len()).filter(|&k| Some(k) != selected));
    let mut slots = vec![None; markers.len()];
    let mut placed: Vec<(Pt, Pt)> = Vec::new();
    for k in order {
        let Some((centre, radius)) = markers.get(k).copied().flatten() else {
            continue;
        };
        let full = marker_badge(centre, radius);
        let slot = if Some(k) == selected || !placed.iter().any(|r| rects_overlap(*r, full)) {
            BadgeSlot {
                rect: full,
                compact: false,
            }
        } else {
            let (min, max) = full;
            let mid = (min.0 + max.0) * 0.5;
            let height = max.1 - min.1;
            let step = height + BADGE_NUDGE_GAP;
            let mut rect = full;
            for n in 0..=MAX_BADGE_NUDGES {
                let dy = n as f32 * step;
                rect = (
                    (mid - COMPACT_BADGE_HALF_W, min.1 + dy),
                    (mid + COMPACT_BADGE_HALF_W, max.1 + dy),
                );
                if !placed.iter().any(|r| rects_overlap(*r, rect)) {
                    break;
                }
            }
            BadgeSlot {
                rect,
                compact: true,
            }
        };
        placed.push(slot.rect);
        slots[k] = Some(slot);
    }
    slots
}

/// Where a Listener's name and mode badge sit in the solid 3D view, in screen pixels. Never
/// rotated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListenerLabels {
    /// Top centre of the name.
    pub name_top: Pt,
    /// Mode badge `(min, max)`.
    pub badge: (Pt, Pt),
}

/// Name and badge stacked under `lowest_y`, the lowest screen y of the Listener solid.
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

pub fn in_rect(p: Pt, rect: (Pt, Pt)) -> bool {
    p.0 >= rect.0 .0 && p.0 <= rect.1 .0 && p.1 >= rect.0 .1 && p.1 <= rect.1 .1
}

fn near(p: Pt, q: Pt, radius: f32) -> bool {
    (p.0 - q.0).hypot(p.1 - q.1) <= radius
}

fn marker_contains(centre: Pt, p: Pt) -> bool {
    near(p, centre, MARKER_RADIUS)
}

/// Handles of the selected object; they are drawn above everything and so are tested first.
fn selected_handle_hit(
    tf: &Transform,
    shapes: &[Option<Shape>],
    listeners: &[Option<ListenerGeom>],
    target: Target,
    p: Pt,
) -> Option<Hit> {
    match target {
        Target::Source(i) => {
            let s = shapes.get(i).copied().flatten()?;
            let handles = source_handles(tf, &s);
            Handle::ALL
                .into_iter()
                .zip(handles.resize)
                .find(|(_, spot)| near(p, spot.pos, HANDLE_HIT_RADIUS))
                .map(|(h, _)| Hit::SourceHandle(i, h))
                .or_else(|| {
                    near(p, handles.rotate, HANDLE_HIT_RADIUS).then_some(Hit::SourceRotate(i))
                })
        }
        Target::Listener(i) => {
            let m = listeners.get(i).copied().flatten()?;
            let handle = listener_rotate_handle_pos(tf.to_screen((m.x, m.y)), m.yaw_deg);
            near(p, handle, HANDLE_HIT_RADIUS).then_some(Hit::ListenerRotate(i))
        }
    }
}

/// Badge layout of the Top view's Listeners.
pub fn top_badges(
    tf: &Transform,
    listeners: &[Option<ListenerGeom>],
    selected: Option<Target>,
) -> Vec<Option<BadgeSlot>> {
    let markers: Vec<_> = listeners
        .iter()
        .map(|m| m.map(|m| (tf.to_screen((m.x, m.y)), MARKER_RADIUS)))
        .collect();
    let selected = match selected {
        Some(Target::Listener(k)) => Some(k),
        _ => None,
    };
    layout_badges(&markers, selected)
}

fn listener_hit(
    tf: &Transform,
    m: &ListenerGeom,
    badge: Option<BadgeSlot>,
    i: usize,
    p: Pt,
) -> Option<Hit> {
    let c = tf.to_screen((m.x, m.y));
    if badge.is_some_and(|b| in_rect(p, b.rect)) {
        Some(Hit::ListenerBadge(i))
    } else {
        marker_contains(c, p).then_some(Hit::Listener(i))
    }
}

/// Resolves a pixel point to what a press there would grab, in the order things are drawn from
/// the top: the selected object's handles, then Listeners (marker and badge, higher indices
/// first), then sources (higher indices first). A region only answers where it is drawn.
pub fn hit_test(
    tf: &Transform,
    shapes: &[Option<Shape>],
    listeners: &[Option<ListenerGeom>],
    selected: Option<Target>,
    p: Pt,
) -> Option<Hit> {
    let badges = top_badges(tf, listeners, selected);
    selected
        .and_then(|t| selected_handle_hit(tf, shapes, listeners, t, p))
        .or_else(|| {
            listeners
                .iter()
                .enumerate()
                .rev()
                .find_map(|(i, m)| listener_hit(tf, &(*m)?, badges[i], i, p))
        })
        .or_else(|| {
            shapes.iter().enumerate().rev().find_map(|(i, s)| {
                let s = (*s)?;
                marker_contains(tf.to_screen((s.x, s.y)), p).then_some(Hit::Source(i))
            })
        })
}

/// Angle (degrees, clockwise from +y) of `pointer` seen from `centre`, both world.
fn pointer_angle(centre: Pt, pointer: Pt) -> f32 {
    (pointer.0 - centre.0)
        .atan2(pointer.1 - centre.1)
        .to_degrees()
}

/// Yaw that makes the front axis at `centre` point at `pointer`, snapped to multiples of
/// `step_deg` when given.
pub fn yaw_from_pointer(centre: Pt, pointer: Pt, step_deg: Option<f32>) -> f32 {
    yaw_from_pointer_grabbed(centre, pointer, 0.0, step_deg)
}

/// Yaw that makes a source's mouth, which faces away from its back axis, point at `pointer`.
/// The snap applies to the final yaw so that snapped values stay multiples of the step.
pub fn mouth_yaw_from_pointer(centre: Pt, pointer: Pt, step_deg: Option<f32>) -> f32 {
    mouth_yaw_from_pointer_grabbed(centre, pointer, 0.0, step_deg)
}

/// Like `yaw_from_pointer`, for a handle grabbed `grab_deg` away from the pointer's exact angle.
pub fn yaw_from_pointer_grabbed(
    centre: Pt,
    pointer: Pt,
    grab_deg: f32,
    step_deg: Option<f32>,
) -> f32 {
    let deg = pointer_angle(centre, pointer) - grab_deg;
    wrap_deg(step_deg.map_or(deg, |s| (deg / s).round() * s))
}

/// Like `mouth_yaw_from_pointer`, for a handle grabbed `grab_deg` away from the pointer's angle.
pub fn mouth_yaw_from_pointer_grabbed(
    centre: Pt,
    pointer: Pt,
    grab_deg: f32,
    step_deg: Option<f32>,
) -> f32 {
    yaw_from_pointer_grabbed(centre, pointer, grab_deg - 180.0, step_deg)
}

/// How far the pointer's yaw at a press differs from the current yaw, so that the drag starts
/// from the current value even when the handle sits off the exact axis.
pub fn yaw_grab(centre: Pt, press: Pt, current_yaw_deg: f32, mouth: bool) -> f32 {
    let raw = if mouth {
        mouth_yaw_from_pointer(centre, press, None)
    } else {
        yaw_from_pointer(centre, press, None)
    };
    wrap_deg(raw - current_yaw_deg)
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

/// Selectable grid spacings (m). The persisted setting is an index into this table.
pub const GRID_SPACINGS: [f32; 4] = [0.25, 0.5, 1.0, 2.0];
pub const DEFAULT_GRID_INDEX: usize = 1;
/// Grid lines closer than this many pixels are merged into coarser ones.
pub const MIN_GRID_PIXELS: f32 = 4.0;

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

/// The quantity a handle drag controls, read straight off the pointer: twice the distance from
/// the centre along the width axis for the width, the distance along the back axis for the depth.
fn pointer_size(handle: Handle, center: Pt, pointer: Pt, yaw_deg: f32) -> f32 {
    let (s, c) = yaw_deg.to_radians().sin_cos();
    let axis = if handle.is_horizontal() {
        (c, -s)
    } else {
        (s, c)
    };
    let along = (pointer.0 - center.0) * axis.0 + (pointer.1 - center.1) * axis.1;
    if handle.is_horizontal() {
        2.0 * along.abs()
    } else {
        along
    }
}

/// How far the pointer's reading at a press differs from the current size. A handle that was
/// pushed away from its true spot, or grabbed off-centre, would otherwise make the size jump.
pub fn resize_grab(handle: Handle, center: Pt, press: Pt, yaw_deg: f32, current: f32) -> f32 {
    pointer_size(handle, center, press, yaw_deg) - current
}

/// New size (m) for a handle drag whose press was `grab` away from the current size (see
/// `resize_grab`). The width is symmetric about the centre, so twice the pointer's distance from
/// it along the width axis; with a grid the half-width is a non-zero multiple of it. The depth is
/// the pointer's distance along the back axis, not doubled, because the mouth line passes through
/// the centre; with a grid it is a non-zero multiple of it, and a pointer in front of the mouth
/// gives the minimum.
pub fn resize_grabbed(
    handle: Handle,
    center: Pt,
    pointer: Pt,
    yaw_deg: f32,
    grab: f32,
    range: Range,
    grid: Option<f32>,
) -> f32 {
    let size = pointer_size(handle, center, pointer, yaw_deg) - grab;
    if handle.is_horizontal() {
        let half = size * 0.5;
        let half = grid.map_or(half, |g| snap(half, g).max(g));
        clamp(2.0 * half, range)
    } else {
        let depth = grid.map_or(size, |g| snap(size, g).max(g));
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

    fn resize(
        handle: Handle,
        center: Pt,
        pointer: Pt,
        yaw_deg: f32,
        range: Range,
        grid: Option<f32>,
    ) -> f32 {
        resize_grabbed(handle, center, pointer, yaw_deg, 0.0, range, grid)
    }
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
    fn selected_source_handle_is_hit_among_other_sources() {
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
    fn unselected_source_handles_do_not_capture_clicks() {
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

    fn badge_centre(t: &Transform, x: f32, y: f32) -> Pt {
        let (min, max) = marker_badge(t.to_screen((x, y)), MARKER_RADIUS);
        ((min.0 + max.0) * 0.5, (min.1 + max.1) * 0.5)
    }

    fn crowded_listeners() -> [Option<ListenerGeom>; 3] {
        [-2.0, 0.0, 2.0].map(|x| {
            Some(ListenerGeom {
                x,
                y: -4.0,
                yaw_deg: 0.0,
            })
        })
    }

    fn tight_transform() -> Transform {
        // 30 px per metre puts neighbouring Listeners 60 px apart, closer than a full badge.
        Transform::fit((0.0, 0.0, 340.0, 340.0))
    }

    #[test]
    fn overlapping_badges_are_compacted_and_never_overlap() {
        let t = tight_transform();
        let listeners = crowded_listeners();
        let slots = top_badges(&t, &listeners, None);
        let slots: Vec<_> = slots.into_iter().flatten().collect();
        assert!(!slots[0].compact);
        assert!(slots[1].compact && slots[2].compact);
        for (i, a) in slots.iter().enumerate() {
            for b in &slots[i + 1..] {
                assert!(!rects_overlap(a.rect, b.rect), "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn a_compact_badge_steps_down_when_it_still_collides() {
        let at = |x: f32| Some(((x, 0.0), 14.0));
        let slots = layout_badges(&[at(0.0), at(5.0), at(10.0)], None);
        let [a, b, c] = [0, 1, 2].map(|k| slots[k].unwrap());
        assert!(b.compact && c.compact);
        assert!(b.rect.0 .1 > a.rect.0 .1 && c.rect.0 .1 > b.rect.0 .1);
        assert!(!rects_overlap(b.rect, c.rect));
    }

    #[test]
    fn the_selected_listener_keeps_its_full_badge() {
        let t = tight_transform();
        let listeners = crowded_listeners();
        let slots = top_badges(&t, &listeners, Some(Target::Listener(2)));
        assert!(!slots[2].unwrap().compact);
        assert!(slots[0].unwrap().compact && slots[1].unwrap().compact);
        for k in [0, 1] {
            assert!(!rects_overlap(
                slots[2].unwrap().rect,
                slots[k].unwrap().rect
            ));
        }
    }

    #[test]
    fn the_hit_rect_of_a_badge_is_the_drawn_rect() {
        let t = tight_transform();
        let listeners = crowded_listeners();
        for selected in [None, Some(Target::Listener(1))] {
            let slots = top_badges(&t, &listeners, selected);
            for (k, slot) in slots.iter().enumerate() {
                let (min, max) = slot.unwrap().rect;
                let inside = ((min.0 + max.0) * 0.5, (min.1 + max.1) * 0.5);
                assert_eq!(
                    hit_test(&t, &[], &listeners, selected, inside),
                    Some(Hit::ListenerBadge(k))
                );
                let outside = (max.0 + 1.0, max.1 + 1.0);
                assert!(!matches!(
                    hit_test(&t, &[], &listeners, selected, outside),
                    Some(Hit::ListenerBadge(j)) if j == k
                ));
            }
        }
    }

    #[test]
    fn badge_is_hit_even_when_nothing_is_selected() {
        let t = tf();
        let listeners = [listener(0.0, -4.0, 0.0)];
        let p = badge_centre(&t, 0.0, -4.0);
        assert_eq!(
            hit_test(&t, &[], &listeners, None, p),
            Some(Hit::ListenerBadge(0))
        );
        let (min, max) = marker_badge(t.to_screen((0.0, -4.0)), MARKER_RADIUS);
        assert_eq!(
            hit_test(&t, &[], &listeners, None, (max.0 + 1.0, max.1 + 1.0)),
            None
        );
        assert_eq!(
            hit_test(&t, &[], &listeners, None, (min.0 + 0.5, min.1 + 0.5)),
            Some(Hit::ListenerBadge(0))
        );
    }
    #[test]
    fn badge_wins_over_a_source_marker_beneath_it() {
        let t = tf();
        let listeners = [listener(0.0, -4.0, 0.0)];
        let p = badge_centre(&t, 0.0, -4.0);
        let under = t.to_world(p);
        let shapes = [Some(shape(under.0, under.1, 2.0, 2.0))];
        assert_eq!(
            hit_test(&t, &shapes, &listeners, None, p),
            Some(Hit::ListenerBadge(0))
        );
        assert_eq!(
            hit_test(&t, &shapes, &[None], None, p),
            Some(Hit::Source(0))
        );
    }
    #[test]
    fn source_rotate_handle_is_live_only_when_its_source_is_selected() {
        let t = tf();
        let s = shape(0.0, 8.0, 4.0, 4.0);
        let shapes = [Some(s), Some(shape(8.0, 0.0, 2.0, 2.0))];
        let p = rotate_handle_pos(&t, &s);
        assert_eq!(
            hit_test(&t, &shapes, &[], Some(Target::Source(0)), p),
            Some(Hit::SourceRotate(0))
        );
        assert_eq!(hit_test(&t, &shapes, &[], Some(Target::Source(1)), p), None);
        assert_eq!(hit_test(&t, &shapes, &[], None, p), None);
        let beyond = (p.0, p.1 + 3.0 * HANDLE_HIT_RADIUS);
        assert_eq!(
            hit_test(&t, &shapes, &[], Some(Target::Source(0)), beyond),
            None
        );
    }
    #[test]
    fn the_hidden_horn_does_not_capture_clicks() {
        let t = tf();
        let upright = shape(0.0, 8.0, 6.0, 4.0);
        let turned = rotated(0.0, 8.0, 6.0, 4.0, 90.0);
        for s in [upright, turned] {
            let shapes = [Some(s)];
            // Halfway to the mouth ends and the throat lie outside the marker.
            for end in [mouth_end(&s, -1.0), mouth_end(&s, 1.0), throat_end(&s)] {
                let p = t.to_screen(((end.0 + s.x) * 0.5, (end.1 + s.y) * 0.5));
                let c = t.to_screen((s.x, s.y));
                assert!((p.0 - c.0).hypot(p.1 - c.1) > MARKER_RADIUS);
                assert_eq!(hit_test(&t, &shapes, &[], None, p), None);
            }
        }
    }

    #[test]
    fn the_marker_is_hit_exactly_where_it_is_drawn() {
        let t = tf();
        let shapes = [Some(shape(1.0, 6.0, 6.0, 4.0))];
        let c = t.to_screen((1.0, 6.0));
        assert_eq!(hit_test(&t, &shapes, &[], None, c), Some(Hit::Source(0)));
        let inside = (c.0 + MARKER_RADIUS - 0.5, c.1);
        let outside = (c.0 + MARKER_RADIUS + 0.5, c.1);
        assert_eq!(
            hit_test(&t, &shapes, &[], None, inside),
            Some(Hit::Source(0))
        );
        assert_eq!(hit_test(&t, &shapes, &[], None, outside), None);
    }

    #[test]
    fn selected_handles_beat_the_markers_they_overlap() {
        let t = tf();
        let a = shape(0.0, 8.0, 0.5, 0.5);
        for (handle_at, hit) in [
            (rotate_handle_pos(&t, &a), Hit::SourceRotate(0)),
            (
                handle_pos(&t, &a, Handle::Back),
                Hit::SourceHandle(0, Handle::Back),
            ),
            (
                handle_pos(&t, &a, Handle::Left),
                Hit::SourceHandle(0, Handle::Left),
            ),
        ] {
            let under = t.to_world(handle_at);
            let shapes = [Some(a), Some(shape(under.0, under.1, 2.0, 2.0))];
            assert_eq!(
                hit_test(&t, &shapes, &[], None, handle_at),
                Some(Hit::Source(1))
            );
            assert_eq!(
                hit_test(&t, &shapes, &[], Some(Target::Source(0)), handle_at),
                Some(hit)
            );
        }
    }

    #[test]
    fn selected_handles_beat_a_listener_badge() {
        let t = tf();
        let a = shape(0.0, 8.0, 0.5, 0.5);
        let on = handle_pos(&t, &a, Handle::Right);
        let w = t.to_world(on);
        // Put a Listener whose badge centre is exactly on the handle.
        let (min, max) = marker_badge((0.0, 0.0), MARKER_RADIUS);
        let drop = (min.1 + max.1) * 0.5;
        let listeners = [listener(w.0, w.1 + drop / t.length(1.0), 0.0)];
        assert_eq!(
            hit_test(&t, &[Some(a)], &listeners, None, on),
            Some(Hit::ListenerBadge(0))
        );
        assert_eq!(
            hit_test(&t, &[Some(a)], &listeners, Some(Target::Source(0)), on),
            Some(Hit::SourceHandle(0, Handle::Right))
        );
    }
    #[test]
    fn listener_rotate_handle_is_live_only_when_its_listener_is_selected() {
        let t = tf();
        let listeners = [listener(0.0, -4.0, 0.0), listener(8.0, 0.0, 0.0)];
        let p = listener_rotate_handle_pos(t.to_screen((0.0, -4.0)), 0.0);
        assert_eq!(
            hit_test(&t, &[], &listeners, Some(Target::Listener(0)), p),
            Some(Hit::ListenerRotate(0))
        );
        assert_eq!(
            hit_test(&t, &[], &listeners, Some(Target::Listener(1)), p),
            None
        );
        assert_eq!(hit_test(&t, &[], &listeners, None, p), None);
        let far = (p.0, p.1 - 3.0 * HANDLE_HIT_RADIUS);
        assert_eq!(
            hit_test(&t, &[], &listeners, Some(Target::Listener(0)), far),
            None
        );
    }
    #[test]
    fn listeners_cover_sources_and_higher_indices_cover_lower_ones() {
        let t = tf();
        let shapes = [
            Some(shape(0.0, 0.0, 8.0, 8.0)),
            Some(shape(0.0, 0.0, 8.0, 8.0)),
        ];
        let p = t.to_screen((0.0, 0.0));
        assert_eq!(hit_test(&t, &shapes, &[], None, p), Some(Hit::Source(1)));
        assert_eq!(
            hit_test(&t, &shapes, &[listener(0.0, 0.0, 0.0)], None, p),
            Some(Hit::Listener(0))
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
    fn horn_outline_flares_from_the_throat_to_the_mouth() {
        let s = rotated(0.0, 0.0, 6.0, 4.0, 0.0);
        let h = horn(&s);
        let t = 0.25 * 6.0f32.min(8.0);
        assert!(approx_pt(h.hull[2], (t, 4.0)));
        assert!(approx_pt(h.hull[3], (-t, 4.0)));
        // The outline starts at L, ends at R and narrows monotonically towards the throat.
        assert_eq!(h.outline.first(), Some(&(-3.0, 0.0)));
        assert_eq!(h.outline.last(), Some(&(3.0, 0.0)));
        assert_eq!(h.outline.len(), 12);
        let left: Vec<Pt> = h.outline[..5].to_vec();
        assert!(left.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1));
        assert!(approx_pt(left[4], (-t, 3.0)));
        // A shallow horn keeps the throat narrow relative to its depth.
        let flat = horn(&rotated(0.0, 0.0, 6.0, 0.5, 0.0));
        assert!(approx_pt(flat.hull[2], (0.25, 0.5)));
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
            assert!(approx((r.0 - c.0).hypot(r.1 - c.1), ROTATE_DISTANCE));
            // The handle is on the side opposite to the throat.
            let back = handle_pos(&t, &s, Handle::Back);
            let dot = (r.0 - c.0) * (back.0 - c.0) + (r.1 - c.1) * (back.1 - c.1);
            assert!(dot < 0.0);
        }
        let s = rotated(0.0, 0.0, 4.0, 3.0, 0.0);
        let c = t.to_screen((0.0, 0.0));
        let r = rotate_handle_pos(&t, &s);
        assert!(approx(r.0, c.0) && approx(r.1 - c.1, ROTATE_DISTANCE));
    }
    #[test]
    fn listener_direction_follows_yaw_on_screen() {
        let t = tf();
        let c = t.to_screen((0.0, -4.0));
        let east = listener_rotate_handle_pos(c, 90.0);
        assert!(east.0 > c.0 && approx(east.1, c.1));
        let north = listener_rotate_handle_pos(c, 0.0);
        assert!(north.1 < c.1 && approx(north.0, c.0));
        assert!(approx(c.1 - north.1, ROTATE_DISTANCE));
        let south = listener_rotate_handle_pos(c, 180.0);
        let (_, badge_max) = marker_badge(c, MARKER_RADIUS);
        assert!(approx(south.0, c.0));
        assert!(approx(
            south.1,
            badge_max.1 + HANDLE_HIT_RADIUS + ROTATE_BADGE_GAP
        ));
    }

    #[test]
    fn a_listener_facing_down_keeps_its_badge_clickable() {
        let t = tf();
        let listeners = [listener(0.0, -4.0, 180.0)];
        let c = t.to_screen((0.0, -4.0));
        let (min, max) = marker_badge(c, MARKER_RADIUS);
        let badge_centre = ((min.0 + max.0) * 0.5, (min.1 + max.1) * 0.5);
        let selected = Some(Target::Listener(0));
        assert_eq!(
            hit_test(&t, &[], &listeners, selected, badge_centre),
            Some(Hit::ListenerBadge(0))
        );
        let handle = listener_rotate_handle_pos(c, 180.0);
        assert_eq!(
            hit_test(&t, &[], &listeners, selected, handle),
            Some(Hit::ListenerRotate(0))
        );
    }

    #[test]
    fn the_listener_rotate_handle_never_covers_its_badge_and_slides_with_yaw() {
        let c = (300.0, 200.0);
        let (min, max) = marker_badge(c, MARKER_RADIUS);
        let mut prev = listener_rotate_handle_pos(c, 0.0);
        for step in 1..=720 {
            let yaw = step as f32 * 0.5;
            let h = listener_rotate_handle_pos(c, yaw);
            let dx = (min.0 - h.0).max(0.0).max(h.0 - max.0);
            let dy = (min.1 - h.1).max(0.0).max(h.1 - max.1);
            assert!(
                dx.hypot(dy) > HANDLE_HIT_RADIUS,
                "handle overlaps the badge at yaw {yaw}"
            );
            assert!((h.0 - c.0).hypot(h.1 - c.1) >= ROTATE_DISTANCE - 1e-3);
            assert!(
                (h.0 - prev.0).hypot(h.1 - prev.1) < 2.0,
                "handle jumps at yaw {yaw}"
            );
            prev = h;
        }
    }
    #[test]
    fn listener_labels_stack_below_the_lowest_point_of_the_solid() {
        let c = (100.0, 200.0);
        let labels = listener_labels(c.0, c.1 + 30.0, LISTENER_NAME_HEIGHT);
        assert!(approx(labels.name_top.0, c.0));
        assert!(approx(labels.name_top.1, c.1 + 30.0 + 5.0));
        let (min, max) = labels.badge;
        assert!(approx(max.0 - min.0, 34.0) && approx(max.1 - min.1, 20.0));
        assert!(approx((min.0 + max.0) * 0.5, c.0));
        assert!(approx(
            min.1,
            labels.name_top.1 + LISTENER_NAME_HEIGHT + 4.0
        ));
    }

    #[test]
    fn marker_badge_hangs_below_the_marker_and_stays_upright() {
        let c = (100.0, 200.0);
        let (min, max) = marker_badge(c, MARKER_RADIUS);
        assert!(approx((min.0 + max.0) * 0.5, c.0));
        assert!(approx(max.0 - min.0, 2.0 * BADGE_HALF.0));
        assert!(approx(max.1 - min.1, 2.0 * BADGE_HALF.1));
        assert!(min.1 > c.1 + MARKER_RADIUS);
    }
    #[test]
    fn listener_marker_is_hit_exactly_where_it_is_drawn() {
        let t = tf();
        let listeners = [listener(0.0, -4.0, 0.0)];
        let c = t.to_screen((0.0, -4.0));
        assert_eq!(
            hit_test(&t, &[], &listeners, None, (c.0 + MARKER_RADIUS - 0.5, c.1)),
            Some(Hit::Listener(0))
        );
        assert_eq!(
            hit_test(&t, &[], &listeners, None, (c.0 + MARKER_RADIUS + 0.5, c.1)),
            None
        );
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

    #[test]
    fn a_handle_too_close_to_the_marker_is_pushed_out_along_its_axis() {
        let t = tf();
        let s = rotated(0.0, 8.0, 1.0, 0.5, 30.0);
        let c = t.to_screen((0.0, 8.0));
        for handle in Handle::ALL {
            let spot = handle_spot(&t, &s, handle);
            assert!(spot.pushed);
            let d = (spot.pos.0 - c.0).hypot(spot.pos.1 - c.1);
            assert!(approx(d, MIN_HANDLE_DISTANCE));
            let axis = handle_axis(30.0, handle);
            assert!(approx_pt(
                spot.pos,
                (
                    c.0 + axis.0 * MIN_HANDLE_DISTANCE,
                    c.1 + axis.1 * MIN_HANDLE_DISTANCE
                )
            ));
            let reach = (spot.anchor.0 - c.0).hypot(spot.anchor.1 - c.1);
            assert!(reach < MIN_HANDLE_DISTANCE);
        }
    }

    #[test]
    fn a_handle_far_enough_out_stays_on_its_true_point() {
        let t = tf();
        let s = rotated(0.0, 8.0, 6.0, 4.0, 0.0);
        let spots = source_handles(&t, &s).resize;
        assert!(spots
            .iter()
            .all(|spot| !spot.pushed && spot.pos == spot.anchor));
        let left = spots[0].pos;
        assert!(approx(t.to_screen((0.0, 8.0)).0 - left.0, t.length(3.0)));
    }

    #[test]
    fn pushed_handles_are_grabbed_where_they_are_drawn() {
        let t = tf();
        let s = rotated(0.0, 8.0, 1.0, 0.5, 0.0);
        let shapes = [Some(s)];
        let spot = handle_spot(&t, &s, Handle::Right);
        assert!(spot.pushed);
        assert_eq!(
            hit_test(&t, &shapes, &[], Some(Target::Source(0)), spot.pos),
            Some(Hit::SourceHandle(0, Handle::Right))
        );
        assert_eq!(
            hit_test(&t, &shapes, &[], Some(Target::Source(0)), spot.anchor),
            Some(Hit::Source(0))
        );
    }

    #[test]
    fn pressing_a_pushed_handle_does_not_change_the_size() {
        let t = tf();
        let range = (0.5, 12.0);
        for yaw in [0.0, 30.0, 90.0, -120.0] {
            for (w, d) in [(1.0, 0.5), (6.0, 4.0), (0.6, 9.0)] {
                let s = rotated(1.0, 6.0, w, d, yaw);
                let centre = (s.x, s.y);
                for handle in Handle::ALL {
                    let current = if handle.is_horizontal() { w } else { d };
                    let press = t.to_world(handle_spot(&t, &s, handle).pos);
                    let grab = resize_grab(handle, centre, press, yaw, current);
                    // Held still, and with the pointer 2 m further along, the size moves by 2 m.
                    let held = resize_grabbed(handle, centre, press, yaw, grab, range, None);
                    assert!(
                        approx(held, current),
                        "{handle:?} yaw {yaw}: {held} vs {current}"
                    );
                    let axis = handle_axis(yaw, handle);
                    let moved = (press.0 + axis.0 * 2.0, press.1 - axis.1 * 2.0);
                    let grown = resize_grabbed(handle, centre, moved, yaw, grab, range, None);
                    let expected = if handle.is_horizontal() {
                        current + 4.0
                    } else {
                        current + 2.0
                    };
                    assert!(approx(grown, expected.min(range.1)), "{handle:?}: {grown}");
                }
            }
        }
    }

    #[test]
    fn pressing_the_rotate_handle_off_axis_does_not_change_the_yaw() {
        let t = tf();
        let centre = (1.0, 6.0);
        for yaw in [0.0, 37.0, -140.0] {
            let s = rotated(centre.0, centre.1, 4.0, 3.0, yaw);
            let off = (4.0, -3.0);
            let r = rotate_handle_pos(&t, &s);
            let press = t.to_world((r.0 + off.0, r.1 + off.1));
            let grab = yaw_grab(centre, press, yaw, true);
            assert!(grab.abs() > 1.0);
            assert!(approx(
                mouth_yaw_from_pointer_grabbed(centre, press, grab, None),
                yaw
            ));
            let l = listener(centre.0, centre.1, yaw).unwrap();
            let lr = listener_rotate_handle_pos(t.to_screen((l.x, l.y)), yaw);
            let lpress = t.to_world((lr.0 + off.0, lr.1 + off.1));
            let lgrab = yaw_grab(centre, lpress, yaw, false);
            assert!(approx(
                yaw_from_pointer_grabbed(centre, lpress, lgrab, None),
                yaw
            ));
        }
    }

    #[test]
    fn grabbed_resize_still_snaps_the_resulting_size() {
        let c = (0.0, 5.0);
        let r = (0.5, 12.0);
        // The press read 0.3 m more than the size: the half-extent 2.3 - 0.15 snaps to 2.
        let got = resize_grabbed(Handle::Right, c, (2.3, 5.0), 0.0, 0.3, r, Some(1.0));
        assert!(approx(got, 4.0));
        let depth = resize_grabbed(Handle::Back, c, (0.0, 8.4), 0.0, 0.6, r, Some(1.0));
        assert!(approx(depth, 3.0));
    }
}
