# FormForge developer docs

Technical documentation for working on FormForge, a parametric CAD app for robot parts
written in Rust (eframe/egui 0.31 with the glow renderer). For what the app does from a
user's point of view, see the main [README](../../README.md).

| Document | What it covers |
| --- | --- |
| [architecture.md](architecture.md) | Module map, how a `Document` is replayed into bodies (feature timeline, replay cache, per-feature errors), posing by joints, the egui `App` and its windows, threads and channels (Copilot worker, CSG thread, MCP server), data-flow diagram. |
| [data-formats.md](data-formats.md) | The `.formforge` file (versioned JSON, atomic save) with an example, versions inside the file, `settings.json` fields and defaults, autosave and library locations, the Copilot command language, 3MF/SVG/STL outputs. |
| [building-and-testing.md](building-and-testing.md) | Toolchain, dependencies, Cargo profiles, low-RAM build flags, icons via `build.rs`, unit tests, mock Ollama/OpenRouter servers, ignored live tests and their environment variables, CLI modes. |
| [extending.md](extending.md) | Step-by-step: add a feature type or generator, a Copilot action, an MCP tool, a UI window, a hardware item, a sample. |
| [ai-integration.md](ai-integration.md) | System prompt and coordinate conventions, JSON schema, Ollama and OpenRouter streaming, the streaming command parser, lenient parsing, instant commands, low-memory fallback, pictures, the check-and-fix round, budget, Pictures to Parts, privacy. |

## Quick orientation

- Entry point and CLI: [src/main.rs](../../src/main.rs).
- The design data and replay: [src/model.rs](../../src/model.rs).
- The window: [src/app.rs](../../src/app.rs) plus one file per panel in `src/app/`.
- The AI command language: [src/copilot.rs](../../src/copilot.rs).
- Build: `cargo run --release`; on low memory
  `$env:CARGO_INCREMENTAL='0'; cargo build --release -j 1`. Tests: `cargo test -j 1`.
