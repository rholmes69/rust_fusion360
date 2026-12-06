# FormForge user guide

FormForge is a parametric CAD app for designing robot parts. You draw 2D sketches held by
constraints and dimensions, turn them into solids with features on a timeline, and drive
everything from named parameters, so a design stays editable.

## Contents

| Guide | What it covers |
| --- | --- |
| [Getting started](getting-started.md) | Running FormForge, the window layout, your first design in 5 steps, opening the samples |
| [Features](features.md) | Every tool: sketches, solids, modify tools, robotics generators, hardware, joints, timeline, parameters, versions, library, Pictures to Parts, Motion Study, Arm Generator, BOM, agent access (MCP) |
| [Keyboard and mouse](keyboard-and-mouse.md) | Every shortcut and mouse action |
| [AI Copilot](ai-copilot.md) | Building with local Ollama models or cloud models on OpenRouter, keys, privacy, pictures, costs |
| [Printing and export](printing-and-export.md) | File formats, Print Check, printer settings, 3MF and STL export, command-line export |
| [Troubleshooting](troubleshooting.md) | Error messages you may see and what to do about them |

## Where FormForge keeps your files

- Your designs: wherever you save them, as `.formforge` files.
- Settings (Copilot models, OpenRouter key, printer, agent access): `%APPDATA%\FormForge\settings.json`.
- Autosave for crash recovery: `%APPDATA%\FormForge\autosave`.
- Part library: `%APPDATA%\FormForge\library`.
