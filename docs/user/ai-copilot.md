# AI Copilot

The AI Copilot builds and edits your design from a description in plain words, or from pictures.
Its answers become ordinary timeline features and parameters, so you can edit everything it makes
by hand afterwards.

Open it with **AI Copilot** on the ribbon, **View > AI Copilot (Ctrl+K)**, or **Ctrl+K**. It opens
as a panel on the right. Close it with **x** in its top corner or **Ctrl+K** again.

## Local models or cloud models

You can use either kind, or both.

| | Local (Ollama) | Cloud (OpenRouter) |
| --- | --- | --- |
| Runs on | Your computer | OpenRouter's servers |
| Costs | Free | Paid per answer (some models are free) |
| Needs | Ollama installed, a model downloaded, enough memory | An OpenRouter account and API key, internet access |
| Privacy | Nothing leaves your computer | Your request and design summary are sent to OpenRouter (see [Privacy](#privacy)) |

### Set up a local model (Ollama)

1. Install Ollama from https://ollama.com and start it.
2. Download a chat model in a terminal, for example:

   ```powershell
   ollama pull qwen3:8b
   ```

   On a computer with little memory use `qwen3:4b` instead.
3. In the Copilot panel, click **Refresh** next to **Model**. The line under it says how many local
   models were found. Pick one in the **Model** list (local models show their size in GB).

FormForge talks to Ollama at `http://127.0.0.1:11434`. If yours runs elsewhere, change **Ollama
host** under **Settings** and click **Save**.

If no model is chosen, FormForge picks the best installed one. If a local model doesn't fit in
memory, FormForge retries once with the next smaller installed model and tells you in the chat.

### Set up a cloud model (OpenRouter)

1. Get a key at https://openrouter.ai/keys.
2. In the Copilot panel, click **Settings**.
3. Paste the key into **OpenRouter key** (it starts with `sk-or-`; the field hides it).
4. Click **Save**, then **Test key**. A good key shows **Key OK** with how much has been used.
5. Click **Browse cloud models**. Type in **Filter** to search, and click **Add** next to a model.
   Each model shows its price per million input/output tokens (or **free**) and **[vision]** if it
   can read pictures.
6. Pick the model in the **Model** list. Cloud models are marked **(cloud)**.

Claude Haiku is in the list from the start and is a good, cheap first choice.

**Where the key is kept:** only in your settings file, `%APPDATA%\FormForge\settings.json`. It is
never written into a design or the project folder. If you leave the field empty, FormForge uses
the `OPENROUTER_API_KEY` environment variable if it is set.

## Privacy

- **Local models:** everything stays on your computer.
- **OpenRouter:** FormForge sends only your API key, the model name and the conversation. The
  conversation is the Copilot's instructions, a text summary of the current design (parameters,
  timeline features, bodies and joints), your last few chat messages and your request. FormForge
  sends no referrer, app title or other identifying header.
- **Pictures:** pictures are shrunk to at most 1024 pixels and sent to the vision model. If the
  vision model is a cloud model, the pictures go to OpenRouter.

## Ask the Copilot

1. Type what you want in the box at the bottom, for example "a servo bracket for an MG996R with
   four M3 mounting holes".
2. Press **Enter** or click **Send**. (**Shift+Enter** starts a new line.)
3. Commands stream in and are applied as they arrive. Each answer shows what it did, and a line
   with the model, time, tokens and (for cloud models) cost.
4. Click **Stop** to cancel a running answer.

The whole answer is **one undo step**: press **Ctrl+Z** to take it all back. **Clear chat** empties
the conversation.

The Copilot can also add shells, ribs, fillets, chamfers, hardware, screw holes and joints, for
example "shell it with a 2 mm wall, open at the top" or "add a 3 mm gusset in the corner".

### Check and fix

After building, FormForge checks the result: features with errors, parameter errors, cuts that
miss, joints whose body is gone, parts that sink below the ground (y = 0) and designs with no
bodies. If it finds problems, it says **Checking found N problem(s); asking for a fix...** and asks
the model for one round of fixes. If problems remain, the chat shows **Still broken:** with the
list.

### Instant commands (no model needed)

These simple requests work at once, offline, without any model:

- `undo`, `redo`
- `fit`, `frame`, `zoom to fit`
- `clear`, `start over`, `new design`
- `delete it`, `remove the bracket`, `hide the servo mount`, `show it`
- `make it red`, `paint forearm blue`, `colour it light blue`

"it", "this" and "that" mean the selected body. The answer is marked **instant (no model)**.

## Pictures

1. Click **Pictures...** (or drop PNG or JPG files on the window) to attach 1 to 9 pictures of a
   robot part.
2. Type what you want and send.
3. A vision model describes each picture ("... is looking at picture 1..."), and the builder model
   builds from the descriptions.

**Vision model** under **Settings** is **automatic** (an installed local vision model) unless you
pick one. For a local vision model, run for example `ollama pull qwen2.5vl:7b`. You can also pick
a cloud model marked **[vision]**.

For a guided, multi-step version with view tags and an editable parts table, use
[Pictures to Parts](features.md#pictures-to-parts).

## Costs and budget

- Each cloud answer shows its tokens and cost.
- Under the model list, **Cloud cost this session** shows the running total.
- **Cloud budget** under **Settings** limits spending per session. The default is **$1**. Set it to
  0 for no limit. When the budget is used up, the Copilot refuses further cloud requests until you
  raise it (or restart FormForge).
- Pictures to Parts costs count against the same budget.

## Routing options

Under **Settings**:

- **Prompt**: **automatic (compact for local models)**, **compact** or **full**. A compact prompt
  is shorter and faster for small local models.
- **Fast model**: an optional second model for short edits like "make the link longer". Everything
  else goes to the main model. The chat says **Quick edit: asking the fast model ...** when it is
  used.

## Example prompts

- "a servo bracket for an MG996R with four M3 mounting holes"
- "a two-link robot arm on a round base with joints"
- "a 60 mm gear with 30 teeth"
- "make the forearm 20 mm longer"
- "shell it with a 2 mm wall, open at the top"
- "add a 3 mm gusset in the corner"
- "make it blue"

## Start with a prompt

For testing, you can start FormForge with a prompt that is sent once a model is found:

```powershell
C:\path\to\formforge.exe --copilot "a 60 mm gear with 30 teeth" --copilot-model qwen3:4b
```

## When something goes wrong

See [Troubleshooting](troubleshooting.md#ai-copilot) for messages such as "Can't reach Ollama",
"No model available" and "OpenRouter error 401".
