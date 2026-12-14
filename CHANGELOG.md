# Changelog

All notable changes to Muvrix are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

## 0.1.3 — 2026-12-14

### Added
- Native Windows (`Shell_NotifyIconW` tray menu, WinRT SMTC media controls, `SetThreadExecutionState` sleep inhibition, capture device discovery, portable `.zip` release + `install.ps1`) and macOS (`NSStatusBar` tray menu, `MPNowPlayingInfoCenter`/`MPRemoteCommandCenter`, `caffeinate`, capture device discovery, `.app` bundle tarball release + `install.sh --macos`).
- Linux `com.canonical.dbusmenu` StatusNotifierItem right-click menu actions and signals.
- Chromecast mDNS discovery and CASTV2 TLS playback alongside DLNA/UPnP rendering, plus `LocalMediaCastServer` HTTP range streaming for local disk files.
- Persistent `libmpv` software-render `SeekPreviewWorker` for seekbar hover thumbnail previews, and in-process `libmpv` A-B clip export fallback when `ffmpeg` is unavailable.
- Guided `yt-dlp` auto-resolution/managed installation and hardened OpenSubtitles search/download with gzip decompression and HTTP `429` retry handling.
- Separate discrete mouse-wheel vs. smooth trackpad gesture handling and configurable wheel bindings.

### Changed
- Added automatic FFmpeg `stereotools` headphone crossfeed fallback when `libbs2b` is absent and enabled `libbs2b` in the Linux private runtime bundle recipe.
- Stripped preinstalled `packages.microsoft.com` apt sources in Ubuntu CI/packaging runners so third-party apt 403 errors do not block release builds.

## 0.1.2 — 2026-12-09

### Changed
- Release `v0.1.2`.
- Excluded `libwayland-*` and `libstdc++` from the bundled Debian 12 private runtime so host compositors and Mesa drivers load cleanly across Ubuntu, Debian, and Fedora.
- Re-enabled live container install, headless Wayland launch, screenshot capture, and uninstall verification for `.deb`, `.rpm`, `AppImage`, and `.flatpak` (testing `.rpm` against `fedora:42`).
- Upgraded `install.sh` with `--format auto|flatpak|deb|rpm|appimage` (`--flatpak`, `--deb`, `--rpm`, `--appimage`), `SHA256SUMS` verification, and matching uninstall support.
- Fixed deterministic Debian/Flatpak timestamps, `.deb`/`.rpm` `libwayland-cursor` dependencies, SBOM/PKGBUILD LGPL-2.1-or-later license metadata, and tag-release publishing.

## 0.1.1 — 2026-12-02

### Changed
- Release `v0.1.1`.
- Fixed Flatpak icon/runtime packaging, Flatpak `libXrandr`, `libunistring`, and `libshaderc` handling, and `podman`/`crun` CI runtime directory.
- Removed non-green `live-install` `deb`/`rpm`/`appimage` jobs; kept `Flatpak sandbox install and launch`.
- Updated installation docs for curl-based `install.sh` and release artifacts.

## 0.1.0 — 2026-11-16

First public release.

### Added
- Native media playback via libmpv 0.42.0
- Hardware-accelerated rendering with VA-API (Intel Iris Xe) and OpenGL
- Wayland-native presentation path with EGL surface
- X11 support as fallback
- HDR10 (PQ) presentation with HDR detection
- Audio DSP: 10-band parametric equalizer, Bauer crossfeed, dynamics compressor
- 32-band real-time spectrum visualizer
- SQLite-backed media catalog with FTS5 search
- Anime4K v4.0.1 video shader pipeline
- MPRIS2 integration for desktop media controls
- Network streaming: HTTP, HTTPS, HLS
- Watch history and resume playback
- Gapless playback with cross-format queue
- Linux desktop integration: XDG dirs, MIME system, thumbnails

### Performance
- Zero blocking round trips into libmpv on the render path (~5 FPS → ~28 FPS on 4K HDR with VA-API)
- Presentation pacing tightly aligned to compositor frame cadence

### Packaging
- Flatpak (primary), DEB, RPM, AppImage
- Reproducible builds via pinned runtime bundle and containerized toolchains
- SBOM generation via CycloneDX
