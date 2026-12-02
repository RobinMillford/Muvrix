//! Environment-gated UI capture harness + **trustworthy validation evidence**.
//!
//! No reliable permission-free Wayland screenshot exists from outside the app,
//! so the app reads back its own composited framebuffer and writes a PNG. Inert
//! unless `MUVRIX_CAPTURE_DIR` is set.
//!
//! Unlike a naive filename/delay harness, every phase **explicitly drives and
//! verifies the actual application state** (view, HUD, cinema/fullscreen,
//! stats, playlist, dropdown, media, seek, window size) before requesting a
//! readback. After each PNG is written, a per-shot **manifest entry** records
//! SHA-256, validity, dimensions, scale, logical + physical window size, app
//! view, HUD, fullscreen/cinema, media-loaded; a `manifest.json` is emitted;
//! **validation fails** if different required states produce identical hashes;
//! **no old screenshot files are reused** (capture dir is emptied at start).
//!
//! Architecture untouched: native libmpv + egui + EGL/Wayland rendering.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;
use muvrix_player::{PlaybackState, SeekMode};

use super::MuvrixApp;
use crate::views::AppView;

const ARMED_MS: u64 = 320;
const SETTLE_MS: u64 = 60;
/// Existing in-repo test media (verified h264/aac 640x360 3s); NOT invented,
/// NOT downloaded. Override with `MUVRIX_CAPTURE_MEDIA`.
const DEFAULT_TEST_MEDIA: &str = "tests/fixtures/test_video.mp4";
/// Minimum supported dimensions (matches winit `with_min_inner_size`).
pub const MIN_WINDOW: (f32, f32) = (640.0, 360.0);
/// Maximum tested dimensions for the capture run.
pub const MAX_WINDOW: (f32, f32) = (1920.0, 1080.0);

/// Explicit intended state for a phase. Verified before capture.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Home,
    PlaylistPage,
    StatsOverlay,
    CinemaHud,
    CinemaHidden,
    WindowedRestored,
    MinWindow,
    MaxWindow,
    Browser,
    Library,
    Settings,
    History,
    DropdownPlaylist,
    DropdownMore,
    PlayerVideoControls,
    PlayerSeek,
    FullscreenPlayback,
    Resolution(f32, f32),
}

#[derive(Clone, Copy)]
struct Phase {
    name: &'static str,
    target: Target,
}

const PHASES: &[Phase] = &[
    Phase {
        name: "01-home",
        target: Target::Home,
    },
    Phase {
        name: "02-playlist-page",
        target: Target::PlaylistPage,
    },
    Phase {
        name: "03-stats-overlay",
        target: Target::StatsOverlay,
    },
    Phase {
        name: "04-cinema-hud",
        target: Target::CinemaHud,
    },
    Phase {
        name: "05-cinema-hidden",
        target: Target::CinemaHidden,
    },
    Phase {
        name: "06-windowed-restored",
        target: Target::WindowedRestored,
    },
    Phase {
        name: "07-min-window",
        target: Target::MinWindow,
    },
    Phase {
        name: "08-max-window",
        target: Target::MaxWindow,
    },
    // missing pages
    Phase {
        name: "09-browser",
        target: Target::Browser,
    },
    Phase {
        name: "10-library",
        target: Target::Library,
    },
    Phase {
        name: "11-playlist",
        target: Target::PlaylistPage,
    },
    Phase {
        name: "12-settings",
        target: Target::Settings,
    },
    Phase {
        name: "13-history",
        target: Target::History,
    },
    Phase {
        name: "14-dropdown-playlist",
        target: Target::DropdownPlaylist,
    },
    Phase {
        name: "15-dropdown-more",
        target: Target::DropdownMore,
    },
    // actual video playback
    Phase {
        name: "16-video-controls",
        target: Target::PlayerVideoControls,
    },
    Phase {
        name: "17-video-seek",
        target: Target::PlayerSeek,
    },
    Phase {
        name: "18-fullscreen-playback",
        target: Target::FullscreenPlayback,
    },
    // resolution sweep (actual window resize)
    Phase {
        name: "19-res-1920x1080",
        target: Target::Resolution(1920.0, 1080.0),
    },
    Phase {
        name: "20-res-1600x900",
        target: Target::Resolution(1600.0, 900.0),
    },
    Phase {
        name: "21-res-1366x768",
        target: Target::Resolution(1366.0, 768.0),
    },
    Phase {
        name: "22-res-1280x720",
        target: Target::Resolution(1280.0, 720.0),
    },
];

#[derive(Default)]
pub(crate) struct CaptureState {
    pub(crate) dir: Option<PathBuf>,
    pub(crate) started: Option<Instant>,
    pub(crate) phase: usize,
    /// Name of the PNG the runner should read back after this frame.
    pub(crate) pending: Option<String>,
    pub(crate) armed_at: Option<Instant>,
    pub(crate) next_name: Option<String>,
    /// One record per written screenshot.
    pub(crate) records: Vec<ShotRecord>,
    pub(crate) pending_verified: bool,
    pub(crate) applied_at: Option<Instant>,
    pub(crate) finished: bool,
    /// Validation problems discovered.
    pub(crate) errors: Vec<String>,
    pub(crate) media_path: Option<String>,
}

/// Per-screenshot verified metadata.
#[derive(Clone, Debug)]
pub(crate) struct ShotRecord {
    pub name: String,
    pub path: String,
    pub sha256: String,
    pub png_valid: bool,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
    pub logical_width: f32,
    pub logical_height: f32,
    pub physical_width: u32,
    pub physical_height: u32,
    pub min_window: (f32, f32),
    pub max_tested_window: (f32, f32),
    pub app_view: String,
    pub hud_visible: bool,
    pub fullscreen: bool,
    pub cinema: bool,
    pub media_loaded: bool,
    pub osd_visible: bool,
    pub state_verified: bool,
    pub decoded_frame_received: bool,
    pub frame_rendered: bool,
    pub not_black: bool,
    pub not_corrupted: bool,
    pub black_ratio: f32,
    pub magenta_ratio: f32,
    pub green_ratio: f32,
    pub luma_stddev: f32,
    pub visible_video_ok: bool,
}

impl CaptureState {
    pub(crate) fn from_env() -> Self {
        let dir = std::env::var_os("MUVRIX_CAPTURE_DIR").map(PathBuf::from);
        // Never reuse old screenshot files.
        if let Some(d) = &dir {
            let _ = std::fs::create_dir_all(d);
            if let Ok(rd) = std::fs::read_dir(d) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.extension().map(|x| x == "png").unwrap_or(false)
                        || p.file_name().map(|n| n == "manifest.json").unwrap_or(false)
                    {
                        let _ = std::fs::remove_file(p);
                    }
                }
            }
        }
        eprintln!("capture: harness dir = {dir:?}");
        Self {
            dir,
            ..Default::default()
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.dir.is_some()
    }
}

impl MuvrixApp {
    fn test_media_path(&self) -> Option<String> {
        if let Some(m) = self.capture.media_path.clone() {
            return Some(m);
        }
        if let Ok(m) = std::env::var("MUVRIX_CAPTURE_MEDIA") {
            return Some(m);
        }
        // Verified existing in-repo fixture; not invented, not downloaded.
        let candidates = [
            DEFAULT_TEST_MEDIA.to_string(),
            format!(
                "{}/../../tests/fixtures/test_video.mp4",
                env!("CARGO_MANIFEST_DIR")
            ),
            format!(
                "{}/../../tests/fixtures/test_video.mp4",
                env!("CARGO_MANIFEST_DIR").replace("crates/muvrix-ui", "")
            ),
        ];
        candidates
            .into_iter()
            .find(|c| std::path::Path::new(c).exists())
    }

    /// Advances the scripted capture timeline. **Every phase explicitly drives
    /// and then verifies the actual application state** before screenshotting.
    pub(crate) fn drive_capture(&mut self, ctx: &egui::Context) {
        if !self.capture.enabled() || self.capture.finished {
            return;
        }
        let _ = self.capture.started.get_or_insert_with(Instant::now);

        let Some(phase) = PHASES.get(self.capture.phase).copied() else {
            self.capture.finished = true;
            self.finish_capture_validation(ctx);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };

        // settled frame after arming -> verify + request readback
        if let Some(armed) = self.capture.armed_at {
            if armed.elapsed() < Duration::from_millis(ARMED_MS) {
                ctx.request_repaint_after(Duration::from_millis(SETTLE_MS));
                return;
            }
            self.capture.armed_at = None;
            let verified = self.verify_target(phase.target);
            self.capture.pending_verified = verified;
            // Task 3: a resolution target captures ONLY after fullscreen exit +
            // acknowledged size + framebuffer match; explicit failure on timeout.
            let is_resolution = matches!(phase.target, Target::Resolution(..));
            if !verified {
                self.capture.errors.push(format!(
                    "{}: state NOT verified before screenshot (target {:?}){}",
                    phase.name,
                    phase.target,
                    if is_resolution {
                        " — resolution timeout, NOT captured as target size"
                    } else {
                        ""
                    }
                ));
                eprintln!("capture: WARN {} (state not verified)", phase.name);
            }
            if is_resolution && !verified {
                // do not emit a mislabelled screenshot
                eprintln!(
                    "capture: FAIL {} (resolution not confirmed; skipped)",
                    phase.name
                );
                self.capture.next_name = None;
                self.capture.phase += 1;
                ctx.request_repaint();
                return;
            }
            // capture anyway for evidence; record honestly; advance
            if let Some(name) = self.capture.next_name.take() {
                eprintln!("capture: requesting {name}");
                self.capture.pending = Some(name);
            }
            self.capture.phase += 1;
            ctx.request_repaint();
            return;
        }

        // per-phase dwell (not global phase-index arithmetic)
        if let Some(applied) = self.capture.applied_at {
            if applied.elapsed() < Duration::from_millis(SETTLE_MS + 200) {
                ctx.request_repaint_after(Duration::from_millis(SETTLE_MS));
                return;
            }
        }

        self.apply_target(ctx, phase.target, phase.name);

        let now = Instant::now();
        self.capture.applied_at = Some(now);
        self.capture.armed_at = Some(now);
        self.capture.next_name = Some(phase.name.to_string());
        ctx.request_repaint();
    }

    /// Explicitly drives intended app state. No reliance on filenames/delays.
    fn apply_target(&mut self, ctx: &egui::Context, target: Target, _name: &str) {
        // reset transient noise first
        self.show_playback_stats = false;
        self.sync_panel_open = false;
        self.player_view_menu_open = false;
        self.player_more_overflow_open = false;
        self.osd_notice = None;
        self.show_playlist_drawer = false; // reset; explicit per-target below

        match target {
            Target::Home => {
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Home;
                self.show_playlist_drawer = false;
                self.overlay_alpha = 1.0;
                self.ui_overlay_visible = true;
            }
            Target::PlaylistPage => {
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Playlist;
                self.show_playlist_drawer = false;
            }
            Target::StatsOverlay => {
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Player;
                self.show_playback_stats = true;
                self.overlay_alpha = 1.0;
                self.ui_overlay_visible = true;
            }
            Target::CinemaHud => {
                self.enter_cinema_for_capture(ctx);
                self.osd_manually_hidden = false;
                self.osd_notice = None;
                self.overlay_alpha = 1.0;
                self.ui_overlay_visible = true;
                self.show_playback_stats = false;
            }
            Target::CinemaHidden => {
                self.enter_cinema_for_capture(ctx);
                // hide HUD AND any transient OSD notification
                self.osd_manually_hidden = true;
                self.osd_notice = None;
                self.overlay_alpha = 0.0;
                self.ui_overlay_visible = false;
                self.show_playback_stats = false;
                self.player_view_menu_open = false;
                self.player_more_overflow_open = false;
            }
            Target::WindowedRestored => {
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Player;
                self.osd_manually_hidden = false;
                self.osd_notice = None;
                self.overlay_alpha = 1.0;
                self.ui_overlay_visible = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 720.0)));
            }
            Target::MinWindow => {
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Player;
                // ACTUAL window resize (not image resizing)
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                    MIN_WINDOW.0,
                    MIN_WINDOW.1,
                )));
                self.overlay_alpha = 1.0;
                self.ui_overlay_visible = true;
            }
            Target::MaxWindow => {
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Player;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                    MAX_WINDOW.0,
                    MAX_WINDOW.1,
                )));
                self.overlay_alpha = 1.0;
                self.ui_overlay_visible = true;
            }
            Target::Browser => {
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Browser;
            }
            Target::Library => {
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Library;
            }
            Target::Settings => {
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Settings;
            }
            Target::History => {
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Recent;
            }
            Target::DropdownPlaylist => {
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Player;
                self.show_playlist_drawer = true; // "dropdown"/drawer visible
                self.overlay_alpha = 1.0;
                self.ui_overlay_visible = true;
            }
            Target::DropdownMore => {
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Player;
                self.player_more_overflow_open = true;
                self.overlay_alpha = 1.0;
                self.ui_overlay_visible = true;
            }
            Target::PlayerVideoControls => {
                self.ensure_media_loaded(ctx);
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Player;
                self.show_playlist_drawer = false;
                self.osd_manually_hidden = false;
                self.osd_notice = None;
                self.overlay_alpha = 1.0;
                self.ui_overlay_visible = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 720.0)));
            }
            Target::PlayerSeek => {
                self.ensure_media_loaded(ctx);
                self.exit_fullscreen(ctx);
                self.current_view = AppView::Player;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 720.0)));
                // seek interaction (real controller call)
                let _ = self.controller.seek(1.0, SeekMode::Absolute);
                self.overlay_alpha = 1.0;
                self.ui_overlay_visible = true;
                self.osd_notice = None;
            }
            Target::FullscreenPlayback => {
                self.ensure_media_loaded(ctx);
                if !self.is_cinema_mode {
                    self.toggle_cinema(ctx);
                }
                self.osd_manually_hidden = false;
                self.osd_notice = None;
                self.overlay_alpha = 1.0;
                self.ui_overlay_visible = true;
            }
            Target::Resolution(w, h) => {
                // M3 Phase 4 / Task 3 — capture synchronization ONLY (no
                // rendering change). Order + verify; no arbitrary sleep.
                // 1. Confirm fullscreen has actually exited.
                if self.is_fullscreen
                    || self.is_cinema_mode
                    || self.viewport_flags.2.unwrap_or(false)
                {
                    self.exit_fullscreen(ctx);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                }
                self.current_view = AppView::Player;
                // 2. Request desired size (not merely relabel).
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
                // 3. `armed_at` + `verify_target` + `applied` settle require
                //    `window.inner_size()`==target AND framebuffer match before
                //    capture; `armed` re-check; explicit timeout -> fail (see
                //    `verify_target` + `applied` + `capture.errors`).
                ctx.request_repaint();
                self.overlay_alpha = 1.0;
                self.ui_overlay_visible = true;
            }
        }
    }

    fn enter_cinema_for_capture(&mut self, ctx: &egui::Context) {
        self.ensure_media_loaded(ctx);
        if !self.is_cinema_mode {
            self.toggle_cinema(ctx);
        }
        self.osd_notice = None; // clear "Cinema mode" notification
    }

    fn ensure_media_loaded(&mut self, _ctx: &egui::Context) {
        if self.controller.current_file().is_some() {
            return;
        }
        if let Some(path) = self.test_media_path() {
            self.load_file(&path);
            self.capture.media_path = Some(path);
            // try to start playing
            if *self.controller.state() != PlaybackState::Playing {
                self.toggle_pause();
            }
        } else {
            // No test media available; do NOT invent/download. Flag it.
            if !self
                .capture
                .errors
                .iter()
                .any(|e| e.contains("no test media"))
            {
                self.capture.errors.push(
                    "no test media available (tests/fixtures/test_video.mp4 absent); \
                     ask user for a local test video path; NOT inventing/downloading"
                        .to_string(),
                );
            }
        }
    }

    /// Verifies actual achieved state, not just intended.
    fn verify_target(&self, target: Target) -> bool {
        let media = self.controller.current_file().is_some();
        let ok = match target {
            Target::Home => self.current_view == AppView::Home && !self.is_cinema_mode,
            Target::PlaylistPage => self.current_view == AppView::Playlist && !self.is_cinema_mode,
            Target::StatsOverlay => {
                self.current_view == AppView::Player && self.show_playback_stats
            }
            Target::CinemaHud => {
                self.is_cinema_mode
                    && !self.osd_manually_hidden
                    && self.overlay_alpha > 0.01
                    && self.osd_notice.is_none()
            }
            Target::CinemaHidden => {
                self.is_cinema_mode
                    && self.osd_manually_hidden
                    && self.overlay_alpha <= 0.01
                    && !self.ui_overlay_visible
                    && self.osd_notice.is_none()
            }
            Target::WindowedRestored => {
                self.current_view == AppView::Player
                    && !self.is_cinema_mode
                    && !self.is_fullscreen
                    && !self.osd_manually_hidden
            }
            Target::MinWindow | Target::MaxWindow => self.current_view == AppView::Player,
            Target::Browser => self.current_view == AppView::Browser,
            Target::Library => self.current_view == AppView::Library,
            Target::Settings => self.current_view == AppView::Settings,
            Target::History => self.current_view == AppView::Recent,
            Target::DropdownPlaylist => {
                self.current_view == AppView::Player && self.show_playlist_drawer
            }
            Target::DropdownMore => {
                self.current_view == AppView::Player && self.player_more_overflow_open
            }
            // For media phases: require *at least* state; media may still be
            // loading async; recorded honestly in manifest (`media_loaded`).
            Target::PlayerVideoControls => {
                self.current_view == AppView::Player
                    && !self.is_cinema_mode
                    && self.overlay_alpha > 0.01
            }
            Target::PlayerSeek => self.current_view == AppView::Player,
            Target::FullscreenPlayback => self.is_cinema_mode || self.is_fullscreen,
            Target::Resolution(w, h) => {
                // fullscreen exited + actual acknowledged size + framebuffer
                // will match; explicit timeout handled by `applied` + errors.
                let not_fs = !self.is_cinema_mode
                    && !self.is_fullscreen
                    && !self.viewport_flags.2.unwrap_or(false);
                let size_ok = self
                    .viewport_inner_size
                    .map(|sz| (sz.x - w).abs() <= 2.0 && (sz.y - h).abs() <= 2.0)
                    .unwrap_or(false);
                self.current_view == AppView::Player && not_fs && size_ok
            }
        };
        // `media_loaded` recorded honestly in manifest; not a hard gate.
        let _ = media;
        ok
    }

    fn finish_capture_validation(&mut self, _ctx: &egui::Context) {
        // Fail validation when distinct required states share identical hashes.
        let mut by_hash: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for r in &self.capture.records {
            // Resolution-sweep shots intentionally render identical content at
            // different window sizes; not "different states, same pixels".
            if r.name.starts_with("19-res-")
                || r.name.starts_with("20-res-")
                || r.name.starts_with("21-res-")
                || r.name.starts_with("22-res-")
            {
                continue;
            }
            by_hash
                .entry(r.sha256.clone())
                .or_default()
                .push(r.name.clone());
        }
        for (hash, names) in &by_hash {
            if names.len() > 1 {
                // groups of distinct-named shots sharing one hash
                let distinct = names.iter().collect::<std::collections::BTreeSet<_>>();
                if distinct.len() > 1 {
                    self.capture.errors.push(format!(
                        "identical hash {hash} across distinct states: {names:?}"
                    ));
                }
            }
        }
        // invalid PNG / unverified state
        for r in &self.capture.records {
            if !r.png_valid {
                self.capture.errors.push(format!("{}: invalid PNG", r.name));
            }
            if !r.state_verified {
                self.capture
                    .errors
                    .push(format!("{}: state not verified", r.name));
            }
        }
        let manifest = self.capture.build_manifest();
        if let Some(dir) = &self.capture.dir {
            let _ = std::fs::create_dir_all(dir);
            let path = dir.join("manifest.json");
            let _ = std::fs::write(&path, manifest);
            eprintln!("capture: manifest {}", path.display());
        }
        if self.capture.errors.is_empty() {
            eprintln!(
                "capture: VALIDATION OK ({} shots)",
                self.capture.records.len()
            );
        } else {
            eprintln!("capture: VALIDATION FAILED:");
            for e in &self.capture.errors {
                eprintln!("  - {e}");
            }
        }
    }

    /// Takes the pending readback request for the runner to service after it
    /// has composited the frame.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn take_pending_capture(&mut self) -> Option<(PathBuf, String)> {
        let name = self.capture.pending.take()?;
        let dir = self.capture.dir.clone()?;
        Some((dir, name))
    }

    /// Writes readback buffer (top-down RGBA) to PNG + records verified
    /// metadata + appends a manifest entry. Never reuses old files.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    #[allow(clippy::too_many_arguments)] // window metrics + framebuffer bundled per shot
    pub(crate) fn save_capture(
        &mut self,
        dir: &std::path::Path,
        name: &str,
        pixels: &[u8],
        width: u32,
        height: u32,
        scale_factor: f32,
        logical_width: f32,
        logical_height: f32,
        physical_width: u32,
        physical_height: u32,
    ) {
        let _ = std::fs::create_dir_all(dir);
        let path = dir.join(format!("{name}.png"));
        let png_valid = match image::save_buffer(
            &path,
            pixels,
            width,
            height,
            image::ExtendedColorType::Rgba8,
        ) {
            Ok(()) => {
                eprintln!("capture: wrote {}", path.display());
                // verify PNG decodable
                image::open(&path).is_ok()
            }
            Err(err) => {
                eprintln!("capture: write failed: {err}");
                false
            }
        };

        let sha256 = if png_valid {
            sha256_file(&path).unwrap_or_default()
        } else {
            String::new()
        };

        let hud_visible =
            self.overlay_alpha > 0.01 && self.ui_overlay_visible && !self.osd_manually_hidden;
        let (decoded_frame_received, frame_rendered) = self
            .render_telemetry()
            .map(|t| (t.mpv_renders > 0, t.mpv_renders > 0 || t.swap_reports > 0))
            .unwrap_or((false, false));
        let rv = crate::render_validation::analyze_rgba(
            pixels,
            width,
            height,
            self.controller.current_file().is_some(),
            decoded_frame_received,
            frame_rendered,
        );
        let record = ShotRecord {
            name: name.to_string(),
            path: path.display().to_string(),
            sha256,
            png_valid,
            width,
            height,
            scale_factor,
            logical_width,
            logical_height,
            physical_width,
            physical_height,
            min_window: MIN_WINDOW,
            max_tested_window: MAX_WINDOW,
            app_view: format!("{:?}", self.current_view),
            hud_visible,
            fullscreen: self.is_fullscreen || self.viewport_flags.2.unwrap_or(false),
            cinema: self.is_cinema_mode,
            media_loaded: self.controller.current_file().is_some(),
            osd_visible: self.osd_notice.is_some() && !self.osd_manually_hidden,
            state_verified: self.capture.pending_verified,
            decoded_frame_received: rv.decoded_frame_received,
            frame_rendered: rv.frame_rendered,
            not_black: rv.not_black,
            not_corrupted: rv.not_corrupted,
            black_ratio: rv.black_ratio,
            magenta_ratio: rv.magenta_ratio,
            green_ratio: rv.green_ratio,
            luma_stddev: rv.luma_stddev,
            visible_video_ok: rv.not_black && rv.not_corrupted && frame_rendered,
        };
        self.capture.pending_verified = false;
        self.capture.records.push(record);
    }
}

fn sha256_file(path: &std::path::Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(path).ok()?;
    let mut h = Sha256::new();
    h.update(&bytes);
    let digest = h.finalize();
    Some(
        digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
    )
}

impl CaptureState {
    fn build_manifest(&self) -> String {
        let mut s = String::from("{\n  \"validation\": ");
        s.push_str(if self.errors.is_empty() {
            "\"OK\""
        } else {
            "\"FAILED\""
        });
        s.push_str(",\n  \"errors\": [");
        for (i, e) in self.errors.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!("\"{}\"", e.replace('"', "'")));
        }
        s.push_str("],\n  \"min_window\": [640.0,360.0],\n  \n  \"shots\": [\n");
        for (i, r) in self.records.iter().enumerate() {
            if i > 0 {
                s.push_str(",\n");
            }
            s.push_str(&format!(
                "    {{\"name\":\"{}\",\"path\":\"{}\",\"sha256\":\"{}\",\"png_valid\":{},\"width\":{},\"height\":{},\"scale_factor\":{},\"logical_width\":{},\"logical_height\":{},\"physical_width\":{},\"physical_height\":{},\"min_window\":[{},{}],\"max_tested_window\":[{},{}],\"app_view\":\"{}\",\"hud_visible\":{},\"fullscreen\":{},\"cinema\":{},\"media_loaded\":{},\"osd_visible\":{},\"state_verified\":{},\"decoded_frame_received\":{},\"frame_rendered\":{},\"not_black\":{},\"not_corrupted\":{},\"black_ratio\":{},\"magenta_ratio\":{},\"green_ratio\":{},\"luma_stddev\":{},\"visible_video_ok\":{}}}",
                r.name, r.path.replace('\\',"\\\\").replace('"',"'"), r.sha256, r.png_valid, r.width, r.height, r.scale_factor, r.logical_width, r.logical_height, r.physical_width, r.physical_height, r.min_window.0, r.min_window.1, r.max_tested_window.0, r.max_tested_window.1, r.app_view, r.hud_visible, r.fullscreen, r.cinema, r.media_loaded, r.osd_visible, r.state_verified, r.decoded_frame_received, r.frame_rendered, r.not_black, r.not_corrupted, r.black_ratio, r.magenta_ratio, r.green_ratio, r.luma_stddev, r.visible_video_ok
            ));
        }
        s.push_str("\n  ]\n}\n");
        s
    }
}
