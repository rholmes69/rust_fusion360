# FormForge roadmap: Elegoo Centauri Carbon

Ten enhancements that make FormForge work hand in hand with the **Elegoo Centauri Carbon**. It is an
enclosed CoreXY printer with a 256 x 256 x 256 mm build volume and a 0.4 mm hardened-steel nozzle. The
nozzle reaches 320 °C and the bed 110 °C, and there is a chamber camera. It is controlled over the local
network with SDCP: a WebSocket on port 3030, UDP discovery on port 3000 and the camera on port 3031.

The first roadmap is finished: multi-view pictures, fillet/chamfer, shell/ribs, the fastener library,
motion and collisions, IK and the arm generator, printability checks and 3MF, BOM and drawings,
autosave/versions/part library, and the MCP server. The current printability defaults are a generic
220 x 220 x 250 mm printer (`PrintSettings::default` in `src/print.rs`). FormForge has no printer
profiles and no slicer or network link yet.

> The printer's LAN protocol is documented by the community (OpenCentauri, pycentauri), not by Elegoo.
> Items 4–6 must be checked against the real printer before they are relied on. On the Centauri Carbon 2,
> local access needs the printer's **LAN Only** setting changed on its touch screen.

## 1. Centauri Carbon printer and material profiles (done)
> Built in `src/printer.rs`, with the Printer and Material pickers in Print Check. The choice is saved in
> `settings.json` only, not per design.

- A **Printer** picker in the Print panel. The **Elegoo Centauri Carbon** preset sets the bed to 256³ mm,
  the nozzle to 0.4 mm, the minimum wall to 0.8 mm and marks the printer as enclosed. A **Generic** preset
  keeps today's values, and you can add your own presets.
- **Material presets** for what the printer can run: PLA, PETG, ABS/ASA, TPU, PA-CF and PET-CF. Each
  preset holds its overhang limit, bridge length, shrinkage and fit offsets.
- Carbon-fibre materials are allowed only on hardened-nozzle printers, which includes the Centauri. ABS,
  ASA and PA get an "enclosed printer recommended" note.
- The choice is saved in `settings.json` and per design. The checks, arrange, 3MF and BOM all use it.
- *Builds on:* `print::PrintSettings`, `app/print_ui.rs`, `settings.rs`, the material field in `three_mf::Object`.

## 2. Fit calibration coupon (done)
> File > Samples > Fit calibration coupon, with results entered in Print Check > Fit calibration. The hole
> offset widens `ScrewHole` features through the design parameter `hole_offset`. The press and sliding
> fits are stored for items 4 and 5. There are no embossed labels (FormForge has no text feature), so a
> cut corner marks hole 1.

- Generates a small test print with pegs and holes at clearances from −0.1 to +0.4 mm, plus M3 and M4
  heat-set insert holes and a snap-fit tab. Each feature has an embossed label.
- After printing it, you enter which fits felt press, snug and loose. FormForge stores the offsets for that
  **printer + material**.
- The hole wizard, servo mounts, bearing seats and the Copilot's screw clearances then use the measured
  offsets instead of fixed values.
- *Builds on:* `hardware.rs` hole wizard, `prims.rs`, sketch text/emboss, item 1 profiles.

## 3. Build plate layout (256 x 256) (done)
> The Plate window (toolbar **Plate**) and `--export-plates <folder> <design> [--copies N]`. Each plate is
> its own 3MF. A plate exported this way sliced in Elegoo Slicer 1.5.2.2 with `--arrange 0` (parts kept in
> place).

- A **Plate** view that draws the Centauri bed to scale with a safe margin. Bodies are laid flat in their
  suggested orientation.
- **Auto-arrange** with spacing. Add **copies** (for example 4 identical finger links), and **multiple
  plates** when the parts don't fit on one.
- Drag parts to move or rotate them on the plate, and see an overflow warning.
- **Export plate** as one 3MF with positions, so the slicer opens it as it was laid out.
- *Builds on:* `print::arrange`, `print::lay_flat`, `print::off_bed`, `three_mf.rs`.

## 4. Split oversize parts with joints (done)
> The **Split** feature (toolbar **PRINT-READY > Split**, or **Split to fit** in the Plate window) cuts a
> body across X, Y or Z into two named pieces ("Arm 1", "Arm 2"); splitting a piece again numbers on.
> Joints: **dowel pins** (holes at the pin's true size plus `hole_offset`, placed as far apart as the
> section allows), a **dovetail** (gap from `fit_slide`), **bolted ears** (screws and nuts in the BOM), or
> none. Split to fit cuts evenly across the longest side only, so a part that is too wide as well as
> too long needs another cut placed by hand.

- When a body is taller or wider than 256 mm, FormForge suggests cut planes. Long robot arm links are the
  usual case.
- Each cut adds a joint: **dowel pin holes**, a **dovetail**, or **bolt flanges** with holes from the
  hardware library. The clearances come from item 2.
- The pieces become named bodies in the timeline, and the BOM lists the pins and bolts.
- *Builds on:* `csg.rs` (intersect/subtract with half-spaces), `hardware.rs`, `bom.rs`.

## 5. Print-ready robot features (done)
> The **PrintFeature** feature (toolbar **PRINT-READY**, `src/printable.rs`): insert boss, nut pocket
> (with two bridging layers), teardrop hole, snap-fit arm (the hook is checked against the material's
> strain limit) and print-in-place hinge (gap = `fit_slide` + 0.2 mm). Inserts and nuts go in the BOM.
> **Use in this design** in Print Check now also sets `fit_press` and `fit_slide`. The Copilot and MCP
> take `PrintFeature` and `Split`. Not built: snap-fit clips other than the cantilever arm, side-entry
> nut slots, and Copilot "here" placement from a picked face.

- **Print-in-place hinges** and pin joints, with clearance from item 2.
- **Snap-fit** clips and cantilever latches sized for the chosen material: PETG and nylon flex, PLA cracks.
- **Heat-set insert bosses** and **captive nut pockets** with bridging layers, so the part prints without supports.
- **Teardrop holes** for horizontal holes, which print without supports.
- Copilot and MCP actions for each, so "add a print-in-place hinge here" works.
- *Builds on:* `prims.rs`, `hardware.rs`, `copilot.rs` actions, `mcp.rs` tools, `print.rs` overhang check.

## 6. Slice with Elegoo Slicer or OrcaSlicer (done)
> `src/slicer.rs` and the Plate window: **Slice plate** / **Slice all** run the slicer's command line in
> the background with each profile merged with its parents, and show the slicer's time, grams, metres
> and cost (from the filament profile's price); **Save G-code...** keeps the file. **Open in slicer**
> opens the plate in the slicer's window. **Slicer settings** holds the slicer path (found in
> `Program Files` on every drive when empty), the quality and the filament. The BOM window and its
> Markdown export list the sliced plates. `--slice-plates <folder> <design>` does it without a window.
> The slicer's window picks its own printer profile; FormForge can't choose it there.

- **Send to slicer** opens the plate's 3MF in Elegoo Slicer, with the Centauri Carbon profile selected
  in the slicer itself.
- **Headless slicing** in the background with the slicer's command line. Tested with Elegoo Slicer
  1.5.2.2 at `D:\Program Files\ElegooSlicer`, where this command sliced a 20 mm cube for the Centauri
  Carbon in about 30 s:
  `elegoo-slicer.exe --slice 0 --arrange 1 --load-settings "<machine>;<process>" --load-filaments
  "<filament>" --outputdir <dir> <model>`.
  It wrote `plate_1.gcode`. The exit code was empty both times, so success is judged by the G-code file
  appearing, and failures by `found slicing or export error` in the log.
- The profiles come from `resources\profiles\Elegoo\{machine,process,filament}\ECC\`. Examples are
  `Elegoo Centauri Carbon 0.4 nozzle`, `0.20mm Standard @Elegoo CC 0.4 nozzle` and `Elegoo PLA @ECC`.
  There are also folders for the Centauri (EC), Centauri 2 (EC2) and Centauri Carbon 2 (ECC2).
- **The profiles must be flattened first.** The command line does not follow a profile's `inherits`
  chain, so in the test the filament density was 0 and the weight came out as 0 g. FormForge has to
  merge each profile with its parents (`Elegoo PLA @base`, `fdm_filament_pla`, `fdm_filament_common`,
  and so on) and pass the merged JSON. This also probably explains the slicer's warning about the
  acceleration limit.
- An assembly that is placed but not laid out failed to slice (the robot arm sample exported as one STL),
  so slicing should use the plate from item 3, with one object per body.
- Reads `; estimated printing time (normal mode)`, `; filament used [mm]` / `[cm3]` and
  `; total filament used [g]` from the G-code into the BOM, together with the filament cost per material.
- The slicer path is set in Settings and found automatically in `Program Files` on every drive.
- *Builds on:* item 3, `three_mf.rs`, `bom.rs`.

## 7. Printer connection and live status (done)
> `src/sdcp.rs` and the **Printer** window (toolbar **Printer**): off until turned on; **Find printers**
> (UDP broadcast) or an address; state, file, progress, layer, time left and temperatures every 2 s; a
> status-bar badge; a Windows notification when a print finishes, fails, stops or pauses. Read-only:
> only the two status commands the community notes confirm as safe are sent, because the firmware can
> crash on unexpected commands. The Copilot answers "how's my print?" from it, and the MCP server has
> `printer_status` (also `--printer-status`). Built on a small WebSocket client in `sdcp.rs`, so no new
> crate. Tested against a pretend printer only.
>
> **Centauri Carbon 2** (`src/cc2.rs`): discovery on UDP 52700 and the printer's MQTT server on port
> 1883 (user `elegoo`, the access code from the printer's screen; the printer must be in **LAN Only**
> mode). FormForge registers, sends the heartbeat and only asks for attributes (1001) and status
> (1002); the printer's pushed changes are merged into the last full status. **Find printers** finds
> both models, and an address alone is enough: the link asks which model is there. Its own small MQTT
> client, so still no new crate. Tested against a pretend Carbon 2; discovery was checked on a real one.

- **Find printers** on the local network (UDP broadcast, port 3000), or enter the IP address. Off until you
  turn it on, LAN only, and nothing goes to Elegoo's cloud.
- A **Printer** panel with the state, the current file, progress, layer, time left, and the nozzle, bed and
  chamber temperatures, from the SDCP WebSocket.
- A status-bar badge, and a desktop notification when a print finishes or fails.
- Tools for the Copilot and MCP: `printer_status`.
- *Builds on:* a new `printer.rs` worker thread with channels (like `llm.rs`); needs a small WebSocket client
  crate (for example `tungstenite`).

## 8. Upload and start a print (done, Centauri Carbon 2)
> `cc2.rs` and the Printer window: **Print on printer...** next to a sliced plate opens a confirmation
> (file, material, grams, time, parts, plate preview, level-bed and timelapse choices) and nothing
> happens until you click **Upload and start print** or **Upload only**. The G-code goes up with
> `PUT :80/upload` in 1 MB pieces over one connection, with the file's MD5 on each piece; a refused
> piece stops the upload rather than being sent again. Then method 1020 starts it. **Pause**,
> **Resume** and **Stop...** (asks twice) are in the Printer window while printing. Commands that
> can't go out at once are dropped and reported, never sent later. The **print history** per design
> (`print_history.json` next to the settings) records each started print and how it ended. The
> original Carbon stays read-only, and the Copilot and MCP never start or stop prints. Tested against
> a pretend Carbon 2; not yet with a real print.

- **Print on Centauri**: export (item 3), slice (item 6), upload over HTTP with an MD5 check and a progress
  bar, then start the print.
- A confirmation dialog before anything starts, showing the file, material, time and plate preview.
  Starting a print is never automatic, including from the Copilot or MCP.
- **Pause / Resume / Stop** buttons, and a **print history** per design (date, file, time, result).
- *Builds on:* items 6 and 7.

## 9. Chamber camera view (done, Centauri Carbon 2)
> `src/app/camera_ui.rs` (toolbar **Camera**): the MJPEG stream from port 8080 while the window is open
> (turned on with method 1042), **Snapshot** saves a JPEG under `snapshots/<design>` next to the
> settings and adds it to the newest print in the history. The optional **print check** sends a frame
> to a vision model every N minutes while printing: a local Ollama vision model by default (none is
> installed yet; `ollama pull qwen2.5vl:3b`), or a cloud model you pick, with the estimated cost per
> check and per hour shown and the Copilot's session budget applied. A bad verdict shows a warning, a
> notification and a **Pause the print** button; it never pauses by itself.

- A **Camera** panel showing the printer's chamber camera, with a snapshot button that attaches the picture
  to the design's history.
- Optional **first-layer / spaghetti check**: send a snapshot every few minutes to a vision model. A local
  Ollama model is the default. OpenRouter is used only if you choose it, and the cost is shown first. You
  are warned before anything is paused.
- *Builds on:* item 7, `llm.rs` vision describe, `openrouter.rs`, the Copilot budget.

## 10. Multi-colour plates (Centauri Carbon 2 + CANVAS only)
- If you have the **Centauri Carbon 2 Combo** with the 4-spool CANVAS system, assign **filament slot 1–4**
  per body (colour + material).
- The 3MF carries the slot per object, and the viewport shows the colours.
- A **purge estimate** in the BOM, from the number of colour changes.
- Skip this item for the original Centauri Carbon, which has a single spool.
- *Builds on:* `three_mf.rs` colours/materials, item 1, item 6.

## Suggested order

| # | Item | Why here |
|---|------|----------|
| 1 | **1. Printer and material profiles** | Cheap foundation that every other item reads; the checks become right for your printer at once. |
| 2 | **2. Fit calibration coupon** | One print gives real clearances for your printer; items 4, 5 and the hole wizard reuse them. |
| 3 | **3. Plate layout** | Needed by slicing and printing; mostly reuses `print::arrange`. |
| 4 | **5. Print-ready robot features** (done) | High value for robot parts and pure geometry, so no network risk. |
| 5 | **4. Split oversize parts** (done) | Uses the joints from 5 and the clearances from 2; CSG cuts are the riskiest geometry here. |
| 6 | **6. Slice** (done) | Elegoo Slicer is installed and its command line works; gives real print times to the BOM. |
| 7 | **7. Connection and status** (done) | First networked item; read-only, so safe for testing the unofficial protocol on your printer. |
| 8 | **8. Upload and print** (done) | Needs 6 and 7, and must be tested carefully on the real printer. |
| 9 | **9. Camera** (done) | Needs 7; the AI check is optional and uses vision models, so RAM or cloud cost applies. |
| 10 | **10. Multi-colour** | Only for the Centauri Carbon 2 with CANVAS; last, and skipped otherwise. |

**Machine limits:** about 4–7 GB of free RAM, so builds run with `-j 1` and no incremental cache. Item 7
uses its own small WebSocket client, so builds still run `--offline`. Local
vision models for item 9 should be 3–4B (for example `qwen2.5vl:3b`). Items 7–9 need the printer
on the same network as this PC to test.
