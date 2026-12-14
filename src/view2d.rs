//! Plan view. All model values are exact `Dim`s; f64 is used here only to place pixels.

use crate::app::{App, Sel, Tool};
#[allow(unused_imports)]
use crate::model::StairShape;
use crate::model::{CurveKind, Doc, OpeningKind, P2, RoofKind, Wall};
use crate::smooth::{self, Dim, Space};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, pos2, vec2};

pub struct Cam2 {
    pub center: [f64; 2],
    pub scale: f64,
}

impl Default for Cam2 {
    fn default() -> Self {
        Cam2 { center: [315.0, 150.0], scale: 1.5 }
    }
}

impl Cam2 {
    pub fn s(&self, r: Rect, p: [f64; 2]) -> Pos2 {
        let c = r.center();
        pos2(c.x + ((p[0] - self.center[0]) * self.scale) as f32, c.y - ((p[1] - self.center[1]) * self.scale) as f32)
    }
    pub fn w(&self, r: Rect, p: Pos2) -> [f64; 2] {
        let c = r.center();
        [self.center[0] + (p.x - c.x) as f64 / self.scale, self.center[1] - (p.y - c.y) as f64 / self.scale]
    }
}

pub struct Snapped {
    pub p: P2,
    pub f: [f64; 2],
    pub kind: [&'static str; 2],
}

/// Exact coordinates that object-snap can lock onto, along x (`vertical` lines) or y.
pub fn coord_candidates(doc: &Doc, vertical: bool) -> Vec<Dim> {
    let mut v: Vec<Dim> = vec![Dim::Zero];
    if vertical {
        for i in 1..=doc.unit.bays as u64 {
            v.push(Dim::int(i * doc.unit.subdivisions as u64));
        }
    } else {
        v.push(doc.plot_depth.clone());
    }
    for g in &doc.guides {
        if g.vertical == vertical {
            v.push(g.pos.clone());
        }
    }
    for w in &doc.walls {
        for p in [&w.a, &w.b] {
            v.push(if vertical { p.x.clone() } else { p.y.clone() });
        }
    }
    for c in &doc.columns {
        v.push(if vertical { c.at.x.clone() } else { c.at.y.clone() });
    }
    for c in &doc.curves {
        v.push(if vertical { c.c.x.clone() } else { c.c.y.clone() });
    }
    for r in &doc.roofs {
        v.push(if vertical { r.c.x.clone() } else { r.c.y.clone() });
    }
    v.sort_by(|a, b| a.to_f64().total_cmp(&b.to_f64()));
    v.dedup_by(|a, b| a.cmp_value(b).is_eq());
    v
}

fn max_den(app: &App) -> u64 {
    ((app.cam2.scale / 6.0).floor() as u64).clamp(1, app.st.max_den)
}

pub fn snap(app: &App, w: [f64; 2]) -> Snapped {
    let tol = 9.0 / app.cam2.scale;
    let md = max_den(app);
    let mut out = Snapped { p: P2::new(Dim::Zero, Dim::Zero), f: [0.0; 2], kind: ["", ""] };
    for (axis, vertical) in [(0usize, true), (1usize, false)] {
        let u = w[axis];
        let cands = coord_candidates(&app.doc, vertical);
        let best = cands.iter().map(|d| (d, (d.to_f64() - u).abs())).min_by(|a, b| a.1.total_cmp(&b.1));
        let (d, f, k) = match best {
            Some((d, e)) if e <= tol => (d.clone(), d.to_f64(), "object"),
            _ => {
                let (d, f) = app.doc.space.snap_cursor(u, md);
                (d, f, "grid")
            }
        };
        if axis == 0 {
            out.p.x = d;
        } else {
            out.p.y = d;
        }
        out.f[axis] = f;
        out.kind[axis] = k;
    }
    out
}

/// The space used for live previews: frozen (no base expansion) unless the user allows penalty.
fn preview_space(app: &App) -> Space {
    let mut s = app.doc.space.clone();
    if !app.st.allow_penalty {
        s.penalty_budget = s.total_penalty;
    }
    s
}

/// Validate |b − a| through the engine. On rejection the magnet first tries the nearest nodes of the
/// multiplicative grid around b (within `reach` U), then the vector neighbourhood N(e_b).
/// Returns (b', length, snapped?).
fn validate_len(sp: &Space, a: &Dim, b: &Dim, reach: f64, max_den: u64) -> Option<(Dim, Dim, bool)> {
    if let Ok(ok) = sp.combine(b, a, true) {
        return Some((b.clone(), ok.result, false));
    }
    let bf = b.to_f64();
    let mut nodes = sp.grid_nodes(bf - reach, bf + reach, max_den, 600);
    nodes.sort_by(|p, q| (p.1 - bf).abs().total_cmp(&(q.1 - bf).abs()));
    for (cand, _) in nodes.into_iter().take(120) {
        if let Ok(ok) = sp.combine(&cand, a, true) {
            if !ok.result.is_zero() {
                return Some((cand, ok.result, true));
            }
        }
    }
    sp.snap_combine(a, b, true, 2).map(|s| (s.y_cand, s.ok.result, true))
}

/// Like `validate_len`, but the far edge b' must also give an exact centre min(a, b') + |b' − a|·2⁻¹
/// (a roof is stored by centre and half-extents). Returns (b', length).
fn validate_span_centre(sp: &Space, a: &Dim, b: &Dim, reach: f64, max_den: u64) -> Option<(Dim, Dim)> {
    let half = Dim::frac(1, 2);
    let ok = |cand: &Dim| -> Option<Dim> {
        let len = sp.combine(cand, a, true).ok()?.result;
        if len.is_zero() {
            return None;
        }
        let lo = if cand.cmp_value(a).is_lt() { cand } else { a };
        sp.combine(lo, &len.mul(&half), false).ok().map(|_| len)
    };
    if let Some(l) = ok(b) {
        return Some((b.clone(), l));
    }
    let bf = b.to_f64();
    let mut nodes = sp.grid_nodes(bf - reach, bf + reach, max_den, 600);
    nodes.sort_by(|p, q| (p.1 - bf).abs().total_cmp(&(q.1 - bf).abs()));
    nodes.into_iter().take(150).find_map(|(c, _)| ok(&c).map(|l| (c, l)))
}

/// Render-only: pieces of a wall along its axis, in local coordinates from `a` (start, end, opening).
pub fn wall_pieces(w: &Wall) -> Vec<(f64, f64, Option<&crate::model::Opening>)> {
    let s0 = 0.0;
    let s1 = w.len_f64();
    let mut ops: Vec<_> = w.openings.iter().collect();
    ops.sort_by(|a, b| a.offset.to_f64().total_cmp(&b.offset.to_f64()));
    let mut out = vec![];
    let mut cur = s0;
    for o in ops {
        let a = s0 + o.offset.to_f64();
        let b = a + o.width.to_f64();
        if a > cur {
            out.push((cur, a, None));
        }
        out.push((a, b, Some(o)));
        cur = b;
    }
    if s1 > cur {
        out.push((cur, s1, None));
    }
    out
}

/// Render-only: map local (along s, across c) to the plan.
pub fn wall_at(w: &Wall, s: f64, c: f64) -> [f64; 2] {
    let (o, u, n) = w.frame();
    [o[0] + u[0] * s + n[0] * c, o[1] + u[1] * s + n[1] * c]
}

/// Render-only footprint of the wall piece [a, b] (local coordinates).
pub fn wall_quad(w: &Wall, a: f64, b: f64) -> [[f64; 2]; 4] {
    let t = w.thick.to_f64() / 2.0;
    [wall_at(w, a, -t), wall_at(w, b, -t), wall_at(w, b, t), wall_at(w, a, t)]
}

fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-12 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) };
    ((p[0] - a[0] - t * dx).powi(2) + (p[1] - a[1] - t * dy).powi(2)).sqrt()
}

fn in_quad(p: [f64; 2], q: &[[f64; 2]]) -> bool {
    let mut sign = 0.0;
    for i in 0..q.len() {
        let (a, b) = (q[i], q[(i + 1) % q.len()]);
        let c = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        if c.abs() < 1e-12 {
            continue;
        }
        if sign == 0.0 {
            sign = c.signum();
        } else if c.signum() != sign {
            return false;
        }
    }
    true
}

pub fn roof_rect(r: &crate::model::Roof) -> ([f64; 2], [f64; 2]) {
    let [cx, cy] = r.c.f();
    let (hx, hy) = (r.hx.to_f64(), r.hy.to_f64());
    ([cx - hx, cy - hy], [cx + hx, cy + hy])
}

fn pick(app: &App, w: [f64; 2]) -> Option<Sel> {
    let tol = 6.0 / app.cam2.scale;
    let lv = app.doc.active_level;
    for (i, c) in app.doc.columns.iter().enumerate().filter(|(_, c)| c.level == lv) {
        let [x, y] = c.at.f();
        if ((x - w[0]).powi(2) + (y - w[1]).powi(2)).sqrt() <= c.diameter.to_f64() / 2.0 + tol {
            return Some(Sel::Column(i));
        }
    }
    if let Some(i) = nearest_wall(&app.doc, w, tol) {
        return Some(Sel::Wall(i));
    }
    for (i, c) in app.doc.curves.iter().enumerate().filter(|(_, c)| c.level == lv) {
        let pts = c.points(0.0);
        let d = pts.windows(2).map(|s| seg_dist(w, s[0], s[1])).fold(f64::MAX, f64::min);
        if d <= c.thick.to_f64() / 2.0 + tol {
            return Some(Sel::Curve(i));
        }
    }
    for (i, st) in app.doc.stairs.iter().enumerate().filter(|(_, s)| s.level == lv) {
        if st.footprint().iter().any(|f| in_quad(w, f)) {
            return Some(Sel::Stair(i));
        }
    }
    // roofs: by their outline first (they cover the rooms below)
    for (i, r) in app.doc.roofs.iter().enumerate().filter(|(_, r)| r.level == lv) {
        let (lo, hi) = roof_rect(r);
        let c = [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]];
        if (0..4).any(|k| seg_dist(w, c[k], c[(k + 1) % 4]) <= tol) {
            return Some(Sel::Roof(i));
        }
    }
    for (i, g) in app.doc.guides.iter().enumerate() {
        let d = if g.vertical { (g.pos.to_f64() - w[0]).abs() } else { (g.pos.to_f64() - w[1]).abs() };
        if d <= tol {
            return Some(Sel::Guide(i));
        }
    }
    for (i, r) in app.doc.rooms.iter().enumerate().filter(|(_, r)| r.level == lv) {
        let [x, y] = r.min.f();
        if w[0] >= x && w[0] <= x + r.w.to_f64() && w[1] >= y && w[1] <= y + r.h.to_f64() {
            return Some(Sel::Room(i));
        }
    }
    for (i, r) in app.doc.roofs.iter().enumerate().filter(|(_, r)| r.level == lv) {
        let (lo, hi) = roof_rect(r);
        if w[0] >= lo[0] && w[0] <= hi[0] && w[1] >= lo[1] && w[1] <= hi[1] {
            return Some(Sel::Roof(i));
        }
    }
    None
}

fn nearest_wall(doc: &Doc, w: [f64; 2], tol: f64) -> Option<usize> {
    let mut best = None;
    for (i, wl) in doc.walls.iter().enumerate().filter(|(_, wl)| wl.level == doc.active_level) {
        let t = wl.thick.to_f64() / 2.0;
        let d = (seg_dist(w, wall_at(wl, -t, 0.0), wall_at(wl, wl.len_f64() + t, 0.0)) - t).max(0.0);
        if d <= tol && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((i, d));
        }
    }
    best.map(|b| b.0)
}

const BG: Color32 = Color32::from_rgb(24, 28, 36);
const PLOT: Color32 = Color32::from_rgb(30, 36, 46);
const AXIS: Color32 = Color32::from_rgb(70, 82, 104);
const GUIDE: Color32 = Color32::from_rgb(60, 170, 190);
const WALL: Color32 = Color32::from_rgb(200, 196, 186);
const WALL_EDGE: Color32 = Color32::from_rgb(250, 248, 240);
const SEL: Color32 = Color32::from_rgb(255, 160, 40);
const OK: Color32 = Color32::from_rgb(120, 220, 140);
const ROOF: Color32 = Color32::from_rgb(220, 130, 100);
const BAD: Color32 = Color32::from_rgb(240, 90, 80);

pub fn show(app: &mut App, ui: &mut egui::Ui, rect: Rect) {
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let doc_w = app.doc.total_width().to_f64();
    let doc_d = app.doc.plot_depth.to_f64().max(1.0);
    if app.fit_request && rect.width() > 50.0 {
        app.cam2.center = [doc_w / 2.0, doc_d / 2.0];
        app.cam2.scale = (rect.width() as f64 / (doc_w * 1.08)).min(rect.height() as f64 / (doc_d * 1.2));
        app.fit_request = false;
    }
    // navigation
    if resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Secondary) {
        let d = resp.drag_delta();
        app.cam2.center[0] -= d.x as f64 / app.cam2.scale;
        app.cam2.center[1] += d.y as f64 / app.cam2.scale;
    }
    if let Some(hp) = resp.hover_pos() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let f = (scroll as f64 * 0.0018).exp() * zoom as f64;
        if (f - 1.0).abs() > 1e-6 {
            let before = app.cam2.w(rect, hp);
            app.cam2.scale = (app.cam2.scale * f).clamp(0.2, 400.0);
            let after = app.cam2.w(rect, hp);
            app.cam2.center[0] += before[0] - after[0];
            app.cam2.center[1] += before[1] - after[1];
        }
    }
    let cam = &app.cam2;
    let s = |p: [f64; 2]| cam.s(rect, p);
    let srect = |a: [f64; 2], b: [f64; 2]| Rect::from_two_pos(s(a), s(b));

    painter.rect_filled(rect, 0.0, BG);
    painter.rect_filled(srect([0.0, 0.0], [doc_w, doc_d]), 0.0, PLOT);
    painter.rect_stroke(srect([0.0, 0.0], [doc_w, doc_d]), 0.0, Stroke::new(1.5, Color32::from_rgb(110, 130, 160)), StrokeKind::Middle);

    // structural bay axes (trakty)
    let p = app.doc.unit.subdivisions as f64;
    let every = ((24.0 / (p * cam.scale)).ceil() as u32).max(1);
    for i in 0..=app.doc.unit.bays {
        let x = i as f64 * p;
        painter.extend(Shape::dashed_line(&[s([x, -doc_d * 0.04]), s([x, doc_d * 1.04])], Stroke::new(1.0, AXIS), 6.0, 4.0));
        if i % every == 0 {
            painter.text(s([x, doc_d * 1.04]), Align2::CENTER_BOTTOM, format!("{}", i + 1), FontId::monospace(11.0), AXIS.gamma_multiply(1.6));
        }
    }
    // guides
    for (gi, g) in app.doc.guides.iter().enumerate() {
        let v = g.pos.to_f64();
        let (a, b) = if g.vertical { ([v, -doc_d * 0.02], [v, doc_d * 1.02]) } else { ([-doc_w * 0.01, v], [doc_w * 1.01, v]) };
        let col = if app.sel == Some(Sel::Guide(gi)) { SEL } else { GUIDE.gamma_multiply(0.7) };
        painter.extend(Shape::dashed_line(&[s(a), s(b)], Stroke::new(1.0, col), 3.0, 3.0));
    }
    let lv = app.doc.active_level;
    let poly = |pts: &[[f64; 2]]| -> Vec<Pos2> { pts.iter().map(|p| s(*p)).collect() };
    // the storey below, ghosted
    if lv > 0 {
        for w in app.doc.walls.iter().filter(|w| w.level == lv - 1) {
            let q = wall_quad(w, -w.thick.to_f64() / 2.0, w.len_f64() + w.thick.to_f64() / 2.0);
            painter.add(Shape::closed_line(poly(&q), Stroke::new(1.0, Color32::from_white_alpha(40))));
        }
        for c in app.doc.curves.iter().filter(|c| c.level == lv - 1) {
            painter.add(Shape::line(poly(&c.points(0.0)), Stroke::new(1.0, Color32::from_white_alpha(40))));
        }
    }
    // rooms
    for (ri, r) in app.doc.rooms.iter().enumerate().filter(|(_, r)| r.level == lv) {
        let [x, y] = r.min.f();
        let (w, h) = (r.w.to_f64(), r.h.to_f64());
        let rr = srect([x, y], [x + w, y + h]);
        painter.rect_filled(rr, 0.0, Color32::from_rgba_unmultiplied(120, 150, 210, 18));
        if app.sel == Some(Sel::Room(ri)) {
            painter.rect_stroke(rr, 0.0, Stroke::new(2.0, SEL), StrokeKind::Inside);
        }
        let area = r.w.mul(&r.h);
        let m2 = area.to_f64() * app.doc.unit.unit_m_f64().powi(2);
        painter.text(rr.center() - vec2(0.0, 8.0), Align2::CENTER_CENTER, &r.name, FontId::proportional(13.0), Color32::from_rgb(170, 190, 230));
        painter.text(rr.center() + vec2(0.0, 8.0), Align2::CENTER_CENTER, format!("{} U² · {m2:.2} m² · w:h = {}", area.fmt_frac(), r.w.div(&r.h).fmt_frac()), FontId::monospace(10.0), Color32::from_rgb(130, 150, 190));
    }
    let heat = app.show_heat;
    let hcol = |e: Sel| crate::analysis::order_color(crate::analysis::order(&app.doc, e));
    // stairs
    for (si, st) in app.doc.stairs.iter().enumerate().filter(|(_, s)| s.level == lv) {
        let col = if app.sel == Some(Sel::Stair(si)) { SEL } else if heat { hcol(Sel::Stair(si)) } else { Color32::from_rgb(190, 200, 215) };
        draw_stair(&painter, &s, st, col);
    }
    // walls: fills first, then the outline of their union (orthogonal) or their own edges (diagonal)
    let ends = crate::joins::wall_ends(&app.doc);
    let mut rects = vec![];
    for (wi, w) in app.doc.walls.iter().enumerate().filter(|(_, w)| w.level == lv) {
        let selected = app.sel == Some(Sel::Wall(wi));
        let fill = if heat { hcol(Sel::Wall(wi)) } else { WALL };
        let t = w.thick.to_f64() / 2.0;
        let l = w.len_f64();
        let e = &ends[wi];
        for (a, b, op) in wall_pieces(w) {
            let q = crate::joins::piece_quad(w, e, a, b);
            match op {
                None => {
                    painter.add(Shape::convex_polygon(poly(&q), fill, Stroke::NONE));
                    if w.is_diag() {
                        let st = Stroke::new(1.0, WALL_EDGE);
                        painter.line_segment([s(q[0]), s(q[1])], st);
                        painter.line_segment([s(q[2]), s(q[3])], st);
                        if !(a <= 1e-9 && e.j0) {
                            painter.line_segment([s(q[3]), s(q[0])], st);
                        }
                        if !(b >= l - 1e-9 && e.j1) {
                            painter.line_segment([s(q[1]), s(q[2])], st);
                        }
                    } else {
                        rects.push(crate::joins::bbox(&q));
                    }
                    if selected {
                        painter.add(Shape::closed_line(poly(&q), Stroke::new(1.5, SEL)));
                    }
                }
                Some(o) if o.kind == OpeningKind::Window => {
                    painter.add(Shape::closed_line(poly(&q), Stroke::new(1.0, Color32::from_rgb(150, 200, 255))));
                    painter.line_segment([s(wall_at(w, a, 0.0)), s(wall_at(w, b, 0.0))], Stroke::new(1.5, Color32::from_rgb(150, 200, 255)));
                }
                Some(_) => {
                    // door: leaf + swing arc (hinged at the start jamb, opening to the +n side)
                    let width = b - a;
                    let hinge = wall_at(w, a, t);
                    let leaf_end = wall_at(w, a, t + width);
                    let arc: Vec<[f64; 2]> = (0..=16)
                        .map(|k| {
                            let th = k as f64 / 16.0 * std::f64::consts::FRAC_PI_2;
                            wall_at(w, a + width * th.cos(), t + width * th.sin())
                        })
                        .collect();
                    let dc = Color32::from_rgb(240, 200, 120);
                    painter.line_segment([s(hinge), s(leaf_end)], Stroke::new(1.5, dc));
                    painter.add(Shape::line(arc.into_iter().map(s).collect(), Stroke::new(0.8, dc.gamma_multiply(0.7))));
                }
            }
        }
        if selected {
            dim_line(&painter, app, rect, w);
        }
    }
    for (p, q) in crate::joins::union_edges(&rects) {
        painter.line_segment([s(p), s(q)], Stroke::new(1.0, WALL_EDGE));
    }
    // curved walls
    for (ci, c) in app.doc.curves.iter().enumerate().filter(|(_, c)| c.level == lv) {
        let selected = app.sel == Some(Sel::Curve(ci));
        let fill = if heat { hcol(Sel::Curve(ci)) } else { WALL };
        let t = c.thick.to_f64() / 2.0;
        let edge = Stroke::new(1.0, if selected { SEL } else { WALL_EDGE });
        let pieces = c.pieces();
        for (k, (t0, t1, op)) in pieces.iter().enumerate() {
            let (outer, inner) = (c.points_range(*t0, *t1, t), c.points_range(*t0, *t1, -t));
            match op {
                None => {
                    for k in 0..outer.len() - 1 {
                        painter.add(Shape::convex_polygon(poly(&[outer[k], outer[k + 1], inner[k + 1], inner[k]]), fill, Stroke::NONE));
                    }
                    painter.add(Shape::line(poly(&outer), edge));
                    painter.add(Shape::line(poly(&inner), edge));
                    let first = k == 0 && !c.closed();
                    let last = k + 1 == pieces.len() && !c.closed();
                    let after_open = k > 0 && pieces[k - 1].2.is_some() || (c.closed() && k == 0 && pieces.last().is_some_and(|p| p.2.is_some()));
                    let before_open = pieces.get(k + 1).is_some_and(|p| p.2.is_some()) || (c.closed() && k + 1 == pieces.len() && pieces[0].2.is_some());
                    if first || after_open {
                        painter.line_segment([s(outer[0]), s(inner[0])], edge);
                    }
                    if last || before_open {
                        painter.line_segment([s(*outer.last().unwrap()), s(*inner.last().unwrap())], edge);
                    }
                }
                Some(o) => {
                    let (p0, p1) = (c.at(*t0, 0.0), c.at(*t1, 0.0));
                    if o.kind == OpeningKind::Window {
                        let wc = Color32::from_rgb(150, 200, 255);
                        painter.line_segment([s(c.at(*t0, t)), s(c.at(*t1, t))], Stroke::new(1.0, wc));
                        painter.line_segment([s(c.at(*t0, -t)), s(c.at(*t1, -t))], Stroke::new(1.0, wc));
                        painter.line_segment([s(p0), s(p1)], Stroke::new(1.5, wc));
                    } else {
                        let dc = Color32::from_rgb(240, 200, 120);
                        let wdt = ((p1[0] - p0[0]).powi(2) + (p1[1] - p0[1]).powi(2)).sqrt();
                        let h = c.at(*t0, -t);
                        let ctr = c.c.f();
                        let inw = [ctr[0] - h[0], ctr[1] - h[1]];
                        let il = (inw[0] * inw[0] + inw[1] * inw[1]).sqrt().max(1e-9);
                        painter.line_segment([s(h), s([h[0] + inw[0] / il * wdt, h[1] + inw[1] / il * wdt])], Stroke::new(1.5, dc));
                    }
                }
            }
        }
        if selected {
            let cc = s(c.c.f());
            painter.circle_filled(cc, 2.5, SEL);
            painter.line_segment([cc, s(c.points(0.0)[0])], Stroke::new(1.0, SEL));
            let label = match c.kind {
                CurveKind::Oval => format!("{} × {} U", c.rx.fmt_frac(), c.ry.fmt_frac()),
                _ => format!("r = {} U · {}", c.rx.fmt_frac(), app.doc.unit.fmt_mm(&c.rx)),
            };
            painter.text(cc + vec2(6.0, -6.0), Align2::LEFT_BOTTOM, label, FontId::monospace(11.0), SEL);
        }
    }
    // columns
    for (ci, c) in app.doc.columns.iter().enumerate().filter(|(_, c)| c.level == lv) {
        let r = (c.diameter.to_f64() / 2.0 * cam.scale) as f32;
        let col = if app.sel == Some(Sel::Column(ci)) { SEL } else if heat { hcol(Sel::Column(ci)) } else { WALL };
        painter.circle_filled(s(c.at.f()), r.max(2.0), col);
        painter.circle_stroke(s(c.at.f()), r.max(2.0), Stroke::new(1.0, WALL_EDGE));
    }
    // roofs over this storey (dashed, plan convention for elements above the cut)
    for (ri, r) in app.doc.roofs.iter().enumerate().filter(|(_, r)| r.level == lv) {
        let col = if app.sel == Some(Sel::Roof(ri)) { SEL } else if heat { hcol(Sel::Roof(ri)) } else { ROOF };
        let st = Stroke::new(1.2, col);
        let (lo, hi) = roof_rect(r);
        let [cx, cy] = r.c.f();
        let (hx, hy) = (r.hx.to_f64(), r.hy.to_f64());
        let corners = [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]];
        let dashed = |pts: Vec<[f64; 2]>| Shape::dashed_line(&pts.into_iter().map(s).collect::<Vec<_>>(), st, 6.0, 4.0);
        let ell = |k: f64, kx: f64| (0..=64).map(|i| { let a = i as f64 / 64.0 * std::f64::consts::TAU; [cx + k * kx * hx * a.cos(), cy + k * hy * a.sin()] }).collect::<Vec<_>>();
        if r.kind == RoofKind::Dome {
            painter.extend(dashed(ell(1.0, 1.0)));
            for k in [0.45, 0.8] {
                painter.add(Shape::line(ell(k, 1.0).into_iter().map(s).collect(), Stroke::new(0.6, col.gamma_multiply(0.6))));
            }
        } else {
            let mut c4 = corners.to_vec();
            c4.push(corners[0]);
            painter.extend(dashed(c4));
        }
        let ridge = |l: f64| if r.ridge_x { ([cx - l, cy], [cx + l, cy]) } else { ([cx, cy - l], [cx, cy + l]) };
        match r.kind {
            RoofKind::Gable => {
                let (a, b) = ridge(hx.max(hy));
                painter.line_segment([s(a), s(b)], st);
            }
            RoofKind::Hip => {
                let (a, b) = ridge((hx - hy).abs());
                painter.line_segment([s(a), s(b)], st);
                for c in corners {
                    let e = if (c[0] - a[0]).powi(2) + (c[1] - a[1]).powi(2) < (c[0] - b[0]).powi(2) + (c[1] - b[1]).powi(2) { a } else { b };
                    painter.line_segment([s(c), s(e)], Stroke::new(0.8, col));
                }
            }
            RoofKind::Shed => {
                let (a, b) = if r.ridge_x { ([cx, cy - hy * 0.6], [cx, cy + hy * 0.6]) } else { ([cx - hx * 0.6, cy], [cx + hx * 0.6, cy]) };
                painter.arrow(s(a), s(b) - s(a), st);
            }
            _ => {}
        }
        if let Some(g) = &r.glazing {
            let f = g.to_f64();
            let gs = Stroke::new(1.2, Color32::from_rgb(150, 200, 255));
            match r.kind {
                RoofKind::Dome => {
                    painter.add(Shape::closed_line(ell(f, 1.0).into_iter().map(s).collect(), gs));
                }
                RoofKind::Flat => {
                    painter.add(Shape::closed_line(poly(&[[cx - f * hx, cy - f * hy], [cx + f * hx, cy - f * hy], [cx + f * hx, cy + f * hy], [cx - f * hx, cy + f * hy]]), gs));
                }
                _ => {
                    // a skylight on each slope: f of the length × f/2 of the short span, centred on the slope
                    // (two of them glaze exactly f² of the plan, as the area schedule states)
                    let (bu, bv) = if r.ridge_x { (hx * f, hy * f / 2.0) } else { (hx * f / 2.0, hy * f) };
                    for sgn in [-1.0, 1.0] {
                        let (mx, my) = if r.ridge_x { (cx, cy + sgn * hy / 2.0) } else { (cx + sgn * hx / 2.0, cy) };
                        painter.add(Shape::closed_line(poly(&[[mx - bu, my - bv], [mx + bu, my - bv], [mx + bu, my + bv], [mx - bu, my + bv]]), gs));
                    }
                }
            }
        }
        if app.sel == Some(Sel::Roof(ri)) { painter.text(s([cx, cy]) + vec2(0.0, 12.0), Align2::CENTER_TOP, format!("{} roof{}", r.kind.name(), if r.kind == RoofKind::Flat { String::new() } else { format!(" · pitch {} · rise {} U", r.pitch.fmt_frac(), r.rise.fmt_frac()) }), FontId::monospace(10.0), col); }
    }
    // section line
    if let Some(sl) = &app.doc.section {
        let v = sl.pos.to_f64();
        let (a, b) = if sl.along_x { ([-doc_w * 0.03, v], [doc_w * 1.03, v]) } else { ([v, -doc_d * 0.03], [v, doc_d * 1.03]) };
        let sc = Color32::from_rgb(230, 90, 160);
        painter.extend(Shape::dashed_line(&[s(a), s(b)], Stroke::new(1.5, sc), 14.0, 4.0));
        let d = if sl.flip { -1.0 } else { 1.0 };
        let arrow = if sl.along_x { [0.0, d * 18.0 / cam.scale] } else { [d * 18.0 / cam.scale, 0.0] };
        for p in [a, b] {
            painter.arrow(s(p), s([p[0] + arrow[0], p[1] + arrow[1]]) - s(p), Stroke::new(2.0, sc));
            painter.text(s(p), Align2::CENTER_CENTER, "A", FontId::proportional(13.0), sc);
        }
    }
    // integer setting-out grid (§6.3): the finest grid 1/d U (d | M) with at least 10 px spacing
    if app.show_grid {
        let m = app.doc.lcm_m();
        let divs = divisors(&m, 200_000);
        if let Some(&dd) = divs.iter().filter(|d| cam.scale / **d as f64 >= 10.0).max() {
            let g = 1.0 / dd as f64;
            let gc = Color32::from_rgba_unmultiplied(120, 220, 160, 26);
            let (x0, x1) = (cam.w(rect, rect.left_top())[0].max(0.0), cam.w(rect, rect.right_bottom())[0].min(doc_w));
            let (y0, y1) = (cam.w(rect, rect.left_bottom())[1].max(0.0), cam.w(rect, rect.right_top())[1].min(doc_d));
            if (x1 - x0) / g < 600.0 && (y1 - y0) / g < 600.0 {
                let mut x = (x0 / g).ceil() * g;
                while x <= x1 {
                    painter.line_segment([s([x, y0]), s([x, y1])], Stroke::new(0.5, gc));
                    x += g;
                }
                let mut y = (y0 / g).ceil() * g;
                while y <= y1 {
                    painter.line_segment([s([x0, y]), s([x1, y])], Stroke::new(0.5, gc));
                    y += g;
                }
            }
            let step = Dim::frac(1, dd);
            painter.text(rect.right_bottom() + vec2(-10.0, -10.0), Align2::RIGHT_BOTTOM, format!("setting-out grid 1/{dd} U = {} · M = {} (×M → integers)", app.doc.unit.fmt_mm(&step), m.fmt_frac()), FontId::monospace(10.0), Color32::from_rgb(120, 220, 160));
        }
    }
    if heat {
        let mut y = rect.top() + 10.0;
        painter.text(pos2(rect.left() + 10.0, y), Align2::LEFT_TOP, "smoothness order (largest prime needed):", FontId::proportional(11.0), Color32::LIGHT_GRAY);
        for (o, l) in [(3, "≤ 3"), (5, "5"), (7, "7"), (11, "11"), (13, "13"), (17, "> 13")] {
            y += 15.0;
            painter.rect_filled(Rect::from_min_size(pos2(rect.left() + 12.0, y + 2.0), vec2(10.0, 10.0)), 2.0, crate::analysis::order_color(o));
            painter.text(pos2(rect.left() + 28.0, y), Align2::LEFT_TOP, l, FontId::monospace(11.0), Color32::LIGHT_GRAY);
        }
    }
    // proportion lens
    if app.tool == Tool::Lens {
        draw_lens(&painter, app, &s);
    }
    // scale bar
    {
        let bar = p * cam.scale;
        let o = rect.left_bottom() + vec2(16.0, -18.0);
        painter.line_segment([o, o + vec2(bar as f32, 0.0)], Stroke::new(2.0, Color32::WHITE));
        let m = Dim::int(app.doc.unit.subdivisions as u64);
        painter.text(o + vec2(0.0, -4.0), Align2::LEFT_BOTTOM, format!("1 trakt = {} U = {}", m.fmt_frac(), app.doc.unit.fmt_mm(&m)), FontId::monospace(10.0), Color32::LIGHT_GRAY);
    }

    // ── interaction
    let Some(hp) = resp.hover_pos() else {
        return;
    };
    let wpos = app.cam2.w(rect, hp);
    let sn = snap(app, wpos);
    if let Some(txt) = app.typed_submit.take() {
        handle_typed(app, &txt, &sn, wpos);
    }
    let s = |p: [f64; 2]| app.cam2.s(rect, p);
    let srect2 = |a: [f64; 2], b: [f64; 2]| Rect::from_two_pos(s(a), s(b));
    // crosshair & dynamic multiplicative grid ticks
    let sp = s(sn.f);
    painter.line_segment([pos2(rect.left(), sp.y), pos2(rect.right(), sp.y)], Stroke::new(0.5, Color32::from_white_alpha(28)));
    painter.line_segment([pos2(sp.x, rect.top()), pos2(sp.x, rect.bottom())], Stroke::new(0.5, Color32::from_white_alpha(28)));
    draw_grid_ticks(&painter, app, rect, sn.f);
    let marker = if sn.kind[0] == "object" || sn.kind[1] == "object" { OK } else { Color32::from_rgb(230, 190, 110) };
    painter.rect_stroke(Rect::from_center_size(sp, vec2(9.0, 9.0)), 0.0, Stroke::new(1.5, marker), StrokeKind::Middle);
    painter.text(sp + vec2(10.0, -10.0), Align2::LEFT_BOTTOM, format!("x {}  y {}", sn.p.x.fmt_frac(), sn.p.y.fmt_frac()), FontId::monospace(11.0), marker);

    let clicked = resp.clicked_by(egui::PointerButton::Primary);
    if resp.clicked_by(egui::PointerButton::Secondary) {
        app.pending = None;
    }
    let pv = preview_space(app);
    let md = max_den(app);
    let reach = 40.0 / app.cam2.scale;
    let thick = app.st.thick.clone();
    let height = app.st.height.clone();
    app.status = format!("snap: x {} ({}), y {} ({}) · grid denominators ≤ {}", sn.p.x.fmt_frac(), sn.kind[0], sn.p.y.fmt_frac(), sn.kind[1], max_den(app));

    if app.pending.is_some() && !matches!(app.tool, Tool::Select | Tool::Lens | Tool::Measure | Tool::Section) {
        app.status.push_str(" · type a value (e.g. 45, 3 trakt, 1500 mm) for an exact size");
    }

    match app.tool {
        Tool::Select => {
            let hs = handles(app);
            for (_, p) in &hs {
                painter.rect_filled(Rect::from_center_size(s(*p), vec2(8.0, 8.0)), 1.0, SEL);
            }
            if resp.drag_started_by(egui::PointerButton::Primary) {
                let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(hp);
                let pw = app.cam2.w(rect, press);
                let psn = snap(app, pw);
                let kind = hs.iter().find(|(_, p)| s(*p).distance(press) <= 7.0).map(|h| h.0).or_else(|| {
                    pick(app, pw).map(|e| {
                        app.sel = Some(e);
                        DragKind::Move(e)
                    })
                });
                if let Some(kind) = kind {
                    app.drag = Some(DragState { kind, base: app.doc.clone(), start: psn.p });
                }
            }
            if let Some(ds) = app.drag.clone() {
                let stopped = resp.drag_stopped();
                if resp.dragged_by(egui::PointerButton::Primary) || stopped {
                    match drag_preview(app, &ds, &sn, wpos, md) {
                        Ok(doc) => {
                            let what = match ds.kind {
                                DragKind::Move(e) => format!("move {e:?}: Δ = ({}, {}) U", crate::edit::Shift::between(&pv, &ds.start.x, &sn.p.x).map(|v| v.fmt()).unwrap_or_default(), crate::edit::Shift::between(&pv, &ds.start.y, &sn.p.y).map(|v| v.fmt()).unwrap_or_default()),
                                DragKind::WallEnd(i, _) => format!("wall {i}: L = {} U", doc.walls[i].fmt_len()),
                                DragKind::CurveR(i, _) => format!("curve {i}: r = {} × {} U", doc.curves[i].rx.fmt_frac(), doc.curves[i].ry.fmt_frac()),
                                DragKind::ArcEnd(i, _) => format!("arc {i}: {} + {} turn", doc.curves[i].a0.fmt_frac(), doc.curves[i].sweep.fmt_frac()),
                            };
                            app.status = format!("{what} · every coordinate checked by the engine · release to apply");
                            if stopped {
                                app.drag_commit = Some(doc);
                                app.drag = None;
                            } else {
                                app.drag_view = Some(doc);
                            }
                        }
                        Err(e) => {
                            app.status = format!("✖ {e} (release cancels)");
                            painter.circle_stroke(sp, 10.0, Stroke::new(2.0, BAD));
                            if stopped {
                                app.drag = None;
                            }
                        }
                    }
                }
            } else if clicked {
                app.sel = pick(app, wpos);
            }
        }
        Tool::Lens => {
            if clicked {
                if let Some(e) = pick(app, wpos) {
                    if crate::analysis::primary(&app.doc, e).is_none() {
                        app.status = "✖ this element has no exact characteristic length".into();
                    } else {
                        app.lens = match app.lens {
                            (Some(a), None) if a != e => (Some(a), Some(e)),
                            _ => (Some(e), None),
                        };
                    }
                }
            }
            if app.status.starts_with("snap") {
                app.status = match app.lens {
                    (None, _) => "proportion lens: click an element (A)".into(),
                    (Some(_), None) => "proportion lens: every label shows its ratio to A · click a second element (B)".into(),
                    (Some(_), Some(_)) => "proportion lens: A:B and every other pair with the same ratio (dashed) · click to start again".into(),
                };
            }
        }
        Tool::Section => {
            if let Some(a) = app.pending.clone() {
                let d = [sn.f[0] - a.x.to_f64(), sn.f[1] - a.y.to_f64()];
                let along_x = d[0].abs() >= d[1].abs();
                let (p0, p1) = if along_x { (a.f(), [sn.f[0], a.y.to_f64()]) } else { (a.f(), [a.x.to_f64(), sn.f[1]]) };
                painter.arrow(s(p0), s(p1) - s(p0), Stroke::new(2.0, Color32::from_rgb(230, 90, 160)));
                app.status = "section: the view looks to the left of the drawn direction · click to place".into();
                if clicked {
                    let flip = if along_x { d[0] < 0.0 } else { d[1] > 0.0 };
                    app.checkpoint();
                    app.doc.section = Some(crate::model::SectionLine { along_x, pos: if along_x { a.y.clone() } else { a.x.clone() }, flip });
                    app.cam_sec.fit = true;
                    app.pending = None;
                    if app.view != crate::app::ViewMode::Section {
                        app.view = crate::app::ViewMode::SplitSection;
                    }
                }
            } else if clicked {
                app.pending = Some(sn.p.clone());
            }
        }
        Tool::Wall => {
            if let Some(a) = app.pending.clone() {
                let delta = [sn.f[0] - a.x.to_f64(), sn.f[1] - a.y.to_f64()];
                let ang = delta[1].abs().atan2(delta[0].abs());
                // choose the nearest admissible direction: an axis or a smooth slope q:p
                let mut best: (f64, Option<(u64, u64)>) = (ang.min(std::f64::consts::FRAC_PI_2 - ang), None);
                for (q, p) in wall_slopes(app.doc.space.k) {
                    let e = ((p as f64).atan2(q as f64) - ang).abs();
                    if e < best.0 - 0.01 {
                        best = (e, Some((q, p)));
                    }
                }
                if let Some((q, p)) = best.1 {
                    match diag_candidate(&pv, &a, delta, q, p, md) {
                        Some((d, b)) => {
                            let len = smooth::Surd { sq: d.mul(&d).mul(&Dim::int(p * p + q * q)) };
                            let (pa, pb) = (s(a.f()), s(b.f()));
                            let exact = len.exact().is_some();
                            painter.line_segment([pa, pb], Stroke::new(((thick.to_f64() * app.cam2.scale) as f32).max(2.0), if exact { OK } else { Color32::from_rgb(150, 200, 255) }.gamma_multiply(0.6)));
                            let label = format!("L = {} U ≈ {:.0} mm · slope {q}:{p} ({:.2}°){}", len.fmt(), len.to_f64() * app.doc.unit.unit_m_f64() * 1000.0, (p as f64).atan2(q as f64).to_degrees(), if exact { " · Pythagorean, exact" } else { " · surd" });
                            painter.text(pa.lerp(pb, 0.5) + vec2(0.0, -14.0), Align2::CENTER_BOTTOM, &label, FontId::monospace(12.0), Color32::WHITE);
                            app.status = format!("{label} · leg unit d = {} U, L² = d²·{} · click to place", d.fmt_frac(), p * p + q * q);
                            if clicked {
                                app.checkpoint();
                                match app.doc.add_wall_diag(a, &d, q, p, delta[0] >= 0.0, delta[1] >= 0.0, thick, height) {
                                    Ok(i) => app.pending = Some(app.doc.walls[i].b.clone()),
                                    Err(e) => app.status = format!("✖ {e}"),
                                }
                            }
                        }
                        None => {
                            painter.line_segment([s(a.f()), sp], Stroke::new(2.0, BAD));
                            app.status = format!("✖ no end point on slope {q}:{p} passes the engine here");
                        }
                    }
                    return;
                }
                let horiz = delta[0].abs() >= delta[1].abs();
                let (sa, sb) = if horiz { (&a.x, &sn.p.x) } else { (&a.y, &sn.p.y) };
                match validate_len(&pv, sa, sb, reach, md) {
                    Some((b_s, len, snapped)) if !len.is_zero() => {
                        let b = if horiz { P2::new(b_s, a.y.clone()) } else { P2::new(a.x.clone(), b_s) };
                        let (pa, pb) = (s(a.f()), s(b.f()));
                        painter.line_segment([pa, pb], Stroke::new(((thick.to_f64() * app.cam2.scale) as f32).max(2.0), if snapped { Color32::from_rgb(230, 190, 110) } else { OK }.gamma_multiply(0.6)));
                        let label = format!("L = {} U = {}{}", len.fmt_frac(), app.doc.unit.fmt_mm(&len), if snapped { "  [Proportional Snap]" } else { "" });
                        painter.text(pa.lerp(pb, 0.5) + vec2(0.0, -14.0), Align2::CENTER_BOTTOM, &label, FontId::monospace(12.0), Color32::WHITE);
                        app.status = format!("{label} · vector {} · click to place, Esc/right-click to stop", len.fmt_vec(app.doc.space.n()));
                        if clicked {
                            app.checkpoint();
                            match app.doc.add_wall(a, b.clone(), thick, height) {
                                Ok(_) => app.pending = Some(b),
                                Err(e) => app.status = format!("✖ {e}"),
                            }
                        }
                    }
                    _ => {
                        painter.line_segment([s(a.f()), sp], Stroke::new(2.0, BAD));
                        app.status = "✖ length rejected by the engine (early exit) and no snap candidate within budget".into();
                    }
                }
            } else if clicked {
                app.pending = Some(sn.p.clone());
            }
        }
        Tool::Room => {
            if let Some(a) = app.pending.clone() {
                let vx = validate_len(&pv, &a.x, &sn.p.x, reach, md);
                let vy = validate_len(&pv, &a.y, &sn.p.y, reach, md);
                match (vx, vy) {
                    (Some((bx, w, sx)), Some((by, h, sy))) if !w.is_zero() && !h.is_zero() => {
                        let b = P2::new(bx, by);
                        let r = Rect::from_two_pos(s(a.f()), s(b.f()));
                        painter.rect_stroke(r, 0.0, Stroke::new(2.0, if sx || sy { Color32::from_rgb(230, 190, 110) } else { OK }), StrokeKind::Middle);
                        let area = w.mul(&h);
                        let label = format!("{} × {} U  ·  A = {} U² ({:.2} m²)  ·  w:h = {}", w.fmt_frac(), h.fmt_frac(), area.fmt_frac(), area.to_f64() * app.doc.unit.unit_m_f64().powi(2), w.div(&h).fmt_frac());
                        painter.text(r.center_top() + vec2(0.0, -6.0), Align2::CENTER_BOTTOM, &label, FontId::monospace(12.0), Color32::WHITE);
                        app.status = label;
                        if clicked {
                            app.checkpoint();
                            let name = format!("Room {}", app.doc.rooms.len() + 1);
                            if let Err(e) = app.doc.add_room(a, b, thick, height, name) {
                                app.status = format!("✖ {e}");
                            }
                            app.pending = None;
                        }
                    }
                    _ => {
                        painter.rect_stroke(Rect::from_two_pos(s(a.f()), sp), 0.0, Stroke::new(2.0, BAD), StrokeKind::Middle);
                    }
                }
            } else if clicked {
                app.pending = Some(sn.p.clone());
            }
        }
        Tool::Column => {
            let r = (app.st.col_d.to_f64() / 2.0 * app.cam2.scale) as f32;
            painter.circle_stroke(sp, r.max(2.0), Stroke::new(1.5, OK));
            if clicked {
                app.checkpoint();
                let n = app.doc.space.n();
                let mut c = crate::model::Column { level: app.doc.active_level, at: sn.p.clone(), diameter: app.st.col_d.clone(), height };
                for d in [&mut c.at.x, &mut c.at.y, &mut c.diameter, &mut c.height] {
                    d.embed(n);
                }
                app.doc.columns.push(c);
            }
        }
        Tool::Guide => {
            let v = app.st.vertical;
            let (a, b) = if v { ([sn.f[0], 0.0], [sn.f[0], doc_d]) } else { ([0.0, sn.f[1]], [doc_w, sn.f[1]]) };
            painter.line_segment([s(a), s(b)], Stroke::new(1.0, GUIDE));
            if clicked {
                app.checkpoint();
                let pos = if v { sn.p.x.clone() } else { sn.p.y.clone() };
                app.doc.guides.push(crate::model::Guide { vertical: v, pos });
            }
        }
        Tool::Divide => {
            let v = app.st.vertical;
            let cands = coord_candidates(&app.doc, v);
            let u = if v { wpos[0] } else { wpos[1] };
            if let Some(i) = cands.windows(2).position(|w| w[0].to_f64() <= u && u < w[1].to_f64()) {
                let (c0, c1) = (cands[i].clone(), cands[i + 1].clone());
                let (f0, f1) = (c0.to_f64(), c1.to_f64());
                let r = if v { srect2([f0, 0.0], [f1, doc_d]) } else { srect2([0.0, f0], [doc_w, f1]) };
                painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(60, 170, 190, 30));
                let n = app.st.divide_n;
                let span = (f1 - f0) / n as f64;
                for k in 1..n {
                    let x = f0 + span * k as f64;
                    let (a, b) = if v { ([x, 0.0], [x, doc_d]) } else { ([0.0, x], [doc_w, x]) };
                    painter.line_segment([s(a), s(b)], Stroke::new(1.0, GUIDE));
                }
                app.status = format!("divide span [{}, {}] U into {n}: step = span·{n}⁻¹ (exact group op); points via engine", c0.fmt_frac(), c1.fmt_frac());
                if clicked {
                    app.checkpoint();
                    let pts = app.doc.divide_span(&c0, &c1, n, v);
                    app.status = format!("created {} guide(s)", pts.len());
                }
            }
        }
        Tool::Opening => {
            let tol = 8.0 / app.cam2.scale;
            let near_curve = app.doc.curves.iter().enumerate().filter(|(_, c)| c.level == lv).find_map(|(ci, c)| {
                let [cx, cy] = c.c.f();
                let t = ((wpos[1] - cy) / c.ry.to_f64()).atan2((wpos[0] - cx) / c.rx.to_f64()).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU;
                let p = c.at(t, 0.0);
                (((p[0] - wpos[0]).powi(2) + (p[1] - wpos[1]).powi(2)).sqrt() <= tol + c.thick.to_f64() / 2.0).then_some((ci, t))
            });
            if nearest_wall(&app.doc, wpos, tol).is_none() && let Some((ci, t)) = near_curve {
                let c = app.doc.curves[ci].clone();
                // prefer simple angles: the smallest denominator within ~6 px along the wall
                let circ = std::f64::consts::TAU * c.rx.to_f64().max(c.ry.to_f64());
                let (a, af) = app.doc.space.snap_simplest(t, 360, 6.0 / app.cam2.scale / circ);
                let (a, af) = if af >= 1.0 - 1e-9 { (Dim::Zero, 0.0) } else { (a, af) };
                if let Some(item) = app.doc.catalog.get(app.st.catalog_idx).cloned()
                    && let Some((w, _)) = app.doc.snap_mm(&item.width_mm)
                    && let Some(span) = app.doc.curve_spans_for(&c, af, w.to_f64()).into_iter().next()
                {
                    let pts = c.points_range(af, af + span.to_f64(), 0.0);
                    painter.add(Shape::line(pts.iter().map(|p| s(*p)).collect(), Stroke::new(((c.thick.to_f64() * app.cam2.scale) as f32).max(3.0), OK.gamma_multiply(0.7))));
                    app.status = format!("{} in a curved wall: from {} turn, span {} turn (chord ≈ {} mm wide) · click to place", item.name, a.fmt_frac(), span.fmt_frac(), item.width_mm);
                    if clicked {
                        app.checkpoint();
                        if let Err(e) = app.doc.add_curve_opening(ci, &a, &item) {
                            app.status = format!("✖ {e}");
                            app.undo.pop();
                        }
                    }
                }
            } else if let Some(wi) = nearest_wall(&app.doc, wpos, tol) {
                let w = app.doc.walls[wi].clone();
                let item = app.doc.catalog.get(app.st.catalog_idx).cloned();
                if let (Some(item), Some((ow, err))) = (item.clone(), item.as_ref().and_then(|it| app.doc.snap_mm(&it.width_mm))) {
                    // orthogonal walls: the absolute axis coordinate (the engine takes |s − s0|);
                    // diagonal walls: the offset along the wall itself, a node of the multiplicative grid
                    let (sdim, a) = if w.is_diag() {
                        let (o, u, _) = w.frame();
                        let t = (wpos[0] - o[0]) * u[0] + (wpos[1] - o[1]) * u[1];
                        let (d, f) = app.doc.space.snap_cursor(t, md);
                        (d, f)
                    } else {
                        let sd = if w.horizontal() { sn.p.x.clone() } else { sn.p.y.clone() };
                        let a = sd.to_f64() - w.s0().to_f64();
                        (sd, a)
                    };
                    let q = wall_quad(&w, a, a + ow.to_f64());
                    painter.add(Shape::closed_line(q.iter().map(|p| s(*p)).collect(), Stroke::new(2.0, OK)));
                    app.status = format!("{}: width {} mm → {} U (snap ε {err:.2} mm) at s = {} U", item.name, item.width_mm, ow.fmt_frac(), sdim.fmt_frac());
                    if clicked {
                        app.checkpoint();
                        if let Err(e) = app.doc.add_opening(wi, &sdim, &item) {
                            app.status = format!("✖ {e}");
                            app.undo.pop();
                        }
                    }
                }
            }
        }
        Tool::Circle | Tool::Oval => {
            if let Some(c) = app.pending.clone() {
                let d = [sn.f[0] - c.x.to_f64(), sn.f[1] - c.y.to_f64()];
                let (rx, ry) = if app.tool == Tool::Circle {
                    let (r, _) = app.doc.space.snap_cursor((d[0] * d[0] + d[1] * d[1]).sqrt(), md);
                    (r.clone(), r)
                } else {
                    (app.doc.space.snap_cursor(d[0].abs(), md).0, app.doc.space.snap_cursor(d[1].abs(), md).0)
                };
                if !rx.is_zero() && !ry.is_zero() {
                    let (fx, fy) = (rx.to_f64(), ry.to_f64());
                    let [cx, cy] = c.f();
                    let pts: Vec<Pos2> = (0..=72).map(|k| { let a = k as f64 / 72.0 * std::f64::consts::TAU; s([cx + fx * a.cos(), cy + fy * a.sin()]) }).collect();
                    painter.add(Shape::line(pts, Stroke::new(((thick.to_f64() * app.cam2.scale) as f32).max(2.0), OK.gamma_multiply(0.6))));
                    painter.circle_filled(s([cx, cy]), 2.5, OK);
                    let label = if app.tool == Tool::Circle {
                        format!("r = {} U = {} · circumference π·{} U · area π·{} U²", rx.fmt_frac(), app.doc.unit.fmt_mm(&rx), rx.mul(&Dim::int(2)).fmt_frac(), rx.mul(&rx).fmt_frac())
                    } else {
                        format!("rx = {} U, ry = {} U · rx:ry = {} · area π·{} U²", rx.fmt_frac(), ry.fmt_frac(), rx.div(&ry).fmt_frac(), rx.mul(&ry).fmt_frac())
                    };
                    painter.text(s([cx, cy + fy]) + vec2(0.0, -8.0), Align2::CENTER_BOTTOM, &label, FontId::monospace(12.0), Color32::WHITE);
                    app.status = format!("{label} · radii are nodes of the multiplicative grid · click to place");
                    if clicked {
                        app.checkpoint();
                        let kind = if app.tool == Tool::Circle { CurveKind::Circle } else { CurveKind::Oval };
                        if let Err(e) = app.doc.add_curve(kind, c, rx, ry, Dim::Zero, Dim::one(), thick, height) {
                            app.status = format!("✖ {e}");
                        }
                        app.pending = None;
                    }
                }
            } else if clicked {
                app.pending = Some(sn.p.clone());
                app.arc = None;
            }
        }
        Tool::Arc => {
            if let Some(c) = app.pending.clone() {
                let [cx, cy] = c.f();
                let d = [wpos[0] - cx, wpos[1] - cy];
                let ad = smooth::smooth_dens(app.doc.space.k, 24).last().copied().unwrap_or(24);
                let (t, tf) = snap_turn(&app.doc.space, d, ad);
                match app.arc.clone() {
                    None => {
                        let (r, _) = app.doc.space.snap_cursor((d[0] * d[0] + d[1] * d[1]).sqrt(), md);
                        let rf = r.to_f64();
                        let pts: Vec<Pos2> = (0..=72).map(|k| { let a = k as f64 / 72.0 * std::f64::consts::TAU; s([cx + rf * a.cos(), cy + rf * a.sin()]) }).collect();
                        painter.add(Shape::dashed_line(&pts, Stroke::new(1.0, OK.gamma_multiply(0.5)), 4.0, 4.0));
                        let a0 = tf * std::f64::consts::TAU;
                        painter.line_segment([s([cx, cy]), s([cx + rf * a0.cos(), cy + rf * a0.sin()])], Stroke::new(1.5, OK));
                        app.status = format!("arc: r = {} U, start = {} turn ({:.2}°) · click to set the start", r.fmt_frac(), t.fmt_frac(), tf * 360.0);
                        painter.text(sp + vec2(10.0, 8.0), Align2::LEFT_TOP, format!("r {} · a0 {}", r.fmt_frac(), t.fmt_frac()), FontId::monospace(12.0), Color32::WHITE);
                        if clicked && !r.is_zero() {
                            app.arc = Some((r, t));
                        }
                    }
                    Some((r, a0)) => {
                        let rf = r.to_f64();
                        let (s0, mut s1) = (a0.to_f64(), tf);
                        if s1 <= s0 {
                            s1 += 1.0;
                        }
                        let pts: Vec<Pos2> = (0..=72).map(|k| { let a = (s0 + (s1 - s0) * k as f64 / 72.0) * std::f64::consts::TAU; s([cx + rf * a.cos(), cy + rf * a.sin()]) }).collect();
                        painter.add(Shape::line(pts, Stroke::new(((thick.to_f64() * app.cam2.scale) as f32).max(2.0), OK.gamma_multiply(0.6))));
                        let label = format!("arc r = {} U · {} → {} turn · sweep ≈ {:.2}°", r.fmt_frac(), a0.fmt_frac(), t.fmt_frac(), (s1 - s0) * 360.0);
                        painter.text(sp + vec2(10.0, 8.0), Align2::LEFT_TOP, &label, FontId::monospace(12.0), Color32::WHITE);
                        app.status = format!("{label} · angles snap to n/d turns (d ≤ {ad}, {}-smooth) · click to set the end", app.doc.space.k);
                        if clicked {
                            app.checkpoint();
                            if let Err(e) = app.doc.add_curve(CurveKind::Arc, c, r.clone(), r, a0, t, thick, height) {
                                app.status = format!("✖ {e}");
                            }
                            app.pending = None;
                            app.arc = None;
                        }
                    }
                }
            } else if clicked {
                app.pending = Some(sn.p.clone());
                app.arc = None;
            }
        }
        Tool::Stair => {
            if let Some(a) = app.pending.clone() {
                let d = [sn.f[0] - a.x.to_f64(), sn.f[1] - a.y.to_f64()];
                let dir = if d[0].abs() >= d[1].abs() { if d[0] >= 0.0 { 0 } else { 2 } } else if d[1] >= 0.0 { 1 } else { 3 };
                let shape = app.st.stair_shape;
                match app.doc.stair_plan(app.st.stair_risers, shape, &app.st.stair_w) {
                    Ok(pl) => {
                        let st = crate::model::Stair { level: lv, at: a.clone(), dir, width: app.st.stair_w.clone(), risers: pl.n as u32, riser: pl.riser.clone(), going: pl.going.clone(), run: pl.run.clone(), shape, sweep: pl.sweep.clone() };
                        draw_stair(&painter, &s, &st, OK);
                        let um = app.doc.unit.unit_m_f64() * 1000.0;
                        let label = match shape {
                            crate::model::StairShape::Spiral => format!("spiral: {} risers × {} U ({:.0} mm) · turn {} · walk-line going π·{} U", pl.n, pl.riser.fmt_frac(), pl.riser.to_f64() * um, pl.sweep.fmt_frac(), pl.going.fmt_frac()),
                            _ => format!("{} risers × {} U ({:.0} mm) · going {} U · run {} U = {}", pl.n, pl.riser.fmt_frac(), pl.riser.to_f64() * um, pl.going.fmt_frac(), pl.run.fmt_frac(), app.doc.unit.fmt_mm(&pl.run)),
                        };
                        painter.text(sp + vec2(10.0, 8.0), Align2::LEFT_TOP, &label, FontId::monospace(12.0), Color32::WHITE);
                        app.status = format!("{label} · direction follows the cursor · click to place (or type the number of risers)");
                        if clicked {
                            app.checkpoint();
                            if let Err(e) = app.doc.add_stair(a, dir, app.st.stair_w.clone(), app.st.stair_risers, shape) {
                                app.status = format!("✖ {e}");
                            }
                            app.pending = None;
                        }
                    }
                    Err(e) => app.status = format!("✖ {e}"),
                }
            } else if clicked {
                app.pending = Some(sn.p.clone());
            }
        }
        Tool::Roof => {
            if let Some(a) = app.pending.clone() {
                let vx = validate_span_centre(&pv, &a.x, &sn.p.x, reach, md);
                let vy = validate_span_centre(&pv, &a.y, &sn.p.y, reach, md);
                match (vx, vy) {
                    (Some((bx, w)), Some((by, h))) => {
                        let b = P2::new(bx, by);
                        let r = Rect::from_two_pos(s(a.f()), s(b.f()));
                        painter.rect_stroke(r, 0.0, Stroke::new(2.0, ROOF), StrokeKind::Middle);
                        let kind = app.st.roof_kind;
                        let short = if w.cmp_value(&h).is_ge() { h.clone() } else { w.clone() };
                        let rise = match kind {
                            RoofKind::Flat => Dim::Zero,
                            RoofKind::Shed => app.st.pitch.mul(&short),
                            _ => app.st.pitch.mul(&short).mul(&Dim::frac(1, 2)),
                        };
                        let label = format!("{} roof {} × {} U · pitch {} → rise {} U = {}", kind.name(), w.fmt_frac(), h.fmt_frac(), app.st.pitch.fmt_frac(), rise.fmt_frac(), app.doc.unit.fmt_mm(&rise));
                        painter.text(r.center_top() + vec2(0.0, -6.0), Align2::CENTER_BOTTOM, &label, FontId::monospace(12.0), Color32::WHITE);
                        app.status = format!("{label} · sits on top of storey {lv}");
                        if clicked {
                            app.checkpoint();
                            if let Err(e) = app.doc.add_roof_rect(kind, &a, &b, app.st.pitch.clone(), lv) {
                                app.status = format!("✖ {e}");
                            }
                            app.pending = None;
                        }
                    }
                    _ => {
                        painter.rect_stroke(Rect::from_two_pos(s(a.f()), sp), 0.0, Stroke::new(2.0, BAD), StrokeKind::Middle);
                    }
                }
            } else if clicked {
                app.pending = Some(sn.p.clone());
            }
        }
        Tool::Measure => {
            if let Some(a) = app.pending.clone() {
                painter.line_segment([s(a.f()), sp], Stroke::new(1.0, Color32::YELLOW));
                let dx = pv.combine(&a.x, &sn.p.x, true);
                let dy = pv.combine(&a.y, &sn.p.y, true);
                let f = |r: &Result<smooth::OpOk, smooth::OpErr>| match r {
                    Ok(o) => format!("{} U", o.result.fmt_frac()),
                    Err(_) => "∉ D_k (rejected)".into(),
                };
                let label = format!("Δx = {}   Δy = {}", f(&dx), f(&dy));
                painter.text(sp + vec2(10.0, 8.0), Align2::LEFT_TOP, &label, FontId::monospace(12.0), Color32::YELLOW);
                app.status = label.clone();
                if clicked {
                    for (name, r) in [("Δx", dx), ("Δy", dy)] {
                        match r {
                            Ok(o) => app.doc.push_log(true, format!("Measure {name} = {} U ({})", o.result.fmt_frac(), app.doc.unit.fmt_mm(&o.result)), o.trace),
                            Err(e) => app.doc.push_log(false, format!("Measure {name}: {}", e.reason), e.trace),
                        }
                    }
                    app.pending = None;
                }
            } else if clicked {
                app.pending = Some(sn.p.clone());
            }
        }
    }
}

/// Ticks of the dynamic multiplicative snap grid along the cursor's crosshair lines.
fn draw_grid_ticks(painter: &egui::Painter, app: &App, rect: Rect, at: [f64; 2]) {
    let md = max_den(app);
    let span = 140.0 / app.cam2.scale;
    let dens = smooth::smooth_dens(app.doc.space.k, md);
    for axis in 0..2 {
        let (lo, hi) = ((at[axis] - span).max(0.0), at[axis] + span);
        let mut seen = std::collections::HashSet::new();
        for &d in &dens {
            let (n0, n1) = ((lo * d as f64).ceil() as i64, (hi * d as f64).floor() as i64);
            if n1 - n0 > 400 {
                continue;
            }
            for n in n0.max(1)..=n1 {
                if smooth::factor_small(n as u128, app.doc.space.k).is_none() {
                    continue;
                }
                let v = n as f64 / d as f64;
                if !seen.insert((v * 1e6).round() as i64) {
                    continue;
                }
                let len = 7.0 - (d as f32).log2().min(5.0);
                let alpha = (1.0 - ((v - at[axis]).abs() / span) as f32).clamp(0.0, 1.0);
                let c = Color32::from_rgba_unmultiplied(230, 190, 110, (alpha * 200.0) as u8);
                let p = if axis == 0 { app.cam2.s(rect, [v, at[1]]) } else { app.cam2.s(rect, [at[0], v]) };
                let (a, b) = if axis == 0 { (p - vec2(0.0, len), p + vec2(0.0, len)) } else { (p - vec2(len, 0.0), p + vec2(len, 0.0)) };
                painter.line_segment([a, b], Stroke::new(1.0, c));
            }
        }
    }
}

fn dim_line(painter: &egui::Painter, app: &App, rect: Rect, w: &Wall) {
    let off = 14.0 / app.cam2.scale + w.thick.to_f64();
    let (a, b) = (wall_at(w, 0.0, -off), wall_at(w, w.len_f64(), -off));
    let (pa, pb) = (app.cam2.s(rect, a), app.cam2.s(rect, b));
    painter.line_segment([pa, pb], Stroke::new(1.0, SEL));
    for p in [pa, pb] {
        painter.circle_filled(p, 2.5, SEL);
    }
    let text = format!("{} U · {:.0} mm", w.fmt_len(), w.len_f64() * app.doc.unit.unit_m_f64() * 1000.0);
    let mid = pa.lerp(pb, 0.5);
    let (_, _, n) = w.frame();
    let dir = vec2(-n[0] as f32, n[1] as f32);
    let align = if dir.x.abs() > dir.y.abs() { if dir.x > 0.0 { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER } } else if dir.y > 0.0 { Align2::CENTER_TOP } else { Align2::CENTER_BOTTOM };
    painter.text(mid + dir * 5.0, align, text, FontId::monospace(11.0), SEL);
}

/// Directions a wall may take from its start point: the axes, plus the smooth slopes q:p whose
/// hypotenuse norm p²+q² is k-smooth (small legs, plus the exact Pythagorean ones).
pub fn wall_slopes(k: u32) -> Vec<(u64, u64)> {
    smooth::smooth_slopes(k, 24)
        .into_iter()
        .filter(|&(q, p)| {
            let n = p * p + q * q;
            let r = (n as f64).sqrt().round() as u64;
            q.max(p) <= 7 || r * r == n
        })
        .collect()
}

/// Diagonal preview: the leg unit d on the multiplicative grid nearest the cursor such that both end
/// coordinates a ± (d·q, d·p) pass the engine. Returns (d, b).
fn diag_candidate(sp: &Space, a: &P2, delta: [f64; 2], q: u64, p: u64, md: u64) -> Option<(Dim, P2)> {
    let (sx, sy) = (delta[0] >= 0.0, delta[1] >= 0.0);
    let nrm = ((p * p + q * q) as f64).sqrt();
    let l = (delta[0].abs() * q as f64 + delta[1].abs() * p as f64) / nrm;
    let df = l / nrm;
    let reach = df * 0.3 + 1.0;
    let mut nodes = sp.grid_nodes((df - reach).max(0.0), df + reach, md.max(4), 800);
    nodes.sort_by(|x, y| (x.1 - df).abs().total_cmp(&(y.1 - df).abs()));
    for (d, _) in nodes.into_iter().filter(|n| !n.0.is_zero()).take(80) {
        let (dx, dy) = (d.mul(&Dim::int(q)), d.mul(&Dim::int(p)));
        if (!sx && a.x.cmp_value(&dx).is_lt()) || (!sy && a.y.cmp_value(&dy).is_lt()) {
            continue;
        }
        let (Ok(bx), Ok(by)) = (sp.combine(&a.x, &dx, !sx), sp.combine(&a.y, &dy, !sy)) else { continue };
        return Some((d, P2::new(bx.result, by.result)));
    }
    None
}

/// Nearest node of the angular grid (turn fractions n/d, n and d k-smooth) to the angle of `v`.
fn snap_turn(sp: &Space, v: [f64; 2], max_den: u64) -> (Dim, f64) {
    let t = v[1].atan2(v[0]).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU;
    let (d, f) = sp.snap_cursor(t, max_den);
    if f >= 1.0 - 1e-9 { (Dim::Zero, 0.0) } else { (d, f) }
}

fn draw_stair(painter: &egui::Painter, s: &dyn Fn([f64; 2]) -> Pos2, st: &crate::model::Stair, col: Color32) {
    use crate::model::StairShape;
    let fill = Color32::from_rgba_unmultiplied(190, 200, 215, 25);
    let tread = Stroke::new(0.8, col.gamma_multiply(0.8));
    let g = st.going.to_f64();
    let u = st.dir_v();
    let off = |p: [f64; 2], d: f64| [p[0] + u[0] * d, p[1] + u[1] * d];
    let label = format!("UP {}×{}", st.risers, st.riser.fmt_frac());
    match st.shape {
        StairShape::Straight => {
            let q = st.quad();
            painter.add(Shape::convex_polygon(q.iter().map(|p| s(*p)).collect(), fill, Stroke::new(1.2, col)));
            for k in 1..st.risers.saturating_sub(1) {
                painter.line_segment([s(off(q[0], g * k as f64)), s(off(q[1], g * k as f64))], tread);
            }
            let [x, y] = st.at.f();
            let r = st.run.to_f64();
            let (a, b) = (s([x, y]), s([x + u[0] * r, y + u[1] * r]));
            painter.arrow(a, b - a, Stroke::new(1.2, col));
            painter.text(a, Align2::CENTER_TOP, label, FontId::monospace(10.0), col);
        }
        StairShape::U => {
            let (f1, f2, landing) = st.u_parts();
            for q in [&f1, &f2, &landing] {
                painter.add(Shape::convex_polygon(q.iter().map(|p| s(*p)).collect(), fill, Stroke::new(1.2, col)));
            }
            let m = st.risers / 2;
            for k in 1..m.saturating_sub(1) {
                for q in [&f1, &f2] {
                    painter.line_segment([s(off(q[0], g * k as f64)), s(off(q[1], g * k as f64))], tread);
                }
            }
            let mid = |q: &[[f64; 2]; 4], a: usize, b: usize| [(q[a][0] + q[b][0]) / 2.0, (q[a][1] + q[b][1]) / 2.0];
            let path = [mid(&f1, 0, 1), mid(&f1, 2, 3), mid(&landing, 0, 3), mid(&f2, 2, 3), mid(&f2, 0, 1)];
            painter.add(Shape::line(path[..4].iter().map(|p| s(*p)).collect(), Stroke::new(1.2, col)));
            painter.arrow(s(path[3]), s(path[4]) - s(path[3]), Stroke::new(1.2, col));
            painter.text(s(path[0]), Align2::CENTER_TOP, label, FontId::monospace(10.0), col);
        }
        StairShape::Spiral => {
            let [cx, cy] = st.centre();
            let r = st.width.to_f64();
            let circle: Vec<Pos2> = (0..=64).map(|k| { let a = k as f64 / 64.0 * std::f64::consts::TAU; s([cx + r * a.cos(), cy + r * a.sin()]) }).collect();
            painter.add(Shape::line(circle, Stroke::new(1.2, col)));
            for k in 0..st.risers.saturating_sub(1) {
                let w = st.wedge(k);
                painter.line_segment([s(w[0]), s(w[1])], tread);
            }
            let core: Vec<Pos2> = (0..=24).map(|k| { let a = k as f64 / 24.0 * std::f64::consts::TAU; s([cx + r * 0.18 * a.cos(), cy + r * 0.18 * a.sin()]) }).collect();
            painter.add(Shape::line(core, Stroke::new(1.0, col)));
            let a0 = st.start_angle();
            let sw = st.sweep.to_f64() * std::f64::consts::TAU;
            let walk: Vec<Pos2> = (0..=32).map(|k| { let a = a0 + sw * k as f64 / 32.0; s([cx + r * 0.6 * a.cos(), cy + r * 0.6 * a.sin()]) }).collect();
            let n = walk.len();
            painter.add(Shape::line(walk[..n - 1].to_vec(), Stroke::new(1.2, col)));
            painter.arrow(walk[n - 2], walk[n - 1] - walk[n - 2], Stroke::new(1.2, col));
            painter.text(s([cx, cy]), Align2::CENTER_CENTER, label, FontId::monospace(10.0), col);
        }
    }
}

/// Divisors of an integer M ∈ D_k (all exponents ≥ 0), up to `cap`.
fn divisors(m: &Dim, cap: u64) -> Vec<u64> {
    let mut out = vec![1u64];
    for (i, &e) in m.exps().iter().enumerate() {
        let p = crate::smooth::PRIMES[i] as u64;
        let mut next = vec![];
        for &d in &out {
            let mut v = d;
            for _ in 0..=e.max(0) {
                if v > cap {
                    break;
                }
                next.push(v);
                v *= p;
            }
        }
        out = next;
    }
    out
}

fn draw_lens(painter: &egui::Painter, app: &App, s: &dyn Fn([f64; 2]) -> Pos2) {
    use crate::analysis::{center, primary, ratio, same_ratio_pairs};
    let doc = &app.doc;
    let (ca, cb) = (Color32::from_rgb(90, 220, 240), Color32::from_rgb(240, 110, 220));
    let mark = |e: Sel, c: Color32| {
        if let Some(p) = center(doc, e) {
            painter.circle_stroke(s(p), 9.0, Stroke::new(2.0, c));
        }
    };
    let Some(a) = app.lens.0 else { return };
    mark(a, ca);
    match app.lens.1 {
        None => {
            // ratio of every other element of the storey to A
            for e in crate::analysis::elems(doc, Some(doc.active_level)) {
                if e == a {
                    continue;
                }
                if let (Some(r), Some(p)) = (ratio(doc, e, a), center(doc, e)) {
                    painter.text(s(p) + vec2(0.0, 10.0), Align2::CENTER_TOP, format!("{}·A", r.fmt_frac()), FontId::monospace(10.0), ca);
                }
            }
        }
        Some(b) => {
            mark(b, cb);
            let Some(r) = ratio(doc, a, b) else { return };
            for (x, y) in same_ratio_pairs(doc, doc.active_level, &r) {
                if (x, y) == (a, b) {
                    continue;
                }
                if let (Some(p), Some(q)) = (center(doc, x), center(doc, y)) {
                    painter.extend(Shape::dashed_line(&[s(p), s(q)], Stroke::new(1.2, Color32::from_rgb(240, 200, 90)), 5.0, 4.0));
                    painter.circle_stroke(s(p), 6.0, Stroke::new(1.5, Color32::from_rgb(240, 200, 90)));
                }
            }
            if let (Some(p), Some(q)) = (center(doc, a), center(doc, b)) {
                painter.line_segment([s(p), s(q)], Stroke::new(2.0, cb));
                let (na, nb) = (primary(doc, a).map(|x| x.0).unwrap_or(""), primary(doc, b).map(|x| x.0).unwrap_or(""));
                painter.text(s(p).lerp(s(q), 0.5) + vec2(0.0, -8.0), Align2::CENTER_BOTTOM, format!("A {na} : B {nb} = {} = {}", r.fmt_frac(), r.fmt_factors()), FontId::monospace(12.0), Color32::WHITE);
            }
        }
    }
}

/// Wall direction from the cursor delta: None = an axis, Some((q, p)) = a smooth slope.
fn wall_direction(k: u32, delta: [f64; 2]) -> Option<(u64, u64)> {
    let ang = delta[1].abs().atan2(delta[0].abs());
    let mut best: (f64, Option<(u64, u64)>) = (ang.min(std::f64::consts::FRAC_PI_2 - ang), None);
    for (q, p) in wall_slopes(k) {
        let e = ((p as f64).atan2(q as f64) - ang).abs();
        if e < best.0 - 0.01 {
            best = (e, Some((q, p)));
        }
    }
    best.1
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DragKind {
    Move(Sel),
    WallEnd(usize, bool),
    CurveR(usize, bool),
    ArcEnd(usize, bool),
}

#[derive(Clone)]
pub struct DragState {
    pub kind: DragKind,
    pub base: Doc,
    pub start: P2,
}

/// Editing handles of the selection: (kind, plan position).
fn handles(app: &App) -> Vec<(DragKind, [f64; 2])> {
    let mut v = vec![];
    match app.sel {
        Some(Sel::Wall(i)) => {
            if let Some(w) = app.doc.walls.get(i) {
                v.push((DragKind::WallEnd(i, false), w.a.f()));
                v.push((DragKind::WallEnd(i, true), w.b.f()));
            }
        }
        Some(Sel::Curve(i)) => {
            if let Some(c) = app.doc.curves.get(i) {
                let (a0, sw) = (c.a0.to_f64(), c.sweep.to_f64());
                match c.kind {
                    CurveKind::Oval => {
                        v.push((DragKind::CurveR(i, true), c.at(0.0, 0.0)));
                        v.push((DragKind::CurveR(i, false), c.at(0.25, 0.0)));
                    }
                    CurveKind::Circle => v.push((DragKind::CurveR(i, true), c.at(0.0, 0.0))),
                    CurveKind::Arc => {
                        v.push((DragKind::CurveR(i, true), c.at(a0 + sw / 2.0, 0.0)));
                        v.push((DragKind::ArcEnd(i, false), c.at(a0, 0.0)));
                        v.push((DragKind::ArcEnd(i, true), c.at(a0 + sw, 0.0)));
                    }
                }
            }
        }
        _ => {}
    }
    v
}

fn drag_preview(app: &App, ds: &DragState, sn: &Snapped, wpos: [f64; 2], md: u64) -> Result<Doc, String> {
    let base = &ds.base;
    let allow = app.st.allow_penalty;
    let sp = base.edit_space(allow);
    match ds.kind {
        DragKind::Move(e) => {
            let dx = crate::edit::Shift::between(&sp, &ds.start.x, &sn.p.x).ok_or("Δx ∉ D_k")?;
            let dy = crate::edit::Shift::between(&sp, &ds.start.y, &sn.p.y).ok_or("Δy ∉ D_k")?;
            if dx.is_zero() && dy.is_zero() {
                return Err("move the cursor".into());
            }
            base.moved(e, &dx, &dy, allow)
        }
        DragKind::WallEnd(i, end_b) => {
            let w = base.walls.get(i).ok_or("no wall")?;
            match &w.diag {
                None => base.wall_set_end(i, end_b, if w.horizontal() { &sn.p.x } else { &sn.p.y }, allow),
                Some(dg) => {
                    let (fixed, moving) = if end_b { (w.a.f(), w.b.f()) } else { (w.b.f(), w.a.f()) };
                    let u = [moving[0] - fixed[0], moving[1] - fixed[1]];
                    let ul = (u[0] * u[0] + u[1] * u[1]).sqrt().max(1e-9);
                    let lf = ((wpos[0] - fixed[0]) * u[0] + (wpos[1] - fixed[1]) * u[1]) / ul;
                    let df = lf / ((dg.p * dg.p + dg.q * dg.q) as f64).sqrt();
                    let (d, _) = base.space.snap_cursor(df, md.max(4));
                    base.wall_set_d(i, &d, end_b, allow)
                }
            }
        }
        DragKind::CurveR(i, xaxis) => {
            let c = base.curves.get(i).ok_or("no curve")?;
            let [cx, cy] = c.c.f();
            let (dx, dy) = (wpos[0] - cx, wpos[1] - cy);
            if c.kind == CurveKind::Oval {
                let (r, _) = base.space.snap_cursor(if xaxis { dx.abs() } else { dy.abs() }, md);
                if xaxis { base.set_curve_radii(i, &r, &c.ry) } else { base.set_curve_radii(i, &c.rx, &r) }
            } else {
                let (r, _) = base.space.snap_cursor((dx * dx + dy * dy).sqrt(), md);
                base.set_curve_radii(i, &r, &r)
            }
        }
        DragKind::ArcEnd(i, end) => {
            let c = base.curves.get(i).ok_or("no curve")?;
            let [cx, cy] = c.c.f();
            let ad = crate::smooth::smooth_dens(base.space.k, 24).last().copied().unwrap_or(24);
            let (t, _) = snap_turn(&base.space, [wpos[0] - cx, wpos[1] - cy], ad);
            let a1 = sp.combine(&c.a0, &c.sweep, false).map_err(|e| e.reason)?.result;
            let a1 = if a1.cmp_value(&Dim::one()).is_ge() { sp.combine(&a1, &Dim::one(), true).map_err(|e| e.reason)?.result } else { a1 };
            if end { base.set_arc_angles(i, &c.a0, &t, allow) } else { base.set_arc_angles(i, &t, &a1, allow) }
        }
    }
}

/// A value typed while drawing (after the first click): exact lengths instead of the cursor.
fn handle_typed(app: &mut App, txt: &str, sn: &Snapped, wpos: [f64; 2]) {
    let Some(a) = app.pending.clone() else {
        app.status = "type a value after the first click".into();
        return;
    };
    let allow = app.st.allow_penalty;
    let sp = app.doc.edit_space(allow);
    let delta = [sn.f[0] - a.x.to_f64(), sn.f[1] - a.y.to_f64()];
    let (sx, sy) = (delta[0] >= 0.0, delta[1] >= 0.0);
    let (thick, height) = (app.st.thick.clone(), app.st.height.clone());
    let res: Result<String, String> = (|| {
        let notes = |v: &[(Dim, Option<String>)]| v.iter().filter_map(|x| x.1.clone()).collect::<Vec<_>>().join("; ");
        match app.tool {
            Tool::Wall => {
                let v = app.doc.parse_lens(txt)?;
                let l = v[0].0.clone();
                app.checkpoint();
                match wall_direction(app.doc.space.k, delta) {
                    None => {
                        let horiz = delta[0].abs() >= delta[1].abs();
                        let b = if horiz {
                            P2::new(crate::edit::shift(&sp, &a.x, &crate::edit::Shift { mag: l.clone(), neg: !sx })?, a.y.clone())
                        } else {
                            P2::new(a.x.clone(), crate::edit::shift(&sp, &a.y, &crate::edit::Shift { mag: l.clone(), neg: !sy })?)
                        };
                        app.doc.add_wall(a, b.clone(), thick, height)?;
                        app.pending = Some(b);
                        Ok(format!("wall L = {} U {}", l.fmt_frac(), notes(&v)))
                    }
                    Some((q, p)) => {
                        let (d, note) = app.doc.diag_d_for_length(q, p, &l);
                        let i = app.doc.add_wall_diag(a, &d, q, p, sx, sy, thick, height)?;
                        app.pending = Some(app.doc.walls[i].b.clone());
                        Ok(format!("diagonal {q}:{p}, d = {} {}", d.fmt_frac(), note.unwrap_or_default()))
                    }
                }
            }
            Tool::Room | Tool::Roof => {
                let v = app.doc.parse_lens(txt)?;
                let (w, h) = (v[0].0.clone(), v.get(1).map(|x| x.0.clone()).unwrap_or_else(|| v[0].0.clone()));
                let b = P2::new(crate::edit::shift(&sp, &a.x, &crate::edit::Shift { mag: w.clone(), neg: !sx })?, crate::edit::shift(&sp, &a.y, &crate::edit::Shift { mag: h.clone(), neg: !sy })?);
                app.checkpoint();
                if app.tool == Tool::Room {
                    let name = format!("Room {}", app.doc.rooms.len() + 1);
                    app.doc.add_room(a, b, thick, height, name)?;
                } else {
                    let lv = app.doc.active_level;
                    app.doc.add_roof_rect(app.st.roof_kind, &a, &b, app.st.pitch.clone(), lv)?;
                }
                app.pending = None;
                Ok(format!("{} × {} U {}", w.fmt_frac(), h.fmt_frac(), notes(&v)))
            }
            Tool::Circle | Tool::Oval => {
                let v = app.doc.parse_lens(txt)?;
                let rx = v[0].0.clone();
                let ry = if app.tool == Tool::Oval { v.get(1).map(|x| x.0.clone()).unwrap_or_else(|| rx.clone()) } else { rx.clone() };
                app.checkpoint();
                let kind = if app.tool == Tool::Circle { CurveKind::Circle } else { CurveKind::Oval };
                app.doc.add_curve(kind, a, rx.clone(), ry.clone(), Dim::Zero, Dim::one(), thick, height)?;
                app.pending = None;
                Ok(format!("r = {} × {} U {}", rx.fmt_frac(), ry.fmt_frac(), notes(&v)))
            }
            Tool::Arc => match app.arc.clone() {
                None => {
                    let v = app.doc.parse_lens(txt)?;
                    let [cx, cy] = a.f();
                    let ad = crate::smooth::smooth_dens(app.doc.space.k, 24).last().copied().unwrap_or(24);
                    let (t, _) = snap_turn(&app.doc.space, [wpos[0] - cx, wpos[1] - cy], ad);
                    app.arc = Some((v[0].0.clone(), t.clone()));
                    Ok(format!("arc r = {} U, start {} turn — now type the sweep (e.g. 90° or 1/4)", v[0].0.fmt_frac(), t.fmt_frac()))
                }
                Some((r, a0)) => {
                    let (sw, note) = app.doc.parse_turn(txt)?;
                    let a1 = sp.combine(&a0, &sw, false).map_err(|e| e.reason)?.result;
                    app.checkpoint();
                    app.doc.add_curve(CurveKind::Arc, a, r.clone(), r, a0, a1, thick, height)?;
                    app.pending = None;
                    app.arc = None;
                    Ok(format!("arc sweep {} turn {}", sw.fmt_frac(), note.unwrap_or_default()))
                }
            },
            Tool::Stair => {
                let n: u32 = txt.trim().parse().map_err(|_| "type the number of risers")?;
                let dir = if delta[0].abs() >= delta[1].abs() { if sx { 0 } else { 2 } } else if sy { 1 } else { 3 };
                app.checkpoint();
                app.doc.add_stair(a, dir, app.st.stair_w.clone(), n, app.st.stair_shape)?;
                app.pending = None;
                Ok(format!("stair with {n} risers"))
            }
            _ => Err("this tool takes no typed value".into()),
        }
    })();
    match res {
        Ok(m) => app.status = format!("✔ typed: {m}"),
        Err(e) => {
            app.status = format!("✖ {e}");
            app.doc.push_log(false, format!("Typed '{txt}'"), vec![e]);
        }
    }
}
