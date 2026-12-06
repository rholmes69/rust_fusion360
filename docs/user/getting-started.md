# Getting started

## Run FormForge

FormForge runs on Windows, Linux and macOS. Your graphics card needs OpenGL 3.3.

**If you have the program file**, double-click `formforge.exe`, or start it from a terminal:

```powershell
C:\path\to\formforge.exe
```

You can also open a design directly:

```powershell
C:\path\to\formforge.exe C:\path\to\design.formforge
```

**If you have the source code**, install a Rust toolchain (1.82 or newer) and run this in the
project folder:

```powershell
cargo run --release
```

On a machine with little free memory, build with one job and no incremental cache:

```powershell
$env:CARGO_INCREMENTAL='0'; cargo build --release -j 1
```

Other command-line options (open a sample, start the Copilot with a prompt, export without a
window) are listed in [Printing and export](printing-and-export.md#command-line) and below.

## The window

From top to bottom and left to right:

| Area | What it is |
| --- | --- |
| **Menu bar** | **File**, **Edit**, **View** and **Help** menus. |
| **Ribbon** | The tool bar. In normal mode it starts with **DESIGN** and has the groups **SKETCH**, **CREATE**, **MODIFY**, **ROBOTICS**, **ASSEMBLE** and **INSERT**, then the **Parameters**, **BOM & Drawing**, **Print Check**, **Pictures to Parts** and **AI Copilot** buttons. While you edit a sketch it shows **SKETCH** with the **DRAW** and **CONSTRAIN** tools and **Finish Sketch**. |
| **Browser** (left) | **Parameters**, **Sketches**, **Bodies** (with a show/hide tick box and colour swatch for each) and **Joints** (with a slider for each joint). |
| **Viewport** (centre) | The 3D view. Its tool strip has **Edges**, **Wireframe**, **Grid**, **Sketches**, **Fit** and **Home**. A view cube sits in the top right corner (click a face to look at it) with **Iso**, **Top**, **Front** and **Side** buttons under it, and an X/Y/Z axis marker in the bottom left. |
| **Properties** (right) | Settings of whatever is selected: the design summary, a feature, a body, a joint or the parameters table. |
| **AI Copilot** (right, optional) | The chat panel. Open or close it with **AI Copilot** on the ribbon or **Ctrl+K**. |
| **Timeline** (bottom) | Every feature in order, with the rollback marker and the **\|<**, **<**, **>**, **>\|** buttons. |
| **Status bar** (very bottom) | Hints and the result of your last action. Read it when something doesn't happen. |

Other tools open as floating windows: **Versions**, **Part library**, **Hardware**, **Print
Check**, **Motion Study**, **Arm Generator & IK**, **BOM & Drawing**, **Pictures to parts** and
**Agent access (MCP)**.

The world is measured in millimetres and angles in degrees, with Y pointing up. The window title
shows the file name, with ` *` after it when there are unsaved changes.

## Your first design in 5 steps

This makes a 60 x 40 mm plate, 5 mm thick, with a hole in the middle, and exports it for
printing.

1. **Sketch a rectangle with a hole.** Check that the plane box next to **Create Sketch** says
   **Top (XZ)**, then click **Create Sketch**. Press **R** (Rectangle) and click two opposite
   corners. Press **C** (Circle), click inside the rectangle for the centre, then click again to
   set the size. The closed area is shaded; the circle becomes a hole.
2. **Dimension it.** Press **D** (Dimension) and click the top edge of the rectangle. A box opens
   at the mouse: type `60` and press **Enter**. Click a side edge and type `40`. Click the circle
   and type `8` (circles get a diameter). You can type expressions such as `width / 2 + 3 mm`.
   The ribbon shows how many degrees of freedom are left, or **Fully constrained**.
3. **Extrude.** Click **Finish Sketch** (or press **Esc** with nothing selected), then click
   **Extrude** on the ribbon or press **E**. In the **Properties** panel set **Distance** to `5`.
   **Operation** stays at **New body**.
4. **Save.** Press **Ctrl+S** (or **File > Save**), pick a folder and a name. The file is saved as
   `.formforge`.
5. **Export STL.** Choose **File > Export STL...** and pick a file name. If a body is selected only
   that body is exported; otherwise every visible body is. For a slicer you can also use
   **File > Export 3MF...** (see [Printing and export](printing-and-export.md)).

Every value you typed is still editable: click the sketch or the extrude in the timeline and
change it in **Properties**.

## Open a sample

Choose **File > Samples** and pick one:

- **Robot arm (2 links, turntable, joints)**
- **Servo L-bracket (sketch + dimensions)**
- **Gear pair (20 and 40 teeth)**

If your current design has unsaved changes, FormForge asks first (**Save**, **Discard changes**
or **Cancel**).

From the command line use the sample's short name, `robot_arm`, `servo_bracket` or `gear_pair`:

```powershell
C:\path\to\formforge.exe --sample robot_arm
```

## Other start-up options

| Option | What it does |
| --- | --- |
| `design.formforge` | Opens that design. |
| `--sample <name>` | Opens a sample. |
| `--copilot "<prompt>"` | Opens the AI Copilot and sends the prompt once a model is found. |
| `--copilot-model <model>` | Uses that model for the Copilot, for example `qwen3:4b`. |
| `--pictures a.png b.jpg ...` | Opens **Pictures to parts** with these pictures loaded (up to 9). |
| `--print` | Opens Print Check with the viewport highlights on. |
| `--motion` | Opens Motion Study. |
| `--arm` | Opens Arm Generator & IK. |
| `--parts` | Opens BOM & Drawing. |

## Next steps

- [Features](features.md) for every tool.
- [Keyboard and mouse](keyboard-and-mouse.md) for faster work.
- [AI Copilot](ai-copilot.md) to build parts by describing them.
