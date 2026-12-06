//! The Motion Study window: joint sliders, a keyframed timeline with play and scrub,
//! collision checks (live, through joint ranges, through the timeline) and the reach envelope.

use super::App;
use crate::geo::Geo;
use crate::model::{BodyId, JointKind};
use crate::motion::{self, Reach, Scene};
use eframe::egui::{self, Color32, RichText};
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

pub const HIT_TINT: [f32; 3] = [1.0, 0.1, 0.1];
const REACH_COLOR: [f32; 3] = [1.0, 0.85, 0.2];

pub struct MotionState {
    pub open: bool,
    /// Timeline position (s).
    pub time: f64,
    /// (input time when play started, timeline time then).
    pub playing: Option<(f64, f64)>,
    pub looped: bool,
    /// Check collisions whenever the pose changes.
    pub live: bool,
    /// Skip pairs joined directly by a joint (they share a pin).
    pub skip_joined: bool,
    scene: Option<(u64, Scene)>,
    pose_key: u64,
    /// Pairs colliding in the current pose.
    pub hits: Vec<(BodyId, BodyId)>,
    /// Results of the last sweep.
    pub sweep: Vec<String>,
    /// Bodies that collided somewhere in the last sweep.
    sweep_bodies: HashSet<BodyId>,
    end: Option<BodyId>,
    pub reach: Option<Reach>,
}

impl Default for MotionState {
    fn default() -> Self {
        MotionState { open: false, time: 0.0, playing: None, looped: true, live: true, skip_joined: true, scene: None, pose_key: 0, hits: vec![], sweep: vec![], sweep_bodies: HashSet::new(), end: None, reach: None }
    }
}

impl App {
    fn motion_scene_key(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (std::sync::Arc::as_ptr(&self.model) as usize).hash(&mut h);
        self.motion.skip_joined.hash(&mut h);
        for b in &self.model.bodies {
            self.visible(b.id).hash(&mut h);
        }
        for j in &self.doc.joints {
            (j.parent, j.child).hash(&mut h);
        }
        h.finish()
    }

    /// Rebuilds the collision scene when the bodies changed.
    fn ensure_motion_scene(&mut self) {
        let key = self.motion_scene_key();
        if self.motion.scene.as_ref().is_none_or(|(k, _)| *k != key) {
            self.motion.scene = Some((key, Scene::new(&self.doc, &self.model, self.motion.skip_joined)));
            self.motion.pose_key = 0;
        }
    }

    /// Plays the timeline and keeps the live collision check up to date. Call every frame.
    pub(super) fn tick_motion(&mut self, ctx: &egui::Context) {
        if let Some((t0, from)) = self.motion.playing {
            let dur = motion::duration(&self.doc);
            let mut t = from + ctx.input(|i| i.time) - t0;
            if dur <= 0.0 {
                self.motion.playing = None;
            } else if t > dur {
                if self.motion.looped {
                    t %= dur;
                } else {
                    t = dur;
                    self.motion.playing = None;
                }
            }
            self.motion.time = t;
            motion::apply(&mut self.doc, t);
            ctx.request_repaint();
        }
        if !(self.motion.open && self.motion.live) {
            self.motion.hits.clear();
            return;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.motion_scene_key().hash(&mut h);
        for j in &self.doc.joints {
            j.value.to_bits().hash(&mut h);
            j.origin.map(f64::to_bits).hash(&mut h);
        }
        let key = h.finish();
        if key != self.motion.pose_key {
            self.ensure_motion_scene();
            if let Some((_, scene)) = &self.motion.scene {
                self.motion.hits = scene.hits(&self.doc);
            }
            self.motion.pose_key = key;
        }
    }

    /// Bodies to tint red and reach markers to draw, for the viewport.
    pub(super) fn motion_overlay(&self) -> (HashSet<BodyId>, Option<Geo>) {
        if !self.motion.open {
            return (HashSet::new(), None);
        }
        let mut red: HashSet<BodyId> = self.motion.hits.iter().flat_map(|&(a, b)| [a, b]).collect();
        red.extend(self.motion.sweep_bodies.iter().copied().filter(|_| self.motion.hits.is_empty() && !self.motion.live));
        let size = self.motion.reach.as_ref().map_or(1.0, |r| ((r.hi - r.lo).max_element() / 150.0).max(0.4));
        let marks = self.motion.reach.as_ref().map(|r| motion::markers(&r.points, size, REACH_COLOR));
        (red, marks)
    }

    pub(super) fn motion_overlay_key(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.motion.open.hash(&mut h);
        self.motion.hits.hash(&mut h);
        self.motion.live.hash(&mut h);
        let mut sb: Vec<_> = self.motion.sweep_bodies.iter().collect();
        sb.sort();
        sb.hash(&mut h);
        self.motion.reach.as_ref().map(|r| r.points.len()).hash(&mut h);
        h.finish()
    }

    fn body_name(&self, id: BodyId) -> String {
        self.doc.appearance.get(&id).and_then(|a| a.name.clone()).or_else(|| self.model.body(id).map(|b| b.name.clone())).unwrap_or_else(|| format!("body {id}"))
    }

    pub(super) fn motion_window(&mut self, ctx: &egui::Context) {
        if !self.motion.open {
            return;
        }
        let mut open = true;
        let mut sweep_joints = false;
        let mut sweep_timeline = false;
        let mut show_reach = false;
        egui::Window::new("Motion Study").open(&mut open).default_width(400.0).default_pos([ctx.screen_rect().right() - 740.0, 140.0]).show(ctx, |ui| {
            if self.doc.joints.is_empty() {
                ui.label("Add a joint first: select a body, then Joint on the ribbon.");
                return;
            }
            ui.label(RichText::new("Joints").strong());
            egui::Grid::new("motion_joints").num_columns(2).show(ui, |ui| {
                for j in &mut self.doc.joints {
                    ui.label(&j.name);
                    let unit = if j.kind == JointKind::Revolute { " deg" } else { " mm" };
                    let (lo, hi) = (j.min.min(j.max), j.max.max(j.min));
                    ui.add(egui::Slider::new(&mut j.value, lo..=hi).suffix(unit));
                    ui.end_row();
                }
            });

            ui.separator();
            ui.label(RichText::new("Timeline").strong());
            let dur = motion::duration(&self.doc);
            ui.horizontal(|ui| {
                let playing = self.motion.playing.is_some();
                if ui.add_enabled(self.doc.motion.len() >= 2, egui::Button::new(if playing { "Pause" } else { "Play" })).clicked() {
                    if playing {
                        self.motion.playing = None;
                    } else {
                        let from = if self.motion.time >= dur { 0.0 } else { self.motion.time };
                        self.motion.playing = Some((ui.ctx().input(|i| i.time), from));
                    }
                }
                ui.checkbox(&mut self.motion.looped, "Loop");
                let max = dur.max(1.0) + 1.0;
                if ui.add(egui::Slider::new(&mut self.motion.time, 0.0..=max).suffix(" s").max_decimals(2)).changed() {
                    self.motion.playing = None;
                    if !self.doc.motion.is_empty() {
                        motion::apply(&mut self.doc, self.motion.time);
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Set key here").on_hover_text("Store every joint's value at this time").clicked() {
                    motion::record(&mut self.doc, self.motion.time);
                }
                if ui.button("Key at end + 1 s").on_hover_text("Store the joints one second after the last key").clicked() {
                    let t = if self.doc.motion.is_empty() { 0.0 } else { dur + 1.0 };
                    motion::record(&mut self.doc, t);
                    self.motion.time = t;
                }
            });
            if self.doc.motion.is_empty() {
                ui.label(RichText::new("No keys yet: pose the joints, then Set key here; move on in time, pose again and key again.").weak());
            }
            let mut remove = None;
            let mut go = None;
            for (k, key) in self.doc.motion.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.link(format!("{:.2} s", key.time)).on_hover_text("Go to this key").clicked() {
                        go = Some(key.time);
                    }
                    ui.label(RichText::new(format!("{} joints", key.values.len())).weak());
                    if ui.small_button("x").on_hover_text("Delete this key").clicked() {
                        remove = Some(k);
                    }
                });
            }
            if let Some(k) = remove {
                self.doc.motion.remove(k);
            }
            if let Some(t) = go {
                self.motion.playing = None;
                self.motion.time = t;
                motion::apply(&mut self.doc, t);
            }

            ui.separator();
            ui.label(RichText::new("Collisions").strong());
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.motion.live, "Check while moving");
                ui.checkbox(&mut self.motion.skip_joined, "Ignore jointed pairs").on_hover_text("Bodies joined by a joint usually share a pin; leave them out");
            });
            if self.motion.live {
                if self.motion.hits.is_empty() {
                    ui.colored_label(Color32::from_rgb(120, 220, 120), "No collisions in this pose.");
                }
                for &(a, b) in &self.motion.hits {
                    ui.colored_label(Color32::from_rgb(240, 90, 90), format!("{} hits {}", self.body_name(a), self.body_name(b)));
                }
            }
            ui.horizontal(|ui| {
                sweep_joints = ui.button("Sweep joint ranges").on_hover_text("Move each joint through its whole range and report where bodies collide").clicked();
                sweep_timeline = ui.add_enabled(self.doc.motion.len() >= 2, egui::Button::new("Sweep timeline")).clicked();
            });
            for l in &self.motion.sweep {
                ui.label(l);
            }

            ui.separator();
            ui.label(RichText::new("Reach").strong());
            let movers: Vec<BodyId> = self.doc.joints.iter().map(|j| j.child).collect();
            if self.motion.end.is_none_or(|e| !movers.contains(&e)) {
                // the body whose tip is farthest from the start of its joint chain (the arm's end)
                let reach_of = |b: BodyId| -> f32 {
                    let ch = motion::chain(&self.doc, b);
                    match (ch.first(), motion::tip(&self.doc, &self.model, b)) {
                        (Some(&k), Some(t)) => t.distance(glam::Vec3::from(self.doc.joints[k].origin.map(|v| v as f32))),
                        _ => 0.0,
                    }
                };
                self.motion.end = movers.iter().copied().max_by(|a, b| reach_of(*a).total_cmp(&reach_of(*b)));
            }
            ui.horizontal(|ui| {
                ui.label("Tip of");
                let cur = self.motion.end.map(|e| self.body_name(e)).unwrap_or_default();
                egui::ComboBox::from_id_salt("reach_end").selected_text(cur).show_ui(ui, |ui| {
                    for b in &movers {
                        let n = self.body_name(*b);
                        ui.selectable_value(&mut self.motion.end, Some(*b), n);
                    }
                });
                if self.motion.reach.is_some() {
                    if ui.button("Hide").clicked() {
                        self.motion.reach = None;
                    }
                } else {
                    show_reach = ui.button("Show reach").on_hover_text("Sweep every joint in the chain and mark where the tip can go").clicked();
                }
            });
            if let Some(r) = &self.motion.reach {
                ui.label(format!("Reach {:.1} mm from the first joint; tip spans X {:.0}..{:.0}, Y {:.0}..{:.0}, Z {:.0}..{:.0} mm ({} poses).", r.max_reach, r.lo.x, r.hi.x, r.lo.y, r.hi.y, r.lo.z, r.hi.z, r.points.len()));
            }
        });
        if !open {
            self.motion.open = false;
            self.motion.playing = None;
        }
        if sweep_joints || sweep_timeline {
            self.ensure_motion_scene();
            let found = match &self.motion.scene {
                Some((_, scene)) if sweep_joints => motion::sweep_joints(&self.doc, scene, 72),
                Some((_, scene)) => motion::sweep_timeline(&self.doc, scene, 120),
                None => vec![],
            };
            self.motion.sweep_bodies = found.iter().flat_map(|h| [h.a, h.b]).collect();
            self.motion.sweep = motion::describe(&self.doc, &self.model, &found);
            if self.motion.sweep.is_empty() {
                self.motion.sweep.push(if sweep_joints { "No collisions through any joint's range.".into() } else { "No collisions through the timeline.".into() });
            }
            self.status = format!("Sweep done: {} collision ranges.", found.len());
        }
        if show_reach {
            if let Some(end) = self.motion.end {
                self.motion.reach = motion::reach(&self.doc, &self.model, end, 4000);
                if self.motion.reach.is_none() {
                    self.status = "That body has no joint chain to sweep.".into();
                }
            }
        }
    }
}
