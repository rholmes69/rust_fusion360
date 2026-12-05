# FormForge

<img src="assets/icons/formforge-256.png" width="96" align="right" alt="FormForge icon">

A **parametric CAD** app for designing **robot parts**, written in Rust. You draw 2D
sketches held by constraints and dimensions, turn them into solids with features on a
timeline, and drive everything from named parameters, so a design stays editable. The
workflow is inspired by professional parametric CAD tools; FormForge is an
independent, original project.

## Features

- **Sketches** on the top, front or side plane (with an offset): lines, rectangles,
  circles and arcs, snapping to the grid and to existing points.
  - **Constraints**: coincident, horizontal, vertical, parallel, perpendicular, equal,
    tangent, point-on-line, fix, construction geometry.
  - **Dimensions**: length, distance, radius, diameter and angle. Type a number or an
    expression (`width / 2 + 3 mm`). A least-squares solver keeps every constraint met
    and shows how many degrees of freedom are left.
  - Closed regions are found automatically (also where lines split a shape); a circle
    inside a rectangle makes a plate with a hole.
- **Solid features**: Extrude (one side, reversed, symmetric), Revolve (about a sketch
  axis or line), Box, Cylinder, Sphere, Torus. Each can make a **new body** or
  **join / cut / intersect** an existing one. Cuts without a target hit every body they touch.
- **Modify**: Move / rotate / copy, linear and circular Pattern, Mirror, Combine.
- **Robotics generators**: involute **spur gears** (module, teeth, pressure angle, bore),
  **servo mounts** for SG90, MG996R and DS3218 servos, and **robot arm links** with pivot
  and lightening holes.
- **Hardware** (Insert > Hardware): socket head cap screws, hex nuts, washers and
  standoffs (M2-M8), ball bearings (608, 625, 688, 6000 ...), shafts, and SG90 / MG90S /
  MG996R / DS3218 servo bodies and horns, placed on top of the selected body.
- **Screw holes** (Insert > Screw Hole): clearance, tapped, counterbored or heat-set
  insert holes sized from the screw table, cut down into the selected body.
- **Joints**: revolute and slider joints between bodies, chained parent to child, with
  limits. Drag a slider to pose the robot or press **Animate** to sweep every joint.
- **Timeline** with a rollback marker, suppress, reorder, rename and delete. Only
  features that changed are rebuilt.
- **Parameters** table: named values that may depend on each other.
- **Inspect**: volume, mass for PLA / PETG / ABS / Nylon / aluminium / steel, surface
  area, size and a watertight (printable) check per body.
- **Files**: `.formforge` designs (versioned JSON, atomic save), STL / OBJ import, STL
  and OBJ export (one object per body, with colours) of the bodies as posed.
- **Autosave and recovery**: unsaved work is written to `%APPDATA%\FormForge\autosave`
  every minute; after a crash FormForge offers to recover it.
- **Versions** (File > Versions): named snapshots kept inside the design file, with a
  list of what changed since each one and one-click restore (undoable).
- **Part library** (Insert > Library): save a design or a single body as a reusable part,
  then insert it into other designs as a *Component* whose parameters you can change.
- Undo / redo for everything, a view cube and standard views, outline edges.
- **AI Copilot** (Ctrl+K): describe a part in words ("a servo bracket for an MG996R with
  four M3 holes") or drop 1-9 pictures, and a local **Ollama** model or a cloud model on
  **OpenRouter** builds it as ordinary, editable timeline features and parameters.

## Pictures to parts

**Pictures to Parts** (ribbon) turns 1-9 photos or drawings of a robot or robot part into a design:

1. Add or drop the pictures and tag each view (Front, Back, Left, Right, Top, Bottom, Iso, Detail).
   Give a scale ("the base is 120 mm wide") and an optional note.
2. Pick a model for each step, local (Ollama) or cloud (OpenRouter): a **vision** model reads the
   views, a **planner** turns them into a parts table, a **builder** builds it.
3. **Read views**, then **Plan parts**. Check and edit the parts table: name, type, size, position,
   material, count, parent part and joint.
4. **Build** sends the table to the Copilot, which makes one named body per row, adds the joints and
   checks the result. The whole build is one undo step. Cloud costs are shown and count against the
   Copilot budget.

## AI Copilot

Open it with **AI Copilot** on the ribbon or **Ctrl+K**.

- **Local models**: install [Ollama](https://ollama.com) and a chat model, e.g.
  `ollama pull qwen3:8b` (or `qwen3:4b` on machines with little memory). FormForge lists the
  installed models; if one doesn't fit in memory it retries once with the next smaller one.
- **Cloud models**: paste an OpenRouter key under **Settings**, press **Test key**, then
  **Browse cloud models** and add one (Claude Haiku is a good, cheap start). The key is
  stored only in `%APPDATA%\FormForge\settings.json`, never in the project. Each answer
  shows its tokens and cost, and a per-session budget (default $1) stops spending.
- **Pictures**: attach or drop up to 9 pictures; a vision model describes them and the
  builder model builds from the description.
- Commands stream in and apply as they arrive; the whole answer is **one undo step**.
  After building, FormForge checks the design (broken features, cuts that miss, parts
  below the ground) and asks the model for one round of fixes.
- Simple requests work instantly without a model: `undo`, `make it red`,
  `paint forearm blue`, `hide the servo mount`, `delete it`.
- Start with a prompt (for testing): `formforge --copilot "a 60 mm gear with 30 teeth"`
  and optionally `--copilot-model qwen3:4b`.

## Build and run

Needs a Rust toolchain (1.82 or newer) on Windows, Linux or macOS with OpenGL 3.3.

```powershell
cargo run --release
```

On a machine with little free memory, build with one job and no incremental cache:

```powershell
$env:CARGO_INCREMENTAL='0'; cargo build --release -j 1
```

Open a sample from **File > Samples** or start one directly:

```powershell
cargo run --release -- --sample robot_arm
```

Export a design to STL without opening a window:

```powershell
cargo run --release -- design.formforge --export-stl design.stl
```

## Tests

```powershell
cargo test -j 1
```

The tests cover the expression language, the sketch solver and profile finding,
triangulation, extrude and revolve (closed, outward-facing meshes with the right
volumes), every feature type, the replay cache, joints, file round trips, the samples and
the Copilot (command parsing, streaming, every action, mock Ollama and OpenRouter servers).

A live test against a real model is ignored by default:

```powershell
$env:FF_TEST_MODEL='qwen3:4b'; $env:FF_TEST_COMPACT='1'; cargo test live_model -- --ignored --nocapture
```

## Mouse and keys

| Action | Input |
| --- | --- |
| Orbit | left-drag on empty space |
| Pan | middle-drag, or Shift + left-drag |
| Zoom | wheel, or right-drag |
| Select a body | click it |
| Extrude / fit / home | E / F / H |
| Undo / redo / save | Ctrl+Z / Ctrl+Y / Ctrl+S |
| AI Copilot | Ctrl+K |
| Sketch tools | S select, L line, R rectangle, C circle, A arc, D dimension |
| Cancel / finish sketch | Esc |
