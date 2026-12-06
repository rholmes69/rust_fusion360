# AI integration

The AI Copilot turns chat (and pictures) into ordinary, editable timeline features. The
model never produces geometry: it answers with commands in the language defined in
[src/copilot.rs](../../src/copilot.rs) (see [data-formats.md](data-formats.md#the-copilot-command-language)),
and `copilot::apply` turns each command into document edits. Model I/O lives in
[src/llm.rs](../../src/llm.rs) (worker thread, Ollama) and
[src/openrouter.rs](../../src/openrouter.rs) (cloud); the UI glue is in
[src/app/copilot_ui.rs](../../src/app/copilot_ui.rs).

## Request flow

1. `App::send_copilot_with(prompt, model_override)` records the user turn.
2. **Instant rules**: if no pictures are attached and no model override is given,
   `copilot::parse_simple` is tried first. It handles `undo`, `redo`, `frame` / `fit`,
   `clear` / `start over`, short `delete` / `remove` / `hide` / `show <name>` requests, and
   colour requests such as "make it red" or "paint forearm green". These run immediately,
   offline, and are logged as "instant (no model)".
3. **Model choice**: `CopilotState::current_model` uses `settings.model` if it is still
   installed (or is an OpenRouter model), otherwise the best local builder by
   `llm::rank_builders`. If `settings.fast_model` is set and differs from the builder,
   no pictures are attached, and `copilot::is_quick_edit` says the prompt is a small edit
   (a non-empty design, at most 14 words, edit words like "bigger", "rotate", "colour", and
   no build words like "make a", "robot", "picture"), the fast model is used instead.
4. **Budget check** (`CopilotState::budget_ok`), then a fresh `copilot::Batch` and
   `App::start_job`, which builds an `llm::ChatJob` with the scene summary, recent history,
   pictures, the vision model, the low-memory fallbacks and the compact flag, and sends
   `Request::Chat` to the worker.
5. The worker streams `Event::Delta`s; `App::poll_copilot` applies the commands in each
   one right away (`apply_ai_commands` -> `copilot::apply` -> `App::rebuild`), so parts
   appear while the model is still writing.
6. On `Event::Done`, `finish_ai_answer` runs the design check and possibly one fix round;
   `end_ai_batch` then records **one undo step** for the whole answer (`App::commit` is held
   off while `copilot.busy` is true; `end_ai_batch` calls `commit_now`) and runs queued
   `AppAction`s (frame, undo, redo).

## The system prompt

`copilot::system_prompt(scene)` is built from these parts, in order:

1. Role: the Copilot inside FormForge, a parametric CAD app for robot parts; a design is a
   timeline of features plus parameters, joints and appearance.
2. **Coordinates**: millimetres; Y up, X right, Z towards the viewer; ground at y = 0;
   angles in degrees.
3. The answer format: `{"reply": "<one short friendly sentence>", "commands": [ ... ]}`.
4. The action list with the fields each action takes, including `plate` (with plane
   coordinates: top plane u = x, v = -z; front plane u = x, v = y; side plane u = -z,
   v = y), Hardware, ScrewHole, Shell, Rib, fillet/chamfer, joints and `load_sample`; and
   that `target` may be `"last"` or `"selected"`.
5. `REFERENCE`: every feature type for `add` with its parameters and where its `position`
   is (Box: centre of the bottom face; Cylinder: centre of the base circle, growing along
   +axis; RobotLink: the first pivot hole, ...), plane names (top = XZ, front = XY,
   side = YZ) and the `op` values.
6. `HOW_TO`: design advice (real servo and screw sizes, use `set_parameter` and
   expressions, moving parts get their own body and a joint, edit rather than rebuild, use
   the exact names from CURRENT DESIGN).
7. `CURRENT DESIGN`: `copilot::scene_summary(doc, model)` - parameters with values, the
   timeline (each feature with its current values in `add` form and markers such as
   `[ERROR: ...]`, `[suppressed]`, `[rolled back]`), bodies with bounding boxes, maker
   feature, material and visibility, and joints.

`copilot::system_prompt_compact` is a much shorter version (the test
`schema_lists_every_action` requires it to be under half the length) used for small local
models. `settings.prompt_mode` picks it: `"auto"` uses compact for local models and full
for OpenRouter, or force `"compact"` / `"full"`.

`llm::build_messages` sends: the system prompt, a few-shot pair (`EXAMPLE_REQUEST` /
`EXAMPLE_ANSWER`, or the `_COMPACT` pair), recent history, then the prompt. History is the
last 8 turns at most, newest first, each cut to 1500 characters, within a total budget of
6000 characters (1500 for compact). The app stores assistant turns as
`"<reply> [N commands]"` rather than the raw JSON.

## The JSON schema

`copilot::command_schema()` describes the whole answer: an object with required `reply`
(string) and `commands` (array). Each command is an object with required `action`
(`enum` = `ACTIONS`) and optional `type`, `name`, `target` (strings), `params` (object),
`op` (`enum` new / join / cut / intersect), `value` (any) and `color` (string).

## Ollama (local)

- **Model list** (`llm::list_models`): `GET {host}/api/tags`, then `POST {host}/api/show`
  per model to read `capabilities` (`completion`, `vision`). Older Ollama versions without
  capabilities are guessed from the name (embedding models are not builders; names starting
  with an entry of `VISION_MODELS` are vision models). `rank_builders` orders chat models
  by `PREFERRED_MODELS` (`qwen3:8b` first) and then by size; `pick_vision` prefers
  `VISION_MODELS` in order.
- **Chat** (`chat_ollama`): `POST {host}/api/chat` with `stream: true`,
  `format: command_schema()` (schema-constrained decoding), `think: false`,
  `keep_alive: "30m"`, temperature 0.15 and `num_ctx` 4096 (compact) or 8192. If the
  server rejects the request with an error that mentions `think` (older Ollama), the
  request is retried once without that field. The response is NDJSON; each line's
  `message.content` is fed to the stream parser; the `done` line carries
  `prompt_eval_count` / `eval_count`, reported as token usage (no cost for local models).
- **HTTP agent** (`llm::make_agent`): 4 s connect timeout, no overall deadline (cold model
  loads can take minutes), and a per-read timeout of `STALL_SECS` (300 s), so a request
  fails only when Ollama sends nothing for that long. Cancel is an `AtomicBool` checked
  between lines.
- Connection errors are turned into hints by `friendly_error` ("Start the Ollama app or
  run `ollama serve`", "it may not fit in memory").

### Low-memory fallback

`App::start_job` passes `llm::smaller_builders(local, model)`: installed chat models smaller
than the chosen one, largest first. `run_chat` tries the chosen model and, for local
models, **one** fallback. If the first attempt fails with an error `is_memory_error`
recognizes (memory, "unable to load", "out of vram", "failed to load model", runner
terminated, or a timeout), it sends `Event::Note("<model> didn't fit in memory; retrying
with <smaller>")` and retries. OpenRouter models are never retried this way.

## OpenRouter (cloud)

Models named `openrouter:<vendor>/<model>` (`openrouter::is_remote`) go to OpenRouter;
`model_id` strips the prefix.

- **Requests** (`openrouter::post`): `POST {base}/chat/completions` with only an
  `Authorization: Bearer <key>` header and the JSON body. The base is
  `https://openrouter.ai/api/v1` unless `FF_OPENROUTER_URL` is set.
- **Body**: `model`, `messages`, `temperature`, `stream`, `"usage": {"include": true}` (so
  the provider returns token counts and `cost`), optional `max_tokens`, and
  `response_format: {"type": "json_object"}` when JSON is wanted. If the model answers 400
  to JSON mode, the request is repeated once without it.
- **Streaming** (`openrouter::stream`): Server-Sent Events read line by line. Lines without
  `data:` (such as `: OPENROUTER PROCESSING` keep-alives) are skipped, `[DONE]` ends the
  stream, an `error` object aborts with `error_text` (with hints for 401, 402, 429), a
  `usage` object is kept, and `choices[0].delta.content` pieces go to the parser.
- **Cloud chat** (`llm::chat_remote`): there is no schema-constrained decoding, so the
  system message is replaced with the full system prompt plus "Answer with ONE JSON object
  only, no prose around it" and the JSON schema of one command; temperature 0.15, JSON mode.
- **Catalogue** (`list_models`): `GET {base}/models` (no key needed); prices are converted
  to USD per million tokens and `vision` comes from `architecture.input_modalities`
  containing `image`. `SUGGESTED` lists good starting models. **Test key**
  (`check_key`): `GET {base}/key`, reported as "Key OK: $used of $limit".

## The streaming command parser

`copilot::StreamParser` receives raw text chunks. Once it has seen the `"commands"` key and
its `[`, it scans byte by byte, tracking whether it is inside a string (with escapes) and
the brace depth. Each time a top-level object closes, that slice is deserialized as a
`Command` and returned at once, so commands are applied **as each object closes**, not at
the end of the answer. `reply_so_far` decodes the possibly unfinished `"reply"` string for
live display.

`llm::Forward` wraps the parser: on every chunk it sends `Event::Delta { reply, commands }`
when there are new commands or the reply grew. At the end, `Forward::finish` runs the
authoritative `copilot::parse_ai_content` on the full text and returns only the commands
not already streamed. If the full parse fails but commands were streamed, those stand; if
the model answered in plain words without any `{`, the words are shown as the reply.

All commands of one answer share one `Batch` and one undo step.

## Lenient parsing

Small local models make predictable mistakes, so parsing is forgiving:

- `parse_ai_content` skips a `<think>...</think>` block and ```` ```json ```` fences,
  starts at the first `{` or `[`, ignores trailing text, accepts a bare array of commands
  or a single command object, and drops commands that do not deserialize or have no action.
- `Command` accepts field aliases (`feature_type`, `parameters`, `props`, `operation`,
  `colour`, `expr`, ...), numbers or booleans where strings are expected (`lenient_string`),
  and collects unknown top-level keys in `extra`, which `merged_params` folds into `params`.
- Values: numbers may be strings (`"50"`, `"5 mm"`), booleans may be `"yes"` / `"on"` /
  `1`, positions may be arrays, objects with x/y/z, or 2D; plane, axis and op words have
  many synonyms (`ground` -> top, `union` -> join, `subtract` -> cut).
- Types: `canonical_type` maps words like `cube`, `drill`, `spur gear`, `gusset`,
  `heatset insert` to real types; a type like `"M3"` becomes a clearance hole.
- Names: `"last"`, `"it"`, `"selected"`, `"this"`, body names, the model's own names from
  this answer, and feature names all resolve (`resolve_body`, `resolve_feature`).
- Unknown parameters in `edit` produce a warning instead of failing.

The test `lenient_parsing_of_small_model_habits` covers these cases.

## Pictures in the Copilot

Up to 9 pictures (`MAX_PICTURES`) can be attached or dropped. `llm::prepare_image` decodes
each, downsizes it so the longest side is at most 1024 px, and re-encodes it as base64 PNG.
In `run_chat`, the vision model (`settings.vision_model`, or `pick_vision`) describes each
picture first with `DESCRIBE_PROMPT` (list the main parts with an approximating solid,
size in mm, position, holes, colour, motion and repetition; plus the user's request):

- Ollama: non-streamed `/api/chat` with the picture in `images`, temperature 0.2,
  `num_ctx` 8192.
- OpenRouter: `openrouter::image_message` with a `data:image/png;base64,...` `image_url`.

Any `</think>` prefix is stripped. Each description is reported with
`Event::Described`; the builder then gets the prompt plus "Build it from these
descriptions of the attached pictures ...". Without a vision model the job fails with a
message explaining how to install one.

## Check-and-fix review round

After an answer, `App::finish_ai_answer` calls `copilot::check_design(doc, model, batch)`,
which reports:

- parameter errors;
- replay errors on features this answer added or edited (`Batch::touched`), or on any
  feature if the document was replaced;
- joints whose child body no longer exists;
- bodies made or changed by this answer that go more than 0.5 mm below the ground and
  have no joint;
- a design with features but no bodies.

If there are problems and no fix round has run yet (`fix_round == 0`), FormForge sends one
follow-up request to the same model: "The design you built has problems: ... Fix them with
more commands (edit the existing features or parameters; don't rebuild everything)." The
budget is checked first. After the fix round, remaining problems are shown as "Still
broken: ...". The original answer and its fix are one undo step.

## Budget and cost tracking

- Each `Event::Done` adds `usage.cost` (when OpenRouter reports it) to
  `CopilotState::session_cost`, and the chat entry shows model, seconds, "compact prompt"
  when used, tokens in/out and the cost.
- `budget_ok` refuses any OpenRouter request once `session_cost >= settings.budget_usd`
  (default $1, 0 = no limit). Local models are never limited.
- Pictures to Parts steps add their cost both to their own total and to `session_cost`, so
  they count against the same budget.

## Pictures to Parts (multiview)

[src/multiview.rs](../../src/multiview.rs) and [src/app/views_ui.rs](../../src/app/views_ui.rs)
implement a three-step pipeline. Each step can use a different model (empty = default):

1. **Vision** (`read_views`): for each tagged view (`VIEW_TAGS`: Front, Back, Left, Right,
   Top, Bottom, Iso, Detail; up to `MAX_VIEWS` = 9), `multiview::view_prompt(tag, scale,
   note)` explains which way the camera looks in FormForge axes and asks for measurable
   parts in mm; `multiview::describe` calls the vision model (default: the Copilot's
   vision model). Runs on a background thread, stops at the first error; the text of each
   view is editable.
2. **Planner** (`plan_parts`): `plan_request` joins the note, the scale and every view's
   description; `multiview::ask` sends it with `PLAN_SYSTEM` asking for
   `{"parts": [...]}` rows with name, type (`PART_TYPES`), size, position (centre of the
   bottom face), material, count, parent, joint (`fixed | revolute | slider`), axis and
   notes. Ollama gets `format: "json"`, `think: false` (retried without it on older
   servers); OpenRouter gets JSON mode and `max_tokens` 4000. `parse_plan` is lenient
   (think blocks, fences, a bare array, `parts` / `components` / `rows` keys, sizes as
   arrays, objects or "a x b x c" text), keeps rows with a name, at most 30. The default
   planner is the Copilot's builder model.
3. **Builder** (`build_parts`): the editable `PartRow` table becomes a prompt with
   `build_request` (one NEW body per row with exactly that name, parameters for main sizes,
   the right feature types, joints for revolute/slider rows, Pattern for counts above 1)
   and is sent through the normal Copilot path with `send_copilot_with`, so it streams,
   gets the check-and-fix round, and is one undo step.

## Privacy rules

- OpenRouter requests carry only the bearer key, the model id and the conversation. No
  `Referer`, `X-Title` or other identifying header is sent; the test
  `talks_openai_style_without_identifying_headers` asserts this.
- The OpenRouter key is stored only in `%APPDATA%\FormForge\settings.json`
  (`Settings::openrouter_key`), never in a design file or the project folder. If it is
  empty, the `OPENROUTER_API_KEY` environment variable is used.
- Local models talk to the configured Ollama host (default `http://127.0.0.1:11434`).
- The MCP server is off by default, listens on 127.0.0.1 only, refuses browser requests
  from non-local origins, and needs the user's approval once per session for write tools.
