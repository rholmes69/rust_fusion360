# Architecture

FormForge is a single Rust binary (`formforge`) built on eframe/egui 0.31 with the glow
(OpenGL) renderer. The design is a plain data structure (`model::Document`) that is
*replayed* into solid bodies; everything else (viewport, checks, exports, the AI Copilot,
the MCP server) reads or edits that document.

## Module map

| Module | Responsibility |
| --- | --- |
| [src/main.rs](../../src/main.rs) | Command-line parsing, headless CLI modes (export, checks, BOM, drawing, MCP over stdio, arm generator), window setup (`eframe::run_native` with `Renderer::Glow`, 24-bit depth, 4x MSAA). |
| [src/model.rs](../../src/model.rs) | The design document: `Document`, `Param`, `Feature`, `FeatureKind`, `Joint`, `Appearance`, `Version`. Replay (`Replayer`, `replay`, `apply`), the resulting `Model` / `Body`, joint posing (`pose`), version diff (`compare`), load/save. |
| [src/sketch.rs](../../src/sketch.rs) | 2D sketches on a plane (`Sketch`, `SPoint`, `Entity`, `Constraint`, `PlaneKind`), the damped least-squares (Levenberg-Marquardt) constraint solver (`solve`, `SolveReport`, `Sketch::free_dof`), and closed-region detection (`profiles`, `Profile`, `default_profiles`). |
| [src/solid.rs](../../src/solid.rs) | Profiles to solids: `triangulate`, `Placement`, `prism`, `prism_edged`, `round_profile`, `revolve`; outlines of the robotics generators (`gear_profile`, `servo_mount_profile`, `robot_link_profile`, `servo_spec`). |
| [src/csg.rs](../../src/csg.rs) | Mesh booleans with BSP trees (csg.js algorithm in f64): `boolean(a, b, BoolOp)`, welding and `fix_t_junctions` so results stay watertight. |
| [src/geo.rs](../../src/geo.rs) | Polygon geometry (`Geo`, `Prim`): points plus polygons/polylines, transforms, bounds, volume, manifold checks. Y up, counter-clockwise outward winding. |
| [src/prims.rs](../../src/prims.rs) | Primitive generators: `make_box`, `make_sphere`, `make_tube`, `make_torus`, `make_grid`, `make_circle`, `make_line`. |
| [src/expr.rs](../../src/expr.rs) | Expression language for every value: numbers, parameter names, `+ - * / ^`, parentheses, functions (`sin`, `sqrt`, `min`, ...) and unit suffixes (`mm`, `cm`, `in`, `deg`). `eval`, `fmt`. |
| [src/hardware.rs](../../src/hardware.rs) | Catalogue of metric screws, nuts, washers, standoffs (`METRIC`), bearings (`BEARINGS`), servos (`SERVO_BODIES`), shafts and horns; `build` makes a part's solid, `hole_tool` makes a screw-hole cutter (`HoleFit`). |
| [src/shell.rs](../../src/shell.rs) | Tool solids for the Shell (`shell_tool`) and Rib (`rib_tool`) features. |
| [src/io.rs](../../src/io.rs) | OBJ/MTL and STL import/export (`export_stl`, `write_obj`, `load_geometry`) and `write_atomic` (temp file + rename). |
| [src/three_mf.rs](../../src/three_mf.rs) | 3MF export: one object per body with colours and material names in a stored (uncompressed) ZIP, converted from Y-up to Z-up. |
| [src/store.rs](../../src/store.rs) | Files kept under `%APPDATA%\FormForge`: autosave for crash recovery (`Recovery`), the part library (`save_part`, `list_parts`, `delete_part`), time helpers. |
| [src/settings.rs](../../src/settings.rs) | Per-user `settings.json` (`Settings`): Ollama host, models, OpenRouter key, budget, printer limits, MCP switch and port. |
| [src/print.rs](../../src/print.rs) | FDM printability checks (`check`, `BodyCheck`, `PrintSettings`), best orientation, bed layout (`arrange`, `off_bed`), text report. |
| [src/motion.rs](../../src/motion.rs) | Motion study: keyframes (`Keyframe`, `values_at`, `record`), collision tests between posed bodies (`Scene`, `Collider`), sweeps (`sweep_joints`, `sweep_timeline`), reach envelope (`reach`), text report. |
| [src/ik.rs](../../src/ik.rs) | Inverse kinematics by cyclic coordinate descent (`solve`), the arm generator (`ArmSpec`, `generate`) and the servo torque check (`torque_check`). |
| [src/bom.rs](../../src/bom.rs) | Bill of materials (`bom`, `BomRow`, `to_csv`, `to_markdown`, print estimates) and the SVG assembly drawing (`drawing_svg`). |
| [src/copilot.rs](../../src/copilot.rs) | The Copilot command language: schema, system prompts, lenient parsing (`parse_ai_content`), streaming parser (`StreamParser`), applying commands to a `Document` (`apply`, `Batch`), scene summary, design check, instant rules (`parse_simple`). |
| [src/llm.rs](../../src/llm.rs) | The Copilot worker thread (`Client`, `Request`, `Event`): Ollama model listing and streaming chat, picture description, low-memory fallback; delegates cloud calls to `openrouter`. |
| [src/openrouter.rs](../../src/openrouter.rs) | OpenRouter client: key handling, streamed and non-streamed chat, model catalogue, key check, usage/cost. |
| [src/multiview.rs](../../src/multiview.rs) | Pictures to Parts: view prompts, planner prompt, `PartRow` parts table, `parse_plan`, `build_request`, blocking `ask`/`describe` calls. |
| [src/mcp.rs](../../src/mcp.rs) | MCP server (JSON-RPC 2.0): tool list, `call_tool`, `handle`, the `Host` trait, stdio transport (`serve_stdio`, `Headless`) and the localhost HTTP transport (`spawn_http`). |
| [src/camera.rs](../../src/camera.rs) | Orbit camera (Y up) and projection helpers. |
| [src/render.rs](../../src/render.rs) | CPU-side mesh building (`RenderMesh`, testable) and the OpenGL `Renderer` used from an egui paint callback. |
| [src/examples.rs](../../src/examples.rs) | Sample designs (`SAMPLES`, `sample`): `robot_arm`, `servo_bracket`, `gear_pair`. |
| [src/app.rs](../../src/app.rs) | The egui `App`: document state, undo/redo, file actions, feature creation helpers, the per-frame `update`. |
| `src/app/*.rs` | UI pieces of `App`, one file per area (see below). |

## The document and replay

A `Document` holds:

- `params`: user parameters, evaluated in order by `Document::vars` (later ones may use
  earlier ones). Errors go to `Model::param_errors`.
- `features`: the timeline. Each `Feature` has an `id`, a `name`, a `suppressed` flag and a
  `kind: FeatureKind`. Values inside features are expression strings.
- `marker`: the rollback marker. Only `features[..active_len()]` are built.
  `Document::add` inserts new features at the marker.
- `joints`, `appearance` (per-body name, colour, visibility, material), `next_id`,
  `versions` (named snapshots) and `motion` (keyframes).

Body ids are derived from feature ids: `body_id(feature, n) = feature * 100 + n`, so a body
can always be traced to the feature that created it (`id / 100`).

`Replayer::run(doc)` turns the document into an `Arc<Model>`:

1. Evaluate the parameters. Their sorted `name=value` list seeds a running hash.
2. For each active feature, hash its serialized JSON into the running hash. If the cache
   entry at the same index has the same key, the cached `Model` is reused (so an unchanged
   prefix of the timeline is not rebuilt; a change at feature *i* rebuilds *i* and everything
   after it, and a parameter change rebuilds everything).
3. Otherwise clone the previous state and call `apply(model, feature)` unless the feature is
   suppressed. `apply` matches on `FeatureKind`, evaluates expressions (`ev`, `ev3`), builds
   tool geometry and adds it with `combine_new` (new body / join / cut / intersect;
   a cut without a target subtracts from every body whose bounds overlap the tool).
4. An `Err(String)` from `apply` is stored in `Model::errors` under the feature id; replay
   continues with the next feature. Errors therefore stay on the feature that caused them
   and are shown in the timeline and properties panel.
5. Names and colours from `appearance` are applied last, after the cached build, so changing
   appearance never forces a geometry rebuild.

`model::replay(doc)` is a cache-free one-shot replay used by the CLI, MCP and tests. The
app keeps a `Replayer` and calls `App::rebuild`, which replays only when the document
differs from the last replayed copy (`model_doc`).

`Model` also keeps every solved sketch (`sketches: HashMap<FeatureId, Arc<SolvedSketch>>`)
so the properties panel can list profiles and the viewport can draw sketches.

## Posing by joints

Bodies are always built in their unposed position. `model::pose(doc)` computes a world
transform per jointed body: for the joint whose `child` is the body,
`world(child) = world(parent) * joint.local()`, recursively (depth-limited to 64 to survive
joint loops). `Joint::local` is a rotation about `axis` through `origin` for
`JointKind::Revolute` (value in degrees) or a translation along `axis` for
`JointKind::Slider` (value in mm). Bodies without a joint stay put. The viewport, STL/3MF
export, print checks (`print::bodies`), collision checks and IK all use posed geometry.

## The App and its windows

`App` ([src/app.rs](../../src/app.rs)) owns:

- `doc`, `committed`, `undo`, `redo`, `saved`, `path`: the document and its history.
  Undo steps are whole `Document` snapshots (up to `UNDO_MAX` = 200). `commit` records a
  step at the end of a frame when the document changed and nothing is mid-edit (no pointer
  button down, no focused text field, no running Copilot answer, animation or motion
  playback). `commit_now` records immediately.
- `replayer`, `model`: the replay cache and the current `Model`.
- `sel` (`Sel`), `sketch` (`SketchEdit` while a sketch is open), `cam`, `renderer`.
- One state struct per window/panel, each in its own file under `src/app/`:

| Field | File | What it is |
| --- | --- | --- |
| (menu, ribbon, browser, timeline, properties) | [src/app/panels.rs](../../src/app/panels.rs) | `menu_bar`, `ribbon`, `browser`, `timeline`, `properties` / `props_feature` / `props_body` / `props_joint` / `props_params` |
| `sketch` | [src/app/sketch_ui.rs](../../src/app/sketch_ui.rs) | Sketch tools, constraints and dimensions drawn over the 3D view |
| (viewport) | [src/app/viewport.rs](../../src/app/viewport.rs) | Bodies, sketches, picking, view cube, camera controls; GL drawing via `egui::PaintCallback` |
| `copilot` | [src/app/copilot_ui.rs](../../src/app/copilot_ui.rs) | `CopilotState`: AI Copilot side panel and the glue that applies streamed commands |
| `views` | [src/app/views_ui.rs](../../src/app/views_ui.rs) | `ViewsState`: Pictures to Parts window |
| `print` | [src/app/print_ui.rs](../../src/app/print_ui.rs) | `PrintState`: Print Check window and print-ready export |
| `motion` | [src/app/motion_ui.rs](../../src/app/motion_ui.rs) | `MotionState`: Motion Study window |
| `arm` | [src/app/arm_ui.rs](../../src/app/arm_ui.rs) | `ArmState`: Arm Generator and IK window |
| `bom` | [src/app/bom_ui.rs](../../src/app/bom_ui.rs) | `BomState`: BOM and drawing window |
| `hw` | [src/app/hardware_ui.rs](../../src/app/hardware_ui.rs) | `HardwareState`: hardware catalogue and the Screw Hole button |
| `files` | [src/app/store_ui.rs](../../src/app/store_ui.rs) | `StoreState`: autosave, crash recovery, versions and part library windows |
| `mcp` | [src/app/mcp_ui.rs](../../src/app/mcp_ui.rs) | `McpState`: in-app MCP server and the approval prompt |

`App::update` runs once per frame in this order: handle close requests, `poll_copilot`,
`poll_views`, picture drops, `run_pending_copilot`, animation and motion ticks, keyboard
shortcuts, `rebuild`; then the panels (menu bar, ribbon, status bar, timeline, Copilot
panel, browser, properties, central viewport) and the floating windows (`confirm_window`,
`versions_window`, `library_window`, `hardware_window`, `views_window`, `print_window`,
`motion_window`, `arm_window`, `bom_window`, `mcp_window`), then `tick_mcp`,
`recovery_window`, sketch solving, a final `rebuild`, `commit` and `tick_autosave`.

## Threads and channels

The UI thread owns the `Document`. Other threads never touch it; they talk to the UI
thread over `std::sync::mpsc` channels and call `egui::Context::request_repaint` so the
next frame picks up their messages.

- **Copilot worker** ([src/llm.rs](../../src/llm.rs)). `llm::Client::new` spawns one thread
  named `copilot` with a `Request` channel in and an `Event` channel out, plus a shared
  `cancel: Arc<AtomicBool>`. Requests are handled one at a time: `ListModels`,
  `RemoteModels`, `CheckKey`, `Chat(ChatJob)`. A chat sends `Event::Note`,
  `Event::Described` and `Event::Delta { reply, commands }` while streaming and ends with
  `Event::Done` or `Event::Error`. `App::poll_copilot` drains the channel every frame (even
  with the panel closed) and applies commands as they arrive.
- **Pictures to Parts** ([src/app/views_ui.rs](../../src/app/views_ui.rs)). Reading views and
  planning each spawn a short-lived `std::thread` that makes blocking calls through
  `multiview::describe` / `multiview::ask` and sends `Msg::Described`, `Msg::Planned` and
  `Msg::Finished` back; `App::poll_views` reads them. The build step goes through the normal
  Copilot worker.
- **CSG** ([src/csg.rs](../../src/csg.rs)). `boolean` normalizes both meshes into a unit box,
  then `boolean_unit` runs the BSP union/subtract/intersect on a thread named `csg` with a
  256 MiB stack (BSP recursion is deep) and joins it immediately. It is synchronous from the
  caller's point of view; a panic in that thread becomes the error "the boolean failed on
  this geometry".
- **MCP HTTP server** ([src/mcp.rs](../../src/mcp.rs)). `spawn_http(port, tx, wake)` binds
  `127.0.0.1:port` with `tiny_http` and serves `POST /mcp` on its own thread. Requests with a
  non-local `Origin` header get 403. Each JSON-RPC message is sent to the UI thread as
  `mcp::Request = (Value, Sender<Option<Value>>)`, `wake()` requests a repaint, and the HTTP
  thread waits up to 120 seconds on the reply channel (504 on timeout, 202 for
  notifications). On the UI thread, `App::tick_mcp` starts/stops the server to match
  `settings.mcp_enabled`, answers read calls at once, and queues write calls
  (`mcp::is_write_call`) in `McpState::waiting` until the user picks **Allow for this
  session** or **Deny** in `approval_window`. `App` implements `mcp::Host`, with
  `may_write` returning the session approval. Dropping the `HttpServer` sets its stop flag.
- **MCP over stdio** (`formforge --mcp`) runs `serve_stdio` on the main thread with a
  `Headless` host; no window is created.

## Data flow

```mermaid
flowchart LR
    subgraph Inputs
        UI["Ribbon / properties / sketch editor"]
        CP["Copilot worker thread<br/>llm.rs + openrouter.rs"]
        MV["Pictures to Parts threads<br/>multiview.rs"]
        MCP["MCP HTTP thread / stdio<br/>mcp.rs"]
        FILE[".formforge file / autosave / library"]
    end
    CP -- "Event::Delta / Done (mpsc)" --> APPLY["copilot::apply<br/>Batch"]
    MV -- "parts table -> build_request" --> CP
    MCP -- "(request, reply sender) (mpsc)" --> HOST["mcp::call_tool<br/>run_commands uses copilot::apply"]
    UI --> DOC
    APPLY --> DOC
    HOST --> DOC
    FILE -- "Document::load / from_json" --> DOC
    DOC[("model::Document<br/>params, features, joints,<br/>appearance, versions, motion")]
    DOC -- "App::commit" --> UNDO["undo / redo snapshots"]
    DOC -- "Replayer::run<br/>(cached per feature)" --> MODEL[("model::Model<br/>bodies, sketches, errors")]
    DOC -- "model::pose" --> POSE["joint transforms"]
    MODEL --> VIEW["viewport + render.rs"]
    POSE --> VIEW
    MODEL --> CHECKS["print.rs / motion.rs / ik.rs / bom.rs"]
    POSE --> CHECKS
    MODEL --> EXPORT["io.rs STL/OBJ, three_mf.rs, bom.rs SVG"]
    POSE --> EXPORT
    DOC -- "Document::save (write_atomic)" --> FILE
```

Copilot answers and MCP `run_commands` both use the same command language and the same
`copilot::apply`, so anything an agent can do the Copilot can do and vice versa. In the app,
a whole Copilot answer (including the automatic fix round) becomes one undo step because
`commit` is held off while `copilot.busy` is set and `end_ai_batch` calls `commit_now` at
the end.
