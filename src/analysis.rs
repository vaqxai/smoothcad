//! Analyses over the exact model: smoothness order (heat-map), proportion lens, base shrinking,
//! setting-out on the integer grid ×M, and the area / cost schedule. Everything is computed on the
//! exponent vectors; floats appear only in the reported millimetres and money.

use crate::model::{CurveKind, Doc, ElemRef, RoofKind, StairShape};
use crate::smooth::{self, Dim, Q, Space, Surd};
use std::collections::HashMap;

/// Every element of one storey (or all storeys with `None`).
pub fn elems(doc: &Doc, level: Option<usize>) -> Vec<ElemRef> {
    let ok = |l: usize| level.is_none_or(|v| v == l);
    let mut v = vec![];
    v.extend(doc.walls.iter().enumerate().filter(|(_, w)| ok(w.level)).map(|(i, _)| ElemRef::Wall(i)));
    v.extend(doc.curves.iter().enumerate().filter(|(_, c)| ok(c.level)).map(|(i, _)| ElemRef::Curve(i)));
    v.extend(doc.columns.iter().enumerate().filter(|(_, c)| ok(c.level)).map(|(i, _)| ElemRef::Column(i)));
    v.extend(doc.rooms.iter().enumerate().filter(|(_, r)| ok(r.level)).map(|(i, _)| ElemRef::Room(i)));
    v.extend(doc.stairs.iter().enumerate().filter(|(_, s)| ok(s.level)).map(|(i, _)| ElemRef::Stair(i)));
    v.extend(doc.roofs.iter().enumerate().filter(|(_, r)| ok(r.level)).map(|(i, _)| ElemRef::Roof(i)));
    if level.is_none_or(|l| l == doc.active_level) {
        v.extend((0..doc.guides.len()).map(ElemRef::Guide));
    }
    v
}

pub fn name(doc: &Doc, e: ElemRef) -> String {
    match e {
        ElemRef::Wall(i) => format!("Wall {i}{}", if doc.walls.get(i).is_some_and(|w| w.is_diag()) { " (diag)" } else { "" }),
        ElemRef::Column(i) => format!("Column {i}"),
        ElemRef::Guide(i) => format!("Guide {i}"),
        ElemRef::Room(i) => doc.rooms.get(i).map(|r| r.name.clone()).unwrap_or_default(),
        ElemRef::Curve(i) => format!("{:?} {i}", doc.curves.get(i).map(|c| c.kind).unwrap_or(CurveKind::Circle)),
        ElemRef::Stair(i) => format!("Stair {i}"),
        ElemRef::Roof(i) => format!("{} roof {i}", doc.roofs.get(i).map(|r| r.kind.name()).unwrap_or("")),
    }
}

/// All stored dimensions of one element, named.
pub fn dims(doc: &Doc, e: ElemRef) -> Vec<(&'static str, Dim)> {
    match e {
        ElemRef::Wall(i) => doc.walls.get(i).map(|w| {
            let mut v = vec![("a.x", w.a.x.clone()), ("a.y", w.a.y.clone()), ("b.x", w.b.x.clone()), ("b.y", w.b.y.clone()), ("thickness", w.thick.clone()), ("height", w.height.clone())];
            match &w.diag {
                Some(d) => v.push(("leg d", d.d.clone())),
                None => v.push(("length", w.length.clone())),
            }
            for o in &w.openings {
                v.extend([("opening offset", o.offset.clone()), ("opening width", o.width.clone()), ("sill", o.sill.clone()), ("head", o.head.clone())]);
            }
            v
        }),
        ElemRef::Column(i) => doc.columns.get(i).map(|c| vec![("x", c.at.x.clone()), ("y", c.at.y.clone()), ("diameter", c.diameter.clone()), ("height", c.height.clone())]),
        ElemRef::Guide(i) => doc.guides.get(i).map(|g| vec![("pos", g.pos.clone())]),
        ElemRef::Room(i) => doc.rooms.get(i).map(|r| vec![("x", r.min.x.clone()), ("y", r.min.y.clone()), ("width", r.w.clone()), ("depth", r.h.clone())]),
        ElemRef::Curve(i) => doc.curves.get(i).map(|c| {
            let mut v = vec![("centre x", c.c.x.clone()), ("centre y", c.c.y.clone()), ("rx", c.rx.clone()), ("ry", c.ry.clone()), ("a0", c.a0.clone()), ("sweep", c.sweep.clone()), ("thickness", c.thick.clone()), ("height", c.height.clone())];
            for o in &c.openings {
                v.extend([("opening a", o.a.clone()), ("opening span", o.span.clone())]);
            }
            v
        }),
        ElemRef::Stair(i) => doc.stairs.get(i).map(|s| vec![("x", s.at.x.clone()), ("y", s.at.y.clone()), ("width", s.width.clone()), ("riser", s.riser.clone()), ("going", s.going.clone()), ("run", s.run.clone())]),
        ElemRef::Roof(i) => doc.roofs.get(i).map(|r| vec![("centre x", r.c.x.clone()), ("centre y", r.c.y.clone()), ("hx", r.hx.clone()), ("hy", r.hy.clone()), ("pitch", r.pitch.clone()), ("rise", r.rise.clone())]),
    }
    .unwrap_or_default()
}

/// Smoothness order of an element: the largest prime any of its dimensions needs.
pub fn order(doc: &Doc, e: ElemRef) -> u32 {
    dims(doc, e).iter().map(|(_, d)| d.order()).max().unwrap_or(1)
}

/// Heat-map colour by order: ≤3 blue, 5 green, 7 yellow, 11 orange, 13 red, above magenta.
pub fn order_color(o: u32) -> egui::Color32 {
    use egui::Color32 as C;
    match o {
        0..=3 => C::from_rgb(90, 160, 240),
        4..=5 => C::from_rgb(110, 210, 120),
        6..=7 => C::from_rgb(230, 210, 90),
        8..=11 => C::from_rgb(240, 150, 60),
        12..=13 => C::from_rgb(235, 80, 70),
        _ => C::from_rgb(220, 90, 220),
    }
}

/// The characteristic length the proportion lens compares (exact only).
pub fn primary(doc: &Doc, e: ElemRef) -> Option<(&'static str, Dim)> {
    match e {
        ElemRef::Wall(i) => {
            let w = doc.walls.get(i)?;
            match &w.diag {
                Some(d) => d.len.exact().map(|l| ("length", l)),
                None => Some(("length", w.length.clone())),
            }
        }
        ElemRef::Column(i) => doc.columns.get(i).map(|c| ("diameter", c.diameter.clone())),
        ElemRef::Room(i) => doc.rooms.get(i).map(|r| ("width", r.w.clone())),
        ElemRef::Curve(i) => doc.curves.get(i).map(|c| ("radius", c.rx.clone())),
        ElemRef::Stair(i) => doc.stairs.get(i).map(|s| ("width", s.width.clone())),
        ElemRef::Roof(i) => doc.roofs.get(i).map(|r| ("width", r.hx.mul(&Dim::int(2)))),
        ElemRef::Guide(_) => None,
    }
    .filter(|(_, d)| !d.is_zero())
}

/// Render-only centre of an element (for drawing lens links).
pub fn center(doc: &Doc, e: ElemRef) -> Option<[f64; 2]> {
    Some(match e {
        ElemRef::Wall(i) => {
            let w = doc.walls.get(i)?;
            let (a, b) = (w.a.f(), w.b.f());
            [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
        }
        ElemRef::Column(i) => doc.columns.get(i)?.at.f(),
        ElemRef::Room(i) => {
            let r = doc.rooms.get(i)?;
            let [x, y] = r.min.f();
            [x + r.w.to_f64() / 2.0, y + r.h.to_f64() / 2.0]
        }
        ElemRef::Curve(i) => doc.curves.get(i)?.c.f(),
        ElemRef::Stair(i) => doc.stairs.get(i)?.centre(),
        ElemRef::Roof(i) => doc.roofs.get(i)?.c.f(),
        ElemRef::Guide(_) => return None,
    })
}

/// Ratio a : b of the primary lengths (a group op).
pub fn ratio(doc: &Doc, a: ElemRef, b: ElemRef) -> Option<Dim> {
    Some(primary(doc, a)?.1.div(&primary(doc, b)?.1))
}

/// All pairs of the storey whose primary ratio equals `r` (or its inverse), excluding (a, b).
pub fn same_ratio_pairs(doc: &Doc, level: usize, r: &Dim) -> Vec<(ElemRef, ElemRef)> {
    let es: Vec<(ElemRef, Dim)> = elems(doc, Some(level)).into_iter().filter_map(|e| primary(doc, e).map(|p| (e, p.1))).collect();
    let mut out = vec![];
    for (i, (ea, da)) in es.iter().enumerate() {
        for (eb, db) in es.iter().skip(i + 1) {
            let q = da.div(db);
            if q.cmp_value(r).is_eq() {
                out.push((*ea, *eb));
            } else if db.div(da).cmp_value(r).is_eq() {
                out.push((*eb, *ea));
            }
        }
    }
    out
}

/// Ratios of `a` to every other element of the storey, grouped by equal ratio, simplest first.
pub fn ratio_groups(doc: &Doc, a: ElemRef) -> Vec<(Dim, Vec<ElemRef>)> {
    let lvl = match a {
        ElemRef::Wall(i) => doc.walls.get(i).map(|w| w.level),
        ElemRef::Curve(i) => doc.curves.get(i).map(|c| c.level),
        ElemRef::Column(i) => doc.columns.get(i).map(|c| c.level),
        ElemRef::Room(i) => doc.rooms.get(i).map(|r| r.level),
        ElemRef::Stair(i) => doc.stairs.get(i).map(|s| s.level),
        ElemRef::Roof(i) => doc.roofs.get(i).map(|r| r.level),
        ElemRef::Guide(_) => None,
    }
    .unwrap_or(doc.active_level);
    let mut groups: Vec<(Dim, Vec<ElemRef>)> = vec![];
    for e in elems(doc, Some(lvl)) {
        if e == a {
            continue;
        }
        let Some(r) = ratio(doc, a, e) else { continue };
        match groups.iter_mut().find(|g| g.0.cmp_value(&r).is_eq()) {
            Some(g) => g.1.push(e),
            None => groups.push((r, vec![e])),
        }
    }
    groups.sort_by(|x, y| x.0.complexity().total_cmp(&y.0.complexity()));
    groups
}

// ───────────────────────────── base shrinking ─────────────────────────────

pub struct ShrinkRow {
    pub elem: String,
    pub dim: &'static str,
    pub old: Dim,
    pub new: Dim,
    pub delta_mm: f64,
}

pub struct ShrinkReport {
    pub rows: Vec<ShrinkRow>,
    pub unchanged: usize,
    pub max_mm: f64,
    pub blockers: Vec<String>,
}

fn target_space(k: u32) -> Space {
    Space { k, penalty_budget: 0, total_penalty: 0, ..Space::default() }
}

/// Snap `v` into D_k (memoised by exact value, so equal coordinates stay equal and joins survive).
fn snap_into(sp: &Space, memo: &mut HashMap<String, Dim>, v: &Dim) -> Dim {
    if v.is_zero() || v.order() <= sp.k {
        return v.clone();
    }
    let key = v.fmt_frac();
    if let Some(d) = memo.get(&key) {
        return d.clone();
    }
    let s = sp.snap_value(&v.to_q(), 60, false).into_iter().next().map(|s| s.dim).unwrap_or_else(|| v.clone());
    memo.insert(key, s.clone());
    s
}

/// What would move if the whole project were projected into D_k (Proportional Snap on everything).
pub fn shrink_report(doc: &Doc, k: u32) -> ShrinkReport {
    let sp = target_space(k);
    let mut memo = HashMap::new();
    let um = doc.unit.unit_m_f64() * 1000.0;
    let mut rows = vec![];
    let mut unchanged = 0;
    let mut blockers = vec![];
    let total = doc.total_width();
    if total.order() > k {
        blockers.push(format!("plot width T·P = {} = {} needs {}: the project unit itself is not {k}-smooth", total.fmt_frac(), total.fmt_factors(), total.order()));
    }
    for e in elems(doc, None) {
        for (n, d) in dims(doc, e) {
            let s = snap_into(&sp, &mut memo, &d);
            if s.cmp_value(&d).is_eq() {
                unchanged += 1;
            } else {
                let delta_mm = (s.to_f64() - d.to_f64()).abs() * um;
                rows.push(ShrinkRow { elem: name(doc, e), dim: n, old: d, new: s, delta_mm });
            }
        }
    }
    rows.sort_by(|a, b| b.delta_mm.total_cmp(&a.delta_mm));
    let max_mm = rows.first().map(|r| r.delta_mm).unwrap_or(0.0);
    ShrinkReport { rows, unchanged, max_mm, blockers }
}

/// Apply the projection: every stored dimension is snapped (memoised), then the derived lengths are
/// recomputed from the snapped coordinates through the engine of the smaller space.
pub fn apply_shrink(doc: &Doc, k: u32) -> Result<(Doc, Vec<String>), String> {
    let rep = shrink_report(doc, k);
    if let Some(b) = rep.blockers.first() {
        return Err(b.clone());
    }
    let sp = target_space(k);
    let mut memo = HashMap::new();
    let mut d = doc.clone();
    // remember the far ends of spans before snapping (start + length, exact)
    let room_ends: Vec<(Q, Q)> = d.rooms.iter().map(|r| (r.min.x.to_q().add(&r.w.to_q()), r.min.y.to_q().add(&r.h.to_q()))).collect();
    for x in d.dims_mut() {
        *x = snap_into(&sp, &mut memo, x);
    }
    let mut notes = vec![];
    for (i, w) in d.walls.iter_mut().enumerate() {
        if let Some(dg) = &mut w.diag {
            dg.len = Surd { sq: dg.d.mul(&dg.d).mul(&Dim::int(dg.p * dg.p + dg.q * dg.q)) };
            w.length = dg.len.exact().unwrap_or(Dim::Zero);
            continue;
        }
        let (sa, sb) = if w.horizontal() { (&w.a.x, &w.b.x) } else { (&w.a.y, &w.b.y) };
        match sp.combine(sb, sa, true) {
            Ok(ok) => w.length = ok.result,
            Err(e) => notes.push(format!("wall {i}: |b − a| ∉ D_{k} ({})", e.reason)),
        }
    }
    for (i, r) in d.rooms.iter_mut().enumerate() {
        let to_dim = |q: &Q| -> Option<Dim> { sp.admit_q(q).ok().map(|x| x.0) };
        let (ex, ey) = &room_ends[i];
        let (Some(x1), Some(y1)) = (to_dim(ex).map(|v| snap_into(&sp, &mut memo, &v)), to_dim(ey).map(|v| snap_into(&sp, &mut memo, &v))) else {
            continue;
        };
        if let (Ok(w), Ok(h)) = (sp.combine(&x1, &r.min.x, true), sp.combine(&y1, &r.min.y, true)) {
            r.w = w.result;
            r.h = h.result;
        }
    }
    d.space.k = k;
    d.space.total_penalty = (smooth::prime_pi(k) as i64 - smooth::prime_pi(7) as i64).max(0) as u32;
    d.space.penalty_budget = d.space.penalty_budget.max(d.space.total_penalty);
    d.push_log(true, format!("Base shrunk to D_{k}: {} dimension(s) moved, max {:.1} mm", rep.rows.len(), rep.max_mm), notes.clone());
    Ok((d, notes))
}

// ───────────────────────────── setting-out ─────────────────────────────

/// Setting-out points on the integer grid: (element, point, X = x·M, Y = y·M, x mm, y mm).
pub fn setting_out(doc: &Doc) -> (Dim, Vec<[String; 6]>) {
    let m = doc.lcm_m();
    let mq = m.to_q();
    let um = doc.unit.unit_m_f64() * 1000.0;
    let mut rows = vec![];
    let mut push = |el: String, pt: &str, x: &Dim, y: &Dim| {
        let (xi, yi) = (x.to_q().mul(&mq), y.to_q().mul(&mq));
        rows.push([el, pt.to_string(), xi.to_string(), yi.to_string(), format!("{:.1}", x.to_f64() * um), format!("{:.1}", y.to_f64() * um)]);
    };
    for (i, w) in doc.walls.iter().enumerate() {
        push(format!("Wall {i} [S{}]", w.level), "a", &w.a.x, &w.a.y);
        push(format!("Wall {i} [S{}]", w.level), "b", &w.b.x, &w.b.y);
    }
    for (i, c) in doc.columns.iter().enumerate() {
        push(format!("Column {i} [S{}]", c.level), "centre", &c.at.x, &c.at.y);
    }
    for (i, c) in doc.curves.iter().enumerate() {
        push(format!("{:?} {i} [S{}]", c.kind, c.level), "centre", &c.c.x, &c.c.y);
    }
    for (i, s) in doc.stairs.iter().enumerate() {
        push(format!("Stair {i} [S{}]", s.level), "start", &s.at.x, &s.at.y);
    }
    for (i, r) in doc.roofs.iter().enumerate() {
        push(format!("Roof {i} [S{}]", r.level), "centre", &r.c.x, &r.c.y);
    }
    (m, rows)
}

pub fn setting_out_csv(doc: &Doc) -> String {
    let (m, rows) = setting_out(doc);
    let mut s = format!("# integer grid: X = x·M, M = {} ; grid step = {} m\nelement,point,X,Y,x_mm,y_mm\n", m.fmt_frac(), doc.unit.unit_m().div(&m.to_q()));
    for r in rows {
        s.push_str(&r.join(","));
        s.push('\n');
    }
    s
}

// ───────────────────────────── areas & cost ─────────────────────────────

#[derive(Clone)]
pub struct Rates {
    pub floor: f64,
    pub wall: f64,
    pub roof: f64,
    pub glazing: f64,
    pub stair: f64,
}

impl Default for Rates {
    fn default() -> Self {
        Rates { floor: 120.0, wall: 85.0, roof: 140.0, glazing: 450.0, stair: 4500.0 }
    }
}

pub struct AreaRow {
    pub storey: usize,
    pub group: &'static str,
    pub item: String,
    /// Exact description ("24800 U²", "π·2025 U²", "30·√5·… U²").
    pub exact: String,
    pub m2: f64,
    pub cost: f64,
}

/// Floor, wall-face, roof and glazing areas per storey with costs. Exact where the model is exact:
/// rectangles are group ops, curved areas exact multiples of π, sloped roofs surds; m² only at Ψ.
pub fn areas(doc: &Doc, rates: &Rates) -> Vec<AreaRow> {
    let u2 = doc.unit.unit_m_f64().powi(2);
    let pi = std::f64::consts::PI;
    let mut rows = vec![];
    for (i, r) in doc.rooms.iter().enumerate() {
        let a = r.w.mul(&r.h);
        let m2 = a.to_f64() * u2;
        rows.push(AreaRow { storey: r.level, group: "floor", item: format!("{} (room {i})", r.name), exact: format!("{} U²", a.fmt_frac()), m2, cost: m2 * rates.floor });
    }
    for (i, c) in doc.curves.iter().enumerate().filter(|(_, c)| c.closed()) {
        let a = c.rx.mul(&c.ry);
        let m2 = a.to_f64() * pi * u2;
        rows.push(AreaRow { storey: c.level, group: "floor", item: format!("{:?} {i} enclosure", c.kind), exact: format!("π·{} U²", a.fmt_frac()), m2, cost: m2 * rates.floor });
    }
    for (i, w) in doc.walls.iter().enumerate() {
        let (exact, a) = match &w.diag {
            Some(d) => {
                let s = d.len.mul(&w.height);
                (format!("{} U²", s.fmt()), s.to_f64())
            }
            None => {
                let a = w.length.mul(&w.height);
                (format!("{} U²", a.fmt_frac()), a.to_f64())
            }
        };
        let open: f64 = w.openings.iter().map(|o| o.width.to_f64() * (o.head.to_f64() - o.sill.to_f64())).sum();
        let m2 = (a - open) * u2;
        rows.push(AreaRow { storey: w.level, group: "wall face", item: format!("Wall {i} (net of {} opening(s))", w.openings.len()), exact, m2, cost: m2 * rates.wall });
        if open > 0.0 {
            rows.push(AreaRow { storey: w.level, group: "glazing", item: format!("Wall {i} openings"), exact: "Σ width·(head − sill)".into(), m2: open * u2, cost: open * u2 * rates.glazing });
        }
    }
    for (i, c) in doc.curves.iter().enumerate() {
        // centre-line length: exact π·2r·sweep for circles/arcs; ovals by Ramanujan (Ψ only)
        let (exact, len) = if c.kind == CurveKind::Oval {
            let (a, b) = (c.rx.to_f64(), c.ry.to_f64());
            ("Ramanujan perimeter × h (Ψ)".to_string(), pi * (3.0 * (a + b) - ((3.0 * a + b) * (a + 3.0 * b)).sqrt()))
        } else {
            let l = Dim::int(2).mul(&c.rx).mul(&c.sweep).mul(&c.height);
            (format!("π·{} U²", l.fmt_frac()), Dim::int(2).mul(&c.rx).mul(&c.sweep).to_f64() * pi)
        };
        let m2 = len * c.height.to_f64() * u2;
        rows.push(AreaRow { storey: c.level, group: "wall face", item: format!("{:?} {i}", c.kind), exact, m2, cost: m2 * rates.wall });
    }
    for (i, r) in doc.roofs.iter().enumerate() {
        let plan = r.hx.mul(&r.hy).mul(&Dim::int(4));
        let (exact, a) = match r.kind {
            RoofKind::Flat => (format!("{} U²", plan.fmt_frac()), plan.to_f64()),
            RoofKind::Dome => {
                // half-ellipsoid surface (Knud Thomsen approximation, Ψ only)
                let (a, b, c) = (r.hx.to_f64(), r.hy.to_f64(), r.rise.to_f64());
                let p = 1.6075;
                let s = 4.0 * pi * (((a * b).powf(p) + (a * c).powf(p) + (b * c).powf(p)) / 3.0).powf(1.0 / p) / 2.0;
                ("half-ellipsoid (Ψ)".to_string(), s)
            }
            _ => {
                // every slope has the same pitch: slope area = plan·√(1 + pitch²)
                let f = Surd { sq: Dim::one() };
                match doc.space.combine(&Dim::one(), &r.pitch.mul(&r.pitch), false) {
                    Ok(ok) if ok.new_k <= doc.space.k => {
                        let s = Surd { sq: ok.result }.mul(&plan);
                        (format!("{} U²", s.fmt()), s.to_f64())
                    }
                    _ => (format!("{} U²·√(1+p²) (∉ D_k)", plan.fmt_frac()), plan.to_f64() * (1.0 + r.pitch.to_f64().powi(2)).sqrt() * f.to_f64()),
                }
            }
        };
        let m2 = a * u2;
        rows.push(AreaRow { storey: r.level, group: "roof", item: format!("{} roof {i}", r.kind.name()), exact, m2, cost: m2 * rates.roof });
        if let Some(g) = &r.glazing {
            let ga = if r.kind == RoofKind::Dome { g.mul(g).mul(&r.hx).mul(&r.hy) } else { g.mul(g).mul(&plan) };
            let (ex, m2) = if r.kind == RoofKind::Dome { (format!("π·{} U²", ga.fmt_frac()), ga.to_f64() * pi * u2) } else { (format!("{} U² (plan)", ga.fmt_frac()), ga.to_f64() * u2) };
            rows.push(AreaRow { storey: r.level, group: "glazing", item: format!("{} roof {i} glazing f = {}", r.kind.name(), g.fmt_frac()), exact: ex, m2, cost: m2 * rates.glazing });
        }
    }
    for (i, s) in doc.stairs.iter().enumerate() {
        rows.push(AreaRow { storey: s.level, group: "stair", item: format!("{} stair {i}, {} risers", s.shape.name(), s.risers), exact: "1 unit".into(), m2: 0.0, cost: rates.stair * if s.shape == StairShape::U { 1.4 } else { 1.0 } });
    }
    rows.sort_by(|a, b| a.storey.cmp(&b.storey).then(a.group.cmp(b.group)));
    rows
}

pub fn areas_csv(doc: &Doc, rates: &Rates) -> String {
    let mut s = String::from("storey,group,item,exact,m2,cost\n");
    for r in areas(doc, rates) {
        s.push_str(&format!("{},{},\"{}\",\"{}\",{:.3},{:.2}\n", r.storey, r.group, r.item, r.exact, r.m2, r.cost));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyses_on_the_sample() {
        let d = Doc::sample();
        // everything in the sample is 7-smooth
        assert!(elems(&d, None).iter().all(|e| order(&d, *e) <= 7));
        // hall south wall 360 : interior divisions → ratios are exact group ops
        let g = ratio_groups(&d, ElemRef::Wall(0));
        assert!(!g.is_empty());
        // shrinking to D_5 is blocked by the plot width 630 = 2·3²·5·7
        let r = shrink_report(&d, 5);
        assert!(!r.blockers.is_empty());
        assert!(apply_shrink(&d, 5).is_err());
        // setting-out coordinates are integers
        let (_, rows) = setting_out(&d);
        assert!(rows.iter().all(|r| !r[2].contains('/') && !r[3].contains('/')));
        let a = areas(&d, &Rates::default());
        assert!(a.iter().any(|r| r.exact.starts_with('π')));
        assert!(a.iter().any(|r| r.group == "roof" && r.exact.contains("U²")));
    }
}
