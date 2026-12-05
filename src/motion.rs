//! Motion study: keyframed joint values, collision checks between posed bodies, sweeps
//! through joint ranges or the motion timeline, and the reach envelope of a joint chain.

use crate::geo::Geo;
use crate::model::{self, BodyId, Document, JointKind, Model};
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Joint values at one moment of the motion timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// Seconds from the start.
    pub time: f64,
    /// Joint id -> value (degrees or mm).
    pub values: BTreeMap<u64, f64>,
}

/// Length of the timeline (the last keyframe's time).
pub fn duration(doc: &Document) -> f64 {
    doc.motion.iter().map(|k| k.time).fold(0.0, f64::max)
}

/// Joint values at time `t`: eased between the keyframes around it, held before the first
/// and after the last. Joints no keyframe mentions are left out.
pub fn values_at(doc: &Document, t: f64) -> Vec<(u64, f64)> {
    let mut keys: Vec<&Keyframe> = doc.motion.iter().collect();
    keys.sort_by(|a, b| a.time.total_cmp(&b.time));
    let mut out = vec![];
    for j in &doc.joints {
        let pts: Vec<(f64, f64)> = keys.iter().filter_map(|k| k.values.get(&j.id).map(|v| (k.time, *v))).collect();
        let Some(&(t0, v0)) = pts.first() else { continue };
        let v = if t <= t0 {
            v0
        } else {
            match pts.windows(2).find(|w| t <= w[1].0) {
                Some(w) => {
                    let span = (w[1].0 - w[0].0).max(1e-9);
                    let u = ((t - w[0].0) / span).clamp(0.0, 1.0);
                    let e = u * u * (3.0 - 2.0 * u);
                    w[0].1 + (w[1].1 - w[0].1) * e
                }
                None => pts.last().map_or(v0, |p| p.1),
            }
        };
        out.push((j.id, v.clamp(j.min.min(j.max), j.max.max(j.min))));
    }
    out
}

/// Sets the joints to the timeline at `t`.
pub fn apply(doc: &mut Document, t: f64) {
    for (id, v) in values_at(doc, t) {
        if let Some(j) = doc.joints.iter_mut().find(|j| j.id == id) {
            j.value = v;
        }
    }
}

/// Stores the current joint values as a keyframe at `t` (replacing one at the same time).
pub fn record(doc: &mut Document, t: f64) {
    let values = doc.joints.iter().map(|j| (j.id, j.value)).collect();
    doc.motion.retain(|k| (k.time - t).abs() > 1e-6);
    doc.motion.push(Keyframe { time: t.max(0.0), values });
    doc.motion.sort_by(|a, b| a.time.total_cmp(&b.time));
}

// ------------------------------------------------------------ collisions

/// Uniform grid of triangle indices.
struct Grid {
    cell: f32,
    cells: HashMap<(i32, i32, i32), Vec<u32>>,
}

impl Grid {
    fn key(&self, p: Vec3) -> (i32, i32, i32) {
        ((p.x / self.cell).floor() as i32, (p.y / self.cell).floor() as i32, (p.z / self.cell).floor() as i32)
    }

    fn new(tris: &[[Vec3; 3]], cell: f32) -> Self {
        let mut g = Grid { cell, cells: HashMap::new() };
        for (k, t) in tris.iter().enumerate() {
            let lo = g.key(t[0].min(t[1]).min(t[2]));
            let hi = g.key(t[0].max(t[1]).max(t[2]));
            for x in lo.0..=hi.0 {
                for y in lo.1..=hi.1 {
                    for z in lo.2..=hi.2 {
                        g.cells.entry((x, y, z)).or_default().push(k as u32);
                    }
                }
            }
        }
        g
    }

    fn near(&self, a: Vec3, b: Vec3, out: &mut Vec<u32>) {
        out.clear();
        let lo = self.key(a.min(b));
        let hi = self.key(a.max(b));
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                for z in lo.2..=hi.2 {
                    if let Some(v) = self.cells.get(&(x, y, z)) {
                        out.extend_from_slice(v);
                    }
                }
            }
        }
        out.sort_unstable();
        out.dedup();
    }
}

/// A body ready for collision tests, in its own (unposed) space, shrunk by a small
/// tolerance so faces that only touch don't count.
pub struct Collider {
    pub id: BodyId,
    tris: Vec<[Vec3; 3]>,
    grid: Grid,
    lo: Vec3,
    hi: Vec3,
}

/// Surfaces closer than this (mm) count as touching, not colliding.
pub const TOUCH: f32 = 0.05;

impl Collider {
    pub fn new(id: BodyId, g: &Geo) -> Option<Collider> {
        let normals = g.point_normals();
        let mut tris = vec![];
        for (_, t) in g.triangles() {
            let p = t.map(|i| g.points[i as usize] - normals[i as usize] * TOUCH);
            if (p[1] - p[0]).cross(p[2] - p[0]).length_squared() > 1e-12 {
                tris.push(p);
            }
        }
        if tris.is_empty() {
            return None;
        }
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for t in &tris {
            for p in t {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
        }
        let cell = ((hi - lo).max_element() / 24.0).max(0.5);
        Some(Collider { id, grid: Grid::new(&tris, cell), tris, lo, hi })
    }

    fn world_bounds(&self, m: Mat4) -> (Vec3, Vec3) {
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for i in 0..8 {
            let c = Vec3::new(if i & 1 == 0 { self.lo.x } else { self.hi.x }, if i & 2 == 0 { self.lo.y } else { self.hi.y }, if i & 4 == 0 { self.lo.z } else { self.hi.z });
            let p = m.transform_point3(c);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        (lo, hi)
    }

    /// Does any edge of `other` (moved by `to_me` into this body's space) cross one of my triangles?
    fn edges_cross(&self, other: &Collider, to_me: Mat4) -> bool {
        let mut near = vec![];
        for t in &other.tris {
            let p = t.map(|v| to_me.transform_point3(v));
            if p.iter().all(|v| v.cmplt(self.lo).any() || v.cmpgt(self.hi).any()) && !box_hits_tri(self.lo, self.hi, &p) {
                continue;
            }
            for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
                self.grid.near(a, b, &mut near);
                for &k in &near {
                    if segment_hits(a, b, &self.tris[k as usize]) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Is a point (in my space) inside me? Ray parity along +X.
    fn contains(&self, p: Vec3) -> bool {
        if p.cmplt(self.lo).any() || p.cmpgt(self.hi).any() {
            return false;
        }
        let d = Vec3::new(1.0, 0.000_37, 0.000_61).normalize();
        let hits = self.tris.iter().filter(|t| ray_hit(p, d, t).is_some_and(|s| s > 0.0)).count();
        hits % 2 == 1
    }
}

/// Cheap overlap test between a box and a triangle's bounds.
fn box_hits_tri(lo: Vec3, hi: Vec3, t: &[Vec3; 3]) -> bool {
    let tl = t[0].min(t[1]).min(t[2]);
    let th = t[0].max(t[1]).max(t[2]);
    tl.cmple(hi).all() && th.cmpge(lo).all()
}

fn ray_hit(o: Vec3, d: Vec3, t: &[Vec3; 3]) -> Option<f32> {
    let e1 = t[1] - t[0];
    let e2 = t[2] - t[0];
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - t[0];
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    Some(e2.dot(q) * inv)
}

/// Does the segment a-b pass through the triangle (not just lie in its plane)?
fn segment_hits(a: Vec3, b: Vec3, t: &[Vec3; 3]) -> bool {
    let d = b - a;
    let n = (t[1] - t[0]).cross(t[2] - t[0]);
    if n.dot(d).abs() < 1e-9 * n.length() * d.length() {
        return false; // parallel or in the plane: touching, not crossing
    }
    ray_hit(a, d, t).is_some_and(|s| (0.0..=1.0).contains(&s))
}

/// Do two posed colliders overlap?
pub fn overlap(a: &Collider, ma: Mat4, b: &Collider, mb: Mat4) -> bool {
    let (alo, ahi) = a.world_bounds(ma);
    let (blo, bhi) = b.world_bounds(mb);
    if alo.cmpgt(bhi).any() || blo.cmpgt(ahi).any() {
        return false;
    }
    let b_to_a = ma.inverse() * mb;
    let a_to_b = b_to_a.inverse();
    if a.edges_cross(b, b_to_a) || b.edges_cross(a, a_to_b) {
        return true;
    }
    // one entirely inside the other
    a.contains(b_to_a.transform_point3(b.tris[0][0])) || b.contains(a_to_b.transform_point3(a.tris[0][0]))
}

/// The bodies of a design, ready for repeated collision checks.
pub struct Scene {
    pub colliders: Vec<Collider>,
    /// Pairs joined directly by a joint (they usually share a pin, so they're skipped).
    pub joined: HashSet<(BodyId, BodyId)>,
}

fn pair(a: BodyId, b: BodyId) -> (BodyId, BodyId) {
    (a.min(b), a.max(b))
}

impl Scene {
    /// Visible bodies; `skip_joined` leaves out pairs that a joint connects directly.
    pub fn new(doc: &Document, m: &Model, skip_joined: bool) -> Scene {
        let colliders = m.bodies.iter().filter(|b| doc.appearance.get(&b.id).is_none_or(|a| a.visible)).filter_map(|b| Collider::new(b.id, &b.geo)).collect();
        let joined = if skip_joined { doc.joints.iter().filter_map(|j| j.parent.map(|p| pair(p, j.child))).collect() } else { HashSet::new() };
        Scene { colliders, joined }
    }

    /// Colliding pairs at the document's current joint values.
    pub fn hits(&self, doc: &Document) -> Vec<(BodyId, BodyId)> {
        let pose = model::pose(doc);
        let at = |id: BodyId| pose.get(&id).copied().unwrap_or(Mat4::IDENTITY);
        let mut out = vec![];
        for (i, a) in self.colliders.iter().enumerate() {
            for b in &self.colliders[i + 1..] {
                let p = pair(a.id, b.id);
                if self.joined.contains(&p) {
                    continue;
                }
                if overlap(a, at(a.id), b, at(b.id)) {
                    out.push(p);
                }
            }
        }
        out
    }
}

/// A colliding pair and where in a sweep it collides.
#[derive(Clone, Debug, PartialEq)]
pub struct SweepHit {
    pub a: BodyId,
    pub b: BodyId,
    /// The joint swept (None = the motion timeline).
    pub joint: Option<u64>,
    /// First and last colliding value (degrees, mm or seconds).
    pub first: f64,
    pub last: f64,
}

/// Adds this step's hits: a pair that also collided at the step before extends its range,
/// otherwise a new range starts. Returns the pairs colliding now.
fn collect(found: &mut Vec<SweepHit>, prev: &HashSet<(BodyId, BodyId)>, joint: Option<u64>, v: f64, hits: Vec<(BodyId, BodyId)>) -> HashSet<(BodyId, BodyId)> {
    for &(a, b) in &hits {
        let open = if prev.contains(&(a, b)) { found.iter_mut().rev().find(|h| h.a == a && h.b == b && h.joint == joint) } else { None };
        match open {
            Some(h) => h.last = v,
            None => found.push(SweepHit { a, b, joint, first: v, last: v }),
        }
    }
    hits.into_iter().collect()
}

/// Moves each joint on its own through its range (the others stay put), in `steps` steps.
pub fn sweep_joints(doc: &Document, scene: &Scene, steps: usize) -> Vec<SweepHit> {
    let mut found = vec![];
    let mut d = doc.clone();
    for k in 0..doc.joints.len() {
        let j = &doc.joints[k];
        let mut prev = HashSet::new();
        for s in 0..=steps.max(1) {
            let v = j.min + (j.max - j.min) * s as f64 / steps.max(1) as f64;
            d.joints[k].value = v;
            prev = collect(&mut found, &prev, Some(j.id), v, scene.hits(&d));
        }
        d.joints[k].value = j.value;
    }
    found
}

/// Plays the motion timeline in `steps` steps.
pub fn sweep_timeline(doc: &Document, scene: &Scene, steps: usize) -> Vec<SweepHit> {
    let mut found = vec![];
    let mut d = doc.clone();
    let end = duration(doc);
    let mut prev = HashSet::new();
    for s in 0..=steps.max(1) {
        let t = end * s as f64 / steps.max(1) as f64;
        apply(&mut d, t);
        prev = collect(&mut found, &prev, None, t, scene.hits(&d));
    }
    found
}

// ------------------------------------------------------------ reach

/// The joints from the ground down to `end`, root first.
pub fn chain(doc: &Document, end: BodyId) -> Vec<usize> {
    let mut out = vec![];
    let mut b = end;
    while let Some(k) = doc.joints.iter().position(|j| j.child == b) {
        if out.contains(&k) || out.len() > 64 {
            break;
        }
        out.push(k);
        match doc.joints[k].parent {
            Some(p) => b = p,
            None => break,
        }
    }
    out.reverse();
    out
}

/// The tip of a body: its point farthest from the joint that moves it.
pub fn tip(doc: &Document, m: &Model, end: BodyId) -> Option<Vec3> {
    let g = &m.body(end)?.geo;
    let pivot = doc.joints.iter().find(|j| j.child == end).map_or(Vec3::ZERO, |j| Vec3::from(j.origin.map(|v| v as f32)));
    g.points.iter().copied().max_by(|a, b| a.distance_squared(pivot).total_cmp(&b.distance_squared(pivot)))
}

/// Reach envelope summary.
#[derive(Clone, Debug, Default)]
pub struct Reach {
    pub points: Vec<Vec3>,
    /// Farthest tip distance from the first joint's origin (mm).
    pub max_reach: f32,
    pub lo: Vec3,
    pub hi: Vec3,
}

/// Sweeps every joint in the chain to `end` over its range (about `budget` poses in all)
/// and records where the tip goes.
pub fn reach(doc: &Document, m: &Model, end: BodyId, budget: usize) -> Option<Reach> {
    let tip = tip(doc, m, end)?;
    let ch = chain(doc, end);
    if ch.is_empty() {
        return None;
    }
    let per = ((budget.max(2) as f64).powf(1.0 / ch.len() as f64).floor() as usize).max(2);
    let base = Vec3::from(doc.joints[ch[0]].origin.map(|v| v as f32));
    let mut d = doc.clone();
    let mut r = Reach { lo: Vec3::splat(f32::MAX), hi: Vec3::splat(f32::MIN), ..Default::default() };
    let total = per.pow(ch.len() as u32);
    for n in 0..total {
        let mut rest = n;
        for &k in &ch {
            let s = rest % per;
            rest /= per;
            let j = &doc.joints[k];
            d.joints[k].value = j.min + (j.max - j.min) * s as f64 / (per - 1) as f64;
        }
        let pose = model::pose(&d);
        let p = pose.get(&end).copied().unwrap_or(Mat4::IDENTITY).transform_point3(tip);
        r.max_reach = r.max_reach.max(p.distance(base));
        r.lo = r.lo.min(p);
        r.hi = r.hi.max(p);
        r.points.push(p);
    }
    Some(r)
}

/// Small crosses at each point, for drawing in the viewport.
pub fn markers(points: &[Vec3], size: f32, color: [f32; 3]) -> Geo {
    let mut g = Geo::default();
    for &p in points {
        for d in [Vec3::X, Vec3::Y, Vec3::Z] {
            let a = g.add_point(p - d * size);
            let b = g.add_point(p + d * size);
            g.add_polyline(vec![a, b]);
        }
    }
    for pr in &mut g.prims {
        pr.color = color;
    }
    g
}

/// Plain-language sweep results, using body and joint names.
pub fn describe(doc: &Document, m: &Model, hits: &[SweepHit]) -> Vec<String> {
    let body = |id: BodyId| doc.appearance.get(&id).and_then(|a| a.name.clone()).or_else(|| m.body(id).map(|b| b.name.clone())).unwrap_or_else(|| format!("body {id}"));
    hits.iter()
        .map(|h| match h.joint.and_then(|id| doc.joints.iter().find(|j| j.id == id)) {
            Some(j) => {
                let unit = if j.kind == JointKind::Revolute { " deg" } else { " mm" };
                if (h.first - h.last).abs() < 1e-9 {
                    format!("{} hits {} at {} = {:.1}{unit}", body(h.a), body(h.b), j.name, h.first)
                } else {
                    format!("{} hits {} when {} is {:.1} to {:.1}{unit}", body(h.a), body(h.b), j.name, h.first, h.last)
                }
            }
            None => format!("{} hits {} from {:.2} s to {:.2} s", body(h.a), body(h.b), h.first, h.last),
        })
        .collect()
}

/// Text report for `formforge --collisions`: the current pose, every joint's range and the timeline.
pub fn report_text(doc: &Document, m: &Model) -> String {
    let scene = Scene::new(doc, m, true);
    let mut out = String::new();
    let now = scene.hits(doc);
    let body = |id: BodyId| doc.appearance.get(&id).and_then(|a| a.name.clone()).or_else(|| m.body(id).map(|b| b.name.clone())).unwrap_or_default();
    if now.is_empty() {
        out.push_str("current pose: no collisions\n");
    }
    for (a, b) in now {
        out.push_str(&format!("current pose: {} hits {}\n", body(a), body(b)));
    }
    let swept = sweep_joints(doc, &scene, 36);
    if swept.is_empty() {
        out.push_str(&format!("joint ranges ({} joints): no collisions\n", doc.joints.len()));
    }
    for l in describe(doc, m, &swept) {
        out.push_str(&format!("joint range: {l}\n"));
    }
    if !doc.motion.is_empty() {
        let t = sweep_timeline(doc, &scene, 60);
        if t.is_empty() {
            out.push_str(&format!("timeline ({:.1} s): no collisions\n", duration(doc)));
        }
        for l in describe(doc, m, &t) {
            out.push_str(&format!("timeline: {l}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Axis, Joint};

    fn cube(size: f32, at: Vec3) -> Geo {
        crate::prims::make_box(Vec3::splat(size), at, 1)
    }

    #[test]
    fn touching_is_not_colliding() {
        let a = Collider::new(1, &cube(10.0, Vec3::ZERO)).unwrap();
        let b = Collider::new(2, &cube(10.0, Vec3::new(10.0, 0.0, 0.0))).unwrap();
        let i = Mat4::IDENTITY;
        assert!(!overlap(&a, i, &b, i), "faces touching");
        assert!(overlap(&a, i, &b, Mat4::from_translation(Vec3::new(-0.5, 0.0, 0.0))), "0.5 mm into each other");
        assert!(!overlap(&a, i, &b, Mat4::from_translation(Vec3::new(5.0, 0.0, 0.0))));
        // turned 45 degrees about Y: the corner pokes into a
        assert!(overlap(&a, i, &b, Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)) * Mat4::from_rotation_y(0.785) * Mat4::from_translation(Vec3::new(-10.0, 0.0, 0.0))));
        // a small cube fully inside a big one
        let big = Collider::new(3, &cube(40.0, Vec3::ZERO)).unwrap();
        let small = Collider::new(4, &cube(2.0, Vec3::ZERO)).unwrap();
        assert!(overlap(&big, i, &small, i));
        assert!(overlap(&small, i, &big, i));
    }

    /// A base block and an arm plate hinged about Z, 1 mm past the base's top-right edge.
    fn hinge() -> (Document, std::sync::Arc<Model>) {
        let mut doc = Document::default();
        let base = doc.add(model::FeatureKind::Box { size: ["40".into(), "10".into(), "20".into()], position: ["0".into(), "0".into(), "0".into()], op: model::BodyOp::NewBody, target: None, edges: Default::default() });
        let arm = doc.add(model::FeatureKind::Box { size: ["40".into(), "4".into(), "20".into()], position: ["42".into(), "10".into(), "0".into()], op: model::BodyOp::NewBody, target: None, edges: Default::default() });
        let m = model::replay(&doc);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        let (b0, b1) = (m.bodies.iter().find(|b| b.from == base).unwrap().id, m.bodies.iter().find(|b| b.from == arm).unwrap().id);
        let id = doc.new_id();
        doc.joints.push(Joint { id, name: "Hinge".into(), kind: JointKind::Revolute, parent: Some(b0), child: b1, origin: [21.0, 10.0, 0.0], axis: Axis::Z, value: 0.0, min: -120.0, max: 120.0 });
        let m = model::replay(&doc);
        (doc, m)
    }

    #[test]
    fn sweeps_find_the_first_colliding_angle() {
        let (doc, m) = hinge();
        // joined pairs are skipped by default; check them here
        let scene = Scene::new(&doc, &m, false);
        assert!(scene.hits(&doc).is_empty(), "the arm starts clear of the base");
        // 5 degree steps. Turned down past about -95.7 deg the arm's underside cuts the base's
        // right side; turned up past about 104 deg (plus the touch tolerance) it folds onto the top.
        let hits = sweep_joints(&doc, &scene, 48);
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert_eq!((hits[0].first, hits[0].last), (-120.0, -100.0), "{hits:?}");
        assert!(hits[1].first > 100.0 && hits[1].first < 115.0 && hits[1].last == 120.0, "{hits:?}");
        let text = describe(&doc, &m, &hits);
        assert!(text[0].contains("Hinge"), "{text:?}");
        assert!(Scene::new(&doc, &m, true).hits(&doc).is_empty());
        assert!(sweep_joints(&doc, &Scene::new(&doc, &m, true), 12).is_empty(), "joined pairs skipped");
    }

    #[test]
    fn keyframes_ease_and_clamp() {
        let (mut doc, m) = hinge();
        let jid = doc.joints[0].id;
        record(&mut doc, 0.0);
        doc.joints[0].value = 90.0;
        record(&mut doc, 2.0);
        doc.joints[0].value = 500.0; // outside the range
        record(&mut doc, 3.0);
        assert_eq!(doc.motion.len(), 3);
        assert_eq!(duration(&doc), 3.0);
        let at = |d: &Document, t: f64| values_at(d, t).into_iter().find(|(id, _)| *id == jid).unwrap().1;
        assert_eq!(at(&doc, -1.0), 0.0);
        assert!((at(&doc, 1.0) - 45.0).abs() < 1e-9, "halfway, eased");
        assert!(at(&doc, 0.5) < 22.5, "eased in");
        assert_eq!(at(&doc, 10.0), 120.0, "clamped to the joint range");
        doc.joints[0].value = 90.0;
        record(&mut doc, 2.0);
        assert_eq!(doc.motion.len(), 3, "same time replaces");
        apply(&mut doc, 1.0);
        assert!((doc.joints[0].value - 45.0).abs() < 1e-9);
        // timeline sweep from 0 to 120 deg finds no hit going up
        let scene = Scene::new(&doc, &m, false);
        let mut up = doc.clone();
        up.motion.truncate(2);
        assert!(sweep_timeline(&up, &scene, 20).is_empty());
        // and the round trip keeps keyframes
        let back: Document = serde_json::from_str(&serde_json::to_string(&doc).unwrap()).unwrap();
        assert_eq!(back.motion, doc.motion);
    }

    #[test]
    fn reach_of_a_hinged_arm() {
        let (doc, m) = hinge();
        let end = doc.joints[0].child;
        assert_eq!(chain(&doc, end), vec![0]);
        let r = reach(&doc, &m, end, 100).unwrap();
        assert_eq!(r.points.len(), 100);
        // the tip is the far corner of the arm: 41 mm out along X, 4 up, 10 to the side
        let expect = Vec3::new(41.0, 4.0, 10.0).length();
        assert!((r.max_reach - expect).abs() < 0.5, "{} vs {expect}", r.max_reach);
        assert!(r.hi.y > 30.0, "the arm swings up");
        let g = markers(&r.points, 1.0, [1.0, 1.0, 0.0]);
        assert_eq!(g.prims.len(), 300);
    }
}
