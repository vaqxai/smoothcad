//! Output layer Ψ: metres / millimetres with explicit rounding error, DXF, and the ×M integer grid.

use crate::model::Doc;
use crate::smooth::{Dim, Q};
use crate::joins::{piece_quad, wall_ends};
use crate::view2d::wall_pieces;
use std::fmt::Write as _;

pub fn schedule_rows(doc: &Doc) -> Vec<[String; 7]> {
    let n = doc.space.n();
    let mut rows = vec![];
    let mut push = |el: String, name: &str, d: &Dim| {
        let (mm, e) = doc.unit.to_mm(d);
        rows.push([el, name.to_string(), d.fmt_frac(), d.fmt_vec(n), doc.unit.to_m(d).to_string(), mm.to_string(), format!("{e:.3}")]);
    };
    push("Plot".into(), "width", &doc.total_width());
    push("Plot".into(), "depth", &doc.plot_depth);
    for (i, l) in doc.levels.iter().enumerate() {
        let el = format!("Storey {i} ({})", l.name);
        push(el.clone(), "elevation", &l.elevation);
        push(el, "height", &l.height);
    }
    for (i, w) in doc.walls.iter().enumerate() {
        let el = format!("Wall {i} [S{}]", w.level);
        push(el.clone(), "a.x", &w.a.x);
        push(el.clone(), "a.y", &w.a.y);
        match &w.diag {
            Some(dg) => {
                push(el.clone(), "b.x", &w.b.x);
                push(el.clone(), "b.y", &w.b.y);
                push(el.clone(), &format!("leg unit d (slope {}:{})", dg.q, dg.p), &dg.d);
                match dg.len.exact() {
                    Some(l) => push(el.clone(), "length (Pythagorean)", &l),
                    None => push(el.clone(), &format!("length² (L = {})", dg.len.fmt()), &dg.len.sq),
                }
            }
            None => push(el.clone(), "length", &w.length),
        }
        push(el.clone(), "thickness", &w.thick);
        push(el.clone(), "height", &w.height);
        for (j, o) in w.openings.iter().enumerate() {
            let el = format!("Wall {i} / {} {j}", o.name);
            push(el.clone(), "offset", &o.offset);
            push(el.clone(), "width", &o.width);
            push(el.clone(), "sill", &o.sill);
            push(el.clone(), "head", &o.head);
        }
    }
    for (i, c) in doc.columns.iter().enumerate() {
        let el = format!("Column {i}");
        push(el.clone(), "x", &c.at.x);
        push(el.clone(), "y", &c.at.y);
        push(el.clone(), "diameter", &c.diameter);
    }
    for (i, g) in doc.guides.iter().enumerate() {
        push(format!("Guide {i}"), if g.vertical { "x" } else { "y" }, &g.pos);
    }
    for r in &doc.rooms {
        push(r.name.clone(), "width", &r.w);
        push(r.name.clone(), "depth", &r.h);
    }
    for (i, c) in doc.curves.iter().enumerate() {
        let el = format!("{:?} {i} [S{}]", c.kind, c.level);
        push(el.clone(), "centre x", &c.c.x);
        push(el.clone(), "centre y", &c.c.y);
        push(el.clone(), "rx", &c.rx);
        if c.rx != c.ry {
            push(el.clone(), "ry", &c.ry);
        }
        if c.kind == crate::model::CurveKind::Arc {
            push(el.clone(), "start (turns)", &c.a0);
            push(el.clone(), "sweep (turns)", &c.sweep);
        }
        push(el.clone(), "thickness", &c.thick);
        push(el.clone(), "height", &c.height);
        for o in &c.openings {
            let oe = format!("{el} · {}", o.name);
            push(oe.clone(), "at (turns)", &o.a);
            push(oe.clone(), "span (turns)", &o.span);
            push(oe.clone(), "sill", &o.sill);
            push(oe, "head", &o.head);
        }
    }
    for (i, st) in doc.stairs.iter().enumerate() {
        let el = format!("{} stair {i} [S{}] {} risers", st.shape.name(), st.level, st.risers);
        push(el.clone(), "start x", &st.at.x);
        push(el.clone(), "start y", &st.at.y);
        push(el.clone(), "riser", &st.riser);
        if st.shape == crate::model::StairShape::Spiral {
            push(el.clone(), "walk-line going (×π)", &st.going);
            push(el.clone(), "sweep (turns)", &st.sweep);
        } else {
            push(el.clone(), "going", &st.going);
            push(el.clone(), "run", &st.run);
        }
        push(el, "width", &st.width);
    }
    for (i, r) in doc.roofs.iter().enumerate() {
        let el = format!("{} roof {i} [S{}]", r.kind.name(), r.level);
        push(el.clone(), "centre x", &r.c.x);
        push(el.clone(), "centre y", &r.c.y);
        push(el.clone(), "half-width", &r.hx);
        push(el.clone(), "half-depth", &r.hy);
        if r.kind != crate::model::RoofKind::Flat {
            push(el.clone(), "pitch", &r.pitch);
            push(el.clone(), "rise", &r.rise);
        }
        if let Some(rf) = &r.rafter {
            match rf.exact() {
                Some(l) => push(el.clone(), "rafter (exact)", &l),
                None => push(el.clone(), &format!("rafter² (L = {})", rf.fmt()), &rf.sq),
            }
        }
        if let Some(g) = &r.glazing {
            let what = match r.kind {
                crate::model::RoofKind::Dome => "oculus radius fraction",
                crate::model::RoofKind::Flat => "rooflight fraction",
                _ => "skylight fraction",
            };
            push(el.clone(), what, g);
        }
    }
    rows
}

pub fn schedule_csv(doc: &Doc) -> String {
    let mut s = String::from("element,dimension,units_U,exponent_vector,metres_exact,mm,rounding_error_mm\n");
    for r in schedule_rows(doc) {
        let _ = writeln!(s, "{}", r.iter().map(|c| format!("\"{}\"", c.replace('"', "'"))).collect::<Vec<_>>().join(","));
    }
    s
}

fn mm(doc: &Doc, u: f64) -> f64 {
    (u * doc.unit.unit_m_f64() * 1000.0).round()
}

/// Minimal R12 ASCII DXF in millimetres.
pub fn dxf(doc: &Doc) -> String {
    let mut s = String::from("0\nSECTION\n2\nENTITIES\n");
    let line = |s: &mut String, layer: &str, a: [f64; 2], b: [f64; 2]| {
        let _ = write!(s, "0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n", mm(doc, a[0]), mm(doc, a[1]), mm(doc, b[0]), mm(doc, b[1]));
    };
    let (w, d) = (doc.total_width().to_f64(), doc.plot_depth.to_f64());
    for (a, b) in [([0.0, 0.0], [w, 0.0]), ([w, 0.0], [w, d]), ([w, d], [0.0, d]), ([0.0, d], [0.0, 0.0])] {
        line(&mut s, "PLOT", a, b);
    }
    let poly = |s: &mut String, layer: &str, pts: &[[f64; 2]], closed: bool| {
        for k in 0..pts.len().saturating_sub(1) {
            line(s, layer, pts[k], pts[k + 1]);
        }
        if closed && pts.len() > 2 {
            line(s, layer, pts[pts.len() - 1], pts[0]);
        }
    };
    let ends = wall_ends(doc);
    for (wi, wl) in doc.walls.iter().enumerate() {
        for (a, b, op) in wall_pieces(wl) {
            let layer = format!("S{}_{}", wl.level, if op.is_some() { "OPENINGS" } else { "WALLS" });
            poly(&mut s, &layer, &piece_quad(wl, &ends[wi], a, b), true);
        }
    }
    for c in &doc.curves {
        let t = c.thick.to_f64() / 2.0;
        let layer = format!("S{}_WALLS", c.level);
        for (t0, t1, op) in c.pieces() {
            let ly = if op.is_some() { format!("S{}_OPENINGS", c.level) } else { layer.clone() };
            let (o, i) = (c.points_range(t0, t1, t), c.points_range(t0, t1, -t));
            poly(&mut s, &ly, &o, false);
            poly(&mut s, &ly, &i, false);
            if op.is_some() {
                line(&mut s, &ly, o[0], i[0]);
                line(&mut s, &ly, *o.last().unwrap(), *i.last().unwrap());
            }
        }
        let (o, i) = (c.points(t), c.points(-t));
        if !c.closed() {
            line(&mut s, &layer, o[0], i[0]);
            line(&mut s, &layer, *o.last().unwrap(), *i.last().unwrap());
        }
    }
    for st in &doc.stairs {
        let layer = format!("S{}_STAIRS", st.level);
        for f in st.footprint() {
            poly(&mut s, &layer, &f, true);
        }
        for (tread, _, _) in crate::section::stair_solids(doc, st) {
            poly(&mut s, &layer, &tread, true);
        }
    }
    for r in &doc.roofs {
        let layer = format!("S{}_ROOFS", r.level);
        let (lo, hi) = crate::view2d::roof_rect(r);
        poly(&mut s, &layer, &[[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]], true);
    }
    for c in &doc.columns {
        let [x, y] = c.at.f();
        let _ = write!(s, "0\nCIRCLE\n8\nS{}_COLUMNS\n10\n{}\n20\n{}\n30\n0\n40\n{}\n", c.level, mm(doc, x), mm(doc, y), mm(doc, c.diameter.to_f64() / 2.0));
    }
    s.push_str("0\nENDSEC\n0\nEOF\n");
    s
}

/// §6.3: multiply every coordinate by M — the whole subsystem becomes exact integers.
pub fn integer_grid(doc: &Doc) -> String {
    let m = doc.lcm_m();
    let iv = |d: &Dim| -> String {
        let q = d.to_q().mul(&m.to_q());
        debug_assert!(q.d == num_bigint::BigInt::from(1));
        q.to_string()
    };
    let mut s = String::new();
    let _ = writeln!(s, "{{\n  \"M\": \"{}\",\n  \"M_factors\": \"{}\",\n  \"grid_step_m\": \"{}\",", m.fmt_frac(), m.fmt_factors(), doc.unit.unit_m().div(&m.to_q()));
    let walls: Vec<String> = doc.walls.iter().map(|w| format!("    {{\"a\": [{}, {}], \"b\": [{}, {}], \"t\": {}}}", iv(&w.a.x), iv(&w.a.y), iv(&w.b.x), iv(&w.b.y), iv(&w.thick))).collect();
    let _ = writeln!(s, "  \"walls\": [\n{}\n  ],", walls.join(",\n"));
    let cols: Vec<String> = doc.columns.iter().map(|c| format!("    {{\"at\": [{}, {}], \"d\": {}}}", iv(&c.at.x), iv(&c.at.y), iv(&c.diameter))).collect();
    let _ = writeln!(s, "  \"columns\": [\n{}\n  ],", cols.join(",\n"));
    let curves: Vec<String> = doc.curves.iter().map(|c| format!("    {{\"kind\": \"{:?}\", \"c\": [{}, {}], \"rx\": {}, \"ry\": {}, \"a0_turn\": \"{}\", \"sweep_turn\": \"{}\"}}", c.kind, iv(&c.c.x), iv(&c.c.y), iv(&c.rx), iv(&c.ry), c.a0.fmt_frac(), c.sweep.fmt_frac())).collect();
    let _ = writeln!(s, "  \"curves\": [\n{}\n  ],", curves.join(",\n"));
    let levels: Vec<String> = doc.levels.iter().map(|l| format!("    {{\"name\": \"{}\", \"elevation\": {}, \"height\": {}}}", l.name, iv(&l.elevation), iv(&l.height))).collect();
    let _ = writeln!(s, "  \"storeys\": [\n{}\n  ]\n}}", levels.join(",\n"));
    let _ = Q::int(0);
    s
}

#[cfg(target_arch = "wasm32")]
pub fn download(name: &str, mime: &str, content: &str) {
    use wasm_bindgen::JsCast;
    let parts = js_sys::Array::new();
    parts.push(&wasm_bindgen::JsValue::from_str(content));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime);
    let Ok(blob) = web_sys::Blob::new_with_str_sequence_and_options(&parts, &opts) else { return };
    let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else { return };
    let doc = web_sys::window().and_then(|w| w.document());
    if let Some(a) = doc.and_then(|d| d.create_element("a").ok()).and_then(|e| e.dyn_into::<web_sys::HtmlAnchorElement>().ok()) {
        a.set_href(&url);
        a.set_download(name);
        a.click();
    }
    let _ = web_sys::Url::revoke_object_url(&url);
}

/// Let the user pick a text file; its contents arrive in `slot` (polled by the app).
#[cfg(target_arch = "wasm32")]
pub fn open_text(slot: std::rc::Rc<std::cell::RefCell<Option<String>>>) {
    use wasm_bindgen::{JsCast, closure::Closure};
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    let Some(input) = doc.create_element("input").ok().and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok()) else { return };
    input.set_type("file");
    input.set_accept(".json,application/json");
    let inp = input.clone();
    let on_change = Closure::<dyn FnMut()>::new(move || {
        let Some(file) = inp.files().and_then(|f| f.get(0)) else { return };
        let Ok(reader) = web_sys::FileReader::new() else { return };
        let r2 = reader.clone();
        let slot = slot.clone();
        let on_load = Closure::<dyn FnMut()>::new(move || {
            if let Some(s) = r2.result().ok().and_then(|v| v.as_string()) {
                *slot.borrow_mut() = Some(s);
            }
        });
        reader.set_onload(Some(on_load.as_ref().unchecked_ref()));
        on_load.forget();
        let _ = reader.read_as_text(&file);
    });
    input.set_onchange(Some(on_change.as_ref().unchecked_ref()));
    on_change.forget();
    input.click();
}

/// Native: read the file "Save project JSON" writes (smoothcad_project.json in the working directory).
#[cfg(not(target_arch = "wasm32"))]
pub fn open_text(slot: std::rc::Rc<std::cell::RefCell<Option<String>>>) {
    match std::fs::read_to_string("smoothcad_project.json") {
        Ok(s) => *slot.borrow_mut() = Some(s),
        Err(e) => log::error!("could not read smoothcad_project.json: {e}"),
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn download(name: &str, _mime: &str, content: &str) {
    match std::fs::write(name, content) {
        Ok(_) => log::info!("wrote {name}"),
        Err(e) => log::error!("could not write {name}: {e}"),
    }
}
