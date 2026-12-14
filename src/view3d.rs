//! 3D model view: walls (straight, diagonal, curved; cut by openings), columns, stairs, slabs and roofs,
//! stacked by storey elevation. GPU depth-buffered, with a painter's-algorithm software fallback.

use crate::app::{App, Sel};
use crate::model::OpeningKind;
use crate::joins::{bbox, piece_quad, wall_ends};
use crate::view2d::{wall_at, wall_pieces};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, pos2};

pub struct Cam3 {
    pub yaw: f64,
    pub pitch: f64,
    pub dist: f64,
    pub target: [f64; 3],
}

impl Default for Cam3 {
    fn default() -> Self {
        Cam3 { yaw: -2.1, pitch: 0.62, dist: 720.0, target: [315.0, 150.0, 0.0] }
    }
}

type V3 = [f64; 3];
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-12);
    [a[0] / l, a[1] / l, a[2] / l]
}

struct Poly {
    pts: Vec<V3>,
    color: Color32,
    cull: bool,
    edge: bool,
}

fn boxq(out: &mut Vec<Poly>, lo: V3, hi: V3, color: Color32) {
    let q = [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]];
    prism(out, &q, lo[2], hi[2], color, true);
}

/// Extrude a convex footprint between z0 and z1 (top, bottom and the side faces).
fn prism(out: &mut Vec<Poly>, q: &[[f64; 2]], z0: f64, z1: f64, color: Color32, edge: bool) {
    let n = q.len();
    out.push(Poly { pts: q.iter().map(|p| [p[0], p[1], z1]).collect(), color, cull: false, edge });
    out.push(Poly { pts: q.iter().rev().map(|p| [p[0], p[1], z0]).collect(), color, cull: false, edge });
    for i in 0..n {
        let (a, b) = (q[i], q[(i + 1) % n]);
        out.push(Poly { pts: vec![[a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]], color, cull: false, edge });
    }
}

fn visible(app: &App, level: usize) -> bool {
    app.st.show_upper || level <= app.doc.active_level
}

const SELC: Color32 = Color32::from_rgb(255, 180, 90);
const WALLC: Color32 = Color32::from_rgb(226, 220, 205);

/// Faces to draw plus explicit outline segments (walls are outlined as whole elements, so the
/// internal seams between the boxes a wall is split into at its openings never show).
fn build(app: &App) -> (Vec<Poly>, Vec<Poly>, Vec<[V3; 2]>) {
    let doc = &app.doc;
    let mut lines: Vec<[V3; 2]> = vec![];
    let mut flat = vec![];
    let mut polys = vec![];
    let (w, d) = (doc.total_width().to_f64(), doc.plot_depth.to_f64());
    flat.push(Poly { pts: vec![[0.0, 0.0, 0.0], [w, 0.0, 0.0], [w, d, 0.0], [0.0, d, 0.0]], color: Color32::from_rgb(52, 66, 56), cull: false, edge: true });
    for r in doc.rooms.iter().filter(|r| visible(app, r.level)) {
        let [x, y] = r.min.f();
        let (rw, rh) = (r.w.to_f64(), r.h.to_f64());
        let z = doc.z0(r.level);
        let q = [[x, y], [x + rw, y], [x + rw, y + rh], [x, y + rh]];
        if r.level == 0 {
            flat.push(Poly { pts: q.iter().map(|p| [p[0], p[1], 0.05]).collect(), color: Color32::from_rgb(150, 132, 108), cull: false, edge: false });
        } else {
            // floor slab of an upper storey
            prism(&mut polys, &q, z - 1.0, z + 0.05, Color32::from_rgb(170, 150, 124), true);
        }
    }
    let ends = wall_ends(doc);
    for (wi, wl) in doc.walls.iter().enumerate() {
        if !visible(app, wl.level) {
            continue;
        }
        let e = &ends[wi];
        let sel = app.sel == Some(Sel::Wall(wi));
        let base = if sel { SELC } else { WALLC };
        let t = wl.thick.to_f64() / 2.0;
        let h = wl.height.to_f64();
        let z0 = doc.z0(wl.level);
        // map (along-axis s, across-axis offset c, height z) → world
        let at = |s: f64, c: f64, z: f64| -> V3 {
            let p = wall_at(wl, s, c);
            [p[0], p[1], z0 + z]
        };
        for (a, b, op) in wall_pieces(wl) {
            let q = piece_quad(wl, e, a, b);
            match op {
                None => prism(&mut polys, &q, z0, z0 + h, base, false),
                Some(o) => {
                    let (sill, head) = (o.sill.to_f64(), o.head.to_f64());
                    if sill > 0.0 {
                        prism(&mut polys, &q, z0, z0 + sill, base, false);
                    }
                    if head < h {
                        prism(&mut polys, &q, z0 + head, z0 + h, base, false);
                    }
                    // opening reveal: jambs, sill and head lines on both faces + through the thickness
                    for c in [-t, t] {
                        for s in [a, b] {
                            lines.push([at(s, c, sill), at(s, c, head)]);
                        }
                        for z in [sill, head] {
                            if z > 0.0 && z < h {
                                lines.push([at(a, c, z), at(b, c, z)]);
                            }
                        }
                    }
                    for s in [a, b] {
                        for z in [sill, head] {
                            if z > 0.0 && z < h {
                                lines.push([at(s, -t, z), at(s, t, z)]);
                            }
                        }
                    }
                    if o.kind == OpeningKind::Window {
                        polys.push(Poly { pts: vec![at(a, 0.0, sill), at(b, 0.0, sill), at(b, 0.0, head), at(a, 0.0, head)], color: Color32::from_rgba_unmultiplied(120, 180, 240, 110), cull: false, edge: false });
                    }
                }
            }
        }
        if wl.is_diag() {
            // a diagonal wall is outlined on its own (the union filter below works on orthogonal boxes)
            let q = piece_quad(wl, e, 0.0, wl.len_f64());
            for i in 0..4 {
                let (p, r) = (q[i], q[(i + 1) % 4]);
                // the mitred end edges of joined ends are not outlines
                let joined = (i == 3 && e.j0) || (i == 1 && e.j1);
                if !joined {
                    for z in [z0, z0 + h] {
                        lines.push([[p[0], p[1], z], [r[0], r[1], z]]);
                    }
                }
                lines.push([[p[0], p[1], z0], [p[0], p[1], z0 + h]]);
            }
        }
    }
    wall_outlines(app, &mut lines);
    for (ci, c) in doc.curves.iter().enumerate() {
        if !visible(app, c.level) {
            continue;
        }
        let col = if app.sel == Some(Sel::Curve(ci)) { SELC } else { WALLC };
        let t = c.thick.to_f64() / 2.0;
        let (z0, z1) = (doc.z0(c.level), doc.z0(c.level) + c.height.to_f64());
        let pieces = c.pieces();
        let line = |lines: &mut Vec<[V3; 2]>, p: [f64; 2], q: [f64; 2], z: f64| lines.push([[p[0], p[1], z], [q[0], q[1], z]]);
        for (pi, (t0, t1, op)) in pieces.iter().enumerate() {
            let (o, i) = (c.points_range(*t0, *t1, t), c.points_range(*t0, *t1, -t));
            let (za, zb_) = match op {
                None => (z1, z1),
                Some(op) => (z0 + op.sill.to_f64(), z0 + op.head.to_f64()),
            };
            for k in 0..o.len() - 1 {
                let q = [o[k], o[k + 1], i[k + 1], i[k]];
                match op {
                    None => prism(&mut polys, &q, z0, z1, col, false),
                    Some(_) => {
                        if za > z0 {
                            prism(&mut polys, &q, z0, za, col, false);
                        }
                        if zb_ < z1 {
                            prism(&mut polys, &q, zb_, z1, col, false);
                        }
                    }
                }
            }
            match op {
                None => {
                    for ring in [&o, &i] {
                        for k in 0..ring.len() - 1 {
                            line(&mut lines, ring[k], ring[k + 1], z0);
                            line(&mut lines, ring[k], ring[k + 1], z1);
                        }
                    }
                }
                Some(op) => {
                    for ring in [&o, &i] {
                        for k in 0..ring.len() - 1 {
                            for z in [z0, za, zb_, z1] {
                                line(&mut lines, ring[k], ring[k + 1], z);
                            }
                        }
                    }
                    // jambs
                    for (p, q) in [(o[0], i[0]), (*o.last().unwrap(), *i.last().unwrap())] {
                        for z in [za, zb_] {
                            line(&mut lines, p, q, z);
                        }
                        lines.push([[p[0], p[1], za], [p[0], p[1], zb_]]);
                        lines.push([[q[0], q[1], za], [q[0], q[1], zb_]]);
                    }
                    if op.kind == OpeningKind::Window {
                        let m = c.points_range(*t0, *t1, 0.0);
                        for k in 0..m.len() - 1 {
                            polys.push(Poly { pts: vec![[m[k][0], m[k][1], za], [m[k + 1][0], m[k + 1][1], za], [m[k + 1][0], m[k + 1][1], zb_], [m[k][0], m[k][1], zb_]], color: Color32::from_rgba_unmultiplied(120, 180, 240, 110), cull: false, edge: false });
                        }
                    }
                }
            }
            let _ = pi;
        }
        if !c.closed() {
            let (o, i) = (c.points(t), c.points(-t));
            for (p, q) in [(o[0], i[0]), (*o.last().unwrap(), *i.last().unwrap())] {
                for z in [z0, z1] {
                    lines.push([[p[0], p[1], z], [q[0], q[1], z]]);
                }
                lines.push([[p[0], p[1], z0], [p[0], p[1], z1]]);
                lines.push([[q[0], q[1], z0], [q[0], q[1], z1]]);
            }
        }
    }
    for (ci, c) in doc.columns.iter().enumerate() {
        if !visible(app, c.level) {
            continue;
        }
        let sel = app.sel == Some(Sel::Column(ci));
        let col = if sel { SELC } else { Color32::from_rgb(236, 232, 222) };
        let [cx, cy] = c.at.f();
        let r = c.diameter.to_f64() / 2.0;
        let h = c.height.to_f64();
        let z0 = doc.z0(c.level);
        let n = 16;
        let p = |k: usize| {
            let a = k as f64 / n as f64 * std::f64::consts::TAU;
            [cx + r * a.cos(), cy + r * a.sin()]
        };
        for k in 0..n {
            let (a, b) = (p(k), p(k + 1));
            polys.push(Poly { pts: vec![[a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z0 + h], [a[0], a[1], z0 + h]], color: col, cull: true, edge: false });
        }
        polys.push(Poly { pts: (0..n).map(|k| { let q = p(k); [q[0], q[1], z0 + h] }).collect(), color: col, cull: true, edge: true });
        // abacus
        boxq(&mut polys, [cx - r * 1.3, cy - r * 1.3, z0 + h], [cx + r * 1.3, cy + r * 1.3, z0 + h + r * 0.6], col);
    }
    for (si, st) in doc.stairs.iter().enumerate() {
        if !visible(app, st.level) {
            continue;
        }
        let col = if app.sel == Some(Sel::Stair(si)) { SELC } else { Color32::from_rgb(200, 196, 190) };
        for (poly, z0, z1) in crate::section::stair_solids(doc, st) {
            prism(&mut polys, &poly, z0, z1, col, true);
        }
    }
    for (ri, rf) in doc.roofs.iter().enumerate() {
        if !(app.st.show_upper || rf.level < doc.active_level) {
            continue;
        }
        let sel = app.sel == Some(Sel::Roof(ri));
        roof(&mut polys, &mut lines, rf, doc.z1(rf.level), sel);
    }
    (flat, polys, lines)
}

fn roof(polys: &mut Vec<Poly>, lines: &mut Vec<[V3; 2]>, rf: &crate::model::Roof, zb: f64, sel: bool) {
    use crate::model::RoofKind;
    let [cx, cy] = rf.c.f();
    let (hx, hy, rise) = (rf.hx.to_f64(), rf.hy.to_f64(), rf.rise.to_f64());
    let col = if sel {
        SELC
    } else if rf.kind == RoofKind::Dome {
        Color32::from_rgb(120, 168, 150)
    } else if rf.kind == RoofKind::Flat {
        Color32::from_rgb(170, 168, 160)
    } else {
        Color32::from_rgb(190, 108, 84)
    };
    let (x0, x1, y0, y1) = (cx - hx, cx + hx, cy - hy, cy + hy);
    let mut face = |pts: Vec<V3>| polys.push(Poly { pts, color: col, cull: false, edge: true });
    // swap axes so that every roof is built with its ridge (or rise direction) along x
    let rx = rf.ridge_x;
    let p = |u: f64, v: f64, z: f64| -> V3 { if rx { [u, v, z] } else { [v, u, z] } };
    let (u0, u1, v0, v1, cu, cv, hu, hv) = if rx { (x0, x1, y0, y1, cx, cy, hx, hy) } else { (y0, y1, x0, x1, cy, cx, hy, hx) };
    let glass = Color32::from_rgba_unmultiplied(120, 185, 245, 150);
    let gf = rf.glazing.as_ref().map(|g| g.to_f64());
    // skylights on a slope rising from the eave line v = ve to the ridge line v = vr (heights ze → zr):
    // f of the length (u) × f/2 of the short span, centred on the slope, lifted a little off the tiles
    let skylight = |polys: &mut Vec<Poly>, lines: &mut Vec<[V3; 2]>, ve: f64, vr: f64, ze: f64, zr: f64| {
        let Some(f) = gf else { return };
        let (ua, ub) = (cu - f * hu, cu + f * hu);
        let (ta, tb) = (0.5 - f / 2.0, 0.5 + f / 2.0);
        let at = |u: f64, t: f64| p(u, ve + (vr - ve) * t, ze + (zr - ze) * t + 0.4);
        let q = vec![at(ua, ta), at(ub, ta), at(ub, tb), at(ua, tb)];
        for i in 0..4 {
            lines.push([q[i], q[(i + 1) % 4]]);
        }
        polys.push(Poly { pts: q, color: glass, cull: false, edge: false });
    };
    match rf.kind {
        RoofKind::Flat => {
            prism(polys, &[[x0, y0], [x1, y0], [x1, y1], [x0, y1]], zb, zb + 1.0, col, true);
            if let Some(f) = gf {
                // rooflight: a raised glass box over the central f × f of the plan
                let r = [[cx - f * hx, cy - f * hy], [cx + f * hx, cy - f * hy], [cx + f * hx, cy + f * hy], [cx - f * hx, cy + f * hy]];
                prism(polys, &r, zb + 1.0, zb + 4.0, glass, false);
                for i in 0..4 {
                    let (a, b) = (r[i], r[(i + 1) % 4]);
                    for z in [zb + 1.0, zb + 4.0] {
                        lines.push([[a[0], a[1], z], [b[0], b[1], z]]);
                    }
                    lines.push([[a[0], a[1], zb + 1.0], [a[0], a[1], zb + 4.0]]);
                }
            }
        }
        RoofKind::Shed => {
            // rises across the short span (v), high side at v1
            let z1 = zb + rise;
            face(vec![p(u0, v0, zb), p(u1, v0, zb), p(u1, v1, z1), p(u0, v1, z1)]);
            face(vec![p(u0, v1, zb), p(u1, v1, zb), p(u1, v1, z1), p(u0, v1, z1)]);
            face(vec![p(u0, v0, zb), p(u0, v1, zb), p(u0, v1, z1)]);
            face(vec![p(u1, v0, zb), p(u1, v1, zb), p(u1, v1, z1)]);
            // one slope: one skylight carrying both shares (f of the length × f of the span)
            if let Some(f) = gf {
                let (ua, ub) = (cu - f * hu, cu + f * hu);
                let (ta, tb) = (0.5 - f / 2.0, 0.5 + f / 2.0);
                let at = |u: f64, t: f64| p(u, v0 + (v1 - v0) * t, zb + rise * t + 0.4);
                let q = vec![at(ua, ta), at(ub, ta), at(ub, tb), at(ua, tb)];
                for i in 0..4 {
                    lines.push([q[i], q[(i + 1) % 4]]);
                }
                polys.push(Poly { pts: q, color: glass, cull: false, edge: false });
            }
        }
        RoofKind::Gable => {
            let zr = zb + rise;
            face(vec![p(u0, v0, zb), p(u1, v0, zb), p(u1, cv, zr), p(u0, cv, zr)]);
            face(vec![p(u0, v1, zb), p(u1, v1, zb), p(u1, cv, zr), p(u0, cv, zr)]);
            face(vec![p(u0, v0, zb), p(u0, v1, zb), p(u0, cv, zr)]);
            face(vec![p(u1, v0, zb), p(u1, v1, zb), p(u1, cv, zr)]);
            skylight(polys, lines, v0, cv, zb, zr);
            skylight(polys, lines, v1, cv, zb, zr);
        }
        RoofKind::Hip => {
            let zr = zb + rise;
            let l = (hu - hv).max(0.0);
            let (r0, r1) = (cu - l, cu + l);
            face(vec![p(u0, v0, zb), p(u1, v0, zb), p(r1, cv, zr), p(r0, cv, zr)]);
            face(vec![p(u0, v1, zb), p(u1, v1, zb), p(r1, cv, zr), p(r0, cv, zr)]);
            face(vec![p(u0, v0, zb), p(u0, v1, zb), p(r0, cv, zr)]);
            face(vec![p(u1, v0, zb), p(u1, v1, zb), p(r1, cv, zr)]);
            skylight(polys, lines, v0, cv, zb, zr);
            skylight(polys, lines, v1, cv, zb, zr);
        }
        RoofKind::Dome => {
            let (nl, nm) = (10usize, 48usize);
            // an oculus of plan radius f·(hx, hy) stops the shell at latitude cos φ = f
            let ptop = gf.map(|f| f.clamp(0.0, 1.0).acos()).unwrap_or(std::f64::consts::FRAC_PI_2);
            let pt = |i: usize, j: usize| -> V3 {
                let phi = i as f64 / nl as f64 * ptop;
                let th = j as f64 / nm as f64 * std::f64::consts::TAU;
                [cx + hx * phi.cos() * th.cos(), cy + hy * phi.cos() * th.sin(), zb + rise * phi.sin()]
            };
            for i in 0..nl {
                for j in 0..nm {
                    let pts = if i + 1 == nl && gf.is_none() { vec![pt(i, j), pt(i, j + 1), pt(nl, 0)] } else { vec![pt(i, j), pt(i, j + 1), pt(i + 1, j + 1), pt(i + 1, j)] };
                    polys.push(Poly { pts, color: col, cull: false, edge: false });
                }
            }
            if gf.is_some() {
                // glazed oculus: a shallow glass lens over the opening, with its rim
                let zt = pt(nl, 0)[2];
                let rim: Vec<V3> = (0..nm).map(|j| pt(nl, j)).collect();
                for j in 0..nm {
                    lines.push([rim[j], rim[(j + 1) % nm]]);
                }
                let top = [cx, cy, zt + rise * 0.04];
                for j in 0..nm {
                    polys.push(Poly { pts: vec![rim[j], rim[(j + 1) % nm], top], color: glass, cull: false, edge: false });
                }
            }
            for i in [0, 4, 7] {
                for j in 0..nm {
                    lines.push([pt(i, j), pt(i, j + 1)]);
                }
            }
            for j in (0..nm).step_by(6) {
                for i in 0..nl {
                    lines.push([pt(i, j), pt(i + 1, j)]);
                }
            }
        }
    }
}

/// Wall outlines drawn only where they are real edges of the union of orthogonal wall volumes:
/// vertical edges at corners of the union of footprints, top/bottom edges where they bound it.
/// Junctions and corners where walls overlap therefore show no seams.
fn wall_outlines(app: &App, lines: &mut Vec<[V3; 2]>) {
    const E: f64 = 1e-3;
    let doc = &app.doc;
    let ends = wall_ends(doc);
    let foot: Vec<([f64; 2], [f64; 2], f64, f64)> = doc
        .walls
        .iter()
        .enumerate()
        .filter(|(_, w)| !w.is_diag() && visible(app, w.level))
        .map(|(wi, w)| {
            let (lo, hi) = bbox(&piece_quad(w, &ends[wi], 0.0, w.len_f64()));
            let z0 = doc.z0(w.level);
            (lo, hi, z0, z0 + w.height.to_f64())
        })
        .collect();
    let cov = |x: f64, y: f64, z: f64| foot.iter().any(|(lo, hi, z0, z1)| *z0 <= z && *z1 >= z && x > lo[0] && x < hi[0] && y > lo[1] && y < hi[1]);
    let xs: Vec<f64> = foot.iter().flat_map(|f| [f.0[0], f.1[0]]).collect();
    let ys: Vec<f64> = foot.iter().flat_map(|f| [f.0[1], f.1[1]]).collect();
    for (lo, hi, z0, z1) in &foot {
        let (z0, z1) = (*z0, *z1);
        let c = [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]];
        // vertical edges: keep at corners of the union (1 or 3 covered quadrants, or a diagonal pair)
        for p in c {
            let z = (z0 + z1) * 0.5;
            let q = [cov(p[0] + E, p[1] + E, z), cov(p[0] - E, p[1] + E, z), cov(p[0] - E, p[1] - E, z), cov(p[0] + E, p[1] - E, z)];
            let n = q.iter().filter(|b| **b).count();
            if n == 1 || n == 3 || (n == 2 && q[0] == q[2]) {
                lines.push([[p[0], p[1], z0], [p[0], p[1], z1]]);
            }
        }
        // top and bottom edges, split at other footprints' edges, kept where they bound the union
        for (z, zt) in [(z0, z0 + E), (z1, z1 - E)] {
            for i in 0..4 {
                let (a, b) = (c[i], c[(i + 1) % 4]);
                let along_x = (a[1] - b[1]).abs() < 1e-12;
                let (u0, u1) = if along_x { (a[0].min(b[0]), a[0].max(b[0])) } else { (a[1].min(b[1]), a[1].max(b[1])) };
                let mut cuts: Vec<f64> = (if along_x { &xs } else { &ys }).iter().copied().filter(|v| *v > u0 + E && *v < u1 - E).collect();
                cuts.push(u0);
                cuts.push(u1);
                cuts.sort_by(f64::total_cmp);
                cuts.dedup_by(|p, q| (*p - *q).abs() < E);
                for w in cuts.windows(2) {
                    let m = (w[0] + w[1]) / 2.0;
                    let (s1, s2) = if along_x { (cov(m, a[1] + E, zt), cov(m, a[1] - E, zt)) } else { (cov(a[0] + E, m, zt), cov(a[0] - E, m, zt)) };
                    if s1 != s2 {
                        let (p, q) = if along_x { ([w[0], a[1], z], [w[1], a[1], z]) } else { ([a[0], w[0], z], [a[0], w[1], z]) };
                        lines.push([p, q]);
                    }
                }
            }
        }
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui, rect: Rect) {
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_rgb(18, 22, 30));
    // sky gradient band
    let top = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + rect.height() * 0.45));
    painter.rect_filled(top, 0.0, Color32::from_rgb(26, 32, 44));

    let cam = &mut app.cam3;
    if resp.dragged_by(egui::PointerButton::Primary) {
        let d = resp.drag_delta();
        cam.yaw -= d.x as f64 * 0.008;
        cam.pitch = (cam.pitch + d.y as f64 * 0.006).clamp(0.05, 1.5);
    }
    let (fwd, right, up, eye) = basis(cam);
    if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
        let d = resp.drag_delta();
        let k = cam.dist * 0.0016;
        let rx = [right[0], right[1], 0.0];
        let fx = norm([fwd[0], fwd[1], 0.0]);
        for i in 0..3 {
            cam.target[i] -= rx[i] * d.x as f64 * k;
            cam.target[i] += fx[i] * d.y as f64 * k;
        }
    }
    if resp.hovered() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        cam.dist = (cam.dist * (-scroll as f64 * 0.0015).exp() / zoom as f64).clamp(20.0, 5000.0);
    }
    let _ = up;
    let (fwd, right, up, eye) = if resp.dragged() || resp.hovered() { basis(cam) } else { (fwd, right, up, eye) };
    let focal = rect.height().min(rect.width()) as f64 * 1.1;
    let label = format!("3D · {} storeys · {} walls · {} curved · {} roofs · drag = orbit, right-drag = pan, wheel = zoom", app.doc.levels.len(), app.doc.walls.len(), app.doc.curves.len(), app.doc.roofs.len());
    if let Some(gl3) = app.gl3.clone() {
        // GPU path: depth-buffered rendering via a glow paint callback
        let (flat, polys, lines) = build(app);
        let mut f = crate::gl3d::Frame3::default();
        f.push_lines(&lines);
        let col = |c: Color32| [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, c.a() as f32 / 255.0];
        for p in flat.iter().chain(polys.iter()) {
            f.push_poly(&p.pts, col(p.color), p.edge);
        }
        let fovy = 2.0 * (0.5 * rect.height() as f64 / focal).atan();
        let dist = app.cam3.dist;
        f.mvp = crate::gl3d::mvp(eye, fwd, right, up, fovy, rect.aspect_ratio() as f64, (dist * 0.02).max(0.5), dist * 20.0 + 5000.0);
        f.eye = [eye[0] as f32, eye[1] as f32, eye[2] as f32];
        let cb = eframe::egui_glow::CallbackFn::new(move |_info, painter| {
            gl3.lock().unwrap().paint(painter.gl(), &f);
        });
        painter.add(egui::PaintCallback { rect, callback: std::sync::Arc::new(cb) });
        painter.text(rect.left_top() + egui::vec2(8.0, 6.0), Align2::LEFT_TOP, label, FontId::proportional(11.0), Color32::from_gray(150));
        return;
    }
    let c = rect.center();
    let proj = |p: V3| -> Option<(Pos2, f64)> {
        let d = sub(p, eye);
        let z = dot(d, fwd);
        if z < 1.0 {
            return None;
        }
        Some((pos2(c.x + (dot(d, right) / z * focal) as f32, c.y - (dot(d, up) / z * focal) as f32), z))
    };
    let light = norm([0.45, -0.6, 0.75]);
    let (flat, mut polys, _lines) = build(app);
    let draw = |p: &Poly, painter: &egui::Painter| {
        let n = norm(cross(sub(p.pts[1], p.pts[0]), sub(p.pts[2], p.pts[0])));
        if p.cull && dot(sub(p.pts[0], eye), n) > 0.0 {
            return;
        }
        let mut pts = Vec::with_capacity(p.pts.len());
        for &v in &p.pts {
            match proj(v) {
                Some((s, _)) => pts.push(s),
                None => return,
            }
        }
        let lam = (0.55 + 0.45 * dot(n, light).abs()) as f32;
        let col = Color32::from_rgba_unmultiplied((p.color.r() as f32 * lam) as u8, (p.color.g() as f32 * lam) as u8, (p.color.b() as f32 * lam) as u8, p.color.a());
        let stroke = if p.edge { Stroke::new(0.6, Color32::from_rgba_unmultiplied(20, 20, 24, 150)) } else { Stroke::NONE };
        painter.add(Shape::convex_polygon(pts, col, stroke));
    };
    for p in &flat {
        draw(p, &painter);
    }
    let depth = |p: &Poly| -> f64 {
        let cnt = p.pts.len() as f64;
        let cen = p.pts.iter().fold([0.0; 3], |a, v| [a[0] + v[0] / cnt, a[1] + v[1] / cnt, a[2] + v[2] / cnt]);
        dot(sub(cen, eye), fwd)
    };
    polys.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
    for p in &polys {
        draw(p, &painter);
    }
    painter.text(rect.left_top() + egui::vec2(8.0, 6.0), Align2::LEFT_TOP, format!("{label} · software fallback"), FontId::proportional(11.0), Color32::from_gray(150));
}

fn basis(cam: &Cam3) -> (V3, V3, V3, V3) {
    let eye = [
        cam.target[0] + cam.dist * cam.pitch.cos() * cam.yaw.cos(),
        cam.target[1] + cam.dist * cam.pitch.cos() * cam.yaw.sin(),
        cam.target[2] + cam.dist * cam.pitch.sin(),
    ];
    let fwd = norm(sub(cam.target, eye));
    let right = norm(cross(fwd, [0.0, 0.0, 1.0]));
    let up = cross(right, fwd);
    (fwd, right, up, eye)
}
