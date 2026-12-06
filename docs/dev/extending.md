# Extending FormForge

Each guide lists the real places to touch. The compiler helps a lot: most code matches on
`FeatureKind` exhaustively, so a new variant shows you the `match`es you missed. Matches
with a `_ =>` arm (noted below) will not warn you, so check those by hand.

## Add a new feature type (a shape or generator)

Example: a new generator `Pulley { teeth, width, bore, plane, position, op, target }`.

1. **Model variant** - [src/model.rs](../../src/model.rs)
   - Add the variant to `FeatureKind`. Store dimensions as `String` expressions and
     positions as `[String; 3]`; use `PlaneKind`, `Axis`, `BodyOp` and `Option<BodyId>`
     like the existing generators (`Gear`, `RobotLink`).
   - Give every field that might be missing in older files a `#[serde(default)]` or
     `#[serde(default = "...")]` (see `zero`, `one`, `pressure20`).
   - Add it to `FeatureKind::type_name` (this is also the base of auto names like
     `Pulley1`), to `body_refs` if it reads a body (the `_ => vec![]` arm will not warn you),
     and to `sketch_ref` if it is built from a sketch (also has a `_` arm).
2. **Replay** - `apply` in [src/model.rs](../../src/model.rs)
   - Add a match arm. Evaluate values with `ev(m, expr, "what")` / `ev3`, validate with
     `positive`, build a `Geo` (2D outline in [src/solid.rs](../../src/solid.rs) plus
     `solid::prism` / the local `plate` helper, or a primitive from
     [src/prims.rs](../../src/prims.rs)), then hand it to
     `combine_new(m, f, geo, *op, *target)` so new body / join / cut / intersect work like
     everywhere else. Return `Err(String)` with a short, user-facing message; it is shown on
     the feature.
   - Keep solids closed and outward-facing; the CSG and the print checks depend on it.
3. **UI creation** - [src/app.rs](../../src/app.rs) and [src/app/panels.rs](../../src/app/panels.rs)
   - Add a default instance in a creation helper: `App::add_primitive`,
     `App::add_robot_part` or `App::modify` (or a new helper that calls
     `App::add_feature(kind, status_message)`).
   - Add a ribbon button in `App::ribbon`: push a key into the right `group(...)` (CREATE,
     MODIFY, ROBOTICS, ...) and route it in the `match act { ... }` at the end.
   - Add a short code to `kind_short` and (optionally) a colour to `kind_color` for the
     timeline.
4. **Property panel** - `App::props_feature` in [src/app/panels.rs](../../src/app/panels.rs)
   - Add a match arm using the existing helpers (`row`, `expr_edit`, `xyz`, `plane_combo`,
     body combo boxes built from `bodies`). Edits change `self.doc` directly; replay and the
     undo step happen automatically at the end of the frame.
5. **Copilot action** - [src/copilot.rs](../../src/copilot.rs)
   - Add the type name to `TYPES` and the words a model may use to `canonical_type`.
   - Build it in `make_feature` from the parameter helper `P` (`p.expr`, `p.vec3`,
     `p.plane`, `p.flag`, ...); accept a few aliases for each key.
   - Add it to `current_params` (used by `edit` and by `scene_summary`; it has a
     `_ => return None` arm, and without an entry the Copilot cannot edit the feature),
     and to `makes_new_body` / `changed_body` so `"last"` and naming follow it (both have
     `_` arms).
   - Describe it in the `REFERENCE` text used by `system_prompt` and, briefly, in
     `system_prompt_compact`. The test `schema_lists_every_action` fails if a `TYPES` entry
     is missing from the prompt.
6. **Other consumers** - check whether [src/bom.rs](../../src/bom.rs) should treat it
   specially (it does for `Hardware`), and whether `print`, `motion` or `three_mf` need
   anything (usually not: they work on bodies).
7. **Save compatibility** - a new variant or a new field with a serde default is additive:
   existing files still load. Older builds of FormForge cannot read a file that uses the
   new variant (they fail with "not a FormForge design: ..."). If you change the meaning of
   existing data, bump `model::FORMAT_VERSION` so older builds report "saved by a newer
   FormForge" instead; `Document::from_json` rejects only versions higher than its own.
8. **Tests** - add a replay test in `model::tests` (no errors, closed manifold via
   `geo.is_closed_manifold()`, a volume or bounds check) and a command test in
   `copilot::tests` (the `run` helper applies an answer string to a document). Extend
   `model::tests::json_roundtrip` if the variant has unusual serde attributes.

## Add a Copilot action

All in [src/copilot.rs](../../src/copilot.rs) unless noted.

1. Add the action name to `ACTIONS`. `command_schema` builds the `enum` for the `action`
   field from it, so Ollama's schema-constrained decoding will allow it, and
   `schema_lists_every_action` checks the count.
2. Handle it in `apply_inner`: add a match arm (accept synonyms, as the other arms do).
   Resolve names with `resolve_body` / `resolve_feature` / `need_body`, read values from
   `c.value`, `c.target`, `c.name` and `merged_params(c)`, change the `Document`, push
   `ok(...)` / `warn(...)` log lines, and return `Err(String)` for failures (it becomes an
   `error` log line).
   - Record features you add or edit in `b.touched` so `check_design` reviews them.
   - If the action needs the window (camera, history), add an `AppAction` variant, push it
     to `b.app`, and handle it in `App::end_ai_batch` in
     [src/app/copilot_ui.rs](../../src/app/copilot_ui.rs).
   - If it replaces the document, set `b.replaced` (see `clear` and `load_sample`).
3. Document it in `system_prompt` (one line in the action list) and in
   `system_prompt_compact`. Keep the compact prompt under half the full prompt's length
   (asserted by `schema_lists_every_action`).
4. Optional: if a plain-English phrase should work without a model, extend `parse_simple`.
5. Tests: add the action to `every_action_does_something_sensible` or a new test. The MCP
   `run_commands` tool and `command_help` pick the action up automatically.

## Add an MCP tool

All in [src/mcp.rs](../../src/mcp.rs).

1. **tools/list entry**: add a `tool(name, description, input_properties, required, write)`
   call to `tools()`. `write` sets `annotations.readOnlyHint` to its negation.
2. **Write tools**: if the tool changes the design or writes files, add its name to
   `WRITE_TOOLS` (the array length is part of the type). `is_write_call` uses this list, so
   the in-app server will hold the call until the user approves the session, and
   `call_tool` refuses it when `Host::may_write` is false. The test `handshake_and_tool_list`
   checks that `readOnlyHint` matches `WRITE_TOOLS` for every tool.
3. **Dispatch**: add a match arm in `call_tool`. You get a clone of the document and a
   fresh `model::replay`; read from those, write through `host.doc()`, and return
   `text(...)` or `error_result(...)`. Require absolute paths for anything that writes
   files (see `export`).
4. **Host trait**: if the tool needs something the host must provide (beyond `doc`,
   `path`, `set_path`, `may_write`, `denied`), add a method to `Host` and implement it for
   both `Headless` (in [src/mcp.rs](../../src/mcp.rs)) and `App` (in
   [src/app/mcp_ui.rs](../../src/app/mcp_ui.rs)).
5. **Tests**: extend `builds_a_part_and_checks_it` (call through `handle` with a
   `Headless` host) and, for write tools, `writes_need_permission`.
6. Update the tool list in the [README](../../README.md) "Agent access (MCP)" section.

## Add a UI panel or window

The floating windows (Print Check, Motion Study, Arm Generator, BOM & Drawing, Pictures to
Parts, Hardware, Agent access) all follow one pattern:

1. Create `src/app/<name>_ui.rs` with a top doc comment, a state struct deriving `Default`
   with `pub open: bool` plus whatever the window keeps (see `BomState` in
   [src/app/bom_ui.rs](../../src/app/bom_ui.rs), `PrintState` in
   [src/app/print_ui.rs](../../src/app/print_ui.rs)), and an
   `impl App { pub(super) fn <name>_window(&mut self, ctx: &egui::Context) { ... } }` that
   returns early when `!self.<name>.open` and shows an `egui::Window` with
   `.open(&mut open)`, then writes `open` back.
2. Register it in [src/app.rs](../../src/app.rs): `mod <name>_ui;`, a `pub <name>:
   <name>_ui::<Name>State` field on `App`, `Default::default()` in `App::new`, and a call to
   `self.<name>_window(ctx)` in `update` next to the other windows.
3. Open it from the ribbon (`App::ribbon`, typically a `ui.selectable_label(self.<name>.open,
   ...)` toggle) and/or the menu (`App::menu_bar`). Optionally add a start-up flag in
   [src/main.rs](../../src/main.rs) that sets `a.<name>.open` (see `--motion`, `--arm`).
4. Expensive results should be cached by a key of what they depend on, as `print_key` /
   `refresh_print` do (hash of the `Arc<Model>` pointer, settings, appearance and joints).
5. Per-frame work (animation, background results) goes in a `tick_<name>` or
   `poll_<name>` method called from `update`, like `tick_motion`, `poll_views` and
   `tick_mcp`. Background threads must send results over an `mpsc` channel and call
   `ctx.request_repaint()`; never touch `App` from another thread.
6. Keep logic that can be tested out of the UI file, in a plain module under `src/` (as
   `print.rs`, `motion.rs`, `bom.rs` are), with its own tests.

## Add a hardware item

In [src/hardware.rs](../../src/hardware.rs):

- **A new size of an existing kind**: add a row to `METRIC` (screws, nuts, washers,
  standoffs, insert holes), `BEARINGS` or `SERVO_BODIES`, and update the array length in
  its type. `sizes(part)` reads these tables, so the catalogue window and the Copilot pick
  it up. For a new servo, also add it to `ik::SERVOS` in [src/ik.rs](../../src/ik.rs)
  (stall torque and mass, used by the torque check and the BOM mass) and, if it should get
  a Servo Mount, to `solid::servo_spec` and `solid::SERVOS` in
  [src/solid.rs](../../src/solid.rs).
- **A new kind of part**: add it to `PARTS`, handle it in `sizes`, `has_length`,
  `default_length`, `build` (return a closed `Geo` placed with `Placement::at(plane,
  origin)`; "up" is the plane normal) and `describe`. Add a mass rule in `hardware_mass` in
  [src/bom.rs](../../src/bom.rs) if steel is wrong. Mention it in the Hardware line of
  `copilot::system_prompt` (and the compact prompt), and in `canonical_type` /
  the `is_hardware` word list in `apply_inner` if models may name it directly.
- The test `every_part_and_size_builds_a_closed_solid` builds every part in every size;
  `sizes_match_the_tables` checks the table values.

## Add a sample

1. Write a builder `pub fn my_sample() -> Document` in
   [src/examples.rs](../../src/examples.rs), using the helpers there (`param`, `p3`,
   `name_body`, `Document::add`, `body_id`, `d.new_id()` for joints).
2. Add `("my_sample", "Label shown in the menu")` to `SAMPLES` (update the array length) and
   a match arm in `sample`.
3. It then appears in **File > Samples**, works with `--sample my_sample` (window and CLI
   modes) and with the Copilot's `load_sample` action. Update the sample names listed in
   `copilot::system_prompt` (`load_sample: name = ...`).
4. `every_sample_builds_watertight_bodies` checks it replays without errors and every body
   is watertight.
