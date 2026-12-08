//! The BOM & Drawing window: the bill of materials with totals, and exports (CSV, Markdown,
//! SVG assembly drawing).

use super::App;
use crate::bom;
use eframe::egui::{self, RichText};

#[derive(Default)]
pub struct BomState {
    pub open: bool,
}

impl App {
    fn design_title(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled design".into())
    }

    fn save_text(&mut self, label: &str, ext: &str, suffix: &str, text: String) {
        let stem = self.design_title();
        let Some(mut p) = rfd::FileDialog::new().add_filter(label, &[ext]).set_file_name(format!("{stem}{suffix}.{ext}")).save_file() else { return };
        if p.extension().is_none() {
            p.set_extension(ext);
        }
        self.status = match crate::io::write_atomic(&p, text.as_bytes()) {
            Ok(()) => format!("Wrote {}.", p.display()),
            Err(e) => format!("Could not write {}: {e}", p.display()),
        };
    }

    pub(super) fn bom_window(&mut self, ctx: &egui::Context) {
        if !self.bom.open {
            return;
        }
        let rows = bom::bom(&self.doc, &self.model);
        let mut open = true;
        let mut export = None;
        egui::Window::new("BOM & Drawing").open(&mut open).default_width(560.0).default_pos([ctx.screen_rect().right() - 900.0, 140.0]).show(ctx, |ui| {
            if rows.is_empty() {
                ui.label("No visible bodies.");
                return;
            }
            egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                egui::Grid::new("bomgrid").num_columns(7).striped(true).show(ui, |ui| {
                    for h in ["#", "Name", "Type", "Material", "Qty", "Mass", "Print"] {
                        ui.label(RichText::new(h).strong());
                    }
                    ui.end_row();
                    for r in &rows {
                        ui.label(r.item.to_string());
                        if ui.link(&r.name).on_hover_text(format!("{:.1} x {:.1} x {:.1} mm, {:.2} cm3", r.size.x, r.size.y, r.size.z, r.volume)).clicked() {
                            if let Some(b) = r.bodies.first() {
                                self.sel = super::Sel::Body(*b);
                            }
                        }
                        ui.label(r.kind);
                        ui.label(&r.material);
                        ui.label(r.qty.to_string());
                        ui.label(format!("{:.1} g", r.mass));
                        ui.label(if r.kind == "Printed" { format!("{:.0} min, {:.1} m", r.print_min, r.filament_m) } else { "-".into() });
                        ui.end_row();
                    }
                });
            });
            let (mass, min, fil) = bom::totals(&rows);
            ui.separator();
            ui.label(format!("Total {mass:.0} g; about {:.1} h of printing and {fil:.1} m of 1.75 mm filament.", min / 60.0));
            ui.label(RichText::new("Printed masses and times are rough: 0.8 mm walls, 20 % infill, 8 mm3/s. Set a body's material in its properties.").weak());
            ui.horizontal(|ui| {
                if ui.button("Export CSV...").clicked() {
                    export = Some("csv");
                }
                if ui.button("Export Markdown...").clicked() {
                    export = Some("md");
                }
                if ui.button("Export drawing (SVG)...").on_hover_text("A3 sheet: front, top and right views with hidden lines and overall dimensions, an iso view with part balloons, the BOM and a title block").clicked() {
                    export = Some("svg");
                }
            });
        });
        if !open {
            self.bom.open = false;
        }
        let title = self.design_title();
        match export {
            Some("csv") => self.save_text("CSV", "csv", " BOM", bom::to_csv(&rows)),
            Some("md") => self.save_text("Markdown", "md", " BOM", bom::to_markdown(&title, &rows)),
            Some("svg") => {
                let date = crate::store::format_time(crate::store::now());
                let svg = bom::drawing_svg(&self.doc, &self.model, &title, &date);
                self.save_text("SVG drawing", "svg", " drawing", svg);
            }
            _ => {}
        }
    }
}
