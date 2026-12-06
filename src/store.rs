//! Files FormForge keeps for the user in `%APPDATA%\FormForge`: the autosave used for
//! crash recovery, and the part library (reusable designs).

use crate::model::{Document, Param};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Seconds between autosaves while there are unsaved changes.
pub const AUTOSAVE_SECS: f64 = 60.0;

/// What the autosave file holds.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recovery {
    /// The file the design came from, if it had been saved before.
    pub path: Option<PathBuf>,
    /// Seconds since 1970 (UTC).
    pub time: u64,
    pub design: Document,
}

/// A design in the part library.
#[derive(Clone, Debug)]
pub struct LibPart {
    pub name: String,
    pub path: PathBuf,
    pub params: Vec<Param>,
    pub features: usize,
}

#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// "2026-12-05 14:03 UTC" (no time-zone database needed).
pub fn format_time(t: u64) -> String {
    let days = (t / 86_400) as i64;
    let secs = t % 86_400;
    // civil-from-days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", secs / 3600, secs % 3600 / 60)
}

/// "5 min ago", "3 h ago", "2 days ago".
pub fn ago(t: u64) -> String {
    let d = now().saturating_sub(t);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86_399 => format!("{} h ago", d / 3600),
        _ => format!("{} days ago", d / 86_400),
    }
}

/// A library name that is safe as a file name.
pub fn clean_name(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_alphanumeric() || " -_().".contains(c) { c } else { '_' }).collect();
    s.trim_matches(|c| c == '.' || c == ' ').chars().take(80).collect()
}

impl Store {
    /// The user's store: next to settings.json.
    pub fn user() -> Store {
        let dir = crate::settings::path().parent().map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir);
        Store { dir }
    }

    #[cfg(test)]
    pub fn at(dir: impl Into<PathBuf>) -> Store {
        Store { dir: dir.into() }
    }

    fn autosave_file(&self) -> PathBuf {
        self.dir.join("autosave").join("recovery.json")
    }

    pub fn library_dir(&self) -> PathBuf {
        self.dir.join("library")
    }

    pub fn write_autosave(&self, doc: &Document, path: Option<&Path>) -> Result<(), String> {
        let f = self.autosave_file();
        std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
        let r = Recovery { path: path.map(Path::to_path_buf), time: now(), design: doc.clone() };
        let text = serde_json::to_string(&r).map_err(|e| e.to_string())?;
        crate::io::write_atomic(&f, text.as_bytes()).map_err(|e| format!("autosave failed: {e}"))
    }

    pub fn read_autosave(&self) -> Option<Recovery> {
        let text = std::fs::read_to_string(self.autosave_file()).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn has_autosave(&self) -> bool {
        self.autosave_file().exists()
    }

    pub fn clear_autosave(&self) {
        let _ = std::fs::remove_file(self.autosave_file());
    }

    /// Saves a design into the library (replacing a part of the same name).
    pub fn save_part(&self, name: &str, doc: &Document) -> Result<PathBuf, String> {
        let n = clean_name(name);
        if n.is_empty() {
            return Err("give the part a name".into());
        }
        let dir = self.library_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut d = doc.clone();
        d.versions.clear();
        let p = dir.join(format!("{n}.formforge"));
        d.save(&p)?;
        Ok(p)
    }

    pub fn list_parts(&self) -> Vec<LibPart> {
        let Ok(rd) = std::fs::read_dir(self.library_dir()) else { return vec![] };
        let mut out: Vec<LibPart> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "formforge"))
            .filter_map(|p| {
                let d = Document::load(&p).ok()?;
                let name = p.file_stem()?.to_string_lossy().to_string();
                Some(LibPart { name, path: p, params: d.params, features: d.features.len() })
            })
            .collect();
        out.sort_by_key(|p| p.name.to_lowercase());
        out
    }

    pub fn delete_part(&self, name: &str) -> Result<(), String> {
        let p = self.library_dir().join(format!("{}.formforge", clean_name(name)));
        std::fs::remove_file(&p).map_err(|e| format!("could not delete {}: {e}", p.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{self, FeatureKind};

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ff_store_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn autosave_roundtrip_and_clear() {
        let s = Store::at(tmp("auto"));
        assert!(s.read_autosave().is_none());
        let doc = crate::examples::servo_bracket();
        s.write_autosave(&doc, Some(Path::new("C:/x/bracket.formforge"))).unwrap();
        let r = s.read_autosave().unwrap();
        assert_eq!(r.design, doc);
        assert_eq!(r.path.unwrap(), PathBuf::from("C:/x/bracket.formforge"));
        s.clear_autosave();
        assert!(!s.has_autosave());
    }

    #[test]
    fn library_save_list_insert_delete() {
        let s = Store::at(tmp("lib"));
        let part = crate::examples::servo_bracket();
        s.save_part("SG90 bracket / v2", &part).unwrap();
        let parts = s.list_parts();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].name, "SG90 bracket _ v2");
        assert_eq!(parts[0].params, part.params);

        // insert it as a component in a new design, overriding a parameter
        let mut doc = Document::default();
        doc.params.push(model::Param { name: "t".into(), expr: "6".into(), comment: String::new() });
        let design = Box::new(Document::load(&parts[0].path).unwrap());
        let mut values = std::collections::BTreeMap::new();
        let first = design.params[0].name.clone();
        values.insert(first.clone(), design.params[0].expr.clone());
        doc.add(FeatureKind::Component { part: "Bracket".into(), design, values, only: vec![], position: model::s3([100.0, 0.0, 0.0]) });
        let m = model::replay(&doc);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        let own = model::replay(&part);
        assert_eq!(m.bodies.len(), own.bodies.len());
        assert!(m.bodies[0].name.starts_with("Bracket "));
        // moved by +100 in x, same size
        let (a0, a1) = own.bodies[0].geo.bounds().unwrap();
        let (b0, b1) = m.bodies[0].geo.bounds().unwrap();
        assert!(((b0.x - a0.x) - 100.0).abs() < 1e-3 && ((b1 - b0) - (a1 - a0)).length() < 1e-3);

        s.delete_part("SG90 bracket _ v2").unwrap();
        assert!(s.list_parts().is_empty());
    }

    #[test]
    fn component_parameter_override_changes_size() {
        let mut part = Document::default();
        part.params.push(model::Param { name: "w".into(), expr: "20".into(), comment: String::new() });
        part.add(FeatureKind::Box { size: ["w".into(), "5".into(), "10".into()], position: model::s3([0.0; 3]), op: Default::default(), target: None, edges: Default::default() });
        let mut doc = Document::default();
        doc.params.push(model::Param { name: "big".into(), expr: "50".into(), comment: String::new() });
        let mut values = std::collections::BTreeMap::new();
        values.insert("w".to_string(), "big * 2".to_string());
        doc.add(FeatureKind::Component { part: "Plate".into(), design: Box::new(part), values, only: vec![], position: model::s3([0.0; 3]) });
        let m = model::replay(&doc);
        let (a, b) = m.bodies[0].geo.bounds().unwrap();
        assert!(((b.x - a.x) - 100.0).abs() < 1e-3, "width {}", b.x - a.x);
    }

    #[test]
    fn component_override_can_use_part_parameters() {
        let mut part = Document::default();
        part.params.push(model::Param { name: "w".into(), expr: "30".into(), comment: String::new() });
        part.params.push(model::Param { name: "h".into(), expr: "w / 2".into(), comment: String::new() });
        part.add(FeatureKind::Box { size: ["w".into(), "4".into(), "h".into()], position: model::s3([0.0; 3]), op: Default::default(), target: None, edges: Default::default() });
        let mut doc = Document::default();
        let mut values = std::collections::BTreeMap::new();
        values.insert("w".to_string(), "60".to_string());
        values.insert("h".to_string(), "w / 2".to_string()); // left at the default: follows w
        doc.add(FeatureKind::Component { part: "P".into(), design: Box::new(part.clone()), values: values.clone(), only: vec![], position: model::s3([0.0; 3]) });
        let (a, b) = model::replay(&doc).bodies[0].geo.bounds().unwrap();
        assert!(((b.z - a.z) - 30.0).abs() < 1e-3, "depth {}", b.z - a.z);
        values.insert("h".to_string(), "w / 3".to_string()); // override using the part's w
        doc.features[0].kind = FeatureKind::Component { part: "P".into(), design: Box::new(part), values, only: vec![], position: model::s3([0.0; 3]) };
        let m = model::replay(&doc);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        let (a, b) = m.bodies[0].geo.bounds().unwrap();
        assert!(((b.z - a.z) - 20.0).abs() < 1e-3, "depth {}", b.z - a.z);
    }

    #[test]
    fn component_only_keeps_chosen_bodies() {
        let part = crate::examples::robot_arm();
        let own = model::replay(&part);
        let pick = own.bodies[1].id;
        let mut doc = Document::default();
        doc.add(FeatureKind::Component { part: "Arm".into(), design: Box::new(part), values: Default::default(), only: vec![pick], position: model::s3([0.0; 3]) });
        let m = model::replay(&doc);
        assert_eq!(m.bodies.len(), 1);
        assert_eq!(m.bodies[0].name, format!("Arm {}", own.bodies[1].name));
    }

    #[test]
    fn versions_restore_and_compare() {
        let mut d = crate::examples::servo_bracket();
        d.add_version("first", 1_700_000_000);
        let before = d.clone();
        d.params[0].expr = "99".into();
        let fid = d.features[0].id;
        d.delete(fid);
        let diff = model::compare(&d.versions[0].snapshot, &d);
        assert!(diff.iter().any(|l| l.starts_with(&format!("Parameter {}:", d.params[0].name))), "{diff:?}");
        assert!(diff.iter().any(|l| l.starts_with("Deleted ")), "{diff:?}");
        assert!(d.restore_version(0));
        assert_eq!(d.features, before.features);
        assert_eq!(d.params, before.params);
        assert_eq!(d.versions.len(), 1);
        assert!(d.versions[0].snapshot.versions.is_empty());
        // versions survive a save / load
        let back = Document::from_json(&d.to_json()).unwrap();
        assert_eq!(back, d);
        assert_eq!(model::compare(&d, &d), vec!["No differences.".to_string()]);
    }

    #[test]
    fn time_formatting() {
        assert_eq!(format_time(0), "1970-01-01 00:00 UTC");
        assert_eq!(format_time(1_764_942_180), "2025-12-05 13:43 UTC");
        assert_eq!(clean_name("  a/b:c  "), "a_b_c");
    }
}
