//! Architectural document. Every coordinate and every length is an exact k-smooth `Dim`
//! in project units U; floats exist only for rendering and the construction export.

use crate::smooth::{self, Dim, OpErr, OpOk, ProjectUnit, Q, Space, Surd};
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

/// Reference to one element of the document (selection, editing, analysis).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElemRef {
    Wall(usize),
    Column(usize),
    Guide(usize),
    Room(usize),
    Curve(usize),
    Stair(usize),
    Roof(usize),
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

/// Straight wall. Orthogonal walls are normalised so that `a` < `b` along their axis and carry an
/// exact `length` ∈ D_k. Diagonal walls run along a smooth slope q:p with leg unit d; their length is
/// the surd L = d·√(p²+q²) (`diag`), exact in D_k only for Pythagorean slopes such as 4:3.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wall {
    pub a: P2,
    pub b: P2,
    pub length: Dim,
    pub thick: Dim,
    pub height: Dim,
    pub openings: Vec<Opening>,
    #[serde(default)]
    pub level: usize,
    #[serde(default)]
    pub diag: Option<Diag>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Diag {
    /// Leg unit d: Δx = d·q, Δy = d·p.
    pub d: Dim,
    pub q: u64,
    pub p: u64,
    /// L² = d²·(p²+q²), a pure group operation.
    pub len: Surd,
}

impl Wall {
    pub fn horizontal(&self) -> bool {
        self.diag.is_none() && self.a.y == self.b.y
    }
    pub fn is_diag(&self) -> bool {
        self.diag.is_some()
    }
    /// Coordinate of `a` along the wall axis (orthogonal walls).
    pub fn s0(&self) -> &Dim {
        if self.horizontal() { &self.a.x } else { &self.a.y }
    }
    pub fn len_f64(&self) -> f64 {
        match &self.diag {
            Some(d) => d.len.to_f64(),
            None => self.length.to_f64(),
        }
    }
    /// L² exactly, as a boundary rational (for fit tests).
    pub fn len2_q(&self) -> Q {
        match &self.diag {
            Some(d) => d.len.sq.to_q(),
            None => self.length.to_q().mul(&self.length.to_q()),
        }
    }
    pub fn fmt_len(&self) -> String {
        match &self.diag {
            Some(d) => d.len.fmt(),
            None => self.length.fmt_frac(),
        }
    }
    /// Render-only frame: origin a, unit direction u (a→b), unit normal n (u rotated +90°).
    pub fn frame(&self) -> ([f64; 2], [f64; 2], [f64; 2]) {
        let (a, b) = (self.a.f(), self.b.f());
        let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt().max(1e-12);
        let u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        (a, u, [-u[1], u[0]])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CurveKind {
    Circle,
    Arc,
    Oval,
}

/// Curved wall on an ellipse (circle: rx = ry). Angles are fractions of a full turn on the multiplicative
/// angular grid (n/d with n, d k-smooth): 1/8 = 45°, 1/6 = 60°, 1/5 = 72°, 1/7 … The sweep a1 − a0 is
/// an additive op checked by the engine; arc length and area are exact multiples of π (group ops).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Curve {
    pub kind: CurveKind,
    pub level: usize,
    pub c: P2,
    pub rx: Dim,
    pub ry: Dim,
    /// Start angle (turns).
    pub a0: Dim,
    /// Sweep (turns), 1 for full circles/ovals.
    pub sweep: Dim,
    pub thick: Dim,
    pub height: Dim,
    #[serde(default)]
    pub openings: Vec<ArcOpening>,
}

/// Opening in a curved wall: it spans the parameter angles [a, a + span] (turns, both on the angular
/// grid; a + span is an engine addition). Its chord width is derived, so it appears only at Ψ.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArcOpening {
    pub kind: OpeningKind,
    pub name: String,
    pub a: Dim,
    pub span: Dim,
    pub sill: Dim,
    pub head: Dim,
}

impl Curve {
    /// Render-only point at parameter angle t (turns), offset `extra` along the normal.
    pub fn at(&self, t: f64, extra: f64) -> [f64; 2] {
        let (cx, cy) = (self.c.x.to_f64(), self.c.y.to_f64());
        let (rx, ry) = (self.rx.to_f64(), self.ry.to_f64());
        let th = t * std::f64::consts::TAU;
        let (c, s) = (th.cos(), th.sin());
        let (nx, ny) = (ry * c, rx * s);
        let nl = (nx * nx + ny * ny).sqrt().max(1e-12);
        [cx + rx * c + extra * nx / nl, cy + ry * s + extra * ny / nl]
    }
    /// Render-only polyline over the parameter range [t0, t1] (turns).
    pub fn points_range(&self, t0: f64, t1: f64, extra: f64) -> Vec<[f64; 2]> {
        let n = (((t1 - t0) * 96.0).ceil() as usize).max(2);
        (0..=n).map(|k| self.at(t0 + (t1 - t0) * k as f64 / n as f64, extra)).collect()
    }
    /// Render-only: pieces along the curve (t0, t1 in turns, opening).
    pub fn pieces(&self) -> Vec<(f64, f64, Option<&ArcOpening>)> {
        let (a0, a1) = (self.a0.to_f64(), self.a0.to_f64() + self.sweep.to_f64());
        let mut ops: Vec<(f64, f64, &ArcOpening)> = self
            .openings
            .iter()
            .map(|o| {
                let mut a = o.a.to_f64();
                if self.closed() {
                    a = a.rem_euclid(1.0);
                }
                (a, a + o.span.to_f64(), o)
            })
            .collect();
        ops.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut out = vec![];
        let mut cur = a0;
        for (a, b, o) in ops {
            if a > cur {
                out.push((cur, a, None));
            }
            out.push((a, b, Some(o)));
            cur = b;
        }
        if a1 > cur {
            out.push((cur, a1, None));
        }
        out
    }
    /// Render-only polyline of the centre line.
    pub fn points(&self, extra: f64) -> Vec<[f64; 2]> {
        let (cx, cy) = (self.c.x.to_f64(), self.c.y.to_f64());
        let (rx, ry) = (self.rx.to_f64(), self.ry.to_f64());
        let (a0, sw) = (self.a0.to_f64() * std::f64::consts::TAU, self.sweep.to_f64() * std::f64::consts::TAU);
        let n = ((sw / std::f64::consts::TAU * 72.0).ceil() as usize).max(6);
        (0..=n)
            .map(|k| {
                let th = a0 + sw * k as f64 / n as f64;
                let (c, s) = (th.cos(), th.sin());
                // offset along the ellipse normal (∝ (ry·cos, rx·sin))
                let (nx, ny) = (ry * c, rx * s);
                let nl = (nx * nx + ny * ny).sqrt().max(1e-12);
                [cx + rx * c + extra * nx / nl, cy + ry * s + extra * ny / nl]
            })
            .collect()
    }
    pub fn closed(&self) -> bool {
        self.sweep.cmp_value(&Dim::one()).is_eq()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StairShape {
    #[default]
    Straight,
    /// Two flights of m = n/2 risers with a half landing; (m, m−1) is the Størmer pair.
    U,
    /// Winder treads around a newel: each tread turns sweep·n⁻¹ (a group op).
    Spiral,
}

impl StairShape {
    pub const ALL: [(StairShape, &'static str); 3] = [(StairShape::Straight, "Straight"), (StairShape::U, "U (half landing)"), (StairShape::Spiral, "Spiral")];
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|s| s.0 == self).map(|s| s.1).unwrap_or("")
    }
}

/// Stair up to the next storey. Straight: riser = H·n⁻¹, run = going·(n−1) (n, n−1 a Størmer pair).
/// U: n = 2m, each flight runs going·(m−1). Spiral: `width` is the radius, each tread turns sweep·n⁻¹.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stair {
    pub level: usize,
    /// Start of the centre line.
    pub at: P2,
    /// 0: +x, 1: +y, 2: −x, 3: −y.
    pub dir: u8,
    pub width: Dim,
    pub risers: u32,
    pub riser: Dim,
    pub going: Dim,
    pub run: Dim,
    #[serde(default)]
    pub shape: StairShape,
    /// Spiral: total turn (turns).
    #[serde(default)]
    pub sweep: Dim,
}

impl Stair {
    /// Render-only centre of a spiral: one radius ahead of `at` along the climbing direction, so
    /// the stair occupies the same band as a straight flight starting at `at` (for other shapes, `at`).
    pub fn centre(&self) -> [f64; 2] {
        let [x, y] = self.at.f();
        if self.shape != StairShape::Spiral {
            return [x, y];
        }
        let (u, r) = (self.dir_v(), self.width.to_f64());
        [x + u[0] * r, y + u[1] * r]
    }
    /// Render-only angle (radians) of a spiral's first tread: the side facing `at`.
    pub fn start_angle(&self) -> f64 {
        (self.dir as f64 + 2.0) * std::f64::consts::FRAC_PI_2
    }
    /// Render-only footprint polygons (each convex).
    pub fn footprint(&self) -> Vec<Vec<[f64; 2]>> {
        match self.shape {
            StairShape::Straight => vec![self.quad().to_vec()],
            StairShape::U => {
                let (f1, f2, landing) = self.u_parts();
                vec![f1.to_vec(), f2.to_vec(), landing.to_vec()]
            }
            StairShape::Spiral => {
                let [cx, cy] = self.centre();
                let r = self.width.to_f64();
                vec![(0..48).map(|k| { let a = k as f64 / 48.0 * std::f64::consts::TAU; [cx + r * a.cos(), cy + r * a.sin()] }).collect()]
            }
        }
    }
    /// Render-only: U stair flight 1, flight 2 (returning on the +n side) and the landing.
    pub fn u_parts(&self) -> ([[f64; 2]; 4], [[f64; 2]; 4], [[f64; 2]; 4]) {
        let u = self.dir_v();
        let n = [-u[1], u[0]];
        let [x, y] = self.at.f();
        let (w, r) = (self.width.to_f64(), self.run.to_f64());
        let p = |s: f64, c: f64| [x + u[0] * s + n[0] * c, y + u[1] * s + n[1] * c];
        let f1 = [p(0.0, w / 2.0), p(0.0, -w / 2.0), p(r, -w / 2.0), p(r, w / 2.0)];
        let f2 = [p(0.0, 1.5 * w), p(0.0, w / 2.0), p(r, w / 2.0), p(r, 1.5 * w)];
        let landing = [p(r, 1.5 * w), p(r, -w / 2.0), p(r + w, -w / 2.0), p(r + w, 1.5 * w)];
        (f1, f2, landing)
    }
    /// Render-only wedge of tread k of a spiral stair (core radius r0).
    pub fn wedge(&self, k: u32) -> Vec<[f64; 2]> {
        let [cx, cy] = self.centre();
        let r = self.width.to_f64();
        let r0 = r * 0.18;
        let step = self.sweep.to_f64() / self.risers.max(1) as f64 * std::f64::consts::TAU;
        let a0 = self.start_angle() + step * k as f64;
        let mut v = vec![[cx + r0 * a0.cos(), cy + r0 * a0.sin()]];
        for i in 0..=4 {
            let a = a0 + step * i as f64 / 4.0;
            v.push([cx + r * a.cos(), cy + r * a.sin()]);
        }
        v.push([cx + r0 * (a0 + step).cos(), cy + r0 * (a0 + step).sin()]);
        v
    }
    pub fn dir_v(&self) -> [f64; 2] {
        [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]][self.dir as usize % 4]
    }
    /// Render-only footprint corners (start-left, start-right, end-right, end-left).
    pub fn quad(&self) -> [[f64; 2]; 4] {
        let u = self.dir_v();
        let n = [-u[1], u[0]];
        let [x, y] = self.at.f();
        let (h, r) = (self.width.to_f64() / 2.0, self.run.to_f64());
        [[x + n[0] * h, y + n[1] * h], [x - n[0] * h, y - n[1] * h], [x - n[0] * h + u[0] * r, y - n[1] * h + u[1] * r], [x + n[0] * h + u[0] * r, y + n[1] * h + u[1] * r]]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoofKind {
    Flat,
    Shed,
    Gable,
    Hip,
    Dome,
}

impl RoofKind {
    pub const ALL: [(RoofKind, &'static str); 5] = [(RoofKind::Flat, "Flat"), (RoofKind::Shed, "Shed (mono-pitch)"), (RoofKind::Gable, "Gable"), (RoofKind::Hip, "Hip / pyramid"), (RoofKind::Dome, "Dome")];
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|r| r.0 == self).map(|r| r.1).unwrap_or("")
    }
}

/// Roof over a rectangle (centre c, half-extents hx, hy) sitting on top of `level`.
/// Pitch = rise/run ∈ D_k; rise = pitch·run is a group op; the rafter √(run² + rise²) = run·√(1+pitch²)
/// needs one engine addition (1 + pitch²) and is exact for Pythagorean pitches (3/4 → 5/4).
/// A dome is the half-ellipsoid inscribed in the rectangle with rise = pitch·min(hx, hy).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Roof {
    pub kind: RoofKind,
    pub level: usize,
    pub c: P2,
    pub hx: Dim,
    pub hy: Dim,
    pub pitch: Dim,
    pub rise: Dim,
    /// Ridge parallel to x (else y). For a shed roof: the high side is +y (else +x).
    pub ridge_x: bool,
    pub rafter: Option<Surd>,
    /// Glazed fraction f ∈ D_k: dome oculus radius f·r, flat rooflight f × f of the plan, a skylight
    /// band of f of each slope. Glazed area = f²·plan (or f·slope) — a group op.
    #[serde(default)]
    pub glazing: Option<Dim>,
}

/// Section cut: the line y = pos (`along_x`) or x = pos, looking towards +y / +x (or the opposite
/// with `flip`). Placed outside the building it is an elevation.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SectionLine {
    pub along_x: bool,
    pub pos: Dim,
    pub flip: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Level {
    pub name: String,
    pub elevation: Dim,
    pub height: Dim,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Column {
    #[serde(default)]
    pub level: usize,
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
    #[serde(default)]
    pub level: usize,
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
    #[serde(default)]
    pub curves: Vec<Curve>,
    #[serde(default)]
    pub stairs: Vec<Stair>,
    #[serde(default)]
    pub roofs: Vec<Roof>,
    #[serde(default = "default_levels")]
    pub levels: Vec<Level>,
    pub secondary_units: Vec<(String, Dim)>,
    /// The storey new elements are drawn on.
    #[serde(default)]
    pub active_level: usize,
    #[serde(default)]
    pub section: Option<SectionLine>,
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
            curves: vec![],
            stairs: vec![],
            roofs: vec![],
            levels: default_levels(),
            active_level: 0,
            section: None,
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
            if let Some(dg) = &mut w.diag {
                v.extend([&mut dg.d, &mut dg.len.sq]);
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
        for c in &mut self.curves {
            v.extend([&mut c.c.x, &mut c.c.y, &mut c.rx, &mut c.ry, &mut c.a0, &mut c.sweep, &mut c.thick, &mut c.height]);
            for o in &mut c.openings {
                v.extend([&mut o.a, &mut o.span, &mut o.sill, &mut o.head]);
            }
        }
        for st in &mut self.stairs {
            v.extend([&mut st.at.x, &mut st.at.y, &mut st.width, &mut st.riser, &mut st.going, &mut st.run, &mut st.sweep]);
        }
        for r in &mut self.roofs {
            v.extend([&mut r.c.x, &mut r.c.y, &mut r.hx, &mut r.hy, &mut r.pitch, &mut r.rise]);
            if let Some(rf) = &mut r.rafter {
                v.push(&mut rf.sq);
            }
            if let Some(g) = &mut r.glazing {
                v.push(g);
            }
        }
        for l in &mut self.levels {
            v.extend([&mut l.elevation, &mut l.height]);
        }
        if let Some(sl) = &mut self.section {
            v.push(&mut sl.pos);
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
        let mut w = Wall { a, b, length, thick, height, openings: vec![], level: self.active_level, diag: None };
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
        self.rooms.push(Room { level: self.active_level, name, min: P2::new(x0, y0), w, h });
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
        // orthogonal: offset = |s − s0| through the engine (Proportional Snap moves it if it leaves D_k);
        // diagonal: `s` already is the offset along the wall, a node of the multiplicative grid
        let offset = if wall.is_diag() { s.clone() } else { self.combine_snap("Opening offset", wall.s0(), s, true).ok_or("offset rejected")?.0 };
        // a fit test is a comparison, not a stored dimension: compare exactly in Q (squared, so that
        // surd lengths of diagonal walls compare exactly too), no closure in D_k needed
        let end = offset.to_q().add(&w.to_q());
        if wall.len2_q().lt(&end.mul(&end)) || head.cmp_value(&wall.height).is_gt() {
            return Err("opening does not fit into the wall".into());
        }
        self.push_log(true, format!("Catalogue {} snapped", item.name), vec![format!("width {} mm → {} U (snap error {:.2} mm)", item.width_mm, w.fmt_frac(), e_w)]);
        self.walls[wi].openings.push(Opening { kind: item.kind, name: item.name.clone(), offset, width: w, sill, head });
        self.embed_all();
        Ok(())
    }

    // ───────────── storeys

    pub fn level(&self, i: usize) -> &Level {
        &self.levels[i.min(self.levels.len() - 1)]
    }
    /// Render-only elevation of a storey's floor.
    pub fn z0(&self, i: usize) -> f64 {
        self.level(i).elevation.to_f64()
    }
    /// Render-only elevation of a storey's ceiling (where its roofs sit).
    pub fn z1(&self, i: usize) -> f64 {
        let l = self.level(i);
        l.elevation.to_f64() + l.height.to_f64()
    }

    /// New storey on top: elevation = elevation_top + height_top (an engine addition).
    pub fn add_level(&mut self, height: Dim) -> Result<usize, String> {
        let top = self.levels.last().cloned().ok_or("no levels")?;
        let n = self.levels.len();
        let el = self.combine_commit(&format!("Storey {n} elevation = {} + {}", top.elevation.fmt_frac(), top.height.fmt_frac()), &top.elevation, &top.height, false).map_err(|e| e.reason)?.result;
        let name = match n {
            1 => "First floor".to_string(),
            2 => "Second floor".to_string(),
            _ => format!("Floor {n}"),
        };
        self.levels.push(Level { name, elevation: el, height });
        self.embed_all();
        Ok(n)
    }

    // ───────────── diagonals

    /// Diagonal wall from `a` along slope q:p (x-leg : y-leg) with leg unit d, towards signs (sx, sy).
    /// b = a ± (d·q, d·p): two engine additions; L² = d²·(p²+q²) is a group op.
    pub fn add_wall_diag(&mut self, a: P2, d: &Dim, q: u64, p: u64, sx: bool, sy: bool, thick: Dim, height: Dim) -> Result<usize, String> {
        let (dx, dy) = (d.mul(&Dim::int(q)), d.mul(&Dim::int(p)));
        // a subtraction gives |x − y|: refuse to cross the origin of the plot
        if (!sx && a.x.cmp_value(&dx).is_lt()) || (!sy && a.y.cmp_value(&dy).is_lt()) {
            return Err("diagonal would leave the plot".into());
        }
        let bx = self.combine_commit(&format!("Diagonal end x = a.x {} {}·{q}", if sx { "+" } else { "−" }, d.fmt_frac()), &a.x, &dx, !sx).map_err(|e| e.reason)?.result;
        let by = self.combine_commit(&format!("Diagonal end y = a.y {} {}·{p}", if sy { "+" } else { "−" }, d.fmt_frac()), &a.y, &dy, !sy).map_err(|e| e.reason)?.result;
        let norm = Dim::int(p * p + q * q);
        let len = Surd { sq: d.mul(d).mul(&norm) };
        self.push_log(true, format!("Diagonal length L = {} U", len.fmt()), vec![
            format!("slope {q}:{p}, θ = {:.3}°", (p as f64).atan2(q as f64).to_degrees()),
            format!("L² = d²·({p}²+{q}²) = {}·{} = {} (group op, always exact)", d.mul(d).fmt_frac(), norm.fmt_factors(), len.sq.fmt_factors()),
            match len.exact() {
                Some(e) => format!("all exponents even → L = {} U ∈ D_k (Pythagorean direction)", e.fmt_frac()),
                None => format!("L = {} U: half-integer exponents (½·Z^n), exact as a surd; Ψ rounds it only at output ({:.4} U)", len.fmt(), len.to_f64()),
            },
        ]);
        let length = len.exact().unwrap_or(Dim::Zero);
        let n = self.space.n();
        let mut w = Wall { a, b: P2::new(bx, by), length, thick, height, openings: vec![], level: self.active_level, diag: Some(Diag { d: d.clone(), q, p, len }) };
        for x in [&mut w.a.x, &mut w.a.y, &mut w.b.x, &mut w.b.y, &mut w.length, &mut w.thick, &mut w.height] {
            x.embed(n);
        }
        self.walls.push(w);
        self.embed_all();
        Ok(self.walls.len() - 1)
    }

    // ───────────── curves

    /// Circle / oval / arc. For arcs, `a1` is the end angle (turns); the sweep a1 − a0 is an engine op.
    pub fn add_curve(&mut self, kind: CurveKind, c: P2, rx: Dim, ry: Dim, a0: Dim, a1: Dim, thick: Dim, height: Dim) -> Result<usize, String> {
        if rx.is_zero() || ry.is_zero() {
            return Err("zero radius".into());
        }
        let (a0, sweep) = if kind == CurveKind::Arc {
            // wrap: a1 < a0 → a1 + 1 turn
            let a1 = if a1.cmp_value(&a0).is_le() { self.combine_commit("Arc end + 1 turn", &a1, &Dim::one(), false).map_err(|e| e.reason)?.result } else { a1 };
            let sw = self.combine_commit("Arc sweep a1 − a0", &a1, &a0, true).map_err(|e| e.reason)?.result;
            if sw.is_zero() {
                return Err("zero sweep".into());
            }
            (a0, sw)
        } else {
            (Dim::Zero, Dim::one())
        };
        let len = Dim::int(2).mul(&rx).mul(&sweep);
        self.push_log(true, format!("{kind:?} r = {} U{}", rx.fmt_frac(), if rx != ry { format!(" × {} U", ry.fmt_frac()) } else { String::new() }), vec![
            format!("centre ({}, {}), angles on the multiplicative angular grid: a0 = {} turn, sweep = {} turn = {:.3}°", c.x.fmt_frac(), c.y.fmt_frac(), a0.fmt_frac(), sweep.fmt_frac(), sweep.to_f64() * 360.0),
            if rx == ry { format!("arc length = π·2r·sweep = π·{} U (group op; π stays symbolic)", len.fmt_frac()) } else { format!("proportion rx:ry = {} = {} (group op)", rx.div(&ry).fmt_frac(), rx.div(&ry).fmt_factors()) },
            format!("enclosed area = π·rx·ry·sweep = π·{} U²", rx.mul(&ry).mul(&sweep).fmt_frac()),
        ]);
        let n = self.space.n();
        let mut cv = Curve { kind, level: self.active_level, c, rx, ry, a0, sweep, thick, height, openings: vec![] };
        for x in [&mut cv.c.x, &mut cv.c.y, &mut cv.rx, &mut cv.ry, &mut cv.a0, &mut cv.sweep, &mut cv.thick, &mut cv.height] {
            x.embed(n);
        }
        self.curves.push(cv);
        Ok(self.curves.len() - 1)
    }

    // ───────────── stairs

    /// Plan a stair up to the next storey without changing the document. `risers = 0` chooses n
    /// automatically (closest riser to 175 mm; spirals 190 mm):
    /// * straight: n, n−1 a Størmer pair; riser = H·n⁻¹, run = going·(n−1);
    /// * U: n = 2m with (m, m−1) a Størmer pair; each flight runs going·(m−1);
    /// * spiral: n smooth; each tread turns sweep·n⁻¹, the walk-line going is π·(4/3·r·sweep·n⁻¹).
    /// The going of straight flights follows Blondel 2r + g = 630 mm.
    pub fn stair_plan(&self, risers: u32, shape: StairShape, width: &Dim) -> Result<StairPlan, String> {
        let h = self.level(self.active_level).height.clone();
        let um = self.unit.unit_m_f64();
        let mm = |d: &Dim| d.to_f64() * um * 1000.0;
        let k = self.space.k;
        let target = if shape == StairShape::Spiral { 190.0 } else { 175.0 };
        let closest = |c: &[u64], f: &dyn Fn(u64) -> u64| -> Option<u64> { c.iter().copied().min_by(|a, b| (mm(&h) / f(*a) as f64 - target).abs().total_cmp(&(mm(&h) / f(*b) as f64 - target).abs())) };
        let mut tr = vec![];
        let (n, m) = match shape {
            StairShape::Straight => {
                let c = smooth::stormer(k, 3, 60);
                tr.push(format!("Størmer pairs (n, n−1 both {k}-smooth) ≤ 60: {c:?}"));
                let n = if risers >= 2 { risers as u64 } else { closest(&c, &|n| n).ok_or("no Størmer pair")? };
                (n, n)
            }
            StairShape::U => {
                let c = smooth::stormer(k, 2, 30);
                tr.push(format!("U stair: n = 2m with (m, m−1) a Størmer pair, m ∈ {c:?}"));
                let m = if risers >= 2 { (risers as u64).div_ceil(2) } else { closest(&c, &|m| 2 * m).ok_or("no Størmer pair")? };
                (2 * m, m)
            }
            StairShape::Spiral => {
                let c: Vec<u64> = (6..=60).filter(|&v| smooth::factor_small(v as u128, k).is_some()).collect();
                let n = if risers >= 2 { risers as u64 } else { closest(&c, &|n| n).ok_or("no smooth n")? };
                (n, n)
            }
        };
        let (nd, k1) = self.space.admit_q(&Q::int(n as i64))?;
        // m − 1 multiplies the going of a flight; a spiral has no flight (run = 0)
        let (md1, k2) = if shape == StairShape::Spiral { (Dim::Zero, 0) } else { self.space.admit_q(&Q::int(m as i64 - 1))? };
        let riser = h.div(&nd);
        let r_mm = mm(&riser);
        tr.push(format!("riser = H·n⁻¹ = {} · {n}⁻¹ = {} U = {r_mm:.1} mm (group op)", h.fmt_frac(), riser.fmt_frac()));
        let (going, run, sweep) = if shape == StairShape::Spiral {
            // walk line at 2/3 of the radius; pick the total turn whose walk-line going is closest to 230 mm
            let sweeps = [Dim::frac(1, 2), Dim::frac(3, 4), Dim::one(), Dim::frac(5, 4), Dim::frac(3, 2)];
            let coef = |sw: &Dim| Dim::frac(4, 3).mul(width).mul(sw).div(&nd);
            let sw = sweeps.iter().min_by(|a, b| (mm(&coef(a)) * std::f64::consts::PI - 230.0).abs().total_cmp(&(mm(&coef(b)) * std::f64::consts::PI - 230.0).abs())).unwrap().clone();
            let g = coef(&sw);
            tr.push(format!("tread turn = sweep·n⁻¹ = {}·{n}⁻¹ = {} turn ({:.2}°, group op)", sw.fmt_frac(), sw.div(&nd).fmt_frac(), sw.to_f64() / n as f64 * 360.0));
            tr.push(format!("walk-line going (r·2/3) = π·{} U ≈ {:.0} mm — π stays symbolic", g.fmt_frac(), mm(&g) * std::f64::consts::PI));
            (g, Dim::Zero, sw)
        } else {
            let g_mm = 630.0 - 2.0 * r_mm;
            let (going, eps) = self.snap_mm(&format!("{g_mm:.1}")).ok_or("going")?;
            let run = going.mul(&md1);
            tr.push(format!("Blondel 2r + g = 630 mm → g = {g_mm:.1} mm → snapped going {} U (ε {eps:.2} mm)", going.fmt_frac()));
            tr.push(format!("run{} = going·({}−1) = {}·{} = {} U = {} (group op)", if shape == StairShape::U { " per flight" } else { "" }, m, going.fmt_frac(), m - 1, run.fmt_frac(), self.unit.fmt_mm(&run)));
            (going, run, Dim::Zero)
        };
        Ok(StairPlan { n, riser, going, run, sweep, k: k1.max(k2), trace: tr })
    }

    pub fn add_stair(&mut self, at: P2, dir: u8, width: Dim, risers: u32, shape: StairShape) -> Result<usize, String> {
        let p = self.stair_plan(risers, shape, &width)?;
        if self.space.upgrade(p.k)? > 0 {
            self.embed_all();
        }
        self.push_log(true, format!("{} stair: {} risers × {} U", shape.name(), p.n, p.riser.fmt_frac()), p.trace);
        let nn = self.space.n();
        let mut st = Stair { level: self.active_level, at, dir, width, risers: p.n as u32, riser: p.riser, going: p.going, run: p.run, shape, sweep: p.sweep };
        for x in [&mut st.at.x, &mut st.at.y, &mut st.width, &mut st.riser, &mut st.going, &mut st.run, &mut st.sweep] {
            x.embed(nn);
        }
        self.stairs.push(st);
        Ok(self.stairs.len() - 1)
    }

    // ───────────── roofs

    pub fn add_roof(&mut self, kind: RoofKind, c: P2, hx: Dim, hy: Dim, pitch: Dim, level: usize) -> Result<usize, String> {
        if hx.is_zero() || hy.is_zero() {
            return Err("degenerate roof".into());
        }
        let ridge_x = hx.cmp_value(&hy).is_ge();
        let short = if ridge_x { hy.clone() } else { hx.clone() };
        let mut tr = vec![];
        let (run, rise) = match kind {
            RoofKind::Flat => (Dim::Zero, Dim::Zero),
            // the shed rises over the full short span
            RoofKind::Shed => (short.mul(&Dim::int(2)), pitch.mul(&short).mul(&Dim::int(2))),
            RoofKind::Gable | RoofKind::Hip | RoofKind::Dome => (short.clone(), pitch.mul(&short)),
        };
        if kind != RoofKind::Flat {
            tr.push(format!("pitch = {} ({:.2}°), run = {} U, rise = pitch·run = {} U = {} (group op)", pitch.fmt_frac(), pitch.to_f64().atan().to_degrees(), run.fmt_frac(), rise.fmt_frac(), self.unit.fmt_mm(&rise)));
        }
        if kind == RoofKind::Hip {
            let long = if ridge_x { &hx } else { &hy };
            match self.space.combine(long, &short, true) {
                Ok(ok) => tr.push(format!("ridge half-length = {} − {} = {} U{}", long.fmt_frac(), short.fmt_frac(), ok.result.fmt_frac(), if ok.result.is_zero() { " → pyramid" } else { "" })),
                Err(e) => tr.push(format!("ridge half-length ∉ D_k ({})", e.reason)),
            }
        }
        let mut rafter = None;
        if matches!(kind, RoofKind::Shed | RoofKind::Gable | RoofKind::Hip) {
            // rafter = run·√(1 + pitch²): one engine addition
            match self.space.combine(&Dim::one(), &pitch.mul(&pitch), false) {
                Ok(ok) if ok.new_k <= self.space.k => {
                    let s1 = ok.result.fmt_frac();
                    let r = Surd { sq: ok.result }.mul(&run);
                    tr.push(format!("rafter = run·√(1 + pitch²) = {}·√({s1}) = {} U{}", run.fmt_frac(), r.fmt(), if r.exact().is_some() { " — Pythagorean pitch, exact in D_k" } else { " (surd)" }));
                    rafter = Some(r);
                }
                _ => tr.push(format!("1 + pitch² = 1 + {} ∉ D_{}: the rafter has no exact length here (Ψ only: {:.4} U)", pitch.mul(&pitch).fmt_frac(), self.space.k, run.to_f64() * (1.0 + pitch.to_f64().powi(2)).sqrt())),
            }
        }
        if kind == RoofKind::Dome {
            tr.push(format!("half-ellipsoid over the inscribed ellipse {} × {} U, rise = pitch·min(hx, hy)", hx.fmt_frac(), hy.fmt_frac()));
        }
        self.push_log(true, format!("{} roof over storey {level}", kind.name()), tr);
        let n = self.space.n();
        let mut r = Roof { kind, level, c, hx, hy, pitch, rise, ridge_x, rafter, glazing: None };
        for x in [&mut r.c.x, &mut r.c.y, &mut r.hx, &mut r.hy, &mut r.pitch, &mut r.rise] {
            x.embed(n);
        }
        self.roofs.push(r);
        Ok(self.roofs.len() - 1)
    }

    /// Roof over the rectangle p–q: half-extents |q − p|·2⁻¹ (engine op + group op), centre p + h (engine op).
    pub fn add_roof_rect(&mut self, kind: RoofKind, p: &P2, q: &P2, pitch: Dim, level: usize) -> Result<usize, String> {
        let (x0, x1) = if p.x.cmp_value(&q.x).is_le() { (&p.x, &q.x) } else { (&q.x, &p.x) };
        let (y0, y1) = if p.y.cmp_value(&q.y).is_le() { (&p.y, &q.y) } else { (&q.y, &p.y) };
        let half = Dim::frac(1, 2);
        let hx = self.combine_commit("Roof width", x1, x0, true).map_err(|e| e.reason)?.result.mul(&half);
        let hy = self.combine_commit("Roof depth", y1, y0, true).map_err(|e| e.reason)?.result.mul(&half);
        let cx = self.combine_commit("Roof centre x", x0, &hx, false).map_err(|e| e.reason)?.result;
        let cy = self.combine_commit("Roof centre y", y0, &hy, false).map_err(|e| e.reason)?.result;
        self.add_roof(kind, P2::new(cx, cy), hx, hy, pitch, level)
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
            d.columns.push(Column { level: 0, at: P2::new(i(120 + 120 * k), i(30)), diameter: i(3), height: h.clone() });
        }
        let cat = d.catalog.clone();
        let _ = d.add_opening(0, &i(300), &cat[0]);
        for x in [150, 200, 400, 420] {
            let _ = d.add_opening(0, &i(x), &cat[3]);
        }
        for x in [150, 270, 400] {
            let _ = d.add_opening(2, &i(x), &cat[2]);
        }
        // wing walls: two diagonals on the Pythagorean slope 3:4 (leg unit 15 → L = 75 exactly)
        let _ = d.add_wall_diag(P2::new(i(120), i(60)), &i(15), 3, 4, false, false, t.clone(), Dim::int(12));
        let _ = d.add_wall_diag(P2::new(i(480), i(60)), &i(15), 3, 4, true, false, t.clone(), Dim::int(12));
        // apse: half circle behind the hall, rotunda east of it, oval garden basin to the west
        let _ = d.add_curve(CurveKind::Arc, P2::new(i(300), i(240)), i(60), i(60), Dim::Zero, Dim::frac(1, 2), t.clone(), h.clone());
        let _ = d.add_curve(CurveKind::Circle, P2::new(i(560), i(150)), i(45), i(45), Dim::Zero, Dim::one(), t.clone(), h.clone());
        let _ = d.add_curve(CurveKind::Oval, P2::new(i(60), i(150)), i(36), i(64), Dim::Zero, Dim::one(), Dim::one(), i(3));
        // stair from the hall up to the roof terrace
        let _ = d.add_stair(P2::new(i(135), i(70)), 1, Dim::frac(15, 2), 0, StairShape::Straight);
        // first floor: a smaller room on the terrace
        if let Ok(l1) = d.add_level(Dim::int(21)) {
            d.active_level = l1;
            let _ = d.add_room(P2::new(i(180), i(90)), P2::new(i(420), i(210)), t.clone(), Dim::int(21), "Loggia".into());
            let _ = d.add_opening(8, &i(240), &cat[2]);
            let _ = d.add_opening(8, &i(360), &cat[2]);
            let _ = d.add_roof(RoofKind::Hip, P2::new(i(300), i(150)), i(120), i(60), Dim::frac(1, 2), l1);
            d.active_level = 0;
        }
        let _ = d.add_roof(RoofKind::Flat, P2::new(i(300), i(150)), i(180), i(90), Dim::one(), 0);
        let _ = d.add_roof(RoofKind::Dome, P2::new(i(560), i(150)), i(45), i(45), Dim::one(), 0);
        let _ = d.add_roof(RoofKind::Gable, P2::new(i(300), i(40)), i(180), i(20), Dim::frac(3, 4), 0);
        d.section = Some(SectionLine { along_x: true, pos: Dim::int(150), flip: false });
        d.embed_all();
        d
    }
}

pub struct StairPlan {
    pub n: u64,
    pub riser: Dim,
    pub going: Dim,
    pub run: Dim,
    pub sweep: Dim,
    pub k: u32,
    pub trace: Vec<String>,
}

pub fn default_levels() -> Vec<Level> {
    vec![Level { name: "Ground floor".into(), elevation: Dim::Zero, height: Dim::int(24) }]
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
        assert_eq!(d.walls.len(), 12);
        assert_eq!(d.rooms.len(), 2);
        assert_eq!(d.walls.iter().map(|w| w.openings.len()).sum::<usize>(), 10);
        assert_eq!((d.curves.len(), d.stairs.len(), d.roofs.len(), d.levels.len()), (3, 1, 4, 2));
        let diags: Vec<_> = d.walls.iter().filter(|w| w.is_diag()).collect();
        assert_eq!(diags.len(), 2);
        assert!(diags.iter().all(|w| w.length.cmp_value(&Dim::int(75)).is_eq()), "3:4:5 diagonals are exact");
        assert_eq!(d.stairs[0].risers, 21);
        assert_eq!(d.roofs[3].rafter.as_ref().and_then(|r| r.exact()), Some(Dim::int(25)));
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
