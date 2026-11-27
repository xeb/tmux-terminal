# Session model picker

Click the black CLI badge in the top bar to open session actions for that window:
**Model & effort**, **Change runtime** (`action: "change_runtime"`, which cleanly
exits the active CLI in place and launches `agy`, `claude`, `pi`, `grok`, or `heretic`), and on
Claude or Pi windows **Restart session** (`action: "restart"`, which runs
`/exit` or `/quit` and relaunches `claude --yolo --resume <SESSION_ID>` or
`pi --tui-mode regular --approve --session-id <SESSION_ID>`). In **Model &
effort**, pick a model, adjust its effort, then Apply. Cancel leaves the CLI's
selection uncommitted. The working and waiting tags sit before the badge so the
right edge of Menu stays fixed as activity changes.

## CLI integration

Inspected in isolated tmux windows on 2026-09-08 (Pi added 2026-11-08):

| CLI | Version | Live controls |
| --- | --- | --- |
| Claude | 2.1.263 | `/model`; up/down selects a model; left/right adjusts effort when supported; `s` applies to this session only. |
| Codex | 0.153.4 | `/model`; choose model, then reasoning level. “More reasoning…” opens Max/Ultra where available. |
| AGY | 1.1.28 | `/model`; up/down selects a model; left/right adjusts its supported effort levels. Some models have fixed effort. |
| Eunice | locally extended 1.0.14 | `/model <id> [effort]` and `/effort <level>` replace the session client while preserving messages, instructions and tool outputs. |
| Pi | 1.5.0 (`~/.pi/agent/extensions/tmux-terminal.ts`) | Publishes live provider/model/effort catalog to tmux buffer `pi_state_<pane>` and applies via `/pi-tmux-apply <nonce> <provider> <model> <effort>` with nonce-verified `@pi_model_result`. Replaces Hermes in active selectors while exposing `abliteration`, `local-qwen` (`qwen3.8-27b` directly below `Abliteration AI`), `ollama` (`cyberstrike:latest`, `heretic:latest`), and `openrouter`. |
| Heretic / Hermes | v0.21.3, upstream `4e9d3c71` | `/model`; provider (`abliteration`, `local-qwen`, `local-ollama`, `openrouter`) → model → native reasoning choices → Apply. Back returns to models; Cancel unwinds the picker. Status lines running `heretic*`, `cyberstrike*`, or `qwen3.8-27b*` preserve the `HERETIC` pane badge. |

Claude, Codex, AGY, and Hermes read their live menus, including account-specific
choices. No model names or reasoning menus are hardcoded in the web client.
Their native persistence behavior applies; Claude's session-only shortcut avoids
changing its default. Codex's [model command](https://learn.chatgpt.com/docs/developer-commands?surface=cli)
also controls reasoning effort.

Hermes model lists support case-insensitive, multi-word search. OpenRouter pins
`openrouter/auto` and `openrouter/free` at the top of the model list ahead of
both **Top used** and **Model name · A–Z** orderings, and starts
with a shortlist of 12 models, with **Show all** and **Model name · A–Z** controls.
**Top used** orders the remaining available choices by token usage over the latest 30
completed days from the [OpenRouter Data API](https://openrouter.ai/docs/cookbook/administration/data-api).
Unranked choices follow alphabetically. The server caches rankings for an hour,
maps canonical model names to API IDs, and keeps free variants separate.
`OPENROUTER_API_KEY` comes from the server environment or its local interactive
shell; credentials never reach the browser. If refresh fails, cached rankings
are labelled as such; without a cache, the picker explicitly falls back to A–Z.
The server reads every page of Hermes' scrolling model menu, verifies overlapping
rows, and returns the terminal cursor to the top before exposing the complete
catalog. Search and popularity sorting cover the full list, including models
outside the first terminal viewport. Hermes selections use exact model IDs:
the bridge filters the native menu, verifies the exact entry, then selects it
(or switches directly via `/model <id> --provider openrouter` for `openrouter/auto`
and `openrouter/free`, which are omitted from Hermes's curated TUI manifest).
Hermes still supplies and confirms the model's effort options.
OpenRouter does not supply usage rankings by reasoning effort.

Eunice supplies its available-provider catalog through a pane-local tmux option.
The web bridge uses `/model --tmux`; manual users can inspect `/model --json`.
Application results carry a nonce, so an earlier confirmation cannot acknowledge
a new request. New input invalidates previously opened settings. Gemini's
[thinking controls](https://ai.google.dev/gemini-api/docs/thinking) are sent as
`generationConfig.thinkingConfig.thinkingLevel`; supported OpenAI reasoning
models receive `reasoning_effort`. Other adapters retain their provider default.
Local models that require download/server startup are excluded from live
switching. A running local model can keep its existing configuration.

Eunice tool-history migration removes model-specific thought signatures and
keeps tool calls linked to their results when crossing providers. No messages or
tool output content are discarded. An already-running pre-extension Eunice
process must be relaunched once; it cannot gain commands from a binary update.

## Consistency and recovery

`POST /api/session-model` accepts open, inspect, catalog, select, effort, back, apply, cancel,
restart (Claude `/exit` + `claude --yolo --resume <SESSION_ID>`, or Pi `/quit` +
`pi --tui-mode regular --approve --session-id <SESSION_ID>`), and
change_runtime (exits the idle CLI in place, ensures instruction links, and
launches the requested runtime `agy`, `claude`, `pi`, `grok`, or `heretic`)
actions. Opening requires an idle CLI with an empty terminal composer, or its
existing model menu. The resolved pane ID pins the operation across window
renames/reordering. Actions verify the foreground program and a fingerprint of
the currently displayed choices, cursor and effort. Cursor movement is observed
before any commit; each command sends exactly one Enter.

If another terminal user changes the menu or the CLI doesn't acknowledge a
change, the dialog offers Reload and reports the error. Closing a failed dialog
does not send speculative keys. The native terminal remains available for
recovery. Menus too narrow or otherwise unrecognized fail without choosing an
option.

Dropped HTTP responses trigger a read-only **inspect** request under the same
pane lock. This reads the resulting menu without replaying Select or Apply.
When the menu has closed, recovery reports that fact without claiming the change
was applied. The host and pane stay pinned throughout recovery. Authentication
redirects offer **Reload page** to renew sign-in; connection failures offer
**Reconnect** to inspect again. `python3 tests/test_model_recovery.py` verifies
the backend recovery path with a fake tmux that rejects all key sends.

## Validation

Fixtures cover Claude models with/without effort, AGY three-level/two-level/fixed
effort, and Codex model/basic/advanced reasoning screens. Unit tests cover stale
menus and nonempty/busy composers. Live tmux checks exercise model selection,
effort, apply and cancel; browser checks cover the dialog and fixed Menu position
at desktop and phone widths.

Hermes fixtures include native provider, filtered model, and reasoning screens.
The idle check recognizes the status prefix even after `ctx --` becomes token
usage (for example, `128K/1.3M`). A live interrupt composer still blocks model
changes; an old interrupt line above a newer status row does not.
They cover profile prefixes, variable blank padding, missing status bars while
menus are open, stale menus, and explicit model/effort confirmation. The live
browser check is opt-in:

```bash
HERMES_TEST_URL=http://127.0.0.1:15535 \
NODE_PATH=/tmp/tmux-terminal-browser-check/node_modules \
node --test tests/hermes-picker.browser.test.cjs
```

`node --test tests/model-search.browser.test.cjs` checks search, rankings,
fallback, native indexes and effort navigation using mocked APIs at desktop
and phone widths. It does not require a running backend or change any sessions.

This requires an already-running isolated backend with `TMUX_HOSTS` set to
`[{"id":"hermes-test","ssh":null}]` and a `hermes-verification:0` window running
Hermes. The test refuses the production port and other host/session names.
It changes only the test Hermes session's model/effort and never stops sessions.

Start test tmux servers with `env -u TMUX -u TMUX_PANE tmux -S <private-socket>
-f /dev/null new-session ...`. Pin **every** backend tmux invocation to that
same explicit socket using a test-only PATH wrapper; clearing `TMUX` only on
server creation is insufficient. The wrapper must reject shutdown commands
and alternate socket options. Preserve test sessions after verification; do not
use a shutdown cleanup trap. An isolated Hermes profile keeps test configuration
and session history separate from the normal Hermes home.
