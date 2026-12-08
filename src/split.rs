//! Splitting a body that is too big for the printer into pieces that join again: a cut plane
//! across one axis, and a joint on the cut faces (dowel pin holes, a sliding dovetail, or
//! bolted ears). The clearances come from the design's fits (`printer::design_fit`).

use crate::csg::{self, BoolOp};
use crate::geo::Geo;
use crate::hardware;
use crate::model::Axis;
use crate::printable::Purchased;
use crate::printer::Fit;
use crate::sketch::{PlaneKind, Profile};
use crate::solid::{self, Placement};
use glam::DVec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Joint {
    /// Flat faces only: glue them.
    Plain,
    /// Holes for steel dowel pins in both faces.
    #[default]
    Dowels,
    /// A dovetail tenon on piece 1 that slides into a slot in piece 2.
    Dovetail,
    /// An ear on each side of each piece, bolted together.
    Bolts,
}

impl Joint {
    pub const ALL: [Joint; 4] = [Joint::Dowels, Joint::Dovetail, Joint::Bolts, Joint::Plain];
    pub fn label(self) -> &'static str {
        match self {
            Joint::Plain => "None (glue)",
            Joint::Dowels => "Dowel pins",
            Joint::Dovetail => "Dovetail",
            Joint::Bolts => "Bolted ears",
        }
    }
    pub fn parse(s: &str) -> Option<Joint> {
        let l = s.trim().to_ascii_lowercase();
        Some(match l.as_str() {
            x if x.contains("dowel") || x.contains("pin") => Joint::Dowels,
            x if x.contains("dove") || x.contains("slide") => Joint::Dovetail,
            x if x.contains("bolt") || x.contains("screw") || x.contains("flange") || x.contains("ear") => Joint::Bolts,
            x if x.contains("none") || x.contains("plain") || x.contains("glue") || x.contains("flat") => Joint::Plain,
            _ => return None,
        })
    }
    /// The size it is made for when none is given: the pin diameter or the bolt.
    pub fn default_size(self) -> &'static str {
        match self {
            Joint::Dowels => "4",
            Joint::Bolts => "M3",
            _ => "0",
        }
    }
    /// What the size means, if the joint has one.
    pub fn size_label(self) -> Option<&'static str> {
        match self {
            Joint::Dowels => Some("Pin diameter"),
            Joint::Bolts => Some("Bolt"),
            _ => None,
        }
    }
}

pub fn axis_index(a: Axis) -> usize {
    match a {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    }
}

fn axis_of(k: usize) -> Axis {
    [Axis::X, Axis::Y, Axis::Z][k]
}

/// The two pieces of a split and what joins them.
pub struct Pieces {
    /// The low side of the cut (with the dovetail tenon).
    pub a: Geo,
    pub b: Geo,
    pub hardware: Vec<Purchased>,
}

type P2 = [f64; 2];

/// The outline of the body where the plane `axis = at` cuts it, as segments in the other two
/// axes (in the order k+1, k+2).
fn section(g: &Geo, k: usize, at: f64) -> Vec<[P2; 2]> {
    let (i, j) = ((k + 1) % 3, (k + 2) % 3);
    let mut out = vec![];
    for (_, t) in g.triangles() {
        let p: Vec<DVec3> = t.iter().map(|&n| g.points[n as usize].as_dvec3()).collect();
        let d: Vec<f64> = p.iter().map(|q| q[k] - at).collect();
        let mut hits: Vec<P2> = vec![];
        for e in 0..3 {
            let (a, b) = (e, (e + 1) % 3);
            if (d[a] < 0.0) != (d[b] < 0.0) {
                let s = d[a] / (d[a] - d[b]);
                let q = p[a] + (p[b] - p[a]) * s;
                hits.push([q[i], q[j]]);
            }
        }
        if hits.len() == 2 {
            out.push([hits[0], hits[1]]);
        }
    }
    out
}

fn inside(p: P2, segs: &[[P2; 2]]) -> bool {
    let mut n = 0;
    for [a, b] in segs {
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            if x > p[0] {
                n += 1;
            }
        }
    }
    n % 2 == 1
}

fn dist_to_seg(p: P2, [a, b]: [P2; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-18 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) };
    let (x, y) = (a[0] + dx * t - p[0], a[1] + dy * t - p[1]);
    (x * x + y * y).sqrt()
}

fn seg_bounds(segs: &[[P2; 2]]) -> (P2, P2) {
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    for s in segs {
        for p in s {
            for c in 0..2 {
                lo[c] = lo[c].min(p[c]);
                hi[c] = hi[c].max(p[c]);
            }
        }
    }
    (lo, hi)
}

/// Places for pins of radius `clear` (hole plus wall) inside the section: two as far apart as
/// possible, or one when the section is too small for two.
fn pin_spots(segs: &[[P2; 2]], clear: f64) -> Vec<P2> {
    let (lo, hi) = seg_bounds(segs);
    let step = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 40.0).max(0.25);
    let mut ok = vec![];
    let mut y = lo[1] + step / 2.0;
    while y < hi[1] {
        let mut x = lo[0] + step / 2.0;
        while x < hi[0] {
            let p = [x, y];
            if inside(p, segs) && segs.iter().all(|s| dist_to_seg(p, *s) >= clear) {
                ok.push(p);
            }
            x += step;
        }
        y += step;
    }
    if ok.is_empty() {
        return ok;
    }
    let d2 = |a: P2, b: P2| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2);
    let mut best = (0.0, 0, 0);
    for a in 0..ok.len() {
        for b in a + 1..ok.len() {
            let d = d2(ok[a], ok[b]);
            if d > best.0 {
                best = (d, a, b);
            }
        }
    }
    if best.0.sqrt() >= 2.0 * clear {
        return vec![ok[best.1], ok[best.2]];
    }
    // one pin, in the middle of the places it fits
    let c = ok.iter().fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
    let c = [c[0] / ok.len() as f64, c[1] / ok.len() as f64];
    let one = ok.iter().copied().min_by(|a, b| d2(*a, c).total_cmp(&d2(*b, c))).expect("not empty");
    vec![one]
}

/// A prism along world axis `k` from `w0` to `w1`, with its outline given in the other two
/// axes (k+1, k+2).
fn along_axis(k: usize, outline: &[P2], w0: f64, w1: f64) -> Geo {
    let plane = match k {
        0 => PlaneKind::YZ,
        1 => PlaneKind::XZ,
        _ => PlaneKind::XY,
    };
    let (i, j) = ((k + 1) % 3, (k + 2) % 3);
    let pts = outline
        .iter()
        .map(|q| {
            let mut w = [0.0; 3];
            w[i] = q[0];
            w[j] = q[1];
            let l = plane.to_local(w);
            [l[0], l[1]]
        })
        .collect();
    solid::prism(&Profile { outer: pts, holes: vec![], depth: 0 }, &Placement::at(plane, [0.0; 3]), w0, w1)
}

fn circle_at(c: P2, r: f64) -> Vec<P2> {
    let n = ((r * 8.0).ceil() as usize).clamp(24, 48);
    (0..n).map(|s| {
        let a = std::f64::consts::TAU * s as f64 / n as f64;
        [c[0] + r * a.cos(), c[1] + r * a.sin()]
    }).collect()
}

fn rect(lo: P2, hi: P2) -> Vec<P2> {
    vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]
}

const DOWEL_LENGTHS: [f64; 8] = [8.0, 10.0, 12.0, 16.0, 20.0, 24.0, 30.0, 40.0];
const SCREW_LENGTHS: [f64; 13] = [6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 60.0];

fn sub(a: &Geo, b: &Geo) -> Result<Geo, String> {
    csg::boolean(a, b, BoolOp::Subtract)
}

fn add(a: &Geo, b: &Geo) -> Result<Geo, String> {
    csg::boolean(a, b, BoolOp::Union)
}

/// Repeated cuts can leave two copies of a point a fraction of a micron apart, with a sliver
/// gap between them: merge them and mend the edges (as the Rib feature does).
fn tidy(g: Geo) -> Geo {
    if g.is_closed_manifold() {
        return g;
    }
    let mut t = g.clone();
    t.fuse(1e-3);
    if !t.is_closed_manifold() {
        csg::fix_t_junctions(&mut t, 1e-3);
    }
    if t.is_closed_manifold() {
        t
    } else {
        g
    }
}

/// Cuts `g` across `axis` at `at` (world mm) and adds the joint.
pub fn split(g: &Geo, axis: Axis, at: f64, joint: Joint, size: &str, fit: Fit) -> Result<Pieces, String> {
    let k = axis_index(axis);
    let (lo, hi) = g.bounds().ok_or("the body is empty")?;
    let (lo, hi) = (lo.as_dvec3(), hi.as_dvec3());
    if at <= lo[k] + 1.0 || at >= hi[k] - 1.0 {
        return Err(format!("the cut must be inside the body: {} between {} and {}", ["X", "Y", "Z"][k], crate::expr::fmt((lo[k] * 10.0).round() / 10.0 + 1.0), crate::expr::fmt((hi[k] * 10.0).round() / 10.0 - 1.0)));
    }
    let pad = 20.0;
    let half = |low: bool| {
        let (mut a, mut b) = (lo - DVec3::splat(pad), hi + DVec3::splat(pad));
        if low {
            b[k] = at;
        } else {
            a[k] = at;
        }
        crate::prims::make_box((b - a).as_vec3(), ((a + b) / 2.0).as_vec3(), 1)
    };
    let mut a = csg::boolean(g, &half(true), BoolOp::Intersect)?;
    let mut b = csg::boolean(g, &half(false), BoolOp::Intersect)?;
    if a.prims.is_empty() || b.prims.is_empty() {
        return Err("the cut misses the body".into());
    }
    // the section a hair to the side, so faces lying in the cut plane are not counted
    let segs = section(g, k, at + 1e-4);
    if segs.len() < 3 && joint != Joint::Plain {
        return Err("the cut plane does not go through the body".into());
    }
    let extra = fit.hole_offset as f64;
    let mut hardware = vec![];
    match joint {
        Joint::Plain => {}
        Joint::Dowels => {
            let d: f64 = size.trim().trim_end_matches("mm").trim().parse().ok().filter(|d| *d > 0.0).ok_or_else(|| format!("the pin diameter '{size}' is not a number"))?;
            // a steel pin presses into a hole printed at its true size
            let hole = d + extra;
            let room = (at - lo[k]).min(hi[k] - at);
            let want = DOWEL_LENGTHS.iter().copied().find(|l| *l >= 3.0 * d).unwrap_or(40.0);
            let fits: Vec<f64> = DOWEL_LENGTHS.iter().copied().filter(|l| l / 2.0 + 1.5 <= room).collect();
            let pin_l = if want / 2.0 + 1.5 <= room { want } else { *fits.last().ok_or("the pieces are too short for dowel pins")? };
            let spots = pin_spots(&segs, hole / 2.0 + (d * 0.5).max(1.6));
            if spots.is_empty() {
                return Err(format!("the section is too thin for {} mm pins: use smaller pins, a dovetail or no joint", crate::expr::fmt(d)));
            }
            let depth = pin_l / 2.0 + 0.5;
            for p in &spots {
                let tool = along_axis(k, &circle_at(*p, hole / 2.0), at - depth, at + depth);
                a = sub(&a, &tool)?;
                b = sub(&b, &tool)?;
                hardware.push(Purchased { desc: format!("{} x {} mm dowel pin", crate::expr::fmt(d), crate::expr::fmt(pin_l)), material: "Steel", mass: std::f64::consts::PI * (d / 2.0).powi(2) * pin_l * 7.85 / 1000.0 });
            }
        }
        Joint::Dovetail => {
            let (slo, shi) = seg_bounds(&segs);
            // the tenon runs along the longer side of the section and spans the shorter one
            let run = if shi[0] - slo[0] >= shi[1] - slo[1] { 0 } else { 1 };
            let span = 1 - run;
            let s = shi[span] - slo[span];
            let c = (shi[span] + slo[span]) / 2.0;
            let (w0, w1) = (0.35 * s, 0.5 * s);
            let h = (0.4 * s).clamp(4.0, 15.0);
            if s < 10.0 {
                return Err("the section is too small for a dovetail (under 10 mm): use dowels or no joint".into());
            }
            if hi[k] - at < h + 2.0 {
                return Err("piece 2 is too short for the dovetail".into());
            }
            let gap = (fit.slide as f64 / 2.0 + 0.1).clamp(0.1, 0.4);
            // outline in (span, axis), extruded along the run axis
            let run_axis = (k + 1 + run) % 3;
            let to_world = |pts: Vec<P2>| -> Vec<P2> {
                // along_axis wants the outline in (run_axis+1, run_axis+2)
                let (i, j) = ((run_axis + 1) % 3, (run_axis + 2) % 3);
                let span_axis = (k + 1 + span) % 3;
                pts.into_iter().map(|[q, w]| {
                    let mut v = [0.0; 3];
                    v[span_axis] = q;
                    v[k] = w;
                    [v[i], v[j]]
                }).collect()
            };
            let (r0, r1) = (slo[run] - 1.0, shi[run] + 1.0);
            let tenon = along_axis(run_axis, &to_world(vec![[c - w0 / 2.0, at - 0.5], [c + w0 / 2.0, at - 0.5], [c + w1 / 2.0, at + h], [c - w1 / 2.0, at + h]]), r0, r1);
            let slot = along_axis(run_axis, &to_world(vec![[c - w0 / 2.0 - gap, at - 1.0], [c + w0 / 2.0 + gap, at - 1.0], [c + w1 / 2.0 + gap, at + h + gap], [c - w1 / 2.0 - gap, at + h + gap]]), r0 - 1.0, r1 + 1.0);
            // the tenon keeps to the body's outline
            let tenon = csg::boolean(&tenon, g, BoolOp::Intersect)?;
            a = add(&a, &tenon)?;
            b = sub(&b, &slot)?;
        }
        Joint::Bolts => {
            let m = hardware::metric(size).ok_or_else(|| format!("unknown bolt size '{size}' (use M2 to M8)"))?;
            let e = m.washer_d.max(m.nut_s * 1.2) + 3.0;
            let t = (m.d * 2.0).max(5.0);
            let (slo, shi) = seg_bounds(&segs);
            let p = if shi[0] - slo[0] >= shi[1] - slo[1] { 0 } else { 1 };
            let q = 1 - p;
            // an ear past each end of the section, on the outline's furthest point
            for side in [1.0, -1.0] {
                let far = segs.iter().flat_map(|s| s.iter()).map(|x| x[p] * side).fold(f64::MIN, f64::max) * side;
                // the middle of the outline's edge there
                let near: Vec<f64> = segs.iter().flat_map(|s| s.iter()).filter(|x| (x[p] - far).abs() < 0.5).map(|x| x[q]).collect();
                let mid = (near.iter().copied().fold(f64::MAX, f64::min) + near.iter().copied().fold(f64::MIN, f64::max)) / 2.0;
                let mut ext = [0.0; 2];
                ext[p] = far;
                ext[q] = mid;
                let mut e0 = [0.0; 2];
                let mut e1 = [0.0; 2];
                e0[p] = ext[p] - 3.0 * side;
                e1[p] = ext[p] + e * side;
                e0[q] = ext[q] - e / 2.0;
                e1[q] = ext[q] + e / 2.0;
                let (lo2, hi2) = ([e0[0].min(e1[0]), e0[1].min(e1[1])], [e0[0].max(e1[0]), e0[1].max(e1[1])]);
                let mut c = [0.0; 2];
                c[p] = ext[p] + e / 2.0 * side;
                c[q] = ext[q];
                let hole = along_axis(k, &circle_at(c, (m.clearance + extra) / 2.0), at - t - 1.0, at + t + 1.0);
                a = sub(&add(&a, &along_axis(k, &rect(lo2, hi2), at - t, at))?, &hole)?;
                b = sub(&add(&b, &along_axis(k, &rect(lo2, hi2), at, at + t))?, &hole)?;
            }
            let need = 2.0 * t + 2.0 * m.washer_h + m.nut_m + 1.0;
            let l = SCREW_LENGTHS.iter().copied().find(|l| *l >= need).unwrap_or(60.0);
            let steel = |v: f64| v * 7.85 / 1000.0;
            for _ in 0..2 {
                hardware.push(Purchased { desc: hardware::describe("Screw", m.name, l), material: "Steel", mass: steel(std::f64::consts::PI * (m.d / 2.0).powi(2) * l + std::f64::consts::PI * (m.head_d / 2.0).powi(2) * m.head_h) });
                hardware.push(Purchased { desc: hardware::describe("Nut", m.name, 0.0), material: "Steel", mass: steel(3f64.sqrt() / 2.0 * m.nut_s * m.nut_s * m.nut_m * 0.8) });
            }
        }
    }
    Ok(Pieces { a: tidy(a), b: tidy(b), hardware })
}

/// Where to cut a body so every piece fits the bed: cuts across its longest axis, evenly
/// spaced, leaving room for a dovetail tenon. Empty when it fits already.
pub fn suggest(g: &Geo, bed: [f32; 3], margin: f32) -> (Axis, Vec<f64>) {
    let Some((lo, hi)) = g.bounds() else { return (Axis::X, vec![]) };
    let size = hi - lo;
    let k = if size.x >= size.y && size.x >= size.z { 0 } else if size.y >= size.z { 1 } else { 2 };
    let long = size[k];
    // the piece's other two sides must fit as well, in some orientation
    let mut beds = [bed[0] - 2.0 * margin, bed[1] - 2.0 * margin, bed[2]];
    beds.sort_by(|a, b| b.total_cmp(a));
    let mut sides = [size.x, size.y, size.z];
    sides.sort_by(|a, b| b.total_cmp(a));
    if sides.iter().zip(beds.iter()).all(|(s, b)| s <= b) {
        return (axis_of(k), vec![]);
    }
    let limit = (bed[0].min(bed[1]) - 2.0 * margin - 16.0).max(20.0);
    let n = (long / limit).ceil().max(2.0) as usize;
    let cuts = (1..n).map(|i| ((lo[k] + long * i as f32 / n as f32) as f64 * 10.0).round() / 10.0).collect();
    (axis_of(k), cuts)
}

/// The middle of a body along an axis (where a cut goes when none is given).
pub fn middle(g: &Geo, axis: Axis) -> Option<f64> {
    let (lo, hi) = g.bounds()?;
    let k = axis_index(axis);
    Some((((lo[k] + hi[k]) / 2.0) as f64 * 10.0).round() / 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printer::DEFAULT_FIT;
    use glam::Vec3;

    fn bar(len: f32) -> Geo {
        crate::prims::make_box(Vec3::new(len, 20.0, 30.0), Vec3::new(0.0, 10.0, 0.0), 1)
    }

    #[test]
    fn every_joint_gives_two_closed_pieces_with_the_volume_kept() {
        let g = bar(300.0);
        let whole = g.volume();
        for joint in Joint::ALL {
            let p = split(&g, Axis::X, 10.0, joint, joint.default_size(), DEFAULT_FIT).unwrap_or_else(|e| panic!("{joint:?}: {e}"));
            for (n, x) in [("a", &p.a), ("b", &p.b)] {
                assert!(x.is_closed_manifold(), "{joint:?} piece {n} is not closed");
            }
            let (la, ha) = p.a.bounds().unwrap();
            let (lb, hb) = p.b.bounds().unwrap();
            assert!((la.x + 150.0).abs() < 1e-3 && (hb.x - 150.0).abs() < 1e-3, "{joint:?}");
            match joint {
                Joint::Plain => {
                    assert!(((p.a.volume() + p.b.volume()) - whole).abs() < whole * 1e-4);
                    assert!((ha.x - 10.0).abs() < 1e-3 && (lb.x - 10.0).abs() < 1e-3);
                }
                Joint::Dowels => {
                    assert_eq!(p.hardware.len(), 2, "two pins in a 20 x 30 section");
                    assert_eq!(p.hardware[0].desc, "4 x 12 mm dowel pin");
                    assert!(p.a.volume() + p.b.volume() < whole);
                }
                Joint::Dovetail => {
                    // the tenon reaches into piece 2's side; the slot is a little bigger than the tenon
                    assert!(ha.x > 14.0, "{ha}");
                    let gap = whole - p.a.volume() - p.b.volume();
                    assert!(gap > 0.0 && gap < whole * 0.01, "{gap}");
                    assert!(p.hardware.is_empty());
                }
                Joint::Bolts => {
                    assert!(hb.y > 20.0 + 5.0 || hb.z > 15.0 + 5.0 || la.y < -5.0 || la.z < -20.0, "ears stick out: {la} {hb}");
                    assert_eq!(p.hardware.iter().filter(|h| h.desc.contains("cap screw")).count(), 2);
                    assert_eq!(p.hardware.iter().filter(|h| h.desc == "M3 hex nut").count(), 2);
                }
            }
        }
        assert!(split(&g, Axis::X, 149.5, Joint::Plain, "0", DEFAULT_FIT).is_err());
    }

    #[test]
    fn suggests_cuts_only_for_parts_too_big() {
        let bed = [256.0, 256.0, 256.0];
        assert!(suggest(&bar(200.0), bed, 5.0).1.is_empty());
        let (axis, cuts) = suggest(&bar(500.0), bed, 5.0);
        assert_eq!(axis, Axis::X);
        assert_eq!(cuts, vec![-83.3, 83.3]);
        let (_, cuts) = suggest(&bar(300.0), bed, 5.0);
        assert_eq!(cuts, vec![0.0]);
    }

    #[test]
    fn pins_stay_inside_a_round_section() {
        let rod = crate::prims::make_tube(12.0, 12.0, 300.0, Vec3::ZERO, 48, 1, true);
        let segs = section(&rod, 1, 0.0);
        let spots = pin_spots(&segs, 2.0 + 2.0);
        assert_eq!(spots.len(), 2);
        for p in spots {
            assert!((p[0] * p[0] + p[1] * p[1]).sqrt() <= 12.0 - 4.0 + 0.1, "{p:?}");
        }
    }
}
