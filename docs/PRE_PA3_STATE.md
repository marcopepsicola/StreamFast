# Pre-PA3 state

Sources: git log to `01dfa39` (2026-12-29), `README.md`, `Cargo.toml`, `.github/workflows/build.yml`, `src/`, `tests/`.
No earlier plan, design doc, memory or phase record exists; decisions below are read from commits and code comments.

## What it is
StreamFast: native desktop client in Rust (`eframe`/`egui` 0.29) for the developer's AIOStreams instance; Windows, Linux,
macOS arm64. Login, profile picker, Home/Film/Serie catalogs, search, Continue Watching, versions picker, player,
settings, self-update. UI text and recent commit messages are Italian.

## Where it stands
- Version 1.1.7, tagged and released on GitHub 2026-12-29; `main` = `origin/main`. First commit 2026-12-28: 26 commits,
  v0.2.0 to v1.1.7 in two days.
- CI green on v1.1.7 (branch and tag). It builds the three binaries. Windows runs `cargo test --all-targets` with a real
  `libmpv-2.dll`; Linux/macOS run `cargo test --lib` only; macOS adds `--smoke-test`.
- No local build or test was run for this page. `cargo` 1.100.0 is in `~/.cargo/bin`, not on the Git Bash PATH.
- No open GitHub issues or PRs.

## Code map
- `src/ui.rs` (7,610 lines): the whole UI, app state and worker messages. Settings tabs: `render_settings_tab_content`.
- `src/aiostreams.rs`: HTTP client. Jellyfin-compatible API (`/jellyfin`) and Stremio-style manifest/catalog/stream
  routes, stream-title parsing, language codes.
- `src/player/mod.rs`: `MediaPlayer` trait; `create_player` tries libmpv, else the native backend (`windows.rs`
  MediaFoundation, `linux.rs` GStreamer, `macos.rs` + `macos_avf.m` AVFoundation). `src/player/mpv.rs`: the libmpv backend.
- `src/updater.rs`: GitHub latest-release check, self-replace, libmpv download. `src/cache.rs`: disk cache (images,
  profiles, catalogs). `src/config.rs`: `config.json` (Windows `%APPDATA%\StreamFast`; holds the instance password).
- `src/mock_server.rs`, `src/fixtures.rs`: local mock AIOStreams for `--mock-demo`, `--smoke-test` and the tests.
- libmpv tests print `SKIP` and pass when libmpv is absent: a green local run without the DLL does not cover the player.

## In flight: v1.1.7 pieces that have no caller
- Resume the last-used version: `cache::load_last_versions`/`save_last_versions` and `ui.rs` `pick_last_or_first` exist;
  nothing calls them, so the choice is neither saved nor reused.
- TMDB: `AioStreamsClient::fetch_tmdb_credentials` (`/api/v1/user`) has no caller. v1.1.7 also removed the settings field
  for the key; `tmdb_api_key` is only loaded from and saved to config, and no code calls TMDB.
- The commit title lists both as done ("helper + cache", "auto-fetch TMDB").

## Next
- No roadmap is written: `GENERATION_PLAN.md` and `PROJECT_CONTEXT.md` do not exist. The two unwired pieces above are the
  only unfinished work the sources show.
- Known stale text: `README.md` names only the native backends and omits libmpv; `JF_AUTH_HEADER` in `src/aiostreams.rs`
  still says version 0.3.0.
- `HOW_WE_WORK.md` still has `TODO` placeholders (run command, meaning of green, generated paths, conventions).

## Decided, not to be undone
Player (`src/player/mpv.rs`), each a fix for black video, freezes or crashes:
- libmpv first, native backend as fallback (since v0.4.0).
- OpenGL rendering on Windows/Linux (v1.1.3, fixes Dolby Vision/HDR colours), software rendering as fallback. `hwdec`
  starts at `no`, becomes `auto-safe` only once GL is active, and returns to `no` on fallback: hardware copy-back with the
  software renderer gave black video on 10-bit HEVC/HDR/DV.
- UI and render threads never make synchronous mpv property calls: state comes from observed properties; load and seek
  are async. VO/dimension fields are not wiped on `stop()`/reopen, because mpv only emits on change.
- User `mpv.conf` is ignored (`config=no`). GL state is reset before mpv draws, since egui leaves its own bound.
- Windows ships one `.exe` with libmpv embedded (v1.0.0), extracted in pure Rust to
  `%LOCALAPPDATA%\StreamFast\libmpv-2-<version>.dll`, which wins over a loose DLL. `assets/libmpv-2.dll` is gitignored; CI
  fetches it, and a local build without it embeds nothing.

Client and UI:
- Continue Watching is per profile, using tokens from `/AIOStreams/Token` (v1.1.4 and v1.1.5 fixes).
- Badges: data read from the file and guessed data stay distinguishable. Green/yellow ended with phase 2.6: audio
  languages, subtitles and channels that are not certain carry "?" and amber, never colour alone. The rule for what is
  certain is in `src/types.rs` (`file_was_read` and the `*_certain` methods), its use in `src/version_badges.rs`.
- Top 10 is off by default (v1.1.6). Inter Regular/SemiBold/Bold are bundled. Settings use a sidebar styled on AIOStreams.
- Modal scrims sit below the modal layer (`Middle` < `Foreground`), or clicks stop working.
- Update check every 90 s; the updater download limit is 250 MB because the exe embeds libmpv.

Release and CI (`.github/workflows/build.yml`):
- Standalone files only: `.exe`, Linux binary, macOS `.dmg` (ad-hoc signed, or Gatekeeper calls it damaged). The updater
  matches these asset names (`expected_asset_name`), so renaming one breaks updates.
- A `v*` tag publishes the release. A version bump touches `Cargo.toml`, `Cargo.lock` and two `Info.plist` strings in the
  workflow. The mpv-winbuild API call stays authenticated (anonymous calls hit the rate limit).
