//! Print-ready robot features: print-in-place hinges, snap-fit arms, heat-set insert bosses,
//! captive nut pockets and teardrop holes. Each is shaped so that it prints on an FDM printer
//! without supports, and uses the design's fits (see `printer::design_fit`).
//!
//! Every part is built at a placement on a plane, like the hardware: the position is on the
//! plane and "up" is the plane normal.

use crate::csg::{self, BoolOp};
use crate::geo::Geo;
use crate::hardware;
use crate::printer::Fit;
use crate::sketch::{PlaneKind, Profile, V2};
use crate::solid::{self, Placement};
use glam::{Mat4, Vec3, Vec4};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PrintPart {
    /// A round boss with a hole for a brass heat-set insert.
    #[default]
    InsertBoss,
    /// A hex pocket that holds a nut, with bridging layers and the screw hole above it.
    NutPocket,
    /// A horizontal hole with a 45-degree pointed top, so it needs no support.
    TeardropHole,
    /// A cantilever arm with a hook that clicks into a slot or over an edge.
    SnapFit,
    /// A two-leaf pin hinge that prints already assembled.
    Hinge,
}

impl PrintPart {
    pub const ALL: [PrintPart; 5] = [PrintPart::InsertBoss, PrintPart::NutPocket, PrintPart::TeardropHole, PrintPart::SnapFit, PrintPart::Hinge];

    pub fn label(self) -> &'static str {
        match self {
            PrintPart::InsertBoss => "Insert boss",
            PrintPart::NutPocket => "Nut pocket",
            PrintPart::TeardropHole => "Teardrop hole",
            PrintPart::SnapFit => "Snap-fit arm",
            PrintPart::Hinge => "Print-in-place hinge",
        }
    }

    pub fn parse(s: &str) -> Option<PrintPart> {
        let l = s.trim().to_ascii_lowercase().replace([' ', '_', '-'], "");
        Some(match l.as_str() {
            x if x.contains("hinge") => PrintPart::Hinge,
            x if x.contains("snap") || x.contains("clip") || x.contains("latch") || x.contains("cantilever") => PrintPart::SnapFit,
            x if x.contains("boss") || x.contains("insert") => PrintPart::InsertBoss,
            x if x.contains("nut") => PrintPart::NutPocket,
            x if x.contains("teardrop") || x.contains("horizontal") => PrintPart::TeardropHole,
            _ => return None,
        })
    }

    /// The labels of the size, length, width and undercut values (None = not used).
    pub fn fields(self) -> [Option<&'static str>; 4] {
        match self {
            PrintPart::InsertBoss => [Some("Screw"), Some("Height"), None, None],
            PrintPart::NutPocket => [Some("Screw"), Some("Depth"), None, None],
            PrintPart::TeardropHole => [Some("Screw or diameter"), Some("Depth"), None, None],
            PrintPart::SnapFit => [Some("Thickness"), Some("Length"), Some("Width"), Some("Hook")],
            PrintPart::Hinge => [Some("Knuckle diameter"), Some("Length"), Some("Leaf width"), None],
        }
    }

    /// What the flip option does, if the part has one.
    pub fn flip_label(self) -> Option<&'static str> {
        match self {
            PrintPart::NutPocket => Some("Cut upwards (pocket on a bottom face)"),
            PrintPart::TeardropHole => Some("Cut the other way"),
            PrintPart::SnapFit => Some("Hook on the other side"),
            _ => None,
        }
    }

    /// Default size, length, width and undercut.
    pub fn defaults(self) -> [&'static str; 4] {
        match self {
            PrintPart::InsertBoss => ["M3", "6", "0", "0"],
            PrintPart::NutPocket => ["M3", "10", "0", "0"],
            PrintPart::TeardropHole => ["M3", "10", "0", "0"],
            PrintPart::SnapFit => ["1.6", "15", "6", "1.4"],
            PrintPart::Hinge => ["8", "30", "15", "0"],
        }
    }

    /// The plane it is usually placed on.
    pub fn default_plane(self) -> PlaneKind {
        match self {
            PrintPart::TeardropHole | PrintPart::SnapFit => PlaneKind::XY,
            _ => PlaneKind::XZ,
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            PrintPart::InsertBoss => "A boss standing up from the position, with a hole for a heat-set insert pressed in from the top.",
            PrintPart::NutPocket => "A hex pocket for a nut at the position, then two thin bridging layers and the screw hole, cutting down into the body.",
            PrintPart::TeardropHole => "A horizontal hole cut from the position along the plane normal; its pointed top prints without support.",
            PrintPart::SnapFit => "An arm from the position along the plane, lying flat; the hook sticks out sideways at the tip. The root reaches 0.5 mm into the body.",
            PrintPart::Hinge => "Two leaves on the plane with the pin along the plane's first axis; it prints already assembled and turns once printed.",
        }
    }

    /// Whether it makes its own bodies (instead of changing one).
    pub fn makes_bodies(self) -> bool {
        self == PrintPart::Hinge
    }
}

/// A bought part a feature needs, for the bill of materials.
#[derive(Clone, Debug, PartialEq)]
pub struct Purchased {
    /// The same text as `hardware::describe` where there is one, so they group together.
    pub desc: String,
    pub material: &'static str,
    /// Each (g).
    pub mass: f64,
}

/// What a print feature adds to the model.
#[derive(Default)]
pub struct Built {
    /// Joined to the target body (a new body if there is none).
    pub join: Option<Geo>,
    /// Then cut from that body.
    pub cut: Option<Geo>,
    /// New bodies (name, solid).
    pub bodies: Vec<(String, Geo)>,
    pub hardware: Vec<Purchased>,
}

pub struct Spec<'a> {
    pub part: PrintPart,
    pub size: &'a str,
    pub length: f64,
    pub width: f64,
    pub undercut: f64,
    pub plane: PlaneKind,
    pub origin: [f64; 3],
    pub flip: bool,
    pub fit: Fit,
}

// ---------------------------------------------------------------- shapes

fn circle(r: f64) -> Vec<V2> {
    let n = ((r * 8.0).ceil() as usize).clamp(24, 64);
    (0..n).map(|i| {
        let a = std::f64::consts::TAU * i as f64 / n as f64;
        [r * a.cos(), r * a.sin()]
    }).collect()
}

fn shape(outer: Vec<V2>) -> Profile {
    Profile { outer, holes: vec![], depth: 0 }
}

fn rect(u0: f64, v0: f64, u1: f64, v1: f64) -> Profile {
    shape(vec![[u0, v0], [u1, v0], [u1, v1], [u0, v1]])
}

fn shifted(mut p: Vec<V2>, du: f64, dv: f64) -> Vec<V2> {
    for q in &mut p {
        q[0] += du;
        q[1] += dv;
    }
    p
}

/// A circle of radius `r` with a 45-degree point on top (+v), so a horizontal hole prints
/// without support. `cap` cuts the point off flat at that height.
pub fn teardrop(r: f64, cap: Option<f64>) -> Vec<V2> {
    let n = ((r * 8.0).ceil() as usize).clamp(24, 64);
    let tip = r * std::f64::consts::SQRT_2;
    // from 135 degrees round the bottom to 45 degrees, then the point
    let mut v: Vec<V2> = (0..=n).map(|i| {
        let a = (135.0 + 270.0 * i as f64 / n as f64).to_radians();
        [r * a.cos(), r * a.sin()]
    }).collect();
    match cap {
        Some(h) if h < tip && h > r * std::f64::consts::FRAC_1_SQRT_2 + 1e-6 => {
            v.push([tip - h, h]);
            v.push([h - tip, h]);
        }
        _ => v.push([0.0, tip]),
    }
    v
}

fn union_all(parts: Vec<Geo>) -> Result<Geo, String> {
    let mut it = parts.into_iter().filter(|g| !g.prims.is_empty());
    let mut g = it.next().ok_or("nothing to build")?;
    for p in it {
        g = csg::boolean(&g, &p, BoolOp::Union)?;
    }
    Ok(g)
}

/// The sketch plane of the feature, as a matrix from the local frame the parts are built in
/// (the Top plane at the origin: u = X, v = -Z, up = Y). `flip` turns it over about u.
fn frame(plane: PlaneKind, origin: [f64; 3], flip: bool) -> Mat4 {
    let (u, v, n) = plane.frame();
    let (u, v, n) = (Vec3::from(u.map(|x| x as f32)), Vec3::from(v.map(|x| x as f32)), Vec3::from(n.map(|x| x as f32)));
    let (v, n) = if flip { (-v, -n) } else { (v, n) };
    let o = Vec3::from(origin.map(|x| x as f32));
    Mat4::from_cols(u.extend(0.0), n.extend(0.0), (-v).extend(0.0), Vec4::new(o.x, o.y, o.z, 1.0))
}

const LOCAL: Placement = Placement { plane: PlaneKind::XZ, origin: glam::DVec3::ZERO };

/// A prism on the local plane, from height w0 to w1.
fn up(p: &Profile, w0: f64, w1: f64) -> Geo {
    solid::prism(p, &LOCAL, w0, w1)
}

/// A prism along the local u axis from u0 to u1; the profile is in (v, up).
fn along(p: &Profile, u0: f64, u1: f64) -> Geo {
    solid::prism(p, &Placement { plane: PlaneKind::YZ, origin: glam::DVec3::ZERO }, u0, u1)
}

fn metric(size: &str) -> Result<hardware::Metric, String> {
    hardware::metric(size).ok_or_else(|| format!("unknown screw size '{size}' (use {})", hardware::METRIC.iter().map(|m| m.name).collect::<Vec<_>>().join(", ")))
}

/// A screw size ("M3": its clearance hole) or a diameter in mm.
pub fn hole_diameter(size: &str) -> Result<f64, String> {
    if let Some(m) = hardware::metric(size).filter(|_| size.trim().to_ascii_lowercase().starts_with('m')) {
        return Ok(m.clearance);
    }
    match size.trim().trim_end_matches("mm").trim().parse::<f64>() {
        Ok(d) if d > 0.0 => Ok(d),
        _ => Err(format!("'{size}' is not a screw size (M3) or a diameter")),
    }
}

fn number(size: &str, what: &str) -> Result<f64, String> {
    match size.trim().trim_end_matches("mm").trim().parse::<f64>() {
        Ok(d) if d > 0.0 => Ok(d),
        _ => Err(format!("the {what} must be a number of mm more than 0")),
    }
}

/// The gap a print-in-place joint needs (mm, each side): the measured sliding fit plus
/// 0.2 mm, because parts printed together can't be eased apart.
pub fn joint_gap(fit: Fit) -> f64 {
    (fit.slide as f64 + 0.2).clamp(0.25, 0.8)
}

/// The strain in a snap-fit arm of length `l` and thickness `t` bent by the hook `y` (fraction).
pub fn snap_strain(l: f64, t: f64, y: f64) -> f64 {
    if l <= 0.0 {
        return f64::INFINITY;
    }
    y * t / (0.67 * l * l)
}

/// The deepest hook an arm can have at a strain the material takes again and again.
pub fn snap_undercut(l: f64, t: f64, strain: f64) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    0.67 * strain * l * l / t
}

fn brass_insert_mass(m: &hardware::Metric) -> f64 {
    // about half the outline is brass
    std::f64::consts::PI * (m.insert_d / 2.0).powi(2) * m.insert_l * 0.5 * 8.5 / 1000.0
}

fn nut_mass(m: &hardware::Metric) -> f64 {
    let hex = 3f64.sqrt() / 2.0 * m.nut_s * m.nut_s;
    (hex - std::f64::consts::PI * (m.d / 2.0).powi(2)) * m.nut_m * 7.85 / 1000.0
}

// ---------------------------------------------------------------- the parts

pub fn build(s: &Spec) -> Result<Built, String> {
    let extra = s.fit.hole_offset as f64;
    let at = frame(s.plane, s.origin, s.flip);
    let place = |mut g: Geo| {
        g.transform(at);
        g
    };
    let mut out = Built::default();
    match s.part {
        PrintPart::InsertBoss => {
            let m = metric(s.size)?;
            let h = s.length;
            if h <= 0.0 {
                return Err("the boss height must be more than 0".into());
            }
            let wall = (m.insert_d * 0.4).max(1.6);
            let boss = up(&shape(circle(m.insert_d / 2.0 + wall)), -0.5, h);
            let hole = up(&shape(circle((m.insert_d + extra) / 2.0)), h - m.insert_l - 0.5, h + 0.5);
            out.join = Some(place(boss));
            out.cut = Some(place(hole));
            out.hardware.push(Purchased { desc: format!("{} heat-set insert", m.name), material: "Brass", mass: brass_insert_mass(&m) });
        }
        PrintPart::NutPocket => {
            let m = metric(s.size)?;
            let across = m.nut_s + 0.3 + extra;
            let pocket = m.nut_m + 0.3;
            let d = m.clearance + extra;
            let layer = 0.2;
            let r = across / 3f64.sqrt();
            let hex: Vec<V2> = (0..6).map(|i| {
                let a = std::f64::consts::TAU * i as f64 / 6.0;
                [r * a.cos(), r * a.sin()]
            }).collect();
            let mut parts = vec![
                up(&shape(hex), -pocket, 0.5),
                // the first layer over the pocket bridges onto a slot as wide as the hole, the
                // next onto a square, so every layer has edges to bridge between
                up(&rect(-r, -d / 2.0, r, d / 2.0), -pocket - layer, -pocket + 0.01),
                up(&rect(-d / 2.0, -d / 2.0, d / 2.0, d / 2.0), -pocket - 2.0 * layer, -pocket - layer + 0.01),
            ];
            if s.length > pocket + 2.0 * layer + 0.1 {
                parts.push(up(&shape(circle(d / 2.0)), -s.length, -pocket - 2.0 * layer + 0.01));
            }
            out.cut = Some(place(union_all(parts)?));
            out.hardware.push(Purchased { desc: hardware::describe("Nut", m.name, 0.0), material: "Steel", mass: nut_mass(&m) });
        }
        PrintPart::TeardropHole => {
            if s.plane == PlaneKind::XZ {
                return Err("a teardrop hole is for a horizontal hole: use the Front or Side plane".into());
            }
            if s.length <= 0.0 {
                return Err("the hole depth must be more than 0".into());
            }
            let d = hole_diameter(s.size)? + extra;
            let p = shape(teardrop(d / 2.0, None));
            let (w0, w1) = if s.flip { (-0.5, s.length) } else { (-s.length, 0.5) };
            // built unflipped so the point stays on top
            let mut g = up(&p, w0, w1);
            g.transform(frame(s.plane, s.origin, false));
            out.cut = Some(g);
        }
        PrintPart::SnapFit => {
            let t = number(s.size, "arm thickness")?;
            let (l, b, y) = (s.length, s.width, s.undercut);
            if b <= 0.0 || y <= 0.0 {
                return Err("the arm width and the hook must be more than 0".into());
            }
            let ramp = (2.0 * y).max(1.0);
            let flat = 1.0;
            if l < ramp + flat + 2.0 {
                return Err(format!("the arm must be longer than {} mm for this hook", crate::expr::fmt(ramp + flat + 2.0)));
            }
            let h = t / 2.0;
            // root (reaching 0.5 mm into the body), along the arm, up the lead-in ramp, over
            // the flat and down the catch face
            let mut pts = vec![[-0.5, -h], [l, -h], [l, h], [l - ramp, h + y], [l - ramp - flat, h + y], [l - ramp - flat, h], [-0.5, h]];
            if s.flip {
                pts = pts.into_iter().rev().map(|[u, v]| [u, -v]).collect();
            }
            let mut g = up(&shape(pts), 0.0, b);
            g.transform(frame(s.plane, s.origin, false));
            out.join = Some(g);
        }
        PrintPart::Hinge => {
            let d = number(s.size, "knuckle diameter")?;
            let (l, w) = (s.length, s.width);
            let g = joint_gap(s.fit);
            let rp = (d / 2.0 - g - 1.2).min(d * 0.3);
            if rp < 1.0 {
                return Err(format!("the knuckles are too thin for the pin: use a diameter of at least {} mm", crate::expr::fmt(((2.2 + g + 1.2) * 2.0 * 10.0).ceil() / 10.0)));
            }
            if w < 2.0 {
                return Err("the leaves must be at least 2 mm wide".into());
            }
            // an odd number of knuckles, A at both ends; no longer than about 1.5 diameters each
            let mut n = ((l / (d * 1.5)).round() as usize).clamp(3, 15);
            if n % 2 == 0 {
                n += 1;
            }
            let seg = (l - (n - 1) as f64 * g) / n as f64;
            if seg < 2.0 {
                return Err("the hinge is too short for its knuckles".into());
            }
            let t = (d * 0.4).clamp(1.6, 4.0);
            let r = d / 2.0;
            let knuckle = shape(shifted(circle(r), 0.0, r));
            // the bore's point is cut off flat 0.8 mm under the top of the knuckle
            let bore = shape(shifted(teardrop(rp + g, Some(r - 0.8)), 0.0, r));
            let (mut a, mut b) = (vec![], vec![]);
            a.push(up(&rect(-l / 2.0, -(r + w), l / 2.0, -(r + g)), 0.0, t));
            b.push(up(&rect(-l / 2.0, r + g, l / 2.0, r + w), 0.0, t));
            for i in 0..n {
                let u0 = -l / 2.0 + i as f64 * (seg + g);
                let u1 = u0 + seg;
                if i % 2 == 0 {
                    a.push(along(&knuckle, u0, u1));
                    a.push(up(&rect(u0, -(r + g) - 0.01, u1, 0.0), 0.0, t));
                } else {
                    b.push(along(&knuckle, u0, u1));
                    b.push(up(&rect(u0, 0.0, u1, r + g + 0.01), 0.0, t));
                }
            }
            a.push(along(&shape(shifted(circle(rp), 0.0, r)), -l / 2.0 + 0.01, l / 2.0 - 0.01));
            let leaf_a = union_all(a)?;
            let leaf_b = csg::boolean(&union_all(b)?, &along(&bore, -l / 2.0 - 1.0, l / 2.0 + 1.0), BoolOp::Subtract)?;
            out.bodies.push(("Hinge leaf A".into(), place(leaf_a)));
            out.bodies.push(("Hinge leaf B".into(), place(leaf_b)));
        }
    }
    Ok(out)
}

/// A line about the feature for the properties panel.
pub fn describe(s: &Spec) -> String {
    let extra = s.fit.hole_offset as f64;
    let f = crate::expr::fmt;
    let r2 = |v: f64| f((v * 100.0).round() / 100.0);
    match s.part {
        PrintPart::InsertBoss => match hardware::metric(s.size) {
            Some(m) => format!("Boss {} mm across; insert hole {} mm, {} mm deep.", r2(m.insert_d + 2.0 * (m.insert_d * 0.4).max(1.6)), r2(m.insert_d + extra), r2(m.insert_l + 0.5)),
            None => String::new(),
        },
        PrintPart::NutPocket => match hardware::metric(s.size) {
            Some(m) => format!("Pocket {} mm across flats, {} mm deep; hole {} mm.", r2(m.nut_s + 0.3 + extra), r2(m.nut_m + 0.3), r2(m.clearance + extra)),
            None => String::new(),
        },
        PrintPart::TeardropHole => hole_diameter(s.size).map(|d| format!("Hole {} mm with a 45-degree point on top.", r2(d + extra))).unwrap_or_default(),
        PrintPart::SnapFit => {
            let t = s.size.trim().parse::<f64>().unwrap_or(0.0);
            format!("Bending strain {:.1} %.", snap_strain(s.length, t, s.undercut) * 100.0)
        }
        PrintPart::Hinge => {
            let g = joint_gap(s.fit);
            let d = s.size.trim().parse::<f64>().unwrap_or(0.0);
            format!("Pin {} mm, gaps {} mm (sliding fit {} + 0.2).", r2(2.0 * (d / 2.0 - g - 1.2).min(d * 0.3)), r2(g), r2(s.fit.slide as f64))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printer::DEFAULT_FIT;

    fn spec(part: PrintPart) -> Spec<'static> {
        let d = part.defaults();
        Spec { part, size: d[0], length: d[1].parse().unwrap(), width: d[2].parse().unwrap(), undercut: d[3].parse().unwrap(), plane: part.default_plane(), origin: [5.0, 2.0, -3.0], flip: false, fit: DEFAULT_FIT }
    }

    #[test]
    fn every_part_builds_closed_solids() {
        for part in PrintPart::ALL {
            for flip in [false, true] {
                let mut s = spec(part);
                s.flip = flip;
                let b = build(&s).unwrap_or_else(|e| panic!("{part:?}: {e}"));
                let mut all: Vec<&Geo> = b.bodies.iter().map(|x| &x.1).collect();
                all.extend(b.join.iter());
                all.extend(b.cut.iter());
                assert!(!all.is_empty(), "{part:?}");
                for g in all {
                    assert!(g.is_closed_manifold(), "{part:?} flip {flip} is not closed");
                    assert!(g.volume() > 0.0, "{part:?}");
                }
            }
        }
    }

    #[test]
    fn hinge_leaves_do_not_touch() {
        let b = build(&spec(PrintPart::Hinge)).unwrap();
        assert_eq!(b.bodies.len(), 2);
        let both = csg::boolean(&b.bodies[0].1, &b.bodies[1].1, BoolOp::Intersect).unwrap();
        assert!(both.volume().abs() < 1e-3, "the leaves overlap by {} mm3", both.volume());
        // on the bed: nothing below the plane, the knuckles 8 mm tall
        let (lo, hi) = b.bodies[0].1.bounds().unwrap();
        assert!((lo.y - 2.0).abs() < 1e-3 && (hi.y - 10.0).abs() < 1e-2, "{lo} {hi}");
    }

    #[test]
    fn teardrop_points_up_on_front_and_side_planes() {
        for plane in [PlaneKind::XY, PlaneKind::YZ] {
            let mut s = spec(PrintPart::TeardropHole);
            s.plane = plane;
            s.origin = [0.0; 3];
            let g = build(&s).unwrap().cut.unwrap();
            let (lo, hi) = g.bounds().unwrap();
            let r = 3.2 / 2.0;
            assert!((hi.y - r * std::f32::consts::SQRT_2).abs() < 1e-3 && (lo.y + r).abs() < 0.01, "{plane:?}: {lo} {hi}");
        }
        let mut s = spec(PrintPart::TeardropHole);
        s.plane = PlaneKind::XZ;
        assert!(build(&s).is_err());
    }

    #[test]
    fn snap_fit_hook_matches_the_strain() {
        let y = snap_undercut(15.0, 1.6, 0.015);
        assert!((y - 1.413).abs() < 0.01, "{y}");
        assert!((snap_strain(15.0, 1.6, y) - 0.015).abs() < 1e-9);
        let b = build(&spec(PrintPart::SnapFit)).unwrap().join.unwrap();
        let (lo, hi) = b.bounds().unwrap();
        // along X from 0.5 mm inside the root, hook up in Y, 6 mm wide in Z
        assert!((hi.x - lo.x - 15.5).abs() < 1e-3 && (hi.y - lo.y - (1.6 + 1.4)).abs() < 1e-3 && (hi.z - lo.z - 6.0).abs() < 1e-3, "{lo} {hi}");
    }

    #[test]
    fn hole_offset_widens_inserts_and_pockets() {
        let mut s = spec(PrintPart::InsertBoss);
        let narrow = build(&s).unwrap().cut.unwrap().volume();
        s.fit.hole_offset = 0.3;
        let wide = build(&s).unwrap().cut.unwrap().volume();
        assert!(wide > narrow * 1.1, "{narrow} {wide}");
        let b = build(&spec(PrintPart::NutPocket)).unwrap();
        assert_eq!(b.hardware[0].desc, "M3 hex nut");
        assert_eq!(PrintPart::parse("captive nut trap"), Some(PrintPart::NutPocket));
        assert_eq!(PrintPart::parse("print in place hinge"), Some(PrintPart::Hinge));
    }
}
