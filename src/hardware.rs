//! Standard hardware for robots: metric screws, nuts, washers, standoffs, ball bearings,
//! shafts, hobby servos and horns, and the holes they need (clearance, tapped,
//! counterbored, heat-set insert). Sizes are the usual catalogue values in mm.
//!
//! Every part is built at a placement on a plane: "up" is the plane normal. Screws
//! stand with the underside of the head at the position (shank going down); nuts,
//! washers, standoffs, bearings, shafts and horns sit on the position going up; a servo
//! hangs from its mounting tabs at the position; a hole cuts down from the position.

use crate::csg::{self, BoolOp};
use crate::geo::Geo;
use crate::sketch::{PlaneKind, Profile, V2};
use crate::solid::{self, Placement};
use serde::{Deserialize, Serialize};

/// Metric screw sizes and what goes with them.
#[derive(Clone, Copy, Debug)]
pub struct Metric {
    pub name: &'static str,
    pub d: f64,
    /// Socket head cap screw (ISO 4762): head diameter and height, hex key size.
    pub head_d: f64,
    pub head_h: f64,
    pub key: f64,
    /// Hex nut (ISO 4032): across flats and height.
    pub nut_s: f64,
    pub nut_m: f64,
    /// Flat washer (ISO 7089): outside diameter and thickness.
    pub washer_d: f64,
    pub washer_h: f64,
    pub tap: f64,
    pub clearance: f64,
    /// Hole for a brass heat-set insert in a 3D print, and the insert length.
    pub insert_d: f64,
    pub insert_l: f64,
}

pub const METRIC: [Metric; 7] = [
    Metric { name: "M2", d: 2.0, head_d: 3.8, head_h: 2.0, key: 1.5, nut_s: 4.0, nut_m: 1.6, washer_d: 5.0, washer_h: 0.3, tap: 1.6, clearance: 2.2, insert_d: 3.2, insert_l: 3.0 },
    Metric { name: "M2.5", d: 2.5, head_d: 4.5, head_h: 2.5, key: 2.0, nut_s: 5.0, nut_m: 2.0, washer_d: 6.0, washer_h: 0.5, tap: 2.05, clearance: 2.7, insert_d: 3.6, insert_l: 4.0 },
    Metric { name: "M3", d: 3.0, head_d: 5.5, head_h: 3.0, key: 2.5, nut_s: 5.5, nut_m: 2.4, washer_d: 7.0, washer_h: 0.5, tap: 2.5, clearance: 3.2, insert_d: 4.0, insert_l: 5.7 },
    Metric { name: "M4", d: 4.0, head_d: 7.0, head_h: 4.0, key: 3.0, nut_s: 7.0, nut_m: 3.2, washer_d: 9.0, washer_h: 0.8, tap: 3.3, clearance: 4.3, insert_d: 5.6, insert_l: 8.1 },
    Metric { name: "M5", d: 5.0, head_d: 8.5, head_h: 5.0, key: 4.0, nut_s: 8.0, nut_m: 4.7, washer_d: 10.0, washer_h: 1.0, tap: 4.2, clearance: 5.3, insert_d: 6.4, insert_l: 9.5 },
    Metric { name: "M6", d: 6.0, head_d: 10.0, head_h: 6.0, key: 5.0, nut_s: 10.0, nut_m: 5.2, washer_d: 12.0, washer_h: 1.6, tap: 5.0, clearance: 6.4, insert_d: 8.0, insert_l: 12.7 },
    Metric { name: "M8", d: 8.0, head_d: 13.0, head_h: 8.0, key: 6.0, nut_s: 13.0, nut_m: 6.8, washer_d: 16.0, washer_h: 1.6, tap: 6.8, clearance: 8.4, insert_d: 9.6, insert_l: 12.7 },
];

/// "M3", "m3", "M3x12", "3" all find M3.
pub fn metric(size: &str) -> Option<Metric> {
    let l = size.trim().to_ascii_lowercase();
    let l = l.strip_prefix('m').unwrap_or(&l);
    let n: f64 = l.split(|c: char| !(c.is_ascii_digit() || c == '.')).next()?.parse().ok()?;
    METRIC.iter().copied().find(|m| (m.d - n).abs() < 1e-9)
}

/// Deep-groove ball bearings: (name, bore, outside diameter, width).
pub const BEARINGS: [(&str, f64, f64, f64); 12] = [
    ("MR85", 5.0, 8.0, 2.5),
    ("MR105", 5.0, 10.0, 4.0),
    ("623", 3.0, 10.0, 4.0),
    ("624", 4.0, 13.0, 5.0),
    ("625", 5.0, 16.0, 5.0),
    ("626", 6.0, 19.0, 6.0),
    ("688", 8.0, 16.0, 5.0),
    ("608", 8.0, 22.0, 7.0),
    ("6800", 10.0, 19.0, 5.0),
    ("6000", 10.0, 26.0, 8.0),
    ("6001", 12.0, 28.0, 8.0),
    ("6200", 10.0, 30.0, 9.0),
];

pub fn bearing(name: &str) -> Option<(f64, f64, f64)> {
    let n = name.trim().to_ascii_uppercase();
    let n = n.trim_end_matches("ZZ").trim_end_matches("-2RS").trim_end_matches("2RS");
    BEARINGS.iter().find(|b| b.0 == n).map(|b| (b.1, b.2, b.3))
}

/// Hobby servo bodies: (name, length, width, body height, tab height from the bottom,
/// tab length, output shaft offset from the body centre along the length, horn diameter).
pub const SERVO_BODIES: [(&str, f64, f64, f64, f64, f64, f64, f64); 4] = [
    ("SG90", 22.8, 12.6, 22.7, 15.9, 32.5, 5.4, 20.0),
    ("MG90S", 22.8, 12.2, 22.5, 15.7, 32.5, 5.4, 20.0),
    ("MG996R", 40.8, 20.1, 38.0, 26.7, 54.5, 10.0, 25.0),
    ("DS3218", 40.5, 20.2, 40.0, 28.0, 54.0, 10.0, 25.0),
];

fn servo_body(name: &str) -> Option<(f64, f64, f64, f64, f64, f64, f64)> {
    let n = name.trim().to_ascii_uppercase();
    SERVO_BODIES.iter().find(|s| s.0 == n).map(|s| (s.1, s.2, s.3, s.4, s.5, s.6, s.7))
}

/// The kinds of hardware part.
pub const PARTS: [&str; 8] = ["Screw", "Nut", "Washer", "Standoff", "Bearing", "Shaft", "Servo", "Horn"];

/// Sizes to offer for a part kind.
pub fn sizes(part: &str) -> Vec<&'static str> {
    match part {
        "Bearing" => BEARINGS.iter().map(|b| b.0).collect(),
        "Servo" | "Horn" => SERVO_BODIES.iter().map(|s| s.0).collect(),
        "Shaft" => vec!["3", "4", "5", "6", "8", "10", "12"],
        _ => METRIC.iter().map(|m| m.name).collect(),
    }
}

/// Whether the part has a length the user chooses.
pub fn has_length(part: &str) -> bool {
    matches!(part, "Screw" | "Standoff" | "Shaft")
}

pub fn default_length(part: &str, size: &str) -> f64 {
    match part {
        "Screw" => metric(size).map(|m| (m.d * 4.0).round()).unwrap_or(12.0),
        "Standoff" => 10.0,
        _ => 50.0,
    }
}

/// How a screw hole fits its screw.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HoleFit {
    /// The screw passes through freely.
    #[default]
    Clearance,
    /// Drilled to the tap size for cutting a thread.
    Tapped,
    /// Clearance with a pocket for the cap-screw head.
    Counterbore,
    /// Sized for a brass heat-set insert in a 3D print.
    HeatSet,
}

impl HoleFit {
    pub const ALL: [HoleFit; 4] = [HoleFit::Clearance, HoleFit::Tapped, HoleFit::Counterbore, HoleFit::HeatSet];
    pub fn label(self) -> &'static str {
        match self {
            HoleFit::Clearance => "Clearance",
            HoleFit::Tapped => "Tapped",
            HoleFit::Counterbore => "Counterbore",
            HoleFit::HeatSet => "Heat-set insert",
        }
    }
    pub fn parse(s: &str) -> Option<HoleFit> {
        let l = s.trim().to_ascii_lowercase();
        Some(match l.as_str() {
            x if x.contains("heat") || x.contains("insert") => HoleFit::HeatSet,
            x if x.contains("counterb") || x.contains("cbore") || x.contains("socket") => HoleFit::Counterbore,
            x if x.contains("tap") || x.contains("thread") => HoleFit::Tapped,
            x if x.contains("clear") || x.contains("through") || x.contains("loose") => HoleFit::Clearance,
            _ => return None,
        })
    }
}

// ---------------------------------------------------------------- geometry

fn circle(r: f64, hole: bool) -> Vec<V2> {
    let n = ((r * 8.0).ceil() as usize).clamp(24, 72);
    let mut v: Vec<V2> = (0..n).map(|i| {
        let a = std::f64::consts::TAU * i as f64 / n as f64;
        [r * a.cos(), r * a.sin()]
    }).collect();
    if hole {
        v.reverse();
    }
    v
}

fn hexagon(across_flats: f64, hole: bool) -> Vec<V2> {
    let r = across_flats / 3f64.sqrt();
    let mut v: Vec<V2> = (0..6).map(|i| {
        let a = std::f64::consts::TAU * i as f64 / 6.0;
        [r * a.cos(), r * a.sin()]
    }).collect();
    if hole {
        v.reverse();
    }
    v
}

fn disc(r: f64) -> Profile {
    Profile { outer: circle(r, false), holes: vec![], depth: 0 }
}

fn ring(r_out: f64, r_in: f64) -> Profile {
    Profile { outer: circle(r_out, false), holes: vec![circle(r_in, true)], depth: 0 }
}

fn rect_at(c: V2, w: f64, h: f64) -> Profile {
    let (x0, x1, y0, y1) = (c[0] - w / 2.0, c[0] + w / 2.0, c[1] - h / 2.0, c[1] + h / 2.0);
    Profile { outer: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], holes: vec![], depth: 0 }
}

fn union(a: Geo, b: Geo) -> Result<Geo, String> {
    csg::boolean(&a, &b, BoolOp::Union)
}

fn need_length(l: f64, what: &str) -> Result<f64, String> {
    if l > 0.0 {
        Ok(l)
    } else {
        Err(format!("the {what} length must be more than 0"))
    }
}

/// Builds a hardware part. `length` is used by screws, standoffs and shafts.
pub fn build(part: &str, size: &str, length: f64, plane: PlaneKind, origin: [f64; 3]) -> Result<Geo, String> {
    let at = Placement::at(plane, origin);
    let bad_size = || format!("unknown {part} size '{size}' (use {})", sizes(part).join(", "));
    match part {
        "Screw" => {
            let m = metric(size).ok_or_else(bad_size)?;
            let l = need_length(length, "screw")?;
            // the shank reaches into the head so the union has real overlap
            let shank = solid::prism(&disc(m.d / 2.0), &at, -l, m.head_h / 2.0);
            let head = solid::prism(&Profile { outer: circle(m.head_d / 2.0, false), holes: vec![], depth: 0 }, &at, 0.0, m.head_h);
            let socket = solid::prism(&Profile { outer: hexagon(m.key, false), holes: vec![], depth: 0 }, &at, m.head_h * 0.45, m.head_h + 1.0);
            let g = union(head, shank)?;
            csg::boolean(&g, &socket, BoolOp::Subtract)
        }
        "Nut" => {
            let m = metric(size).ok_or_else(bad_size)?;
            Ok(solid::prism(&Profile { outer: hexagon(m.nut_s, false), holes: vec![circle(m.d / 2.0, true)], depth: 0 }, &at, 0.0, m.nut_m))
        }
        "Washer" => {
            let m = metric(size).ok_or_else(bad_size)?;
            Ok(solid::prism(&ring(m.washer_d / 2.0, m.clearance / 2.0), &at, 0.0, m.washer_h))
        }
        "Standoff" => {
            let m = metric(size).ok_or_else(bad_size)?;
            let l = need_length(length, "standoff")?;
            Ok(solid::prism(&Profile { outer: hexagon(m.nut_s, false), holes: vec![circle(m.d / 2.0, true)], depth: 0 }, &at, 0.0, l))
        }
        "Bearing" => {
            let (d, dd, b) = bearing(size).ok_or_else(bad_size)?;
            Ok(solid::prism(&ring(dd / 2.0, d / 2.0), &at, 0.0, b))
        }
        "Shaft" => {
            let d: f64 = size.trim().trim_end_matches("mm").trim().parse().map_err(|_| bad_size())?;
            if d <= 0.0 {
                return Err(bad_size());
            }
            let l = need_length(length, "shaft")?;
            Ok(solid::prism(&disc(d / 2.0), &at, 0.0, l))
        }
        "Servo" => {
            let (len, w, h, tab_h, tab_l, shaft_off, _) = servo_body(size).ok_or_else(bad_size)?;
            // tabs at the position: the body hangs below, the top and the spline stand above
            let body = solid::prism(&rect_at([0.0, 0.0], len, w), &at, -tab_h, h - tab_h);
            let tabs = solid::prism(&rect_at([0.0, 0.0], tab_l, w), &at, 0.0, 2.5);
            let spline_base = solid::prism(&disc(w * 0.28), &at.shifted(shaft_off), h - tab_h - 0.5, h - tab_h + 1.5);
            let spline = solid::prism(&disc(w * 0.12), &at.shifted(shaft_off), h - tab_h + 1.0, h - tab_h + 5.0);
            let g = union(union(body, tabs)?, spline_base)?;
            union(g, spline)
        }
        "Horn" => {
            let (_, w, _, _, _, _, horn_d) = servo_body(size).ok_or_else(bad_size)?;
            let t = if horn_d > 22.0 { 2.5 } else { 2.0 };
            let mut p = ring(horn_d / 2.0, w * 0.12 + 0.1);
            for k in 0..4 {
                let a = std::f64::consts::FRAC_PI_2 * k as f64;
                let r = horn_d * 0.35;
                let mut c = circle(0.6, true);
                for q in &mut c {
                    q[0] += r * a.cos();
                    q[1] += r * a.sin();
                }
                p.holes.push(c);
            }
            Ok(solid::prism(&p, &at, 0.0, t))
        }
        _ => Err(format!("unknown hardware '{part}' (use {})", PARTS.join(", "))),
    }
}

/// The solid a screw hole removes, cutting down from the position by `depth`. `extra` widens
/// the hole and counterbore diameters (the printer's measured hole offset, see `printer::Fit`).
pub fn hole_tool(size: &str, fit: HoleFit, depth: f64, plane: PlaneKind, origin: [f64; 3], extra: f64) -> Result<Geo, String> {
    let m = metric(size).ok_or_else(|| format!("unknown screw size '{size}' (use {})", METRIC.iter().map(|m| m.name).collect::<Vec<_>>().join(", ")))?;
    if depth <= 0.0 {
        return Err("the hole depth must be more than 0".into());
    }
    let at = Placement::at(plane, origin);
    let over = 0.5; // start above the face so the cut opens cleanly
    let d = match fit {
        HoleFit::Clearance | HoleFit::Counterbore => m.clearance,
        HoleFit::Tapped => m.tap,
        HoleFit::HeatSet => m.insert_d,
    } + extra;
    let depth = if fit == HoleFit::HeatSet { depth.max(m.insert_l + 0.5) } else { depth };
    let hole = solid::prism(&disc(d / 2.0), &at, -depth, over);
    if fit != HoleFit::Counterbore {
        return Ok(hole);
    }
    let cb_depth = m.head_h + 0.3;
    if cb_depth >= depth {
        return Err(format!("the hole must be deeper than the {} mm counterbore", crate::expr::fmt(cb_depth)));
    }
    let cb = solid::prism(&disc(m.head_d / 2.0 + 0.3 + extra / 2.0), &at, -cb_depth, over);
    union(hole, cb)
}

/// Text describing a part for the bill of materials and labels.
pub fn describe(part: &str, size: &str, length: f64) -> String {
    match part {
        "Screw" => format!("{size} x {} socket head cap screw", crate::expr::fmt(length)),
        "Standoff" => format!("{size} x {} hex standoff", crate::expr::fmt(length)),
        "Shaft" => format!("{size} mm shaft, {} long", crate::expr::fmt(length)),
        "Nut" => format!("{size} hex nut"),
        "Washer" => format!("{size} washer"),
        "Bearing" => format!("{size} ball bearing"),
        "Servo" => format!("{size} servo"),
        "Horn" => format!("{size} servo horn"),
        _ => format!("{size} {part}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_and_size_builds_a_closed_solid() {
        for part in PARTS {
            for size in sizes(part) {
                let g = build(part, size, default_length(part, size), PlaneKind::XZ, [0.0; 3]).unwrap_or_else(|e| panic!("{part} {size}: {e}"));
                assert!(g.is_closed_manifold(), "{part} {size} is not closed");
                assert!(g.volume() > 0.0, "{part} {size}");
            }
        }
    }

    #[test]
    fn sizes_match_the_tables() {
        let m = metric("m3x12").unwrap();
        assert_eq!((m.clearance, m.tap, m.head_d), (3.2, 2.5, 5.5));
        assert!(metric("M7").is_none());
        assert_eq!(bearing("608ZZ"), Some((8.0, 22.0, 7.0)));
        // a 608 bearing: ring volume pi/4 (22^2 - 8^2) 7, within the polygon error
        let g = build("Bearing", "608", 0.0, PlaneKind::XZ, [0.0; 3]).unwrap();
        let want = std::f64::consts::PI / 4.0 * (22.0f64.powi(2) - 8.0f64.powi(2)) * 7.0;
        assert!((g.volume() as f64 - want).abs() / want < 0.01, "{} vs {want}", g.volume());
        // a screw stands with its head on the position
        let s = build("Screw", "M3", 12.0, PlaneKind::XZ, [0.0, 10.0, 0.0]).unwrap();
        let (lo, hi) = s.bounds().unwrap();
        assert!((lo.y - -2.0).abs() < 1e-4 && (hi.y - 13.0).abs() < 1e-4, "{lo} {hi}");
        assert!(build("Screw", "M3", 0.0, PlaneKind::XZ, [0.0; 3]).is_err());
        assert!(build("Nut", "M9", 0.0, PlaneKind::XZ, [0.0; 3]).is_err());
    }

    #[test]
    fn hole_tools_have_the_right_size() {
        let cb = hole_tool("M3", HoleFit::Counterbore, 10.0, PlaneKind::XZ, [0.0; 3], 0.0).unwrap();
        assert!(cb.is_closed_manifold());
        let (lo, hi) = cb.bounds().unwrap();
        assert!((hi.x - lo.x - 6.1).abs() < 0.05, "counterbore width {}", hi.x - lo.x);
        assert!((lo.y + 10.0).abs() < 1e-4);
        let heat = hole_tool("M3", HoleFit::HeatSet, 2.0, PlaneKind::XZ, [0.0; 3], 0.0).unwrap();
        let (lo, hi) = heat.bounds().unwrap();
        assert!((hi.x - lo.x - 4.0).abs() < 0.05 && lo.y <= -6.2 + 1e-4, "insert hole {lo} {hi}");
        assert!(hole_tool("M3", HoleFit::Counterbore, 2.0, PlaneKind::XZ, [0.0; 3], 0.0).is_err());
        assert_eq!(HoleFit::parse("heat-set insert"), Some(HoleFit::HeatSet));
        assert_eq!(HoleFit::parse("tapped"), Some(HoleFit::Tapped));
    }
}
