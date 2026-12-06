# FormForge roadmap

Ten enhancements for FormForge, the parametric CAD app for robot parts. Already done, so not listed:
sketches with constraints, extrude/revolve, box/cylinder/sphere/torus primitives, gears, servo mounts,
robot links, pattern/mirror/combine, revolute and slider joints, timeline, parameters, mass properties,
STL/OBJ in and out, and the AI Copilot (Ollama + OpenRouter, streaming, check-and-fix, instant rules,
fast-model routing, budget, picture attachments).

## 1. Multi-view pictures to components
Turn 1–9 photos or drawings of a robot or robot component into a parametric FormForge design.
- A **Views** dialog: drop 1–9 images, tag each as Front / Back / Left / Right / Top / Bottom / Iso / Detail,
  and set the scale (one known dimension, e.g. "servo body = 40 mm", or the overall size).
- **Pick a model for each step** from the local Ollama list or OpenRouter: a *vision* model reads each view,
  a *planner* turns the descriptions into a parts list, a *builder* writes the Copilot commands.
- An **editable parts table** between planning and building: name, type (plate, link, gear, servo mount,
  bracket...), size, material, count, parent part and joint. Add, delete or fix rows before anything is built.
- Builds each row as a **named body**, adds the joints between them, and runs check-and-fix on the result.
- Shows the cost per step for cloud models and stops at the budget; the whole build is one undo step.
- *Builds on:* `copilot.rs` commands, `llm.rs` (vision describe), `openrouter.rs`, `copilot_ui.rs` picture strip.

## 2. Fillet and chamfer
- Round or bevel the vertical edges of an extruded profile (applied in the sketch profile, so it stays exact).
- Optional top/bottom edge chamfer by a stepped extrude.
- Radius/distance are parameter expressions; Copilot actions `fillet` and `chamfer`.
- *Builds on:* `sketch.rs` profiles, `model.rs` Extrude feature.

## 3. Shell and ribs
- **Shell**: hollow a body to a wall thickness, with chosen open faces (top, bottom) for housings and covers.
- **Rib**: a thin wall from a sketch line, extruded to the nearest face, for stiffening brackets.
- *Builds on:* `csg.rs` subtract, sketch offset.

## 4. Fastener and hardware library
- Parametric **screws, nuts, standoffs, bearings** (608, 623, 6x…), **shafts**, **horns** and **servo models**
  (SG90, MG90S, MG996R, DS3218) as reference bodies.
- **Hole wizard**: clearance, tap or counterbore for M2–M8, with heat-set insert sizes for 3D printing.
- A browser panel with search; drag a part onto a face.
- *Builds on:* `prims.rs`, `copilot::screw_clearance`, ServoMount.

## 5. Joint motion study and collisions
- Drive joints with sliders or a keyframed **motion timeline**; play and scrub.
- **Collision check** between bodies through the joint range; colliding pairs turn red, with the first
  colliding angle reported.
- **Reach envelope**: sweep the end of a chain and show the reachable area.
- *Builds on:* joints in `model.rs`, `csg.rs` intersect, viewport joint labels.

## 6. Inverse kinematics and arm generator
- Pick an end point (or drag a target gizmo) and solve the revolute joints of an arm chain (CCD/FABRIK).
- **Arm generator**: number of axes, link lengths, payload, servo type; builds links, servo mounts and
  joints, and checks servo torque against the arm's mass and reach.
- *Builds on:* item 5, RobotLink, mass properties.

## 7. Printability check and 3MF export
- Check walls thinner than a nozzle width, overhangs over 45°, unsupported bridges, parts that won't fit
  the bed; highlight them in the viewport.
- Suggest a print orientation per body (largest flat face down, fewest overhangs).
- **3MF export** with one object per body, colours and materials; per-body STL export.
- *Builds on:* `io.rs`, `geo.rs` normals, Inspect panel.

## 8. Bill of materials and assembly drawing
- **BOM**: bodies, hardware from item 4, materials, mass, print time estimate; export CSV / Markdown.
- **2D drawing**: front/top/side/iso views with dimensions and part balloons, exported as SVG or PDF.
- *Builds on:* item 4, mass properties, render projection code.

## 9. Autosave, versions and part library
- Autosave every few minutes to `%APPDATA%\FormForge\autosave`, and offer recovery after a crash.
- Named **versions** (snapshots) with a compare view of parameter changes.
- **Part library**: save a body or design as a reusable component with exposed parameters, insert it into
  other designs.
- *Builds on:* `io` atomic save, `.formforge` format.

## 10. MCP server for external agents
- A local MCP server (stdio and HTTP on 127.0.0.1) exposing the Copilot command set: list bodies, add
  features, set parameters, add joints, export STL, take a screenshot.
- Off by default; a Settings switch and a per-session approval for write tools.
- *Builds on:* `copilot::apply` (same command language), `tiny_http` already a dependency.

## Suggested order

| # | Item | Why here |
|---|------|----------|
| 1 | **9. Autosave and versions** | Cheap foundation; protects every later test session; the part library is reused by 4 and 1. |
| 2 | **2. Fillet and chamfer** | Small, high value for every bracket; gives the Copilot nicer parts. |
| 3 | **4. Fastener library** | Real robots need screws, bearings and servos; items 1, 6 and 8 reuse it. |
| 4 | **1. Multi-view pictures** | The headline AI feature, now able to use hardware and fillets. Local vision models need RAM: on this machine use `qwen2.5vl:3b` or a cloud model (asks before spending). |
| 5 | **7. Printability and 3MF** | Turns designs into prints; needs nothing new. |
| 6 | **5. Motion and collisions** | Foundation for IK; CSG collision checks are slow, so done after the CSG is stable. |
| 7 | **6. IK and arm generator** | Depends on 5 and 4. |
| 8 | **3. Shell and ribs** | Useful for housings; CSG offset work is the riskiest geometry, so later. |
| 9 | **8. BOM and drawings** | Most valuable once hardware (4) and many parts exist. |
| 10 | **10. MCP server** | Integration last, once the command set has settled. |

**Machine limits:** about 4–7 GB of free RAM, so builds run with `-j 1` and no incremental cache; 8B+ local
models may not load (qwen3:8b timed out), so prefer 3–4B local models or a cheap cloud model for tests.
