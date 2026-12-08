//! The Plate window: the printer's build plate drawn to scale from above, with the visible bodies
//! laid flat and packed onto as many plates as needed. Parts can be copied, dragged and turned,
//! and each plate exports as its own 3MF.

use super::App;
use crate::model::BodyId;
use crate::print::{self, PrintBody};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

#[derive(Default)]
pub struct PlateState {
    pub open: bool,
    /// Copies of each body.
    copies: HashMap<BodyId, u32>,
    /// Copies for bodies not set yet (0 = 1); `--copies` on the command line.
    pub default_copies: u32,
    plates: Vec<Vec<Item>>,
    too_big: Vec<(BodyId, String)>,
    /// The design and settings the layout was made from.
    key: u64,
    current: usize,
    selected: Option<usize>,
}

struct Item {
    body: PrintBody,
    /// The body's triangles seen from above, in plate millimetres.
    tris: Vec<[[f32; 2]; 3]>,
}

impl Item {
    fn new(body: PrintBody) -> Self {
        let tris = top_view(&body);
        Item { body, tris }
    }

    fn shift(&mut self, dx: f32, dy: f32) {
        // plate y runs back, which is FormForge -z
        self.body.geo.transform(Mat4::from_translation(Vec3::new(dx, 0.0, -dy)));
        for t in &mut self.tris {
            for p in t {
                p[0] += dx;
                p[1] += dy;
            }
        }
    }

    fn turn(&mut self) {
        if let Some((lo, hi)) = self.body.geo.bounds() {
            let c = (lo + hi) / 2.0;
            let m = Mat4::from_translation(Vec3::new(c.x, 0.0, c.z)) * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2) * Mat4::from_translation(Vec3::new(-c.x, 0.0, -c.z));
            self.body.geo.transform(m);
            self.tris = top_view(&self.body);
        }
    }

    fn rect(&self) -> Option<([f32; 2], [f32; 2])> {
        print::footprint(&self.body.geo).map(|(a, b, _)| (a, b))
    }
}

fn top_view(b: &PrintBody) -> Vec<[[f32; 2]; 3]> {
    let g = &b.geo;
    g.triangles()
        .iter()
        .filter_map(|(_, t)| {
            let p = t.map(|i| g.points[i as usize]);
            // only faces pointing up: enough to fill the outline, half the work
            let up = (p[1] - p[0]).cross(p[2] - p[0]).y;
            (up > 0.0).then(|| p.map(|v| [v.x, -v.z]))
        })
        .collect()
}

impl App {
    fn plate_key(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (std::sync::Arc::as_ptr(&self.model) as usize).hash(&mut h);
        serde_json::to_string(&self.copilot.settings.print).unwrap_or_default().hash(&mut h);
        serde_json::to_string(&self.doc.appearance).unwrap_or_default().hash(&mut h);
        serde_json::to_string(&self.doc.joints).unwrap_or_default().hash(&mut h);
        let mut c: Vec<_> = self.plate.copies.iter().collect();
        c.sort();
        format!("{c:?}").hash(&mut h);
        h.finish()
    }

    /// Packs the visible bodies onto plates again (drops any hand moves).
    fn arrange_plates(&mut self) {
        let s = self.copilot.settings.print.clone();
        let list = print::bodies(&self.doc, &self.model, None);
        for b in &list {
            self.plate.copies.entry(b.id).or_insert(self.plate.default_copies.max(1));
        }
        let ids: HashMap<String, BodyId> = list.iter().map(|b| (b.name.clone(), b.id)).collect();
        let (plates, too_big) = print::plates(list, &self.plate.copies, &s);
        self.plate.plates = plates.into_iter().map(|p| p.into_iter().map(Item::new).collect()).collect();
        self.plate.too_big = too_big.into_iter().filter_map(|n| ids.get(&n).map(|id| (*id, n))).collect();
        self.plate.key = self.plate_key();
        self.plate.current = self.plate.current.min(self.plate.plates.len().saturating_sub(1));
        self.plate.selected = None;
    }

    pub(super) fn plate_window(&mut self, ctx: &egui::Context) {
        if !self.plate.open {
            return;
        }
        if self.plate.key != self.plate_key() {
            self.arrange_plates();
        }
        let s = self.copilot.settings.print.clone();
        let colors: HashMap<BodyId, [f32; 3]> = self.model.bodies.iter().map(|b| (b.id, b.color)).collect();
        let names: Vec<(BodyId, String)> = print::bodies(&self.doc, &self.model, None).into_iter().map(|b| (b.id, b.name)).collect();
        let mut open = true;
        let mut rearrange = false;
        let mut export: Option<bool> = None;
        let mut split: Option<BodyId> = None;
        egui::Window::new("Plate").open(&mut open).default_width(560.0).default_pos([ctx.screen_rect().center().x - 280.0, 90.0]).show(ctx, |ui| {
            let st = &mut self.plate;
            let n = st.plates.len();
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} - {:.0} x {:.0} mm", crate::printer::printer_name(&s.printer), s.bed[0], s.bed[1])).strong());
                ui.separator();
                if ui.add_enabled(st.current > 0, egui::Button::new("<")).clicked() {
                    st.current -= 1;
                    st.selected = None;
                }
                ui.label(if n == 0 { "no plates".to_string() } else { format!("Plate {} of {n}", st.current + 1) });
                if ui.add_enabled(st.current + 1 < n, egui::Button::new(">")).clicked() {
                    st.current += 1;
                    st.selected = None;
                }
            });
            ui.horizontal(|ui| {
                rearrange = ui.button("Auto-arrange").on_hover_text("Lay every part flat and pack the plates again").clicked();
                if ui.add_enabled(st.selected.is_some(), egui::Button::new("Turn 90 deg")).clicked() {
                    if let Some(item) = st.selected.and_then(|i| st.plates.get_mut(st.current)?.get_mut(i)) {
                        item.turn();
                    }
                }
                if ui.add_enabled(n > 0, egui::Button::new("Export this plate...")).clicked() {
                    export = Some(false);
                }
                if ui.add_enabled(n > 1, egui::Button::new("Export all plates...")).clicked() {
                    export = Some(true);
                }
            });
            // the plate, front edge at the bottom
            let side = ui.available_width().clamp(300.0, 620.0);
            let (resp, painter) = ui.allocate_painter(Vec2::splat(side), Sense::click_and_drag());
            let r = resp.rect.shrink(6.0);
            let scale = r.width().min(r.height()) / s.bed[0].max(s.bed[1]).max(1.0);
            let to_screen = |p: [f32; 2]| Pos2::new(r.left() + p[0] * scale, r.bottom() - p[1] * scale);
            let bed = Rect::from_two_pos(to_screen([0.0, 0.0]), to_screen([s.bed[0], s.bed[1]]));
            let vis = ui.visuals();
            painter.rect_filled(bed, 4.0, if vis.dark_mode { Color32::from_gray(38) } else { Color32::from_gray(225) });
            let fine = if vis.dark_mode { Color32::from_gray(52) } else { Color32::from_gray(208) };
            let bold = if vis.dark_mode { Color32::from_gray(72) } else { Color32::from_gray(180) };
            let mut x = 0.0;
            while x <= s.bed[0] + 1e-3 {
                let c = if (x as i32) % 50 == 0 { bold } else { fine };
                painter.line_segment([to_screen([x, 0.0]), to_screen([x, s.bed[1]])], Stroke::new(1.0_f32, c));
                x += 10.0;
            }
            let mut y = 0.0;
            while y <= s.bed[1] + 1e-3 {
                let c = if (y as i32) % 50 == 0 { bold } else { fine };
                painter.line_segment([to_screen([0.0, y]), to_screen([s.bed[0], y])], Stroke::new(1.0_f32, c));
                y += 10.0;
            }
            let m = print::PLATE_MARGIN;
            let usable = Rect::from_two_pos(to_screen([m, m]), to_screen([s.bed[0] - m, s.bed[1] - m]));
            painter.rect_stroke(usable, 0.0, Stroke::new(1.0_f32, vis.weak_text_color()), egui::StrokeKind::Inside);
            painter.text(to_screen([s.bed[0] / 2.0, 2.0]), Align2::CENTER_BOTTOM, "front", FontId::proportional(11.0), vis.weak_text_color());
            // drag a part, click to pick it
            let to_plate = |p: Pos2| [(p.x - r.left()) / scale, (r.bottom() - p.y) / scale];
            let hit = |items: &[Item], p: [f32; 2]| items.iter().rposition(|it| it.rect().is_some_and(|(a, b)| p[0] >= a[0] && p[0] <= b[0] && p[1] >= a[1] && p[1] <= b[1]));
            if let Some(items) = st.plates.get_mut(st.current) {
                if resp.drag_started() || resp.clicked() {
                    st.selected = resp.interact_pointer_pos().and_then(|p| hit(items, to_plate(p)));
                }
                if resp.dragged() {
                    if let Some(item) = st.selected.and_then(|i| items.get_mut(i)) {
                        let d = resp.drag_delta() / scale;
                        item.shift(d.x, -d.y);
                    }
                }
                let problems = print::plate_problems(&items.iter().map(|i| i.body.clone()).collect::<Vec<_>>(), &s);
                let mut mesh = egui::Mesh::default();
                for (k, it) in items.iter().enumerate() {
                    let c = colors.get(&it.body.id).copied().unwrap_or([0.7, 0.7, 0.75]);
                    let mut col = Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8);
                    if st.selected == Some(k) {
                        col = col.gamma_multiply(1.25);
                    }
                    for t in &it.tris {
                        let base = mesh.vertices.len() as u32;
                        for p in t {
                            mesh.colored_vertex(to_screen(*p), col);
                        }
                        mesh.add_triangle(base, base + 1, base + 2);
                    }
                }
                painter.add(egui::Shape::mesh(mesh));
                for (k, it) in items.iter().enumerate() {
                    let Some((a, b)) = it.rect() else { continue };
                    let rr = Rect::from_two_pos(to_screen(a), to_screen(b));
                    let bad = problems.iter().any(|p| p.contains(&it.body.name));
                    let stroke = if bad {
                        Stroke::new(2.0_f32, crate::theme::ink(240, 90, 90))
                    } else if st.selected == Some(k) {
                        Stroke::new(2.0_f32, vis.selection.bg_fill)
                    } else {
                        Stroke::new(1.0_f32, vis.weak_text_color())
                    };
                    painter.rect_stroke(rr, 1.0, stroke, egui::StrokeKind::Outside);
                    if rr.width() > 36.0 {
                        painter.text(rr.center(), Align2::CENTER_CENTER, &it.body.name, FontId::proportional(11.0), vis.strong_text_color());
                    }
                }
                for p in &problems {
                    ui.colored_label(crate::theme::ink(240, 90, 90), p);
                }
            }
            for (id, name) in &st.too_big {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(crate::theme::ink(240, 190, 80), format!("{name} is too big for the {:.0} x {:.0} x {:.0} mm build volume and was left off.", s.bed[0], s.bed[1], s.bed[2]));
                    if ui.button("Split to fit").on_hover_text("Cut it into pieces that fit, joined with dowel pins (change the joint in the Split features)").clicked() {
                        split = Some(*id);
                    }
                });
            }
            ui.separator();
            egui::CollapsingHeader::new("Copies").default_open(false).show(ui, |ui| {
                egui::Grid::new("copies").num_columns(2).show(ui, |ui| {
                    for (id, name) in &names {
                        ui.label(name);
                        let c = st.copies.entry(*id).or_insert(1);
                        ui.add(egui::DragValue::new(c).range(1..=50).suffix(" x"));
                        ui.end_row();
                    }
                });
            });
            ui.label(RichText::new("Drag parts to move them; Auto-arrange or a design change lays them out again.").weak());
        });
        if !open {
            self.plate.open = false;
        }
        if let Some(b) = split {
            self.split_body(b);
        }
        if rearrange {
            self.arrange_plates();
            self.status = format!("Arranged {} parts on {} plate(s).", self.plate.plates.iter().map(Vec::len).sum::<usize>(), self.plate.plates.len());
        }
        if let Some(all) = export {
            self.export_plates(all);
        }
    }

    fn export_plates(&mut self, all: bool) {
        let stem = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "design".into());
        let list: Vec<usize> = if all { (0..self.plate.plates.len()).collect() } else { vec![self.plate.current] };
        let files: Vec<(usize, std::path::PathBuf)> = if all {
            let Some(dir) = rfd::FileDialog::new().set_title("Folder for the plate files").pick_folder() else { return };
            list.iter().map(|&k| (k, dir.join(format!("{stem} plate {}.3mf", k + 1)))).collect()
        } else {
            let name = if self.plate.plates.len() > 1 { format!("{stem} plate {}.3mf", self.plate.current + 1) } else { format!("{stem}.3mf") };
            let Some(mut p) = rfd::FileDialog::new().add_filter("3MF print file", &["3mf"]).set_file_name(name).save_file() else { return };
            if p.extension().is_none() {
                p.set_extension("3mf");
            }
            vec![(self.plate.current, p)]
        };
        for (k, p) in &files {
            let Some(items) = self.plate.plates.get(*k) else { continue };
            let objects: Vec<crate::three_mf::Object> = items.iter().map(|i| crate::three_mf::Object { name: i.body.name.clone(), geo: i.body.geo.clone(), material: i.body.material.clone() }).collect();
            if let Err(e) = crate::io::write_atomic(p, &crate::three_mf::export_3mf(&objects)) {
                self.status = format!("Could not write {}: {e}", p.display());
                return;
            }
        }
        self.status = match files.as_slice() {
            [(_, p)] => format!("Exported {}.", p.display()),
            _ => format!("Exported {} plates to {}.", files.len(), files[0].1.parent().map(|d| d.display().to_string()).unwrap_or_default()),
        };
    }
}
