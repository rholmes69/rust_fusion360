//! The FormForge window: ribbon, browser, viewport, properties and timeline.

mod copilot_ui;
mod hardware_ui;
mod panels;
mod sketch_ui;
mod store_ui;
mod views_ui;
mod print_ui;
mod plate_ui;
mod motion_ui;
mod arm_ui;
mod bom_ui;
mod mcp_ui;
mod printer_ui;
mod camera_ui;
mod viewport;

use crate::camera::Camera;
use crate::geo::Geo;
use crate::model::{self, Axis, BodyId, BodyOp, Document, ExtrudeDir, FeatureId, FeatureKind, Joint, JointKind, Model, PatternKind, Replayer, RevolveAxis};
use crate::render::{RenderMesh, Renderer};
use crate::sketch::{PlaneKind, Sketch};
use eframe::egui::{self, Key, Modifiers};
use glam::Vec3;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub use sketch_ui::{SketchEdit, Tool};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sel {
    None,
    Feature(FeatureId),
    Body(BodyId),
    Joint(u64),
    Params,
}

/// An action waiting for "discard unsaved changes?".
#[derive(Clone, Debug, PartialEq)]
enum Pending {
    New,
    Open,
    Sample(&'static str),
    /// Open the arm the generator built (kept in `arm.ready`).
    Arm,
    Quit,
}

const UNDO_MAX: usize = 200;

pub struct App {
    pub doc: Document,
    /// The document as of the last undo step.
    committed: Document,
    undo: Vec<Document>,
    redo: Vec<Document>,
    /// The document as last saved or opened (for the unsaved-changes mark).
    saved: Document,
    path: Option<PathBuf>,
    replayer: Replayer,
    pub model: Arc<Model>,
    model_doc: Option<Document>,
    pub sel: Sel,
    pub sketch: Option<SketchEdit>,
    pub cam: Camera,
    renderer: Arc<Mutex<Renderer>>,
    mesh_cache: Option<(u64, Arc<RenderMesh>)>,
    pub show_edges: bool,
    pub show_wire: bool,
    pub show_grid: bool,
    pub show_sketches: bool,
    pub new_sketch_plane: PlaneKind,
    pub status: String,
    /// Animation start time while the joints are being swept.
    pub animate: Option<f64>,
    animate_base: Vec<f64>,
    pending: Option<Pending>,
    quit_ok: bool,
    pub frame_pending: bool,
    pub rename: Option<(FeatureId, String)>,
    pub copilot: copilot_ui::CopilotState,
    last_title: String,
    pub files: store_ui::StoreState,
    pub hw: hardware_ui::HardwareState,
    pub views: views_ui::ViewsState,
    pub print: print_ui::PrintState,
    pub plate: plate_ui::PlateState,
    pub motion: motion_ui::MotionState,
    pub arm: arm_ui::ArmState,
    pub bom: bom_ui::BomState,
    pub mcp: mcp_ui::McpState,
    pub printer: printer_ui::PrinterState,
    pub camera: camera_ui::CameraState,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, path: Option<PathBuf>, sample: Option<String>, copilot_prompt: Option<String>, copilot_model: Option<String>) -> Self {
        let gl = cc.gl.as_ref().expect("FormForge needs the glow (OpenGL) renderer");
        cc.egui_ctx.all_styles_mut(|s| s.spacing.item_spacing = egui::vec2(6.0, 5.0));
        crate::theme::apply(&cc.egui_ctx, crate::theme::known(&crate::settings::Settings::load().theme));
        let mut app = App {
            doc: Document::default(),
            committed: Document::default(),
            undo: vec![],
            redo: vec![],
            saved: Document::default(),
            path: None,
            replayer: Replayer::default(),
            model: Arc::new(Model::default()),
            model_doc: None,
            sel: Sel::None,
            sketch: None,
            cam: Camera::default(),
            renderer: Arc::new(Mutex::new(Renderer::new(gl))),
            mesh_cache: None,
            show_edges: true,
            show_wire: false,
            show_grid: true,
            show_sketches: true,
            new_sketch_plane: PlaneKind::XZ,
            status: "Welcome to FormForge. Start with Create Sketch, a primitive or a robot part, or open a sample from File > Samples.".into(),
            animate: None,
            animate_base: vec![],
            pending: None,
            quit_ok: false,
            frame_pending: false,
            rename: None,
            copilot: copilot_ui::CopilotState::new(&cc.egui_ctx),
            last_title: String::new(),
            files: store_ui::StoreState::new(crate::store::Store::user()),
            hw: Default::default(),
            views: Default::default(),
            print: Default::default(),
            plate: Default::default(),
            motion: Default::default(),
            arm: Default::default(),
            bom: Default::default(),
            mcp: Default::default(),
            printer: Default::default(),
            camera: Default::default(),
        };
        if let Some(m) = copilot_model {
            app.copilot.settings.model = m;
        }
        if let Some(p) = copilot_prompt {
            app.copilot.pending_auto = Some(p);
            app.copilot.open = true;
        }
        if let Some(p) = path {
            app.open_path(p);
        } else if let Some(s) = sample {
            app.load_sample(&s);
        }
        app
    }

    // ------------------------------------------------------------ document state

    fn set_doc(&mut self, doc: Document, path: Option<PathBuf>) {
        self.doc = doc.clone();
        self.committed = doc.clone();
        self.saved = doc;
        self.undo.clear();
        self.redo.clear();
        self.path = path;
        self.sel = Sel::None;
        self.sketch = None;
        self.animate = None;
        self.rebuild();
        self.frame_pending = true;
    }

    pub fn dirty(&self) -> bool {
        self.doc != self.saved
    }

    fn title(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled".into());
        format!("{}{} - FormForge", name, if self.dirty() { " *" } else { "" })
    }

    pub fn rebuild(&mut self) {
        if self.model_doc.as_ref() != Some(&self.doc) {
            self.model = self.replayer.run(&self.doc);
            self.model_doc = Some(self.doc.clone());
        }
    }

    /// Records an undo step when the document changed and nothing is mid-edit.
    fn commit(&mut self, ctx: &egui::Context) {
        if self.doc == self.committed {
            return;
        }
        // a Copilot answer is applied over several frames: it becomes one step when it ends
        let busy = self.copilot.busy || self.animate.is_some() || self.motion.playing.is_some() || ctx.input(|i| i.pointer.any_down()) || ctx.memory(|m| m.focused().is_some());
        if busy {
            return;
        }
        self.commit_now();
    }

    /// Records an undo step now if the document changed.
    fn commit_now(&mut self) {
        if self.doc == self.committed {
            return;
        }
        let prev = std::mem::replace(&mut self.committed, self.doc.clone());
        self.undo.push(prev);
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self) {
        if self.doc != self.committed {
            // an edit in progress: undo goes back to the last step
            let cur = std::mem::replace(&mut self.doc, self.committed.clone());
            self.redo.push(cur);
        } else if let Some(prev) = self.undo.pop() {
            let cur = std::mem::replace(&mut self.doc, prev);
            self.redo.push(cur);
            self.committed = self.doc.clone();
        } else {
            self.status = "Nothing to undo.".into();
            return;
        }
        self.after_history();
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let cur = std::mem::replace(&mut self.doc, next);
            self.undo.push(cur);
            self.committed = self.doc.clone();
            self.after_history();
        } else {
            self.status = "Nothing to redo.".into();
        }
    }

    fn after_history(&mut self) {
        if let Some(se) = &self.sketch {
            if self.doc.sketch_mut(se.id).is_none() {
                self.sketch = None;
            } else if let Some(se) = &mut self.sketch {
                se.clear_selection();
            }
        }
        self.sel = match self.sel {
            Sel::Feature(f) if self.doc.feature(f).is_none() => Sel::None,
            Sel::Joint(j) if !self.doc.joints.iter().any(|x| x.id == j) => Sel::None,
            s => s,
        };
    }

    // ------------------------------------------------------------ files

    fn request(&mut self, p: Pending) {
        if self.dirty() {
            self.pending = Some(p);
        } else {
            self.run_pending(p);
        }
    }

    fn run_pending(&mut self, p: Pending) {
        match p {
            Pending::New => {
                self.set_doc(Document::default(), None);
                self.status = "New design.".into();
            }
            Pending::Open => {
                if let Some(path) = rfd::FileDialog::new().add_filter("FormForge design", &["formforge"]).pick_file() {
                    self.open_path(path);
                }
            }
            Pending::Sample(s) => self.load_sample(s),
            Pending::Arm => self.open_generated_arm(),
            Pending::Quit => self.quit_ok = true,
        }
    }

    pub fn open_path(&mut self, path: PathBuf) {
        match Document::load(&path) {
            Ok(d) => {
                self.status = format!("Opened {}.", path.display());
                self.set_doc(d, Some(path));
            }
            Err(e) => self.status = e,
        }
    }

    fn load_sample(&mut self, name: &str) {
        match crate::examples::sample(name) {
            Some(d) => {
                self.set_doc(d, None);
                // a sample isn't "unsaved work"
                self.saved = Document::default();
                self.saved = self.doc.clone();
                self.status = format!("Opened the {} sample.", name.replace('_', " "));
            }
            None => self.status = format!("There is no sample called {name}."),
        }
    }

    fn save(&mut self) -> bool {
        match self.path.clone() {
            Some(p) => self.save_to(p),
            None => self.save_as(),
        }
    }

    fn save_as(&mut self) -> bool {
        let Some(mut p) = rfd::FileDialog::new().add_filter("FormForge design", &["formforge"]).set_file_name("design.formforge").save_file() else { return false };
        if p.extension().is_none() {
            p.set_extension("formforge");
        }
        self.save_to(p)
    }

    fn save_to(&mut self, p: PathBuf) -> bool {
        match self.doc.save(&p) {
            Ok(()) => {
                self.saved = self.doc.clone();
                self.status = format!("Saved {}.", p.display());
                self.path = Some(p);
                true
            }
            Err(e) => {
                self.status = e;
                false
            }
        }
    }

    fn import_mesh(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("Mesh", &["stl", "obj"]).pick_file() {
            let id = self.doc.add(FeatureKind::Import { path: p.display().to_string(), scale: "1".into() });
            self.sel = Sel::Feature(id);
            self.status = format!("Imported {}.", p.display());
            self.frame_pending = true;
        }
    }

    /// The visible bodies (posed), merged; each body is one OBJ object.
    pub fn export_geo(&self, only: Option<BodyId>) -> Geo {
        let pose = model::pose(&self.doc);
        let mut all = Geo::default();
        for (k, b) in self.model.bodies.iter().enumerate() {
            if only.is_some_and(|o| o != b.id) || (only.is_none() && !self.visible(b.id)) {
                continue;
            }
            let mut g = (*b.geo).clone();
            if let Some(m) = pose.get(&b.id) {
                g.transform(*m);
            }
            let n = g.points.len();
            g.attrs.clear();
            let _ = g.set_attr("piece", crate::geo::AttrData::Float(vec![k as f32; n]));
            all.merge(&g);
        }
        all
    }

    fn export(&mut self, stl: bool) {
        let only = match self.sel {
            Sel::Body(b) => Some(b),
            _ => None,
        };
        let g = self.export_geo(only);
        if g.prims.is_empty() {
            self.status = "Nothing to export: there are no visible bodies.".into();
            return;
        }
        let (ext, label) = if stl { ("stl", "STL mesh") } else { ("obj", "OBJ mesh") };
        let stem = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "design".into());
        let Some(mut p) = rfd::FileDialog::new().add_filter(label, &[ext]).set_file_name(format!("{stem}.{ext}")).save_file() else { return };
        if p.extension().is_none() {
            p.set_extension(ext);
        }
        let r = if stl {
            crate::io::write_atomic(&p, &crate::io::export_stl(&g)).map_err(|e| e.to_string())
        } else {
            crate::io::write_obj(&p, &g)
        };
        self.status = match r {
            Ok(()) => format!("Exported {} ({} triangles){}.", p.display(), g.triangles().len(), if only.is_some() { ", selected body only" } else { "" }),
            Err(e) => format!("Export failed: {e}"),
        };
    }

    // ------------------------------------------------------------ helpers

    pub fn visible(&self, b: BodyId) -> bool {
        self.doc.appearance.get(&b).is_none_or(|a| a.visible)
    }

    pub fn selected_body(&self) -> Option<BodyId> {
        match self.sel {
            Sel::Body(b) => Some(b),
            _ => None,
        }
    }

    fn body_or_last(&self) -> Option<BodyId> {
        self.selected_body().or_else(|| self.model.bodies.last().map(|b| b.id))
    }

    /// Selects the feature with this name (the --select startup option).
    pub fn select_feature_named(&mut self, name: &str) {
        if let Some(f) = self.doc.features.iter().find(|f| f.name.eq_ignore_ascii_case(name)) {
            self.sel = Sel::Feature(f.id);
        }
    }

    pub(super) fn select_new_feature(&mut self, id: FeatureId, msg: &str) {
        self.select_new(id, msg);
    }

    fn select_new(&mut self, id: FeatureId, msg: &str) {
        self.sel = Sel::Feature(id);
        self.status = msg.into();
    }

    // ------------------------------------------------------------ creating features

    pub fn create_sketch(&mut self, plane: PlaneKind) {
        let id = self.doc.add(FeatureKind::Sketch(Sketch::new(plane)));
        self.edit_sketch(id);
        self.status = format!("Sketching on the {} plane. Pick a tool (Line, Rectangle, Circle, Arc) and click in the view; Finish Sketch when done.", plane.label());
    }

    pub fn edit_sketch(&mut self, id: FeatureId) {
        let Some(f) = self.doc.feature(id) else { return };
        let FeatureKind::Sketch(sk) = &f.kind else { return };
        let n = sk.plane.frame().2;
        self.cam.look_along(-Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32));
        self.sketch = Some(SketchEdit::new(id));
        self.sel = Sel::Feature(id);
        // keep the sketch's own features visible: roll back to just after it
        if let Some(i) = self.doc.index_of(id) {
            if self.doc.active_len() <= i {
                self.doc.marker = Some(i + 1);
            }
        }
    }

    pub fn finish_sketch(&mut self) {
        if let Some(se) = self.sketch.take() {
            self.sel = Sel::Feature(se.id);
            let profiles = self.model.sketches.get(&se.id).map(|s| s.profiles.len()).unwrap_or(0);
            self.status = match profiles {
                0 => "Sketch finished. It has no closed profile yet, so it can't be extruded.".into(),
                1 => "Sketch finished: 1 profile. Click Extrude or Revolve to make it solid.".into(),
                n => format!("Sketch finished: {n} profiles. Click Extrude or Revolve to make it solid."),
            };
        }
    }

    /// The sketch an Extrude / Revolve should use.
    fn sketch_for_solid(&mut self) -> Option<FeatureId> {
        if let Some(se) = &self.sketch {
            let id = se.id;
            self.finish_sketch();
            return Some(id);
        }
        if let Sel::Feature(f) = self.sel {
            if matches!(self.doc.feature(f).map(|x| &x.kind), Some(FeatureKind::Sketch(_))) {
                return Some(f);
            }
        }
        let n = self.doc.active_len();
        self.doc.features[..n].iter().rev().find(|f| matches!(f.kind, FeatureKind::Sketch(_))).map(|f| f.id)
    }

    pub fn extrude(&mut self) {
        let Some(s) = self.sketch_for_solid() else {
            self.status = "Extrude needs a sketch with a closed profile. Click Create Sketch first.".into();
            return;
        };
        let id = self.doc.add(FeatureKind::Extrude { sketch: s, profiles: None, distance: "10".into(), direction: ExtrudeDir::OneSide, op: BodyOp::NewBody, target: None, edges: Default::default() });
        self.select_new(id, "Extrude added. Set the distance and operation on the right.");
    }

    pub fn revolve(&mut self) {
        let Some(s) = self.sketch_for_solid() else {
            self.status = "Revolve needs a sketch with a closed profile. Click Create Sketch first.".into();
            return;
        };
        let id = self.doc.add(FeatureKind::Revolve { sketch: s, profiles: None, axis: RevolveAxis::SketchU, angle: "360".into(), op: BodyOp::NewBody, target: None });
        self.select_new(id, "Revolve added. Pick the axis and angle on the right.");
    }

    pub fn add_feature(&mut self, kind: FeatureKind, msg: &str) {
        let id = self.doc.add(kind);
        self.select_new(id, msg);
    }

    pub fn add_primitive(&mut self, which: &str) {
        let z = model::s3([0.0; 3]);
        let kind = match which {
            "Box" => FeatureKind::Box { size: model::s3([40.0, 20.0, 30.0]), position: z, op: BodyOp::NewBody, target: None, edges: Default::default() },
            "Cylinder" => FeatureKind::Cylinder { radius: "15".into(), height: "30".into(), axis: Axis::Y, position: z, op: BodyOp::NewBody, target: None },
            "Sphere" => FeatureKind::Sphere { radius: "15".into(), position: model::s3([0.0, 15.0, 0.0]), op: BodyOp::NewBody, target: None },
            _ => FeatureKind::Torus { major: "20".into(), minor: "5".into(), axis: Axis::Y, position: model::s3([0.0, 5.0, 0.0]), op: BodyOp::NewBody, target: None },
        };
        self.add_feature(kind, &format!("{which} added. Edit its size, position and operation on the right."));
        self.frame_pending = self.model.bodies.is_empty();
    }

    pub fn add_robot_part(&mut self, which: &str) {
        let z = model::s3([0.0; 3]);
        let kind = match which {
            "Gear" => FeatureKind::Gear { module: "1.5".into(), teeth: "24".into(), thickness: "6".into(), bore: "5".into(), pressure: "20".into(), plane: PlaneKind::XZ, position: z, op: BodyOp::NewBody, target: None },
            "ServoMount" => FeatureKind::ServoMount { servo: "MG996R".into(), thickness: "3".into(), margin: "5".into(), plane: PlaneKind::XZ, position: z, op: BodyOp::NewBody, target: None },
            _ => FeatureKind::RobotLink { length: "100".into(), width: "24".into(), thickness: "5".into(), hole: "6.2".into(), lightening: "2".into(), plane: PlaneKind::XZ, position: z, op: BodyOp::NewBody, target: None },
        };
        self.add_feature(kind, "Robot part added. Its sizes are on the right; values can use parameters.");
        self.frame_pending = self.model.bodies.is_empty();
    }

    pub fn modify(&mut self, which: &str) {
        let Some(b) = self.body_or_last() else {
            self.status = format!("{which} needs a body. Create one first.");
            return;
        };
        let kind = match which {
            "Move" => FeatureKind::Move { bodies: vec![b], translate: model::s3([20.0, 0.0, 0.0]), axis: Axis::Y, angle: "0".into(), copy: false },
            "Pattern" => FeatureKind::Pattern { body: b, kind: PatternKind::Linear { axis: Axis::X, spacing: "30".into() }, count: "3".into(), join: false },
            "Mirror" => FeatureKind::Mirror { body: b, plane: PlaneKind::YZ, join: false },
            "Shell" => FeatureKind::Shell { target: b, thickness: "2".into(), open_top: true, open_bottom: false },
            "Rib" => {
                // a fin on top: a line 10 mm above the body on the front plane, filled down to it
                let (lo, hi) = self.model.body(b).and_then(|x| x.geo.bounds()).unwrap_or((glam::Vec3::ZERO, glam::Vec3::splat(20.0)));
                let r = |v: f32| format!("{}", (v * 10.0).round() / 10.0);
                let (x0, x1) = (lo.x + (hi.x - lo.x) * 0.1, hi.x - (hi.x - lo.x) * 0.1);
                let (y, z) = (hi.y + 10.0, (lo.z + hi.z) * 0.5);
                FeatureKind::Rib { start: [r(x0), r(y), r(z)], end: [r(x1), r(y), r(z)], plane: PlaneKind::XY, thickness: "3".into(), flip: true, target: Some(b) }
            }
            _ => FeatureKind::Combine { target: b, tools: vec![], op: BodyOp::Join, keep_tools: false },
        };
        let msg = match which {
            "Combine" => "Combine added. Tick the tool bodies on the right.",
            "Shell" => "Shell added: the body is hollow with a 2 mm wall and an open top. Adjust it on the right.",
            "Rib" => "Rib added on top of the body. Move its line and pick the side on the right.",
            _ => "Added. Adjust it on the right.",
        };
        self.add_feature(kind, msg);
    }

    pub fn add_joint(&mut self) {
        let Some(child) = self.selected_body() else {
            self.status = "Select the body that should move (click it in the view or the browser), then click Joint.".into();
            return;
        };
        let origin = self
            .model
            .body(child)
            .and_then(|b| b.geo.bounds())
            .map(|(a, b)| {
                let c = (a + b) * 0.5;
                [c.x as f64, a.y as f64, c.z as f64]
            })
            .unwrap_or([0.0; 3]);
        let id = self.doc.new_id();
        let n = self.doc.joints.len() + 1;
        self.doc.joints.push(Joint { id, name: format!("Joint{n}"), kind: JointKind::Revolute, parent: None, child, origin, axis: Axis::Y, value: 0.0, min: -180.0, max: 180.0 });
        self.sel = Sel::Joint(id);
        self.status = "Joint added. Pick its parent, origin and axis on the right, then drag its value to move the part.".into();
    }

    pub fn delete_selection(&mut self) {
        match self.sel {
            Sel::Feature(f) => {
                if self.sketch.as_ref().is_some_and(|s| s.id == f) {
                    self.sketch = None;
                }
                let deps = self.doc.dependents(f).len();
                self.doc.delete(f);
                self.sel = Sel::None;
                self.status = if deps > 0 { format!("Deleted the feature and {deps} feature(s) built from it.") } else { "Deleted.".into() };
            }
            Sel::Joint(j) => {
                self.doc.joints.retain(|x| x.id != j);
                self.sel = Sel::None;
            }
            Sel::Body(b) => {
                let from = b / 100;
                if let Some(f) = self.doc.feature(from) {
                    self.status = format!("A body is deleted by deleting the feature that made it ({}). Select it in the timeline.", f.name);
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ joints

    fn tick_animation(&mut self, ctx: &egui::Context) {
        let Some(t0) = self.animate else { return };
        if self.doc.joints.is_empty() {
            self.animate = None;
            return;
        }
        if self.animate_base.len() != self.doc.joints.len() {
            self.animate_base = self.doc.joints.iter().map(|j| j.value).collect();
        }
        let t = ctx.input(|i| i.time) - t0;
        for (k, j) in self.doc.joints.iter_mut().enumerate() {
            let mid = (j.min + j.max) / 2.0;
            let amp = (j.max - j.min) / 2.0 * 0.8;
            j.value = mid + amp * (t * 0.8 + k as f64 * 1.3).sin();
        }
        ctx.request_repaint();
    }

    pub fn toggle_animation(&mut self, ctx: &egui::Context) {
        if self.animate.is_some() {
            self.animate = None;
            // put the joints back where they were
            for (j, v) in self.doc.joints.iter_mut().zip(self.animate_base.drain(..)) {
                j.value = v;
            }
        } else {
            self.animate_base = self.doc.joints.iter().map(|j| j.value).collect();
            self.animate = Some(ctx.input(|i| i.time));
        }
    }

    // ------------------------------------------------------------ frame

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.wants_keyboard_input();
        let cmd = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        if cmd(Key::Z) {
            self.undo();
        }
        if cmd(Key::Y) || ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)) {
            self.redo();
        }
        if cmd(Key::S) {
            self.save();
        }
        if cmd(Key::O) {
            self.request(Pending::Open);
        }
        if cmd(Key::N) {
            self.request(Pending::New);
        }
        if cmd(Key::K) {
            self.toggle_copilot();
        }
        if typing {
            return;
        }
        if self.sketch.is_some() {
            return; // the sketch editor reads its own keys
        }
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k) && i.modifiers.is_none());
        if pressed(Key::Delete) {
            self.delete_selection();
        }
        if pressed(Key::E) {
            self.extrude();
        }
        if pressed(Key::Escape) {
            self.sel = Sel::None;
        }
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(p) = self.pending.clone() else { return };
        let mut close = false;
        egui::Window::new("Unsaved changes").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
            ui.label("This design has changes that are not saved.");
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    if self.save() {
                        close = true;
                        self.run_pending(p.clone());
                    }
                }
                if ui.button("Discard changes").clicked() {
                    close = true;
                    self.saved = self.doc.clone();
                    self.run_pending(p.clone());
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if close {
            self.pending = None;
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // closing the window with unsaved work asks first
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit_ok && self.dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }
        if self.quit_ok {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if ctx.input(|i| i.viewport().close_requested()) && (self.quit_ok || !self.dirty()) {
            self.end_autosave();
        }
        self.poll_copilot();
        self.poll_views();
        self.poll_slicer(ctx);
        self.tick_printer(ctx);
        self.tick_camera(ctx);
        if !self.views_drops(ctx) {
            self.copilot_drops(ctx);
        }
        self.run_pending_copilot();
        self.tick_animation(ctx);
        self.tick_motion(ctx);
        self.shortcuts(ctx);
        self.rebuild();

        self.menu_bar(ctx);
        self.ribbon(ctx);
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&self.status).color(ui.visuals().text_color()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.printer_badge(ui));
            });
        });
        self.timeline(ctx);
        self.copilot_panel(ctx);
        egui::SidePanel::left("browser").default_width(230.0).resizable(true).show(ctx, |ui| self.browser(ui));
        egui::SidePanel::right("props").default_width(300.0).resizable(true).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.properties(ui));
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| self.viewport_ui(ui));
        self.confirm_window(ctx);
        self.versions_window(ctx);
        self.library_window(ctx);
        self.hardware_window(ctx);
        self.views_window(ctx);
        self.print_window(ctx);
        self.plate_window(ctx);
        self.printer_window(ctx);
        self.camera_window(ctx);
        self.motion_window(ctx);
        self.arm_window(ctx);
        self.bom_window(ctx);
        self.mcp_window(ctx);
        self.tick_mcp(ctx);
        self.recovery_window(ctx);

        if let Some(se) = &mut self.sketch {
            let id = se.id;
            let vars = self.model.vars.clone();
            if let Some(sk) = self.doc.sketch_mut(id) {
                se.solve_if_changed(sk, &vars);
            }
        }
        self.rebuild();
        self.commit(ctx);
        self.tick_autosave(ctx);
        let title = self.title();
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }
}
