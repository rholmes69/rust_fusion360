//! The 3D viewport: bodies, sketches, picking, view cube and camera controls.

use super::{App, Sel};
use crate::camera::{Camera, View};
use crate::geo::Geo;
use crate::model::{self, BodyId};
use crate::render::{FrameData, RenderMesh};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Key, PointerButton, Pos2, Sense, Stroke};
use glam::{Mat4, Vec3};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

const SEL_TINT: [f32; 3] = [0.35, 0.70, 1.0];

/// Ray / triangle intersection (Moller-Trumbore): distance along the ray.
pub fn ray_tri(o: Vec3, d: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let e1 = b - a;
    let e2 = c - a;
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - a;
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t > 0.0).then_some(t)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] * (1.0 - t) + b[i] * t)
}

impl App {
    fn scene_mesh(&mut self) -> Option<Arc<RenderMesh>> {
        let pose = model::pose(&self.doc);
        let sel = self.selected_body();
        // bodies made by the selected feature light up too
        let sel_feature = match self.sel {
            Sel::Feature(f) => Some(f),
            _ => None,
        };
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (Arc::as_ptr(&self.model) as usize).hash(&mut h);
        self.print_marks_key().hash(&mut h);
        self.motion_overlay_key().hash(&mut h);
        for b in &self.model.bodies {
            b.id.hash(&mut h);
            self.visible(b.id).hash(&mut h);
            (Some(b.id) == sel || Some(b.from) == sel_feature).hash(&mut h);
            if let Some(m) = pose.get(&b.id) {
                for v in m.to_cols_array() {
                    v.to_bits().hash(&mut h);
                }
            }
        }
        let key = h.finish();
        if let Some((k, m)) = &self.mesh_cache {
            if *k == key {
                return Some(m.clone());
            }
        }
        let marks = self.print_marks();
        let (red, reach) = self.motion_overlay();
        let mut all = Geo::default();
        for b in &self.model.bodies {
            if !self.visible(b.id) {
                continue;
            }
            let mut g = (*b.geo).clone();
            g.attrs.clear();
            if let Some(m) = pose.get(&b.id) {
                g.transform(*m);
            }
            if Some(b.id) == sel || Some(b.from) == sel_feature {
                for p in &mut g.prims {
                    p.color = mix(p.color, SEL_TINT, 0.45);
                }
            }
            if red.contains(&b.id) {
                for p in &mut g.prims {
                    p.color = mix(p.color, super::motion_ui::HIT_TINT, 0.7);
                }
            }
            if let Some(v) = marks.as_ref().and_then(|m| m.get(&b.id)) {
                for &(i, c) in v {
                    if let Some(p) = g.prims.get_mut(i) {
                        p.color = c;
                    }
                }
            }
            all.merge(&g);
        }
        if let Some(r) = reach {
            all.merge(&r);
        }
        let mesh = Arc::new(RenderMesh::from_geo(&all));
        self.mesh_cache = Some((key, mesh.clone()));
        Some(mesh)
    }

    /// The visible body under a screen position.
    pub fn pick_body(&self, view: &View, at: Pos2) -> Option<BodyId> {
        let (o, d) = view.ray(at);
        let pose = model::pose(&self.doc);
        let mut best: Option<(f32, BodyId)> = None;
        for b in &self.model.bodies {
            if !self.visible(b.id) {
                continue;
            }
            let m = pose.get(&b.id).copied().unwrap_or(Mat4::IDENTITY);
            // ray into the body's own frame
            let inv = m.inverse();
            let (lo, ld) = (inv.transform_point3(o), inv.transform_vector3(d));
            if let Some((mn, mx)) = b.geo.bounds() {
                // quick reject with the bounding box
                let t0 = (mn - lo) / ld;
                let t1 = (mx - lo) / ld;
                let tmin = t0.min(t1).max_element();
                let tmax = t0.max(t1).min_element();
                if tmax < tmin.max(0.0) {
                    continue;
                }
            }
            for (_, t) in b.geo.triangles() {
                let [a, bb, c] = t.map(|i| b.geo.points[i as usize]);
                if let Some(dist) = ray_tri(lo, ld, a, bb, c) {
                    if best.is_none_or(|x| dist < x.0) {
                        best = Some((dist, b.id));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    fn frame_all(&mut self) {
        let mut mn = Vec3::splat(f32::INFINITY);
        let mut mx = Vec3::splat(f32::NEG_INFINITY);
        let pose = model::pose(&self.doc);
        for b in &self.model.bodies {
            if !self.visible(b.id) {
                continue;
            }
            if let Some((a, c)) = b.geo.bounds() {
                let m = pose.get(&b.id).copied().unwrap_or(Mat4::IDENTITY);
                for x in [a.x, c.x] {
                    for y in [a.y, c.y] {
                        for z in [a.z, c.z] {
                            let p = m.transform_point3(Vec3::new(x, y, z));
                            mn = mn.min(p);
                            mx = mx.max(p);
                        }
                    }
                }
            }
        }
        if mn.x.is_finite() {
            self.cam.fit(mn, mx);
        } else {
            self.cam = Camera::default();
        }
    }

    pub(super) fn viewport_ui(&mut self, ui: &mut egui::Ui) {
        // toolbar
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 4)).fill(ui.visuals().window_fill).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.toggle_value(&mut self.show_edges, "Edges").on_hover_text("Outline edges");
                ui.toggle_value(&mut self.show_wire, "Wireframe").on_hover_text("W");
                ui.toggle_value(&mut self.show_grid, "Grid").on_hover_text("G");
                ui.toggle_value(&mut self.show_sketches, "Sketches");
                ui.separator();
                if ui.button("Fit").on_hover_text("F: fit everything in view").clicked() {
                    self.frame_all();
                }
                if ui.button("Home").on_hover_text("H").clicked() {
                    self.cam = Camera::default();
                }
            });
        });

        let rect = ui.available_rect_before_wrap();
        let resp = ui.interact(rect, Id::new("viewport"), Sense::click_and_drag());
        // the 3D picture goes underneath everything drawn below, including the sketch overlay
        let gl_slot = ui.painter_at(rect).add(egui::Shape::Noop);
        if self.frame_pending {
            self.frame_pending = false;
            self.frame_all();
        }
        let view = self.cam.view(rect);

        // sketch editing gets the mouse first
        let sketching = self.sketch.is_some();
        if sketching {
            self.sketch_viewport(ui, &resp, &view);
        }
        let grabbed = self.sketch.as_ref().is_some_and(|s| s.dragging());
        let sketch_tool = self.sketch.as_ref().is_some_and(|s| s.tool != super::Tool::Select);

        // camera
        let shift = ui.input(|i| i.modifiers.shift);
        let d = resp.drag_delta();
        if resp.dragged_by(PointerButton::Primary) && !grabbed {
            if shift {
                self.cam.pan(d.x, d.y, rect.height());
            } else {
                self.cam.orbit(d.x, d.y);
            }
        }
        if resp.dragged_by(PointerButton::Middle) {
            if shift {
                self.cam.orbit(d.x, d.y);
            } else {
                self.cam.pan(d.x, d.y, rect.height());
            }
        }
        if resp.dragged_by(PointerButton::Secondary) {
            self.cam.zoom(-d.y * 4.0);
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.cam.zoom(scroll);
            }
            if !ui.ctx().wants_keyboard_input() && !sketching {
                let k = |key: Key| ui.input(|i| i.key_pressed(key) && i.modifiers.is_none());
                if k(Key::F) {
                    self.frame_all();
                }
                if k(Key::H) {
                    self.cam = Camera::default();
                }
                if k(Key::W) {
                    self.show_wire = !self.show_wire;
                }
                if k(Key::G) {
                    self.show_grid = !self.show_grid;
                }
            }
        }

        // picking bodies (not while sketching)
        if resp.clicked_by(PointerButton::Primary) && !sketching {
            if let Some(p) = resp.interact_pointer_pos() {
                self.sel = match self.pick_body(&view, p) {
                    Some(b) => {
                        let name = self.model.body(b).map(|x| x.name.clone()).unwrap_or_default();
                        self.status = format!("Selected {name}.");
                        Sel::Body(b)
                    }
                    None => Sel::None,
                };
            }
        }

        let mesh = self.scene_mesh();
        let view = self.cam.view(rect);
        let step = crate::app::sketch_ui::snap_step(self.cam.dist) as f32 * 5.0;
        let frame = FrameData {
            vp: view.vp,
            eye: view.eye,
            mesh,
            show_wire: self.show_wire,
            show_points: false,
            show_grid: self.show_grid,
            grid_half: (self.cam.dist * 3.0).clamp(100.0, 20000.0),
            grid_step: step,
            show_edges: self.show_edges,
            bg: crate::theme::viewport_bg(&self.copilot.settings.theme),
        };
        let renderer = self.renderer.clone();
        let cb = eframe::egui_glow::CallbackFn::new(move |_info, painter| {
            if let Ok(mut r) = renderer.lock() {
                r.paint(painter.gl(), &frame);
            }
        });
        ui.painter_at(rect).set(gl_slot, egui::PaintCallback { rect, callback: Arc::new(cb) });

        let painter = ui.painter_at(rect);
        self.draw_other_sketches(&painter, &view);
        self.draw_joints(&painter, &view);

        // heads-up text
        let n = self.doc.active_len();
        let tris: usize = self.model.bodies.iter().map(|b| b.geo.triangles().len()).sum();
        let mut hud = format!("{} bodies   {} triangles", self.model.bodies.len(), tris);
        if n < self.doc.features.len() {
            hud += &format!("   ROLLED BACK: {} of {} features", n, self.doc.features.len());
        }
        if !self.model.errors.is_empty() {
            hud += &format!("   {} feature(s) with errors", self.model.errors.len());
        }
        painter.text(rect.left_top() + vec2(10.0, 8.0), Align2::LEFT_TOP, hud, FontId::proportional(13.0), Color32::from_gray(215));
        if let Some(se) = &self.sketch {
            let name = self.doc.feature(se.id).map(|f| f.name.clone()).unwrap_or_default();
            painter.text(rect.center_top() + vec2(0.0, 8.0), Align2::CENTER_TOP, format!("EDITING {name}"), FontId::proportional(14.0), Color32::from_rgb(255, 210, 90));
        }
        if self.model.bodies.is_empty() && !sketching {
            painter.text(rect.center(), Align2::CENTER_CENTER, "Empty design. Create a sketch, a primitive or a robot part,\nor open File > Samples.", FontId::proportional(15.0), Color32::from_gray(150));
        }
        if sketch_tool {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }

        self.axis_gizmo(&painter, &view);
        self.view_cube(ui, &view);
    }

    fn draw_joints(&self, painter: &egui::Painter, view: &View) {
        let pose = model::pose(&self.doc);
        // joints at the same spot (e.g. a gear riding on an elbow) stack their labels
        let mut labels: Vec<egui::Pos2> = vec![];
        for j in &self.doc.joints {
            let parent = j.parent.and_then(|p| pose.get(&p).copied()).unwrap_or(Mat4::IDENTITY);
            let o = parent.transform_point3(Vec3::from(j.origin.map(|v| v as f32)));
            let ax = parent.transform_vector3(j.axis.vec()).normalize_or(Vec3::Y);
            let Some(s) = view.project(o) else { continue };
            let sel = self.sel == Sel::Joint(j.id);
            let col = if sel { Color32::from_rgb(80, 200, 255) } else { Color32::from_rgb(250, 190, 60) };
            painter.circle_stroke(s, if sel { 7.0 } else { 5.0 }, Stroke::new(2.0_f32, col));
            let len = self.cam.dist * 0.08;
            if let (Some(a), Some(b)) = (view.project(o - ax * len), view.project(o + ax * len)) {
                painter.line_segment([a, b], Stroke::new(1.5_f32, col));
            }
            let stacked = labels.iter().filter(|p| p.distance(s) < 12.0).count() as f32;
            labels.push(s);
            painter.text(s + vec2(9.0, -9.0 - 13.0 * stacked), Align2::LEFT_BOTTOM, &j.name, FontId::proportional(11.0), col);
        }
    }

    fn axis_gizmo(&self, painter: &egui::Painter, view: &View) {
        let c = pos2(view.rect.left() + 46.0, view.rect.bottom() - 46.0);
        for (axis, col, label) in [(Vec3::X, Color32::from_rgb(230, 80, 80), "X"), (Vec3::Y, Color32::from_rgb(110, 210, 110), "Y"), (Vec3::Z, Color32::from_rgb(90, 140, 250), "Z")] {
            let d = vec2(axis.dot(view.right), -axis.dot(view.up)) * 30.0;
            painter.line_segment([c, c + d], Stroke::new(2.0_f32, col));
            painter.text(c + d * 1.25, Align2::CENTER_CENTER, label, FontId::proportional(12.0), col);
        }
    }

    /// A clickable cube in the corner: click a face to look at it.
    fn view_cube(&mut self, ui: &mut egui::Ui, view: &View) {
        let c = pos2(view.rect.right() - 62.0, view.rect.top() + 72.0);
        let s = 26.0;
        let eye_dir = (view.eye - self.cam.target).normalize_or(Vec3::Z);
        let faces = [(Vec3::Y, "TOP"), (Vec3::NEG_Y, "BOTTOM"), (Vec3::Z, "FRONT"), (Vec3::NEG_Z, "BACK"), (Vec3::X, "RIGHT"), (Vec3::NEG_X, "LEFT")];
        let to2 = |p: Vec3| c + vec2(p.dot(view.right), -p.dot(view.up)) * s;
        let resp = ui.interact(egui::Rect::from_center_size(c, vec2(s * 3.6, s * 3.6)), Id::new("viewcube"), Sense::click());
        let mouse = resp.hover_pos();
        let painter = ui.painter_at(view.rect);
        let mut order: Vec<(f32, Vec3, &str)> = faces.iter().map(|(n, l)| (n.dot(eye_dir), *n, *l)).filter(|x| x.0 > 0.05).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut clicked: Option<Vec3> = None;
        for (facing, n, label) in order {
            let (u, v) = if n.y.abs() > 0.5 { (Vec3::X, Vec3::Z) } else { (Vec3::Y, n.cross(Vec3::Y)) };
            let corners: Vec<Pos2> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|(a, b)| to2(n + u * *a + v * *b)).collect();
            let hov = mouse.is_some_and(|m| point_in_quad(m, &corners));
            let shade = (60.0 + 90.0 * facing) as u8;
            let fill = if hov { Color32::from_rgb(70, 130, 200) } else { Color32::from_rgba_unmultiplied(shade, shade + 4, shade + 12, 230) };
            painter.add(egui::Shape::convex_polygon(corners.clone(), fill, Stroke::new(1.0_f32, Color32::from_gray(30))));
            if facing > 0.35 {
                painter.text(to2(n), Align2::CENTER_CENTER, label, FontId::proportional(9.0), Color32::from_gray(235));
            }
            if hov && resp.clicked() {
                clicked = Some(n);
            }
        }
        if let Some(n) = clicked {
            self.cam.look_along(-n);
        }
        // shortcut buttons for the standard views
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(pos2(c.x - 50.0, c.y + 52.0), vec2(110.0, 24.0))));
        child.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if ui.small_button("Iso").on_hover_text("Home view").clicked() {
                let t = self.cam.target;
                let d = self.cam.dist;
                self.cam = Camera::default();
                self.cam.target = t;
                self.cam.dist = d;
            }
            if ui.small_button("Top").clicked() {
                self.cam.look_along(Vec3::NEG_Y);
            }
            if ui.small_button("Front").clicked() {
                self.cam.look_along(Vec3::NEG_Z);
            }
            if ui.small_button("Side").clicked() {
                self.cam.look_along(Vec3::NEG_X);
            }
        });
    }
}

fn point_in_quad(p: Pos2, q: &[Pos2]) -> bool {
    let mut sign = 0.0f32;
    for i in 0..q.len() {
        let (a, b) = (q[i], q[(i + 1) % q.len()]);
        let c = (b - a).x * (p - a).y - (b - a).y * (p - a).x;
        if c.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = c.signum();
        } else if c.signum() != sign {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ray_hits_a_triangle_in_front_only() {
        let (a, b, c) = (Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, -1.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
        assert!((ray_tri(Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z, a, b, c).unwrap() - 5.0).abs() < 1e-6);
        assert!(ray_tri(Vec3::new(0.0, 0.0, 5.0), Vec3::Z, a, b, c).is_none());
        assert!(ray_tri(Vec3::new(3.0, 0.0, 5.0), Vec3::NEG_Z, a, b, c).is_none());
    }

    #[test]
    fn quad_hit_test() {
        let q = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0), pos2(0.0, 10.0)];
        assert!(point_in_quad(pos2(5.0, 5.0), &q));
        assert!(!point_in_quad(pos2(15.0, 5.0), &q));
    }
}
