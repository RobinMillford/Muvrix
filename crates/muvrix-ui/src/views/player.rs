use std::sync::Arc;

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2};
use muvrix_player::{
    AbLoopState, Anime4KPreset, CropPreset, EqualizerPreset, PlaybackState, RepeatMode,
    ScalingMode, ScreenshotMode, SeekMode, SteppingPreset, ThemeMode, TrackInfo, TrackType,
};

use crate::app::actions::{PlayerAction, ASPECT_PRESETS};
use crate::app::{
    format_timestamp, format_timestamp_ms, format_track_label, MuvrixApp, SleepTimer,
};
use crate::branding::{self, BrandPalette};
use crate::icons::{self, Icon};
use crate::views::AppView;

impl MuvrixApp {
    pub fn render_player_view(&mut self, ctx: &egui::Context) {
        self.render_playlist_drawer(ctx);

        // -----------------------------------------------------------------
        // Optional Diagnostics Bar (when enabled via Developer menu)
        // -----------------------------------------------------------------
        if self.show_diagnostics {
            egui::TopBottomPanel::top("diagnostics_subpanel")
                .resizable(false)
                .show(ctx, |ui| {
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        icons::icon_label(
                            ui,
                            Icon::Diagnostics,
                            14.0,
                            BrandPalette::GOLD,
                        );
                        ui.label(
                            RichText::new("Developer Diagnostics")
                                .strong()
                                .color(BrandPalette::GOLD),
                        );
                        ui.separator();
                        ui.label(
                            RichText::new(format!(
                                "GL: {} | Renderer: {} | Vendor: {}",
                                self.gl_version, self.gpu_renderer, self.gpu_vendor
                            ))
                            .monospace()
                            .color(BrandPalette::SECONDARY_TEXT),
                        );

                        // Observed (never requested) decode + presentation state.
                        let decode_line = self
                            .decode_observation
                            .as_ref()
                            .map(|o| o.describe())
                            .unwrap_or_else(|| "Decoder: not yet observed".to_string());
                        ui.label(
                            RichText::new(format!(
                                "{decode_line} | native display: {}",
                                self.native_display_kind.unwrap_or("none")
                            ))
                            .monospace()
                            .color(BrandPalette::ACCENT_BLUE),
                        );

                        let watchdog_status = self.controller.video().watchdog_status();
                        match watchdog_status {
                            muvrix_player::WatchdogStatus::FallenBack {
                                active_mode,
                                reason,
                                ..
                            } => {
                                ui.label(
                                    RichText::new(format!(
                                        "Watchdog: Fallback to {active_mode} ({})",
                                        reason.describe()
                                    ))
                                    .monospace()
                                    .color(BrandPalette::DANGER_RED),
                                );
                            }
                            muvrix_player::WatchdogStatus::StallWarning {
                                elapsed_secs,
                                drop_count,
                            } => {
                                ui.label(
                                    RichText::new(format!(
                                        "Watchdog: Stall Warning ({elapsed_secs:.1}s, {drop_count} drops)"
                                    ))
                                    .monospace()
                                    .color(BrandPalette::GOLD),
                                );
                            }
                            muvrix_player::WatchdogStatus::Exhausted {
                                active_mode,
                                reason,
                            } => {
                                ui.label(
                                    RichText::new(format!(
                                        "Watchdog Exhausted: {active_mode} ({reason})"
                                    ))
                                    .monospace()
                                    .color(BrandPalette::DANGER_RED),
                                );
                            }
                            _ => {}
                        }
                        if let Some(hdr) = &self.hdr_state {
                            if hdr.source.is_hdr() {
                                ui.label(
                                    RichText::new(format!(
                                        "HDR: {} | mode {:?} | tone-mapped: {} | HDR output: {}",
                                        hdr.source.label(),
                                        hdr.mode,
                                        hdr.tone_mapping,
                                        hdr.hdr_presented
                                    ))
                                    .monospace()
                                    .color(BrandPalette::GOLD),
                                );
                            }
                        }

                        ui.separator();
                        let metrics = self.slow_metrics.snapshot();
                        let source_fps = metrics
                            .container_fps
                            .or(metrics.estimated_vf_fps)
                            .unwrap_or(0.0);
                        let drops = metrics.frame_drops;
                        ui.label(
                            RichText::new(format!(
                                "UI: {:.1} FPS ({:.1} ms) | Video: {:.1} fps ({} drops)",
                                self.fps_measured, self.frame_time_ms, source_fps, drops
                            ))
                            .monospace()
                            .color(BrandPalette::OK_GREEN),
                        );

                        ui.separator();
                        ui.label("Path/URL:");
                        let text_response = ui.add(
                            egui::TextEdit::singleline(&mut self.path_input)
                                .hint_text("Enter media path or URL...")
                                .desired_width(180.0),
                        );
                        if (ui.button("Load").clicked()
                            || (text_response.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                            && !self.path_input.trim().is_empty()
                        {
                            let path = self.path_input.clone();
                            self.load_file(&path);
                        }

                        if ui.button("Dismiss [x]").clicked() {
                            self.show_diagnostics = false;
                        }
                    });
                    ui.add_space(2.0);
                });
        }

        // ---------------------------------------------------------------------
        // 2. Playback Controls Bottom Deck
        // ---------------------------------------------------------------------
        // The deck floats over the video instead of shrinking the viewport, so
        // the picture keeps the full window and nothing re-flows on hover.
        let available = ctx.available_rect();
        let overlay_width = available.width();
        // The deck floats: 8 px from each edge and the bottom, with rounded
        // corners, so it reads as an overlay instead of a taskbar strip.
        // Adaptive: it always fits the available width, scaling down on small
        // windows instead of overflowing, and never stretches past a sane max.
        let deck_w = (overlay_width - 16.0).clamp(280.0, 1280.0_f32.min(overlay_width.max(280.0)));
        let deck_inner_w = (deck_w - 24.0).max(240.0);
        egui::Area::new(egui::Id::new("player_controls_overlay"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::Vec2::new(0.0, -8.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                // Fully faded HUD paints nothing and, importantly, captures no
                // pointer: an invisible deck that still hit-tests is what made
                // hover behaviour feel broken.
                if self.overlay_alpha <= 0.01 {
                    self.deck_rect = None;
                    return;
                }
                ui.set_width(deck_w);
                ui.set_opacity(self.overlay_alpha);
                let deck = egui::Frame::NONE
                    .fill(BrandPalette::ELEVATED_CARD.gamma_multiply(0.94))
                    .stroke(egui::Stroke::new(1.0_f32, BrandPalette::BORDER_SLATE))
                    .corner_radius(crate::ui_components::RADIUS_PANEL)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.add_space(1.0);
                        // Pin the inner width: an auto-sized Area otherwise
                        // keeps last frame's content width, which made the
                        // timeline half-length and looked broken.
                        ui.set_width(deck_inner_w);

                        let deck_width = deck_inner_w;

                        // -------------------------------------------------------------
                        // Row 1: Dedicated Timeline Row
                        // -------------------------------------------------------------
                        let (time_pos, duration) =
                            if *self.controller.state() == PlaybackState::Idle {
                                (0.0, 0.0)
                            } else {
                                (self.controller.time_pos(), self.controller.duration())
                            };

                        ui.horizontal(|ui| {
                            let cur_str = format_timestamp_ms(time_pos);
                            let dur_str = format_timestamp(duration);
                            let remaining_str = format_timestamp((duration - time_pos).max(0.0));

                            // Current position timestamp. VLC-sized: the clock
                            // is primary information, not a caption, so it gets
                            // a fixed-width slot and a readable 16 px face.
                            // Adaptive: slots shrink on a narrow deck so the
                            // seek rail stays the widest element.
                            let narrow_time = deck_width < 520.0;
                            let time_w = if narrow_time { 72.0 } else { 96.0 };
                            let dur_w = if narrow_time { 68.0 } else { 86.0 };
                            ui.add_sized(
                                [time_w, 24.0],
                                egui::Label::new(
                                    RichText::new(&cur_str)
                                        .monospace()
                                        .strong()
                                        .size(16.0)
                                        .color(BrandPalette::PRIMARY_TEXT),
                                )
                                .selectable(false),
                            );

                            // Full-width seeker with hover timestamp tooltip.
                            let max_dur = if duration > 0.0 { duration } else { 1.0 };
                            let mut slider_val = if self.is_seeking {
                                self.seek_target
                            } else {
                                time_pos
                            };

                            // A plain Slider would paint at whatever
                            // `spacing.slider_width` or its parent offered; on
                            // smaller windows that was half the deck. This
                            // widget owns an exact rect, so the rail always
                            // spans the row and the hit area is unambiguous.
                            let slider_width = (deck_width - time_w - dur_w - 20.0)
                                .max(if narrow_time { 72.0 } else { 120.0 });
                            let (track_rect, response) = ui.allocate_exact_size(
                                egui::vec2(slider_width, 30.0),
                                Sense::click_and_drag(),
                            );

                            // Pointer position drives the value while dragging;
                            // the seek/commit logic below stays unchanged.
                            if response.is_pointer_button_down_on() {
                                if let Some(pos) = response.interact_pointer_pos() {
                                    let frac = ((pos.x - track_rect.min.x) / track_rect.width())
                                        .clamp(0.0, 1.0);
                                    slider_val = frac as f64 * max_dur;
                                }
                            }

                            // Rail: recessed track, played fill, buffered range,
                            // and the lime scrub pin are painted here. Chapters,
                            // bookmarks and the A-B badges paint on top below.
                            {
                                let painter = ui.painter();
                                let rail = Rect::from_center_size(
                                    response.rect.center(),
                                    egui::vec2(response.rect.width(), 6.0),
                                );
                                painter.rect_filled(rail, 3.0, BrandPalette::RAIL_TRACK);

                                let accent = ui.visuals().selection.bg_fill;
                                let frac = (slider_val / max_dur).clamp(0.0, 1.0) as f32;
                                if frac > 0.0 {
                                    let played = Rect::from_min_max(
                                        rail.min,
                                        Pos2::new(rail.min.x + frac * rail.width(), rail.max.y),
                                    );
                                    painter.rect_filled(played, 3.0, accent);
                                }

                                let pin_x = response.rect.min.x + frac * response.rect.width();
                                let radius = if response.hovered() || self.is_seeking {
                                    8.0
                                } else {
                                    6.0
                                };
                                painter.circle_filled(
                                    Pos2::new(pin_x, response.rect.center().y),
                                    radius,
                                    accent,
                                );
                                painter.circle_stroke(
                                    Pos2::new(pin_x, response.rect.center().y),
                                    radius,
                                    Stroke::new(2.0_f32, BrandPalette::OBSIDIAN),
                                );
                            }

                            // Context-aware hover information: A-B loop boundaries, chapter title, bookmark pin details, or seek timestamp
                            let mut hovered_chapter: Option<(i64, f64)> = None;
                            let mut hovered_ab_point: Option<f64> = None;
                            let (hover_sec, custom_hover) = if let Some(mouse_pos) =
                                response.hover_pos()
                            {
                                if duration > 0.0 {
                                    let frac = ((mouse_pos.x - response.rect.min.x)
                                        / response.rect.width())
                                    .clamp(0.0, 1.0);
                                    let sec = (frac as f64) * duration;
                                    let mut hover_detail = None;

                                    // 1. Check A-B loop boundary pins & active region
                                    match self.controller.ab_loop_state() {
                                        AbLoopState::Loop { a, b } => {
                                            let frac_a = (a / duration).clamp(0.0, 1.0) as f32;
                                            let frac_b = (b / duration).clamp(0.0, 1.0) as f32;
                                            let x_a = response.rect.min.x
                                                + frac_a * response.rect.width();
                                            let x_b = response.rect.min.x
                                                + frac_b * response.rect.width();
                                            if (mouse_pos.x - x_a).abs() <= 7.0 {
                                                hovered_ab_point = Some(a);
                                                hover_detail = Some(format!(
                                                    "A-B loop point A: {} (click to seek)",
                                                    format_timestamp_ms(a)
                                                ));
                                            } else if (mouse_pos.x - x_b).abs() <= 7.0 {
                                                hovered_ab_point = Some(b);
                                                hover_detail = Some(format!(
                                                    "A-B loop point B: {} (click to seek)",
                                                    format_timestamp_ms(b)
                                                ));
                                            } else if mouse_pos.x >= x_a && mouse_pos.x <= x_b {
                                                hover_detail = Some(format!(
                                                    "Active A-B loop: {} to {} ({:.2}s)",
                                                    format_timestamp_ms(a),
                                                    format_timestamp_ms(b),
                                                    (b - a).max(0.0)
                                                ));
                                            }
                                        }
                                        AbLoopState::PointA(a) => {
                                            let frac_a = (a / duration).clamp(0.0, 1.0) as f32;
                                            let x_a = response.rect.min.x
                                                + frac_a * response.rect.width();
                                            if (mouse_pos.x - x_a).abs() <= 7.0 {
                                                hovered_ab_point = Some(a);
                                                hover_detail = Some(format!(
                                                    "A-B loop point A: {} (waiting for point B)",
                                                    format_timestamp_ms(a)
                                                ));
                                            }
                                        }
                                        AbLoopState::None => {}
                                    }

                                    // 2. Bookmarks
                                    if hover_detail.is_none() {
                                        for bm in &self.active_bookmarks {
                                            let frac = (bm.timestamp_seconds() / duration)
                                                .clamp(0.0, 1.0)
                                                as f32;
                                            let x =
                                                response.rect.min.x + frac * response.rect.width();
                                            if (mouse_pos.x - x).abs() <= 7.0 {
                                                let note_str = bm
                                                    .note
                                                    .as_deref()
                                                    .map(|n| format!(" — {}", n))
                                                    .unwrap_or_default();
                                                hover_detail = Some(format!(
                                                    "Bookmark {} ({}){}",
                                                    bm.label,
                                                    format_timestamp_ms(bm.timestamp_seconds()),
                                                    note_str
                                                ));
                                                break;
                                            }
                                        }
                                    }

                                    // 3. Chapters with exact snapping
                                    if hover_detail.is_none() {
                                        for ch in self.controller.chapters() {
                                            let frac = (ch.time / duration).clamp(0.0, 1.0) as f32;
                                            let x =
                                                response.rect.min.x + frac * response.rect.width();
                                            if (mouse_pos.x - x).abs() <= 7.0 {
                                                hovered_chapter = Some((ch.index, ch.time));
                                                hover_detail = Some(format!(
                                                    "Chapter {}: {} ({})",
                                                    ch.index + 1,
                                                    ch.title,
                                                    format_timestamp_ms(ch.time)
                                                ));
                                                break;
                                            }
                                        }
                                    }
                                    (Some(sec), hover_detail)
                                } else {
                                    (None, None)
                                }
                            } else {
                                (None, None)
                            };

                            let tooltip = custom_hover.unwrap_or_else(|| {
                                if let Some(sec) = hover_sec {
                                    format!("Seek to {}", format_timestamp_ms(sec))
                                } else {
                                    format!("Seek to {}", format_timestamp_ms(slider_val))
                                }
                            });
                            let mut preview_shown = false;
                            if response.hovered() && duration > 0.0 {
                                if let (Some(mouse_pos), Some(sec)) =
                                    (response.hover_pos(), hover_sec)
                                {
                                    if let Some(cur_file) = self.controller.current_file().map(str::to_string) {
                                        let is_local = !cur_file.contains("://")
                                            && std::path::Path::new(&cur_file).is_file();
                                        let bucket = ((sec / 2.0).round() as i64 * 2).max(0);
                                        let cache_key = (cur_file.clone(), bucket);

                                        if is_local
                                            && !self.seek_preview_textures.contains_key(&cache_key)
                                            && self.seek_preview_inflight.as_ref()
                                                != Some(&cache_key)
                                        {
                                            let worker = self.seek_preview_worker.get_or_insert_with(
                                                || {
                                                    let egui_ctx = ctx.clone();
                                                    muvrix_player::SeekPreviewWorker::start(
                                                        move || {
                                                            egui_ctx.request_repaint();
                                                        },
                                                    )
                                                },
                                            );
                                            self.seek_preview_inflight = Some(cache_key.clone());
                                            worker.request(cur_file.clone(), bucket, 192);
                                        }

                                        let half_card = 92.0;
                                        let card_x = mouse_pos.x.clamp(
                                            track_rect.min.x + half_card,
                                            (track_rect.max.x - half_card)
                                                .max(track_rect.min.x + half_card),
                                        );
                                        let cached_tex =
                                            self.seek_preview_textures.get(&cache_key);
                                        preview_shown = true;
                                        egui::Area::new(egui::Id::new("seek_preview_popup"))
                                            .fixed_pos(Pos2::new(
                                                card_x,
                                                track_rect.min.y - 10.0,
                                            ))
                                            .pivot(egui::Align2::CENTER_BOTTOM)
                                            .order(egui::Order::Tooltip)
                                            .interactable(false)
                                            .show(ctx, |ui| {
                                                egui::Frame::NONE
                                                    .fill(BrandPalette::ELEVATED_CARD)
                                                    .stroke(Stroke::new(
                                                        1.0_f32,
                                                        BrandPalette::BORDER_SLATE,
                                                    ))
                                                    .corner_radius(
                                                        crate::ui_components::RADIUS_CONTROL,
                                                    )
                                                    .inner_margin(egui::Margin::same(6))
                                                    .show(ui, |ui| {
                                                        ui.vertical_centered(|ui| {
                                                            if let Some(tex) = cached_tex {
                                                                ui.image((
                                                                    tex.id(),
                                                                    Vec2::new(160.0, 90.0),
                                                                ));
                                                            } else if is_local {
                                                                let (box_rect, _) = ui
                                                                    .allocate_exact_size(
                                                                        Vec2::new(160.0, 90.0),
                                                                        Sense::hover(),
                                                                    );
                                                                ui.painter().rect_filled(
                                                                    box_rect,
                                                                    4.0,
                                                                    BrandPalette::OBSIDIAN,
                                                                );
                                                                ui.painter().text(
                                                                    box_rect.center(),
                                                                    egui::Align2::CENTER_CENTER,
                                                                    "Preview...",
                                                                    egui::FontId::proportional(
                                                                        11.0,
                                                                    ),
                                                                    BrandPalette::SECONDARY_TEXT,
                                                                );
                                                            }
                                                            ui.label(
                                                                RichText::new(tooltip.clone())
                                                                    .size(11.5)
                                                                    .strong()
                                                                    .color(
                                                                        BrandPalette::PRIMARY_TEXT,
                                                                    ),
                                                            );
                                                        });
                                                    });
                                            });
                                    }
                                }
                            }
                            let response = if preview_shown {
                                response
                            } else {
                                response.on_hover_text(tooltip)
                            };

                            // Draw A-B loop highlighted region and boundary flags on slider track
                            if duration > 0.0 {
                                let painter = ui.painter();
                                let lime_col = BrandPalette::ELECTRIC_LIME;
                                match self.controller.ab_loop_state() {
                                    AbLoopState::Loop { a, b } => {
                                        let a_clamped = a.clamp(0.0, max_dur);
                                        let b_clamped = b.clamp(a_clamped, max_dur);
                                        let frac_a = (a_clamped / max_dur) as f32;
                                        let frac_b = (b_clamped / max_dur) as f32;
                                        let x_a =
                                            response.rect.min.x + frac_a * response.rect.width();
                                        let x_b =
                                            response.rect.min.x + frac_b * response.rect.width();

                                        // Highlighted filled loop range
                                        let loop_rect = Rect::from_min_max(
                                            Pos2::new(x_a, response.rect.min.y + 1.0),
                                            Pos2::new(x_b, response.rect.max.y - 1.0),
                                        );
                                        painter.rect_filled(
                                            loop_rect,
                                            2.0,
                                            BrandPalette::with_alpha(BrandPalette::ELECTRIC_LIME, 45),
                                        );
                                        painter.line_segment(
                                            [
                                                Pos2::new(x_a, response.rect.min.y + 1.0),
                                                Pos2::new(x_b, response.rect.min.y + 1.0),
                                            ],
                                            Stroke::new(
                                                1.0_f32,
                                                BrandPalette::with_alpha(BrandPalette::ELECTRIC_LIME, 160),
                                            ),
                                        );
                                        painter.line_segment(
                                            [
                                                Pos2::new(x_a, response.rect.max.y - 1.0),
                                                Pos2::new(x_b, response.rect.max.y - 1.0),
                                            ],
                                            Stroke::new(
                                                1.0_f32,
                                                BrandPalette::with_alpha(BrandPalette::ELECTRIC_LIME, 160),
                                            ),
                                        );

                                        // Point A marker and badge
                                        painter.line_segment(
                                            [
                                                Pos2::new(x_a, response.rect.min.y - 2.0),
                                                Pos2::new(x_a, response.rect.max.y + 2.0),
                                            ],
                                            Stroke::new(2.0_f32, lime_col),
                                        );
                                        painter.rect_filled(
                                            Rect::from_center_size(
                                                Pos2::new(x_a, response.rect.min.y - 5.0),
                                                Vec2::new(11.0, 10.0),
                                            ),
                                            2.0,
                                            lime_col,
                                        );
                                        painter.text(
                                            Pos2::new(x_a, response.rect.min.y - 5.0),
                                            egui::Align2::CENTER_CENTER,
                                            "A",
                                            egui::FontId::proportional(8.5),
                                            BrandPalette::OBSIDIAN,
                                        );

                                        // Point B marker and badge
                                        painter.line_segment(
                                            [
                                                Pos2::new(x_b, response.rect.min.y - 2.0),
                                                Pos2::new(x_b, response.rect.max.y + 2.0),
                                            ],
                                            Stroke::new(2.0_f32, lime_col),
                                        );
                                        painter.rect_filled(
                                            Rect::from_center_size(
                                                Pos2::new(x_b, response.rect.min.y - 5.0),
                                                Vec2::new(11.0, 10.0),
                                            ),
                                            2.0,
                                            lime_col,
                                        );
                                        painter.text(
                                            Pos2::new(x_b, response.rect.min.y - 5.0),
                                            egui::Align2::CENTER_CENTER,
                                            "B",
                                            egui::FontId::proportional(8.5),
                                            BrandPalette::OBSIDIAN,
                                        );
                                    }
                                    AbLoopState::PointA(a) => {
                                        let a_clamped = a.clamp(0.0, max_dur);
                                        let frac_a = (a_clamped / max_dur) as f32;
                                        let x_a =
                                            response.rect.min.x + frac_a * response.rect.width();

                                        // Point A marker and badge
                                        painter.line_segment(
                                            [
                                                Pos2::new(x_a, response.rect.min.y - 2.0),
                                                Pos2::new(x_a, response.rect.max.y + 2.0),
                                            ],
                                            Stroke::new(2.0_f32, lime_col),
                                        );
                                        painter.rect_filled(
                                            Rect::from_center_size(
                                                Pos2::new(x_a, response.rect.min.y - 5.0),
                                                Vec2::new(11.0, 10.0),
                                            ),
                                            2.0,
                                            lime_col,
                                        );
                                        painter.text(
                                            Pos2::new(x_a, response.rect.min.y - 5.0),
                                            egui::Align2::CENTER_CENTER,
                                            "A",
                                            egui::FontId::proportional(8.5),
                                            BrandPalette::OBSIDIAN,
                                        );
                                    }
                                    AbLoopState::None => {}
                                }
                            }

                            // Draw visual chapter marks on slider track echoing logo notches
                            let chapters = self.controller.chapters();
                            if duration > 0.0 && !chapters.is_empty() {
                                let painter = ui.painter();
                                let notch_col = BrandPalette::accent_color(self.accent_color);
                                for ch in chapters {
                                    let frac = (ch.time / duration).clamp(0.0, 1.0) as f32;
                                    let x = response.rect.min.x + frac * response.rect.width();
                                    painter.line_segment(
                                        [
                                            Pos2::new(x, response.rect.min.y + 1.0),
                                            Pos2::new(x, response.rect.max.y - 1.0),
                                        ],
                                        Stroke::new(2.0_f32, notch_col),
                                    );
                                    painter.circle_filled(
                                        Pos2::new(x, response.rect.min.y - 1.5),
                                        2.5,
                                        notch_col,
                                    );
                                }
                            }

                            // Draw visual bookmark pins on slider track
                            if duration > 0.0 && !self.active_bookmarks.is_empty() {
                                let painter = ui.painter();
                                for bm in &self.active_bookmarks {
                                    let frac =
                                        (bm.timestamp_seconds() / duration).clamp(0.0, 1.0) as f32;
                                    let x = response.rect.min.x + frac * response.rect.width();
                                    painter.line_segment(
                                        [
                                            Pos2::new(x, response.rect.min.y),
                                            Pos2::new(x, response.rect.max.y),
                                        ],
                                        Stroke::new(2.5_f32, BrandPalette::BOOKMARK),
                                    );
                                    let head = vec![
                                        Pos2::new(x, response.rect.min.y - 4.0),
                                        Pos2::new(x + 4.0, response.rect.min.y + 1.0),
                                        Pos2::new(x, response.rect.min.y + 6.0),
                                        Pos2::new(x - 4.0, response.rect.min.y + 1.0),
                                    ];
                                    painter.add(Shape::convex_polygon(
                                        head,
                                        BrandPalette::BOOKMARK,
                                        Stroke::new(1.0_f32, BrandPalette::BOOKMARK_EDGE),
                                    ));
                                }
                            }

                            // Draw demuxer/stream buffer range on slider track
                            let cache_time = self.slow_metrics.snapshot().demuxer_cache_time;
                            if duration > 0.0 && cache_time > time_pos {
                                let painter = ui.painter();
                                let frac_cur = (time_pos / max_dur).clamp(0.0, 1.0) as f32;
                                let frac_buf = (cache_time / max_dur).clamp(0.0, 1.0) as f32;
                                let x_start =
                                    response.rect.min.x + frac_cur * response.rect.width();
                                let x_end = response.rect.min.x + frac_buf * response.rect.width();
                                if x_end > x_start {
                                    let buf_rect = Rect::from_min_max(
                                        Pos2::new(x_start, response.rect.center().y - 2.5),
                                        Pos2::new(x_end, response.rect.center().y + 2.5),
                                    );
                                    painter.rect_filled(
                                        buf_rect,
                                        1.5_f32,
                                        BrandPalette::with_alpha(BrandPalette::BUFFER_RANGE, 150),
                                    );
                                }
                            }

                            if response.drag_started() {
                                self.is_seeking = true;
                                self.seek_target = if let Some((_, ch_time)) = hovered_chapter {
                                    ch_time
                                } else if let Some(ab_pt) = hovered_ab_point {
                                    ab_pt
                                } else {
                                    slider_val
                                };
                            }
                            if response.dragged() {
                                self.seek_target = slider_val;
                            }
                            if response.drag_stopped() {
                                if let Some((ch_idx, ch_time)) = hovered_chapter {
                                    let _ = self.controller.seek(ch_time, SeekMode::Absolute);
                                    let _ = self.controller.set_chapter(ch_idx);
                                } else if let Some(ab_pt) = hovered_ab_point {
                                    let _ = self.controller.seek(ab_pt, SeekMode::Absolute);
                                } else {
                                    let _ =
                                        self.controller.seek(self.seek_target, SeekMode::Absolute);
                                }
                                self.is_seeking = false;
                            }
                            if response.clicked() {
                                if let Some((ch_idx, ch_time)) = hovered_chapter {
                                    let _ = self.controller.seek(ch_time, SeekMode::Absolute);
                                    let _ = self.controller.set_chapter(ch_idx);
                                } else if let Some(ab_pt) = hovered_ab_point {
                                    let _ = self.controller.seek(ab_pt, SeekMode::Absolute);
                                } else {
                                    let click_sec = if let Some(sec) = hover_sec {
                                        sec
                                    } else {
                                        slider_val
                                    };
                                    let _ = self.controller.seek(click_sec, SeekMode::Absolute);
                                }
                            }

                            // Duration / Remaining timestamp toggle — click to switch Total vs -Remaining
                            let dur_display = if self.show_remaining_time && duration > 0.0 {
                                format!("-{remaining_str}")
                            } else {
                                dur_str.clone()
                            };
                            let dur_resp = ui
                                .add_sized(
                                    [dur_w, 24.0],
                                    egui::Label::new(
                                        RichText::new(dur_display)
                                            .monospace()
                                            .size(16.0)
                                            .color(BrandPalette::PRIMARY_TEXT.gamma_multiply(0.82)),
                                    )
                                    .sense(Sense::click())
                                    .selectable(false),
                                )
                                .on_hover_text(format!(
                                    "Duration: {} | Remaining: -{}\nClick to toggle display",
                                    dur_str, remaining_str
                                ));
                            if dur_resp.clicked() {
                                self.show_remaining_time = !self.show_remaining_time;
                            }
                        });

                        // -------------------------------------------------------------
                        // Row 2: one horizontal band.
                        //   left third  → queue, mute, volume
                        //   middle third→ Previous, Rewind, Play/Pause, Forward, Next
                        //   right third → audio, subtitles, speed, Video View,
                        //                 screenshot, more
                        // Three equal thirds put the transport cluster exactly on the
                        // video centre line at every width; nothing re-flows on hover.
                        // -------------------------------------------------------------
                        ui.add_space(2.0);
                        let band_w = ui.available_width();
                        let third = (band_w / 3.0).max(1.0);
                        // Responsive tiers: a 3-way band cannot hold every
                        // control at 800 px without collisions, so the least
                        // used buttons retreat into the overflow popover.
                        let compact = band_w < 1000.0;
                        let narrow = band_w < 820.0;

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;

                            // ---- Left third --------------------------------------
                            let left_slot = ui.allocate_ui_with_layout(
                                egui::vec2(third, 44.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let playlist_tip = self
                                        .keybindings
                                        .with_label("Playlist", PlayerAction::TogglePlaylistDrawer);
                                    if !self.is_cinema_mode
                                        && icons::icon_button_sized(
                                            ui,
                                            Icon::Playlist,
                                            Vec2::new(28.0, 26.0),
                                            &playlist_tip,
                                        )
                                        .clicked()
                                    {
                                        self.show_playlist_drawer = !self.show_playlist_drawer;
                                    }

                                    let (mute_icon, mute_label) = if self.controller.is_muted() {
                                        (Icon::VolumeMuted, "Unmute")
                                    } else if self.controller.volume() < 40.0 {
                                        (Icon::VolumeLow, "Mute")
                                    } else {
                                        (Icon::VolumeHigh, "Mute")
                                    };
                                    let mute_tip = self
                                        .keybindings
                                        .with_label(mute_label, PlayerAction::ToggleMute);
                                    if icons::icon_button_sized(
                                        ui,
                                        mute_icon,
                                        Vec2::new(26.0, 26.0),
                                        &mute_tip,
                                    )
                                    .clicked()
                                    {
                                        self.execute_player_action(PlayerAction::ToggleMute, ctx);
                                    }

                                    let mut vol = self.controller.volume();
                                    let max_volume = self.controller.volume_boost_max().max(100.0);
                                    let vol_w = if deck_width < 1100.0 { 48.0 } else { 84.0 };
                                    let vol_res = ui
                                        .add_sized(
                                            [vol_w, 16.0],
                                            egui::Slider::new(&mut vol, 0.0..=max_volume)
                                                .show_value(false),
                                        )
                                        .on_hover_text("Volume — scroll over the video also works");
                                    if vol_res.changed() {
                                        let _ = self.controller.set_volume(vol);
                                    }
                                    if !narrow {
                                        ui.add_sized(
                                            [34.0, 18.0],
                                            egui::Label::new(
                                                RichText::new(format!("{:.0}%", vol))
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(BrandPalette::MUTED_TEXT),
                                            )
                                            .selectable(false),
                                        );
                                    }
                                },
                            );
                            // Content-sized children used to pull the middle
                            // third left; pad the slot back out to a true third.
                            ui.add_space((third - left_slot.response.rect.width()).max(0.0));

                            // ---- Middle third: transport, exactly centred --------
                            // The cluster must fit inside its third at the
                            // 640 px minimum window; a fixed 232 px cluster
                            // overflowed into the right-hand controls.
                            let transport_compact = third < 250.0;
                            let (nav_sz, seek_sz, play_sz, gap, cluster_w) =
                                if transport_compact {
                                    (26.0, 28.0, 44.0, 6.0, 176.0)
                                } else {
                                    (30.0, 32.0, 52.0, 12.0, 224.0)
                                };
                            let mid_slot = ui.allocate_ui_with_layout(
                                egui::vec2(third, 44.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add_space(((third - cluster_w) * 0.5).max(0.0));

                                    let hint_prev =
                                        self.keybindings.hint(PlayerAction::PreviousMedia);
                                    if icons::icon_button_sized(
                                        ui,
                                        Icon::SkipPrevious,
                                        Vec2::new(nav_sz, nav_sz),
                                        &format!("Previous chapter / track ({hint_prev})"),
                                    )
                                    .clicked()
                                    {
                                        if !self.controller.chapters().is_empty() {
                                            self.execute_player_action(
                                                PlayerAction::PreviousChapter,
                                                ctx,
                                            );
                                        } else {
                                            self.execute_player_action(
                                                PlayerAction::PreviousMedia,
                                                ctx,
                                            );
                                        }
                                    }

                                    ui.add_space(gap);

                                    let hint_back =
                                        self.keybindings.hint(PlayerAction::SeekBackwardMedium);
                                    if icons::icon_button_sized(
                                        ui,
                                        Icon::SeekBackward,
                                        Vec2::new(seek_sz, nav_sz),
                                        &format!("Back {:.0}s ({hint_back})", self.skip_seconds),
                                    )
                                    .clicked()
                                    {
                                        self.seek_relative(-self.skip_seconds);
                                        self.push_osd(format!("Back {:.0}s", self.skip_seconds));
                                    }

                                    ui.add_space(gap);

                                    let (play_icon, play_tip) = match self.controller.state() {
                                        PlaybackState::Playing => (Icon::Pause, "Pause (Space)"),
                                        _ => (Icon::Play, "Play (Space)"),
                                    };
                                    if icons::electric_play_button(
                                        ui,
                                        play_icon,
                                        Vec2::new(play_sz, play_sz * 0.73),
                                        play_tip,
                                    )
                                    .clicked()
                                    {
                                        self.execute_player_action(PlayerAction::PlayPause, ctx);
                                    }

                                    ui.add_space(gap);

                                    let hint_fwd =
                                        self.keybindings.hint(PlayerAction::SeekForwardMedium);
                                    if icons::icon_button_sized(
                                        ui,
                                        Icon::SeekForward,
                                        Vec2::new(seek_sz, nav_sz),
                                        &format!("Forward {:.0}s ({hint_fwd})", self.skip_seconds),
                                    )
                                    .clicked()
                                    {
                                        self.seek_relative(self.skip_seconds);
                                        self.push_osd(format!("Forward {:.0}s", self.skip_seconds));
                                    }

                                    ui.add_space(gap);

                                    let hint_next = self.keybindings.hint(PlayerAction::NextMedia);
                                    if icons::icon_button_sized(
                                        ui,
                                        Icon::SkipNext,
                                        Vec2::new(nav_sz, nav_sz),
                                        &format!("Next chapter / track ({hint_next})"),
                                    )
                                    .clicked()
                                    {
                                        if !self.controller.chapters().is_empty() {
                                            self.execute_player_action(
                                                PlayerAction::NextChapter,
                                                ctx,
                                            );
                                        } else {
                                            self.execute_player_action(
                                                PlayerAction::NextMedia,
                                                ctx,
                                            );
                                        }
                                    }
                                },
                            );
                            ui.add_space((third - mid_slot.response.rect.width()).max(0.0));

                            // ---- Right third -------------------------------------
                            ui.allocate_ui_with_layout(
                                egui::vec2(third, 44.0),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    // Overflow: advanced controls (frame stepping, jog,
                                    // sync, sleep timer) live in one anchored popover.
                                    if icons::icon_button_sized(
                                        ui,
                                        Icon::More,
                                        Vec2::new(28.0, 26.0),
                                        "More playback controls",
                                    )
                                    .clicked()
                                    {
                                        self.player_more_overflow_open =
                                            !self.player_more_overflow_open;
                                        self.player_view_menu_open = false;
                                    }

                                    if !compact
                                        && icons::icon_button_sized(
                                            ui,
                                            Icon::Screenshot,
                                            Vec2::new(26.0, 26.0),
                                            &format!(
                                                "Screenshot ({})",
                                                self.keybindings.hint(PlayerAction::Screenshot)
                                            ),
                                        )
                                        .clicked()
                                    {
                                        self.execute_player_action(PlayerAction::Screenshot, ctx);
                                    }

                                    if !compact {
                                        let view_open = self.player_view_menu_open;
                                        let aspect_label = crate::app::actions::aspect_label_from_raw(
                                            &self.slow_metrics.snapshot().aspect_override,
                                        );
                                        if icons::icon_button_sized(
                                            ui,
                                            Icon::AspectRatio,
                                            Vec2::new(28.0, 26.0),
                                            &format!(
                                                "Video view — aspect, crop, fit, zoom ({aspect_label})"
                                            ),
                                        )
                                        .clicked()
                                        {
                                            self.player_view_menu_open =
                                                !self.player_view_menu_open;
                                            self.player_more_overflow_open = false;
                                        }
                                        let _ = view_open;
                                    }

                                    if !narrow {
                                        self.speed_menu(ui);
                                    }
                                    self.subtitle_track_menu(ui);
                                    self.audio_track_menu(ui);
                                    if !narrow {
                                        self.video_track_menu(ui);
                                    }
                                },
                            );
                        });

                        // Advanced deck (chapters, A-B, repeat, bookmarks) is reached
                        // through the overflow popover; keeping it out of the deck is
                        // what makes the HUD ~90 px rather than ~290 px tall.
                    });
                self.deck_rect = Some(deck.response.rect);
            });

        self.render_player_top_overlay(ctx);
        self.render_player_view_popover(ctx);
        self.render_playback_stats(ctx);
        self.render_sync_panel(ctx);
        self.render_online_subtitle_modal(ctx);
        self.render_devices_and_cast_modal(ctx);
        self.render_osd(ctx);

        // ---------------------------------------------------------------------
        // 3. Central Video Viewport with Interactive Overlay Cards
        // ---------------------------------------------------------------------
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                let available_size = ui.available_size();
                if available_size.x <= 1.0 || available_size.y <= 1.0 {
                    return;
                }

                // Sense clicks, double-clicks, middle/side buttons, scroll wheel, and trackpad pinch
                let (rect, response) = ui.allocate_exact_size(available_size, Sense::click());

                if response.double_clicked() {
                    let act = self.mouse_bindings.double_click;
                    self.execute_mouse_action(act, ctx);
                } else if response.clicked() && *self.controller.state() != PlaybackState::Idle {
                    let act = self.mouse_bindings.single_click;
                    self.execute_mouse_action(act, ctx);
                } else if response.middle_clicked() {
                    let act = self.mouse_bindings.middle_click;
                    self.execute_mouse_action(act, ctx);
                }

                if response.hovered() {
                    let (
                        discrete_dx,
                        discrete_dy,
                        point_dx,
                        point_dy,
                        zoom_delta,
                        back_pressed,
                        fwd_pressed,
                    ) = ctx.input(|i| {
                        let mut d_x = 0.0_f32;
                        let mut d_y = 0.0_f32;
                        let mut p_x = 0.0_f32;
                        let mut p_y = 0.0_f32;
                        for ev in &i.events {
                            if let egui::Event::MouseWheel { unit, delta, .. } = ev {
                                match unit {
                                    egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => {
                                        d_x += delta.x;
                                        d_y += delta.y;
                                    }
                                    egui::MouseWheelUnit::Point => {
                                        p_x += delta.x;
                                        p_y += delta.y;
                                    }
                                }
                            }
                        }
                        if d_x == 0.0 && d_y == 0.0 && p_x == 0.0 && p_y == 0.0 {
                            p_x = i.smooth_scroll_delta.x;
                            p_y = i.smooth_scroll_delta.y;
                        }
                        (
                            d_x,
                            d_y,
                            p_x,
                            p_y,
                            i.zoom_delta(),
                            i.pointer.button_pressed(egui::PointerButton::Extra1),
                            i.pointer.button_pressed(egui::PointerButton::Extra2),
                        )
                    });
                    if back_pressed {
                        let act = self.mouse_bindings.side_back;
                        self.execute_mouse_action(act, ctx);
                    }
                    if fwd_pressed {
                        let act = self.mouse_bindings.side_forward;
                        self.execute_mouse_action(act, ctx);
                    }
                    if self.mouse_bindings.pinch_to_zoom && (zoom_delta - 1.0).abs() > 0.01 {
                        self.video_settings.zoom =
                            (self.video_settings.zoom + (zoom_delta as f64).ln()).clamp(-1.0, 2.0);
                        self.apply_video_enhancements();
                        self.push_osd(format!("Zoom: {:.2}", self.video_settings.zoom));
                    }

                    let wheel_y_dir = if self.mouse_bindings.invert_wheel_y {
                        -1.0_f32
                    } else {
                        1.0_f32
                    };
                    let vol_step = self.mouse_bindings.wheel_volume_step.clamp(0.5, 25.0);
                    let seek_secs = self.mouse_bindings.wheel_seek_secs.clamp(1.0, 120.0);

                    // Accumulate smooth trackpad Point events into bounded steps and
                    // optionally detect rapid horizontal 2-finger flicks.
                    let now = std::time::Instant::now();
                    if self
                        .trackpad_last_scroll_at
                        .map(|t| now.duration_since(t) > std::time::Duration::from_millis(220))
                        .unwrap_or(true)
                    {
                        self.trackpad_accum_x = 0.0;
                        self.trackpad_accum_y = 0.0;
                    }
                    let mut trackpad_step_x = 0.0_f32;
                    let mut trackpad_step_y = 0.0_f32;
                    if point_dx.abs() > 0.01 || point_dy.abs() > 0.01 {
                        self.trackpad_last_scroll_at = Some(now);
                        match classify_trackpad_point_delta(
                            &mut self.trackpad_accum_x,
                            &mut self.trackpad_accum_y,
                            point_dx,
                            point_dy,
                            self.mouse_bindings.trackpad_swipe_track,
                            self.trackpad_last_swipe_at
                                .map(|t| {
                                    now.duration_since(t) > std::time::Duration::from_millis(320)
                                })
                                .unwrap_or(true),
                        ) {
                            TrackpadGestureOutput::SwipeNext => {
                                self.trackpad_last_swipe_at = Some(now);
                                let _ = self.controller.playlist_next();
                                self.controller.prefetch_next_track();
                                self.push_osd("Next Track (Swipe)");
                            }
                            TrackpadGestureOutput::SwipePrev => {
                                self.trackpad_last_swipe_at = Some(now);
                                let _ = self.controller.playlist_prev();
                                self.controller.prefetch_next_track();
                                self.push_osd("Previous Track (Swipe)");
                            }
                            TrackpadGestureOutput::ScrollSteps { step_x, step_y } => {
                                trackpad_step_x = step_x;
                                trackpad_step_y = step_y;
                            }
                        }
                    }

                    let eff_dy = if discrete_dy.abs() > 0.01 {
                        discrete_dy * wheel_y_dir
                    } else {
                        trackpad_step_y * wheel_y_dir
                    };
                    let eff_dx = if discrete_dx.abs() > 0.01 {
                        discrete_dx
                    } else {
                        trackpad_step_x
                    };

                    if eff_dy.abs() > 0.01 {
                        match self.mouse_bindings.wheel_vertical {
                            muvrix_player::WheelAction::None => {}
                            muvrix_player::WheelAction::Volume => {
                                let step = if eff_dy > 0.0 { vol_step } else { -vol_step };
                                let _ = self.controller.adjust_volume(step);
                                self.push_osd(format!("Volume: {:.0}%", self.controller.volume()));
                            }
                            muvrix_player::WheelAction::Seek => {
                                let delta = if eff_dy > 0.0 { seek_secs } else { -seek_secs };
                                let _ = self.controller.seek_relative(delta);
                                self.push_osd(format!(
                                    "Seek {}",
                                    if delta > 0.0 {
                                        format!("+{delta:.0}s")
                                    } else {
                                        format!("{delta:.0}s")
                                    }
                                ));
                            }
                            muvrix_player::WheelAction::Speed => {
                                self.execute_player_action(
                                    if eff_dy > 0.0 {
                                        PlayerAction::SpeedIncrease
                                    } else {
                                        PlayerAction::SpeedDecrease
                                    },
                                    ctx,
                                );
                            }
                        }
                    } else if eff_dx.abs() > 0.01 {
                        match self.mouse_bindings.wheel_horizontal {
                            muvrix_player::WheelAction::None => {}
                            muvrix_player::WheelAction::Seek => {
                                let delta = if eff_dx > 0.0 { seek_secs } else { -seek_secs };
                                let _ = self.controller.seek_relative(delta);
                                self.push_osd(format!(
                                    "Seek {}",
                                    if delta > 0.0 {
                                        format!("+{delta:.0}s")
                                    } else {
                                        format!("{delta:.0}s")
                                    }
                                ));
                            }
                            muvrix_player::WheelAction::Volume => {
                                let step = if eff_dx > 0.0 { vol_step } else { -vol_step };
                                let _ = self.controller.adjust_volume(step);
                                self.push_osd(format!("Volume: {:.0}%", self.controller.volume()));
                            }
                            muvrix_player::WheelAction::Speed => {
                                self.execute_player_action(
                                    if eff_dx > 0.0 {
                                        PlayerAction::SpeedIncrease
                                    } else {
                                        PlayerAction::SpeedDecrease
                                    },
                                    ctx,
                                );
                            }
                        }
                    }
                }

                response.context_menu(|ui| self.player_context_menu(ui, ctx));

                // Render video quad via libmpv OpenGL FBO
                let render_engine = self.render_engine.clone();
                let callback = egui_glow::CallbackFn::new(move |info, painter| {
                    let mut engine = render_engine.lock().unwrap();
                    let viewport_px = info.viewport_in_pixels();
                    unsafe {
                        engine.paint(
                            painter.gl(),
                            painter,
                            [
                                viewport_px.left_px,
                                viewport_px.from_bottom_px,
                                viewport_px.width_px,
                                viewport_px.height_px,
                            ],
                        );
                    }
                });

                ui.painter().add(egui::PaintCallback {
                    rect,
                    callback: Arc::new(callback),
                });

                // Interactive Resume Playback Prompt Banner (Feature Group C)
                if let Some((_, pos)) = self.pending_resume_prompt {
                    let time_str = format_timestamp(pos);

                    let banner_w = 460.0_f32.min(rect.width() - 32.0);
                    let banner_rect = Rect::from_min_size(
                        Pos2::new(rect.center().x - banner_w * 0.5, rect.min.y + 64.0),
                        Vec2::new(banner_w, 42.0),
                    );

                    ui.painter().rect(
                        banner_rect,
                        6.0_f32,
                        BrandPalette::with_alpha(BrandPalette::SECONDARY_BG, 235),
                        Stroke::new(1.0_f32, BrandPalette::ACCENT_BLUE),
                        StrokeKind::Inside,
                    );

                    let mut banner_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(banner_rect.shrink(6.0))
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );

                    icons::icon_label(
                        &mut banner_ui,
                        Icon::History,
                        16.0,
                        BrandPalette::ACCENT_BLUE,
                    );
                    banner_ui.add_space(4.0);
                    banner_ui.label(
                        RichText::new(format!("Resume from {time_str}?"))
                            .strong()
                            .size(12.5)
                            .color(BrandPalette::PRIMARY_TEXT),
                    );

                    banner_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Dismiss [x]").clicked() {
                            self.pending_resume_prompt = None;
                        }
                        if ui.button("Start 00:00").clicked() {
                            let _ = self.controller.seek(0.0, SeekMode::Absolute);
                            self.pending_resume_prompt = None;
                        }
                        if ui
                            .button(
                                RichText::new("Resume")
                                    .strong()
                                    .color(BrandPalette::ACCENT_BLUE),
                            )
                            .clicked()
                        {
                            let _ = self.controller.seek(pos, SeekMode::Absolute);
                            let _ = self.controller.play();
                            self.pending_resume_prompt = None;
                        }
                    });
                }

                // Streaming Auto-Reconnect & Buffering Warning Badge (Phase D7)
                if self.controller.is_stream_reconnecting() {
                    let recon_w = 340.0_f32.min(rect.width() - 32.0);
                    let recon_rect = Rect::from_min_size(
                        Pos2::new(rect.center().x - recon_w * 0.5, rect.min.y + 24.0),
                        Vec2::new(recon_w, 36.0),
                    );
                    ui.painter().rect(
                        recon_rect,
                        6.0_f32,
                        BrandPalette::DARK_AMBER_BG,
                        Stroke::new(1.5_f32, BrandPalette::WARN_ORANGE),
                        StrokeKind::Inside,
                    );
                    let mut recon_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(recon_rect.shrink(6.0))
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    icons::icon_label(
                        &mut recon_ui,
                        Icon::Warning,
                        16.0,
                        BrandPalette::WARN_ORANGE,
                    );
                    recon_ui.add_space(6.0);
                    let badge_text = if let Some(telemetry) = self.controller.stream_telemetry() {
                        match telemetry.current_state() {
                            muvrix_player::RecoveryState::Reconnecting {
                                attempt,
                                max_attempts,
                            } => {
                                format!("Reconnecting stream... (attempt {attempt}/{max_attempts})")
                            }
                            muvrix_player::RecoveryState::Failed(msg) => {
                                format!("Stream failed: {msg}")
                            }
                            _ => "Reconnecting stream...".to_string(),
                        }
                    } else if self.controller.is_paused_for_cache() {
                        "Buffering network stream...".to_string()
                    } else {
                        "Reconnecting stream...".to_string()
                    };
                    recon_ui.label(
                        RichText::new(badge_text)
                            .strong()
                            .size(12.0)
                            .color(BrandPalette::GOLD),
                    );
                }

                // Contextual Overlays for player states
                match self.controller.state() {
                    PlaybackState::Idle => {
                        let center_pos = rect.center();
                        let card_width = 540.0_f32.min(rect.width() - 32.0);
                        let card_height = 430.0_f32.min(rect.height() - 32.0);
                        let card_rect = egui::Rect::from_center_size(
                            center_pos,
                            Vec2::new(card_width, card_height),
                        );

                        // High contrast welcome card container
                        let (card_bg, card_border) = if self.theme_mode == ThemeMode::Obsidian {
                            (BrandPalette::OBSIDIAN, BrandPalette::SLATE_BORDER)
                        } else {
                            (
                                BrandPalette::with_alpha(BrandPalette::SECONDARY_BG, 235),
                                BrandPalette::BORDER_SLATE,
                            )
                        };
                        ui.painter().rect(
                            card_rect,
                            10.0_f32,
                            card_bg,
                            Stroke::new(1.5_f32, card_border),
                            egui::StrokeKind::Inside,
                        );

                        let mut child_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(card_rect.shrink(18.0))
                                .layout(egui::Layout::top_down(egui::Align::Center)),
                        );
                        child_ui.add_space(4.0);
                        let logo_tex = self.ensure_logo_texture(child_ui.ctx());
                        branding::render_logo(&mut child_ui, logo_tex, 96.0);
                        child_ui.add_space(8.0);
                        child_ui.label(
                            RichText::new("Muvrix Media Player")
                                .strong()
                                .size(19.0)
                                .color(BrandPalette::IVORY_TEXT),
                        );
                        child_ui.add_space(3.0);
                        child_ui.label(
                            RichText::new("Lightweight hardware-accelerated desktop media player")
                                .size(12.5)
                                .color(BrandPalette::MUTED_TEXT),
                        );
                        child_ui.add_space(8.0);

                        // Status badge: Ready to Play
                        child_ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Ready to play")
                                    .size(12.0)
                                    .color(BrandPalette::ELECTRIC_LIME),
                            );
                        });
                        child_ui.add_space(10.0);

                        // Action buttons row: Open File, Open Stream URL, Browse Library
                        child_ui.horizontal(|ui| {
                            if icons::primary_icon_button_text(
                                ui,
                                Icon::FolderOpen,
                                "Open File",
                                "Open video or audio file from disk (Ctrl+O)",
                            )
                            .clicked()
                            {
                                self.open_file_dialog();
                            }

                            let url_btn_text = if self.player_empty_url_input_open {
                                "Close URL [x]"
                            } else {
                                "Open Stream URL..."
                            };
                            let url_tip = self.keybindings.with_label(
                                "Toggle network stream URL input",
                                PlayerAction::OpenStreamUrl,
                            );
                            if icons::icon_text_button(ui, Icon::Search, url_btn_text, &url_tip)
                                .clicked()
                            {
                                self.player_empty_url_input_open =
                                    !self.player_empty_url_input_open;
                            }

                            if icons::icon_text_button(
                                ui,
                                Icon::FolderOpen,
                                "Browse Library",
                                "Switch to media library collections",
                            )
                            .clicked()
                            {
                                self.current_view = AppView::Library;
                            }
                        });

                        // Inline URL input when toggled open
                        if self.player_empty_url_input_open {
                            child_ui.add_space(6.0);
                            child_ui.horizontal(|ui| {
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut self.path_input)
                                        .hint_text("Enter stream URL (http/https/rtmp/rtsp)...")
                                        .desired_width(280.0),
                                );
                                if (ui.button("Load Stream").clicked()
                                    || (te.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                                    && !self.path_input.trim().is_empty()
                                {
                                    let path = self.path_input.clone();
                                    self.load_file(&path);
                                    self.player_empty_url_input_open = false;
                                }
                            });
                        }

                        child_ui.add_space(10.0);

                        // Supported format pills
                        child_ui.horizontal_wrapped(|ui| {
                            for fmt in &["MP4", "MKV", "WebM", "AVI", "MOV", "FLAC", "MP3", "AAC"] {
                                egui::Frame::NONE
                                    .fill(BrandPalette::SLATE_SURFACE)
                                    .stroke(egui::Stroke::new(1.0_f32, BrandPalette::BORDER_SLATE))
                                    .corner_radius(crate::ui_components::RADIUS_CONTROL)
                                    .inner_margin(egui::Margin::symmetric(6, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(*fmt)
                                                .size(12.0)
                                                .color(BrandPalette::SECONDARY_TEXT),
                                        );
                                    });
                            }
                        });

                        child_ui.add_space(8.0);

                        // Keyboard Shortcuts Cheatsheet Card
                        egui::Frame::NONE
                            .fill(BrandPalette::with_alpha(BrandPalette::OBSIDIAN, 180))
                            .stroke(egui::Stroke::new(1.0_f32, BrandPalette::BORDER_SUBTLE))
                            .corner_radius(crate::ui_components::RADIUS_CONTROL)
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(&mut child_ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let render_hint = |ui: &mut egui::Ui, key: &str, desc: &str| {
                                        ui.label(
                                            RichText::new(key)
                                                .monospace()
                                                .size(10.0)
                                                .strong()
                                                .color(BrandPalette::ELECTRIC_LIME),
                                        );
                                        ui.label(
                                            RichText::new(desc)
                                                .size(10.0)
                                                .color(BrandPalette::MUTED_TEXT),
                                        );
                                        ui.add_space(6.0);
                                    };
                                    let hint_pairs: [(&str, String); 8] = [
                                        (
                                            "Play/Pause",
                                            self.keybindings.hint(PlayerAction::PlayPause),
                                        ),
                                        (
                                            "Seek",
                                            match (
                                                self.keybindings
                                                    .hint(PlayerAction::SeekBackwardShort),
                                                self.keybindings
                                                    .hint(PlayerAction::SeekForwardShort),
                                            ) {
                                                (b, f) if !b.is_empty() || !f.is_empty() => {
                                                    format!("{b}/{f}")
                                                }
                                                _ => String::new(),
                                            },
                                        ),
                                        (
                                            "Vol",
                                            match (
                                                self.keybindings.hint(PlayerAction::VolumeDown),
                                                self.keybindings.hint(PlayerAction::VolumeUp),
                                            ) {
                                                (d, u) if !d.is_empty() || !u.is_empty() => {
                                                    format!("{d}/{u}")
                                                }
                                                _ => String::new(),
                                            },
                                        ),
                                        ("Mute", self.keybindings.hint(PlayerAction::ToggleMute)),
                                        (
                                            "Fullscreen",
                                            self.keybindings.hint(PlayerAction::ToggleFullscreen),
                                        ),
                                        (
                                            "A-B Loop",
                                            self.keybindings.hint(PlayerAction::ToggleAbLoop),
                                        ),
                                        (
                                            "Queue",
                                            self.keybindings
                                                .hint(PlayerAction::TogglePlaylistDrawer),
                                        ),
                                        ("URL", self.keybindings.hint(PlayerAction::OpenStreamUrl)),
                                    ];
                                    for (desc, key) in hint_pairs {
                                        if !key.is_empty() {
                                            render_hint(ui, &key, desc);
                                        }
                                    }
                                });
                            });
                    }
                    PlaybackState::Loading | PlaybackState::Buffering => {
                        let center_pos = rect.center();
                        let card_rect =
                            egui::Rect::from_center_size(center_pos, Vec2::new(300.0, 115.0));
                        ui.painter().rect(
                            card_rect,
                            6.0_f32,
                            BrandPalette::with_alpha(BrandPalette::SECONDARY_BG, 225),
                            Stroke::new(1.0_f32, BrandPalette::BORDER_SLATE),
                            egui::StrokeKind::Inside,
                        );
                        let mut child_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(card_rect.shrink(12.0))
                                .layout(egui::Layout::top_down(egui::Align::Center)),
                        );
                        child_ui.add_space(8.0);

                        let is_loading = *self.controller.state() == PlaybackState::Loading;
                        child_ui.label(
                            RichText::new(if is_loading {
                                "Loading Media..."
                            } else {
                                "Buffering..."
                            })
                            .strong()
                            .size(15.0)
                            .color(BrandPalette::GOLD),
                        );
                        child_ui.add_space(6.0);
                        let file_hint = self
                            .controller
                            .current_file()
                            .map(|f| {
                                std::path::Path::new(f)
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or(f)
                            })
                            .unwrap_or("Please wait");
                        child_ui.label(
                            RichText::new(file_hint)
                                .size(12.0)
                                .color(BrandPalette::PRIMARY_TEXT),
                        );
                    }
                    PlaybackState::Error(err) => {
                        let center_pos = rect.center();
                        let card_rect =
                            egui::Rect::from_center_size(center_pos, Vec2::new(460.0, 200.0));
                        ui.painter().rect(
                            card_rect,
                            8.0_f32,
                            BrandPalette::DARK_RED_BG,
                            Stroke::new(1.5_f32, BrandPalette::DANGER_RED),
                            egui::StrokeKind::Inside,
                        );

                        let mut child_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(card_rect.shrink(16.0))
                                .layout(egui::Layout::top_down(egui::Align::Center)),
                        );
                        child_ui.add_space(4.0);
                        child_ui.horizontal(|ui| {
                            icons::icon_label(ui, Icon::Warning, 18.0, BrandPalette::DANGER_RED);
                            ui.label(
                                RichText::new("Playback Error")
                                    .strong()
                                    .size(16.0)
                                    .color(BrandPalette::DANGER_RED),
                            );
                        });
                        child_ui.add_space(8.0);
                        child_ui.label(RichText::new(err).size(12.0).color(BrandPalette::PINK));
                        child_ui.add_space(14.0);
                        child_ui.horizontal(|ui| {
                            if ui
                                .button(RichText::new("Open Another File...").strong())
                                .clicked()
                            {
                                self.open_file_dialog();
                            }
                            if ui.button("Dismiss").clicked() {
                                let _ = self.controller.stop();
                            }
                        });
                    }
                    PlaybackState::Ended => {
                        let next_item_title = if !self.up_next_cancelled
                            && self.controller.repeat_mode() == RepeatMode::Off
                        {
                            let playlist = self.controller.playlist();
                            self.controller
                                .playlist_pos()
                                .and_then(|pos| pos.checked_add(1))
                                .and_then(|next_idx| playlist.get(next_idx))
                                .map(|item| {
                                    item.title
                                        .clone()
                                        .filter(|t| !t.trim().is_empty())
                                        .unwrap_or_else(|| item.filename.clone())
                                })
                        } else {
                            None
                        };

                        if let Some(next_title) = next_item_title {
                            let started = *self
                                .up_next_countdown_started
                                .get_or_insert_with(std::time::Instant::now);
                            let total_wait = 5_u64;
                            let elapsed_secs = started.elapsed().as_secs();
                            if elapsed_secs >= total_wait {
                                self.up_next_countdown_started = None;
                                let _ = self.controller.playlist_next();
                                self.controller.prefetch_next_track();
                            } else {
                                let secs_left = total_wait - elapsed_secs;
                                ctx.request_repaint_after(std::time::Duration::from_millis(200));

                                let center_pos = rect.center();
                                let card_rect = egui::Rect::from_center_size(
                                    center_pos,
                                    Vec2::new(380.0, 155.0),
                                );
                                ui.painter().rect(
                                    card_rect,
                                    8.0_f32,
                                    BrandPalette::with_alpha(BrandPalette::SECONDARY_BG, 236),
                                    Stroke::new(1.2_f32, BrandPalette::ELECTRIC_LIME),
                                    egui::StrokeKind::Inside,
                                );
                                let mut child_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(card_rect.shrink(14.0))
                                        .layout(egui::Layout::top_down(egui::Align::Center)),
                                );
                                child_ui.add_space(4.0);
                                child_ui.label(
                                    RichText::new(format!("Up Next in {secs_left}s"))
                                        .strong()
                                        .size(15.0)
                                        .color(BrandPalette::ELECTRIC_LIME),
                                );
                                child_ui.add_space(4.0);
                                child_ui.add(
                                    egui::Label::new(
                                        RichText::new(next_title)
                                            .size(12.5)
                                            .color(BrandPalette::PRIMARY_TEXT),
                                    )
                                    .truncate(),
                                );
                                child_ui.add_space(12.0);
                                child_ui.horizontal(|ui| {
                                    if icons::primary_icon_button_text(
                                        ui,
                                        Icon::SkipNext,
                                        "Play Next",
                                        "Start next track immediately",
                                    )
                                    .clicked()
                                    {
                                        self.up_next_countdown_started = None;
                                        let _ = self.controller.playlist_next();
                                        self.controller.prefetch_next_track();
                                    }
                                    if ui.button("Cancel").clicked() {
                                        self.up_next_cancelled = true;
                                        self.up_next_countdown_started = None;
                                    }
                                    if icons::icon_text_button(
                                        ui,
                                        Icon::Replay,
                                        "Replay",
                                        "Replay from start",
                                    )
                                    .clicked()
                                    {
                                        self.up_next_cancelled = true;
                                        self.up_next_countdown_started = None;
                                        let _ = self.controller.seek(0.0, SeekMode::Absolute);
                                        let _ = self.controller.play();
                                    }
                                });
                            }
                        } else {
                            let center_pos = rect.center();
                            let card_rect =
                                egui::Rect::from_center_size(center_pos, Vec2::new(320.0, 135.0));
                            ui.painter().rect(
                                card_rect,
                                8.0_f32,
                                BrandPalette::with_alpha(BrandPalette::SECONDARY_BG, 230),
                                Stroke::new(1.0_f32, BrandPalette::BORDER_SLATE),
                                egui::StrokeKind::Inside,
                            );
                            let mut child_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(card_rect.shrink(14.0))
                                    .layout(egui::Layout::top_down(egui::Align::Center)),
                            );
                            child_ui.add_space(6.0);
                            child_ui.label(
                                RichText::new("Playback Finished")
                                    .strong()
                                    .size(15.0)
                                    .color(BrandPalette::PRIMARY_TEXT),
                            );
                            child_ui.add_space(12.0);
                            child_ui.horizontal(|ui| {
                                if icons::icon_text_button(
                                    ui,
                                    Icon::Replay,
                                    "Replay",
                                    "Replay from start",
                                )
                                .clicked()
                                {
                                    let _ = self.controller.seek(0.0, SeekMode::Absolute);
                                    let _ = self.controller.play();
                                }
                                if icons::icon_text_button(
                                    ui,
                                    Icon::FolderOpen,
                                    "Open File...",
                                    "Open another media file",
                                )
                                .clicked()
                                {
                                    self.open_file_dialog();
                                }
                            });
                        }
                    }
                    PlaybackState::Playing | PlaybackState::Paused => {
                        let force_audio_view = std::env::var("MUVRIX_AUDIO_PLAYBACK_MODE").is_ok()
                            || std::env::var("MUVRIX_SHOW_SPECTRUM").is_ok();

                        if force_audio_view || !self.has_video_track() {
                            self.render_audio_player_viewport(ui, rect);
                        }
                    }
                }

                // Visual Drag-and-Drop Hover Dropzone
                if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
                    let drop_rect = rect.shrink(14.0);
                    ui.painter().rect(
                        drop_rect,
                        10.0_f32,
                        BrandPalette::with_alpha(BrandPalette::OBSIDIAN, 185),
                        Stroke::new(2.0_f32, BrandPalette::ELECTRIC_LIME),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        drop_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Drop media or subtitle files to play / attach",
                        egui::FontId::proportional(18.0),
                        BrandPalette::ELECTRIC_LIME,
                    );
                }
            });

        // ---------------------------------------------------------------------
        // 4. Tier 3 — Advanced Controls Overflow Popover Window
        // ---------------------------------------------------------------------
        if self.player_more_overflow_open {
            let mut more_open = self.player_more_overflow_open;
            let time_pos = self.controller.time_pos();
            egui::Window::new("Advanced Controls")
                .open(&mut more_open)
                .resizable(false)
                .collapsible(false)
                .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -90.0])
                .frame(
                    egui::Frame::NONE
                        .fill(BrandPalette::ELEVATED_CARD)
                        .stroke(egui::Stroke::new(1.0_f32, BrandPalette::BORDER_SLATE))
                        .corner_radius(crate::ui_components::RADIUS_PANEL)
                        .inner_margin(egui::Margin::symmetric(14, 12)),
                )
                .show(ctx, |ui| {
                    ui.set_width(340.0);

                    // Section 1: Precision Frame Stepping & Jog-Wheel
                    ui.horizontal(|ui| {
                        icons::icon_label(ui, Icon::Sliders, 14.0, BrandPalette::ELECTRIC_LIME);
                        ui.label(
                            RichText::new("Frame Stepping & Scrubbing")
                                .strong()
                                .color(BrandPalette::ELECTRIC_LIME),
                        );
                    });
                    ui.add_space(4.0);

                    ui.horizontal(|ui| {
                        let cur_preset = self.stepping_preset;
                        egui::ComboBox::from_id_salt("popover_stepping_preset_combo")
                            .selected_text(cur_preset.label())
                            .width(110.0)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        self.stepping_preset == SteppingPreset::Frame,
                                        "Frame (Decoded)",
                                    )
                                    .clicked()
                                {
                                    self.stepping_preset = SteppingPreset::Frame;
                                }
                                if ui
                                    .selectable_label(
                                        self.stepping_preset == SteppingPreset::Film24,
                                        "1/24s (Film)",
                                    )
                                    .clicked()
                                {
                                    self.stepping_preset = SteppingPreset::Film24;
                                }
                                if ui
                                    .selectable_label(
                                        self.stepping_preset == SteppingPreset::Ntsc30,
                                        "1/30s (NTSC)",
                                    )
                                    .clicked()
                                {
                                    self.stepping_preset = SteppingPreset::Ntsc30;
                                }
                                if ui
                                    .selectable_label(
                                        self.stepping_preset == SteppingPreset::HighRate60,
                                        "1/60s (High-Rate)",
                                    )
                                    .clicked()
                                {
                                    self.stepping_preset = SteppingPreset::HighRate60;
                                }
                            });

                        let back_tip = self.keybindings.with_label(
                            &format!("Step backward [{}]", self.stepping_preset.label()),
                            PlayerAction::FrameStepBack,
                        );
                        if ui.button("Step Back").on_hover_text(back_tip).clicked() {
                            let _ = self.controller.step_preset_backward(self.stepping_preset);
                        }

                        let fwd_tip = self.keybindings.with_label(
                            &format!("Step forward [{}]", self.stepping_preset.label()),
                            PlayerAction::FrameStepForward,
                        );
                        if ui.button("Step Fwd").on_hover_text(fwd_tip).clicked() {
                            let _ = self.controller.step_preset_forward(self.stepping_preset);
                        }
                    });

                    ui.add_space(6.0);

                    // Tactile Jog-Wheel Scrub Widget
                    ui.label(
                        RichText::new("Tactile Jog-Wheel Scrub Dial:")
                            .size(11.0)
                            .color(BrandPalette::MUTED_TEXT),
                    );
                    let jog_size = Vec2::new(ui.available_width(), 26.0);
                    let (jog_rect, jog_response) =
                        ui.allocate_exact_size(jog_size, Sense::click_and_drag());
                    if ui.is_rect_visible(jog_rect) {
                        let painter = ui.painter();
                        let jog_bg = if jog_response.dragged() {
                            BrandPalette::SLATE_SURFACE
                        } else if jog_response.hovered() {
                            BrandPalette::SECONDARY_BG
                        } else {
                            BrandPalette::OBSIDIAN
                        };
                        painter.rect_filled(jog_rect, 4.0, jog_bg);
                        painter.rect_stroke(
                            jog_rect,
                            4.0,
                            Stroke::new(
                                1.0_f32,
                                if jog_response.dragged() {
                                    BrandPalette::ELECTRIC_LIME
                                } else {
                                    BrandPalette::BORDER_SLATE
                                },
                            ),
                            StrokeKind::Inside,
                        );

                        // Horizontal dial graduation tick marks
                        let center_x = jog_rect.center().x;
                        let offset = self.jog_drag_accumulator % 10.0;
                        for i in -15..=15 {
                            let tick_x = center_x + (i as f32) * 10.0 + offset;
                            if tick_x >= jog_rect.min.x + 4.0 && tick_x <= jog_rect.max.x - 4.0 {
                                let alpha = (1.0
                                    - ((tick_x - center_x).abs() / (jog_size.x * 0.5)))
                                    .clamp(0.1, 0.85);
                                painter.line_segment(
                                    [
                                        Pos2::new(tick_x, jog_rect.min.y + 4.0),
                                        Pos2::new(tick_x, jog_rect.max.y - 4.0),
                                    ],
                                    Stroke::new(
                                        1.0_f32,
                                        BrandPalette::with_alpha(BrandPalette::SECONDARY_TEXT, (alpha * 255.0) as u8),
                                    ),
                                );
                            }
                        }

                        // Center index needle in Electric Lime
                        painter.line_segment(
                            [
                                Pos2::new(center_x, jog_rect.min.y + 2.0),
                                Pos2::new(center_x, jog_rect.max.y - 2.0),
                            ],
                            Stroke::new(2.0_f32, BrandPalette::ELECTRIC_LIME),
                        );
                    }

                    if jog_response.dragged() {
                        let dx = jog_response.drag_delta().x;
                        self.jog_drag_accumulator += dx;
                        const JOG_THRESHOLD: f32 = 8.0;
                        while self.jog_drag_accumulator >= JOG_THRESHOLD {
                            let _ = self.controller.step_preset_forward(self.stepping_preset);
                            self.jog_drag_accumulator -= JOG_THRESHOLD;
                        }
                        while self.jog_drag_accumulator <= -JOG_THRESHOLD {
                            let _ = self.controller.step_preset_backward(self.stepping_preset);
                            self.jog_drag_accumulator += JOG_THRESHOLD;
                        }
                    } else if !jog_response.hovered() {
                        self.jog_drag_accumulator = 0.0;
                    }

                    let jog_tooltip = format!(
                        "Precision Jog-Wheel: Drag horizontally to scrub [{}]\nTimestamp: {}",
                        self.stepping_preset.label(),
                        format_timestamp_ms(time_pos)
                    );
                    let jog_response = jog_response.on_hover_text(jog_tooltip);
                    if jog_response.clicked() {
                        let _ = self.controller.step_preset_forward(self.stepping_preset);
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);

                    // Section 2: Audio & Subtitle Sync Delay Offsets
                    ui.horizontal(|ui| {
                        icons::icon_label(
                            ui,
                            Icon::Sliders,
                            14.0,
                            BrandPalette::ACCENT_BLUE,
                        );
                        ui.label(
                            RichText::new("A/V & Subtitle Sync Adjustments")
                                .strong()
                                .color(BrandPalette::ACCENT_BLUE),
                        );
                    });
                    ui.add_space(4.0);

                    // Primary Subtitle Delay
                    let cur_sub_delay = self.controller.sub_delay();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Primary Sub: {:+.2}s", cur_sub_delay))
                                .monospace(),
                        );
                        if ui.button("-0.25s").clicked() {
                            let _ = self.controller.set_subtitle_delay(cur_sub_delay - 0.25);
                        }
                        if ui.button("0.0s").clicked() {
                            let _ = self.controller.set_subtitle_delay(0.0);
                        }
                        if ui.button("+0.25s").clicked() {
                            let _ = self.controller.set_subtitle_delay(cur_sub_delay + 0.25);
                        }
                    });

                    // Secondary Subtitle Delay
                    let cur_sec_delay = self.controller.secondary_sub_delay();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Secondary Sub: {:+.2}s", cur_sec_delay))
                                .monospace(),
                        );
                        if ui.button("-0.25s").clicked() {
                            let _ = self
                                .controller
                                .set_secondary_sub_delay(cur_sec_delay - 0.25);
                        }
                        if ui.button("0.0s").clicked() {
                            let _ = self.controller.set_secondary_sub_delay(0.0);
                        }
                        if ui.button("+0.25s").clicked() {
                            let _ = self
                                .controller
                                .set_secondary_sub_delay(cur_sec_delay + 0.25);
                        }
                    });

                    // Audio Delay
                    let cur_audio_delay = self.controller.audio_delay().unwrap_or(0.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Audio Offset: {:+.2}s", cur_audio_delay))
                                .monospace(),
                        );
                        if ui.button("-0.10s").clicked() {
                            let _ = self.controller.set_audio_delay(cur_audio_delay - 0.10);
                        }
                        if ui.button("0.0s").clicked() {
                            let _ = self.controller.set_audio_delay(0.0);
                        }
                        if ui.button("+0.10s").clicked() {
                            let _ = self.controller.set_audio_delay(cur_audio_delay + 0.10);
                        }
                    });

                    let mut vis = self.controller.sub_visibility();
                    if ui.checkbox(&mut vis, "Primary Subtitles Visible").changed() {
                        let _ = self.controller.set_subtitle_visibility(vis);
                    }
                    if ui
                        .checkbox(&mut self.secondary_sub_visible, "Secondary Subtitles Visible")
                        .changed()
                    {
                        let _ = self
                            .controller
                            .set_secondary_sub_visibility(self.secondary_sub_visible);
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);

                    // Section 2b: Chapters, A-B Loop, Repeat, Shuffle & Bookmarks
                    ui.label(
                        RichText::new("Queue, Chapters, A-B Loop & Bookmarks")
                            .strong()
                            .color(BrandPalette::ELECTRIC_LIME),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let rep_label = match self.controller.repeat_mode() {
                            RepeatMode::Off => "Repeat: Off",
                            RepeatMode::One => "Repeat: One",
                            RepeatMode::All => "Repeat: All",
                        };
                        if ui.button(rep_label).clicked() {
                            self.execute_player_action(PlayerAction::ToggleRepeatMode, ctx);
                        }
                        if ui.button("Shuffle").clicked() {
                            self.execute_shuffle();
                        }
                        let ab_label = match self.controller.ab_loop_state() {
                            AbLoopState::None => "Set A-B (A)".to_string(),
                            AbLoopState::PointA(a) => {
                                format!("Set B (A={})", format_timestamp(a))
                            }
                            AbLoopState::Loop { a, b } => {
                                format!("Loop {}–{}", format_timestamp(a), format_timestamp(b))
                            }
                        };
                        if ui.button(ab_label).clicked() {
                            self.execute_player_action(PlayerAction::ToggleAbLoop, ctx);
                        }
                        if self.controller.ab_loop_state() != AbLoopState::None
                            && ui.small_button("Clear A-B").clicked()
                        {
                            let _ = self.controller.clear_ab_loop();
                            self.push_osd("A-B loop cleared");
                        }
                        if let AbLoopState::Loop { a, b } = self.controller.ab_loop_state() {
                            if ui
                                .add_enabled(
                                    !self.clip_export_running,
                                    egui::Button::new("Export Clip...").small(),
                                )
                                .on_hover_text("Losslessly trim A-B segment using FFmpeg")
                                .clicked()
                            {
                                self.export_ab_clip_ffmpeg(ctx, a, b);
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        let rec_label = if self.recording_output_path.is_some() {
                            "Stop Recording"
                        } else {
                            "Record Stream..."
                        };
                        if ui.small_button(rec_label).clicked() {
                            self.toggle_stream_recording();
                        }
                        if ui.small_button("Disc / Capture / Cast...").clicked() {
                            self.detected_devices = muvrix_core::detect_local_media_devices();
                            self.devices_modal_open = true;
                        }
                        if let Some(ref p) = self.recording_output_path {
                            ui.label(
                                RichText::new(format!(
                                    "REC -> {}",
                                    std::path::Path::new(p)
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("stream")
                                ))
                                .size(10.0)
                                .color(BrandPalette::DANGER_RED),
                            );
                        } else if self.clip_export_running {
                            ui.label(
                                RichText::new("Exporting A-B clip...")
                                    .size(10.0)
                                    .color(BrandPalette::GOLD),
                            );
                        }
                    });

                    let chapters: Vec<_> = self.controller.chapters().to_vec();
                    if !chapters.is_empty() {
                        let cur_chap = self.controller.current_chapter();
                        let selected_chap_text = cur_chap
                            .and_then(|idx| usize::try_from(idx).ok())
                            .and_then(|idx| chapters.get(idx))
                            .map(|c| {
                                format!(
                                    "Ch {}: {} ({})",
                                    c.index + 1,
                                    c.title,
                                    format_timestamp(c.time)
                                )
                            })
                            .unwrap_or_else(|| format!("Chapters ({})", chapters.len()));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if ui.small_button("Prev Ch").clicked() {
                                self.execute_player_action(PlayerAction::PreviousChapter, ctx);
                            }
                            egui::ComboBox::from_id_salt("popover_chapters_combo")
                                .selected_text(selected_chap_text)
                                .width(200.0)
                                .show_ui(ui, |ui| {
                                    for ch in &chapters {
                                        let label = format!(
                                            "{}. {} ({})",
                                            ch.index + 1,
                                            ch.title,
                                            format_timestamp(ch.time)
                                        );
                                        if ui
                                            .selectable_label(cur_chap == Some(ch.index), label)
                                            .clicked()
                                        {
                                            let _ = self.controller.set_chapter(ch.index);
                                        }
                                    }
                                });
                            if ui.small_button("Next Ch").clicked() {
                                self.execute_player_action(PlayerAction::NextChapter, ctx);
                            }
                        });
                    }

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui
                            .small_button("+ Add Bookmark Here")
                            .on_hover_text(
                                self.keybindings
                                    .with_label("Bookmark current position", PlayerAction::AddBookmark),
                            )
                            .clicked()
                        {
                            self.execute_player_action(PlayerAction::AddBookmark, ctx);
                        }
                        if ui.small_button("Screenshot (No Subs)").clicked() {
                            self.capture_screenshot(ScreenshotMode::Video);
                        }
                        if ui.small_button("Screenshot (Window)").clicked() {
                            self.capture_screenshot(ScreenshotMode::Window);
                        }
                    });
                    if !self.active_bookmarks.is_empty() {
                        let mut jump_ts: Option<f64> = None;
                        let mut del_bm: Option<i64> = None;
                        egui::ScrollArea::vertical()
                            .id_salt("popover_bookmarks_scroll")
                            .max_height(88.0)
                            .show(ui, |ui| {
                                for bm in &self.active_bookmarks {
                                    ui.horizontal(|ui| {
                                        if ui
                                            .small_button(format!(
                                                "{} · {}",
                                                format_timestamp(bm.timestamp_seconds()),
                                                bm.label
                                            ))
                                            .clicked()
                                        {
                                            jump_ts = Some(bm.timestamp_seconds());
                                        }
                                        if ui.small_button("×").on_hover_text("Delete bookmark").clicked() {
                                            del_bm = Some(bm.id);
                                        }
                                    });
                                }
                            });
                        if let Some(ts) = jump_ts {
                            let _ = self.controller.seek(ts, SeekMode::Absolute);
                        }
                        if let Some(id) = del_bm {
                            let _ = self.db.delete_bookmark(id);
                            self.refresh_active_bookmarks();
                        }
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);

                    // Section 3: Sleep Timer
                    ui.horizontal(|ui| {
                        icons::icon_label(ui, Icon::History, 14.0, BrandPalette::GOLD);
                        ui.label(
                            RichText::new("Sleep Timer")
                                .strong()
                                .color(BrandPalette::GOLD),
                        );
                    });
                    ui.add_space(4.0);

                    ui.horizontal(|ui| {
                        let sleep_label = format!("Sleep: {}", self.sleep_timer.label());
                        egui::ComboBox::from_id_salt("popover_sleep_timer_combo")
                            .selected_text(sleep_label)
                            .show_ui(ui, |ui| {
                                for option in [
                                    SleepTimer::Off,
                                    SleepTimer::Minutes(15),
                                    SleepTimer::Minutes(30),
                                    SleepTimer::Minutes(45),
                                    SleepTimer::Minutes(60),
                                    SleepTimer::EndOfFile,
                                ] {
                                    if ui
                                        .selectable_label(
                                            self.sleep_timer == option,
                                            option.label(),
                                        )
                                        .clicked()
                                    {
                                        self.set_sleep_timer(option);
                                    }
                                }
                            });

                        if let Some(remaining) = self.sleep_remaining() {
                            let seconds = remaining.as_secs();
                            ui.label(
                                RichText::new(format!(
                                    "⏰ {:02}:{:02}",
                                    seconds / 60,
                                    seconds % 60
                                ))
                                .monospace()
                                .size(11.5)
                                .color(BrandPalette::INFO_BLUE),
                            );
                        }
                    });

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);

                    // Section 4: External Subtitles & Developer Diagnostics
                    ui.horizontal(|ui| {
                        if icons::icon_text_button(
                            ui,
                            Icon::FolderOpen,
                            "Add Subtitle...",
                            "Load external subtitle file",
                        )
                        .clicked()
                        {
                            self.add_subtitle_dialog();
                        }

                        if ui
                            .button(if self.show_diagnostics {
                                "Hide Diagnostics"
                            } else {
                                "Show Diagnostics"
                            })
                            .on_hover_text("Toggle Developer Diagnostics Overlay")
                            .clicked()
                        {
                            self.show_diagnostics = !self.show_diagnostics;
                        }
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let stats_tip = self.keybindings.with_label(
                            "Real libmpv timing, drop and sync counters",
                            PlayerAction::ToggleStatistics,
                        );
                        if ui
                            .button(if self.show_playback_stats {
                                "Hide statistics"
                            } else {
                                "Playback statistics"
                            })
                            .on_hover_text(stats_tip)
                            .clicked()
                        {
                            self.show_playback_stats = !self.show_playback_stats;
                            if let Some(probe) = &self.diagnostics {
                                probe.set_enabled(self.show_playback_stats);
                            }
                        }
                        if ui
                            .button("A/V sync…")
                            .on_hover_text(
                                "Audio/video and audio/subtitle delay offsets with 10/50/100 ms steps",
                            )
                            .clicked()
                        {
                            self.sync_panel_open = !self.sync_panel_open;
                        }
                        if ui.button("Export report").clicked() {
                            self.execute_player_action(PlayerAction::ExportDiagnostics, ctx);
                        }
                    });

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Esc dismisses")
                            .size(10.0)
                            .color(BrandPalette::MUTED_TEXT),
                    );
                });
            self.player_more_overflow_open = more_open;
        }
    }

    /// Renders the specialized audio player experience featuring the 32-band spectrum visualizer
    /// or the classic high-contrast audio card when the visualizer is disabled.
    pub fn render_audio_player_viewport(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let center_pos = rect.center() - Vec2::new(0.0, 35.0);
        let card_w = 720.0_f32.min(rect.width() - 40.0);
        let card_h = 320.0_f32.min(rect.height() - 150.0);
        if card_w < 200.0 || card_h < 120.0 {
            return;
        }

        let card_rect = Rect::from_center_size(center_pos, Vec2::new(card_w, card_h));

        // High contrast Obsidian card
        ui.painter().rect(
            card_rect,
            crate::ui_components::RADIUS_PANEL,
            BrandPalette::OBSIDIAN,
            Stroke::new(1.0_f32, BrandPalette::SLATE_BORDER),
            StrokeKind::Inside,
        );

        let mut child_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(card_rect.shrink(16.0))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );

        // Header: Title, Artist, Mode Pill, and Toggle Button
        child_ui.horizontal(|ui| {
            icons::icon_label(ui, Icon::AudioTrack, 18.0, BrandPalette::ELECTRIC_LIME);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                let title = self
                    .controller
                    .media_title()
                    .or_else(|| {
                        self.controller.current_file().map(|f| {
                            std::path::Path::new(f)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(f)
                                .to_string()
                        })
                    })
                    .unwrap_or_else(|| "Audio Playback".to_string());

                ui.label(
                    RichText::new(title)
                        .strong()
                        .size(15.0)
                        .color(BrandPalette::IVORY_TEXT),
                );

                let audio_codec = self.controller.audio_codec();
                let codec_desc = if audio_codec.is_empty() {
                    "Audio Stream".to_string()
                } else {
                    format!("Codec: {audio_codec}")
                };
                ui.label(
                    RichText::new(codec_desc)
                        .size(11.0)
                        .color(BrandPalette::MUTED_TEXT),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let vis_enabled = self.equalizer_settings.spectrum_visualizer_enabled;
                let toggle_label = if vis_enabled {
                    "Visualizer [ON]"
                } else {
                    "Visualizer [OFF]"
                };
                let toggle_color = if vis_enabled {
                    BrandPalette::ELECTRIC_LIME
                } else {
                    BrandPalette::SECONDARY_TEXT
                };

                if ui
                    .button(
                        RichText::new(toggle_label)
                            .strong()
                            .size(11.0)
                            .color(toggle_color),
                    )
                    .on_hover_text("Toggle 32-band real-time audio spectrum visualizer")
                    .clicked()
                {
                    self.equalizer_settings.spectrum_visualizer_enabled = !vis_enabled;
                    self.apply_equalizer_settings();
                }

                ui.add_space(8.0);
                // Badge Pill: 32-Band Spectrum Analyzer
                egui::Frame::NONE
                    .fill(BrandPalette::SLATE_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BrandPalette::BORDER_SLATE))
                    .corner_radius(crate::ui_components::RADIUS_CONTROL)
                    .inner_margin(egui::Margin::symmetric(7, 3))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("32-band spectrum")
                                .size(10.0)
                                .color(BrandPalette::SECONDARY_TEXT),
                        );
                    });
            });
        });

        child_ui.add_space(8.0);

        if self.equalizer_settings.spectrum_visualizer_enabled {
            // Render 32-band real-time visualizer canvas
            let canvas_w = child_ui.available_width().max(280.0);
            let canvas_h = (child_ui.available_height() - 32.0).clamp(100.0, 180.0);
            let (viz_rect, _) =
                child_ui.allocate_exact_size(egui::vec2(canvas_w, canvas_h), Sense::hover());
            let painter = child_ui.painter_at(viz_rect);

            // Obsidian Dark Canvas
            painter.rect_filled(viz_rect, 4.0, BrandPalette::OBSIDIAN);
            painter.rect_stroke(
                viz_rect,
                4.0,
                Stroke::new(1.0_f32, BrandPalette::SLATE_SURFACE),
                StrokeKind::Inside,
            );

            let left = viz_rect.left() + 12.0;
            let right = viz_rect.right() - 12.0;
            let top = viz_rect.top() + 12.0;
            let bottom = viz_rect.bottom() - 22.0; // Room for frequency axis labels
            let plot_w = (right - left).max(10.0);
            let plot_h = (bottom - top).max(10.0);

            // Draw subtle horizontal grid lines (-12dB, -24dB, -36dB)
            for &(rel_y, stroke_c) in &[
                (
                    0.25_f32,
                    BrandPalette::with_alpha(BrandPalette::PRIMARY_TEXT, 12),
                ),
                (
                    0.50_f32,
                    BrandPalette::with_alpha(BrandPalette::PRIMARY_TEXT, 15),
                ),
                (
                    0.75_f32,
                    BrandPalette::with_alpha(BrandPalette::PRIMARY_TEXT, 12),
                ),
            ] {
                let y = top + plot_h * rel_y;
                painter.line_segment(
                    [egui::pos2(left, y), egui::pos2(right, y)],
                    Stroke::new(0.5_f32, stroke_c),
                );
            }

            // Draw baseline line
            painter.line_segment(
                [egui::pos2(left, bottom), egui::pos2(right, bottom)],
                Stroke::new(1.0_f32, BrandPalette::BORDER_SUBTLE),
            );

            // Render 32 bars
            let num_bars = muvrix_player::SPECTRUM_BANDS_COUNT;
            let gap = 3.0_f32.min((plot_w / 64.0).max(1.5));
            let bar_w = ((plot_w - (num_bars as f32 - 1.0) * gap) / num_bars as f32).max(2.0);

            let smoothed = self.spectrum_visualizer.smoothed_bands();

            for (i, &mag_val) in smoothed.iter().enumerate().take(num_bars) {
                let bar_x = left + i as f32 * (bar_w + gap);
                let mag = mag_val.clamp(0.0, 1.0);
                let bar_h = (plot_h * mag).max(1.0);
                let bar_top = bottom - bar_h;

                // Subtle inactive background bar
                let inactive_rect =
                    Rect::from_min_max(egui::pos2(bar_x, top), egui::pos2(bar_x + bar_w, bottom));
                painter.rect_filled(
                    inactive_rect,
                    1.5,
                    BrandPalette::with_alpha(BrandPalette::ELECTRIC_LIME, 14),
                );

                // Active magnitude bar in Electric Lime
                let active_rect = Rect::from_min_max(
                    egui::pos2(bar_x, bar_top),
                    egui::pos2(bar_x + bar_w, bottom),
                );
                painter.rect_filled(active_rect, 1.5, BrandPalette::ELECTRIC_LIME);
            }

            // Frequency axis labels at octave landmarks
            let landmark_indices = [
                (0, "20"),
                (4, "50"),
                (7, "100"),
                (11, "250"),
                (14, "500"),
                (17, "1k"),
                (20, "2k"),
                (23, "4k"),
                (26, "8k"),
                (29, "16k"),
                (31, "20k"),
            ];

            for (idx, label) in landmark_indices {
                let bar_x = left + idx as f32 * (bar_w + gap) + bar_w * 0.5;
                painter.text(
                    egui::pos2(bar_x, bottom + 11.0),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(9.0),
                    BrandPalette::SECONDARY_TEXT,
                );
            }

            // Footer telemetry summary row
            child_ui.add_space(4.0);
            child_ui.horizontal(|ui| {
                let norm_mode = self.equalizer_settings.effective_normalization_mode();
                let norm_label = match norm_mode {
                    muvrix_player::NormalizationMode::EbuR128 => {
                        format!(
                            "EBU R128 ({:.1} LUFS | {:.1} dBTP)",
                            self.equalizer_settings.ebu_r128.integrated_loudness,
                            self.equalizer_settings.ebu_r128.true_peak,
                        )
                    }
                    muvrix_player::NormalizationMode::Dynamic => {
                        "Dynamic Normalizer (dynaudnorm)".to_string()
                    }
                    muvrix_player::NormalizationMode::None => "Normalization: Bypassed".to_string(),
                };

                ui.label(
                    RichText::new(format!("Mode: {norm_label}"))
                        .size(11.0)
                        .color(BrandPalette::SECONDARY_TEXT),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new("60 fps FFT telemetry")
                            .size(10.0)
                            .color(BrandPalette::SECONDARY_TEXT),
                    );
                });
            });
        } else {
            // Fallback view when visualizer is explicitly disabled
            child_ui.vertical_centered(|ui| {
                ui.add_space(20.0);
                icons::icon_label(ui, Icon::AudioTrack, 44.0, BrandPalette::SECONDARY_TEXT);
                ui.add_space(8.0);
                ui.label(
                    RichText::new("32-Band Spectrum Visualizer is Disabled")
                        .strong()
                        .size(14.0)
                        .color(BrandPalette::PRIMARY_TEXT),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Audio decoding and playback active with zero visualization overhead.",
                    )
                    .size(11.5)
                    .color(BrandPalette::SECONDARY_TEXT),
                );
                ui.add_space(12.0);
                if icons::primary_icon_button_text(
                    ui,
                    Icon::Sliders,
                    "Enable 32-Band Visualizer",
                    "Engage real-time spectrum analysis",
                )
                .clicked()
                {
                    self.equalizer_settings.spectrum_visualizer_enabled = true;
                    self.apply_equalizer_settings();
                }
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Player overlay chrome: top bar, secondary toolbars and the video-view popover
// ---------------------------------------------------------------------------

impl MuvrixApp {
    /// Subtle gradient top bar over the video: back, title, media info and the
    /// window-level controls on the right.
    pub(crate) fn render_player_top_overlay(&mut self, ctx: &egui::Context) {
        if self.overlay_alpha <= 0.01 {
            self.top_overlay_rect = None;
            return;
        }
        // Start below the app navigation bar (and the diagnostics strip when
        // it is open) so the two bars never stack on top of each other.
        let available = ctx.available_rect();
        let width = available.width();
        let height = 52.0;

        egui::Area::new(egui::Id::new("player_top_overlay"))
            .fixed_pos(available.min)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.set_opacity(self.overlay_alpha);
                let draggable = self.is_pip || self.borderless_mode;
                let (rect, top_resp) = ui.allocate_exact_size(
                    egui::vec2(width, height),
                    if draggable {
                        Sense::drag()
                    } else {
                        Sense::hover()
                    },
                );
                if draggable && top_resp.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                self.top_overlay_rect = Some(rect);

                // Gradient: opaque at the top edge, transparent above the video.
                {
                    let painter = ui.painter().clone();
                    let alphas = [150_u8, 112, 74, 38, 0];
                    let steps = alphas.len() as f32;
                    for (i, alpha) in alphas.iter().enumerate() {
                        let y0 = rect.min.y + height * i as f32 / steps;
                        let y1 = rect.min.y + height * (i as f32 + 1.0) / steps;
                        painter.rect_filled(
                            Rect::from_min_max(
                                Pos2::new(rect.min.x, y0),
                                Pos2::new(rect.max.x, y1),
                            ),
                            0.0,
                            BrandPalette::with_alpha(BrandPalette::SCRIM, *alpha),
                        );
                    }
                }

                let inner = rect.shrink2(egui::vec2(14.0, 6.0));
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(inner)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );

                // Cinema mode is video-only: no navigation affordances.
                if !self.is_cinema_mode {
                    if icons::icon_button_sized(
                        &mut child,
                        Icon::ArrowBack,
                        Vec2::new(28.0, 26.0),
                        "Back to Home",
                    )
                    .clicked()
                    {
                        self.current_view = AppView::Home;
                    }
                    child.add_space(6.0);
                }

                let title = self
                    .controller
                    .current_file()
                    .and_then(|f| std::path::Path::new(f).file_name())
                    .and_then(|f| f.to_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "Muvrix Player".to_string());
                let (vw, vh) = self.slow_metrics.snapshot().video_size;
                let info = if vw > 1 && vh > 1 {
                    format!("{vw}×{vh}")
                } else {
                    String::new()
                };

                let title_w = (inner.width() - 300.0).max(140.0);
                child.add_sized(
                    [title_w, 22.0],
                    egui::Label::new(
                        RichText::new(title)
                            .size(13.0)
                            .strong()
                            .color(BrandPalette::PRIMARY_TEXT),
                    )
                    .wrap_mode(egui::TextWrapMode::Truncate),
                );
                if !info.is_empty() && width >= 780.0 {
                    child.label(
                        RichText::new(info)
                            .size(11.0)
                            .color(BrandPalette::MUTED_TEXT),
                    );
                }

                child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (fs_icon, fs_tip) = if self.is_fullscreen || self.is_cinema_mode {
                        (
                            Icon::Windowed,
                            self.keybindings
                                .with_label("Exit fullscreen", PlayerAction::ExitFullscreen),
                        )
                    } else {
                        (
                            Icon::Fullscreen,
                            self.keybindings
                                .with_label("Fullscreen", PlayerAction::ToggleFullscreen),
                        )
                    };
                    if icons::icon_button_sized(ui, fs_icon, Vec2::new(28.0, 26.0), &fs_tip)
                        .clicked()
                    {
                        if self.is_cinema_mode {
                            self.execute_player_action(PlayerAction::ExitFullscreen, ctx);
                        } else {
                            self.execute_player_action(PlayerAction::ToggleFullscreen, ctx);
                        }
                    }

                    if !self.is_cinema_mode {
                        ui.add_space(2.0);

                        if icons::icon_button_sized(
                            ui,
                            Icon::Settings,
                            Vec2::new(26.0, 26.0),
                            "Player settings",
                        )
                        .clicked()
                        {
                            self.current_view = AppView::Settings;
                        }

                        ui.add_space(2.0);

                        let pin_base = if self.always_on_top {
                            "Always on top: on"
                        } else {
                            "Always on top: off"
                        };
                        let pin_tip = self
                            .keybindings
                            .with_label(pin_base, PlayerAction::ToggleAlwaysOnTop);
                        if icons::icon_button_sized(ui, Icon::Pin, Vec2::new(26.0, 26.0), &pin_tip)
                            .clicked()
                        {
                            self.execute_player_action(PlayerAction::ToggleAlwaysOnTop, ctx);
                        }

                        ui.add_space(2.0);

                        if self.borderless_mode
                            && !self.is_pip
                            && ui
                                .small_button("Titlebar")
                                .on_hover_text("Restore window title bar (Exit borderless mode)")
                                .clicked()
                        {
                            self.toggle_borderless(ctx);
                        }

                        if width >= 780.0 || self.is_pip {
                            let pip_base = if self.is_pip {
                                "Exit mini-player"
                            } else {
                                "Mini-player"
                            };
                            let pip_tip = self
                                .keybindings
                                .with_label(pip_base, PlayerAction::ToggleMiniPlayer);
                            if icons::icon_button_sized(
                                ui,
                                Icon::Pip,
                                Vec2::new(26.0, 26.0),
                                &pip_tip,
                            )
                            .clicked()
                            {
                                self.execute_player_action(PlayerAction::ToggleMiniPlayer, ctx);
                            }
                        }
                    }
                });
            });
    }

    /// Compact audio-track selector for the secondary toolbar.
    pub(crate) fn audio_track_menu(&mut self, ui: &mut egui::Ui) {
        let tracks: Vec<TrackInfo> = self
            .controller
            .tracks_by_type(TrackType::Audio)
            .into_iter()
            .cloned()
            .collect();
        let selected = self
            .controller
            .selected_track(TrackType::Audio)
            .map(|t| t.id);
        // Compact badge + popover instead of a permanently visible dropdown:
        // the deck stays icon-sized and the menu carries the detail.
        ui.menu_button(
            RichText::new("Audio")
                .size(11.0)
                .strong()
                .color(BrandPalette::MUTED_TEXT),
            |ui| {
                if ui.selectable_label(selected.is_none(), "Off").clicked() {
                    let _ = self.controller.set_audio_track(None);
                }
                for track in &tracks {
                    if ui
                        .selectable_label(selected == Some(track.id), format_track_label(track))
                        .clicked()
                    {
                        let _ = self.controller.set_audio_track(Some(track.id));
                    }
                }
                if tracks.is_empty() {
                    ui.label(
                        RichText::new("No audio tracks")
                            .size(11.0)
                            .color(BrandPalette::MUTED_TEXT),
                    );
                }
                ui.separator();
                if ui
                    .checkbox(&mut self.equalizer_settings.is_enabled, "Equalizer Enabled")
                    .changed()
                {
                    self.apply_equalizer_settings();
                    self.save_media_settings();
                }
                ui.menu_button(
                    format!(
                        "EQ Preset: {}",
                        self.equalizer_settings.active_preset.as_str()
                    ),
                    |ui| {
                        for preset in [
                            EqualizerPreset::Flat,
                            EqualizerPreset::BassBoost,
                            EqualizerPreset::VocalClarity,
                            EqualizerPreset::Rock,
                            EqualizerPreset::Classical,
                            EqualizerPreset::Electronic,
                            EqualizerPreset::Cinema,
                        ] {
                            if ui
                                .selectable_label(
                                    self.equalizer_settings.active_preset == preset,
                                    preset.as_str(),
                                )
                                .clicked()
                            {
                                self.equalizer_settings.apply_preset(preset);
                                self.equalizer_settings.is_enabled = true;
                                self.apply_equalizer_settings();
                                self.save_media_settings();
                            }
                        }
                    },
                );
                if !self.audio_devices.is_empty() {
                    ui.menu_button("Audio Output Device", |ui| {
                        for dev in self.audio_devices.clone() {
                            if ui
                                .selectable_label(
                                    self.selected_audio_device == dev.name,
                                    &dev.description,
                                )
                                .clicked()
                            {
                                self.selected_audio_device = dev.name.clone();
                                let _ = self.controller.set_audio_device(&dev.name);
                                self.save_media_settings();
                            }
                        }
                    });
                }
            },
        )
        .response
        .on_hover_text(
            self.keybindings
                .with_label("Audio track", PlayerAction::CycleAudioTrack),
        );
    }

    /// Compact video-track switcher/disabler (`Off` useful for audio-only playback or multi-angle streams).
    pub(crate) fn video_track_menu(&mut self, ui: &mut egui::Ui) {
        let tracks: Vec<TrackInfo> = self
            .controller
            .tracks_by_type(TrackType::Video)
            .into_iter()
            .cloned()
            .collect();
        let selected = self
            .controller
            .selected_track(TrackType::Video)
            .map(|t| t.id);
        ui.menu_button(
            RichText::new("Video")
                .size(11.0)
                .strong()
                .color(if selected.is_some() {
                    BrandPalette::PRIMARY_TEXT
                } else {
                    BrandPalette::MUTED_TEXT
                }),
            |ui| {
                if ui.selectable_label(selected.is_none(), "Off").clicked() {
                    let _ = self.controller.set_video_track(None);
                }
                for track in &tracks {
                    if ui
                        .selectable_label(selected == Some(track.id), format_track_label(track))
                        .clicked()
                    {
                        let _ = self.controller.set_video_track(Some(track.id));
                    }
                }
                if tracks.is_empty() {
                    ui.label(
                        RichText::new("No video tracks")
                            .size(11.0)
                            .color(BrandPalette::MUTED_TEXT),
                    );
                }
            },
        )
        .response
        .on_hover_text("Switch or disable video stream");
    }

    /// Compact subtitle selector, including the secondary (bilingual) track.
    pub(crate) fn subtitle_track_menu(&mut self, ui: &mut egui::Ui) {
        let tracks: Vec<TrackInfo> = self
            .controller
            .tracks_by_type(TrackType::Subtitle)
            .into_iter()
            .cloned()
            .collect();
        let primary = self
            .controller
            .selected_track(TrackType::Subtitle)
            .map(|t| t.id);
        let secondary = self.controller.secondary_sub_track_id();
        let active = self.controller.sub_visibility() && (primary.is_some() || secondary.is_some());
        ui.menu_button(
            RichText::new("Subs").size(11.0).strong().color(if active {
                BrandPalette::ELECTRIC_LIME
            } else {
                BrandPalette::MUTED_TEXT
            }),
            |ui| {
                ui.label(
                    RichText::new("Primary (bottom)")
                        .strong()
                        .size(11.0)
                        .color(BrandPalette::MUTED_TEXT),
                );
                if ui.selectable_label(primary.is_none(), "Off").clicked() {
                    let _ = self.controller.set_subtitle_track(None);
                }
                for track in &tracks {
                    if ui
                        .selectable_label(primary == Some(track.id), format_track_label(track))
                        .clicked()
                    {
                        let _ = self.controller.set_subtitle_track(Some(track.id));
                    }
                }

                ui.separator();
                ui.label(
                    RichText::new("Secondary (top)")
                        .strong()
                        .size(11.0)
                        .color(BrandPalette::MUTED_TEXT),
                );
                if ui.selectable_label(secondary.is_none(), "Off").clicked() {
                    let _ = self.controller.set_secondary_sub_track(None);
                }
                for track in &tracks {
                    if ui
                        .selectable_label(secondary == Some(track.id), format_track_label(track))
                        .clicked()
                    {
                        let _ = self.controller.set_secondary_sub_track(Some(track.id));
                    }
                }

                ui.separator();
                let mut p_vis = self.controller.sub_visibility();
                if ui.checkbox(&mut p_vis, "Primary Visible").changed() {
                    let _ = self.controller.set_subtitle_visibility(p_vis);
                }
                if ui
                    .checkbox(&mut self.secondary_sub_visible, "Secondary Visible")
                    .changed()
                {
                    let _ = self
                        .controller
                        .set_secondary_sub_visibility(self.secondary_sub_visible);
                }
                ui.separator();
                if icons::icon_text_button(
                    ui,
                    Icon::FolderOpen,
                    "Load subtitle file…",
                    "Add an external subtitle file",
                )
                .clicked()
                {
                    self.add_subtitle_dialog();
                }
                if icons::icon_text_button(
                    ui,
                    Icon::Search,
                    "Search Online Subtitles...",
                    "Search & download subtitles by movie hash or title",
                )
                .clicked()
                {
                    if self.online_sub_query.trim().is_empty() {
                        self.online_sub_query = self
                            .controller
                            .media_title()
                            .or_else(|| {
                                self.controller.current_file().and_then(|f| {
                                    std::path::Path::new(f)
                                        .file_stem()
                                        .and_then(|s| s.to_str())
                                        .map(str::to_string)
                                })
                            })
                            .unwrap_or_default();
                    }
                    self.online_sub_modal_open = true;
                    ui.close_menu();
                }
            },
        )
        .response
        .on_hover_text(
            self.keybindings
                .with_label("Subtitles", PlayerAction::CycleSubtitleTrack),
        );
    }

    /// Compact playback-speed selector with presets.
    pub(crate) fn speed_menu(&mut self, ui: &mut egui::Ui) {
        let speed = self.controller.speed();
        ui.menu_button(
            RichText::new(format!("{speed:.2}×"))
                .size(10.0)
                .strong()
                .color(if (speed - 1.0).abs() > 0.01 {
                    BrandPalette::ELECTRIC_LIME
                } else {
                    BrandPalette::PRIMARY_TEXT
                }),
            |ui| {
                for preset in [0.25_f64, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0] {
                    let label = if (preset - 1.0).abs() < f64::EPSILON {
                        "1.00× (Normal)".to_string()
                    } else {
                        format!("{preset:.2}×")
                    };
                    if ui
                        .selectable_label((speed - preset).abs() < 0.01, label)
                        .clicked()
                    {
                        let _ = self.controller.set_speed(preset);
                    }
                }
                ui.separator();
                if ui.button("Slower").clicked() {
                    let _ = self.controller.adjust_speed(-0.25);
                }
                if ui.button("Faster").clicked() {
                    let _ = self.controller.adjust_speed(0.25);
                }
            },
        )
        .response
        .on_hover_text("Playback speed (] / [)");
    }

    /// Popover covering aspect ratio, fit mode, crop, zoom, pan and the
    /// deinterlace/deband toggles. Every control writes the real libmpv
    /// property and re-reads engine state on the next frame.
    pub(crate) fn render_player_view_popover(&mut self, ctx: &egui::Context) {
        if !self.player_view_menu_open {
            return;
        }

        let mut open = true;
        egui::Window::new("Video View")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .default_width(348.0)
            .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -142.0])
            .frame(
                egui::Frame::NONE
                    .fill(BrandPalette::ELEVATED_CARD)
                    .stroke(egui::Stroke::new(1.0_f32, BrandPalette::BORDER_SLATE))
                    .corner_radius(crate::ui_components::RADIUS_PANEL)
                    .inner_margin(egui::Margin::symmetric(14, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Video View")
                            .strong()
                            .size(13.0)
                            .color(BrandPalette::PRIMARY_TEXT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::icon_button_sized(
                            ui,
                            Icon::Close,
                            Vec2::new(22.0, 22.0),
                            "Close (Esc)",
                        )
                        .clicked()
                        {
                            open = false;
                        }
                    });
                });
                ui.add_space(6.0);

                // Aspect ratio -------------------------------------------------
                ui.label(
                    RichText::new("Aspect ratio")
                        .size(10.0)
                        .strong()
                        .color(BrandPalette::MUTED_TEXT),
                );
                let current_aspect = crate::app::actions::normalize_aspect_public(
                    &self.controller.aspect_override(),
                );
                ui.horizontal_wrapped(|ui| {
                    for (value, label) in ASPECT_PRESETS {
                        let selected = current_aspect == *value;
                        if ui.add(chip(selected, label)).clicked() {
                            self.apply_aspect(value);
                        }
                    }
                });

                ui.add_space(8.0);

                // Fit mode -----------------------------------------------------
                ui.label(
                    RichText::new("Fit")
                        .size(10.0)
                        .strong()
                        .color(BrandPalette::MUTED_TEXT),
                );
                let current_mode = self.controller.scaling_mode();
                ui.horizontal_wrapped(|ui| {
                    for mode in ScalingMode::ALL {
                        let selected = current_mode == *mode;
                        if ui.add(chip(selected, mode.label())).clicked() {
                            if let Err(e) = self.controller.set_scaling_mode(*mode) {
                                self.push_osd(format!("View mode unavailable: {e}"));
                            }
                        }
                    }
                });

                ui.add_space(8.0);

                // Crop ---------------------------------------------------------
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Crop")
                            .size(10.0)
                            .strong()
                            .color(BrandPalette::MUTED_TEXT),
                    );
                    let crop = self.controller.video_crop();
                    if !crop.is_empty() {
                        ui.label(
                            RichText::new(&crop)
                                .monospace()
                                .size(10.0)
                                .color(BrandPalette::MUTED_TEXT),
                        );
                    }
                });
                let current_crop = self.crop_preset_index();
                ui.horizontal_wrapped(|ui| {
                    for (idx, preset) in CropPreset::ALL.iter().enumerate() {
                        let selected = idx == current_crop;
                        if ui.add(chip(selected, preset.label())).clicked() {
                            if let Err(e) = self.controller.set_crop_preset(*preset) {
                                self.push_osd(format!("Crop unavailable: {e}"));
                            }
                        }
                    }
                });

                ui.add_space(8.0);

                // Zoom ---------------------------------------------------------
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Zoom")
                            .size(10.0)
                            .strong()
                            .color(BrandPalette::MUTED_TEXT),
                    );
                    let zoom_out_tip = self
                        .keybindings
                        .with_label("Zoom out", PlayerAction::ZoomOut);
                    if icons::icon_button_sized(
                        ui,
                        Icon::ZoomOut,
                        Vec2::new(26.0, 24.0),
                        &zoom_out_tip,
                    )
                    .clicked()
                    {
                        self.execute_player_action(PlayerAction::ZoomOut, ctx);
                    }
                    ui.label(
                        RichText::new(format!("{:+.1}", self.controller.video_zoom()))
                            .monospace()
                            .size(11.0)
                            .color(BrandPalette::PRIMARY_TEXT),
                    );
                    let zoom_in_tip = self.keybindings.with_label("Zoom in", PlayerAction::ZoomIn);
                    if icons::icon_button_sized(
                        ui,
                        Icon::ZoomIn,
                        Vec2::new(26.0, 24.0),
                        &zoom_in_tip,
                    )
                    .clicked()
                    {
                        self.execute_player_action(PlayerAction::ZoomIn, ctx);
                    }
                    let reset_zoom_tip = self
                        .keybindings
                        .with_label("Reset zoom", PlayerAction::ResetZoom);
                    if ui
                        .small_button("Reset")
                        .on_hover_text(reset_zoom_tip)
                        .clicked()
                    {
                        self.execute_player_action(PlayerAction::ResetZoom, ctx);
                    }
                });

                // Pan ----------------------------------------------------------
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Pan")
                            .size(10.0)
                            .strong()
                            .color(BrandPalette::MUTED_TEXT),
                    );
                    for (label, action, tip) in [
                        ("↑", PlayerAction::PanUp, "Pan up (Alt+Up)"),
                        ("↓", PlayerAction::PanDown, "Pan down (Alt+Down)"),
                        ("←", PlayerAction::PanLeft, "Pan left (Alt+Left)"),
                        ("→", PlayerAction::PanRight, "Pan right (Alt+Right)"),
                    ] {
                        if ui.small_button(label).on_hover_text(tip).clicked() {
                            self.execute_player_action(action, ctx);
                        }
                    }
                    let (px, py) = self.controller.video_pan();
                    ui.label(
                        RichText::new(format!("{px:+.2} / {py:+.2}"))
                            .monospace()
                            .size(10.0)
                            .color(BrandPalette::MUTED_TEXT),
                    );
                    if ui.small_button("Center").clicked() {
                        self.execute_player_action(PlayerAction::CenterVideo, ctx);
                    }
                });

                ui.add_space(8.0);
                ui.separator();

                // Filters ------------------------------------------------------
                let mut deinterlace = self.controller.deinterlace();
                if ui
                    .checkbox(&mut deinterlace, RichText::new("Deinterlace").size(11.5))
                    .changed()
                {
                    if let Err(e) = self.controller.set_deinterlace(deinterlace) {
                        self.push_osd(format!("Deinterlace unavailable: {e}"));
                    }
                }
                let mut deband = self.controller.deband_enabled();
                if ui
                    .checkbox(&mut deband, RichText::new("Deband").size(11.5))
                    .changed()
                {
                    if let Err(e) = self.controller.set_deband_enabled(deband) {
                        self.push_osd(format!("Deband unavailable: {e}"));
                    }
                }

                ui.add_space(6.0);
                // Rotation -----------------------------------------------------
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Rotate")
                            .size(10.0)
                            .strong()
                            .color(BrandPalette::MUTED_TEXT),
                    );
                    for deg in [0, 90, 180, 270] {
                        let selected = (self.video_settings.rotate % 360) == deg;
                        if ui.add(chip(selected, &format!("{deg}°"))).clicked() {
                            self.video_settings.rotate = deg;
                            self.apply_video_enhancements();
                            self.save_media_settings();
                        }
                    }
                });

                ui.add_space(4.0);
                egui::CollapsingHeader::new(RichText::new("Picture & Anime4K").size(11.0).strong())
                    .default_open(false)
                    .show(ui, |ui| {
                        let mut adj_changed = false;
                        adj_changed |= ui
                            .add(
                                egui::Slider::new(&mut self.video_settings.brightness, -100..=100)
                                    .text("Brightness"),
                            )
                            .changed();
                        adj_changed |= ui
                            .add(
                                egui::Slider::new(&mut self.video_settings.contrast, -100..=100)
                                    .text("Contrast"),
                            )
                            .changed();
                        adj_changed |= ui
                            .add(
                                egui::Slider::new(&mut self.video_settings.saturation, -100..=100)
                                    .text("Saturation"),
                            )
                            .changed();
                        adj_changed |= ui
                            .add(
                                egui::Slider::new(&mut self.video_settings.gamma, -100..=100)
                                    .text("Gamma"),
                            )
                            .changed();
                        adj_changed |= ui
                            .add(
                                egui::Slider::new(&mut self.video_settings.sharpen, -2.0..=5.0)
                                    .text("Sharpen"),
                            )
                            .changed();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Anime4K:").size(10.5));
                            egui::ComboBox::from_id_salt("hud_anime4k_combo")
                                .selected_text(self.anime4k_preset.as_str())
                                .width(155.0)
                                .show_ui(ui, |ui| {
                                    for preset in [
                                        Anime4KPreset::Disabled,
                                        Anime4KPreset::ModeA,
                                        Anime4KPreset::ModeB,
                                        Anime4KPreset::ModeC,
                                        Anime4KPreset::ModeAA,
                                        Anime4KPreset::ModeBB,
                                        Anime4KPreset::ModeCA,
                                    ] {
                                        if ui
                                            .selectable_label(
                                                self.anime4k_preset == preset,
                                                preset.as_str(),
                                            )
                                            .clicked()
                                        {
                                            self.anime4k_preset = preset;
                                            adj_changed = true;
                                        }
                                    }
                                });
                        });
                        if adj_changed {
                            self.apply_video_enhancements();
                            self.save_media_settings();
                        }
                        if ui.small_button("Reset Picture").clicked() {
                            self.execute_player_action(PlayerAction::ResetVideoAdjustments, ctx);
                        }
                    });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if icons::icon_text_button(
                        ui,
                        Icon::Screenshot,
                        "Screenshot",
                        "Save a PNG of the current frame",
                    )
                    .clicked()
                    {
                        self.execute_player_action(PlayerAction::Screenshot, ctx);
                    }
                    if ui
                        .button("Reset all")
                        .on_hover_text(
                            "Restore auto aspect, default crop, 100% zoom and centred pan",
                        )
                        .clicked()
                    {
                        self.apply_aspect("auto");
                        let _ = self.controller.set_crop_preset(CropPreset::Default);
                        let _ = self.controller.set_video_zoom(0.0);
                        let _ = self.controller.reset_video_pan();
                        let _ = self.controller.set_scaling_mode(ScalingMode::Fit);
                        self.video_settings.rotate = 0;
                        self.apply_video_enhancements();
                        self.push_osd("Video view reset");
                    }
                });
            });

        if !open {
            self.player_view_menu_open = false;
        }
    }
}

/// Small selected/unselected pill used across the video-view popover.
fn chip(selected: bool, label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).size(10.5).color(if selected {
        BrandPalette::OBSIDIAN
    } else {
        BrandPalette::PRIMARY_TEXT
    }))
    .fill(if selected {
        BrandPalette::ELECTRIC_LIME
    } else {
        BrandPalette::SLATE_SURFACE
    })
    .stroke(egui::Stroke::new(
        1.0_f32,
        if selected {
            BrandPalette::ELECTRIC_LIME
        } else {
            BrandPalette::BORDER_SLATE
        },
    ))
    .min_size(egui::vec2(0.0, 22.0))
}

impl MuvrixApp {
    /// Right-click menu on the video surface. Groups mirror the toolbars so
    /// every action is reachable without leaving the picture.
    pub(crate) fn player_context_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.set_min_width(230.0);

        let playing = *self.controller.state() == PlaybackState::Playing;
        if ui.button(if playing { "Pause" } else { "Play" }).clicked() {
            self.execute_player_action(PlayerAction::PlayPause, ctx);
            ui.close_menu();
        }
        if ui.button("Stop").clicked() {
            self.execute_player_action(PlayerAction::Stop, ctx);
            ui.close_menu();
        }
        ui.horizontal(|ui| {
            if ui.button("Back 10s").clicked() {
                self.execute_player_action(PlayerAction::SeekBackwardMedium, ctx);
                ui.close_menu();
            }
            if ui.button("Forward 10s").clicked() {
                self.execute_player_action(PlayerAction::SeekForwardMedium, ctx);
                ui.close_menu();
            }
        });

        ui.separator();

        ui.menu_button("Audio", |ui| {
            let tracks: Vec<TrackInfo> = self
                .controller
                .tracks_by_type(TrackType::Audio)
                .into_iter()
                .cloned()
                .collect();
            let selected = self
                .controller
                .selected_track(TrackType::Audio)
                .map(|t| t.id);
            if ui.selectable_label(selected.is_none(), "Off").clicked() {
                let _ = self.controller.set_audio_track(None);
                ui.close_menu();
            }
            for track in &tracks {
                if ui
                    .selectable_label(selected == Some(track.id), format_track_label(track))
                    .clicked()
                {
                    let _ = self.controller.set_audio_track(Some(track.id));
                    ui.close_menu();
                }
            }
            ui.separator();
            if ui.button("Cycle audio track").clicked() {
                self.execute_player_action(PlayerAction::CycleAudioTrack, ctx);
                ui.close_menu();
            }
        });

        ui.menu_button("Subtitles", |ui| {
            let tracks: Vec<TrackInfo> = self
                .controller
                .tracks_by_type(TrackType::Subtitle)
                .into_iter()
                .cloned()
                .collect();
            let selected = self
                .controller
                .selected_track(TrackType::Subtitle)
                .map(|t| t.id);
            if ui.selectable_label(selected.is_none(), "Off").clicked() {
                let _ = self.controller.set_subtitle_track(None);
                ui.close_menu();
            }
            for track in &tracks {
                if ui
                    .selectable_label(selected == Some(track.id), format_track_label(track))
                    .clicked()
                {
                    let _ = self.controller.set_subtitle_track(Some(track.id));
                    ui.close_menu();
                }
            }
            ui.separator();
            if ui.button("Load subtitle file…").clicked() {
                self.execute_player_action(PlayerAction::AddSubtitleFile, ctx);
                ui.close_menu();
            }
        });

        ui.menu_button("Video", |ui| {
            ui.menu_button("Video track", |ui| {
                let vtracks: Vec<TrackInfo> = self
                    .controller
                    .tracks_by_type(TrackType::Video)
                    .into_iter()
                    .cloned()
                    .collect();
                let vselected = self
                    .controller
                    .selected_track(TrackType::Video)
                    .map(|t| t.id);
                if ui.selectable_label(vselected.is_none(), "Off").clicked() {
                    let _ = self.controller.set_video_track(None);
                    ui.close_menu();
                }
                for track in &vtracks {
                    if ui
                        .selectable_label(vselected == Some(track.id), format_track_label(track))
                        .clicked()
                    {
                        let _ = self.controller.set_video_track(Some(track.id));
                        ui.close_menu();
                    }
                }
            });
            if ui.button("Aspect ratio…").clicked() {
                self.player_view_menu_open = true;
                ui.close_menu();
            }
            for (value, label) in ASPECT_PRESETS.iter().take(4) {
                if ui.button(format!("Aspect {label}")).clicked() {
                    self.apply_aspect(value);
                    ui.close_menu();
                }
            }
            ui.separator();
            ui.menu_button("Rotate", |ui| {
                for deg in [0, 90, 180, 270] {
                    if ui
                        .selectable_label(
                            (self.video_settings.rotate % 360) == deg,
                            format!("{deg}°"),
                        )
                        .clicked()
                    {
                        self.video_settings.rotate = deg;
                        self.apply_video_enhancements();
                        self.save_media_settings();
                        ui.close_menu();
                    }
                }
            });
            if ui.button("Zoom in").clicked() {
                self.execute_player_action(PlayerAction::ZoomIn, ctx);
                ui.close_menu();
            }
            if ui.button("Zoom out").clicked() {
                self.execute_player_action(PlayerAction::ZoomOut, ctx);
                ui.close_menu();
            }
            if ui.button("Reset zoom & pan").clicked() {
                self.execute_player_action(PlayerAction::ResetZoom, ctx);
                self.execute_player_action(PlayerAction::CenterVideo, ctx);
                ui.close_menu();
            }
            ui.separator();
            ui.menu_button("Skip duration", |ui| {
                for secs in [5.0_f64, 10.0, 30.0, 60.0] {
                    if ui
                        .selectable_label(
                            (self.skip_seconds - secs).abs() < 0.5,
                            format!("{secs:.0} s"),
                        )
                        .clicked()
                    {
                        self.skip_seconds = secs;
                        ui.close_menu();
                    }
                }
            });
            ui.separator();
            let mut deinterlace = self.controller.deinterlace();
            if ui.checkbox(&mut deinterlace, "Deinterlace").changed() {
                let _ = self.controller.set_deinterlace(deinterlace);
            }
            let mut borderless = self.borderless_mode;
            if ui.checkbox(&mut borderless, "Borderless Window").changed() {
                self.toggle_borderless(ctx);
                ui.close_menu();
            }
            if ui.button("Screenshot").clicked() {
                self.execute_player_action(PlayerAction::Screenshot, ctx);
                ui.close_menu();
            }
            if ui.button("Screenshot (No Subtitles)").clicked() {
                self.execute_player_action(PlayerAction::ScreenshotWithoutSubtitles, ctx);
                ui.close_menu();
            }
            if ui.button("Screenshot (Window)").clicked() {
                self.capture_screenshot(ScreenshotMode::Window);
                ui.close_menu();
            }
            if ui
                .button(if self.recording_output_path.is_some() {
                    "Stop Stream Recording"
                } else {
                    "Record Stream..."
                })
                .clicked()
            {
                self.toggle_stream_recording();
                ui.close_menu();
            }
        });

        ui.separator();

        if ui.button("Playlist").clicked() {
            self.show_playlist_drawer = !self.show_playlist_drawer;
            ui.close_menu();
        }
        if ui.button("Settings").clicked() {
            self.current_view = AppView::Settings;
            ui.close_menu();
        }
        if ui
            .button(if self.is_fullscreen {
                "Exit fullscreen"
            } else {
                "Fullscreen"
            })
            .clicked()
        {
            self.execute_player_action(PlayerAction::ToggleFullscreen, ctx);
            ui.close_menu();
        }
        if ui.button("Disc / Capture / Cast...").clicked() {
            self.detected_devices = muvrix_core::detect_local_media_devices();
            self.devices_modal_open = true;
            ui.close_menu();
        }
        if ui.button("More controls…").clicked() {
            self.player_more_overflow_open = true;
            ui.close_menu();
        }
    }

    /// Transient centred OSD for shortcut-driven changes (volume, speed, seek,
    /// delays, aspect, crop, zoom).
    pub(crate) fn render_osd(&mut self, ctx: &egui::Context) {
        // User explicitly hid the HUD/OSD: show nothing transient.
        if self.osd_manually_hidden {
            return;
        }

        // Transient Center Icon Feedback (Play / Pause / Seek / Mute)
        if !self.capture.enabled() {
            if let Some((icon, label, shown_at)) = self.center_feedback.clone() {
                let elapsed = shown_at.elapsed();
                let lifetime = std::time::Duration::from_millis(750);
                if elapsed >= lifetime {
                    self.center_feedback = None;
                } else {
                    let fade = lifetime.saturating_sub(elapsed).as_secs_f32() / 0.30;
                    let alpha = if ctx.style().animation_time <= 0.0 || self.reduce_motion {
                        1.0
                    } else {
                        fade.clamp(0.0, 1.0)
                    };
                    egui::Area::new(egui::Id::new("player_center_feedback"))
                        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                        .order(egui::Order::Foreground)
                        .interactable(false)
                        .show(ctx, |ui| {
                            egui::Frame::NONE
                                .fill(BrandPalette::with_alpha(
                                    BrandPalette::SCRIM,
                                    (195.0 * alpha) as u8,
                                ))
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    BrandPalette::BORDER_SLATE.gamma_multiply(alpha),
                                ))
                                .corner_radius(28.0)
                                .inner_margin(egui::Margin::symmetric(20, 14))
                                .show(ui, |ui| {
                                    ui.vertical_centered(|ui| {
                                        icons::icon_label(
                                            ui,
                                            icon,
                                            28.0,
                                            BrandPalette::ELECTRIC_LIME.gamma_multiply(alpha),
                                        );
                                        if !label.is_empty() {
                                            ui.label(
                                                RichText::new(label).size(12.5).strong().color(
                                                    BrandPalette::PRIMARY_TEXT
                                                        .gamma_multiply(alpha),
                                                ),
                                            );
                                        }
                                    });
                                });
                        });
                    ctx.request_repaint_after(std::time::Duration::from_millis(60));
                }
            }
        }

        let Some((text, shown_at)) = self.osd_notice.clone() else {
            return;
        };
        let elapsed = shown_at.elapsed();
        let lifetime = std::time::Duration::from_millis(2200);
        if elapsed >= lifetime {
            self.osd_notice = None;
            return;
        }
        let fade = lifetime.saturating_sub(elapsed).as_secs_f32() / 0.45;
        // Reduced-motion fallback: no fade-out animation.
        let alpha = if ctx.style().animation_time <= 0.0 {
            1.0
        } else {
            fade.clamp(0.0, 1.0)
        };

        egui::Area::new(egui::Id::new("player_osd"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -168.0])
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(BrandPalette::with_alpha(
                        BrandPalette::SCRIM,
                        (200.0 * alpha) as u8,
                    ))
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        BrandPalette::BORDER_SLATE.gamma_multiply(alpha),
                    ))
                    .corner_radius(crate::ui_components::RADIUS_PANEL)
                    .inner_margin(egui::Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        // Keep the OSD on a single line. The Area auto-sizes
                        // from its previous frame, so a longer message (e.g.
                        // a seek with timestamps) would otherwise wrap into a
                        // tall, unreadable column.
                        ui.add(
                            egui::Label::new(
                                RichText::new(text)
                                    .size(13.0)
                                    .strong()
                                    .color(BrandPalette::PRIMARY_TEXT.gamma_multiply(alpha)),
                            )
                            .wrap_mode(egui::TextWrapMode::Extend),
                        );
                    });
            });

        ctx.request_repaint_after(std::time::Duration::from_millis(80));
    }
    /// Live playback statistics overlay.
    ///
    /// Every row is a real libmpv property sampled on the diagnostics worker
    /// (never on this thread), so opening the overlay cannot stall playback.
    pub(crate) fn render_playback_stats(&mut self, ctx: &egui::Context) {
        if !self.show_playback_stats {
            return;
        }
        if let Some(probe) = &self.diagnostics {
            probe.set_enabled(true);
        }
        // Keep the low-rate probes fresh while the overlay is being looked at:
        // the sampler runs off-thread, so asking it for a sample cannot stall a
        // frame, and the numbers on screen stay current.
        self.slow_metrics.request_refresh();
        let snap = self
            .diagnostics
            .as_ref()
            .map(|p| p.snapshot())
            .unwrap_or_default();

        let mut open = true;
        let mut export_clicked = false;
        let fmt_opt = |v: Option<f64>, unit: &str| match v {
            Some(x) if x.is_finite() => format!("{x:.2}{unit}"),
            _ => "—".to_string(),
        };
        let fmt_int = |v: Option<i64>| v.map(|x| x.to_string()).unwrap_or_else(|| "—".into());

        egui::Window::new("Playback Statistics")
            .open(&mut open)
            .resizable(true)
            .collapsible(false)
            .default_width(430.0)
            .anchor(egui::Align2::RIGHT_TOP, [-12.0, 100.0])
            .frame(
                egui::Frame::NONE
                    .fill(BrandPalette::ELEVATED_CARD)
                    .stroke(egui::Stroke::new(1.0_f32, BrandPalette::BORDER_SLATE))
                    .corner_radius(crate::ui_components::RADIUS_PANEL)
                    .inner_margin(egui::Margin::symmetric(12, 10)),
            )
            .show(ctx, |ui| {
                let verdict = snap.drop_verdict();
                let healthy = verdict.starts_with("Nominal");
                ui.label(
                    RichText::new(verdict)
                        .size(11.5)
                        .strong()
                        .color(if healthy {
                            BrandPalette::ELECTRIC_LIME
                        } else {
                            BrandPalette::GOLD
                        }),
                );
                ui.add_space(4.0);

                egui::ScrollArea::vertical()
                    .max_height(420.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let grid = |ui: &mut egui::Ui| {
                            egui::Grid::new("playback_stats_grid")
                                .num_columns(2)
                                .spacing([14.0, 2.0])
                                .show(ui, |ui| {
                                    let header = |ui: &mut egui::Ui, text: &str| {
                                        ui.label(
                                            RichText::new(text)
                                                .size(10.0)
                                                .strong()
                                                .color(BrandPalette::ELECTRIC_LIME),
                                        );
                                        ui.end_row();
                                    };
                                    let row = |ui: &mut egui::Ui, k: &str, v: String| {
                                        ui.label(
                                            RichText::new(k)
                                                .size(10.5)
                                                .color(BrandPalette::MUTED_TEXT),
                                        );
                                        ui.label(
                                            RichText::new(v)
                                                .monospace()
                                                .size(10.5)
                                                .color(BrandPalette::PRIMARY_TEXT),
                                        );
                                        ui.end_row();
                                    };

                                    header(ui, "VIDEO");
                                    row(
                                        ui,
                                        "Codec",
                                        format!("{} {}", snap.video_codec, snap.codec_profile),
                                    );
                                    row(
                                        ui,
                                        "Resolution",
                                        format!("{}×{}", snap.width, snap.height),
                                    );
                                    row(ui, "Bit depth", fmt_int(snap.bit_depth));
                                    row(ui, "Pixel format", snap.pixel_format.clone());
                                    row(ui, "Output format", snap.output_pixel_format.clone());
                                    row(
                                        ui,
                                        "Colour",
                                        format!(
                                            "{} / {}",
                                            snap.colour_gamma, snap.colour_primaries
                                        ),
                                    );
                                    row(ui, "HDR", snap.hdr.clone());
                                    row(ui, "Source FPS", fmt_opt(snap.container_fps, ""));
                                    row(ui, "Estimated FPS", fmt_opt(snap.estimated_fps, ""));
                                    // libmpv cannot report display-fps through the
                                    // embedded render API (no VO owns a display). The
                                    // windowing system does report the panel rate, so
                                    // show that and name its source.
                                    row(
                                        ui,
                                        "Display FPS",
                                        match self.display_refresh_hz {
                                            Some(hz) => format!("{hz:.3} (panel)"),
                                            None => "unavailable (no monitor rate)".into(),
                                        },
                                    );
                                    row(ui, "Video output", snap.current_vo.clone());
                                    row(
                                        ui,
                                        "HW decoder",
                                        format!(
                                            "{} (requested {})",
                                            snap.hwdec_current, snap.hwdec_requested
                                        ),
                                    );
                                    row(
                                        ui,
                                        "Filters",
                                        if snap.video_filters.is_empty() {
                                            "none".into()
                                        } else {
                                            snap.video_filters.clone()
                                        },
                                    );

                                    header(ui, "FRAME PACING");
                                    row(
                                        ui,
                                        "VO drops",
                                        format!("{} ({:.1}/s)", snap.vo_drops, snap.vo_drop_rate),
                                    );
                                    row(
                                        ui,
                                        "Decoder drops",
                                        format!(
                                            "{} ({:.1}/s)",
                                            snap.decoder_drops, snap.decoder_drop_rate
                                        ),
                                    );
                                    row(ui, "Delayed frames", snap.delayed_frames.to_string());
                                    row(ui, "Mistimed frames", fmt_int(snap.mistimed_frames));
                                    row(
                                        ui,
                                        "Display sync",
                                        match snap.display_sync {
                                            Some(true) => "active".into(),
                                            Some(false) => "inactive".into(),
                                            None => "—".into(),
                                        },
                                    );
                                    row(ui, "VSync ratio", fmt_opt(snap.vsync_ratio, ""));
                                    row(ui, "A/V sync", fmt_opt(snap.avsync, " s"));
                                    row(
                                        ui,
                                        "Total sync change",
                                        fmt_opt(snap.total_avsync_change, " s"),
                                    );

                                    header(ui, "AUDIO");
                                    row(ui, "Codec", snap.audio_codec.clone());
                                    row(ui, "Sample rate", fmt_int(snap.sample_rate));
                                    row(ui, "Channels", fmt_int(snap.channels));
                                    row(ui, "Output", snap.current_ao.clone());
                                    row(ui, "Device", snap.audio_device.clone());
                                    row(ui, "Audio delay", fmt_opt(snap.audio_delay, " s"));
                                    row(ui, "Subtitle delay", fmt_opt(snap.sub_delay, " s"));

                                    header(ui, "RENDER THREAD");
                                    row(
                                        ui,
                                        "HUD build",
                                        match self.hud_build_us {
                                            Some(us) => format!("{:.2} ms", us as f64 / 1000.0),
                                            None => "—".into(),
                                        },
                                    );
                                    row(
                                        ui,
                                        "UI paint",
                                        match self.ui_paint_us {
                                            Some(us) => format!("{:.2} ms", us as f64 / 1000.0),
                                            None => "—".into(),
                                        },
                                    );
                                    row(
                                        ui,
                                        "GPU utilisation",
                                        "not measured (no intel_gpu_top)".into(),
                                    );
                                    row(
                                        ui,
                                        "Decode engine util",
                                        "not measured (no intel_gpu_top)".into(),
                                    );
                                    row(
                                        ui,
                                        "Audio xruns",
                                        "not exposed by libmpv (see pw-top ERR)".into(),
                                    );

                                    header(ui, "DELIVERY & SYSTEM");
                                    row(ui, "Demuxer cache", fmt_opt(snap.cache_duration, " s"));
                                    row(ui, "Cache speed", fmt_opt(snap.cache_speed, " B/s"));
                                    row(ui, "Video bitrate", fmt_opt(snap.video_bitrate, " bit/s"));
                                    row(
                                        ui,
                                        "Playback speed",
                                        format!("{:.2}×", self.controller.speed()),
                                    );
                                    row(ui, "CPU", fmt_opt(snap.cpu_percent, " %"));
                                    row(ui, "Memory", fmt_opt(snap.rss_mib, " MiB"));
                                    row(ui, "Samples", snap.sample_count.to_string());
                                });
                        };
                        grid(ui);
                    });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .button("Export report")
                        .on_hover_text(
                            "Writes JSON + text diagnostics to the MUVRIX config directory",
                        )
                        .clicked()
                    {
                        export_clicked = true;
                    }
                    ui.label(
                        RichText::new("Ctrl+I toggles, Ctrl+Shift+I exports")
                            .size(9.5)
                            .color(BrandPalette::MUTED_TEXT),
                    );
                });
            });

        if export_clicked {
            self.execute_player_action(PlayerAction::ExportDiagnostics, ctx);
        }
        if !open {
            self.show_playback_stats = false;
        }
        if let Some(probe) = &self.diagnostics {
            probe.set_enabled(self.show_playback_stats);
        }
        // Keep the snapshot fresh while visible without repainting otherwise.
        if self.show_playback_stats {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    /// Dedicated A/V and subtitle synchronisation panel.
    ///
    /// Defaults are always zero: manual delay is a correction for genuinely
    /// mistimed media, never a way to hide a broken clock.
    pub(crate) fn render_sync_panel(&mut self, ctx: &egui::Context) {
        if !self.sync_panel_open {
            return;
        }
        let mut open = true;
        let step = self.sync_adjust_ms / 1000.0;
        let audio = self.controller.audio_delay().unwrap_or(0.0);
        let sub = self.controller.sub_delay();
        let mut apply_audio: Option<f64> = None;
        let mut apply_sub: Option<f64> = None;

        egui::Window::new("A/V Synchronisation")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -128.0])
            .frame(
                egui::Frame::NONE
                    .fill(BrandPalette::ELEVATED_CARD)
                    .stroke(egui::Stroke::new(1.0_f32, BrandPalette::BORDER_SLATE))
                    .corner_radius(crate::ui_components::RADIUS_PANEL)
                    .inner_margin(egui::Margin::symmetric(14, 10)),
            )
            .show(ctx, |ui| {
                ui.set_width(320.0);
                ui.horizontal(|ui| {
                    icons::icon_label(ui, Icon::Sliders, 14.0, BrandPalette::ELECTRIC_LIME);
                    ui.label(
                        RichText::new("Adjustment increment")
                            .size(11.0)
                            .color(BrandPalette::MUTED_TEXT),
                    );
                    for ms in [10.0_f64, 50.0, 100.0] {
                        ui.selectable_value(
                            &mut self.sync_adjust_ms,
                            ms,
                            RichText::new(format!("{ms:.0} ms")).size(10.5),
                        );
                    }
                });

                ui.add_space(6.0);
                ui.label(
                    RichText::new("AUDIO / VIDEO")
                        .size(10.0)
                        .strong()
                        .color(BrandPalette::ELECTRIC_LIME),
                );
                ui.horizontal(|ui| {
                    if ui
                        .button(format!("−{:.0} ms", self.sync_adjust_ms))
                        .clicked()
                    {
                        apply_audio = Some(audio - step);
                    }
                    let mut ms = audio * 1000.0;
                    let resp = ui.add(
                        egui::DragValue::new(&mut ms)
                            .speed(5.0)
                            .range(-10_000.0..=10_000.0)
                            .suffix(" ms"),
                    );
                    if resp.changed() {
                        apply_audio = Some(ms / 1000.0);
                    }
                    if ui
                        .button(format!("+{:.0} ms", self.sync_adjust_ms))
                        .clicked()
                    {
                        apply_audio = Some(audio + step);
                    }
                    if ui.button("Reset").clicked() {
                        apply_audio = Some(0.0);
                    }
                });
                ui.label(
                    RichText::new(format!(
                        "Audio delay: {:+.0} ms  ({})",
                        audio * 1000.0,
                        if audio.abs() < 0.0005 {
                            "in sync"
                        } else if audio > 0.0 {
                            "audio delayed"
                        } else {
                            "audio advanced"
                        }
                    ))
                    .monospace()
                    .size(10.5)
                    .color(BrandPalette::PRIMARY_TEXT),
                );

                ui.add_space(8.0);
                ui.label(
                    RichText::new("AUDIO / SUBTITLE")
                        .size(10.0)
                        .strong()
                        .color(BrandPalette::ELECTRIC_LIME),
                );
                ui.horizontal(|ui| {
                    if ui
                        .button(format!("−{:.0} ms", self.sync_adjust_ms))
                        .clicked()
                    {
                        apply_sub = Some(sub - step);
                    }
                    let mut ms = sub * 1000.0;
                    let resp = ui.add(
                        egui::DragValue::new(&mut ms)
                            .speed(5.0)
                            .range(-10_000.0..=10_000.0)
                            .suffix(" ms"),
                    );
                    if resp.changed() {
                        apply_sub = Some(ms / 1000.0);
                    }
                    if ui
                        .button(format!("+{:.0} ms", self.sync_adjust_ms))
                        .clicked()
                    {
                        apply_sub = Some(sub + step);
                    }
                    if ui.button("Reset").clicked() {
                        apply_sub = Some(0.0);
                    }
                });
                ui.label(
                    RichText::new(format!("Subtitle delay: {:+.0} ms", sub * 1000.0))
                        .monospace()
                        .size(10.5)
                        .color(BrandPalette::PRIMARY_TEXT),
                );

                ui.add_space(6.0);
                ui.label(
                    RichText::new("K / J adjust audio; H / G adjust subtitles")
                        .size(9.5)
                        .color(BrandPalette::MUTED_TEXT),
                );
            });

        if let Some(value) = apply_audio {
            let _ = self.controller.set_audio_delay(value);
            self.push_osd(format!("Audio delay: {:+.0} ms", value * 1000.0));
        }
        if let Some(value) = apply_sub {
            let _ = self.controller.set_subtitle_delay(value);
            self.push_osd(format!("Subtitle delay: {:+.0} ms", value * 1000.0));
        }
        self.sync_panel_open = open;
    }

    /// Toggles `libmpv`'s native `stream-record` recording to an MKV/TS output file.
    pub(crate) fn toggle_stream_recording(&mut self) {
        if let Some(prev_path) = self.recording_output_path.take() {
            let _ = self
                .controller
                .handle()
                .set_property_string("stream-record", "");
            self.push_osd("Stream recording stopped");
            self.status_message = format!("Recording saved: {prev_path}");
            return;
        }
        if self.controller.current_file().is_none() {
            self.push_osd("Open a media stream before recording");
            return;
        }
        if let Some(file) = rfd::FileDialog::new()
            .set_title("Record Stream Output")
            .set_file_name("muvrix-recording.mkv")
            .add_filter("Matroska / MPEG-TS", &["mkv", "ts", "mp4"])
            .save_file()
        {
            let path_str = file.to_string_lossy().to_string();
            match self
                .controller
                .handle()
                .set_property_string("stream-record", &path_str)
            {
                Ok(()) => {
                    self.recording_output_path = Some(path_str.clone());
                    self.push_osd("Recording started");
                    self.status_message = format!("Recording to: {path_str}");
                }
                Err(e) => {
                    self.push_osd(format!("Recording failed: {e}"));
                }
            }
        }
    }

    /// Trims and exports the current A-B loop range via `ffmpeg -c copy` in a background thread.
    pub(crate) fn export_ab_clip_ffmpeg(&mut self, ctx: &egui::Context, a: f64, b: f64) {
        let Some(input_file) = self.controller.current_file().map(str::to_string) else {
            self.push_osd("No active media file");
            return;
        };
        let ext = std::path::Path::new(&input_file)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("mkv");
        let stem = std::path::Path::new(&input_file)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("clip");
        let default_name = format!("{stem}_clip_{:.0}-{:.0}.{ext}", a.max(0.0), b.max(a));
        let Some(out_file) = rfd::FileDialog::new()
            .set_title("Export A-B Segment Clip")
            .set_file_name(&default_name)
            .save_file()
        else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.clip_export_running = true;
        self.clip_export_rx = Some(rx);
        let repaint = ctx.clone();
        let start = a.max(0.0);
        let end = b.max(start + 0.1);
        std::thread::spawn(move || {
            let res = muvrix_player::export_ab_clip(&input_file, &out_file, start, end);
            let _ = tx.send(res);
            repaint.request_repaint();
        });
    }

    /// Floating Online Subtitle Search & Download dialog (C6).
    pub(crate) fn render_online_subtitle_modal(&mut self, ctx: &egui::Context) {
        if !self.online_sub_modal_open {
            return;
        }
        let mut open = self.online_sub_modal_open;
        let mut trigger_search = false;
        let mut trigger_download: Option<muvrix_core::OnlineSubtitleResult> = None;
        let mut api_key_changed = false;

        egui::Window::new("Online Subtitle Search")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(520.0)
            .frame(
                egui::Frame::NONE
                    .fill(BrandPalette::ELEVATED_CARD)
                    .stroke(Stroke::new(1.0_f32, BrandPalette::BORDER_SLATE))
                    .corner_radius(crate::ui_components::RADIUS_PANEL)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Title / Release:");
                    let q_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.online_sub_query)
                            .desired_width(240.0)
                            .hint_text("Movie or episode title..."),
                    );
                    ui.label("Lang:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.online_sub_lang)
                            .desired_width(48.0)
                            .hint_text("en"),
                    );
                    if ui
                        .add_enabled(!self.online_sub_searching, egui::Button::new("Search"))
                        .clicked()
                        || (q_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    {
                        trigger_search = true;
                    }
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("OpenSubtitles API Key (optional):")
                            .size(11.0)
                            .color(BrandPalette::SECONDARY_TEXT),
                    );
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.opensubtitles_api_key)
                                .password(true)
                                .desired_width(210.0)
                                .hint_text("Uses public search if empty"),
                        )
                        .changed()
                    {
                        api_key_changed = true;
                    }
                });

                if self.online_sub_searching {
                    ui.label(
                        RichText::new("Searching subtitle providers...")
                            .size(11.5)
                            .color(BrandPalette::GOLD),
                    );
                } else if self.online_sub_downloading {
                    ui.label(
                        RichText::new("Downloading and attaching subtitle...")
                            .size(11.5)
                            .color(BrandPalette::GOLD),
                    );
                } else if let Some(ref msg) = self.online_sub_status {
                    ui.label(
                        RichText::new(msg)
                            .size(11.5)
                            .color(BrandPalette::SECONDARY_TEXT),
                    );
                }

                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        if self.online_sub_results.is_empty() {
                            ui.label(
                                RichText::new(
                                    "Enter a title or open a local video and click Search.",
                                )
                                .size(11.5)
                                .color(BrandPalette::MUTED_TEXT),
                            );
                        } else {
                            for item in &self.online_sub_results {
                                ui.horizontal(|ui| {
                                    if item.hash_matched {
                                        ui.label(
                                            RichText::new("[HASH MATCH]")
                                                .size(10.0)
                                                .strong()
                                                .color(BrandPalette::ELECTRIC_LIME),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(format!("[{}]", item.language))
                                            .monospace()
                                            .size(11.0)
                                            .color(BrandPalette::INFO_BLUE),
                                    );
                                    ui.add(
                                        egui::Label::new(RichText::new(&item.file_name).size(11.5))
                                            .truncate(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add_enabled(
                                                    !self.online_sub_downloading,
                                                    egui::Button::new("Download & Load").small(),
                                                )
                                                .clicked()
                                            {
                                                trigger_download = Some(item.clone());
                                            }
                                            ui.label(
                                                RichText::new(format!("{} dl", item.downloads))
                                                    .size(10.0)
                                                    .color(BrandPalette::MUTED_TEXT),
                                            );
                                        },
                                    );
                                });
                            }
                        }
                    });
            });

        self.online_sub_modal_open = open;
        if api_key_changed {
            self.schedule_media_settings_save();
        }
        if trigger_search && !self.online_sub_searching {
            let query = self.online_sub_query.clone();
            let lang = self.online_sub_lang.clone();
            let api_key = self.opensubtitles_api_key.clone();
            let cur_file = self.controller.current_file().map(std::path::PathBuf::from);
            let (tx, rx) = std::sync::mpsc::channel();
            self.online_sub_searching = true;
            self.online_sub_search_rx = Some(rx);
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let movie_hash = cur_file
                    .as_deref()
                    .filter(|p| p.is_file())
                    .and_then(|p| muvrix_core::compute_opensubtitles_hash(p).ok())
                    .map(|(h, _)| h);
                let res = muvrix_core::search_subtitles(
                    &query,
                    movie_hash.as_deref(),
                    &lang,
                    Some(&api_key),
                );
                let _ = tx.send(res);
                repaint.request_repaint();
            });
        }
        if let Some(item) = trigger_download {
            let api_key = self.opensubtitles_api_key.clone();
            let dest_path = if let Some(cur) = self.controller.current_file() {
                let cur_p = std::path::Path::new(cur);
                if let Some(parent) = cur_p.parent().filter(|p| !p.as_os_str().is_empty()) {
                    let stem = cur_p.file_stem().and_then(|s| s.to_str()).unwrap_or("sub");
                    parent.join(format!("{stem}.{}.srt", item.language))
                } else {
                    std::env::temp_dir().join(&item.file_name)
                }
            } else {
                std::env::temp_dir().join(&item.file_name)
            };
            let (tx, rx) = std::sync::mpsc::channel();
            self.online_sub_downloading = true;
            self.online_sub_dl_rx = Some(rx);
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let res = muvrix_core::download_subtitle(&item, Some(&api_key), &dest_path);
                let _ = tx.send(res);
                repaint.request_repaint();
            });
        }
    }

    /// Floating Optical Disc, Capture Device & DLNA Casting modal (C9).
    pub(crate) fn render_devices_and_cast_modal(&mut self, ctx: &egui::Context) {
        if !self.devices_modal_open {
            return;
        }
        let mut open = self.devices_modal_open;
        let mut launch_uri: Option<String> = None;
        let mut refresh_devices = false;
        let mut scan_dlna = false;
        let mut cast_target: Option<muvrix_core::CastRenderer> = None;

        egui::Window::new("Optical Discs, Capture Devices & Network Casting")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(520.0)
            .frame(
                egui::Frame::NONE
                    .fill(BrandPalette::ELEVATED_CARD)
                    .stroke(Stroke::new(1.0_f32, BrandPalette::BORDER_SLATE))
                    .corner_radius(crate::ui_components::RADIUS_PANEL)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Detected Optical Drives & Capture Devices")
                            .strong()
                            .color(BrandPalette::ELECTRIC_LIME),
                    );
                    if ui.small_button("Refresh").clicked() {
                        refresh_devices = true;
                    }
                });
                if self.detected_devices.is_empty() {
                    ui.label(
                        RichText::new(
                            "No optical drives or capture devices detected automatically. Enter a device URI below.",
                        )
                        .size(11.0)
                        .color(BrandPalette::MUTED_TEXT),
                    );
                } else {
                    for dev in &self.detected_devices {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&dev.label).size(11.5));
                            if ui.small_button("Open").clicked() {
                                launch_uri = Some(dev.uri.clone());
                            }
                        });
                    }
                }

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Device / Disc URI:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.custom_device_uri)
                            .desired_width(220.0)
                            .hint_text("dvd://, bd://, av://v4l2:/dev/video0"),
                    );
                    if ui.button("Open URI").clicked() {
                        let u = self.custom_device_uri.trim().to_string();
                        if !u.is_empty() {
                            launch_uri = Some(u);
                        }
                    }
                });

                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("LAN Cast Targets (DLNA & Chromecast)")
                            .strong()
                            .color(BrandPalette::ACCENT_BLUE),
                    );
                    if ui
                        .add_enabled(
                            !self.dlna_discovering,
                            egui::Button::new("Scan LAN").small(),
                        )
                        .clicked()
                    {
                        scan_dlna = true;
                    }
                    if self.cast_http_server.is_some()
                        && ui.small_button("Stop Local Cast Server").clicked()
                    {
                        self.cast_http_server = None;
                        self.dlna_status = Some("Local media cast server stopped.".to_string());
                    }
                });

                if self.dlna_cast_url_input.trim().is_empty() {
                    if let Some(cur) = self.controller.current_file() {
                        if cur.starts_with("http://") || cur.starts_with("https://") {
                            self.dlna_cast_url_input = cur.to_string();
                        }
                    }
                }

                let local_active_file = self
                    .controller
                    .current_file()
                    .filter(|cur| !cur.contains("://") && std::path::Path::new(cur).is_file())
                    .map(str::to_string);

                if let Some(ref local_path) = local_active_file {
                    ui.label(
                        RichText::new(format!(
                            "Local file ready to stream over LAN HTTP: {}",
                            std::path::Path::new(local_path)
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or(local_path)
                        ))
                        .size(11.0)
                        .color(BrandPalette::ELECTRIC_LIME),
                    );
                }

                ui.horizontal(|ui| {
                    ui.label("Stream URL (optional override):");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.dlna_cast_url_input)
                            .desired_width(270.0)
                            .hint_text("Leave empty to cast active local file"),
                    );
                });

                if let Some(ref msg) = self.dlna_status {
                    ui.label(
                        RichText::new(msg)
                            .size(11.0)
                            .color(BrandPalette::SECONDARY_TEXT),
                    );
                }

                for r in &self.dlna_renderers {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("[{}]", r.protocol.label()))
                                .monospace()
                                .size(10.5)
                                .color(BrandPalette::GOLD),
                        );
                        ui.label(RichText::new(&r.friendly_name).strong().size(11.5));
                        let can_cast =
                            !self.dlna_cast_url_input.trim().is_empty() || local_active_file.is_some();
                        if ui
                            .add_enabled(can_cast, egui::Button::new("Cast").small())
                            .clicked()
                        {
                            cast_target = Some(r.clone());
                        }
                    });
                }
            });

        self.devices_modal_open = open;
        if refresh_devices {
            self.detected_devices = muvrix_core::detect_local_media_devices();
        }
        if let Some(uri) = launch_uri {
            self.load_file(&uri);
            self.devices_modal_open = false;
        }
        if scan_dlna && !self.dlna_discovering {
            let (tx, rx) = std::sync::mpsc::channel();
            self.dlna_discovering = true;
            self.dlna_status = Some("Scanning LAN via SSDP & mDNS...".to_string());
            self.dlna_discover_rx = Some(rx);
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let res = muvrix_core::discover_cast_renderers(1200);
                let _ = tx.send(res);
                repaint.request_repaint();
            });
        }
        if let Some(renderer) = cast_target {
            let override_url = self.dlna_cast_url_input.trim().to_string();
            let resolved_url = if !override_url.is_empty() {
                Ok(override_url)
            } else if let Some(cur) = self
                .controller
                .current_file()
                .filter(|p| !p.contains("://") && std::path::Path::new(p).is_file())
            {
                let peer_hint = if renderer.protocol == muvrix_core::CastProtocol::Chromecast {
                    format!(
                        "http://{}:{}",
                        renderer.cast_host.as_deref().unwrap_or("127.0.0.1"),
                        renderer.cast_port.max(80)
                    )
                } else {
                    renderer.location.clone()
                };
                match muvrix_core::LocalMediaCastServer::start(
                    std::path::PathBuf::from(cur),
                    &peer_hint,
                ) {
                    Ok((server, stream_url)) => {
                        self.cast_http_server = Some(server);
                        Ok(stream_url)
                    }
                    Err(e) => Err(e),
                }
            } else {
                Err("No HTTP stream URL or active local file to cast.".to_string())
            };

            match resolved_url {
                Ok(url) => {
                    let title = self
                        .controller
                        .media_title()
                        .unwrap_or_else(|| "Muvrix Stream".to_string());
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.dlna_status = Some(format!(
                        "Casting ({}) to {}...",
                        renderer.protocol.label(),
                        renderer.friendly_name
                    ));
                    self.dlna_cast_rx = Some(rx);
                    let repaint = ctx.clone();
                    std::thread::spawn(move || {
                        let name = renderer.friendly_name.clone();
                        let res = muvrix_core::cast_url_to_renderer(&renderer, &url, &title)
                            .map(|()| name);
                        let _ = tx.send(res);
                        repaint.request_repaint();
                    });
                }
                Err(e) => {
                    self.dlna_status = Some(format!("Cast failed: {e}"));
                }
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum TrackpadGestureOutput {
    SwipeNext,
    SwipePrev,
    ScrollSteps { step_x: f32, step_y: f32 },
}

fn classify_trackpad_point_delta(
    accum_x: &mut f32,
    accum_y: &mut f32,
    point_dx: f32,
    point_dy: f32,
    swipe_track_enabled: bool,
    swipe_cooldown_ready: bool,
) -> TrackpadGestureOutput {
    const TRACKPAD_STEP_PTS: f32 = 28.0;
    const TRACKPAD_SWIPE_IMPULSE_PTS: f32 = 65.0;

    if swipe_track_enabled
        && swipe_cooldown_ready
        && point_dx.abs() >= TRACKPAD_SWIPE_IMPULSE_PTS
        && point_dx.abs() > point_dy.abs() * 1.5
    {
        *accum_x = 0.0;
        return if point_dx > 0.0 {
            TrackpadGestureOutput::SwipeNext
        } else {
            TrackpadGestureOutput::SwipePrev
        };
    }

    *accum_x += point_dx;
    *accum_y += point_dy;
    let mut step_x = 0.0_f32;
    let mut step_y = 0.0_f32;
    if accum_y.abs() >= TRACKPAD_STEP_PTS {
        step_y = accum_y.signum();
        *accum_y %= TRACKPAD_STEP_PTS;
    }
    if accum_x.abs() >= TRACKPAD_STEP_PTS {
        step_x = accum_x.signum();
        *accum_x %= TRACKPAD_STEP_PTS;
    }
    TrackpadGestureOutput::ScrollSteps { step_x, step_y }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trackpad_point_accumulator_batches_small_deltas_and_detects_fast_swipes() {
        let mut ax = 0.0;
        let mut ay = 0.0;

        // Small deltas accumulate without firing prematurely
        assert_eq!(
            classify_trackpad_point_delta(&mut ax, &mut ay, 10.0, -12.0, true, true),
            TrackpadGestureOutput::ScrollSteps {
                step_x: 0.0,
                step_y: 0.0,
            }
        );
        // Crossing 28pt emits one vertical step and preserves remainder
        assert_eq!(
            classify_trackpad_point_delta(&mut ax, &mut ay, 5.0, -20.0, true, true),
            TrackpadGestureOutput::ScrollSteps {
                step_x: 0.0,
                step_y: -1.0,
            }
        );
        // Fast horizontal flick triggers SwipeNext when cooldown ready
        assert_eq!(
            classify_trackpad_point_delta(&mut ax, &mut ay, 72.0, 2.0, true, true),
            TrackpadGestureOutput::SwipeNext
        );
        // Same flick during cooldown does not re-trigger track switch
        assert!(matches!(
            classify_trackpad_point_delta(&mut ax, &mut ay, -72.0, 0.0, true, false),
            TrackpadGestureOutput::ScrollSteps { .. }
        ));
    }
}
