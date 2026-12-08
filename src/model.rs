//! The design document: user parameters, a timeline of features, joints and body
//! appearance. Replaying the timeline (up to the rollback marker) produces bodies.

use crate::csg::{self, BoolOp};
use crate::expr::{self, Vars};
use crate::geo::Geo;
use crate::prims;
use crate::sketch::{self, PlaneKind, Profile, Sketch, SolveReport};
use crate::solid::{self, Placement};
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

pub const FORMAT_VERSION: u32 = 1;
pub type FeatureId = u64;
/// `feature id * 100 + n`: the n-th body a feature created.
pub type BodyId = u64;

pub fn body_id(f: FeatureId, n: u64) -> BodyId {
    f * 100 + n
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub expr: String,
    #[serde(default)]
    pub comment: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BodyOp {
    #[default]
    NewBody,
    Join,
    Cut,
    Intersect,
}

impl BodyOp {
    pub const ALL: [BodyOp; 4] = [BodyOp::NewBody, BodyOp::Join, BodyOp::Cut, BodyOp::Intersect];
    pub fn label(self) -> &'static str {
        match self {
            BodyOp::NewBody => "New body",
            BodyOp::Join => "Join",
            BodyOp::Cut => "Cut",
            BodyOp::Intersect => "Intersect",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Axis {
    X,
    #[default]
    Y,
    Z,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];
    pub fn vec(self) -> Vec3 {
        match self {
            Axis::X => Vec3::X,
            Axis::Y => Vec3::Y,
            Axis::Z => Vec3::Z,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Axis::X => "X",
            Axis::Y => "Y",
            Axis::Z => "Z",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ExtrudeDir {
    #[default]
    OneSide,
    Reversed,
    Symmetric,
}

impl ExtrudeDir {
    pub const ALL: [ExtrudeDir; 3] = [ExtrudeDir::OneSide, ExtrudeDir::Reversed, ExtrudeDir::Symmetric];
    pub fn label(self) -> &'static str {
        match self {
            ExtrudeDir::OneSide => "One side",
            ExtrudeDir::Reversed => "Reversed",
            ExtrudeDir::Symmetric => "Symmetric",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RevolveAxis {
    /// The sketch's horizontal axis through its origin.
    #[default]
    SketchU,
    /// The sketch's vertical axis through its origin.
    SketchV,
    /// A line of the sketch (usually a construction line).
    Line(usize),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PatternKind {
    /// Copies along an axis, `spacing` apart.
    Linear { axis: Axis, spacing: String },
    /// Copies around an axis through `center`, spread over `angle` degrees.
    Circular { axis: Axis, center: [String; 3], angle: String },
}

/// Everything a feature can be. Values are expressions (see `expr`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FeatureKind {
    Sketch(Sketch),
    Extrude {
        sketch: FeatureId,
        /// Profile numbers; None = the default (outer regions).
        #[serde(default)]
        profiles: Option<Vec<usize>>,
        distance: String,
        #[serde(default)]
        direction: ExtrudeDir,
        #[serde(default)]
        op: BodyOp,
        #[serde(default)]
        target: Option<BodyId>,
        #[serde(default, skip_serializing_if = "Edges::is_default")]
        edges: Edges,
    },
    Revolve {
        sketch: FeatureId,
        #[serde(default)]
        profiles: Option<Vec<usize>>,
        #[serde(default)]
        axis: RevolveAxis,
        angle: String,
        #[serde(default)]
        op: BodyOp,
        #[serde(default)]
        target: Option<BodyId>,
    },
    Box {
        size: [String; 3],
        position: [String; 3],
        #[serde(default)]
        op: BodyOp,
        #[serde(default)]
        target: Option<BodyId>,
        #[serde(default, skip_serializing_if = "Edges::is_default")]
        edges: Edges,
    },
    Cylinder { radius: String, height: String, #[serde(default)] axis: Axis, position: [String; 3], #[serde(default)] op: BodyOp, #[serde(default)] target: Option<BodyId> },
    Sphere { radius: String, position: [String; 3], #[serde(default)] op: BodyOp, #[serde(default)] target: Option<BodyId> },
    Torus { major: String, minor: String, #[serde(default)] axis: Axis, position: [String; 3], #[serde(default)] op: BodyOp, #[serde(default)] target: Option<BodyId> },
    Gear {
        module: String,
        teeth: String,
        thickness: String,
        bore: String,
        #[serde(default = "pressure20")]
        pressure: String,
        plane: PlaneKind,
        position: [String; 3],
        #[serde(default)]
        op: BodyOp,
        #[serde(default)]
        target: Option<BodyId>,
    },
    ServoMount { servo: String, thickness: String, margin: String, plane: PlaneKind, position: [String; 3], #[serde(default)] op: BodyOp, #[serde(default)] target: Option<BodyId> },
    RobotLink {
        length: String,
        width: String,
        thickness: String,
        hole: String,
        #[serde(default = "zero")]
        lightening: String,
        plane: PlaneKind,
        position: [String; 3],
        #[serde(default)]
        op: BodyOp,
        #[serde(default)]
        target: Option<BodyId>,
    },
    /// Moves (or copies) bodies: rotate about the axis through their centre, then translate.
    Move { bodies: Vec<BodyId>, translate: [String; 3], #[serde(default)] axis: Axis, #[serde(default = "zero")] angle: String, #[serde(default)] copy: bool },
    Pattern { body: BodyId, kind: PatternKind, count: String, #[serde(default)] join: bool },
    Mirror { body: BodyId, plane: PlaneKind, #[serde(default)] join: bool },
    Combine { target: BodyId, tools: Vec<BodyId>, op: BodyOp, #[serde(default)] keep_tools: bool },
    Import { path: String, #[serde(default = "one")] scale: String },
    /// A standard part: screw, nut, washer, standoff, bearing, shaft, servo or horn
    /// (see `hardware`). `length` is used by screws, standoffs and shafts.
    Hardware {
        part: String,
        size: String,
        #[serde(default = "zero")]
        length: String,
        plane: PlaneKind,
        position: [String; 3],
        #[serde(default)]
        op: BodyOp,
        #[serde(default)]
        target: Option<BodyId>,
    },
    /// A hole sized for a metric screw, cut down from the position into the body.
    ScrewHole {
        size: String,
        #[serde(default)]
        fit: crate::hardware::HoleFit,
        depth: String,
        plane: PlaneKind,
        position: [String; 3],
        #[serde(default)]
        target: Option<BodyId>,
    },
    /// Hollows a body to a wall thickness, optionally leaving its flat top or bottom open.
    Shell {
        target: BodyId,
        thickness: String,
        #[serde(default)]
        open_top: bool,
        #[serde(default)]
        open_bottom: bool,
    },
    /// A thin wall on the plane through the line start-end, filled across the plane from the
    /// line until it meets the body, then joined to it.
    Rib {
        start: [String; 3],
        end: [String; 3],
        plane: PlaneKind,
        thickness: String,
        #[serde(default)]
        flip: bool,
        #[serde(default)]
        target: Option<BodyId>,
    },
    /// A print-ready feature (see `printable`): an insert boss, nut pocket or snap-fit arm on
    /// the target body (the last one if None), a teardrop hole cut into it, or a print-in-place
    /// hinge as two new bodies. What size, length, width and undercut mean depends on the part.
    PrintFeature {
        part: crate::printable::PrintPart,
        size: String,
        length: String,
        #[serde(default = "zero")]
        width: String,
        #[serde(default = "zero")]
        undercut: String,
        plane: PlaneKind,
        position: [String; 3],
        #[serde(default)]
        flip: bool,
        #[serde(default)]
        target: Option<BodyId>,
    },
    /// Cuts a body across an axis at `at` (world mm; empty = the middle) into two pieces that
    /// replace it, with a joint on the cut faces (see `split`).
    Split {
        body: BodyId,
        axis: Axis,
        #[serde(default)]
        at: String,
        #[serde(default)]
        joint: crate::split::Joint,
        #[serde(default)]
        size: String,
    },
    /// A design from the part library, rebuilt with its own timeline. `values` overrides
    /// the part's parameters (expressions in this design); `only` keeps just those bodies.
    Component {
        part: String,
        design: Box<Document>,
        #[serde(default)]
        values: BTreeMap<String, String>,
        #[serde(default)]
        only: Vec<BodyId>,
        position: [String; 3],
    },
}

fn zero() -> String {
    "0".into()
}
fn one() -> String {
    "1".into()
}
fn pressure20() -> String {
    "20".into()
}

pub fn s(v: f64) -> String {
    expr::fmt(v)
}
pub fn s3(v: [f64; 3]) -> [String; 3] {
    v.map(s)
}

impl FeatureKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            FeatureKind::Sketch(_) => "Sketch",
            FeatureKind::Extrude { .. } => "Extrude",
            FeatureKind::Revolve { .. } => "Revolve",
            FeatureKind::Box { .. } => "Box",
            FeatureKind::Cylinder { .. } => "Cylinder",
            FeatureKind::Sphere { .. } => "Sphere",
            FeatureKind::Torus { .. } => "Torus",
            FeatureKind::Gear { .. } => "Gear",
            FeatureKind::ServoMount { .. } => "ServoMount",
            FeatureKind::RobotLink { .. } => "RobotLink",
            FeatureKind::Move { .. } => "Move",
            FeatureKind::Pattern { .. } => "Pattern",
            FeatureKind::Mirror { .. } => "Mirror",
            FeatureKind::Combine { .. } => "Combine",
            FeatureKind::Import { .. } => "Import",
            FeatureKind::Component { .. } => "Component",
            FeatureKind::Hardware { .. } => "Hardware",
            FeatureKind::ScrewHole { .. } => "ScrewHole",
            FeatureKind::Shell { .. } => "Shell",
            FeatureKind::Rib { .. } => "Rib",
            FeatureKind::PrintFeature { .. } => "PrintFeature",
            FeatureKind::Split { .. } => "Split",
        }
    }

    /// Bodies this feature reads (so deleting them can be refused / reported).
    pub fn body_refs(&self) -> Vec<BodyId> {
        match self {
            FeatureKind::Move { bodies, .. } => bodies.clone(),
            FeatureKind::Pattern { body, .. } | FeatureKind::Mirror { body, .. } => vec![*body],
            FeatureKind::Combine { target, tools, .. } => {
                let mut v = tools.clone();
                v.push(*target);
                v
            }
            FeatureKind::Extrude { target, .. }
            | FeatureKind::Revolve { target, .. }
            | FeatureKind::Box { target, .. }
            | FeatureKind::Cylinder { target, .. }
            | FeatureKind::Sphere { target, .. }
            | FeatureKind::Torus { target, .. }
            | FeatureKind::Gear { target, .. }
            | FeatureKind::ServoMount { target, .. }
            | FeatureKind::RobotLink { target, .. }
            | FeatureKind::Hardware { target, .. }
            | FeatureKind::ScrewHole { target, .. }
            | FeatureKind::Rib { target, .. }
            | FeatureKind::PrintFeature { target, .. } => target.iter().copied().collect(),
            FeatureKind::Shell { target, .. } => vec![*target],
            FeatureKind::Split { body, .. } => vec![*body],
            _ => vec![],
        }
    }

    pub fn sketch_ref(&self) -> Option<FeatureId> {
        match self {
            FeatureKind::Extrude { sketch, .. } | FeatureKind::Revolve { sketch, .. } => Some(*sketch),
            _ => None,
        }
    }
}

/// Rounded or bevelled edges of an extrude or a box.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edges {
    /// Size of the round (radius) or bevel on the profile corners: the edges that run
    /// along the extrude direction. "0" = sharp.
    pub corner: String,
    pub corner_chamfer: bool,
    /// Size of the round or bevel on the edges around the top and/or bottom face.
    pub edge: String,
    pub edge_chamfer: bool,
    pub top: bool,
    pub bottom: bool,
}

impl Default for Edges {
    fn default() -> Self {
        Edges { corner: "0".into(), corner_chamfer: false, edge: "0".into(), edge_chamfer: false, top: true, bottom: false }
    }
}

impl Edges {
    pub fn is_default(&self) -> bool {
        *self == Edges::default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Feature {
    pub id: FeatureId,
    pub name: String,
    #[serde(default)]
    pub suppressed: bool,
    pub kind: FeatureKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum JointKind {
    #[default]
    Revolute,
    Slider,
}

/// A motion link between two bodies: the child turns (revolute) or slides along the
/// axis through `origin`. Joints chain: a child moves with its parent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Joint {
    pub id: u64,
    pub name: String,
    pub kind: JointKind,
    /// None = fixed to the ground.
    pub parent: Option<BodyId>,
    pub child: BodyId,
    pub origin: [f64; 3],
    pub axis: Axis,
    /// Degrees (revolute) or mm (slider).
    pub value: f64,
    pub min: f64,
    pub max: f64,
}

impl Joint {
    pub fn local(&self) -> Mat4 {
        let o = Vec3::from(self.origin.map(|v| v as f32));
        match self.kind {
            JointKind::Revolute => Mat4::from_translation(o) * Mat4::from_quat(Quat::from_axis_angle(self.axis.vec(), (self.value as f32).to_radians())) * Mat4::from_translation(-o),
            JointKind::Slider => Mat4::from_translation(self.axis.vec() * self.value as f32),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Appearance {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub color: Option<[f32; 3]>,
    #[serde(default = "yes")]
    pub visible: bool,
    /// Material for mass properties: index into `MATERIALS`.
    #[serde(default)]
    pub material: usize,
}

fn yes() -> bool {
    true
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance { name: None, color: None, visible: true, material: 0 }
    }
}

/// (name, density g/cm^3)
pub const MATERIALS: [(&str, f64); 6] = [("PLA", 1.24), ("PETG", 1.27), ("ABS", 1.04), ("Nylon", 1.14), ("Aluminium 6061", 2.70), ("Steel", 7.85)];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub version: u32,
    #[serde(default)]
    pub params: Vec<Param>,
    pub features: Vec<Feature>,
    /// Rollback marker: only features before it are built (None = all).
    #[serde(default)]
    pub marker: Option<usize>,
    #[serde(default)]
    pub joints: Vec<Joint>,
    #[serde(default)]
    pub appearance: BTreeMap<BodyId, Appearance>,
    pub next_id: u64,
    /// Named snapshots of this design (each without its own versions).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<Version>,
    /// Keyframed joint values for the motion study.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub motion: Vec<crate::motion::Keyframe>,
}

/// A named snapshot of a design.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub name: String,
    /// Seconds since 1970 (UTC).
    pub time: u64,
    pub snapshot: Box<Document>,
}

impl Default for Document {
    fn default() -> Self {
        Document { version: FORMAT_VERSION, params: vec![], features: vec![], marker: None, joints: vec![], appearance: BTreeMap::new(), next_id: 1, versions: vec![], motion: vec![] }
    }
}

impl Document {
    pub fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Adds a feature after the rollback marker position (or at the end) and names it
    /// `<Type><n>`. Returns its id.
    pub fn add(&mut self, kind: FeatureKind) -> FeatureId {
        let id = self.new_id();
        let t = kind.type_name();
        let n = self.features.iter().filter(|f| f.kind.type_name() == t).count() + 1;
        let mut name = format!("{t}{n}");
        let mut k = n;
        while self.features.iter().any(|f| f.name == name) {
            k += 1;
            name = format!("{t}{k}");
        }
        let at = self.marker.unwrap_or(self.features.len()).min(self.features.len());
        self.features.insert(at, Feature { id, name, suppressed: false, kind });
        if let Some(m) = &mut self.marker {
            *m += 1;
        }
        id
    }

    pub fn index_of(&self, id: FeatureId) -> Option<usize> {
        self.features.iter().position(|f| f.id == id)
    }

    pub fn feature(&self, id: FeatureId) -> Option<&Feature> {
        self.features.iter().find(|f| f.id == id)
    }

    pub fn feature_mut(&mut self, id: FeatureId) -> Option<&mut Feature> {
        self.features.iter_mut().find(|f| f.id == id)
    }

    pub fn sketch_mut(&mut self, id: FeatureId) -> Option<&mut Sketch> {
        match &mut self.feature_mut(id)?.kind {
            FeatureKind::Sketch(s) => Some(s),
            _ => None,
        }
    }

    /// Features that use this one (a sketch's extrudes).
    pub fn dependents(&self, id: FeatureId) -> Vec<FeatureId> {
        self.features.iter().filter(|f| f.kind.sketch_ref() == Some(id)).map(|f| f.id).collect()
    }

    /// Deletes a feature and the features built from it; joints on bodies it made are removed.
    pub fn delete(&mut self, id: FeatureId) {
        let mut gone = vec![id];
        gone.extend(self.dependents(id));
        for g in &gone {
            if let Some(i) = self.index_of(*g) {
                self.features.remove(i);
                if let Some(m) = &mut self.marker {
                    if i < *m {
                        *m -= 1;
                    }
                }
            }
        }
        let made_by = |b: BodyId| gone.contains(&(b / 100));
        self.joints.retain(|j| !made_by(j.child) && !j.parent.is_some_and(made_by));
        self.appearance.retain(|b, _| !made_by(*b));
    }

    pub fn active_len(&self) -> usize {
        self.marker.unwrap_or(self.features.len()).min(self.features.len())
    }

    /// Evaluates the user parameters in order (later ones may use earlier ones).
    pub fn vars(&self) -> (Vars, Vec<String>) {
        let mut v = Vars::new();
        let mut errors = vec![];
        for p in &self.params {
            match expr::eval(&p.expr, &v) {
                Ok(x) => {
                    v.insert(p.name.clone(), x);
                }
                Err(e) => errors.push(format!("parameter {}: {e}", p.name)),
            }
        }
        (v, errors)
    }

    /// Saves the current state as a named version and returns its index.
    pub fn add_version(&mut self, name: &str, time: u64) -> usize {
        let mut snap = self.clone();
        snap.versions.clear();
        self.versions.push(Version { name: name.to_string(), time, snapshot: Box::new(snap) });
        self.versions.len() - 1
    }

    /// Replaces the design with version `i`, keeping the list of versions.
    pub fn restore_version(&mut self, i: usize) -> bool {
        let Some(v) = self.versions.get(i) else { return false };
        let snap = (*v.snapshot).clone();
        let versions = std::mem::take(&mut self.versions);
        *self = snap;
        self.versions = versions;
        true
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("document serialises")
    }

    pub fn from_json(text: &str) -> Result<Document, String> {
        let d: Document = serde_json::from_str(text).map_err(|e| format!("not a FormForge design: {e}"))?;
        if d.version > FORMAT_VERSION {
            return Err(format!("this design was saved by a newer FormForge (format {})", d.version));
        }
        Ok(d)
    }

    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        crate::io::write_atomic(path, self.to_json().as_bytes()).map_err(|e| format!("could not save {}: {e}", path.display()))
    }

    pub fn load(path: &std::path::Path) -> Result<Document, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("could not open {}: {e}", path.display()))?;
        Self::from_json(&text)
    }
}

// ---------------------------------------------------------------- replay

#[derive(Clone, Debug)]
pub struct Body {
    pub id: BodyId,
    pub name: String,
    pub geo: Arc<Geo>,
    pub color: [f32; 3],
    /// The feature that created it.
    pub from: FeatureId,
}

/// A sketch as it was solved during replay.
#[derive(Clone, Debug)]
pub struct SolvedSketch {
    pub sketch: Sketch,
    pub offset: f64,
    pub profiles: Vec<Profile>,
    #[allow(dead_code)] // kept for a future solver-status display
    pub report: SolveReport,
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub bodies: Vec<Body>,
    pub sketches: HashMap<FeatureId, Arc<SolvedSketch>>,
    pub errors: HashMap<FeatureId, String>,
    pub param_errors: Vec<String>,
    pub vars: Vars,
    /// Bought parts that features need but don't model as bodies (dowel pins, inserts, nuts).
    pub purchased: Vec<(FeatureId, crate::printable::Purchased)>,
    /// Pieces made by splits: (name of the whole body, piece number), so that splitting a piece
    /// again numbers on ("Arm 2" splits into "Arm 2" and "Arm 3").
    pieces: HashMap<BodyId, (String, usize)>,
    body_count: usize,
}

impl Model {
    pub fn body(&self, id: BodyId) -> Option<&Body> {
        self.bodies.iter().find(|b| b.id == id)
    }
}

pub const PALETTE: [[f32; 3]; 8] = [
    [0.72, 0.74, 0.78],
    [0.95, 0.55, 0.20],
    [0.30, 0.60, 0.90],
    [0.40, 0.75, 0.40],
    [0.85, 0.35, 0.40],
    [0.65, 0.50, 0.85],
    [0.95, 0.80, 0.30],
    [0.35, 0.75, 0.75],
];

/// Replays features with a cache: unchanged prefixes of the timeline are not rebuilt.
#[derive(Default)]
pub struct Replayer {
    cache: Vec<(u64, Arc<Model>)>,
}

fn hash_str(h: &mut std::collections::hash_map::DefaultHasher, s: &str) {
    s.hash(h);
}

impl Replayer {
    pub fn run(&mut self, doc: &Document) -> Arc<Model> {
        let (vars, param_errors) = doc.vars();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut keys: Vec<_> = vars.iter().map(|(k, v)| format!("{k}={v}")).collect();
        keys.sort();
        hash_str(&mut h, &keys.join(";"));
        let mut state = Arc::new(Model { vars: vars.clone(), param_errors, ..Default::default() });
        let n = doc.active_len();
        let mut new_cache = Vec::with_capacity(n);
        for (i, f) in doc.features[..n].iter().enumerate() {
            hash_str(&mut h, &serde_json::to_string(f).unwrap_or_default());
            // split pieces are named after the body they came from
            if let FeatureKind::Split { body, .. } = &f.kind {
                hash_str(&mut h, doc.appearance.get(body).and_then(|a| a.name.as_deref()).unwrap_or(""));
            }
            let key = h.finish();
            if let Some((k, m)) = self.cache.get(i) {
                if *k == key {
                    state = m.clone();
                    new_cache.push((key, state.clone()));
                    continue;
                }
            }
            let mut next = (*state).clone();
            if !f.suppressed {
                if let Err(e) = apply(&mut next, f, &doc.appearance) {
                    next.errors.insert(f.id, e);
                }
            }
            state = Arc::new(next);
            new_cache.push((key, state.clone()));
        }
        self.cache = new_cache;
        if n == 0 {
            return state;
        }
        // appearance changes must not need a rebuild: apply names and colours last
        let mut m = (*state).clone();
        for b in &mut m.bodies {
            if let Some(a) = doc.appearance.get(&b.id) {
                if let Some(nm) = &a.name {
                    b.name = nm.clone();
                }
                if let Some(c) = a.color {
                    if b.color != c {
                        b.color = c;
                        Arc::make_mut(&mut b.geo).set_color(c);
                    }
                }
            }
        }
        Arc::new(m)
    }
}

/// Builds the model from scratch (no cache).
pub fn replay(doc: &Document) -> Arc<Model> {
    Replayer::default().run(doc)
}

fn ev(m: &Model, e: &str, what: &str) -> Result<f64, String> {
    expr::eval(e, &m.vars).map_err(|err| format!("{what}: {err}"))
}

fn ev3(m: &Model, e: &[String; 3], what: &str) -> Result<Vec3, String> {
    Ok(Vec3::new(ev(m, &e[0], what)? as f32, ev(m, &e[1], what)? as f32, ev(m, &e[2], what)? as f32))
}

fn positive(v: f64, what: &str) -> Result<f64, String> {
    if v > 0.0 {
        Ok(v)
    } else {
        Err(format!("{what} must be more than 0"))
    }
}

fn new_body(m: &mut Model, f: &Feature, n: u64, geo: Geo) -> BodyId {
    m.body_count += 1;
    let id = body_id(f.id, n);
    let color = PALETTE[(m.body_count - 1) % PALETTE.len()];
    let mut geo = geo;
    geo.set_color(color);
    m.bodies.push(Body { id, name: format!("Body{}", m.body_count), geo: Arc::new(geo), color, from: f.id });
    id
}

fn overlaps(a: &Geo, b: &Geo) -> bool {
    match (a.bounds(), b.bounds()) {
        (Some((a0, a1)), Some((b0, b1))) => a0.cmple(b1).all() && b0.cmple(a1).all(),
        _ => false,
    }
}

fn boolean_into(m: &mut Model, target: BodyId, tool: &Geo, op: BoolOp) -> Result<(), String> {
    let i = m.bodies.iter().position(|b| b.id == target).ok_or("the target body no longer exists")?;
    let mut tool = tool.clone();
    tool.set_color(m.bodies[i].color);
    let g = csg::boolean(&m.bodies[i].geo, &tool, op)?;
    m.bodies[i].geo = Arc::new(g);
    Ok(())
}

/// Adds a tool solid to the model with a body operation.
fn combine_new(m: &mut Model, f: &Feature, geo: Geo, op: BodyOp, target: Option<BodyId>) -> Result<(), String> {
    if geo.prims.is_empty() {
        return Err("nothing to build".into());
    }
    let last = m.bodies.last().map(|b| b.id);
    match op {
        BodyOp::NewBody => {
            new_body(m, f, 0, geo);
        }
        BodyOp::Join => match target.or(last) {
            Some(t) => boolean_into(m, t, &geo, BoolOp::Union)?,
            None => {
                new_body(m, f, 0, geo);
            }
        },
        BodyOp::Intersect => boolean_into(m, target.or(last).ok_or("there is no body to intersect")?, &geo, BoolOp::Intersect)?,
        BodyOp::Cut => {
            let targets: Vec<BodyId> = match target {
                Some(t) => vec![t],
                None => m.bodies.iter().filter(|b| overlaps(&b.geo, &geo)).map(|b| b.id).collect(),
            };
            if targets.is_empty() {
                return Err("the cut does not touch any body".into());
            }
            for t in targets {
                boolean_into(m, t, &geo, BoolOp::Subtract)?;
            }
        }
    }
    Ok(())
}

/// The body a join went into: the target, or the last body.
fn built_target(m: &Model, target: Option<BodyId>) -> Option<BodyId> {
    target.filter(|t| m.body(*t).is_some()).or(m.bodies.last().map(|b| b.id))
}

/// A prism with the feature's rounded or bevelled edges.
fn edged_prism(m: &Model, p: &Profile, at: &Placement, w0: f64, w1: f64, e: &Edges) -> Result<Geo, String> {
    let r = ev(m, &e.corner, "corner size")?;
    let s = ev(m, &e.edge, "edge size")?;
    if r < 0.0 || s < 0.0 {
        return Err("edge sizes can't be negative".into());
    }
    let p = if r > 0.0 { solid::round_profile(p, r, e.corner_chamfer) } else { p.clone() };
    solid::prism_edged(&p, at, w0, w1, s, e.edge_chamfer, e.top, e.bottom)
}

fn chosen_profiles(ss: &SolvedSketch, sel: &Option<Vec<usize>>) -> Result<Vec<Profile>, String> {
    if ss.profiles.is_empty() {
        return Err("the sketch has no closed profile".into());
    }
    let idx = match sel {
        Some(v) => v.clone(),
        None => sketch::default_profiles(&ss.profiles),
    };
    let out: Vec<Profile> = idx.iter().filter_map(|&i| ss.profiles.get(i).cloned()).collect();
    if out.is_empty() {
        return Err("no profile selected".into());
    }
    Ok(out)
}

fn rotate_to_axis(axis: Axis) -> Mat4 {
    match axis {
        Axis::Y => Mat4::IDENTITY,
        Axis::X => Mat4::from_rotation_z(-std::f32::consts::FRAC_PI_2),
        Axis::Z => Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2),
    }
}

/// Solid built by a "plane + position + thickness" generator.
fn plate(p: &Profile, plane: PlaneKind, pos: Vec3, thickness: f64) -> Geo {
    let at = Placement::at(plane, pos.as_dvec3().to_array());
    solid::prism(p, &at, 0.0, thickness)
}

fn apply(m: &mut Model, f: &Feature, _app: &BTreeMap<BodyId, Appearance>) -> Result<(), String> {
    match &f.kind {
        FeatureKind::Sketch(sk) => {
            let mut sk = sk.clone();
            let report = sketch::solve(&mut sk, &m.vars, None);
            let offset = ev(m, &sk.offset, "plane offset")?;
            let profiles = sketch::profiles(&sk);
            let bad = if report.ok() {
                None
            } else if let Some(e) = report.errors.first() {
                Some(e.clone())
            } else {
                Some(format!("the constraints can't all be met (off by {:.3} mm)", report.error))
            };
            m.sketches.insert(f.id, Arc::new(SolvedSketch { sketch: sk, offset, profiles, report }));
            if let Some(e) = bad {
                return Err(e);
            }
        }
        FeatureKind::Extrude { sketch, profiles, distance, direction, op, target, edges } => {
            let ss = m.sketches.get(sketch).cloned().ok_or("its sketch is missing or after it in the timeline")?;
            let d = ev(m, distance, "distance")?;
            if d.abs() < 1e-9 {
                return Err("the distance is 0".into());
            }
            let (w0, w1) = match direction {
                ExtrudeDir::OneSide => (0.0, d),
                ExtrudeDir::Reversed => (-d, 0.0),
                ExtrudeDir::Symmetric => (-d / 2.0, d / 2.0),
            };
            let at = Placement::new(ss.sketch.plane, ss.offset);
            let mut geo = Geo::default();
            for p in chosen_profiles(&ss, profiles)? {
                geo.merge(&edged_prism(m, &p, &at, w0, w1, edges)?);
            }
            combine_new(m, f, geo, *op, *target)?;
        }
        FeatureKind::Revolve { sketch, profiles, axis, angle, op, target } => {
            let ss = m.sketches.get(sketch).cloned().ok_or("its sketch is missing or after it in the timeline")?;
            let a = ev(m, angle, "angle")?;
            let (ap, ad) = match axis {
                RevolveAxis::SketchU => ([0.0, 0.0], [1.0, 0.0]),
                RevolveAxis::SketchV => ([0.0, 0.0], [0.0, 1.0]),
                RevolveAxis::Line(i) => match ss.sketch.entities.get(*i) {
                    Some(sketch::Entity::Line { a, b, .. }) => {
                        let (pa, pb) = (ss.sketch.p(*a), ss.sketch.p(*b));
                        (pa, [pb[0] - pa[0], pb[1] - pa[1]])
                    }
                    _ => return Err("the revolve axis line is gone".into()),
                },
            };
            let at = Placement::new(ss.sketch.plane, ss.offset);
            let mut geo = Geo::default();
            for p in chosen_profiles(&ss, profiles)? {
                geo.merge(&solid::revolve(&p, &at, ap, ad, a)?);
            }
            combine_new(m, f, geo, *op, *target)?;
        }
        FeatureKind::Box { size, position, op, target, edges } => {
            let sz = ev3(m, size, "size")?;
            if sz.min_element() <= 0.0 {
                return Err("every box size must be more than 0".into());
            }
            let p = ev3(m, position, "position")?;
            let g = if edges.is_default() {
                prims::make_box(sz, p + Vec3::Y * sz.y / 2.0, 1)
            } else {
                // a rectangle on the top plane, pushed up by the height
                let (hx, hz) = (sz.x as f64 / 2.0, sz.z as f64 / 2.0);
                let rect = Profile { outer: vec![[-hx, -hz], [hx, -hz], [hx, hz], [-hx, hz]], holes: vec![], depth: 0 };
                edged_prism(m, &rect, &Placement::at(PlaneKind::XZ, p.as_dvec3().to_array()), 0.0, sz.y as f64, edges)?
            };
            combine_new(m, f, g, *op, *target)?;
        }
        FeatureKind::Cylinder { radius, height, axis, position, op, target } => {
            let r = positive(ev(m, radius, "radius")?, "the radius")? as f32;
            let h = positive(ev(m, height, "height")?, "the height")? as f32;
            let p = ev3(m, position, "position")?;
            let mut g = prims::make_tube(r, r, h, Vec3::Y * h / 2.0, 72, 1, true);
            g.transform(Mat4::from_translation(p) * rotate_to_axis(*axis));
            combine_new(m, f, g, *op, *target)?;
        }
        FeatureKind::Sphere { radius, position, op, target } => {
            let r = positive(ev(m, radius, "radius")?, "the radius")? as f32;
            let g = prims::make_sphere(r, ev3(m, position, "position")?, 24, 48);
            combine_new(m, f, g, *op, *target)?;
        }
        FeatureKind::Torus { major, minor, axis, position, op, target } => {
            let a = positive(ev(m, major, "major radius")?, "the major radius")? as f32;
            let b = positive(ev(m, minor, "minor radius")?, "the minor radius")? as f32;
            if b >= a {
                return Err("the minor radius must be smaller than the major radius".into());
            }
            let mut g = prims::make_torus(a, b, Vec3::ZERO, 24, 72);
            g.transform(Mat4::from_translation(ev3(m, position, "position")?) * rotate_to_axis(*axis));
            combine_new(m, f, g, *op, *target)?;
        }
        FeatureKind::Gear { module, teeth, thickness, bore, pressure, plane, position, op, target } => {
            let md = positive(ev(m, module, "module")?, "the module")?;
            let z = ev(m, teeth, "teeth")?.round();
            if !(6.0..=400.0).contains(&z) {
                return Err("teeth must be between 6 and 400".into());
            }
            let t = positive(ev(m, thickness, "thickness")?, "the thickness")?;
            let p = solid::gear_profile(md, z as usize, ev(m, pressure, "pressure angle")?, ev(m, bore, "bore")?.max(0.0))?;
            let g = plate(&p, *plane, ev3(m, position, "position")?, t);
            combine_new(m, f, g, *op, *target)?;
        }
        FeatureKind::ServoMount { servo, thickness, margin, plane, position, op, target } => {
            let spec = solid::servo_spec(servo).ok_or_else(|| format!("unknown servo '{servo}' (use {})", solid::SERVOS.join(", ")))?;
            let t = positive(ev(m, thickness, "thickness")?, "the thickness")?;
            let p = solid::servo_mount_profile(&spec, ev(m, margin, "margin")?.max(1.0), 0.4);
            let g = plate(&p, *plane, ev3(m, position, "position")?, t);
            combine_new(m, f, g, *op, *target)?;
        }
        FeatureKind::RobotLink { length, width, thickness, hole, lightening, plane, position, op, target } => {
            let t = positive(ev(m, thickness, "thickness")?, "the thickness")?;
            let n = ev(m, lightening, "lightening holes")?.round().clamp(0.0, 20.0) as usize;
            let p = solid::robot_link_profile(ev(m, length, "length")?, ev(m, width, "width")?, ev(m, hole, "hole")?.max(0.0), n)?;
            let g = plate(&p, *plane, ev3(m, position, "position")?, t);
            combine_new(m, f, g, *op, *target)?;
        }
        FeatureKind::Move { bodies, translate, axis, angle, copy } => {
            let tr = ev3(m, translate, "move")?;
            let ang = ev(m, angle, "angle")? as f32;
            let ids: Vec<BodyId> = if bodies.is_empty() { m.bodies.last().map(|b| vec![b.id]).unwrap_or_default() } else { bodies.clone() };
            if ids.is_empty() {
                return Err("there is no body to move".into());
            }
            let mut all = Geo::default();
            for id in &ids {
                all.merge(&m.body(*id).ok_or("a body to move no longer exists")?.geo);
            }
            let (mn, mx) = all.bounds().unwrap_or((Vec3::ZERO, Vec3::ZERO));
            let c = (mn + mx) * 0.5;
            let xf = Mat4::from_translation(tr + c) * Mat4::from_axis_angle(axis.vec(), ang.to_radians()) * Mat4::from_translation(-c);
            for (k, id) in ids.iter().enumerate() {
                let b = m.body(*id).unwrap().clone();
                let mut g = (*b.geo).clone();
                g.transform(xf);
                if *copy {
                    new_body(m, f, k as u64, g);
                } else {
                    let i = m.bodies.iter().position(|x| x.id == *id).unwrap();
                    m.bodies[i].geo = Arc::new(g);
                }
            }
        }
        FeatureKind::Pattern { body, kind, count, join } => {
            let n = ev(m, count, "count")?.round();
            if !(2.0..=200.0).contains(&n) {
                return Err("the count must be between 2 and 200".into());
            }
            let src = m.body(*body).ok_or("the body to pattern no longer exists")?.clone();
            let mut copies = vec![];
            for k in 1..n as usize {
                let xf = match kind {
                    PatternKind::Linear { axis, spacing } => Mat4::from_translation(axis.vec() * (ev(m, spacing, "spacing")? as f32 * k as f32)),
                    PatternKind::Circular { axis, center, angle } => {
                        let total = ev(m, angle, "angle")?;
                        let step = if (total.abs() - 360.0).abs() < 1e-6 { total / n } else { total / (n - 1.0) };
                        let c = ev3(m, center, "centre")?;
                        Mat4::from_translation(c) * Mat4::from_axis_angle(axis.vec(), (step * k as f64).to_radians() as f32) * Mat4::from_translation(-c)
                    }
                };
                let mut g = (*src.geo).clone();
                g.transform(xf);
                copies.push(g);
            }
            if *join {
                for g in copies {
                    boolean_into(m, *body, &g, BoolOp::Union)?;
                }
            } else {
                for (k, g) in copies.into_iter().enumerate() {
                    new_body(m, f, k as u64, g);
                }
            }
        }
        FeatureKind::Mirror { body, plane, join } => {
            let src = m.body(*body).ok_or("the body to mirror no longer exists")?.clone();
            let n = Vec3::from(plane.frame().2.map(|v| v as f32));
            let refl = Mat4::from_cols((Vec3::X - 2.0 * n * n.x).extend(0.0), (Vec3::Y - 2.0 * n * n.y).extend(0.0), (Vec3::Z - 2.0 * n * n.z).extend(0.0), glam::Vec4::W);
            let mut g = (*src.geo).clone();
            g.transform(refl);
            if g.volume() < 0.0 {
                g.reverse();
            }
            if *join {
                boolean_into(m, *body, &g, BoolOp::Union)?;
            } else {
                new_body(m, f, 0, g);
            }
        }
        FeatureKind::Combine { target, tools, op, keep_tools } => {
            if tools.is_empty() {
                return Err("pick at least one tool body".into());
            }
            let bop = match op {
                BodyOp::Join | BodyOp::NewBody => BoolOp::Union,
                BodyOp::Cut => BoolOp::Subtract,
                BodyOp::Intersect => BoolOp::Intersect,
            };
            for t in tools {
                if t == target {
                    return Err("a body can't be combined with itself".into());
                }
                let g = m.body(*t).ok_or("a tool body no longer exists")?.geo.clone();
                boolean_into(m, *target, &g, bop)?;
            }
            if !keep_tools {
                m.bodies.retain(|b| !tools.contains(&b.id));
            }
        }
        FeatureKind::Import { path, scale } => {
            let sc = positive(ev(m, scale, "scale")?, "the scale")? as f32;
            let mut g = crate::io::load_geometry(std::path::Path::new(path))?;
            g.transform(Mat4::from_scale(Vec3::splat(sc)));
            new_body(m, f, 0, g);
        }
        FeatureKind::Hardware { part, size, length, plane, position, op, target } => {
            let l = ev(m, length, "length")?;
            let o = ev3(m, position, "position")?.as_dvec3().to_array();
            let g = crate::hardware::build(part, size, l, *plane, o)?;
            combine_new(m, f, g, *op, *target)?;
        }
        FeatureKind::ScrewHole { size, fit, depth, plane, position, target } => {
            let d = ev(m, depth, "depth")?;
            let o = ev3(m, position, "position")?.as_dvec3().to_array();
            // a design parameter called hole_offset (set from the fit calibration) widens every screw hole
            let extra = m.vars.get(crate::printer::HOLE_OFFSET_PARAM).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
            let g = crate::hardware::hole_tool(size, *fit, d, *plane, o, extra)?;
            combine_new(m, f, g, BodyOp::Cut, *target)?;
        }
        FeatureKind::Shell { target, thickness, open_top, open_bottom } => {
            let t = ev(m, thickness, "thickness")?;
            let body = m.body(*target).ok_or("the body to shell no longer exists")?;
            let tool = crate::shell::shell_tool(&body.geo, t, *open_top, *open_bottom)?;
            boolean_into(m, *target, &tool, BoolOp::Subtract)?;
        }
        FeatureKind::Rib { start, end, plane, thickness, flip, target } => {
            let a = ev3(m, start, "start")?.as_dvec3();
            let e = ev3(m, end, "end")?.as_dvec3();
            let t = ev(m, thickness, "thickness")?;
            // the body it meets: the target, or every body merged
            let mut against = Geo::default();
            match target {
                Some(id) => against.merge(&m.body(*id).ok_or("the rib's body no longer exists")?.geo),
                None => {
                    for b in &m.bodies {
                        against.merge(&b.geo);
                    }
                }
            }
            if against.prims.is_empty() {
                return Err("a rib needs a body to stand on".into());
            }
            let g = crate::shell::rib_tool(&against, a, e, *plane, t, *flip)?;
            let into = target.or(m.bodies.last().map(|b| b.id));
            combine_new(m, f, g, BodyOp::Join, *target)?;
            // where the rib's end lands on a face the union can leave two copies of a point a
            // fraction of a micron apart, and a sliver hole between them: merge them
            if let Some(b) = into.and_then(|id| m.bodies.iter_mut().find(|b| b.id == id)) {
                if !b.geo.is_closed_manifold() {
                    let mut g = (*b.geo).clone();
                    g.fuse(1e-3);
                    if g.is_closed_manifold() {
                        b.geo = Arc::new(g);
                    }
                }
            }
        }
        FeatureKind::PrintFeature { part, size, length, width, undercut, plane, position, flip, target } => {
            let spec = crate::printable::Spec {
                part: *part,
                size,
                length: ev(m, length, "length")?,
                width: ev(m, width, "width")?,
                undercut: ev(m, undercut, "undercut")?,
                plane: *plane,
                origin: ev3(m, position, "position")?.as_dvec3().to_array(),
                flip: *flip,
                fit: crate::printer::design_fit(&m.vars),
            };
            let built = crate::printable::build(&spec)?;
            if let Some(g) = built.join {
                combine_new(m, f, g, BodyOp::Join, *target)?;
            }
            if let Some(g) = built.cut {
                match (built_target(m, *target), part) {
                    // a boss's hole goes into the body it was joined to
                    (Some(t), crate::printable::PrintPart::InsertBoss) => boolean_into(m, t, &g, BoolOp::Subtract)?,
                    _ => combine_new(m, f, g, BodyOp::Cut, *target)?,
                }
            }
            for (k, (name, g)) in built.bodies.into_iter().enumerate() {
                let id = new_body(m, f, k as u64, g);
                if let Some(b) = m.bodies.iter_mut().find(|b| b.id == id) {
                    b.name = name;
                }
            }
            m.purchased.extend(built.hardware.into_iter().map(|h| (f.id, h)));
        }
        FeatureKind::Split { body, axis, at, joint, size } => {
            let b = m.body(*body).ok_or("the body to split no longer exists")?.clone();
            let at = if at.trim().is_empty() { crate::split::middle(&b.geo, *axis).ok_or("the body is empty")? } else { ev(m, at, "cut position")? };
            let size = if size.trim().is_empty() { joint.default_size() } else { size.as_str() };
            let p = crate::split::split(&b.geo, *axis, at, *joint, size, crate::printer::design_fit(&m.vars))?;
            let (name, n) = match _app.get(body).and_then(|a| a.name.clone()) {
                Some(renamed) => (renamed, 1),
                None => m.pieces.get(body).cloned().unwrap_or_else(|| (b.name.clone(), 1)),
            };
            m.bodies.retain(|x| x.id != *body);
            for (k, g) in [p.a, p.b].into_iter().enumerate() {
                let id = new_body(m, f, k as u64, g);
                m.pieces.insert(id, (name.clone(), n + k));
                if let Some(nb) = m.bodies.iter_mut().find(|x| x.id == id) {
                    nb.name = format!("{name} {}", n + k);
                    if k == 0 {
                        nb.color = b.color;
                        Arc::make_mut(&mut nb.geo).set_color(b.color);
                    }
                }
            }
            m.purchased.extend(p.hardware.into_iter().map(|h| (f.id, h)));
        }
        FeatureKind::Component { part, design, values, only, position } => {
            let mut d = (**design).clone();
            d.versions.clear();
            // an override may use this design's parameters and the part's earlier ones;
            // a value left at the part's own expression keeps its meaning inside the part
            let mut scope = m.vars.clone();
            for p in &mut d.params {
                let v = match values.get(&p.name).filter(|e| **e != p.expr) {
                    Some(e) => {
                        let x = expr::eval(e, &scope).map_err(|err| format!("{part} {}: {err}", p.name))?;
                        p.expr = s(x);
                        Some(x)
                    }
                    None => expr::eval(&p.expr, &scope).ok(),
                };
                if let Some(x) = v {
                    scope.insert(p.name.clone(), x);
                }
            }
            let sub = replay(&d);
            if let Some(e) = sub.param_errors.first() {
                return Err(format!("{part}: {e}"));
            }
            if let Some((name, e)) = d.features.iter().find_map(|x| sub.errors.get(&x.id).map(|e| (&x.name, e))) {
                return Err(format!("{part} / {name}: {e}"));
            }
            let pose = pose(&d);
            let off = Mat4::from_translation(ev3(m, position, "position")?);
            let mut k = 0;
            for b in &sub.bodies {
                if (!only.is_empty() && !only.contains(&b.id)) || d.appearance.get(&b.id).is_some_and(|a| !a.visible) {
                    continue;
                }
                if k >= 99 {
                    return Err("a component can hold at most 99 bodies".into());
                }
                let mut g = (*b.geo).clone();
                g.transform(off * pose.get(&b.id).copied().unwrap_or(Mat4::IDENTITY));
                let id = new_body(m, f, k, g);
                let nb = m.bodies.iter_mut().find(|x| x.id == id).expect("just added");
                nb.name = format!("{part} {}", b.name);
                nb.color = b.color;
                Arc::make_mut(&mut nb.geo).set_color(b.color);
                k += 1;
            }
            if k == 0 {
                return Err(format!("{part} has no bodies to insert"));
            }
        }
    }
    Ok(())
}

/// What changed from `old` to `new`, one line each (for the versions window).
pub fn compare(old: &Document, new: &Document) -> Vec<String> {
    let mut out = vec![];
    for p in &new.params {
        match old.params.iter().find(|q| q.name == p.name) {
            None => out.push(format!("Added parameter {} = {}", p.name, p.expr)),
            Some(q) if q.expr != p.expr => out.push(format!("Parameter {}: {} -> {}", p.name, q.expr, p.expr)),
            _ => {}
        }
    }
    for q in &old.params {
        if !new.params.iter().any(|p| p.name == q.name) {
            out.push(format!("Removed parameter {}", q.name));
        }
    }
    for f in &new.features {
        match old.feature(f.id) {
            None => out.push(format!("Added {} ({})", f.name, f.kind.type_name())),
            Some(g) if g != f => {
                if g.name != f.name {
                    out.push(format!("Renamed {} to {}", g.name, f.name));
                }
                if g.kind != f.kind || g.suppressed != f.suppressed {
                    out.push(format!("Changed {}", f.name));
                }
            }
            _ => {}
        }
    }
    for g in &old.features {
        if new.feature(g.id).is_none() {
            out.push(format!("Deleted {}", g.name));
        }
    }
    for j in &new.joints {
        match old.joints.iter().find(|k| k.id == j.id) {
            None => out.push(format!("Added joint {}", j.name)),
            Some(k) if k != j => out.push(format!("Changed joint {}", j.name)),
            _ => {}
        }
    }
    for k in &old.joints {
        if !new.joints.iter().any(|j| j.id == k.id) {
            out.push(format!("Deleted joint {}", k.name));
        }
    }
    if old.appearance != new.appearance {
        out.push("Changed body names, colours, visibility or materials".into());
    }
    if old.marker != new.marker {
        out.push("Moved the rollback marker".into());
    }
    if out.is_empty() {
        out.push("No differences.".into());
    }
    out
}

/// World transform of every jointed body (bodies without joints stay put).
pub fn pose(doc: &Document) -> HashMap<BodyId, Mat4> {
    let mut out: HashMap<BodyId, Mat4> = HashMap::new();
    fn world(doc: &Document, b: BodyId, out: &mut HashMap<BodyId, Mat4>, depth: usize) -> Mat4 {
        if let Some(m) = out.get(&b) {
            return *m;
        }
        let Some(j) = doc.joints.iter().find(|j| j.child == b) else { return Mat4::IDENTITY };
        if depth > 64 {
            return Mat4::IDENTITY; // a loop of joints
        }
        let parent = j.parent.map(|p| world(doc, p, out, depth + 1)).unwrap_or(Mat4::IDENTITY);
        let m = parent * j.local();
        out.insert(b, m);
        m
    }
    for j in &doc.joints {
        world(doc, j.child, &mut out, 0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sketch::Constraint;

    fn plate_doc() -> (Document, FeatureId) {
        let mut d = Document::default();
        d.params.push(Param { name: "w".into(), expr: "40".into(), comment: String::new() });
        d.params.push(Param { name: "t".into(), expr: "w / 10".into(), comment: String::new() });
        let mut sk = Sketch::new(PlaneKind::XZ);
        let l = sk.add_rect([0.0, 0.0], [30.0, 20.0]);
        sk.constraints.push(Constraint::Coincident { a: 0, b: 1 });
        sk.constraints.push(Constraint::Length { line: l[0], value: "w".into() });
        sk.constraints.push(Constraint::Length { line: l[1], value: "20".into() });
        let s = d.add(FeatureKind::Sketch(sk));
        d.add(FeatureKind::Extrude { sketch: s, profiles: None, distance: "t".into(), direction: ExtrudeDir::OneSide, op: BodyOp::NewBody, target: None, edges: Default::default() });
        (d, s)
    }

    #[test]
    fn parametric_plate() {
        let (mut d, _) = plate_doc();
        let m = replay(&d);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(m.bodies.len(), 1);
        assert!((m.bodies[0].geo.volume() - 40.0 * 20.0 * 4.0).abs() < 1e-2);
        // change a parameter: the plate follows
        d.params[0].expr = "60".into();
        let m = replay(&d);
        assert!((m.bodies[0].geo.volume() - 60.0 * 20.0 * 6.0).abs() < 1e-2);
        assert_eq!(d.features[0].name, "Sketch1");
        assert_eq!(d.features[1].name, "Extrude1");
    }

    #[test]
    fn cut_a_hole_and_join_a_boss() {
        let (mut d, _) = plate_doc();
        d.add(FeatureKind::Cylinder { radius: "3".into(), height: "10".into(), axis: Axis::Y, position: s3([20.0, -2.0, -10.0]), op: BodyOp::Cut, target: None });
        d.add(FeatureKind::Box { size: s3([5.0, 5.0, 5.0]), position: s3([5.0, 3.0, -5.0]), op: BodyOp::Join, target: None, edges: Default::default() });
        let m = replay(&d);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(m.bodies.len(), 1);
        let g = &m.bodies[0].geo;
        assert!(g.is_closed_manifold());
        let hole = std::f32::consts::PI * 9.0 * 4.0;
        // the boss sinks 1 mm into the plate
        let expect = 3200.0 - hole + 100.0;
        assert!((g.volume() - expect).abs() < 3.0, "{} vs {expect}", g.volume());
    }

    #[test]
    fn rollback_marker_and_suppress() {
        let (mut d, _) = plate_doc();
        d.add(FeatureKind::Box { size: s3([5.0, 5.0, 5.0]), position: s3([100.0, 0.0, 0.0]), op: BodyOp::NewBody, target: None, edges: Default::default() });
        assert_eq!(replay(&d).bodies.len(), 2);
        d.marker = Some(2);
        assert_eq!(replay(&d).bodies.len(), 1);
        // features added while rolled back go at the marker
        let id = d.add(FeatureKind::Sphere { radius: "2".into(), position: s3([0.0, 50.0, 0.0]), op: BodyOp::NewBody, target: None });
        assert_eq!(d.index_of(id), Some(2));
        assert_eq!(d.marker, Some(3));
        d.marker = None;
        d.features[3].suppressed = true;
        assert_eq!(replay(&d).bodies.len(), 2);
    }

    #[test]
    fn errors_stay_on_their_feature() {
        let (mut d, _) = plate_doc();
        let bad = d.add(FeatureKind::Box { size: [s(5.0), "oops".into(), s(5.0)], position: s3([0.0; 3]), op: BodyOp::NewBody, target: None, edges: Default::default() });
        let good = d.add(FeatureKind::Sphere { radius: "2".into(), position: s3([0.0, 50.0, 0.0]), op: BodyOp::NewBody, target: None });
        let m = replay(&d);
        assert!(m.errors[&bad].contains("oops"));
        assert!(!m.errors.contains_key(&good));
        assert_eq!(m.bodies.len(), 2);
    }

    #[test]
    fn deleting_a_sketch_deletes_its_extrude() {
        let (mut d, s) = plate_doc();
        d.delete(s);
        assert!(d.features.is_empty());
    }

    #[test]
    fn pattern_mirror_move_and_combine() {
        let mut d = Document::default();
        let b = d.add(FeatureKind::Box { size: s3([2.0, 2.0, 2.0]), position: s3([5.0, 0.0, 0.0]), op: BodyOp::NewBody, target: None, edges: Default::default() });
        let bid = body_id(b, 0);
        d.add(FeatureKind::Pattern { body: bid, kind: PatternKind::Circular { axis: Axis::Y, center: s3([0.0; 3]), angle: "360".into() }, count: "4".into(), join: false });
        let m = replay(&d);
        assert_eq!(m.bodies.len(), 4);
        let (mn, _) = m.bodies[2].geo.bounds().unwrap();
        assert!(mn.x < -5.0, "the third copy is opposite: {mn}");
        d.add(FeatureKind::Mirror { body: bid, plane: PlaneKind::XY, join: false });
        d.add(FeatureKind::Move { bodies: vec![bid], translate: s3([0.0, 10.0, 0.0]), axis: Axis::Y, angle: "0".into(), copy: false });
        let m = replay(&d);
        assert_eq!(m.bodies.len(), 5);
        assert!(m.bodies.iter().all(|b| b.geo.volume() > 7.9));
        assert!((m.body(bid).unwrap().geo.bounds().unwrap().0.y - 10.0).abs() < 1e-4);
        let tools: Vec<BodyId> = m.bodies.iter().map(|b| b.id).filter(|&i| i != bid).collect();
        d.add(FeatureKind::Combine { target: tools[0], tools: tools[1..].to_vec(), op: BodyOp::Join, keep_tools: false });
        let m = replay(&d);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(m.bodies.len(), 2);
    }

    #[test]
    fn revolve_and_robot_parts() {
        let mut d = Document::default();
        let mut sk = Sketch::new(PlaneKind::XY);
        sk.add_rect([0.0, 3.0], [10.0, 6.0]);
        let s = d.add(FeatureKind::Sketch(sk));
        d.add(FeatureKind::Revolve { sketch: s, profiles: None, axis: RevolveAxis::SketchU, angle: "360".into(), op: BodyOp::NewBody, target: None });
        d.add(FeatureKind::Gear { module: "1.5".into(), teeth: "18".into(), thickness: "6".into(), bore: "5".into(), pressure: "20".into(), plane: PlaneKind::XZ, position: s3([50.0, 0.0, 0.0]), op: BodyOp::NewBody, target: None });
        d.add(FeatureKind::ServoMount { servo: "SG90".into(), thickness: "3".into(), margin: "4".into(), plane: PlaneKind::XZ, position: s3([0.0, 0.0, 50.0]), op: BodyOp::NewBody, target: None });
        d.add(FeatureKind::RobotLink { length: "80".into(), width: "20".into(), thickness: "4".into(), hole: "5".into(), lightening: "2".into(), plane: PlaneKind::XY, position: s3([0.0, 40.0, 0.0]), op: BodyOp::NewBody, target: None });
        let m = replay(&d);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(m.bodies.len(), 4);
        for b in &m.bodies {
            assert!(b.geo.is_closed_manifold(), "{} is not watertight", b.name);
            assert!(b.geo.volume() > 0.0);
        }
        d.add(FeatureKind::ServoMount { servo: "XYZ".into(), thickness: "3".into(), margin: "4".into(), plane: PlaneKind::XZ, position: s3([0.0; 3]), op: BodyOp::NewBody, target: None });
        assert!(replay(&d).errors.values().any(|e| e.contains("unknown servo")));
    }

    #[test]
    fn replay_cache_reuses_unchanged_prefix() {
        let (mut d, _) = plate_doc();
        d.add(FeatureKind::Sphere { radius: "2".into(), position: s3([0.0, 50.0, 0.0]), op: BodyOp::NewBody, target: None });
        let mut r = Replayer::default();
        let a = r.run(&d);
        let b = r.run(&d);
        assert!(Arc::ptr_eq(&a.bodies[0].geo, &b.bodies[0].geo));
        d.features[2].name = "Ball".into();
        let c = r.run(&d);
        assert!(Arc::ptr_eq(&a.bodies[0].geo, &c.bodies[0].geo), "the plate is not rebuilt");
        // appearance: no rebuild, but the colour shows
        d.appearance.insert(c.bodies[0].id, Appearance { color: Some([1.0, 0.0, 0.0]), ..Default::default() });
        let e = r.run(&d);
        assert_eq!(e.bodies[0].color, [1.0, 0.0, 0.0]);
        // the rendered polygons take the colour too
        assert!(e.bodies[0].geo.prims.iter().all(|p| p.color == [1.0, 0.0, 0.0]));
    }

    #[test]
    fn joints_chain_transforms() {
        let mut d = Document::default();
        d.joints.push(Joint { id: 1, name: "shoulder".into(), kind: JointKind::Revolute, parent: None, child: 100, origin: [0.0, 0.0, 0.0], axis: Axis::Z, value: 90.0, min: -180.0, max: 180.0 });
        d.joints.push(Joint { id: 2, name: "slide".into(), kind: JointKind::Slider, parent: Some(100), child: 200, origin: [0.0; 3], axis: Axis::X, value: 5.0, min: 0.0, max: 10.0 });
        let p = pose(&d);
        let tip = p[&200].transform_point3(Vec3::new(10.0, 0.0, 0.0));
        // slide +5 in x, then the parent turns 90 degrees about z: (15,0) -> (0,15)
        assert!((tip - Vec3::new(0.0, 15.0, 0.0)).length() < 1e-4, "{tip}");
    }

    #[test]
    fn json_roundtrip() {
        let (mut d, _) = plate_doc();
        d.joints.push(Joint { id: 9, name: "j".into(), kind: JointKind::Revolute, parent: None, child: 201, origin: [1.0, 2.0, 3.0], axis: Axis::Y, value: 0.0, min: -90.0, max: 90.0 });
        d.appearance.insert(201, Appearance { name: Some("Base".into()), ..Default::default() });
        let back = Document::from_json(&d.to_json()).unwrap();
        assert_eq!(back, d);
        assert!(Document::from_json("{}").is_err());
        let mut newer = d.clone();
        newer.version = 99;
        assert!(Document::from_json(&newer.to_json()).unwrap_err().contains("newer"));
    }

    #[test]
    fn split_and_print_features_replay_with_their_hardware() {
        use crate::printable::PrintPart;
        use crate::split::Joint;
        let mut d = Document::default();
        let bar = d.add(FeatureKind::Box { size: s3([400.0, 20.0, 30.0]), position: s3([0.0; 3]), op: BodyOp::NewBody, target: None, edges: Default::default() });
        let pf = |part: PrintPart, pos: [f64; 3], target: Option<BodyId>| {
            let v = part.defaults();
            FeatureKind::PrintFeature { part, size: v[0].into(), length: v[1].into(), width: v[2].into(), undercut: v[3].into(), plane: part.default_plane(), position: s3(pos), flip: false, target }
        };
        d.add(pf(PrintPart::InsertBoss, [100.0, 20.0, 0.0], Some(body_id(bar, 0))));
        d.add(pf(PrintPart::NutPocket, [-100.0, 20.0, 0.0], Some(body_id(bar, 0))));
        let c1 = d.add(FeatureKind::Split { body: body_id(bar, 0), axis: Axis::X, at: "-70".into(), joint: Joint::Dowels, size: "4".into() });
        d.add(FeatureKind::Split { body: body_id(c1, 1), axis: Axis::X, at: "70".into(), joint: Joint::Dovetail, size: String::new() });
        d.add(pf(PrintPart::Hinge, [0.0, 0.0, 80.0], None));
        let m = replay(&d);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        let names: Vec<&str> = m.bodies.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["Body1 1", "Body1 2", "Body1 3", "Hinge leaf A", "Hinge leaf B"]);
        for b in &m.bodies {
            assert!(b.geo.is_closed_manifold(), "{} is not closed", b.name);
            let (lo, hi) = b.geo.bounds().unwrap();
            assert!(hi.x - lo.x < 246.0, "{} is {} mm long", b.name, hi.x - lo.x);
        }
        let rows = crate::bom::bom(&d, &m);
        let qty = |n: &str| rows.iter().find(|r| r.name == n).map_or(0, |r| r.qty);
        assert_eq!(qty("4 x 12 mm dowel pin"), 2);
        assert_eq!(qty("M3 heat-set insert"), 1);
        assert_eq!(qty("M3 hex nut"), 1);
        // the hinge's two leaves go onto the plate as one part
        let parts: Vec<String> = crate::print::bodies(&d, &m, None).into_iter().map(|b| b.name).collect();
        assert_eq!(parts, ["Body1 1", "Body1 2", "Body1 3", "PrintFeature3"]);
    }
}
