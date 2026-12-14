use crate::export;
use crate::model::{CurveKind, Doc, OpeningKind, P2, RoofKind};
use crate::smooth::{self, Dim, Q, SUnitTable};
use crate::view2d::Cam2;
use crate::view3d::Cam3;
use egui::{Color32, RichText};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Wall,
    Room,
    Column,
    Opening,
    Divide,
    Guide,
    Measure,
    Arc,
    Circle,
    Oval,
    Stair,
    Roof,
}

impl Tool {
    pub const ALL: [(Tool, &'static str, &'static str); 13] = [
        (Tool::Select, "⬉ Select", "S"),
        (Tool::Wall, "╱ Wall", "W"),
        (Tool::Room, "▭ Room", "R"),
        (Tool::Column, "● Column", "C"),
        (Tool::Arc, "◠ Arc", "A"),
        (Tool::Circle, "○ Circle", "I"),
        (Tool::Oval, "◯ Oval", "V"),
        (Tool::Stair, "☰ Stair", "T"),
        (Tool::Roof, "▲ Roof", "F"),
        (Tool::Opening, "⊓ Opening", "O"),
        (Tool::Divide, "÷ Divide", "D"),
        (Tool::Guide, "┆ Guide", "G"),
        (Tool::Measure, "↔ Measure", "M"),
    ];
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Plan,
    Model,
    Split,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sel {
    Wall(usize),
    Column(usize),
    Guide(usize),
    Room(usize),
    Curve(usize),
    Stair(usize),
    Roof(usize),
}

pub struct Settings {
    pub thick: Dim,
    pub height: Dim,
    pub col_d: Dim,
    pub divide_n: u32,
    pub vertical: bool,
    pub catalog_idx: usize,
    pub allow_penalty: bool,
    pub max_den: u64,
    pub roof_kind: RoofKind,
    pub pitch: Dim,
    pub stair_w: Dim,
    pub stair_risers: u32,
    /// 3D: show storeys above the active one.
    pub show_upper: bool,
}

pub struct Calc {
    pub current: Dim,
    pub input: String,
    pub out: Vec<(bool, String)>,
}

pub struct SetupDraft {
    pub width: String,
    pub bays: u32,
    pub subdiv: u32,
    pub depth: String,
    pub open: bool,
}

pub struct App {
    pub doc: Doc,
    pub undo: Vec<Doc>,
    pub redo: Vec<Doc>,
    pub tool: Tool,
    pub view: ViewMode,
    pub cam2: Cam2,
    pub cam3: Cam3,
    pub pending: Option<P2>,
    /// Arc tool: radius and start angle after the second click.
    pub arc: Option<(Dim, Dim)>,
    pub sel: Option<Sel>,
    pub st: Settings,
    pub calc: Calc,
    pub setup: SetupDraft,
    pub status: String,
    pub show_schedule: bool,
    pub show_about: bool,
    pub fit_request: bool,
    pub gl3: Option<std::sync::Arc<std::sync::Mutex<crate::gl3d::Gl3>>>,
}

const KEY: &str = "smoothcad_doc_v2";

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        let doc: Doc = cc.storage.and_then(|s| eframe::get_value(s, KEY)).unwrap_or_else(Doc::sample);
        // warm up the S-unit table ("offline" cost, paid once)
        let _ = SUnitTable::global();
        let total = doc.total_width();
        App {
            setup: SetupDraft { width: doc.unit.plot_width_m.clone(), bays: doc.unit.bays, subdiv: doc.unit.subdivisions, depth: doc.plot_depth_m.clone(), open: false },
            doc,
            undo: vec![],
            redo: vec![],
            tool: Tool::Select,
            view: ViewMode::Split,
            cam2: Cam2::default(),
            cam3: Cam3::default(),
            pending: None,
            arc: None,
            sel: None,
            st: Settings { thick: Dim::frac(3, 2), height: Dim::int(24), col_d: Dim::int(3), divide_n: 3, vertical: true, catalog_idx: 0, allow_penalty: false, max_den: 12, roof_kind: RoofKind::Gable, pitch: Dim::frac(3, 4), stair_w: Dim::frac(15, 2), stair_risers: 0, show_upper: true },
            calc: Calc { current: total, input: String::new(), out: vec![] },
            status: "Ready".into(),
            show_schedule: false,
            show_about: false,
            fit_request: true,
            gl3: cc.gl.as_ref().and_then(|gl| crate::gl3d::Gl3::new(gl)).map(|g| std::sync::Arc::new(std::sync::Mutex::new(g))),
        }
    }

    pub fn checkpoint(&mut self) {
        self.undo.push(self.doc.clone());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    fn do_undo(&mut self) {
        if let Some(d) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.doc, d));
            self.sel = None;
        }
    }
    fn do_redo(&mut self) {
        if let Some(d) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.doc, d));
            self.sel = None;
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("top").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("SmoothCAD").strong().color(Color32::from_rgb(230, 190, 110)));
                ui.label(RichText::new("k-smooth architectural CAD").weak());
                ui.separator();
                ui.menu_button("Project", |ui| {
                    if ui.button("Project unit & plot…").clicked() {
                        self.setup.open = true;
                        ui.close();
                    }
                    if ui.button("New empty project").clicked() {
                        self.checkpoint();
                        self.doc = Doc::empty(self.doc.unit.clone(), &self.doc.plot_depth_m.clone());
                        self.sel = None;
                        ui.close();
                    }
                    if ui.button("Load sample project").clicked() {
                        self.checkpoint();
                        self.doc = Doc::sample();
                        self.sel = None;
                        self.fit_request = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Construction schedule…").clicked() {
                        self.show_schedule = true;
                        ui.close();
                    }
                    if ui.button("Export DXF (mm)").clicked() {
                        export::download("smoothcad.dxf", "application/dxf", &export::dxf(&self.doc));
                        ui.close();
                    }
                    if ui.button("Export schedule CSV").clicked() {
                        export::download("smoothcad_schedule.csv", "text/csv", &export::schedule_csv(&self.doc));
                        ui.close();
                    }
                    if ui.button("Export integer grid (×M) JSON").clicked() {
                        export::download("smoothcad_grid.json", "application/json", &export::integer_grid(&self.doc));
                        ui.close();
                    }
                    if ui.button("Export project JSON").clicked() {
                        export::download("smoothcad_project.json", "application/json", &serde_json::to_string_pretty(&self.doc).unwrap_or_default());
                        ui.close();
                    }
                });
                if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("↶ Undo")).clicked() {
                    self.do_undo();
                }
                if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("↷ Redo")).clicked() {
                    self.do_redo();
                }
                ui.separator();
                ui.selectable_value(&mut self.view, ViewMode::Plan, "Plan 2D");
                ui.selectable_value(&mut self.view, ViewMode::Model, "Model 3D");
                ui.selectable_value(&mut self.view, ViewMode::Split, "Split");
                if ui.button("⛶ Fit").clicked() {
                    self.fit_request = true;
                    self.cam3 = Cam3::default();
                }
                ui.separator();
                if ui.button("?").clicked() {
                    self.show_about = true;
                }
            });
        });
    }

    fn left_panel(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("tools").default_size(250.0).resizable(true).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading("Tools");
                egui::Grid::new("toolgrid").num_columns(2).show(ui, |ui| {
                    for (i, (t, name, key)) in Tool::ALL.iter().enumerate() {
                        if ui.selectable_label(self.tool == *t, *name).on_hover_text(format!("shortcut {key}")).clicked() {
                            self.tool = *t;
                            self.pending = None;
                        }
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
                ui.separator();
                self.levels_ui(ui);
                ui.separator();
                ui.label(RichText::new("Tool options").strong());
                let units = self.doc.secondary_units.clone();
                dim_picker(ui, "Wall thickness", &mut self.st.thick, &units, &self.doc);
                dim_picker(ui, "Wall height", &mut self.st.height, &units, &self.doc);
                dim_picker(ui, "Column Ø", &mut self.st.col_d, &units, &self.doc);
                ui.horizontal(|ui| {
                    ui.label("Divide into");
                    ui.add(egui::DragValue::new(&mut self.st.divide_n).range(2..=13));
                    ui.label("parts");
                });
                ui.horizontal(|ui| {
                    ui.label("Direction");
                    ui.selectable_value(&mut self.st.vertical, true, "│ x-span");
                    ui.selectable_value(&mut self.st.vertical, false, "─ y-span");
                });
                ui.horizontal(|ui| {
                    ui.label("Opening");
                    egui::ComboBox::from_id_salt("cat").selected_text(self.doc.catalog.get(self.st.catalog_idx).map(|c| c.name.clone()).unwrap_or_default()).show_ui(ui, |ui| {
                        for (i, c) in self.doc.catalog.iter().enumerate() {
                            ui.selectable_value(&mut self.st.catalog_idx, i, &c.name);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Roof");
                    egui::ComboBox::from_id_salt("roofkind").selected_text(self.st.roof_kind.name()).show_ui(ui, |ui| {
                        for (k, n) in RoofKind::ALL {
                            ui.selectable_value(&mut self.st.roof_kind, k, n);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Pitch rise:run");
                    let cur = self.st.pitch.clone();
                    egui::ComboBox::from_id_salt("pitch").selected_text(format!("{} ({:.1}°)", cur.fmt_frac(), cur.to_f64().atan().to_degrees())).show_ui(ui, |ui| {
                        for (q, p) in crate::view2d::wall_slopes(self.doc.space.k) {
                            let d = Dim::frac(p, q);
                            let n = p * p + q * q;
                            let r = (n as f64).sqrt().round() as u64;
                            let tag = if r * r == n { "  exact rafter" } else { "" };
                            if ui.selectable_label(cur == d, format!("{p}/{q}  {:.1}°{tag}", (p as f64).atan2(q as f64).to_degrees())).clicked() {
                                self.st.pitch = d;
                            }
                        }
                    }).response.on_hover_text("Slopes p/q whose rafter factor √(p²+q²)/q stays in the smooth world; Pythagorean ones (3/4, 7/24…) give exact rafters. A dome uses rise = pitch·radius (1 = hemisphere).");
                });
                dim_picker(ui, "Stair width", &mut self.st.stair_w, &units, &self.doc);
                ui.horizontal(|ui| {
                    ui.label("Stair risers");
                    ui.add(egui::DragValue::new(&mut self.st.stair_risers).range(0..=60).custom_formatter(|v, _| if v < 2.0 { "auto (Størmer)".into() } else { format!("{v}") }));
                });
                ui.horizontal(|ui| {
                    ui.label("Snap grid max denominator");
                    ui.add(egui::DragValue::new(&mut self.st.max_den).range(1..=60));
                });
                ui.checkbox(&mut self.st.allow_penalty, "Drawing may expand base (spend penalty)");
                ui.separator();
                self.catalog_ui(ui);
                ui.separator();
                self.calculator_ui(ui);
            });
        });
    }

    fn levels_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("≡ Storeys").strong());
        let n = self.doc.levels.len();
        for i in (0..n).rev() {
            let l = self.doc.levels[i].clone();
            ui.horizontal(|ui| {
                if ui.selectable_label(self.doc.active_level == i, format!("{i} · {}", l.name)).clicked() {
                    self.doc.active_level = i;
                    self.sel = None;
                    self.pending = None;
                }
                ui.label(RichText::new(format!("+{} U, h {} U", l.elevation.fmt_frac(), l.height.fmt_frac())).small().weak()).on_hover_text(format!("elevation {} · storey height {}", self.doc.unit.fmt_mm(&l.elevation), self.doc.unit.fmt_mm(&l.height)));
            });
        }
        ui.horizontal(|ui| {
            if ui.button("+ Storey").on_hover_text("New storey on top: elevation = top elevation + top height (engine addition); its height is the current wall height").clicked() {
                self.checkpoint();
                match self.doc.add_level(self.st.height.clone()) {
                    Ok(i) => self.doc.active_level = i,
                    Err(e) => self.status = format!("✖ {e}"),
                }
            }
            let top = n - 1;
            let empty = !self.doc.walls.iter().any(|w| w.level == top) && !self.doc.curves.iter().any(|c| c.level == top) && !self.doc.rooms.iter().any(|r| r.level == top) && !self.doc.stairs.iter().any(|s| s.level == top) && !self.doc.roofs.iter().any(|r| r.level == top) && !self.doc.columns.iter().any(|c| c.level == top);
            if ui.add_enabled(n > 1 && empty, egui::Button::new("− Remove top")).on_hover_text("Only an empty top storey can be removed").clicked() {
                self.checkpoint();
                self.doc.levels.pop();
                self.doc.active_level = self.doc.active_level.min(self.doc.levels.len() - 1);
            }
        });
        ui.checkbox(&mut self.st.show_upper, "3D: show storeys above the active one");
    }

    fn catalog_ui(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(RichText::new("Catalogue → Proportional Snap").strong()).default_open(false).show(ui, |ui| {
            ui.label(RichText::new("External catalogue sizes (mm) are projected onto D_k by continued fractions.").weak().small());
            egui::Grid::new("catgrid").striped(true).show(ui, |ui| {
                ui.label("item");
                ui.label("width → U");
                ui.label("ε mm");
                ui.end_row();
                for c in &self.doc.catalog {
                    if let Some((d, e)) = self.doc.snap_mm(&c.width_mm) {
                        ui.label(&c.name);
                        ui.label(format!("{} U", d.fmt_frac())).on_hover_text(d.fmt_factors());
                        ui.label(format!("{e:.2}"));
                        ui.end_row();
                    }
                }
            });
        });
    }

    fn calculator_ui(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(RichText::new("Dimension calculator").strong()).default_open(true).show(ui, |ui| {
            let c = &self.calc.current;
            ui.label(RichText::new(format!("{} U", c.fmt_frac())).monospace().strong().size(16.0));
            ui.label(RichText::new(c.fmt_vec(self.doc.space.n())).monospace().small());
            ui.label(RichText::new(c.fmt_factors()).monospace().small());
            ui.label(RichText::new(format!("= {} m exactly", self.doc.unit.to_m(c))).monospace().small());
            ui.label(RichText::new(format!("build: {} ±5", self.doc.unit.fmt_mm(c))).monospace().small());
            let resp = ui.add(egui::TextEdit::singleline(&mut self.calc.input).hint_text("/ 3   * 22/7   + 5   u trakt 2").desired_width(f32::INFINITY));
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let cmd = std::mem::take(&mut self.calc.input);
                self.run_calc(&cmd);
                resp.request_focus();
            }
            ui.horizontal_wrapped(|ui| {
                for q in ["/ 3", "/ 5", "/ 7", "* 2", "+ 1", "- 1", "* 22/7", "reset"] {
                    if ui.small_button(q).clicked() {
                        self.run_calc(q);
                    }
                }
            });
            for (ok, l) in self.calc.out.iter().rev().take(6) {
                ui.label(RichText::new(l).small().color(if *ok { Color32::LIGHT_GREEN } else { Color32::LIGHT_RED }));
            }
            ui.label(RichText::new("cmds: / n · * n · + n · - n · u <unit> [n] · nowa <name> <U> · set <U> · reset").weak().small());
        });
    }

    /// Port of the interactive session loop from project_unit_space_interactive.py.
    fn run_calc(&mut self, cmd: &str) {
        let parts: Vec<&str> = cmd.split_whitespace().collect();
        let Some(&a) = parts.first() else { return };
        let arg = |i: usize| parts.get(i).and_then(|s| Q::parse(s));
        let res: Result<String, String> = (|| {
            let admit = |doc: &mut Doc, q: &Q| -> Result<Dim, String> {
                let (d, k) = doc.space.admit_q(q)?;
                if d.is_zero() {
                    return Err("zero is not invertible".into());
                }
                let pen = doc.space.upgrade(k)?;
                if pen > 0 {
                    doc.embed_all();
                    doc.push_log(true, format!("Base expanded to k={k}"), vec![format!("penalty {pen}; ι pads every vector with {pen} zero(s)")]);
                }
                Ok(d)
            };
            match a.to_lowercase().as_str() {
                "reset" => {
                    self.calc.current = self.doc.total_width();
                    Ok("reset to plot width".into())
                }
                "/" | "*" => {
                    let q = arg(1).ok_or("number expected")?;
                    let d = admit(&mut self.doc, &q)?;
                    self.calc.current = if a == "/" { self.calc.current.div(&d) } else { self.calc.current.mul(&d) };
                    Ok(format!("{a} {q}: group op on vectors"))
                }
                "+" | "-" => {
                    let q = arg(1).ok_or("number expected")?;
                    let d = admit(&mut self.doc, &q)?;
                    let cur = self.calc.current.clone();
                    let (r, y) = self.doc.combine_snap(&format!("calc {} {a} {}", cur.fmt_frac(), d.fmt_frac()), &cur, &d, a == "-").ok_or("rejected, no snap candidate")?;
                    self.calc.current = r;
                    Ok(if y != d { format!("{a} {q} → snapped operand to {}", y.fmt_frac()) } else { format!("{a} {q}: exact") })
                }
                "pi" => {
                    let d = admit(&mut self.doc, &Q::new(22, 7))?;
                    self.calc.current = self.calc.current.mul(&d);
                    Ok("× 22/7".into())
                }
                "set" => {
                    let q = arg(1).ok_or("number expected")?;
                    self.calc.current = admit(&mut self.doc, &q)?;
                    Ok(format!("set {q}"))
                }
                "u" => {
                    let name = parts.get(1).ok_or("unit name expected")?.to_lowercase();
                    let n = arg(2).unwrap_or(Q::int(1));
                    let u = self.doc.secondary_units.iter().find(|(k, _)| *k == name).map(|(_, d)| d.clone()).ok_or(format!("unknown unit '{name}'"))?;
                    let nd = admit(&mut self.doc, &n)?;
                    self.calc.current = u.mul(&nd);
                    Ok(format!("{n} × {name}"))
                }
                "nowa" | "new" => {
                    let name = parts.get(1).ok_or("name expected")?.to_lowercase();
                    let q = arg(2).ok_or("value expected")?;
                    let d = admit(&mut self.doc, &q)?;
                    self.doc.secondary_units.retain(|(k, _)| *k != name);
                    self.doc.secondary_units.push((name.clone(), d));
                    Ok(format!("new unit '{name}' = {q} U"))
                }
                _ => Err("unknown command".into()),
            }
        })();
        match res {
            Ok(s) => self.calc.out.push((true, s)),
            Err(e) => self.calc.out.push((false, e)),
        }
    }

    fn right_panel(&mut self, ui: &mut egui::Ui) {
        egui::Panel::right("inspector").default_size(320.0).resizable(true).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                self.space_ui(ui);
                ui.separator();
                self.inspector_ui(ui);
            });
        });
    }

    fn space_ui(&mut self, ui: &mut egui::Ui) {
        let sp = self.doc.space.clone();
        ui.heading(format!("Space D_{}", sp.k));
        ui.label(RichText::new(format!("base B_k = {:?}", sp.base())).monospace());
        ui.label(format!("1 U = {} m ≈ {:.2} cm", self.doc.unit.unit_m(), self.doc.unit.unit_m_f64() * 100.0));
        ui.label(format!("plot {} × {} U", self.doc.total_width().fmt_frac(), self.doc.plot_depth.fmt_frac()));
        let frac = if sp.penalty_budget == 0 { 1.0 } else { sp.total_penalty as f32 / sp.penalty_budget as f32 };
        ui.add(egui::ProgressBar::new(frac).text(format!("penalty {}/{}  ·  k_cap = {}", sp.total_penalty, sp.penalty_budget, sp.k_cap())));
        ui.horizontal(|ui| {
            ui.label("budget");
            let mut b = sp.penalty_budget;
            if ui.add(egui::DragValue::new(&mut b).range(sp.total_penalty..=24)).changed() {
                self.doc.space.penalty_budget = b;
            }
            ui.label(format!("S-unit core table: {} entries (k≤7)", SUnitTable::global().map.len()));
        });
        let m = self.doc.lcm_m();
        ui.label(format!("LCM projection M = {} = {}", m.fmt_frac(), m.fmt_factors())).on_hover_text("§6.3: multiplying every dimension by M maps the design onto an integer grid (Z).");
    }

    fn inspector_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Inspector");
        let Some(sel) = self.sel else {
            ui.label(RichText::new("Nothing selected. Use ⬉ Select and click an element.").weak());
            return;
        };
        let n = self.doc.space.n();
        let row = |ui: &mut egui::Ui, name: &str, d: &Dim, doc: &Doc| {
            ui.label(name);
            ui.vertical(|ui| {
                ui.label(RichText::new(format!("{} U", d.fmt_frac())).monospace().strong());
                ui.label(RichText::new(format!("{}  {}", d.fmt_vec(n), d.fmt_factors())).monospace().small().weak());
                ui.label(RichText::new(doc.unit.fmt_mm(d)).monospace().small());
            });
            ui.end_row();
        };
        let mut delete = false;
        match sel {
            Sel::Wall(i) => {
                let Some(w) = self.doc.walls.get(i).cloned() else { return };
                let kind = match &w.diag {
                    Some(d) => format!("diagonal {}:{}, {:.2}°", d.q, d.p, (d.p as f64).atan2(d.q as f64).to_degrees()),
                    None if w.horizontal() => "horizontal".into(),
                    None => "vertical".into(),
                };
                ui.label(RichText::new(format!("Wall #{i} ({kind}) · storey {}", w.level)).strong());
                egui::Grid::new("insp").striped(true).show(ui, |ui| {
                    row(ui, "a.x", &w.a.x, &self.doc);
                    row(ui, "a.y", &w.a.y, &self.doc);
                    if let Some(d) = &w.diag {
                        row(ui, "b.x", &w.b.x, &self.doc);
                        row(ui, "b.y", &w.b.y, &self.doc);
                        row(ui, "leg unit d", &d.d, &self.doc);
                        ui.label("length²");
                        ui.label(RichText::new(format!("{} U² = d²·({}²+{}²) = {}", d.len.sq.fmt_frac(), d.p, d.q, d.len.sq.fmt_factors())).monospace());
                        ui.end_row();
                        ui.label("length");
                        ui.label(RichText::new(match d.len.exact() {
                            Some(e) => format!("{} U ∈ D_k (Pythagorean)", e.fmt_frac()),
                            None => format!("{} U ≈ {:.0} mm (surd, ½·Zⁿ)", d.len.fmt(), d.len.to_f64() * self.doc.unit.unit_m_f64() * 1000.0),
                        }).monospace());
                        ui.end_row();
                    } else {
                        row(ui, "length", &w.length, &self.doc);
                    }
                    row(ui, "thickness", &w.thick, &self.doc);
                    row(ui, "height", &w.height, &self.doc);
                    ui.label("face area");
                    match &w.diag {
                        Some(d) => ui.label(RichText::new(format!("{} U²", d.len.mul(&w.height).fmt())).monospace()),
                        None => {
                            let area = w.length.mul(&w.height);
                            ui.label(RichText::new(format!("{} U² = {:.3} m²", area.fmt_frac(), area.to_f64() * self.doc.unit.unit_m_f64().powi(2))).monospace())
                        }
                    };
                    ui.end_row();
                });
                for (oi, o) in w.openings.iter().enumerate() {
                    ui.collapsing(format!("{} {} #{oi}", if o.kind == OpeningKind::Door { "🚪" } else { "⊞" }, o.name), |ui| {
                        egui::Grid::new(("op", oi)).show(ui, |ui| {
                            row(ui, "offset", &o.offset, &self.doc);
                            row(ui, "width", &o.width, &self.doc);
                            row(ui, "sill", &o.sill, &self.doc);
                            row(ui, "head", &o.head, &self.doc);
                        });
                    });
                }
                if !w.is_diag() { ui.horizontal(|ui| {
                    if ui.button("÷ Divide wall").on_hover_text("Guides at length/n (multiplicative, exact)").clicked() {
                        self.checkpoint();
                        let (s0, s1) = if w.horizontal() { (w.a.x.clone(), w.b.x.clone()) } else { (w.a.y.clone(), w.b.y.clone()) };
                        self.doc.divide_span(&s0, &s1, self.st.divide_n, w.horizontal());
                    }
                    if ui.button("→ calculator").clicked() {
                        self.calc.current = w.length.clone();
                    }
                }); }
            }
            Sel::Curve(i) => {
                let Some(c) = self.doc.curves.get(i).cloned() else { return };
                ui.label(RichText::new(format!("{} #{i} · storey {}", match c.kind { CurveKind::Circle => "Circular wall", CurveKind::Arc => "Arc wall", CurveKind::Oval => "Oval wall" }, c.level)).strong());
                egui::Grid::new("insp").striped(true).show(ui, |ui| {
                    row(ui, "centre x", &c.c.x, &self.doc);
                    row(ui, "centre y", &c.c.y, &self.doc);
                    if c.kind == CurveKind::Oval {
                        row(ui, "rx", &c.rx, &self.doc);
                        row(ui, "ry", &c.ry, &self.doc);
                        let r = c.rx.div(&c.ry);
                        ui.label("proportion rx:ry");
                        ui.label(RichText::new(format!("{} ({})", r.fmt_frac(), r.fmt_factors())).monospace());
                        ui.end_row();
                    } else {
                        row(ui, "radius", &c.rx, &self.doc);
                    }
                    if c.kind == CurveKind::Arc {
                        ui.label("start · sweep");
                        ui.label(RichText::new(format!("{} turn ({:.2}°) · {} turn ({:.2}°)", c.a0.fmt_frac(), c.a0.to_f64() * 360.0, c.sweep.fmt_frac(), c.sweep.to_f64() * 360.0)).monospace());
                        ui.end_row();
                    }
                    if c.kind != CurveKind::Oval {
                        let l = Dim::int(2).mul(&c.rx).mul(&c.sweep);
                        ui.label("centre-line length");
                        ui.label(RichText::new(format!("π·{} U ≈ {:.0} mm", l.fmt_frac(), l.to_f64() * std::f64::consts::PI * self.doc.unit.unit_m_f64() * 1000.0)).monospace());
                        ui.end_row();
                    }
                    let a = c.rx.mul(&c.ry).mul(&c.sweep);
                    ui.label(if c.kind == CurveKind::Arc { "sector area" } else { "enclosed area" });
                    ui.label(RichText::new(format!("π·{} U² ≈ {:.2} m²", a.fmt_frac(), a.to_f64() * std::f64::consts::PI * self.doc.unit.unit_m_f64().powi(2))).monospace());
                    ui.end_row();
                    row(ui, "thickness", &c.thick, &self.doc);
                    row(ui, "height", &c.height, &self.doc);
                });
                ui.label(RichText::new("π never enters the space: lengths and areas are exact multiples of π (group ops); only Ψ multiplies by π at output.").small().weak());
                if c.kind != CurveKind::Arc && ui.button("◓ Dome over this").on_hover_text("Dome roof on top of this wall's storey (rise = pitch·radius)").clicked() {
                    self.checkpoint();
                    if let Err(e) = self.doc.add_roof(RoofKind::Dome, c.c.clone(), c.rx.clone(), c.ry.clone(), self.st.pitch.clone(), c.level) {
                        self.status = format!("✖ {e}");
                    }
                }
            }
            Sel::Stair(i) => {
                let Some(st) = self.doc.stairs.get(i).cloned() else { return };
                ui.label(RichText::new(format!("Stair #{i}: {} risers · storey {} → {}", st.risers, st.level, st.level + 1)).strong());
                egui::Grid::new("insp").striped(true).show(ui, |ui| {
                    row(ui, "start x", &st.at.x, &self.doc);
                    row(ui, "start y", &st.at.y, &self.doc);
                    row(ui, "riser = H·n⁻¹", &st.riser, &self.doc);
                    row(ui, "going", &st.going, &self.doc);
                    row(ui, "run = g·(n−1)", &st.run, &self.doc);
                    row(ui, "width", &st.width, &self.doc);
                    let um = self.doc.unit.unit_m_f64() * 1000.0;
                    ui.label("Blondel 2r + g");
                    ui.label(RichText::new(format!("{:.1} mm (target 600–650)", (2.0 * st.riser.to_f64() + st.going.to_f64()) * um)).monospace());
                    ui.end_row();
                    let slope = st.riser.div(&st.going);
                    ui.label("pitch r/g");
                    ui.label(RichText::new(format!("{} ({:.1}°)", slope.fmt_frac(), slope.to_f64().atan().to_degrees())).monospace());
                    ui.end_row();
                });
                ui.label(RichText::new(format!("n = {} and n−1 = {} are both smooth (a Størmer pair), so riser and run are pure group operations.", st.risers, st.risers - 1)).small().weak());
            }
            Sel::Roof(i) => {
                let Some(r) = self.doc.roofs.get(i).cloned() else { return };
                ui.label(RichText::new(format!("{} roof #{i} · on storey {}", r.kind.name(), r.level)).strong());
                egui::Grid::new("insp").striped(true).show(ui, |ui| {
                    row(ui, "centre x", &r.c.x, &self.doc);
                    row(ui, "centre y", &r.c.y, &self.doc);
                    row(ui, "half-width", &r.hx, &self.doc);
                    row(ui, "half-depth", &r.hy, &self.doc);
                    if r.kind != RoofKind::Flat {
                        ui.label("pitch");
                        ui.label(RichText::new(format!("{} ({:.2}°)", r.pitch.fmt_frac(), r.pitch.to_f64().atan().to_degrees())).monospace());
                        ui.end_row();
                        row(ui, "rise", &r.rise, &self.doc);
                    }
                    if let Some(rf) = &r.rafter {
                        ui.label("rafter");
                        ui.label(RichText::new(match rf.exact() {
                            Some(e) => format!("{} U ∈ D_k (Pythagorean pitch)", e.fmt_frac()),
                            None => format!("{} U ≈ {:.0} mm (surd)", rf.fmt(), rf.to_f64() * self.doc.unit.unit_m_f64() * 1000.0),
                        }).monospace());
                        ui.end_row();
                    }
                    let plan = r.hx.mul(&r.hy).mul(&Dim::int(4));
                    ui.label("plan area");
                    ui.label(RichText::new(format!("{} U²", plan.fmt_frac())).monospace());
                    ui.end_row();
                });
            }
            Sel::Column(i) => {
                let Some(c) = self.doc.columns.get(i).cloned() else { return };
                ui.label(RichText::new(format!("Round column #{i}")).strong());
                egui::Grid::new("insp").striped(true).show(ui, |ui| {
                    row(ui, "x", &c.at.x, &self.doc);
                    row(ui, "y", &c.at.y, &self.doc);
                    row(ui, "diameter", &c.diameter, &self.doc);
                    row(ui, "height", &c.height, &self.doc);
                    // π ≈ 22/7 ∈ D_11 — shown as a pure group op (display-only, no base change committed)
                    let circ = c.diameter.mul(&Dim::frac(22, 7));
                    row(ui, "circumference π≈22/7", &circ, &self.doc);
                });
                ui.label(RichText::new(format!("22/7 = 2¹·7⁻¹·11¹ lives in D_11 (order {}).", Dim::frac(22, 7).order())).small().weak());
            }
            Sel::Guide(i) => {
                let Some(g) = self.doc.guides.get(i).cloned() else { return };
                ui.label(RichText::new(format!("Guide #{i}: {} = …", if g.vertical { "x" } else { "y" })).strong());
                egui::Grid::new("insp").show(ui, |ui| row(ui, "pos", &g.pos, &self.doc));
            }
            Sel::Room(i) => {
                let Some(r) = self.doc.rooms.get(i).cloned() else { return };
                if ui.button("▲ Roof over room").on_hover_text("Uses the roof kind and pitch from the tool options").clicked() {
                    self.checkpoint();
                    let q = P2::new(r.min.x.clone(), r.min.y.clone());
                    let res = self.doc.combine_commit("Room max x", &r.min.x, &r.w, false).and_then(|x| self.doc.combine_commit("Room max y", &r.min.y, &r.h, false).map(|y| (x.result, y.result)));
                    match res {
                        Ok((x1, y1)) => {
                            if let Err(e) = self.doc.add_roof_rect(self.st.roof_kind, &q, &P2::new(x1, y1), self.st.pitch.clone(), r.level) {
                                self.status = format!("✖ {e}");
                            }
                        }
                        Err(e) => self.status = format!("✖ {}", e.reason),
                    }
                }
                ui.horizontal(|ui| {
                    ui.label("Room");
                    let mut name = r.name.clone();
                    if ui.text_edit_singleline(&mut name).changed() {
                        self.doc.rooms[i].name = name;
                    }
                });
                let area = r.w.mul(&r.h);
                egui::Grid::new("insp").striped(true).show(ui, |ui| {
                    row(ui, "width", &r.w, &self.doc);
                    row(ui, "depth", &r.h, &self.doc);
                    ui.label("area (w·h)");
                    let m2 = area.to_q().mul(&self.doc.unit.unit_m()).mul(&self.doc.unit.unit_m());
                    ui.label(RichText::new(format!("{} U² = {} = {:.4} m²", area.fmt_frac(), area.fmt_factors(), m2.to_f64())).monospace());
                    ui.end_row();
                    let ratio = r.w.div(&r.h);
                    ui.label("proportion w:h");
                    ui.label(RichText::new(format!("{} ({})", ratio.fmt_frac(), ratio.fmt_factors())).monospace());
                    ui.end_row();
                });
            }
        }
        if ui.button("🗑 Delete (Del)").clicked() {
            delete = true;
        }
        if delete {
            self.delete_selected();
        }
    }

    pub fn delete_selected(&mut self) {
        let Some(sel) = self.sel.take() else { return };
        self.checkpoint();
        match sel {
            Sel::Wall(i) if i < self.doc.walls.len() => drop(self.doc.walls.remove(i)),
            Sel::Column(i) if i < self.doc.columns.len() => drop(self.doc.columns.remove(i)),
            Sel::Guide(i) if i < self.doc.guides.len() => drop(self.doc.guides.remove(i)),
            Sel::Room(i) if i < self.doc.rooms.len() => drop(self.doc.rooms.remove(i)),
            Sel::Curve(i) if i < self.doc.curves.len() => drop(self.doc.curves.remove(i)),
            Sel::Stair(i) if i < self.doc.stairs.len() => drop(self.doc.stairs.remove(i)),
            Sel::Roof(i) if i < self.doc.roofs.len() => drop(self.doc.roofs.remove(i)),
            _ => {}
        }
    }

    fn bottom_panel(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("log").default_size(170.0).resizable(true).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Engine trace").strong());
                ui.label(RichText::new("GCD reduction → S-unit table → congruence sieve → early exit / Proportional Snap").weak().small());
                if ui.small_button("clear").clicked() {
                    self.doc.log.clear();
                }
            });
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (i, e) in self.doc.log.iter().enumerate().rev().take(80) {
                    let col = if e.ok { Color32::from_rgb(140, 210, 140) } else { Color32::from_rgb(235, 120, 110) };
                    egui::CollapsingHeader::new(RichText::new(format!("{} {}", if e.ok { "✔" } else { "✖" }, e.title)).color(col)).id_salt(("log", i)).default_open(i + 1 == self.doc.log.len()).show(ui, |ui| {
                        for l in &e.trace {
                            ui.label(RichText::new(l).monospace().small());
                        }
                    });
                }
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{:?}", self.tool)).strong());
                ui.separator();
                ui.label(&self.status);
            });
        });
    }

    fn setup_window(&mut self, ctx: &egui::Context) {
        let mut open = self.setup.open;
        let mut apply = false;
        egui::Window::new("Project unit (§8)").open(&mut open).resizable(false).show(ctx, |ui| {
            ui.label("Metres exist only at the boundary: 1 U = L / (T·P).");
            egui::Grid::new("setup").show(ui, |ui| {
                ui.label("Plot width L [m]");
                ui.text_edit_singleline(&mut self.setup.width);
                ui.end_row();
                ui.label("Bays T (trakty)");
                ui.add(egui::DragValue::new(&mut self.setup.bays).range(1..=200));
                ui.end_row();
                ui.label("Subdivisions P (U per bay)");
                ui.add(egui::DragValue::new(&mut self.setup.subdiv).range(1..=420));
                ui.end_row();
                ui.label("Plot depth [m] (external, snapped)");
                ui.text_edit_singleline(&mut self.setup.depth);
                ui.end_row();
            });
            if let Some(w) = Q::parse(&self.setup.width) {
                let total = self.setup.bays as i64 * self.setup.subdiv as i64;
                let u = w.div(&Q::int(total.max(1)));
                ui.label(RichText::new(format!("1 U = {u} m ≈ {:.3} cm;  T·P = {total} = {}", u.to_f64() * 100.0, smooth::factor_small(total as u128, 97).map(|d| d.fmt_factors()).unwrap_or("not 97-smooth!".into()))).monospace());
                if let Some(dn) = w.n.magnitude().to_u64_digits().first() {
                    let big = smooth::factor_small(*dn as u128, 97).is_none();
                    if big {
                        ui.label(RichText::new(format!("numerator {} has a large prime factor — it stays sealed inside the 1 U constant", w.n)).small().weak());
                    }
                }
            }
            ui.label(RichText::new("Applying starts a new, empty project in the new unit.").small().color(Color32::YELLOW));
            if ui.button("Apply").clicked() {
                apply = true;
            }
        });
        self.setup.open = open && !apply;
        if apply && Q::parse(&self.setup.width).is_some() {
            self.checkpoint();
            let unit = smooth::ProjectUnit { plot_width_m: self.setup.width.clone(), bays: self.setup.bays, subdivisions: self.setup.subdiv };
            self.doc = Doc::empty(unit, &self.setup.depth);
            self.calc.current = self.doc.total_width();
            self.sel = None;
            self.fit_request = true;
        }
    }

    fn schedule_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_schedule;
        egui::Window::new("Construction schedule (Ψ output layer)").open(&mut open).default_width(720.0).default_height(420.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("⬇ CSV").clicked() {
                    export::download("smoothcad_schedule.csv", "text/csv", &export::schedule_csv(&self.doc));
                }
                if ui.button("⬇ DXF").clicked() {
                    export::download("smoothcad.dxf", "application/dxf", &export::dxf(&self.doc));
                }
                if ui.button("⬇ Integer grid ×M").clicked() {
                    export::download("smoothcad_grid.json", "application/json", &export::integer_grid(&self.doc));
                }
            });
            egui::ScrollArea::both().show(ui, |ui| {
                egui::Grid::new("sched").striped(true).show(ui, |ui| {
                    for h in ["element", "dimension", "U (exact)", "vector", "metres (exact)", "mm", "ε mm"] {
                        ui.label(RichText::new(h).strong());
                    }
                    ui.end_row();
                    for r in export::schedule_rows(&self.doc) {
                        for c in r {
                            ui.label(RichText::new(c).monospace().small());
                        }
                        ui.end_row();
                    }
                });
            });
        });
        self.show_schedule = open;
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_about;
        egui::Window::new("About SmoothCAD").open(&mut open).default_width(520.0).show(ctx, |ui| {
            ui.label("Every coordinate, length, area and proportion is an exponent vector over the prime base B_k (a k-smooth rational in project units U). Multiplication/division are vector additions and are always exact. Additions go through the engine: generalised GCD → S-unit table (O(1)) → Fermat/Euler congruence sieve with a structural penalty budget and early exit. Rejected additions are projected by Proportional Snap. Floats are used only to paint pixels; metres/mm appear only at the output layer with an explicit rounding error.");
            ui.separator();
            ui.label(RichText::new("Plan: wheel = zoom · middle/right drag = pan · Esc = cancel · Del = delete · Ctrl+Z / Ctrl+Y").small());
            ui.label(RichText::new("3D: left drag = orbit · right/middle drag = pan · wheel = zoom").small());
            ui.label(RichText::new("Keys: S W R C O D G M A I V T F switch tools").small());
            ui.separator();
            ui.label(RichText::new("Walls snap to the axes or to smooth slopes q:p with p²+q² smooth: L = d·√(p²+q²) is a group op (exact in D_k for Pythagorean slopes 4:3, 24:7). Circles, ovals and arcs keep radii on the multiplicative grid and angles on the angular grid (n/d turns); π stays symbolic. Stairs pick n risers from Størmer pairs (n, n−1 both smooth). Roof rise = pitch·run; rafters are surds."));
        });
        self.show_about = open;
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (undo, redo, del, esc, keys) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            let mut k = None;
            for (t, _, key) in Tool::ALL {
                let kk = egui::Key::from_name(key).unwrap();
                if !cmd && i.key_pressed(kk) {
                    k = Some(t);
                }
            }
            (
                cmd && i.key_pressed(egui::Key::Z) && !i.modifiers.shift,
                cmd && (i.key_pressed(egui::Key::Y) || (i.key_pressed(egui::Key::Z) && i.modifiers.shift)),
                i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
                i.key_pressed(egui::Key::Escape),
                k,
            )
        });
        if undo {
            self.do_undo();
        }
        if redo {
            self.do_redo();
        }
        if del {
            self.delete_selected();
        }
        if esc {
            self.pending = None;
            self.arc = None;
            self.sel = None;
        }
        if let Some(t) = keys {
            self.tool = t;
            self.pending = None;
        }
    }
}

/// Text field + secondary-unit buttons that only accepts values inside D_k (no penalty).
fn dim_picker(ui: &mut egui::Ui, label: &str, d: &mut Dim, units: &[(String, Dim)], doc: &Doc) {
    ui.horizontal(|ui| {
        ui.label(label);
        let id = ui.scope_id().with(label);
        let mut txt: String = ui.data_mut(|m| m.get_temp(id)).unwrap_or_else(|| d.fmt_frac());
        let r = ui.add(egui::TextEdit::singleline(&mut txt).desired_width(54.0));
        if r.changed() {
            if let Some(q) = Q::parse(&txt) {
                if let Ok((nd, k)) = doc.space.admit_q(&q) {
                    if k <= doc.space.k && !nd.is_zero() {
                        *d = nd;
                    }
                }
            }
        }
        if !r.has_focus() {
            txt = d.fmt_frac();
        }
        ui.data_mut(|m| m.insert_temp(id, txt));
        ui.label(RichText::new(format!("U = {}", doc.unit.fmt_mm(d))).small().weak());
        ui.menu_button("…", |ui| {
            for (name, v) in units {
                if ui.button(format!("{name} = {} U", v.fmt_frac())).clicked() {
                    *d = v.clone();
                    ui.close();
                }
            }
        });
    });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        self.top_bar(ui);
        self.status_bar(ui);
        self.left_panel(ui);
        self.right_panel(ui);
        self.bottom_panel(ui);
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            match self.view {
                ViewMode::Plan => crate::view2d::show(self, ui, rect),
                ViewMode::Model => crate::view3d::show(self, ui, rect),
                ViewMode::Split => {
                    let (l, r) = rect.split_left_right_at_fraction(0.55);
                    crate::view2d::show(self, ui, l.shrink2(egui::vec2(1.0, 0.0)));
                    crate::view3d::show(self, ui, r.shrink2(egui::vec2(1.0, 0.0)));
                }
            }
        });
        self.setup_window(&ctx);
        self.schedule_window(&ctx);
        self.about_window(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, KEY, &self.doc);
    }
}
