<div align="center">
  <img src="assets/branding/muvrix-logo.svg" width="120" height="120" alt="Muvrix logo" />

  <h1>Muvrix</h1>

  <p><strong>A fast, native desktop media player for Linux, macOS, and Windows</strong></p>

  <p>
    <a href="https://github.com/RobinMillford/Muvrix/releases"><img src="https://img.shields.io/github/v/release/RobinMillford/Muvrix?display_name=tag&style=flat-square&color=C8EE75" alt="Latest release" /></a>
    <a href="./LICENSE"><img src="https://img.shields.io/badge/License-LGPL--2.1--or--later-purple?style=flat-square" alt="License" /></a>
    <a href="https://github.com/RobinMillford/Muvrix/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/RobinMillford/Muvrix/ci.yml?branch=main&label=CI&style=flat-square" alt="CI status" /></a>
    <a href="https://github.com/RobinMillford/Muvrix/actions/workflows/packaging.yml"><img src="https://img.shields.io/github/actions/workflow/status/RobinMillford/Muvrix/packaging.yml?branch=main&label=packaging&style=flat-square" alt="Packaging CI" /></a>
    <a href="docs/BUILDING.md"><img src="https://img.shields.io/badge/Built%20with%20Rust%20%E2%80%94%20stable-orange?style=flat-square" alt="Rust" /></a>
    <a href="#supported-platforms"><img src="https://img.shields.io/badge/Platform-Linux%20%7C%20macOS%20%7C%20Windows-blue?style=flat-square" alt="Platforms: Linux, macOS, Windows" /></a>
  </p>
</div>

<div align="center">

  <p><strong>4K HDR. Hardware-accelerated. Pixel-perfect.</strong></p>

</div>

---

Muvrix is a polished native desktop media player built in stable Rust on top of [libmpv](https://mpv.io/). It delivers stutter-free playback of ultra-high-definition video, true wide-gamut HDR presentation with BT.2020/PQ on supported compositors, and a player surface designed to stay out of the way of the movie.

Muvrix's architecture separates concerns into four audited crates — a hand-written FFI layer for a pinned upstream engine (libmpv 0.42.0), a pure-Rust core with an embedded SQLite episode catalog, a safe playback controller driving the engine's render API, and an immediate-mode UI rendered through egui with a custom OpenGL ES presentation path.

<div align="center">

|  |  |  |
|---|---|---|
| **4K / HDR**<br />HEVC Main10, HDR10, PQ transfer, BT.2020 primaries, 10-bit presentation<br />Verified on Linux Intel VA-API | **Fast by default**<br />Compositor-paced frames on Wayland and zero blocking render round trips<br />Persistent seekbar thumbnail worker | **Cross-platform OS integration**<br />Linux MPRIS2 & D-Bus tray, macOS `MPNowPlayingInfoCenter` & menu bar, Windows SMTC & system tray |
| **Network & Casting**<br />SFTP, SMB, WebDAV, NFS, Jellyfin, Plex, HTTP/HLS, Chromecast & DLNA/UPnP casting | **Rich UI & Audio DSP**<br />SQLite FTS5 catalog, Smart Collections, Synced Lyrics, 10-band EQ, AutoEq & Bauer crossfeed | **Open**<br />LGPL-2.1-or-later — fork it, audit it, ship it<br />No telemetry |

</div>

<div align="center">
<sub>A live screenshot will replace this placeholder. Desktop captures of the current build have not been produced yet — see <a href="#screenshots">Screenshots</a>.</sub>
</div>

---

## Table of contents

- [Why Muvrix](#why-muvrix)
- [Features](#features)
- [Screenshots](#screenshots)
- [Supported platforms](#supported-platforms)
- [System requirements](#system-requirements)
- [Installation](#installation)
  - [One-command install](#one-command-install-linux-macos--windows)
  - [Linux (Flatpak, DEB, RPM, AppImage)](#flatpak-recommended)
  - [macOS (.app bundle)](#macos)
  - [Windows (portable zip)](#windows)
  - [From source](#from-source)
- [Hardware acceleration](#hardware-acceleration)
- [HDR playback](#hdr-playback)
- [Supported media formats](#supported-media-formats)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Configuration](#configuration)
- [Troubleshooting](#troubleshooting)
- [Architecture](#architecture)
- [Development](#development)
- [Testing](#testing)
- [Packaging and releases](#packaging-and-releases)
- [Contributing](#contributing)
- [Security](#security)
- [License](#license)
- [Acknowledgements](#acknowledgements)

---

## Why Muvrix

Video playback on the desktop is usually a trade-off between correctness and latency. Most players either render frames into the compositor as fast as possible (tearing, waste) or play video back at a fraction of the source rate when the pipeline stalls. Muvrix targets *correct* presentation on real hardware:

- **Hardware-first decoding.** HEVC Main10 decodes through Intel VA-API on compatible hardware, with an intelligent fallback ladder to software decoding if a driver can't initialise.
- **Compositor-paced frames.** Muvrix does not run its own timer fight against the compositor. It presents each frame exactly when the compositor is ready to show it, acknowledges frames only once the compositor has actually presented them, and never drops frames to "catch up".
- **Genuine HDR.** The HDR path is opt-in at the OS level and end-to-end where supported (10-bit surface, PQ transfer function, BT.2020 primaries). Not an approximation, not a tone-map guess — a verified output path.
- **Deterministic builds.** Every release artifact is built from pinned sources against a known toolchain, inside throwaway containers, with checksums recorded and verified.

Muvrix is a fresh start built in Rust for modern **Linux, macOS, and Windows** desktops. On Linux, it delivers a runtime-qualified 10-bit Wayland VA-API/HDR10 pipeline; on macOS and Windows, it pairs the same libmpv playback engine and egui interface with native media sessions, tray menus, sleep inhibition, and standalone release bundles.

---

## Features

**Playback**
- Native transport controls with fullscreen, mini-player mode, click-to-toggle, double-click fullscreen, drag-and-drop loading, center-screen feedback overlays, and "Up Next" queue transitions
- Interactive timeline with persistent `libmpv` software-rendered hover thumbnail previews, chapter markers, and drag-scrubbing without mid-drag seeking
- A/B loop points and lossless A-B clip export (via `ffmpeg` or an in-process `libmpv` fallback when `ffmpeg` is not installed)
- Playback-speed presets (0.25×–2×), instant 1.0× reset, and frame stepping
- Distinct mouse-wheel actions vs. smooth trackpad scroll/pinch gestures with configurable bindings
- Per-track audio and subtitle switching, external subtitle loading, online subtitle search & download (OpenSubtitles API + public fallback), and subtitle delay/styling
- Gapless playlist queues with shuffle, smart weighted ordering, and M3U/PLS/XSPF playlist import/export
- Watch history, resume-position persistence, and chapter navigation/bookmarks

**Audio**
- 10-band parametric equalizer (peaking/low-shelf/high-shelf) plus AutoEq profile import
- 32-band real-time spectrum visualizer
- Bauer stereophonic-to-binaural headphone crossfeed (`bs2b`, with automatic FFmpeg `stereotools` fallback) and dynamics compressor
- EBU R128 loudness normalization (`loudnorm`) with pre-flight headroom check

**Video**
- Anime4K v4.0.1 GLSL shader pipeline (upscaling, restoration, denoising presets)
- Per-file brightness, contrast, saturation, and gamma adjustments
- Hardware tone mapping and 10-bit HDR10/PQ output where supported
- Hardware and software decode paths with an automatic fallback ladder
- Screenshot capture and A-B clip export

**Library, Browser & Lyrics**
- SQLite FTS5 search over the embedded media catalog with background directory scanner and metadata enrichment
- Smart Collections rule builder, Batch Metadata Editor, and Library Integrity Scanner & Cleanup (missing-file discovery and relinking)
- Integrated file browser covering local folders and mounted remote shares
- Synchronized Lyrics Studio for `.lrc` and embedded lyrics with seek-on-click timeline tracking

**Network, Streaming & Casting**
- Network streaming and remote libraries: HTTP/HTTPS/HLS, SFTP, SMB, WebDAV, NFS, Jellyfin, and Plex with OS keyring credential storage
- Web video URL resolution via `yt-dlp` (with managed auto-resolution and guided install)
- Cast playback to **Chromecast** (mDNS + CASTV2 TLS) and **DLNA/UPnP** renderers, with a built-in HTTP range-streaming server (`LocalMediaCastServer`) for local files
- Optical disc (`dvd://` / `bd://`) and capture device discovery across Linux (V4L2), Windows (`dshow`), and macOS (`avfoundation`)

**Desktop integration (Linux, macOS & Windows)**
- **Linux:** MPRIS2 desktop/lock-screen controls, `org.kde.StatusNotifierItem` + `com.canonical.dbusmenu` tray menu, XDG paths & portals, Wayland app-id, D-Bus sleep/screensaver inhibition
- **macOS:** `MPNowPlayingInfoCenter` & `MPRemoteCommandCenter` media keys, native `NSStatusBar` tray menu, `caffeinate` sleep inhibition
- **Windows:** WinRT `SystemMediaTransportControls` (SMTC), `Shell_NotifyIconW` system tray menu, `SetThreadExecutionState` sleep inhibition
- Themes (`Obsidian`, `Dark`, `Amoled`, `Light`), custom accent colors, settings profiles, backup/restore, and built-in JSON config editor

**Engineering**
- Deterministic, pinned builds with reproducible checksums
- No telemetry; configuration and data stay on your machine
- CI: fmt / clippy / full test matrix / packaging verification / reproducibility check
- Security audit-ready: no network access by default beyond what you open

---

## Screenshots

> **Note:** Desktop screenshots of the current build have not been committed yet. When you capture a desktop screenshot, place it under `docs/screenshots/` and add it to this section.

Suggested placeholder (replace with real captures):

```markdown
![Muvrix playing a 4K HDR movie](docs/screenshots/player.png)
*Muvrix playing an HDR10 movie — 10-bit presentation with BT.2020 primaries.*
```

---

## Supported platforms

| Platform | Status | Notes |
|---|---|---|
| Linux — Wayland (`x86_64`) | **Primary, verified** | End-to-end HDR10/PQ, VA-API decode, MPRIS2, SNI + dbusmenu tray, Flatpak/DEB/RPM/AppImage live-tested |
| Linux — X11 (`x86_64`) | **Supported** | Same binary & engine path (Wayland fallback) |
| macOS (Apple Silicon `arm64`) | **Supported, CI-packaged** | Portable `.app` bundle (`Muvrix-0.1.3-macos-arm64.tar.gz`) with `NSStatusBar` tray, MediaPlayer controls, `caffeinate` |
| Windows 10/11 (`x86_64` MSVC) | **Supported, CI-packaged** | Portable archive (`muvrix-0.1.3-windows-x86_64.zip`) with `Shell_NotifyIconW` tray, WinRT SMTC, `SetThreadExecutionState` |

Linux Intel VA-API (with Wayland `wp_color_manager_v1` HDR) is hardware-verified in live sessions. macOS and Windows targets are compile-checked, clippy-checked, and packaged on GitHub Actions runners (`macos-15` and `windows-latest`), though not locally hardware-rendered yet.

---

## System requirements

- **Linux:** Kernel/Wayland ≥ 1.23 (or X11) with OpenGL ES 3 / Mesa/GPU driver (`wp_color_manager_v1` via Mutter ≥ 47 or KWin ≥ 6 for HDR10). Flatpak, DEB, RPM, and AppImage releases bundle libmpv 0.42.0 + FFmpeg + libplacebo privately.
- **macOS:** macOS 13+ on Apple Silicon (`arm64`; or Intel when built from source). Release `.tar.gz` bundles `Muvrix.app` with `libmpv` and its dylib closure.
- **Windows:** Windows 10/11 (64-bit x86-64). Release `.zip` bundles `muvrix.exe`, `libmpv-2.dll`, shaders, and runtime dependencies.
- **Memory & Disk:** 2 GB RAM minimum (4 GB+ recommended for 4K HDR); ~300 MB disk space.
- **Optional external tools:** `yt-dlp` for web video URL extraction (can be resolved or downloaded from Settings) and `ffmpeg` for zero-reencode stream copy trimming (falls back to in-process `libmpv` export if absent).

---

## Installation

### One-command install (Linux, macOS & Windows)

**Linux & macOS** (auto-detects macOS `.app` bundle or Linux Flatpak / `.deb` / `.rpm` / AppImage):

```sh
curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh
```

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.ps1 | iex
```

**Windows (`curl.exe` or Git Bash):**

```bat
curl.exe -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.ps1 -o install.ps1 && powershell -ExecutionPolicy Bypass -File install.ps1
```

Or in Git Bash / MSYS2:

```sh
curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh
```

All installers download from the latest GitHub Release and verify `SHA256SUMS` before installing. To explicitly choose your desired package format with `install.sh`:

```sh
# Debian / Ubuntu (.deb)
curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh -s -- --deb

# Fedora / RHEL (.rpm)
curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh -s -- --rpm

# Portable AppImage (any Linux x86-64)
curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh -s -- --appimage

# Flatpak bundle
curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh -s -- --flatpak

# macOS (.app bundle -> ~/Applications/Muvrix.app)
curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh -s -- --macos
```

See [`install.sh`](install.sh), [`install.ps1`](install.ps1), and [`docs/INSTALLATION.md`](docs/INSTALLATION.md) for the full options (`--uninstall`, `--dry-run`, `--system`, `--release`).

Muvrix user data (`~/.var/app/org.muvrix.Muvrix/`, `~/.config/muvrix/`, `~/Library/Application Support/muvrix/`, `%APPDATA%\muvrix`) is never touched by the installers.

### Flatpak (recommended)

```sh
curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh -s -- --flatpak
```

Or install the `.flatpak` bundle downloaded from [the releases page](https://github.com/RobinMillford/Muvrix/releases):

```sh
flatpak remote-add --if-not-exists --user flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user org.muvrix.Muvrix.flatpak
flatpak run org.muvrix.Muvrix
```

The Flatpak build is the reference distribution. It includes a private media runtime (libmpv 0.42.0 + FFmpeg + libplacebo), uses your Wayland graphics stack through `org.freedesktop.Platform.GL.default`, and uses your VA-API drivers through `org.freedesktop.Platform.VAAPI.Intel` or `org.freedesktop.Platform.GL.default`.

### DEB / RPM / AppImage

Download the latest release artifacts from [the releases page](https://github.com/RobinMillford/Muvrix/releases). Every artifact is verified against `SHA256SUMS` before installation. If you prefer to inspect the installer first:

```sh
curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh -o install.sh
less install.sh
sh install.sh
```

### macOS

```sh
curl -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.sh | sh
```

Or download `Muvrix-0.1.3-macos-arm64.tar.gz` from [the releases page](https://github.com/RobinMillford/Muvrix/releases), verify against `SHA256SUMS`, and drag `Muvrix.app` into `/Applications` or `~/Applications`.

### Windows

```powershell
irm https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.ps1 | iex
```

Or download `muvrix-0.1.3-windows-x86_64.zip` from [the releases page](https://github.com/RobinMillford/Muvrix/releases), verify its SHA-256 hash against `SHA256SUMS`, extract it, and run `muvrix.exe`. `install.ps1` installs into `%LOCALAPPDATA%\Programs\Muvrix`, adds a Start Menu shortcut, and updates user `PATH`.

### From source

```sh
git clone https://github.com/RobinMillford/Muvrix.git
cd Muvrix
./packaging/build_runtime_bundle.sh   # builds the private media runtime (pinned)
MPV_LIB_DIR="$PWD/target/runtime/lib" cargo build --release -p muvrix-ui
LD_LIBRARY_PATH="$PWD/target/runtime/lib" ./target/release/muvrix-ui "/path/to/movie.mkv"
```

See [docs/BUILDING.md](docs/BUILDING.md) for the full build matrix.

---

## Hardware acceleration

Muvrix uses Intel VA-API for hardware HEVC Main10 decode, including P010 10-bit surfaces.

- **Driver:** Intel iHD for Intel Iris Xe and later; i965 for older Intel GPUs.
- **Decode:** HEVC (Main10), VP9, AV1 (when the driver exposes it).
- **Fallback ladder:** if VA-API cannot initialise, Muvrix falls back to `vaapi-copy` (decoded frames copied to CPU-accessible memory), then to software decoding. You can force a mode with `MUVRIX_TEST_HWDEC` for diagnostics.
- **Verification:** set `MUVRIX_MPV_LOG=warn` and look for `Decoder observed: ... hwdec='vaapi' ... path=HwDirect` (or `HwCopyBack` / `HwSoftwareFallback`). `Decoder state unknown` means neither was observed.
- **Flatpak:** VA-API works through the freedesktop GL/VAAPI extensions — the Intel iHD driver (`/usr/lib/x86_64-linux-gnu/dri/intel-vaapi-driver/iHD_drv_video.so`) is provided by `org.freedesktop.Platform.VAAPI.Intel`, which must be installed (usually pulled in automatically).

Hardware decode is the only qualified path today: NVIDIA or AMD drivers will work with Mesa's `vaapi` drivers, but have not been runtime-verified.

---

## HDR playback

Muvrix's HDR pipeline is transport-verbatim: source HDR10 (PQ) video is decoded with its original transfer function intact, presented to a 10-bit surface, and handed to the compositor under a PQ/BT.2020 image description — no tone-mapping, no clamping.

Requirements on the display stack:
- a 10-bit capable framebuffer (Muvrix probes for one and refuses 8-bit PQ output)
- a compositor advertising `wp_color_manager_v1` with PQ and BT.2020 features (Mutter ≥ 47/49 / KWin ≥ 6)
- `wp_presentation` feedback so frame acknowledgement stays in order

If the compositor refuses or doesn't advertise a PQ/BT.2020 description, Muvrix falls back to SDR with a clearly logged reason (`HDR refused: ...`). HDR and SDR paths are explicit; you never get silently degraded color.

> **Note:** HDR was developed and smoke-tested against Mutter on Iris Xe. Other compositors and GPUs will likely work but are not runtime-qualified; treat them as experimental.

---

## Supported media formats

Container and codec support is inherited from the pinned mpv/FFmpeg engine. In practice, every common open format plays:

- **Containers:** MKV, MP4, WebM, MOV, AVI, TS, OGG, FLAC, M4A
- **Video:** HEVC (Main10 HDR10, SDR), VP9, AV1, H.264/AVC, MPEG-2, Theora
- **Audio:** FLAC, AAC, MP3, Opus, Vorbis, DTS(-HD MA), TrueHD, AC-3, ALAC
- **10-bit content:** HEVC Main10 (P010) decodes and presents as 10-bit where the surface allows

Subtitle tracks (SRT, ASS/SSA, VTT, PGS/SUB) are supported; external `.srt/.ass/.vtt` loading works from the player UI.

---

## Keyboard shortcuts

| Key | Action | Key | Action |
|---|---|---|---|
| `Space` / `K` | Play / Pause | `M` | Toggle mute |
| `←` / `→` | Seek −5 s / +5 s | `[` / `]` | Speed down / up |
| `↑` / `↓` | Volume up / down | `F` | Toggle fullscreen |
| `Esc` | Exit fullscreen | `F1` | Keyboard shortcuts modal |
| `Enter` | Play / Pause | `,` / `.` | Frame step (where supported) |
| `O` | Open file | `L` | Toggle loop A/B |
| `I` | Toggle media info | `B` | Add bookmark |

The authoritative list lives in the in-app shortcuts modal (`F1`).

---

## Configuration

Muvrix stores user configuration and its SQLite database in platform-native locations:
- **Linux (native):** `~/.config/muvrix/` and `~/.local/share/muvrix/`
- **Linux (Flatpak):** `~/.var/app/org.muvrix.Muvrix/config/muvrix/`
- **macOS:** `~/Library/Application Support/muvrix/`
- **Windows:** `%APPDATA%\muvrix\`

Notable keys in `settings.json`:

| Key | Default | Notes |
|---|---|---|
| `video_adjustments.brightness` / `contrast` / `saturation` / `gamma` | 0 | Per-file image adjustments |
| `equalizer.bands[]` | Flat | 10-band graphic EQ |
| `theme_mode` | `Obsidian` | `Obsidian`, `Dark`, `Amoled`, `Light` |
| `accent_color` | `Lime` | `Lime`, `Blue`, `Purple`, `Teal`, `Green`, `Orange`, `Red` |

Delete `~/.config/muvrix/settings.json` to reset. All data stays on your machine — nothing is uploaded anywhere.

---

## Troubleshooting

**"Hardware decoding unavailable: ..." in the log.** Your VA-API driver could not initialise. Run `vainfo` (host) or check inside the Flatpak (`org.freedesktop.Platform.VAAPI.Intel` must be installed). Muvrix falls back to `vaapi-copy` then to software decoding automatically; the log line tells you exactly which path was selected and why.

**"HDR refused: ..." in the log.** Your compositor did not advertise `wp_color_manager_v1` with PQ/BT.2020 features, or the EGL surface probe found only 8-bit. Check that your Wayland compositor is Mutter ≥ 47 or KWin ≥ 6 and that the display is HDR-capable. Muvrix will fall back to SDR tone-mapping.

**No sound / wrong device.** Check `pavucontrol` or `wpctl status`; the Flatpak uses PulseAudio socket.

**Stuttery playback of very large files.** This was a bug in early builds (per-paint engine round trips stalled the render loop ~5×). Fixed: the render path performs zero synchronous engine round trips. If you still see stutter, enable `MUVRIX_MPV_LOG=v` and attach the log to an issue.

**The window appears but no video renders (black screen).** Check `MUVRIX_MPV_LOG=warn` for the `Decoder observed:` line. If missing, the engine may have failed to hand the render context a GLX/GLES surface — try `MUVRIX_NO_HDR=1` (SDR path) to isolate the HDR description.

Attach the telemetry CSV (`MUVRIX_RUNNER_TELEMETRY=/tmp/run.csv ...`) to any performance-related issue.

---

## Architecture

Muvrix is a four-crate Cargo workspace:

```
crates/
├── libmpv-sys    Raw FFI to a pinned upstream libmpv 0.42.0 (client API 2.6).
├── muvrix-core   Cross-platform paths, SQLite catalog, network streaming, lyrics.
├── muvrix-player Safe playback controller over libmpv-sys. Owns the engine.
└── muvrix-ui     Native presentation: winit runner, EGL surface, egui UI.
```

Engine is a **pinned upstream libmpv 0.42.0**, built from source at package time — never downloaded at runtime. The presentation path is direct: EGL → GL FBO → compositor, no intermediate windowing abstraction, with HDR10/PQ output where the compositor supports it.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the full design.

---

## Development

```sh
git clone https://github.com/RobinMillford/Muvrix.git
cd Muvrix
./packaging/build_runtime_bundle.sh   # pinned libmpv 0.42.0, one-time
MPV_LIB_DIR="$PWD/target/runtime/lib" cargo build
LD_LIBRARY_PATH="$PWD/target/runtime/lib" cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

On first build, the runtime bundle script downloads pinned sources (libmpv 0.42.0, libplacebo 7.387.0, FFmpeg 6.1) and verifies their checksums. Subsequent builds reuse `target/runtime/`.

---

## Testing

```sh
cargo test --workspace --all-targets
```

Test coverage spans the workspace (currently ~310 tests), including an embedded Wayland headless smoke test and a genuine 4-format packaging verification suite (`cargo test -p muvrix-ui --test e8_container_packaging_test` / `--test e9_release_readiness_test`). Tests that require a compositor or container engine skip gracefully when unavailable.

---

## Packaging and releases

Every release is built from the exact tag via `.github/workflows/packaging.yml` across clean Ubuntu 24.04, macOS (`macos-15`), and Windows (`windows-latest`) runners:

- **Linux:** Flatpak (`org.muvrix.Muvrix.flatpak` + `.flatpakref`), DEB (`muvrix_0.1.3_amd64.deb`), RPM (`muvrix-0.1.3-1.x86_64.rpm`), and AppImage (`Muvrix-0.1.3-x86_64.AppImage`), built with the pinned private runtime and live-install tested in headless Weston/containers
- **macOS:** `Muvrix-0.1.3-macos-arm64.tar.gz` (`Muvrix.app` bundle with Homebrew `libmpv` dylib closure)
- **Windows:** `muvrix-0.1.3-windows-x86_64.zip` (portable MSVC binary + `libmpv-2.dll` + shaders)
- **Supply chain:** Combined `SHA256SUMS`, CycloneDX SBOM (`docs/release/sbom.cdx.json`), and dependency license inventory (`docs/release/licenses.md`)

Release signing is wired in when a GPG key is available (`MUVRIX_SIGNING_KEY_FILE`); otherwise it records `SIGNING_STATUS: PENDING`. See [docs/RELEASING.md](docs/RELEASING.md) for the full release procedure.

---

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). In short:

- `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings` must pass.
- Tests must pass (`cargo test --workspace --all-targets`).
- Keep changes small and focused; prefer one logical change per PR.
- Follow conventional commit messages (`feat:`, `fix:`, `docs:`, `build:`, `test:`).
- Do not merge failing CI.

---

## Security

See [SECURITY.md](SECURITY.md) for supported versions and how to report vulnerabilities privately. Do not file public issues for security-relevant bugs.

---

## License

[LGPL-2.1-or-later](LICENSE), same license as the upstream libmpv engine Muvrix ships with. All third-party dependencies retain their own licenses; see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

---

## Acknowledgements

Muvrix builds on excellent open-source work:

- [mpv](https://mpv.io/) — the playback engine and libmpv API.
- [libplacebo](https://github.com/haasn/libplacebo) — GPU shader compilation used by mpv.
- [FFmpeg](https://ffmpeg.org/) — demuxing and decoding.
- [egui](https://github.com/emilk/egui) — immediate-mode UI.
- [winit](https://github.com/rust-windowing/winit) — windowing.
- [Mesa](https://mesa3d.org/), Intel iHD — VA-API hardware decode.
- [SQLite](https://sqlite.org/) — the embedded catalog.
