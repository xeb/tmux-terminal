# tmux-terminal

Web-based tmux terminal interface written in Rust.

## Project Structure

```
src/main.rs         # Axum HTTP server with tmux command handlers
static/index.html   # Page markup
static/app.js       # UI, polling, and mobile viewport handling
static/terminal.js  # Incremental ANSI renderer and adaptive polling
static/app.css      # Styles and locally served font declarations
src/web_assets.rs  # Automatic content-versioned assets and cache policy
Makefile            # Build, install, and service management
tmux-terminal.service  # systemd unit file
```

## Tech Stack

- **Backend**: Rust with Axum web framework
- **Frontend**: Vanilla JS and CSS, no frontend build step
- **Process Control**: Direct `tmux` CLI invocation via `std::process::Command`

## Architecture

The server exposes REST endpoints that shell out to `tmux` commands:
- `tmux list-windows` for window enumeration
- `tmux capture-pane` for reading output
- `tmux send-keys` for command input
- `tmux new-window` for window creation

Source files live in `static/`. At startup the server publishes content-hashed
copies under `static/assets/` (gitignored). HTML is revalidated; hashed assets
are cached immutably; API responses remain `no-store`. Restart after source edits.
See `docs/mobile-performance.md` for polling, viewport and browser checks.

## Build Commands

```bash
cargo build --release    # Production build
cargo run               # Development
cargo test               # Unit tests (parsers, agent table, symlinks, trust prompts)
```

## Deploying

`make install` cannot overwrite the binary while the service is running
("Text file busy"), and `make update` runs `git pull` first. To deploy a local
build: `make stop`, copy `target/release/tmux-terminal`, `static/` and
`scripts/` into `~/bin/tmux-terminal/`, then `make start`. Verify with
`curl -s -o /dev/null -w '%{http_code}' http://localhost:5533/api/windows`.

## Intern iOS App (Terminal Mode Parity)

The `intern` iOS app (`~/p/intern/mobileapp`) includes a native `tmux-terminal`
view (`~/p/intern/mobileapp/app/tmux/` and `~/p/intern/mobileapp/src/tmux/`),
proxied through `internd` (`~/p/intern/src/tmux_proxy/`). When making UI or
feature changes to `tmux-terminal`, keep the `intern` iOS terminal view in sync
and ship an OTA update:

```bash
cd ~/p/intern/mobileapp
npm run test:tmux
npx tsc --noEmit
eas update --channel production --environment production --message "<summary>"
```

## Key Implementation Details

- The black CLI badge opens a session dropdown via `POST /api/session-model`
  (`src/session_model.rs`, `static/session-model.js`) with **Model & effort**,
  **Change runtime** (`action: "change_runtime"`, which exits the idle CLI in
  place and launches `agy`, `claude`, `pi`, `grok`, or `heretic`), and on Claude or Pi
  sessions **Restart session** (`action: "restart"`, which exits Claude/Pi and
  relaunches `claude --yolo --resume <SESSION_ID>` or
  `pi --tui-mode regular --approve --session-id <SESSION_ID>`).
  It reads live CLI menus; Eunice and Pi use pane-local tmux metadata/buffers
  published by their extensions. See `docs/session-model-picker.md` for
  protocol, version and recovery details.
- Working/waiting tags precede the badge; keep Menu anchored at the right edge.

- New windows pick an agent (`agy`, `claude`, `pi`, `grok`, `heretic`; legacy
  `codex`, `eunice`, and `hermes` are disabled for new windows) in the new-window modal.
  Each agent launches with approvals bypassed (`Agent::command` in `src/main.rs`);
  the modal shows the exact command.
- With EUNICE selected, a MODEL button opens a type-to-filter list inside the
  modal, fed by `GET /api/eunice-models`, which runs `eunice --list-models`
  through an interactive shell so it sees the same API keys the window will.
  The choice is passed as `eunice --model <id>`; the server validates the id
  and rejects a model for any other agent.
- New windows go to session `0` by default. `MASTER` holds the backend tmux
  control processes and is only ever an explicit pick.
- When a project has a `CLAUDE.md`, creating a window guarantees `AGENTS.md`
  and `GEMINI.md` symlinks to it. Existing files or symlinks are never replaced.
- Claude, Codex, AGY, and Grok ask "do you trust this folder?" on first launch in a
  directory; the server answers yes for windows it just created
  (`auto_accept_trust_prompt`). EUNICE and Pi (`defaultProjectTrust: "always"`)
  do not ask.
- The working pill and agent badge recognise Claude, Codex, AGY, EUNICE, Pi, Grok,
  Heretic, and legacy Hermes panes. The parsers live in both `src/main.rs` and
  `static/app.js` and must stay in step.
- Uses `-l` flag with `send-keys` for literal input (prevents escape sequence interpretation)
- Older clients capture 1000 scrollback lines. The website starts at 200 and
  requests more on scroll, up to 1000, using `history_lines` on `/api/capture`.
- AGY artifact review (`src/agy_artifacts.rs`, `static/artifact-review.js`):
  when an AGY pane displays `<N> artifact(s) · /artifact to review` above its
  composer, `POST /api/capture` emits `agy_artifacts` and the web/iOS clients
  show a docked amber bottom bar (also reachable anytime on AGY windows via
  `AGY ▾` → **Artifacts**). `POST /api/agy/artifacts` resolves the pane's active
  conversation via its child process FD lock
  (`~/.gemini/antigravity-cli/presence/<uuid>.lock`, with remote SSH support in
  `scripts/host-files.py`) and reads `~/.gemini/antigravity-cli/brain/<uuid>/`
  directly. `POST /api/agy/artifact-review` submits verdicts (`[Approved]` /
  `[Rejected]`) and line comments (`[<name>]\nL<n>: ...`) atomically using `C-j`
  newlines + one `Enter` under the pane lock, refusing if AGY's native
  `/artifact` TUI or a terminal draft is already open.
- Codex asynchronous questions have an explicit Answer questions entry button.
  `/api/picker/open` reads the live queue hint; `/api/picker/close` returns to the
  main prompt with back navigation, never Escape. `/api/send` also exits this
  mode before typing normal commands. See `docs/codex-questions.md`.
- Window selection persisted in browser localStorage
- Hostname-based configuration for display modes
- Prefix mode (Ctrl+B) implemented entirely in frontend JS

## Bug Fix Workflow

When you receive the command **"fix bugs"** in this session:

1. **Read all pending reports** in the `bugs/` directory.
   Each report has a `report.json` and optional `screenshot_N.jpg` files.
   Only process reports with `"status": "pending"`.

2. **Analyse each report** — read the description, view screenshots (use
   the Read tool on the image files), understand what broke.

3. **Fix the issues** in the codebase. Focus on the mobile app
   (`mobile/`) and Rust backend (`src/`). Make targeted, minimal fixes.

4. **Mark reports as fixed** — update `status` from `"pending"` to
   `"fixed"` in each `report.json` you handled.

5. **Push OTA update**:
   ```bash
   cd /media/xeb/GreyArea/projects/tmux-terminal/mobile && bash build.sh --ota "fix: <brief summary of fixes>"
   ```

6. **Notify Mark** via curl when the OTA is deployed:
   ```bash
   curl -X POST http://localhost:5533/api/notify \
     -H 'Content-Type: application/json' \
     -d '{"message": "Bug fixes deployed via OTA. Fixed: <summary>."}'
   ```

Do not run `build.sh` without `--ota` unless the fix requires native module
changes. OTA is sufficient for all JS/TS changes.
