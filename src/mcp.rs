//! A local MCP (Model Context Protocol) server so external agents can read and edit a
//! design with the Copilot's command language. JSON-RPC 2.0 over stdio (`formforge --mcp`)
//! or over HTTP on 127.0.0.1 from the running app (off by default, write tools need the
//! user's approval once per session).

use crate::copilot::{self, Batch, Command};
use crate::model::{self, Document};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// What the server works on: a headless document, or the running app.
pub trait Host {
    fn doc(&mut self) -> &mut Document;
    fn path(&self) -> Option<PathBuf>;
    fn set_path(&mut self, p: Option<PathBuf>);
    /// May this session use tools that change the design or write files?
    fn may_write(&mut self) -> bool;
    /// Why a change was refused.
    fn denied(&self) -> &'static str {
        "the user denied changes to the design for this session"
    }
}

/// Tools that change the design or write files.
pub const WRITE_TOOLS: [&str; 6] = ["run_commands", "set_parameter", "new_design", "open_design", "save_design", "export"];

fn tool(name: &str, description: &str, props: Value, required: &[&str], write: bool) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {"type": "object", "properties": props, "required": required},
        "annotations": {"readOnlyHint": !write, "destructiveHint": false}
    })
}

pub fn tools() -> Value {
    json!([
        tool("get_design", "The current design: parameters, features, bodies (with sizes) and joints, as text.", json!({}), &[], false),
        tool("list_bodies", "Every body with its id, name, material, size (mm), volume (cm3), solid mass (g; printed parts weigh less, see bom) and visibility.", json!({}), &[], false),
        tool("command_help", "The FormForge command language: actions, feature types and their parameters, conventions (mm, Y up, position = bottom centre).", json!({}), &[], false),
        tool(
            "run_commands",
            "Change the design with FormForge Copilot commands, e.g. [{\"action\":\"add\",\"type\":\"Box\",\"name\":\"Plate\",\"params\":{\"size\":[60,5,40]}}]. Call command_help first. Returns one log line per command.",
            json!({"commands": {"type": "array", "items": {"type": "object"}, "description": "Command objects, applied in order as one step"}}),
            &["commands"],
            true
        ),
        tool("set_parameter", "Set a named parameter (an expression, e.g. \"120\" or \"w / 2\"); adds it if missing.", json!({"name": {"type": "string"}, "value": {"type": "string"}}), &["name", "value"], true),
        tool("print_check", "Printability report for every visible body: thin walls, overhangs, bridges, bed fit, best orientation.", json!({}), &[], false),
        tool("collision_check", "Collisions in the current pose, through every joint's range and through the keyed motion.", json!({}), &[], false),
        tool("bom", "Bill of materials as Markdown: parts, hardware with quantities, materials, mass, print time.", json!({}), &[], false),
        tool("printer_status", "The 3D printer's live status (read-only): state, file, progress, layer, time left, nozzle/bed/chamber temperatures. Needs the printer connection turned on in FormForge's Printer window.", json!({}), &[], false),
        tool("drawing", "An SVG assembly drawing (front, top, right and iso views, dimensions, balloons, BOM). Returns the SVG text; use it as the picture of the design.", json!({}), &[], false),
        tool("export", "Write the visible bodies to a file: format stl, obj, 3mf or svg (drawing).", json!({"path": {"type": "string", "description": "Absolute path of the file to write"}, "format": {"type": "string", "enum": ["stl", "obj", "3mf", "svg"]}}), &["path"], true),
        tool("new_design", "Start a new, empty design (the current one is replaced; unsaved changes are lost in headless mode).", json!({}), &[], true),
        tool("open_design", "Open a .formforge file.", json!({"path": {"type": "string"}}), &["path"], true),
        tool("save_design", "Save the design (to path, or where it was opened from).", json!({"path": {"type": "string"}}), &[], true)
    ])
}

fn text(s: impl Into<String>) -> Value {
    json!({"content": [{"type": "text", "text": s.into()}], "isError": false})
}

fn error_result(s: impl Into<String>) -> Value {
    json!({"content": [{"type": "text", "text": s.into()}], "isError": true})
}

/// Is this request a tools/call of a write tool?
pub fn is_write_call(msg: &Value) -> bool {
    msg.get("method").and_then(Value::as_str) == Some("tools/call") && msg.pointer("/params/name").and_then(Value::as_str).is_some_and(|n| WRITE_TOOLS.contains(&n))
}

fn arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

/// Runs one tool.
pub fn call_tool(host: &mut dyn Host, name: &str, args: &Value) -> Value {
    let write = WRITE_TOOLS.contains(&name);
    if write && !host.may_write() {
        return error_result(host.denied());
    }
    let doc = host.doc().clone();
    let m = model::replay(&doc);
    match name {
        "get_design" => text(copilot::scene_summary(&doc, &m)),
        "list_bodies" => {
            let list: Vec<Value> = m
                .bodies
                .iter()
                .map(|b| {
                    let ap = doc.appearance.get(&b.id);
                    let mat = model::MATERIALS[ap.map_or(0, |a| a.material).min(model::MATERIALS.len() - 1)];
                    let vol = b.geo.volume().abs() as f64 / 1000.0;
                    let size = b.geo.bounds().map(|(lo, hi)| hi - lo).unwrap_or_default();
                    json!({
                        "id": b.id,
                        "name": ap.and_then(|a| a.name.clone()).unwrap_or_else(|| b.name.clone()),
                        "material": mat.0,
                        "size_mm": [round(size.x), round(size.y), round(size.z)],
                        "volume_cm3": (vol * 100.0).round() / 100.0,
                        "solid_mass_g": (vol * mat.1 * 10.0).round() / 10.0,
                        "visible": ap.is_none_or(|a| a.visible),
                        "made_by": doc.feature(b.from).map(|f| f.name.clone()),
                    })
                })
                .collect();
            text(serde_json::to_string_pretty(&list).unwrap_or_default())
        }
        "command_help" => text(copilot::system_prompt_compact("(call get_design for the current design)")),
        "run_commands" => {
            let Some(cmds) = args.get("commands").and_then(Value::as_array) else { return error_result("give commands: an array of command objects") };
            let mut d = doc.clone();
            let mut batch = Batch::new(&d, &m, None);
            let mut lines = vec![];
            for c in cmds {
                match serde_json::from_value::<Command>(c.clone()) {
                    Ok(cmd) => {
                        for l in copilot::apply(&mut d, &mut batch, &cmd) {
                            let tag = match l.level {
                                copilot::Level::Ok => "ok",
                                copilot::Level::Warn => "warning",
                                copilot::Level::Error => "error",
                            };
                            lines.push(format!("{tag}: {}", l.text));
                        }
                    }
                    Err(e) => lines.push(format!("error: not a command ({e}): {c}")),
                }
            }
            let after = model::replay(&d);
            for (id, e) in &after.errors {
                let n = d.feature(*id).map(|f| f.name.clone()).unwrap_or_default();
                lines.push(format!("error: {n}: {e}"));
            }
            *host.doc() = d;
            text(lines.join("\n"))
        }
        "set_parameter" => {
            let (Some(n), Some(v)) = (arg(args, "name"), args.get("value").map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string()))) else { return error_result("give name and value") };
            let d = host.doc();
            match d.params.iter_mut().find(|p| p.name == n) {
                Some(p) => p.expr = v.clone(),
                None => d.params.push(model::Param { name: n.into(), expr: v.clone(), comment: String::new() }),
            }
            let after = model::replay(d);
            match after.param_errors.first() {
                Some(e) => error_result(format!("set {n} = {v}, but: {e}")),
                None => text(format!("{n} = {v}")),
            }
        }
        "print_check" => text(crate::print::report_text(&doc, &m, &crate::settings::Settings::load().print)),
        "collision_check" => text(crate::motion::report_text(&doc, &m)),
        "bom" => text(crate::bom::to_markdown("design", &crate::bom::bom(&doc, &m))),
        "printer_status" => text(crate::sdcp::status_report(true)),
        "drawing" => text(crate::bom::drawing_svg(&doc, &m, &host.path().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string())).unwrap_or_else(|| "design".into()), &crate::store::format_time(crate::store::now()))),
        "export" => {
            let Some(p) = arg(args, "path") else { return error_result("give path") };
            let path = PathBuf::from(p);
            if !path.is_absolute() {
                return error_result("give an absolute path");
            }
            let format = arg(args, "format").map(str::to_ascii_lowercase).or_else(|| path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase())).unwrap_or_default();
            let bodies = crate::print::bodies(&doc, &m, None);
            if bodies.is_empty() && matches!(format.as_str(), "stl" | "obj" | "3mf") {
                return error_result("nothing to export: there are no visible bodies");
            }
            let mut all = crate::geo::Geo::default();
            for b in &bodies {
                all.merge(&b.geo);
            }
            let r = match format.as_str() {
                "stl" => crate::io::write_atomic(&path, &crate::io::export_stl(&all)).map_err(|e| e.to_string()),
                "obj" => crate::io::write_obj(&path, &all),
                "3mf" => {
                    let objects: Vec<crate::three_mf::Object> = bodies.into_iter().map(|b| crate::three_mf::Object { name: b.name, geo: b.geo, material: b.material }).collect();
                    crate::io::write_atomic(&path, &crate::three_mf::export_3mf(&objects)).map_err(|e| e.to_string())
                }
                "svg" => crate::io::write_atomic(&path, crate::bom::drawing_svg(&doc, &m, "design", &crate::store::format_time(crate::store::now())).as_bytes()).map_err(|e| e.to_string()),
                f => Err(format!("unknown format '{f}' (use stl, obj, 3mf or svg)")),
            };
            match r {
                Ok(()) => text(format!("wrote {}", path.display())),
                Err(e) => error_result(e),
            }
        }
        "new_design" => {
            *host.doc() = Document::default();
            host.set_path(None);
            text("started a new design")
        }
        "open_design" => {
            let Some(p) = arg(args, "path") else { return error_result("give path") };
            match Document::load(std::path::Path::new(p)) {
                Ok(d) => {
                    *host.doc() = d;
                    host.set_path(Some(PathBuf::from(p)));
                    text(format!("opened {p}"))
                }
                Err(e) => error_result(e),
            }
        }
        "save_design" => {
            let Some(p) = arg(args, "path").map(PathBuf::from).or_else(|| host.path()) else { return error_result("give path (the design has not been saved before)") };
            match doc.save(&p) {
                Ok(()) => {
                    host.set_path(Some(p.clone()));
                    text(format!("saved {}", p.display()))
                }
                Err(e) => error_result(e),
            }
        }
        _ => error_result(format!("unknown tool {name}")),
    }
}

fn round(v: f32) -> f64 {
    (v as f64 * 100.0).round() / 100.0
}

fn reply(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// Handles one JSON-RPC message. Notifications (no id) get no answer.
pub fn handle(host: &mut dyn Host, msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let Some(id) = id else { return None };
    Some(match method {
        "initialize" => {
            let asked = msg.pointer("/params/protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = if PROTOCOL_VERSIONS.contains(&asked) { asked } else { PROTOCOL_VERSIONS[0] };
            reply(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "formforge", "title": "FormForge CAD", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": "FormForge is a parametric CAD app for robot parts (mm, Y up). Read with get_design / list_bodies, learn the command language with command_help, change the design with run_commands, check it with print_check, collision_check and bom, and look at it with drawing (SVG)."
                }),
            )
        }
        "ping" => reply(&id, json!({})),
        "tools/list" => reply(&id, json!({"tools": tools()})),
        "tools/call" => {
            let Some(name) = msg.pointer("/params/name").and_then(Value::as_str) else { return Some(rpc_error(&id, -32602, "tools/call needs params.name")) };
            let args = msg.pointer("/params/arguments").cloned().unwrap_or(json!({}));
            if !tools().as_array().is_some_and(|t| t.iter().any(|x| x["name"] == name)) {
                return Some(rpc_error(&id, -32602, &format!("unknown tool {name}")));
            }
            reply(&id, call_tool(host, name, &args))
        }
        "" => rpc_error(&id, -32600, "not a JSON-RPC request"),
        m => rpc_error(&id, -32601, &format!("method not found: {m}")),
    })
}

/// Parses one message, handling parse errors the JSON-RPC way.
pub fn handle_text(host: &mut dyn Host, line: &str) -> Option<String> {
    match serde_json::from_str::<Value>(line) {
        Ok(v) if v.is_object() => handle(host, &v).map(|r| r.to_string()),
        Ok(_) => Some(rpc_error(&Value::Null, -32600, "send one JSON-RPC object per message").to_string()),
        Err(e) => Some(rpc_error(&Value::Null, -32700, &format!("parse error: {e}")).to_string()),
    }
}

/// A headless design for `formforge --mcp`.
pub struct Headless {
    pub doc: Document,
    pub path: Option<PathBuf>,
    pub writes: bool,
}

impl Host for Headless {
    fn doc(&mut self) -> &mut Document {
        &mut self.doc
    }
    fn path(&self) -> Option<PathBuf> {
        self.path.clone()
    }
    fn set_path(&mut self, p: Option<PathBuf>) {
        self.path = p;
    }
    fn may_write(&mut self) -> bool {
        self.writes
    }
    fn denied(&self) -> &'static str {
        "this server is read-only: start FormForge with --mcp --mcp-write to allow changes"
    }
}

/// Serves newline-delimited JSON-RPC on stdin/stdout until stdin closes. Logs go to stderr.
pub fn serve_stdio(host: &mut dyn Host) {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(r) = handle_text(host, &line) {
            let _ = writeln!(out, "{r}");
            let _ = out.flush();
        }
    }
}

/// A request from the HTTP thread to the app, with where to send the answer.
pub type Request = (Value, mpsc::Sender<Option<Value>>);

/// A running HTTP server; dropping it stops the thread.
pub struct HttpServer {
    pub port: u16,
    stop: Arc<AtomicBool>,
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn local_origin(o: &str) -> bool {
    let o = o.trim().to_ascii_lowercase();
    ["http://127.0.0.1", "http://localhost", "https://127.0.0.1", "https://localhost"].iter().any(|p| o == *p || o.starts_with(&format!("{p}:")))
}

/// Serves MCP over HTTP (POST /mcp, JSON in, JSON out) on 127.0.0.1 only. Each request goes to
/// the app through `tx`; `wake` asks the app to look (a repaint).
pub fn spawn_http(port: u16, tx: mpsc::Sender<Request>, wake: impl Fn() + Send + 'static) -> Result<HttpServer, String> {
    let server = tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| format!("could not listen on 127.0.0.1:{port}: {e}"))?;
    let port = server.server_addr().to_ip().map_or(port, |a| a.port());
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::spawn(move || {
        let json_header = tiny_http::Header::from_bytes("Content-Type", "application/json").expect("static header");
        while !flag.load(Ordering::SeqCst) {
            let Ok(Some(mut req)) = server.recv_timeout(std::time::Duration::from_millis(200)) else { continue };
            // browsers send Origin: refuse pages from other sites (DNS rebinding)
            if let Some(o) = req.headers().iter().find(|h| h.field.equiv("Origin")) {
                if !local_origin(o.value.as_str()) {
                    let _ = req.respond(tiny_http::Response::from_string("forbidden origin").with_status_code(403));
                    continue;
                }
            }
            let path = req.url().split('?').next().unwrap_or("").to_string();
            if path != "/mcp" {
                let _ = req.respond(tiny_http::Response::from_string("FormForge MCP: POST JSON-RPC to /mcp").with_status_code(404));
                continue;
            }
            if *req.method() != tiny_http::Method::Post {
                let _ = req.respond(tiny_http::Response::from_string("use POST").with_status_code(405));
                continue;
            }
            let mut body = String::new();
            if req.as_reader().read_to_string(&mut body).is_err() {
                let _ = req.respond(tiny_http::Response::from_string("bad body").with_status_code(400));
                continue;
            }
            let msg: Value = match serde_json::from_str(&body) {
                Ok(v) => v,
                Err(e) => {
                    let _ = req.respond(tiny_http::Response::from_string(rpc_error(&Value::Null, -32700, &format!("parse error: {e}")).to_string()).with_header(json_header.clone()).with_status_code(400));
                    continue;
                }
            };
            let (rtx, rrx) = mpsc::channel();
            if tx.send((msg, rtx)).is_err() {
                break;
            }
            wake();
            // the user may be asked to approve a write: wait up to two minutes
            match rrx.recv_timeout(std::time::Duration::from_secs(120)) {
                Ok(Some(r)) => {
                    let _ = req.respond(tiny_http::Response::from_string(r.to_string()).with_header(json_header.clone()));
                }
                Ok(None) => {
                    let _ = req.respond(tiny_http::Response::empty(202));
                }
                Err(_) => {
                    let _ = req.respond(tiny_http::Response::from_string("FormForge did not answer in time").with_status_code(504));
                }
            }
        }
    });
    Ok(HttpServer { port, stop })
}


#[cfg(test)]
mod tests {
    use super::*;

    fn host(writes: bool) -> Headless {
        Headless { doc: Document::default(), path: None, writes }
    }

    fn call(h: &mut Headless, id: u64, method: &str, params: Value) -> Value {
        handle(h, &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).unwrap()
    }

    #[test]
    fn handshake_and_tool_list() {
        let mut h = host(false);
        let r = call(&mut h, 1, "initialize", json!({"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}));
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(r["result"]["serverInfo"]["name"], "formforge");
        assert!(handle(&mut h, &json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none(), "no answer to notifications");
        let r = call(&mut h, 2, "initialize", json!({"protocolVersion": "1999-01-01"}));
        assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
        let list = call(&mut h, 3, "tools/list", json!({}));
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        for n in ["get_design", "run_commands", "print_check", "collision_check", "bom", "drawing", "export"] {
            assert!(names.contains(&n), "{n}");
        }
        for t in list["result"]["tools"].as_array().unwrap() {
            assert_eq!(t["inputSchema"]["type"], "object");
            let write = WRITE_TOOLS.contains(&t["name"].as_str().unwrap());
            assert_eq!(t["annotations"]["readOnlyHint"], !write);
        }
        assert_eq!(call(&mut h, 4, "nope", json!({}))["error"]["code"], -32601);
        assert_eq!(call(&mut h, 5, "tools/call", json!({"name": "nope"}))["error"]["code"], -32602);
        assert!(handle_text(&mut h, "{not json").unwrap().contains("-32700"));
    }

    #[test]
    fn builds_a_part_and_checks_it() {
        let mut h = host(true);
        let r = call(&mut h, 1, "tools/call", json!({"name": "run_commands", "arguments": {"commands": [
            {"action": "add", "type": "Box", "name": "Plate", "params": {"size": [60, 5, 40]}},
            {"action": "add", "type": "Hole", "params": {"diameter": 6, "depth": 20, "axis": "Y", "position": [20, -5, 0]}, "target": "Plate"},
            {"action": "fly"}
        ]}}));
        let out = r["result"]["content"][0]["text"].as_str().unwrap();
        assert_eq!(r["result"]["isError"], false);
        assert!(out.contains("ok"), "{out}");
        assert!(out.contains("error"), "the unknown action is reported: {out}");
        assert_eq!(h.doc.features.len(), 2);
        let bodies = call(&mut h, 2, "tools/call", json!({"name": "list_bodies"}));
        let list: Value = serde_json::from_str(bodies["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(list[0]["name"], "Plate");
        assert_eq!(list[0]["size_mm"], json!([60.0, 5.0, 40.0]));
        let r = call(&mut h, 3, "tools/call", json!({"name": "set_parameter", "arguments": {"name": "w", "value": "42"}}));
        assert_eq!(r["result"]["isError"], false);
        assert_eq!(h.doc.params.iter().find(|p| p.name == "w").unwrap().expr, "42");
        for name in ["get_design", "print_check", "collision_check", "bom", "drawing", "command_help"] {
            let r = call(&mut h, 4, "tools/call", json!({"name": name}));
            assert_eq!(r["result"]["isError"], false, "{name}");
            assert!(!r["result"]["content"][0]["text"].as_str().unwrap().is_empty(), "{name}");
        }
        let dir = std::env::temp_dir().join(format!("ff_mcp_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("plate.3mf");
        let r = call(&mut h, 5, "tools/call", json!({"name": "export", "arguments": {"path": p.display().to_string()}}));
        assert_eq!(r["result"]["isError"], false, "{r}");
        assert!(std::fs::metadata(&p).unwrap().len() > 200);
        let r = call(&mut h, 6, "tools/call", json!({"name": "export", "arguments": {"path": "relative.stl"}}));
        assert_eq!(r["result"]["isError"], true);
        let saved = dir.join("plate.formforge");
        let r = call(&mut h, 7, "tools/call", json!({"name": "save_design", "arguments": {"path": saved.display().to_string()}}));
        assert_eq!(r["result"]["isError"], false);
        call(&mut h, 8, "tools/call", json!({"name": "new_design"}));
        assert!(h.doc.features.is_empty());
        call(&mut h, 9, "tools/call", json!({"name": "open_design", "arguments": {"path": saved.display().to_string()}}));
        assert_eq!(h.doc.features.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_design_export_is_refused() {
        let mut h = host(true);
        let dir = std::env::temp_dir().join(format!("ff_mcp_empty_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (i, f) in ["empty.stl", "empty.obj", "empty.3mf"].iter().enumerate() {
            let p = dir.join(f);
            let r = call(&mut h, i as u64 + 1, "tools/call", json!({"name": "export", "arguments": {"path": p.display().to_string()}}));
            assert_eq!(r["result"]["isError"], true, "{r}");
            assert!(r.to_string().contains("no visible bodies"), "{r}");
            assert!(!p.exists(), "{f} should not be written");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_need_permission() {
        let mut h = host(false);
        let r = call(&mut h, 1, "tools/call", json!({"name": "run_commands", "arguments": {"commands": [{"action": "add", "type": "Box"}]}}));
        assert_eq!(r["result"]["isError"], true);
        assert!(h.doc.features.is_empty());
        assert!(is_write_call(&json!({"method": "tools/call", "params": {"name": "export"}})));
        assert!(!is_write_call(&json!({"method": "tools/call", "params": {"name": "bom"}})));
        let r = call(&mut h, 2, "tools/call", json!({"name": "bom"}));
        assert_eq!(r["result"]["isError"], false);
    }

    #[test]
    fn http_server_answers_on_localhost_only() {
        let (tx, rx) = mpsc::channel::<Request>();
        let server = spawn_http(0, tx, || {}).unwrap();
        // the "app": answer requests on this thread
        let app = std::thread::spawn(move || {
            let mut h = host(false);
            for _ in 0..2 {
                let (msg, back) = rx.recv().unwrap();
                back.send(handle(&mut h, &msg)).unwrap();
            }
        });
        let url = format!("http://127.0.0.1:{}/mcp", server.port);
        let agent = ureq::Agent::new_with_defaults();
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string();
        let mut resp = agent.post(&url).header("Content-Type", "application/json").send(body.as_bytes()).unwrap();
        let v: Value = serde_json::from_str(&resp.body_mut().read_to_string().unwrap()).unwrap();
        assert!(v["result"]["tools"].as_array().unwrap().len() >= 10);
        // a notification: accepted, no body
        let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string();
        let resp = agent.post(&url).send(note.as_bytes()).unwrap();
        assert_eq!(resp.status(), 202);
        // a web page from elsewhere is refused
        let r = agent.post(&url).header("Origin", "https://evil.example").send(body.as_bytes());
        assert!(matches!(r, Err(ureq::Error::StatusCode(403))), "{r:?}");
        app.join().unwrap();
        assert!(local_origin("http://localhost:3000") && !local_origin("http://localhost.evil.com"));
    }
}
