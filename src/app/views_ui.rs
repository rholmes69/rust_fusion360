//! The "Pictures to parts" window: tagged views, model per step, an editable parts
//! table, then the Copilot builds it.

use super::copilot_ui::Role;
use super::App;
use crate::llm;
use crate::multiview::{self, PartRow, MAX_VIEWS, VIEW_TAGS};
use crate::openrouter::{self, Usage};
use eframe::egui::{self, Color32, RichText};
use std::sync::mpsc::{channel, Receiver};

pub struct View {
    pub name: String,
    pub b64: String,
    pub tex: egui::TextureHandle,
    pub tag: &'static str,
    /// What the vision model read (editable).
    pub text: String,
    pub error: String,
}

enum Msg {
    Described { index: usize, result: Result<(String, Option<Usage>), String> },
    Planned(Result<(Vec<PartRow>, Option<Usage>), String>),
    Finished,
}

#[derive(Default)]
pub struct ViewsState {
    pub open: bool,
    pub views: Vec<View>,
    scale: String,
    note: String,
    vision: String,
    planner: String,
    builder: String,
    pub rows: Vec<PartRow>,
    busy: Option<&'static str>,
    rx: Option<Receiver<Msg>>,
    /// OpenRouter dollars these steps cost.
    cost: f64,
    status: String,
}

fn short(m: &str) -> String {
    match m.strip_prefix(openrouter::PREFIX) {
        Some(id) => format!("{id} (cloud)"),
        None => m.to_string(),
    }
}

fn model_combo(ui: &mut egui::Ui, id: &str, v: &mut String, choices: &[String], default: &Option<String>) {
    let shown = if v.is_empty() { default.as_ref().map(|d| format!("{} (default)", short(d))).unwrap_or_else(|| "none available".into()) } else { short(v) };
    egui::ComboBox::from_id_salt(id).width(230.0).selected_text(shown).show_ui(ui, |ui| {
        ui.selectable_value(v, String::new(), "Default");
        for c in choices {
            ui.selectable_value(v, c.clone(), short(c));
        }
    });
}

impl App {
    fn add_view(&mut self, ctx: &egui::Context, name: String, bytes: &[u8]) {
        if self.views.views.len() >= MAX_VIEWS {
            self.views.status = format!("At most {MAX_VIEWS} views.");
            return;
        }
        let b64 = match llm::prepare_image(bytes) {
            Ok(b) => b,
            Err(e) => {
                self.views.status = format!("{name}: {e}");
                return;
            }
        };
        let Ok(img) = image::load_from_memory(bytes) else { return };
        let thumb = img.thumbnail(120, 120).to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([thumb.width() as usize, thumb.height() as usize], thumb.as_raw());
        let n = self.views.views.len();
        let tex = ctx.load_texture(format!("view-{name}-{n}"), ci, Default::default());
        // guess the view from the file name ("arm_front.png"), else the next unused tag
        let lname = name.to_lowercase();
        let tag = VIEW_TAGS.iter().copied().find(|t| lname.contains(&t.to_lowercase())).or_else(|| VIEW_TAGS.iter().copied().find(|t| !self.views.views.iter().any(|v| v.tag == *t))).unwrap_or("Detail");
        self.views.views.push(View { name, b64, tex, tag, text: String::new(), error: String::new() });
    }

    /// Opens the window with pictures from files (the `--pictures` flag).
    pub fn open_pictures(&mut self, ctx: &egui::Context, paths: &[std::path::PathBuf]) {
        self.views.open = true;
        for p in paths.iter().take(MAX_VIEWS) {
            match std::fs::read(p) {
                Ok(b) => self.add_view(ctx, p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), &b),
                Err(e) => self.views.status = format!("{}: {e}", p.display()),
            }
        }
    }

    /// Pictures dropped while the window is open go to it (not to the Copilot).
    pub(super) fn views_drops(&mut self, ctx: &egui::Context) -> bool {
        if !self.views.open {
            return false;
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            let bytes = match (&f.bytes, &f.path) {
                (Some(b), _) => b.to_vec(),
                (None, Some(p)) => match std::fs::read(p) {
                    Ok(b) => b,
                    Err(e) => {
                        self.views.status = format!("{}: {e}", p.display());
                        continue;
                    }
                },
                _ => continue,
            };
            let name = f.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or(f.name.clone());
            self.add_view(ctx, name, &bytes);
        }
        true
    }

    fn vision_default(&self) -> Option<String> {
        self.copilot.vision_model()
    }

    fn spend(&mut self, u: &Option<Usage>) {
        if let Some(c) = u.as_ref().and_then(|u| u.cost) {
            self.views.cost += c;
            self.copilot.session_cost += c;
        }
    }

    fn read_views(&mut self, ctx: &egui::Context) {
        let model = if self.views.vision.is_empty() { self.vision_default() } else { Some(self.views.vision.clone()) };
        let Some(model) = model else {
            self.views.status = "No vision model: install one in Ollama (e.g. `ollama pull qwen2.5vl:3b`) or pick a cloud model that reads pictures.".into();
            return;
        };
        if let Err(e) = self.copilot.budget_ok(&model) {
            self.views.status = e;
            return;
        }
        let jobs: Vec<(usize, String, String)> = self.views.views.iter().enumerate().map(|(i, v)| (i, v.b64.clone(), multiview::view_prompt(v.tag, &self.views.scale, &self.views.note))).collect();
        let host = self.copilot.settings.ollama_host.clone();
        let (tx, rx) = channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let agent = llm::make_agent();
            for (index, b64, prompt) in jobs {
                let result = multiview::describe(&agent, &host, &model, &b64, &prompt);
                let stop = result.is_err();
                let _ = tx.send(Msg::Described { index, result });
                c.request_repaint();
                if stop {
                    break;
                }
            }
            let _ = tx.send(Msg::Finished);
            c.request_repaint();
        });
        self.views.rx = Some(rx);
        self.views.busy = Some("Reading the views");
        self.views.status.clear();
    }

    fn plan_parts(&mut self, ctx: &egui::Context) {
        let model = if self.views.planner.is_empty() { self.copilot.current_model() } else { Some(self.views.planner.clone()) };
        let Some(model) = model else {
            self.views.status = "No planner model: start Ollama with a chat model or add a cloud model in the Copilot settings.".into();
            return;
        };
        if let Err(e) = self.copilot.budget_ok(&model) {
            self.views.status = e;
            return;
        }
        let described: Vec<(String, String)> = self.views.views.iter().filter(|v| !v.text.trim().is_empty()).map(|v| (v.tag.to_string(), v.text.clone())).collect();
        if described.is_empty() && self.views.note.trim().is_empty() {
            self.views.status = "Read the views first (or describe the robot in the note).".into();
            return;
        }
        let user = multiview::plan_request(&described, &self.views.scale, &self.views.note);
        let host = self.copilot.settings.ollama_host.clone();
        let (tx, rx) = channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let agent = llm::make_agent();
            let r = multiview::ask(&agent, &host, &model, multiview::PLAN_SYSTEM, &user, true).and_then(|(text, u)| multiview::parse_plan(&text).map(|rows| (rows, u)));
            let _ = tx.send(Msg::Planned(r));
            let _ = tx.send(Msg::Finished);
            c.request_repaint();
        });
        self.views.rx = Some(rx);
        self.views.busy = Some("Planning the parts");
        self.views.status.clear();
    }

    fn build_parts(&mut self) {
        let rows: Vec<PartRow> = self.views.rows.iter().filter(|r| !r.name.trim().is_empty()).cloned().collect();
        if rows.is_empty() {
            self.views.status = "The parts table is empty.".into();
            return;
        }
        if self.copilot.busy {
            self.views.status = "The Copilot is busy; wait for it to finish.".into();
            return;
        }
        let model = if self.views.builder.is_empty() { None } else { Some(self.views.builder.clone()) };
        let prompt = multiview::build_request(&rows, &self.views.scale);
        if !self.copilot.open {
            self.toggle_copilot();
        }
        self.copilot.note(Role::Note, format!("Building {} parts from the pictures...", rows.len()));
        self.send_copilot_with(prompt, model);
        self.views.status = "Sent to the Copilot: watch its panel. The whole build is one undo step.".into();
    }

    pub(super) fn poll_views(&mut self) {
        let msgs: Vec<Msg> = match &self.views.rx {
            Some(rx) => rx.try_iter().collect(),
            None => return,
        };
        for m in msgs {
            match m {
                Msg::Described { index, result } => match result {
                    Ok((text, u)) => {
                        self.spend(&u);
                        if let Some(v) = self.views.views.get_mut(index) {
                            v.text = text;
                            v.error.clear();
                        }
                    }
                    Err(e) => {
                        if let Some(v) = self.views.views.get_mut(index) {
                            v.error = e.clone();
                        }
                        self.views.status = e;
                    }
                },
                Msg::Planned(r) => match r {
                    Ok((rows, u)) => {
                        self.spend(&u);
                        self.views.status = format!("{} parts planned. Check and edit the table, then Build.", rows.len());
                        self.views.rows = rows;
                    }
                    Err(e) => self.views.status = e,
                },
                Msg::Finished => {
                    self.views.busy = None;
                    self.views.rx = None;
                    return;
                }
            }
        }
    }

    pub(super) fn views_window(&mut self, ctx: &egui::Context) {
        if !self.views.open {
            return;
        }
        let mut open = true;
        let mut act: Option<&str> = None;
        let builders = self.copilot.builder_choices();
        let mut vision_choices: Vec<String> = self.copilot.local.iter().filter(|m| m.vision).map(|m| m.name.clone()).collect();
        vision_choices.extend(self.copilot.settings.remote_models.iter().cloned());
        let (vdef, bdef) = (self.vision_default(), self.copilot.current_model());
        let busy = self.views.busy.is_some();
        egui::Window::new("Pictures to parts").open(&mut open).default_width(760.0).default_height(620.0).show(ctx, |ui| {
            ui.label(RichText::new("1-9 views of a robot or robot part. A vision model reads each view, a planner lists the parts, and the Copilot builds them.").weak());
            // ---- views
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy && self.views.views.len() < MAX_VIEWS, egui::Button::new("Add pictures...")).clicked() {
                    act = Some("add");
                }
                ui.label(RichText::new(format!("{} of {MAX_VIEWS} (or drop them here)", self.views.views.len())).weak());
                if !self.views.views.is_empty() && ui.add_enabled(!busy, egui::Button::new("Remove all")).clicked() {
                    act = Some("clear");
                }
            });
            let mut remove = None;
            egui::ScrollArea::horizontal().id_salt("viewstrip").show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, v) in self.views.views.iter_mut().enumerate() {
                        ui.vertical(|ui| {
                            ui.set_width(130.0);
                            ui.image((v.tex.id(), v.tex.size_vec2()));
                            ui.horizontal(|ui| {
                                egui::ComboBox::from_id_salt(format!("vtag{i}")).width(80.0).selected_text(v.tag).show_ui(ui, |ui| {
                                    for t in VIEW_TAGS {
                                        ui.selectable_value(&mut v.tag, t, t);
                                    }
                                });
                                if ui.small_button("x").on_hover_text("Remove this view").clicked() {
                                    remove = Some(i);
                                }
                            });
                            let state = if !v.error.is_empty() { RichText::new("error").color(Color32::from_rgb(240, 120, 110)) } else if v.text.is_empty() { RichText::new("not read yet").weak() } else { RichText::new("read").color(Color32::from_rgb(120, 210, 140)) };
                            ui.label(state).on_hover_text(if v.error.is_empty() { v.name.clone() } else { v.error.clone() });
                        });
                    }
                });
            });
            if let Some(i) = remove {
                self.views.views.remove(i);
            }
            egui::Grid::new("viewsetup").num_columns(2).show(ui, |ui| {
                ui.label("Scale");
                ui.add(egui::TextEdit::singleline(&mut self.views.scale).hint_text("a known size, e.g. \"the base is 120 mm wide\" or \"servo = MG996R\"").desired_width(460.0));
                ui.end_row();
                ui.label("Note");
                ui.add(egui::TextEdit::singleline(&mut self.views.note).hint_text("optional: what it is or what to focus on").desired_width(460.0));
                ui.end_row();
                ui.label("Vision model");
                model_combo(ui, "mv_vision", &mut self.views.vision, &vision_choices, &vdef);
                ui.end_row();
                ui.label("Planner model");
                model_combo(ui, "mv_planner", &mut self.views.planner, &builders, &bdef);
                ui.end_row();
                ui.label("Builder model");
                model_combo(ui, "mv_builder", &mut self.views.builder, &builders, &bdef);
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy && !self.views.views.is_empty(), egui::Button::new(RichText::new("1. Read views").strong())).clicked() {
                    act = Some("read");
                }
                if ui.add_enabled(!busy, egui::Button::new(RichText::new("2. Plan parts").strong())).clicked() {
                    act = Some("plan");
                }
                if ui.add_enabled(!busy && !self.views.rows.is_empty() && !self.copilot.busy, egui::Button::new(RichText::new("3. Build").strong())).clicked() {
                    act = Some("build");
                }
                if let Some(b) = self.views.busy {
                    ui.spinner();
                    ui.label(b);
                }
                if self.views.cost > 0.0 {
                    ui.label(RichText::new(format!("cloud cost ${:.4}", self.views.cost)).weak());
                }
            });
            if !self.views.status.is_empty() {
                ui.label(&self.views.status);
            }
            ui.separator();
            // ---- what each view says (editable)
            if self.views.views.iter().any(|v| !v.text.is_empty()) {
                egui::CollapsingHeader::new("What the vision model read (edit to correct)").default_open(false).show(ui, |ui| {
                    for v in self.views.views.iter_mut().filter(|v| !v.text.is_empty()) {
                        ui.label(RichText::new(v.tag).strong());
                        ui.add(egui::TextEdit::multiline(&mut v.text).desired_rows(3).desired_width(f32::INFINITY));
                    }
                });
            }
            // ---- the parts table
            ui.label(RichText::new("Parts").strong());
            let mut del = None;
            egui::ScrollArea::both().id_salt("partsgrid").max_height(260.0).show(ui, |ui| {
                egui::Grid::new("parts").num_columns(10).striped(true).show(ui, |ui| {
                    for h in ["Name", "Type", "Size x*y*z", "Position", "Material", "Count", "Parent", "Joint", "Notes", ""] {
                        ui.label(RichText::new(h).weak());
                    }
                    ui.end_row();
                    let names: Vec<String> = self.views.rows.iter().map(|r| r.name.clone()).collect();
                    for (i, r) in self.views.rows.iter_mut().enumerate() {
                        ui.add(egui::TextEdit::singleline(&mut r.name).desired_width(110.0));
                        egui::ComboBox::from_id_salt(format!("pt{i}")).width(90.0).selected_text(r.kind.clone()).show_ui(ui, |ui| {
                            for t in multiview::PART_TYPES {
                                ui.selectable_value(&mut r.kind, t.to_string(), t);
                            }
                        });
                        ui.add(egui::TextEdit::singleline(&mut r.size).desired_width(90.0));
                        ui.add(egui::TextEdit::singleline(&mut r.position).desired_width(90.0));
                        ui.add(egui::TextEdit::singleline(&mut r.material).desired_width(60.0));
                        ui.add(egui::TextEdit::singleline(&mut r.count).desired_width(28.0));
                        egui::ComboBox::from_id_salt(format!("pp{i}")).width(90.0).selected_text(if r.parent.is_empty() { "(base)".to_string() } else { r.parent.clone() }).show_ui(ui, |ui| {
                            ui.selectable_value(&mut r.parent, String::new(), "(base)");
                            for n in names.iter().filter(|n| **n != r.name) {
                                ui.selectable_value(&mut r.parent, n.clone(), n);
                            }
                        });
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt(format!("pj{i}")).width(70.0).selected_text(if r.joint.is_empty() { "fixed".to_string() } else { r.joint.clone() }).show_ui(ui, |ui| {
                                for j in multiview::JOINTS {
                                    ui.selectable_value(&mut r.joint, j.to_string(), j);
                                }
                            });
                            if matches!(r.joint.as_str(), "revolute" | "slider") {
                                ui.add(egui::TextEdit::singleline(&mut r.axis).hint_text("Y").desired_width(18.0));
                            }
                        });
                        ui.add(egui::TextEdit::singleline(&mut r.notes).desired_width(180.0));
                        if ui.small_button("x").clicked() {
                            del = Some(i);
                        }
                        ui.end_row();
                    }
                });
            });
            if let Some(i) = del {
                self.views.rows.remove(i);
            }
            if ui.small_button("Add row").clicked() {
                self.views.rows.push(PartRow { name: format!("Part {}", self.views.rows.len() + 1), kind: "box".into(), count: "1".into(), joint: "fixed".into(), ..Default::default() });
            }
        });
        match act {
            Some("add") => {
                if let Some(files) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg"]).pick_files() {
                    for p in files.into_iter().take(MAX_VIEWS) {
                        match std::fs::read(&p) {
                            Ok(b) => self.add_view(ctx, p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), &b),
                            Err(e) => self.views.status = format!("{}: {e}", p.display()),
                        }
                    }
                }
            }
            Some("clear") => self.views.views.clear(),
            Some("read") => self.read_views(ctx),
            Some("plan") => self.plan_parts(ctx),
            Some("build") => self.build_parts(),
            _ => {}
        }
        self.views.open = open;
    }
}
