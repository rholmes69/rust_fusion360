//! The AI Copilot side panel: model picker, settings, chat with a per-command log,
//! picture attachments, and the glue that applies streamed commands to the design.

use super::{App, Sel};
use crate::copilot::{self, AppAction, Batch, Level, LogLine};
use crate::llm::{self, ChatJob, ChatMsg, Event, LocalModel, Request};
use crate::openrouter::{self, ModelInfo};
use crate::settings::Settings;
use eframe::egui::{self, vec2, Color32, Id, Key, Modifiers, RichText};

pub const MAX_PICTURES: usize = 9;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    User,
    Assistant,
    Note,
    Error,
}

pub struct ChatEntry {
    pub role: Role,
    pub text: String,
    pub log: Vec<LogLine>,
    pub meta: String,
}

pub struct Picture {
    pub name: String,
    pub b64: String,
    pub tex: egui::TextureHandle,
}

pub struct CopilotState {
    pub open: bool,
    pub settings: Settings,
    client: Option<llm::Client>,
    pub local: Vec<LocalModel>,
    pub models_status: String,
    pub catalog: Vec<ModelInfo>,
    catalog_status: String,
    catalog_open: bool,
    catalog_filter: String,
    key_status: Option<Result<String, String>>,
    show_settings: bool,
    pub input: String,
    pub entries: Vec<ChatEntry>,
    history: Vec<ChatMsg>,
    pub busy: bool,
    batch: Batch,
    /// 0 = first answer, 1 = the one correction round after a failed check.
    fix_round: u32,
    pub pictures: Vec<Picture>,
    /// `--copilot "<prompt>"`: sent once a model is known.
    pub pending_auto: Option<String>,
    scroll_to_end: bool,
    /// OpenRouter dollars spent this session.
    pub session_cost: f64,
    /// Model answering the current request (the correction round reuses it).
    active_model: Option<String>,
    active_compact: bool,
}

impl CopilotState {
    pub fn new(ctx: &egui::Context) -> Self {
        let settings = Settings::load();
        openrouter::set_key(&settings.openrouter_key);
        let c = ctx.clone();
        let client = llm::Client::new(move || c.request_repaint());
        client.send(Request::ListModels(settings.ollama_host.clone()));
        Self {
            open: settings.copilot_open,
            settings,
            client: Some(client),
            local: vec![],
            models_status: "looking for Ollama models...".into(),
            catalog: vec![],
            catalog_status: String::new(),
            catalog_open: false,
            catalog_filter: String::new(),
            key_status: None,
            show_settings: false,
            input: String::new(),
            entries: vec![],
            history: vec![],
            busy: false,
            batch: Batch::default(),
            fix_round: 0,
            pictures: vec![],
            pending_auto: None,
            scroll_to_end: false,
            session_cost: 0.0,
            active_model: None,
            active_compact: false,
        }
    }

    fn send(&self, r: Request) {
        if let Some(c) = &self.client {
            c.send(r);
        }
    }

    fn save_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            self.note(Role::Error, e);
        }
    }

    pub(super) fn note(&mut self, role: Role, text: impl Into<String>) {
        self.entries.push(ChatEntry { role, text: text.into(), log: vec![], meta: String::new() });
        self.scroll_to_end = true;
    }

    /// Builder choices: local builders (best first) then the user's cloud models.
    pub fn builder_choices(&self) -> Vec<String> {
        let mut v = llm::rank_builders(&self.local);
        v.extend(self.settings.remote_models.iter().cloned());
        v
    }

    /// The model to use: the saved choice if still available, else the best local one.
    pub fn current_model(&self) -> Option<String> {
        let choices = self.builder_choices();
        if !self.settings.model.is_empty() && (choices.contains(&self.settings.model) || openrouter::is_remote(&self.settings.model)) {
            return Some(self.settings.model.clone());
        }
        llm::rank_builders(&self.local).into_iter().next()
    }

    /// Compact prompts for local models unless the user chose otherwise.
    pub fn compact_for(&self, model: &str) -> bool {
        match self.settings.prompt_mode.as_str() {
            "compact" => true,
            "full" => false,
            _ => !openrouter::is_remote(model),
        }
    }

    /// Refuses a cloud request once the session budget is used up.
    pub fn budget_ok(&self, model: &str) -> Result<(), String> {
        let b = self.settings.budget_usd;
        if openrouter::is_remote(model) && b > 0.0 && self.session_cost >= b {
            return Err(format!("This session has used ${:.4} of its ${b:.2} OpenRouter budget. Raise the budget in Copilot settings to continue.", self.session_cost));
        }
        Ok(())
    }

    pub fn vision_model(&self) -> Option<String> {
        if !self.settings.vision_model.is_empty() {
            return Some(self.settings.vision_model.clone());
        }
        llm::pick_vision(&self.local)
    }
}

fn label(m: &str, local: &[LocalModel]) -> String {
    if let Some(id) = m.strip_prefix(openrouter::PREFIX) {
        return format!("{id}  (cloud)");
    }
    match local.iter().find(|x| x.name == m) {
        Some(x) if x.size > 0 => format!("{m}  ({:.1} GB)", x.size as f64 / 1e9),
        _ => m.to_string(),
    }
}

impl App {
    /// Handles worker events (every frame, even with the panel closed).
    pub(super) fn poll_copilot(&mut self) {
        let events: Vec<Event> = match &self.copilot.client {
            Some(c) => c.rx.try_iter().collect(),
            None => return,
        };
        for ev in events {
            match ev {
                Event::Models(Ok(ms)) => {
                    let n = ms.iter().filter(|m| m.completion).count();
                    self.copilot.models_status = if n == 0 {
                        format!("Ollama has no chat models; run `ollama pull {}` or add a cloud model", llm::RECOMMENDED_MODEL)
                    } else {
                        format!("{n} local models")
                    };
                    self.copilot.local = ms;
                }
                Event::Models(Err(e)) => {
                    self.copilot.local.clear();
                    self.copilot.models_status = e;
                }
                Event::RemoteModels(r) => match r {
                    Ok(c) => {
                        self.copilot.catalog_status = format!("{} models", c.len());
                        self.copilot.catalog = c;
                    }
                    Err(e) => self.copilot.catalog_status = e,
                },
                Event::Key(r) => self.copilot.key_status = Some(r),
                Event::Note(n) => self.copilot.note(Role::Note, n),
                Event::Described { index, text } => match text {
                    Ok(t) => self.copilot.note(Role::Note, format!("Picture {}: {t}", index + 1)),
                    Err(e) => self.copilot.note(Role::Error, format!("Picture {}: {e}", index + 1)),
                },
                Event::Delta { reply, commands } => {
                    self.set_reply(reply);
                    self.apply_ai_commands(&commands);
                }
                Event::Done { reply, commands, secs, usage, model } => {
                    if !reply.is_empty() {
                        self.set_reply(reply);
                    }
                    self.apply_ai_commands(&commands);
                    let mut meta = format!("{} · {secs:.1} s", openrouter::model_id(&model));
                    if self.copilot.active_compact {
                        meta += " · compact prompt";
                    }
                    if let Some(u) = usage {
                        meta += &format!(" · {} in / {} out tokens", u.prompt_tokens, u.completion_tokens);
                        if let Some(c) = u.cost {
                            meta += &format!(" · ${c:.4}");
                            self.copilot.session_cost += c;
                        }
                    }
                    if let Some(e) = self.copilot.entries.iter_mut().rev().find(|e| e.role == Role::Assistant) {
                        e.meta = meta;
                        // remember the exchange (compactly) for follow-up requests
                        let summary = format!("{} [{} commands]", e.text, e.log.len());
                        self.copilot.history.push(ChatMsg { role: "assistant".into(), content: summary });
                    }
                    self.finish_ai_answer();
                }
                Event::Error(e) => {
                    self.copilot.note(Role::Error, e);
                    self.copilot.busy = false;
                    self.end_ai_batch();
                }
            }
        }
    }

    fn set_reply(&mut self, reply: String) {
        if let Some(e) = self.copilot.entries.last_mut().filter(|e| e.role == Role::Assistant) {
            e.text = reply;
        }
        self.copilot.scroll_to_end = true;
    }

    fn apply_ai_commands(&mut self, cmds: &[copilot::Command]) {
        for c in cmds {
            let log = copilot::apply(&mut self.doc, &mut self.copilot.batch, c);
            if let Some(e) = self.copilot.entries.iter_mut().rev().find(|e| e.role == Role::Assistant) {
                e.log.extend(log);
            }
        }
        if !cmds.is_empty() {
            // a sketch being edited may have been deleted or replaced
            if self.sketch.as_ref().is_some_and(|s| self.doc.feature(s.id).is_none()) {
                self.sketch = None;
            }
            self.rebuild();
            self.copilot.scroll_to_end = true;
        }
    }

    /// Checks the result; sends one correction round if something is broken.
    fn finish_ai_answer(&mut self) {
        self.rebuild();
        let problems = copilot::check_design(&self.doc, &self.model, &self.copilot.batch);
        if !problems.is_empty() && self.copilot.fix_round == 0 && self.copilot.current_model().is_some() {
            self.copilot.fix_round = 1;
            let text = format!(
                "The design you built has problems:\n- {}\nFix them with more commands (edit the existing features or parameters; don't rebuild everything).",
                problems.join("\n- ")
            );
            self.copilot.note(Role::Note, format!("Checking found {} problem(s); asking for a fix...", problems.len()));
            self.copilot.entries.push(ChatEntry { role: Role::Assistant, text: String::new(), log: vec![], meta: String::new() });
            let model = self.copilot.active_model.clone().or_else(|| self.copilot.current_model()).unwrap_or_default();
            if let Err(e) = self.copilot.budget_ok(&model) {
                self.copilot.note(Role::Error, e);
            } else {
                self.start_job(text, vec![], model);
                return;
            }
        }
        if !problems.is_empty() {
            self.copilot.note(Role::Error, format!("Still broken: {}", problems.join("; ")));
        }
        self.copilot.busy = false;
        self.end_ai_batch();
    }

    /// Ends an AI batch: one undo step for everything, then app-level actions.
    fn end_ai_batch(&mut self) {
        self.rebuild();
        if let Sel::Body(b) = self.sel {
            if self.model.body(b).is_none() {
                self.sel = Sel::None;
            }
        }
        if let Sel::Feature(f) = self.sel {
            if self.doc.feature(f).is_none() {
                self.sel = Sel::None;
            }
        }
        let replaced = self.copilot.batch.replaced;
        let new_bodies = self.copilot.batch.touched.len();
        let actions = std::mem::take(&mut self.copilot.batch.app);
        self.commit_now();
        for a in actions {
            match a {
                AppAction::Frame => self.frame_pending = true,
                AppAction::Undo => self.undo(),
                AppAction::Redo => self.redo(),
            }
        }
        // a freshly built design: show all of it
        if replaced || new_bodies > 2 {
            self.frame_pending = true;
        }
        if let Some(b) = self.copilot.batch.last_body.filter(|b| self.model.body(*b).is_some()) {
            self.sel = Sel::Body(b);
        }
    }

    pub(super) fn send_copilot(&mut self, prompt: String) {
        self.send_copilot_with(prompt, None);
    }

    /// Sends a request; `model` overrides the chosen builder (and skips fast-model routing).
    pub(super) fn send_copilot_with(&mut self, prompt: String, model_override: Option<String>) {
        let prompt = prompt.trim().to_string();
        if prompt.is_empty() || self.copilot.busy {
            return;
        }
        self.copilot.entries.push(ChatEntry { role: Role::User, text: prompt.clone(), log: vec![], meta: String::new() });
        self.copilot.scroll_to_end = true;
        let selected = self.selected_body();
        // questions about the printer are answered from the printer connection
        if self.copilot.pictures.is_empty() && model_override.is_none() && copilot::asks_printer_status(&prompt) {
            let text = crate::sdcp::status_report(false);
            self.copilot.entries.push(ChatEntry { role: Role::Assistant, text, log: vec![], meta: "printer connection (no model)".into() });
            return;
        }
        // instant rules for simple requests (no model, works offline)
        if self.copilot.pictures.is_empty() && model_override.is_none() {
            if let Some(cmds) = copilot::parse_simple(&prompt) {
                self.copilot.batch = Batch::new(&self.doc, &self.model, selected);
                self.copilot.entries.push(ChatEntry { role: Role::Assistant, text: "Done.".into(), log: vec![], meta: "instant (no model)".into() });
                self.apply_ai_commands(&cmds);
                self.end_ai_batch();
                return;
            }
        }
        let Some(builder) = model_override.clone().or_else(|| self.copilot.current_model()) else {
            self.copilot.note(Role::Error, format!("No model available. Start Ollama and `ollama pull {}`, or add an OpenRouter key and a cloud model in the settings.", llm::RECOMMENDED_MODEL));
            return;
        };
        // routing: small edits go to the fast model when one is set
        let fast = self.copilot.settings.fast_model.clone();
        let model = if model_override.is_none() && !fast.is_empty() && fast != builder && self.copilot.pictures.is_empty() && copilot::is_quick_edit(&prompt, self.doc.features.is_empty()) {
            self.copilot.note(Role::Note, format!("Quick edit: asking the fast model {}", openrouter::model_id(&fast)));
            fast
        } else {
            builder
        };
        if let Err(e) = self.copilot.budget_ok(&model) {
            self.copilot.note(Role::Error, e);
            return;
        }
        self.copilot.history.push(ChatMsg { role: "user".into(), content: prompt.clone() });
        self.copilot.batch = Batch::new(&self.doc, &self.model, selected);
        self.copilot.fix_round = 0;
        self.copilot.entries.push(ChatEntry { role: Role::Assistant, text: String::new(), log: vec![], meta: String::new() });
        let pictures: Vec<String> = self.copilot.pictures.drain(..).map(|p| p.b64).collect();
        self.start_job(prompt, pictures, model);
    }

    fn start_job(&mut self, prompt: String, images: Vec<String>, model: String) {
        self.rebuild();
        let scene = copilot::scene_summary(&self.doc, &self.model);
        let history: Vec<ChatMsg> = self.copilot.history.iter().rev().skip(1).take(8).rev().cloned().collect();
        let fallbacks = llm::smaller_builders(&self.copilot.local, &model);
        let compact = self.copilot.compact_for(&model);
        self.copilot.active_model = Some(model.clone());
        self.copilot.active_compact = compact;
        let job = ChatJob {
            compact,
            host: self.copilot.settings.ollama_host.clone(),
            model,
            history,
            scene,
            prompt,
            vision_model: if images.is_empty() { None } else { self.copilot.vision_model() },
            images,
            fallbacks,
        };
        self.copilot.busy = true;
        self.copilot.send(Request::Chat(Box::new(job)));
    }

    fn add_picture(&mut self, ctx: &egui::Context, name: String, bytes: &[u8]) {
        if self.copilot.pictures.len() >= MAX_PICTURES {
            self.copilot.note(Role::Error, format!("At most {MAX_PICTURES} pictures per request."));
            return;
        }
        let b64 = match llm::prepare_image(bytes) {
            Ok(b) => b,
            Err(e) => {
                self.copilot.note(Role::Error, format!("{name}: {e}"));
                return;
            }
        };
        let Ok(img) = image::load_from_memory(bytes) else { return };
        let thumb = img.thumbnail(96, 96).to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([thumb.width() as usize, thumb.height() as usize], thumb.as_raw());
        let tex = ctx.load_texture(format!("pic-{name}-{}", self.copilot.pictures.len()), ci, Default::default());
        self.copilot.pictures.push(Picture { name, b64, tex });
    }

    /// Accepts pictures dropped anywhere on the window while the Copilot is open.
    pub(super) fn copilot_drops(&mut self, ctx: &egui::Context) {
        if !self.copilot.open {
            return;
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            let is_picture = f.path.as_ref().and_then(|p| p.extension()).map(|e| e.to_string_lossy().to_ascii_lowercase()).is_none_or(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg"));
            if !is_picture {
                continue;
            }
            let bytes = match (&f.bytes, &f.path) {
                (Some(b), _) => b.to_vec(),
                (None, Some(p)) => match std::fs::read(p) {
                    Ok(b) => b,
                    Err(e) => {
                        self.copilot.note(Role::Error, format!("{}: {e}", p.display()));
                        continue;
                    }
                },
                _ => continue,
            };
            let name = f.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or(f.name.clone());
            self.add_picture(ctx, name, &bytes);
        }
    }

    pub(super) fn toggle_copilot(&mut self) {
        self.copilot.open = !self.copilot.open;
        self.copilot.settings.copilot_open = self.copilot.open;
        self.copilot.save_settings();
    }

    /// View > Theme: applies the theme at once and saves it in the settings.
    pub(super) fn set_theme(&mut self, ctx: &egui::Context, id: &str) {
        crate::theme::apply(ctx, id);
        self.copilot.settings.theme = id.to_string();
        let name = crate::theme::THEMES.iter().find(|(k, _)| *k == id).map(|(_, n)| *n).unwrap_or(id);
        self.status = match self.copilot.settings.save() {
            Ok(()) => format!("Theme: {name}"),
            Err(e) => format!("Theme: {name} (could not save settings: {e})"),
        };
    }

    pub(super) fn copilot_panel(&mut self, ctx: &egui::Context) {
        if !self.copilot.open {
            return;
        }
        egui::SidePanel::right("copilot").resizable(true).default_width(340.0).min_width(260.0).show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("AI Copilot").heading().strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("x").on_hover_text("Close the Copilot (Ctrl+K opens it)").clicked() {
                        self.toggle_copilot();
                    }
                    ui.toggle_value(&mut self.copilot.show_settings, "Settings");
                });
            });
            self.model_picker(ui);
            if self.copilot.show_settings {
                ui.separator();
                egui::ScrollArea::vertical().id_salt("copilot_settings_scroll").max_height(ui.available_height() * 0.6).show(ui, |ui| {
                    self.settings_ui(ui);
                    ui.separator();
                    self.routing_ui(ui);
                });
            }
            ui.separator();
            egui::TopBottomPanel::bottom("copilot_input").show_separator_line(false).show_inside(ui, |ui| self.input_ui(ui));
            egui::CentralPanel::default().frame(egui::Frame::NONE).show_inside(ui, |ui| self.chat_ui(ui));
        });
    }

    fn model_picker(&mut self, ui: &mut egui::Ui) {
        let choices = self.copilot.builder_choices();
        let current = self.copilot.current_model();
        let mut picked: Option<String> = None;
        ui.horizontal(|ui| {
            ui.label("Model");
            let text = current.as_deref().map(|m| label(m, &self.copilot.local)).unwrap_or_else(|| "(none available)".into());
            egui::ComboBox::from_id_salt("copilot_model").width(200.0).selected_text(text).show_ui(ui, |ui| {
                for m in &choices {
                    if ui.selectable_label(current.as_deref() == Some(m), label(m, &self.copilot.local)).clicked() {
                        picked = Some(m.clone());
                    }
                }
                if choices.is_empty() {
                    ui.label("No models yet");
                }
            });
            if ui.small_button("Refresh").on_hover_text("Ask Ollama for its models again").clicked() {
                self.copilot.send(Request::ListModels(self.copilot.settings.ollama_host.clone()));
                self.copilot.models_status = "looking for Ollama models...".into();
            }
        });
        if let Some(m) = picked {
            self.copilot.settings.model = m;
            self.copilot.save_settings();
        }
        ui.label(RichText::new(&self.copilot.models_status).small().weak());
        if self.copilot.session_cost > 0.0 {
            let b = self.copilot.settings.budget_usd;
            let text = if b > 0.0 { format!("Cloud cost this session: ${:.4} of ${b:.2}", self.copilot.session_cost) } else { format!("Cloud cost this session: ${:.4}", self.copilot.session_cost) };
            ui.label(RichText::new(text).small());
        }
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.copilot.settings;
        egui::Grid::new("copilot_settings").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Ollama host");
            ui.add(egui::TextEdit::singleline(&mut s.ollama_host).desired_width(180.0));
            ui.end_row();
            ui.label("Vision model");
            let vis_text = if s.vision_model.is_empty() { "automatic".to_string() } else { s.vision_model.clone() };
            let mut vchoices: Vec<String> = self.copilot.local.iter().filter(|m| m.vision).map(|m| m.name.clone()).collect();
            vchoices.extend(s.remote_models.iter().filter(|m| self.copilot.catalog.iter().any(|c| c.vision && format!("{}{}", openrouter::PREFIX, c.id) == **m)).cloned());
            egui::ComboBox::from_id_salt("vision_model").width(180.0).selected_text(vis_text).show_ui(ui, |ui| {
                ui.selectable_value(&mut s.vision_model, String::new(), "automatic");
                for m in vchoices {
                    ui.selectable_value(&mut s.vision_model, m.clone(), m);
                }
            });
            ui.end_row();
            ui.label("OpenRouter key");
            ui.add(egui::TextEdit::singleline(&mut s.openrouter_key).password(true).desired_width(180.0).hint_text("sk-or-..."));
            ui.end_row();
            ui.label("Cloud budget");
            ui.add(egui::DragValue::new(&mut s.budget_usd).range(0.0..=100.0).speed(0.05).prefix("$").suffix(" per session"));
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button("Save").clicked() {
                openrouter::set_key(&self.copilot.settings.openrouter_key);
                self.copilot.save_settings();
                self.copilot.send(Request::ListModels(self.copilot.settings.ollama_host.clone()));
                self.status = "Copilot settings saved".into();
            }
            if ui.button("Test key").clicked() {
                openrouter::set_key(&self.copilot.settings.openrouter_key);
                self.copilot.key_status = None;
                self.copilot.send(Request::CheckKey);
            }
            if ui.button(if self.copilot.catalog_open { "Hide cloud models" } else { "Browse cloud models" }).clicked() {
                self.copilot.catalog_open = !self.copilot.catalog_open;
                if self.copilot.catalog.is_empty() {
                    self.copilot.catalog_status = "loading...".into();
                    self.copilot.send(Request::RemoteModels);
                }
            }
        });
        match &self.copilot.key_status {
            Some(Ok(t)) => {
                ui.colored_label(crate::theme::ink(120, 200, 120), t);
            }
            Some(Err(e)) => {
                ui.colored_label(crate::theme::ink(240, 110, 100), e);
            }
            None => {}
        }
        ui.label(RichText::new(format!("Get a key at {}. It is stored only in {}.", openrouter::KEYS_URL, crate::settings::path().display())).small().weak());
        if self.copilot.catalog_open {
            ui.horizontal(|ui| {
                ui.label("Filter");
                ui.text_edit_singleline(&mut self.copilot.catalog_filter);
            });
            ui.label(RichText::new(&self.copilot.catalog_status).small().weak());
            let f = self.copilot.catalog_filter.to_ascii_lowercase();
            let mut toggle: Option<String> = None;
            egui::ScrollArea::vertical().id_salt("catalog").max_height(200.0).show(ui, |ui| {
                let mut list: Vec<&ModelInfo> = self.copilot.catalog.iter().filter(|m| f.is_empty() || m.id.to_ascii_lowercase().contains(&f) || m.name.to_ascii_lowercase().contains(&f)).collect();
                list.sort_by_key(|m| !openrouter::SUGGESTED.contains(&m.id.as_str()));
                for m in list.into_iter().take(200) {
                    let full = format!("{}{}", openrouter::PREFIX, m.id);
                    let have = self.copilot.settings.remote_models.contains(&full);
                    ui.horizontal(|ui| {
                        if ui.small_button(if have { "Remove" } else { "Add" }).clicked() {
                            toggle = Some(full.clone());
                        }
                        let price = if m.price_in == 0.0 && m.price_out == 0.0 { "free".to_string() } else { format!("${:.2}/${:.2} per M", m.price_in, m.price_out) };
                        ui.label(RichText::new(format!("{}  {price}{}", m.id, if m.vision { "  [vision]" } else { "" })).small());
                    });
                }
            });
            if let Some(t) = toggle {
                let rm = &mut self.copilot.settings.remote_models;
                if let Some(i) = rm.iter().position(|x| *x == t) {
                    rm.remove(i);
                } else {
                    rm.push(t);
                }
                self.copilot.save_settings();
            }
        }
    }

    /// Prompt size and the optional fast model for small edits.
    fn routing_ui(&mut self, ui: &mut egui::Ui) {
        let choices = self.copilot.builder_choices();
        let local = self.copilot.local.clone();
        let s = &mut self.copilot.settings;
        let mut changed = false;
        egui::Grid::new("copilot_routing").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Prompt");
            egui::ComboBox::from_id_salt("prompt_mode").width(180.0).selected_text(match s.prompt_mode.as_str() {
                "compact" => "compact",
                "full" => "full",
                _ => "automatic",
            }).show_ui(ui, |ui| {
                for (v, l) in [("auto", "automatic (compact for local models)"), ("compact", "compact"), ("full", "full")] {
                    changed |= ui.selectable_value(&mut s.prompt_mode, v.to_string(), l).changed();
                }
            });
            ui.end_row();
            ui.label("Fast model");
            let text = if s.fast_model.is_empty() { "none".to_string() } else { label(&s.fast_model, &local) };
            egui::ComboBox::from_id_salt("fast_model").width(180.0).selected_text(text).show_ui(ui, |ui| {
                changed |= ui.selectable_value(&mut s.fast_model, String::new(), "none").changed();
                for m in &choices {
                    changed |= ui.selectable_value(&mut s.fast_model, m.clone(), label(m, &local)).changed();
                }
            });
            ui.end_row();
        });
        ui.label(RichText::new("The fast model gets short edits like \"make the link longer\"; everything else goes to the main model.").small().weak());
        if changed {
            self.copilot.save_settings();
        }
    }

    fn chat_ui(&mut self, ui: &mut egui::Ui) {
        let scroll = std::mem::take(&mut self.copilot.scroll_to_end);
        egui::ScrollArea::vertical().id_salt("copilot_chat").auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            if self.copilot.entries.is_empty() {
                ui.label(RichText::new("Describe what to build or change, for example:").weak());
                for ex in [
                    "a servo bracket for an MG996R with four M3 mounting holes",
                    "a two-link robot arm on a round base with joints",
                    "make the forearm 20 mm longer",
                    "make it blue",
                ] {
                    if ui.link(ex).clicked() {
                        self.copilot.input = ex.to_string();
                    }
                }
                ui.add_space(6.0);
                ui.label(RichText::new("Drop up to 9 pictures of a robot part here to build from them.").weak().small());
            }
            for e in &self.copilot.entries {
                let (who, col) = match e.role {
                    Role::User => ("You", crate::theme::ink(150, 190, 255)),
                    Role::Assistant => ("Copilot", crate::theme::ink(140, 220, 160)),
                    Role::Note => ("", Color32::from_gray(150)),
                    Role::Error => ("Error", crate::theme::ink(240, 110, 100)),
                };
                ui.add_space(4.0);
                if !who.is_empty() {
                    ui.label(RichText::new(who).strong().color(col));
                }
                let text = if e.role == Role::Assistant && e.text.is_empty() && e.log.is_empty() { "thinking..." } else { e.text.as_str() };
                match e.role {
                    Role::Note => {
                        ui.label(RichText::new(text).italics().color(col));
                    }
                    Role::Error => {
                        ui.colored_label(col, text);
                    }
                    _ => {
                        ui.label(text);
                    }
                }
                for l in &e.log {
                    let (tag, c) = match l.level {
                        Level::Ok => ("ok", crate::theme::ink(120, 200, 120)),
                        Level::Warn => ("warning", crate::theme::ink(230, 190, 90)),
                        Level::Error => ("error", crate::theme::ink(240, 110, 100)),
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tag).small().color(c));
                        ui.label(RichText::new(&l.text).small());
                    });
                }
                if !e.meta.is_empty() {
                    ui.label(RichText::new(&e.meta).small().weak());
                }
            }
            if scroll {
                ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
            }
        });
    }

    fn input_ui(&mut self, ui: &mut egui::Ui) {
        if !self.copilot.pictures.is_empty() {
            let mut remove = None;
            ui.horizontal_wrapped(|ui| {
                for (i, p) in self.copilot.pictures.iter().enumerate() {
                    ui.vertical(|ui| {
                        ui.add(egui::Image::new(&p.tex).fit_to_exact_size(vec2(56.0, 56.0))).on_hover_text(&p.name);
                        if ui.small_button("remove").clicked() {
                            remove = Some(i);
                        }
                    });
                }
            });
            if let Some(i) = remove {
                self.copilot.pictures.remove(i);
            }
        }
        let id = Id::new("copilot_input_text");
        let focused = ui.memory(|m| m.has_focus(id));
        let enter = focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        ui.add(egui::TextEdit::multiline(&mut self.copilot.input).id(id).desired_rows(3).desired_width(f32::INFINITY).hint_text("Ask the Copilot... (Enter sends, Shift+Enter new line)"));
        ui.horizontal(|ui| {
            let busy = self.copilot.busy;
            if busy {
                ui.spinner();
                if ui.button("Stop").clicked() {
                    if let Some(c) = &self.copilot.client {
                        c.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            } else if ui.add_enabled(!self.copilot.input.trim().is_empty(), egui::Button::new("Send")).clicked() || enter {
                let p = std::mem::take(&mut self.copilot.input);
                self.send_copilot(p);
            }
            if ui.add_enabled(!busy && self.copilot.pictures.len() < MAX_PICTURES, egui::Button::new("Pictures...")).on_hover_text("Attach 1-9 pictures (or drop them on the window)").clicked() {
                if let Some(files) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg"]).pick_files() {
                    let ctx = ui.ctx().clone();
                    for f in files {
                        match std::fs::read(&f) {
                            Ok(b) => self.add_picture(&ctx, f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), &b),
                            Err(e) => self.copilot.note(Role::Error, format!("{}: {e}", f.display())),
                        }
                    }
                }
            }
            if ui.add_enabled(!busy && !self.copilot.entries.is_empty(), egui::Button::new("Clear chat")).clicked() {
                self.copilot.entries.clear();
                self.copilot.history.clear();
            }
        });
        ui.add_space(4.0);
    }

    /// `--copilot "<prompt>"`: sends the prompt once a model is known.
    pub(super) fn run_pending_copilot(&mut self) {
        if self.copilot.busy || self.copilot.pending_auto.is_none() {
            return;
        }
        let model_known = self.copilot.current_model().is_some();
        let gave_up = !self.copilot.models_status.starts_with("looking");
        if model_known || gave_up {
            let p = self.copilot.pending_auto.take().unwrap();
            self.copilot.open = true;
            self.send_copilot(p);
        }
    }
}
