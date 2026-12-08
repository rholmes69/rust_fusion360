//! The AI Copilot's command language: what the model may answer, how it is parsed
//! (leniently, for small local models), and how each command edits the design timeline.
//!
//! The model answers ONE JSON object: `{"reply": "...", "commands": [{"action": ...}, ...]}`.

use crate::model::{self, Appearance, Axis, BodyId, BodyOp, Document, ExtrudeDir, FeatureId, FeatureKind, Joint, JointKind, Model, Param, PatternKind, MATERIALS};
use crate::sketch::{Constraint, PlaneKind, Sketch};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub const ACTIONS: &[&str] = &[
    "add",
    "plate",
    "edit",
    "set_parameter",
    "delete",
    "rename",
    "set_color",
    "set_material",
    "fillet",
    "chamfer",
    "hide",
    "show",
    "suppress",
    "add_joint",
    "set_joint",
    "load_sample",
    "clear",
    "frame",
    "undo",
    "redo",
    "chat",
];

/// Feature types for "add".
pub const TYPES: &[&str] = &["Box", "Cylinder", "Hole", "ScrewHole", "Sphere", "Torus", "Gear", "ServoMount", "RobotLink", "Hardware", "Shell", "Rib", "Move", "Pattern", "Mirror", "Combine", "PrintFeature", "Split"];

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Command {
    #[serde(default)]
    pub action: String,
    /// Feature type for "add" (and the joint kind for "add_joint").
    #[serde(default, rename = "type", alias = "feature_type", alias = "shape_type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The body, feature, joint or parameter the command acts on ("last" and "selected" work too).
    #[serde(default, alias = "node", alias = "of", deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, alias = "parameters", alias = "props", alias = "properties", skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
    /// new | join | cut | intersect
    #[serde(default, alias = "operation", deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    #[serde(default, alias = "expr", alias = "expression", skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    #[serde(default, alias = "colour", skip_serializing_if = "Option::is_none")]
    pub color: Option<Value>,
    /// Anything else: small models often put parameters at the top level.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn lenient_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Option::<Value>::deserialize(d)? {
        Some(Value::String(s)) => Some(s),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::Bool(b)) => Some(b.to_string()),
        _ => None,
    })
}

fn as_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_f64().map(|x| x != 0.0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "on" | "1" => Some(true),
            "false" | "no" | "off" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().trim_end_matches("mm").trim().parse().ok()))
}

// ---------------------------------------------------------------------------------------
// Schema and prompt
// ---------------------------------------------------------------------------------------

/// JSON schema for the whole answer (Ollama uses it to constrain decoding).
pub fn command_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "reply": {"type": "string"},
            "commands": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "action": {"type": "string", "enum": ACTIONS},
                        "type": {"type": "string"},
                        "name": {"type": "string"},
                        "target": {"type": "string"},
                        "params": {"type": "object"},
                        "op": {"type": "string", "enum": ["new", "join", "cut", "intersect"]},
                        "value": {},
                        "color": {"type": "string"}
                    },
                    "required": ["action"]
                }
            }
        },
        "required": ["reply", "commands"]
    })
}

pub const EXAMPLE_REQUEST: &str = "make a 60 x 40 mounting plate 4 mm thick with an SG90 servo mount on it and a 10 mm pivot pin at one end";

pub const EXAMPLE_ANSWER: &str = r#"{"reply":"Built a 60 x 40 x 4 mm plate with an SG90 mount and a pivot pin; the sizes are parameters.","commands":[{"action":"set_parameter","name":"plate_t","value":"4"},{"action":"set_parameter","name":"plate_w","value":"60"},{"action":"add","type":"Box","name":"Plate","params":{"size":["plate_w","plate_t","40"],"position":[0,0,0]},"op":"new"},{"action":"add","type":"ServoMount","name":"Servo mount","params":{"servo":"SG90","thickness":3,"margin":3,"plane":"top","position":[0,"plate_t",0]},"op":"join","target":"Plate"},{"action":"add","type":"Cylinder","name":"Pin","params":{"diameter":10,"height":15,"axis":"Y","position":["plate_w / 2 - 5","plate_t",0]},"op":"join","target":"Plate"},{"action":"set_material","target":"Plate","value":"PETG"},{"action":"set_color","target":"Plate","color":"orange"}]}"#;

const REFERENCE: &str = r#"FEATURE TYPES for "add" (every number may also be an expression using parameters, e.g. "len / 2 + 3"):
- Box: size [x, y, z] (or width/height/depth), position = CENTRE OF THE BOTTOM FACE.
- Cylinder: radius (or diameter), height, axis X|Y|Z, position = centre of the base circle (it grows along +axis).
- Hole: like Cylinder but op defaults to cut: diameter, depth, axis, position (start the hole slightly outside the part).
- Sphere: radius, position = centre.   Torus: major, minor, axis, position = centre.
- Gear (involute spur gear): module, teeth, thickness, bore (hole diameter, 0 = none), pressure (deg, 20),
  plane, position = gear centre on the plane; it grows by thickness along the plane normal.
- ServoMount (plate with a servo pocket and screw holes): servo SG90 | MG996R | DS3218, thickness, margin,
  plane, position = centre of the plate.
- RobotLink (flat arm link with a pivot hole at each end): length (hole to hole), width, thickness, hole (pivot
  diameter), lightening (number of lightening holes), plane, position = FIRST pivot hole; the second hole is
  at +length along the plane's first axis (x for the top and front planes, -z for the side plane).
- Move: bodies (list of names) or target, translate [x, y, z], axis X|Y|Z, angle (deg, about the bodies' centre), copy true/false.
- Pattern: target (body), pattern linear | circular, count, spacing + axis (linear) or angle (total, 360 = full
  circle) + axis + center [x,y,z] (circular), join true to merge the copies into the body.
- Mirror: target (body), plane, join true/false.
- Combine: target (body to keep), tools (list of body names), op join | cut | intersect, keep_tools.
Planes: top = XZ (flat on the ground, normal +Y), front = XY (normal +Z), side = YZ (normal +X).
"op": new (a separate body; the default), join (merge into target, or into the last body), cut (subtract from
target, or from every body it touches), intersect."#;

const HOW_TO: &str = r#"HOW TO DESIGN WELL:
- Real parts are millimetres: SG90 servo body 22.8 x 12.6, MG996R 40.8 x 20.1, M3 hole 3.2, M4 4.3, 608 bearing 22 x 7.
- Put the important sizes in parameters (set_parameter) and use them in expressions, so the user can change them later.
- Parts that touch or overlap a little join cleanly. A part that should move gets its own body (op new) and a joint.
- Joints: revolute turns the child body about axis through origin; slider moves it along axis. The parent is the
  body it rides on (none = the ground). Chain them base -> shoulder -> elbow for an arm.
- To change an existing design, edit or set_parameter instead of rebuilding; add new features after the old ones.
- Use the body and feature names from CURRENT DESIGN exactly."#;

pub fn system_prompt(scene: &str) -> String {
    format!(
        r##"You are the AI Copilot inside "FormForge", a parametric CAD app for robot parts. A design is a timeline of
features (sketches, extrudes, primitives, robot parts, modify operations) that build solid bodies, plus user
parameters, joints between bodies, and body appearance.

COORDINATES: millimetres. Y is up, X right, Z towards the viewer; the ground is y = 0. Angles in degrees.

Respond ONLY with JSON: {{"reply": "<one short friendly sentence>", "commands": [ ... ]}}
Each command is an object with "action" plus only the fields it needs:
- add: type (a feature type below), name (short and unique; names the new body), params, op, target.
- plate: a sketched plate extruded to a solid: params shape rect | circle | polygon, plane, offset (distance of
  the sketch plane from the origin along its normal), center [u, v] in the plane, width + height (rect) or
  radius/diameter (circle) or points [[u, v], ...] (polygon), holes [{{"center": [u, v], "diameter": d}}, ...],
  thickness, direction one_side | symmetric | reversed; plus name, op, target.
  Plane coordinates: top plane u = x, v = -z; front plane u = x, v = y; side plane u = -z, v = y.
- edit: target (feature name), params (only the ones to change; also op and target).
- set_parameter: name, value (number or expression), optional comment. Creates or changes a user parameter.
- delete: target (feature or body).   rename: target, name.   suppress: target, value true/false.
- set_color: target (body), color (a name like "red", "#ff8800" or [r,g,b]).
- set_material: target (body), value = PLA | PETG | ABS | Nylon | Aluminium 6061 | Steel.
- Standard parts: add type Hardware with params part = Screw | Nut | Washer | Standoff | Bearing | Shaft | Servo | Horn,
  size (M2 M2.5 M3 M4 M5 M6 M8 for screws, nuts, washers, standoffs; bearings 608 625 688 623 6000 ...; servos SG90
  MG90S MG996R DS3218; shafts: the diameter), length (screws, standoffs, shafts), plane, position. A screw's head sits
  on the position and its shank goes down; other parts sit on the position going up; a servo hangs from its tabs.
- Screw holes: add type ScrewHole with params size (M3...), fit = clearance | tapped | counterbore | heatset,
  depth, plane, position (on the face; it cuts down), target (the body).
- Shell: add type Shell with params thickness (wall, mm), open = none | top | bottom | both, target (the body to
  hollow): turns a solid block into a housing, a box with an open top, or a tube.
- Rib: add type Rib with params start [x,y,z], end [x,y,z] (both in the plane), plane top|front|side, thickness, flip,
  target: a stiffening wall from the line across the plane until it meets the body (a gusset in an L-bracket's corner).
- Print-ready features: add type PrintFeature with params part = insert boss | nut pocket | teardrop hole | snap-fit |
  hinge, plane, position, target (the body), flip. Insert boss: size M3, length = boss height; it stands up from the
  position with a heat-set insert hole. Nut pocket: size M3, length = depth; a captive nut pocket with bridging layers and
  the screw hole, cut down from the position (flip true for a pocket on a bottom face). Teardrop hole: size M3 or a
  diameter, length = depth, plane front|side (horizontal holes only). Snap-fit: size = arm thickness (1.6), length (15),
  width (6), undercut = hook depth (1.4 for PLA); the arm lies on the plane along its first axis from the position.
  Hinge: size = knuckle diameter (8), length (30), width = leaf width (15); a print-in-place hinge as two new bodies.
- Split: add type Split with params target (the body), axis X|Y|Z, at (the cut position along the axis, world mm;
  leave it out for the middle), joint = dowels | dovetail | bolts | none, size (pin diameter, or bolt M3): cuts a body
  too big for the printer into two pieces that join again. Split the second piece again for more pieces.
- fillet / chamfer: round or bevel the edges of a Box or plate: target (body), value (size in mm), params edges =
  corners (the edges along the height or thickness; default) | top | bottom | both (top and bottom) | all.
- hide / show: target (body).
- add_joint: name, type revolute | slider, target (the moving child body), params parent (body or "ground"),
  origin [x,y,z], axis X|Y|Z, min, max, value.
- set_joint: target (joint name), value (degrees or mm).
- load_sample: name = robot_arm | servo_bracket | gear_pair | fit_coupon | print_ready.   clear: start a new empty design.
- frame: fit the view.   undo / redo.
- chat: when the user only asks a question (put the answer in reply, no other commands).
"target" can also be "last" (the last body you made) or "selected" (the body the user selected).

{REFERENCE}

{HOW_TO}

CURRENT DESIGN:
{scene}"##
    )
}

pub const EXAMPLE_REQUEST_COMPACT: &str = "a 40 mm red box with a 10 mm hole";

pub const EXAMPLE_ANSWER_COMPACT: &str = r#"{"reply":"Added a red 40 mm cube with a 10 mm hole through it.","commands":[{"action":"add","type":"Box","name":"Block","params":{"size":[40,40,40],"position":[0,0,0]}},{"action":"add","type":"Hole","params":{"diameter":10,"depth":50,"axis":"Y","position":[0,-5,0]},"target":"Block"},{"action":"set_color","target":"Block","color":"red"}]}"#;

/// A short prompt for small local models on slow machines.
pub fn system_prompt_compact(scene: &str) -> String {
    format!(
        r##"You are the Copilot in FormForge, a CAD app for robot parts. Units mm, Y up, ground y = 0.
Answer ONLY JSON: {{"reply": "...", "commands": [...]}}. Actions:
add (type, name, params, op new|join|cut|intersect, target), edit (target, params), set_parameter (name, value),
delete/hide/show (target), rename (target, name), set_color (target, color), set_material (target, value),
fillet/chamfer (target, value size, params edges corners|top|bottom|both|all; Box or plate only),
Hardware (part Screw|Nut|Washer|Standoff|Bearing|Shaft|Servo|Horn, size M3|608|SG90, length, position),
ScrewHole (size M3, fit clearance|tapped|counterbore|heatset, depth, position on the face, target),
Shell (thickness, open none|top|bottom|both, target), Rib (start, end, plane, thickness, flip, target),
PrintFeature (part insert boss|nut pocket|teardrop hole|snap-fit|hinge, size, length, width, undercut, plane, position, target),
Split (target, axis, at, joint dowels|dovetail|bolts|none, size),
add_joint (name, type revolute|slider, target child, params parent origin axis min max), set_joint (target, value),
plate (params shape rect|circle, plane top|front|side, center [u,v], width, height, radius, thickness, holes), undo, chat.
Types: Box (size [x,y,z], position = bottom centre), Cylinder/Hole (diameter, height/depth, axis, position = base centre),
Sphere (radius, position), Gear (module, teeth, thickness, bore, plane, position), ServoMount (servo SG90|MG996R|DS3218,
thickness, plane, position), RobotLink (length, width, thickness, hole, plane, position = first hole),
Move (target, translate, axis, angle), Pattern (target, pattern linear|circular, count, spacing, axis), Mirror (target, plane).
CURRENT DESIGN:
{scene}"##
    )
}

/// Small follow-up edits that a fast model can handle.
pub fn is_quick_edit(text: &str, design_empty: bool) -> bool {
    if design_empty {
        return false;
    }
    let t = text.to_ascii_lowercase();
    let words = t.split_whitespace().count();
    let build_words = ["build", "create", "make a ", "make an ", "design", "generate", "add a ", "add an ", "from scratch", "picture", "robot", "assembly"];
    if words > 14 || build_words.iter().any(|w| t.contains(w)) {
        return false;
    }
    let edit_words = [
        "bigger", "smaller", "taller", "shorter", "wider", "narrower", "thicker", "thinner", "more", "less", "fewer", "larger", "longer", "increase", "decrease", "double",
        "half", "rotate", "move", "change", "set ", "rename", "colour", "color", "material", "make it", "make the", "hide", "show",
    ];
    edit_words.iter().any(|w| t.contains(w))
}

// ---------------------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct AiOut {
    #[serde(default)]
    reply: String,
    #[serde(default)]
    commands: Vec<Value>,
}

/// Parses a complete answer; tolerant of code fences, <think> blocks, bare arrays and trailing text.
pub fn parse_ai_content(content: &str) -> Result<(String, Vec<Command>), String> {
    let mut s = content.trim();
    if let Some(end) = s.find("</think>") {
        s = s[end + 8..].trim();
    }
    let s = s.trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    let start = s.find(['{', '[']).ok_or_else(|| format!("the model did not answer in JSON: {}", short(content)))?;
    let s = &s[start..];
    let out: AiOut = if s.starts_with('[') {
        let mut de = serde_json::Deserializer::from_str(s).into_iter::<Vec<Value>>();
        AiOut { reply: String::new(), commands: de.next().ok_or("empty answer")?.map_err(|e| format!("invalid JSON from the model: {e}"))? }
    } else {
        let mut de = serde_json::Deserializer::from_str(s).into_iter::<Value>();
        let v = de.next().ok_or("empty answer")?.map_err(|e| format!("invalid JSON from the model: {e}"))?;
        if v.get("action").is_some() {
            AiOut { reply: String::new(), commands: vec![v] }
        } else {
            serde_json::from_value(v).map_err(|e| e.to_string())?
        }
    };
    let cmds = out.commands.into_iter().filter_map(|c| serde_json::from_value::<Command>(c).ok()).filter(|c| !c.action.is_empty()).collect();
    Ok((out.reply, cmds))
}

fn short(s: &str) -> String {
    let t: String = s.chars().take(160).collect();
    if s.chars().count() > 160 {
        format!("{t}...")
    } else {
        t
    }
}

/// Incremental parser for the streamed answer: yields each command as soon as its
/// closing brace arrives, and the reply text as it grows.
#[derive(Default)]
pub struct StreamParser {
    pub buf: String,
    scanned: usize,
    in_string: bool,
    escape: bool,
    depth: i32,
    cmds_start: Option<usize>,
    obj_start: Option<usize>,
    pub emitted: usize,
}

impl StreamParser {
    pub fn push(&mut self, chunk: &str) -> Vec<Command> {
        self.buf.push_str(chunk);
        let mut out = vec![];
        if self.cmds_start.is_none() {
            if let Some(k) = find_key(&self.buf, "commands") {
                if let Some(b) = self.buf[k..].find('[') {
                    self.cmds_start = Some(k + b + 1);
                    self.scanned = k + b + 1;
                }
            }
        }
        if self.cmds_start.is_none() {
            return out;
        }
        let bytes = self.buf.as_bytes();
        let mut i = self.scanned;
        while i < bytes.len() {
            let c = bytes[i];
            if self.in_string {
                if self.escape {
                    self.escape = false;
                } else if c == b'\\' {
                    self.escape = true;
                } else if c == b'"' {
                    self.in_string = false;
                }
            } else {
                match c {
                    b'"' => self.in_string = true,
                    b'{' => {
                        if self.depth == 0 {
                            self.obj_start = Some(i);
                        }
                        self.depth += 1;
                    }
                    b'}' => {
                        self.depth -= 1;
                        if self.depth == 0 {
                            if let Some(s) = self.obj_start.take() {
                                if let Ok(cmd) = serde_json::from_str::<Command>(&self.buf[s..=i]) {
                                    if !cmd.action.is_empty() {
                                        out.push(cmd);
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            i += 1;
        }
        self.scanned = i;
        self.emitted += out.len();
        out
    }

    /// Best-effort decode of the (possibly incomplete) "reply" string.
    pub fn reply_so_far(&self) -> String {
        let Some(k) = find_key(&self.buf, "reply") else { return String::new() };
        let rest = &self.buf[k..];
        let Some(q) = rest.find('"') else { return String::new() };
        let mut out = String::new();
        let mut chars = rest[q + 1..].chars();
        while let Some(ch) = chars.next() {
            match ch {
                '"' => break,
                '\\' => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let hex: String = chars.by_ref().take(4).collect();
                        if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                            out.push(c);
                        }
                    }
                    Some(c) => out.push(c),
                    None => break,
                },
                c => out.push(c),
            }
        }
        out
    }
}

fn find_key(s: &str, key: &str) -> Option<usize> {
    let pat = format!("\"{key}\"");
    let k = s.find(&pat)? + pat.len();
    let colon = s[k..].find(':')?;
    Some(k + colon + 1)
}

// ---------------------------------------------------------------------------------------
// Values
// ---------------------------------------------------------------------------------------

const COLORS: &[(&str, [f32; 3])] = &[
    ("red", [0.9, 0.15, 0.12]),
    ("dark red", [0.5, 0.05, 0.05]),
    ("orange", [0.95, 0.55, 0.15]),
    ("yellow", [0.95, 0.85, 0.2]),
    ("gold", [0.9, 0.7, 0.25]),
    ("green", [0.3, 0.7, 0.3]),
    ("dark green", [0.12, 0.4, 0.15]),
    ("lime", [0.6, 0.9, 0.2]),
    ("blue", [0.2, 0.4, 0.9]),
    ("light blue", [0.5, 0.75, 0.95]),
    ("navy", [0.1, 0.15, 0.45]),
    ("cyan", [0.2, 0.8, 0.85]),
    ("teal", [0.15, 0.55, 0.55]),
    ("purple", [0.55, 0.3, 0.75]),
    ("pink", [0.95, 0.5, 0.7]),
    ("magenta", [0.85, 0.2, 0.7]),
    ("brown", [0.5, 0.33, 0.2]),
    ("white", [0.95, 0.95, 0.95]),
    ("grey", [0.55, 0.55, 0.58]),
    ("gray", [0.55, 0.55, 0.58]),
    ("silver", [0.75, 0.75, 0.78]),
    ("aluminium", [0.78, 0.79, 0.82]),
    ("aluminum", [0.78, 0.79, 0.82]),
    ("steel", [0.6, 0.62, 0.65]),
    ("black", [0.08, 0.08, 0.09]),
];

/// A colour name, "#rrggbb", "r,g,b" or an array; components above 1 are taken as 0-255.
pub fn parse_color(v: &Value) -> Option<[f32; 3]> {
    match v {
        Value::Array(a) if a.len() >= 3 => {
            let c: Vec<f32> = a.iter().take(3).filter_map(num).map(|x| x as f32).collect();
            if c.len() < 3 {
                return None;
            }
            let scale = if c.iter().any(|x| *x > 1.0) { 255.0 } else { 1.0 };
            Some([c[0] / scale, c[1] / scale, c[2] / scale].map(|x| x.clamp(0.0, 1.0)))
        }
        Value::String(s) => {
            let s = s.trim().to_ascii_lowercase();
            if let Some(hex) = s.strip_prefix('#') {
                if hex.len() == 6 {
                    let p = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok().map(|x| x as f32 / 255.0);
                    return Some([p(0)?, p(2)?, p(4)?]);
                }
                return None;
            }
            if s.contains(',') {
                let parts: Vec<Value> = s.split(',').map(|x| json!(x.trim())).collect();
                return parse_color(&Value::Array(parts));
            }
            COLORS.iter().find(|(n, _)| *n == s).or_else(|| COLORS.iter().find(|(n, _)| s.ends_with(n))).map(|(_, c)| *c)
        }
        _ => None,
    }
}

/// A number or an expression, as the expression text the document stores.
fn expr_of(v: &Value) -> Option<String> {
    match v {
        Value::Number(n) => n.as_f64().map(model::s),
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    }
}

fn vec3_of(v: &Value) -> Option<[String; 3]> {
    match v {
        Value::Array(a) if a.len() == 3 => Some([expr_of(&a[0])?, expr_of(&a[1])?, expr_of(&a[2])?]),
        // a flat 2D position (x, z) on the ground
        Value::Array(a) if a.len() == 2 => Some([expr_of(&a[0])?, "0".into(), expr_of(&a[1])?]),
        Value::Object(o) => {
            let g = |k: &str| o.get(k).and_then(expr_of).unwrap_or_else(|| "0".into());
            Some([g("x"), g("y"), g("z")])
        }
        Value::String(s) if s.contains(',') => {
            let p: Vec<&str> = s.split(',').map(str::trim).collect();
            (p.len() == 3).then(|| [p[0].to_string(), p[1].to_string(), p[2].to_string()])
        }
        Value::Number(_) => {
            let e = expr_of(v)?;
            Some([e.clone(), e.clone(), e])
        }
        _ => None,
    }
}

fn vec2_of(v: &Value) -> Option<[f64; 2]> {
    match v {
        Value::Array(a) if a.len() >= 2 => Some([num(&a[0])?, num(&a[1])?]),
        Value::Object(o) => Some([o.get("u").or(o.get("x")).and_then(num).unwrap_or(0.0), o.get("v").or(o.get("y")).and_then(num).unwrap_or(0.0)]),
        _ => None,
    }
}

pub fn parse_plane(v: &Value) -> Option<PlaneKind> {
    let s = v.as_str()?.trim().to_ascii_lowercase();
    Some(match s.as_str() {
        "xy" | "front" | "back" | "vertical" => PlaneKind::XY,
        "xz" | "top" | "ground" | "bottom" | "floor" | "horizontal" | "flat" => PlaneKind::XZ,
        "yz" | "side" | "right" | "left" => PlaneKind::YZ,
        _ => return None,
    })
}

fn parse_axis(v: &Value) -> Option<Axis> {
    let s = v.as_str()?.trim().to_ascii_lowercase();
    Some(match s.trim_start_matches(['+', '-']) {
        "x" => Axis::X,
        "y" | "up" | "vertical" => Axis::Y,
        "z" => Axis::Z,
        _ => return None,
    })
}

pub fn parse_op(s: &str) -> Option<BodyOp> {
    Some(match s.trim().to_ascii_lowercase().as_str() {
        "new" | "newbody" | "new_body" | "new body" | "body" => BodyOp::NewBody,
        "join" | "union" | "add" | "merge" => BodyOp::Join,
        "cut" | "subtract" | "difference" | "hole" | "remove" => BodyOp::Cut,
        "intersect" | "intersection" | "common" => BodyOp::Intersect,
        _ => return None,
    })
}

// ---------------------------------------------------------------------------------------
// Applying commands
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    Ok,
    Warn,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LogLine {
    pub level: Level,
    pub text: String,
}

/// Things the app does after a batch (they need the window, the camera or the history).
#[derive(Clone, Debug, PartialEq)]
pub enum AppAction {
    Frame,
    Undo,
    Redo,
}

/// State for one answer: names given so far, the bodies known, and app actions.
#[derive(Default)]
pub struct Batch {
    /// (body, display name) of the bodies that existed when the answer started, then new ones.
    pub bodies: Vec<(BodyId, String)>,
    /// Lowercase names the model gave in this answer.
    pub names: HashMap<String, FeatureId>,
    pub selected: Option<BodyId>,
    pub last_body: Option<BodyId>,
    /// Features added or edited (checked after the answer).
    pub touched: Vec<FeatureId>,
    pub app: Vec<AppAction>,
    /// The document was replaced (clear / load_sample).
    pub replaced: bool,
}

impl Batch {
    pub fn new(doc: &Document, m: &Model, selected: Option<BodyId>) -> Batch {
        let bodies = m.bodies.iter().map(|b| (b.id, display_name(doc, b.id, &b.name))).collect();
        Batch { bodies, selected, ..Default::default() }
    }
}

fn display_name(doc: &Document, id: BodyId, fallback: &str) -> String {
    doc.appearance.get(&id).and_then(|a| a.name.clone()).unwrap_or_else(|| fallback.to_string())
}

fn ok(text: impl Into<String>) -> LogLine {
    LogLine { level: Level::Ok, text: text.into() }
}
fn warn(text: impl Into<String>) -> LogLine {
    LogLine { level: Level::Warn, text: text.into() }
}
fn err(text: impl Into<String>) -> LogLine {
    LogLine { level: Level::Error, text: text.into() }
}

fn norm(s: &str) -> String {
    s.trim().trim_matches('"').to_ascii_lowercase()
}

/// A body by name: "last", "selected", a body name, or the feature that made it.
fn resolve_body(doc: &Document, b: &Batch, name: &str) -> Option<BodyId> {
    let n = norm(name);
    match n.as_str() {
        "last" | "it" | "previous" | "that" => return b.last_body.or_else(|| b.bodies.last().map(|x| x.0)),
        "selected" | "this" | "selection" => return b.selected.or(b.last_body).or_else(|| b.bodies.last().map(|x| x.0)),
        "" | "ground" | "none" | "world" => return None,
        _ => {}
    }
    if let Some((id, _)) = b.bodies.iter().rev().find(|(_, nm)| norm(nm) == n) {
        return Some(*id);
    }
    let fid = b.names.get(&n).copied().or_else(|| doc.features.iter().find(|f| norm(&f.name) == n).map(|f| f.id))?;
    b.bodies.iter().find(|(id, _)| id / 100 == fid).map(|x| x.0).or(Some(model::body_id(fid, 0)))
}

/// A feature by name, or the feature that made a named body.
fn resolve_feature(doc: &Document, b: &Batch, name: &str) -> Option<FeatureId> {
    let n = norm(name);
    if matches!(n.as_str(), "last" | "it" | "previous" | "that") {
        return b.touched.last().copied().or_else(|| doc.features.last().map(|f| f.id));
    }
    if matches!(n.as_str(), "selected" | "this") {
        return b.selected.map(|id| id / 100);
    }
    if let Some(f) = b.names.get(&n) {
        return Some(*f);
    }
    if let Some(f) = doc.features.iter().find(|f| norm(&f.name) == n) {
        return Some(f.id);
    }
    b.bodies.iter().rev().find(|(_, nm)| norm(nm) == n).map(|(id, _)| id / 100)
}

/// Parameters of a command: `params` plus anything the model put at the top level.
fn merged_params(c: &Command) -> Map<String, Value> {
    let mut m = c.params.as_ref().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    for (k, v) in &c.extra {
        m.entry(k.clone()).or_insert(v.clone());
    }
    m
}

/// Reads parameters by name (with aliases), remembering which were used.
struct P<'a> {
    m: &'a Map<String, Value>,
    used: Vec<String>,
}

impl<'a> P<'a> {
    fn new(m: &'a Map<String, Value>) -> Self {
        P { m, used: vec![] }
    }
    fn get(&mut self, keys: &[&str]) -> Option<&'a Value> {
        for k in keys {
            if let Some((key, v)) = self.m.iter().find(|(key, _)| key.eq_ignore_ascii_case(k)) {
                self.used.push(key.clone());
                return Some(v);
            }
        }
        None
    }
    fn expr(&mut self, keys: &[&str], default: &str) -> Result<String, String> {
        match self.get(keys) {
            None => Ok(default.to_string()),
            Some(v) => expr_of(v).ok_or_else(|| format!("{} should be a number or an expression", keys[0])),
        }
    }
    /// A radius from "radius" or half of "diameter".
    fn radius(&mut self, default: &str) -> Result<String, String> {
        if let Some(v) = self.get(&["radius", "r"]) {
            return expr_of(v).ok_or_else(|| "radius should be a number".into());
        }
        match self.get(&["diameter", "d", "dia", "size"]) {
            Some(v) => match v {
                Value::Number(_) => Ok(model::s(num(v).unwrap_or(0.0) / 2.0)),
                _ => expr_of(v).map(|e| format!("({e}) / 2")).ok_or_else(|| "diameter should be a number".into()),
            },
            None => Ok(default.to_string()),
        }
    }
    fn vec3(&mut self, keys: &[&str], default: [f64; 3]) -> Result<[String; 3], String> {
        match self.get(keys) {
            None => Ok(model::s3(default)),
            Some(v) => vec3_of(v).ok_or_else(|| format!("{} should be [x, y, z]", keys[0])),
        }
    }
    fn plane(&mut self, default: PlaneKind) -> Result<PlaneKind, String> {
        match self.get(&["plane", "sketch_plane", "orientation"]) {
            None => Ok(default),
            Some(v) => parse_plane(v).ok_or_else(|| format!("unknown plane {v} (use top, front or side)")),
        }
    }
    fn axis(&mut self, default: Axis) -> Result<Axis, String> {
        match self.get(&["axis", "direction"]) {
            None => Ok(default),
            Some(v) => parse_axis(v).ok_or_else(|| format!("unknown axis {v} (use X, Y or Z)")),
        }
    }
    fn flag(&mut self, keys: &[&str]) -> bool {
        self.get(keys).and_then(as_bool).unwrap_or(false)
    }
    fn unused(&self) -> Vec<String> {
        self.m.keys().filter(|k| !self.used.contains(k)).cloned().collect()
    }
}

/// Builds the feature for "add".
fn make_feature(doc: &Document, b: &Batch, c: &Command, kind: &str, p: &mut P) -> Result<FeatureKind, String> {
    let op_text = c.op.clone().or_else(|| p.get(&["op", "operation", "mode"]).and_then(|v| v.as_str().map(String::from)));
    let default_op = if kind == "Hole" { BodyOp::Cut } else { BodyOp::NewBody };
    let op = match &op_text {
        Some(s) => parse_op(s).ok_or_else(|| format!("unknown op '{s}' (use new, join, cut or intersect)"))?,
        None => default_op,
    };
    let target_name = p.get(&["target", "into", "body_target"]).and_then(|v| v.as_str().map(String::from)).or_else(|| c.target.clone());
    let target = match (&target_name, op) {
        (Some(t), BodyOp::Join | BodyOp::Cut | BodyOp::Intersect) => Some(resolve_body(doc, b, t).ok_or_else(|| format!("there is no body called '{t}'"))?),
        _ => None,
    };
    // the body a modify operation works on
    let subject = |p: &mut P| -> Result<BodyId, String> {
        let name = p.get(&["body", "source"]).and_then(|v| v.as_str().map(String::from)).or_else(|| target_name.clone()).unwrap_or_else(|| "last".into());
        resolve_body(doc, b, &name).ok_or_else(|| format!("there is no body called '{name}'"))
    };
    let body_list = |p: &mut P, keys: &[&str]| -> Result<Vec<BodyId>, String> {
        let names: Vec<String> = match p.get(keys) {
            Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
            Some(Value::String(s)) => s.split(',').map(|x| x.trim().to_string()).collect(),
            _ => vec![],
        };
        names.iter().map(|n| resolve_body(doc, b, n).ok_or_else(|| format!("there is no body called '{n}'"))).collect()
    };
    let zero = [0.0; 3];
    Ok(match kind {
        "Box" => {
            let size = match p.get(&["size", "dimensions", "dims"]) {
                Some(v) => vec3_of(v).ok_or("size should be [x, y, z]")?,
                None => [p.expr(&["width", "x", "length"], "40")?, p.expr(&["height", "y"], "20")?, p.expr(&["depth", "z"], "30")?],
            };
            FeatureKind::Box { size, position: p.vec3(&["position", "center", "centre", "at", "pos"], zero)?, op, target, edges: Default::default() }
        }
        "Cylinder" | "Hole" => {
            let radius = p.radius(if kind == "Hole" { "2.5" } else { "15" })?;
            let height = p.expr(&["height", "depth", "length", "h"], if kind == "Hole" { "20" } else { "30" })?;
            FeatureKind::Cylinder { radius, height, axis: p.axis(Axis::Y)?, position: p.vec3(&["position", "center", "centre", "at", "pos", "base"], zero)?, op, target }
        }
        "Sphere" => FeatureKind::Sphere { radius: p.radius("15")?, position: p.vec3(&["position", "center", "centre", "at", "pos"], [0.0, 15.0, 0.0])?, op, target },
        "Torus" => FeatureKind::Torus {
            major: p.expr(&["major", "radius", "major_radius"], "20")?,
            minor: p.expr(&["minor", "tube", "minor_radius"], "5")?,
            axis: p.axis(Axis::Y)?,
            position: p.vec3(&["position", "center", "centre", "at", "pos"], zero)?,
            op,
            target,
        },
        "Gear" => FeatureKind::Gear {
            module: p.expr(&["module", "m"], "1.5")?,
            teeth: p.expr(&["teeth", "z", "tooth_count"], "24")?,
            thickness: p.expr(&["thickness", "height", "width", "face_width"], "6")?,
            bore: p.expr(&["bore", "hole", "bore_diameter"], "5")?,
            pressure: p.expr(&["pressure", "pressure_angle"], "20")?,
            plane: p.plane(PlaneKind::XZ)?,
            position: p.vec3(&["position", "center", "centre", "at", "pos"], zero)?,
            op,
            target,
        },
        "Hardware" => {
            let raw = p.get(&["part", "kind", "hardware"]).and_then(|v| v.as_str()).unwrap_or("Screw").to_string();
            let l = raw.to_ascii_lowercase();
            let part = if l.contains("horn") {
                "Horn"
            } else if l.contains("servo") {
                "Servo"
            } else if l.contains("nut") {
                "Nut"
            } else if l.contains("washer") {
                "Washer"
            } else if l.contains("standoff") || l.contains("spacer") {
                "Standoff"
            } else if l.contains("bearing") {
                "Bearing"
            } else if l.contains("shaft") || l.contains("rod") || l.contains("axle") {
                "Shaft"
            } else {
                "Screw"
            };
            // a size may hide in the part text ("M3 screw", "608 bearing", "SG90 servo")
            let from_text = raw.split_whitespace().find(|w| crate::hardware::sizes(part).iter().any(|s| s.eq_ignore_ascii_case(w.trim_end_matches(|c: char| !c.is_alphanumeric()))));
            let size_v = p.get(&["size", "thread", "model", "servo", "bearing", "diameter", "d"]).cloned();
            let size = match size_v {
                Some(Value::String(s)) => s,
                Some(Value::Number(n)) => n.to_string(),
                _ => from_text.map(|s| s.trim_end_matches(|c: char| !c.is_alphanumeric()).to_string()).unwrap_or_else(|| crate::hardware::sizes(part)[if part == "Bearing" { 7 } else if part == "Servo" || part == "Horn" { 0 } else { 2 }].to_string()),
            };
            let size = crate::hardware::sizes(part).iter().find(|s| s.eq_ignore_ascii_case(&size) || s.eq_ignore_ascii_case(&format!("M{size}"))).map(|s| s.to_string()).unwrap_or(size);
            let length = p.expr(&["length", "l", "height"], &crate::expr::fmt(crate::hardware::default_length(part, &size)))?;
            FeatureKind::Hardware { part: part.into(), size, length, plane: p.plane(PlaneKind::XZ)?, position: p.vec3(&["position", "center", "centre", "at", "pos"], zero)?, op, target }
        }
        "ScrewHole" => {
            let fit_s = p.get(&["fit", "kind", "style"]).and_then(|v| v.as_str()).unwrap_or("clearance").to_string();
            let fit = crate::hardware::HoleFit::parse(&fit_s).unwrap_or_default();
            let size = p.get(&["size", "screw", "thread"]).and_then(|v| v.as_str().map(String::from)).unwrap_or_else(|| "M3".into());
            let size = crate::hardware::metric(&size).map(|m| m.name.to_string()).ok_or_else(|| format!("unknown screw size '{size}' (use M2, M2.5, M3, M4, M5, M6, M8)"))?;
            let depth = p.expr(&["depth", "length", "height"], "10")?;
            let target = match &target_name {
                Some(t) => Some(resolve_body(doc, b, t).ok_or_else(|| format!("there is no body called '{t}'"))?),
                None => None,
            };
            FeatureKind::ScrewHole { size, fit, depth, plane: p.plane(PlaneKind::XZ)?, position: p.vec3(&["position", "center", "centre", "at", "pos"], zero)?, target }
        }
        "Shell" => {
            let open = p.get(&["open", "open_faces", "faces", "remove"]).and_then(|v| v.as_str().map(|s| s.to_ascii_lowercase())).unwrap_or_default();
            let both = open.contains("both") || open.contains("tube");
            FeatureKind::Shell { target: subject(p)?, thickness: p.expr(&["thickness", "wall", "wall_thickness", "t", "value"], "2")?, open_top: both || open.contains("top"), open_bottom: both || open.contains("bottom") }
        }
        "Rib" => {
            let target = match &target_name {
                Some(t) => Some(resolve_body(doc, b, t).ok_or_else(|| format!("there is no body called '{t}'"))?),
                None => None,
            };
            let start = p.vec3(&["start", "from", "a", "p1"], zero)?;
            let end = p.vec3(&["end", "to", "b", "p2"], zero)?;
            FeatureKind::Rib { start, end, plane: p.plane(PlaneKind::XY)?, thickness: p.expr(&["thickness", "t", "width"], "3")?, flip: p.flag(&["flip", "other_side", "reverse"]), target }
        }
        "ServoMount" => {
            let servo = p.get(&["servo", "model", "servo_model"]).and_then(|v| v.as_str()).unwrap_or("MG996R").trim().to_ascii_uppercase();
            if crate::solid::servo_spec(&servo).is_none() {
                return Err(format!("unknown servo '{servo}' (use {})", crate::solid::SERVOS.join(", ")));
            }
            FeatureKind::ServoMount {
                servo,
                thickness: p.expr(&["thickness", "height"], "3")?,
                margin: p.expr(&["margin", "border"], "5")?,
                plane: p.plane(PlaneKind::XZ)?,
                position: p.vec3(&["position", "center", "centre", "at", "pos"], zero)?,
                op,
                target,
            }
        }
        "RobotLink" => FeatureKind::RobotLink {
            length: p.expr(&["length", "len", "distance"], "100")?,
            width: p.expr(&["width", "w"], "24")?,
            thickness: p.expr(&["thickness", "height", "t"], "5")?,
            hole: p.expr(&["hole", "hole_diameter", "pivot", "pivot_diameter", "bore"], "6.2")?,
            lightening: p.expr(&["lightening", "lightening_holes", "holes"], "2")?,
            plane: p.plane(PlaneKind::XZ)?,
            position: p.vec3(&["position", "start", "at", "pos", "center"], zero)?,
            op,
            target,
        },
        "Move" => {
            let mut bodies = body_list(p, &["bodies"])?;
            if bodies.is_empty() {
                bodies.push(subject(p)?);
            }
            FeatureKind::Move {
                bodies,
                translate: p.vec3(&["translate", "offset", "by", "move", "distance"], zero)?,
                axis: p.axis(Axis::Y)?,
                angle: p.expr(&["angle", "rotate", "rotation"], "0")?,
                copy: p.flag(&["copy"]),
            }
        }
        "Pattern" => {
            let body = subject(p)?;
            let circular = p.get(&["pattern", "kind", "style"]).and_then(|v| v.as_str()).is_some_and(|s| s.to_ascii_lowercase().starts_with("circ") || s.to_ascii_lowercase().starts_with("rad"));
            let count = p.expr(&["count", "n", "number", "copies"], "3")?;
            let kind = if circular {
                PatternKind::Circular { axis: p.axis(Axis::Y)?, center: p.vec3(&["center", "centre", "origin"], zero)?, angle: p.expr(&["angle", "total_angle"], "360")? }
            } else {
                PatternKind::Linear { axis: p.axis(Axis::X)?, spacing: p.expr(&["spacing", "distance", "step", "pitch"], "30")? }
            };
            FeatureKind::Pattern { body, kind, count, join: p.flag(&["join", "merge"]) }
        }
        "PrintFeature" => {
            use crate::printable::PrintPart;
            let part_s = p.get(&["part", "kind", "feature", "what"]).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let part = PrintPart::parse(&part_s).ok_or_else(|| format!("unknown print feature '{part_s}' (use insert boss, nut pocket, teardrop hole, snap-fit or hinge)"))?;
            let d = part.defaults();
            let size = match p.get(&["size", "screw", "thread", "diameter", "d", "thickness", "t", "knuckle"]) {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Number(n)) => n.to_string(),
                _ => d[0].to_string(),
            };
            let size = match part {
                PrintPart::InsertBoss | PrintPart::NutPocket => crate::hardware::metric(&size).map(|m| m.name.to_string()).ok_or_else(|| format!("unknown screw size '{size}' (use M2 to M8)"))?,
                _ => size,
            };
            let length = p.expr(&["length", "l", "height", "depth", "h"], d[1])?;
            let width = p.expr(&["width", "w", "leaf", "leaf_width"], d[2])?;
            let undercut = p.expr(&["undercut", "hook", "hook_depth"], d[3])?;
            let target = match (&target_name, part.makes_bodies()) {
                (Some(t), false) => Some(resolve_body(doc, b, t).ok_or_else(|| format!("there is no body called '{t}'"))?),
                _ => None,
            };
            FeatureKind::PrintFeature {
                part,
                size,
                length,
                width,
                undercut,
                plane: p.plane(part.default_plane())?,
                position: p.vec3(&["position", "center", "centre", "at", "pos"], zero)?,
                flip: p.flag(&["flip", "upwards", "bottom", "reverse", "other_side"]),
                target,
            }
        }
        "Split" => {
            // an edit keeps the body by id: the split itself replaced it, so it has no name now
            let body = match p.get(&["__body"]).and_then(|v| v.as_u64()) {
                Some(id) => id,
                None => subject(p)?,
            };
            let axis = match p.get(&["axis", "direction", "across"]) {
                Some(v) => parse_axis(v).ok_or_else(|| format!("unknown axis {v} (use X, Y or Z)"))?,
                // across the longest side
                None => {
                    let m = model::replay(doc);
                    match m.body(body).and_then(|x| x.geo.bounds()) {
                        Some((lo, hi)) => {
                            let s = hi - lo;
                            if s.x >= s.y && s.x >= s.z { Axis::X } else if s.y >= s.z { Axis::Y } else { Axis::Z }
                        }
                        None => Axis::X,
                    }
                }
            };
            let at = match p.get(&["at", "cut", "offset", "position", "x", "y", "z"]) {
                Some(Value::Number(n)) => n.to_string(),
                Some(Value::String(s)) => s.clone(),
                _ => String::new(),
            };
            let joint_s = p.get(&["joint", "join", "connection", "joiner"]).and_then(|v| v.as_str()).unwrap_or("dowels").to_string();
            let joint = crate::split::Joint::parse(&joint_s).ok_or_else(|| format!("unknown joint '{joint_s}' (use dowels, dovetail, bolts or none)"))?;
            let size = match p.get(&["size", "diameter", "bolt", "pin", "screw"]) {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Number(n)) => n.to_string(),
                _ => joint.default_size().to_string(),
            };
            FeatureKind::Split { body, axis, at, joint, size }
        }
        "Mirror" => FeatureKind::Mirror { body: subject(p)?, plane: p.plane(PlaneKind::YZ)?, join: p.flag(&["join", "merge"]) },
        "Combine" => {
            let keep = subject(p)?;
            let tools = body_list(p, &["tools", "tool", "with", "bodies"])?;
            if tools.is_empty() {
                return Err("Combine needs tools (a list of body names)".into());
            }
            FeatureKind::Combine { target: keep, tools, op: if op == BodyOp::NewBody { BodyOp::Join } else { op }, keep_tools: p.flag(&["keep_tools", "keep"]) }
        }
        other => return Err(format!("unknown feature type '{other}' (use {})", TYPES.join(", "))),
    })
}

/// Clearance hole diameter for a metric screw size ("M3", "m4 hole", "M2.5 screw").
pub fn screw_clearance(t: &str) -> Option<f64> {
    let l = t.trim().to_ascii_lowercase();
    let size: f64 = l.strip_prefix('m')?.split(|c: char| !(c.is_ascii_digit() || c == '.')).next()?.parse().ok()?;
    Some(match size {
        x if (x - 2.0).abs() < 1e-9 => 2.2,
        x if (x - 2.5).abs() < 1e-9 => 2.7,
        x if (x - 3.0).abs() < 1e-9 => 3.2,
        x if (x - 4.0).abs() < 1e-9 => 4.3,
        x if (x - 5.0).abs() < 1e-9 => 5.3,
        x if (x - 6.0).abs() < 1e-9 => 6.4,
        x if (x - 8.0).abs() < 1e-9 => 8.4,
        _ => return None,
    })
}

/// Canonical feature type from what a model may write.
fn canonical_type(t: &str) -> Option<&'static str> {
    let l = t.trim().to_ascii_lowercase().replace([' ', '_', '-'], "");
    Some(match l.as_str() {
        "box" | "cube" | "block" | "cuboid" | "rectangle" => "Box",
        "cylinder" | "rod" | "pin" | "shaft" | "disc" | "disk" | "tube" => "Cylinder",
        "hole" | "drill" | "bore" => "Hole",
        "sphere" | "ball" => "Sphere",
        "torus" | "ring" | "donut" => "Torus",
        "gear" | "spurgear" => "Gear",
        "servomount" | "servo" | "servoplate" | "servobracket" => "ServoMount",
        "robotlink" | "link" | "arm" | "armlink" | "bar" => "RobotLink",
        "move" | "translate" | "rotate" => "Move",
        "pattern" | "array" | "linearpattern" | "circularpattern" => "Pattern",
        "mirror" => "Mirror",
        "combine" | "boolean" => "Combine",
        "hardware" | "fastener" | "screw" | "bolt" | "capscrew" | "nut" | "hexnut" | "washer" | "standoff" | "spacer" | "bearing" | "ballbearing" | "horn" | "servohorn" | "servomotor"
        | "servobody" | "servomodel" => "Hardware",
        "shell" | "hollow" | "shellbody" | "hollowout" => "Shell",
        "rib" | "gusset" | "web" | "stiffener" | "brace" => "Rib",
        "printfeature" | "printready" | "hinge" | "printinplacehinge" | "snapfit" | "snap" | "clip" | "latch" | "insertboss" | "boss" | "nutpocket" | "nuttrap"
        | "captivenut" | "teardrop" | "teardrophole" => "PrintFeature",
        "split" | "splitbody" | "cutinpieces" | "splitpart" => "Split",
        "screwhole" | "holewizard" | "counterbore" | "counterborehole" | "tappedhole" | "threadedhole" | "inserthole" | "heatset" | "heatsetinsert" | "clearancehole" => "ScrewHole",
        _ => return None,
    })
}

/// Gives a new feature (and its first body) the model's name.
fn name_new(doc: &mut Document, b: &mut Batch, fid: FeatureId, name: Option<&String>, makes_body: bool, log: &mut Vec<LogLine>) {
    let body = model::body_id(fid, 0);
    let label = name.cloned().unwrap_or_else(|| doc.feature(fid).map(|f| f.name.clone()).unwrap_or_default());
    if let Some(n) = name {
        let n = n.trim();
        if !n.is_empty() {
            if !doc.features.iter().any(|f| f.id != fid && f.name == n) {
                if let Some(f) = doc.feature_mut(fid) {
                    f.name = n.to_string();
                }
            }
            b.names.insert(norm(n), fid);
        }
    }
    if makes_body {
        if name.is_some() {
            doc.appearance.entry(body).or_insert_with(|| Appearance { visible: true, ..Default::default() }).name = Some(label.clone());
        }
        b.bodies.push((body, label));
        b.last_body = Some(body);
    }
    b.touched.push(fid);
    let _ = log;
}

fn makes_new_body(k: &FeatureKind) -> bool {
    match k {
        FeatureKind::Extrude { op, .. }
        | FeatureKind::Revolve { op, .. }
        | FeatureKind::Box { op, .. }
        | FeatureKind::Cylinder { op, .. }
        | FeatureKind::Sphere { op, .. }
        | FeatureKind::Torus { op, .. }
        | FeatureKind::Gear { op, .. }
        | FeatureKind::ServoMount { op, .. }
        | FeatureKind::RobotLink { op, .. } => *op == BodyOp::NewBody,
        FeatureKind::Mirror { join, .. } | FeatureKind::Pattern { join, .. } => !join,
        FeatureKind::Move { copy, .. } => *copy,
        FeatureKind::Import { .. } | FeatureKind::Component { .. } => true,
        FeatureKind::Hardware { op, .. } => *op == BodyOp::NewBody,
        FeatureKind::PrintFeature { part, .. } => part.makes_bodies(),
        FeatureKind::Split { .. } => true,
        _ => false,
    }
}

/// The body that a join/cut feature changes (so "last" follows it).
fn changed_body(k: &FeatureKind) -> Option<BodyId> {
    match k {
        FeatureKind::Box { target, .. }
        | FeatureKind::Cylinder { target, .. }
        | FeatureKind::Sphere { target, .. }
        | FeatureKind::Torus { target, .. }
        | FeatureKind::Gear { target, .. }
        | FeatureKind::ServoMount { target, .. }
        | FeatureKind::RobotLink { target, .. }
        | FeatureKind::Extrude { target, .. }
        | FeatureKind::Hardware { target, .. }
        | FeatureKind::ScrewHole { target, .. }
        | FeatureKind::Rib { target, .. }
        | FeatureKind::PrintFeature { target, .. } => *target,
        FeatureKind::Combine { target, .. } | FeatureKind::Shell { target, .. } => Some(*target),
        _ => None,
    }
}

/// A sketched plate: rectangle, circle or polygon with optional round holes, extruded.
fn make_plate(doc: &mut Document, b: &mut Batch, c: &Command, log: &mut Vec<LogLine>) -> Result<(), String> {
    let params = merged_params(c);
    let mut p = P::new(&params);
    let plane = p.plane(PlaneKind::XZ)?;
    let offset = p.expr(&["offset", "height", "elevation", "z", "y", "level"], "0")?;
    let shape = p.get(&["shape", "profile", "kind"]).and_then(|v| v.as_str()).unwrap_or("rect").to_ascii_lowercase();
    let center = p.get(&["center", "centre", "position", "at"]).and_then(vec2_of).unwrap_or([0.0, 0.0]);
    let (vars, _) = doc.vars();
    // sketch geometry needs numbers now; the dimensions keep the expressions
    let eval = |e: &str| crate::expr::eval(e, &vars).map_err(|x| format!("{e}: {x}"));
    let mut sk = Sketch::new(plane);
    sk.offset = offset;
    match shape.as_str() {
        "circle" | "disc" | "disk" | "round" => {
            let r_expr = p.radius("20")?;
            let r = eval(&r_expr)?;
            if r <= 0.0 {
                return Err("the circle radius must be more than 0".into());
            }
            let cp = sk.add_point(center);
            let e = sk.add_circle(cp, r);
            sk.constraints.push(Constraint::Radius { circle: e, value: r_expr });
        }
        "polygon" | "poly" | "outline" => {
            let pts: Vec<[f64; 2]> = match p.get(&["points", "vertices", "outline"]) {
                Some(Value::Array(a)) => a.iter().filter_map(vec2_of).collect(),
                _ => vec![],
            };
            if pts.len() < 3 {
                return Err("a polygon plate needs at least 3 points [[u, v], ...]".into());
            }
            let ids: Vec<usize> = pts.iter().map(|q| sk.add_point(*q)).collect();
            for i in 0..ids.len() {
                sk.add_line(ids[i], ids[(i + 1) % ids.len()]);
            }
        }
        _ => {
            let (we, he) = (p.expr(&["width", "w", "length", "x"], "60")?, p.expr(&["height", "h", "depth"], "40")?);
            let (w, h) = (eval(&we)?, eval(&he)?);
            if w <= 0.0 || h <= 0.0 {
                return Err("the plate width and height must be more than 0".into());
            }
            let l = sk.add_rect([center[0] - w / 2.0, center[1] - h / 2.0], [center[0] + w / 2.0, center[1] + h / 2.0]);
            sk.constraints.push(Constraint::Length { line: l[0], value: we });
            sk.constraints.push(Constraint::Length { line: l[1], value: he });
        }
    }
    if let Some(Value::Array(holes)) = p.get(&["holes", "hole"]) {
        for h in holes {
            let Some(o) = h.as_object() else { continue };
            let hc = o.get("center").or(o.get("centre")).or(o.get("position")).and_then(vec2_of);
            let d_expr = o.get("diameter").or(o.get("d")).and_then(expr_of).or_else(|| o.get("radius").and_then(expr_of).map(|r| format!("2 * ({r})")));
            let (Some(hc), Some(d_expr)) = (hc, d_expr) else {
                log.push(warn("a hole needs center [u, v] and diameter; skipped"));
                continue;
            };
            let d = eval(&d_expr)?;
            if d <= 0.0 {
                log.push(warn("a hole diameter must be more than 0; skipped"));
                continue;
            }
            let cp = sk.add_point(hc);
            let e = sk.add_circle(cp, d / 2.0);
            sk.constraints.push(Constraint::Diameter { circle: e, value: d_expr });
        }
    }
    let thickness = p.expr(&["thickness", "distance", "extrude", "t"], "5")?;
    let direction = match p.get(&["direction", "side"]).and_then(|v| v.as_str()).map(|s| s.to_ascii_lowercase()) {
        Some(s) if s.starts_with("sym") || s.starts_with("mid") || s.starts_with("both") => ExtrudeDir::Symmetric,
        Some(s) if s.starts_with("rev") || s.starts_with("down") || s.starts_with("neg") => ExtrudeDir::Reversed,
        _ => ExtrudeDir::OneSide,
    };
    let op = match c.op.clone().or_else(|| p.get(&["op", "operation"]).and_then(|v| v.as_str().map(String::from))) {
        Some(s) => parse_op(&s).ok_or_else(|| format!("unknown op '{s}'"))?,
        None => BodyOp::NewBody,
    };
    let target_name = p.get(&["target", "into"]).and_then(|v| v.as_str().map(String::from)).or_else(|| c.target.clone());
    let target = match (&target_name, op) {
        (Some(t), BodyOp::Join | BodyOp::Cut | BodyOp::Intersect) => Some(resolve_body(doc, b, t).ok_or_else(|| format!("there is no body called '{t}'"))?),
        _ => None,
    };
    for k in p.unused() {
        log.push(warn(format!("plate: ignored unknown parameter '{k}'")));
    }
    let sid = doc.add(FeatureKind::Sketch(sk));
    let kind = FeatureKind::Extrude { sketch: sid, profiles: None, distance: thickness, direction, op, target, edges: Default::default() };
    let makes = makes_new_body(&kind);
    let fid = doc.add(kind);
    if let Some(n) = &c.name {
        if let Some(f) = doc.feature_mut(sid) {
            f.name = format!("{} sketch", n.trim());
        }
    }
    name_new(doc, b, fid, c.name.as_ref(), makes, log);
    if let Some(t) = target {
        b.last_body = Some(t);
    }
    b.touched.push(sid);
    log.push(ok(format!("plate {} ({shape}) on the {} plane", doc.feature(fid).map(|f| f.name.clone()).unwrap_or_default(), plane.label())));
    Ok(())
}

/// Changes parameters of an existing feature by rebuilding it from its current values plus the new ones.
fn edit_feature(doc: &mut Document, b: &mut Batch, c: &Command, log: &mut Vec<LogLine>) -> Result<(), String> {
    let name = c.target.clone().or_else(|| c.name.clone()).ok_or("edit needs a target (feature name)")?;
    let fid = resolve_feature(doc, b, &name).ok_or_else(|| format!("there is no feature called '{name}'"))?;
    let f = doc.feature(fid).ok_or("the feature is gone")?.clone();
    let new = merged_params(c);
    // the current values in the same words "add" accepts
    let mut cur = current_params(doc, b, &f.kind).ok_or_else(|| format!("{} ({}) can't be edited by the Copilot; edit it on the right", f.name, f.kind.type_name()))?;
    let kind_name = cur.remove("__type").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    for (k, v) in &new {
        if k == "target" && c.target.is_some() {
            continue;
        }
        cur.insert(k.clone(), v.clone());
    }
    if kind_name == "Plate" {
        return Err("to change a sketched plate, use set_parameter on the parameters its dimensions use, or delete and re-add it".into());
    }
    let mut p = P::new(&cur);
    let edit_cmd = Command { op: c.op.clone(), ..Default::default() };
    let mut kind = make_feature(doc, b, &edit_cmd, &kind_name, &mut p)?;
    // rounded edges are set by fillet / chamfer, not by edit: keep them
    if let (FeatureKind::Box { edges: old, .. }, FeatureKind::Box { edges, .. }) = (&f.kind, &mut kind) {
        *edges = old.clone();
    }
    for k in new.keys() {
        if !p.used.contains(k) && k != "target" {
            log.push(warn(format!("{}: ignored unknown parameter '{k}'", f.name)));
        }
    }
    doc.feature_mut(fid).ok_or("the feature is gone")?.kind = kind;
    b.touched.push(fid);
    log.push(ok(format!("edited {}", f.name)));
    Ok(())
}

fn body_label(b: &Batch, id: BodyId) -> String {
    b.bodies.iter().find(|x| x.0 == id).map(|x| x.1.clone()).unwrap_or_else(|| format!("body {id}"))
}

/// A feature's values as "add" parameters (with `__type`); None for kinds made in the editor.
fn current_params(_doc: &Document, b: &Batch, k: &FeatureKind) -> Option<Map<String, Value>> {
    let v3 = |a: &[String; 3]| json!([a[0], a[1], a[2]]);
    let op_s = |o: &BodyOp| json!(match o {
        BodyOp::NewBody => "new",
        BodyOp::Join => "join",
        BodyOp::Cut => "cut",
        BodyOp::Intersect => "intersect",
    });
    let plane_s = |p: &PlaneKind| json!(format!("{p:?}"));
    let tgt = |m: &mut Map<String, Value>, t: &Option<BodyId>| {
        if let Some(t) = t {
            m.insert("target".into(), json!(body_label(b, *t)));
        }
    };
    let mut m = Map::new();
    match k {
        FeatureKind::Box { size, position, op, target, .. } => {
            m.insert("__type".into(), json!("Box"));
            m.insert("size".into(), v3(size));
            m.insert("position".into(), v3(position));
            m.insert("op".into(), op_s(op));
            tgt(&mut m, target);
        }
        FeatureKind::Cylinder { radius, height, axis, position, op, target } => {
            m.insert("__type".into(), json!("Cylinder"));
            m.insert("radius".into(), json!(radius));
            m.insert("height".into(), json!(height));
            m.insert("axis".into(), json!(axis.label()));
            m.insert("position".into(), v3(position));
            m.insert("op".into(), op_s(op));
            tgt(&mut m, target);
        }
        FeatureKind::Sphere { radius, position, op, target } => {
            m.insert("__type".into(), json!("Sphere"));
            m.insert("radius".into(), json!(radius));
            m.insert("position".into(), v3(position));
            m.insert("op".into(), op_s(op));
            tgt(&mut m, target);
        }
        FeatureKind::Torus { major, minor, axis, position, op, target } => {
            m.insert("__type".into(), json!("Torus"));
            m.insert("major".into(), json!(major));
            m.insert("minor".into(), json!(minor));
            m.insert("axis".into(), json!(axis.label()));
            m.insert("position".into(), v3(position));
            m.insert("op".into(), op_s(op));
            tgt(&mut m, target);
        }
        FeatureKind::Gear { module, teeth, thickness, bore, pressure, plane, position, op, target } => {
            m.insert("__type".into(), json!("Gear"));
            for (k, v) in [("module", module), ("teeth", teeth), ("thickness", thickness), ("bore", bore), ("pressure", pressure)] {
                m.insert(k.into(), json!(v));
            }
            m.insert("plane".into(), plane_s(plane));
            m.insert("position".into(), v3(position));
            m.insert("op".into(), op_s(op));
            tgt(&mut m, target);
        }
        FeatureKind::ServoMount { servo, thickness, margin, plane, position, op, target } => {
            m.insert("__type".into(), json!("ServoMount"));
            m.insert("servo".into(), json!(servo));
            m.insert("thickness".into(), json!(thickness));
            m.insert("margin".into(), json!(margin));
            m.insert("plane".into(), plane_s(plane));
            m.insert("position".into(), v3(position));
            m.insert("op".into(), op_s(op));
            tgt(&mut m, target);
        }
        FeatureKind::RobotLink { length, width, thickness, hole, lightening, plane, position, op, target } => {
            m.insert("__type".into(), json!("RobotLink"));
            for (k, v) in [("length", length), ("width", width), ("thickness", thickness), ("hole", hole), ("lightening", lightening)] {
                m.insert(k.into(), json!(v));
            }
            m.insert("plane".into(), plane_s(plane));
            m.insert("position".into(), v3(position));
            m.insert("op".into(), op_s(op));
            tgt(&mut m, target);
        }
        FeatureKind::Move { bodies, translate, axis, angle, copy } => {
            m.insert("__type".into(), json!("Move"));
            m.insert("bodies".into(), json!(bodies.iter().map(|x| body_label(b, *x)).collect::<Vec<_>>()));
            m.insert("translate".into(), v3(translate));
            m.insert("axis".into(), json!(axis.label()));
            m.insert("angle".into(), json!(angle));
            m.insert("copy".into(), json!(copy));
        }
        FeatureKind::Pattern { body, kind, count, join } => {
            m.insert("__type".into(), json!("Pattern"));
            m.insert("body".into(), json!(body_label(b, *body)));
            m.insert("count".into(), json!(count));
            m.insert("join".into(), json!(join));
            match kind {
                PatternKind::Linear { axis, spacing } => {
                    m.insert("pattern".into(), json!("linear"));
                    m.insert("axis".into(), json!(axis.label()));
                    m.insert("spacing".into(), json!(spacing));
                }
                PatternKind::Circular { axis, center, angle } => {
                    m.insert("pattern".into(), json!("circular"));
                    m.insert("axis".into(), json!(axis.label()));
                    m.insert("center".into(), v3(center));
                    m.insert("angle".into(), json!(angle));
                }
            }
        }
        FeatureKind::Mirror { body, plane, join } => {
            m.insert("__type".into(), json!("Mirror"));
            m.insert("body".into(), json!(body_label(b, *body)));
            m.insert("plane".into(), plane_s(plane));
            m.insert("join".into(), json!(join));
        }
        FeatureKind::Combine { target, tools, op, keep_tools } => {
            m.insert("__type".into(), json!("Combine"));
            m.insert("body".into(), json!(body_label(b, *target)));
            m.insert("tools".into(), json!(tools.iter().map(|x| body_label(b, *x)).collect::<Vec<_>>()));
            m.insert("op".into(), op_s(op));
            m.insert("keep_tools".into(), json!(keep_tools));
        }
        FeatureKind::Extrude { .. } => {
            m.insert("__type".into(), json!("Plate"));
        }
        FeatureKind::Hardware { part, size, length, plane, position, op, target } => {
            m.insert("__type".into(), json!("Hardware"));
            m.insert("part".into(), json!(part));
            m.insert("size".into(), json!(size));
            m.insert("length".into(), json!(length));
            m.insert("plane".into(), plane_s(plane));
            m.insert("position".into(), v3(position));
            m.insert("op".into(), op_s(op));
            tgt(&mut m, target);
        }
        FeatureKind::Shell { target, thickness, open_top, open_bottom } => {
            m.insert("__type".into(), json!("Shell"));
            m.insert("thickness".into(), json!(thickness));
            let open = match (open_top, open_bottom) {
                (true, true) => "both",
                (true, false) => "top",
                (false, true) => "bottom",
                _ => "none",
            };
            m.insert("open".into(), json!(open));
            tgt(&mut m, &Some(*target));
        }
        FeatureKind::Rib { start, end, plane, thickness, flip, target } => {
            m.insert("__type".into(), json!("Rib"));
            m.insert("start".into(), v3(start));
            m.insert("end".into(), v3(end));
            m.insert("plane".into(), plane_s(plane));
            m.insert("thickness".into(), json!(thickness));
            m.insert("flip".into(), json!(flip));
            tgt(&mut m, target);
        }
        FeatureKind::PrintFeature { part, size, length, width, undercut, plane, position, flip, target } => {
            m.insert("__type".into(), json!("PrintFeature"));
            m.insert("part".into(), json!(part.label()));
            m.insert("size".into(), json!(size));
            m.insert("length".into(), json!(length));
            m.insert("width".into(), json!(width));
            m.insert("undercut".into(), json!(undercut));
            m.insert("plane".into(), plane_s(plane));
            m.insert("position".into(), v3(position));
            m.insert("flip".into(), json!(flip));
            tgt(&mut m, target);
        }
        FeatureKind::Split { body, axis, at, joint, size } => {
            m.insert("__type".into(), json!("Split"));
            m.insert("axis".into(), json!(axis.label()));
            if !at.is_empty() {
                m.insert("at".into(), json!(at));
            }
            m.insert("joint".into(), json!(joint.label()));
            m.insert("size".into(), json!(size));
            m.insert("__body".into(), json!(body));
        }
        FeatureKind::ScrewHole { size, fit, depth, plane, position, target } => {
            m.insert("__type".into(), json!("ScrewHole"));
            m.insert("size".into(), json!(size));
            m.insert("fit".into(), json!(fit.label()));
            m.insert("depth".into(), json!(depth));
            m.insert("plane".into(), plane_s(plane));
            m.insert("position".into(), v3(position));
            tgt(&mut m, target);
        }
        _ => return None,
    }
    Some(m)
}

fn appearance<'a>(doc: &'a mut Document, id: BodyId) -> &'a mut Appearance {
    doc.appearance.entry(id).or_insert_with(|| Appearance { visible: true, ..Default::default() })
}

fn need_body(doc: &Document, b: &Batch, c: &Command) -> Result<BodyId, String> {
    let name = c.target.clone().or_else(|| c.name.clone()).unwrap_or_else(|| "selected".into());
    resolve_body(doc, b, &name).ok_or_else(|| format!("there is no body called '{name}'"))
}

/// Applies one command to the document; returns log lines for the chat.
pub fn apply(doc: &mut Document, b: &mut Batch, c: &Command) -> Vec<LogLine> {
    let mut log = vec![];
    if let Err(e) = apply_inner(doc, b, c, &mut log) {
        log.push(err(format!("{}: {e}", c.action)));
    }
    log
}

fn apply_inner(doc: &mut Document, b: &mut Batch, c: &Command, log: &mut Vec<LogLine>) -> Result<(), String> {
    let action = c.action.trim().to_ascii_lowercase();
    match action.as_str() {
        "add" | "add_feature" | "create" | "add_shape" | "add_part" => {
            let t = c.kind.clone().or_else(|| merged_params(c).get("type").and_then(|v| v.as_str().map(String::from))).ok_or("add needs a type")?;
            // small models write a screw size ("M3", "M4 hole") for a clearance hole
            let lt = t.to_ascii_lowercase();
            let is_print = ["boss", "pocket", "trap", "captive", "hinge", "snap", "clip", "latch", "teardrop", "printfeature", "print feature"].iter().any(|w| lt.contains(w));
            let hole_words = ["counterbore", "tapped", "heat", "insert", "screw hole", "screwhole", "hole wizard"];
            let is_screw_hole = !is_print && hole_words.iter().any(|w| lt.contains(w));
            let is_hardware = !is_print && !lt.contains("hole") && ["screw", "bolt", "nut", "washer", "standoff", "spacer", "bearing", "horn"].iter().any(|w| lt.contains(w));
            let screw = if is_screw_hole || is_hardware { None } else { screw_clearance(&t) };
            let kind_name = if is_print {
                "PrintFeature"
            } else if is_screw_hole {
                "ScrewHole"
            } else if is_hardware {
                "Hardware"
            } else if screw.is_some() {
                "Hole"
            } else {
                canonical_type(&t).ok_or_else(|| format!("unknown feature type '{t}' (use {})", TYPES.join(", ")))?
            };
            let mut params = merged_params(c);
            // "type": "Screw" / "608 bearing" / "counterbore": keep what was asked for
            if kind_name == "Hardware" && !params.contains_key("part") {
                params.insert("part".into(), json!(t));
            }
            if kind_name == "PrintFeature" && !params.contains_key("part") {
                params.insert("part".into(), json!(t));
            }
            if kind_name == "ScrewHole" && !params.contains_key("fit") {
                params.insert("fit".into(), json!(t));
            }
            if kind_name == "ScrewHole" && !params.contains_key("size") {
                if let Some(m) = t.split_whitespace().find_map(crate::hardware::metric) {
                    params.insert("size".into(), json!(m.name));
                }
            }
            if let Some(d) = screw {
                if !params.keys().any(|k| matches!(k.as_str(), "diameter" | "radius" | "d" | "r")) {
                    params.insert("diameter".into(), json!(d));
                }
            }
            let mut p = P::new(&params);
            p.used.push("type".into());
            let kind = make_feature(doc, b, c, kind_name, &mut p)?;
            for k in p.unused() {
                log.push(warn(format!("{kind_name}: ignored unknown parameter '{k}'")));
            }
            let makes = makes_new_body(&kind);
            let changed = changed_body(&kind);
            let fid = doc.add(kind);
            name_new(doc, b, fid, c.name.as_ref(), makes, log);
            if !makes {
                if let Some(t) = changed {
                    b.last_body = Some(t);
                }
            }
            log.push(ok(format!("added {kind_name} {}", doc.feature(fid).map(|f| f.name.clone()).unwrap_or_default())));
        }
        "plate" | "sketch_plate" | "extrude_profile" | "sketch" => make_plate(doc, b, c, log)?,
        "edit" | "set_params" | "modify" | "change" | "update" => edit_feature(doc, b, c, log)?,
        "set_parameter" | "set_param" | "parameter" | "add_parameter" => {
            let params = merged_params(c);
            let name = c.name.clone().or_else(|| c.target.clone()).ok_or("set_parameter needs a name")?;
            let name = name.trim().to_string();
            if !crate::expr::valid_name(&name) {
                return Err(format!("'{name}' is not a valid parameter name (letters, digits and _)"));
            }
            let value = c.value.as_ref().or(params.get("value")).and_then(expr_of).ok_or("set_parameter needs a value")?;
            let comment = params.get("comment").and_then(|v| v.as_str()).map(String::from);
            match doc.params.iter_mut().find(|p| p.name == name) {
                Some(p) => {
                    p.expr = value.clone();
                    if let Some(cm) = comment {
                        p.comment = cm;
                    }
                }
                None => doc.params.push(Param { name: name.clone(), expr: value.clone(), comment: comment.unwrap_or_default() }),
            }
            let (_, errors) = doc.vars();
            if let Some(e) = errors.iter().find(|e| e.contains(&name)) {
                log.push(warn(e.clone()));
            } else {
                log.push(ok(format!("{name} = {value}")));
            }
        }
        "delete" | "remove" => {
            let name = c.target.clone().or_else(|| c.name.clone()).unwrap_or_else(|| "selected".into());
            if let Some(i) = doc.joints.iter().position(|j| norm(&j.name) == norm(&name)) {
                let j = doc.joints.remove(i);
                log.push(ok(format!("deleted joint {}", j.name)));
                return Ok(());
            }
            if let Some(i) = doc.params.iter().position(|p| norm(&p.name) == norm(&name)) {
                let p = doc.params.remove(i);
                log.push(ok(format!("deleted parameter {}", p.name)));
                return Ok(());
            }
            let fid = resolve_feature(doc, b, &name).ok_or_else(|| format!("there is no feature or body called '{name}'"))?;
            let fname = doc.feature(fid).map(|f| f.name.clone()).ok_or_else(|| format!("there is no feature called '{name}'"))?;
            doc.delete(fid);
            b.bodies.retain(|(id, _)| id / 100 != fid);
            if b.last_body.is_some_and(|x| x / 100 == fid) {
                b.last_body = b.bodies.last().map(|x| x.0);
            }
            b.names.retain(|_, f| *f != fid);
            log.push(ok(format!("deleted {fname}")));
        }
        "rename" => {
            let name = c.target.clone().ok_or("rename needs a target")?;
            let new = c.name.clone().or_else(|| c.value.as_ref().and_then(|v| v.as_str().map(String::from))).ok_or("rename needs the new name")?;
            if let Some(j) = doc.joints.iter_mut().find(|j| norm(&j.name) == norm(&name)) {
                j.name = new.clone();
            } else if let Some((id, _)) = b.bodies.iter().find(|(_, n)| norm(n) == norm(&name)).cloned() {
                appearance(doc, id).name = Some(new.clone());
                for x in b.bodies.iter_mut().filter(|x| x.0 == id) {
                    x.1 = new.clone();
                }
            } else {
                let fid = resolve_feature(doc, b, &name).ok_or_else(|| format!("there is nothing called '{name}'"))?;
                doc.feature_mut(fid).ok_or("gone")?.name = new.clone();
                b.names.insert(norm(&new), fid);
            }
            log.push(ok(format!("renamed {name} to {new}")));
        }
        "suppress" | "unsuppress" => {
            let name = c.target.clone().or_else(|| c.name.clone()).ok_or("suppress needs a target")?;
            let fid = resolve_feature(doc, b, &name).ok_or_else(|| format!("there is no feature called '{name}'"))?;
            let on = if action == "unsuppress" { false } else { c.value.as_ref().and_then(as_bool).unwrap_or(true) };
            doc.feature_mut(fid).ok_or("gone")?.suppressed = on;
            log.push(ok(format!("{} {name}", if on { "suppressed" } else { "unsuppressed" })));
        }
        "set_color" | "color" | "colour" | "paint" => {
            let id = need_body(doc, b, c)?;
            let v = c.color.clone().or_else(|| c.value.clone()).or_else(|| merged_params(c).get("color").cloned()).ok_or("set_color needs a color")?;
            let col = parse_color(&v).ok_or_else(|| format!("unknown colour {v}"))?;
            appearance(doc, id).color = Some(col);
            log.push(ok(format!("{} is now {v}", body_label(b, id))));
        }
        "set_material" | "material" => {
            let id = need_body(doc, b, c)?;
            let v = c.value.clone().or_else(|| merged_params(c).get("material").cloned()).and_then(|v| v.as_str().map(String::from)).ok_or("set_material needs a value")?;
            let l = v.to_ascii_lowercase();
            let i = MATERIALS.iter().position(|(n, _)| n.to_ascii_lowercase() == l || n.to_ascii_lowercase().starts_with(&l) || (l.starts_with("alumin") && n.starts_with("Alumin"))).ok_or_else(|| {
                format!("unknown material '{v}' (use {})", MATERIALS.iter().map(|m| m.0).collect::<Vec<_>>().join(", "))
            })?;
            appearance(doc, id).material = i;
            log.push(ok(format!("{} is {}", body_label(b, id), MATERIALS[i].0)));
        }
        "fillet" | "chamfer" | "round" | "bevel" | "round_edges" => {
            let name = c.target.clone().or_else(|| c.name.clone()).unwrap_or_else(|| "selected".into());
            let fid = resolve_feature(doc, b, &name).ok_or_else(|| format!("there is no body or feature called '{name}'"))?;
            let params = merged_params(c);
            let mut p = P::new(&params);
            let size = c.value.as_ref().or_else(|| p.get(&["radius", "size", "distance", "value", "r", "d"])).and_then(expr_of).ok_or("needs a size (value, in mm)")?;
            let which = p.get(&["edges", "edge", "where", "which"]).and_then(|v| v.as_str().map(|s| s.to_ascii_lowercase())).unwrap_or_else(|| "corners".into());
            let bevel = matches!(action.as_str(), "chamfer" | "bevel") || p.get(&["kind", "style"]).and_then(|v| v.as_str()).is_some_and(|s| s.to_ascii_lowercase().starts_with("cham") || s.to_ascii_lowercase().starts_with("bev"));
            let f = doc.feature_mut(fid).ok_or("the feature is gone")?;
            let fname = f.name.clone();
            let edges = match &mut f.kind {
                FeatureKind::Box { edges, .. } | FeatureKind::Extrude { edges, .. } => edges,
                k => return Err(format!("{fname} is a {}; only boxes and sketched plates (extrudes) can be rounded", k.type_name())),
            };
            let (corner, top, bottom) = match which.as_str() {
                "top" => (false, true, false),
                "bottom" => (false, false, true),
                "both" | "top_bottom" | "top and bottom" | "faces" => (false, true, true),
                "all" | "every" | "everything" => (true, true, true),
                _ => (true, false, false),
            };
            if corner {
                edges.corner = size.clone();
                edges.corner_chamfer = bevel;
            }
            if top || bottom {
                edges.edge = size.clone();
                edges.edge_chamfer = bevel;
                edges.top = top;
                edges.bottom = bottom;
            }
            b.touched.push(fid);
            log.push(ok(format!("{} the {which} of {fname} by {size} mm", if bevel { "bevelled" } else { "rounded" })));
        }
        "hide" | "show" => {
            let id = need_body(doc, b, c)?;
            appearance(doc, id).visible = action == "show";
            log.push(ok(format!("{} {}", if action == "show" { "showing" } else { "hid" }, body_label(b, id))));
        }
        "add_joint" | "joint" => {
            let params = merged_params(c);
            let mut p = P::new(&params);
            let child_name = c.target.clone().or_else(|| p.get(&["child", "body", "moving"]).and_then(|v| v.as_str().map(String::from))).ok_or("add_joint needs target (the moving body)")?;
            let child = resolve_body(doc, b, &child_name).ok_or_else(|| format!("there is no body called '{child_name}'"))?;
            let parent = match p.get(&["parent", "on", "base"]).and_then(|v| v.as_str()) {
                Some(n) if !matches!(norm(n).as_str(), "" | "ground" | "none" | "world") => Some(resolve_body(doc, b, n).ok_or_else(|| format!("there is no body called '{n}'"))?),
                _ => None,
            };
            if parent == Some(child) {
                return Err("a body can't be jointed to itself".into());
            }
            let kind_s = c.kind.clone().or_else(|| p.get(&["kind", "joint", "joint_type"]).and_then(|v| v.as_str().map(String::from))).unwrap_or_else(|| "revolute".into()).to_ascii_lowercase();
            let kind = if kind_s.starts_with("sli") || kind_s.starts_with("pris") || kind_s.starts_with("lin") { JointKind::Slider } else { JointKind::Revolute };
            let origin = match p.get(&["origin", "position", "pivot", "at", "center"]) {
                Some(v) => {
                    let a = vec3_of(v).ok_or("origin should be [x, y, z]")?;
                    let (vars, _) = doc.vars();
                    let ev = |e: &str| crate::expr::eval(e, &vars).map_err(|x| format!("origin {e}: {x}"));
                    [ev(&a[0])?, ev(&a[1])?, ev(&a[2])?]
                }
                None => [0.0; 3],
            };
            let axis = p.axis(Axis::Y)?;
            let (dmin, dmax) = if kind == JointKind::Slider { (0.0, 50.0) } else { (-180.0, 180.0) };
            let min = p.get(&["min", "lower", "from"]).and_then(num).unwrap_or(dmin);
            let max = p.get(&["max", "upper", "to"]).and_then(num).unwrap_or(dmax);
            let value = c.value.as_ref().and_then(num).or_else(|| p.get(&["value", "angle"]).and_then(num)).unwrap_or(0.0).clamp(min.min(max), max.max(min));
            let id = doc.new_id();
            let name = c.name.clone().unwrap_or_else(|| format!("Joint{}", doc.joints.len() + 1));
            doc.joints.push(Joint { id, name: name.clone(), kind, parent, child, origin, axis, value, min: min.min(max), max: max.max(min) });
            log.push(ok(format!("joint {name}: {} on {}", body_label(b, child), parent.map(|x| body_label(b, x)).unwrap_or_else(|| "the ground".into()))));
        }
        "set_joint" | "move_joint" => {
            let name = c.target.clone().or_else(|| c.name.clone()).ok_or("set_joint needs a target (joint name)")?;
            let v = c.value.as_ref().and_then(num).or_else(|| merged_params(c).get("value").and_then(num)).ok_or("set_joint needs a value")?;
            let j = doc.joints.iter_mut().find(|j| norm(&j.name) == norm(&name)).ok_or_else(|| format!("there is no joint called '{name}'"))?;
            j.value = v.clamp(j.min, j.max);
            if (j.value - v).abs() > 1e-9 {
                log.push(warn(format!("{} is limited to {} .. {}", j.name, j.min, j.max)));
            }
            log.push(ok(format!("{} = {}", j.name, j.value)));
        }
        "load_sample" | "load_example" | "sample" => {
            let n = c.name.clone().or_else(|| c.value.as_ref().and_then(|v| v.as_str().map(String::from))).or_else(|| c.target.clone()).unwrap_or_default();
            let key = n.trim().to_ascii_lowercase().replace([' ', '-'], "_");
            let d = crate::examples::sample(&key).ok_or_else(|| format!("no sample '{n}' (use {})", crate::examples::SAMPLES.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")))?;
            *doc = d;
            *b = Batch { selected: None, replaced: true, app: std::mem::take(&mut b.app), ..Default::default() };
            let m = model::replay(doc);
            b.bodies = m.bodies.iter().map(|x| (x.id, display_name(doc, x.id, &x.name))).collect();
            b.app.push(AppAction::Frame);
            log.push(ok(format!("loaded the {key} sample")));
        }
        "clear" | "new" | "reset" => {
            *doc = Document::default();
            *b = Batch { replaced: true, app: std::mem::take(&mut b.app), ..Default::default() };
            log.push(ok("started a new design"));
        }
        "frame" | "fit" | "zoom" => b.app.push(AppAction::Frame),
        "undo" => b.app.push(AppAction::Undo),
        "redo" => b.app.push(AppAction::Redo),
        "chat" | "answer" | "reply" | "none" => {}
        other => return Err(format!("unknown action '{other}'")),
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Describing and checking the design
// ---------------------------------------------------------------------------------------

/// The design as text for the prompt: parameters, timeline, bodies (with sizes) and joints.
pub fn scene_summary(doc: &Document, m: &Model) -> String {
    let mut s = String::new();
    if doc.features.is_empty() && doc.params.is_empty() {
        return "(empty design)".into();
    }
    if !doc.params.is_empty() {
        s += "Parameters:\n";
        for p in &doc.params {
            let v = m.vars.get(&p.name).map(|v| format!(" = {}", crate::expr::fmt(*v))).unwrap_or_default();
            s += &format!("- {} = {}{v}{}\n", p.name, p.expr, if p.comment.is_empty() { String::new() } else { format!("  ({})", p.comment) });
        }
    }
    s += "Timeline:\n";
    let names = Batch::new(doc, m, None);
    for (i, f) in doc.features.iter().enumerate() {
        let state = if f.suppressed {
            " [suppressed]".to_string()
        } else if i >= doc.active_len() {
            " [rolled back]".to_string()
        } else if let Some(e) = m.errors.get(&f.id) {
            format!(" [ERROR: {e}]")
        } else {
            String::new()
        };
        let detail = match current_params(doc, &names, &f.kind) {
            Some(mut p) => {
                p.remove("__type");
                if p.is_empty() {
                    String::new()
                } else {
                    format!(" {}", Value::Object(p))
                }
            }
            None => String::new(),
        };
        s += &format!("- {} ({}){detail}{state}\n", f.name, f.kind.type_name());
    }
    if !m.bodies.is_empty() {
        s += "Bodies (bounding boxes in mm):\n";
        for b in &m.bodies {
            let name = display_name(doc, b.id, &b.name);
            let bb = b.geo.bounds().map(|(a, c)| format!("min [{:.1}, {:.1}, {:.1}] max [{:.1}, {:.1}, {:.1}]", a.x, a.y, a.z, c.x, c.y, c.z)).unwrap_or_default();
            let made = doc.feature(b.from).map(|f| f.name.clone()).unwrap_or_default();
            let ap = doc.appearance.get(&b.id);
            let mat = ap.map(|a| MATERIALS[a.material.min(MATERIALS.len() - 1)].0).unwrap_or("PLA");
            let hidden = if ap.is_some_and(|a| !a.visible) { ", hidden" } else { "" };
            s += &format!("- {name} (made by {made}, {mat}{hidden}): {bb}\n");
        }
    }
    if !doc.joints.is_empty() {
        s += "Joints:\n";
        let names: HashMap<BodyId, String> = m.bodies.iter().map(|b| (b.id, display_name(doc, b.id, &b.name))).collect();
        for j in &doc.joints {
            let nm = |id: BodyId| names.get(&id).cloned().unwrap_or_else(|| "?".into());
            s += &format!(
                "- {} ({:?}): {} on {}, origin {:?}, axis {}, value {} in {}..{}\n",
                j.name,
                j.kind,
                nm(j.child),
                j.parent.map(nm).unwrap_or_else(|| "ground".into()),
                j.origin,
                j.axis.label(),
                j.value,
                j.min,
                j.max
            );
        }
    }
    s
}

/// Problems worth sending back to the model after an answer.
pub fn check_design(doc: &Document, m: &Model, b: &Batch) -> Vec<String> {
    let mut out = vec![];
    for e in &m.param_errors {
        out.push(e.clone());
    }
    for f in &doc.features {
        if let Some(e) = m.errors.get(&f.id) {
            if b.touched.contains(&f.id) || b.replaced {
                out.push(format!("{} ({}): {e}", f.name, f.kind.type_name()));
            }
        }
    }
    for j in &doc.joints {
        if m.body(j.child).is_none() {
            out.push(format!("joint {}: its body no longer exists", j.name));
        }
    }
    for body in &m.bodies {
        if !b.touched.iter().any(|f| *f == body.from) {
            continue;
        }
        if let Some((mn, _)) = body.geo.bounds() {
            if mn.y < -0.5 && !doc.joints.iter().any(|j| j.child == body.id) {
                out.push(format!("{} goes {:.1} mm below the ground (y = 0)", display_name(doc, body.id, &body.name), -mn.y));
            }
        }
    }
    if !doc.features.is_empty() && m.bodies.is_empty() && m.errors.is_empty() {
        out.push("the design has no bodies".into());
    }
    out
}

// ---------------------------------------------------------------------------------------
// Instant rules (no model)
// ---------------------------------------------------------------------------------------

/// Is this a question about the 3D printer's live status ("how's my print going?")? Those are
/// answered from the printer connection, without a model.
pub fn asks_printer_status(text: &str) -> bool {
    let t = text.trim().trim_end_matches(['?', '.', '!']).to_ascii_lowercase().replace('\u{2019}', "'");
    const PHRASES: [&str; 12] = [
        "printer status",
        "print status",
        "print progress",
        "how is my print",
        "how's my print",
        "hows my print",
        "how is the print",
        "how's the print",
        "is my print done",
        "is the print done",
        "is my print finished",
        "is the print finished",
    ];
    if PHRASES.iter().any(|p| t.contains(p)) {
        return true;
    }
    t.contains("printer") && ["doing", "status", "progress", "time left", "temperature", "how long"].iter().any(|w| t.contains(w))
}

/// Simple requests handled without a model.
pub fn parse_simple(text: &str) -> Option<Vec<Command>> {
    let t = text.trim().trim_end_matches(['.', '!']).to_ascii_lowercase();
    let words: Vec<&str> = t.split_whitespace().collect();
    let cmd = |action: &str| Command { action: action.into(), ..Default::default() };
    let with_target = |action: &str, target: &str| Command { action: action.into(), target: Some(target.into()), ..Default::default() };
    let rest = |n: usize| -> String { words.iter().skip(n).copied().collect::<Vec<_>>().join(" ") };
    let target_of = |s: String| -> String {
        match s.as_str() {
            "" | "it" | "this" | "that" => "selected".to_string(),
            other => other.trim_start_matches("the ").trim_end_matches(" body").to_string(),
        }
    };
    match words.as_slice() {
        ["undo"] | ["undo", "that"] | ["undo", "it"] => return Some(vec![cmd("undo")]),
        ["redo"] | ["redo", "that"] => return Some(vec![cmd("redo")]),
        ["frame"] | ["frame", "it"] | ["frame", "all"] | ["zoom", "to", "fit"] | ["fit", "view"] | ["fit"] => return Some(vec![cmd("frame")]),
        ["clear"] | ["clear", "all"] | ["start", "over"] | ["new", "design"] => return Some(vec![cmd("clear")]),
        _ => {}
    }
    match words.first().copied() {
        Some("delete") | Some("remove") if words.len() <= 4 => return Some(vec![with_target("delete", &target_of(rest(1)))]),
        Some("hide") if words.len() <= 4 => return Some(vec![with_target("hide", &target_of(rest(1)))]),
        Some("show") if words.len() <= 4 && words.get(1) != Some(&"me") => return Some(vec![with_target("show", &target_of(rest(1)))]),
        _ => {}
    }
    // "make it red", "colour it light blue", "paint forearm green"
    let color_form = match words.as_slice() {
        ["make", who, ..] | ["color", who, ..] | ["colour", who, ..] | ["paint", who, ..] => Some((*who, rest(2))),
        _ => None,
    };
    if let Some((who, col)) = color_form.filter(|(w, _)| !matches!(*w, "a" | "an" | "the" | "some" | "me")) {
        let col = col.trim_start_matches("in ").to_string();
        if parse_color(&json!(col)).is_some() {
            let mut c = with_target("set_color", &target_of(who.to_string()));
            c.color = Some(json!(col));
            return Some(vec![c]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(doc: &mut Document, answer: &str) -> (Batch, Vec<LogLine>) {
        let m = model::replay(doc);
        let mut b = Batch::new(doc, &m, None);
        let (_, cmds) = parse_ai_content(answer).unwrap();
        let mut log = vec![];
        for c in &cmds {
            log.extend(apply(doc, &mut b, c));
        }
        (b, log)
    }

    fn errors(log: &[LogLine]) -> Vec<&LogLine> {
        log.iter().filter(|l| l.level != Level::Ok).collect()
    }

    #[test]
    fn hardware_and_screw_holes() {
        let mut doc = Document::default();
        let (_, log) = run(
            &mut doc,
            r#"{"reply":"ok","commands":[
              {"action":"add","type":"Box","name":"Plate","params":{"size":[60,5,40],"position":[0,0,0]}},
              {"action":"add","type":"M3 counterbore","params":{"depth":5,"position":[20,5,0]},"target":"Plate"},
              {"action":"add","type":"ScrewHole","params":{"size":"M4","fit":"heat-set insert","depth":5,"position":[-20,5,0]},"target":"Plate"},
              {"action":"add","type":"Screw","name":"Bolt","params":{"size":"M3","length":10,"position":[20,5,0]}},
              {"action":"add","type":"608 bearing","name":"Bearing","params":{"position":[0,5,0]}},
              {"action":"add","type":"Hardware","name":"Servo","params":{"part":"servo","size":"sg90","position":[0,30,0]}}]}"#,
        );
        assert!(errors(&log).is_empty(), "{log:?}");
        use crate::hardware::HoleFit;
        assert!(matches!(&doc.features[1].kind, FeatureKind::ScrewHole { size, fit: HoleFit::Counterbore, .. } if size == "M3"));
        assert!(matches!(&doc.features[2].kind, FeatureKind::ScrewHole { size, fit: HoleFit::HeatSet, .. } if size == "M4"));
        assert!(matches!(&doc.features[3].kind, FeatureKind::Hardware { part, size, length, .. } if part == "Screw" && size == "M3" && length == "10"));
        assert!(matches!(&doc.features[4].kind, FeatureKind::Hardware { part, size, .. } if part == "Bearing" && size == "608"));
        assert!(matches!(&doc.features[5].kind, FeatureKind::Hardware { part, size, .. } if part == "Servo" && size == "SG90"));
        let m = model::replay(&doc);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(m.bodies.len(), 4, "plate, screw, bearing, servo");
        let plate = &m.bodies[0].geo;
        assert!(plate.is_closed_manifold());
        assert!((plate.volume() as f64) < 60.0 * 5.0 * 40.0 - 40.0, "the holes removed material: {}", plate.volume());
        // a plain "M3" hole still means a clearance hole cylinder
        let (_, log) = run(&mut doc, r#"{"reply":"","commands":[{"action":"add","type":"M3","params":{"depth":5,"position":[0,5,15]},"target":"Plate"}]}"#);
        assert!(errors(&log).is_empty(), "{log:?}");
        assert!(matches!(doc.features.last().unwrap().kind, FeatureKind::Cylinder { op: BodyOp::Cut, .. }));
    }

    #[test]
    fn fillet_and_chamfer_actions() {
        let mut doc = Document::default();
        let (_, log) = run(
            &mut doc,
            r#"{"reply":"ok","commands":[
              {"action":"add","type":"Box","name":"Plate","params":{"size":[60,4,40],"position":[0,0,0]}},
              {"action":"fillet","target":"Plate","value":5},
              {"action":"chamfer","target":"Plate","value":1,"params":{"edges":"top"}},
              {"action":"edit","target":"Plate","params":{"size":[80,4,40]}}]}"#,
        );
        assert!(errors(&log).is_empty(), "{log:?}");
        let FeatureKind::Box { edges, size, .. } = &doc.features[0].kind else { panic!() };
        assert_eq!(size[0], "80");
        assert_eq!((edges.corner.as_str(), edges.corner_chamfer), ("5", false));
        assert_eq!((edges.edge.as_str(), edges.edge_chamfer, edges.top, edges.bottom), ("1", true, true, false));
        let m = model::replay(&doc);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        let g = &m.bodies[0].geo;
        assert!(g.is_closed_manifold());
        assert!((g.volume() as f64) < 80.0 * 4.0 * 40.0);
        // a cylinder can't be filleted
        let (_, log) = run(&mut doc, r#"{"reply":"","commands":[{"action":"add","type":"Cylinder","name":"Pin","params":{"radius":3,"height":10}},{"action":"fillet","target":"Pin","value":1}]}"#);
        assert_eq!(errors(&log).len(), 1, "{log:?}");
    }

    #[test]
    fn schema_lists_every_action() {
        let s = command_schema();
        let acts = s["properties"]["commands"]["items"]["properties"]["action"]["enum"].as_array().unwrap();
        assert_eq!(acts.len(), ACTIONS.len());
        for t in TYPES {
            assert!(system_prompt("").contains(&format!("- {t}")) || system_prompt("").contains(&format!(" {t}:")) || system_prompt("").contains(t), "{t} missing from the prompt");
        }
        assert!(system_prompt_compact("x").len() * 2 < system_prompt("x").len());
    }

    #[test]
    fn worked_examples_build_clean_designs() {
        for answer in [EXAMPLE_ANSWER, EXAMPLE_ANSWER_COMPACT] {
            let mut doc = Document::default();
            let (b, log) = run(&mut doc, answer);
            assert!(errors(&log).is_empty(), "{log:?}");
            let m = model::replay(&doc);
            assert!(m.errors.is_empty(), "{:?}", m.errors);
            assert_eq!(m.bodies.len(), 1, "everything joins into one body");
            assert!(m.bodies[0].geo.is_closed_manifold());
            assert!(check_design(&doc, &m, &b).is_empty(), "{:?}", check_design(&doc, &m, &b));
        }
        // the plate example is parametric: widening the plate parameter widens the body
        let mut doc = Document::default();
        run(&mut doc, EXAMPLE_ANSWER);
        let w0 = model::replay(&doc).bodies[0].geo.bounds().unwrap();
        doc.params.iter_mut().find(|p| p.name == "plate_w").unwrap().expr = "80".into();
        let w1 = model::replay(&doc).bodies[0].geo.bounds().unwrap();
        assert!(((w1.1.x - w1.0.x) - (w0.1.x - w0.0.x) - 20.0).abs() < 0.5);
        assert_eq!(doc.appearance.values().next().unwrap().material, 1);
    }

    #[test]
    fn lenient_parsing_of_small_model_habits() {
        let mut doc = Document::default();
        // parameters at the top level, numbers as strings, odd type and op words, a 2D position
        let (_, log) = run(
            &mut doc,
            r#"```json
            {"reply":"ok","commands":[
              {"action":"add","type":"cube","name":"Base","width":"50","height":10,"depth":50},
              {"action":"add","type":"drill","target":"Base","diameter":"5","depth":20,"position":[0,-5,0]},
              {"action":"add","type":"spur gear","name":"G","teeth":"20","module":2,"plane":"ground","center":{"x":0,"y":10,"z":0},"op":"union","target":"Base"}
            ]}```"#,
        );
        assert!(errors(&log).is_empty(), "{log:?}");
        let m = model::replay(&doc);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(m.bodies.len(), 1);
        // bare array, single command, think block
        assert_eq!(parse_ai_content(r#"<think>hmm</think>[{"action":"undo"}]"#).unwrap().1.len(), 1);
        assert_eq!(parse_ai_content(r#"{"action":"frame"}"#).unwrap().1[0].action, "frame");
        assert!(parse_ai_content("I can't do that").is_err());
    }

    #[test]
    fn stream_parser_emits_commands_as_they_close() {
        let mut p = StreamParser::default();
        let mut got = vec![];
        for chunk in EXAMPLE_ANSWER.as_bytes().chunks(17) {
            got.extend(p.push(&String::from_utf8_lossy(chunk)));
        }
        let (_, all) = parse_ai_content(EXAMPLE_ANSWER).unwrap();
        assert_eq!(got, all);
        assert!(p.reply_so_far().starts_with("Built a 60 x 40"));
    }

    #[test]
    fn every_action_does_something_sensible() {
        let mut doc = crate::examples::sample("robot_arm").unwrap();
        let (b, log) = run(
            &mut doc,
            r##"{"reply":"","commands":[
              {"action":"set_parameter","name":"link1","value":"130"},
              {"action":"set_parameter","name":"grip","value":"link2 / 4","comment":"gripper size"},
              {"action":"edit","target":"Forearm","params":{"width":"w + 4"}},
              {"action":"set_color","target":"Forearm","color":"#3366ff"},
              {"action":"set_material","target":"Upper arm","value":"aluminium"},
              {"action":"hide","target":"Servo mount"},
              {"action":"rename","target":"Base","name":"Pedestal"},
              {"action":"set_joint","target":"Elbow","value":-200},
              {"action":"add","type":"Pattern","target":"Elbow gear","params":{"pattern":"linear","count":2,"spacing":40,"axis":"Z"}},
              {"action":"add","type":"Mirror","target":"Servo mount","params":{"plane":"side"}},
              {"action":"add","type":"Move","target":"last","params":{"translate":[0,0,30]}},
              {"action":"add_joint","name":"Wrist","type":"revolute","target":"Forearm","params":{"parent":"Upper arm","origin":["link1 + link2", 80, 0],"axis":"Z","min":-90,"max":90}},
              {"action":"suppress","target":"Move1","value":true},
              {"action":"delete","target":"Wrist"},
              {"action":"frame"},{"action":"undo"},{"action":"chat"}
            ]}"##,
        );
        let errs = errors(&log);
        assert_eq!(errs.len(), 1, "{log:?}");
        assert!(errs[0].text.contains("limited"), "{errs:?}");
        assert_eq!(b.app, vec![AppAction::Frame, AppAction::Undo]);
        let m = model::replay(&doc);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(doc.joints.iter().find(|j| j.name == "Elbow").unwrap().value, -150.0);
        assert!(doc.appearance.values().any(|a| a.name.as_deref() == Some("Pedestal")));
        assert!(doc.features.iter().any(|f| f.suppressed));
        // the forearm link really got wider
        let fa = doc.features.iter().find(|f| f.name == "RobotLink2").unwrap();
        assert!(matches!(&fa.kind, FeatureKind::RobotLink { width, .. } if width == "w + 4"));
    }

    #[test]
    fn plates_with_holes_and_polygons() {
        let mut doc = Document::default();
        let (_, log) = run(
            &mut doc,
            r#"{"reply":"","commands":[
              {"action":"set_parameter","name":"t","value":"5"},
              {"action":"plate","name":"Bracket","params":{"shape":"rect","plane":"top","width":80,"height":50,"thickness":"t",
                "holes":[{"center":[-30,-15],"diameter":4.3},{"center":[30,-15],"diameter":4.3},{"center":[0,10],"diameter":"t * 2"}]}},
              {"action":"plate","name":"Fin","params":{"shape":"polygon","plane":"front","offset":-2,"points":[[-20,3],[20,3],[0,40]],"thickness":4},"op":"join","target":"Bracket"},
              {"action":"plate","params":{"shape":"circle","plane":"top","diameter":10,"center":[30,15],"thickness":20,"direction":"symmetric"},"op":"cut"}
            ]}"#,
        );
        assert!(errors(&log).is_empty(), "{log:?}");
        let m = model::replay(&doc);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(m.bodies.len(), 1);
        assert!(m.bodies[0].geo.is_closed_manifold());
        // 80 x 50 x 5 minus three holes and a cut, plus the fin: well under the full block
        let v = m.bodies[0].geo.volume();
        assert!(v > 15_000.0 && v < 80.0 * 50.0 * 5.0 + 3000.0, "{v}");
    }

    #[test]
    fn bad_commands_explain_themselves() {
        let mut doc = Document::default();
        let (_, log) = run(
            &mut doc,
            r#"{"reply":"","commands":[
              {"action":"add","type":"Spaceship"},
              {"action":"add","type":"Box","params":{"size":[10,10,10],"wobble":3}},
              {"action":"add","type":"Box","op":"cut","target":"Nothing"},
              {"action":"set_color","target":"last","color":"plaid"},
              {"action":"add","type":"ServoMount","params":{"servo":"XYZ1"}},
              {"action":"fly"}
            ]}"#,
        );
        let lv: Vec<Level> = log.iter().map(|l| l.level).collect();
        assert_eq!(lv, vec![Level::Error, Level::Warn, Level::Ok, Level::Error, Level::Error, Level::Error, Level::Error], "{log:?}");
        assert!(log[0].text.contains("Spaceship"));
        assert!(log[1].text.contains("wobble"));
    }

    #[test]
    fn checks_report_broken_features() {
        let mut doc = Document::default();
        let (b, _) = run(
            &mut doc,
            r#"{"reply":"","commands":[
              {"action":"add","type":"Box","name":"A","params":{"size":[10,10,10],"position":[0,-20,0]}},
              {"action":"add","type":"Hole","params":{"diameter":3,"position":[500,0,0]}},
              {"action":"set_parameter","name":"bad","value":"nope + 1"}
            ]}"#,
        );
        let m = model::replay(&doc);
        let p = check_design(&doc, &m, &b);
        assert!(p.iter().any(|x| x.contains("below the ground")), "{p:?}");
        assert!(p.iter().any(|x| x.contains("does not touch")), "{p:?}");
        assert!(p.iter().any(|x| x.contains("bad")), "{p:?}");
    }

    #[test]
    fn scene_summary_lists_everything() {
        let doc = crate::examples::sample("robot_arm").unwrap();
        let m = model::replay(&doc);
        let s = scene_summary(&doc, &m);
        for want in ["link1 = ", "RobotLink1 (RobotLink)", "Forearm (made by", "Elbow (Revolute)", "max ["] {
            assert!(s.contains(want), "{want} missing:\n{s}");
        }
        assert_eq!(scene_summary(&Document::default(), &Model::default()), "(empty design)");
    }

    #[test]
    fn instant_rules_and_quick_edits() {
        assert_eq!(parse_simple("undo").unwrap()[0].action, "undo");
        let c = &parse_simple("make it light blue").unwrap()[0];
        assert_eq!((c.action.as_str(), c.target.as_deref()), ("set_color", Some("selected")));
        assert_eq!(parse_simple("paint forearm green").unwrap()[0].target.as_deref(), Some("forearm"));
        assert_eq!(parse_simple("hide the servo mount").unwrap()[0].target.as_deref(), Some("servo mount"));
        assert!(parse_simple("make a robot gripper").is_none());
        assert_eq!(screw_clearance("M3"), Some(3.2));
        assert_eq!(screw_clearance("m2.5 screw hole"), Some(2.7));
        assert_eq!(screw_clearance("motor"), None);
        let mut doc = Document::default();
        let (_, log) = run(&mut doc, r#"{"reply":"","commands":[{"action":"add","type":"Box","name":"P","params":{"size":[20,4,20]}},{"action":"add","type":"M3","params":{"position":[0,-1,0],"depth":6},"target":"P"}]}"#);
        assert!(errors(&log).is_empty(), "{log:?}");
        assert!(matches!(&doc.features[1].kind, FeatureKind::Cylinder { radius, op: BodyOp::Cut, .. } if radius == "1.6"));
        assert!(is_quick_edit("make the forearm longer", false));
        assert!(!is_quick_edit("make the forearm longer", true));
        assert!(!is_quick_edit("design a hexapod robot leg", false));
    }

    #[test]
    fn print_ready_features_and_splits() {
        let mut doc = Document::default();
        let (_, log) = run(
            &mut doc,
            r#"{"reply":"ok","commands":[
              {"action":"add","type":"Box","name":"Arm","params":{"size":[400,20,30],"position":[0,0,0]}},
              {"action":"add","type":"heat-set insert boss","params":{"size":"M3","height":6,"position":[100,20,0]},"target":"Arm"},
              {"action":"add","type":"captive nut pocket","params":{"size":"m3","depth":20,"position":[-100,20,0]},"target":"Arm"},
              {"action":"add","type":"hinge","name":"Lid hinge","params":{"position":[0,0,80],"diameter":8,"length":30,"width":15}},
              {"action":"add","type":"Split","target":"Arm","params":{"joint":"bolts"}}]}"#,
        );
        assert!(errors(&log).is_empty(), "{log:?}");
        let kinds: Vec<&FeatureKind> = doc.features.iter().map(|f| &f.kind).collect();
        assert!(matches!(kinds[1], FeatureKind::PrintFeature { part: crate::printable::PrintPart::InsertBoss, .. }));
        assert!(matches!(kinds[2], FeatureKind::PrintFeature { part: crate::printable::PrintPart::NutPocket, size, .. } if size == "M3"));
        assert!(matches!(kinds[3], FeatureKind::PrintFeature { part: crate::printable::PrintPart::Hinge, target: None, .. }));
        assert!(matches!(kinds[4], FeatureKind::Split { axis: Axis::X, joint: crate::split::Joint::Bolts, .. }));
        let m = model::replay(&doc);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        let names: Vec<&str> = m.bodies.iter().map(|b| b.name.as_str()).collect();
        assert!(names.contains(&"Arm 1") && names.contains(&"Arm 2") && names.contains(&"Lid hinge") && names.contains(&"Hinge leaf B"), "{names:?}");
        // edit: a dovetail instead of bolts
        let (_, log) = run(&mut doc, r#"{"reply":"ok","commands":[{"action":"edit","target":"Split1","params":{"joint":"dovetail"}}]}"#);
        assert!(errors(&log).is_empty(), "{log:?}");
        assert!(matches!(&doc.features[4].kind, FeatureKind::Split { joint: crate::split::Joint::Dovetail, .. }));
        assert!(model::replay(&doc).errors.is_empty());
    }

    #[test]
    fn printer_questions_are_not_design_commands() {
        for q in ["How's my print going?", "printer status", "what is the printer doing", "Is the print done yet?", "how long left on the printer"] {
            assert!(asks_printer_status(q), "{q}");
        }
        for q in ["make a print-in-place hinge", "add a box for the printer", "check the print", "print check"] {
            assert!(!asks_printer_status(q), "{q}");
        }
    }
}
