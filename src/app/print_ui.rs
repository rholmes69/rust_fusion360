//! The Print Check window: printability findings per body, highlights in the viewport,
//! and print-ready export (3MF with one object per body, or one STL per body).

use super::App;
use crate::model::BodyId;
use crate::print::{self, BodyCheck, Level, PrintSettings};
use eframe::egui::{self, Color32, RichText};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

pub const THIN: [f32; 3] = [0.95, 0.15, 0.15];
pub const UNSUPPORTED: [f32; 3] = [0.85, 0.2, 0.9];
pub const OVERHANG: [f32; 3] = [1.0, 0.55, 0.1];
pub const BRIDGE: [f32; 3] = [0.3, 0.65, 1.0];

#[derive(Default)]
pub struct PrintState {
    pub open: bool,
    /// Colour problem faces in the viewport while the window is open.
    pub highlight: bool,
    /// Turn and set out bodies on the bed when exporting.
    pub lay_out: bool,
    reports: Option<(u64, Vec<(BodyId, String, BodyCheck)>)>,
}

impl App {
    fn print_settings(&self) -> PrintSettings {
        self.copilot.settings.print.clone()
    }

    fn print_key(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (std::sync::Arc::as_ptr(&self.model) as usize).hash(&mut h);
        serde_json::to_string(&self.copilot.settings.print).unwrap_or_default().hash(&mut h);
        serde_json::to_string(&self.doc.appearance).unwrap_or_default().hash(&mut h);
        serde_json::to_string(&self.doc.joints).unwrap_or_default().hash(&mut h);
        h.finish()
    }

    /// Re-checks the visible bodies when the design or the settings changed.
    fn refresh_print(&mut self) {
        let key = self.print_key();
        if self.print.reports.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let s = self.print_settings();
        let list = print::bodies(&self.doc, &self.model, None).into_iter().map(|b| (b.id, b.name, print::check(&b.geo, &s))).collect();
        self.print.reports = Some((key, list));
    }

    /// Face colours for the viewport: body -> (primitive, colour), when highlighting is on.
    pub(super) fn print_marks(&self) -> Option<HashMap<BodyId, Vec<(usize, [f32; 3])>>> {
        if !(self.print.open && self.print.highlight) {
            return None;
        }
        let (_, list) = self.print.reports.as_ref()?;
        let mut out = HashMap::new();
        for (id, _, c) in list {
            let mut v = vec![];
            v.extend(c.bridge.iter().map(|&i| (i, BRIDGE)));
            v.extend(c.overhang.iter().map(|&i| (i, OVERHANG)));
            v.extend(c.unsupported.iter().map(|&i| (i, UNSUPPORTED)));
            v.extend(c.thin.iter().map(|&i| (i, THIN)));
            out.insert(*id, v);
        }
        Some(out)
    }

    /// A key for the viewport cache: changes when the highlights change.
    pub(super) fn print_marks_key(&self) -> u64 {
        if !(self.print.open && self.print.highlight) {
            return 0;
        }
        self.print.reports.as_ref().map_or(1, |(k, _)| *k | 1)
    }

    pub(super) fn print_window(&mut self, ctx: &egui::Context) {
        if !self.print.open {
            return;
        }
        self.refresh_print();
        let mut open = true;
        let mut export = None;
        let mut save_settings = false;
        let mut select = None;
        egui::Window::new("Print Check").open(&mut open).default_width(420.0).default_pos([ctx.screen_rect().right() - 760.0, 140.0]).show(ctx, |ui| {
            let s = &mut self.copilot.settings.print;
            egui::CollapsingHeader::new("Printer").default_open(false).show(ui, |ui| {
                egui::Grid::new("printer").num_columns(2).show(ui, |ui| {
                    ui.label("Nozzle (mm)");
                    ui.add(egui::DragValue::new(&mut s.nozzle).range(0.1..=2.0).speed(0.05));
                    ui.end_row();
                    ui.label("Thinnest wall (mm)");
                    ui.add(egui::DragValue::new(&mut s.min_wall).range(0.1..=10.0).speed(0.05));
                    ui.end_row();
                    ui.label("Overhang limit (deg from vertical)");
                    ui.add(egui::DragValue::new(&mut s.overhang_deg).range(10.0..=80.0));
                    ui.end_row();
                    ui.label("Longest bridge (mm)");
                    ui.add(egui::DragValue::new(&mut s.bridge_max).range(0.0..=100.0));
                    ui.end_row();
                    ui.label("Bed W x D x H (mm)");
                    ui.horizontal(|ui| {
                        for v in &mut s.bed {
                            ui.add(egui::DragValue::new(v).range(10.0..=2000.0));
                        }
                    });
                    ui.end_row();
                });
                save_settings = ui.button("Remember these settings").clicked();
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.print.highlight, "Show in viewport");
                if self.print.highlight {
                    for (c, l) in [(THIN, "thin"), (UNSUPPORTED, "needs support"), (OVERHANG, "overhang"), (BRIDGE, "bridge")] {
                        ui.colored_label(col(c), l);
                    }
                }
            });
            ui.separator();
            let s = self.copilot.settings.print.clone();
            let list = self.print.reports.as_ref().map(|(_, l)| l.clone()).unwrap_or_default();
            if list.is_empty() {
                ui.label("No visible bodies to check.");
            }
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (id, name, c) in &list {
                    let worst = c.worst(&s);
                    let (icon, color) = match worst {
                        Level::Ok => ("OK", Color32::from_rgb(120, 220, 120)),
                        Level::Warn => ("!", Color32::from_rgb(240, 190, 80)),
                        Level::Error => ("X", Color32::from_rgb(240, 90, 90)),
                    };
                    ui.horizontal(|ui| {
                        ui.colored_label(color, RichText::new(icon).strong());
                        if ui.link(RichText::new(name).strong()).on_hover_text("Select this body").clicked() {
                            select = Some(*id);
                        }
                        ui.label(RichText::new(format!("{:.1} x {:.1} x {:.1} mm", c.size.x, c.size.z, c.size.y)).weak());
                    });
                    for (l, m) in c.messages(&s) {
                        let color = match l {
                            Level::Ok => Color32::GRAY,
                            Level::Warn => Color32::from_rgb(240, 190, 80),
                            Level::Error => Color32::from_rgb(240, 90, 90),
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(18.0);
                            ui.colored_label(color, m);
                        });
                    }
                    ui.add_space(4.0);
                }
            });
            ui.separator();
            ui.checkbox(&mut self.print.lay_out, "Lay out for printing").on_hover_text("Turn each body to its best orientation and set them out in rows on the bed");
            ui.horizontal(|ui| {
                if ui.button("Export 3MF...").on_hover_text("One object per body, with colours and materials").clicked() {
                    export = Some(true);
                }
                if ui.button("Export STL per body...").on_hover_text("One STL file per visible body, in a folder").clicked() {
                    export = Some(false);
                }
            });
        });
        if !open {
            self.print.open = false;
        }
        if let Some(b) = select {
            self.sel = super::Sel::Body(b);
        }
        if save_settings {
            self.status = match self.copilot.settings.save() {
                Ok(()) => "Printer settings saved.".into(),
                Err(e) => format!("Could not save settings: {e}"),
            };
        }
        match export {
            Some(true) => self.export_3mf(),
            Some(false) => self.export_stl_per_body(),
            None => {}
        }
    }

    pub(super) fn export_3mf(&mut self) {
        let list = print::arrange(print::bodies(&self.doc, &self.model, None), &self.print_settings(), self.print.lay_out);
        if list.is_empty() {
            self.status = "Nothing to export: there are no visible bodies.".into();
            return;
        }
        let stem = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "design".into());
        let Some(mut p) = rfd::FileDialog::new().add_filter("3MF print file", &["3mf"]).set_file_name(format!("{stem}.3mf")).save_file() else { return };
        if p.extension().is_none() {
            p.set_extension("3mf");
        }
        let n = list.len();
        let off = print::off_bed(&list, &self.print_settings());
        let objects: Vec<crate::three_mf::Object> = list.into_iter().map(|b| crate::three_mf::Object { name: b.name, geo: b.geo, material: b.material }).collect();
        self.status = match crate::io::write_atomic(&p, &crate::three_mf::export_3mf(&objects)) {
            Ok(()) if !off.is_empty() => format!("Exported {} ({n} objects), but {} will not fit on one {:.0} x {:.0} mm plate: {}.", p.display(), off.len(), self.copilot.settings.print.bed[0], self.copilot.settings.print.bed[1], off.join(", ")),
            Ok(()) => format!("Exported {} ({n} objects){}.", p.display(), if self.print.lay_out { ", laid out for printing" } else { "" }),
            Err(e) => format!("Export failed: {e}"),
        };
    }

    pub(super) fn export_stl_per_body(&mut self) {
        let list = print::bodies(&self.doc, &self.model, None);
        if list.is_empty() {
            self.status = "Nothing to export: there are no visible bodies.".into();
            return;
        }
        let Some(dir) = rfd::FileDialog::new().set_title("Folder for the STL files").pick_folder() else { return };
        let s = self.print_settings();
        let mut used = std::collections::HashSet::new();
        let mut written = 0;
        for mut b in list {
            if self.print.lay_out {
                let o = print::best_orientation(&b.geo, &s);
                print::lay_flat(&mut b.geo, &o);
            }
            let mut name = crate::store::clean_name(&b.name);
            if name.is_empty() {
                name = format!("body {}", b.id);
            }
            let mut file = name.clone();
            let mut k = 2;
            while !used.insert(file.to_lowercase()) {
                file = format!("{name} {k}");
                k += 1;
            }
            let p = dir.join(format!("{file}.stl"));
            if let Err(e) = crate::io::write_atomic(&p, &crate::io::export_stl(&b.geo)) {
                self.status = format!("Could not write {}: {e}", p.display());
                return;
            }
            written += 1;
        }
        self.status = format!("Wrote {written} STL files to {}.", dir.display());
    }
}

fn col(c: [f32; 3]) -> Color32 {
    Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
}
