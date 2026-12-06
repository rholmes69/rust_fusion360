//! 3MF export: one object per body, with colours and material names, in a ZIP package
//! (stored, no compression, so it needs no extra crates). 3MF is Z-up; FormForge is Y-up.

use crate::geo::Geo;
use glam::Vec3;
use std::collections::HashMap;
use std::fmt::Write as _;

/// One body to write.
pub struct Object {
    pub name: String,
    pub geo: Geo,
    /// Material name, e.g. "PLA".
    pub material: String,
}

/// FormForge (Y up) to 3MF (Z up): (x, y, z) -> (x, -z, y), a proper rotation.
fn to_z_up(p: Vec3) -> Vec3 {
    Vec3::new(p.x, -p.z, p.y)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn hex(c: [f32; 3]) -> String {
    let b = c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{:02X}{:02X}{:02X}", b[0], b[1], b[2])
}

/// The 3D model part (`3D/3dmodel.model`).
pub fn model_xml(objects: &[Object]) -> String {
    // one base material per (material, colour) pair
    let mut mats: Vec<(String, String)> = vec![];
    let mat_index = |m: &str, c: [f32; 3], mats: &mut Vec<(String, String)>| -> usize {
        let key = (m.to_string(), hex(c));
        if let Some(i) = mats.iter().position(|k| *k == key) {
            return i;
        }
        mats.push(key);
        mats.len() - 1
    };
    let mut bodies = String::new();
    let mut build = String::new();
    for (k, o) in objects.iter().enumerate() {
        let id = k + 2;
        let tris = o.geo.triangles();
        if tris.is_empty() {
            continue;
        }
        // the object's own material is its most common colour; other faces override per triangle
        let mut counts: Vec<([f32; 3], usize)> = vec![];
        for (pi, _) in &tris {
            let c = o.geo.prims[*pi].color;
            match counts.iter_mut().find(|(k, _)| *k == c) {
                Some(e) => e.1 += 1,
                None => counts.push((c, 1)),
            }
        }
        let main = counts.iter().max_by_key(|(_, n)| *n).map_or(crate::geo::DEFAULT_COLOR, |(c, _)| *c);
        let first = mat_index(&o.material, main, &mut mats);
        let _ = write!(bodies, "  <object id=\"{id}\" name=\"{}\" type=\"model\" pid=\"1\" pindex=\"{first}\">\n   <mesh>\n    <vertices>\n", esc(&o.name));
        let mut remap: HashMap<u32, usize> = HashMap::new();
        let mut verts = String::new();
        let mut tri_xml = String::new();
        for (pi, t) in &tris {
            let idx = t.map(|v| {
                let n = remap.len();
                *remap.entry(v).or_insert_with(|| {
                    let p = to_z_up(o.geo.points[v as usize]);
                    let _ = writeln!(verts, "     <vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", p.x, p.y, p.z);
                    n
                })
            });
            if idx[0] == idx[1] || idx[1] == idx[2] || idx[0] == idx[2] {
                continue;
            }
            let m = mat_index(&o.material, o.geo.prims[*pi].color, &mut mats);
            if m == first {
                let _ = writeln!(tri_xml, "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>", idx[0], idx[1], idx[2]);
            } else {
                let _ = writeln!(tri_xml, "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\" pid=\"1\" p1=\"{m}\"/>", idx[0], idx[1], idx[2]);
            }
        }
        bodies.push_str(&verts);
        bodies.push_str("    </vertices>\n    <triangles>\n");
        bodies.push_str(&tri_xml);
        bodies.push_str("    </triangles>\n   </mesh>\n  </object>\n");
        let _ = writeln!(build, "  <item objectid=\"{id}\"/>");
    }
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n <metadata name=\"Application\">FormForge</metadata>\n <resources>\n  <basematerials id=\"1\">\n");
    if mats.is_empty() {
        mats.push(("PLA".into(), hex(crate::geo::DEFAULT_COLOR)));
    }
    for (m, c) in &mats {
        let _ = writeln!(s, "   <base name=\"{} {}\" displaycolor=\"{c}\"/>", esc(m), &c[1..]);
    }
    s.push_str("  </basematerials>\n");
    s.push_str(&bodies);
    s.push_str(" </resources>\n <build>\n");
    s.push_str(&build);
    s.push_str(" </build>\n</model>\n");
    s
}

const CONTENT_TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n <Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/>\n</Types>\n";
const RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n <Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/>\n</Relationships>\n";

/// The whole .3mf file.
pub fn export_3mf(objects: &[Object]) -> Vec<u8> {
    let model = model_xml(objects);
    zip_stored(&[("[Content_Types].xml", CONTENT_TYPES.as_bytes()), ("_rels/.rels", RELS.as_bytes()), ("3D/3dmodel.model", model.as_bytes())])
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// A ZIP archive with every entry stored (method 0).
pub fn zip_stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let le16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let le32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    // 1 Jan 2025, 00:00 in DOS format
    let (time, date) = (0u16, ((2025 - 1980) << 9 | 1 << 5 | 1) as u16);
    for (name, data) in files {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        le32(&mut out, 0x0403_4b50);
        for x in [20u16, 0, 0, time, date] {
            le16(&mut out, x);
        }
        for x in [crc, size, size] {
            le32(&mut out, x);
        }
        le16(&mut out, name.len() as u16);
        le16(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        le32(&mut central, 0x0201_4b50);
        for x in [20u16, 20, 0, 0, time, date] {
            le16(&mut central, x);
        }
        for x in [crc, size, size] {
            le32(&mut central, x);
        }
        for x in [name.len() as u16, 0, 0, 0, 0] {
            le16(&mut central, x);
        }
        le32(&mut central, 0);
        le32(&mut central, offset);
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    le32(&mut out, 0x0605_4b50);
    for x in [0u16, 0, files.len() as u16, files.len() as u16] {
        le16(&mut out, x);
    }
    le32(&mut out, cd_size);
    le32(&mut out, cd_offset);
    le16(&mut out, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads back a stored ZIP: (name, data) per entry, checking every CRC.
    fn unzip(z: &[u8]) -> Vec<(String, Vec<u8>)> {
        let u16_at = |i: usize| u16::from_le_bytes([z[i], z[i + 1]]) as usize;
        let u32_at = |i: usize| u32::from_le_bytes([z[i], z[i + 1], z[i + 2], z[i + 3]]);
        let end = z.len() - 22;
        assert_eq!(u32_at(end), 0x0605_4b50);
        let n = u16_at(end + 10);
        let mut at = u32_at(end + 16) as usize;
        let mut out = vec![];
        for _ in 0..n {
            assert_eq!(u32_at(at), 0x0201_4b50);
            let crc = u32_at(at + 16);
            let size = u32_at(at + 20) as usize;
            let name_len = u16_at(at + 28);
            let local = u32_at(at + 42) as usize;
            let name = String::from_utf8(z[at + 46..at + 46 + name_len].to_vec()).unwrap();
            assert_eq!(u32_at(local), 0x0403_4b50);
            let data_at = local + 30 + u16_at(local + 26) + u16_at(local + 28);
            let data = z[data_at..data_at + size].to_vec();
            assert_eq!(crc32(&data), crc, "{name}");
            out.push((name, data));
            at += 46 + name_len;
        }
        out
    }

    #[test]
    fn crc_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn writes_a_valid_package_with_one_object_per_body() {
        let mut a = crate::prims::make_box(Vec3::new(10.0, 20.0, 30.0), Vec3::new(0.0, 10.0, 0.0), 1);
        a.set_color([1.0, 0.0, 0.0]);
        let mut b = crate::prims::make_box(Vec3::splat(5.0), Vec3::new(30.0, 2.5, 0.0), 1);
        b.set_color([0.0, 0.5, 1.0]);
        b.prims[0].color = [1.0, 1.0, 1.0];
        let bytes = export_3mf(&[Object { name: "Base & <plate>".into(), geo: a, material: "PLA".into() }, Object { name: "Cap".into(), geo: b, material: "PETG".into() }]);
        let files = unzip(&bytes);
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["[Content_Types].xml", "_rels/.rels", "3D/3dmodel.model"]);
        let model = String::from_utf8(files[2].1.clone()).unwrap();
        assert_eq!(model.matches("<object ").count(), 2);
        assert_eq!(model.matches("<item ").count(), 2);
        assert!(model.contains("name=\"Base &amp; &lt;plate&gt;\""));
        assert!(model.contains("displaycolor=\"#FF0000\"") && model.contains("displaycolor=\"#0080FF\"") && model.contains("displaycolor=\"#FFFFFF\""));
        assert!(model.contains("name=\"PETG 0080FF\""));
        assert_eq!(model.matches("<triangle ").count(), 24);
        assert_eq!(model.matches("p1=\"").count(), 2, "one white face (2 triangles) differs from its object's colour");
        assert_eq!(model.matches("<vertex ").count(), 16, "8 shared corners per box");
        // Y-up height 20 becomes 3MF Z
        let zs: Vec<f32> = model.split("z=\"").skip(1).map(|t| t.split('"').next().unwrap().parse().unwrap()).collect();
        assert!(zs.iter().cloned().fold(f32::MIN, f32::max) > 19.9);
        assert!(zs.iter().cloned().fold(f32::MAX, f32::min) > -1e-3);
    }
}
