//! Bill of materials (printed parts and hardware, mass, print time and filament) and the
//! 2D assembly drawing (orthographic views with hidden lines, overall dimensions, part
//! balloons and the BOM table) as SVG.

use crate::geo::Geo;
use crate::model::{self, BodyId, Document, FeatureKind, Model};
use glam::{Mat4, Vec2, Vec3};
use std::collections::HashMap;
use std::fmt::Write as _;

/// One line of the bill of materials.
#[derive(Clone, Debug, PartialEq)]
pub struct BomRow {
    pub item: usize,
    pub name: String,
    /// "Printed" or "Hardware".
    pub kind: &'static str,
    pub material: String,
    pub qty: usize,
    /// Each (g).
    pub mass: f64,
    /// Each (cm3).
    pub volume: f64,
    /// Size of one (X, Y, Z mm).
    pub size: Vec3,
    /// Each, printed parts only (minutes).
    pub print_min: f64,
    /// Each, printed parts only (metres of 1.75 mm filament).
    pub filament_m: f64,
    /// The bodies on this line.
    pub bodies: Vec<BodyId>,
}

/// Rough FDM estimate for a part: 0.8 mm walls all round plus 20 % infill, at 8 mm3/s.
/// Returns (minutes, metres of 1.75 mm filament).
pub fn print_estimate(volume_cm3: f64, area_cm2: f64) -> (f64, f64) {
    let shell = (area_cm2 * 0.08).min(volume_cm3);
    let used = shell + (volume_cm3 - shell).max(0.0) * 0.2;
    let minutes = used * 1000.0 / 8.0 / 60.0 * 1.25; // + 25 % for travel and layer changes
    let metres = used / (std::f64::consts::PI * 0.0875 * 0.0875) / 100.0;
    (minutes, metres)
}

/// The volume of a length of 1.75 mm filament (m -> cm3).
fn filament_cm3(metres: f64) -> f64 {
    metres * 100.0 * std::f64::consts::PI * 0.0875 * 0.0875
}

/// Metal hardware is steel; servos weigh what their datasheet says.
fn hardware_mass(part: &str, size: &str, volume_cm3: f64) -> f64 {
    match part {
        "Servo" => crate::ik::servo(size).map_or(volume_cm3 * 1.3, |s| s.1),
        "Horn" => volume_cm3 * 1.14,
        "Standoff" => volume_cm3 * 8.5,
        _ => volume_cm3 * 7.85,
    }
}

/// The bill of materials for the visible bodies. Hardware with the same description is one
/// line with a quantity; printed parts are one line each.
pub fn bom(doc: &Document, m: &Model) -> Vec<BomRow> {
    let mut rows: Vec<BomRow> = vec![];
    let mut hw: HashMap<String, usize> = HashMap::new();
    for b in &m.bodies {
        let ap = doc.appearance.get(&b.id);
        if ap.is_some_and(|a| !a.visible) {
            continue;
        }
        let vol = b.geo.volume().abs() as f64 / 1000.0;
        let area = b.geo.area() as f64 / 100.0;
        let size = b.geo.bounds().map_or(Vec3::ZERO, |(lo, hi)| hi - lo);
        let name = ap.and_then(|a| a.name.clone()).unwrap_or_else(|| b.name.clone());
        let hardware = doc.feature(b.from).and_then(|f| match &f.kind {
            FeatureKind::Hardware { part, size, length, .. } => {
                let l = crate::expr::eval(length, &m.vars).unwrap_or(0.0);
                Some((part.clone(), size.clone(), crate::hardware::describe(part, size, l)))
            }
            _ => None,
        });
        match hardware {
            Some((part, hsize, desc)) => {
                if let Some(&k) = hw.get(&desc) {
                    rows[k].qty += 1;
                    rows[k].bodies.push(b.id);
                    continue;
                }
                hw.insert(desc.clone(), rows.len());
                let material = match part.as_str() {
                    "Servo" => "Servo",
                    "Horn" => "Nylon",
                    "Standoff" => "Brass",
                    _ => "Steel",
                };
                rows.push(BomRow { item: 0, name: desc, kind: "Hardware", material: material.into(), qty: 1, mass: hardware_mass(&part, &hsize, vol), volume: vol, size, print_min: 0.0, filament_m: 0.0, bodies: vec![b.id] });
            }
            None => {
                let mat = ap.map_or(0, |a| a.material).min(model::MATERIALS.len() - 1);
                let (material, density) = model::MATERIALS[mat];
                let printed = mat < 4; // plastics; aluminium and steel are machined
                let (t, f) = if printed { print_estimate(vol, area) } else { (0.0, 0.0) };
                // printed parts weigh what goes through the nozzle (walls + infill), not a solid
                let mass = if printed { filament_cm3(f) * density } else { vol * density };
                rows.push(BomRow { item: 0, name, kind: if printed { "Printed" } else { "Machined" }, material: material.into(), qty: 1, mass, volume: vol, size, print_min: t, filament_m: f, bodies: vec![b.id] });
            }
        }
    }
    // bought parts that are not bodies: dowel pins, heat-set inserts, nuts in pockets
    for (_, h) in &m.purchased {
        if let Some(&k) = hw.get(&h.desc) {
            rows[k].qty += 1;
            continue;
        }
        hw.insert(h.desc.clone(), rows.len());
        rows.push(BomRow { item: 0, name: h.desc.clone(), kind: "Hardware", material: h.material.into(), qty: 1, mass: h.mass, volume: 0.0, size: Vec3::ZERO, print_min: 0.0, filament_m: 0.0, bodies: vec![] });
    }
    // printed parts first, then machined, then hardware; numbered in that order
    rows.sort_by_key(|r| match r.kind {
        "Printed" => 0,
        "Machined" => 1,
        _ => 2,
    });
    for (i, r) in rows.iter_mut().enumerate() {
        r.item = i + 1;
    }
    rows
}

/// Totals: (mass g, print minutes, filament m).
pub fn totals(rows: &[BomRow]) -> (f64, f64, f64) {
    rows.iter().fold((0.0, 0.0, 0.0), |a, r| (a.0 + r.mass * r.qty as f64, a.1 + r.print_min * r.qty as f64, a.2 + r.filament_m * r.qty as f64))
}

fn hours(min: f64) -> String {
    if min < 60.0 { format!("{min:.0} min") } else { format!("{}h {:02.0}m", (min / 60.0).floor(), min % 60.0) }
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

pub fn to_csv(rows: &[BomRow]) -> String {
    let mut s = String::from("Item,Name,Type,Material,Qty,Mass each (g),Size X x Y x Z (mm),Print time each (min),Filament each (m)\n");
    for r in rows {
        let _ = writeln!(s, "{},{},{},{},{},{:.1},{:.1} x {:.1} x {:.1},{:.0},{:.2}", r.item, csv_field(&r.name), r.kind, csv_field(&r.material), r.qty, r.mass, r.size.x, r.size.y, r.size.z, r.print_min, r.filament_m);
    }
    s
}

pub fn to_markdown(title: &str, rows: &[BomRow]) -> String {
    let mut s = format!("# Bill of materials: {title}\n\n| Item | Name | Type | Material | Qty | Mass each | Size (mm) | Print time | Filament |\n|---:|---|---|---|---:|---:|---|---:|---:|\n");
    for r in rows {
        let (t, f) = if r.kind == "Printed" { (hours(r.print_min), format!("{:.2} m", r.filament_m)) } else { ("-".into(), "-".into()) };
        let _ = writeln!(s, "| {} | {} | {} | {} | {} | {:.1} g | {:.1} x {:.1} x {:.1} | {t} | {f} |", r.item, r.name.replace('|', "/"), r.kind, r.material, r.qty, r.mass, r.size.x, r.size.y, r.size.z);
    }
    let (mass, min, fil) = totals(rows);
    let _ = writeln!(s, "\n**Total:** {mass:.0} g, about {} of printing and {fil:.1} m of filament.", hours(min));
    s.push_str("\nPrinted masses and times are rough (0.8 mm walls, 20 % infill, 8 mm3/s).\n");
    s
}

// ------------------------------------------------------------ drawing

/// A view: a rotation that turns the design so the viewer looks down -Z, and a label.
fn views() -> [(&'static str, Mat4); 4] {
    use std::f32::consts::FRAC_PI_2;
    [
        ("FRONT", Mat4::IDENTITY),
        ("TOP", Mat4::from_rotation_x(FRAC_PI_2)),
        ("RIGHT", Mat4::from_rotation_y(-FRAC_PI_2)),
        ("ISO", Mat4::from_rotation_x(35.264_f32.to_radians()) * Mat4::from_rotation_y(-45f32.to_radians())),
    ]
}

/// Projected triangles binned on a 2D grid, for "is this point hidden?" queries.
struct Depth {
    tris: Vec<[Vec3; 3]>,
    cell: f32,
    lo: Vec2,
    bins: HashMap<(i32, i32), Vec<u32>>,
}

impl Depth {
    fn new(tris: Vec<[Vec3; 3]>) -> Depth {
        let mut lo = Vec2::splat(f32::MAX);
        let mut hi = Vec2::splat(f32::MIN);
        for t in &tris {
            for p in t {
                lo = lo.min(p.truncate());
                hi = hi.max(p.truncate());
            }
        }
        let cell = ((hi - lo).max_element() / 64.0).max(0.5);
        let mut d = Depth { tris, cell, lo, bins: HashMap::new() };
        for (k, t) in d.tris.iter().enumerate() {
            let a = d.key(t[0].truncate().min(t[1].truncate()).min(t[2].truncate()));
            let b = d.key(t[0].truncate().max(t[1].truncate()).max(t[2].truncate()));
            for x in a.0..=b.0 {
                for y in a.1..=b.1 {
                    d.bins.entry((x, y)).or_default().push(k as u32);
                }
            }
        }
        d
    }

    fn key(&self, p: Vec2) -> (i32, i32) {
        (((p.x - self.lo.x) / self.cell).floor() as i32, ((p.y - self.lo.y) / self.cell).floor() as i32)
    }

    /// Is the point covered by a surface nearer the viewer (larger z)?
    fn hidden(&self, p: Vec3) -> bool {
        let Some(list) = self.bins.get(&self.key(p.truncate())) else { return false };
        for &k in list {
            let [a, b, c] = self.tris[k as usize];
            let (a2, b2, c2, q) = (a.truncate(), b.truncate(), c.truncate(), p.truncate());
            let area = (b2 - a2).perp_dot(c2 - a2);
            if area.abs() < 1e-9 {
                continue;
            }
            let w0 = (b2 - q).perp_dot(c2 - q) / area;
            let w1 = (c2 - q).perp_dot(a2 - q) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                continue;
            }
            let z = a.z * w0 + b.z * w1 + c.z * w2;
            if z > p.z + 0.05 {
                return true;
            }
        }
        false
    }
}

/// The drawing's lines for one view: sharp edges (faces meeting at more than 30 degrees)
/// split into visible and hidden pieces, in view coordinates (x right, y up).
fn view_lines(bodies: &[Geo], rot: Mat4) -> (Vec<[Vec2; 2]>, Vec<[Vec2; 2]>) {
    let mut tris = vec![];
    let mut edges: Vec<[Vec3; 2]> = vec![];
    for g in bodies {
        let mut g = g.clone();
        g.attrs.clear();
        g.transform(rot);
        let mut g2 = g.clone();
        g2.fuse(1e-3);
        for (_, t) in g2.triangles() {
            tris.push(t.map(|i| g2.points[i as usize]));
        }
        // edge -> normals of the faces using it
        let mut uses: HashMap<(u32, u32), Vec<Vec3>> = HashMap::new();
        for p in g2.prims.iter().filter(|p| p.closed && p.verts.len() >= 3) {
            let n = g2.poly_normal(p).normalize_or_zero();
            for i in 0..p.verts.len() {
                let (a, b) = (p.verts[i], p.verts[(i + 1) % p.verts.len()]);
                uses.entry((a.min(b), a.max(b))).or_default().push(n);
            }
        }
        for ((a, b), ns) in uses {
            let sharp = ns.len() != 2 || ns[0].dot(ns[1]) < 30f32.to_radians().cos();
            // silhouettes: one face toward the viewer, one away
            let silhouette = ns.len() == 2 && (ns[0].z > 1e-3) != (ns[1].z > 1e-3);
            if sharp || silhouette {
                edges.push([g2.points[a as usize], g2.points[b as usize]]);
            }
        }
    }
    let depth = Depth::new(tris);
    let (mut vis, mut hid) = (vec![], vec![]);
    for [a, b] in edges {
        let n = ((a - b).truncate().length() / 1.0).ceil().clamp(1.0, 64.0) as usize;
        let mut start = a;
        let mut cur_hidden = None;
        for i in 0..n {
            let t0 = i as f32 / n as f32;
            let t1 = (i + 1) as f32 / n as f32;
            let mid = a.lerp(b, (t0 + t1) / 2.0);
            let h = depth.hidden(mid);
            if cur_hidden.is_some_and(|c| c != h) {
                let p = a.lerp(b, t0);
                let seg = [start.truncate(), p.truncate()];
                if cur_hidden == Some(true) { hid.push(seg) } else { vis.push(seg) }
                start = p;
            }
            cur_hidden = Some(h);
        }
        let seg = [start.truncate(), b.truncate()];
        if cur_hidden == Some(true) { hid.push(seg) } else { vis.push(seg) }
    }
    (vis, hid)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// An A3 landscape sheet (420 x 297 mm): front, top and right views in third-angle layout
/// with overall dimensions, an iso view with part balloons, the BOM table and a title block.
pub fn drawing_svg(doc: &Document, m: &Model, title: &str, date: &str) -> String {
    let rows = bom(doc, m);
    let pose = model::pose(doc);
    let mut posed: Vec<(BodyId, Geo)> = vec![];
    for b in &m.bodies {
        if doc.appearance.get(&b.id).is_some_and(|a| !a.visible) {
            continue;
        }
        let mut g = (*b.geo).clone();
        if let Some(x) = pose.get(&b.id) {
            g.transform(*x);
        }
        posed.push((b.id, g));
    }
    let geos: Vec<Geo> = posed.iter().map(|(_, g)| g.clone()).collect();
    let (w, h) = (420.0f32, 297.0f32);
    let mut s = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" viewBox=\"0 0 {w} {h}\" font-family=\"Arial, sans-serif\">\n<rect width=\"{w}\" height=\"{h}\" fill=\"white\"/>\n<rect x=\"10\" y=\"10\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"black\" stroke-width=\"0.7\"/>\n", w - 20.0, h - 20.0);
    s.push_str("<defs><marker id=\"arr\" viewBox=\"0 0 10 10\" refX=\"10\" refY=\"5\" markerWidth=\"4\" markerHeight=\"4\" orient=\"auto-start-reverse\"><path d=\"M0,0 L10,5 L0,10 z\"/></marker></defs>\n");
    if geos.is_empty() {
        s.push_str("<text x=\"210\" y=\"148\" text-anchor=\"middle\" font-size=\"8\">No visible bodies</text>\n</svg>\n");
        return s;
    }
    // project every view once
    let vs = views();
    let projected: Vec<(Vec<[Vec2; 2]>, Vec<[Vec2; 2]>, Vec2, Vec2)> = vs
        .iter()
        .map(|(_, r)| {
            let (vis, hid) = view_lines(&geos, *r);
            let mut lo = Vec2::splat(f32::MAX);
            let mut hi = Vec2::splat(f32::MIN);
            for [a, b] in vis.iter().chain(&hid) {
                lo = lo.min(*a).min(*b);
                hi = hi.max(*a).max(*b);
            }
            (vis, hid, lo, hi)
        })
        .collect();
    // one scale for the three orthographic views: front + right side by side, top above front
    let (f, t, r) = (&projected[0], &projected[1], &projected[2]);
    let fw = f.3.x - f.2.x;
    let fh = f.3.y - f.2.y;
    let rw = r.3.x - r.2.x;
    let th = t.3.y - t.2.y;
    let area = Vec2::new(250.0, 245.0); // left part of the sheet, leaving room for dimensions
    let need = Vec2::new(fw + rw + 50.0, fh + th + 50.0);
    let scale = [1.0f32, 0.5, 0.25, 0.2, 0.1, 0.05, 2.0, 5.0].iter().copied().filter(|k| need.x * k <= area.x && need.y * k <= area.y).fold(0.0f32, f32::max);
    let scale = if scale > 0.0 { scale } else { (area.x / need.x).min(area.y / need.y) };
    // sheet positions (sheet y goes down)
    let front_at = Vec2::new(25.0, 20.0 + th * scale + 25.0); // top-left of the front view box
    let place = |v: &(Vec<[Vec2; 2]>, Vec<[Vec2; 2]>, Vec2, Vec2), at: Vec2, k: f32| {
        let (lo, hi) = (v.2, v.3);
        move |p: Vec2| Vec2::new(at.x + (p.x - lo.x) * k, at.y + (hi.y - p.y) * k)
    };
    let fpos = place(f, front_at, scale);
    let tpos = place(t, Vec2::new(front_at.x, 20.0), scale);
    let rpos = place(r, Vec2::new(front_at.x + fw * scale + 25.0, front_at.y), scale);
    let draw = |s: &mut String, v: &(Vec<[Vec2; 2]>, Vec<[Vec2; 2]>, Vec2, Vec2), to: &dyn Fn(Vec2) -> Vec2| {
        s.push_str("<g stroke=\"black\" stroke-width=\"0.35\" stroke-linecap=\"round\" fill=\"none\">\n");
        for [a, b] in &v.0 {
            let (a, b) = (to(*a), to(*b));
            let _ = writeln!(s, "<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\"/>", a.x, a.y, b.x, b.y);
        }
        s.push_str("</g>\n<g stroke=\"#777\" stroke-width=\"0.2\" stroke-dasharray=\"1.2 0.8\" fill=\"none\">\n");
        for [a, b] in &v.1 {
            let (a, b) = (to(*a), to(*b));
            let _ = writeln!(s, "<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\"/>", a.x, a.y, b.x, b.y);
        }
        s.push_str("</g>\n");
    };
    let dim_h = |s: &mut String, x0: f32, x1: f32, y: f32, value: f32| {
        let _ = writeln!(s, "<line x1=\"{x0:.2}\" y1=\"{y:.2}\" x2=\"{x1:.2}\" y2=\"{y:.2}\" stroke=\"#0050b0\" stroke-width=\"0.25\" marker-start=\"url(#arr)\" marker-end=\"url(#arr)\"/><text x=\"{:.2}\" y=\"{:.2}\" font-size=\"3.2\" text-anchor=\"middle\" fill=\"#0050b0\">{value:.1}</text>", (x0 + x1) / 2.0, y - 1.2);
    };
    let dim_v = |s: &mut String, y0: f32, y1: f32, x: f32, value: f32| {
        let my = (y0 + y1) / 2.0;
        let _ = writeln!(s, "<line x1=\"{x:.2}\" y1=\"{y0:.2}\" x2=\"{x:.2}\" y2=\"{y1:.2}\" stroke=\"#0050b0\" stroke-width=\"0.25\" marker-start=\"url(#arr)\" marker-end=\"url(#arr)\"/><text x=\"{:.2}\" y=\"{my:.2}\" font-size=\"3.2\" text-anchor=\"middle\" fill=\"#0050b0\" transform=\"rotate(-90 {:.2} {my:.2})\">{value:.1}</text>", x - 1.2, x - 1.2);
    };
    let ortho: [(usize, &dyn Fn(Vec2) -> Vec2); 3] = [(0, &fpos), (1, &tpos), (2, &rpos)];
    for (k, to) in ortho {
        let label = vs[k].0;
        let v = &projected[k];
        draw(&mut s, v, to);
        let (a, b) = (to(Vec2::new(v.2.x, v.3.y)), to(Vec2::new(v.3.x, v.2.y)));
        let _ = writeln!(s, "<text x=\"{:.2}\" y=\"{:.2}\" font-size=\"3.5\" font-weight=\"bold\">{label}</text>", a.x, b.y + 12.0);
        // overall width below, height on the left
        dim_h(&mut s, a.x, b.x, b.y + 6.0, v.3.x - v.2.x);
        dim_v(&mut s, a.y, b.y, a.x - 6.0, v.3.y - v.2.y);
    }
    // iso view with balloons, top right
    let iso = &projected[3];
    let iw = iso.3 - iso.2;
    let ik = (140.0 / iw.x).min(110.0 / iw.y).min(scale.max(0.05) * 1.5);
    let iso_at = Vec2::new(w - 20.0 - 140.0 + (140.0 - iw.x * ik) / 2.0, 22.0);
    let ipos = place(iso, iso_at, ik);
    draw(&mut s, iso, &ipos);
    let _ = writeln!(s, "<text x=\"{:.2}\" y=\"{:.2}\" font-size=\"3.5\" font-weight=\"bold\">ISO (scale {:.2})</text>", w - 160.0, 22.0 + iw.y * ik + 8.0, ik);
    let iso_rot = vs[3].1;
    for r in &rows {
        // balloon on the first body of each line, at its centre in the iso view
        let Some(first) = r.bodies.first() else { continue };
        let Some((_, g)) = posed.iter().find(|(id, _)| id == first) else { continue };
        let Some((lo, hi)) = g.bounds() else { continue };
        let c = iso_rot.transform_point3((lo + hi) / 2.0).truncate();
        let p = ipos(c);
        let dir = (p - Vec2::new(w - 90.0, 80.0)).normalize_or(Vec2::X);
        let q = p + dir * 14.0;
        let _ = writeln!(s, "<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#b00000\" stroke-width=\"0.25\"/><circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"0.8\" fill=\"#b00000\"/><circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"3.2\" fill=\"white\" stroke=\"#b00000\" stroke-width=\"0.3\"/><text x=\"{:.2}\" y=\"{:.2}\" font-size=\"3.2\" text-anchor=\"middle\" fill=\"#b00000\">{}</text>", p.x, p.y, q.x, q.y, p.x, p.y, q.x, q.y, q.x, q.y + 1.1, r.item);
    }
    // BOM table, bottom right, above the title block
    let tx = w - 20.0 - 140.0;
    let row_h = 5.0;
    let shown = rows.len().min(14);
    let ty = h - 20.0 - 22.0 - row_h * (shown as f32 + 1.0);
    let _ = writeln!(s, "<g font-size=\"2.8\"><rect x=\"{tx}\" y=\"{ty:.2}\" width=\"140\" height=\"{:.2}\" fill=\"none\" stroke=\"black\" stroke-width=\"0.3\"/>", row_h * (shown as f32 + 1.0));
    let cols = [(2.0, "ITEM"), (12.0, "NAME"), (82.0, "MATERIAL"), (106.0, "QTY"), (118.0, "MASS g")];
    for (x, t) in cols {
        let _ = writeln!(s, "<text x=\"{:.2}\" y=\"{:.2}\" font-weight=\"bold\">{t}</text>", tx + x, ty + 3.6);
    }
    for (i, r) in rows.iter().take(shown).enumerate() {
        let y = ty + row_h * (i as f32 + 1.0);
        let name: String = r.name.chars().take(38).collect();
        let _ = writeln!(s, "<line x1=\"{tx}\" y1=\"{y:.2}\" x2=\"{:.2}\" y2=\"{y:.2}\" stroke=\"black\" stroke-width=\"0.15\"/>", tx + 140.0);
        for (x, t) in [(2.0, r.item.to_string()), (12.0, esc(&name)), (82.0, esc(&r.material)), (106.0, r.qty.to_string()), (118.0, format!("{:.1}", r.mass))] {
            let _ = writeln!(s, "<text x=\"{:.2}\" y=\"{:.2}\">{t}</text>", tx + x, y + 3.6);
        }
    }
    if rows.len() > shown {
        let _ = writeln!(s, "<text x=\"{tx}\" y=\"{:.2}\">... and {} more lines in the BOM export</text>", ty - 1.5, rows.len() - shown);
    }
    s.push_str("</g>\n");
    // title block
    let (mass, min, _) = totals(&rows);
    let by = h - 20.0 - 20.0;
    let _ = writeln!(s, "<g><rect x=\"{tx}\" y=\"{by}\" width=\"140\" height=\"20\" fill=\"none\" stroke=\"black\" stroke-width=\"0.5\"/><text x=\"{:.1}\" y=\"{:.1}\" font-size=\"5\" font-weight=\"bold\">{}</text><text x=\"{:.1}\" y=\"{:.1}\" font-size=\"2.8\">FormForge drawing | {date} | scale {} | units mm | third-angle projection</text><text x=\"{:.1}\" y=\"{:.1}\" font-size=\"2.8\">{} lines, total mass {mass:.0} g, about {} of printing | dashed = hidden edges</text></g>", tx + 3.0, by + 7.0, esc(title), tx + 3.0, by + 12.5, scale_label(scale), tx + 3.0, by + 17.0, rows.len(), hours(min));
    s.push_str("</svg>\n");
    s
}

fn scale_label(k: f32) -> String {
    if k >= 1.0 { format!("{}:1", (k * 10.0).round() / 10.0) } else { format!("1:{}", (1.0 / k * 10.0).round() / 10.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bom_of_the_robot_arm() {
        let doc = crate::examples::sample("robot_arm").unwrap();
        let m = model::replay(&doc);
        let rows = bom(&doc, &m);
        assert_eq!(rows.len(), m.bodies.len());
        assert!(rows.iter().all(|r| r.kind == "Printed" && r.qty == 1 && r.mass > 0.0 && r.print_min > 0.0));
        assert_eq!(rows.iter().map(|r| r.item).collect::<Vec<_>>(), (1..=rows.len()).collect::<Vec<_>>());
        let base = rows.iter().find(|r| r.name == "Base").unwrap();
        // a 90 mm x 20 mm PLA disc: 127.2 cm3 (157.7 g solid); printed with 0.8 mm walls
        // (about 184 cm2 x 0.08 = 14.7 cm3) and 20 % infill of the rest (22.5 cm3): about 46 g
        assert!((base.volume - 127.2).abs() < 1.5, "{}", base.volume);
        assert!((base.mass - 46.1).abs() < 1.5, "{}", base.mass);
        assert!((base.mass - filament_cm3(base.filament_m) * 1.24).abs() < 1e-6);
        let csv = to_csv(&rows);
        assert_eq!(csv.lines().count(), rows.len() + 1);
        let md = to_markdown("Robot arm", &rows);
        assert!(md.contains("| 1 |") && md.contains("**Total:**"));
    }

    #[test]
    fn hardware_is_grouped_with_quantities() {
        let mut doc = Document::default();
        for x in ["0", "10", "20"] {
            doc.add(FeatureKind::Hardware { part: "Screw".into(), size: "M3".into(), length: "12".into(), plane: crate::sketch::PlaneKind::XZ, position: [x.into(), "0".into(), "0".into()], op: model::BodyOp::NewBody, target: None });
        }
        doc.add(FeatureKind::Hardware { part: "Servo".into(), size: "MG996R".into(), length: "0".into(), plane: crate::sketch::PlaneKind::XZ, position: ["60".into(), "0".into(), "0".into()], op: model::BodyOp::NewBody, target: None });
        let m = model::replay(&doc);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        let rows = bom(&doc, &m);
        assert_eq!(rows.len(), 2, "{rows:?}");
        let screws = rows.iter().find(|r| r.name.contains("M3 x 12")).unwrap();
        assert_eq!(screws.qty, 3);
        assert_eq!(screws.kind, "Hardware");
        assert_eq!(screws.material, "Steel");
        let servo = rows.iter().find(|r| r.material == "Servo").unwrap();
        assert_eq!(servo.mass, 55.0, "datasheet mass");
        let (mass, min, _) = totals(&rows);
        assert!(mass > 55.0 && min == 0.0);
    }

    #[test]
    fn print_estimate_is_sane() {
        // a 20 mm cube: 8 cm3, 24 cm2 -> walls 1.92 cm3 + 20 % of the rest
        let (min, m) = print_estimate(8.0, 24.0);
        let used = 1.92 + (8.0 - 1.92) * 0.2;
        assert!((min - used * 1000.0 / 8.0 / 60.0 * 1.25).abs() < 1e-9);
        assert!(min > 5.0 && min < 15.0, "{min}");
        assert!((m - used / (std::f64::consts::PI * 0.0875 * 0.0875) / 100.0).abs() < 1e-9);
    }

    #[test]
    fn drawing_has_views_dimensions_hidden_lines_and_balloons() {
        // a plate with a through hole: the hole shows dashed in the front view
        let mut doc = Document::default();
        let plate = doc.add(FeatureKind::Box { size: ["60".into(), "10".into(), "40".into()], position: ["0".into(), "0".into(), "0".into()], op: model::BodyOp::NewBody, target: None, edges: Default::default() });
        doc.add(FeatureKind::Cylinder { radius: "5".into(), height: "20".into(), axis: model::Axis::Y, position: ["0".into(), "-5".into(), "0".into()], op: model::BodyOp::Cut, target: Some(model::body_id(plate, 0)) });
        let m = model::replay(&doc);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        let svg = drawing_svg(&doc, &m, "Plate & hole", "2026-12-05");
        for label in ["FRONT", "TOP", "RIGHT", "ISO"] {
            assert!(svg.contains(&format!(">{label}")), "{label}");
        }
        assert!(svg.contains(">60.0<") && svg.contains(">10.0<") && svg.contains(">40.0<"), "overall dimensions");
        assert!(svg.contains("stroke-dasharray"), "hidden lines group");
        let hidden = svg.split("stroke-dasharray").nth(1).unwrap().split("</g>").next().unwrap().matches("<line").count();
        assert!(hidden > 0, "the hole is hidden in the front view");
        assert!(svg.contains("Plate &amp; hole"));
        assert!(svg.contains("r=\"3.2\""), "a balloon");
        assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"));
    }
}
