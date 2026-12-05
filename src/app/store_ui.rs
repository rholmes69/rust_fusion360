//! Autosave and crash recovery, named versions, and the part library windows.

use super::{App, Sel};
use crate::model::{self, BodyId, Document, FeatureKind};
use crate::store::{self, LibPart, Recovery, Store};
use eframe::egui::{self, RichText};

pub struct StoreState {
    pub store: Store,
    /// The document as last autosaved (nothing is written when it hasn't changed).
    autosaved: Option<Document>,
    last_autosave: f64,
    /// Found at startup: offered to the user before anything else is autosaved.
    pub recovery: Option<Recovery>,
    pub show_versions: bool,
    version_name: String,
    compare: Option<(usize, Vec<String>)>,
    pub show_library: bool,
    parts: Vec<LibPart>,
    filter: String,
    save_name: String,
    /// Library part waiting for a second click to delete.
    confirm_delete: Option<String>,
}

impl StoreState {
    pub fn new(store: Store) -> Self {
        let recovery = store.read_autosave();
        StoreState {
            store,
            autosaved: None,
            last_autosave: 0.0,
            recovery,
            show_versions: false,
            version_name: String::new(),
            compare: None,
            show_library: false,
            parts: vec![],
            filter: String::new(),
            save_name: String::new(),
            confirm_delete: None,
        }
    }
}

impl App {
    /// Writes the autosave every `AUTOSAVE_SECS` while there are unsaved changes, and
    /// removes it once the work is saved (or discarded).
    pub(super) fn tick_autosave(&mut self, ctx: &egui::Context) {
        if self.files.recovery.is_some() {
            return; // never overwrite the work we are offering to recover
        }
        let now = ctx.input(|i| i.time);
        if !self.dirty() {
            if self.files.autosaved.is_some() || self.files.store.has_autosave() {
                self.files.store.clear_autosave();
                self.files.autosaved = None;
            }
            self.files.last_autosave = now;
            return;
        }
        let wait = store::AUTOSAVE_SECS - (now - self.files.last_autosave);
        if wait > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
            return;
        }
        self.files.last_autosave = now;
        if self.files.autosaved.as_ref() == Some(&self.doc) {
            return;
        }
        match self.files.store.write_autosave(&self.doc, self.path.as_deref()) {
            Ok(()) => self.files.autosaved = Some(self.doc.clone()),
            Err(e) => self.status = e,
        }
    }

    /// Called when the app closes normally: there is nothing left to recover.
    pub(super) fn end_autosave(&mut self) {
        if self.files.recovery.is_none() {
            self.files.store.clear_autosave();
        }
    }

    pub(super) fn recovery_window(&mut self, ctx: &egui::Context) {
        let Some(r) = self.files.recovery.clone() else { return };
        let mut done = None;
        egui::Window::new("Recover unsaved work?").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
            let name = r.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "an untitled design".into());
            ui.label(format!("FormForge closed without saving {name}."));
            ui.label(format!("An autosave from {} ({}) has {} features and {} joints.", store::format_time(r.time), store::ago(r.time), r.design.features.len(), r.design.joints.len()));
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Recover").strong()).clicked() {
                    done = Some(true);
                }
                if ui.button("Discard").clicked() {
                    done = Some(false);
                }
            });
        });
        if let Some(keep) = done {
            self.files.recovery = None;
            if keep {
                // reopen as unsaved changes on top of the file it came from
                let on_disk = r.path.as_ref().and_then(|p| Document::load(p).ok());
                self.set_doc(r.design, r.path.clone());
                self.saved = on_disk.unwrap_or_default();
                self.status = "Recovered the autosaved design. Save it to keep it.".into();
            } else {
                self.files.store.clear_autosave();
                self.status = "Discarded the autosave.".into();
            }
        }
    }

    // ------------------------------------------------------------ versions

    pub(super) fn versions_window(&mut self, ctx: &egui::Context) {
        if !self.files.show_versions {
            return;
        }
        let mut open = true;
        let mut restore = None;
        let mut delete = None;
        egui::Window::new("Versions").open(&mut open).default_width(420.0).show(ctx, |ui| {
            ui.label(RichText::new("Snapshots are saved inside the design file.").weak());
            ui.horizontal(|ui| {
                let hint = format!("Version {}", self.doc.versions.len() + 1);
                ui.add(egui::TextEdit::singleline(&mut self.files.version_name).hint_text(hint.clone()).desired_width(220.0));
                if ui.button(RichText::new("Save version").strong()).clicked() {
                    let name = if self.files.version_name.trim().is_empty() { hint } else { self.files.version_name.trim().to_string() };
                    self.doc.add_version(&name, store::now());
                    self.files.version_name.clear();
                    self.status = format!("Saved version '{name}'.");
                }
            });
            ui.separator();
            if self.doc.versions.is_empty() {
                ui.label("No versions yet.");
            }
            egui::Grid::new("versions").num_columns(3).striped(true).show(ui, |ui| {
                for (i, v) in self.doc.versions.iter().enumerate().rev() {
                    ui.label(RichText::new(&v.name).strong());
                    ui.label(store::format_time(v.time)).on_hover_text(store::ago(v.time));
                    ui.horizontal(|ui| {
                        if ui.small_button("Compare").on_hover_text("What changed since this version").clicked() {
                            let mut cur = self.doc.clone();
                            cur.versions.clear();
                            self.files.compare = Some((i, model::compare(&v.snapshot, &cur)));
                        }
                        if ui.small_button("Restore").on_hover_text("Go back to this version (Undo brings your work back)").clicked() {
                            restore = Some(i);
                        }
                        if ui.small_button("Delete").clicked() {
                            delete = Some(i);
                        }
                    });
                    ui.end_row();
                }
            });
            if let Some((i, lines)) = &self.files.compare {
                if let Some(v) = self.doc.versions.get(*i) {
                    ui.separator();
                    ui.label(RichText::new(format!("Changes since '{}'", v.name)).strong());
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        for l in lines {
                            ui.label(l);
                        }
                    });
                }
            }
        });
        if let Some(i) = restore {
            let name = self.doc.versions[i].name.clone();
            self.doc.restore_version(i);
            self.sel = Sel::None;
            self.sketch = None;
            self.files.compare = None;
            self.frame_pending = true;
            self.status = format!("Restored version '{name}'. Ctrl+Z brings back what you had.");
        }
        if let Some(i) = delete {
            self.doc.versions.remove(i);
            self.files.compare = None;
        }
        self.files.show_versions = open;
    }

    // ------------------------------------------------------------ part library

    pub(super) fn open_library(&mut self) {
        self.files.parts = self.files.store.list_parts();
        self.files.show_library = true;
    }

    fn save_part(&mut self, name: &str, only: Option<BodyId>) {
        let mut d = self.doc.clone();
        // one body: the whole timeline is kept (so its parameters still drive it) and the
        // other bodies are hidden, which a component leaves out
        let label = match only {
            Some(b) => {
                for other in self.model.bodies.iter().map(|x| x.id).filter(|x| *x != b) {
                    d.appearance.entry(other).or_default().visible = false;
                }
                d.appearance.entry(b).or_default().visible = true;
                format!("body as '{name}'")
            }
            None => format!("design as '{name}'"),
        };
        match self.files.store.save_part(name, &d) {
            Ok(p) => {
                self.status = format!("Saved the {label} to the library ({}).", p.display());
                self.files.parts = self.files.store.list_parts();
                self.files.save_name.clear();
            }
            Err(e) => self.status = e,
        }
    }

    fn insert_part(&mut self, p: &LibPart) {
        match Document::load(&p.path) {
            Ok(d) => {
                let values = d.params.iter().map(|q| (q.name.clone(), q.expr.clone())).collect();
                let id = self.doc.add(FeatureKind::Component { part: p.name.clone(), design: Box::new(d), values, only: vec![], position: model::s3([0.0; 3]) });
                self.sel = Sel::Feature(id);
                self.frame_pending = true;
                self.status = format!("Inserted {} from the library. Its parameters are in the properties panel.", p.name);
            }
            Err(e) => self.status = e,
        }
    }

    pub(super) fn library_window(&mut self, ctx: &egui::Context) {
        if !self.files.show_library {
            return;
        }
        let mut open = true;
        let mut insert = None;
        let mut save: Option<(String, Option<BodyId>)> = None;
        let mut delete = None;
        let sel_body = match self.sel {
            Sel::Body(b) => self.model.body(b).map(|x| (b, x.name.clone())),
            _ => None,
        };
        egui::Window::new("Part library").open(&mut open).default_width(420.0).show(ctx, |ui| {
            ui.label(RichText::new(format!("Reusable parts in {}", self.files.store.library_dir().display())).weak());
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.files.save_name).hint_text("Part name").desired_width(160.0));
                let ok = !store::clean_name(&self.files.save_name).is_empty();
                if ui.add_enabled(ok && !self.doc.features.is_empty(), egui::Button::new("Save design")).on_hover_text("Save this whole design as a library part").clicked() {
                    save = Some((self.files.save_name.clone(), None));
                }
                if let Some((b, bn)) = &sel_body {
                    if ui.add_enabled(ok, egui::Button::new("Save selected body")).on_hover_text(format!("Save only {bn}, with the parameters that drive it")).clicked() {
                        save = Some((self.files.save_name.clone(), Some(*b)));
                    }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Search");
                ui.text_edit_singleline(&mut self.files.filter);
                if ui.small_button("Refresh").clicked() {
                    self.files.parts = self.files.store.list_parts();
                }
            });
            let f = self.files.filter.to_lowercase();
            let shown: Vec<&LibPart> = self.files.parts.iter().filter(|p| f.is_empty() || p.name.to_lowercase().contains(&f) || p.params.iter().any(|q| q.name.to_lowercase().contains(&f))).collect();
            if shown.is_empty() {
                ui.label(if self.files.parts.is_empty() { "The library is empty. Save a design or a body to start it." } else { "No part matches." });
            }
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                egui::Grid::new("lib").num_columns(3).striped(true).show(ui, |ui| {
                    for p in shown {
                        ui.label(RichText::new(&p.name).strong());
                        let params: Vec<String> = p.params.iter().map(|q| format!("{} = {}", q.name, q.expr)).collect();
                        ui.label(format!("{} features, {} parameters", p.features, p.params.len())).on_hover_text(if params.is_empty() { "No parameters".to_string() } else { params.join("\n") });
                        ui.horizontal(|ui| {
                            if ui.small_button("Insert").clicked() {
                                insert = Some(p.clone());
                            }
                            let confirming = self.files.confirm_delete.as_deref() == Some(p.name.as_str());
                            if ui.small_button(if confirming { "Really delete?" } else { "Delete" }).clicked() {
                                if confirming {
                                    delete = Some(p.name.clone());
                                } else {
                                    self.files.confirm_delete = Some(p.name.clone());
                                }
                            }
                        });
                        ui.end_row();
                    }
                });
            });
        });
        if let Some((name, only)) = save {
            self.save_part(&name, only);
        }
        if let Some(p) = insert {
            self.insert_part(&p);
        }
        if let Some(n) = delete {
            self.files.confirm_delete = None;
            match self.files.store.delete_part(&n) {
                Ok(()) => self.status = format!("Deleted {n} from the library."),
                Err(e) => self.status = e,
            }
            self.files.parts = self.files.store.list_parts();
        }
        self.files.show_library = open;
    }
}
