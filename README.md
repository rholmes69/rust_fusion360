# FormForge

<img src="assets/icons/formforge-256.png" width="96" align="right" alt="FormForge icon">

A **parametric CAD** app for designing **robot parts**, written in Rust. You draw 2D
sketches held by constraints and dimensions, turn them into solids with features on a
timeline, and drive everything from named parameters, so a design stays editable. The
workflow is inspired by professional parametric CAD tools; FormForge is an
independent, original project.

## Documentation

- [User help](docs/user/README.md): getting started, every feature, keyboard and mouse, the AI Copilot,
  printing and export, troubleshooting.
- [Developer docs](docs/dev/README.md): architecture, file formats, building and testing, extending
  FormForge, and how the AI integration works.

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
- **Files**: `.formforge` designs (versioned JSON, atomic save), STL / OBJ import, STL,
  OBJ and 3MF export (one object per body, with colours) of the bodies as posed.
- **Motion study**: keyframed joint motion, collision checks through joint ranges and the
  motion, and the reach envelope of an arm.
- **Print check**: thin walls, overhangs, bridges, bed fit and the best print orientation,
  highlighted in the viewport.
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

## Print check and 3MF

**Print Check** (ribbon) checks every visible body for FDM printing and keeps the list up to date
as you edit:

- walls thinner than the minimum wall (default 0.8 mm, two 0.4 mm nozzle widths);
- overhangs past the limit (default 45 degrees from vertical) and flat ceilings longer than a
  bridge (default 10 mm), which need support; shorter bridges are listed as fine;
- whether the part fits the bed (default 220 x 220 x 250 mm) with any side down;
- the print orientation that needs the least support, when it beats the current one.

**Show in viewport** colours the faces: red = too thin, magenta = needs support, orange =
overhang, blue = bridge. Change the printer under **Printer** and click **Remember these
settings** to keep them.

**Export 3MF** (also in the File menu) writes one object per body, named after the body, with
its colour and material, ready for a slicer. **Export STL per body** writes one STL file per
body into a folder. Tick **Lay out for printing** to turn every body to its best orientation and
set them out on the bed.

From the command line:

```powershell
formforge design.formforge --print-check
formforge design.formforge --export-3mf design.3mf --lay-out
```

## Motion study

**Motion Study** (ribbon, ASSEMBLE) drives the joints and checks the moving design:

- **Sliders** for every joint, and a **timeline**: pose the joints, **Set key here**, move on in
  time, pose again and key again. **Play** eases between the keys (and loops); the time slider
  scrubs. The keys are saved in the design.
- **Collisions**: with **Check while moving** on, bodies that run into each other turn red as you
  drag or play. **Sweep joint ranges** moves each joint through its whole range and reports where
  bodies collide ("Forearm hits Base when Elbow is -150.0 to -95.0 deg"); **Sweep timeline** does
  the same for the keyed motion. Faces that only touch don't count, and pairs joined by a joint
  (they share a pin) are left out unless you untick **Ignore jointed pairs**.
- **Reach**: pick the tip body and **Show reach** to mark every place the tip can get to through
  the joint ranges, with the farthest reach from the first joint.

From the command line, `formforge design.formforge --collisions` prints the same checks.

## Shell and ribs

Two MODIFY tools for printed robot parts:

- **Shell** hollows the selected body to a wall thickness (2 mm to start). Tick **top** or
  **bottom** to leave that flat face open, which turns a block into a box, a cup or a tube. If the
  wall is too thick for a thin part of the body, the feature says so instead of making a broken
  solid. Only closed (watertight) bodies can be shelled.
- **Rib** adds a thin stiffening wall: a line on a plane (Start, End, Plane), filled across the
  plane from the line until it meets the body, then joined to it. Draw the line as the hypotenuse
  of an L-bracket's corner to get a gusset. **fill to the other side** flips the direction, and
  **Body** picks which body it meets (or any). A new rib starts as a fin on top of the selected
  body.

Both are timeline features with parameter-driven sizes, and the AI Copilot can add them ("shell it
with a 2 mm wall, open at the top", "add a 3 mm gusset in the corner").

## Arm generator and IK

**Arm Generator** (ribbon, ROBOTICS) builds a whole arm from a few numbers and moves it to a point:

- **Generate an arm**: enter the link lengths (for example `120, 100`; 1 to 5 links), the link
  width and thickness, the shoulder height, the payload and the servo (SG90, MG90S, MG996R or
  DS3218). **Create arm** replaces the design (asking to save first) with a base, a turntable on a
  Waist joint, one robot link per length on Shoulder / Joint N joints, and a gripper pad. Every
  size is a parameter, so you can change it later in the Parameters table.
- **Check torque** works out the holding torque at each joint with the arm straight out (PLA
  links, a servo at each later joint, the payload at the tip) and compares it with the servo's
  stall torque: "ok" at 2x or more, "marginal" from 1x, otherwise "too weak".
- **Reach a point**: pick the tip body, type a target X Y Z and **Solve**. The joints move (within
  their limits) to bring the tip as close as they can. The window says "Reached" or how many mm short the tip
  stops.
  **Follow the target** solves again as you change the numbers. It works on any design with
  joints, not just generated arms.

From the command line, `formforge --generate-arm arm.formforge --links 150,120,80 --servo MG996R
--payload 200` writes a generated arm and prints the torque check.

## Bill of materials and drawing

**BOM & Drawing** (ribbon, next to Print Check) lists what it takes to build the design:

- **Printed parts**, one line each, with material, and a rough mass as printed, print time and
  filament length (0.8 mm walls, 20 % infill, 8 mm3/s). Set a body's material in its properties;
  aluminium and steel parts are listed as machined, with their solid mass.
- **Hardware** (screws, nuts, washers, standoffs, bearings, shafts, servos and horns) grouped
  into one line per size with a quantity. Metal parts are weighed as steel (standoffs as brass,
  horns as plastic), and servos use their datasheet mass.
- Totals for mass, print time and filament. **Export CSV** or **Export Markdown** for a
  spreadsheet or a README.
- **Export drawing (SVG)**: an A3 sheet with front, top and right views (hidden edges dashed) and
  overall dimensions, an iso view with numbered balloons that match the BOM, the BOM table and a
  title block. Open it in a browser or print it.

From the command line: `formforge --bom design.formforge` prints the BOM (`--parts` opens the window at start), and
`formforge --drawing sheet.svg design.formforge` writes the drawing.

## Agent access (MCP)

FormForge can be driven by AI agents and other programs through the
[Model Context Protocol](https://modelcontextprotocol.io). It offers these tools:

- Read: `get_design`, `list_bodies`, `command_help`, `print_check`, `collision_check`, `bom`
  and `drawing`.
- Change: `run_commands` (the AI Copilot's command language), `set_parameter`, `new_design`,
  `open_design`, `save_design` and `export` (STL, 3MF or SVG drawing; absolute paths only).

There are two ways to connect:

- **In the app**: **File > Agent access (MCP)...** and tick **Allow agents to connect**. FormForge
  listens on `http://127.0.0.1:8765/mcp` (the port is a setting). Only programs on this computer
  can reach it, and requests from web pages are refused. Agents can read freely. The first time
  one tries to change the design or write a file, FormForge asks: **Allow for this session** or
  **Deny**. **Revoke** takes the permission back, and every change can be undone. It's off by
  default.
- **Without a window**, over stdio, for agent configs:

  ```json
  {"command": "C:\\path\\to\\formforge.exe", "args": ["--mcp", "--mcp-write"]}
  ```

  Leave out `--mcp-write` for read-only access, and add a `.formforge` path to open that design.
  The window shows this line with the real path filled in.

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
