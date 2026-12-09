//! Per-user settings in `%APPDATA%\FormForge\settings.json` (never in the project folder,
//! so the OpenRouter key can't end up in a commit).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const DEFAULT_OLLAMA: &str = "http://127.0.0.1:11434";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub ollama_host: String,
    /// Builder model ("qwen3:8b" or "openrouter:vendor/model"); empty = pick automatically.
    pub model: String,
    /// Picture-reading model; empty = pick an installed local vision model.
    pub vision_model: String,
    pub openrouter_key: String,
    /// Cloud models the user added from the catalogue.
    pub remote_models: Vec<String>,
    pub copilot_open: bool,
    /// "auto" (compact for local models), "compact" or "full".
    pub prompt_mode: String,
    /// Optional fast model for small edits; empty = use the builder for everything.
    pub fast_model: String,
    /// OpenRouter spending limit per session in USD (0 = no limit).
    pub budget_usd: f64,
    /// Printer limits for the Print Check.
    pub print: crate::print::PrintSettings,
    /// Agent access: the MCP server on 127.0.0.1 (off by default).
    pub mcp_enabled: bool,
    pub mcp_port: u16,
    /// Colour theme id (see `theme::THEMES`).
    pub theme: String,
    /// Measured hole and peg fits, by "printer/material" (see `printer::fit_key`).
    pub fits: std::collections::BTreeMap<String, crate::printer::Fit>,
    /// Elegoo Slicer / OrcaSlicer and the profiles to slice with.
    pub slicer: crate::slicer::SlicerSettings,
    /// The read-only link to the printer on the local network (off by default).
    pub printer_link: crate::sdcp::LinkSettings,
    /// The Camera window's print check.
    pub camera_check: CheckSettings,
}

/// The print check's settings (in `settings.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CheckSettings {
    pub enabled: bool,
    pub every_min: u32,
    /// "" = an installed local vision model; else an Ollama name or "openrouter:..." id.
    pub model: String,
}

impl Default for CheckSettings {
    fn default() -> Self {
        CheckSettings { enabled: false, every_min: 5, model: String::new() }
    }
}


impl Default for Settings {
    fn default() -> Self {
        Self {
            ollama_host: DEFAULT_OLLAMA.into(),
            model: String::new(),
            vision_model: String::new(),
            openrouter_key: String::new(),
            remote_models: vec!["openrouter:anthropic/claude-haiku-4.5".into()],
            copilot_open: true,
            prompt_mode: "auto".into(),
            fast_model: String::new(),
            budget_usd: 1.0,
            print: Default::default(),
            mcp_enabled: false,
            mcp_port: 8765,
            theme: crate::theme::DEFAULT.into(),
            fits: Default::default(),
            slicer: Default::default(),
            printer_link: Default::default(),
            camera_check: Default::default(),
        }
    }
}

pub fn path() -> PathBuf {
    if let Ok(p) = std::env::var("FF_SETTINGS") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("FormForge").join("settings.json")
}

impl Settings {
    pub fn load() -> Settings {
        std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let p = path();
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::io::write_atomic(&p, text.as_bytes()).map_err(|e| format!("could not save settings: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_tolerates_missing_fields() {
        let s: Settings = serde_json::from_str(r#"{"model":"qwen3:8b"}"#).unwrap();
        assert_eq!(s.ollama_host, DEFAULT_OLLAMA);
        assert_eq!(s.model, "qwen3:8b");
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert!(path().ends_with("settings.json"));
    }
}
