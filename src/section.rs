//! Sections and elevations generated from the model. Every element is reduced to vertical prisms
//! (plan polygon × [z0, z1]); prisms crossing the cut line are drawn cut (poché), those beyond it
//! are projected as elevation faces, far to near. Roofs are sampled from their exact height
//! functions. Storey levels and ridge heights are labelled with their exact values.

use crate::app::App;
use crate::joins::{piece_quad, wall_ends};
use crate::model::{Doc, OpeningKind, Roof, RoofKind, StairShape};
use crate::smooth::Q;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Wall,
    Glass,
    Slab,
    Stair,
    Column,
}

pub struct Prism {
    pub poly: Vec<[f64; 2]>,
    pub z0: f64,
    pub z1: f64,
    pub kind: Kind,
    /// Draw the elevation outline (off for the many small segments of curved walls).
    pub stroke: bool,
}

/// Every solid of the model as vertical prisms (render-only).
pub fn prisms(doc: &Doc) -> Vec<Prism> {
    let mut out = vec![];
    let ends = wall_ends(doc);
    for (wi, w) in doc.walls.iter().enumerate() {
        let z0 = doc.z0(w.level);
        let h = w.height.to_f64();
        for (a, b, op) in crate::view2d::wall_pieces(w) {
            let q = piece_quad(w, &ends[wi], a, b).to_vec();
            match op {
                None => out.push(Prism { poly: q, z0, z1: z0 + h, kind: Kind::Wall, stroke: true }),
                Some(o) => {
                    let (s, hd) = (o.sill.to_f64(), o.head.to_f64());
                    if s > 0.0 {
                        out.push(Prism { poly: q.clone(), z0, z1: z0 + s, kind: Kind::Wall, stroke: true });
                    }
                    if hd < h {
                        out.push(Prism { poly: q.clone(), z0: z0 + hd, z1: z0 + h, kind: Kind::Wall, stroke: true });
                    }
                    if o.kind == OpeningKind::Window {
                        let t = w.thick.to_f64() * 0.1;
                        let at = crate::view2d::wall_at;
                        out.push(Prism { poly: vec![at(w, a, -t), at(w, b, -t), at(w, b, t), at(w, a, t)], z0: z0 + s, z1: z0 + hd, kind: Kind::Glass, stroke: true });
                    }
                }
            }
        }
    }
    for c in &doc.curves {
        let z0 = doc.z0(c.level);
        let h = c.height.to_f64();
        let t = c.thick.to_f64() / 2.0;
        for (t0, t1, op) in c.pieces() {
            let (o, i) = (c.points_range(t0, t1, t), c.points_range(t0, t1, -t));
            for k in 0..o.len() - 1 {
                let q = vec![o[k], o[k + 1], i[k + 1], i[k]];
                match op {
                    None => out.push(Prism { poly: q, z0, z1: z0 + h, kind: Kind::Wall, stroke: false }),
                    Some(op) => {
                        let (s, hd) = (op.sill.to_f64(), op.head.to_f64());
                        if s > 0.0 {
                            out.push(Prism { poly: q.clone(), z0, z1: z0 + s, kind: Kind::Wall, stroke: false });
                        }
                        if hd < h {
                            out.push(Prism { poly: q, z0: z0 + hd, z1: z0 + h, kind: Kind::Wall, stroke: false });
                        }
                    }
                }
            }
        }
    }
    for c in &doc.columns {
        let [cx, cy] = c.at.f();
        let r = c.diameter.to_f64() / 2.0;
        let z0 = doc.z0(c.level);
        let poly = (0..12).map(|k| { let a = k as f64 / 12.0 * std::f64::consts::TAU; [cx + r * a.cos(), cy + r * a.sin()] }).collect();
        out.push(Prism { poly, z0, z1: z0 + c.height.to_f64(), kind: Kind::Column, stroke: true });
    }
    for r in doc.rooms.iter().filter(|r| r.level > 0) {
        let [x, y] = r.min.f();
        let (w, h) = (r.w.to_f64(), r.h.to_f64());
        let z = doc.z0(r.level);
        out.push(Prism { poly: vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]], z0: z - 1.0, z1: z, kind: Kind::Slab, stroke: true });
    }
    for r in doc.roofs.iter().filter(|r| r.kind == RoofKind::Flat) {
        let (lo, hi) = crate::view2d::roof_rect(r);
        let z = doc.z1(r.level);
        out.push(Prism { poly: vec![[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]], z0: z, z1: z + 1.0, kind: Kind::Slab, stroke: true });
    }
    for s in &doc.stairs {
        for (poly, z0, z1) in stair_solids(doc, s) {
            out.push(Prism { poly, z0, z1, kind: Kind::Stair, stroke: true });
        }
    }
    out
}

/// Stair treads and landings as (polygon, z0, z1), shared by the 3D view and sections.
pub fn stair_solids(doc: &Doc, s: &crate::model::Stair) -> Vec<(Vec<[f64; 2]>, f64, f64)> {
    let mut v = vec![];
    let (g, r, z0) = (s.going.to_f64(), s.riser.to_f64(), doc.z0(s.level));
    let u = s.dir_v();
    let off = |p: [f64; 2], d: f64| [p[0] + u[0] * d, p[1] + u[1] * d];
    match s.shape {
        StairShape::Straight => {
            let q = s.quad();
            for k in 0..s.risers.saturating_sub(1) {
                let (a, b) = (g * k as f64, g * (k + 1) as f64);
                v.push((vec![off(q[0], a), off(q[1], a), off(q[1], b), off(q[0], b)], z0, z0 + r * (k + 1) as f64));
            }
        }
        StairShape::U => {
            let m = s.risers / 2;
            let (f1, f2, landing) = s.u_parts();
            for k in 0..m.saturating_sub(1) {
                let (a, b) = (g * k as f64, g * (k + 1) as f64);
                v.push((vec![off(f1[0], a), off(f1[1], a), off(f1[1], b), off(f1[0], b)], z0, z0 + r * (k + 1) as f64));
            }
            v.push((landing.to_vec(), z0, z0 + r * m as f64));
            // second flight climbs back towards the start
            let run = s.run.to_f64();
            for k in 0..m.saturating_sub(1) {
                let (a, b) = (run - g * k as f64, run - g * (k + 1) as f64);
                v.push((vec![off(f2[0], b), off(f2[1], b), off(f2[1], a), off(f2[0], a)], z0, z0 + r * (m + k + 1) as f64));
            }
        }
        StairShape::Spiral => {
            for k in 0..s.risers.saturating_sub(1) {
                let top = z0 + r * (k + 1) as f64;
                v.push((s.wedge(k), (top - 2.0 * r).max(z0), top));
            }
            // newel
            let [cx, cy] = s.centre();
            let rr = s.width.to_f64() * 0.18;
            let poly = (0..12).map(|k| { let a = k as f64 / 12.0 * std::f64::consts::TAU; [cx + rr * a.cos(), cy + rr * a.sin()] }).collect();
            v.push((poly, z0, z0 + r * s.risers as f64));
        }
    }
    v
}

/// Roof height above its base at plan point (x, y), None outside the footprint (render-only).
pub fn roof_z(r: &Roof, x: f64, y: f64) -> Option<f64> {
    let [cx, cy] = r.c.f();
    let (hx, hy, rise) = (r.hx.to_f64(), r.hy.to_f64(), r.rise.to_f64());
    let (dx, dy) = (x - cx, y - cy);
    if dx.abs() > hx + 1e-9 || dy.abs() > hy + 1e-9 {
        return None;
    }
    // u along the ridge, v across (the short span)
    let (du, dv, hu, hv) = if r.ridge_x { (dx, dy, hx, hy) } else { (dy, dx, hy, hx) };
    Some(match r.kind {
        RoofKind::Flat => 1.0,
        RoofKind::Shed => rise * (dv + hv) / (2.0 * hv),
        RoofKind::Gable => rise * (1.0 - dv.abs() / hv),
        RoofKind::Hip => rise * (1.0 - dv.abs() / hv).min((hu - du.abs()) / hv).max(0.0),
        RoofKind::Dome => {
            let k = 1.0 - (dx / hx).powi(2) - (dy / hy).powi(2);
            if k < 0.0 {
                return None;
            }
            rise * k.sqrt()
        }
    })
}

/// Interval [u0, u1] where the polygon crosses the line v = c (u, v = plan axes of the section).
fn cut_interval(poly: &[[f64; 2]], c: f64, uv: &dyn Fn([f64; 2]) -> (f64, f64)) -> Option<(f64, f64)> {
    let mut xs = vec![];
    for k in 0..poly.len() {
        let (p, q) = (uv(poly[k]), uv(poly[(k + 1) % poly.len()]));
        if (p.1 - c) * (q.1 - c) <= 0.0 && (p.1 - q.1).abs() > 1e-12 {
            let t = (c - p.1) / (q.1 - p.1);
            xs.push(p.0 + t * (q.0 - p.0));
        }
    }
    if xs.len() < 2 {
        return None;
    }
    let lo = xs.iter().copied().fold(f64::MAX, f64::min);
    let hi = xs.iter().copied().fold(f64::MIN, f64::max);
    (hi - lo > 1e-9).then_some((lo, hi))
}

pub struct SecCam {
    pub center: [f64; 2],
    pub scale: f64,
    pub fit: bool,
}

impl Default for SecCam {
    fn default() -> Self {
        SecCam { center: [315.0, 30.0], scale: 1.5, fit: true }
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui, rect: Rect) {
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_rgb(232, 230, 224));
    let Some(sl) = app.doc.section.clone() else {
        painter.text(rect.center(), Align2::CENTER_CENTER, "No section line — use the ✂ Section tool in the plan", FontId::proportional(14.0), Color32::DARK_GRAY);
        return;
    };
    let doc = &app.doc;
    let c = sl.pos.to_f64();
    let dir = if sl.flip { -1.0 } else { 1.0 };
    let uv = |p: [f64; 2]| if sl.along_x { (p[0], p[1]) } else { (p[1], p[0]) };
    let span = if sl.along_x { doc.total_width().to_f64() } else { doc.plot_depth.to_f64() };
    let ztop = (0..doc.levels.len()).map(|i| doc.z1(i)).fold(0.0, f64::max) + doc.roofs.iter().map(|r| r.rise.to_f64()).fold(0.0, f64::max);
    // camera (u, z); looking towards −v mirrors u
    let cam = &mut app.cam_sec;
    if cam.fit && rect.width() > 50.0 {
        // fit the built extent along the cut direction (all prisms and roofs), not the whole plot
        let us = prisms(doc).iter().flat_map(|p| p.poly.iter().map(|q| uv(*q).0).collect::<Vec<_>>()).chain(doc.roofs.iter().flat_map(|r| {
            let (lo, hi) = crate::view2d::roof_rect(r);
            if sl.along_x { [lo[0], hi[0]] } else { [lo[1], hi[1]] }
        })).collect::<Vec<f64>>();
        let (u0, u1) = if us.is_empty() { (0.0, span) } else { (us.iter().copied().fold(f64::MAX, f64::min), us.iter().copied().fold(f64::MIN, f64::max)) };
        let w = (u1 - u0).max(1.0);
        cam.center = [(u0 + u1) / 2.0, ztop * 0.45];
        cam.scale = (rect.width() as f64 / (w * 1.12)).min(rect.height() as f64 / (ztop * 1.5 + 10.0));
        cam.fit = false;
    }
    if resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Primary) {
        let d = resp.drag_delta();
        cam.center[0] -= dir * d.x as f64 / cam.scale;
        cam.center[1] += d.y as f64 / cam.scale;
    }
    if let Some(hp) = resp.hover_pos() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let f = (scroll as f64 * 0.0018).exp() * zoom as f64;
        if (f - 1.0).abs() > 1e-6 {
            let k = (cam.scale * f).clamp(0.2, 400.0) / cam.scale;
            let rc = rect.center();
            let du = dir * (hp.x - rc.x) as f64 / cam.scale;
            let dz = -((hp.y - rc.y) as f64) / cam.scale;
            cam.center[0] += du * (1.0 - 1.0 / k);
            cam.center[1] += dz * (1.0 - 1.0 / k);
            cam.scale *= k;
        }
    }
    let (cc, sc) = (cam.center, cam.scale);
    let rc = rect.center();
    let s = move |u: f64, z: f64| -> Pos2 { pos2(rc.x + (dir * (u - cc[0]) * sc) as f32, rc.y - ((z - cc[1]) * sc) as f32) };

    // sky / ground
    painter.rect_filled(Rect::from_min_max(pos2(rect.left(), s(0.0, 0.0).y), rect.max), 0.0, Color32::from_rgb(200, 196, 186));
    painter.line_segment([pos2(rect.left(), s(0.0, 0.0).y), pos2(rect.right(), s(0.0, 0.0).y)], Stroke::new(2.0, Color32::from_rgb(60, 60, 60)));

    let ps = prisms(doc);
    // classify
    let mut far: Vec<(f64, Box<dyn Fn(&egui::Painter)>)> = vec![];
    let mut cuts: Vec<(f64, f64, f64, f64, Kind)> = vec![];
    for p in &ps {
        if let Some((u0, u1)) = cut_interval(&p.poly, c, &uv) {
            cuts.push((u0, u1, p.z0, p.z1, p.kind));
            continue;
        }
        let depths: Vec<f64> = p.poly.iter().map(|q| (uv(*q).1 - c) * dir).collect();
        if depths.iter().all(|d| *d > 0.0) {
            let dmin = depths.iter().copied().fold(f64::MAX, f64::min);
            let u0 = p.poly.iter().map(|q| uv(*q).0).fold(f64::MAX, f64::min);
            let u1 = p.poly.iter().map(|q| uv(*q).0).fold(f64::MIN, f64::max);
            let fade = (1.0 - (dmin / 400.0).min(0.6)) as f32;
            let base = match p.kind {
                Kind::Glass => Color32::from_rgb(170, 205, 230),
                Kind::Stair => Color32::from_rgb(205, 200, 190),
                _ => Color32::from_rgb(244, 241, 234),
            };
            let col = lerp(Color32::from_rgb(232, 230, 224), base, fade);
            let (z0, z1, stroke) = (p.z0, p.z1, p.stroke);
            let r = Rect::from_two_pos(s(u0, z0), s(u1, z1));
            far.push((dmin, Box::new(move |pt: &egui::Painter| {
                pt.rect_filled(r, 0.0, col);
                if stroke {
                    pt.rect_stroke(r, 0.0, Stroke::new(0.7, Color32::from_gray(120)), egui::StrokeKind::Inside);
                }
            })));
        }
    }
    // roofs: silhouettes beyond, profiles on the cut
    let mut roof_cuts: Vec<(Vec<Pos2>, Color32)> = vec![];
    let mut labels: Vec<(f64, f64, String)> = vec![];
    for r in doc.roofs.iter().filter(|r| r.kind != RoofKind::Flat) {
        let zb = doc.z1(r.level);
        let (lo, hi) = crate::view2d::roof_rect(r);
        let (u_lo, u_hi) = if sl.along_x { (lo[0], hi[0]) } else { (lo[1], hi[1]) };
        let (v_lo, v_hi) = if sl.along_x { (lo[1], hi[1]) } else { (lo[0], hi[0]) };
        let at = |u: f64, v: f64| if sl.along_x { roof_z(r, u, v) } else { roof_z(r, v, u) };
        let col = if r.kind == RoofKind::Dome { Color32::from_rgb(120, 168, 150) } else { Color32::from_rgb(190, 108, 84) };
        let n = 80;
        let us: Vec<f64> = (0..=n).map(|k| u_lo + (u_hi - u_lo) * k as f64 / n as f64).collect();
        if c > v_lo && c < v_hi {
            let pts: Vec<Pos2> = us.iter().filter_map(|u| at(*u, c).map(|z| s(*u, zb + z))).collect();
            roof_cuts.push((pts, col));
        }
        // the part beyond the cut
        let (b0, b1) = if dir > 0.0 { (c.max(v_lo), v_hi) } else { (v_lo, c.min(v_hi)) };
        if b1 > b0 {
            let sil: Vec<(f64, f64)> = us.iter().filter_map(|u| (0..=24).filter_map(|k| at(*u, b0 + (b1 - b0) * k as f64 / 24.0)).fold(None, |m: Option<f64>, z| Some(m.map_or(z, |mm| mm.max(z)))).map(|z| (*u, z))).collect();
            if sil.len() > 1 {
                let mut poly: Vec<Pos2> = sil.iter().map(|(u, z)| s(*u, zb + z)).collect();
                poly.push(s(sil.last().unwrap().0, zb));
                poly.push(s(sil[0].0, zb));
                let dmin = ((if dir > 0.0 { v_lo } else { v_hi }) - c) * dir;
                let fcol = col.gamma_multiply(0.85);
                far.push((dmin.max(0.0), Box::new(move |pt: &egui::Painter| {
                    pt.add(Shape::convex_polygon(poly.clone(), fcol, Stroke::new(0.8, Color32::from_gray(90))));
                })));
            }
        }
        let ridge = Q::new(0, 1).add(&doc.level(r.level).elevation.to_q()).add(&doc.level(r.level).height.to_q()).add(&r.rise.to_q());
        labels.push((u_hi, zb + r.rise.to_f64(), format!("{} ridge +{} U ≈ {:.0} mm", r.kind.name(), ridge, ridge.to_f64() * doc.unit.unit_m_f64() * 1000.0)));
    }
    far.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, f) in &far {
        f(&painter);
    }
    for (u0, u1, z0, z1, k) in &cuts {
        let r = Rect::from_two_pos(s(*u0, *z0), s(*u1, *z1));
        let (fill, st) = match k {
            Kind::Glass => (Color32::from_rgb(120, 180, 230), Color32::from_rgb(40, 90, 140)),
            Kind::Stair => (Color32::from_rgb(110, 105, 100), Color32::BLACK),
            _ => (Color32::from_rgb(55, 55, 62), Color32::BLACK),
        };
        painter.rect_filled(r, 0.0, fill);
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, st), egui::StrokeKind::Inside);
    }
    for (pts, col) in roof_cuts {
        painter.add(Shape::line(pts, Stroke::new(3.0, col.gamma_multiply(0.7))));
    }
    // labels are placed without overlap: a label that would collide is nudged up, else dropped
    let mut placed: Vec<Rect> = vec![Rect::from_min_size(rect.left_top(), vec2(rect.width(), 22.0))];
    let mut label = |pos: Pos2, align: Align2, text: String, font: FontId, col: Color32| {
        let g = painter.layout_no_wrap(text, font, col);
        let size = g.size();
        for k in 0..4 {
            let p = pos - vec2(0.0, k as f32 * (size.y + 1.0));
            let r = align.anchor_size(p, size);
            if rect.contains_rect(r) && !placed.iter().any(|q| q.intersects(r)) {
                placed.push(r);
                painter.galley(r.min, g, col);
                return;
            }
        }
    };
    // storey levels with exact elevations
    for (i, l) in doc.levels.iter().enumerate() {
        let z = l.elevation.to_f64();
        let y = s(0.0, z).y;
        painter.extend(Shape::dashed_line(&[pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(0.8, Color32::from_rgb(40, 110, 170)), 8.0, 5.0));
        label(pos2(rect.left() + 6.0, y - 2.0), Align2::LEFT_BOTTOM, format!("▽ S{i} {}  +{} U = {}", l.name, l.elevation.fmt_frac(), doc.unit.fmt_mm(&l.elevation)), FontId::monospace(11.0), Color32::from_rgb(30, 80, 140));
        let top = l.elevation.to_q().add(&l.height.to_q());
        let yt = s(0.0, top.to_f64()).y;
        label(pos2(rect.right() - 6.0, yt - 2.0), Align2::RIGHT_BOTTOM, format!("S{i} ceiling +{top} U  (h = {} U = {})", l.height.fmt_frac(), doc.unit.fmt_mm(&l.height)), FontId::monospace(10.0), Color32::from_rgb(60, 90, 120));
    }
    for (u, z, t) in labels {
        let p = s(u, z);
        label(p + vec2(6.0, -4.0), Align2::LEFT_BOTTOM, t.clone(), FontId::monospace(10.0), Color32::from_rgb(120, 60, 40));
    }
    let title = format!("Section {} = {} U, looking {}{}", if sl.along_x { "y" } else { "x" }, sl.pos.fmt_frac(), if sl.flip { "−" } else { "+" }, if sl.along_x { "y" } else { "x" });
    painter.text(rect.left_top() + vec2(8.0, 6.0), Align2::LEFT_TOP, format!("{title} · {} cut, {} beyond · drag = pan, wheel = zoom", cuts.len(), far.len()), FontId::proportional(12.0), Color32::from_gray(60));
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}
