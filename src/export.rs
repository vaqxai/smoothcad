//! Output layer Ψ: metres / millimetres with explicit rounding error, DXF, and the ×M integer grid.

use crate::model::Doc;
use crate::smooth::{Dim, Q};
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
    for (i, w) in doc.walls.iter().enumerate() {
        let el = format!("Wall {i}");
        push(el.clone(), "a.x", &w.a.x);
        push(el.clone(), "a.y", &w.a.y);
        push(el.clone(), "length", &w.length);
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
    for wl in &doc.walls {
        let t = wl.thick.to_f64() / 2.0;
        for (a, b, op) in wall_pieces(wl) {
            let layer = if op.is_some() { "OPENINGS" } else { "WALLS" };
            let (lo, hi) = if wl.horizontal() {
                let y = wl.a.y.to_f64();
                ([a, y - t], [b, y + t])
            } else {
                let x = wl.a.x.to_f64();
                ([x - t, a], [x + t, b])
            };
            let c = [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]];
            for i in 0..4 {
                line(&mut s, layer, c[i], c[(i + 1) % 4]);
            }
        }
    }
    for c in &doc.columns {
        let [x, y] = c.at.f();
        let _ = write!(s, "0\nCIRCLE\n8\nCOLUMNS\n10\n{}\n20\n{}\n30\n0\n40\n{}\n", mm(doc, x), mm(doc, y), mm(doc, c.diameter.to_f64() / 2.0));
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
    let _ = writeln!(s, "  \"columns\": [\n{}\n  ]\n}}", cols.join(",\n"));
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

#[cfg(not(target_arch = "wasm32"))]
pub fn download(name: &str, _mime: &str, content: &str) {
    match std::fs::write(name, content) {
        Ok(_) => log::info!("wrote {name}"),
        Err(e) => log::error!("could not write {name}: {e}"),
    }
}
