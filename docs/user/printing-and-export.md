# Printing and export

## File formats

| Format | In / out | Where | Notes |
| --- | --- | --- | --- |
| `.formforge` | Open and save | **File > Open...**, **Save**, **Save As...** | Your design: parameters, features, joints, motion keys and versions. Saved safely (a half-written file never replaces the old one). |
| STL | Import | **File > Import STL / OBJ...** | Added as an import feature with a **File** and **Scale** you can change. |
| OBJ | Import | **File > Import STL / OBJ...** | As above. |
| STL | Export | **File > Export STL...** | The selected body, or every visible body if none is selected, as posed by the joints. |
| STL (one file per body) | Export | **File > Export STL per body...**, or the button in **Print Check** | One STL file per visible body, named after the body, in a folder you pick. |
| OBJ | Export | **File > Export OBJ...** | One object per body, with colours (a `.mtl` file is written next to it). |
| 3MF | Export | **File > Export 3MF...**, or the button in **Print Check** | For slicers: one object per body, named after the body, with its colour and material. |
| SVG drawing | Export | **Export drawing (SVG)...** in **BOM & Drawing** | An A3 assembly drawing. See [BOM and drawing](features.md#bom-and-drawing). |
| CSV | Export | **Export CSV...** in **BOM & Drawing** | The bill of materials for a spreadsheet. |
| Markdown | Export | **Export Markdown...** in **BOM & Drawing** | The bill of materials for a README. |

Hidden bodies are left out of exports. If nothing is visible, the status bar says **Nothing to
export: there are no visible bodies.**

## Print Check

Print Check checks every visible body for FDM printing and keeps the list up to date as you edit.

**Where:** **Print Check** on the ribbon.

For each body it shows **OK**, **!** (warning) or **X** (problem), the size, and messages such as:

- **prints as it stands**
- **not watertight: the slicer may fill or drop parts of it**
- **does not fit the 220 x 220 x 250 mm bed whichever side is down**
- **walls thinner than 0.80 mm on N faces**
- **flat ceilings longer than a 10 mm bridge: ... needs support**
- **overhangs past 45 deg: ... needs support**
- **bridges up to ... mm (fine)**
- **print it ...: support ... mm2 instead of ...** (a better orientation, when one needs less
  support)

Click a body name to select it.

**Show in viewport** colours the faces: red = too thin, magenta = needs support, orange = overhang,
blue = bridge. It is on when you open Print Check.

### Printer settings

Open **Printer** in the Print Check window:

| Setting | Default |
| --- | --- |
| **Nozzle (mm)** | 0.4 |
| **Thinnest wall (mm)** | 0.8 (two nozzle widths) |
| **Overhang limit (deg from vertical)** | 45 |
| **Longest bridge (mm)** | 10 |
| **Bed W x D x H (mm)** | 220 x 220 x 250 |

Changes apply at once. Click **Remember these settings** to keep them for next time (they are saved
in `%APPDATA%\FormForge\settings.json` and also used by the command-line checks).

### Lay out for printing

Tick **Lay out for printing** in the Print Check window before exporting:

- **Export 3MF...** turns every body to its best orientation and sets them out in rows on the bed.
  If some bodies don't fit on one plate, the status bar names them.
- **Export STL per body...** turns each body to its best orientation before writing it.

Without the tick, bodies are exported as they sit in the design.

## Command line

You can check and export a design without opening a window. Use a `.formforge` file, or
`--sample <name>` instead of a file.

| Command | What it does |
| --- | --- |
| `formforge design.formforge --export-stl out.stl` | Writes every visible body, posed by its joints, to one STL. |
| `formforge --export-3mf out.3mf design.formforge` | Writes a 3MF, one object per visible body. |
| `formforge --export-3mf out.3mf design.formforge --lay-out` | The same, with each body turned and laid out on the bed. Warns about bodies that are off the bed. |
| `formforge design.formforge --print-check` | Prints the Print Check report. |
| `formforge design.formforge --collisions` | Prints the collision checks (current pose, joint ranges, keyed motion). |
| `formforge --bom design.formforge` | Prints the bill of materials as Markdown. |
| `formforge --drawing sheet.svg design.formforge` | Writes the SVG assembly drawing. |
| `formforge --generate-arm arm.formforge --links 150,120,80 --servo MG996R --payload 200` | Writes a generated arm and prints the torque check. |

Replace `formforge` with the full path to the program, for example `C:\path\to\formforge.exe`, or
use `cargo run --release --` followed by the arguments when running from source.

If a feature in the design has an error, STL and 3MF export stop and print the feature name and
the error. The printer limits come from your saved settings.

For agent access over stdio (`--mcp`), see [Agent access (MCP)](features.md#agent-access-mcp).
