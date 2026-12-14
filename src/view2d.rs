//! Plan view. All model values are exact `Dim`s; f64 is used here only to place pixels.

use crate::app::{App, Sel, Tool};
use crate::model::{Doc, OpeningKind, P2, Wall};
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
    v.sort_by(|a, b| a.to_f64().total_cmp(&b.to_f64()));
    v.dedup();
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

/// Render-only: pieces of a wall along its axis: (start, end, opening).
pub fn wall_pieces(w: &Wall) -> Vec<(f64, f64, Option<&crate::model::Opening>)> {
    let t = w.thick.to_f64() / 2.0;
    let s0 = w.s0().to_f64();
    let s1 = s0 + w.length.to_f64();
    let mut ops: Vec<_> = w.openings.iter().collect();
    ops.sort_by(|a, b| a.offset.to_f64().total_cmp(&b.offset.to_f64()));
    let mut out = vec![];
    let mut cur = s0 - t;
    for o in ops {
        let a = s0 + o.offset.to_f64();
        let b = a + o.width.to_f64();
        if a > cur {
            out.push((cur, a, None));
        }
        out.push((a, b, Some(o)));
        cur = b;
    }
    if s1 + t > cur {
        out.push((cur, s1 + t, None));
    }
    out
}

fn wall_rect(w: &Wall, a: f64, b: f64) -> ([f64; 2], [f64; 2]) {
    let t = w.thick.to_f64() / 2.0;
    if w.horizontal() {
        let y = w.a.y.to_f64();
        ([a, y - t], [b, y + t])
    } else {
        let x = w.a.x.to_f64();
        ([x - t, a], [x + t, b])
    }
}

fn pick(app: &App, w: [f64; 2]) -> Option<Sel> {
    let tol = 6.0 / app.cam2.scale;
    for (i, c) in app.doc.columns.iter().enumerate() {
        let [x, y] = c.at.f();
        if ((x - w[0]).powi(2) + (y - w[1]).powi(2)).sqrt() <= c.diameter.to_f64() / 2.0 + tol {
            return Some(Sel::Column(i));
        }
    }
    if let Some(i) = nearest_wall(&app.doc, w, tol) {
        return Some(Sel::Wall(i));
    }
    for (i, g) in app.doc.guides.iter().enumerate() {
        let d = if g.vertical { (g.pos.to_f64() - w[0]).abs() } else { (g.pos.to_f64() - w[1]).abs() };
        if d <= tol {
            return Some(Sel::Guide(i));
        }
    }
    for (i, r) in app.doc.rooms.iter().enumerate() {
        let [x, y] = r.min.f();
        if w[0] >= x && w[0] <= x + r.w.to_f64() && w[1] >= y && w[1] <= y + r.h.to_f64() {
            return Some(Sel::Room(i));
        }
    }
    None
}

fn nearest_wall(doc: &Doc, w: [f64; 2], tol: f64) -> Option<usize> {
    let mut best = None;
    for (i, wl) in doc.walls.iter().enumerate() {
        let s0 = wl.s0().to_f64();
        let (lo, hi) = wall_rect(wl, s0, s0 + wl.length.to_f64());
        let dx = (lo[0] - w[0]).max(w[0] - hi[0]).max(0.0);
        let dy = (lo[1] - w[1]).max(w[1] - hi[1]).max(0.0);
        let d = (dx * dx + dy * dy).sqrt();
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
    // rooms
    for (ri, r) in app.doc.rooms.iter().enumerate() {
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
    // walls
    for (wi, w) in app.doc.walls.iter().enumerate() {
        let selected = app.sel == Some(Sel::Wall(wi));
        let t = w.thick.to_f64() / 2.0;
        for (a, b, op) in wall_pieces(w) {
            let (lo, hi) = wall_rect(w, a, b);
            let r = srect(lo, hi);
            match op {
                None => {
                    painter.rect_filled(r, 0.0, WALL);
                    painter.rect_stroke(r, 0.0, Stroke::new(1.0, if selected { SEL } else { WALL_EDGE }), StrokeKind::Inside);
                }
                Some(o) if o.kind == OpeningKind::Window => {
                    painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_rgb(150, 200, 255)), StrokeKind::Inside);
                    let (m0, m1) = if w.horizontal() { ([a, w.a.y.to_f64()], [b, w.a.y.to_f64()]) } else { ([w.a.x.to_f64(), a], [w.a.x.to_f64(), b]) };
                    painter.line_segment([s(m0), s(m1)], Stroke::new(1.5, Color32::from_rgb(150, 200, 255)));
                }
                Some(_) => {
                    // door: leaf + swing arc
                    let width = b - a;
                    let (hinge, leaf_end, arc): ([f64; 2], [f64; 2], Vec<[f64; 2]>) = if w.horizontal() {
                        let y = w.a.y.to_f64() + t;
                        let h = [a, y];
                        (h, [a, y + width], (0..=16).map(|k| { let th = k as f64 / 16.0 * std::f64::consts::FRAC_PI_2; [a + width * th.cos(), y + width * th.sin()] }).collect())
                    } else {
                        let x = w.a.x.to_f64() + t;
                        let h = [x, a];
                        (h, [x + width, a], (0..=16).map(|k| { let th = k as f64 / 16.0 * std::f64::consts::FRAC_PI_2; [x + width * th.sin(), a + width * th.cos()] }).collect())
                    };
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
    // columns
    for (ci, c) in app.doc.columns.iter().enumerate() {
        let r = (c.diameter.to_f64() / 2.0 * cam.scale) as f32;
        let col = if app.sel == Some(Sel::Column(ci)) { SEL } else { WALL };
        painter.circle_filled(s(c.at.f()), r.max(2.0), col);
        painter.circle_stroke(s(c.at.f()), r.max(2.0), Stroke::new(1.0, WALL_EDGE));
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
    let s = |p: [f64; 2]| app.cam2.s(rect, p);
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

    match app.tool {
        Tool::Select => {
            if clicked {
                app.sel = pick(app, wpos);
            }
        }
        Tool::Wall => {
            if let Some(a) = app.pending.clone() {
                let horiz = (sn.f[0] - a.x.to_f64()).abs() >= (sn.f[1] - a.y.to_f64()).abs();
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
                let mut c = crate::model::Column { at: sn.p.clone(), diameter: app.st.col_d.clone(), height };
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
                let r = if v { srect([f0, 0.0], [f1, doc_d]) } else { srect([0.0, f0], [doc_w, f1]) };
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
            if let Some(wi) = nearest_wall(&app.doc, wpos, tol) {
                let w = app.doc.walls[wi].clone();
                let item = app.doc.catalog.get(app.st.catalog_idx).cloned();
                if let (Some(item), Some((ow, err))) = (item.clone(), item.as_ref().and_then(|it| app.doc.snap_mm(&it.width_mm))) {
                    let sdim = if w.horizontal() { sn.p.x.clone() } else { sn.p.y.clone() };
                    let a = sdim.to_f64();
                    let (lo, hi) = wall_rect(&w, a, a + ow.to_f64());
                    painter.rect_stroke(srect(lo, hi), 0.0, Stroke::new(2.0, OK), StrokeKind::Middle);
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
    let (a, b) = if w.horizontal() {
        let y = w.a.y.to_f64() - off;
        ([w.a.x.to_f64(), y], [w.b.x.to_f64(), y])
    } else {
        let x = w.a.x.to_f64() - off;
        ([x, w.a.y.to_f64()], [x, w.b.y.to_f64()])
    };
    let (pa, pb) = (app.cam2.s(rect, a), app.cam2.s(rect, b));
    painter.line_segment([pa, pb], Stroke::new(1.0, SEL));
    for p in [pa, pb] {
        painter.circle_filled(p, 2.5, SEL);
    }
    let text = format!("{} U · {}", w.length.fmt_frac(), app.doc.unit.fmt_mm(&w.length));
    let mid = pa.lerp(pb, 0.5);
    if w.horizontal() {
        painter.text(mid + vec2(0.0, 4.0), Align2::CENTER_TOP, text, FontId::monospace(11.0), SEL);
    } else {
        painter.text(mid - vec2(6.0, 0.0), Align2::RIGHT_CENTER, text, FontId::monospace(11.0), SEL);
    }
}
