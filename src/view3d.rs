//! 3D model view: walls (cut by openings), columns, floors — rendered with a painter's algorithm.

use crate::app::{App, Sel};
use crate::model::OpeningKind;
use crate::view2d::wall_pieces;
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
    boxe(out, lo, hi, color, true)
}

fn boxe(out: &mut Vec<Poly>, lo: V3, hi: V3, color: Color32, edge: bool) {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    let f = |pts: [V3; 4]| Poly { pts: pts.to_vec(), color, cull: true, edge };
    out.push(f([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]])); // top
    out.push(f([[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]])); // bottom
    out.push(f([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]])); // -y
    out.push(f([[x1, y1, z0], [x0, y1, z0], [x0, y1, z1], [x1, y1, z1]])); // +y
    out.push(f([[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]])); // -x
    out.push(f([[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]])); // +x
}

/// Faces to draw plus explicit outline segments (walls are outlined as whole elements, so the
/// internal seams between the boxes a wall is split into at its openings never show).
fn build(app: &App) -> (Vec<Poly>, Vec<Poly>, Vec<[V3; 2]>) {
    let doc = &app.doc;
    let mut lines: Vec<[V3; 2]> = vec![];
    let mut flat = vec![];
    let mut polys = vec![];
    let (w, d) = (doc.total_width().to_f64(), doc.plot_depth.to_f64());
    flat.push(Poly { pts: vec![[0.0, 0.0, 0.0], [w, 0.0, 0.0], [w, d, 0.0], [0.0, d, 0.0]], color: Color32::from_rgb(52, 66, 56), cull: false, edge: true });
    for r in &doc.rooms {
        let [x, y] = r.min.f();
        let (rw, rh) = (r.w.to_f64(), r.h.to_f64());
        flat.push(Poly { pts: vec![[x, y, 0.05], [x + rw, y, 0.05], [x + rw, y + rh, 0.05], [x, y + rh, 0.05]], color: Color32::from_rgb(150, 132, 108), cull: false, edge: false });
    }
    for (wi, wl) in doc.walls.iter().enumerate() {
        let sel = app.sel == Some(Sel::Wall(wi));
        let base = if sel { Color32::from_rgb(255, 180, 90) } else { Color32::from_rgb(226, 220, 205) };
        let t = wl.thick.to_f64() / 2.0;
        let h = wl.height.to_f64();
        let rect = |a: f64, b: f64| -> ([f64; 2], [f64; 2]) {
            if wl.horizontal() {
                let y = wl.a.y.to_f64();
                ([a, y - t], [b, y + t])
            } else {
                let x = wl.a.x.to_f64();
                ([x - t, a], [x + t, b])
            }
        };
        // map (along-axis s, across-axis offset c, height z) → world
        let at = |s: f64, c: f64, z: f64| -> V3 {
            if wl.horizontal() { [s, wl.a.y.to_f64() + c, z] } else { [wl.a.x.to_f64() + c, s, z] }
        };
        for (a, b, op) in wall_pieces(wl) {
            let (lo, hi) = rect(a, b);
            match op {
                None => boxe(&mut polys, [lo[0], lo[1], 0.0], [hi[0], hi[1], h], base, false),
                Some(o) => {
                    let (sill, head) = (o.sill.to_f64(), o.head.to_f64());
                    if sill > 0.0 {
                        boxe(&mut polys, [lo[0], lo[1], 0.0], [hi[0], hi[1], sill], base, false);
                    }
                    if head < h {
                        boxe(&mut polys, [lo[0], lo[1], head], [hi[0], hi[1], h], base, false);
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
                        let (pa, pb) = if wl.horizontal() {
                            let y = wl.a.y.to_f64();
                            ([lo[0], y], [hi[0], y])
                        } else {
                            let x = wl.a.x.to_f64();
                            ([x, lo[1]], [x, hi[1]])
                        };
                        polys.push(Poly { pts: vec![[pa[0], pa[1], sill], [pb[0], pb[1], sill], [pb[0], pb[1], head], [pa[0], pa[1], head]], color: Color32::from_rgba_unmultiplied(120, 180, 240, 110), cull: false, edge: false });
                    }
                }
            }
        }
    }
    wall_outlines(doc, &mut lines);
    for (ci, c) in doc.columns.iter().enumerate() {
        let sel = app.sel == Some(Sel::Column(ci));
        let col = if sel { Color32::from_rgb(255, 180, 90) } else { Color32::from_rgb(236, 232, 222) };
        let [cx, cy] = c.at.f();
        let r = c.diameter.to_f64() / 2.0;
        let h = c.height.to_f64();
        let n = 16;
        let p = |k: usize| {
            let a = k as f64 / n as f64 * std::f64::consts::TAU;
            [cx + r * a.cos(), cy + r * a.sin()]
        };
        for k in 0..n {
            let (a, b) = (p(k), p(k + 1));
            polys.push(Poly { pts: vec![[a[0], a[1], 0.0], [b[0], b[1], 0.0], [b[0], b[1], h], [a[0], a[1], h]], color: col, cull: true, edge: false });
        }
        polys.push(Poly { pts: (0..n).map(|k| { let q = p(k); [q[0], q[1], h] }).collect(), color: col, cull: true, edge: true });
        // abacus
        boxq(&mut polys, [cx - r * 1.3, cy - r * 1.3, h], [cx + r * 1.3, cy + r * 1.3, h + r * 0.6], col);
    }
    (flat, polys, lines)
}

/// Wall outlines drawn only where they are real edges of the union of wall volumes: vertical edges at
/// corners of the union of footprints, top/bottom edges where they bound it. Junctions and corners
/// where walls overlap therefore show no seams.
fn wall_outlines(doc: &crate::model::Doc, lines: &mut Vec<[V3; 2]>) {
    const E: f64 = 1e-3;
    let foot: Vec<([f64; 2], [f64; 2], f64)> = doc
        .walls
        .iter()
        .map(|w| {
            let t = w.thick.to_f64() / 2.0;
            let (s0, s1) = (w.s0().to_f64() - t, w.s0().to_f64() + w.length.to_f64() + t);
            let (lo, hi) = if w.horizontal() {
                let y = w.a.y.to_f64();
                ([s0, y - t], [s1, y + t])
            } else {
                let x = w.a.x.to_f64();
                ([x - t, s0], [x + t, s1])
            };
            (lo, hi, w.height.to_f64())
        })
        .collect();
    let cov = |x: f64, y: f64, z: f64| foot.iter().any(|(lo, hi, h)| *h >= z && x > lo[0] && x < hi[0] && y > lo[1] && y < hi[1]);
    let xs: Vec<f64> = foot.iter().flat_map(|f| [f.0[0], f.1[0]]).collect();
    let ys: Vec<f64> = foot.iter().flat_map(|f| [f.0[1], f.1[1]]).collect();
    for (lo, hi, h) in &foot {
        let h = *h;
        let c = [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]];
        // vertical edges: keep at corners of the union (1 or 3 covered quadrants, or a diagonal pair)
        for p in c {
            let z = h * 0.5;
            let q = [cov(p[0] + E, p[1] + E, z), cov(p[0] - E, p[1] + E, z), cov(p[0] - E, p[1] - E, z), cov(p[0] + E, p[1] - E, z)];
            let n = q.iter().filter(|b| **b).count();
            if n == 1 || n == 3 || (n == 2 && q[0] == q[2]) {
                lines.push([[p[0], p[1], 0.0], [p[0], p[1], h]]);
            }
        }
        // top and bottom edges, split at other footprints' edges, kept where they bound the union
        for (z, zt) in [(0.0, E), (h, h - E)] {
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
    let label = format!("3D · {} walls · {} columns · drag = orbit, right-drag = pan, wheel = zoom", app.doc.walls.len(), app.doc.columns.len());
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
