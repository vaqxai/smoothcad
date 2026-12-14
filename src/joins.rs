//! Wall joins (render-only geometry). Two walls sharing an end point are mitred: each side line of
//! one wall is cut where it meets the matching side line of the other, so corners at any angle
//! (orthogonal, diagonal) close without overlap or gaps. A wall ending inside another (T junction)
//! or at a point shared by three or more walls is extended by the largest half-thickness there.

use crate::model::{Doc, Wall};

/// Local along-wall coordinates of the four footprint corners: start on the +n / −n side, end on the
/// +n / −n side. A free end is square at the wall's end point (0 and L).
#[derive(Clone, Copy, Debug, Default)]
pub struct Ends {
    pub s0p: f64,
    pub s0m: f64,
    pub s1p: f64,
    pub s1m: f64,
    /// Whether the start / end is joined to exactly one other wall (its end edge is not an outline).
    pub j0: bool,
    pub j1: bool,
}

fn same(a: &crate::model::P2, b: &crate::model::P2) -> bool {
    a.x.cmp_value(&b.x).is_eq() && a.y.cmp_value(&b.y).is_eq()
}

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// (λ, ok): A's side line P + sa·n_A·tA + λ·u_A meets B's line P + sb·n_B·tB + μ·u_B.
fn meet(ua: [f64; 2], na: [f64; 2], ta: f64, sa: f64, ub: [f64; 2], nb: [f64; 2], tb: f64, sb: f64) -> Option<f64> {
    // λ·u_A − μ·u_B = sb·n_B·tB − sa·n_A·tA
    let rhs = [sb * nb[0] * tb - sa * na[0] * ta, sb * nb[1] * tb - sa * na[1] * ta];
    let det = -cross(ua, ub);
    if det.abs() < 1e-9 {
        return None;
    }
    let mb = [-ub[0], -ub[1]];
    Some((rhs[0] * mb[1] - mb[0] * rhs[1]) / det)
}

/// Mitre / extension data for every wall of the document.
pub fn wall_ends(doc: &Doc) -> Vec<Ends> {
    let walls = &doc.walls;
    walls
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let l = w.len_f64();
            let t = w.thick.to_f64() / 2.0;
            let (_, u, _) = w.frame();
            let mut e = Ends { s0p: 0.0, s0m: 0.0, s1p: l, s1m: l, j0: false, j1: false };
            for end in [false, true] {
                let p = if end { &w.b } else { &w.a };
                let ua = if end { [-u[0], -u[1]] } else { u };
                let na = [-ua[1], ua[0]];
                // partners: walls of the same storey with an end point at p
                let partners: Vec<(&Wall, [f64; 2])> = walls
                    .iter()
                    .enumerate()
                    .filter(|(j, o)| *j != i && o.level == w.level)
                    .filter_map(|(_, o)| {
                        let (_, uo, _) = o.frame();
                        if same(&o.a, p) {
                            Some((o, uo))
                        } else if same(&o.b, p) {
                            Some((o, [-uo[0], -uo[1]]))
                        } else {
                            None
                        }
                    })
                    .collect();
                let (lp, lm, joined) = if partners.len() == 1 {
                    let (o, ub) = partners[0];
                    let tb = o.thick.to_f64() / 2.0;
                    let nb = [-ub[1], ub[0]];
                    // A's left side meets B's right side and vice versa
                    let cap = 4.0 * t.max(tb);
                    let lp = meet(ua, na, t, 1.0, ub, nb, tb, -1.0).map(|v| v.clamp(-cap, cap)).unwrap_or(0.0);
                    let lm = meet(ua, na, t, -1.0, ub, nb, tb, 1.0).map(|v| v.clamp(-cap, cap)).unwrap_or(0.0);
                    (lp, lm, true)
                } else if partners.len() > 1 {
                    let tm = partners.iter().map(|(o, _)| o.thick.to_f64() / 2.0).fold(0.0, f64::max);
                    (-tm, -tm, false)
                } else {
                    // T junction: the end lies on another wall's centre line → reach to its far face
                    let pf = p.f();
                    let tm = walls
                        .iter()
                        .enumerate()
                        .filter(|(j, o)| *j != i && o.level == w.level)
                        .filter(|(_, o)| {
                            let (oa, uo, _) = o.frame();
                            let d = [pf[0] - oa[0], pf[1] - oa[1]];
                            let s = d[0] * uo[0] + d[1] * uo[1];
                            cross(uo, d).abs() < 1e-6 && s > 1e-6 && s < o.len_f64() - 1e-6
                        })
                        .map(|(_, o)| o.thick.to_f64() / 2.0)
                        .fold(0.0, f64::max);
                    (-tm, -tm, false)
                };
                // convert λ (along u_A, away from p) into local s on the wall's ±n sides
                if end {
                    // at the end u_A = −u, so A's left (+n_A) is the wall's −n side
                    e.s1m = l - lp;
                    e.s1p = l - lm;
                    e.j1 = joined;
                } else {
                    e.s0p = lp;
                    e.s0m = lm;
                    e.j0 = joined;
                }
            }
            e
        })
        .collect()
}

/// Footprint of the wall piece [a, b] (local), using the mitred corners where the piece touches the
/// wall's ends. Order: (a, −n), (b, −n), (b, +n), (a, +n).
pub fn piece_quad(w: &Wall, e: &Ends, a: f64, b: f64) -> [[f64; 2]; 4] {
    let t = w.thick.to_f64() / 2.0;
    let l = w.len_f64();
    let at = crate::view2d::wall_at;
    let (am, ap) = if a <= 1e-9 { (e.s0m, e.s0p) } else { (a, a) };
    let (bm, bp) = if b >= l - 1e-9 { (e.s1m, e.s1p) } else { (b, b) };
    [at(w, am, -t), at(w, bm, -t), at(w, bp, t), at(w, ap, t)]
}

/// Edges of the union of axis-aligned rectangles (lo, hi): every rectangle edge, split at the other
/// rectangles' edges, kept where exactly one side is covered.
pub fn union_edges(rects: &[([f64; 2], [f64; 2])]) -> Vec<([f64; 2], [f64; 2])> {
    const E: f64 = 1e-3;
    let cov = |x: f64, y: f64| rects.iter().any(|(lo, hi)| x > lo[0] && x < hi[0] && y > lo[1] && y < hi[1]);
    let xs: Vec<f64> = rects.iter().flat_map(|r| [r.0[0], r.1[0]]).collect();
    let ys: Vec<f64> = rects.iter().flat_map(|r| [r.0[1], r.1[1]]).collect();
    let mut out = vec![];
    for (lo, hi) in rects {
        let c = [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]];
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
                let (s1, s2) = if along_x { (cov(m, a[1] + E), cov(m, a[1] - E)) } else { (cov(a[0] + E, m), cov(a[0] - E, m)) };
                if s1 != s2 {
                    out.push(if along_x { ([w[0], a[1]], [w[1], a[1]]) } else { ([a[0], w[0]], [a[0], w[1]]) });
                }
            }
        }
    }
    out
}

pub fn bbox(q: &[[f64; 2]]) -> ([f64; 2], [f64; 2]) {
    let lo = [q.iter().map(|p| p[0]).fold(f64::MAX, f64::min), q.iter().map(|p| p[1]).fold(f64::MAX, f64::min)];
    let hi = [q.iter().map(|p| p[0]).fold(f64::MIN, f64::max), q.iter().map(|p| p[1]).fold(f64::MIN, f64::max)];
    (lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orthogonal_corner_mitres_like_an_extension() {
        let d = Doc::sample();
        let e = wall_ends(&d);
        // hall north wall (wall 2) ends at the NE corner, joined only to the east wall
        let w = &d.walls[2];
        let (t, l) = (w.thick.to_f64() / 2.0, w.len_f64());
        let e2 = e[2];
        assert!(e2.j1, "{e2:?}");
        assert!((e2.s1m.max(e2.s1p) - (l + t)).abs() < 1e-9, "outer side extends by t: {e2:?}");
        assert!((e2.s1m.min(e2.s1p) - (l - t)).abs() < 1e-9, "inner side is cut back by t: {e2:?}");
    }
}
