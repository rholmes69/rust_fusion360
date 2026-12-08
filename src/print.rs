//! Printability checks for FDM printing: thin walls, overhangs, bridges, bed fit, and a
//! suggested print orientation. Works on posed body geometry (Y up, millimetres).

use crate::geo::Geo;
use glam::{Mat4, Quat, Vec3};
use std::collections::HashMap;

/// Printer and slicer limits the checks use.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PrintSettings {
    /// Nozzle diameter (mm).
    pub nozzle: f32,
    /// Thinnest wall that prints reliably (mm); usually two nozzle widths.
    pub min_wall: f32,
    /// Steepest overhang that prints without support, measured from vertical (degrees).
    pub overhang_deg: f32,
    /// Longest flat span that bridges without support (mm).
    pub bridge_max: f32,
    /// Bed width (X), depth and build height (mm).
    pub bed: [f32; 3],
    /// Printer preset id (see `printer::PRINTERS`), or "custom" for hand-entered limits.
    /// Settings saved before presets existed load as "custom" so their values are kept.
    #[serde(default = "custom_printer")]
    pub printer: String,
    /// Material preset id (see `printer::MATERIALS`).
    pub material: String,
}

fn custom_printer() -> String {
    crate::printer::CUSTOM.into()
}

impl Default for PrintSettings {
    fn default() -> Self {
        let mut s = Self {
            nozzle: 0.4,
            min_wall: 0.8,
            overhang_deg: 45.0,
            bridge_max: 10.0,
            bed: [220.0, 220.0, 250.0],
            printer: crate::printer::DEFAULT_PRINTER.into(),
            material: crate::printer::DEFAULT_MATERIAL.into(),
        };
        crate::printer::apply(&mut s);
        s
    }
}

/// One way to lay a body on the bed.
#[derive(Clone, Debug)]
pub struct Orientation {
    /// The body direction that ends up pointing down (onto the bed).
    pub down: Vec3,
    /// Rotation that turns `down` into -Y.
    pub rot: Quat,
    pub label: String,
    /// Area that needs support (mm2).
    pub support_area: f32,
    /// Flat area touching the bed (mm2).
    pub contact_area: f32,
    /// Size after the rotation (X, Y = height, Z).
    pub size: Vec3,
}

/// The result of checking one body.
#[derive(Clone, Debug, Default)]
pub struct BodyCheck {
    /// Primitive indices with walls thinner than `min_wall`.
    pub thin: Vec<usize>,
    /// Sloped faces past the overhang angle (need support).
    pub overhang: Vec<usize>,
    /// Flat ceilings short enough to bridge (fine).
    pub bridge: Vec<usize>,
    /// Flat ceilings too long to bridge (need support).
    pub unsupported: Vec<usize>,
    pub thin_area: f32,
    pub overhang_area: f32,
    pub unsupported_area: f32,
    /// Longest bridge span found (mm).
    pub longest_bridge: f32,
    /// Size as it stands (X, Y, Z).
    pub size: Vec3,
    pub fits_bed: bool,
    /// The orientation with the least support, if it beats the current one.
    pub better: Option<Orientation>,
    pub current: Option<Orientation>,
    pub closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    Error,
}

impl BodyCheck {
    /// Plain-language findings, worst first.
    pub fn messages(&self, s: &PrintSettings) -> Vec<(Level, String)> {
        let mut out = vec![];
        if !self.closed {
            out.push((Level::Error, "not watertight: the slicer may fill or drop parts of it".into()));
        }
        if !self.fits_bed {
            out.push((Level::Error, format!("does not fit the {:.0} x {:.0} x {:.0} mm bed whichever side is down ({:.1} x {:.1} x {:.1} mm)", s.bed[0], s.bed[1], s.bed[2], self.size.x, self.size.z, self.size.y)));
        }
        if !self.thin.is_empty() {
            out.push((Level::Error, format!("walls thinner than {:.2} mm on {} faces ({:.0} mm2)", s.min_wall, self.thin.len(), self.thin_area)));
        }
        if !self.unsupported.is_empty() {
            out.push((Level::Warn, format!("flat ceilings longer than a {:.0} mm bridge: {:.0} mm2 needs support", s.bridge_max, self.unsupported_area)));
        }
        if !self.overhang.is_empty() {
            out.push((Level::Warn, format!("overhangs past {:.0} deg: {:.0} mm2 needs support", s.overhang_deg, self.overhang_area)));
        }
        if !self.bridge.is_empty() {
            out.push((Level::Ok, format!("bridges up to {:.1} mm (fine)", self.longest_bridge)));
        }
        if let Some(b) = &self.better {
            out.push((Level::Warn, format!("print it {}: support {:.0} mm2 instead of {:.0}", b.label, b.support_area.max(0.0), self.current.as_ref().map_or(0.0, |c| c.support_area.max(0.0)))));
        }
        if out.iter().all(|(l, _)| *l == Level::Ok) {
            out.insert(0, (Level::Ok, "prints as it stands".into()));
        }
        out
    }

    pub fn worst(&self, s: &PrintSettings) -> Level {
        self.messages(s).iter().map(|(l, _)| *l).max_by_key(|l| *l as u8).unwrap_or(Level::Ok)
    }
}

/// Polygon normals and areas, with each polygon's lowest height.
struct Faces {
    n: Vec<Vec3>,
    area: Vec<f32>,
}

fn faces(g: &Geo) -> Faces {
    let mut n = Vec::with_capacity(g.prims.len());
    let mut area = Vec::with_capacity(g.prims.len());
    for p in &g.prims {
        if !p.closed || p.verts.len() < 3 {
            n.push(Vec3::ZERO);
            area.push(0.0);
            continue;
        }
        let nw = g.newell(p);
        area.push(nw.length() * 0.5);
        n.push(nw.normalize_or_zero());
    }
    Faces { n, area }
}

fn prim_bounds(g: &Geo, i: usize) -> (Vec3, Vec3) {
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for &v in &g.prims[i].verts {
        let p = g.points[v as usize];
        lo = lo.min(p);
        hi = hi.max(p);
    }
    (lo, hi)
}

/// Polygons at the very bottom that lie flat on the bed.
fn on_bed(g: &Geo, f: &Faces, i: usize, floor: f32) -> bool {
    f.n[i].y < -0.999 && prim_bounds(g, i).1.y < floor + 0.05
}

/// How far a face points down: 0 deg = straight down, 90 = a vertical wall.
fn down_angle(n: Vec3) -> f32 {
    (-n.y).clamp(-1.0, 1.0).acos().to_degrees()
}

/// Groups polygons that share a corner (by position) into connected regions.
fn regions(g: &Geo, items: &[usize]) -> Vec<Vec<usize>> {
    let key = |p: Vec3| ((p.x * 100.0).round() as i64, (p.y * 100.0).round() as i64, (p.z * 100.0).round() as i64);
    let mut parent: Vec<usize> = (0..items.len()).collect();
    fn find(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut first: HashMap<(i64, i64, i64), usize> = HashMap::new();
    for (k, &pi) in items.iter().enumerate() {
        for &v in &g.prims[pi].verts {
            let kk = key(g.points[v as usize]);
            match first.get(&kk) {
                Some(&o) => {
                    let (a, b) = (find(&mut parent, o), find(&mut parent, k));
                    parent[a] = b;
                }
                None => {
                    first.insert(kk, k);
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for k in 0..items.len() {
        let r = find(&mut parent, k);
        groups.entry(r).or_default().push(items[k]);
    }
    let mut out: Vec<Vec<usize>> = groups.into_values().collect();
    out.sort();
    out
}

/// Faces that point down past the overhang angle and are not on the bed.
fn downward(g: &Geo, f: &Faces, s: &PrintSettings, floor: f32) -> Vec<usize> {
    let limit = 90.0 - s.overhang_deg;
    (0..g.prims.len()).filter(|&i| f.area[i] > 1e-6 && down_angle(f.n[i]) < limit && !on_bed(g, f, i, floor)).collect()
}

/// Splits downward regions into fine bridges, unsupported ceilings and overhangs.
/// Regions smaller than about two nozzle widths across (tops of small holes) print fine and are skipped.
fn classify(g: &Geo, f: &Faces, s: &PrintSettings, floor: f32) -> (Vec<usize>, Vec<usize>, Vec<usize>, f32) {
    let (mut bridge, mut unsupported, mut overhang) = (vec![], vec![], vec![]);
    let mut longest = 0.0f32;
    for r in regions(g, &downward(g, f, s, floor)) {
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for &i in &r {
            let (a, b) = prim_bounds(g, i);
            lo = lo.min(a);
            hi = hi.max(b);
        }
        let span = (hi.x - lo.x).min(hi.z - lo.z);
        let flat = r.iter().all(|&i| down_angle(f.n[i]) < 2.0);
        if (hi.x - lo.x).max(hi.z - lo.z) <= 4.0 * s.nozzle.max(0.1) * 2.0 {
            continue;
        }
        if flat && span <= s.bridge_max {
            longest = longest.max(span);
            bridge.extend(r);
        } else if flat {
            unsupported.extend(r);
        } else if span <= 2.0 * s.min_wall.max(s.nozzle) {
            // a narrow sloped strip (a small hole's roof): bridges fine
            longest = longest.max(span);
            bridge.extend(r);
        } else {
            overhang.extend(r);
        }
    }
    (bridge, unsupported, overhang, longest)
}

/// Triangle acceleration grid for short ray queries.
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

fn ray_tri(o: Vec3, d: Vec3, t: &[Vec3; 3]) -> Option<f32> {
    let e1 = t[1] - t[0];
    let e2 = t[2] - t[0];
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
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

/// Polygons whose wall (measured straight in from the surface) is thinner than `min_wall`.
fn thin_walls(g: &Geo, min_wall: f32) -> Vec<usize> {
    let tri_ids = g.triangles();
    let tris: Vec<[Vec3; 3]> = tri_ids.iter().map(|(_, t)| t.map(|i| g.points[i as usize])).collect();
    // sliver triangles (CSG leaves some) have meaningless normals: skip them both ways
    let normals: Vec<Vec3> = tris
        .iter()
        .map(|t| {
            let c = (t[1] - t[0]).cross(t[2] - t[0]);
            if c.length() * 0.5 < 1e-2 { Vec3::ZERO } else { c.normalize() }
        })
        .collect();
    let Some((lo, hi)) = g.bounds() else { return vec![] };
    let cell = (min_wall * 2.0).max((hi - lo).max_element() / 40.0).max(0.05);
    let grid = Grid::new(&tris, cell);
    let mut thin = vec![false; g.prims.len()];
    let mut near = vec![];
    for (k, t) in tris.iter().enumerate() {
        let n = normals[k];
        if n == Vec3::ZERO || thin[tri_ids[k].0] {
            continue;
        }
        let c = (t[0] + t[1] + t[2]) / 3.0;
        let o = c - n * 1e-3;
        let d = -n;
        grid.near(o, o + d * min_wall, &mut near);
        for &j in &near {
            let j = j as usize;
            if j == k || normals[j] == Vec3::ZERO || normals[j].dot(n) > -0.3 {
                continue;
            }
            if let Some(t) = ray_tri(o, d, &tris[j]) {
                if t > 1e-4 && t + 1e-3 < min_wall {
                    thin[tri_ids[k].0] = true;
                    break;
                }
            }
        }
    }
    (0..thin.len()).filter(|&i| thin[i]).collect()
}

/// The box fits the bed with any of its sides down and either way round.
fn fits(size: Vec3, bed: [f32; 3]) -> bool {
    let d = [size.x, size.y, size.z];
    [(0, 1, 2), (0, 2, 1), (1, 0, 2), (1, 2, 0), (2, 0, 1), (2, 1, 0)].iter().any(|&(a, b, h)| d[a] <= bed[0] + 1e-3 && d[b] <= bed[1] + 1e-3 && d[h] <= bed[2] + 1e-3)
}

fn axis_label(d: Vec3) -> Option<&'static str> {
    let named = [
        (Vec3::NEG_Y, "on its bottom"),
        (Vec3::Y, "upside down (top on the bed)"),
        (Vec3::X, "on its +X side"),
        (Vec3::NEG_X, "on its -X side"),
        (Vec3::Z, "on its +Z (front) side"),
        (Vec3::NEG_Z, "on its -Z (back) side"),
    ];
    named.iter().find(|(v, _)| v.dot(d) > 0.999).map(|(_, l)| *l)
}

/// Scores laying the body with `down` facing the bed.
pub fn orientation(g: &Geo, down: Vec3, s: &PrintSettings) -> Orientation {
    let down = down.normalize_or(Vec3::NEG_Y);
    let rot = Quat::from_rotation_arc(down, Vec3::NEG_Y);
    let mut r = g.clone();
    r.attrs.clear();
    r.transform(Mat4::from_quat(rot));
    let f = faces(&r);
    let (lo, hi) = r.bounds().unwrap_or_default();
    let (_, unsupported, overhang, _) = classify(&r, &f, s, lo.y);
    // + 0.0 turns the -0.0 an empty float sum gives into 0.0
    let support_area = unsupported.iter().chain(&overhang).map(|&i| f.area[i]).sum::<f32>() + 0.0;
    let contact_area = (0..r.prims.len()).filter(|&i| on_bed(&r, &f, i, lo.y)).map(|i| f.area[i]).sum::<f32>() + 0.0;
    // + 0.0 keeps "-0.00" out of the label
    let label = axis_label(down).map(str::to_string).unwrap_or_else(|| {
        // rounded first so tiny negatives don't print as "-0.00"
        let r = |v: f32| (v * 100.0).round() / 100.0 + 0.0;
        format!("lying on its flat face that now points ({:.2}, {:.2}, {:.2})", r(down.x), r(down.y), r(down.z))
    });
    Orientation { down, rot, label, support_area, contact_area, size: hi - lo }
}

/// Lower is better: support first, then a small bed contact bonus and a height tie-break.
fn score(o: &Orientation) -> f32 {
    o.support_area - 0.2 * o.contact_area + 0.001 * o.size.y
}

/// Candidate down directions: the six axes plus the normals of the largest flat faces.
fn candidates(g: &Geo) -> Vec<Vec3> {
    let mut out = vec![Vec3::NEG_Y, Vec3::Y, Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z];
    let f = faces(g);
    let mut by_dir: Vec<(Vec3, f32)> = vec![];
    for i in 0..g.prims.len() {
        if f.area[i] <= 0.0 {
            continue;
        }
        match by_dir.iter_mut().find(|(d, _)| d.dot(f.n[i]) > 0.999) {
            Some(e) => e.1 += f.area[i],
            None => by_dir.push((f.n[i], f.area[i])),
        }
    }
    by_dir.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (d, _) in by_dir.into_iter().take(6) {
        if !out.iter().any(|o| o.dot(d) > 0.999) {
            out.push(d);
        }
    }
    out
}

/// The orientation with the least support (largest flat face down, fewest overhangs).
pub fn best_orientation(g: &Geo, s: &PrintSettings) -> Orientation {
    candidates(g).into_iter().map(|d| orientation(g, d, s)).min_by(|a, b| score(a).total_cmp(&score(b))).unwrap_or_else(|| orientation(g, Vec3::NEG_Y, s))
}

/// Checks one posed body.
pub fn check(g: &Geo, s: &PrintSettings) -> BodyCheck {
    let f = faces(g);
    let Some((lo, hi)) = g.bounds() else { return BodyCheck { fits_bed: true, closed: true, ..Default::default() } };
    let (bridge, unsupported, overhang, longest_bridge) = classify(g, &f, s, lo.y);
    let thin = thin_walls(g, s.min_wall);
    let area = |v: &[usize]| v.iter().map(|&i| f.area[i]).sum::<f32>() + 0.0;
    let current = orientation(g, Vec3::NEG_Y, s);
    let best = best_orientation(g, s);
    // only worth suggesting when it saves a real amount of support
    let better = (current.support_area > 1.0 && best.support_area < current.support_area * 0.8 && best.down.dot(Vec3::NEG_Y) < 0.999).then_some(best.clone());
    let size = hi - lo;
    let fits_bed = fits(size, s.bed);
    BodyCheck {
        thin_area: area(&thin),
        overhang_area: area(&overhang),
        unsupported_area: area(&unsupported),
        thin,
        overhang,
        bridge,
        unsupported,
        longest_bridge,
        size,
        fits_bed,
        better,
        current: Some(current),
        closed: g.is_closed_manifold(),
    }
}

/// Turns `g` to the orientation and drops it onto the bed (lowest point at y = 0).
pub fn lay_flat(g: &mut Geo, o: &Orientation) {
    g.transform(Mat4::from_quat(o.rot));
    if let Some((lo, _)) = g.bounds() {
        g.transform(Mat4::from_translation(Vec3::new(0.0, -lo.y, 0.0)));
    }
}

/// A visible body ready to print or export: its name, material and posed geometry.
#[derive(Clone)]
pub struct PrintBody {
    pub id: crate::model::BodyId,
    pub name: String,
    pub material: String,
    pub geo: Geo,
}

/// The visible bodies (or just `only`), posed by their joints.
pub fn bodies(doc: &crate::model::Document, m: &crate::model::Model, only: Option<crate::model::BodyId>) -> Vec<PrintBody> {
    let pose = crate::model::pose(doc);
    let mut out = vec![];
    for b in &m.bodies {
        let ap = doc.appearance.get(&b.id);
        let visible = ap.is_none_or(|a| a.visible);
        if only.is_some_and(|o| o != b.id) || (only.is_none() && !visible) {
            continue;
        }
        let mut g = (*b.geo).clone();
        g.attrs.clear();
        if let Some(x) = pose.get(&b.id) {
            g.transform(*x);
        }
        let name = ap.and_then(|a| a.name.clone()).unwrap_or_else(|| b.name.clone());
        let material = crate::model::MATERIALS[ap.map_or(0, |a| a.material).min(crate::model::MATERIALS.len() - 1)].0.to_string();
        // the leaves of a print-in-place hinge print together, as one part
        let hinge = doc.feature(b.from).filter(|f| matches!(f.kind, crate::model::FeatureKind::PrintFeature { part: crate::printable::PrintPart::Hinge, .. }));
        if let Some(f) = hinge.filter(|_| only.is_none()) {
            if let Some(first) = out.iter_mut().find(|x: &&mut PrintBody| x.id / 100 == b.from) {
                first.geo.merge(&g);
                first.name = f.name.clone();
                continue;
            }
        }
        out.push(PrintBody { id: b.id, name, material, geo: g });
    }
    out
}

/// Gets bodies ready for the bed. With `lay_out`, each body is turned to its best orientation and
/// the bodies are set out in rows 5 mm apart from the bed's front-left corner; otherwise the design
/// keeps its layout and is centred on the bed. Either way the lowest point ends up at y = 0.
/// The bed corner is at 3MF (0, 0), which is FormForge (x = 0, z = 0) with z running to -depth.
pub fn arrange(mut list: Vec<PrintBody>, s: &PrintSettings, lay_out: bool) -> Vec<PrintBody> {
    let gap = 5.0;
    if lay_out {
        // lay each flat with its long side along X, then fill rows deepest first
        for b in &mut list {
            let o = best_orientation(&b.geo, s);
            lay_flat(&mut b.geo, &o);
            if let Some((lo, hi)) = b.geo.bounds() {
                if hi.z - lo.z > hi.x - lo.x + 1e-3 {
                    b.geo.transform(Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2));
                }
            }
        }
        let depth = |b: &PrintBody| b.geo.bounds().map_or(0.0, |(lo, hi)| hi.z - lo.z);
        list.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
        let (mut cx, mut cy, mut row) = (gap, gap, 0.0f32);
        for b in &mut list {
            let Some((lo, hi)) = b.geo.bounds() else { continue };
            let (w, d) = (hi.x - lo.x, hi.z - lo.z);
            if cx > gap && cx + w > s.bed[0] - gap {
                cx = gap;
                cy += row + gap;
                row = 0.0;
            }
            // 3MF y = -z, so the front edge (3MF y = cy) is FormForge z = -cy
            b.geo.transform(Mat4::from_translation(Vec3::new(cx - lo.x, 0.0, -cy - hi.z)));
            cx += w + gap;
            row = row.max(d);
        }
    } else {
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for b in &list {
            if let Some((a, c)) = b.geo.bounds() {
                lo = lo.min(a);
                hi = hi.max(c);
            }
        }
        if lo.x <= hi.x {
            let mid = (lo + hi) / 2.0;
            let shift = Vec3::new(s.bed[0] / 2.0 - mid.x, -lo.y, -s.bed[1] / 2.0 - mid.z);
            for b in &mut list {
                b.geo.transform(Mat4::from_translation(shift));
            }
        }
    }
    list
}

/// Names of arranged bodies that stick out past the bed (see [`arrange`]).
pub fn off_bed(list: &[PrintBody], s: &PrintSettings) -> Vec<String> {
    list.iter()
        .filter(|b| b.geo.bounds().is_some_and(|(lo, hi)| lo.x < -1e-3 || hi.x > s.bed[0] + 1e-3 || hi.z > 1e-3 || lo.z < -s.bed[1] - 1e-3 || hi.y > s.bed[2] + 1e-3))
        .map(|b| b.name.clone())
        .collect()
}

/// Space between parts on a plate, and kept clear around the bed edge (mm).
pub const PLATE_GAP: f32 = 5.0;
pub const PLATE_MARGIN: f32 = 5.0;

/// Turns a body lying on the bed about the vertical axis to the angle with the smallest
/// footprint (a posed arm link lies square instead of diagonally).
pub fn square_up(g: &mut Geo) {
    let pts: Vec<(f32, f32)> = g.points.iter().map(|p| (p.x, p.z)).collect();
    if pts.is_empty() {
        return;
    }
    let area = |a: f32| {
        let (s, c) = a.sin_cos();
        let (mut x0, mut x1, mut z0, mut z1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for &(x, z) in &pts {
            let (u, v) = (x * c + z * s, -x * s + z * c);
            x0 = x0.min(u);
            x1 = x1.max(u);
            z0 = z0.min(v);
            z1 = z1.max(v);
        }
        (x1 - x0) * (z1 - z0)
    };
    // 1 degree steps over a quarter turn; keep 0 unless another angle is clearly better
    let best = (1..90).map(|d| (d as f32).to_radians()).fold((0.0f32, area(0.0)), |b, a| {
        let v = area(a);
        if v < b.1 * 0.999 { (a, v) } else { b }
    });
    if best.0 != 0.0 {
        // the same turn as `area` measured: u = x cos + z sin
        g.transform(Mat4::from_rotation_y(best.0));
    }
}

/// A body's footprint on the bed in plate coordinates (x right, y back from the front-left
/// corner; FormForge z = -y), and its height.
pub fn footprint(g: &Geo) -> Option<([f32; 2], [f32; 2], f32)> {
    g.bounds().map(|(lo, hi)| ([lo.x, -hi.z], [hi.x, -lo.z], hi.y - lo.y))
}

/// Lays every body flat in its best orientation, makes `copies` of each (by body id, default 1),
/// and packs them in rows onto as many plates as needed. Returns the plates and the names of
/// bodies too big for an empty plate (those are left out). Coordinates as in [`arrange`].
pub fn plates(list: Vec<PrintBody>, copies: &HashMap<crate::model::BodyId, u32>, s: &PrintSettings) -> (Vec<Vec<PrintBody>>, Vec<String>) {
    let (gap, margin) = (PLATE_GAP, PLATE_MARGIN);
    let (w_max, d_max) = (s.bed[0] - 2.0 * margin, s.bed[1] - 2.0 * margin);
    let mut items = vec![];
    let mut too_big = vec![];
    for mut b in list {
        let o = best_orientation(&b.geo, s);
        lay_flat(&mut b.geo, &o);
        square_up(&mut b.geo);
        let Some((lo, hi)) = b.geo.bounds() else { continue };
        let (w, d) = (hi.x - lo.x, hi.z - lo.z);
        // long side along X, unless only the other way round fits
        if (d > w + 1e-3 && d <= w_max) || (w > w_max && d <= w_max && w <= d_max) {
            b.geo.transform(Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2));
        }
        let (lo, hi) = b.geo.bounds().unwrap_or((lo, hi));
        if hi.x - lo.x > w_max + 1e-3 || hi.z - lo.z > d_max + 1e-3 || hi.y - lo.y > s.bed[2] + 1e-3 {
            too_big.push(b.name.clone());
            continue;
        }
        let n = copies.get(&b.id).copied().unwrap_or(1).clamp(1, 200);
        for k in 0..n {
            let mut c = b.clone();
            if n > 1 {
                c.name = format!("{} ({})", b.name, k + 1);
            }
            items.push(c);
        }
    }
    let size = |b: &PrintBody| b.geo.bounds().map_or((0.0, 0.0), |(lo, hi)| (hi.x - lo.x, hi.z - lo.z));
    items.sort_by(|a, b| size(b).1.total_cmp(&size(a).1).then(size(b).0.total_cmp(&size(a).0)));
    let mut plates: Vec<Vec<PrintBody>> = vec![];
    let (mut cx, mut cy, mut row) = (margin, margin, 0.0f32);
    for mut b in items {
        let (w, d) = size(&b);
        if plates.is_empty() {
            plates.push(vec![]);
        }
        if cx > margin && cx + w > s.bed[0] - margin + 1e-3 {
            cx = margin;
            cy += row + gap;
            row = 0.0;
        }
        if cy > margin && cy + d > s.bed[1] - margin + 1e-3 {
            plates.push(vec![]);
            cx = margin;
            cy = margin;
            row = 0.0;
        }
        if let Some((lo, hi)) = b.geo.bounds() {
            b.geo.transform(Mat4::from_translation(Vec3::new(cx - lo.x, -lo.y, -cy - hi.z)));
        }
        cx += w + gap;
        row = row.max(d);
        plates.last_mut().expect("a plate").push(b);
    }
    (plates, too_big)
}

/// Problems with a plate as laid out: parts past the edge of the bed and parts that overlap.
pub fn plate_problems(plate: &[PrintBody], s: &PrintSettings) -> Vec<String> {
    let mut out: Vec<String> = off_bed(plate, s).into_iter().map(|n| format!("{n} is off the bed")).collect();
    let feet: Vec<_> = plate.iter().map(|b| footprint(&b.geo)).collect();
    for i in 0..plate.len() {
        for j in i + 1..plate.len() {
            if let (Some((a0, a1, _)), Some((b0, b1, _))) = (feet[i], feet[j]) {
                let t = 0.01;
                if a0[0] < b1[0] - t && b0[0] < a1[0] - t && a0[1] < b1[1] - t && b0[1] < a1[1] - t {
                    out.push(format!("{} overlaps {}", plate[i].name, plate[j].name));
                }
            }
        }
    }
    out
}

/// Text report for `formforge --print-check`.
pub fn report_text(doc: &crate::model::Document, m: &crate::model::Model, s: &PrintSettings) -> String {
    let mut out = format!("Printer: {}, {}\n", crate::printer::printer_name(&s.printer), crate::printer::material_name(&s.material));
    for (l, msg) in crate::printer::notes(s) {
        out.push_str(&format!("  {}: {msg}\n", if l == Level::Error { "error" } else if l == Level::Warn { "warning" } else { "ok" }));
    }
    for b in bodies(doc, m, None) {
        let c = check(&b.geo, s);
        out.push_str(&format!("{} ({:.1} x {:.1} x {:.1} mm)\n", b.name, c.size.x, c.size.z, c.size.y));
        for (l, msg) in c.messages(s) {
            let tag = match l {
                Level::Ok => "ok",
                Level::Warn => "warning",
                Level::Error => "error",
            };
            out.push_str(&format!("  {tag}: {msg}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box standing on y = 0, centred in X and Z.
    fn cube(x: f32, y: f32, z: f32) -> Geo {
        crate::prims::make_box(Vec3::new(x, y, z), Vec3::new(0.0, y / 2.0, 0.0), 1)
    }

    /// Extrudes a counter-clockwise XY outline along +Z.
    fn prism_xy(pts: &[Vec3], depth: f32) -> Geo {
        let mut g = Geo::default();
        let n = pts.len() as u32;
        for p in pts {
            g.add_point(*p);
        }
        for p in pts {
            g.add_point(*p + Vec3::Z * depth);
        }
        g.add_poly((0..n).rev().collect());
        g.add_poly((n..2 * n).collect());
        for i in 0..n {
            let j = (i + 1) % n;
            g.add_poly(vec![i, j, j + n, i + n]);
        }
        g
    }

    fn body(id: u64, g: Geo) -> PrintBody {
        PrintBody { id, name: format!("b{id}"), material: "PLA".into(), geo: g }
    }

    #[test]
    fn plates_fill_the_centauri_bed_and_spill_onto_more_plates() {
        let s = PrintSettings::default();
        assert_eq!(s.bed, [256.0; 3]);
        // 78 mm squares: 3 per row with 5 mm gaps and margins (5 + 3 x 78 + 2 x 5 = 249 <= 251), 3 rows per plate
        let mut copies = HashMap::new();
        copies.insert(1, 10);
        let (p, big) = plates(vec![body(1, cube(78.0, 10.0, 78.0)), body(2, cube(300.0, 10.0, 10.0))], &copies, &s);
        assert_eq!(big, vec!["b2".to_string()]);
        assert_eq!(p.len(), 2, "9 on the first plate, 1 on the second");
        assert_eq!(p[0].len(), 9);
        assert_eq!(p[1][0].name, "b1 (10)");
        for plate in &p {
            assert!(plate_problems(plate, &s).is_empty(), "{:?}", plate_problems(plate, &s));
            for b in plate {
                let (lo, _, _) = footprint(&b.geo).unwrap();
                assert!(lo[0] >= PLATE_MARGIN - 1e-3 && lo[1] >= PLATE_MARGIN - 1e-3);
                assert!(b.geo.bounds().unwrap().0.y.abs() < 1e-3, "on the bed");
            }
        }
        // a bar lying at 30 degrees is squared up to its own 100 x 10 footprint
        let mut bar = cube(100.0, 5.0, 10.0);
        bar.transform(Mat4::from_rotation_y(0.5236));
        let (p, _) = plates(vec![body(6, bar)], &HashMap::new(), &s);
        let (a, b, _) = footprint(&p[0][0].geo).unwrap();
        assert!((b[0] - a[0] - 100.0).abs() < 0.5 && (b[1] - a[1] - 10.0).abs() < 0.5, "{a:?} {b:?}");
        // a long part turns to fit the bed's diagonal-free width
        let (p, big) = plates(vec![body(3, cube(240.0, 5.0, 20.0))], &HashMap::new(), &s);
        assert!(big.is_empty() && p.len() == 1);
        // moving one part onto another is reported
        let mut two = plates(vec![body(4, cube(20.0, 5.0, 20.0)), body(5, cube(20.0, 5.0, 20.0))], &HashMap::new(), &s).0.remove(0);
        let (a, _, _) = footprint(&two[0].geo).unwrap();
        let (b, _, _) = footprint(&two[1].geo).unwrap();
        two[1].geo.transform(Mat4::from_translation(Vec3::new(a[0] - b[0] + 5.0, 0.0, 0.0)));
        assert!(plate_problems(&two, &s).iter().any(|m| m.contains("overlaps")));
    }

    #[test]
    fn a_cube_prints_as_it_stands() {
        let s = PrintSettings::default();
        let c = check(&cube(20.0, 20.0, 20.0), &s);
        assert!(c.closed && c.fits_bed);
        assert!(c.thin.is_empty() && c.overhang.is_empty() && c.unsupported.is_empty() && c.bridge.is_empty(), "{c:?}");
        assert!(c.better.is_none());
        assert_eq!(c.worst(&s), Level::Ok);
        assert!(prism_xy(&[Vec3::ZERO, Vec3::X, Vec3::Y], 1.0).is_closed_manifold());
    }

    #[test]
    fn thin_fins_and_big_parts_are_flagged() {
        let s = PrintSettings::default();
        let fin = check(&cube(30.0, 20.0, 0.5), &s);
        assert!(!fin.thin.is_empty(), "a 0.5 mm fin is thinner than 0.8 mm");
        assert!(fin.thin_area > 1000.0);
        assert_eq!(fin.worst(&s), Level::Error);
        let ok = check(&cube(30.0, 20.0, 1.2), &s);
        assert!(ok.thin.is_empty(), "1.2 mm is thick enough");
        assert!(!check(&cube(300.0, 10.0, 10.0), &s).fits_bed);
        assert!(check(&cube(10.0, 10.0, 230.0), &s).fits_bed, "230 mm long fits standing up (250 mm build height)");
    }

    /// A table: a top slab on two legs. The slab's underside is a bridge or needs support.
    fn table(gap: f32, depth: f32) -> Geo {
        let mut g = Geo::default();
        let leg = 4.0;
        for x in [-(gap / 2.0 + leg / 2.0), gap / 2.0 + leg / 2.0] {
            let mut l = cube(leg, 10.0, depth);
            l.transform(Mat4::from_translation(Vec3::new(x, 0.0, 0.0)));
            g.merge(&l);
        }
        let mut top = cube(gap + 2.0 * leg, 3.0, depth);
        top.transform(Mat4::from_translation(Vec3::new(0.0, 10.0, 0.0)));
        g.merge(&top);
        g
    }

    #[test]
    fn short_spans_bridge_and_long_ones_need_support() {
        let s = PrintSettings::default();
        let short = check(&table(8.0, 10.0), &s);
        assert!(!short.bridge.is_empty() && short.unsupported.is_empty(), "{short:?}");
        assert!(short.longest_bridge >= 8.0 - 1e-3);
        let long = check(&table(40.0, 30.0), &s);
        assert!(!long.unsupported.is_empty(), "{long:?}");
        assert!(long.unsupported_area > 1000.0);
        assert!(long.better.is_some(), "upside down, the slab lies on the bed");
    }

    #[test]
    fn overhangs_and_orientation() {
        let s = PrintSettings::default();
        // an L lying on its long arm prints; upside down the long arm is a 40 x 30 mm ceiling
        let mut l = cube(40.0, 5.0, 30.0);
        let mut arm = cube(5.0, 30.0, 30.0);
        arm.transform(Mat4::from_translation(Vec3::new(-17.5, 5.0, 0.0)));
        l.merge(&arm);
        let ok = check(&l, &s);
        assert!(ok.unsupported.is_empty() && ok.overhang.is_empty(), "{ok:?}");
        let mut flipped = l.clone();
        flipped.transform(Mat4::from_rotation_z(std::f32::consts::PI));
        let bad = check(&flipped, &s);
        assert!(bad.unsupported_area > 1000.0, "{bad:?}");
        let best = bad.better.as_ref().expect("a better orientation");
        assert!(best.support_area < 1.0, "{best:?}");
        let mut laid = flipped.clone();
        lay_flat(&mut laid, best);
        assert!(laid.bounds().unwrap().0.y.abs() < 1e-3);
        assert!(check(&laid, &s).unsupported_area < 1.0);
        // a slope 40 deg from vertical prints under the 45 deg limit; 60 deg needs support
        let wedge = |deg: f32| {
            let t = deg.to_radians().tan();
            prism_xy(&[Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), Vec3::new(10.0 + 10.0 * t, 10.0, 0.0), Vec3::new(0.0, 10.0, 0.0)], 10.0)
        };
        assert!(wedge(40.0).is_closed_manifold());
        assert!(check(&wedge(40.0), &s).overhang.is_empty(), "40 deg from vertical prints");
        let steep = check(&wedge(60.0), &s);
        assert!(!steep.overhang.is_empty(), "60 deg from vertical needs support");
        assert!(steep.better.is_some());
    }

    #[test]
    fn arranging_lays_bodies_flat_in_rows_on_the_bed() {
        let s = PrintSettings { bed: [100.0, 100.0, 100.0], ..Default::default() };
        let mk = |id: u64, g: Geo| PrintBody { id, name: format!("b{id}"), material: "PLA".into(), geo: g };
        let mut tall = cube(10.0, 40.0, 30.0);
        tall.transform(Mat4::from_translation(Vec3::new(500.0, 20.0, 0.0)));
        let list = vec![mk(1, tall), mk(2, cube(60.0, 10.0, 20.0)), mk(3, cube(50.0, 10.0, 20.0))];
        let out = arrange(list, &s, true);
        for b in &out {
            let (lo, hi) = b.geo.bounds().unwrap();
            assert!(lo.y.abs() < 1e-3, "{} on the bed", b.name);
            assert!(lo.x >= 4.9 && hi.x <= 100.0 + 1e-3 && hi.z <= -4.9 && lo.z >= -100.0, "{} inside the bed: {lo} {hi}", b.name);
        }
        // the 40 x 30 face of the tall block goes down
        let (lo, hi) = out[0].geo.bounds().unwrap();
        assert!((hi.y - lo.y - 10.0).abs() < 1e-3);
        // the third body does not fit on the first row (5 + 40 + 5 + 60 + 5 > 100 - 5)... second row
        assert!(out[2].geo.bounds().unwrap().1.z < out[1].geo.bounds().unwrap().0.z + 1e-3 || out[1].geo.bounds().unwrap().1.z < out[0].geo.bounds().unwrap().0.z + 1e-3);
        assert!(off_bed(&out, &s).is_empty());
        let crowded = arrange(vec![mk(1, cube(90.0, 10.0, 60.0)), mk(2, cube(90.0, 10.0, 60.0))], &s, true);
        assert_eq!(off_bed(&crowded, &s).len(), 1, "two 90 x 60 plates don't fit a 100 x 100 bed");
        let kept = arrange(vec![mk(1, cube(10.0, 10.0, 10.0))], &s, false);
        let (lo, hi) = kept[0].geo.bounds().unwrap();
        assert!(((lo.x + hi.x) / 2.0 - 50.0).abs() < 1e-3 && ((lo.z + hi.z) / 2.0 + 50.0).abs() < 1e-3 && lo.y.abs() < 1e-3);
    }
}
