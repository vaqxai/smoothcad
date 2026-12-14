//! Editing existing elements. Every edit goes through the same engine as drawing: translations
//! and new end points are additions (checked, possibly rejected); scalings are group operations.
//! Edits are computed on a copy of the document, so a rejected edit changes nothing.

use crate::model::{ArcOpening, CatalogItem, CurveKind, Doc, ElemRef, P2, RoofKind, Stair, StairShape};
use crate::smooth::{Dim, Q, Space, Surd};

/// A signed exact displacement along one axis.
#[derive(Clone, Debug, PartialEq)]
pub struct Shift {
    pub mag: Dim,
    pub neg: bool,
}

impl Shift {
    pub fn zero() -> Shift {
        Shift { mag: Dim::Zero, neg: false }
    }
    pub fn is_zero(&self) -> bool {
        self.mag.is_zero()
    }
    /// to − from, through the engine (metric |x − y| plus the sign from an exact comparison).
    pub fn between(sp: &Space, from: &Dim, to: &Dim) -> Option<Shift> {
        if from.cmp_value(to).is_eq() {
            return Some(Shift::zero());
        }
        let ok = sp.combine(to, from, true).ok()?;
        Some(Shift { mag: ok.result, neg: to.cmp_value(from).is_lt() })
    }
    pub fn fmt(&self) -> String {
        if self.is_zero() { "0".into() } else { format!("{}{}", if self.neg { "−" } else { "+" }, self.mag.fmt_frac()) }
    }
}

/// x + shift through the engine.
pub fn shift(sp: &Space, x: &Dim, s: &Shift) -> Result<Dim, String> {
    if s.is_zero() {
        return Ok(x.clone());
    }
    if s.neg && x.cmp_value(&s.mag).is_lt() {
        return Err("would leave the plot".into());
    }
    sp.combine(x, &s.mag, s.neg).map(|o| o.result).map_err(|e| e.reason)
}

fn q_le(a: &Q, b: &Q) -> bool {
    !b.lt(a)
}

impl Doc {
    /// The space used by editing: frozen (no base expansion) unless penalty is allowed.
    pub fn edit_space(&self, allow_penalty: bool) -> Space {
        let mut s = self.space.clone();
        if !allow_penalty {
            s.penalty_budget = s.total_penalty;
        }
        s
    }

    fn mv(sp: &Space, p: &P2, dx: &Shift, dy: &Shift) -> Result<P2, String> {
        Ok(P2::new(shift(sp, &p.x, dx)?, shift(sp, &p.y, dy)?))
    }

    /// Translate one element by (dx, dy). A room carries the walls lying on its boundary with it.
    pub fn moved(&self, e: ElemRef, dx: &Shift, dy: &Shift, allow_penalty: bool) -> Result<Doc, String> {
        let sp = self.edit_space(allow_penalty);
        let mut d = self.clone();
        match e {
            ElemRef::Wall(i) => {
                let w = d.walls.get_mut(i).ok_or("no wall")?;
                w.a = Self::mv(&sp, &w.a, dx, dy)?;
                w.b = Self::mv(&sp, &w.b, dx, dy)?;
            }
            ElemRef::Column(i) => {
                let c = d.columns.get_mut(i).ok_or("no column")?;
                c.at = Self::mv(&sp, &c.at, dx, dy)?;
            }
            ElemRef::Guide(i) => {
                let g = d.guides.get_mut(i).ok_or("no guide")?;
                g.pos = shift(&sp, &g.pos, if g.vertical { dx } else { dy })?;
            }
            ElemRef::Curve(i) => {
                let c = d.curves.get_mut(i).ok_or("no curve")?;
                c.c = Self::mv(&sp, &c.c, dx, dy)?;
            }
            ElemRef::Stair(i) => {
                let s = d.stairs.get_mut(i).ok_or("no stair")?;
                s.at = Self::mv(&sp, &s.at, dx, dy)?;
            }
            ElemRef::Roof(i) => {
                let r = d.roofs.get_mut(i).ok_or("no roof")?;
                r.c = Self::mv(&sp, &r.c, dx, dy)?;
            }
            ElemRef::Room(i) => {
                let r = d.rooms.get(i).ok_or("no room")?.clone();
                let (x0, y0) = (r.min.x.to_q(), r.min.y.to_q());
                let (x1, y1) = (x0.add(&r.w.to_q()), y0.add(&r.h.to_q()));
                let on = |p: &P2| {
                    let (x, y) = (p.x.to_q(), p.y.to_q());
                    let inx = q_le(&x0, &x) && q_le(&x, &x1);
                    let iny = q_le(&y0, &y) && q_le(&y, &y1);
                    ((x == x0 || x == x1) && iny) || ((y == y0 || y == y1) && inx)
                };
                for w in d.walls.iter_mut().filter(|w| w.level == r.level && on(&w.a) && on(&w.b)) {
                    w.a = Self::mv(&sp, &w.a, dx, dy)?;
                    w.b = Self::mv(&sp, &w.b, dx, dy)?;
                }
                d.rooms[i].min = Self::mv(&sp, &r.min, dx, dy)?;
            }
        }
        d.push_log(true, format!("Move {e:?} by ({}, {})", dx.fmt(), dy.fmt()), vec!["every coordinate x' = x ± Δ through the engine; lengths are unchanged (translation)".into()]);
        d.embed_all();
        Ok(d)
    }

    /// Re-check that a wall's openings still fit after its length changed; drop those that do not.
    fn refit_openings(&mut self, wi: usize) {
        let w = self.walls[wi].clone();
        let l2 = w.len2_q();
        let before = w.openings.len();
        self.walls[wi].openings.retain(|o| {
            let end = o.offset.to_q().add(&o.width.to_q());
            !l2.lt(&end.mul(&end))
        });
        let dropped = before - self.walls[wi].openings.len();
        if dropped > 0 {
            self.push_log(false, format!("{dropped} opening(s) no longer fit and were removed"), vec![]);
        }
    }

    /// Move one end of an orthogonal wall along its axis to `s` (the length is |s − other| via the engine).
    pub fn wall_set_end(&self, wi: usize, end_b: bool, s: &Dim, allow_penalty: bool) -> Result<Doc, String> {
        let sp = self.edit_space(allow_penalty);
        let mut d = self.clone();
        let w = d.walls.get(wi).ok_or("no wall")?.clone();
        if w.is_diag() {
            return Err("use the leg unit for diagonal walls".into());
        }
        let h = w.horizontal();
        let (mut a, mut b) = (w.a.clone(), w.b.clone());
        let p = if end_b { &mut b } else { &mut a };
        if h {
            p.x = s.clone();
        } else {
            p.y = s.clone();
        }
        let (sa, sb) = if h { (&a.x, &b.x) } else { (&a.y, &b.y) };
        let len = sp.combine(sb, sa, true).map_err(|e| e.reason)?.result;
        if len.is_zero() {
            return Err("zero-length wall".into());
        }
        // keep a < b; the openings are measured from a, so they stay if a did not move
        if sa.cmp_value(sb).is_gt() {
            std::mem::swap(&mut a, &mut b);
        }
        let shift_a = Shift::between(&sp, if h { &w.a.x } else { &w.a.y }, if h { &a.x } else { &a.y }).ok_or("offset")?;
        let ww = &mut d.walls[wi];
        if !shift_a.is_zero() {
            // a moved: the openings keep their absolute place, offset' = offset ∓ Δa (engine)
            let mut keep = vec![];
            for o in &ww.openings {
                let flip = Shift { mag: shift_a.mag.clone(), neg: !shift_a.neg };
                if let Ok(off) = shift(&sp, &o.offset, &flip) {
                    let mut o = o.clone();
                    o.offset = off;
                    keep.push(o);
                }
            }
            ww.openings = keep;
        }
        ww.a = a;
        ww.b = b;
        ww.length = len.clone();
        d.refit_openings(wi);
        d.push_log(true, format!("Wall {wi}: length → {} U", len.fmt_frac()), vec![format!("|b − a| through the engine = {}", len.fmt_factors())]);
        d.embed_all();
        Ok(d)
    }

    /// Set an orthogonal wall's length, keeping `a`: b = a + L (engine).
    pub fn wall_set_length(&self, wi: usize, len: &Dim, allow_penalty: bool) -> Result<Doc, String> {
        let w = self.walls.get(wi).ok_or("no wall")?;
        let sp = self.edit_space(allow_penalty);
        let s0 = if w.horizontal() { &w.a.x } else { &w.a.y };
        let s = sp.combine(s0, len, false).map_err(|e| e.reason)?.result;
        self.wall_set_end(wi, true, &s, allow_penalty)
    }

    /// Set the leg unit d of a diagonal wall, keeping one end; the other is ± (d·q, d·p) (engine),
    /// the length L² = d²·(p²+q²) (group op).
    pub fn wall_set_d(&self, wi: usize, dd: &Dim, keep_a: bool, allow_penalty: bool) -> Result<Doc, String> {
        let sp = self.edit_space(allow_penalty);
        let mut d = self.clone();
        let w = d.walls.get(wi).ok_or("no wall")?.clone();
        let dg = w.diag.clone().ok_or("not a diagonal wall")?;
        if dd.is_zero() {
            return Err("zero leg".into());
        }
        let (dx, dy) = (dd.mul(&Dim::int(dg.q)), dd.mul(&Dim::int(dg.p)));
        let sx = w.b.x.cmp_value(&w.a.x).is_ge();
        let sy = w.b.y.cmp_value(&w.a.y).is_ge();
        let (fixed, sxx, syy) = if keep_a { (&w.a, sx, sy) } else { (&w.b, !sx, !sy) };
        let ox = shift(&sp, &fixed.x, &Shift { mag: dx, neg: !sxx })?;
        let oy = shift(&sp, &fixed.y, &Shift { mag: dy, neg: !syy })?;
        let len = Surd { sq: dd.mul(dd).mul(&Dim::int(dg.p * dg.p + dg.q * dg.q)) };
        let ww = &mut d.walls[wi];
        if keep_a {
            ww.b = P2::new(ox, oy);
        } else {
            ww.a = P2::new(ox, oy);
        }
        ww.length = len.exact().unwrap_or(Dim::Zero);
        let dgm = ww.diag.as_mut().unwrap();
        dgm.d = dd.clone();
        dgm.len = len.clone();
        d.refit_openings(wi);
        d.push_log(true, format!("Wall {wi}: leg unit d → {} U, L = {} U", dd.fmt_frac(), len.fmt()), vec![format!("L² = d²·({}²+{}²) = {} (group op)", dg.p, dg.q, len.sq.fmt_factors())]);
        d.embed_all();
        Ok(d)
    }

    /// Typed length for a diagonal wall: exact d = L·r⁻¹ when p²+q² = r² (Pythagorean slope);
    /// otherwise the nearest grid value of d (reported as a snap).
    pub fn diag_d_for_length(&self, q: u64, p: u64, len: &Dim) -> (Dim, Option<String>) {
        let n = p * p + q * q;
        let r = (n as f64).sqrt().round() as u64;
        if r * r == n {
            return (len.div(&Dim::int(r)), None);
        }
        let df = len.to_f64() / (n as f64).sqrt();
        let (d, f) = self.space.snap_cursor(df, 60);
        (d, Some(format!("√{n} is irrational: leg unit snapped to d = {} (L ≈ {:.4} U, wanted {})", f, f * (n as f64).sqrt(), len.fmt_frac())))
    }

    pub fn set_curve_radii(&self, ci: usize, rx: &Dim, ry: &Dim) -> Result<Doc, String> {
        if rx.is_zero() || ry.is_zero() {
            return Err("zero radius".into());
        }
        let mut d = self.clone();
        let c = d.curves.get_mut(ci).ok_or("no curve")?;
        c.rx = rx.clone();
        c.ry = if c.kind == CurveKind::Oval { ry.clone() } else { rx.clone() };
        let t = format!("radius → {}{} U (a scalar on the multiplicative grid; centre and angles unchanged)", rx.fmt_frac(), if c.kind == CurveKind::Oval { format!(" × {}", ry.fmt_frac()) } else { String::new() });
        d.push_log(true, format!("Curve {ci} resized"), vec![t]);
        d.embed_all();
        Ok(d)
    }

    /// Change an arc's start or end angle (turns); the sweep is re-derived through the engine and the
    /// openings must still lie inside [a0, a0 + sweep] (exact comparisons in Q).
    pub fn set_arc_angles(&self, ci: usize, a0: &Dim, a1: &Dim, allow_penalty: bool) -> Result<Doc, String> {
        let sp = self.edit_space(allow_penalty);
        let mut d = self.clone();
        let c = d.curves.get(ci).ok_or("no curve")?.clone();
        if c.kind != CurveKind::Arc {
            return Err("not an arc".into());
        }
        let a1 = if a1.cmp_value(a0).is_le() { sp.combine(a1, &Dim::one(), false).map_err(|e| e.reason)?.result } else { a1.clone() };
        let sw = sp.combine(&a1, a0, true).map_err(|e| e.reason)?.result;
        if sw.is_zero() {
            return Err("zero sweep".into());
        }
        let (lo, hi) = (a0.to_q(), a1.to_q());
        for o in &c.openings {
            let (s, e) = (o.a.to_q(), o.a.to_q().add(&o.span.to_q()));
            if s.lt(&lo) || hi.lt(&e) {
                return Err(format!("opening '{}' would fall outside the arc", o.name));
            }
        }
        let cm = &mut d.curves[ci];
        cm.a0 = a0.clone();
        cm.sweep = sw.clone();
        d.push_log(true, format!("Arc {ci}: {} → {} turn", a0.fmt_frac(), a1.fmt_frac()), vec![format!("sweep = a1 − a0 = {} turn through the engine", sw.fmt_frac())]);
        d.embed_all();
        Ok(d)
    }

    /// Opening in a curved wall at parameter angle `a` (turns, on the angular grid). The angular span
    /// is the grid value whose chord is closest to the catalogue width; a + span goes through the
    /// engine and must lie inside the arc.
    pub fn add_curve_opening(&mut self, ci: usize, a: &Dim, item: &CatalogItem) -> Result<(), String> {
        let c = self.curves.get(ci).ok_or("no curve")?.clone();
        let (w, _) = self.snap_mm(&item.width_mm).ok_or("bad width")?;
        let (sill, _) = self.snap_mm(&item.sill_mm).ok_or("bad sill")?;
        let head_mm = Q::parse(&item.sill_mm).ok_or("bad sill")?.add(&Q::parse(&item.height_mm).ok_or("bad height")?);
        let (head, _) = self.snap_mm(&head_mm.to_string()).ok_or("bad head")?;
        if head.cmp_value(&c.height).is_gt() {
            return Err("opening is taller than the wall".into());
        }
        // grid spans by closeness of their chord to the catalogue width; the first whose end a + span
        // the engine accepts (stays k-smooth) is taken
        let mut last = String::from("no angular span fits");
        let mut found = None;
        for span in self.curve_spans_for(&c, a.to_f64(), w.to_f64()).into_iter().take(64) {
            match self.space.combine(a, &span, false) {
                Ok(r) => {
                    found = Some((span, r.result));
                    break;
                }
                Err(e) => last = e.reason,
            }
        }
        let (span, end) = found.ok_or(last)?;
        if !c.closed() {
            let (lo, hi) = (c.a0.to_q(), c.a0.to_q().add(&c.sweep.to_q()));
            if a.to_q().lt(&lo) || hi.lt(&end.to_q()) {
                return Err("opening does not fit into the arc".into());
            }
        }
        let (s0, s1) = (a.to_f64(), end.to_f64());
        for o in &c.openings {
            let (p0, p1) = (o.a.to_f64(), o.a.to_f64() + o.span.to_f64());
            let overlap = |x0: f64, x1: f64| x0 < p1 - 1e-12 && p0 < x1 - 1e-12;
            if overlap(s0, s1) || (c.closed() && (overlap(s0 + 1.0, s1 + 1.0) || overlap(s0 - 1.0, s1 - 1.0))) {
                return Err("overlaps another opening".into());
            }
        }
        let chord = {
            let (p, q) = (c.at(s0, 0.0), c.at(s1, 0.0));
            ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt()
        };
        self.push_log(true, format!("{} in curve {ci}", item.name), vec![
            format!("start a = {} turn (angular grid), span = {} turn (grid value nearest the catalogue width {} mm)", a.fmt_frac(), span.fmt_frac(), item.width_mm),
            format!("end = a + span = {} turn through the engine; chord ≈ {:.0} mm only at Ψ", end.fmt_frac(), chord * self.unit.unit_m_f64() * 1000.0),
        ]);
        self.curves[ci].openings.push(ArcOpening { kind: item.kind, name: item.name.clone(), a: a.clone(), span, sill, head });
        self.embed_all();
        Ok(())
    }

    /// Angular spans (turns, grid den ≤ 360), ordered by how close their chord at parameter `t`
    /// is to `width` U.
    pub fn curve_spans_for(&self, c: &crate::model::Curve, t: f64, width: f64) -> Vec<Dim> {
        let mut v: Vec<(Dim, f64)> = self
            .space
            .grid_nodes(0.0005, 0.5, 360, 4000)
            .into_iter()
            .filter(|(_, v)| *v > 0.0)
            .map(|(dim, v)| {
                let (p, q) = (c.at(t, 0.0), c.at(t + v, 0.0));
                (dim, (((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt() - width).abs())
            })
            .collect();
        v.sort_by(|a, b| a.1.total_cmp(&b.1));
        v.into_iter().map(|x| x.0).collect()
    }

    /// Change a storey's height; the elevations above are re-added through the engine.
    pub fn set_level_height(&self, li: usize, h: &Dim, allow_penalty: bool) -> Result<Doc, String> {
        if h.is_zero() {
            return Err("zero height".into());
        }
        let sp = self.edit_space(allow_penalty);
        let mut d = self.clone();
        d.levels.get_mut(li).ok_or("no storey")?.height = h.clone();
        let mut tr = vec![];
        for j in li + 1..d.levels.len() {
            let below = d.levels[j - 1].clone();
            let el = sp.combine(&below.elevation, &below.height, false).map_err(|e| format!("storey {j} elevation: {}", e.reason))?.result;
            tr.push(format!("storey {j}: {} + {} = {} U", below.elevation.fmt_frac(), below.height.fmt_frac(), el.fmt_frac()));
            d.levels[j].elevation = el;
        }
        d.push_log(true, format!("Storey {li} height → {} U", h.fmt_frac()), tr);
        d.embed_all();
        Ok(d)
    }

    /// Rebuild a roof with a new kind / pitch (same footprint), keeping its glazing.
    pub fn rebuild_roof(&self, ri: usize, kind: RoofKind, pitch: &Dim) -> Result<Doc, String> {
        let mut d = self.clone();
        let r = d.roofs.get(ri).ok_or("no roof")?.clone();
        let idx = d.add_roof(kind, r.c.clone(), r.hx.clone(), r.hy.clone(), pitch.clone(), r.level)?;
        let mut nr = d.roofs.remove(idx);
        nr.glazing = r.glazing.clone();
        d.roofs[ri] = nr;
        Ok(d)
    }

    /// Rebuild a stair with new shape / risers / width (same start and direction).
    pub fn rebuild_stair(&self, si: usize, shape: StairShape, risers: u32, width: &Dim, allow_penalty: bool) -> Result<Doc, String> {
        let mut d = self.clone();
        let s: Stair = d.stairs.get(si).ok_or("no stair")?.clone();
        if !allow_penalty {
            let keep = d.active_level;
            d.active_level = s.level;
            let p = d.stair_plan(risers, shape, width);
            d.active_level = keep;
            let p = p?;
            if p.k > d.space.k {
                return Err(format!("{} risers need primes up to {} (outside D_{}): leave risers on auto or allow expanding the base", p.n, p.k, d.space.k));
            }
        }
        let keep = d.active_level;
        d.active_level = s.level;
        let idx = d.add_stair(s.at.clone(), s.dir, width.clone(), risers, shape);
        d.active_level = keep;
        let idx = idx?;
        let ns = d.stairs.remove(idx);
        d.stairs[si] = ns;
        Ok(d)
    }

    /// Parse typed values: "45", "45 U", "3/2", "3 trakt", "1500 mm", "4.2 m", several separated by
    /// spaces, commas or ×. U values must lie in D_k (else Proportional Snap); metric values are
    /// external and are snapped into D_k (§7.3). Returns the values and a note per snapped value.
    pub fn parse_lens(&self, s: &str) -> Result<Vec<(Dim, Option<String>)>, String> {
        let norm = s.replace(['×', ',', ';'], " ").replace(" x ", " ");
        let toks: Vec<&str> = norm.split_whitespace().collect();
        let mut out = vec![];
        let mut i = 0;
        while i < toks.len() {
            let t = toks[i];
            // number with a glued unit, e.g. "1500mm"
            let split = t.find(|c: char| c.is_alphabetic()).unwrap_or(t.len());
            let (num, glued) = t.split_at(split);
            let q = Q::parse(num).ok_or(format!("'{t}' is not a number"))?;
            let mut unit = glued.to_lowercase();
            if unit.is_empty() && i + 1 < toks.len() && Q::parse(toks[i + 1]).is_none() {
                unit = toks[i + 1].to_lowercase();
                i += 1;
            }
            i += 1;
            out.push(self.value_with_unit(&q, &unit)?);
        }
        if out.is_empty() {
            return Err("nothing typed".into());
        }
        Ok(out)
    }

    fn value_with_unit(&self, q: &Q, unit: &str) -> Result<(Dim, Option<String>), String> {
        let metric = match unit {
            "mm" => Some(q.div(&Q::int(1000))),
            "cm" => Some(q.div(&Q::int(100))),
            "m" => Some(q.clone()),
            _ => None,
        };
        if let Some(m) = metric {
            let u = self.unit.m_to_u(&m);
            let s = self.space.snap_value(&u, 24, false).into_iter().next().ok_or("cannot snap")?;
            let eps = s.delta.to_f64() * self.unit.unit_m_f64() * 1000.0;
            let note = (eps > 1e-9).then(|| format!("{q} {unit} snapped to {} U (ε {eps:.2} mm)", s.dim.fmt_frac()));
            return Ok((s.dim, note));
        }
        let base = match unit {
            "" | "u" => Dim::one(),
            name => self.secondary_units.iter().find(|(k, _)| k == name).map(|(_, d)| d.clone()).ok_or(format!("unknown unit '{name}'"))?,
        };
        match self.space.admit_q(q) {
            Ok((d, k)) if k <= self.space.k => Ok((d.mul(&base), None)),
            _ => {
                let v = q.mul(&base.to_q());
                let s = self.space.snap_value(&v, 24, false).into_iter().next().ok_or("cannot snap")?;
                Ok((s.dim.clone(), Some(format!("{v} ∉ D_{}: Proportional Snap → {} U", self.space.k, s.dim.fmt_frac()))))
            }
        }
    }

    /// Typed angle: "90°", "90 deg" (degrees) or "1/4" (turns). Returns turns on the angular grid.
    pub fn parse_turn(&self, s: &str) -> Result<(Dim, Option<String>), String> {
        let t = s.trim();
        let (num, deg) = if let Some(n) = t.strip_suffix('°').or_else(|| t.strip_suffix("deg")) { (n.trim(), true) } else { (t, false) };
        let q = Q::parse(num).ok_or("not an angle")?;
        let turns = if deg { q.div(&Q::int(360)) } else { q };
        match self.space.admit_q(&turns) {
            Ok((d, k)) if k <= self.space.k => Ok((d, None)),
            _ => {
                let snap = self.space.snap_value(&turns, 360, false).into_iter().next().ok_or("cannot snap")?;
                Ok((snap.dim.clone(), Some(format!("{s} → {} turn (angular grid)", snap.dim.fmt_frac()))))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_go_through_the_engine() {
        let d = Doc::sample();
        // move the oval basin right by 4 U: 60 + 4 = 64 ∈ D_7
        let sh = Shift { mag: Dim::int(4), neg: false };
        let ci = d.curves.iter().position(|c| c.kind == CurveKind::Oval).unwrap();
        let m = d.moved(ElemRef::Curve(ci), &sh, &Shift::zero(), false).unwrap();
        assert!(m.curves[ci].c.x.cmp_value(&Dim::int(64)).is_eq());
        // 60 + 1 = 61 is prime: rejected
        assert!(d.moved(ElemRef::Curve(ci), &Shift { mag: Dim::one(), neg: false }, &Shift::zero(), false).is_err());
        // shorten the hall's south wall (120 → 480) to end at 420: openings beyond are dropped
        let w = d.wall_set_end(0, true, &Dim::int(420), false).unwrap();
        assert!(w.walls[0].length.cmp_value(&Dim::int(300)).is_eq());
        assert!(w.walls[0].openings.len() < d.walls[0].openings.len());
        // diagonal: Pythagorean slope 3:4, typed L = 100 → d = 20 exactly
        let (dd, note) = d.diag_d_for_length(3, 4, &Dim::int(100));
        assert!(note.is_none() && dd.cmp_value(&Dim::int(20)).is_eq());
        // typed values
        let v = d.parse_lens("3 trakt, 1500 mm").unwrap();
        assert!(v[0].0.cmp_value(&Dim::int(90)).is_eq());
        assert!(v[1].1.is_some());
        let (t, _) = d.parse_turn("90°").unwrap();
        assert!(t.cmp_value(&Dim::frac(1, 4)).is_eq());
        // storey height change re-adds elevations
        let l = d.set_level_height(0, &Dim::int(27), false).unwrap();
        assert!(l.levels[1].elevation.cmp_value(&Dim::int(27)).is_eq());
        // opening in the rotunda
        let mut d2 = d.clone();
        let ri = d2.curves.iter().position(|c| c.kind == CurveKind::Circle).unwrap();
        let cat = d2.catalog[2].clone();
        d2.add_curve_opening(ri, &Dim::frac(1, 8), &cat).unwrap();
        assert_eq!(d2.curves[ri].openings.len(), 1);
        // stairs rebuilt to other shapes stay inside D_k; an explicit non-smooth count is refused
        let w = d.stairs[0].width.clone();
        let u = d.rebuild_stair(0, StairShape::U, 0, &w, false).unwrap();
        let m = u.stairs[0].risers as u64 / 2;
        assert!(crate::smooth::stormer(7, 2, 30).contains(&m) && u.space.k == 7);
        let sp = d.rebuild_stair(0, StairShape::Spiral, 0, &w, false).unwrap();
        assert!(sp.stairs[0].sweep.to_f64() > 0.0 && sp.space.k == 7);
        assert!(d.rebuild_stair(0, StairShape::U, 22, &w, false).is_err());
        // the angular snap prefers simple fractions close by
        assert!(d.space.snap_simplest(0.2469, 360, 0.004).0.cmp_value(&Dim::frac(1, 4)).is_eq());
    }
}
