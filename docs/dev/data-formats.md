# Data formats

## The .formforge design file

A design is the `model::Document` struct ([src/model.rs](../../src/model.rs)) serialized
with serde as pretty-printed JSON (`Document::to_json`).

- **Versioned.** The top-level `version` field is `model::FORMAT_VERSION` (currently `1`).
  `Document::from_json` refuses files whose `version` is higher ("this design was saved by
  a newer FormForge"). Older or partial files load because most fields carry
  `#[serde(default)]`.
- **Atomic save.** `Document::save` calls `io::write_atomic`, which writes
  `<path>.tmp` and then renames it over `<path>`, so a crash never leaves half a file.
  The same helper writes settings, autosaves, STL/3MF/SVG exports and library parts.

### Top-level fields

| Field | Type | Notes |
| --- | --- | --- |
| `version` | integer | Format version. Required. |
| `params` | array of `Param` | `{ "name", "expr", "comment" }`. `comment` defaults to `""`. Evaluated in order. |
| `features` | array of `Feature` | The timeline. Required. |
| `marker` | integer or null | Rollback marker: only features before this index are built. `null` = all. |
| `joints` | array of `Joint` | Default `[]`. |
| `appearance` | object | Body id (as a string key) to `Appearance`. Default `{}`. |
| `next_id` | integer | Next id for features and joints (shared counter). Required. |
| `versions` | array of `Version` | Named snapshots. Omitted when empty. |
| `motion` | array of `Keyframe` | Motion study keys. Omitted when empty. |

`Feature` is `{ "id", "name", "suppressed", "kind" }` (`suppressed` defaults to false).
`kind` is a `FeatureKind`, serialized in serde's default externally tagged form: an object
with one key, the variant name. Variant names are: `Sketch`, `Extrude`, `Revolve`, `Box`,
`Cylinder`, `Sphere`, `Torus`, `Gear`, `ServoMount`, `RobotLink`, `Move`, `Pattern`,
`Mirror`, `Combine`, `Import`, `Hardware`, `ScrewHole`, `Shell`, `Rib`, `Component`.

Conventions inside features:

- Every dimension is a **string expression** (see [src/expr.rs](../../src/expr.rs)), e.g.
  `"40"`, `"w / 2 + 3 mm"`. Positions are arrays of three strings.
- Unit enums serialize as their variant name: `op` is `"NewBody" | "Join" | "Cut" |
  "Intersect"` (default `NewBody`); `axis` is `"X" | "Y" | "Z"` (default `Y`); `plane` is
  `"XY"` (front, normal +Z) `| "XZ"` (top/ground, normal +Y) `| "YZ"` (side, normal +X);
  `direction` is `"OneSide" | "Reversed" | "Symmetric"`; ScrewHole `fit` is
  `"Clearance" | "Tapped" | "Counterbore" | "HeatSet"`.
- `target` is a body id or `null`. Body ids are `feature_id * 100 + n`.
- Defaults applied on load: `pressure` (Gear) `"20"`, `lightening` (RobotLink) `"0"`,
  `angle` (Move) `"0"`, `length` (Hardware) `"0"`, `scale` (Import) `"1"`.
- `edges` (Box, Extrude: corner/edge rounds and chamfers) is omitted when it equals
  `Edges::default()` (`corner: "0"`, `edge: "0"`, `top: true`, others false).
- `RevolveAxis` is `"SketchU"`, `"SketchV"` or `{ "Line": <entity index> }`.
  `PatternKind` is `{ "Linear": { "axis", "spacing" } }` or
  `{ "Circular": { "axis", "center", "angle" } }`.
- A `Sketch` is `{ "plane", "offset", "points", "entities", "constraints" }`. Points are
  `{ "x", "y", "fixed" }` (point 0 is the fixed origin). Entities are tagged:
  `{ "Line": { "a", "b", "construction" } }`, `{ "Circle": { "c", "r", "construction" } }`,
  `{ "Arc": { "c", "a", "b", "construction" } }`. Constraints are tagged too, e.g.
  `{ "Horizontal": { "line": 0 } }`, `{ "Length": { "line": 0, "value": "len" } }`,
  `{ "Radius": { "circle": 4, "value": "3" } }`.
- `Component` embeds the whole library part as `design` (a nested `Document`), with
  `part`, `values` (parameter overrides), `only` (kept body ids) and `position`.

`Joint`: `{ "id", "name", "kind": "Revolute" | "Slider", "parent": <body id or null for
ground>, "child", "origin": [x, y, z], "axis", "value", "min", "max" }`. These are plain
numbers (degrees or mm), not expressions.

`Appearance`: `{ "name": string or null, "color": [r, g, b] (0..1) or null, "visible":
bool (default true), "material": index into model::MATERIALS }` where the materials are
PLA, PETG, ABS, Nylon, Aluminium 6061, Steel.

### Example

A 60 x 4 x 40 plate driven by parameters, with a hole cut into it and a pin on a revolute
joint:

```json
{
  "version": 1,
  "params": [
    { "name": "w", "expr": "60", "comment": "plate width" },
    { "name": "t", "expr": "4", "comment": "" }
  ],
  "features": [
    {
      "id": 1,
      "name": "Box1",
      "suppressed": false,
      "kind": {
        "Box": { "size": ["w", "t", "40"], "position": ["0", "0", "0"], "op": "NewBody", "target": null }
      }
    },
    {
      "id": 2,
      "name": "Cylinder1",
      "suppressed": false,
      "kind": {
        "Cylinder": { "radius": "1.6", "height": "20", "axis": "Y", "position": ["20", "-5", "0"], "op": "Cut", "target": 100 }
      }
    },
    {
      "id": 3,
      "name": "Cylinder2",
      "suppressed": false,
      "kind": {
        "Cylinder": { "radius": "3", "height": "15", "axis": "Y", "position": ["-20", "t", "0"], "op": "NewBody", "target": null }
      }
    }
  ],
  "marker": null,
  "joints": [
    {
      "id": 4,
      "name": "Pin spin",
      "kind": "Revolute",
      "parent": 100,
      "child": 300,
      "origin": [-20.0, 4.0, 0.0],
      "axis": "Y",
      "value": 0.0,
      "min": -180.0,
      "max": 180.0
    }
  ],
  "appearance": {
    "100": { "name": "Plate", "color": [0.95, 0.55, 0.2], "visible": true, "material": 1 },
    "300": { "name": "Pin", "color": null, "visible": true, "material": 0 }
  },
  "next_id": 5
}
```

For larger real examples, see the sample builders in [src/examples.rs](../../src/examples.rs)
(`robot_arm`, `servo_bracket`, `gear_pair`); saving a sample from **File > Samples** gives
the exact JSON.

### Versions inside the file

**File > Versions** stores named snapshots in the design itself, in `versions`:
`Version { name, time, snapshot }`, where `time` is seconds since 1970 (UTC) and
`snapshot` is a full `Document` with its own `versions` cleared
(`Document::add_version`). `Document::restore_version` replaces the design with a snapshot
but keeps the list. `model::compare(old, new)` produces the "what changed" lines shown in
the window. Library parts are saved with `versions` cleared.

## Per-user files under %APPDATA%\FormForge

`settings::path()` is `%APPDATA%\FormForge\settings.json` (falling back to the system temp
directory when `APPDATA` is not set). The environment variable `FF_SETTINGS` overrides the
full path. `store::Store::user()` uses the same folder for everything else:

| Path | Written by | Content |
| --- | --- | --- |
| `settings.json` | `Settings::save` | See below. |
| `autosave\recovery.json` | `Store::write_autosave` | `Recovery { path, time, design }`: the source file path (or null), save time, and the full `Document`. Written every `store::AUTOSAVE_SECS` (60 s) while there are unsaved changes; removed after a save or a clean exit. If it exists at start-up the recovery window offers to restore it. |
| `library\<name>.formforge` | `Store::save_part` | Ordinary design files (versions cleared). The name is cleaned by `store::clean_name`. Inserted into designs as a `Component` feature. |

### settings.json

`Settings` ([src/settings.rs](../../src/settings.rs)) has `#[serde(default)]`, so missing
fields take their defaults and unknown files load as defaults.

| Field | Default | Meaning |
| --- | --- | --- |
| `ollama_host` | `"http://127.0.0.1:11434"` | Ollama base URL (`settings::DEFAULT_OLLAMA`). |
| `model` | `""` | Builder model, e.g. `"qwen3:8b"` or `"openrouter:vendor/model"`; empty = pick the best installed local model. |
| `vision_model` | `""` | Picture-reading model; empty = pick an installed local vision model. |
| `openrouter_key` | `""` | OpenRouter API key. Stored only here, never in a design file. |
| `remote_models` | `["openrouter:anthropic/claude-haiku-4.5"]` | Cloud models added from the catalogue. |
| `copilot_open` | `true` | Whether the Copilot panel opens at start. |
| `prompt_mode` | `"auto"` | `"auto"` (compact prompt for local models), `"compact"` or `"full"`. |
| `fast_model` | `""` | Optional model for quick edits; empty = use the builder for everything. |
| `budget_usd` | `1.0` | OpenRouter spending limit per session in USD (0 = no limit). |
| `print` | see below | `print::PrintSettings` (also `#[serde(default)]`). |
| `mcp_enabled` | `false` | Agent access (MCP HTTP server) on/off. |
| `mcp_port` | `8765` | MCP HTTP port. |

`print`: `nozzle` 0.4, `min_wall` 0.8, `overhang_deg` 45.0, `bridge_max` 10.0,
`bed` [220.0, 220.0, 250.0] (mm and degrees).

When the key in settings is empty, `openrouter::key()` falls back to the
`OPENROUTER_API_KEY` environment variable.

## The Copilot command language

Defined in [src/copilot.rs](../../src/copilot.rs). The model (or an MCP client through
`run_commands`) answers **one JSON object**:

```text
{"reply": "<one short sentence>", "commands": [{"action": "...", ...}, ...]}
```

Each command is a `copilot::Command`:

| Field | Aliases accepted | Meaning |
| --- | --- | --- |
| `action` | | One of `ACTIONS` (required). |
| `type` | `feature_type`, `shape_type` | Feature type for `add`; joint kind for `add_joint`. |
| `name` | | New feature/body name, parameter name, joint name. |
| `target` | `node`, `of` | Body, feature, joint or parameter acted on. Also `"last"` and `"selected"`. Numbers and booleans are accepted as strings. |
| `params` | `parameters`, `props`, `properties` | Object of feature parameters. |
| `op` | `operation` | `new`, `join`, `cut`, `intersect`. |
| `value` | `expr`, `expression` | Number, expression or flag. |
| `color` | `colour` | Name, `#rrggbb` or `[r, g, b]`. |
| anything else | | Collected in `extra` and merged into `params` (small models often put parameters at the top level). |

`ACTIONS`: `add`, `plate`, `edit`, `set_parameter`, `delete`, `rename`, `set_color`,
`set_material`, `fillet`, `chamfer`, `hide`, `show`, `suppress`, `add_joint`, `set_joint`,
`load_sample`, `clear`, `frame`, `undo`, `redo`, `chat`. `apply_inner` also accepts
synonyms (for example `create`/`add_shape` for `add`, `modify`/`change` for `edit`,
`paint` for `set_color`).

`TYPES` for `add`: `Box`, `Cylinder`, `Hole`, `ScrewHole`, `Sphere`, `Torus`, `Gear`,
`ServoMount`, `RobotLink`, `Hardware`, `Shell`, `Rib`, `Move`, `Pattern`, `Mirror`,
`Combine`. `Hole` is a Cylinder whose `op` defaults to cut. `canonical_type` maps many
words to these (`cube` -> Box, `drill` -> Hole, `spur gear` -> Gear, `gusset` -> Rib, ...),
and a type like `"M3"` becomes a clearance hole.

Conventions given to the model: millimetres and degrees, Y up, X right, Z towards the
viewer, ground at y = 0. A Box `position` is the centre of its bottom face; a Cylinder grows
along +axis from the centre of its base; planes are `top` (XZ), `front` (XY), `side` (YZ).

Worked example (the few-shot pair `EXAMPLE_REQUEST` / `EXAMPLE_ANSWER` sent with every full
prompt; the test `worked_examples_build_clean_designs` checks it builds one watertight body
with no errors and that changing `plate_w` widens it):

Request: "make a 60 x 40 mounting plate 4 mm thick with an SG90 servo mount on it and a 10
mm pivot pin at one end"

```json
{"reply": "Built a 60 x 40 x 4 mm plate with an SG90 mount and a pivot pin; the sizes are parameters.",
 "commands": [
  {"action": "set_parameter", "name": "plate_t", "value": "4"},
  {"action": "set_parameter", "name": "plate_w", "value": "60"},
  {"action": "add", "type": "Box", "name": "Plate", "params": {"size": ["plate_w", "plate_t", "40"], "position": [0, 0, 0]}, "op": "new"},
  {"action": "add", "type": "ServoMount", "name": "Servo mount", "params": {"servo": "SG90", "thickness": 3, "margin": 3, "plane": "top", "position": [0, "plate_t", 0]}, "op": "join", "target": "Plate"},
  {"action": "add", "type": "Cylinder", "name": "Pin", "params": {"diameter": 10, "height": 15, "axis": "Y", "position": ["plate_w / 2 - 5", "plate_t", 0]}, "op": "join", "target": "Plate"},
  {"action": "set_material", "target": "Plate", "value": "PETG"},
  {"action": "set_color", "target": "Plate", "color": "orange"}
 ]}
```

`copilot::apply(doc, batch, command)` returns `LogLine`s (`Level::Ok | Warn | Error`) for
the chat log or the MCP result. `frame`, `undo` and `redo` are queued in `Batch::app` as
`AppAction`s for the window to run after the answer. See
[ai-integration.md](ai-integration.md) for how answers are parsed and streamed.

## Outputs

- **STL** (`io::export_stl`): binary triangles of every visible body, posed. CLI
  `--export-stl`. The app's STL/OBJ export writes the selected body only when a body is
  selected. OBJ (`io::write_obj`) writes a `.mtl` library next to the `.obj` with one
  material per colour.
- **3MF** (`three_mf::export_3mf`): a ZIP with stored (uncompressed) entries
  (`[Content_Types].xml`, `_rels/.rels`, `3D/3dmodel.model`). One object per body, named
  after the body, with a base material per (material, colour) pair; coordinates converted
  from Y-up to Z-up with `(x, y, z) -> (x, -z, y)`. The Print Check window and
  `--export-3mf --lay-out` can turn and arrange bodies on the bed first (`print::arrange`).
- **SVG drawing** (`bom::drawing_svg`): an A3 sheet with front, top and right views (hidden
  edges dashed), overall dimensions, an iso view with balloons matching the BOM, the BOM
  table and a title block. CLI `--drawing`, MCP `drawing` / `export` with format `svg`.
- **BOM** as CSV (`bom::to_csv`) or Markdown (`bom::to_markdown`).
