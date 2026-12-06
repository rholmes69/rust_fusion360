//! Pictures to parts: 1-9 tagged views of a robot or robot component are read by a
//! vision model, a planner model turns the descriptions into an editable parts table,
//! and the Copilot's builder model builds the table as named bodies with joints.
//!
//! Each step can use a different model (local Ollama or OpenRouter). The model calls
//! here are blocking and run on a worker thread (see `app::views_ui`).

use crate::llm;
use crate::openrouter::{self, Usage};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};

pub const MAX_VIEWS: usize = 9;
pub const VIEW_TAGS: [&str; 8] = ["Front", "Back", "Left", "Right", "Top", "Bottom", "Iso", "Detail"];
pub const PART_TYPES: [&str; 12] = ["plate", "box", "cylinder", "gear", "servo_mount", "link", "bracket", "screw", "bearing", "shaft", "servo", "other"];
pub const JOINTS: [&str; 3] = ["fixed", "revolute", "slider"];

/// What each view shows, as the vision model should read it.
pub fn view_prompt(tag: &str, scale: &str, note: &str) -> String {
    let dir = match tag {
        "Front" => "looking at the front (towards -z): x is right, y is up",
        "Back" => "looking at the back (towards +z): x is LEFT, y is up",
        "Left" => "looking at the left side (towards +x): z is right, y is up",
        "Right" => "looking at the right side (towards -x): -z is right, y is up",
        "Top" => "looking down from above: x is right, -z is up in the picture",
        "Bottom" => "looking up from below: x is right, z is up in the picture",
        "Iso" => "an angled 3D view",
        _ => "a close-up of one detail",
    };
    let mut p = format!(
        "This picture is the {tag} view of a robot or robot component ({dir}). Describe what you can measure from \
this view for rebuilding it as CAD parts in millimetres: each visible part (plates, boxes, cylinders, gears, \
servo motors and their mounts, arm links, brackets, screws, bearings, shafts), its approximate size in mm \
(width x height x depth where visible), where it is relative to the other parts, holes and their pattern, \
colour or material, and anything that rotates or slides. Brief, concrete, no introduction."
    );
    if !scale.trim().is_empty() {
        p += &format!("\nScale: {}. Use it to turn picture sizes into millimetres.", scale.trim());
    }
    if !note.trim().is_empty() {
        p += &format!("\nThe user says: {}", note.trim());
    }
    p
}

pub const PLAN_SYSTEM: &str = r#"You plan robot parts for "FormForge", a parametric CAD app (units mm, Y up, ground y = 0, X right, Z towards the viewer).
From descriptions of several views of ONE object, list the parts needed to rebuild it. Merge what the views say
about the same part; use the scale to fix sizes. At most 20 rows.
Answer ONLY JSON: {"parts": [{"name": "Base plate", "type": "plate", "size": [x, y, z], "position": [x, y, z],
"material": "PLA", "count": 1, "parent": "", "joint": "fixed", "axis": "Y", "notes": "4 x M3 holes in a 50 mm square"}]}
- type: plate | box | cylinder | gear | servo_mount | link | bracket | screw | bearing | shaft | servo | other.
- size: overall width (x), height (y), depth (z) in mm. position: centre of the bottom face, in mm.
- parent: the name of the part it is attached to or moves on ("" for the base). joint: fixed | revolute | slider,
  with axis X | Y | Z for revolute and slider joints.
- notes: holes, teeth, servo model (SG90, MG996R...), screw sizes, repetition."#;

/// One row of the parts table. Everything is text so the user can edit it freely.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartRow {
    #[serde(default, deserialize_with = "text")]
    pub name: String,
    #[serde(default, rename = "type", alias = "kind", deserialize_with = "text")]
    pub kind: String,
    #[serde(default, deserialize_with = "triple")]
    pub size: String,
    #[serde(default, alias = "pos", alias = "at", deserialize_with = "triple")]
    pub position: String,
    #[serde(default, deserialize_with = "text")]
    pub material: String,
    #[serde(default = "one", deserialize_with = "text")]
    pub count: String,
    #[serde(default, alias = "attached_to", alias = "on", deserialize_with = "text")]
    pub parent: String,
    #[serde(default, deserialize_with = "text")]
    pub joint: String,
    #[serde(default, deserialize_with = "text")]
    pub axis: String,
    #[serde(default, alias = "description", alias = "note", deserialize_with = "text")]
    pub notes: String,
}

fn one() -> String {
    "1".into()
}

fn value_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => {
            let f = n.as_f64().unwrap_or(0.0);
            crate::expr::fmt((f * 100.0).round() / 100.0)
        }
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

fn text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(value_text(&Value::deserialize(d)?))
}

/// [60, 4, 40] or {"x":..} or "60 x 4 x 40" -> "60 x 4 x 40".
fn triple<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(match &v {
        Value::Array(a) => a.iter().map(value_text).collect::<Vec<_>>().join(" x "),
        Value::Object(o) => ["x", "y", "z"].iter().map(|k| o.get(*k).map(value_text).unwrap_or_else(|| "0".into())).collect::<Vec<_>>().join(" x "),
        other => value_text(other),
    })
}

/// The parts list in a planner answer (lenient: a bare array, ```json fences, <think>).
pub fn parse_plan(text: &str) -> Result<Vec<PartRow>, String> {
    let t = match text.find("</think>") {
        Some(i) => &text[i + 8..],
        None => text,
    };
    let start = t.find(['{', '[']).ok_or("the planner did not answer with JSON")?;
    let end = t.rfind(['}', ']']).ok_or("the planner did not answer with JSON")?;
    if end < start {
        return Err("the planner did not answer with JSON".into());
    }
    let v: Value = serde_json::from_str(&t[start..=end]).map_err(|e| format!("the planner's JSON is broken: {e}"))?;
    let arr = match &v {
        Value::Array(_) => v.clone(),
        Value::Object(o) => o.get("parts").or_else(|| o.get("components")).or_else(|| o.get("rows")).cloned().ok_or("the planner's JSON has no \"parts\" list")?,
        _ => return Err("the planner's JSON has no parts".into()),
    };
    let rows: Vec<PartRow> = serde_json::from_value(arr).map_err(|e| format!("bad parts list: {e}"))?;
    let rows: Vec<PartRow> = rows.into_iter().filter(|r| !r.name.is_empty()).take(30).collect();
    if rows.is_empty() {
        return Err("the planner found no parts".into());
    }
    Ok(rows)
}

/// The message for the planner: every view's description plus the scale.
pub fn plan_request(views: &[(String, String)], scale: &str, note: &str) -> String {
    let mut s = String::new();
    if !note.trim().is_empty() {
        s += &format!("The user wants: {}\n", note.trim());
    }
    if !scale.trim().is_empty() {
        s += &format!("Scale: {}\n", scale.trim());
    }
    for (tag, text) in views {
        s += &format!("\n{tag} view:\n{}\n", text.trim());
    }
    s
}

/// The request for the Copilot builder: build the table, one named body per part.
pub fn build_request(rows: &[PartRow], scale: &str) -> String {
    let mut s = String::from(
        "Build this robot from the parts table. Make each row a separate NEW body with exactly that name (op new; \
add holes or details to it with op join/cut and target = that name). Use set_parameter for the main sizes. \
Use Hardware for screws, bearings, shafts and servos, ScrewHole for screw holes, Gear for gears, ServoMount for servo \
mounts and RobotLink for links. Place each part at its position. Then add a joint for every row whose joint is \
revolute or slider (target = the part, parent = its parent, origin = where they meet, axis as given). Rows with a \
count above 1 are copies (use Pattern).\n",
    );
    if !scale.trim().is_empty() {
        s += &format!("Scale: {}\n", scale.trim());
    }
    s += "\nname | type | size x*y*z mm | position | material | count | parent | joint | axis | notes\n";
    for r in rows.iter().filter(|r| !r.name.trim().is_empty()) {
        s += &format!(
            "{} | {} | {} | {} | {} | {} | {} | {} | {} | {}\n",
            r.name.trim(),
            r.kind.trim(),
            r.size.trim(),
            r.position.trim(),
            r.material.trim(),
            r.count.trim(),
            r.parent.trim(),
            r.joint.trim(),
            r.axis.trim(),
            r.notes.trim()
        );
    }
    s
}

/// One plain answer from a model (no streaming): (text, usage). `json` asks for JSON.
pub fn ask(agent: &ureq::Agent, host: &str, model: &str, system: &str, user: &str, json: bool) -> Result<(String, Option<Usage>), String> {
    let messages = vec![json!({"role": "system", "content": system}), json!({"role": "user", "content": user})];
    if openrouter::is_remote(model) {
        let (msg, u) = openrouter::complete(agent, model, &messages, &openrouter::Opts { temperature: 0.2, json, max_tokens: Some(4000) })?;
        return Ok((msg["content"].as_str().unwrap_or("").to_string(), u));
    }
    let mut body = json!({
        "model": model,
        "messages": messages,
        "stream": false,
        "think": false,
        "keep_alive": "30m",
        "options": {"temperature": 0.2, "num_ctx": 8192}
    });
    if json {
        body["format"] = json!("json");
    }
    for attempt in 0..2 {
        let mut resp = agent.post(&format!("{host}/api/chat")).send_json(&body).map_err(|e| format!("Ollama request failed: {e}"))?;
        let v: Value = resp.body_mut().read_json().map_err(|e| format!("bad response from {model}: {e}"))?;
        if let Some(e) = v["error"].as_str() {
            if attempt == 0 && e.contains("think") {
                body.as_object_mut().unwrap().remove("think");
                continue;
            }
            return Err(format!("{model}: {e}"));
        }
        let usage = Some(Usage { prompt_tokens: v["prompt_eval_count"].as_u64().unwrap_or(0), completion_tokens: v["eval_count"].as_u64().unwrap_or(0), cost: None });
        return Ok((v["message"]["content"].as_str().unwrap_or("").to_string(), usage));
    }
    Err("the request failed".into())
}

/// Reads one view with a vision model.
pub fn describe(agent: &ureq::Agent, host: &str, model: &str, image_b64: &str, prompt: &str) -> Result<(String, Option<Usage>), String> {
    llm::describe_with(agent, host, model, image_b64, prompt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lenient_plans() {
        let a = r#"<think>hmm</think>```json
{"parts":[{"name":"Base","type":"plate","size":[120,5,80],"position":[0,0,0],"count":1,"joint":"fixed"},
{"name":"Shoulder","kind":"servo","size":"40 x 20 x 38","parent":"Base","joint":"revolute","axis":"Y","notes":"MG996R"},
{"name":"","type":"box"}]}
```"#;
        let rows = parse_plan(a).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].size, "120 x 5 x 80");
        assert_eq!(rows[0].position, "0 x 0 x 0");
        assert_eq!(rows[1].kind, "servo");
        assert_eq!(rows[1].count, "1");
        assert_eq!(rows[1].parent, "Base");
        let bare = parse_plan(r#"[{"name":"Link","size":{"x":100,"y":5,"z":20},"count":2}]"#).unwrap();
        assert_eq!((bare[0].size.as_str(), bare[0].count.as_str()), ("100 x 5 x 20", "2"));
        assert!(parse_plan("no json here").is_err());
        assert!(parse_plan(r#"{"parts": []}"#).is_err());
    }

    /// FF_TEST_PLANNER=qwen3:4b cargo test live_planner -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_planner() {
        let model = std::env::var("FF_TEST_PLANNER").expect("set FF_TEST_PLANNER");
        let host = std::env::var("FF_OLLAMA_HOST").unwrap_or_else(|_| crate::settings::DEFAULT_OLLAMA.into());
        let views = vec![
            ("Front".to_string(), "A flat grey base plate about 120 wide and 6 thick. On top, a black MG996R servo stands upright in the middle; its horn turns a 100 mm long aluminium arm link with two holes.".to_string()),
            ("Top".to_string(), "The base plate is 120 x 80 with 4 M3 holes near the corners. The servo body is 40 x 20 seen from above, at the centre.".to_string()),
        ];
        let req = plan_request(&views, "the base plate is 120 mm wide", "");
        let t0 = std::time::Instant::now();
        let (text, usage) = ask(&llm::make_agent(), &host, &model, PLAN_SYSTEM, &req, true).unwrap();
        println!("{:.0} s, {:?}
{text}", t0.elapsed().as_secs_f32(), usage);
        let rows = parse_plan(&text).unwrap();
        for r in &rows {
            println!("{r:?}");
        }
        assert!(rows.len() >= 2, "expected the base and the servo at least");
    }

    #[test]
    fn requests_carry_views_scale_and_rows() {
        let req = plan_request(&[("Front".into(), "a plate 100 wide".into()), ("Top".into(), "4 holes".into())], "the plate is 100 mm wide", "");
        assert!(req.contains("Front view:\na plate 100 wide") && req.contains("Top view:") && req.contains("Scale: the plate is 100 mm wide"));
        let rows = vec![PartRow { name: "Base".into(), kind: "plate".into(), size: "100 x 5 x 60".into(), joint: "fixed".into(), count: "1".into(), ..Default::default() }];
        let b = build_request(&rows, "");
        assert!(b.contains("Base | plate | 100 x 5 x 60"));
        assert!(view_prompt("Top", "servo = 40 mm", "").contains("Scale: servo = 40 mm"));
    }
}
