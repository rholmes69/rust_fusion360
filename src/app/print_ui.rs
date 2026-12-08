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
    /// Fit coupon results being entered: screw hole, press-fit hole, sliding-fit hole (1–6).
    calib: [usize; 3],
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
        let mut preset_changed = false;
        let mut coupon = false;
        let mut save_fit = None;
        let mut use_fit = None;
        let mut plate = false;
        if self.print.calib == [0; 3] {
            self.print.calib = [1, 2, 4];
        }
        let design_offset = self.doc.params.iter().find(|p| p.name == crate::printer::HOLE_OFFSET_PARAM).map(|p| p.expr.clone());
        egui::Window::new("Print Check").open(&mut open).default_width(420.0).default_pos([ctx.screen_rect().right() - 760.0, 140.0]).show(ctx, |ui| {
            let s = &mut self.copilot.settings.print;
            egui::Grid::new("presets").num_columns(2).show(ui, |ui| {
                ui.label("Printer");
                egui::ComboBox::from_id_salt("printer").width(230.0).selected_text(crate::printer::printer_name(&s.printer)).show_ui(ui, |ui| {
                    for p in &crate::printer::PRINTERS {
                        preset_changed |= ui.selectable_value(&mut s.printer, p.id.to_string(), p.name).changed();
                    }
                });
                ui.end_row();
                ui.label("Material");
                egui::ComboBox::from_id_salt("material").width(230.0).selected_text(crate::printer::material_name(&s.material)).show_ui(ui, |ui| {
                    for m in &crate::printer::MATERIALS {
                        preset_changed |= ui.selectable_value(&mut s.material, m.id.to_string(), m.name).changed();
                    }
                });
                ui.end_row();
            });
            if preset_changed {
                crate::printer::apply(s);
            }
            for (l, m) in crate::printer::notes(s) {
                let color = match l {
                    Level::Ok => crate::theme::ink(120, 220, 120),
                    Level::Warn => crate::theme::ink(240, 190, 80),
                    Level::Error => crate::theme::ink(240, 90, 90),
                };
                ui.colored_label(color, m);
            }
            egui::CollapsingHeader::new("Limits").default_open(false).show(ui, |ui| {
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
            let key = crate::printer::fit_key(s);
            let stored = self.copilot.settings.fits.get(&key).copied();
            egui::CollapsingHeader::new("Fit calibration").default_open(true).show(ui, |ui| {
                ui.label("Print the fit coupon in this material, then try an M3 screw and the 5 mm peg in its holes. Holes are numbered 1 to 6 from the cut corner.");
                if ui.button("Open the fit coupon").on_hover_text("File > Samples > Fit calibration coupon").clicked() {
                    coupon = true;
                }
                let screw: Vec<String> = crate::printer::SCREW_HOLES.iter().enumerate().map(|(k, d)| format!("{} ({d:.1} mm)", k + 1)).collect();
                let peg: Vec<String> = crate::printer::PEG_GAPS.iter().enumerate().map(|(k, g)| format!("{} (gap {g:+.1} mm)", k + 1)).collect();
                egui::Grid::new("calib").num_columns(2).show(ui, |ui| {
                    for (i, (label, names)) in [("Smallest back-row hole the screw goes through", &screw), ("Front-row hole the peg presses into", &peg), ("First front-row hole the peg slides in freely", &peg)].into_iter().enumerate() {
                        ui.label(label);
                        let cur = &mut self.print.calib[i];
                        egui::ComboBox::from_id_salt(("calib", i)).width(130.0).selected_text(names[(*cur).clamp(1, 6) - 1].clone()).show_ui(ui, |ui| {
                            for (k, n) in names.iter().enumerate() {
                                ui.selectable_value(cur, k + 1, n);
                            }
                        });
                        ui.end_row();
                    }
                });
                if ui.button("Save results").on_hover_text("Remember these fits for this printer and material").clicked() {
                    let [a, b, c] = self.print.calib;
                    save_fit = Some(crate::printer::fit_from_coupon(a, b, c));
                }
                match stored {
                    Some(f) => {
                        ui.label(format!("{}: screw holes {:+.2} mm, press fit {:+.2} mm, sliding fit {:+.2} mm.", crate::printer::material_name(&s.material), f.hole_offset, f.press, f.slide));
                        ui.horizontal(|ui| {
                            if ui.button("Use in this design").on_hover_text("Sets the design parameters hole_offset (widens every screw hole), fit_press and fit_slide (used by hinges, dovetails and dowel holes)").clicked() {
                                use_fit = Some(f);
                            }
                            ui.label(RichText::new(format!("this design: {}", design_offset.as_deref().map_or("no hole offset".to_string(), |v| format!("hole_offset = {v} mm")))).weak());
                        });
                    }
                    None => {
                        ui.label(RichText::new("Not calibrated yet for this printer and material.").weak());
                    }
                }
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
                        Level::Ok => ("OK", crate::theme::ink(120, 220, 120)),
                        Level::Warn => ("!", crate::theme::ink(240, 190, 80)),
                        Level::Error => ("X", crate::theme::ink(240, 90, 90)),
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
                            Level::Warn => crate::theme::ink(240, 190, 80),
                            Level::Error => crate::theme::ink(240, 90, 90),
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
                if ui.button("Plate layout...").on_hover_text("Lay the parts out on the build plate, with copies and more plates when needed").clicked() {
                    plate = true;
                }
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
        if plate {
            self.plate.open = true;
        }
        if coupon {
            self.request(super::Pending::Sample("fit_coupon"));
        }
        if preset_changed {
            let s = &self.copilot.settings.print;
            let what = format!("{}, {}", crate::printer::printer_name(&s.printer), crate::printer::material_name(&s.material));
            self.status = match self.copilot.settings.save() {
                Ok(()) => format!("Printing on {what}."),
                Err(e) => format!("Printing on {what}, but the settings were not saved: {e}"),
            };
        }
        match save_fit {
            Some(Ok(f)) => {
                let key = crate::printer::fit_key(&self.copilot.settings.print);
                self.copilot.settings.fits.insert(key, f);
                self.status = match self.copilot.settings.save() {
                    Ok(()) => format!("Fit saved: screw holes {:+.2} mm, press fit {:+.2} mm, sliding fit {:+.2} mm.", f.hole_offset, f.press, f.slide),
                    Err(e) => format!("Could not save the fit: {e}"),
                };
            }
            Some(Err(e)) => self.status = e,
            None => {}
        }
        if let Some(f) = use_fit {
            let v = format!("{:.2}", f.hole_offset);
            let what = crate::printer::fit_key(&self.copilot.settings.print);
            for (name, value, comment) in [
                (crate::printer::HOLE_OFFSET_PARAM, f.hole_offset, format!("screw holes widened by the fit calibration ({what})")),
                (crate::printer::PRESS_PARAM, f.press, format!("press-fit gap from the fit calibration ({what})")),
                (crate::printer::SLIDE_PARAM, f.slide, format!("sliding-fit gap for hinges and dovetails ({what})")),
            ] {
                let expr = format!("{value:.2}");
                match self.doc.params.iter_mut().find(|p| p.name == name) {
                    Some(p) => {
                        p.expr = expr;
                        p.comment = comment;
                    }
                    None => self.doc.params.push(crate::model::Param { name: name.into(), expr, comment }),
                }
            }
            self.status = format!("Screw holes in this design are now {v} mm wider; hinges and dovetails use the sliding fit {:.2} mm (parameters hole_offset, fit_press, fit_slide).", f.slide);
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
