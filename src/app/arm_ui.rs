//! The Arm Generator & IK window: generate a parametric arm with a servo torque check, and
//! solve a joint chain so its tip reaches a target point.

use super::{App, Pending};
use crate::ik::{self, ArmSpec, JointLoad};
use crate::model::BodyId;
use eframe::egui::{self, Color32, RichText};
use glam::Vec3;

pub struct ArmState {
    pub open: bool,
    spec: ArmSpec,
    links_text: String,
    loads: Vec<JointLoad>,
    error: Option<String>,
    /// A generated design waiting for the unsaved-changes check.
    pub ready: Option<crate::model::Document>,
    end: Option<BodyId>,
    target: [f32; 3],
    follow: bool,
    last: Option<String>,
}

impl Default for ArmState {
    fn default() -> Self {
        ArmState { open: false, spec: ArmSpec::default(), links_text: "120, 100".into(), loads: vec![], error: None, ready: None, end: None, target: [150.0, 120.0, 0.0], follow: false, last: None }
    }
}

impl App {
    fn arm_spec(&self) -> Result<ArmSpec, String> {
        let links: Result<Vec<f64>, _> = self.arm.links_text.split([',', ' ', ';']).filter(|s| !s.trim().is_empty()).map(|s| s.trim().parse::<f64>()).collect();
        let links = links.map_err(|_| "link lengths: numbers in mm, separated by commas".to_string())?;
        Ok(ArmSpec { links, ..self.arm.spec.clone() })
    }

    /// Builds the arm in a scratch document and checks the servo torque.
    fn check_arm(&mut self) -> Option<crate::model::Document> {
        let spec = match self.arm_spec() {
            Ok(s) => s,
            Err(e) => {
                self.arm.error = Some(e);
                return None;
            }
        };
        match ik::generate(&spec) {
            Ok(d) => {
                let m = crate::model::replay(&d);
                self.arm.loads = ik::torque_check(&spec, &d, &m);
                self.arm.error = m.errors.values().next().cloned();
                Some(d)
            }
            Err(e) => {
                self.arm.error = Some(e);
                self.arm.loads.clear();
                None
            }
        }
    }

    /// Runs the IK solve for the current target and applies it (one undo step).
    fn solve_ik(&mut self) {
        let Some(end) = self.arm.end else { return };
        let Some(tip) = crate::motion::tip(&self.doc, &self.model, end) else { return };
        let target = Vec3::from(self.arm.target);
        let r = ik::solve(&self.doc, end, tip, target, 0.1, 200);
        for (k, v) in &r.values {
            self.doc.joints[*k].value = *v;
        }
        self.arm.last = Some(if r.error <= 0.1 { format!("Reached in {} passes.", r.iterations) } else { format!("Out of reach: the tip stops {:.1} mm short.", r.error) });
    }

    pub(super) fn arm_window(&mut self, ctx: &egui::Context) {
        if !self.arm.open {
            return;
        }
        let mut open = true;
        let mut check = false;
        let mut create = false;
        let mut solve = false;
        egui::Window::new("Arm Generator & IK").open(&mut open).default_width(400.0).default_pos([ctx.screen_rect().right() - 740.0, 140.0]).show(ctx, |ui| {
            ui.label(RichText::new("Generate an arm").strong());
            egui::Grid::new("armgen").num_columns(2).show(ui, |ui| {
                ui.label("Link lengths (mm)");
                ui.text_edit_singleline(&mut self.arm.links_text).on_hover_text("Pivot to pivot, shoulder first, e.g. 120, 100, 60 (1 to 5 links)");
                ui.end_row();
                ui.label("Link width / thickness");
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut self.arm.spec.width).range(8.0..=80.0).suffix(" mm"));
                    ui.add(egui::DragValue::new(&mut self.arm.spec.thickness).range(2.0..=20.0).suffix(" mm"));
                });
                ui.end_row();
                ui.label("Shoulder height");
                ui.add(egui::DragValue::new(&mut self.arm.spec.shoulder).range(40.0..=400.0).suffix(" mm"));
                ui.end_row();
                ui.label("Payload");
                ui.add(egui::DragValue::new(&mut self.arm.spec.payload).range(0.0..=5000.0).suffix(" g"));
                ui.end_row();
                ui.label("Servo");
                egui::ComboBox::from_id_salt("armservo").selected_text(self.arm.spec.servo.clone()).show_ui(ui, |ui| {
                    for (name, stall, g) in ik::SERVOS {
                        ui.selectable_value(&mut self.arm.spec.servo, name.to_string(), format!("{name}  ({stall} kg cm, {g} g)"));
                    }
                });
                ui.end_row();
            });
            ui.horizontal(|ui| {
                check = ui.button("Check torque").clicked();
                create = ui.button("Create arm").on_hover_text("Replace the current design with the generated arm (asks to save first)").clicked();
            });
            if let Some(e) = &self.arm.error {
                ui.colored_label(Color32::from_rgb(240, 90, 90), e);
            }
            if !self.arm.loads.is_empty() {
                egui::Grid::new("armloads").num_columns(4).striped(true).show(ui, |ui| {
                    for h in ["Joint", "Holding", "Servo", ""] {
                        ui.label(RichText::new(h).weak());
                    }
                    ui.end_row();
                    for l in &self.arm.loads {
                        ui.label(&l.joint);
                        ui.label(format!("{:.2} kg cm", l.torque));
                        ui.label(format!("{:.1} kg cm ({:.1}x)", l.stall, l.margin()));
                        let c = match l.verdict() {
                            "ok" => Color32::from_rgb(120, 220, 120),
                            "too weak" => Color32::from_rgb(240, 90, 90),
                            _ => Color32::from_rgb(240, 190, 80),
                        };
                        ui.colored_label(c, l.verdict());
                        ui.end_row();
                    }
                });
                ui.label(RichText::new("Arm straight out: links in PLA, a servo at each later joint, the payload at the tip.").weak());
            }

            ui.separator();
            ui.label(RichText::new("Reach a point (inverse kinematics)").strong());
            let movers: Vec<BodyId> = self.doc.joints.iter().map(|j| j.child).collect();
            if movers.is_empty() {
                ui.label("This design has no joints. Create an arm above, or add joints first.");
                return;
            }
            if self.arm.end.is_none_or(|e| !movers.contains(&e)) {
                self.arm.end = movers.iter().copied().find(|b| !self.doc.joints.iter().any(|j| j.parent == Some(*b))).or(movers.first().copied());
            }
            ui.horizontal(|ui| {
                ui.label("Tip of");
                let name = |id: BodyId| self.doc.appearance.get(&id).and_then(|a| a.name.clone()).or_else(|| self.model.body(id).map(|b| b.name.clone())).unwrap_or_default();
                let mut end = self.arm.end;
                egui::ComboBox::from_id_salt("ikend").selected_text(end.map(name).unwrap_or_default()).show_ui(ui, |ui| {
                    for b in &movers {
                        ui.selectable_value(&mut end, Some(*b), name(*b));
                    }
                });
                self.arm.end = end;
            });
            let mut moved = false;
            ui.horizontal(|ui| {
                ui.label("Target X Y Z");
                for v in &mut self.arm.target {
                    moved |= ui.add(egui::DragValue::new(v).speed(1.0).suffix(" mm")).changed();
                }
            });
            ui.horizontal(|ui| {
                solve = ui.button("Solve").clicked();
                ui.checkbox(&mut self.arm.follow, "Follow the target").on_hover_text("Solve again whenever the target changes");
            });
            solve |= moved && self.arm.follow;
            if let Some(l) = &self.arm.last {
                ui.label(l);
            }
        });
        if !open {
            self.arm.open = false;
        }
        if check {
            self.check_arm();
        }
        if create {
            if let Some(d) = self.check_arm() {
                self.arm.ready = Some(d);
                self.request(Pending::Arm);
            }
        }
        if solve {
            self.solve_ik();
        }
    }

    /// Opens the generated arm (after the unsaved-changes check).
    pub(super) fn open_generated_arm(&mut self) {
        if let Some(d) = self.arm.ready.take() {
            self.set_doc(d, None);
            self.status = "Generated a robot arm: drag the joints in Motion Study or solve a target in Arm Generator & IK.".into();
        }
    }
}
