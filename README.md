# StreamFast

Minimal, ultra-fast native desktop client in Rust for AIOStreams targeting **Windows**, **Linux**, and **macOS**. Playback uses **libmpv** as the main player; when libmpv cannot be loaded, the app falls back to the native OS player (`MediaFoundation`/`D3D11`, `GStreamer`, `AVFoundation`/`VideoToolbox`/`AudioToolbox`).

## Prebuilt Binaries (GitHub Actions)

Every push to `main` builds release binaries automatically in GitHub Actions:
- `windows-x86_64` (`streamfast-windows-x86_64.exe`)
- `linux-x86_64` (`streamfast-linux-x86_64`)
- `macos-arm64` (`StreamFast-macos-arm64.dmg`)

Download them from the **Actions** tab (latest run -> **Artifacts**), or from **Releases** when a `v*` tag is pushed.

## Run

```bash
# Interactive demo using the built-in local mock AIOStreams server
./streamfast --mock-demo

# Interactive demo faking the Jellyfin side, with delayed local images
./streamfast --mock-demo-jellyfin

# Smoke test: opens a window, plays a mock stream, exits with 0 (ok) or 1 (failed)
./streamfast --smoke-test

# Connect to your real AIOStreams instance (the "Demo Mock" button in the UI opens the demo instead)
./streamfast

# Preview the new Home built from the widget library
cargo run --example home_preview
```

## Runtime Requirements

libmpv is the main player and is loaded at runtime; the native player is only the fallback.

- **macOS**: libmpv from Homebrew (`brew install mpv`). Fallback: built-in `AVFoundation`, `VideoToolbox`, `AudioToolbox`.
- **Windows**: the prebuilt `.exe` already contains `libmpv-2.dll` and extracts it to `%LOCALAPPDATA%\StreamFast\`. Fallback: built-in MediaFoundation & Direct3D 11 (Windows 10/11).
  - Only for the fallback: HEVC / HDR / AV1 / Dolby Vision playback needs Microsoft Store extensions if not already present (e.g. *HEVC Video Extensions*, *AV1 Video Extension*).
- **Linux**: `libmpv.so.2` or `libmpv.so.1` from your distribution (e.g. `sudo apt-get install -y libmpv2`, or `libmpv1` on older releases). Fallback: `libgstreamer-1.0.so.0` and GStreamer plugins (loaded dynamically via `dlopen`):
  ```bash
  sudo apt-get install -y gstreamer1.0-plugins-base gstreamer1.0-plugins-good \
    gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly gstreamer1.0-libav
  ```

## Build from Source

Requires Rust (`rustup`).

### Windows
```powershell
cargo build --release
cargo run --release -- --mock-demo
```

A local build embeds libmpv only if `assets/libmpv-2.dll` exists at build time. It is not in the repository: CI takes it from the `mpv-dev-x86_64-*.7z` archive of the latest [zhongfly/mpv-winbuild](https://github.com/zhongfly/mpv-winbuild/releases) release. Without it, the app looks for `libmpv-2.dll` in `%LOCALAPPDATA%\StreamFast\`, next to the `.exe` and on `PATH`, then uses the native player.

### Linux (Debian/Ubuntu)
```bash
sudo apt-get update && sudo apt-get install -y \
  pkg-config libx11-dev libxcursor-dev libxrandr-dev libxi-dev \
  libxkbcommon-dev libwayland-dev libgl1-mesa-dev
cargo build --release
cargo run --release -- --mock-demo
```

### macOS
```bash
cargo build --release
cargo run --release -- --mock-demo
```

## Tests

```bash
# Full suite: needs libmpv (see Runtime Requirements) and ffmpeg on PATH
cargo test

# Unit tests only: neither libmpv nor ffmpeg needed
cargo test --lib
```

The player tests fail if libmpv or ffmpeg is missing. Setting `STREAMFAST_ALLOW_MISSING_FFMPEG=1` skips the 8 tests that need ffmpeg (CI uses it on Windows); libmpv is always required. The tests use a local mock server, never a real AIOStreams instance, and may play short audio tones.
