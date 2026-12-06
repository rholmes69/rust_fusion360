//! Inverse kinematics (cyclic coordinate descent over a joint chain) and the robot arm
//! generator with a servo torque check.

use crate::model::{self, Appearance, Axis, BodyId, BodyOp, Document, FeatureKind, Joint, JointKind, Model, Param};
use crate::sketch::PlaneKind;
use glam::{Mat4, Vec3};

/// The result of an IK solve.
#[derive(Clone, Debug)]
pub struct Solve {
    /// (joint index, new value) for every joint in the chain.
    pub values: Vec<(usize, f64)>,
    /// Distance left between the tip and the target (mm).
    pub error: f32,
    pub iterations: usize,
}

/// Where the tip point (in the end body's design coordinates) is with the given joint values.
pub fn tip_world(doc: &Document, end: BodyId, tip: Vec3) -> Vec3 {
    model::pose(doc).get(&end).copied().unwrap_or(Mat4::IDENTITY).transform_point3(tip)
}

/// The world transform of a joint's parent body (identity for the ground).
fn parent_world(doc: &Document, k: usize) -> Mat4 {
    let pose = model::pose(doc);
    doc.joints[k].parent.and_then(|p| pose.get(&p).copied()).unwrap_or(Mat4::IDENTITY)
}

/// Turns the joints of the chain ending at `end` so `tip` reaches `target`, within each
/// joint's limits. Cyclic coordinate descent: each pass turns every joint, tip end first, to
/// point the tip at the target; it stops within `tol` mm or after `max_iter` passes.
///
/// Descent can settle in a pose a limit blocks (an elbow bent the wrong way), so when the
/// current pose doesn't get there it also starts from a few seed poses (each later joint bent
/// one way, then the other) and keeps the closest result.
pub fn solve(doc: &Document, end: BodyId, tip: Vec3, target: Vec3, tol: f32, max_iter: usize) -> Solve {
    let chain = crate::motion::chain(doc, end);
    let mut best = descend(doc.clone(), &chain, end, tip, target, tol, max_iter);
    let mut used = best.iterations;
    for bend in [45.0, -45.0, 90.0, -90.0] {
        if best.error <= tol || used >= max_iter {
            break;
        }
        let mut d = doc.clone();
        for (n, &k) in chain.iter().enumerate() {
            let j = &mut d.joints[k];
            if n == 0 || j.kind != JointKind::Revolute {
                continue;
            }
            let (lo, hi) = (j.min.min(j.max), j.max.max(j.min));
            // the first joint of a pitch chain lifts the arm: start it mid-range
            j.value = if n == 1 { (lo + hi) / 2.0 } else { f64::clamp(bend, lo, hi) };
        }
        let r = descend(d, &chain, end, tip, target, tol, max_iter - used);
        used += r.iterations;
        if r.error < best.error {
            best = r;
        }
    }
    best.iterations = used;
    best
}

fn descend(mut d: Document, chain: &[usize], end: BodyId, tip: Vec3, target: Vec3, tol: f32, max_iter: usize) -> Solve {
    let mut it = 0;
    let mut error = tip_world(&d, end, tip).distance(target);
    while it < max_iter && error > tol {
        it += 1;
        for &k in chain.iter().rev() {
            let pw = parent_world(&d, k);
            let j = &d.joints[k];
            let axis = pw.transform_vector3(j.axis.vec()).normalize_or_zero();
            let t = tip_world(&d, end, tip);
            let new = match j.kind {
                JointKind::Revolute => {
                    let pivot = pw.transform_point3(Vec3::from(j.origin.map(|v| v as f32)));
                    let a = (t - pivot) - axis * (t - pivot).dot(axis);
                    let b = (target - pivot) - axis * (target - pivot).dot(axis);
                    if a.length() < 1e-4 || b.length() < 1e-4 {
                        continue;
                    }
                    let angle = a.cross(b).dot(axis).atan2(a.dot(b));
                    j.value + angle.to_degrees() as f64
                }
                JointKind::Slider => j.value + (target - t).dot(axis) as f64,
            };
            let (lo, hi) = (j.min.min(j.max), j.max.max(j.min));
            d.joints[k].value = new.clamp(lo, hi);
        }
        let e = tip_world(&d, end, tip).distance(target);
        if (error - e).abs() < 1e-5 && e > tol {
            error = e;
            break; // stuck (a limit or out of reach)
        }
        error = e;
    }
    Solve { values: chain.iter().map(|&k| (k, d.joints[k].value)).collect(), error, iterations: it }
}

// ------------------------------------------------------------ arm generator

/// Hobby servos: name, stall torque (kg cm, at 6 V), mass (g).
pub const SERVOS: [(&str, f64, f64); 4] = [("SG90", 1.8, 9.0), ("MG90S", 2.2, 13.4), ("MG996R", 11.0, 55.0), ("DS3218", 20.0, 60.0)];

pub fn servo(name: &str) -> Option<(f64, f64)> {
    SERVOS.iter().find(|s| s.0.eq_ignore_ascii_case(name.trim())).map(|s| (s.1, s.2))
}

/// What to generate.
#[derive(Clone, Debug, PartialEq)]
pub struct ArmSpec {
    /// Pivot-to-pivot lengths of the links (mm), shoulder first. 1-5 links.
    pub links: Vec<f64>,
    /// Width of the first link (each next one is 85 % as wide) and the link thickness (mm).
    pub width: f64,
    pub thickness: f64,
    /// Load at the tip (g).
    pub payload: f64,
    pub servo: String,
    /// Height of the shoulder pivot above the ground (mm).
    pub shoulder: f64,
}

impl Default for ArmSpec {
    fn default() -> Self {
        ArmSpec { links: vec![120.0, 100.0], width: 26.0, thickness: 6.0, payload: 100.0, servo: "MG996R".into(), shoulder: 80.0 }
    }
}

fn s(v: impl ToString) -> String {
    v.to_string()
}

fn p3(a: &str, b: &str, c: &str) -> [String; 3] {
    [a.into(), b.into(), c.into()]
}

/// The body id of a feature's first body.
fn body(f: u64) -> BodyId {
    f * 100
}

/// Builds a parametric arm: base, a turntable on a waist joint, one robot link per entry in
/// `links` on pitch joints about Z, and a gripper pad. Parameters drive every size.
pub fn generate(spec: &ArmSpec) -> Result<Document, String> {
    let n = spec.links.len();
    if !(1..=5).contains(&n) {
        return Err("give 1 to 5 links".into());
    }
    if spec.links.iter().any(|l| *l < 20.0) || spec.width < 8.0 || spec.thickness < 2.0 {
        return Err("links must be at least 20 mm long, 8 mm wide and 2 mm thick".into());
    }
    servo(&spec.servo).ok_or_else(|| format!("unknown servo {} (use {})", spec.servo, SERVOS.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")))?;
    let mut d = Document::default();
    let param = |d: &mut Document, name: &str, expr: String, comment: &str| d.params.push(Param { name: name.into(), expr, comment: comment.into() });
    param(&mut d, "base_h", s(20), "height of the fixed base");
    param(&mut d, "shoulder_h", s(spec.shoulder.max(40.0)), "height of the shoulder pivot");
    param(&mut d, "w", s(spec.width), "width of the first link");
    param(&mut d, "t", s(spec.thickness), "link thickness");
    param(&mut d, "pin", s(6.2), "pivot hole for a 6 mm pin");
    for (i, l) in spec.links.iter().enumerate() {
        param(&mut d, &format!("link{}", i + 1), s(l), &format!("link {}, pivot to pivot", i + 1));
    }
    let base = d.add(FeatureKind::Cylinder { radius: "45".into(), height: "base_h".into(), axis: Axis::Y, position: p3("0", "0", "0"), op: BodyOp::NewBody, target: None });
    let table = d.add(FeatureKind::Cylinder { radius: "35".into(), height: "8".into(), axis: Axis::Y, position: p3("0", "base_h", "0"), op: BodyOp::NewBody, target: None });
    let table_b = body(table);
    d.add(FeatureKind::Box { size: p3("w", "shoulder_h - base_h + w / 2", "8"), position: p3("0", "base_h + 4", "-8"), op: BodyOp::Join, target: Some(table_b), edges: Default::default() });
    d.add(FeatureKind::Cylinder { radius: "pin / 2".into(), height: "40".into(), axis: Axis::Z, position: p3("0", "shoulder_h", "-20"), op: BodyOp::Cut, target: Some(table_b) });
    let mut names = vec![(body(base), "Base".to_string()), (table_b, "Turntable".to_string())];
    let id = d.new_id();
    d.joints.push(Joint { id, name: "Waist".into(), kind: JointKind::Revolute, parent: None, child: table_b, origin: [0.0; 3], axis: Axis::Y, value: 0.0, min: -170.0, max: 170.0 });
    let mut parent = table_b;
    let mut x = String::from("0");
    for i in 0..n {
        let width = if i == 0 { "w".to_string() } else { format!("w * {:.3}", 0.85f64.powi(i as i32)) };
        let f = d.add(FeatureKind::RobotLink {
            length: format!("link{}", i + 1),
            width,
            thickness: "t".into(),
            hole: "pin".into(),
            lightening: if spec.links[i] >= 80.0 { "2".into() } else { "0".into() },
            plane: PlaneKind::XY,
            position: [x.clone(), "shoulder_h".into(), format!("{i} * t")],
            op: BodyOp::NewBody,
            target: None,
        });
        let b = body(f);
        names.push((b, format!("Link {}", i + 1)));
        let ox: f64 = spec.links[..i].iter().sum();
        let id = d.new_id();
        let (name, lo, hi) = if i == 0 { ("Shoulder".to_string(), -10.0, 170.0) } else { (format!("Joint {}", i + 2), -150.0, 150.0) };
        d.joints.push(Joint { id, name, kind: JointKind::Revolute, parent: Some(parent), child: b, origin: [ox, spec.shoulder.max(40.0), 0.0], axis: Axis::Z, value: 0.0, min: lo, max: hi });
        parent = b;
        x = if x == "0" { format!("link{}", i + 1) } else { format!("{x} + link{}", i + 1) };
    }
    // gripper pad past the last pivot
    d.add(FeatureKind::Box { size: p3("12", "30", "t"), position: [format!("{x} + 10"), "shoulder_h - 15".into(), format!("{} * t", n - 1)], op: BodyOp::Join, target: Some(parent), edges: Default::default() });
    for (b, name) in names {
        d.appearance.insert(b, Appearance { name: Some(name), ..Default::default() });
    }
    Ok(d)
}

/// Worst-case load on one pitch joint.
#[derive(Clone, Debug)]
pub struct JointLoad {
    pub joint: String,
    /// Holding torque with the arm straight out horizontally (kg cm).
    pub torque: f64,
    pub stall: f64,
}

impl JointLoad {
    pub fn margin(&self) -> f64 {
        if self.torque <= 0.0 { f64::INFINITY } else { self.stall / self.torque }
    }

    pub fn verdict(&self) -> &'static str {
        match self.margin() {
            m if m >= 2.0 => "ok",
            m if m >= 1.0 => "marginal (under 2x margin)",
            _ => "too weak",
        }
    }
}

/// Holding torque at every pitch joint with the arm straight out: the links (as built, in
/// PLA unless a body has another material), a servo at each later joint, and the payload at the tip.
pub fn torque_check(spec: &ArmSpec, doc: &Document, m: &Model) -> Vec<JointLoad> {
    let (stall, servo_g) = servo(&spec.servo).unwrap_or((0.0, 0.0));
    let n = spec.links.len();
    let starts: Vec<f64> = (0..n).map(|i| spec.links[..i].iter().sum()).collect();
    let reach: f64 = spec.links.iter().sum::<f64>() + 10.0;
    // link masses in g from the built bodies
    let link_mass: Vec<f64> = doc
        .joints
        .iter()
        .skip(1)
        .take(n)
        .map(|j| {
            let vol = m.body(j.child).map_or(0.0, |b| b.geo.volume() as f64 / 1000.0);
            let mat = doc.appearance.get(&j.child).map_or(0, |a| a.material).min(model::MATERIALS.len() - 1);
            vol * model::MATERIALS[mat].1
        })
        .collect();
    (0..n)
        .map(|k| {
            let at = starts[k];
            let mut gmm = 0.0; // gram millimetres
            for i in k..n {
                gmm += link_mass.get(i).copied().unwrap_or(0.0) * (starts[i] + spec.links[i] / 2.0 - at);
                if i > k {
                    gmm += servo_g * (starts[i] - at);
                }
            }
            gmm += spec.payload * (reach - at);
            let name = doc.joints.get(k + 1).map(|j| j.name.clone()).unwrap_or_default();
            JointLoad { joint: name, torque: gmm / 1000.0 / 10.0, stall }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_arm_builds_and_reaches() {
        let spec = ArmSpec::default();
        let doc = generate(&spec).unwrap();
        let m = model::replay(&doc);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(m.bodies.len(), 4, "base, turntable, two links");
        assert!(m.bodies.iter().all(|b| b.geo.is_closed_manifold()));
        assert_eq!(doc.joints.len(), 3);
        let end = doc.joints[2].child;
        let tip = crate::motion::tip(&doc, &m, end).unwrap();
        // straight out, the tip is past the last pivot
        assert!(tip.x > 220.0, "{tip}");
        // reach a point in front, up and to the side
        let target = Vec3::new(90.0, 160.0, 60.0);
        let r = solve(&doc, end, tip, target, 0.1, 200);
        assert!(r.error < 0.1, "error {} after {} passes", r.error, r.iterations);
        let mut d = doc.clone();
        for (k, v) in &r.values {
            d.joints[*k].value = *v;
            assert!(*v >= d.joints[*k].min && *v <= d.joints[*k].max);
        }
        assert!(tip_world(&d, end, tip).distance(target) < 0.1);
        // out of reach: gets as close as it can, pointing at it
        let far = Vec3::new(1000.0, 80.0, 0.0);
        let r = solve(&doc, end, tip, far, 0.1, 200);
        assert!(r.error > 500.0 && r.error < 1000.0 - 200.0, "{}", r.error);
    }

    #[test]
    fn slider_joints_solve_too() {
        let mut doc = Document::default();
        let a = doc.add(FeatureKind::Box { size: p3("10", "10", "10"), position: p3("0", "0", "0"), op: BodyOp::NewBody, target: None, edges: Default::default() });
        let m = model::replay(&doc);
        let b = m.bodies.iter().find(|b| b.from == a).unwrap().id;
        let id = doc.new_id();
        doc.joints.push(Joint { id, name: "Rail".into(), kind: JointKind::Slider, parent: None, child: b, origin: [0.0; 3], axis: Axis::X, value: 0.0, min: 0.0, max: 50.0 });
        let r = solve(&doc, b, Vec3::ZERO, Vec3::new(30.0, 0.0, 0.0), 0.01, 20);
        assert!((r.values[0].1 - 30.0).abs() < 1e-3 && r.error < 0.01);
        let r = solve(&doc, b, Vec3::ZERO, Vec3::new(80.0, 0.0, 0.0), 0.01, 20);
        assert_eq!(r.values[0].1, 50.0, "held at the limit");
    }

    #[test]
    fn torque_check_flags_weak_servos() {
        let spec = ArmSpec::default();
        let doc = generate(&spec).unwrap();
        let m = model::replay(&doc);
        let loads = torque_check(&spec, &doc, &m);
        assert_eq!(loads.len(), 2);
        assert_eq!(loads[0].joint, "Shoulder");
        assert!(loads[0].torque > loads[1].torque, "the shoulder carries more");
        // payload alone: 100 g at 230 mm = 2.3 kg cm on the shoulder
        assert!(loads[0].torque > 2.3 && loads[0].torque < 6.0, "{loads:?}");
        assert_eq!(loads[0].verdict(), "ok", "an MG996R (11 kg cm) holds it");
        let weak = ArmSpec { servo: "SG90".into(), ..spec.clone() };
        let loads = torque_check(&weak, &generate(&weak).unwrap(), &m);
        assert_eq!(loads[0].verdict(), "too weak");
        assert!(generate(&ArmSpec { links: vec![], ..spec.clone() }).is_err());
        assert!(generate(&ArmSpec { servo: "XYZ".into(), ..spec }).is_err());
    }
}
