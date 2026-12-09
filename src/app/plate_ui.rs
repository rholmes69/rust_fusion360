//! The Plate window: the printer's build plate drawn to scale from above, with the visible bodies
//! laid flat and packed onto as many plates as needed. Parts can be copied, dragged and turned,
//! and each plate exports as its own 3MF, opens in Elegoo Slicer, or slices in the background
//! for the slicer's own print time, filament and cost.

use super::App;
use crate::model::BodyId;
use crate::print::{self, PrintBody};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use glam::{Mat4, Vec3};
use crate::slicer::{self, Sliced};
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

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
    /// Plates sliced since their layout last changed, by plate index.
    pub sliced: BTreeMap<usize, Sliced>,
    /// Slice plate 1 as soon as the window opens (`--slice`).
    pub slice_on_start: bool,
    /// Open the print confirmation once plate 1 is sliced (`--print-plate`; nothing is sent without a click).
    pub print_on_start: bool,
    slicing: Option<SliceRun>,
    slice_error: Option<String>,
    /// The slicer found on this PC (looked for once).
    slicer_exe: Option<Option<PathBuf>>,
    /// Quality and filament profiles for the settings pickers: (what they are for, processes, filaments).
    slicer_lists: Option<(String, Vec<String>, Vec<String>)>,
}

/// Plates being sliced in the background, one after another.
struct SliceRun {
    rx: mpsc::Receiver<(usize, Result<Sliced, String>)>,
    cancel: Arc<AtomicBool>,
    plates: Vec<usize>,
    done: usize,
    started: Instant,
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
        // a new layout: earlier slices no longer match
        self.plate.sliced.clear();
    }

    fn plate_objects(&self, k: usize) -> Vec<crate::three_mf::Object> {
        self.plate.plates.get(k).map(|items| items.iter().map(|i| crate::three_mf::Object { name: i.body.name.clone(), geo: i.body.geo.clone(), material: i.body.material.clone() }).collect()).unwrap_or_default()
    }

    pub(super) fn design_stem(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "design".into())
    }

    fn slicer_exe(&mut self) -> Option<PathBuf> {
        if self.plate.slicer_exe.is_none() {
            self.plate.slicer_exe = Some(slicer::find(&self.copilot.settings.slicer));
        }
        self.plate.slicer_exe.clone().flatten()
    }

    /// Slices the given plates one after another on a background thread.
    fn start_slicing(&mut self, ctx: &egui::Context, plates: Vec<usize>) {
        let Some(exe) = self.slicer_exe() else {
            self.plate.slice_error = Some("Elegoo Slicer was not found. Install it, or set its path under Slicer settings.".into());
            return;
        };
        let stem = self.design_stem();
        let base = std::env::temp_dir().join("FormForge").join("slice");
        let mut jobs = vec![];
        for &k in &plates {
            let dir = base.join(format!("plate {}", k + 1));
            if let Err(e) = std::fs::create_dir_all(&dir) {
                self.plate.slice_error = Some(format!("Could not create {}: {e}", dir.display()));
                return;
            }
            let model = dir.join(format!("{stem} plate {}.3mf", k + 1));
            if let Err(e) = crate::io::write_atomic(&model, &crate::three_mf::export_3mf(&self.plate_objects(k))) {
                self.plate.slice_error = Some(format!("Could not write {}: {e}", model.display()));
                return;
            }
            jobs.push((k, slicer::Job { exe: exe.clone(), model, out_dir: dir, print: self.copilot.settings.print.clone(), slicer: self.copilot.settings.slicer.clone() }));
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (c, stop) = (ctx.clone(), cancel.clone());
        std::thread::spawn(move || {
            for (k, job) in jobs {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let r = slicer::slice(&job, &stop);
                if tx.send((k, r)).is_err() {
                    break;
                }
                c.request_repaint();
            }
        });
        for k in &plates {
            self.plate.sliced.remove(k);
        }
        self.plate.slice_error = None;
        self.plate.slicing = Some(SliceRun { rx, cancel, plates, done: 0, started: Instant::now() });
    }

    /// Takes in finished slices.
    pub(super) fn poll_slicer(&mut self, ctx: &egui::Context) {
        let Some(run) = &mut self.plate.slicing else { return };
        let mut finished = false;
        loop {
            match run.rx.try_recv() {
                Ok((k, Ok(r))) => {
                    run.done += 1;
                    self.status = format!("Plate {} sliced: {}, {:.1} g of filament.", k + 1, slicer::format_duration(r.stats.seconds), r.stats.grams);
                    self.plate.sliced.insert(k, r);
                }
                Ok((k, Err(e))) => {
                    run.done += 1;
                    self.plate.slice_error = Some(format!("Plate {}: {e}", k + 1));
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            }
        }
        if finished || run.done >= run.plates.len() {
            self.plate.slicing = None;
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn open_in_slicer(&mut self) {
        let Some(exe) = self.slicer_exe() else {
            self.plate.slice_error = Some("Elegoo Slicer was not found. Install it, or set its path under Slicer settings.".into());
            return;
        };
        let k = self.plate.current;
        let dir = std::env::temp_dir().join("FormForge").join("open");
        let file = dir.join(format!("{} plate {}.3mf", self.design_stem(), k + 1));
        let r = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| crate::io::write_atomic(&file, &crate::three_mf::export_3mf(&self.plate_objects(k))).map_err(|e| e.to_string()));
        self.status = match r.and_then(|_| slicer::open_in_slicer(&exe, &file)) {
            Ok(()) => format!("Opened plate {} in {}. Pick the {} printer there if it isn't already.", k + 1, slicer::slicer_name(&exe), crate::printer::printer_name(&self.copilot.settings.print.printer)),
            Err(e) => format!("Could not open the slicer: {e}"),
        };
    }

    fn save_gcode(&mut self, k: usize) {
        let Some(r) = self.plate.sliced.get(&k) else { return };
        let name = format!("{} plate {}.gcode", self.design_stem(), k + 1);
        let Some(mut p) = rfd::FileDialog::new().add_filter("G-code", &["gcode"]).set_file_name(name).save_file() else { return };
        if p.extension().is_none() {
            p.set_extension("gcode");
        }
        self.status = match std::fs::copy(&r.gcode, &p) {
            Ok(_) => format!("Saved {}.", p.display()),
            Err(e) => format!("Could not save {}: {e}", p.display()),
        };
    }

    pub(super) fn plate_window(&mut self, ctx: &egui::Context) {
        if !self.plate.open {
            return;
        }
        if self.plate.key != self.plate_key() {
            self.arrange_plates();
        }
        if std::mem::take(&mut self.plate.slice_on_start) && !self.plate.plates.is_empty() {
            self.start_slicing(ctx, vec![0]);
        }
        let s = self.copilot.settings.print.clone();
        let colors: HashMap<BodyId, [f32; 3]> = self.model.bodies.iter().map(|b| (b.id, b.color)).collect();
        let names: Vec<(BodyId, String)> = print::bodies(&self.doc, &self.model, None).into_iter().map(|b| (b.id, b.name)).collect();
        let mut open = true;
        let mut rearrange = false;
        let mut export: Option<bool> = None;
        let mut split: Option<BodyId> = None;
        let mut slice: Option<Vec<usize>> = None;
        let mut open_slicer = false;
        let mut save_gcode: Option<usize> = None;
        let mut print_plate: Option<usize> = None;
        let link = &self.copilot.settings.printer_link;
        let can_print = link.enabled && link.kind == crate::sdcp::Kind::Carbon2;
        if self.plate.print_on_start && self.plate.sliced.contains_key(&0) {
            self.plate.print_on_start = false;
            print_plate = Some(0);
        }
        let mut slicer_changed = false;
        let exe = self.slicer_exe();
        // the pickers' lists, for the chosen printer and nozzle
        let list_key = format!("{exe:?}/{}/{}", s.printer, s.nozzle);
        if self.plate.slicer_lists.as_ref().is_none_or(|l| l.0 != list_key) {
            let lists = exe.as_ref().zip(slicer::vendor_folder(&s.printer)).and_then(|(e, (v, _))| slicer::Profiles::open(e, v).ok()).map(|p| (slicer::processes(&p, &s), slicer::filaments(&p, &s))).unwrap_or_default();
            self.plate.slicer_lists = Some((list_key, lists.0, lists.1));
        }
        let slicer_set = &mut self.copilot.settings.slicer;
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
                        st.sliced.remove(&st.current);
                    }
                }
                if ui.add_enabled(n > 0, egui::Button::new("Export this plate...")).clicked() {
                    export = Some(false);
                }
                if ui.add_enabled(n > 1, egui::Button::new("Export all plates...")).clicked() {
                    export = Some(true);
                }
            });
            ui.horizontal(|ui| {
                if let Some(run) = &st.slicing {
                    ui.spinner();
                    let k = run.plates.get(run.done).copied().unwrap_or(0);
                    ui.label(format!("Slicing plate {} ({} of {})... {:.0} s", k + 1, run.done + 1, run.plates.len(), run.started.elapsed().as_secs_f32()));
                    if ui.button("Cancel").clicked() {
                        run.cancel.store(true, Ordering::Relaxed);
                    }
                } else {
                    let tip = match &exe {
                        Some(e) => format!("Slice with {} in the background for the exact print time, filament and cost", slicer::slicer_name(e)),
                        None => "Elegoo Slicer was not found: set its path under Slicer settings".into(),
                    };
                    if ui.add_enabled(n > 0 && exe.is_some(), egui::Button::new("Slice plate")).on_hover_text(tip).clicked() {
                        slice = Some(vec![st.current]);
                    }
                    if ui.add_enabled(n > 1 && exe.is_some(), egui::Button::new("Slice all")).clicked() {
                        slice = Some((0..n).collect());
                    }
                    if ui.add_enabled(n > 0 && exe.is_some(), egui::Button::new("Open in slicer")).on_hover_text("Open this plate in the slicer's window, parts where they are").clicked() {
                        open_slicer = true;
                    }
                }
            });
            if let Some(r) = st.sliced.get(&st.current) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("Plate {}: {}, {:.1} g of {} ({:.2} m), cost {:.2}, {} layers", st.current + 1, slicer::format_duration(r.stats.seconds), r.stats.grams, crate::printer::material_name(&s.material), r.stats.filament_mm / 1000.0, r.stats.cost, r.stats.layers)).strong())
                        .on_hover_text(format!("{} in {:.0} s with {} / {} / {}. The cost uses the filament profile's price per kg.", r.slicer, r.took, r.profiles.machine, r.profiles.process, r.profiles.filament));
                    if ui.button("Save G-code...").clicked() {
                        save_gcode = Some(st.current);
                    }
                    let tip = if can_print { "Upload this plate to the printer and start it, after you confirm" } else { "Needs the Centauri Carbon 2 connected in the Printer window" };
                    if ui.add_enabled(can_print, egui::Button::new("Print on printer...")).on_hover_text(tip).clicked() {
                        print_plate = Some(st.current);
                    }
                });
            }
            if let Some(e) = &st.slice_error {
                ui.colored_label(crate::theme::ink(240, 90, 90), e);
            }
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
                        st.sliced.remove(&st.current);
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
            egui::CollapsingHeader::new("Slicer settings").default_open(false).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Slicer");
                    let hint = exe.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "elegoo-slicer.exe".into());
                    slicer_changed |= ui.add(egui::TextEdit::singleline(&mut slicer_set.path).desired_width(260.0).hint_text(hint)).on_hover_text("Leave empty to find Elegoo Slicer or OrcaSlicer in Program Files").lost_focus();
                    if ui.button("Browse...").clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Slicer", &["exe"]).pick_file() {
                            slicer_set.path = p.display().to_string();
                            slicer_changed = true;
                        }
                    }
                });
                let lists = st.slicer_lists.clone().unwrap_or_default();
                if lists.1.is_empty() {
                    ui.label(RichText::new(format!("No slicer profiles for the {}. Choose an Elegoo Centauri printer in Print Check.", crate::printer::printer_name(&s.printer))).weak());
                } else {
                    for (label, value, options) in [("Quality", &mut slicer_set.process, &lists.1), ("Filament", &mut slicer_set.filament, &lists.2)] {
                        ui.horizontal(|ui| {
                            ui.label(label);
                            let shown = if value.is_empty() || !options.contains(value) { "Automatic".to_string() } else { value.clone() };
                            egui::ComboBox::from_id_salt(label).selected_text(shown).width(260.0).show_ui(ui, |ui| {
                                slicer_changed |= ui.selectable_value(value, String::new(), "Automatic").changed();
                                for o in options {
                                    slicer_changed |= ui.selectable_value(value, o.clone(), o).changed();
                                }
                            });
                        });
                    }
                    ui.label(RichText::new("Automatic: 0.20 mm Standard, and the Elegoo filament for the material chosen in Print Check.").weak());
                }
            });
            ui.label(RichText::new("Drag parts to move them; Auto-arrange or a design change lays them out again.").weak());
        });
        if slicer_changed {
            self.plate.slicer_exe = None;
            self.plate.slicer_lists = None;
            self.status = match self.copilot.settings.save() {
                Ok(()) => "Slicer settings saved.".into(),
                Err(e) => e,
            };
        }
        if let Some(plates) = slice {
            self.start_slicing(ctx, plates);
        }
        if open_slicer {
            self.open_in_slicer();
        }
        if let Some(k) = save_gcode {
            self.save_gcode(k);
        }
        if let Some(k) = print_plate {
            if let Some(r) = self.plate.sliced.get(&k) {
                let items = self.plate.plates.get(k).map(|v| v.as_slice()).unwrap_or(&[]);
                let stem = self.design_stem();
                let plan = super::printer_ui::PrintPlan {
                    gcode: r.gcode.clone(),
                    file: crate::cc2::printer_file_name(&format!("{stem} plate {}", k + 1)),
                    design: stem,
                    plate: k + 1,
                    stats: r.stats.clone(),
                    material: crate::printer::material_name(&s.material).to_string(),
                    parts: items.iter().map(|i| i.body.name.clone()).collect(),
                    outlines: items.iter().filter_map(|i| i.rect()).collect(),
                    bed: [s.bed[0], s.bed[1]],
                    level_bed: true,
                    timelapse: false,
                };
                self.ask_to_print(plan);
            }
        }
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
        let stem = self.design_stem();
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
            let objects = self.plate_objects(*k);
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
