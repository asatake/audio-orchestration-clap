//! Screen-space markers anchored in world space. Distance rings measure from the
//! stage origin. The short fans indicate yaw only, never gain or acoustic range.
use super::*;
use crate::stage_view::{CANVAS, LISTENER, SOURCE};
use egui::{vec2, Align2, FontId, Painter, Vec2};
use std::f32::consts::TAU;

fn radius(depth: f32, proj: &Projection) -> f32 {
    (0.58 / proj.metres_per_pixel(depth)).clamp(12., 19.)
}

// Use the same projection, depth ordering and pointer code as the solid view,
// but pick only the visible marker instead of an invisible horn or torus.
pub(super) fn items(
    proj: &Projection,
    sources: &[Option<geom::Shape>],
    listeners: &[Option<geom::ListenerGeom>],
    sz: &[f32],
    lz: &[f32],
) -> Vec<Item> {
    let mut items = Vec::new();
    let mut add = |target, x, y, z| {
        let Some((centre, depth)) = proj.project([x, y, z]) else {
            return;
        };
        let r = radius(depth, proj);
        let body = (0..32)
            .map(|i| pt(pos(centre) + Vec2::angled(TAU * i as f32 / 32.) * r))
            .collect();
        let badge = matches!(target, Target::Listener(_)).then(|| {
            let c = pos(centre) + vec2(0., r + 18.);
            (pt(c - vec2(34., 11.)), pt(c + vec2(34., 11.)))
        });
        let stem = if z == 0. {
            None
        } else {
            proj.clip_segment([x, y, z], [x, y, 0.])
        };
        items.push(Item {
            target,
            centre,
            depth,
            z,
            body,
            badge,
            stem,
            shadow: vec![],
            faces: vec![],
            mouth: vec![],
            number_at: None,
            letters_at: None,
            hole: vec![],
            name_top: None,
        });
    };
    for (i, s) in sources.iter().enumerate() {
        if let Some(s) = s {
            add(Target::Source(i), s.x, s.y, sz[i]);
        }
    }
    for (i, l) in listeners.iter().enumerate() {
        if let Some(l) = l {
            add(Target::Listener(i), l.x, l.y, lz[i]);
        }
    }
    items.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    items
}

fn tint(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

// Radial falloff in a single mesh, without a stack of translucent circles.
fn glow(p: &Painter, c: Pos2, size: Vec2, color: Color32, alpha: u8) {
    let mut m = egui::epaint::Mesh::default();
    m.colored_vertex(c, tint(color, alpha));
    for (j, (r, a)) in [(0.36, 0.58), (0.68, 0.15), (1., 0.)]
        .into_iter()
        .enumerate()
    {
        for i in 0..64 {
            m.colored_vertex(
                c + Vec2::angled(i as f32 * TAU / 64.) * size * r,
                tint(color, (a * alpha as f32) as u8),
            );
            let k = 1 + j as u32 * 64 + i;
            let next = 1 + j as u32 * 64 + (i + 1) % 64;
            if j == 0 {
                m.add_triangle(0, k, next);
            } else {
                m.add_triangle(k - 64, k, next);
                m.add_triangle(k - 64, next, next - 64);
            }
        }
    }
    p.add(egui::Shape::mesh(m));
}

fn floor(p: &Painter, proj: &Projection) {
    let rect = p.clip_rect();
    let ink = Color32::from_rgb(152, 189, 218);
    p.rect_filled(rect, 0., Color32::from_rgb(11, 15, 22));
    glow(
        p,
        rect.center(),
        rect.size() * vec2(0.69, 0.74),
        Color32::from_rgb(47, 68, 89),
        145,
    );
    let at = |r: f32, a: f32| {
        proj.project([a.cos() * r, a.sin() * r, 0.])
            .map(|(q, _)| pos(q))
    };
    for r in [2., 4., 6., 8., 10., 12., 14., 16.] {
        let major = r % 4. == 0.;
        let alpha = if major { 65. - r * 2.5 } else { 32. - r * 1.5 };
        let mut arc = Vec::new();
        for i in 0..=192 {
            if let Some(q) = at(r, TAU * i as f32 / 192.) {
                arc.push(q);
            } else if arc.len() > 1 {
                p.add(egui::Shape::line(
                    std::mem::take(&mut arc),
                    Stroke::new(1., tint(ink, alpha as u8)),
                ));
            }
        }
        if arc.len() > 1 {
            p.add(egui::Shape::line(
                arc,
                Stroke::new(1., tint(ink, alpha as u8)),
            ));
        }
        if major {
            for i in 0..72 {
                let angle = TAU * i as f32 / 72.;
                let len = if i % 6 == 0 { 0.26 } else { 0.09 };
                if let (Some(a), Some(b)) = (at(r, angle), at(r - len, angle)) {
                    p.line_segment([a, b], Stroke::new(1., tint(ink, (alpha * 1.7) as u8)));
                }
            }
        }
    }
    for i in 0..4 {
        let a = TAU * i as f32 / 4.;
        for n in 1..32 {
            if let Some(q) = at(n as f32 * 0.5, a) {
                p.circle_filled(
                    q,
                    if n % 2 == 0 { 1.25 } else { 0.7 },
                    tint(ink, 105 - 2 * n),
                );
            }
        }
    }
    let c = rect.center();
    for d in [vec2(5., 0.), vec2(0., 5.)] {
        p.line_segment([c - d, c + d], Stroke::new(1., tint(ink, 180)));
    }
    // Use the horizontal camera axis so distance labels remain legible during orbit.
    let eye = proj.eye();
    let az = eye[0].atan2(-eye[1]);
    for r in [4., 8., 12., 16.] {
        if let Some(q) = at(r, az + TAU * 0.5) {
            if rect.shrink(22.).contains(q) {
                p.text(
                    q + vec2(0., -11.),
                    Align2::CENTER_CENTER,
                    format!("{r:.0} m"),
                    FontId::monospace(11.),
                    tint(ink, 175),
                );
            }
        }
    }
}

fn guide(p: &Painter, proj: &Projection, item: &Item, params: &StageParams, active: bool) {
    let (x, y, yaw, color) = match item.target {
        Target::Source(i) => {
            let s = &params.sources[i];
            (s.x.value(), s.y.value(), s.yaw.value() + 180., SOURCE)
        }
        Target::Listener(i) => {
            let l = &params.listeners[i];
            (l.x.value(), l.y.value(), l.yaw.value(), LISTENER)
        }
    };
    let c = pos(item.centre);
    if let Some((a, b)) = item.stem {
        let foot = pos(b);
        if p.clip_rect().expand(25.).contains(foot)
            && c.distance(foot) > radius(item.depth, proj) + 4.
        {
            glow(p, foot, vec2(30., 13.), color, 45);
            p.circle_stroke(foot, 5.3, Stroke::new(1., tint(color, 120)));
            p.circle_filled(foot, 2.3, color);
        }
        p.line_segment([pos(a), foot], Stroke::new(1., tint(color, 165)));
    }
    let extent = (proj.metres_per_pixel(item.depth) * 100.).clamp(1.4, 4.5);
    let mut mesh = egui::epaint::Mesh::default();
    let mut rim = vec![];
    for j in 0..=5 {
        let t = j as f32 / 5.;
        for i in 0..=32 {
            let u = i as f32 / 16. - 1.;
            let a = yaw.to_radians() + u * 0.55;
            let d = extent * t;
            let Some((q, _)) = proj.project([x + d * a.sin(), y + d * a.cos(), item.z]) else {
                return;
            };
            let alpha = (1. - t) * (1. - u * u * 0.82) * if active { 140. } else { 83. };
            mesh.colored_vertex(pos(q), tint(color, alpha as u8));
            if j == 4 {
                rim.push(pos(q));
            }
            let k = j * 33 + i;
            if i > 0 && j > 0 {
                mesh.add_triangle(k - 34, k - 1, k);
                mesh.add_triangle(k - 34, k, k - 33);
            }
        }
    }
    p.add(egui::Shape::mesh(mesh));
    p.add(egui::Shape::line(
        rim,
        Stroke::new(1.2, tint(color, if active { 175 } else { 92 })),
    ));
    glow(
        p,
        c,
        Vec2::splat(if active { 56. } else { 40. }),
        color,
        if active { 63 } else { 35 },
    );
}

pub(super) fn paint(
    p: &Painter,
    proj: &Projection,
    items: &[Item],
    params: &StageParams,
    state: &SceneState,
) {
    floor(p, proj);
    for item in items {
        guide(p, proj, item, params, state.selected == Some(item.target));
    }
    for item in items {
        let c = pos(item.centre);
        let r = radius(item.depth, proj);
        let active = state.selected == Some(item.target);
        let hover = state.hovered == Some(item.target);
        let color = match item.target {
            Target::Source(_) => SOURCE,
            Target::Listener(_) => LISTENER,
        };
        let dark = Color32::from_rgb(19, 25, 33);
        if active || hover {
            p.circle_stroke(
                c,
                r + 5.,
                Stroke::new(1.2, tint(color, if active { 200 } else { 115 })),
            );
        }
        p.circle(
            c,
            r,
            if active { color } else { dark },
            Stroke::new(1.6, color),
        );
        let fg = if active { CANVAS } else { color };
        let mut bottom = c.y + r;
        match item.target {
            Target::Source(i) => {
                p.text(
                    c,
                    Align2::CENTER_CENTER,
                    format!("{:02}", i + 1),
                    FontId::monospace(r * 0.93),
                    fg,
                );
            }
            Target::Listener(k) => {
                let band = (0..=20)
                    .map(|i| c + Vec2::angled(TAU * (0.5 + i as f32 / 40.)) * r * 0.48)
                    .collect();
                p.add(egui::Shape::line(band, Stroke::new(1.8, fg)));
                for sign in [-1., 1.] {
                    p.rect_filled(
                        Rect::from_center_size(
                            c + vec2(sign * 0.4, 0.19) * r,
                            vec2(0.25, 0.47) * r,
                        ),
                        2.,
                        fg,
                    );
                }
                if let Some((a, b)) = item.badge {
                    let rect = Rect::from_min_max(pos(a), pos(b));
                    p.rect(
                        rect,
                        5.,
                        dark,
                        Stroke::new(1., tint(color, 90)),
                        egui::StrokeKind::Inside,
                    );
                    let mode = if params.listeners[k].binaural.value() {
                        "BI"
                    } else {
                        "ST"
                    };
                    p.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        format!("L{} · {mode}", k + 1),
                        FontId::monospace(13.),
                        color,
                    );
                    bottom = rect.bottom();
                }
            }
        }
        if state.height_target == Some(item.target) || (hover && item.z != 0.) {
            paint_height_label(p, Pos2::new(c.x, bottom + 7.), item.z);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_and_mode_share_the_drawn_hit_regions() {
        let proj = Projection::new(Camera::default(), (0., 0., 900., 500.));
        let l = geom::ListenerGeom {
            x: 0.,
            y: 0.,
            yaw_deg: 0.,
        };
        let scene = items(&proj, &[], &[None, Some(l)], &[], &[0., 2.]);
        let m = &scene[0];
        assert_eq!(
            scene::hit_test(&scene, m.centre),
            Some(Hit3d::Body(Target::Listener(1)))
        );
        assert!(m.stem.is_some());
        let (a, b) = m.badge.unwrap();
        assert_eq!(
            scene::hit_test(&scene, pt(pos(a).lerp(pos(b), 0.5))),
            Some(Hit3d::Badge(1))
        );
        assert_eq!(
            scene::hit_test(&scene, (m.centre.0 + 25., m.centre.1)),
            None
        );
    }

    #[test]
    fn closest_marker_wins_along_a_shared_ray() {
        let proj = Projection::new(
            Camera {
                elevation_deg: 0.,
                ..Camera::default()
            },
            (0., 0., 900., 500.),
        );
        let l = |y| {
            Some(geom::ListenerGeom {
                x: 0.,
                y,
                yaw_deg: 0.,
            })
        };
        let scene = items(&proj, &[], &[l(-2.), l(3.), l(-60.)], &[], &[0.; 3]);
        assert_eq!(scene.len(), 2);
        assert_eq!(
            scene::hit_test(&scene, (450., 250.)),
            Some(Hit3d::Body(Target::Listener(0)))
        );
    }
}
