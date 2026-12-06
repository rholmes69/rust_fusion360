//! The hardware catalogue window and the screw-hole button.

use super::App;
use crate::hardware::{self, HoleFit};
use crate::model::{self, BodyId, BodyOp, FeatureKind};
use crate::sketch::PlaneKind;
use eframe::egui::{self, RichText};

pub struct HardwareState {
    pub open: bool,
    part: &'static str,
    size: String,
    length: f64,
    filter: String,
}

impl Default for HardwareState {
    fn default() -> Self {
        HardwareState { open: false, part: "Screw", size: "M3".into(), length: 12.0, filter: String::new() }
    }
}

impl App {
    /// The top centre of a body (where new hardware and holes go), as posed.
    fn top_of(&self, b: BodyId) -> Option<[f64; 3]> {
        let body = self.model.body(b)?;
        let (lo, hi) = body.geo.bounds()?;
        Some([((lo.x + hi.x) / 2.0) as f64, hi.y as f64, ((lo.z + hi.z) / 2.0) as f64])
    }

    /// Adds a screw hole on top of the selected body (cutting through its height).
    pub(super) fn add_screw_hole(&mut self) {
        let Some(b) = self.body_or_last() else {
            self.status = "Select the body to drill, then click Screw Hole.".into();
            return;
        };
        let top = self.top_of(b).unwrap_or([0.0; 3]);
        let depth = self.model.body(b).and_then(|x| x.geo.bounds()).map(|(lo, hi)| (hi.y - lo.y) as f64).unwrap_or(10.0);
        let kind = FeatureKind::ScrewHole { size: "M3".into(), fit: HoleFit::Clearance, depth: model::s((depth * 100.0).round() / 100.0), plane: PlaneKind::XZ, position: model::s3(top), target: Some(b) };
        self.add_feature(kind, "Screw hole added on top of the body. Pick the size and fit on the right, and move it with Position.");
    }

    fn insert_hardware(&mut self) {
        let (part, size) = (self.hw.part, self.hw.size.clone());
        let at = self.selected_body().and_then(|b| self.top_of(b)).unwrap_or([0.0; 3]);
        let length = if hardware::has_length(part) { model::s(self.hw.length) } else { "0".into() };
        let kind = FeatureKind::Hardware { part: part.into(), size: size.clone(), length, plane: PlaneKind::XZ, position: model::s3(at), op: BodyOp::NewBody, target: None };
        let id = self.doc.add(kind);
        let name = hardware::describe(part, &size, self.hw.length);
        if let Some(f) = self.doc.feature_mut(id) {
            f.name = name.clone();
        }
        self.sel = super::Sel::Feature(id);
        self.frame_pending = self.model.bodies.is_empty();
        self.status = format!("Added {name}{}.", if at == [0.0; 3] { "" } else { " on top of the selected body" });
    }

    pub(super) fn hardware_window(&mut self, ctx: &egui::Context) {
        if !self.hw.open {
            return;
        }
        let mut open = true;
        let mut insert = false;
        egui::Window::new("Hardware").open(&mut open).default_width(360.0).show(ctx, |ui| {
            ui.label(RichText::new("Standard parts. Select a body first to place the part on top of it.").weak());
            ui.horizontal(|ui| {
                ui.label("Search");
                ui.text_edit_singleline(&mut self.hw.filter);
            });
            let f = self.hw.filter.to_lowercase();
            ui.horizontal_wrapped(|ui| {
                for part in hardware::PARTS {
                    let hit = f.is_empty() || part.to_lowercase().contains(&f) || hardware::sizes(part).iter().any(|s| s.to_lowercase().contains(&f));
                    if hit && ui.selectable_label(self.hw.part == part, part).clicked() && self.hw.part != part {
                        self.hw.part = part;
                        self.hw.size = hardware::sizes(part).first().map(|s| s.to_string()).unwrap_or_default();
                        if part == "Screw" || part == "Nut" || part == "Washer" || part == "Standoff" {
                            self.hw.size = "M3".into();
                        }
                        self.hw.length = hardware::default_length(part, &self.hw.size);
                    }
                }
            });
            ui.separator();
            let part = self.hw.part;
            egui::Grid::new("hwgrid").num_columns(2).show(ui, |ui| {
                ui.label("Size");
                egui::ComboBox::from_id_salt("hwsize").selected_text(self.hw.size.clone()).show_ui(ui, |ui| {
                    for s in hardware::sizes(part) {
                        ui.selectable_value(&mut self.hw.size, s.to_string(), s);
                    }
                });
                ui.end_row();
                if hardware::has_length(part) {
                    ui.label("Length");
                    ui.add(egui::DragValue::new(&mut self.hw.length).range(1.0..=500.0).speed(0.5).suffix(" mm"));
                    ui.end_row();
                }
            });
            // what the part is, in numbers
            let info = match part {
                "Bearing" => hardware::bearing(&self.hw.size).map(|(d, dd, b)| format!("Bore {d}, outside {dd}, width {b} mm")),
                "Shaft" | "Servo" | "Horn" => None,
                _ => hardware::metric(&self.hw.size).map(|m| format!("Clearance hole {} mm, tap drill {} mm, heat-set insert hole {} mm", m.clearance, m.tap, m.insert_d)),
            };
            if let Some(t) = info {
                ui.label(RichText::new(t).weak());
            }
            ui.label(RichText::new(hardware::describe(part, &self.hw.size, self.hw.length)).strong());
            if ui.button(RichText::new("Insert").strong()).clicked() {
                insert = true;
            }
        });
        if insert {
            self.insert_hardware();
        }
        self.hw.open = open;
    }
}
