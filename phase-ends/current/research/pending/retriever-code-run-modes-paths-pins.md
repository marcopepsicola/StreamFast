# Project card facts: run modes, README errors, paths, pins, conventions

task: HOW_WE_WORK.md TODO lines and README.md correction (phase 1.1 plan)
agent: retriever-code
tags: run-modes, readme, paths, pins, conventions, tests, libmpv

## Answer
- Flags: only `--smoke-test` and `--mock-demo` (src/main.rs:12-13). Anything else starts the normal GUI.
- Safe without the real server: `--smoke-test` and `--mock-demo` (both use a local 127.0.0.1 mock). Normal run needs the real AIOStreams URL.
- README is wrong on: libmpv (missing, primary player), "headless" smoke test (it opens a window), "Start Mock" button (no such label), per-OS runtime (Linux GStreamer is only a fallback), artifact names, no test section.
- Config/cache/DLL paths per OS are in section 3. Pins: Cargo.toml:3 `1.1.7`; no rust-toolchain file.

## Findings
### 1. Run modes (src/main.rs)
- main.rs:11 `cleanup_old_files()` runs first in every mode (deletes `.old` and stale update tmp files).
- main.rs:32-64 `--smoke-test`: starts MockAioStreamsServer (main.rs:33), opens a real eframe window (main.rs:42), prints summary and exits 0 on success, exit 1 on failure/timeout. ui.rs:1551 has an 8 s timeout. Needs a display; not headless.
- main.rs:65-80 `--mock-demo`: GUI with mock server (StreamFastApp::new_mock_demo, main.rs:76). UI label "Demo Mock" at ui.rs:2663.
- main.rs:81-88 no flag: StreamFastApp::new (main.rs:84), uses config.json or login screen.
- Mock entry in UI: ui.rs:648 `start_mock_and_connect`, called at ui.rs:2701 (which control triggers it was not read). Error text ui.rs:653.
- Mock binds `127.0.0.1:0` (src/mock_server.rs:62).

### 2. README.md errors (quote, line, truth)
- README.md:3 "native OS media playback backends (`MediaFoundation`/`D3D11`, `GStreamer`, `AVFoundation`...)": omits libmpv. Truth: src/player/mod.rs:48-51 `create_player` tries `mpv::MpvPlayer::try_new()` first, native only as fallback; mpv.rs:1001 backend_name "libmpv".
- README.md:8-10 artifact names: "`streamfast.exe`", "`streamfast`", macOS "`streamfast`". Truth: build.yml:25 `streamfast-windows-x86_64.exe`, :30 `streamfast-linux-x86_64`, :35 `StreamFast-macos-arm64.dmg` (macOS ships a .dmg, not a bare binary).
- README.md:20-21 "# Headless smoke test ./streamfast --smoke-test": false, opens a window (main.rs:42). CI runs it only on macOS (build.yml:103-105).
- README.md:23 `click "Start Mock" in the UI`: no such label in src (grep). Truth: "Demo Mock" ui.rs:2663; mock via ui.rs:648.
- README.md:29 macOS "Built-in AVFoundation, VideoToolbox, AudioToolbox": missing libmpv. Truth: mpv.rs:364-369 looks for /opt/homebrew/lib or /usr/local/lib libmpv.dylib, plus exe-dir libmpv.2.dylib (mpv.rs:351).
- README.md:30-31 Windows: missing that libmpv-2.dll is embedded in the exe (build.rs:26-30; mpv.rs:913-920 extracts to %LOCALAPPDATA%\StreamFast).
- README.md:32-36 Linux "Requires libgstreamer-1.0.so.0 ... at runtime": only needed for the native fallback. Truth: linux.rs:182-184 errors only when GStreamer loads; libmpv tried first (mod.rs:49); libmpv names mpv.rs:371-375 (libmpv.so.2/.1/.so).
- README.md:44 and :54 build: `cargo build --release` on Windows builds without the DLL (build.rs:27-29 embeds only if assets/libmpv-2.dll exists). CI fetches it (build.yml:65-87). Not stated.
- README.md:50-52 Linux apt list matches build.yml:45-53 (correct). libmpv is dlopen'd, no dev package needed (mpv.rs:210,221).
- README.md (whole file): no tests section. Truth: build.yml:61-63 `cargo test --lib` (Linux/macOS); build.yml:89-98 Windows `cargo test --all-targets` with DLL copied to %LOCALAPPDATA%\StreamFast\libmpv-2-<ver>.dll.
- README.md: no data paths or security note. config.json holds the instance password in plaintext (PRE_PA3_STATE.md:26, not verified in code).

### 3. Paths
- Config (config.rs:6-35): Windows `%APPDATA%\StreamFast\config.json`; macOS `~/Library/Application Support/StreamFast/config.json`; Linux `$XDG_CONFIG_HOME/streamfast/config.json` else `~/.config/streamfast/config.json`.
- Cache (cache.rs:16-38): Windows `%LOCALAPPDATA%\StreamFast\cache`; macOS `~/Library/Caches/StreamFast`; Linux `$XDG_CACHE_HOME/streamfast` else `~/.cache/streamfast`. Files: images/<fnv>.img (cache.rs:51), profiles.json (cache.rs:82), catalogs.json (cache.rs:183), last_versions.json (cache.rs:291).
- libmpv DLL search (mpv.rs:332-378): Windows `%LOCALAPPDATA%\StreamFast\libmpv-2-<ver>.dll`, then `...\libmpv-2.dll`, then exe-dir `libmpv-2.dll`, then PATH names. Embedded copy written by mpv.rs:915-927 (tmp then rename).
- mpv log: Windows `%LOCALAPPDATA%\StreamFast\mpv.log` (mpv.rs:952-953), else `temp\streamfast_mpv.log` (mpv.rs:957).
- Updater: Windows/Linux staging in `%LOCALAPPDATA%\StreamFast` (updater.rs:218-219) or exe dir; macOS download to `~/Downloads/StreamFast-v<ver>.dmg` (updater.rs:194-198). Old files `*.old`, `.streamfast-update-*` removed (updater.rs:113-150).
- Generated or build output, do not hand-edit: `target/` (.gitignore:1); `assets/libmpv-2.dll` (.gitignore:7; CI-fetched, build.yml:65-87); `Cargo.lock` (cargo-written; its streamfast entry at :2881); `.run/` (.gitignore:11); `graphify-out/`, `.agents/`, `__pycache__/`, `.claude-state/journal/<date>/` (.gitignore:6,8,12-13). build.rs writes no files; it sets cfg `embedded_libmpv` and env STREAMFAST_EMBEDDED_LIBMPV (build.rs:29-30) and compiles macos_avf.m.
- Hand-edited: src/, tests/, build.rs, Cargo.toml, README.md, .github/workflows/build.yml, .gitignore, assets/icon.png, assets/icon.ico, assets/fonts/*.ttf (main.rs:18 uses icon.png).
- Test ground truth: no provenance comment in src/fixtures.rs or src/mock_server.rs (grep for captured/real/based on/reference found none). fixtures.rs generates MP4/PNG bytes in code (fixtures.rs:41 `encode_png_rgba`; enum CodecFixtureKind fixtures.rs:2-8: Hdr10, Hlg, DolbyVision, DolbyDigital, DolbyAtmos). mock_server.rs serves JSON with `"posterShape": "poster"` (mock_server.rs:403-439) and Basic auth for `demo-user-uuid`/`demo-pass-123` and `cinema-4k-uuid`/`cinema-pass-456` (mock_server.rs:14-17, 360-364). Docs claim Jellyfin-compatible shapes (docs/PRE_PA3_STATE.md:21), not shown in code. Real oracle: real libmpv DLL on Windows CI (build.yml:89-98); libmpv tests print SKIP without DLL (docs/PRE_PA3_STATE.md:28).
- docs/ops/INDEX.md: NOT FOUND (docs/ has only retired/, project-architect.md, PRE_PA3_INDEX.md, PRE_PA3_STATE.md).

### 4. Pins
- Cargo.toml:3 `version = "1.1.7"`. Copies: build.yml:147 CFBundleVersion `1.1.7`, build.yml:149 CFBundleShortVersionString `1.1.7`. Runtime uses env!("CARGO_PKG_VERSION") (updater.rs:8, mpv.rs:329). Cargo.lock:2881 `name = "streamfast"` (version line next to it, not read).
- Stale: JF_AUTH_HEADER `Version="0.3.0"` (aiostreams.rs:307).
- Rust toolchain: no rust-toolchain file (glob). CI uses `dtolnay/rust-toolchain@stable` (build.yml:55-56): unpinned.
- libmpv in CI: Windows only; fetched from latest release of zhongfly/mpv-winbuild (build.yml:72), asset regex `^mpv-dev-x86_64-.*\.7z$` excluding `v3` (build.yml:73). Not pinned to a version or hash.
- Key deps: eframe 0.29 (Cargo.toml:7), ureq 3 (:8), windows 0.58 (:16).

### 5. Conventions (from source)
1. UI and error text Italian: ui.rs:653 `format!("Errore avvio mock: {e}")`; updater.rs:181 `"Download aggiornamento fallito: {e}"`. Exception: ui.rs:2663 "Demo Mock".
2. Comments English: cache.rs:41 `// Fast deterministic FNV-1a 64-bit hash`; mpv.rs:335 `// Prioritize versioned embedded DLL extracted to ...`.
3. Errors: `Result<T, String>` with `map_err(|e| format!(...))`: config.rs:48-49; updater.rs:181. Missing paths and optional data use Option: config.rs:6 `config_path() -> Option<PathBuf>`. Best-effort IO ignores errors with `let _ =`: config.rs:68, cache.rs:65.
4. Threads: `thread::spawn` then `tx.send(WorkerMsg::...)` then `ctx.request_repaint()`: ui.rs:641-644. Stop flag via `Arc<AtomicBool>`: mock_server.rs:71-76.
5. Naming: snake_case fns; UPPER_SNAKE consts: aiostreams.rs:307 `JF_AUTH_HEADER`; mock_server.rs:14 `PRIMARY_UUID`.
6. Test names: `test_` prefix with a behaviour summary: config.rs:80 `fn test_config_roundtrip_and_empty_url_rejection`. Unit tests inline `#[cfg(test)] mod tests` (config.rs:72-73); integration tests in tests/*.rs. Temp dir via `STREAMFAST_TEST_TMPDIR` (config.rs:81).
7. Module layout: lib.rs exposes modules (main.rs:6-7 imports `streamfast::mock_server`, `streamfast::ui`); per-OS player files behind `#[cfg(target_os)] pub mod` (player/mod.rs:3-8) behind trait `MediaPlayer` (player/mod.rs:18).
8. Per-OS code: `#[cfg(target_os = ...)]` blocks with a fallback `#[cfg(not(any(...)))]` branch: config.rs:7-34; cache.rs:16-37.

## Dead ends
- Searched for "Start Mock" label, "v0.4.0" in code, docs/ops/INDEX.md, rust-toolchain file, provenance comments in fixtures/mock_server: none found.
- Did not read ui.rs control that calls start_mock_and_connect (ui.rs:2701), updater.rs download_libmpv body (updater.rs:299), lib.rs, or tests/*.rs.

## sources:
- README.md:3-61; src/main.rs:1-89; src/player/mod.rs:1-72; src/player/mpv.rs:320-420, 910-960, 1001; src/config.rs:1-100; src/cache.rs:1-60; src/updater.rs:1-260, 299; src/fixtures.rs:1-90; src/mock_server.rs:1-80, 360-440; src/ui.rs:640-664, 1551, 1750, 2209, 2663, 2701; src/aiostreams.rs:307; build.rs:1-44; Cargo.toml:1-28; .gitignore:1-14; .github/workflows/build.yml:1-181; docs/PRE_PA3_STATE.md:1-69
