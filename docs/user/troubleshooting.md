# Troubleshooting

Messages are quoted as FormForge shows them. Parts in angle brackets, like `<path>`, are filled in
with the real file name, model or number; `(<error>)` is the detail from Windows or the server.

Most messages appear in the **status bar** at the bottom of the window, in the AI Copilot chat
(marked **Error**), or on a red timeline feature (hover it, or select it and read **Error:** in
**Properties**).

## Contents

- [AI Copilot](#ai-copilot)
- [Pictures](#pictures)
- [Agent access (MCP)](#agent-access-mcp)
- [Feature errors on the timeline](#feature-errors-on-the-timeline)
- [Opening, saving and exporting files](#opening-saving-and-exporting-files)
- [Recovery after a crash](#recovery-after-a-crash)

## AI Copilot

See [AI Copilot](ai-copilot.md) for setup.

**"Can't reach Ollama. Start the Ollama app or run `ollama serve`."**
or, under the model list, **"Ollama not reachable at http://127.0.0.1:11434 (<error>). Is it running?"**

1. Start the Ollama app, or run `ollama serve` in a terminal.
2. If Ollama runs on another address, set **Ollama host** under **Settings** and click **Save**.
3. Click **Refresh** next to **Model**.

**"Ollama has no chat models; run `ollama pull qwen3:8b` or add a cloud model"**

Ollama is running but has no chat model. Run `ollama pull qwen3:8b` (or `qwen3:4b` for little
memory), then click **Refresh**. Or set up a cloud model.

**"No model available. Start Ollama and `ollama pull qwen3:8b`, or add an OpenRouter key and a cloud model in the settings."**

FormForge found neither a local nor a cloud model. Set up one of them (see
[AI Copilot](ai-copilot.md#local-models-or-cloud-models)). The [instant commands](ai-copilot.md#instant-commands-no-model-needed)
still work without a model.

**"<model> didn't fit in memory; retrying with <smaller model>"**

Not an error: FormForge is trying the next smaller installed model for you.

**"Ollama stopped responding while running <model>; it may not fit in memory. Try a smaller model."**

The model is too large for your computer's free memory.

1. Close other large programs.
2. Pick a smaller model in the **Model** list, or install one: `ollama pull qwen3:4b`.
3. Set **Prompt** under **Settings** to **compact** for a shorter, faster prompt.
4. Or use a cloud model, which needs no local memory.

**"no OpenRouter API key: add one in the Copilot settings (get one at https://openrouter.ai/keys)"**

You picked a cloud model but no key is set. Paste a key into **OpenRouter key** under **Settings**,
click **Save**, then **Test key**.

**"OpenRouter error 401: <message> (check the API key)"**

The key is wrong, revoked or incomplete. Copy it again from https://openrouter.ai/keys, paste it,
click **Save** and **Test key**.

**"OpenRouter error 402: <message> (the account is out of credits)"**

Add credits to your OpenRouter account, or pick a model marked **free** in **Browse cloud models**,
or switch to a local model.

**"OpenRouter error 429: <message> (rate limited, try again in a moment)"**

Wait a moment and send again.

**"can't reach OpenRouter: <error>"**

Check your internet connection, proxy or firewall.

**"This session has used $<amount> of its $1.00 OpenRouter budget. Raise the budget in Copilot settings to continue."**

The per-session cloud budget is used up. Raise **Cloud budget** under **Settings** (0 means no
limit), use a local model, or restart FormForge to start a new session.

**"Still broken: <problems>"**

The Copilot's answer still has problems after one round of fixes. Ask it to fix the named
problem, edit the red feature yourself, or press **Ctrl+Z** to undo the whole answer.

## Pictures

**"pictures need a vision model: install one (e.g. `ollama pull qwen2.5vl:7b`) or pick an OpenRouter vision model in the settings"**

Install a local vision model with the command shown, or add a cloud model marked **[vision]** and
pick it as **Vision model** under **Settings**.

**"none of the pictures could be described"**

The vision model failed on every picture. The chat shows a **Picture N:** error for each. Try
another vision model, or clearer pictures.

**"At most 9 pictures per request."** / **"At most 9 views."**

Remove a picture first.

**"can't read the picture: <error>"**

The file is not a readable PNG or JPG. Save it again as PNG or JPG.

In **Pictures to parts**:

- **"No vision model: install one in Ollama (e.g. `ollama pull qwen2.5vl:3b`) or pick a cloud model that reads pictures."**: as above.
- **"No planner model: start Ollama with a chat model or add a cloud model in the Copilot settings."**: set up a chat model.
- **"Read the views first (or describe the robot in the note)."**: click **1. Read views** before **2. Plan parts**.
- **"The parts table is empty."**: plan parts or add rows before **3. Build**.
- **"The Copilot is busy; wait for it to finish."**: wait for the current Copilot answer, or click **Stop** in the Copilot panel.

## Agent access (MCP)

**"could not listen on 127.0.0.1:8765: <error>"**

Another program is already using the port.

1. In **File > Agent access (MCP)...**, untick **Allow agents to connect**.
2. Change **Port** to a free number (1024 to 65535).
3. Tick **Allow agents to connect** again, and update the address in your agent's settings.

**Agent gets "the user denied changes to the design for this session"**

You clicked **Deny** in the approval prompt. In the **Agent access (MCP)** window click **Ask
again**, then **Allow for this session** when the prompt appears.

**Agent gets "this server is read-only: start FormForge with --mcp --mcp-write to allow changes"**

The windowless server was started without `--mcp-write`. Add it to the agent's configuration.

**Agent gets "give an absolute path"**

The `export` tool needs a full path such as `C:\path\to\part.stl`.

**A web page gets "forbidden origin"**

On purpose: FormForge refuses requests from web pages so a website can't change your design.

## Feature errors on the timeline

A red feature failed to build. Hover it in the timeline or select it to read the error, then
change its values in **Properties**, or suppress or delete it. Features after it that depend on it
may fail too.

| Error | What to do |
| --- | --- |
| **a <N> mm wall is too thick for this body: some parts are thinner than <2N> mm** / **a <N> mm wall is too thick for this body** | Make the shell's **Wall** thinner. |
| **only a closed (watertight) body can be shelled** | Shell a different body, or fix the body so its **Watertight** property says **yes (printable)**. |
| **the body has no flat top or bottom face to leave open** | Untick **top** / **bottom** under **Open**. |
| **the rib does not reach the body from (x, y, z); try the other side (flip)** | Tick **fill to the other side**, or move the rib's line closer to the body. |
| **the rib's line must lie in the plane (both ends at the same height across it)** | Make the **Start** and **End** match in the axis across the rib's **Plane**. |
| **a rib needs a body to stand on** | Create a body first, or pick one under **Body**. |
| **the cut does not touch any body** | Move the cut, or pick the right **Target body**. |
| **the sketch has no closed profile** | Edit the sketch and close the shape (end a line on its first point). |
| **no profile selected** | Tick a profile, or **Default profiles**. |
| **the constraints can't all be met (off by <N> mm)** | Edit the sketch and remove a conflicting constraint or dimension. |
| **the distance is 0** | Give the extrude a **Distance** other than 0. |
| **teeth must be between 6 and 400** | Change the gear's **Teeth**. |
| **the minor radius must be smaller than the major radius** | Make the torus **Tube radius** smaller than the **Ring radius**. |
| **the count must be between 2 and 200** | Change the pattern's **Count**. |
| **pick at least one tool body** | Tick a tool body in the Combine properties. |
| **a body can't be combined with itself** | Untick the target in **Tool bodies**. |
| **the hole must be deeper than the <N> mm counterbore** | Increase the screw hole's **Depth**, or pick another **Fit**. |
| **the revolve axis line is gone** | Pick another **Axis** for the revolve. |
| **parameter <name>: <error>** | Fix that parameter in the **Parameters** table. |

If a value field shows a red `?`, hover it to see why the expression is invalid (for example
**unknown function name()**).

Other messages in the status bar:

- **"Extrude needs a sketch with a closed profile. Click Create Sketch first."**: make a sketch first.
- **"Select the body that should move (click it in the view or the browser), then click Joint."**
- **"Select the body to drill, then click Screw Hole."**
- **"It can't move before a feature it uses."** / **"It can't move after a feature that uses it."**: the timeline order must keep each feature after what it uses.

## Opening, saving and exporting files

**"this design was saved by a newer FormForge (format <N>)"**

Update FormForge to a newer version to open this file.

**"not a FormForge design: <error>"**

The file is damaged or is not a `.formforge` file. If it was damaged by a crash, check for an
autosave at the next start, or restore a copy.

**"could not open <path>: <error>"**

The file is missing, moved, or you don't have permission to read it.

**"could not save <path>: <error>"**, **"Export failed: <error>"**, **"could not write <path>: <error>"** or **"Could not write <path>: <error>"**

FormForge could not write the file. The usual causes:

- The disk is full: free some space.
- The folder is read-only or you lack permission: save somewhere else, such as your Documents
  folder.
- The file is open in another program (for example a slicer): close it there.

FormForge writes files safely, so a failed save does not damage the existing file.

**"autosave failed: <error>"** or **"Could not save settings: <error>"**

FormForge could not write to `%APPDATA%\FormForge`. Check free disk space and that the folder is
writable.

**Import errors** (shown on the import feature):

- **"cannot read <path>: <error>"**: the mesh file was moved or deleted. Select the import feature
  and fix **File**.
- **"unsupported file type '.<ext>' (use .obj or .stl)"**: only STL and OBJ can be imported.
- **"no triangles found in STL"**: the STL is empty or damaged.

**"Nothing to export: there are no visible bodies."**

Show at least one body (tick box under **Bodies** in the browser), or fix the red features that
should make bodies.

## Recovery after a crash

If FormForge closes without saving, the next start shows **Recover unsaved work?**, with the time
of the last autosave.

1. Click **Recover** to open the autosaved design.
2. Save it right away with **Ctrl+S**.

Click **Discard** if you don't need it. Autosave runs every minute while there are unsaved
changes, so at most about a minute of work is lost. See
[Autosave and recovery](features.md#autosave-and-recovery).
