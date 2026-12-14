//! Architectural document. Every coordinate and every length is an exact k-smooth `Dim`
//! in project units U; floats exist only for rendering and the construction export.

use crate::smooth::{self, Dim, OpErr, OpOk, ProjectUnit, Q, Space};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct P2 {
    pub x: Dim,
    pub y: Dim,
}

impl P2 {
    pub fn new(x: Dim, y: Dim) -> Self {
        P2 { x, y }
    }
    pub fn f(&self) -> [f64; 2] {
        [self.x.to_f64(), self.y.to_f64()]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpeningKind {
    Door,
    Window,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Opening {
    pub kind: OpeningKind,
    pub name: String,
    /// Offset of the opening's start from the wall's start point (along the wall).
    pub offset: Dim,
    pub width: Dim,
    pub sill: Dim,
    pub head: Dim,
}

/// Orthogonal wall; normalised so that `a` < `b` along its axis.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wall {
    pub a: P2,
    pub b: P2,
    pub length: Dim,
    pub thick: Dim,
    pub height: Dim,
    pub openings: Vec<Opening>,
}

impl Wall {
    pub fn horizontal(&self) -> bool {
        self.a.y == self.b.y
    }
    /// Coordinate of `a` along the wall axis.
    pub fn s0(&self) -> &Dim {
        if self.horizontal() { &self.a.x } else { &self.a.y }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Column {
    pub at: P2,
    pub diameter: Dim,
    pub height: Dim,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Guide {
    /// true: line x = pos; false: line y = pos.
    pub vertical: bool,
    pub pos: Dim,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Room {
    pub name: String,
    pub min: P2,
    pub w: Dim,
    pub h: Dim,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CatalogItem {
    pub name: String,
    pub kind: OpeningKind,
    pub width_mm: String,
    pub height_mm: String,
    pub sill_mm: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogEntry {
    pub ok: bool,
    pub title: String,
    pub trace: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Doc {
    pub unit: ProjectUnit,
    pub space: Space,
    pub plot_depth_m: String,
    pub plot_depth: Dim,
    pub walls: Vec<Wall>,
    pub columns: Vec<Column>,
    pub guides: Vec<Guide>,
    pub rooms: Vec<Room>,
    pub secondary_units: Vec<(String, Dim)>,
    pub catalog: Vec<CatalogItem>,
    pub log: Vec<LogEntry>,
}

pub type OpResult = Result<OpOk, OpErr>;

impl Doc {
    pub fn empty(unit: ProjectUnit, depth_m: &str) -> Doc {
        let mut d = Doc {
            secondary_units: smooth::default_secondary_units(unit.subdivisions),
            unit,
            space: Space::default(),
            plot_depth_m: depth_m.into(),
            plot_depth: Dim::Zero,
            walls: vec![],
            columns: vec![],
            guides: vec![],
            rooms: vec![],
            catalog: default_catalog(),
            log: vec![],
        };
        d.setup_space();
        d
    }

    /// Re-derive the unit space from the project unit and snap the external plot depth.
    pub fn setup_space(&mut self) {
        let total = self.unit.total_units();
        match self.space.admit_q(&Q::int(total as i64)) {
            Ok((_, k)) => {
                if let Err(e) = self.space.upgrade(k) {
                    self.push_log(false, "Plot width".into(), vec![e]);
                }
            }
            Err(e) => self.push_log(false, "Plot width (T·P not smooth)".into(), vec![e]),
        }
        let depth_u = Q::parse(&self.plot_depth_m).map(|m| self.unit.m_to_u(&m));
        if let Some(u) = depth_u {
            let snaps = self.space.snap_value(&u, 36, false);
            if let Some(s) = snaps.first() {
                let tr = vec![
                    format!("external depth {} m = {} U ≈ {:.4} U", self.plot_depth_m, u, u.to_f64()),
                    format!("Proportional Snap ({}) → {} U = {}", s.source, s.dim.fmt_frac(), s.dim.fmt_factors()),
                    format!("δ = {:.5} U = {:.1} mm (outside the clean space; stays at the boundary)", s.delta.to_f64(), s.delta.to_f64() * self.unit.unit_m_f64() * 1000.0),
                ];
                self.plot_depth = s.dim.clone();
                self.push_log(true, "Plot depth snapped into D_k".into(), tr);
            }
        }
    }

    pub fn total_width(&self) -> Dim {
        Dim::int(self.unit.total_units())
    }

    pub fn push_log(&mut self, ok: bool, title: String, trace: Vec<String>) {
        self.log.push(LogEntry { ok, title, trace });
        if self.log.len() > 300 {
            self.log.remove(0);
        }
    }

    /// Run an additive op, commit the base upgrade and canonically embed every registered vector.
    pub fn combine_commit(&mut self, title: &str, x: &Dim, y: &Dim, sub: bool) -> OpResult {
        let r = self.space.combine(x, y, sub);
        match &r {
            Ok(ok) => {
                let upgraded = ok.new_k > self.space.k;
                self.space.commit(ok);
                if upgraded {
                    self.embed_all();
                }
                self.push_log(true, format!("{title}  [{:?}]", ok.method), ok.trace.clone());
            }
            Err(e) => self.push_log(false, title.into(), e.trace.clone()),
        }
        r
    }

    /// x ± y; on rejection apply the Proportional Snap neighbourhood search on y.
    /// Returns (result, the possibly snapped y).
    pub fn combine_snap(&mut self, title: &str, x: &Dim, y: &Dim, sub: bool) -> Option<(Dim, Dim)> {
        if let Ok(ok) = self.combine_commit(title, x, y, sub) {
            return Some((ok.result, y.clone()));
        }
        let s = self.space.snap_combine(x, y, sub, 2)?;
        let mut tr = s.ok.trace.clone();
        tr.insert(0, format!("Proportional Snap (projection onto the current D_{}, no penalty spent): y = {} → y_cand = {} (δ = {:.5} U)", self.space.k, y.fmt_frac(), s.y_cand.fmt_frac(), s.delta));
        let upgraded = s.ok.new_k > self.space.k;
        self.space.commit(&s.ok);
        if upgraded {
            self.embed_all();
        }
        self.push_log(true, format!("{title} (snapped)"), tr);
        Some((s.ok.result, s.y_cand))
    }

    /// Every dimension registered in the document.
    pub fn dims_mut(&mut self) -> Vec<&mut Dim> {
        let mut v: Vec<&mut Dim> = vec![&mut self.plot_depth];
        for w in &mut self.walls {
            v.extend([&mut w.a.x, &mut w.a.y, &mut w.b.x, &mut w.b.y, &mut w.length, &mut w.thick, &mut w.height]);
            for o in &mut w.openings {
                v.extend([&mut o.offset, &mut o.width, &mut o.sill, &mut o.head]);
            }
        }
        for c in &mut self.columns {
            v.extend([&mut c.at.x, &mut c.at.y, &mut c.diameter, &mut c.height]);
        }
        for g in &mut self.guides {
            v.push(&mut g.pos);
        }
        for r in &mut self.rooms {
            v.extend([&mut r.min.x, &mut r.min.y, &mut r.w, &mut r.h]);
        }
        for (_, d) in &mut self.secondary_units {
            v.push(d);
        }
        v
    }

    pub fn all_dims(&self) -> Vec<Dim> {
        let mut c = self.clone();
        c.dims_mut().into_iter().map(|d| d.clone()).collect()
    }

    /// §4 canonical embedding ι: pad every registered vector with zeros for the new primes.
    pub fn embed_all(&mut self) {
        let n = self.space.n();
        for d in self.dims_mut() {
            d.embed(n);
        }
    }

    /// Orthogonal wall from a to b. Its length is computed through the engine (metric |x−y|).
    pub fn add_wall(&mut self, a: P2, b: P2, thick: Dim, height: Dim) -> Result<usize, String> {
        let horizontal = a.y == b.y;
        if !horizontal && a.x != b.x {
            return Err("walls must be orthogonal".into());
        }
        let (s_a, s_b) = if horizontal { (&a.x, &b.x) } else { (&a.y, &b.y) };
        let (a, b) = if s_a.cmp_value(s_b).is_gt() { (b.clone(), a.clone()) } else { (a.clone(), b.clone()) };
        let (s_a, s_b) = if horizontal { (a.x.clone(), b.x.clone()) } else { (a.y.clone(), b.y.clone()) };
        let length = self.combine_commit("Wall length d(a,b)", &s_b, &s_a, true).map_err(|e| e.reason)?.result;
        if length.is_zero() {
            return Err("zero-length wall".into());
        }
        let n = self.space.n();
        let mut w = Wall { a, b, length, thick, height, openings: vec![] };
        for d in [&mut w.a.x, &mut w.a.y, &mut w.b.x, &mut w.b.y, &mut w.length, &mut w.thick, &mut w.height] {
            d.embed(n);
        }
        self.walls.push(w);
        Ok(self.walls.len() - 1)
    }

    /// Room = 4 walls + an area record. Area = w·h is a pure group operation (always exact).
    pub fn add_room(&mut self, p: P2, q: P2, thick: Dim, height: Dim, name: String) -> Result<(), String> {
        let (x0, x1) = if p.x.cmp_value(&q.x).is_le() { (p.x.clone(), q.x.clone()) } else { (q.x.clone(), p.x.clone()) };
        let (y0, y1) = if p.y.cmp_value(&q.y).is_le() { (p.y.clone(), q.y.clone()) } else { (q.y.clone(), p.y.clone()) };
        let w = self.combine_commit("Room width", &x1, &x0, true).map_err(|e| e.reason)?.result;
        let h = self.combine_commit("Room depth", &y1, &y0, true).map_err(|e| e.reason)?.result;
        if w.is_zero() || h.is_zero() {
            return Err("degenerate room".into());
        }
        let c = [P2::new(x0.clone(), y0.clone()), P2::new(x1.clone(), y0.clone()), P2::new(x1, y1.clone()), P2::new(x0.clone(), y1)];
        for i in 0..4 {
            self.add_wall(c[i].clone(), c[(i + 1) % 4].clone(), thick.clone(), height.clone())?;
        }
        self.rooms.push(Room { name, min: P2::new(x0, y0), w, h });
        Ok(())
    }

    /// Divide the span [s0, s1] into `n` equal parts: step = (s1 − s0)/n (group op), positions s0 + i·step (engine).
    pub fn divide_span(&mut self, s0: &Dim, s1: &Dim, n: u32, vertical: bool) -> Vec<Dim> {
        let Ok(span) = self.combine_commit("Span to divide", s1, s0, true) else { return vec![] };
        let span = span.result;
        if span.is_zero() || n < 2 {
            return vec![];
        }
        let nd = match self.space.admit_q(&Q::int(n as i64)) {
            Ok((d, k)) => {
                if self.space.upgrade(k).is_err() {
                    self.push_log(false, format!("Divide by {n}"), vec![format!("{n} needs k={k}: over budget")]);
                    return vec![];
                }
                self.embed_all();
                d
            }
            Err(e) => {
                self.push_log(false, format!("Divide by {n}"), vec![e]);
                return vec![];
            }
        };
        let step = span.div(&nd);
        self.push_log(true, format!("Divide {} U by {n}", span.fmt_frac()), vec![format!("step = e_span − e_{n} = {} = {} U (exact group op)", step.fmt_factors(), step.fmt_frac())]);
        let mut out = vec![];
        for i in 1..n {
            let Ok((iv, _)) = self.space.admit_q(&Q::int(i as i64)) else {
                self.push_log(false, format!("multiplier {i}"), vec![format!("{i} not in D_k_cap")]);
                continue;
            };
            let off = step.mul(&iv);
            if let Some((pos, _)) = self.combine_snap(&format!("Division point {i}/{n}"), s0, &off, false) {
                if !self.guides.iter().any(|g| g.vertical == vertical && g.pos == pos) {
                    self.guides.push(Guide { vertical, pos: pos.clone() });
                }
                out.push(pos);
            }
        }
        self.embed_all();
        out
    }

    /// Snap an external catalogue size (mm) into D_k via continued fractions (§7.3 input snap).
    pub fn snap_mm(&self, mm: &str) -> Option<(Dim, f64)> {
        let m = Q::parse(mm)?.div(&Q::int(1000));
        let u = self.unit.m_to_u(&m);
        if u.is_zero() {
            return Some((Dim::Zero, 0.0));
        }
        let s = self.space.snap_value(&u, 24, false).into_iter().next()?;
        Some((s.dim, s.delta.to_f64() * self.unit.unit_m_f64() * 1000.0))
    }

    /// Place a catalogue opening into wall `wi` starting at axis coordinate `s` (U).
    pub fn add_opening(&mut self, wi: usize, s: &Dim, item: &CatalogItem) -> Result<(), String> {
        let (w, e_w) = self.snap_mm(&item.width_mm).ok_or("bad width")?;
        let (sill, _) = self.snap_mm(&item.sill_mm).ok_or("bad sill")?;
        // the head height is itself an external catalogue boundary (sill + height in mm): snap it directly
        let head_mm = Q::parse(&item.sill_mm).ok_or("bad sill")?.add(&Q::parse(&item.height_mm).ok_or("bad height")?);
        let (head, _) = self.snap_mm(&head_mm.to_string()).ok_or("bad head")?;
        let wall = self.walls.get(wi).ok_or("no wall")?.clone();
        // offset = |s − s0|; Proportional Snap moves the position if the difference leaves D_k
        let (offset, _) = self.combine_snap("Opening offset", wall.s0(), s, true).ok_or("offset rejected")?;
        // a fit test is a comparison, not a stored dimension: compare exactly in Q, no closure in D_k needed
        let end = offset.to_q().add(&w.to_q());
        if wall.length.to_q().lt(&end) || head.cmp_value(&wall.height).is_gt() {
            return Err("opening does not fit into the wall".into());
        }
        self.push_log(true, format!("Catalogue {} snapped", item.name), vec![format!("width {} mm → {} U (snap error {:.2} mm)", item.width_mm, w.fmt_frac(), e_w)]);
        self.walls[wi].openings.push(Opening { kind: item.kind, name: item.name.clone(), offset, width: w, sill, head });
        self.embed_all();
        Ok(())
    }

    /// Integer coordinates for the §6.3 projection.
    pub fn lcm_m(&self) -> Dim {
        let dims = self.all_dims();
        smooth::lcm_projection(dims.iter())
    }

    /// A small default project: 630 U plot, building over bays 3–18, odd (classical) divisions.
    pub fn sample() -> Doc {
        let mut d = Doc::empty(ProjectUnit::default(), "47.30");
        let t = Dim::frac(3, 2);
        let h = Dim::int(24);
        let i = Dim::int;
        let _ = d.add_room(P2::new(i(120), i(60)), P2::new(i(480), i(240)), t.clone(), h.clone(), "Hall".into());
        // classical odd division of the façade into 3 parts → interior walls
        let xs = d.divide_span(&i(120), &i(480), 3, true);
        for x in xs {
            let _ = d.add_wall(P2::new(x.clone(), i(60)), P2::new(x, i(240)), Dim::one(), h.clone());
        }
        // portico: 4 columns, 3 intercolumniations (odd — no column on the main axis)
        for k in 0..4u64 {
            d.columns.push(Column { at: P2::new(i(120 + 120 * k), i(30)), diameter: i(3), height: h.clone() });
        }
        let cat = d.catalog.clone();
        let _ = d.add_opening(0, &i(300), &cat[0]);
        for x in [150, 200, 400, 420] {
            let _ = d.add_opening(0, &i(x), &cat[3]);
        }
        for x in [150, 270, 400] {
            let _ = d.add_opening(2, &i(x), &cat[2]);
        }
        d.embed_all();
        d
    }
}

pub fn default_catalog() -> Vec<CatalogItem> {
    let it = |n: &str, k, w: &str, h: &str, s: &str| CatalogItem { name: n.into(), kind: k, width_mm: w.into(), height_mm: h.into(), sill_mm: s.into() };
    vec![
        it("Door 90×210", OpeningKind::Door, "900", "2100", "0"),
        it("Door 80×200", OpeningKind::Door, "800", "2000", "0"),
        it("Window 120×150", OpeningKind::Window, "1200", "1500", "900"),
        it("Window 90×120", OpeningKind::Window, "900", "1200", "900"),
        it("Window 180×150", OpeningKind::Window, "1800", "1500", "850"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_project_builds() {
        let d = Doc::sample();
        for e in &d.log {
            println!("{} {}", if e.ok { "OK " } else { "ERR" }, e.title);
            for l in &e.trace {
                println!("      {l}");
            }
        }
        println!("k={} penalty={} walls={} guides={} openings={}", d.space.k, d.space.total_penalty, d.walls.len(), d.guides.len(), d.walls.iter().map(|w| w.openings.len()).sum::<usize>());
        println!("M = {}", d.lcm_m().fmt_frac());
        assert_eq!(d.walls.len(), 6);
        assert_eq!(d.rooms.len(), 1);
        assert_eq!(d.walls.iter().map(|w| w.openings.len()).sum::<usize>(), 8);
        assert_eq!(d.space.k, 7, "the sample must stay in the clean 7-smooth space");
        assert!(!d.plot_depth.is_zero(), "plot depth must snap into D_k");
        assert!((d.plot_depth.to_f64() - 352.2757).abs() < 0.6, "depth {}", d.plot_depth.fmt_frac());
        // every registered vector has been canonically embedded
        let n = d.space.n();
        assert!(d.all_dims().iter().all(|x| x.is_zero() || x.exps().len() <= n));
        // integer grid export is exact
        let m = d.lcm_m().to_q();
        for x in d.all_dims() {
            assert_eq!(x.to_q().mul(&m).d, num_bigint::BigInt::from(1));
        }
    }
}
