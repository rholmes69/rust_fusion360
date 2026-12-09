//! Menu bar, ribbon, browser tree, timeline and the properties panel.

use super::{App, Pending, Sel};
use crate::expr::{self, Vars};
use crate::model::{self, Axis, BodyId, BodyOp, ExtrudeDir, FeatureId, FeatureKind, JointKind, Param, PatternKind, RevolveAxis, MATERIALS};
use crate::sketch::{Entity, PlaneKind};
use eframe::egui::{self, Color32, RichText};

fn err_color() -> Color32 {
    crate::theme::ink(240, 110, 100)
}

/// A text field for an expression, with its value (or error) next to it.
fn expr_edit(ui: &mut egui::Ui, v: &mut String, vars: &Vars) -> egui::Response {
    let ok = expr::eval(v, vars);
    let r = ui.add(egui::TextEdit::singleline(v).desired_width(90.0).text_color_opt(ok.is_err().then_some(err_color())));
    match ok {
        Ok(x) if v.trim() != expr::fmt(x) => {
            ui.label(RichText::new(format!("= {}", expr::fmt(x))).weak());
        }
        Err(e) => {
            ui.label(RichText::new("?").color(err_color())).on_hover_text(e);
        }
        _ => {}
    }
    r
}

fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.add_sized([86.0, 18.0], egui::Label::new(label).truncate());
        add(ui);
    });
}

fn xyz(ui: &mut egui::Ui, label: &str, v: &mut [String; 3], vars: &Vars) {
    for (i, a) in ["X", "Y", "Z"].iter().enumerate() {
        row(ui, &format!("{label} {a}"), |ui| {
            expr_edit(ui, &mut v[i], vars);
        });
    }
}

fn plane_combo(ui: &mut egui::Ui, salt: &str, p: &mut PlaneKind) {
    egui::ComboBox::from_id_salt(salt).selected_text(p.label()).show_ui(ui, |ui| {
        for k in PlaneKind::ALL {
            ui.selectable_value(p, k, k.label());
        }
    });
}

fn axis_combo(ui: &mut egui::Ui, salt: &str, a: &mut Axis) {
    egui::ComboBox::from_id_salt(salt).selected_text(a.label()).width(50.0).show_ui(ui, |ui| {
        for k in Axis::ALL {
            ui.selectable_value(a, k, k.label());
        }
    });
}

fn body_combo(ui: &mut egui::Ui, salt: &str, v: &mut BodyId, bodies: &[(BodyId, String)]) {
    let cur = bodies.iter().find(|b| b.0 == *v).map(|b| b.1.clone()).unwrap_or_else(|| "(missing body)".into());
    egui::ComboBox::from_id_salt(salt).selected_text(cur).show_ui(ui, |ui| {
        for (id, n) in bodies {
            ui.selectable_value(v, *id, n);
        }
    });
}

fn op_edit(ui: &mut egui::Ui, salt: &str, op: &mut BodyOp, target: &mut Option<BodyId>, bodies: &[(BodyId, String)]) {
    row(ui, "Operation", |ui| {
        egui::ComboBox::from_id_salt(format!("{salt}op")).selected_text(op.label()).show_ui(ui, |ui| {
            for o in BodyOp::ALL {
                ui.selectable_value(op, o, o.label());
            }
        });
    });
    if *op != BodyOp::NewBody {
        let auto = match op {
            BodyOp::Cut => "Automatic (every body it touches)",
            _ => "Automatic (the last body)",
        };
        let cur = target.and_then(|t| bodies.iter().find(|b| b.0 == t)).map(|b| b.1.clone()).unwrap_or_else(|| auto.into());
        row(ui, "Target body", |ui| {
            egui::ComboBox::from_id_salt(format!("{salt}tg")).selected_text(cur).show_ui(ui, |ui| {
                ui.selectable_value(target, None, auto);
                for (id, n) in bodies {
                    ui.selectable_value(target, Some(*id), n);
                }
            });
        });
    }
}

/// Fillet / chamfer settings of an extrude or a box.
fn edges_edit(ui: &mut egui::Ui, salt: &str, e: &mut model::Edges, vars: &Vars) {
    let style = |ui: &mut egui::Ui, id: &str, chamfer: &mut bool| {
        egui::ComboBox::from_id_salt(format!("{salt}{id}")).width(80.0).selected_text(if *chamfer { "Chamfer" } else { "Fillet" }).show_ui(ui, |ui| {
            ui.selectable_value(chamfer, false, "Fillet");
            ui.selectable_value(chamfer, true, "Chamfer");
        });
    };
    let open = !e.is_default();
    egui::CollapsingHeader::new("Fillet / chamfer").id_salt(format!("{salt}edges")).default_open(open).show(ui, |ui| {
        row(ui, "Corners", |ui| {
            style(ui, "c", &mut e.corner_chamfer);
            expr_edit(ui, &mut e.corner, vars).on_hover_text("Rounds or bevels the edges that run along the height (0 = sharp)");
        });
        row(ui, "Face edges", |ui| {
            style(ui, "e", &mut e.edge_chamfer);
            expr_edit(ui, &mut e.edge, vars).on_hover_text("Rounds or bevels the edges around the top and/or bottom face (0 = sharp)");
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut e.top, "Top face");
            ui.checkbox(&mut e.bottom, "Bottom face");
        });
    });
}

fn kind_short(k: &FeatureKind) -> &'static str {
    match k {
        FeatureKind::Sketch(_) => "SK",
        FeatureKind::Extrude { .. } => "EX",
        FeatureKind::Revolve { .. } => "RV",
        FeatureKind::Box { .. } | FeatureKind::Cylinder { .. } | FeatureKind::Sphere { .. } | FeatureKind::Torus { .. } => "PR",
        FeatureKind::Gear { .. } | FeatureKind::ServoMount { .. } | FeatureKind::RobotLink { .. } => "RB",
        FeatureKind::Move { .. } => "MV",
        FeatureKind::Pattern { .. } => "PT",
        FeatureKind::Mirror { .. } => "MI",
        FeatureKind::Combine { .. } => "CB",
        FeatureKind::Import { .. } => "IM",
        FeatureKind::Component { .. } => "CP",
        FeatureKind::Hardware { .. } => "HW",
        FeatureKind::ScrewHole { .. } => "SH",
        FeatureKind::Shell { .. } => "SL",
        FeatureKind::Rib { .. } => "RI",
        FeatureKind::PrintFeature { .. } => "PF",
        FeatureKind::Split { .. } => "SP",
    }
}

fn kind_color(k: &FeatureKind) -> Color32 {
    match k {
        FeatureKind::Sketch(_) => crate::theme::ink(120, 180, 250),
        FeatureKind::Extrude { .. } | FeatureKind::Revolve { .. } => crate::theme::ink(250, 170, 80),
        FeatureKind::Gear { .. } | FeatureKind::ServoMount { .. } | FeatureKind::RobotLink { .. } => crate::theme::ink(130, 220, 150),
        FeatureKind::Hardware { .. } | FeatureKind::ScrewHole { .. } | FeatureKind::PrintFeature { .. } => crate::theme::ink(240, 200, 110),
        FeatureKind::Split { .. } => crate::theme::ink(200, 150, 240),
        FeatureKind::Move { .. } | FeatureKind::Pattern { .. } | FeatureKind::Mirror { .. } | FeatureKind::Combine { .. } => crate::theme::ink(200, 150, 240),
        _ => crate::theme::ink(220, 220, 220),
    }
}

impl App {
    fn body_list(&self) -> Vec<(BodyId, String)> {
        self.model.bodies.iter().map(|b| (b.id, b.name.clone())).collect()
    }

    pub(super) fn menu_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("New          Ctrl+N").clicked() {
                        ui.close_menu();
                        self.request(Pending::New);
                    }
                    if ui.button("Open...      Ctrl+O").clicked() {
                        ui.close_menu();
                        self.request(Pending::Open);
                    }
                    if ui.button("Save         Ctrl+S").clicked() {
                        ui.close_menu();
                        self.save();
                    }
                    if ui.button("Save As...").clicked() {
                        ui.close_menu();
                        self.save_as();
                    }
                    if ui.button("Versions...").on_hover_text("Named snapshots of this design, compare and restore").clicked() {
                        ui.close_menu();
                        self.files.show_versions = true;
                    }
                    if ui.button("Part library...").on_hover_text("Save designs or bodies as reusable parts and insert them").clicked() {
                        ui.close_menu();
                        self.open_library();
                    }
                    if ui.button("Agent access (MCP)...").on_hover_text("Let AI agents read and edit this design through the Model Context Protocol").clicked() {
                        ui.close_menu();
                        self.mcp.open = true;
                    }
                    ui.separator();
                    if ui.button("Import STL / OBJ...").clicked() {
                        ui.close_menu();
                        self.import_mesh();
                    }
                    if ui.button("Export STL...").on_hover_text("The selected body, or every visible body, as posed by the joints").clicked() {
                        ui.close_menu();
                        self.export(true);
                    }
                    if ui.button("Export OBJ...").on_hover_text("One object per body, with colours").clicked() {
                        ui.close_menu();
                        self.export(false);
                    }
                    if ui.button("Export 3MF...").on_hover_text("For slicers: one object per body, with colours and materials").clicked() {
                        ui.close_menu();
                        self.export_3mf();
                    }
                    if ui.button("Export STL per body...").on_hover_text("One STL file per visible body, in a folder").clicked() {
                        ui.close_menu();
                        self.export_stl_per_body();
                    }
                    ui.separator();
                    ui.menu_button("Samples", |ui| {
                        for (key, label) in crate::examples::SAMPLES {
                            if ui.button(label).clicked() {
                                ui.close_menu();
                                self.request(Pending::Sample(key));
                            }
                        }
                    });
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        ui.close_menu();
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Edit", |ui| {
                    if ui.add_enabled(!self.undo.is_empty() || self.doc != self.committed, egui::Button::new("Undo   Ctrl+Z")).clicked() {
                        ui.close_menu();
                        self.undo();
                    }
                    if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo   Ctrl+Y")).clicked() {
                        ui.close_menu();
                        self.redo();
                    }
                    ui.separator();
                    if ui.button("Delete selected   Del").clicked() {
                        ui.close_menu();
                        self.delete_selection();
                    }
                    if ui.button("Parameters...").clicked() {
                        ui.close_menu();
                        self.sel = Sel::Params;
                    }
                });
                ui.menu_button("View", |ui| {
                    ui.checkbox(&mut self.show_edges, "Outline edges");
                    ui.checkbox(&mut self.show_wire, "Wireframe (W)");
                    ui.checkbox(&mut self.show_grid, "Grid (G)");
                    ui.checkbox(&mut self.show_sketches, "Sketches");
                    ui.menu_button("Theme", |ui| {
                        for (id, label) in crate::theme::THEMES {
                            if ui.radio(crate::theme::known(&self.copilot.settings.theme) == id, label).clicked() {
                                self.set_theme(ui.ctx(), id);
                                ui.close_menu();
                            }
                        }
                    });
                    ui.separator();
                    if ui.button(if self.copilot.open { "Hide AI Copilot (Ctrl+K)" } else { "AI Copilot (Ctrl+K)" }).clicked() {
                        self.toggle_copilot();
                        ui.close_menu();
                    }
                    if ui.button("Fit all (F)").clicked() {
                        ui.close_menu();
                        self.frame_pending = true;
                    }
                });
                ui.menu_button("Help", |ui| {
                    ui.label(RichText::new("FormForge").strong());
                    ui.label("Parametric CAD for robot parts.");
                    ui.separator();
                    ui.label("Mouse: left-drag orbit, Shift+left or middle-drag pan,");
                    ui.label("right-drag or wheel zoom, click a body to select it.");
                    ui.label("Keys: E extrude, F fit, H home, Del delete, Ctrl+Z / Ctrl+Y.");
                    ui.label("Sketch: S select, L line, R rectangle, C circle, A arc,");
                    ui.label("D dimension, Esc cancel / finish.");
                });
            });
        });
    }

    pub(super) fn ribbon(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("ribbon").frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin::symmetric(8, 6))).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.sketch.is_some() {
                    ui.label(RichText::new("SKETCH").strong().color(crate::theme::ink(255, 210, 90)));
                    ui.separator();
                    self.sketch_palette(ui);
                    return;
                }
                ui.label(RichText::new("DESIGN").strong().color(crate::theme::ink(120, 180, 250)));
                ui.separator();
                let group = |ui: &mut egui::Ui, title: &str, f: &mut dyn FnMut(&mut egui::Ui)| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).small().weak());
                        ui.horizontal(f);
                    });
                    ui.separator();
                };
                let mut act: Option<&'static str> = None;
                let mut print_part: Option<crate::printable::PrintPart> = None;
                let mut plane = self.new_sketch_plane;
                group(ui, "SKETCH", &mut |ui| {
                    if ui.button(RichText::new("Create Sketch").strong()).on_hover_text("Start a 2D sketch on the chosen plane").clicked() {
                        act = Some("sketch");
                    }
                    plane_combo(ui, "newplane", &mut plane);
                });
                self.new_sketch_plane = plane;
                group(ui, "CREATE", &mut |ui| {
                    for (k, tip) in [("Extrude", "Push a sketch profile into a solid (E)"), ("Revolve", "Spin a sketch profile around an axis")] {
                        if ui.button(k).on_hover_text(tip).clicked() {
                            act = Some(k);
                        }
                    }
                    for k in ["Box", "Cylinder", "Sphere", "Torus"] {
                        if ui.button(k).clicked() {
                            act = Some(k);
                        }
                    }
                });
                group(ui, "MODIFY", &mut |ui| {
                    for (k, tip) in [
                        ("Move", "Move, rotate or copy the selected body"),
                        ("Pattern", "Copies of the selected body in a row or circle"),
                        ("Mirror", "Mirror the selected body across a plane"),
                        ("Combine", "Join, cut or intersect bodies"),
                        ("Shell", "Hollow the selected body to a wall thickness, open top or bottom"),
                        ("Rib", "A thin stiffening wall from a line to the body"),
                    ] {
                        if ui.button(k).on_hover_text(tip).clicked() {
                            act = Some(k);
                        }
                    }
                });
                group(ui, "ROBOTICS", &mut |ui| {
                    for (k, label, tip) in [
                        ("Gear", "Spur Gear", "Involute spur gear from module and tooth count"),
                        ("ServoMount", "Servo Mount", "Mounting plate for SG90 / MG996R / DS3218 servos"),
                        ("RobotLink", "Robot Link", "Arm link with pivot holes"),
                    ] {
                        if ui.button(label).on_hover_text(tip).clicked() {
                            act = Some(k);
                        }
                    }
                    if ui.selectable_label(self.arm.open, "Arm Generator").on_hover_text("Generate a parametric arm with a servo torque check, and solve joint angles to reach a point").clicked() {
                        act = Some("Arm");
                    }
                });
                group(ui, "ASSEMBLE", &mut |ui| {
                    if ui.button("Joint").on_hover_text("Make the selected body turn or slide").clicked() {
                        act = Some("Joint");
                    }
                    let label = if self.animate.is_some() { "Stop" } else { "Animate" };
                    if ui.add_enabled(!self.doc.joints.is_empty(), egui::Button::new(label)).on_hover_text("Sweep every joint through its range").clicked() {
                        act = Some("Animate");
                    }
                    if ui.selectable_label(self.motion.open, "Motion Study").on_hover_text("Keyframe the joints, play the motion, find collisions and show the reach").clicked() {
                        act = Some("Motion");
                    }
                });
                // a group is only wrapped after it overflows: start a new row when this one is
                // nearly full, so INSERT and PRINT-READY are not cut off at the window edge
                if ui.max_rect().right() - ui.cursor().min.x < 240.0 {
                    ui.end_row();
                }
                group(ui, "INSERT", &mut |ui| {
                    if ui.button("Hardware").on_hover_text("Screws, nuts, washers, standoffs, bearings, shafts, servos and horns").clicked() {
                        act = Some("Hardware");
                    }
                    if ui.button("Screw Hole").on_hover_text("Clearance, tapped, counterbored or heat-set insert hole in the selected body").clicked() {
                        act = Some("ScrewHole");
                    }
                    if ui.button("Library").on_hover_text("Insert a saved part, or save this design as one").clicked() {
                        act = Some("Library");
                    }
                });
                group(ui, "PRINT-READY", &mut |ui| {
                    ui.menu_button("Print Features", |ui| {
                        for part in crate::printable::PrintPart::ALL {
                            if ui.button(part.label()).on_hover_text(part.help()).clicked() {
                                print_part = Some(part);
                                ui.close_menu();
                            }
                        }
                    }).response.on_hover_text("Insert boss, nut pocket, teardrop hole, snap-fit arm and print-in-place hinge");
                    if ui.button("Split").on_hover_text("Cut the selected body into pieces that fit the printer, with dowels, a dovetail or bolted ears").clicked() {
                        act = Some("Split");
                    }
                });
                if ui.button("Parameters").on_hover_text("Named values that drive dimensions").clicked() {
                    act = Some("Params");
                }
                ui.separator();
                if ui.selectable_label(self.bom.open, "BOM & Drawing").on_hover_text("Parts list with mass and print time; CSV, Markdown and SVG drawing export").clicked() {
                    self.bom.open = !self.bom.open;
                }
                if ui.selectable_label(self.print.open, "Print Check").on_hover_text("Thin walls, overhangs, bridges, bed fit and the best print orientation; 3MF export").clicked() {
                    self.print.open = !self.print.open;
                    self.print.highlight |= self.print.open;
                }
                if ui.selectable_label(self.plate.open, "Plate").on_hover_text("Lay the parts out on the printer's build plate; copies, more plates, 3MF per plate, slicing").clicked() {
                    self.plate.open = !self.plate.open;
                }
                if ui.selectable_label(self.printer.open, "Printer").on_hover_text("The printer on the local network: live status; on a Centauri Carbon 2 also pause, resume, stop and print history").clicked() {
                    self.printer.open = !self.printer.open;
                }
                if ui.selectable_label(self.camera.open, "Camera").on_hover_text("The Centauri Carbon 2's chamber camera, snapshots and the optional print check").clicked() {
                    self.camera.open = !self.camera.open;
                }
                if ui.selectable_label(self.views.open, "Pictures to Parts").on_hover_text("Turn 1-9 views of a robot or part into an editable parts list, then build it").clicked() {
                    self.views.open = !self.views.open;
                }
                if ui.selectable_label(self.copilot.open, "AI Copilot").on_hover_text("Build and edit by chatting with a local or cloud model (Ctrl+K)").clicked() {
                    act = Some("Copilot");
                }
                match act {
                    Some("Copilot") => self.toggle_copilot(),
                    Some("sketch") => self.create_sketch(self.new_sketch_plane),
                    Some("Extrude") => self.extrude(),
                    Some("Revolve") => self.revolve(),
                    Some(k @ ("Box" | "Cylinder" | "Sphere" | "Torus")) => self.add_primitive(k),
                    Some(k @ ("Move" | "Pattern" | "Mirror" | "Combine" | "Shell" | "Rib")) => self.modify(k),
                    Some(k @ ("Gear" | "ServoMount" | "RobotLink")) => self.add_robot_part(k),
                    Some("Joint") => self.add_joint(),
                    Some("Animate") => self.toggle_animation(ui.ctx()),
                    Some("Motion") => self.motion.open = !self.motion.open,
                    Some("Arm") => self.arm.open = !self.arm.open,
                    Some("Params") => self.sel = Sel::Params,
                    Some("Library") => self.open_library(),
                    Some("Hardware") => self.hw.open = true,
                    Some("ScrewHole") => self.add_screw_hole(),
                    Some("Split") => self.split_selected(),
                    _ => {}
                }
                if let Some(p) = print_part {
                    self.add_print_part(p);
                }
            });
        });
    }

    pub(super) fn browser(&mut self, ui: &mut egui::Ui) {
        ui.heading("Browser");
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let np = self.doc.params.len();
            if ui.selectable_label(self.sel == Sel::Params, format!("Parameters ({np})")).clicked() {
                self.sel = Sel::Params;
            }
            ui.separator();
            egui::CollapsingHeader::new("Sketches").default_open(true).show(ui, |ui| {
                let n = self.doc.active_len();
                let sketches: Vec<(FeatureId, String)> = self.doc.features[..n].iter().filter(|f| matches!(f.kind, FeatureKind::Sketch(_))).map(|f| (f.id, f.name.clone())).collect();
                if sketches.is_empty() {
                    ui.label(RichText::new("none").weak());
                }
                for (id, name) in sketches {
                    let editing = self.sketch.as_ref().is_some_and(|s| s.id == id);
                    let r = ui.selectable_label(self.sel == Sel::Feature(id), if editing { format!("{name} (editing)") } else { name });
                    if r.clicked() {
                        self.sel = Sel::Feature(id);
                    }
                    if r.double_clicked() {
                        self.edit_sketch(id);
                    }
                    r.on_hover_text("Double-click to edit");
                }
            });
            egui::CollapsingHeader::new(format!("Bodies ({})", self.model.bodies.len())).default_open(true).show(ui, |ui| {
                let bodies: Vec<(BodyId, String, [f32; 3])> = self.model.bodies.iter().map(|b| (b.id, b.name.clone(), b.color)).collect();
                for (id, name, c) in bodies {
                    ui.horizontal(|ui| {
                        let mut vis = self.visible(id);
                        if ui.checkbox(&mut vis, "").on_hover_text("Show / hide").changed() {
                            self.doc.appearance.entry(id).or_default().visible = vis;
                        }
                        let (r, p) = ui.allocate_painter(egui::vec2(10.0, 10.0), egui::Sense::hover());
                        p.rect_filled(r.rect, 2.0, Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8));
                        if ui.selectable_label(self.sel == Sel::Body(id), name).clicked() {
                            self.sel = Sel::Body(id);
                        }
                    });
                }
            });
            egui::CollapsingHeader::new(format!("Joints ({})", self.doc.joints.len())).default_open(true).show(ui, |ui| {
                let mut select = None;
                for j in &mut self.doc.joints {
                    if ui.selectable_label(self.sel == Sel::Joint(j.id), &j.name).clicked() {
                        select = Some(j.id);
                    }
                    let unit = if j.kind == JointKind::Revolute { " deg" } else { " mm" };
                    ui.add(egui::Slider::new(&mut j.value, j.min..=j.max).suffix(unit));
                }
                if let Some(id) = select {
                    self.sel = Sel::Joint(id);
                }
                if self.doc.joints.is_empty() {
                    ui.label(RichText::new("Select a body, then Joint").weak());
                }
            });
        });
    }

    fn can_swap(&self, i: usize) -> bool {
        // swapping features i and i+1 must not put a feature before what it uses
        let (a, b) = (&self.doc.features[i], &self.doc.features[i + 1]);
        let uses = |x: &model::Feature, y: &model::Feature| x.kind.sketch_ref() == Some(y.id) || x.kind.body_refs().iter().any(|r| r / 100 == y.id);
        !uses(b, a)
    }

    pub(super) fn timeline(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("timeline").min_height(44.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("TIMELINE").small().weak());
                let n = self.doc.features.len();
                let m = self.doc.active_len();
                if ui.small_button("|<").on_hover_text("Roll back to the start").clicked() {
                    self.doc.marker = Some(0);
                }
                if ui.small_button("<").on_hover_text("Step back one feature").clicked() && m > 0 {
                    self.doc.marker = Some(m - 1);
                }
                if ui.small_button(">").on_hover_text("Step forward one feature").clicked() && m < n {
                    self.doc.marker = if m + 1 >= n { None } else { Some(m + 1) };
                }
                if ui.small_button(">|").on_hover_text("Play to the end").clicked() {
                    self.doc.marker = None;
                }
                ui.separator();
                egui::ScrollArea::horizontal().auto_shrink([false, true]).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let mut action: Option<(&str, usize)> = None;
                        for (i, f) in self.doc.features.iter().enumerate() {
                            if i == m {
                                marker(ui);
                            }
                            let err = self.model.errors.get(&f.id);
                            let mut text = RichText::new(format!("{} {}", kind_short(&f.kind), f.name)).color(kind_color(&f.kind));
                            if err.is_some() {
                                text = text.color(err_color());
                            }
                            if f.suppressed {
                                text = text.strikethrough().weak();
                            }
                            if i >= m {
                                text = text.weak();
                            }
                            let r = ui.selectable_label(self.sel == Sel::Feature(f.id), text);
                            let r = match err {
                                Some(e) => r.on_hover_text(format!("{}: {e}", f.name)),
                                None => r.on_hover_text(format!("{} ({})", f.name, f.kind.type_name())),
                            };
                            if r.clicked() {
                                action = Some(("select", i));
                            }
                            if r.double_clicked() {
                                action = Some(("edit", i));
                            }
                            r.context_menu(|ui| {
                                for (k, label) in [
                                    ("edit", "Edit"),
                                    ("rename", "Rename"),
                                    ("suppress", if f.suppressed { "Unsuppress" } else { "Suppress" }),
                                    ("rollback", "Roll back to here"),
                                    ("left", "Move earlier"),
                                    ("right", "Move later"),
                                    ("delete", "Delete"),
                                ] {
                                    if ui.button(label).clicked() {
                                        action = Some((k, i));
                                        ui.close_menu();
                                    }
                                }
                            });
                        }
                        if m >= n {
                            marker(ui);
                        }
                        if let Some((a, i)) = action {
                            self.timeline_action(a, i);
                        }
                    });
                });
            });
        });
        self.rename_window(ctx);
    }

    fn timeline_action(&mut self, a: &str, i: usize) {
        let id = self.doc.features[i].id;
        match a {
            "select" => self.sel = Sel::Feature(id),
            "edit" => {
                if matches!(self.doc.features[i].kind, FeatureKind::Sketch(_)) {
                    self.edit_sketch(id);
                } else {
                    self.sel = Sel::Feature(id);
                }
            }
            "rename" => self.rename = Some((id, self.doc.features[i].name.clone())),
            "suppress" => self.doc.features[i].suppressed = !self.doc.features[i].suppressed,
            "rollback" => self.doc.marker = if i + 1 >= self.doc.features.len() { None } else { Some(i + 1) },
            "left" => {
                if i > 0 && self.can_swap(i - 1) {
                    self.doc.features.swap(i - 1, i);
                } else {
                    self.status = "It can't move before a feature it uses.".into();
                }
            }
            "right" => {
                if i + 1 < self.doc.features.len() && self.can_swap(i) {
                    self.doc.features.swap(i, i + 1);
                } else {
                    self.status = "It can't move after a feature that uses it.".into();
                }
            }
            "delete" => {
                self.sel = Sel::Feature(id);
                self.delete_selection();
            }
            _ => {}
        }
    }

    fn rename_window(&mut self, ctx: &egui::Context) {
        let Some((id, mut name)) = self.rename.take() else { return };
        let mut keep = true;
        egui::Window::new("Rename feature").collapsible(false).resizable(false).show(ctx, |ui| {
            let r = ui.text_edit_singleline(&mut name);
            r.request_focus();
            ui.horizontal(|ui| {
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("OK").clicked() || enter {
                    if !name.trim().is_empty() {
                        if let Some(f) = self.doc.feature_mut(id) {
                            f.name = name.trim().to_string();
                        }
                    }
                    keep = false;
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        });
        if keep {
            self.rename = Some((id, name));
        }
    }

    // -------------------------------------------------------- properties

    pub(super) fn properties(&mut self, ui: &mut egui::Ui) {
        match self.sel {
            Sel::None => self.props_design(ui),
            Sel::Params => self.props_params(ui),
            Sel::Feature(f) => self.props_feature(ui, f),
            Sel::Body(b) => self.props_body(ui, b),
            Sel::Joint(j) => self.props_joint(ui, j),
        }
    }

    fn props_design(&mut self, ui: &mut egui::Ui) {
        ui.heading("Design");
        ui.label(format!("{} features, {} bodies, {} joints, {} parameters", self.doc.features.len(), self.model.bodies.len(), self.doc.joints.len(), self.doc.params.len()));
        ui.add_space(6.0);
        ui.label("Click a body, a timeline feature or a joint to edit it here.");
        ui.label("Every value field accepts expressions with your parameters, e.g. width / 2 + 3 mm.");
        for e in &self.model.param_errors {
            ui.colored_label(err_color(), e);
        }
    }

    fn props_params(&mut self, ui: &mut egui::Ui) {
        ui.heading("Parameters");
        ui.label(RichText::new("Named values; use them in any dimension or field. Later parameters may use earlier ones.").weak());
        let (vars, errors) = self.doc.vars();
        let mut remove = None;
        egui::Grid::new("params").striped(true).num_columns(4).show(ui, |ui| {
            ui.label(RichText::new("Name").strong());
            ui.label(RichText::new("Expression").strong());
            ui.label(RichText::new("Value").strong());
            ui.label("");
            ui.end_row();
            for (i, p) in self.doc.params.iter_mut().enumerate() {
                let good = expr::valid_name(&p.name);
                ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(80.0).text_color_opt((!good).then_some(err_color())));
                ui.add(egui::TextEdit::singleline(&mut p.expr).desired_width(90.0));
                match vars.get(&p.name) {
                    Some(v) => ui.label(expr::fmt(*v)),
                    None => ui.colored_label(err_color(), "?"),
                };
                if ui.small_button("x").on_hover_text("Delete").clicked() {
                    remove = Some(i);
                }
                ui.end_row();
                ui.label("");
                ui.add(egui::TextEdit::singleline(&mut p.comment).hint_text("comment").desired_width(90.0));
                ui.end_row();
            }
        });
        if let Some(i) = remove {
            self.doc.params.remove(i);
        }
        for e in errors {
            ui.colored_label(err_color(), e);
        }
        if ui.button("Add parameter").clicked() {
            let mut k = self.doc.params.len() + 1;
            while self.doc.params.iter().any(|p| p.name == format!("p{k}")) {
                k += 1;
            }
            self.doc.params.push(Param { name: format!("p{k}"), expr: "10".into(), comment: String::new() });
        }
    }

    fn props_body(&mut self, ui: &mut egui::Ui, id: BodyId) {
        let Some(b) = self.model.body(id).cloned() else {
            ui.label("This body is not in the design any more.");
            return;
        };
        ui.heading("Body");
        let app = self.doc.appearance.entry(id).or_default();
        let mut name = app.name.clone().unwrap_or_else(|| b.name.clone());
        row(ui, "Name", |ui| {
            if ui.text_edit_singleline(&mut name).changed() {
                app.name = Some(name.clone());
            }
        });
        let mut c = app.color.unwrap_or(b.color);
        row(ui, "Colour", |ui| {
            if ui.color_edit_button_rgb(&mut c).changed() {
                app.color = Some(c);
            }
        });
        row(ui, "Visible", |ui| {
            ui.checkbox(&mut app.visible, "");
        });
        let mut mat = app.material.min(MATERIALS.len() - 1);
        row(ui, "Material", |ui| {
            egui::ComboBox::from_id_salt("mat").selected_text(MATERIALS[mat].0).show_ui(ui, |ui| {
                for (i, (n, _)) in MATERIALS.iter().enumerate() {
                    ui.selectable_value(&mut mat, i, *n);
                }
            });
        });
        app.material = mat;
        ui.separator();
        ui.label(RichText::new("Properties").strong());
        let vol = b.geo.volume() as f64 / 1000.0;
        let mass = vol * MATERIALS[mat].1;
        egui::Grid::new("bodyprops").num_columns(2).show(ui, |ui| {
            ui.label("Volume");
            ui.label(format!("{vol:.2} cm3"));
            ui.end_row();
            ui.label("Mass");
            ui.label(format!("{mass:.1} g ({})", MATERIALS[mat].0));
            ui.end_row();
            ui.label("Surface area");
            ui.label(format!("{:.1} cm2", b.geo.area() / 100.0));
            ui.end_row();
            if let Some((mn, mx)) = b.geo.bounds() {
                let s = mx - mn;
                ui.label("Size (X Y Z)");
                ui.label(format!("{:.1} x {:.1} x {:.1} mm", s.x, s.y, s.z));
                ui.end_row();
            }
            ui.label("Triangles");
            ui.label(format!("{}", b.geo.triangles().len()));
            ui.end_row();
            ui.label("Watertight");
            if b.geo.is_closed_manifold() {
                ui.colored_label(crate::theme::ink(120, 220, 120), "yes (printable)");
            } else {
                ui.colored_label(err_color(), "no");
            }
            ui.end_row();
        });
        ui.separator();
        if let Some(f) = self.doc.feature(b.from) {
            let label = format!("Created by {}", f.name);
            if ui.link(label).clicked() {
                self.sel = Sel::Feature(b.from);
            }
        }
        if ui.button("Add joint to this body").clicked() {
            self.add_joint();
        }
    }

    fn props_joint(&mut self, ui: &mut egui::Ui, id: u64) {
        let bodies = self.body_list();
        let Some(j) = self.doc.joints.iter_mut().find(|j| j.id == id) else {
            ui.label("This joint was deleted.");
            return;
        };
        ui.heading("Joint");
        row(ui, "Name", |ui| {
            ui.text_edit_singleline(&mut j.name);
        });
        row(ui, "Type", |ui| {
            ui.selectable_value(&mut j.kind, JointKind::Revolute, "Revolute");
            ui.selectable_value(&mut j.kind, JointKind::Slider, "Slider");
        });
        row(ui, "Moving body", |ui| body_combo(ui, "jchild", &mut j.child, &bodies));
        row(ui, "Parent", |ui| {
            let cur = j.parent.and_then(|p| bodies.iter().find(|b| b.0 == p)).map(|b| b.1.clone()).unwrap_or_else(|| "Ground (fixed)".into());
            egui::ComboBox::from_id_salt("jparent").selected_text(cur).show_ui(ui, |ui| {
                ui.selectable_value(&mut j.parent, None, "Ground (fixed)");
                for (bid, n) in &bodies {
                    if *bid != j.child {
                        ui.selectable_value(&mut j.parent, Some(*bid), n);
                    }
                }
            });
        });
        for (i, a) in ["Origin X", "Origin Y", "Origin Z"].iter().enumerate() {
            row(ui, a, |ui| {
                ui.add(egui::DragValue::new(&mut j.origin[i]).speed(0.5).suffix(" mm"));
            });
        }
        row(ui, "Axis", |ui| axis_combo(ui, "jaxis", &mut j.axis));
        let unit = if j.kind == JointKind::Revolute { " deg" } else { " mm" };
        row(ui, "Min", |ui| {
            ui.add(egui::DragValue::new(&mut j.min).speed(1.0).suffix(unit));
        });
        row(ui, "Max", |ui| {
            ui.add(egui::DragValue::new(&mut j.max).speed(1.0).suffix(unit));
        });
        if j.max < j.min {
            std::mem::swap(&mut j.min, &mut j.max);
        }
        row(ui, "Value", |ui| {
            ui.add(egui::Slider::new(&mut j.value, j.min..=j.max).suffix(unit));
        });
        ui.label(RichText::new("The child turns about (or slides along) the axis through the origin, and carries its own children with it.").weak());
        if ui.button("Delete joint").clicked() {
            self.doc.joints.retain(|x| x.id != id);
            self.sel = Sel::None;
        }
    }

    fn props_feature(&mut self, ui: &mut egui::Ui, id: FeatureId) {
        let vars = self.model.vars.clone();
        let print_material = crate::printer::material(&self.copilot.settings.print.material);
        let bodies = self.body_list();
        let err = self.model.errors.get(&id).cloned();
        let editing = self.sketch.as_ref().is_some_and(|s| s.id == id);
        let idx = self.doc.index_of(id);
        // sketches that come before this feature (for Extrude / Revolve)
        let earlier_sketches: Vec<(FeatureId, String)> = match idx {
            Some(i) => self.doc.features[..i].iter().filter(|f| matches!(f.kind, FeatureKind::Sketch(_))).map(|f| (f.id, f.name.clone())).collect(),
            None => vec![],
        };
        let profile_info = |sid: FeatureId| -> Vec<(f64, usize)> { self.model.sketches.get(&sid).map(|s| s.profiles.iter().map(|p| (p.area(), p.depth)).collect()).unwrap_or_default() };
        let sketch_lines = |sid: FeatureId| -> Vec<usize> {
            self.model.sketches.get(&sid).map(|s| s.sketch.entities.iter().enumerate().filter(|(_, e)| matches!(e, Entity::Line { .. })).map(|(i, _)| i).collect()).unwrap_or_default()
        };
        let mut sketch_profiles = std::collections::HashMap::new();
        let mut sketch_line_list = std::collections::HashMap::new();
        for (sid, _) in &earlier_sketches {
            sketch_profiles.insert(*sid, profile_info(*sid));
            sketch_line_list.insert(*sid, sketch_lines(*sid));
        }
        let mut go_edit = false;
        let mut finish = false;
        let mut delete = false;
        let mut rollback = false;
        let Some(f) = self.doc.feature_mut(id) else {
            ui.label("This feature was deleted.");
            return;
        };
        ui.horizontal(|ui| {
            ui.heading(f.kind.type_name());
        });
        row(ui, "Name", |ui| {
            ui.text_edit_singleline(&mut f.name);
        });
        if let Some(e) = &err {
            ui.colored_label(err_color(), format!("Error: {e}"));
        }
        ui.separator();
        match &mut f.kind {
            FeatureKind::Sketch(sk) => {
                row(ui, "Plane", |ui| plane_combo(ui, "skplane", &mut sk.plane));
                row(ui, "Offset", |ui| {
                    expr_edit(ui, &mut sk.offset, &vars);
                });
                ui.label(format!("{} points, {} curves, {} constraints", sk.points.len() - 1, sk.entities.len(), sk.constraints.len()));
                if editing {
                    if ui.button("Finish Sketch").clicked() {
                        finish = true;
                    }
                } else if ui.button(RichText::new("Edit Sketch").strong()).clicked() {
                    go_edit = true;
                }
                ui.separator();
                ui.label(RichText::new("Dimensions and constraints").strong());
                let mut del = None;
                egui::Grid::new("cons").num_columns(3).striped(true).show(ui, |ui| {
                    for (i, c) in sk.constraints.iter_mut().enumerate() {
                        ui.label(c.label());
                        match c.value_mut() {
                            Some(v) => {
                                ui.horizontal(|ui| {
                                    expr_edit(ui, v, &vars);
                                });
                            }
                            None => {
                                ui.label("");
                            }
                        }
                        if ui.small_button("x").clicked() {
                            del = Some(i);
                        }
                        ui.end_row();
                    }
                });
                if let Some(i) = del {
                    sk.delete_constraint(i);
                }
                if sk.constraints.is_empty() {
                    ui.label(RichText::new("No constraints yet. Use Dimension (D) and the CONSTRAIN buttons while editing.").weak());
                }
            }
            FeatureKind::Extrude { sketch, profiles, distance, direction, op, target, edges } => {
                sketch_pick(ui, sketch, &earlier_sketches);
                profile_pick(ui, profiles, sketch_profiles.get(sketch).cloned().unwrap_or_default());
                row(ui, "Distance", |ui| {
                    expr_edit(ui, distance, &vars);
                });
                row(ui, "Direction", |ui| {
                    egui::ComboBox::from_id_salt("exdir").selected_text(direction.label()).show_ui(ui, |ui| {
                        for d in ExtrudeDir::ALL {
                            ui.selectable_value(direction, d, d.label());
                        }
                    });
                });
                op_edit(ui, "ex", op, target, &bodies);
                edges_edit(ui, "ex", edges, &vars);
            }
            FeatureKind::Revolve { sketch, profiles, axis, angle, op, target } => {
                sketch_pick(ui, sketch, &earlier_sketches);
                profile_pick(ui, profiles, sketch_profiles.get(sketch).cloned().unwrap_or_default());
                let lines = sketch_line_list.get(sketch).cloned().unwrap_or_default();
                let label = |a: &RevolveAxis| match a {
                    RevolveAxis::SketchU => "Sketch horizontal axis".to_string(),
                    RevolveAxis::SketchV => "Sketch vertical axis".to_string(),
                    RevolveAxis::Line(i) => format!("Sketch line {}", i + 1),
                };
                row(ui, "Axis", |ui| {
                    egui::ComboBox::from_id_salt("rvaxis").selected_text(label(axis)).show_ui(ui, |ui| {
                        ui.selectable_value(axis, RevolveAxis::SketchU, label(&RevolveAxis::SketchU));
                        ui.selectable_value(axis, RevolveAxis::SketchV, label(&RevolveAxis::SketchV));
                        for l in lines {
                            ui.selectable_value(axis, RevolveAxis::Line(l), label(&RevolveAxis::Line(l)));
                        }
                    });
                });
                row(ui, "Angle", |ui| {
                    expr_edit(ui, angle, &vars);
                });
                op_edit(ui, "rv", op, target, &bodies);
            }
            FeatureKind::Box { size, position, op, target, edges } => {
                xyz(ui, "Size", size, &vars);
                xyz(ui, "Position", position, &vars);
                ui.label(RichText::new("Position is the centre of the bottom face.").weak());
                op_edit(ui, "bx", op, target, &bodies);
                edges_edit(ui, "bx", edges, &vars);
            }
            FeatureKind::Cylinder { radius, height, axis, position, op, target } => {
                row(ui, "Radius", |ui| {
                    expr_edit(ui, radius, &vars);
                });
                row(ui, "Height", |ui| {
                    expr_edit(ui, height, &vars);
                });
                row(ui, "Axis", |ui| axis_combo(ui, "cyax", axis));
                xyz(ui, "Base centre", position, &vars);
                op_edit(ui, "cy", op, target, &bodies);
            }
            FeatureKind::Sphere { radius, position, op, target } => {
                row(ui, "Radius", |ui| {
                    expr_edit(ui, radius, &vars);
                });
                xyz(ui, "Centre", position, &vars);
                op_edit(ui, "sp", op, target, &bodies);
            }
            FeatureKind::Torus { major, minor, axis, position, op, target } => {
                row(ui, "Ring radius", |ui| {
                    expr_edit(ui, major, &vars);
                });
                row(ui, "Tube radius", |ui| {
                    expr_edit(ui, minor, &vars);
                });
                row(ui, "Axis", |ui| axis_combo(ui, "toax", axis));
                xyz(ui, "Centre", position, &vars);
                op_edit(ui, "to", op, target, &bodies);
            }
            FeatureKind::Gear { module, teeth, thickness, bore, pressure, plane, position, op, target } => {
                row(ui, "Module", |ui| {
                    expr_edit(ui, module, &vars);
                });
                row(ui, "Teeth", |ui| {
                    expr_edit(ui, teeth, &vars);
                });
                row(ui, "Thickness", |ui| {
                    expr_edit(ui, thickness, &vars);
                });
                row(ui, "Bore", |ui| {
                    expr_edit(ui, bore, &vars);
                });
                row(ui, "Pressure angle", |ui| {
                    expr_edit(ui, pressure, &vars);
                });
                if let (Ok(m), Ok(z)) = (expr::eval(module, &vars), expr::eval(teeth, &vars)) {
                    ui.label(RichText::new(format!("Pitch diameter {} mm, outside {} mm", expr::fmt(m * z), expr::fmt(m * (z + 2.0)))).weak());
                }
                row(ui, "Plane", |ui| plane_combo(ui, "gplane", plane));
                xyz(ui, "Centre", position, &vars);
                op_edit(ui, "gr", op, target, &bodies);
            }
            FeatureKind::ServoMount { servo, thickness, margin, plane, position, op, target } => {
                row(ui, "Servo", |ui| {
                    egui::ComboBox::from_id_salt("servo").selected_text(servo.as_str()).show_ui(ui, |ui| {
                        for s in crate::solid::SERVOS {
                            ui.selectable_value(servo, s.to_string(), s);
                        }
                    });
                });
                row(ui, "Thickness", |ui| {
                    expr_edit(ui, thickness, &vars);
                });
                row(ui, "Margin", |ui| {
                    expr_edit(ui, margin, &vars);
                });
                row(ui, "Plane", |ui| plane_combo(ui, "smplane", plane));
                xyz(ui, "Centre", position, &vars);
                op_edit(ui, "sm", op, target, &bodies);
            }
            FeatureKind::RobotLink { length, width, thickness, hole, lightening, plane, position, op, target } => {
                row(ui, "Length", |ui| {
                    expr_edit(ui, length, &vars);
                });
                row(ui, "Width", |ui| {
                    expr_edit(ui, width, &vars);
                });
                row(ui, "Thickness", |ui| {
                    expr_edit(ui, thickness, &vars);
                });
                row(ui, "Pivot hole", |ui| {
                    expr_edit(ui, hole, &vars);
                });
                row(ui, "Lightening", |ui| {
                    expr_edit(ui, lightening, &vars);
                });
                row(ui, "Plane", |ui| plane_combo(ui, "rlplane", plane));
                xyz(ui, "First pivot", position, &vars);
                op_edit(ui, "rl", op, target, &bodies);
            }
            FeatureKind::Move { bodies: bs, translate, axis, angle, copy } => {
                ui.label("Bodies");
                body_checks(ui, bs, &bodies);
                xyz(ui, "Move", translate, &vars);
                row(ui, "Rotate axis", |ui| axis_combo(ui, "mvax", axis));
                row(ui, "Angle", |ui| {
                    expr_edit(ui, angle, &vars);
                });
                ui.checkbox(copy, "Make copies (keep the originals)");
            }
            FeatureKind::Pattern { body, kind, count, join } => {
                row(ui, "Body", |ui| body_combo(ui, "ptbody", body, &bodies));
                let circular = matches!(kind, PatternKind::Circular { .. });
                row(ui, "Type", |ui| {
                    if ui.selectable_label(!circular, "Linear").clicked() && circular {
                        *kind = PatternKind::Linear { axis: Axis::X, spacing: "30".into() };
                    }
                    if ui.selectable_label(circular, "Circular").clicked() && !circular {
                        *kind = PatternKind::Circular { axis: Axis::Y, center: model::s3([0.0; 3]), angle: "360".into() };
                    }
                });
                row(ui, "Count", |ui| {
                    expr_edit(ui, count, &vars);
                });
                match kind {
                    PatternKind::Linear { axis, spacing } => {
                        row(ui, "Direction", |ui| axis_combo(ui, "ptax", axis));
                        row(ui, "Spacing", |ui| {
                            expr_edit(ui, spacing, &vars);
                        });
                    }
                    PatternKind::Circular { axis, center, angle } => {
                        row(ui, "Axis", |ui| axis_combo(ui, "ptcax", axis));
                        xyz(ui, "Centre", center, &vars);
                        row(ui, "Total angle", |ui| {
                            expr_edit(ui, angle, &vars);
                        });
                    }
                }
                ui.checkbox(join, "Join the copies into the body");
            }
            FeatureKind::Mirror { body, plane, join } => {
                row(ui, "Body", |ui| body_combo(ui, "mibody", body, &bodies));
                row(ui, "Mirror plane", |ui| plane_combo(ui, "miplane", plane));
                ui.checkbox(join, "Join the mirror image into the body");
            }
            FeatureKind::Combine { target, tools, op, keep_tools } => {
                row(ui, "Target", |ui| body_combo(ui, "cbt", target, &bodies));
                row(ui, "Operation", |ui| {
                    for o in [BodyOp::Join, BodyOp::Cut, BodyOp::Intersect] {
                        ui.selectable_value(op, o, o.label());
                    }
                });
                ui.label("Tool bodies");
                let others: Vec<(BodyId, String)> = bodies.iter().filter(|b| b.0 != *target).cloned().collect();
                body_checks(ui, tools, &others);
                ui.checkbox(keep_tools, "Keep the tool bodies");
            }
            FeatureKind::Import { path, scale } => {
                row(ui, "File", |ui| {
                    ui.label(path.as_str());
                });
                row(ui, "Scale", |ui| {
                    expr_edit(ui, scale, &vars);
                });
            }
            FeatureKind::Hardware { part, size, length, plane, position, op, target } => {
                row(ui, "Part", |ui| {
                    egui::ComboBox::from_id_salt("hwpart").selected_text(part.as_str()).show_ui(ui, |ui| {
                        for p in crate::hardware::PARTS {
                            if ui.selectable_label(part == p, p).clicked() && part != p {
                                *part = p.to_string();
                                *size = crate::hardware::sizes(p)[0].to_string();
                            }
                        }
                    });
                });
                row(ui, "Size", |ui| {
                    egui::ComboBox::from_id_salt("hwsize2").selected_text(size.as_str()).show_ui(ui, |ui| {
                        for s in crate::hardware::sizes(part) {
                            ui.selectable_value(size, s.to_string(), s);
                        }
                    });
                });
                if crate::hardware::has_length(part) {
                    row(ui, "Length", |ui| {
                        expr_edit(ui, length, &vars);
                    });
                }
                row(ui, "Plane", |ui| plane_combo(ui, "hwplane", plane));
                xyz(ui, "Position", position, &vars);
                ui.label(RichText::new(match part.as_str() {
                    "Screw" => "The head sits on the position; the shank goes down.",
                    "Servo" => "The mounting tabs sit on the position; the body hangs below.",
                    _ => "The part sits on the position, going up.",
                }).weak());
                op_edit(ui, "hw", op, target, &bodies);
            }
            FeatureKind::ScrewHole { size, fit, depth, plane, position, target } => {
                row(ui, "Screw", |ui| {
                    egui::ComboBox::from_id_salt("shsize").selected_text(size.as_str()).show_ui(ui, |ui| {
                        for m in crate::hardware::METRIC {
                            ui.selectable_value(size, m.name.to_string(), m.name);
                        }
                    });
                });
                row(ui, "Fit", |ui| {
                    egui::ComboBox::from_id_salt("shfit").selected_text(fit.label()).show_ui(ui, |ui| {
                        for f in crate::hardware::HoleFit::ALL {
                            ui.selectable_value(fit, f, f.label());
                        }
                    });
                });
                if let Some(m) = crate::hardware::metric(size) {
                    let d = match fit {
                        crate::hardware::HoleFit::Clearance | crate::hardware::HoleFit::Counterbore => m.clearance,
                        crate::hardware::HoleFit::Tapped => m.tap,
                        crate::hardware::HoleFit::HeatSet => m.insert_d,
                    };
                    ui.label(RichText::new(format!("Hole {d} mm{}", if *fit == crate::hardware::HoleFit::Counterbore { format!(", counterbore {} mm", m.head_d + 0.6) } else { String::new() })).weak());
                }
                row(ui, "Depth", |ui| {
                    expr_edit(ui, depth, &vars);
                });
                row(ui, "Plane", |ui| plane_combo(ui, "shplane", plane));
                xyz(ui, "Position", position, &vars);
                ui.label(RichText::new("The hole starts at the position and cuts down into the body.").weak());
                row(ui, "Body", |ui| {
                    let label = target.and_then(|t| bodies.iter().find(|b| b.0 == t)).map(|b| b.1.clone()).unwrap_or_else(|| "Any it touches".into());
                    egui::ComboBox::from_id_salt("shbody").selected_text(label).show_ui(ui, |ui| {
                        ui.selectable_value(target, None, "Any it touches");
                        for (id, n) in &bodies {
                            ui.selectable_value(target, Some(*id), n);
                        }
                    });
                });
            }
            FeatureKind::Shell { target, thickness, open_top, open_bottom } => {
                row(ui, "Body", |ui| {
                    let label = bodies.iter().find(|b| b.0 == *target).map(|b| b.1.clone()).unwrap_or_else(|| "(gone)".into());
                    egui::ComboBox::from_id_salt("slbody").selected_text(label).show_ui(ui, |ui| {
                        for (id, n) in &bodies {
                            ui.selectable_value(target, *id, n);
                        }
                    });
                });
                row(ui, "Wall", |ui| {
                    expr_edit(ui, thickness, &vars);
                });
                row(ui, "Open", |ui| {
                    ui.checkbox(open_top, "top");
                    ui.checkbox(open_bottom, "bottom");
                });
                ui.label(RichText::new("Hollows the body; an open top or bottom removes that flat face to make a box or tube.").weak());
            }
            FeatureKind::Rib { start, end, plane, thickness, flip, target } => {
                xyz(ui, "Start", start, &vars);
                xyz(ui, "End", end, &vars);
                row(ui, "Plane", |ui| plane_combo(ui, "ribplane", plane));
                row(ui, "Thickness", |ui| {
                    expr_edit(ui, thickness, &vars);
                });
                row(ui, "Side", |ui| {
                    ui.checkbox(flip, "fill to the other side");
                });
                row(ui, "Body", |ui| {
                    let label = target.and_then(|t| bodies.iter().find(|b| b.0 == t)).map(|b| b.1.clone()).unwrap_or_else(|| "Any it meets".into());
                    egui::ComboBox::from_id_salt("ribbody").selected_text(label).show_ui(ui, |ui| {
                        ui.selectable_value(target, None, "Any it meets");
                        for (id, n) in &bodies {
                            ui.selectable_value(target, Some(*id), n);
                        }
                    });
                });
                ui.label(RichText::new("The line lies in the plane; the rib fills from it across the plane until it meets the body.").weak());
            }
            FeatureKind::PrintFeature { part, size, length, width, undercut, plane, position, flip, target } => {
                use crate::printable::PrintPart;
                row(ui, "Part", |ui| {
                    egui::ComboBox::from_id_salt("pfpart").selected_text(part.label()).show_ui(ui, |ui| {
                        for p in PrintPart::ALL {
                            if ui.selectable_label(*part == p, p.label()).clicked() && *part != p {
                                *part = p;
                                let d = p.defaults();
                                *size = d[0].into();
                                *length = d[1].into();
                                *width = d[2].into();
                                *undercut = d[3].into();
                                *plane = p.default_plane();
                            }
                        }
                    });
                });
                let [f_size, f_len, f_width, f_under] = part.fields();
                if let Some(l) = f_size {
                    row(ui, l, |ui| {
                        if matches!(part, PrintPart::InsertBoss | PrintPart::NutPocket) {
                            egui::ComboBox::from_id_salt("pfsize").selected_text(size.as_str()).show_ui(ui, |ui| {
                                for m in crate::hardware::METRIC {
                                    ui.selectable_value(size, m.name.to_string(), m.name);
                                }
                            });
                        } else {
                            ui.text_edit_singleline(size);
                        }
                    });
                }
                for (l, v) in [(f_len, &mut *length), (f_width, &mut *width), (f_under, &mut *undercut)] {
                    if let Some(l) = l {
                        row(ui, l, |ui| {
                            expr_edit(ui, v, &vars);
                        });
                    }
                }
                row(ui, "Plane", |ui| plane_combo(ui, "pfplane", plane));
                xyz(ui, "Position", position, &vars);
                if let Some(l) = part.flip_label() {
                    ui.checkbox(flip, l);
                }
                if !part.makes_bodies() {
                    row(ui, "Body", |ui| {
                        let label = target.and_then(|t| bodies.iter().find(|b| b.0 == t)).map(|b| b.1.clone()).unwrap_or_else(|| "The last body".into());
                        egui::ComboBox::from_id_salt("pfbody").selected_text(label).show_ui(ui, |ui| {
                            ui.selectable_value(target, None, "The last body");
                            for (id, n) in &bodies {
                                ui.selectable_value(target, Some(*id), n);
                            }
                        });
                    });
                }
                ui.label(RichText::new(part.help()).weak());
                let ev = |e: &String| expr::eval(e, &vars).unwrap_or(0.0);
                let spec = crate::printable::Spec { part: *part, size, length: ev(length), width: ev(width), undercut: ev(undercut), plane: *plane, origin: [0.0; 3], flip: *flip, fit: crate::printer::design_fit(&vars) };
                ui.label(RichText::new(crate::printable::describe(&spec)).weak());
                if *part == PrintPart::SnapFit {
                    if let (Some(m), Ok(t)) = (print_material, size.trim().parse::<f64>()) {
                        let strain = crate::printable::snap_strain(spec.length, t, spec.undercut);
                        let best = crate::printable::snap_undercut(spec.length, t, m.snap_strain);
                        if strain > m.snap_strain * 1.05 {
                            ui.colored_label(crate::theme::ink(240, 190, 80), format!("{} takes about {:.1} % again and again: make the hook {:.2} mm or less, or the arm longer or thinner.", m.name, m.snap_strain * 100.0, best));
                        } else {
                            ui.label(RichText::new(format!("Fine for {} (up to {:.1} %).", m.name, m.snap_strain * 100.0)).weak());
                        }
                        if ui.small_button(format!("Hook for {}", m.name)).on_hover_text("The deepest hook the material takes again and again").clicked() {
                            *undercut = model::s((best * 100.0).floor() / 100.0);
                        }
                    }
                }
            }
            FeatureKind::Split { body, axis, at, joint, size } => {
                // the split replaces its body, so name the pieces it became
                let pieces: Vec<String> = (0..2).filter_map(|k| bodies.iter().find(|b| b.0 == model::body_id(id, k)).map(|b| b.1.clone())).collect();
                row(ui, "Body", |ui| {
                    let label = bodies.iter().find(|b| b.0 == *body).map(|b| b.1.clone()).unwrap_or_else(|| if pieces.is_empty() { "(gone)".into() } else { format!("split into {}", pieces.join(" + ")) });
                    egui::ComboBox::from_id_salt("spbody").selected_text(label).show_ui(ui, |ui| {
                        for (id, n) in &bodies {
                            ui.selectable_value(body, *id, n);
                        }
                    });
                });
                row(ui, "Across", |ui| axis_combo(ui, "spaxis", axis));
                row(ui, "Cut at", |ui| {
                    expr_edit(ui, at, &vars);
                });
                ui.label(RichText::new("World position along the axis, in mm; empty cuts through the middle.").weak());
                row(ui, "Joint", |ui| {
                    egui::ComboBox::from_id_salt("spjoint").selected_text(joint.label()).show_ui(ui, |ui| {
                        for j in crate::split::Joint::ALL {
                            if ui.selectable_label(*joint == j, j.label()).clicked() && *joint != j {
                                *joint = j;
                                *size = j.default_size().into();
                            }
                        }
                    });
                });
                if let Some(l) = joint.size_label() {
                    row(ui, l, |ui| {
                        if *joint == crate::split::Joint::Bolts {
                            egui::ComboBox::from_id_salt("spsize").selected_text(size.as_str()).show_ui(ui, |ui| {
                                for m in crate::hardware::METRIC {
                                    ui.selectable_value(size, m.name.to_string(), m.name);
                                }
                            });
                        } else {
                            ui.text_edit_singleline(size);
                        }
                    });
                }
                ui.label(RichText::new(match joint {
                    crate::split::Joint::Dowels => "Holes for steel dowel pins in both cut faces, as far apart as the section allows.",
                    crate::split::Joint::Dovetail => "A dovetail on piece 1 slides into a slot in piece 2, with the sliding fit as the gap.",
                    crate::split::Joint::Bolts => "An ear on each side of each piece, bolted together with a nut.",
                    crate::split::Joint::Plain => "Flat cut faces to glue.",
                }).weak());
            }
            FeatureKind::Component { part, design, values, only, position } => {
                row(ui, "Library part", |ui| {
                    ui.label(RichText::new(part.as_str()).strong());
                });
                if !only.is_empty() {
                    ui.label(RichText::new(format!("Keeps {} of its bodies.", only.len())).weak());
                }
                xyz(ui, "Position", position, &vars);
                ui.separator();
                ui.label(RichText::new("Part parameters").strong());
                if design.params.is_empty() {
                    ui.label(RichText::new("This part has no parameters.").weak());
                }
                // the part's own parameters can be used in its values
                let mut pvars = vars.clone();
                for p in &design.params {
                    if let Ok(x) = expr::eval(values.get(&p.name).unwrap_or(&p.expr), &pvars) {
                        pvars.insert(p.name.clone(), x);
                    }
                }
                let vars = pvars;
                egui::Grid::new("cpparams").num_columns(2).show(ui, |ui| {
                    for p in &design.params {
                        ui.label(&p.name).on_hover_text(if p.comment.is_empty() { format!("Default {}", p.expr) } else { format!("{} (default {})", p.comment, p.expr) });
                        let v = values.entry(p.name.clone()).or_insert_with(|| p.expr.clone());
                        expr_edit(ui, v, &vars);
                        ui.end_row();
                    }
                });
                if ui.small_button("Reset to the part's values").clicked() {
                    *values = design.params.iter().map(|p| (p.name.clone(), p.expr.clone())).collect();
                }
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.checkbox(&mut f.suppressed, "Suppressed");
            if ui.button("Roll back here").on_hover_text("Build only up to this feature").clicked() {
                rollback = true;
            }
            if ui.button("Delete").clicked() {
                delete = true;
            }
        });
        if go_edit {
            self.edit_sketch(id);
        }
        if finish {
            self.finish_sketch();
        }
        if rollback {
            if let Some(i) = idx {
                self.doc.marker = if i + 1 >= self.doc.features.len() { None } else { Some(i + 1) };
            }
        }
        if delete {
            self.delete_selection();
        }
    }
}

fn marker(ui: &mut egui::Ui) {
    let (r, p) = ui.allocate_painter(egui::vec2(6.0, 22.0), egui::Sense::hover());
    p.rect_filled(r.rect.shrink2(egui::vec2(1.0, 0.0)), 1.0, Color32::from_rgb(255, 170, 60));
    r.on_hover_text("Rollback marker: features after it are not built");
}

fn sketch_pick(ui: &mut egui::Ui, sketch: &mut FeatureId, sketches: &[(FeatureId, String)]) {
    let cur = sketches.iter().find(|s| s.0 == *sketch).map(|s| s.1.clone()).unwrap_or_else(|| "(missing)".into());
    row(ui, "Sketch", |ui| {
        egui::ComboBox::from_id_salt("sketchpick").selected_text(cur).show_ui(ui, |ui| {
            for (id, n) in sketches {
                ui.selectable_value(sketch, *id, n);
            }
        });
    });
}

fn profile_pick(ui: &mut egui::Ui, sel: &mut Option<Vec<usize>>, info: Vec<(f64, usize)>) {
    if info.is_empty() {
        ui.colored_label(err_color(), "The sketch has no closed profile.");
        return;
    }
    let mut auto = sel.is_none();
    if ui.checkbox(&mut auto, "Default profiles (outer regions, holes stay open)").changed() {
        *sel = if auto { None } else { Some(crate::sketch::default_profiles_from_depths(&info.iter().map(|x| x.1).collect::<Vec<_>>())) };
    }
    if let Some(v) = sel {
        for (i, (a, d)) in info.iter().enumerate() {
            let mut on = v.contains(&i);
            let label = format!("Profile {} ({} mm2{})", i + 1, expr::fmt(a.abs()), if d % 2 == 1 { ", inside another" } else { "" });
            if ui.checkbox(&mut on, label).changed() {
                if on {
                    v.push(i);
                    v.sort_unstable();
                } else {
                    v.retain(|&x| x != i);
                }
            }
        }
    }
}

fn body_checks(ui: &mut egui::Ui, list: &mut Vec<BodyId>, bodies: &[(BodyId, String)]) {
    for (id, n) in bodies {
        let mut on = list.contains(id);
        if ui.checkbox(&mut on, n).changed() {
            if on {
                list.push(*id);
            } else {
                list.retain(|x| x != id);
            }
        }
    }
    for id in list.clone() {
        if !bodies.iter().any(|b| b.0 == id) {
            ui.colored_label(err_color(), format!("body {id} no longer exists"));
        }
    }
}
