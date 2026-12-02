//! Desktop application window and playback UI implemented with eframe and egui_glow.

pub mod actions;
pub mod capture;
pub mod commands;
pub mod diagnostics;
pub mod formatting;
pub mod init;
pub mod navigation_bar;
pub mod os_integration;
pub mod profiles;
pub mod scanner_channel;
pub mod shortcuts;
pub mod slow_metrics;
pub mod state;

pub use formatting::{
    calculate_progress, format_codec_name, format_speed, format_timestamp, format_timestamp_ms,
    format_track_label, format_volume,
};
pub use state::{
    mini_player_window_state, sleep_deadline_for, LibrarySelection, MuvrixApp, PlaybackStats,
    PlaylistExportFormat, SleepTimer,
};

use std::time::Duration;

use eframe::egui::{self, Color32, RichText, Stroke};
use muvrix_player::{AccentColor, PlaybackState, ThemeMode};

use crate::branding::BrandPalette;
use crate::views::AppView;

impl MuvrixApp {
    pub fn ensure_logo_texture(&mut self, ctx: &egui::Context) -> &egui::TextureHandle {
        if self.logo_texture.is_none() {
            let (rgba, width, height) = crate::branding::logo_rgba();
            let color_image =
                egui::ColorImage::from_rgba_unmultiplied([*width as usize, *height as usize], rgba);
            let tex = ctx.load_texture(
                "muvrix_brand_logo",
                color_image,
                egui::TextureOptions::LINEAR,
            );
            self.logo_texture = Some(tex);
        }
        self.logo_texture.as_ref().unwrap()
    }

    /// One frame: poll the engine, update state, and build the UI.
    ///
    /// Identical for both shells. `eframe::App::update` and the native runner
    /// both call this; only the surrounding window/swap ownership differs.
    pub fn frame_update(&mut self, ctx: &egui::Context) {
        let __hud_t0 = std::time::Instant::now();
        self.update_count = self.update_count.wrapping_add(1);
        // Unattended harness hooks: the scripted capture timeline and the
        // timed diagnostics export both run from here because the native runner
        // bypasses `eframe::App::update`. Both are inert unless their environment
        // variables are set.
        self.drive_capture(ctx);
        self.drive_auto_diagnostics(ctx);
        self.drive_interaction_script();
        // Test-only: an unattended harness launches the window without user
        // interaction, and GNOME will leave it behind other windows, where the
        // compositor throttles it. Going fullscreen on the first frame is the
        // only way a scripted run can guarantee the surface is visible and
        // focused. Production never sets this variable.
        if self.update_count == 1 && std::env::var("MUVRIX_TEST_FULLSCREEN").is_ok() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            log::warn!("TEST-ONLY: requesting fullscreen so the harness has a visible surface");
        }
        self.viewport_flags = ctx.input(|i| {
            let vp = i.viewport();
            (vp.focused, vp.minimized, vp.fullscreen)
        });
        self.viewport_inner_size = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size()));

        // Poll background scanner channel
        let mut scan_finished = false;
        if let Some(ref rx) = self.active_scan_rx {
            while let Ok(progress) = rx.try_recv() {
                if progress.is_finished {
                    scan_finished = true;
                }
                self.scan_progress = Some(progress);
            }
        }
        if scan_finished {
            self.active_scan_cancel = None;
            self.refresh_library();
            self.start_library_enrichment(ctx);
        }
        self.poll_library_enrichment(ctx);

        self.sync_playback_state();
        self.dispatch_mpvex_commands();
        self.sync_desktop_integration();
        self.tick_sleep_timer();
        if matches!(self.sleep_timer, SleepTimer::Minutes(_)) {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        self.check_decoder_path();
        self.flush_telemetry();
        self.update_frame_timing();
        self.drive_key_script(ctx);
        self.handle_keyboard_inputs(ctx);
        self.update_osd_autohide(ctx);
        self.sync_seeded_ab_loop();
        self.update_spectrum_visualizer(ctx);

        // Handle drag and drop: media files load or queue, while subtitle
        // files attach to the current playback instead of being queued as
        // unplayable media. Paths are collected first so the input lock is
        // released before any libmpv call.
        let dropped: Vec<String> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.as_ref())
                .map(|p| p.to_string_lossy().to_string())
                .collect()
        });
        for path_str in dropped {
            if crate::app::commands::is_subtitle_path(&path_str) {
                if self.controller.current_file().is_some() {
                    match self.controller.add_subtitle_file(&path_str, true) {
                        Ok(()) => {
                            self.push_osd("Subtitle loaded");
                            self.status_message = format!("Subtitle track added: {path_str}");
                        }
                        Err(e) => {
                            self.push_osd(format!("Subtitle failed: {e}"));
                            self.status_message = format!("Failed to add subtitle {path_str}: {e}");
                        }
                    }
                } else {
                    self.status_message = "Load a video before adding a subtitle file".to_string();
                }
                continue;
            }
            if self.controller.playlist_count() == 0
                && *self.controller.state() == PlaybackState::Idle
            {
                self.load_file(&path_str);
            } else {
                let _ = self.controller.playlist_append(&path_str);
                self.status_message = format!("Appended to playlist: {path_str}");
            }
        }

        // Optional automated window screenshot capture for verification
        if let Ok(capture_path) = std::env::var("MUVRIX_CAPTURE_WINDOW_PNG") {
            self.screenshot_frames += 1;
            if self.screenshot_frames < 25 {
                ctx.request_repaint();
            }

            let media_ready = self.controller.current_file().is_none()
                || self.controller.duration() > 0.0
                || self.screenshot_frames >= 30;
            let state_ready = *self.controller.state() == PlaybackState::Playing
                || *self.controller.state() == PlaybackState::Idle
                || *self.controller.state() == PlaybackState::Paused;

            if self.screenshot_frames >= 15
                && media_ready
                && state_ready
                && !self.screenshot_requested
            {
                self.screenshot_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            } else if !self.screenshot_requested {
                ctx.request_repaint();
            }

            ctx.input(|i| {
                for event in &i.raw.events {
                    if let egui::Event::Screenshot { image, .. } = event {
                        let pixels: Vec<u8> =
                            image.pixels.iter().flat_map(|p| p.to_array()).collect();
                        if let Err(e) = image::save_buffer(
                            &capture_path,
                            &pixels,
                            image.size[0] as u32,
                            image.size[1] as u32,
                            image::ExtendedColorType::Rgba8,
                        ) {
                            log::error!("Failed to save window screenshot to {capture_path}: {e}");
                        } else {
                            log::info!("Successfully captured window screenshot to {capture_path}");
                            if std::env::var("MUVRIX_CAPTURE_AND_EXIT").is_ok() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                std::process::exit(0);
                            }
                        }
                    }
                }
            });
        }

        // Keep the HUD/OSD animating, but do not repaint at display rate just
        // because the engine is playing.
        //
        // The render loop is already driven by the engine's own frame
        // notifications at the source cadence (23.976 fps for film content).
        // A blanket `request_repaint_after(16 ms)` forced a full HUD rebuild 60
        // times a second regardless: on 4K HEVC the HUD build is the most
        // expensive thing on the paint thread (~21–25 ms in spikes), so it
        // repeatedly overran the 41.7 ms video frame period and the engine
        // dropped the frame to stay in sync with audio — the simultaneous
        // audio/video stutter. Repaint only while a transient UI state is
        // actually animating.
        if self.ui_needs_animation() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }

        // Apply the persisted appearance mode and accent color.
        let mut visuals = match self.theme_mode {
            ThemeMode::Obsidian => {
                let mut visuals = egui::Visuals::dark();
                visuals.panel_fill = BrandPalette::OBSIDIAN;
                visuals.window_fill = BrandPalette::OBSIDIAN;
                visuals.extreme_bg_color = BrandPalette::OBSIDIAN;
                visuals.faint_bg_color = BrandPalette::ELEVATED_SURFACE;
                visuals.code_bg_color = BrandPalette::SECONDARY_BG;
                visuals.window_stroke = Stroke::new(1.0_f32, BrandPalette::SLATE_BORDER);
                visuals.widgets.noninteractive.bg_fill = BrandPalette::ELEVATED_SURFACE;
                visuals.widgets.noninteractive.bg_stroke =
                    Stroke::new(1.0_f32, BrandPalette::SLATE_DIVIDER);
                visuals.widgets.noninteractive.fg_stroke =
                    Stroke::new(1.0_f32, BrandPalette::MUTED_TEXT);
                visuals.widgets.inactive.bg_fill = BrandPalette::ELEVATED_SURFACE;
                visuals.widgets.inactive.bg_stroke =
                    Stroke::new(1.0_f32, BrandPalette::SLATE_BORDER);
                visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, BrandPalette::IVORY_TEXT);
                visuals.widgets.hovered.bg_fill = BrandPalette::CARD_SURFACE;
                visuals.widgets.hovered.bg_stroke =
                    Stroke::new(1.0_f32, BrandPalette::ELECTRIC_LIME);
                visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, BrandPalette::IVORY_TEXT);
                visuals
            }
            ThemeMode::Dark => {
                let mut visuals = egui::Visuals::dark();
                visuals.panel_fill = BrandPalette::OBSIDIAN;
                visuals
            }
            ThemeMode::Light => egui::Visuals::light(),
            ThemeMode::Amoled => {
                let mut visuals = egui::Visuals::dark();
                let black = Color32::BLACK;
                visuals.panel_fill = black;
                visuals.window_fill = black;
                visuals.extreme_bg_color = black;
                visuals.faint_bg_color = black;
                visuals.code_bg_color = black;
                visuals
            }
        };
        let accent = BrandPalette::accent_color(self.accent_color);
        visuals.selection.bg_fill = accent;
        visuals.selection.stroke = Stroke::new(1.0_f32, accent);
        visuals.hyperlink_color = accent;
        visuals.widgets.active.bg_fill = accent;
        if self.accent_color == AccentColor::Lime {
            visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, BrandPalette::OBSIDIAN);
        }
        ctx.set_visuals(visuals);

        // Reduced-motion accessibility fallback (DESIGN.md motion rule): make
        // every egui transition instant. Custom HUD/OSD easing checks
        // `reduce_motion` / `Style::animation_time`.
        let reduce_motion = self.reduce_motion;
        ctx.style_mut(|style| {
            style.animation_time = if reduce_motion { 0.0 } else { 1.0 / 6.0 };
        });

        if let Some(path) = self.crash_notice.clone() {
            let mut dismiss = false;
            egui::TopBottomPanel::top("crash_notice_banner").show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Muvrix recovered from an earlier crash. Report:")
                            .strong()
                            .color(BrandPalette::WARN_ORANGE),
                    );
                    ui.label(
                        RichText::new(path.display().to_string())
                            .monospace()
                            .size(11.0)
                            .color(BrandPalette::PRIMARY_TEXT),
                    );
                    if ui.button("Dismiss").clicked() {
                        dismiss = true;
                    }
                });
            });
            if dismiss {
                if let Err(error) = crate::crash::acknowledge(&path) {
                    log::warn!(
                        "failed to acknowledge crash report {}: {error}",
                        path.display()
                    );
                }
                self.crash_notice = None;
            }
        }

        // Fullscreen / cinema mode hides all application chrome (header,
        // navigation, mini-player, page containers); only the video and its
        // HUD remain. The native `ViewportCommand::Fullscreen` hides OS window
        // chrome; this hides MUVRIX's own UI so nothing overlaps or shrinks
        // the video. Escape / `ExitFullscreen` restores the previous layout.
        let immersive_fullscreen =
            self.is_fullscreen || self.is_cinema_mode || self.viewport_flags.2.unwrap_or(false);
        if !immersive_fullscreen {
            self.render_navigation_bar(ctx);
        }

        if self.current_view != AppView::Player {
            if !immersive_fullscreen {
                self.render_mini_player_deck(ctx);
            }
            match self.current_view {
                AppView::Home => self.render_home_view(ctx),
                AppView::Library => self.render_library_view(ctx),
                AppView::Browser => self.render_browser_view(ctx),
                AppView::Playlist => self.render_playlist_view(ctx),
                AppView::Lyrics => self.render_lyrics_view(ctx),
                AppView::Recent => self.render_recent_view(ctx),
                AppView::Settings => self.render_settings_view(ctx),
                // The mini-player deck (or a navigation action) can switch to
                // the Player view while this frame is being built. Rendering
                // it here avoids panicking on a legitimate view transition.
                AppView::Player => self.render_player_view(ctx),
            }
        } else {
            self.render_player_view(ctx);
        }

        self.render_shortcuts_modal(ctx);

        // Publish the measured paint cost for the statistics overlay. This is a
        // real measurement of this pass, not an estimate.
        self.hud_build_us = Some(__hud_t0.elapsed().as_micros() as u64);
    }

    pub fn shutdown(&mut self, gl: Option<&glow::Context>) {
        log::info!("Initiating safe teardown of MuvrixApp");
        self.cancel_library_scan();
        self.cancel_library_enrichment();
        self.sync_active_queue_to_db();
        self.sleep_inhibitor.set_inhibited(false);
        self.sleep_inhibited = false;

        // Persist final playback position in history store
        if let Some(path) = self.controller.current_file() {
            let time_pos = self.controller.time_pos();
            let duration = self.controller.duration();
            if time_pos > 0.0 && duration > 0.0 {
                self.history_store.record_playback(path, time_pos, duration);
                let _ = self.history_store.save();
            }
        }
        self.save_media_settings();
        if let Ok(mut engine) = self.render_engine.lock() {
            if let Some(gl_ctx) = gl {
                unsafe {
                    engine.destroy(gl_ctx);
                }
            } else {
                unsafe {
                    engine.destroy(&self.gl);
                }
            }
        }
        log::info!("MuvrixApp teardown complete");
    }

    /// Synchronizes test-seeded A-B loop boundaries with asynchronous duration settling.
    ///
    /// Guarantees:
    /// 1. Exactly one application per media file (one-time guard).
    /// 2. Waits until demuxer reports duration > 0.0 before writing properties.
    /// 3. Safely handles invalid environment variable strings without repeated retries.
    /// 4. Resets when a new media file is loaded, allowing the new file to receive its seed.
    /// 5. Zero performance or functional impact when `MUVRIX_SEED_AB_LOOP` is unset.
    pub(crate) fn sync_seeded_ab_loop(&mut self) {
        let Ok(ab_str) = std::env::var("MUVRIX_SEED_AB_LOOP") else {
            return;
        };

        let current_file = self.controller.current_file();
        let duration = self.controller.duration();
        // Wait until a media file is loaded and duration has settled to a positive value
        if duration <= 0.0 || current_file.is_none() {
            return;
        }

        // One-time execution guard per media file
        if self.seeded_ab_loop_applied_file.as_deref() == current_file {
            return;
        }

        // Mark as processed for this media file immediately so parsing errors or invalid
        // values do not cause endless retries on every update frame.
        self.seeded_ab_loop_applied_file = current_file.map(|s| s.to_string());

        let parts: Vec<&str> = ab_str.split(&[',', ';'][..]).map(str::trim).collect();
        if parts.len() == 2 {
            if let (Ok(a), Ok(b)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>()) {
                if a >= 0.0 && b > a {
                    let _ = self.controller.set_ab_loop(a, b);
                } else {
                    log::warn!("Invalid seeded A-B loop bounds: a={a}, b={b}");
                }
            } else {
                log::warn!("Malformed numbers in MUVRIX_SEED_AB_LOOP: {ab_str}");
            }
        } else if parts.len() == 1 {
            if let Ok(a) = parts[0].parse::<f64>() {
                if a >= 0.0 {
                    let _ = self.controller.set_ab_loop_a(a);
                } else {
                    log::warn!("Negative start point in MUVRIX_SEED_AB_LOOP: {a}");
                }
            } else {
                log::warn!("Malformed start number in MUVRIX_SEED_AB_LOOP: {ab_str}");
            }
        } else {
            log::warn!("Unrecognized MUVRIX_SEED_AB_LOOP format: {ab_str}");
        }
    }

    /// Test-only interaction driver, used to prove audio continuity and frame
    /// pacing survive real user actions rather than only idle playback.
    ///
    /// Reads `MUVRIX_TEST_INTERACT` as a comma-separated schedule of
    /// `<seconds>:<action>` entries, e.g. `5:seek,8:pause,10:resume,12:sub`.
    /// Inert unless the variable is set, and every action goes through the same
    /// `controller` calls the UI uses.
    pub(crate) fn drive_interaction_script(&mut self) {
        let Some(script) = self.test_interact.clone() else {
            return;
        };
        let elapsed = self.session_start.elapsed().as_secs_f64();
        while self.test_interact_next < script.len() {
            let (due, ref action) = script[self.test_interact_next];
            if elapsed < due {
                break;
            }
            match action.as_str() {
                "seek" => {
                    // Jump to a position derived from the action index so

                    // repeated seeks land in different places.
                    let target = 60.0 + (self.test_interact_next as f64) * 17.0;
                    let _ = self
                        .controller
                        .seek(target, muvrix_player::SeekMode::Absolute);
                    log::warn!("TEST-ONLY interaction: seek -> {target:.0}s");
                }
                "pause" => {
                    let _ = self.controller.pause();
                    log::warn!("TEST-ONLY interaction: pause");
                }
                "resume" => {
                    let _ = self.controller.play();
                    log::warn!("TEST-ONLY interaction: resume");
                }
                "sub" => {
                    let ids: Vec<i64> = self
                        .controller
                        .tracks_by_type(muvrix_player::TrackType::Subtitle)
                        .iter()
                        .map(|t| t.id)
                        .collect();
                    if let Some(&id) = ids.first() {
                        let _ = self.controller.set_subtitle_track(Some(id));
                        log::warn!("TEST-ONLY interaction: subtitle -> {id}");
                    }
                }
                "audio" => {
                    let ids: Vec<i64> = self
                        .controller
                        .tracks_by_type(muvrix_player::TrackType::Audio)
                        .iter()
                        .map(|t| t.id)
                        .collect();
                    if ids.len() > 1 {
                        let id = ids[1];
                        let _ = self.controller.set_audio_track(Some(id));
                        log::warn!("TEST-ONLY interaction: audio track -> {id}");
                    }
                }
                other => log::warn!("TEST-ONLY interaction: unknown action '{other}'"),
            }
            self.test_interact_next += 1;
        }
    }

    /// Unattended measurement: after `MUVRIX_AUTOPLAY_DIAG_SECS`, export a real
    /// diagnostics report and keep playing. Inert unless the variable is set.
    pub(crate) fn drive_auto_diagnostics(&mut self, ctx: &egui::Context) {
        let Some(deadline) = self.auto_diag_deadline else {
            return;
        };
        if std::time::Instant::now() < deadline {
            ctx.request_repaint_after(Duration::from_millis(250));
            return;
        }
        self.auto_diag_deadline = None;
        if let Some(probe) = &self.diagnostics {
            match probe.export_report() {
                Ok(path) => log::info!("autoplay diagnostics written to {}", path.display()),
                Err(e) => log::warn!("autoplay diagnostics export failed: {e}"),
            }
        }
    }

    /// True when a transient, time-based UI element is still animating and
    /// therefore needs a repaint sooner than the next engine frame.
    ///
    /// Only genuinely time-varying overlays qualify: the fading OSD notice, the
    /// buffering spinner, the scripted capture harness, and the statistics
    /// overlay (which shows a live-updating sample). A steady HUD needs no
    /// repaint of its own — the engine already wakes the loop for each video
    /// frame.
    fn ui_needs_animation(&self) -> bool {
        let osd_active = self
            .osd_notice
            .as_ref()
            .map(|(_, shown_at)| shown_at.elapsed() < Duration::from_millis(2200))
            .unwrap_or(false);
        // A spinner only exists while a load is in flight with no frames yet;
        // once frames arrive the engine drives the loop itself.
        let buffering_spinner = matches!(
            self.controller.state(),
            PlaybackState::Loading | PlaybackState::Buffering
        );
        osd_active
            || buffering_spinner
            || self.capture.enabled()
            || self.show_playback_stats
            || self.sync_panel_open
            || self.player_view_menu_open
            || self.player_more_overflow_open
    }

    /// True when the player is showing the audio experience, i.e. the 32-band
    /// spectrum is actually on screen.
    ///
    /// The spectrum is only ever drawn by `render_audio_player_viewport`, which
    /// the player view selects for audio-only media (or when the audio mode is
    /// forced). During normal video playback nothing consumes the spectrum, so
    /// there is no reason to probe for it or to drive a 60 Hz repaint — doing so
    /// previously kept the paint loop busy at display rate *and* queued seven
    /// blocking engine reads per interval for a visualizer nobody could see.
    fn spectrum_is_visible(&self) -> bool {
        if !self.equalizer_settings.spectrum_visualizer_enabled
            || self.current_view != crate::views::AppView::Player
        {
            return false;
        }
        let forced = std::env::var("MUVRIX_AUDIO_PLAYBACK_MODE").is_ok()
            || std::env::var("MUVRIX_SHOW_SPECTRUM").is_ok();
        if forced {
            return true;
        }
        !self.has_video_track()
    }

    /// True when the loaded media carries a real (non-picture) video track.
    pub(crate) fn has_video_track(&self) -> bool {
        self.controller.track().tracks().iter().any(|t| {
            t.track_type == muvrix_player::TrackType::Video
                && !matches!(
                    t.codec
                        .as_deref()
                        .map(|s| s.to_ascii_lowercase())
                        .as_deref(),
                    Some("mjpeg" | "png" | "jpeg" | "jpg")
                )
        })
    }

    /// Updates the 32-band visualizer from the off-thread probe snapshot.
    ///
    /// The engine read happens on the sampler thread; this only consumes the
    /// published sample, so it can never stall a presented frame. The spectrum
    /// probe and the extra repaint are enabled only while the visualizer is
    /// actually on screen.
    pub fn update_spectrum_visualizer(&mut self, ctx: &egui::Context) {
        let wanted = self.spectrum_is_visible();
        self.slow_metrics.set_spectrum_enabled(wanted);
        if !wanted {
            return;
        }

        let telemetry = self.slow_metrics.snapshot().spectrum;
        self.spectrum_visualizer.update(&telemetry);

        // Continuous repaint for smooth animation — but only for the audio
        // experience. During video playback the render loop is already paced by
        // the engine's own frame timing, and an extra unconditional repaint at
        // display rate competes with it and costs frames.
        if telemetry.is_playing && !telemetry.is_paused {
            ctx.request_repaint();
        }
    }
}

impl eframe::App for MuvrixApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame_update(ctx);
    }

    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        self.shutdown(gl);
    }
}
