//! Turning 2D profiles into closed solids (extrude, revolve) and the 2D outlines of
//! the robotics generators (spur gear, servo mount, robot link).

use crate::geo::Geo;
use crate::sketch::{area, circle_points, dist, PlaneKind, Profile, V2};
use glam::{DVec3, Vec3};
use std::f64::consts::{PI, TAU};

// ---------------------------------------------------------------- triangulation

fn cross(o: V2, a: V2, b: V2) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn segments_cross(p1: V2, p2: V2, q1: V2, q2: V2) -> bool {
    let d1 = cross(q1, q2, p1);
    let d2 = cross(q1, q2, p2);
    let d3 = cross(p1, p2, q1);
    let d4 = cross(p1, p2, q2);
    ((d1 > 1e-12 && d2 < -1e-12) || (d1 < -1e-12 && d2 > 1e-12)) && ((d3 > 1e-12 && d4 < -1e-12) || (d3 < -1e-12 && d4 > 1e-12))
}

/// Triangulates a polygon with holes (outer counter-clockwise, holes clockwise).
/// Returns triangles as indices into `outer ++ holes[0] ++ holes[1] ...`, each
/// counter-clockwise.
pub fn triangulate(outer: &[V2], holes: &[Vec<V2>]) -> Vec<[usize; 3]> {
    let mut pts: Vec<V2> = outer.to_vec();
    let mut starts = vec![];
    for h in holes {
        starts.push(pts.len());
        pts.extend_from_slice(h);
    }
    // the polygon as a list of indices; holes are bridged in, rightmost hole first
    let mut poly: Vec<usize> = (0..outer.len()).collect();
    let mut order: Vec<usize> = (0..holes.len()).filter(|&i| holes[i].len() >= 3).collect();
    let hmax = |i: usize| holes[i].iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
    order.sort_by(|&a, &b| hmax(b).total_cmp(&hmax(a)));
    for (done, &hi) in order.iter().enumerate() {
        let h = &holes[hi];
        let base = starts[hi];
        let m = (0..h.len()).max_by(|&a, &b| h[a][0].total_cmp(&h[b][0])).unwrap();
        let mp = h[m];
        // every edge that a bridge must not cross: the polygon so far and the holes still to come
        let mut walls: Vec<(V2, V2)> = (0..poly.len()).map(|i| (pts[poly[i]], pts[poly[(i + 1) % poly.len()]])).collect();
        for &other in &order[done..] {
            let o = &holes[other];
            walls.extend((0..o.len()).map(|i| (o[i], o[(i + 1) % o.len()])));
        }
        let mut cands: Vec<usize> = (0..poly.len()).collect();
        cands.sort_by(|&a, &b| {
            let (pa, pb) = (pts[poly[a]], pts[poly[b]]);
            let ka = (pa[0] < mp[0], dist(pa, mp));
            let kb = (pb[0] < mp[0], dist(pb, mp));
            ka.0.cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
        });
        let vis = cands.into_iter().find(|&c| {
            let cp = pts[poly[c]];
            // a vertex can appear several times after earlier bridges: the bridge must
            // leave through the inside corner of this copy
            in_wedge(&pts, &poly, c, mp) && !walls.iter().any(|&(a, b)| segments_cross(mp, cp, a, b))
        });
        let Some(c) = vis else { continue };
        let mut merged = poly[..=c].to_vec();
        for k in 0..=h.len() {
            merged.push(base + (m + k) % h.len());
        }
        merged.push(poly[c]);
        merged.extend_from_slice(&poly[c + 1..]);
        poly = merged;
    }
    ear_clip(&pts, poly)
}

/// Whether direction v -> `to` lies inside the polygon's corner at `poly[c]`
/// (the counter-clockwise sweep from the next edge to the previous one).
fn in_wedge(pts: &[V2], poly: &[usize], c: usize, to: V2) -> bool {
    let n = poly.len();
    let v = pts[poly[c]];
    // neighbours at a different position (bridges leave duplicates)
    let mut i = (c + 1) % n;
    while dist(pts[poly[i]], v) < 1e-12 && i != c {
        i = (i + 1) % n;
    }
    let mut j = (c + n - 1) % n;
    while dist(pts[poly[j]], v) < 1e-12 && j != c {
        j = (j + n - 1) % n;
    }
    let (next, prev) = (pts[poly[i]], pts[poly[j]]);
    let ang = |p: V2| (p[1] - v[1]).atan2(p[0] - v[0]);
    let wrap = |a: f64| a.rem_euclid(TAU);
    let sweep = wrap(ang(prev) - ang(next));
    let t = wrap(ang(to) - ang(next));
    let sweep = if sweep < 1e-12 { TAU } else { sweep };
    t > 1e-12 && t < sweep - 1e-12
}

fn ear_clip(pts: &[V2], mut poly: Vec<usize>) -> Vec<[usize; 3]> {
    let mut tris = vec![];
    let mut guard = 0;
    while poly.len() > 3 && guard < 100_000 {
        guard += 1;
        let n = poly.len();
        let mut clipped = false;
        for i in 0..n {
            let (ia, ib, ic) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if cross(a, b, c) <= 1e-12 {
                continue;
            }
            let blocked = poly.iter().any(|&j| {
                if j == ia || j == ib || j == ic {
                    return false;
                }
                let p = pts[j];
                // bridge duplicates sit exactly on a corner: they don't block
                if dist(p, a) < 1e-12 || dist(p, b) < 1e-12 || dist(p, c) < 1e-12 {
                    return false;
                }
                cross(a, b, p) >= -1e-12 && cross(b, c, p) >= -1e-12 && cross(c, a, p) >= -1e-12
            });
            if !blocked {
                tris.push([ia, ib, ic]);
                poly.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            // numerical trouble: drop the flattest corner and go on
            let n = poly.len();
            let i = (0..n)
                .min_by(|&x, &y| {
                    let f = |i: usize| cross(pts[poly[(i + n - 1) % n]], pts[poly[i]], pts[poly[(i + 1) % n]]).abs();
                    f(x).total_cmp(&f(y))
                })
                .unwrap();
            poly.remove(i);
        }
    }
    if poly.len() == 3 && cross(pts[poly[0]], pts[poly[1]], pts[poly[2]]) > 1e-12 {
        tris.push([poly[0], poly[1], poly[2]]);
    }
    tris
}

/// Merges triangles that share an edge while the result stays convex
/// (Hertel-Mehlhorn). Fewer, fatter polygons keep later booleans clean: the BSP
/// shreds long thin triangles into slivers.
pub fn convex_parts(pts: &[V2], tris: &[[usize; 3]]) -> Vec<Vec<usize>> {
    let mut polys: Vec<Option<Vec<usize>>> = tris.iter().map(|t| Some(t.to_vec())).collect();
    let mut owner: std::collections::HashMap<(usize, usize), usize> = std::collections::HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            owner.insert((t[k], t[(k + 1) % 3]), i);
        }
    }
    let convex = |p: &[usize]| {
        let n = p.len();
        let mut seen = std::collections::HashSet::new();
        if !p.iter().all(|i| seen.insert(*i)) {
            return false;
        }
        (0..n).all(|i| cross(pts[p[i]], pts[p[(i + 1) % n]], pts[p[(i + 2) % n]]) >= -1e-9)
    };
    let mut changed = true;
    while changed {
        changed = false;
        for i in 0..polys.len() {
            let Some(p) = polys[i].clone() else { continue };
            for k in 0..p.len() {
                let (a, b) = (p[k], p[(k + 1) % p.len()]);
                let Some(&j) = owner.get(&(b, a)) else { continue };
                if j == i || polys[j].is_none() {
                    continue;
                }
                let q = polys[j].clone().unwrap();
                // p from b round to a, then q's vertices strictly between a and b
                let pb = p.iter().position(|&x| x == b).unwrap();
                let mut merged: Vec<usize> = (0..p.len()).map(|t| p[(pb + t) % p.len()]).collect();
                let qa = q.iter().position(|&x| x == a).unwrap();
                for t in 1..q.len() {
                    let v = q[(qa + t) % q.len()];
                    if v == b {
                        break;
                    }
                    merged.push(v);
                }
                if convex(&merged) {
                    let n = merged.len();
                    for t in 0..n {
                        owner.insert((merged[t], merged[(t + 1) % n]), i);
                    }
                    polys[j] = None;
                    polys[i] = Some(merged);
                    changed = true;
                    break;
                }
            }
        }
    }
    polys.into_iter().flatten().collect()
}

// ---------------------------------------------------------------- solids

/// Where a sketch plane sits in the world.
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    pub plane: PlaneKind,
    /// World position of the sketch origin.
    pub origin: DVec3,
}

impl Placement {
    pub fn new(plane: PlaneKind, offset: f64) -> Self {
        let n = plane.frame().2;
        Placement { plane, origin: DVec3::from(n) * offset }
    }
    pub fn at(plane: PlaneKind, origin: [f64; 3]) -> Self {
        Placement { plane, origin: DVec3::from(origin) }
    }
    pub fn world(&self, p: V2, w: f64) -> Vec3 {
        (self.origin + DVec3::from(self.plane.to_world(p[0], p[1], w))).as_vec3()
    }
    pub fn normal(&self) -> DVec3 {
        DVec3::from(self.plane.frame().2)
    }
    /// The same placement moved `du` along the plane's u axis.
    pub fn shifted(&self, du: f64) -> Placement {
        Placement { plane: self.plane, origin: self.origin + DVec3::from(self.plane.frame().0) * du }
    }
}

/// Makes the surface face outwards (positive volume).
fn outward(mut g: Geo) -> Geo {
    if g.volume() < 0.0 {
        g.reverse();
    }
    g
}

/// Extrudes a profile from height `w0` to `w1` along the plane normal.
pub fn prism(p: &Profile, at: &Placement, w0: f64, w1: f64) -> Geo {
    let (w0, w1) = (w0.min(w1), w0.max(w1));
    let mut g = Geo::default();
    if w1 - w0 < 1e-9 || p.outer.len() < 3 {
        return g;
    }
    let mut outer = p.outer.clone();
    if area(&outer) < 0.0 {
        outer.reverse();
    }
    let holes: Vec<Vec<V2>> = p
        .holes
        .iter()
        .filter(|h| h.len() >= 3)
        .map(|h| {
            let mut h = h.clone();
            if area(&h) > 0.0 {
                h.reverse();
            }
            h
        })
        .collect();
    let mut loops = vec![outer.clone()];
    loops.extend(holes.iter().cloned());
    let total: usize = loops.iter().map(|l| l.len()).sum();
    for (w, _) in [(w0, 0), (w1, 1)] {
        for l in &loops {
            for q in l {
                g.add_point(at.world(*q, w));
            }
        }
    }
    let bot = |i: usize| i as u32;
    let top = |i: usize| (total + i) as u32;
    let mut base = 0;
    for l in &loops {
        let n = l.len();
        for i in 0..n {
            let (a, b) = (base + i, base + (i + 1) % n);
            g.add_poly(vec![bot(a), bot(b), top(b), top(a)]);
        }
        base += n;
    }
    let mut all = outer.clone();
    for h in &holes {
        all.extend_from_slice(h);
    }
    for part in convex_parts(&all, &triangulate(&outer, &holes)) {
        g.add_poly(part.iter().map(|&i| top(i)).collect());
        g.add_poly(part.iter().rev().map(|&i| bot(i)).collect());
    }
    outward(g)
}

fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn len2(a: V2) -> f64 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}
fn unit2(a: V2) -> V2 {
    let l = len2(a).max(1e-12);
    [a[0] / l, a[1] / l]
}

/// Rounds (`chamfer` false) or bevels every sharp corner of a closed loop. Corners that
/// turn by less than 15 degrees (the segments of circles and arcs) are left alone. The
/// radius is reduced where an edge is too short to hold it.
pub fn round_loop(l: &[V2], r: f64, chamfer: bool) -> Vec<V2> {
    let n = l.len();
    if n < 3 || r <= 0.0 {
        return l.to_vec();
    }
    let mut out = Vec::with_capacity(n * 4);
    for i in 0..n {
        let (a, c, b) = (l[(i + n - 1) % n], l[i], l[(i + 1) % n]);
        let (u1, u2) = (unit2(sub(a, c)), unit2(sub(b, c)));
        let cos = (u1[0] * u2[0] + u1[1] * u2[1]).clamp(-1.0, 1.0);
        let theta = cos.acos(); // the angle inside the corner, between the two edges
        if theta > std::f64::consts::PI - 15f64.to_radians() || theta < 1e-3 {
            out.push(c);
            continue;
        }
        let half = theta / 2.0;
        let tmax = 0.5 * len2(sub(a, c)).min(len2(sub(b, c)));
        let t = (r / half.tan()).min(tmax);
        let t1 = [c[0] + u1[0] * t, c[1] + u1[1] * t];
        let t2 = [c[0] + u2[0] * t, c[1] + u2[1] * t];
        if chamfer {
            out.push(t1);
            out.push(t2);
            continue;
        }
        let re = t * half.tan();
        let bis = unit2([u1[0] + u2[0], u1[1] + u2[1]]);
        let d = re / half.sin();
        let o = [c[0] + bis[0] * d, c[1] + bis[1] * d];
        let a1 = (t1[1] - o[1]).atan2(t1[0] - o[0]);
        let a2 = (t2[1] - o[1]).atan2(t2[0] - o[0]);
        let mut da = a2 - a1;
        while da > std::f64::consts::PI {
            da -= std::f64::consts::TAU;
        }
        while da < -std::f64::consts::PI {
            da += std::f64::consts::TAU;
        }
        let segs = ((da.abs() / 10f64.to_radians()).ceil() as usize).max(2);
        for k in 0..=segs {
            let a = a1 + da * k as f64 / segs as f64;
            out.push([o[0] + re * a.cos(), o[1] + re * a.sin()]);
        }
    }
    out
}

/// A profile with its corners rounded or bevelled (outer loop and holes).
pub fn round_profile(p: &Profile, r: f64, chamfer: bool) -> Profile {
    Profile { outer: round_loop(&p.outer, r, chamfer), holes: p.holes.iter().map(|h| round_loop(h, r, chamfer)).collect(), depth: p.depth }
}

/// Moves every vertex of a loop by `d` to its left (mitred corners, same vertex count).
/// For a counter-clockwise outer loop and clockwise holes this shrinks the material.
fn offset_left(l: &[V2], d: f64) -> Vec<V2> {
    let n = l.len();
    (0..n)
        .map(|i| {
            let (a, c, b) = (l[(i + n - 1) % n], l[i], l[(i + 1) % n]);
            let e1 = unit2(sub(c, a));
            let e2 = unit2(sub(b, c));
            let (n1, n2) = ([-e1[1], e1[0]], [-e2[1], e2[0]]);
            let den = (1.0 + n1[0] * n2[0] + n1[1] * n2[1]).max(0.25);
            [c[0] + (n1[0] + n2[0]) / den * d, c[1] + (n1[1] + n2[1]) / den * d]
        })
        .collect()
}

/// Extrudes a profile from `w0` to `w1` with its top and/or bottom edges rounded or
/// bevelled by `e`. Each ring of the side wall is the profile shrunk by an inset.
#[allow(clippy::too_many_arguments)]
pub fn prism_edged(p: &Profile, at: &Placement, w0: f64, w1: f64, e: f64, chamfer: bool, top: bool, bottom: bool) -> Result<Geo, String> {
    let (w0, w1) = (w0.min(w1), w0.max(w1));
    let sides = top as usize + bottom as usize;
    if e <= 0.0 || sides == 0 {
        return Ok(prism(p, at, w0, w1));
    }
    if e * sides as f64 > (w1 - w0) + 1e-9 {
        return Err(format!("the edge size {} is too big for a {} mm thick solid", expr_fmt(e), expr_fmt(w1 - w0)));
    }
    let mut outer = p.outer.clone();
    if area(&outer) < 0.0 {
        outer.reverse();
    }
    let holes: Vec<Vec<V2>> = p
        .holes
        .iter()
        .filter(|h| h.len() >= 3)
        .map(|h| {
            let mut h = h.clone();
            if area(&h) > 0.0 {
                h.reverse();
            }
            h
        })
        .collect();
    let mut loops = vec![outer];
    loops.extend(holes);
    // (inset, height) from the bottom to the top
    let k = if chamfer { 1 } else { 6 };
    let mut rings: Vec<(f64, f64)> = vec![];
    let q = std::f64::consts::FRAC_PI_2;
    if bottom {
        for i in 0..=k {
            let a = q * i as f64 / k as f64;
            rings.push(if chamfer { (e * (1.0 - i as f64), w0 + e * i as f64) } else { (e * (1.0 - a.sin()), w0 + e * (1.0 - a.cos())) });
        }
    } else {
        rings.push((0.0, w0));
    }
    if top {
        for i in 0..=k {
            let a = q * i as f64 / k as f64;
            rings.push(if chamfer { (e * i as f64, w1 - e + e * i as f64) } else { (e * (1.0 - a.cos()), w1 - e + e * a.sin()) });
        }
    } else {
        rings.push((0.0, w1));
    }
    rings.dedup_by(|b, a| (a.1 - b.1).abs() < 1e-9 && (a.0 - b.0).abs() < 1e-9);
    // every inset ring must keep its shape: no edge may flip
    let mut ring_loops: Vec<Vec<Vec<V2>>> = vec![];
    for &(inset, _) in &rings {
        let rl: Vec<Vec<V2>> = loops.iter().map(|l| if inset > 0.0 { offset_left(l, inset) } else { l.clone() }).collect();
        for (o, l) in rl.iter().zip(&loops) {
            let m = l.len();
            for i in 0..m {
                let (d0, d1) = (sub(l[(i + 1) % m], l[i]), sub(o[(i + 1) % m], o[i]));
                if d0[0] * d1[0] + d0[1] * d1[1] <= 0.0 {
                    return Err(format!("the edge size {} is too big for this profile (a short edge or narrow gap)", expr_fmt(e)));
                }
            }
        }
        ring_loops.push(rl);
    }
    let total: usize = loops.iter().map(|l| l.len()).sum();
    let mut g = Geo::default();
    for (rl, &(_, w)) in ring_loops.iter().zip(&rings) {
        for l in rl {
            for q in l {
                g.add_point(at.world(*q, w));
            }
        }
    }
    let idx = |ring: usize, i: usize| (ring * total + i) as u32;
    for r in 0..rings.len() - 1 {
        let mut base = 0;
        for l in &loops {
            let n = l.len();
            for i in 0..n {
                let (a, b) = (base + i, base + (i + 1) % n);
                g.add_poly(vec![idx(r, a), idx(r, b), idx(r + 1, b), idx(r + 1, a)]);
            }
            base += n;
        }
    }
    let cap = |ring: usize, g: &mut Geo, up: bool| {
        let rl = &ring_loops[ring];
        let mut all = rl[0].clone();
        for h in &rl[1..] {
            all.extend_from_slice(h);
        }
        for part in convex_parts(&all, &triangulate(&rl[0], &rl[1..].to_vec())) {
            if up {
                g.add_poly(part.iter().map(|&i| idx(ring, i)).collect());
            } else {
                g.add_poly(part.iter().rev().map(|&i| idx(ring, i)).collect());
            }
        }
    };
    cap(rings.len() - 1, &mut g, true);
    cap(0, &mut g, false);
    Ok(outward(g))
}

fn expr_fmt(v: f64) -> String {
    crate::expr::fmt(v)
}

/// Revolves a profile around an axis in the sketch plane (`axis_p` + t * `axis_d`)
/// by `angle` degrees. The profile must stay on one side of the axis.
pub fn revolve(p: &Profile, at: &Placement, axis_p: V2, axis_d: V2, angle: f64) -> Result<Geo, String> {
    let l = (axis_d[0].powi(2) + axis_d[1].powi(2)).sqrt();
    if l < 1e-12 {
        return Err("the revolve axis has no direction".into());
    }
    let d = [axis_d[0] / l, axis_d[1] / l];
    let perp = [-d[1], d[0]];
    let full = angle.abs() >= 359.999;
    let ang = angle.clamp(-360.0, 360.0).to_radians();
    if ang.abs() < 1e-6 {
        return Err("the revolve angle is zero".into());
    }
    let mut loops = vec![p.outer.clone()];
    loops.extend(p.holes.iter().cloned());
    // which side of the axis
    let radial = |q: V2| (q[0] - axis_p[0]) * perp[0] + (q[1] - axis_p[1]) * perp[1];
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for q in loops.iter().flatten() {
        lo = lo.min(radial(*q));
        hi = hi.max(radial(*q));
    }
    let span = (hi - lo).max(1e-9);
    if lo < -1e-6 * span && hi > 1e-6 * span {
        return Err("the profile crosses the revolve axis".into());
    }
    let steps = ((ang.abs() / (TAU / 72.0)).ceil() as usize).max(4);
    let ring = if full { steps } else { steps + 1 };
    let n3 = at.normal();
    let (u3, v3, _) = at.plane.frame();
    let d3 = DVec3::from(u3) * d[0] + DVec3::from(v3) * d[1];
    let p3 = DVec3::from(u3) * perp[0] + DVec3::from(v3) * perp[1];
    let ap3 = at.origin + DVec3::from(at.plane.to_world(axis_p[0], axis_p[1], 0.0));
    let mut g = Geo::default();
    let eps = 1e-7 * span.max(1.0);
    // point index for (loop vertex, step); points on the axis are shared by all steps
    let mut ids: Vec<Vec<Vec<u32>>> = vec![];
    for l in &loops {
        let mut per = vec![];
        for q in l {
            let along = (q[0] - axis_p[0]) * d[0] + (q[1] - axis_p[1]) * d[1];
            let r = radial(*q);
            let mut col = vec![];
            if r.abs() < eps {
                let id = g.add_point((ap3 + d3 * along).as_vec3());
                col = vec![id; ring];
            } else {
                for k in 0..ring {
                    let t = ang * k as f64 / steps as f64;
                    let pos = ap3 + d3 * along + (p3 * t.cos() + n3 * t.sin()) * r;
                    col.push(g.add_point(pos.as_vec3()));
                }
            }
            per.push(col);
        }
        ids.push(per);
    }
    for per in &ids {
        let n = per.len();
        for i in 0..n {
            for k in 0..steps {
                let k1 = if full { (k + 1) % steps } else { k + 1 };
                let mut q = vec![per[i][k], per[(i + 1) % n][k], per[(i + 1) % n][k1], per[i][k1]];
                q.dedup();
                if q.len() > 1 && q[0] == *q.last().unwrap() {
                    q.pop();
                }
                if q.len() >= 3 {
                    g.add_poly(q);
                }
            }
        }
    }
    if !full {
        let mut outer = p.outer.clone();
        let mut holes = p.holes.clone();
        let flip = area(&outer) < 0.0;
        if flip {
            outer.reverse();
            for h in &mut holes {
                h.reverse();
            }
        }
        let flat: Vec<(usize, usize)> = ids.iter().enumerate().flat_map(|(li, per)| (0..per.len()).map(move |i| (li, i))).collect();
        let id_of = |k: usize, step: usize| {
            let (li, i) = flat[k];
            let i = if flip { ids[li].len() - 1 - i } else { i };
            ids[li][i][step]
        };
        let mut all = outer.clone();
        for h in &holes {
            all.extend_from_slice(h);
        }
        for part in convex_parts(&all, &triangulate(&outer, &holes)) {
            let mut start: Vec<u32> = part.iter().rev().map(|&i| id_of(i, 0)).collect();
            let mut end: Vec<u32> = part.iter().map(|&i| id_of(i, steps)).collect();
            // corners on the axis are shared by both caps' neighbours: drop repeats
            start.dedup();
            end.dedup();
            if start.len() >= 3 {
                g.add_poly(start);
            }
            if end.len() >= 3 {
                g.add_poly(end);
            }
        }
    }
    Ok(outward(g))
}

// ---------------------------------------------------------------- robotics outlines

fn involute_angle(rb: f64, r: f64) -> f64 {
    if r <= rb {
        return 0.0;
    }
    let t = ((r / rb).powi(2) - 1.0).sqrt();
    t - t.atan()
}

/// The outline of an involute spur gear (counter-clockwise), centred on the origin.
pub fn gear_outline(module: f64, teeth: usize, pressure_deg: f64) -> Result<Vec<V2>, String> {
    if teeth < 6 {
        return Err("a gear needs at least 6 teeth".into());
    }
    if module <= 0.0 {
        return Err("the gear module must be positive".into());
    }
    let z = teeth as f64;
    let alpha = pressure_deg.clamp(10.0, 35.0).to_radians();
    let r = module * z / 2.0;
    let rb = r * alpha.cos();
    let ra = r + module;
    let rf = (r - 1.25 * module).max(module * 0.2);
    let inv_alpha = alpha.tan() - alpha;
    let half = PI / (2.0 * z) + inv_alpha;
    // half-angle of the tooth at radius rr (measured from the tooth centre line)
    let theta = |rr: f64| (half - involute_angle(rb, rr.max(rb))).max(0.0);
    let pt = |rr: f64, a: f64| [rr * a.cos(), rr * a.sin()];
    let flank = 10;
    let mut out = vec![];
    let r0 = rf.max(rb.min(ra));
    for k in 0..teeth {
        let c = TAU * k as f64 / z;
        // root to the start of the flank
        out.push(pt(rf, c - theta(r0)));
        for i in 0..=flank {
            let rr = r0 + (ra - r0) * i as f64 / flank as f64;
            out.push(pt(rr, c - theta(rr)));
        }
        let tip = theta(ra);
        for i in 1..4 {
            out.push(pt(ra, c - tip + 2.0 * tip * i as f64 / 4.0));
        }
        for i in (0..=flank).rev() {
            let rr = r0 + (ra - r0) * i as f64 / flank as f64;
            out.push(pt(rr, c + theta(rr)));
        }
        out.push(pt(rf, c + theta(r0)));
        // along the root circle to the next tooth
        let next = TAU * (k + 1) as f64 / z - theta(r0);
        let from = c + theta(r0);
        for i in 1..4 {
            out.push(pt(rf, from + (next - from) * i as f64 / 4.0));
        }
    }
    // drop near-duplicates (e.g. when the root circle is above the base circle)
    let mut clean: Vec<V2> = vec![];
    for p in out {
        if clean.last().is_none_or(|q| dist(*q, p) > 1e-7) {
            clean.push(p);
        }
    }
    if clean.len() > 2 && dist(clean[0], *clean.last().unwrap()) < 1e-7 {
        clean.pop();
    }
    Ok(clean)
}

/// A spur gear profile with an optional bore.
pub fn gear_profile(module: f64, teeth: usize, pressure_deg: f64, bore: f64) -> Result<Profile, String> {
    let outer = gear_outline(module, teeth, pressure_deg)?;
    let rf = module * teeth as f64 / 2.0 - 1.25 * module;
    let mut holes = vec![];
    if bore > 0.0 {
        if bore / 2.0 >= rf * 0.95 {
            return Err(format!("the bore ({bore:.2} mm) is too big for this gear"));
        }
        holes.push(ccw_circle([0.0, 0.0], bore / 2.0, true));
    }
    Ok(Profile { outer, holes, depth: 0 })
}

fn ccw_circle(c: V2, r: f64, as_hole: bool) -> Vec<V2> {
    let mut v = circle_points(c, r);
    if as_hole {
        v.reverse();
    }
    v
}

fn rect(c: V2, w: f64, h: f64, as_hole: bool) -> Vec<V2> {
    let (x0, x1, y0, y1) = (c[0] - w / 2.0, c[0] + w / 2.0, c[1] - h / 2.0, c[1] + h / 2.0);
    let mut v = vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    if as_hole {
        v.reverse();
    }
    v
}

/// Hobby servo sizes (mm): body length, body width, tab-to-tab length, hole pitch
/// along the length, hole pitch across, hole diameter.
#[derive(Clone, Copy, Debug)]
pub struct ServoSpec {
    pub body_l: f64,
    pub body_w: f64,
    pub tab_l: f64,
    pub hole_l: f64,
    pub hole_w: f64,
    pub hole_d: f64,
}

pub fn servo_spec(name: &str) -> Option<ServoSpec> {
    Some(match name {
        "SG90" => ServoSpec { body_l: 22.8, body_w: 12.6, tab_l: 32.5, hole_l: 27.8, hole_w: 0.0, hole_d: 2.2 },
        "MG996R" => ServoSpec { body_l: 40.8, body_w: 20.1, tab_l: 54.5, hole_l: 49.5, hole_w: 10.0, hole_d: 4.5 },
        "DS3218" => ServoSpec { body_l: 40.5, body_w: 20.2, tab_l: 54.0, hole_l: 49.5, hole_w: 10.0, hole_d: 4.5 },
        _ => return None,
    })
}

pub const SERVOS: [&str; 3] = ["SG90", "MG996R", "DS3218"];

/// A mounting plate for a servo: a pocket for the body and screw holes for the tabs.
/// Centred on the origin, the servo's length along u.
pub fn servo_mount_profile(spec: &ServoSpec, margin: f64, clearance: f64) -> Profile {
    let w = spec.tab_l + 2.0 * margin;
    let h = spec.body_w.max(spec.hole_w + spec.hole_d) + 2.0 * margin;
    let mut holes = vec![rect([0.0, 0.0], spec.body_l + clearance, spec.body_w + clearance, true)];
    for sx in [-1.0, 1.0] {
        let ys: Vec<f64> = if spec.hole_w > 0.0 { vec![-spec.hole_w / 2.0, spec.hole_w / 2.0] } else { vec![0.0] };
        for y in ys {
            holes.push(ccw_circle([sx * spec.hole_l / 2.0, y], spec.hole_d / 2.0, true));
        }
    }
    Profile { outer: rect([0.0, 0.0], w, h, false), holes, depth: 0 }
}

/// A flat robot arm link: a slot shape with a pivot hole at each end, the first
/// end at the origin and the second at (length, 0). `lightening` adds holes along the middle.
pub fn robot_link_profile(length: f64, width: f64, hole_d: f64, lightening: usize) -> Result<Profile, String> {
    if length <= 0.0 || width <= 0.0 {
        return Err("the link length and width must be positive".into());
    }
    if hole_d >= width * 0.9 {
        return Err("the pivot holes are wider than the link".into());
    }
    let r = width / 2.0;
    let mut outer = vec![];
    let n = 36;
    for i in 0..=n {
        let t = -PI / 2.0 + PI * i as f64 / n as f64;
        outer.push([length + r * t.cos(), r * t.sin()]);
    }
    for i in 0..=n {
        let t = PI / 2.0 + PI * i as f64 / n as f64;
        outer.push([r * t.cos(), r * t.sin()]);
    }
    let mut holes = vec![];
    if hole_d > 0.0 {
        holes.push(ccw_circle([0.0, 0.0], hole_d / 2.0, true));
        holes.push(ccw_circle([length, 0.0], hole_d / 2.0, true));
    }
    if lightening > 0 {
        let free = length - hole_d.max(width * 0.5) - width * 0.5;
        let d = (width * 0.5).min(free / lightening as f64 * 0.7);
        if d > 0.5 {
            for i in 0..lightening {
                let x = length * (i as f64 + 1.0) / (lightening as f64 + 1.0);
                holes.push(ccw_circle([x, 0.0], d / 2.0, true));
            }
        }
    }
    Ok(Profile { outer, holes, depth: 0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sketch::{profiles, Sketch};

    fn square(c: V2, s: f64) -> Vec<V2> {
        rect(c, s, s, false)
    }

    fn sq_profile(s: f64) -> Profile {
        Profile { outer: square([0.0, 0.0], s), holes: vec![], depth: 0 }
    }

    #[test]
    fn rounded_and_bevelled_corners_have_the_right_area() {
        let r = round_profile(&sq_profile(20.0), 5.0, false);
        let want = 400.0 - (4.0 - std::f64::consts::PI) * 25.0;
        assert!((area(&r.outer) - want).abs() < 0.5, "fillet area {} vs {want}", area(&r.outer));
        let c = round_profile(&sq_profile(20.0), 5.0, true);
        assert!((area(&c.outer) - 350.0).abs() < 1e-9, "chamfer area {}", area(&c.outer));
        // too big a radius is reduced to fit the edges (half of each edge)
        let big = round_profile(&sq_profile(20.0), 50.0, false);
        assert!((area(&big.outer) - std::f64::consts::PI * 100.0).abs() < 2.0, "{}", area(&big.outer));
        // a circle's segments are not touched
        let circle = ccw_circle([0.0, 0.0], 10.0, false);
        assert_eq!(round_loop(&circle, 2.0, false).len(), circle.len());
    }

    #[test]
    fn edged_prisms_are_closed_with_the_right_volume() {
        let at = Placement::new(PlaneKind::XZ, 0.0);
        let p = sq_profile(20.0);
        // chamfer the top edges by 2: a 2 mm frustum from 20x20 to 16x16 on an 8 mm block
        let g = prism_edged(&p, &at, 0.0, 10.0, 2.0, true, true, false).unwrap();
        assert!(g.is_closed_manifold());
        let want = 3200.0 + 2.0 / 3.0 * (400.0 + 256.0 + 320.0);
        assert!((g.volume() as f64 - want).abs() < 0.5, "chamfer volume {} vs {want}", g.volume());
        // round both faces: less than the block, more than the chamfered one
        let r = prism_edged(&p, &at, 0.0, 10.0, 2.0, false, true, true).unwrap();
        assert!(r.is_closed_manifold());
        let v = r.volume() as f64;
        let cham_both = 2400.0 + 2.0 * (2.0 / 3.0 * (400.0 + 256.0 + 320.0));
        assert!(v < 4000.0 && v > cham_both, "round volume {v}");
        // a profile with a hole
        let mut h = sq_profile(20.0);
        h.holes.push(ccw_circle([0.0, 0.0], 4.0, true));
        assert!(prism_edged(&h, &at, 0.0, 10.0, 1.0, false, true, true).unwrap().is_closed_manifold());
        // sizes that can't fit are refused
        assert!(prism_edged(&p, &at, 0.0, 3.0, 2.0, true, true, true).is_err());
        assert!(prism_edged(&p, &at, 0.0, 30.0, 12.0, true, true, false).is_err());
    }

    #[test]
    fn triangulates_a_square_with_two_holes() {
        let outer = square([0.0, 0.0], 10.0);
        let holes = vec![rect([-2.5, 0.0], 2.0, 2.0, true), rect([2.5, 0.0], 2.0, 2.0, true)];
        let tris = triangulate(&outer, &holes);
        let mut all = outer.clone();
        for h in &holes {
            all.extend_from_slice(h);
        }
        let a: f64 = tris.iter().map(|t| area(&[all[t[0]], all[t[1]], all[t[2]]])).sum();
        assert!((a - 92.0).abs() < 1e-9, "area {a}");
        assert!(tris.iter().all(|t| area(&[all[t[0]], all[t[1]], all[t[2]]]) > 0.0));
    }

    #[test]
    fn triangulates_a_concave_l_shape() {
        let l = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 2.0], [2.0, 2.0], [2.0, 10.0], [0.0, 10.0]];
        let tris = triangulate(&l, &[]);
        assert_eq!(tris.len(), 4);
        let a: f64 = tris.iter().map(|t| area(&[l[t[0]], l[t[1]], l[t[2]]])).sum();
        assert!((a - 36.0).abs() < 1e-9);
    }

    #[test]
    fn convex_parts_cover_the_shape_with_few_pieces() {
        let l = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 2.0], [2.0, 2.0], [2.0, 10.0], [0.0, 10.0]];
        let parts = convex_parts(&l, &triangulate(&l, &[]));
        assert_eq!(parts.len(), 2, "an L is two convex pieces: {parts:?}");
        let a: f64 = parts.iter().map(|p| area(&p.iter().map(|&i| l[i]).collect::<Vec<_>>())).sum();
        assert!((a - 36.0).abs() < 1e-9);
        // a disc with a hole: far fewer pieces than triangles
        let outer = circle_points([0.0, 0.0], 10.0);
        let hole = ccw_circle([0.0, 0.0], 3.0, true);
        let tris = triangulate(&outer, &[hole.clone()]);
        let mut all = outer.clone();
        all.extend_from_slice(&hole);
        let parts = convex_parts(&all, &tris);
        // an annulus can only become quads: half as many pieces as triangles
        assert!(parts.len() * 2 <= tris.len(), "{} pieces from {} triangles", parts.len(), tris.len());
    }

    #[test]
    fn servo_mount_caps_triangulate_with_any_margin() {
        // holes in a row bridge to the same vertex: the bridge must use the right copy
        for margin in [3.0, 4.0, 5.0, 6.5] {
            let p = servo_mount_profile(&servo_spec("MG996R").unwrap(), margin, 0.4);
            let g = prism(&p, &Placement::new(PlaneKind::XZ, 0.0), 0.0, 3.0);
            assert!(g.is_closed_manifold(), "margin {margin}");
            assert!((g.volume() as f64 - p.area() * 3.0).abs() < 1e-2 * p.area(), "margin {margin}");
        }
    }

    #[test]
    fn extruded_plate_with_hole_is_watertight() {
        let mut s = Sketch::new(PlaneKind::XZ);
        s.add_rect([0.0, 0.0], [40.0, 20.0]);
        let c = s.add_point([20.0, 10.0]);
        s.add_circle(c, 5.0);
        let p = &profiles(&s)[0];
        let g = prism(p, &Placement::new(PlaneKind::XZ, 0.0), 0.0, 3.0);
        assert!(g.is_closed_manifold());
        let expect = (800.0 - PI * 25.0) * 3.0;
        assert!((g.volume() as f64 - expect).abs() < 1.0, "{}", g.volume());
        // the top plane sketch grows up (+Y)
        let (mn, mx) = g.bounds().unwrap();
        assert!(mn.y.abs() < 1e-5 && (mx.y - 3.0).abs() < 1e-5);
        assert!(mn.z < -19.9 && mx.z.abs() < 1e-5, "sketch v runs along -Z: {mn} {mx}");
    }

    #[test]
    fn negative_extrude_goes_the_other_way() {
        let p = Profile { outer: square([0.0, 0.0], 2.0), holes: vec![], depth: 0 };
        let g = prism(&p, &Placement::new(PlaneKind::XY, 5.0), -3.0, 0.0);
        let (mn, mx) = g.bounds().unwrap();
        assert!((mn.z - 2.0).abs() < 1e-5 && (mx.z - 5.0).abs() < 1e-5);
        assert!((g.volume() - 12.0).abs() < 1e-4);
    }

    #[test]
    fn revolve_full_and_partial() {
        // a 2 x 4 rectangle 3 mm from the axis -> a tube
        let p = Profile { outer: vec![[0.0, 3.0], [4.0, 3.0], [4.0, 5.0], [0.0, 5.0]], holes: vec![], depth: 0 };
        let at = Placement::new(PlaneKind::XY, 0.0);
        let g = revolve(&p, &at, [0.0, 0.0], [1.0, 0.0], 360.0).unwrap();
        assert!(g.is_closed_manifold());
        let expect = PI * (25.0 - 9.0) * 4.0;
        assert!((g.volume() as f64 - expect).abs() / expect < 0.01, "{} vs {expect}", g.volume());
        let half = revolve(&p, &at, [0.0, 0.0], [1.0, 0.0], 180.0).unwrap();
        assert!(half.is_closed_manifold());
        assert!((half.volume() as f64 - expect / 2.0).abs() / expect < 0.01);
        // touching the axis: a solid cylinder
        let q = Profile { outer: vec![[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [0.0, 2.0]], holes: vec![], depth: 0 };
        let cyl = revolve(&q, &at, [0.0, 0.0], [1.0, 0.0], 360.0).unwrap();
        assert!(cyl.is_closed_manifold());
        assert!((cyl.volume() as f64 - PI * 4.0 * 4.0).abs() < 0.3);
        // on the other side of the axis it still faces outwards
        let mirrored = Profile { outer: vec![[0.0, -5.0], [4.0, -5.0], [4.0, -3.0], [0.0, -3.0]], holes: vec![], depth: 0 };
        assert!(revolve(&mirrored, &at, [0.0, 0.0], [1.0, 0.0], 90.0).unwrap().volume() > 0.0);
        let crossing = Profile { outer: vec![[0.0, -1.0], [4.0, -1.0], [4.0, 1.0], [0.0, 1.0]], holes: vec![], depth: 0 };
        assert!(revolve(&crossing, &at, [0.0, 0.0], [1.0, 0.0], 360.0).is_err());
    }

    #[test]
    fn gear_has_the_right_size_and_is_solid() {
        let p = gear_profile(1.0, 20, 20.0, 5.0).unwrap();
        let rmax = p.outer.iter().map(|q| (q[0] * q[0] + q[1] * q[1]).sqrt()).fold(0.0, f64::max);
        let rmin = p.outer.iter().map(|q| (q[0] * q[0] + q[1] * q[1]).sqrt()).fold(1e9, f64::min);
        assert!((rmax - 11.0).abs() < 1e-6, "tip radius {rmax}");
        assert!((rmin - 8.75).abs() < 1e-6, "root radius {rmin}");
        assert!(area(&p.outer) > 0.0);
        let g = prism(&p, &Placement::new(PlaneKind::XZ, 0.0), 0.0, 5.0);
        assert!(g.is_closed_manifold());
        // roughly the pitch circle area minus the bore
        let v = g.volume() as f64 / 5.0;
        assert!(v > PI * 9.0 * 9.0 && v < PI * 10.5 * 10.5, "{v}");
        assert!(gear_profile(1.0, 4, 20.0, 0.0).is_err());
        assert!(gear_profile(1.0, 12, 20.0, 12.0).is_err());
    }

    #[test]
    fn servo_mount_and_link_are_solid() {
        let spec = servo_spec("MG996R").unwrap();
        let p = servo_mount_profile(&spec, 4.0, 0.4);
        assert_eq!(p.holes.len(), 5);
        let g = prism(&p, &Placement::new(PlaneKind::XZ, 0.0), 0.0, 3.0);
        assert!(g.is_closed_manifold());
        let link = robot_link_profile(80.0, 20.0, 6.0, 3).unwrap();
        assert_eq!(link.holes.len(), 5);
        let g = prism(&link, &Placement::new(PlaneKind::XY, 0.0), 0.0, 4.0);
        assert!(g.is_closed_manifold());
        let (mn, mx) = g.bounds().unwrap();
        assert!((mn.x + 10.0).abs() < 1e-4 && (mx.x - 90.0).abs() < 1e-4);
        assert!(robot_link_profile(50.0, 10.0, 10.0, 0).is_err());
    }
}

