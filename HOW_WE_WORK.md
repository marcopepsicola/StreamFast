# How we work — StreamFast

<!-- The card: standing facts for every agent. Never appended to; the cap is
     card.max_chars in .claude/pa.json (default 10000) on the project's own lines (PA3's lines don't count).
     Each role prints its slice with `tools/card.py slice <role>`.
     Written at install (interview) and edited in the same task as whatever changed it (H7). -->

## Project <!-- roles: claude expert coder planner review auditor curator -->
StreamFast — StreamFast app. Constitution `PROJECT_CONTEXT.md`; roadmap `GENERATION_PLAN.md`;
rules `rules/INDEX.md`; techniques `cookbook/INDEX.md`; ops detail `docs/ops/INDEX.md`.

## Developer <!-- roles: claude planner review auditor curator -->
Who: marcopepsicola. Experience: beginner. Domain: StreamFast.
Preferences: recommendations, not questions. No progress or phase-by-phase messages: report only when asked or when all work is done; at a gate, ask in a line or two (plain Italian). A notification
whenever anything waits on them. Autonomy: full inside an approved plan; stop only at the two gates. Notification channel: toast.
The developer pushes; agents never do. Releases: agents prepare version, notes, commit and local `v*` tag, then give one ready `! git push origin main vX.Y.Z` line (the tag builds the GitHub Release). They ratify rules at the next plan approval.
Names they gave the agents, used when writing to them: partner = Patrick, expert = Falstaff, coder = Michael, planner = Levi, retrievers = Harry, thinker = Antonio.

## Tools <!-- roles: expert coder planner review auditor curator -->
PY = C:/Users/97pap/AppData/Local/Programs/Python/Python315/python.exe

| Name | Command | Purpose |
|---|---|---|
| launch | `PY tools/launch.py --state-json` | the state detector: the mod's read-only report; never typed by the developer |
| plan_edit | `PY tools/plan_edit.py` | the only writer of `PHASE_PLAN.md` (status, Changes, add/reopen) |
| status | `PY tools/status.py` | `.run/status.json` for the statusline; INBOX consume; waiting flags |
| task_log | `PY tools/task_log.py` | lint and finish a task summary |
| research_add | `PY tools/research_add.py` | allocate a report id, write the index line |
| rules_add | `PY tools/rules_add.py` | add, supersede, promote, retire a rule |
| skill_add | `PY tools/skill_add.py` | turn a `workflow:` gotcha into `.claude/skills/<name>/SKILL.md` |
| cookbook_add | `bash tools/cookbook_add.sh` | add a cookbook entry and its index line |
| phaseend_index | `PY tools/phaseend_index.py` | assemble and archive a PhaseEnd; `history` rebuilds `docs/PHASE_HISTORY.md` |
| genend_index | `PY tools/genend_index.py` | assemble a GenerationEnd |
| commit_task | `bash tools/commit_task.sh` | the only commit path; explicit paths, no trailers, never pushes |
| run | `bash tools/run.sh` | any command that may print >40 lines |
| curate | `PY tools/curate.py` | `memory --route\|--reindex`, `rules --reseed\|--demote`, `cookbook --demote`, `claude-md\|card --refresh`, `living-docs --entry`, `how-we-work --retire`; `--dry-run` first |

## Skills <!-- roles: expert planner -->
<!-- one line per captured workflow; the SKILL.md is the canonical text -->
- none yet

## Paths <!-- roles: claude expert coder planner review auditor curator -->
- Oracles (the ground truth X3 names): the real libmpv for the player. Not oracles: `src/fixtures.rs` and `src/mock_server.rs`, invented data with no stated origin; a test green on them proves nothing about a real AIOStreams server
- Data (Windows): `%APPDATA%\StreamFast\config.json` (holds the instance password in plaintext: never print it), `%LOCALAPPDATA%\StreamFast\` (`cache\`, libmpv DLLs, `mpv.log`); other OSes: `src/config.rs`, `src/cache.rs`
- Generated (never hand-edited, H1): `target/`, `Cargo.lock` (cargo writes it), `assets/libmpv-2.dll` (CI downloads it; absent here), `assets/oscars.txt` (made by `scripts/build_oscar_list.py`)
- Hand-edited: `src/`, `tests/`, `build.rs`, `Cargo.toml`, `assets/` (icons, fonts), `README.md`, `RELEASE_NOTES.md`, `.github/workflows/build.yml`
- Scratch: all of a phase's work in `.run/` goes under `.run/<phase>/` (gitignored; never the system temp), nowhere
  else in `.run/`. It is a temp folder only, never a home for long-term content: what the project needs lives in its
  proper place in the repo, and nothing tracked points into `.run/`. A tool or coder deletes the copies it made
  (tree copies, build output) when done with them; an expert, at its task's end, moves what later tasks, docs or
  tools need to its proper place and deletes leftover copies; the phase's cleanup task checks the rest and the
  close deletes it.
- Tool data: no tool reads a phase's scratch by a fixed path. A tool whose data is missing rebuilds it or stops with
  a message naming the command that rebuilds it; it never skips a check quietly.

## Build / run / test <!-- roles: claude expert coder planner review auditor curator -->
- `cargo` below = `"$HOME/.cargo/bin/cargo.exe"` in Git Bash: it is not on PATH. Commands tried here on 2026-12-29 unless marked
- Build: `cargo build`
- Run: `cargo run -- --mock-demo` (window with a fake local server); `cargo run -- --mock-demo-jellyfin` (fake Jellyfin side, item images 150 ms late per hop, opens on the profile choice); `cargo run` (real server and account: only the developer; not tried here)
- Test / the gate: `cargo test` — green means exit 0 on Windows with 1277 tests passed, the 11 player tests included (they fail if libmpv or ffmpeg are missing). It does not cover the real server, the updater's exe replacement, or the look of the UI
- Modes: `cargo test --lib` = the 1172 unit tests, all that CI runs on Linux and macOS; `cargo run -- --smoke-test` opens a real window, plays a mock stream, exits 0 or 1 within seconds (CI: macOS only). Windows CI has no ffmpeg: `STREAMFAST_ALLOW_MISSING_FFMPEG=1` there lets 9 player tests skip; never set it here
- Trial builds: `cargo build --release --features timing-log` writes the times from title sheet to first picture (only numbers and categories) to `%LOCALAPPDATA%\StreamFast\tempi-avvio.log`; never in a published release
- Image timing of the Home (ignored in `cargo test`): `cargo test --release --lib image_timing_home -- --ignored --nocapture`; reopening with a full cache: the same with `image_timing_reopen`; start from profile pick to Home: the same with `start_timing` (one at a time)
- Speed measures of the Home and Film pages (ignored in `cargo test`): `cargo test --release --lib speed_home_scroll -- --ignored --nocapture`; the same with `speed_home_frame` (drawing time of one frame, 36 catalogs; last two lines: poster labels off, and on every poster), `speed_home_labels_tmdb` (scroll with labels off and on, asking a fake TMDB), `speed_film_scroll`, `speed_film_end`, `speed_long_page` and `speed_versions_window` (one frame of the versions window, 100 versions) (one at a time)
- Album of every screen (42 scenes, `badge` = every version badge, `etichette` and `etichette-mouse` = every poster label, 1240x760 and 900x560, fake data, fake player, about 90 s, opens a window): `APPDATA="$(cygpath -w "$PWD/.run/<phase>/appdata")" LOCALAPPDATA="$(cygpath -w "$PWD/.run/<phase>/localappdata")" cargo run --features screens -- --screens .run/<phase>/<folder>`; `--only versioni,player` for some scenes; `--size WxH[,WxH...]` for other window sizes (`<scene>-<W>.png`). Two runs with the same scene list are byte-identical, except at times the loading scenes (`avvio`, `pagina-caricamento`, `versioni-caricamento`) and `serie` (a label that arrives late, C0060); exit 1 names the scenes that failed. Scenes: `src/ui/screens.rs`
- Every app start, `--mock-demo` and `--smoke-test` included, deletes from `%LOCALAPPDATA%\StreamFast` the versioned libmpv DLLs of other versions and `streamfast-prev.old`. Agents start it with `LOCALAPPDATA` and `APPDATA` set to a scratch folder and the real `StreamFast` folder added to PATH (for libmpv)
- Oscar list of the poster labels: after each Academy Awards `PY scripts/build_oscar_list.py` (network, about 2 minutes), then `cargo test --lib oscars`; what Wikidata lacks goes by hand in `scripts/oscar_fixes.txt`
Long gates go through `tools/run.sh` with a raised timeout, never a poll loop.

## Conventions & house style <!-- roles: claude expert coder planner review auditor curator -->
- UI and error texts in Italian, code comments in English
- Errors: `Result<T, String>` with `map_err(|e| format!(...))`; `Option` for what may be absent; `let _ =` for best-effort I/O
- Slow work: `thread::spawn`, then `tx.send(WorkerMsg::...)` and `ctx.request_repaint()`; never block the UI thread
- Per-OS code behind `#[cfg(target_os = ...)]`; players implement the `MediaPlayer` trait (`src/player/mod.rs`)
- Style: values are named in `src/theme.rs`, egui controls live only in `src/widgets/`; a widget line that must break this carries `// style-ok: <reason>` (3+ words), refused in any other file. A test reads all of `src/` (C0053)
- Tests: names state the behaviour, most as `test_<behaviour>`; unit tests inline in `mod tests`, integration tests in `tests/`; files only in temp folders
<!-- project-specific only; the general house style is in the project-architect skill -->

## Environment <!-- roles: claude expert coder planner review auditor curator -->
- OS / shells: Windows / bash, powershell
- Python: C:/Users/97pap/AppData/Local/Programs/Python/Python315/python.exe (3.15.3)
- Pins: crates by `Cargo.lock`; app version in `Cargo.toml`, copied by hand twice in `.github/workflows/build.yml` (macOS bundle); at every release also rewrite `RELEASE_NOTES.md` whole (plain Italian, only that version's news: it becomes the GitHub Release text) and, last thing before the tag, run `PY scripts/check_secrets.py --config "$APPDATA/StreamFast/config.json"` (counts only; must say `RESULT: clean`). Not pinned: Rust (no toolchain file; 1.100.0 msvc here, stable in CI) and CI's libmpv (latest zhongfly/mpv-winbuild release)
- Harness gotchas that bite here: cargo hides the output of passing tests: add `-- --nocapture` to see it

## External coders <!-- roles: claude expert planner -->
Always opencode-go/deepseek writes plan tasks' code (`coder:` never in-house); never fall back to the Claude coder.
On failure: find the cause, fix the brief, retry DeepSeek (2 retries); still failing: `blocked`, ask the developer.

## Docs map <!-- roles: expert coder planner review auditor curator -->
- `docs/ops/INDEX.md` — setup, env, pins, per-topic ops notes
- `cookbook/INDEX.md` — techniques, grep by tag
- `rules/INDEX.md` — full rule texts
- `phase-ends/TASK_INDEX.md`, `phase-ends/RESEARCH_INDEX.md` — what was done and what was learned
- `docs/research-archive/` — migrated legacy reports
- `docs/retired/` — everything moved out of the load order

## Living docs <!-- roles: claude expert planner curator -->
- `README.md`: what the app is, run flags, per-OS runtime needs, build steps; update in the same change as any of those
