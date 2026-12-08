//! Printer and material presets for the Print Check, and the fit calibration that measures how
//! holes and pegs come out on a particular printer with a particular filament.
//!
//! The Elegoo Centauri family (Centauri, Centauri 2, Centauri Carbon, Centauri Carbon 2) all
//! have a 256 x 256 x 256 mm build volume, a hardened-steel nozzle and an enclosure (from
//! Elegoo Slicer's own printer profiles).

use crate::print::{Level, PrintSettings};
use serde::{Deserialize, Serialize};

pub struct Printer {
    pub id: &'static str,
    pub name: &'static str,
    /// Bed width (X), depth and build height (mm).
    pub bed: [f32; 3],
    pub nozzle: f32,
    /// Hardened-steel nozzle: carbon-fibre filaments are fine.
    pub hardened: bool,
    /// Enclosed build chamber: ABS, ASA and nylon print without warping.
    pub enclosed: bool,
}

pub const CUSTOM: &str = "custom";
pub const DEFAULT_PRINTER: &str = "elegoo_centauri_carbon";
pub const DEFAULT_MATERIAL: &str = "pla";

pub const PRINTERS: [Printer; 5] = [
    Printer { id: "elegoo_centauri_carbon", name: "Elegoo Centauri Carbon", bed: [256.0, 256.0, 256.0], nozzle: 0.4, hardened: true, enclosed: true },
    Printer { id: "elegoo_centauri_carbon_2", name: "Elegoo Centauri Carbon 2", bed: [256.0, 256.0, 256.0], nozzle: 0.4, hardened: true, enclosed: true },
    Printer { id: "elegoo_centauri", name: "Elegoo Centauri", bed: [256.0, 256.0, 256.0], nozzle: 0.4, hardened: true, enclosed: true },
    Printer { id: "elegoo_centauri_2", name: "Elegoo Centauri 2", bed: [256.0, 256.0, 256.0], nozzle: 0.4, hardened: true, enclosed: true },
    Printer { id: "generic", name: "Generic 220 mm printer", bed: [220.0, 220.0, 250.0], nozzle: 0.4, hardened: false, enclosed: false },
];

pub struct Material {
    pub id: &'static str,
    pub name: &'static str,
    /// Steepest overhang without support, from vertical (degrees).
    pub overhang_deg: f32,
    /// Longest bridge without support (mm).
    pub bridge_max: f32,
    /// Thinnest reliable wall, in nozzle widths.
    pub walls: f32,
    /// Abrasive filament: needs a hardened nozzle.
    pub abrasive: bool,
    /// Warps in open air: an enclosed printer is recommended.
    pub warps: bool,
    /// Strain a snap-fit arm can take again and again without cracking (fraction).
    pub snap_strain: f64,
}

pub const MATERIALS: [Material; 7] = [
    Material { id: "pla", name: "PLA", overhang_deg: 45.0, bridge_max: 10.0, walls: 2.0, abrasive: false, warps: false, snap_strain: 0.015 },
    Material { id: "petg", name: "PETG", overhang_deg: 45.0, bridge_max: 8.0, walls: 2.0, abrasive: false, warps: false, snap_strain: 0.03 },
    Material { id: "abs", name: "ABS", overhang_deg: 45.0, bridge_max: 8.0, walls: 2.0, abrasive: false, warps: true, snap_strain: 0.025 },
    Material { id: "asa", name: "ASA", overhang_deg: 45.0, bridge_max: 8.0, walls: 2.0, abrasive: false, warps: true, snap_strain: 0.025 },
    Material { id: "tpu", name: "TPU (flexible)", overhang_deg: 35.0, bridge_max: 4.0, walls: 3.0, abrasive: false, warps: false, snap_strain: 0.15 },
    Material { id: "pet_cf", name: "PET-CF (carbon fibre)", overhang_deg: 45.0, bridge_max: 10.0, walls: 2.5, abrasive: true, warps: false, snap_strain: 0.012 },
    Material { id: "pa_cf", name: "PA-CF (nylon carbon fibre)", overhang_deg: 45.0, bridge_max: 8.0, walls: 2.5, abrasive: true, warps: true, snap_strain: 0.02 },
];

pub fn printer(id: &str) -> Option<&'static Printer> {
    PRINTERS.iter().find(|p| p.id == id)
}

pub fn material(id: &str) -> Option<&'static Material> {
    MATERIALS.iter().find(|m| m.id == id)
}

/// The printer's name, or "Custom" for hand-entered limits.
pub fn printer_name(id: &str) -> &'static str {
    printer(id).map_or("Custom", |p| p.name)
}

pub fn material_name(id: &str) -> &'static str {
    material(id).map_or("PLA", |m| m.name)
}

/// Sets the print limits from the chosen printer and material.
pub fn apply(s: &mut PrintSettings) {
    if let Some(p) = printer(&s.printer) {
        s.bed = p.bed;
        s.nozzle = p.nozzle;
    }
    let m = material(&s.material).unwrap_or(&MATERIALS[0]);
    s.overhang_deg = m.overhang_deg;
    s.bridge_max = m.bridge_max;
    s.min_wall = ((s.nozzle * m.walls) * 100.0).round() / 100.0;
}

/// Whether the printer can run the material well.
pub fn notes(s: &PrintSettings) -> Vec<(Level, String)> {
    let mut out = vec![];
    let Some(m) = material(&s.material) else { return out };
    let p = printer(&s.printer);
    if m.abrasive {
        match p {
            Some(p) if p.hardened => out.push((Level::Ok, format!("{} has a hardened-steel nozzle, so {} is fine.", p.name, m.name))),
            Some(p) => out.push((Level::Error, format!("{} is abrasive and wears out the brass nozzle of the {}; use a hardened nozzle.", m.name, p.name))),
            None => out.push((Level::Warn, format!("{} is abrasive: it needs a hardened-steel nozzle.", m.name))),
        }
    }
    if m.warps {
        match p {
            Some(p) if p.enclosed => out.push((Level::Ok, format!("The {} is enclosed, which keeps {} from warping; keep the lid and door shut.", p.name, m.name))),
            _ => out.push((Level::Warn, format!("{} warps in open air: an enclosed printer is recommended.", m.name))),
        }
    }
    out
}

/// How holes and pegs print on one printer with one material, measured with the fit coupon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fit {
    /// Added to the diameter of screw holes so that they come out at their true size (mm).
    pub hole_offset: f32,
    /// Gap between a printed peg and hole that gives a press fit (mm on the diameter).
    pub press: f32,
    /// Gap that gives a free sliding fit (mm on the diameter).
    pub slide: f32,
}

/// The key a fit is stored under in the settings.
pub fn fit_key(s: &PrintSettings) -> String {
    format!("{}/{}", s.printer, s.material)
}

/// The coupon's top row: holes for an M3 screw, designed at these diameters.
pub const SCREW_HOLES: [f64; 6] = [3.0, 3.1, 3.2, 3.3, 3.4, 3.5];
/// The coupon's bottom row: 5 mm holes with these gaps, for the coupon's 5 mm peg.
pub const PEG_GAPS: [f64; 6] = [-0.1, 0.0, 0.1, 0.2, 0.3, 0.4];
pub const PEG_D: f64 = 5.0;

/// Works out the fit from what you found on the printed coupon (hole numbers 1–6, counted from
/// the cut corner): the smallest top-row hole an M3 screw goes through, the bottom-row hole the
/// peg presses into, and the first one it slides in freely.
pub fn fit_from_coupon(screw_hole: usize, press_hole: usize, slide_hole: usize) -> Result<Fit, String> {
    let pick = |n: usize, what: &str| if (1..=6).contains(&n) { Ok(n - 1) } else { Err(format!("{what}: choose a hole from 1 to 6")) };
    let (a, b, c) = (pick(screw_hole, "screw")?, pick(press_hole, "press fit")?, pick(slide_hole, "sliding fit")?);
    if c < b {
        return Err("the sliding-fit hole must be the same as or after the press-fit hole".into());
    }
    let r = |v: f64| ((v * 100.0).round() / 100.0) as f32;
    // a 3.0 mm screw just passes a hole that prints at about 3.0 mm, so whatever the design
    // needed above 3.0 is what the printer takes off a hole's diameter
    Ok(Fit { hole_offset: r(SCREW_HOLES[a] - 3.0), press: r(PEG_GAPS[b]), slide: r(PEG_GAPS[c]) })
}

/// The design parameter that widens every screw hole in a design.
pub const HOLE_OFFSET_PARAM: &str = "hole_offset";
/// Design parameters with the press and sliding fits (gap on the diameter, mm), used by
/// print-in-place hinges, dovetails and dowel holes.
pub const PRESS_PARAM: &str = "fit_press";
pub const SLIDE_PARAM: &str = "fit_slide";
/// Fits used when a design has no fit parameters: typical for a 0.4 mm nozzle.
pub const DEFAULT_FIT: Fit = Fit { hole_offset: 0.0, press: 0.1, slide: 0.3 };

/// The fits a design uses: its fit parameters, or [`DEFAULT_FIT`].
pub fn design_fit(vars: &crate::expr::Vars) -> Fit {
    let get = |k: &str, d: f32| vars.get(k).map_or(d, |v| (*v as f32).clamp(-1.0, 1.0));
    Fit { hole_offset: get(HOLE_OFFSET_PARAM, 0.0), press: get(PRESS_PARAM, DEFAULT_FIT.press), slide: get(SLIDE_PARAM, DEFAULT_FIT.slide) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centauri_preset_sets_the_bed_and_material_limits() {
        let mut s = PrintSettings::default();
        assert_eq!(s.printer, DEFAULT_PRINTER);
        s.material = "pa_cf".into();
        apply(&mut s);
        assert_eq!(s.bed, [256.0; 3]);
        assert!((s.min_wall - 1.0).abs() < 1e-6, "2.5 nozzle widths of 0.4 mm");
        assert_eq!(s.bridge_max, 8.0);
        let n = notes(&s);
        assert!(n.iter().all(|(l, _)| *l == Level::Ok), "the Centauri runs PA-CF: {n:?}");
        s.printer = "generic".into();
        apply(&mut s);
        assert_eq!(s.bed, [220.0, 220.0, 250.0]);
        let n = notes(&s);
        assert!(n.iter().any(|(l, m)| *l == Level::Error && m.contains("hardened")), "{n:?}");
        assert!(n.iter().any(|(l, m)| *l == Level::Warn && m.contains("enclosed")), "{n:?}");
        s.material = "pla".into();
        assert!(notes(&s).is_empty());
        assert_eq!(printer_name("custom"), "Custom");
    }

    #[test]
    fn coupon_results_become_offsets() {
        let f = fit_from_coupon(3, 2, 4).unwrap();
        assert!((f.hole_offset - 0.2).abs() < 1e-6, "{f:?}");
        assert!((f.press - 0.0).abs() < 1e-6 && (f.slide - 0.2).abs() < 1e-6, "{f:?}");
        assert_eq!(fit_from_coupon(1, 1, 1).unwrap().hole_offset, 0.0);
        assert!(fit_from_coupon(0, 1, 1).is_err());
        assert!(fit_from_coupon(1, 4, 2).is_err(), "sliding fit tighter than the press fit");
    }
}
