# Features

Each section says what a tool does, where to find it, and how to use it. Menu paths are written
like **File > Versions...**; ribbon buttons are named by their label and group, for example
**Shell** (MODIFY). See [Keyboard and mouse](keyboard-and-mouse.md) for shortcuts.

Almost every number field in FormForge accepts an **expression**: a number, a parameter name,
`+ - * / ^`, brackets, and the functions `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `sqrt`,
`abs`, `round`, `floor`, `ceil`, `min` and `max` (angles in degrees), plus `pi`. Lengths are
millimetres, but you may add a unit: `mm`, `cm`, `m`, `in`, `deg` or `rad`. Example:
`link_len / 2 + 3 mm`. A field shows the computed value next to it (`= 33`), or a red `?` you can
hover to see what is wrong.

## Contents

- [Sketches](#sketches)
- [Constraints](#constraints)
- [Dimensions and expressions](#dimensions-and-expressions)
- [Solid features](#solid-features)
- [Modify tools](#modify-tools)
- [Fillet and chamfer](#fillet-and-chamfer)
- [Shell and rib](#shell-and-rib)
- [Robotics generators](#robotics-generators)
- [Hardware](#hardware)
- [Screw holes](#screw-holes)
- [Joints and Animate](#joints-and-animate)
- [Timeline](#timeline)
- [Parameters](#parameters)
- [Inspect a body](#inspect-a-body)
- [Undo and redo](#undo-and-redo)
- [Versions](#versions)
- [Autosave and recovery](#autosave-and-recovery)
- [Part library and components](#part-library-and-components)
- [Pictures to Parts](#pictures-to-parts)
- [Motion Study](#motion-study)
- [Arm Generator and IK](#arm-generator-and-ik)
- [BOM and drawing](#bom-and-drawing)
- [Agent access (MCP)](#agent-access-mcp)
- [View options](#view-options)

## Sketches

A sketch is a 2D drawing on a plane. Closed areas in it (profiles) become solids with Extrude or
Revolve.

**Where:** **Create Sketch** (SKETCH group on the ribbon). The box next to it picks the plane:
**Top (XZ)**, **Front (XY)** or **Side (YZ)**.

1. Pick the plane, then click **Create Sketch**. The view turns to face the plane and the ribbon
   switches to **SKETCH** mode.
2. Pick a tool under **DRAW**:
   - **Select** (S): click to select points, lines and dimension labels; Shift+click adds to the
     selection. Drag a point to move it.
   - **Line** (L): click points to draw connected lines. Clicking the first point again closes
     the loop; **Esc** or right-click ends the chain. A line that is nearly horizontal or vertical
     gets a Horizontal or Vertical constraint automatically.
   - **Rectangle** (R): click two opposite corners.
   - **Circle** (C): click the centre, then a point on the circle.
   - **Arc** (A): click the centre, the start and the end (counter-clockwise).
   - **Dimension** (D): see [Dimensions](#dimensions-and-expressions).
3. Points snap to the grid and to existing points.
4. Click **Finish Sketch** (or press **Esc** with nothing selected) when you are done. The status
   bar says how many profiles the sketch has.

Closed regions are found automatically, also where lines cross and split a shape. A circle inside
a rectangle makes a plate with a hole.

To change a sketch later, double-click it in the timeline or under **Sketches** in the browser,
or select it and click **Edit Sketch** in **Properties**. **Properties** also has the sketch's
**Plane** and **Offset** (to sketch on a plane moved along its normal), and the list of
**Dimensions and constraints**, where you can edit dimension values or delete any item with **x**.

To delete sketch geometry, select it and press **Delete** or **Backspace**.

## Constraints

Constraints keep sketch geometry in place while you change dimensions. A solver keeps every
constraint met.

**Where:** the **CONSTRAIN (applies to the selection)** group on the ribbon while you edit a
sketch.

Select the geometry first (Select tool, Shift+click for more), then click:

| Button | Select |
| --- | --- |
| **Coincident** | Two points (they join), or a point and a line (the point stays on the line) |
| **Horizontal** / **Vertical** | One or more lines |
| **Parallel** / **Perpendicular** | Two lines |
| **Equal** | Two lines, or two circles / arcs |
| **Tangent** | A line and a circle or arc |
| **Fix** | Points to lock or unlock |
| **Construction** | Lines, circles or arcs to toggle as construction geometry (not part of profiles) |

The ribbon shows **N degrees of freedom left**, **Fully constrained** in green, or a red message
such as **Over-constrained: the constraints conflict** when they can't all be met.

## Dimensions and expressions

**Where:** **Dimension** (D) in sketch mode.

1. Click a line to set its length, a circle to set its diameter, or an arc to set its radius. Or
   click two points to set the distance between them.
2. A box titled **Dimension (mm, or a parameter expression)** opens at the mouse. Type a number or
   an expression such as `width / 2 + 3 mm` and press **Enter**. **Esc** cancels.
3. To change it later, double-click the dimension label with the Select tool, or edit the value in
   **Properties**.

If the value can't be used, the status bar says **That value can't be used. Fix it or press Esc.**

## Solid features

**Where:** the CREATE group: **Extrude**, **Revolve**, **Box**, **Cylinder**, **Sphere**,
**Torus**.

- **Extrude** (E) pushes a sketch profile into a solid. It uses the sketch you are editing, the
  selected sketch, or the last sketch. In **Properties** set **Distance** and **Direction**
  (**One side**, **Reversed** or **Symmetric**). Under the profile list, **Default profiles (outer
  regions, holes stay open)** is ticked; untick it to pick profiles one by one.
- **Revolve** spins a sketch profile around an **Axis** (**Sketch horizontal axis**, **Sketch
  vertical axis** or a **Sketch line**) by an **Angle** (360 to start).
- **Box**, **Cylinder**, **Sphere** and **Torus** add a primitive with its size and position in
  **Properties**. For a box, the position is the centre of the bottom face.

Every solid feature has an **Operation**: **New body**, **Join**, **Cut** or **Intersect**. For
anything other than a new body, **Target body** picks the body to change. Left on automatic, a
cut hits every body it touches; join and intersect use the last body.

## Modify tools

**Where:** the MODIFY group. These work on the selected body (click it in the view or the
browser), or on the last body if none is selected.

- **Move**: move by X/Y/Z and rotate about an axis by an angle. Tick **Make copies (keep the
  originals)** to copy instead. You can tick several bodies.
- **Pattern**: copies of a body in a row (**Linear**: direction, spacing, count) or around a centre
  (**Circular**: axis, centre, total angle, count). **Join the copies into the body** merges them.
- **Mirror**: mirror a body across a **Mirror plane**. **Join the mirror image into the body**
  merges it.
- **Combine**: join, cut or intersect a **Target** with **Tool bodies** (tick them in
  **Properties**). **Keep the tool bodies** leaves the tools in place.
- **Shell** and **Rib**: see [Shell and rib](#shell-and-rib).

## Fillet and chamfer

Round or bevel the edges of an extrude or a box.

**Where:** select an **Extrude** or **Box** feature and open **Fillet / chamfer** in
**Properties**.

- **Corners**: edges that run along the height. Pick **Fillet** or **Chamfer** and a size (0 =
  sharp).
- **Face edges**: edges around the top and/or bottom face. Tick **Top face** and/or **Bottom
  face**.

Sizes can't be negative.

## Shell and rib

**Where:** **Shell** and **Rib** in the MODIFY group.

**Shell** hollows the selected body to a wall thickness (2 mm and an open top to start).

1. Select a body and click **Shell**.
2. In **Properties**, set **Wall**, and tick **top** and/or **bottom** under **Open** to leave that
   flat face open. That turns a block into a box, a cup or a tube.

Only closed (watertight) bodies can be shelled. If the wall is too thick for a thin part of the
body, the feature shows an error instead of making a broken solid.

**Rib** adds a thin stiffening wall. It is a line (**Start**, **End**) lying in a **Plane**,
filled across the plane from the line until it meets the body, then joined to it.

1. Select a body and click **Rib**. A new rib starts as a fin on top of the body.
2. Move the **Start** and **End** points, set **Thickness**, and tick **fill to the other side**
   if it grows the wrong way. **Body** picks which body it meets, or **Any it meets**.

Tip: draw the line as the hypotenuse of an L-bracket's corner to get a gusset.

## Robotics generators

**Where:** the ROBOTICS group.

- **Spur Gear**: an involute spur gear. Set **Module**, **Teeth** (6 to 400), **Thickness**,
  **Bore** and **Pressure angle**. **Properties** shows the pitch and outside diameter.
- **Servo Mount**: a mounting plate for an **SG90**, **MG996R** or **DS3218** servo, with
  **Thickness** and **Margin**.
- **Robot Link**: an arm link with **Length**, **Width**, **Thickness**, **Pivot hole** and
  **Lightening** holes. The position is the first pivot.
- **Arm Generator**: see [Arm Generator and IK](#arm-generator-and-ik).

Each has a **Plane** and a centre position, and an operation like the solid features. All values
accept parameters.

## Hardware

Standard parts, placed on top of the selected body.

**Where:** **Hardware** (INSERT group).

1. Select the body the part should sit on (optional).
2. In the **Hardware** window, use **Search** or pick a part: **Screw** (socket head cap screw),
   **Nut**, **Washer**, **Standoff**, **Bearing**, **Shaft**, **Servo** or **Horn**.
3. Pick a **Size** and, for screws, standoffs and shafts, a **Length**. Screws, nuts, washers and
   standoffs come in M2, M2.5, M3, M4, M5, M6 and M8. Bearings include 623, 624, 625, 626, 688,
   608, 6800, 6000, 6001 and 6200. The window shows the clearance, tap drill and heat-set insert
   hole sizes for metric parts, or the bore, outside diameter and width for bearings.
4. Click **Insert**.

The part is a timeline feature; change its size, length and position in **Properties**. A screw's
head sits on the position with the shank going down; a servo's mounting tabs sit on the position
with the body below.

## Screw holes

**Where:** **Screw Hole** (INSERT group).

1. Select the body to drill, then click **Screw Hole**. A hole is added on top of the body.
2. In **Properties**, pick the **Screw** size and the **Fit**: **Clearance**, **Tapped**,
   **Counterbore** or **Heat-set insert**. The hole diameter is shown underneath.
3. Set **Depth** and move it with **Position**. The hole starts at the position and cuts down.
   **Body** picks the body to cut, or **Any it touches**.

A counterbored hole must be deeper than its counterbore.

## Joints and Animate

Joints let bodies turn or slide, chained parent to child.

**Where:** **Joint** and **Animate** (ASSEMBLE group), or **Add joint to this body** in a body's
properties.

1. Select the body that should move, then click **Joint**.
2. In **Properties**, set the **Type** (**Revolute** or **Slider**), the **Parent** (another body,
   or **Ground (fixed)**), the **Origin X/Y/Z**, the **Axis**, and the **Min** and **Max** limits.
3. Drag **Value** (or the joint's slider in the browser under **Joints**) to pose the part. The
   child carries its own children with it.

**Animate** sweeps every joint back and forth through its range; click **Stop** to end it, and the
joints go back to where they were. To delete a joint, select it and click **Delete joint** or press
**Delete**.

Exports and the drawing use the bodies as posed.

## Timeline

The timeline at the bottom lists every feature in order. Each item shows a short type code (SK
sketch, EX extrude, RV revolve, PR primitive, RB robot part, MV move, PT pattern, MI mirror, CB
combine, IM import, CP component, HW hardware, SH screw hole, SL shell, RI rib) and its name. A
feature with an error is red; hover it to read the error.

- Click a feature to select it; double-click to edit it (sketches open for editing).
- Right-click for **Edit**, **Rename**, **Suppress** / **Unsuppress**, **Roll back to here**,
  **Move earlier**, **Move later** and **Delete**.
- The **rollback marker** shows where the build stops; features after it are not built. Move it
  with **|<** (start), **<** (back one), **>** (forward one) and **>|** (to the end), or **Roll
  back here** in a feature's properties.
- A feature can't move before a feature it uses, or after a feature that uses it.
- Deleting a feature also deletes the features built from it. The status bar tells you how many.
- A body is deleted by deleting the feature that made it. **Created by ...** in the body's
  properties takes you to that feature.

Only features that changed are rebuilt, so editing late features stays quick.

## Parameters

Named values you can use in any dimension or field.

**Where:** **Parameters** on the ribbon, **Edit > Parameters...**, or **Parameters (N)** at the top
of the browser.

1. Click **Add parameter**. A row appears with a name like `p1` and the value `10`.
2. Change the **Name** and the **Expression**. The **Value** column shows the result. Add a
   comment if you like.
3. Use the name in any field, for example a distance of `p1 * 2`.

Later parameters may use earlier ones. Invalid names turn red, and errors are listed under the
table. Delete a parameter with **x**.

## Inspect a body

Click a body to see its properties on the right:

- **Name**, **Colour**, **Visible** and **Material** (PLA, PETG, ABS, Nylon, Aluminium 6061,
  Steel).
- **Volume**, **Mass** (for the chosen material), **Surface area**, **Size (X Y Z)**, **Triangles**
  and **Watertight** (**yes (printable)** or **no**).

## Undo and redo

**Ctrl+Z** undoes and **Ctrl+Y** (or **Ctrl+Shift+Z**) redoes, also from the **Edit** menu. Undo
covers every change, including whole Copilot answers and agent changes (each is one step).
FormForge keeps the last 200 steps.

## Versions

Named snapshots kept inside the design file.

**Where:** **File > Versions...**

1. Type a name (or keep the suggested **Version N**) and click **Save version**.
2. In the list, **Compare** shows what changed since that version (features, parameters, joints
   and body settings added, changed or deleted).
3. **Restore** goes back to that version. **Ctrl+Z** brings back what you had.
4. **Delete** removes a version.

Save the design afterwards to keep the versions in the file.

## Autosave and recovery

While you have unsaved changes, FormForge writes them to `%APPDATA%\FormForge\autosave` every
minute. The autosave is removed when you save, discard your changes or close FormForge normally.

If FormForge closed without saving, the next start shows **Recover unsaved work?** with the time
of the autosave and how many features and joints it has:

- **Recover** opens it. Save it to keep it.
- **Discard** deletes it.

## Part library and components

Save a design or a single body as a reusable part, then insert it into other designs.

**Where:** **File > Part library...** or **Library** (INSERT group).

1. Type a **Part name**.
2. Click **Save design** to save the whole design, or select a body first and click **Save
   selected body** to save just that body with the parameters that drive it.
3. To use a part, find it with **Search** and click **Insert**. It is added as a **Component**
   feature.
4. Select the component to move it with **Position** and change its **Part parameters**. **Reset
   to the part's values** puts the defaults back.

Delete a part with **Delete**, then **Really delete?** to confirm. Parts are stored as
`.formforge` files in `%APPDATA%\FormForge\library`.

## Pictures to Parts

Turn 1 to 9 photos or drawings of a robot or robot part into a design.

**Where:** **Pictures to Parts** on the ribbon. It opens the **Pictures to parts** window.

1. Click **Add pictures...** or drop picture files on the window (**Remove all** clears them). Tag
   each view: **Front**, **Back**, **Left**, **Right**, **Top**, **Bottom**, **Iso** or **Detail**.
2. Fill in **Scale** with a known size, for example "the base is 120 mm wide", and an optional
   **Note**.
3. Pick a **Vision model**, a **Planner model** and a **Builder model**, local or cloud (see
   [AI Copilot](ai-copilot.md)).
4. Click **1. Read views**. You can correct what the vision model read.
5. Click **2. Plan parts**. Check and edit the **Parts** table: name, type, size, position,
   material, count, parent and joint (**fixed**, **revolute** or **slider**). **Add row** adds a
   part.
6. Click **3. Build**. The Copilot makes one named body per row, adds the joints and checks the
   result. The whole build is one undo step.

Cloud costs are shown in the window and count against the Copilot budget.

## Motion Study

Drive the joints over time and check the moving design for collisions.

**Where:** **Motion Study** (ASSEMBLE group). The design needs at least one joint.

**Keyframes**

1. Pose the joints with the sliders under **Joints**.
2. Click **Set key here** to store every joint's value at the current time. Move the time slider
   on, pose again and key again. **Key at end + 1 s** adds a key one second after the last one.
3. Click **Play** to ease between the keys; tick **Loop** to repeat. Drag the time slider to scrub.
   Click a key's time to go to it, or **x** to delete it.

The keys are saved in the design.

**Collisions**

- Tick **Check while moving** to turn colliding bodies red as you drag or play.
- **Sweep joint ranges** moves each joint through its whole range and lists where bodies collide,
  for example "Forearm hits Base when Elbow is -150.0 to -95.0 deg".
- **Sweep timeline** does the same for the keyed motion.
- Faces that only touch don't count. Pairs joined by a joint are left out unless you untick
  **Ignore jointed pairs**.

**Reach**

Pick the tip body under **Tip of** and click **Show reach** to mark every place the tip can get to
through the joint ranges. The window shows the farthest reach from the first joint. **Hide**
removes the marks.

## Arm Generator and IK

Build a whole arm from a few numbers, and move any jointed design to reach a point.

**Where:** **Arm Generator** (ROBOTICS group). It opens the **Arm Generator & IK** window.

**Generate an arm**

1. Enter **Link lengths (mm)** separated by commas, for example `120, 100` (1 to 5 links).
2. Set **Link width / thickness**, **Shoulder height**, **Payload** (grams) and the **Servo**
   (SG90, MG90S, MG996R or DS3218).
3. Click **Check torque** to see the holding torque at each joint with the arm straight out,
   compared with the servo's stall torque: **ok** at 2x or more, **marginal** from 1x, otherwise
   **too weak**.
4. Click **Create arm**. This replaces the current design (FormForge asks to save first) with a
   base, a turntable on a Waist joint, one link per length on Shoulder / Joint N joints, and a
   gripper pad. Every size is a parameter.

Links must be at least 20 mm long, 8 mm wide and 2 mm thick.

**Reach a point (inverse kinematics)**

1. Pick the tip body under **Tip of**.
2. Type a **Target X Y Z** and click **Solve**. The joints move within their limits to bring the
   tip as close as they can. The window says **Reached in N passes** or **Out of reach: the tip
   stops N mm short.**
3. Tick **Follow the target** to solve again whenever you change the numbers.

This works on any design with joints, not just generated arms.

## BOM and drawing

A parts list with mass and print time, and an assembly drawing.

**Where:** **BOM & Drawing** on the ribbon.

- **Printed parts** are listed one per line with material, rough mass as printed, print time and
  filament length (0.8 mm walls, 20 % infill, 8 mm3/s). Set a body's material in its properties.
  Aluminium and steel parts are listed as machined, with their solid mass.
- **Hardware** (screws, nuts, washers, standoffs, bearings, shafts, servos and horns) is grouped
  into one line per size with a quantity.
- A total line gives mass, print time and metres of 1.75 mm filament.

Buttons:

- **Export CSV...** for a spreadsheet.
- **Export Markdown...** for a README.
- **Export drawing (SVG)...**: an A3 sheet with front, top and right views (hidden lines dashed)
  and overall dimensions, an iso view with numbered balloons that match the BOM, the BOM table and
  a title block. Open it in a browser or print it.

Click a part name to select that body.

## Agent access (MCP)

Let AI agents and other programs on your computer read and edit the open design through the Model
Context Protocol. It is off by default.

**Where:** **File > Agent access (MCP)...**

1. Tick **Allow agents to connect (HTTP on 127.0.0.1)**. The window shows **Listening:
   http://127.0.0.1:8765/mcp**. Change **Port** while it is off if 8765 is taken.
2. Point your agent at that address. Only programs on this computer can connect, and requests from
   web pages are refused.
3. Agents can read freely (the design, bodies, Print Check, collisions, BOM, drawing).
4. The first time an agent tries to change the design or write a file, FormForge asks **Allow an
   agent to change this design?**:
   - **Allow for this session** lets it make changes until you turn agent access off or close
     FormForge.
   - **Deny** refuses changes for this session.
5. In the **Agent access (MCP)** window, **Revoke** takes the permission back, and **Ask again**
   clears a denial. **Recent calls** lists what agents did.

Every agent change can be undone with **Ctrl+Z**. Files can only be exported to absolute paths.

**Without a window:** the window also shows a ready-made line for agent configuration files that
starts FormForge as a windowless server over stdio:

```json
{"command": "C:\\path\\to\\formforge.exe", "args": ["--mcp", "--mcp-write"]}
```

Leave out `--mcp-write` for read-only access, and add a `.formforge` path to open that design.

The tools agents can use: `get_design`, `list_bodies`, `command_help`, `print_check`,
`collision_check`, `bom`, `drawing` (read), and `run_commands`, `set_parameter`, `new_design`,
`open_design`, `save_design`, `export` (change).

## View options

- **View** menu: **Outline edges**, **Wireframe (W)**, **Grid (G)**, **Sketches**, **AI Copilot
  (Ctrl+K)** and **Fit all (F)**.
- Viewport tool strip: **Edges**, **Wireframe**, **Grid**, **Sketches**, **Fit** and **Home**.
- View cube: click a face (TOP, FRONT, RIGHT ...) to look at it, or use **Iso**, **Top**, **Front**
  and **Side** under it.
- Hide or show a body with its tick box under **Bodies** in the browser, or **Visible** in its
  properties. Hidden bodies are not exported.
