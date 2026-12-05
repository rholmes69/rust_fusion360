//! Agent access: the in-app MCP server (HTTP on 127.0.0.1, off by default) and the
//! once-per-session approval for tools that change the design or write files.

use super::App;
use crate::mcp::{self, HttpServer, Request};
use eframe::egui::{self, Color32, RichText};
use std::path::PathBuf;
use std::sync::mpsc;

#[derive(Default)]
pub struct McpState {
    pub open: bool,
    server: Option<(HttpServer, mpsc::Receiver<Request>)>,
    error: Option<String>,
    /// The user's answer for this session: None = not asked yet.
    approved: Option<bool>,
    /// Write calls waiting for that answer.
    waiting: Vec<Request>,
    log: Vec<String>,
}

impl mcp::Host for App {
    fn doc(&mut self) -> &mut crate::model::Document {
        &mut self.doc
    }
    fn path(&self) -> Option<PathBuf> {
        self.path.clone()
    }
    fn set_path(&mut self, p: Option<PathBuf>) {
        self.path = p;
    }
    fn may_write(&mut self) -> bool {
        self.mcp.approved == Some(true)
    }
}

fn tool_name(msg: &serde_json::Value) -> String {
    let m = msg.get("method").and_then(|v| v.as_str()).unwrap_or("?");
    match msg.pointer("/params/name").and_then(|v| v.as_str()) {
        Some(n) => format!("{m} {n}"),
        None => m.to_string(),
    }
}

impl App {
    fn answer_mcp(&mut self, (msg, back): Request) {
        let name = tool_name(&msg);
        let r = mcp::handle(self, &msg);
        let failed = r.as_ref().is_some_and(|v| v.pointer("/result/isError") == Some(&serde_json::Value::Bool(true)) || v.get("error").is_some());
        self.mcp.log.push(format!("{}{name}", if failed { "failed: " } else { "" }));
        if self.mcp.log.len() > 40 {
            self.mcp.log.remove(0);
        }
        if mcp::is_write_call(&msg) && !failed {
            self.frame_pending = true;
        }
        let _ = back.send(r);
    }

    /// Starts or stops the server to match the setting, and answers waiting requests. Every frame.
    pub(super) fn tick_mcp(&mut self, ctx: &egui::Context) {
        let want = self.copilot.settings.mcp_enabled;
        if want && self.mcp.server.is_none() && self.mcp.error.is_none() {
            let (tx, rx) = mpsc::channel();
            let c = ctx.clone();
            match mcp::spawn_http(self.copilot.settings.mcp_port, tx, move || c.request_repaint()) {
                Ok(s) => {
                    self.status = format!("Agent access on: MCP server at http://127.0.0.1:{}/mcp", s.port);
                    self.mcp.server = Some((s, rx));
                }
                Err(e) => self.mcp.error = Some(e),
            }
        }
        if !want && self.mcp.server.is_some() {
            self.mcp.server = None;
            self.mcp.approved = None;
            for (_, back) in self.mcp.waiting.drain(..) {
                let _ = back.send(None);
            }
        }
        let mut incoming = vec![];
        if let Some((_, rx)) = &self.mcp.server {
            while let Ok(r) = rx.try_recv() {
                incoming.push(r);
            }
        }
        for r in incoming {
            if mcp::is_write_call(&r.0) && self.mcp.approved.is_none() {
                self.mcp.waiting.push(r);
            } else {
                self.answer_mcp(r);
            }
        }
        if self.mcp.approved.is_some() {
            for r in std::mem::take(&mut self.mcp.waiting) {
                self.answer_mcp(r);
            }
        }
        self.approval_window(ctx);
    }

    fn approval_window(&mut self, ctx: &egui::Context) {
        if self.mcp.waiting.is_empty() {
            return;
        }
        let what: Vec<String> = self.mcp.waiting.iter().map(|r| tool_name(&r.0)).collect();
        let mut answer = None;
        egui::Window::new("Allow an agent to change this design?").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label("A program connected through Agent access (MCP) wants to change the design or write files:");
            for w in &what {
                ui.label(RichText::new(w).monospace());
            }
            ui.label(RichText::new("If you allow it, it can do this until you turn Agent access off or close FormForge. Every change can be undone.").weak());
            ui.horizontal(|ui| {
                if ui.button("Allow for this session").clicked() {
                    answer = Some(true);
                }
                if ui.button("Deny").clicked() {
                    answer = Some(false);
                }
            });
        });
        if let Some(a) = answer {
            self.mcp.approved = Some(a);
        }
    }

    pub(super) fn mcp_window(&mut self, ctx: &egui::Context) {
        if !self.mcp.open {
            return;
        }
        let mut open = true;
        let mut changed = false;
        egui::Window::new("Agent access (MCP)").open(&mut open).default_width(460.0).show(ctx, |ui| {
            ui.label("Let AI agents and other programs read and edit the open design through the Model Context Protocol. Off by default; only programs on this computer can connect.");
            changed |= ui.checkbox(&mut self.copilot.settings.mcp_enabled, "Allow agents to connect (HTTP on 127.0.0.1)").changed();
            ui.horizontal(|ui| {
                ui.label("Port");
                changed |= ui.add_enabled(!self.copilot.settings.mcp_enabled, egui::DragValue::new(&mut self.copilot.settings.mcp_port).range(1024..=65535)).changed();
            });
            if let Some(e) = &self.mcp.error {
                ui.colored_label(Color32::from_rgb(240, 90, 90), e);
            }
            match &self.mcp.server {
                Some((s, _)) => {
                    ui.colored_label(Color32::from_rgb(120, 220, 120), format!("Listening: http://127.0.0.1:{}/mcp", s.port));
                }
                None => {
                    ui.label(RichText::new("Not listening.").weak());
                }
            }
            match self.mcp.approved {
                Some(true) => {
                    ui.horizontal(|ui| {
                        ui.label("Changes are allowed for this session.");
                        if ui.small_button("Revoke").clicked() {
                            self.mcp.approved = None;
                        }
                    });
                }
                Some(false) => {
                    ui.horizontal(|ui| {
                        ui.label("Changes are denied for this session.");
                        if ui.small_button("Ask again").clicked() {
                            self.mcp.approved = None;
                        }
                    });
                }
                None => {
                    ui.label(RichText::new("FormForge asks the first time an agent tries to change the design.").weak());
                }
            }
            ui.separator();
            ui.label(RichText::new("Or run a separate, windowless server over stdio (for agent configs):").strong());
            let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "formforge".into());
            let cfg = format!("{{\"command\": {}, \"args\": [\"--mcp\", \"--mcp-write\"]}}", serde_json::Value::String(exe));
            ui.add(egui::TextEdit::multiline(&mut cfg.clone()).desired_rows(2).font(egui::TextStyle::Monospace));
            ui.label(RichText::new("Leave out --mcp-write for read-only access; add a .formforge path to open it.").weak());
            if !self.mcp.log.is_empty() {
                ui.separator();
                ui.label(RichText::new("Recent calls").strong());
                egui::ScrollArea::vertical().max_height(120.0).stick_to_bottom(true).show(ui, |ui| {
                    for l in &self.mcp.log {
                        ui.label(RichText::new(l).monospace().small());
                    }
                });
            }
        });
        if changed {
            self.mcp.error = None;
            if let Err(e) = self.copilot.settings.save() {
                self.status = format!("Could not save settings: {e}");
            }
        }
        if !open {
            self.mcp.open = false;
        }
    }
}
