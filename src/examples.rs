//! Sample designs shown under File > Samples.

use crate::model::*;
use crate::sketch::{Constraint, PlaneKind, Sketch};

pub const SAMPLES: [(&str, &str); 5] = [
    ("robot_arm", "Robot arm (2 links, turntable, joints)"),
    ("servo_bracket", "Servo L-bracket (sketch + dimensions)"),
    ("gear_pair", "Gear pair (20 and 40 teeth)"),
    ("fit_coupon", "Fit calibration coupon (print it, then enter the results in Print Check)"),
    ("print_ready", "Print-ready features: a 400 mm arm split to fit the bed, inserts, nut pocket, snap-fit, hinge"),
];

pub fn sample(name: &str) -> Option<Document> {
    Some(match name {
        "robot_arm" => robot_arm(),
        "servo_bracket" => servo_bracket(),
        "gear_pair" => gear_pair(),
        "fit_coupon" => fit_coupon(),
        "print_ready" => print_ready(),
        _ => return None,
    })
}

fn param(d: &mut Document, name: &str, expr: &str, comment: &str) {
    d.params.push(Param { name: name.into(), expr: expr.into(), comment: comment.into() });
}

fn p3(a: &str, b: &str, c: &str) -> [String; 3] {
    [a.into(), b.into(), c.into()]
}

fn name_body(d: &mut Document, b: BodyId, name: &str) {
    d.appearance.insert(b, Appearance { name: Some(name.into()), ..Default::default() });
}

pub fn robot_arm() -> Document {
    let mut d = Document::default();
    param(&mut d, "base_h", "20", "height of the fixed base");
    param(&mut d, "shoulder_h", "base_h + 60", "height of the shoulder pivot");
    param(&mut d, "link1", "120", "upper arm, pivot to pivot");
    param(&mut d, "link2", "100", "forearm, pivot to pivot");
    param(&mut d, "w", "26", "link width");
    param(&mut d, "t", "6", "link thickness");
    param(&mut d, "pin", "6.2", "pivot hole for a 6 mm pin");
    let base = d.add(FeatureKind::Cylinder { radius: "45".into(), height: "base_h".into(), axis: Axis::Y, position: s3([0.0; 3]), op: BodyOp::NewBody, target: None });
    let table = d.add(FeatureKind::Cylinder { radius: "35".into(), height: "8".into(), axis: Axis::Y, position: p3("0", "base_h", "0"), op: BodyOp::NewBody, target: None });
    let table_b = body_id(table, 0);
    // the shoulder upright, joined onto the turntable
    d.add(FeatureKind::Box { size: p3("w", "shoulder_h - base_h + w / 2", "8"), position: p3("0", "base_h + 4", "-8"), op: BodyOp::Join, target: Some(table_b), edges: Default::default() });
    d.add(FeatureKind::Cylinder { radius: "pin / 2".into(), height: "40".into(), axis: Axis::Z, position: p3("0", "shoulder_h", "-20"), op: BodyOp::Cut, target: Some(table_b) });
    let l1 = d.add(FeatureKind::RobotLink {
        length: "link1".into(),
        width: "w".into(),
        thickness: "t".into(),
        hole: "pin".into(),
        lightening: "3".into(),
        plane: PlaneKind::XY,
        position: p3("0", "shoulder_h", "0"),
        op: BodyOp::NewBody,
        target: None,
    });
    let l2 = d.add(FeatureKind::RobotLink {
        length: "link2".into(),
        width: "w * 0.85".into(),
        thickness: "t".into(),
        hole: "pin".into(),
        lightening: "2".into(),
        plane: PlaneKind::XY,
        position: p3("link1", "shoulder_h", "t"),
        op: BodyOp::NewBody,
        target: None,
    });
    let l2_b = body_id(l2, 0);
    // a drive gear on the elbow: its own printed part, riding on the forearm
    let gear = d.add(FeatureKind::Gear {
        module: "1.5".into(),
        teeth: "24".into(),
        thickness: "t".into(),
        // a little clearance: a bore exactly on the link's hole would leave coincident walls
        bore: "pin + 0.4".into(),
        pressure: "20".into(),
        plane: PlaneKind::XY,
        position: p3("link1", "shoulder_h", "2 * t"),
        op: BodyOp::NewBody,
        target: None,
    });
    // gripper pad at the wrist
    d.add(FeatureKind::Box { size: p3("12", "30", "t"), position: p3("link1 + link2 + 10", "shoulder_h - 15", "t"), op: BodyOp::Join, target: Some(l2_b), edges: Default::default() });
    let mount = d.add(FeatureKind::ServoMount { servo: "MG996R".into(), thickness: "3".into(), margin: "5".into(), plane: PlaneKind::XZ, position: p3("0", "0", "80"), op: BodyOp::NewBody, target: None });
    name_body(&mut d, body_id(base, 0), "Base");
    name_body(&mut d, table_b, "Turntable");
    name_body(&mut d, body_id(l1, 0), "Upper arm");
    name_body(&mut d, l2_b, "Forearm");
    name_body(&mut d, body_id(mount, 0), "Servo mount");
    name_body(&mut d, body_id(gear, 0), "Elbow gear");
    let id = d.new_id();
    d.joints.push(Joint { id, name: "Waist".into(), kind: JointKind::Revolute, parent: None, child: table_b, origin: [0.0; 3], axis: Axis::Y, value: 25.0, min: -170.0, max: 170.0 });
    let id = d.new_id();
    d.joints.push(Joint { id, name: "Shoulder".into(), kind: JointKind::Revolute, parent: Some(table_b), child: body_id(l1, 0), origin: [0.0, 80.0, 0.0], axis: Axis::Z, value: 35.0, min: -10.0, max: 150.0 });
    let id = d.new_id();
    d.joints.push(Joint { id, name: "Elbow".into(), kind: JointKind::Revolute, parent: Some(body_id(l1, 0)), child: l2_b, origin: [120.0, 80.0, 0.0], axis: Axis::Z, value: -60.0, min: -150.0, max: 150.0 });
    let id = d.new_id();
    d.joints.push(Joint { id, name: "Gear spin".into(), kind: JointKind::Revolute, parent: Some(l2_b), child: body_id(gear, 0), origin: [120.0, 80.0, 0.0], axis: Axis::Z, value: 0.0, min: -180.0, max: 180.0 });
    d
}

/// An L-shaped bracket driven by parameters, with mounting holes and a servo plate.
pub fn servo_bracket() -> Document {
    let mut d = Document::default();
    param(&mut d, "len", "60", "base length");
    param(&mut d, "height", "45", "upright height");
    param(&mut d, "t", "4", "wall thickness");
    param(&mut d, "width", "34", "bracket width");
    let mut sk = Sketch::new(PlaneKind::XY);
    let pts = [[0.0, 0.0], [60.0, 0.0], [60.0, 4.0], [4.0, 4.0], [4.0, 45.0], [0.0, 45.0]].map(|p| sk.add_point(p));
    let lines: Vec<usize> = (0..6).map(|i| sk.add_line(pts[i], pts[(i + 1) % 6])).collect();
    sk.constraints.push(Constraint::Coincident { a: 0, b: pts[0] });
    for (i, l) in lines.iter().enumerate() {
        sk.constraints.push(if i % 2 == 0 { Constraint::Horizontal { line: *l } } else { Constraint::Vertical { line: *l } });
    }
    sk.constraints.push(Constraint::Length { line: lines[0], value: "len".into() });
    sk.constraints.push(Constraint::Length { line: lines[1], value: "t".into() });
    sk.constraints.push(Constraint::Length { line: lines[4], value: "t".into() });
    sk.constraints.push(Constraint::Length { line: lines[5], value: "height".into() });
    let s = d.add(FeatureKind::Sketch(sk));
    let ex = d.add(FeatureKind::Extrude { sketch: s, profiles: None, distance: "width".into(), direction: ExtrudeDir::Symmetric, op: BodyOp::NewBody, target: None, edges: Default::default() });
    let b = body_id(ex, 0);
    // two screw holes through the base
    for z in ["-width / 4", "width / 4"] {
        d.add(FeatureKind::Cylinder { radius: "1.7".into(), height: "t * 3".into(), axis: Axis::Y, position: p3("len - 10", "-t", z), op: BodyOp::Cut, target: Some(b) });
    }
    // a servo plate against the outside of the upright
    d.add(FeatureKind::ServoMount { servo: "SG90".into(), thickness: "t".into(), margin: "4".into(), plane: PlaneKind::YZ, position: p3("t", "height + 6", "0"), op: BodyOp::NewBody, target: None });
    name_body(&mut d, b, "L-bracket");
    d
}

pub fn gear_pair() -> Document {
    let mut d = Document::default();
    param(&mut d, "m", "2", "gear module");
    param(&mut d, "z1", "20", "pinion teeth");
    param(&mut d, "z2", "40", "wheel teeth");
    param(&mut d, "gap", "m * (z1 + z2) / 2", "centre distance");
    let g1 = d.add(FeatureKind::Gear { module: "m".into(), teeth: "z1".into(), thickness: "8".into(), bore: "5".into(), pressure: "20".into(), plane: PlaneKind::XZ, position: s3([0.0; 3]), op: BodyOp::NewBody, target: None });
    let g2 = d.add(FeatureKind::Gear { module: "m".into(), teeth: "z2".into(), thickness: "8".into(), bore: "8".into(), pressure: "20".into(), plane: PlaneKind::XZ, position: p3("gap", "0", "0"), op: BodyOp::NewBody, target: None });
    // turn the wheel half a tooth so the teeth mesh
    d.add(FeatureKind::Move { bodies: vec![body_id(g2, 0)], translate: s3([0.0; 3]), axis: Axis::Y, angle: "180 / z2".into(), copy: false });
    name_body(&mut d, body_id(g1, 0), "Pinion");
    name_body(&mut d, body_id(g2, 0), "Wheel");
    let id = d.new_id();
    d.joints.push(Joint { id, name: "Pinion shaft".into(), kind: JointKind::Revolute, parent: None, child: body_id(g1, 0), origin: [0.0; 3], axis: Axis::Y, value: 0.0, min: -180.0, max: 180.0 });
    let id = d.new_id();
    d.joints.push(Joint { id, name: "Wheel shaft".into(), kind: JointKind::Revolute, parent: None, child: body_id(g2, 0), origin: [60.0, 0.0, 0.0], axis: Axis::Y, value: 0.0, min: -180.0, max: 180.0 });
    d
}

/// A test print for the fit calibration (see `printer::fit_from_coupon`). A plate with two rows
/// of six holes, numbered 1–6 from the cut corner: the back row for an M3 screw (3.0 to 3.5 mm),
/// the front row for the 5 mm peg (gaps -0.1 to +0.4 mm). The peg prints standing on its own base.
pub fn fit_coupon() -> Document {
    use crate::printer::{PEG_D, PEG_GAPS, SCREW_HOLES};
    let mut d = Document::default();
    // one sketch on the bed plane (u = +X, v = -Z): the outline with its cut corner, and the holes
    let mut sk = Sketch::new(PlaneKind::XZ);
    let outline = [[-36.0, 17.0], [40.0, 17.0], [40.0, -17.0], [-40.0, -17.0], [-40.0, 13.0], [-36.0, 13.0]].map(|p| sk.add_point(p));
    for i in 0..outline.len() {
        sk.add_line(outline[i], outline[(i + 1) % outline.len()]);
    }
    let x = |k: usize| -30.0 + 12.0 * k as f64;
    for (k, dia) in SCREW_HOLES.iter().enumerate() {
        let c = sk.add_point([x(k), 8.0]);
        sk.add_circle(c, dia / 2.0);
    }
    for (k, gap) in PEG_GAPS.iter().enumerate() {
        let c = sk.add_point([x(k), -8.0]);
        sk.add_circle(c, (PEG_D + gap) / 2.0);
    }
    let s = d.add(FeatureKind::Sketch(sk));
    let plate = d.add(FeatureKind::Extrude { sketch: s, profiles: None, distance: "4".into(), direction: ExtrudeDir::default(), op: BodyOp::NewBody, target: None, edges: Default::default() });
    let pb = body_id(plate, 0);
    let base = d.add(FeatureKind::Box { size: p3("16", "3", "16"), position: p3("0", "0", "34"), op: BodyOp::NewBody, target: None, edges: Default::default() });
    let peg = body_id(base, 0);
    d.add(FeatureKind::Cylinder { radius: format!("{}", PEG_D / 2.0), height: "10".into(), axis: Axis::Y, position: p3("0", "3", "34"), op: BodyOp::Join, target: Some(peg) });
    name_body(&mut d, pb, "Fit coupon");
    name_body(&mut d, peg, "Fit peg (5 mm)");
    d
}

/// The print-ready features on one part: a 400 mm arm (too long for a 256 mm bed) with a
/// heat-set insert boss, a captive nut pocket, a teardrop hole and a snap-fit arm, split into
/// three pieces (dowel pins, then a dovetail), and a print-in-place hinge beside it.
pub fn print_ready() -> Document {
    use crate::printable::PrintPart;
    use crate::split::Joint;
    let mut d = Document::default();
    param(&mut d, crate::printer::HOLE_OFFSET_PARAM, "0", "added to screw and insert holes (Print Check > Fit calibration)");
    param(&mut d, crate::printer::PRESS_PARAM, "0.1", "press-fit gap (Print Check > Fit calibration)");
    param(&mut d, crate::printer::SLIDE_PARAM, "0.3", "sliding-fit gap for hinges and dovetails (Print Check > Fit calibration)");
    let bar = d.add(FeatureKind::Box { size: p3("400", "20", "30"), position: p3("0", "0", "0"), op: BodyOp::NewBody, target: None, edges: Default::default() });
    let arm = body_id(bar, 0);
    name_body(&mut d, arm, "Arm");
    let add = |d: &mut Document, name: &str, part: PrintPart, size: &str, length: &str, width: &str, undercut: &str, plane: PlaneKind, pos: [&str; 3], target: Option<BodyId>| {
        let id = d.add(FeatureKind::PrintFeature { part, size: size.into(), length: length.into(), width: width.into(), undercut: undercut.into(), plane, position: pos.map(String::from), flip: false, target });
        if let Some(f) = d.feature_mut(id) {
            f.name = name.into();
        }
    };
    add(&mut d, "Insert boss", PrintPart::InsertBoss, "M3", "6", "0", "0", PlaneKind::XZ, ["140", "20", "0"], Some(arm));
    add(&mut d, "Nut pocket", PrintPart::NutPocket, "M3", "20", "0", "0", PlaneKind::XZ, ["-140", "20", "0"], Some(arm));
    add(&mut d, "Teardrop hole", PrintPart::TeardropHole, "M4", "30", "0", "0", PlaneKind::XY, ["-20", "10", "15"], Some(arm));
    add(&mut d, "Snap-fit", PrintPart::SnapFit, "1.6", "15", "6", "1.4", PlaneKind::XY, ["200", "0.8", "-3"], Some(arm));
    let c1 = d.add(FeatureKind::Split { body: arm, axis: Axis::X, at: "-70".into(), joint: Joint::Dowels, size: "4".into() });
    d.add(FeatureKind::Split { body: body_id(c1, 1), axis: Axis::X, at: "70".into(), joint: Joint::Dovetail, size: String::new() });
    add(&mut d, "Hinge", PrintPart::Hinge, "8", "30", "15", "0", PlaneKind::XZ, ["0", "0", "70"], None);
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sample_builds_watertight_bodies() {
        for (name, _) in SAMPLES {
            let d = sample(name).unwrap();
            let m = replay(&d);
            assert!(m.errors.is_empty() && m.param_errors.is_empty(), "{name}: {:?} {:?}", m.errors, m.param_errors);
            assert!(!m.bodies.is_empty());
            for b in &m.bodies {
                assert!(b.geo.is_closed_manifold(), "{name}: {} is not watertight", b.name);
                assert!(b.geo.volume() > 0.0, "{name}: {}", b.name);
            }
            for j in &d.joints {
                assert!(m.body(j.child).is_some(), "{name}: joint {} has no child body", j.name);
            }
            // survives a save / load
            assert_eq!(Document::from_json(&d.to_json()).unwrap(), d);
        }
    }

    #[test]
    fn fit_coupon_has_twelve_holes_and_a_peg() {
        let m = replay(&fit_coupon());
        assert_eq!(m.bodies.len(), 2);
        let plate = &m.bodies[0].geo;
        // 80 x 4 x 34 plate minus a 4 x 4 x 4 corner, minus twelve holes
        let holes: f64 = crate::printer::SCREW_HOLES.iter().chain(crate::printer::PEG_GAPS.iter().map(|g| g + crate::printer::PEG_D).collect::<Vec<_>>().iter()).map(|d| std::f64::consts::PI * d * d / 4.0 * 4.0).sum();
        let want = 80.0 * 4.0 * 34.0 - 4.0 * 4.0 * 4.0 - holes;
        assert!((plate.volume() as f64 - want).abs() / want < 0.02, "{} vs {want}", plate.volume());
    }

    #[test]
    fn bracket_follows_its_parameters() {
        let mut d = servo_bracket();
        let v0 = replay(&d).bodies[0].geo.volume();
        d.params[0].expr = "80".into();
        let m = replay(&d);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        let v1 = m.bodies[0].geo.volume();
        // 20 mm more base: 20 * t * width
        assert!((v1 - v0 - 20.0 * 4.0 * 34.0).abs() < 2.0, "{v0} -> {v1}");
    }
}
