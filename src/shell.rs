//! Shell (hollow a body to a wall thickness, optionally open at the top or bottom) and
//! rib (a thin wall from a line, filled in up to the body) tool solids.

use crate::geo::Geo;
use crate::sketch::PlaneKind;
use glam::{DMat3, DVec3, Vec3};

/// The solid to subtract from `body` to hollow it: the body moved in by `t` on every face.
/// Open faces (flat top / bottom at the body's extremes) are pushed out instead, so the cut
/// goes through them.
pub fn shell_tool(body: &Geo, t: f64, open_top: bool, open_bottom: bool) -> Result<Geo, String> {
    if t <= 0.0 {
        return Err("the wall thickness must be more than 0".into());
    }
    let mut g = body.clone();
    g.attrs.clear();
    g.fuse(1e-4);
    if !g.is_closed_manifold() {
        return Err("only a closed (watertight) body can be shelled".into());
    }
    let (lo, hi) = g.bounds().ok_or("the body is empty")?;
    let normals: Vec<Vec3> = g.prims.iter().map(|p| if p.closed && p.verts.len() >= 3 { g.poly_normal(p).normalize_or_zero() } else { Vec3::ZERO }).collect();
    let flat_at = |i: usize, y: f32| g.prims[i].verts.iter().all(|&v| (g.points[v as usize].y - y).abs() < 1e-3);
    let open: Vec<bool> = (0..g.prims.len()).map(|i| (open_top && normals[i].y > 0.999 && flat_at(i, hi.y)) || (open_bottom && normals[i].y < -0.999 && flat_at(i, lo.y))).collect();
    if (open_top || open_bottom) && !open.iter().any(|o| *o) {
        return Err("the body has no flat top or bottom face to leave open".into());
    }
    // the faces around each point, as distinct planes
    let mut around: Vec<Vec<(DVec3, f64)>> = vec![vec![]; g.points.len()];
    for (i, p) in g.prims.iter().enumerate() {
        if normals[i] == Vec3::ZERO {
            continue;
        }
        let n = normals[i].as_dvec3();
        let s = if open[i] { 1.0 } else { -t };
        for &v in &p.verts {
            let list = &mut around[v as usize];
            match list.iter_mut().find(|(m, _)| m.dot(n) > 0.9999) {
                Some(e) => e.1 = e.1.max(s), // an open face wins
                None => list.push((n, s)),
            }
        }
    }
    // move each point so every face around it moves by its offset (least squares)
    let mut inner = g.clone();
    for (k, list) in around.iter().enumerate() {
        if list.is_empty() {
            continue;
        }
        let mut a = DMat3::from_diagonal(DVec3::splat(1e-6));
        let mut b = DVec3::ZERO;
        for (n, s) in list {
            a += DMat3::from_cols(*n * n.x, *n * n.y, *n * n.z);
            b += *n * *s;
        }
        let d = a.inverse() * b;
        inner.points[k] += d.as_vec3();
    }
    // a wall too thick for the body's details turns faces inside out
    for (i, p) in inner.prims.iter().enumerate() {
        if normals[i] == Vec3::ZERO || open[i] {
            continue;
        }
        let n = inner.newell(p);
        if n.length() > 1e-9 && n.normalize().dot(normals[i]) < 0.0 {
            return Err(format!("a {t} mm wall is too thick for this body: some parts are thinner than {} mm", 2.0 * t));
        }
    }
    let (vo, vi) = (g.volume(), inner.volume());
    if !(vi > 0.0 && (vi < vo || open.iter().any(|o| *o))) {
        return Err(format!("a {t} mm wall is too thick for this body"));
    }
    Ok(inner)
}

/// A rib: a wall `thickness` thick centred on the plane (through the line, parallel to
/// `plane`), filled from the line `a`-`b` across the plane until it meets `body`, plus a
/// little overlap so it joins. `flip` fills to the other side of the line.
pub fn rib_tool(body: &Geo, a: DVec3, b: DVec3, plane: PlaneKind, thickness: f64, flip: bool) -> Result<Geo, String> {
    let (_, _, n) = plane.frame();
    let n = DVec3::from(n);
    let along = b - a;
    if along.length() < 1e-6 {
        return Err("the rib's two ends are the same point".into());
    }
    if along.normalize().dot(n).abs() > 1e-6 {
        return Err("the rib's line must lie in the plane (both ends at the same height across it)".into());
    }
    if thickness <= 0.0 {
        return Err("the rib thickness must be more than 0".into());
    }
    let u = along.normalize();
    let mut dir = n.cross(u);
    if flip {
        dir = -dir;
    }
    let tris: Vec<[DVec3; 3]> = body.triangles().iter().map(|(_, t)| t.map(|i| body.points[i as usize].as_dvec3())).collect();
    const EDGE: f64 = 1e-5;
    let hit = |o: DVec3| -> Option<f64> {
        let mut best: Option<f64> = None;
        for t in &tris {
            let e1 = t[1] - t[0];
            let e2 = t[2] - t[0];
            let p = dir.cross(e2);
            let det = e1.dot(p);
            if det.abs() < 1e-12 {
                continue;
            }
            let s = o - t[0];
            let uu = s.dot(p) / det;
            // loose edge tolerance: the points are f32, and a ray that starts on the body
            // between two triangles must not slip through to the far side
            if !(-EDGE..=1.0 + EDGE).contains(&uu) {
                continue;
            }
            let q = s.cross(e1);
            let vv = dir.dot(q) / det;
            if vv < -EDGE || uu + vv > 1.0 + EDGE {
                continue;
            }
            let d = e2.dot(q) / det;
            if d > -1e-4 && best.is_none_or(|x| d < x) {
                best = Some(d.max(0.0));
            }
        }
        best
    };
    let steps = 32;
    let overlap = 0.3_f64.min(thickness / 2.0);
    let mut far = vec![];
    for i in 0..=steps {
        let p = a + along * (i as f64 / steps as f64);
        let d = hit(p).ok_or_else(|| format!("the rib does not reach the body from ({:.1}, {:.1}, {:.1}); try the other side (flip)", p.x, p.y, p.z))?;
        far.push(p + dir * (d + overlap));
    }
    // outline in (u, dir) coordinates: along the line, then back along the far edge
    let mut ring: Vec<DVec3> = (0..=steps).map(|i| a + along * (i as f64 / steps as f64)).collect();
    ring.extend(far.into_iter().rev());
    let flat: Vec<[f64; 2]> = ring.iter().map(|p| [(*p - a).dot(u), (*p - a).dot(dir)]).collect();
    // the outline runs u then +dir: counter-clockwise in (u, dir) when the far edge is on +dir
    let tris2 = crate::solid::triangulate(&flat, &[]);
    if tris2.is_empty() {
        return Err("the rib outline is degenerate".into());
    }
    // (u, dir, n) is right-handed (dir = n x u), so +n is the outline's "up"
    let mut g = Geo::default();
    let m = ring.len() as u32;
    for p in &ring {
        g.add_point((*p - n * (thickness / 2.0)).as_vec3());
    }
    for p in &ring {
        g.add_point((*p + n * (thickness / 2.0)).as_vec3());
    }
    let ccw_up = u.cross(dir).dot(n) > 0.0;
    for t in &tris2 {
        let [i, j, k] = t.map(|x| x as u32);
        if ccw_up {
            g.add_poly(vec![m + i, m + j, m + k]);
            g.add_poly(vec![k, j, i]);
        } else {
            g.add_poly(vec![m + k, m + j, m + i]);
            g.add_poly(vec![i, j, k]);
        }
    }
    for i in 0..m {
        let j = (i + 1) % m;
        if ccw_up {
            g.add_poly(vec![i, j, m + j, m + i]);
        } else {
            g.add_poly(vec![j, i, m + i, m + j]);
        }
    }
    g.fuse(1e-5);
    if g.volume() < 0.0 {
        g.reverse();
    }
    Ok(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(x: f32, y: f32, z: f32) -> Geo {
        crate::prims::make_box(Vec3::new(x, y, z), Vec3::new(0.0, y / 2.0, 0.0), 1)
    }

    #[test]
    fn closed_and_open_shells() {
        let b = cube(40.0, 20.0, 30.0);
        let inner = shell_tool(&b, 2.0, false, false).unwrap();
        assert!((inner.volume() - 36.0 * 16.0 * 26.0).abs() < 1e-2, "{}", inner.volume());
        let (lo, hi) = inner.bounds().unwrap();
        assert!((lo.y - 2.0).abs() < 1e-4 && (hi.y - 18.0).abs() < 1e-4);
        // open top: the tool pokes 1 mm out through the top
        let open = shell_tool(&b, 2.0, true, false).unwrap();
        let (lo, hi) = open.bounds().unwrap();
        assert!((lo.y - 2.0).abs() < 1e-4 && (hi.y - 21.0).abs() < 1e-4, "{lo} {hi}");
        assert!((hi.x - 18.0).abs() < 1e-4);
        let cut = crate::csg::boolean(&b, &open, crate::csg::BoolOp::Subtract).unwrap();
        let walls = 40.0 * 20.0 * 30.0 - 36.0 * 18.0 * 26.0;
        assert!((cut.volume() - walls).abs() < 1.0, "{} vs {walls}", cut.volume());
        assert!(cut.is_closed_manifold());
        // a tube: open both ends
        let tube = shell_tool(&b, 1.0, true, true).unwrap();
        let (lo, hi) = tube.bounds().unwrap();
        assert!((lo.y + 1.0).abs() < 1e-4 && (hi.y - 21.0).abs() < 1e-4);
        assert!(shell_tool(&b, 11.0, false, false).is_err(), "a 20 mm high box can't have 11 mm walls");
        assert!(shell_tool(&b, 0.0, false, false).is_err());
    }

    #[test]
    fn shells_a_cylinder() {
        let c = crate::prims::make_tube(20.0, 20.0, 30.0, Vec3::ZERO, 48, 1, true);
        let (clo, chi) = c.bounds().unwrap();
        let inner = shell_tool(&c, 2.0, true, false).unwrap();
        let (lo, hi) = inner.bounds().unwrap();
        assert!((hi.x - (chi.x - 2.0)).abs() < 0.1, "radius about 18: {} vs {}", hi.x, chi.x);
        assert!((lo.y - (clo.y + 2.0)).abs() < 0.05);
        assert!((hi.y - (chi.y + 1.0)).abs() < 0.05, "open top");
        assert!(inner.volume() > 0.0);
    }

    /// The same gusset built as timeline features: the joined bracket stays watertight and
    /// doesn't grow (the rib's end sits exactly on the base's top face).
    #[test]
    fn rib_feature_joins_watertight() {
        use crate::model::{self, BodyOp, Document, FeatureKind};
        let t = |a: &str, b: &str, c: &str| [a.to_string(), b.to_string(), c.to_string()];
        let mut doc = Document::default();
        let base = doc.add(FeatureKind::Box { size: t("80", "6", "40"), position: t("90", "0", "0"), op: BodyOp::NewBody, target: None, edges: Default::default() });
        let id = model::body_id(base, 0);
        doc.add(FeatureKind::Box { size: t("6", "50", "40"), position: t("53", "6", "0"), op: BodyOp::Join, target: Some(id), edges: Default::default() });
        doc.add(FeatureKind::Rib { start: t("56", "50", "0"), end: t("120", "6", "0"), plane: PlaneKind::XY, thickness: "4".into(), flip: true, target: Some(id) });
        let m = model::replay(&doc);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(m.bodies.len(), 1);
        let g = &m.bodies[0].geo;
        assert!(g.is_closed_manifold());
        let (lo, hi) = g.bounds().unwrap();
        assert!(lo.y > -1e-3 && (hi.y - 56.0).abs() < 1e-3, "{lo} {hi}");
        // base + upright + a 4 mm rib of about 64 x 44 / 2
        let plain = 80.0 * 6.0 * 40.0 + 6.0 * 50.0 * 40.0;
        assert!(g.volume() > plain + 5000.0 && g.volume() < plain + 6200.0, "{}", g.volume());
    }

    /// An L bracket: a gusset line across the inside corner fills to both arms.
    #[test]
    fn rib_fills_an_inside_corner() {
        let mut l = cube(60.0, 5.0, 20.0);
        l.transform(glam::Mat4::from_translation(Vec3::new(30.0, 0.0, 0.0)));
        let mut up = cube(5.0, 60.0, 20.0);
        up.transform(glam::Mat4::from_translation(Vec3::new(2.5, 0.0, 0.0)));
        let l = crate::csg::boolean(&l, &up, crate::csg::BoolOp::Union).unwrap();
        // the corner is at (5, 5); the line goes from the upright to the base, in the z = 0 plane
        let a = DVec3::new(5.0, 45.0, 0.0);
        let b = DVec3::new(45.0, 5.0, 0.0);
        // which side faces the corner depends on the line's direction; one of the two works
        let rib = rib_tool(&l, a, b, PlaneKind::XY, 4.0, false).or_else(|_| rib_tool(&l, a, b, PlaneKind::XY, 4.0, true)).unwrap();
        assert!(rib.is_closed_manifold());
        let (lo, hi) = rib.bounds().unwrap();
        assert!((lo.z + 2.0).abs() < 1e-4 && (hi.z - 2.0).abs() < 1e-4);
        assert!(lo.x > 4.0 && lo.y > 4.0 && hi.x < 46.0 && hi.y < 46.0, "{lo} {hi}");
        // a triangle with 40 mm legs, 4 mm thick: about 3200 mm3 plus the overlap
        assert!(rib.volume() > 3100.0 && rib.volume() < 3400.0, "{}", rib.volume());
        let joined = crate::csg::boolean(&l, &rib, crate::csg::BoolOp::Union).unwrap();
        assert!(joined.is_closed_manifold());
        assert!(joined.volume() > l.volume() + 3000.0);
        // pointing away from the corner it never meets the body
        let away = rib_tool(&l, a, b, PlaneKind::XY, 4.0, false).and(rib_tool(&l, a, b, PlaneKind::XY, 4.0, true));
        assert!(away.is_err());
        assert!(rib_tool(&l, a, DVec3::new(45.0, 5.0, 3.0), PlaneKind::XY, 4.0, false).is_err(), "not in the plane");
        // ends on the base's top face, wherever its triangles' edges fall, never poke through
        // the base to its underside (y = 0)
        for x in [12.0, 20.0, 30.0, 37.5, 45.0, 52.0, 59.0] {
            for z in [-6.0, -2.5, 0.0, 3.0, 7.5] {
                let (a, b) = (DVec3::new(5.0, 45.0, z), DVec3::new(x, 5.0, z));
                let r = rib_tool(&l, a, b, PlaneKind::XY, 3.0, false).or_else(|_| rib_tool(&l, a, b, PlaneKind::XY, 3.0, true)).unwrap();
                let (lo, _) = r.bounds().unwrap();
                assert!(lo.y > 4.0 && lo.x > 4.0, "x {x} z {z}: {lo}");
            }
        }
    }
}
