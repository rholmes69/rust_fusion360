//! Sketch editing: drawing tools, selection, dragging, constraints and dimensions,
//! drawn as an overlay on the 3D view.

use super::App;
use crate::camera::View;
use crate::expr::{self, Vars};
use crate::model::FeatureId;
use crate::sketch::{self, dist, Constraint, Entity, PlaneKind, Sketch, SolveReport, V2};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Key, Pos2, Rect, Response, Stroke};
use glam::{DVec3, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Select,
    Line,
    Rect,
    Circle,
    Arc,
    Dimension,
}

impl Tool {
    pub const ALL: [(Tool, &'static str, &'static str); 6] = [
        (Tool::Select, "Select", "Select and drag sketch geometry (S)"),
        (Tool::Line, "Line", "Click points to draw connected lines; Esc or right-click ends (L)"),
        (Tool::Rect, "Rectangle", "Click two opposite corners (R)"),
        (Tool::Circle, "Circle", "Click the centre, then a point on the circle (C)"),
        (Tool::Arc, "Arc", "Click the centre, the start and the end (counter-clockwise) (A)"),
        (Tool::Dimension, "Dimension", "Click a line, circle or arc, or two points, then type the value (D)"),
    ];
}

/// Picked sketch geometry under the mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Point(usize),
    Entity(usize),
    Constraint(usize),
}

pub struct SketchEdit {
    pub id: FeatureId,
    pub tool: Tool,
    /// Points placed so far by the current tool.
    pts: Vec<usize>,
    /// First rectangle corner: position and the existing point it snapped to.
    rect_start: Option<(V2, Option<usize>)>,
    pub sel_points: Vec<usize>,
    pub sel_entities: Vec<usize>,
    pub sel_constraints: Vec<usize>,
    drag: Option<usize>,
    /// Dimension being typed: constraint index, text, screen position.
    dim_edit: Option<(usize, String, Pos2)>,
    last: Option<Sketch>,
    pub dof: Option<usize>,
    pub report: Option<SolveReport>,
    labels: Vec<(Rect, usize)>,
}

impl SketchEdit {
    pub fn new(id: FeatureId) -> Self {
        SketchEdit {
            id,
            tool: Tool::Select,
            pts: vec![],
            rect_start: None,
            sel_points: vec![],
            sel_entities: vec![],
            sel_constraints: vec![],
            drag: None,
            dim_edit: None,
            last: None,
            dof: None,
            report: None,
            labels: vec![],
        }
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn clear_selection(&mut self) {
        self.sel_points.clear();
        self.sel_entities.clear();
        self.sel_constraints.clear();
        self.pts.clear();
        self.rect_start = None;
        self.dim_edit = None;
    }

    fn cancel_tool(&mut self) {
        self.pts.clear();
        self.rect_start = None;
    }

    pub fn set_tool(&mut self, t: Tool) {
        self.tool = t;
        self.cancel_tool();
    }

    /// Solves the sketch in place after it changed, and counts free degrees of freedom.
    pub fn solve_if_changed(&mut self, sk: &mut Sketch, vars: &Vars) {
        if self.last.as_ref() == Some(sk) {
            return;
        }
        let rep = sketch::solve(sk, vars, self.drag);
        if self.drag.is_none() {
            self.dof = Some(sk.free_dof(vars));
        }
        self.report = Some(rep);
        // keep selections valid
        let (np, ne, nc) = (sk.points.len(), sk.entities.len(), sk.constraints.len());
        self.sel_points.retain(|&p| p < np);
        self.sel_entities.retain(|&e| e < ne);
        self.sel_constraints.retain(|&c| c < nc);
        self.pts.retain(|&p| p < np);
        self.last = Some(sk.clone());
    }
}

/// Plane, offset (mm) and the sketch, as used for drawing.
pub struct SketchFrame {
    pub plane: PlaneKind,
    pub offset: f64,
}

impl SketchFrame {
    pub fn world(&self, p: V2) -> Vec3 {
        let n = DVec3::from(self.plane.frame().2);
        (DVec3::from(self.plane.to_world(p[0], p[1], 0.0)) + n * self.offset).as_vec3()
    }
    /// Where a screen ray meets the sketch plane, in sketch coordinates.
    pub fn hit(&self, view: &View, pos: Pos2) -> Option<V2> {
        let (o, d) = view.ray(pos);
        let n = DVec3::from(self.plane.frame().2);
        let (o, d) = (o.as_dvec3(), d.as_dvec3());
        let den = d.dot(n);
        if den.abs() < 1e-9 {
            return None;
        }
        let t = (self.offset - o.dot(n)) / den;
        let p = o + d * t;
        let l = self.plane.to_local(p.to_array());
        Some([l[0], l[1]])
    }
    pub fn screen(&self, view: &View, p: V2) -> Option<Pos2> {
        view.project(self.world(p))
    }
}

const SNAP_PX: f32 = 9.0;
const COL_LINE: Color32 = Color32::from_rgb(235, 235, 240);
const COL_CONSTR: Color32 = Color32::from_rgb(200, 140, 60);
const COL_SEL: Color32 = Color32::from_rgb(80, 200, 255);
const COL_DIM: Color32 = Color32::from_rgb(140, 220, 140);

fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

/// Grid snapping step (mm) for the current zoom.
pub fn snap_step(cam_dist: f32) -> f64 {
    let raw = (cam_dist / 160.0).max(0.01) as f64;
    let e = raw.log10().floor();
    let base = 10f64.powf(e);
    let m = raw / base;
    base * if m < 2.0 { 1.0 } else if m < 5.0 { 2.0 } else { 5.0 }
}

fn snap(v: V2, step: f64) -> V2 {
    [(v[0] / step).round() * step, (v[1] / step).round() * step]
}

/// Where a constraint's label goes (in sketch coordinates) and its text.
fn label_of(sk: &Sketch, c: &Constraint, vars: &Vars) -> Option<(V2, String, bool)> {
    let mid = |e: usize| -> Option<V2> {
        let pl = sketch::entity_polyline(sk, sk.entities.get(e)?);
        Some(if pl.len() == 2 { [(pl[0][0] + pl[1][0]) / 2.0, (pl[0][1] + pl[1][1]) / 2.0] } else { pl[pl.len() / 2] })
    };
    let val = |v: &String| match expr::eval(v, vars) {
        Ok(x) if v.trim() == expr::fmt(x) => expr::fmt(x),
        Ok(x) => format!("{v} = {}", expr::fmt(x)),
        Err(_) => format!("{v} (?)"),
    };
    Some(match c {
        Constraint::Length { line, value } => (mid(*line)?, val(value), true),
        Constraint::Distance { a, b, value } | Constraint::HDistance { a, b, value } | Constraint::VDistance { a, b, value } => {
            let (pa, pb) = (sk.p(*a), sk.p(*b));
            ([(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0], val(value), true)
        }
        Constraint::Radius { circle, value } | Constraint::Diameter { circle, value } => {
            let p = match sk.entities.get(*circle)? {
                Entity::Circle { c, r, .. } => {
                    let cc = sk.p(*c);
                    [cc[0] + r * 0.7071, cc[1] + r * 0.7071]
                }
                e => {
                    let pl = sketch::entity_polyline(sk, e);
                    pl[pl.len() / 2]
                }
            };
            let pre = if matches!(c, Constraint::Diameter { .. }) { "D " } else { "R " };
            (p, format!("{pre}{}", val(value)), true)
        }
        Constraint::Angle { e1, value, .. } => (mid(*e1)?, format!("{} deg", val(value)), true),
        Constraint::Horizontal { line } => (mid(*line)?, "H".into(), false),
        Constraint::Vertical { line } => (mid(*line)?, "V".into(), false),
        Constraint::Parallel { e1, .. } => (mid(*e1)?, "//".into(), false),
        Constraint::Perpendicular { e1, .. } => (mid(*e1)?, "L".into(), false),
        Constraint::Equal { e1, .. } => (mid(*e1)?, "=".into(), false),
        Constraint::Tangent { line, .. } => (mid(*line)?, "T".into(), false),
        Constraint::PointOnLine { p, .. } => (sk.p(*p), "on".into(), false),
        Constraint::Coincident { a, .. } => (sk.p(*a), "".into(), false),
    })
}

impl App {
    fn sketch_frame(&self, id: FeatureId) -> Option<SketchFrame> {
        let f = self.doc.feature(id)?;
        let crate::model::FeatureKind::Sketch(sk) = &f.kind else { return None };
        let offset = expr::eval(&sk.offset, &self.model.vars).unwrap_or(0.0);
        Some(SketchFrame { plane: sk.plane, offset })
    }

    /// Ribbon contents while a sketch is being edited.
    pub(super) fn sketch_palette(&mut self, ui: &mut egui::Ui) {
        let Some(se) = &mut self.sketch else { return };
        let id = se.id;
        ui.vertical(|ui| {
            ui.label(egui::RichText::new("DRAW").small().weak());
            ui.horizontal(|ui| {
                for (t, name, tip) in Tool::ALL {
                    if ui.selectable_label(se.tool == t, name).on_hover_text(tip).clicked() {
                        se.set_tool(t);
                    }
                }
            });
        });
        ui.separator();
        let mut action: Option<&str> = None;
        ui.vertical(|ui| {
            ui.label(egui::RichText::new("CONSTRAIN (applies to the selection)").small().weak());
            ui.horizontal(|ui| {
                for (name, tip) in [
                    ("Coincident", "Two points, or a point and a line"),
                    ("Horizontal", "Selected lines"),
                    ("Vertical", "Selected lines"),
                    ("Parallel", "Two lines"),
                    ("Perpendicular", "Two lines"),
                    ("Equal", "Two lines, or two circles / arcs"),
                    ("Tangent", "A line and a circle or arc"),
                    ("Fix", "Lock / unlock the selected points"),
                    ("Construction", "Toggle construction (not part of profiles)"),
                ] {
                    if ui.button(name).on_hover_text(tip).clicked() {
                        action = Some(name);
                    }
                }
            });
        });
        ui.separator();
        ui.vertical(|ui| {
            let se = self.sketch.as_ref().unwrap();
            let (txt, col) = match (&se.report, se.dof) {
                (Some(r), _) if !r.ok() => (if let Some(e) = r.errors.first() { e.clone() } else { "Over-constrained: the constraints conflict".to_string() }, crate::theme::ink(240, 110, 100)),
                (_, Some(0)) => ("Fully constrained".to_string(), crate::theme::ink(120, 220, 120)),
                (_, Some(n)) => (format!("{n} degrees of freedom left"), crate::theme::ink(200, 200, 200)),
                _ => (String::new(), Color32::GRAY),
            };
            ui.label(egui::RichText::new(txt).color(col));
            if ui.button(egui::RichText::new("Finish Sketch").strong()).on_hover_text("Esc with nothing selected").clicked() {
                action = Some("Finish");
            }
        });
        if let Some(a) = action {
            if a == "Finish" {
                self.finish_sketch();
            } else {
                self.apply_constraint(id, a);
            }
        }
    }

    fn apply_constraint(&mut self, id: FeatureId, what: &str) {
        let Some(se) = &self.sketch else { return };
        let (pts, ents) = (se.sel_points.clone(), se.sel_entities.clone());
        let Some(sk) = self.doc.sketch_mut(id) else { return };
        let is_line = |sk: &Sketch, e: usize| matches!(sk.entities.get(e), Some(Entity::Line { .. }));
        let is_round = |sk: &Sketch, e: usize| matches!(sk.entities.get(e), Some(Entity::Circle { .. } | Entity::Arc { .. }));
        let mut added = 0;
        let mut msg = String::new();
        match what {
            "Coincident" => {
                if pts.len() == 2 {
                    sk.constraints.push(Constraint::Coincident { a: pts[0], b: pts[1] });
                    added += 1;
                } else if pts.len() == 1 && ents.len() == 1 && is_line(sk, ents[0]) {
                    sk.constraints.push(Constraint::PointOnLine { p: pts[0], line: ents[0] });
                    added += 1;
                } else {
                    msg = "Select two points, or a point and a line.".into();
                }
            }
            "Horizontal" | "Vertical" => {
                let lines: Vec<usize> = ents.iter().copied().filter(|&e| is_line(sk, e)).collect();
                for e in lines {
                    sk.constraints.push(if what == "Horizontal" { Constraint::Horizontal { line: e } } else { Constraint::Vertical { line: e } });
                    added += 1;
                }
                if added == 0 {
                    msg = "Select one or more lines.".into();
                }
            }
            "Parallel" | "Perpendicular" => {
                if ents.len() == 2 && is_line(sk, ents[0]) && is_line(sk, ents[1]) {
                    sk.constraints.push(if what == "Parallel" { Constraint::Parallel { e1: ents[0], e2: ents[1] } } else { Constraint::Perpendicular { e1: ents[0], e2: ents[1] } });
                    added += 1;
                } else {
                    msg = "Select two lines.".into();
                }
            }
            "Equal" => {
                if ents.len() == 2 && (is_line(sk, ents[0]) == is_line(sk, ents[1])) {
                    sk.constraints.push(Constraint::Equal { e1: ents[0], e2: ents[1] });
                    added += 1;
                } else {
                    msg = "Select two lines, or two circles / arcs.".into();
                }
            }
            "Tangent" => {
                let line = ents.iter().copied().find(|&e| is_line(sk, e));
                let round = ents.iter().copied().find(|&e| is_round(sk, e));
                if let (Some(l), Some(c), 2) = (line, round, ents.len()) {
                    sk.constraints.push(Constraint::Tangent { line: l, circle: c });
                    added += 1;
                } else {
                    msg = "Select a line and a circle or arc.".into();
                }
            }
            "Fix" => {
                for &p in pts.iter().filter(|&&p| p != 0) {
                    sk.points[p].fixed = !sk.points[p].fixed;
                    added += 1;
                }
                if added == 0 {
                    msg = "Select points to lock or unlock.".into();
                }
            }
            "Construction" => {
                for &e in &ents {
                    let on = sk.entities[e].is_construction();
                    sk.entities[e].set_construction(!on);
                    added += 1;
                }
                if added == 0 {
                    msg = "Select lines, circles or arcs.".into();
                }
            }
            _ => {}
        }
        self.status = if added > 0 { format!("{what} applied.") } else { msg };
    }

    fn delete_sketch_selection(&mut self, id: FeatureId) {
        let Some(se) = &mut self.sketch else { return };
        let (mut pts, mut ents, mut cons) = (se.sel_points.clone(), se.sel_entities.clone(), se.sel_constraints.clone());
        se.clear_selection();
        let Some(sk) = self.doc.sketch_mut(id) else { return };
        // a point takes the entities that use it with it
        for &p in &pts {
            for (i, e) in sk.entities.iter().enumerate() {
                if e.points().contains(&p) && !ents.contains(&i) {
                    ents.push(i);
                }
            }
        }
        pts.clear();
        cons.sort_unstable();
        for c in cons.into_iter().rev() {
            sk.delete_constraint(c);
        }
        ents.sort_unstable();
        ents.dedup();
        for e in ents.into_iter().rev() {
            sk.delete_entity(e);
        }
    }

    /// Mouse and keyboard handling for the sketch being edited, plus its overlay.
    pub(super) fn sketch_viewport(&mut self, ui: &mut egui::Ui, resp: &Response, view: &View) {
        let Some(id) = self.sketch.as_ref().map(|s| s.id) else { return };
        let Some(fr) = self.sketch_frame(id) else {
            self.sketch = None;
            return;
        };
        let Some(sk) = self.doc.feature(id).and_then(|f| if let crate::model::FeatureKind::Sketch(s) = &f.kind { Some(s.clone()) } else { None }) else { return };
        let vars = self.model.vars.clone();
        let painter = ui.painter_at(view.rect);
        let step = snap_step(self.cam.dist);
        let mouse = resp.hover_pos();
        let mouse_uv = mouse.and_then(|m| fr.hit(view, m));

        // keyboard
        if !ui.ctx().wants_keyboard_input() {
            let key = |k: Key| ui.input(|i| i.key_pressed(k) && i.modifiers.is_none());
            let se = self.sketch.as_mut().unwrap();
            for (k, t) in [(Key::S, Tool::Select), (Key::L, Tool::Line), (Key::R, Tool::Rect), (Key::C, Tool::Circle), (Key::A, Tool::Arc), (Key::D, Tool::Dimension)] {
                if key(k) {
                    se.set_tool(t);
                }
            }
            if key(Key::Escape) {
                if !se.pts.is_empty() || se.rect_start.is_some() {
                    se.cancel_tool();
                } else if se.tool != Tool::Select {
                    se.set_tool(Tool::Select);
                } else if !se.sel_points.is_empty() || !se.sel_entities.is_empty() || !se.sel_constraints.is_empty() {
                    se.clear_selection();
                } else {
                    self.finish_sketch();
                    return;
                }
            }
            if key(Key::Delete) || key(Key::Backspace) {
                self.delete_sketch_selection(id);
            }
        }

        // what is under the mouse
        let hit = |m: Pos2, labels: &[(Rect, usize)]| -> Option<Hit> {
            let mut best: Option<(f32, Hit)> = None;
            for (i, _) in sk.points.iter().enumerate() {
                if let Some(s) = fr.screen(view, sk.p(i)) {
                    let d = (s - m).length();
                    if d < SNAP_PX && best.is_none_or(|b| d < b.0) {
                        best = Some((d, Hit::Point(i)));
                    }
                }
            }
            if best.is_some() {
                return best.map(|b| b.1);
            }
            for (r, c) in labels {
                if r.expand(2.0).contains(m) {
                    return Some(Hit::Constraint(*c));
                }
            }
            for (i, e) in sk.entities.iter().enumerate() {
                let pl: Vec<Pos2> = sketch::entity_polyline(&sk, e).iter().filter_map(|p| fr.screen(view, *p)).collect();
                for w in pl.windows(2) {
                    let d = seg_dist(m, w[0], w[1]);
                    if d < 6.0 && best.is_none_or(|b| d < b.0) {
                        best = Some((d, Hit::Entity(i)));
                    }
                }
            }
            best.map(|b| b.1)
        };
        let labels = self.sketch.as_ref().unwrap().labels.clone();
        let hovered = mouse.and_then(|m| hit(m, &labels));
        let hovered_point = match hovered {
            Some(Hit::Point(p)) => Some(p),
            _ => None,
        };
        // a new or existing point at the mouse
        let place = |sk: &mut Sketch| -> Option<(usize, bool)> {
            if let Some(p) = hovered_point {
                return Some((p, true));
            }
            mouse_uv.map(|uv| (sk.add_point(snap(uv, step)), false))
        };

        let shift = ui.input(|i| i.modifiers.shift);
        let tool = self.sketch.as_ref().unwrap().tool;
        let clicked = resp.clicked_by(egui::PointerButton::Primary);
        if resp.clicked_by(egui::PointerButton::Secondary) {
            self.sketch.as_mut().unwrap().cancel_tool();
        }
        let double = resp.double_clicked();
        match tool {
            Tool::Select => {
                let se = self.sketch.as_mut().unwrap();
                if double {
                    if let Some(Hit::Constraint(c)) = hovered {
                        if let Some(v) = sk.constraints[c].value() {
                            se.dim_edit = Some((c, v.clone(), mouse.unwrap_or_default()));
                        }
                    }
                } else if clicked {
                    if !shift {
                        se.sel_points.clear();
                        se.sel_entities.clear();
                        se.sel_constraints.clear();
                    }
                    let toggle = |v: &mut Vec<usize>, x: usize| {
                        if let Some(i) = v.iter().position(|&y| y == x) {
                            v.remove(i);
                        } else {
                            v.push(x);
                        }
                    };
                    match hovered {
                        Some(Hit::Point(p)) => toggle(&mut se.sel_points, p),
                        Some(Hit::Entity(e)) => toggle(&mut se.sel_entities, e),
                        Some(Hit::Constraint(c)) => toggle(&mut se.sel_constraints, c),
                        None => {}
                    }
                }
                // dragging a point
                if resp.drag_started_by(egui::PointerButton::Primary) {
                    if let Some(p) = hovered_point.filter(|&p| p != 0 && !sk.points[p].fixed) {
                        se.drag = Some(p);
                    }
                }
                if let Some(p) = se.drag {
                    if resp.dragged_by(egui::PointerButton::Primary) {
                        if let (Some(uv), Some(skm)) = (mouse_uv, self.doc.sketch_mut(id)) {
                            let uv = snap(uv, step / 2.0);
                            skm.points[p].x = uv[0];
                            skm.points[p].y = uv[1];
                        }
                    } else {
                        se.drag = None;
                        se.last = None; // re-solve without the drag and recount freedom
                    }
                }
            }
            Tool::Line if clicked => {
                let se_pts = self.sketch.as_ref().unwrap().pts.clone();
                let Some(skm) = self.doc.sketch_mut(id) else { return };
                if let Some((p, existed)) = place(skm) {
                    let mut pts = se_pts;
                    if let Some(&a) = pts.last() {
                        if a != p && dist(skm.p(a), skm.p(p)) > 1e-9 {
                            let l = skm.add_line(a, p);
                            let (pa, pb) = (skm.p(a), skm.p(p));
                            let (dx, dy) = ((pb[0] - pa[0]).abs(), (pb[1] - pa[1]).abs());
                            if dy < 1e-9 || dy / dx.max(1e-12) < 0.035 {
                                skm.constraints.push(Constraint::Horizontal { line: l });
                            } else if dx < 1e-9 || dx / dy.max(1e-12) < 0.035 {
                                skm.constraints.push(Constraint::Vertical { line: l });
                            }
                            // closing the loop on the first point ends the chain
                            if existed && pts.first() == Some(&p) {
                                pts.clear();
                            } else {
                                pts = vec![p];
                            }
                        }
                    } else {
                        pts = vec![p];
                    }
                    self.sketch.as_mut().unwrap().pts = pts;
                }
            }
            Tool::Rect if clicked => {
                let start = self.sketch.as_ref().unwrap().rect_start;
                match (start, mouse_uv) {
                    (None, Some(uv)) => {
                        let at = hovered_point.map(|p| sk.p(p)).unwrap_or(snap(uv, step));
                        self.sketch.as_mut().unwrap().rect_start = Some((at, hovered_point));
                    }
                    (Some((a, snapped)), Some(uv)) => {
                        let b = hovered_point.map(|p| sk.p(p)).unwrap_or(snap(uv, step));
                        if (a[0] - b[0]).abs() > 1e-9 && (a[1] - b[1]).abs() > 1e-9 {
                            if let Some(skm) = self.doc.sketch_mut(id) {
                                let first = skm.points.len();
                                skm.add_rect(a, b);
                                if let Some(p) = snapped {
                                    skm.constraints.push(Constraint::Coincident { a: p, b: first });
                                }
                                if let Some(p) = hovered_point {
                                    skm.constraints.push(Constraint::Coincident { a: p, b: first + 2 });
                                }
                            }
                        }
                        self.sketch.as_mut().unwrap().rect_start = None;
                    }
                    _ => {}
                }
            }
            Tool::Circle if clicked => {
                let pts = self.sketch.as_ref().unwrap().pts.clone();
                let Some(skm) = self.doc.sketch_mut(id) else { return };
                if pts.is_empty() {
                    if let Some((c, _)) = place(skm) {
                        self.sketch.as_mut().unwrap().pts = vec![c];
                    }
                } else if let Some(uv) = mouse_uv {
                    let c = pts[0];
                    let r = dist(skm.p(c), hovered_point.map(|p| skm.p(p)).unwrap_or(snap(uv, step)));
                    if r > 1e-6 {
                        skm.add_circle(c, r);
                    }
                    self.sketch.as_mut().unwrap().pts.clear();
                }
            }
            Tool::Arc if clicked => {
                let mut pts = self.sketch.as_ref().unwrap().pts.clone();
                let Some(skm) = self.doc.sketch_mut(id) else { return };
                if pts.len() < 2 {
                    if let Some((p, _)) = place(skm) {
                        pts.push(p);
                    }
                } else if let Some(uv) = mouse_uv {
                    let (c, a) = (pts[0], pts[1]);
                    let r = dist(skm.p(c), skm.p(a));
                    let b = match hovered_point {
                        Some(p) => p,
                        None => {
                            // put the end on the circle through the start
                            let cc = skm.p(c);
                            let ang = (uv[1] - cc[1]).atan2(uv[0] - cc[0]);
                            skm.add_point([cc[0] + r * ang.cos(), cc[1] + r * ang.sin()])
                        }
                    };
                    if b != a && r > 1e-6 {
                        skm.add_arc(c, a, b);
                    }
                    pts.clear();
                }
                self.sketch.as_mut().unwrap().pts = pts;
            }
            Tool::Dimension if clicked => {
                let mut pts = self.sketch.as_ref().unwrap().pts.clone();
                let Some(skm) = self.doc.sketch_mut(id) else { return };
                let mut made: Option<usize> = None;
                match hovered {
                    Some(Hit::Point(p)) => {
                        if let Some(&a) = pts.first() {
                            if a != p {
                                let v = dist(skm.p(a), skm.p(p));
                                skm.constraints.push(Constraint::Distance { a, b: p, value: expr::fmt(v) });
                                made = Some(skm.constraints.len() - 1);
                            }
                            pts.clear();
                        } else {
                            pts.push(p);
                        }
                    }
                    Some(Hit::Entity(e)) => {
                        let v = skm.size_of(e);
                        let c = match skm.entities[e] {
                            Entity::Line { .. } => Constraint::Length { line: e, value: expr::fmt(v) },
                            Entity::Circle { .. } => Constraint::Diameter { circle: e, value: expr::fmt(v * 2.0) },
                            Entity::Arc { .. } => Constraint::Radius { circle: e, value: expr::fmt(v) },
                        };
                        skm.constraints.push(c);
                        made = Some(skm.constraints.len() - 1);
                        pts.clear();
                    }
                    _ => pts.clear(),
                }
                let se = self.sketch.as_mut().unwrap();
                se.pts = pts;
                if let (Some(c), Some(m)) = (made, mouse) {
                    let v = self.doc.sketch_mut(id).unwrap().constraints[c].value().cloned().unwrap_or_default();
                    se.dim_edit = Some((c, v, m));
                }
            }
            _ => {}
        }

        // ------------------------------------------------ draw
        let Some(sk) = self.doc.feature(id).and_then(|f| if let crate::model::FeatureKind::Sketch(s) = &f.kind { Some(s.clone()) } else { None }) else { return };
        let se = self.sketch.as_ref().unwrap();
        // closed regions, lightly filled
        for p in sketch::profiles(&sk) {
            let tris = crate::solid::triangulate(&p.outer, &p.holes);
            let mut all = p.outer.clone();
            for h in &p.holes {
                all.extend_from_slice(h);
            }
            let scr: Vec<Option<Pos2>> = all.iter().map(|q| fr.screen(view, *q)).collect();
            let mut mesh = egui::Mesh::default();
            let col = Color32::from_rgba_unmultiplied(90, 150, 230, if p.depth % 2 == 0 { 38 } else { 18 });
            for t in tris {
                if let (Some(a), Some(b), Some(c)) = (scr[t[0]], scr[t[1]], scr[t[2]]) {
                    let i = mesh.vertices.len() as u32;
                    for v in [a, b, c] {
                        mesh.colored_vertex(v, col);
                    }
                    mesh.add_triangle(i, i + 1, i + 2);
                }
            }
            painter.add(egui::Shape::mesh(mesh));
        }
        draw_sketch(&painter, view, &fr, &sk, Some(se), hovered);
        // constraint labels
        let mut new_labels = vec![];
        for (ci, c) in sk.constraints.iter().enumerate() {
            let Some((at, text, is_dim)) = label_of(&sk, c, &vars) else { continue };
            if text.is_empty() {
                continue;
            }
            let Some(s) = fr.screen(view, at) else { continue };
            let s = s + vec2(0.0, if is_dim { -12.0 } else { 10.0 });
            let selected = se.sel_constraints.contains(&ci);
            let col = if selected { COL_SEL } else if is_dim { COL_DIM } else { COL_CONSTR };
            let galley = painter.layout_no_wrap(text, FontId::proportional(if is_dim { 13.0 } else { 11.0 }), col);
            let r = Rect::from_center_size(s, galley.size() + vec2(6.0, 2.0));
            painter.rect_filled(r, 3.0, Color32::from_rgba_unmultiplied(25, 27, 32, 200));
            painter.galley(r.min + vec2(3.0, 1.0), galley, col);
            new_labels.push((r, ci));
        }
        // tool previews
        let mouse_snapped = mouse_uv.map(|uv| hovered_point.map(|p| sk.p(p)).unwrap_or(snap(uv, step)));
        let preview = Stroke::new(1.0_f32, Color32::from_rgb(255, 210, 90));
        if let Some(m) = mouse_snapped {
            let line = |a: V2, b: V2| {
                if let (Some(sa), Some(sb)) = (fr.screen(view, a), fr.screen(view, b)) {
                    painter.line_segment([sa, sb], preview);
                }
            };
            match se.tool {
                Tool::Line => {
                    if let Some(&a) = se.pts.last() {
                        line(sk.p(a), m);
                    }
                }
                Tool::Rect => {
                    if let Some((a, _)) = se.rect_start {
                        let (b, c) = ([m[0], a[1]], [a[0], m[1]]);
                        line(a, b);
                        line(b, m);
                        line(m, c);
                        line(c, a);
                        if let Some(s) = fr.screen(view, m) {
                            painter.text(s + vec2(12.0, 12.0), Align2::LEFT_TOP, format!("{} x {}", expr::fmt((m[0] - a[0]).abs()), expr::fmt((m[1] - a[1]).abs())), FontId::proportional(12.0), Color32::from_rgb(255, 210, 90));
                        }
                    }
                }
                Tool::Circle | Tool::Arc => {
                    if let Some(&c) = se.pts.first() {
                        let cc = sk.p(c);
                        let r = if se.tool == Tool::Arc && se.pts.len() > 1 { dist(cc, sk.p(se.pts[1])) } else { dist(cc, m) };
                        let pl = sketch::circle_points(cc, r);
                        for i in 0..pl.len() {
                            line(pl[i], pl[(i + 1) % pl.len()]);
                        }
                        if let Some(s) = fr.screen(view, m) {
                            painter.text(s + vec2(12.0, 12.0), Align2::LEFT_TOP, format!("R {}", expr::fmt(r)), FontId::proportional(12.0), Color32::from_rgb(255, 210, 90));
                        }
                    }
                }
                _ => {}
            }
            // snap marker and coordinates
            if let Some(s) = fr.screen(view, m) {
                if se.tool != Tool::Select {
                    painter.circle_stroke(s, 3.0, Stroke::new(1.0_f32, Color32::from_rgb(255, 210, 90)));
                    painter.text(view.rect.left_bottom() + vec2(10.0, -10.0), Align2::LEFT_BOTTOM, format!("u {}  v {}  (snap {} mm)", expr::fmt(m[0]), expr::fmt(m[1]), expr::fmt(step)), FontId::monospace(12.0), Color32::from_gray(200));
                }
            }
        }
        self.sketch.as_mut().unwrap().labels = new_labels;

        // typing a dimension value
        self.dim_editor(ui, id, &vars);
    }

    fn dim_editor(&mut self, ui: &mut egui::Ui, id: FeatureId, vars: &Vars) {
        let Some((c, mut text, at)) = self.sketch.as_mut().and_then(|s| s.dim_edit.take()) else { return };
        let mut done = false;
        let mut keep = true;
        egui::Area::new(egui::Id::new("dim_edit")).fixed_pos(at + vec2(8.0, 8.0)).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.label("Dimension (mm, or a parameter expression)");
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(160.0));
                r.request_focus();
                match expr::eval(&text, vars) {
                    Ok(v) => ui.label(egui::RichText::new(format!("= {}", expr::fmt(v))).weak()),
                    Err(e) => ui.label(egui::RichText::new(e).color(crate::theme::ink(240, 110, 100))),
                };
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    done = true;
                }
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    keep = false;
                }
            });
        });
        if done {
            if expr::eval(&text, vars).is_ok() {
                if let Some(v) = self.doc.sketch_mut(id).and_then(|s| s.constraints.get_mut(c)).and_then(|c| c.value_mut()) {
                    *v = text;
                }
                return;
            }
            self.status = "That value can't be used. Fix it or press Esc.".into();
        }
        if keep {
            if let Some(se) = &mut self.sketch {
                se.dim_edit = Some((c, text, at));
            }
        }
    }

    /// Sketches that are not being edited, drawn faintly in 3D.
    pub(super) fn draw_other_sketches(&self, painter: &egui::Painter, view: &View) {
        if !self.show_sketches {
            return;
        }
        let editing = self.sketch.as_ref().map(|s| s.id);
        let n = self.doc.active_len();
        for f in &self.doc.features[..n] {
            if Some(f.id) == editing || f.suppressed {
                continue;
            }
            let Some(ss) = self.model.sketches.get(&f.id) else { continue };
            // a sketch used by a solid is hidden unless selected
            let used = self.doc.features[..n].iter().any(|g| g.kind.sketch_ref() == Some(f.id));
            let selected = self.sel == super::Sel::Feature(f.id);
            if used && !selected {
                continue;
            }
            let fr = SketchFrame { plane: ss.sketch.plane, offset: ss.offset };
            draw_sketch(painter, view, &fr, &ss.sketch, None, None);
        }
    }
}

fn draw_sketch(painter: &egui::Painter, view: &View, fr: &SketchFrame, sk: &Sketch, se: Option<&SketchEdit>, hovered: Option<Hit>) {
    let editing = se.is_some();
    for (i, e) in sk.entities.iter().enumerate() {
        let pl: Vec<Pos2> = sketch::entity_polyline(sk, e).iter().filter_map(|p| fr.screen(view, *p)).collect();
        let sel = se.is_some_and(|s| s.sel_entities.contains(&i));
        let hov = hovered == Some(Hit::Entity(i));
        let col = if sel {
            COL_SEL
        } else if e.is_construction() {
            COL_CONSTR
        } else if editing {
            COL_LINE
        } else {
            Color32::from_rgb(170, 180, 200)
        };
        let w = if hov || sel { 2.5 } else { 1.5_f32 };
        if e.is_construction() {
            // dashed
            for (k, s) in pl.windows(2).enumerate() {
                if k % 2 == 0 || pl.len() == 2 {
                    painter.extend(egui::Shape::dashed_line(&[s[0], s[1]], Stroke::new(w, col), 6.0, 4.0));
                }
            }
        } else {
            painter.add(egui::Shape::line(pl, Stroke::new(w, col)));
        }
    }
    if !editing {
        return;
    }
    let se = se.unwrap();
    for (i, p) in sk.points.iter().enumerate() {
        let Some(s) = fr.screen(view, sk.p(i)) else { continue };
        let sel = se.sel_points.contains(&i);
        let hov = hovered == Some(Hit::Point(i));
        let col = if sel {
            COL_SEL
        } else if i == 0 {
            Color32::from_rgb(255, 120, 90)
        } else if p.fixed {
            Color32::from_rgb(220, 80, 80)
        } else {
            Color32::from_gray(230)
        };
        let r = if hov || sel { 4.5 } else { 3.0 };
        painter.rect_filled(Rect::from_center_size(s, vec2(r * 2.0, r * 2.0)), 1.0, col);
        if i == 0 {
            painter.text(s + vec2(6.0, 6.0), Align2::LEFT_TOP, "origin", FontId::proportional(10.0), Color32::from_gray(160));
        }
    }
    // the sketch axes through the origin
    if let (Some(o), Some(u), Some(v)) = (fr.screen(view, [0.0, 0.0]), fr.screen(view, [1.0, 0.0]), fr.screen(view, [0.0, 1.0])) {
        let du = (u - o).normalized() * 40.0;
        let dv = (v - o).normalized() * 40.0;
        painter.line_segment([o, o + du], Stroke::new(1.0_f32, Color32::from_rgb(230, 90, 90)));
        painter.line_segment([o, o + dv], Stroke::new(1.0_f32, Color32::from_rgb(110, 200, 110)));
        let _ = pos2(0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_steps_are_round_numbers() {
        assert_eq!(snap_step(320.0), 2.0);
        assert_eq!(snap_step(160.0), 1.0);
        assert_eq!(snap_step(1600.0), 10.0);
        assert_eq!(snap_step(80.0), 0.5);
        assert_eq!(snap([1.26, -3.74], 0.5), [1.5, -3.5]);
    }
}
