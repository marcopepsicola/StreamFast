# StreamFast

Minimal, ultra-fast native desktop client in Rust for AIOStreams targeting **Windows**, **Linux**, and **macOS**, with native OS media playback backends (`MediaFoundation`/`D3D11`, `GStreamer`, `AVFoundation`/`VideoToolbox`/`AudioToolbox`).

## Prebuilt Binaries (GitHub Actions)

Every push to `main` builds release binaries automatically in GitHub Actions:
- `windows-x86_64` (`streamfast.exe`)
- `linux-x86_64` (`streamfast`)
- `macos-arm64` (`streamfast`)

Download them from the **Actions** tab (latest run -> **Artifacts**), or from **Releases** when a `v*` tag is pushed.

## Run

```bash
# Interactive demo using the built-in local mock AIOStreams server
./streamfast --mock-demo

# Headless smoke test
./streamfast --smoke-test

# Connect to your real AIOStreams instance (or click "Start Mock" in the UI)
./streamfast
```

## Runtime Requirements

- **macOS**: Built-in `AVFoundation`, `VideoToolbox`, `AudioToolbox`.
- **Windows**: Built-in MediaFoundation & Direct3D 11 (Windows 10/11).
  - For HEVC / HDR / AV1 / Dolby Vision playback, install Microsoft Store extensions if not already present (e.g. *HEVC Video Extensions*, *AV1 Video Extension*).
- **Linux**: Requires `libgstreamer-1.0.so.0` and GStreamer plugins at runtime (loaded dynamically via `dlopen`):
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
