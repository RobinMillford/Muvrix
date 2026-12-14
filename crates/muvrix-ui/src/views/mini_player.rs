use eframe::egui::{self, CornerRadius, Pos2, Rect, RichText, Sense, Vec2};
use muvrix_player::{PlaybackState, SeekMode};

use crate::app::{format_timestamp, MuvrixApp};
use crate::branding::BrandPalette;
use crate::icons::{self, Icon};
use crate::views::AppView;

impl MuvrixApp {
    pub fn render_mini_player_deck(&mut self, ctx: &egui::Context) {
        if self.current_view == AppView::Player {
            return;
        }

        if *self.controller.state() == PlaybackState::Idle {
            return;
        }

        egui::TopBottomPanel::bottom("mini_player_deck")
            .resizable(false)
            .show(ctx, |ui| {
                if !self.ui_overlay_visible {
                    return;
                }
                ui.add_space(4.0);

                let time_pos = self.controller.time_pos();
                let duration = self.controller.duration();

                ui.horizontal(|ui| {
                    // Previous media
                    if icons::icon_button(ui, Icon::SkipPrevious, "Previous track").clicked() {
                        let _ = self.controller.playlist_prev();
                    }

                    // Play / Pause
                    let (play_icon, play_tip) = match self.controller.state() {
                        PlaybackState::Playing => (Icon::Pause, "Pause"),
                        _ => (Icon::Play, "Play"),
                    };
                    if icons::icon_button(ui, play_icon, play_tip).clicked() {
                        self.toggle_pause();
                    }

                    // Stop
                    if icons::icon_button(ui, Icon::Stop, "Stop playback").clicked() {
                        let _ = self.controller.stop();
                    }

                    // Seeks
                    if icons::icon_button(ui, Icon::SeekBackward, "Seek -5s").clicked() {
                        self.seek_relative(-5.0);
                    }
                    if icons::icon_button(ui, Icon::SeekForward, "Seek +5s").clicked() {
                        self.seek_relative(5.0);
                    }

                    // Next media
                    if icons::icon_button(ui, Icon::SkipNext, "Next track").clicked() {
                        let _ = self.controller.playlist_next();
                    }

                    ui.separator();

                    // Media Title & Time
                    let file_label = self
                        .controller
                        .current_file()
                        .map(|p| {
                            std::path::Path::new(p)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(p)
                                .to_string()
                        })
                        .unwrap_or_else(|| "Media".to_string());

                    ui.label(
                        RichText::new(&file_label)
                            .strong()
                            .color(BrandPalette::PRIMARY_TEXT),
                    );

                    let progress_str = format!(
                        "{} / {}",
                        format_timestamp(time_pos),
                        format_timestamp(duration)
                    );
                    ui.label(
                        RichText::new(progress_str)
                            .monospace()
                            .size(11.5)
                            .color(BrandPalette::SECONDARY_TEXT),
                    );

                    // Interactive Mini Seekbar
                    let progress = if duration > 0.0 {
                        (time_pos / duration) as f32
                    } else {
                        0.0
                    }
                    .clamp(0.0, 1.0);
                    let (rail_rect, rail_resp) =
                        ui.allocate_exact_size(Vec2::new(140.0, 14.0), Sense::click_and_drag());
                    if ui.is_rect_visible(rail_rect) {
                        let track_rect = Rect::from_center_size(
                            rail_rect.center(),
                            Vec2::new(rail_rect.width(), 6.0),
                        );
                        ui.painter().rect_filled(
                            track_rect,
                            CornerRadius::same(3),
                            BrandPalette::SLATE_SURFACE,
                        );
                        let filled_w = track_rect.width() * progress;
                        if filled_w > 0.5 {
                            let fill_rect = Rect::from_min_max(
                                track_rect.min,
                                Pos2::new(track_rect.min.x + filled_w, track_rect.max.y),
                            );
                            ui.painter().rect_filled(
                                fill_rect,
                                CornerRadius::same(3),
                                BrandPalette::ACCENT_BLUE,
                            );
                        }
                    }
                    if duration > 0.0 {
                        if let Some(hover_pos) = rail_resp.hover_pos() {
                            let frac = ((hover_pos.x - rail_rect.min.x) / rail_rect.width())
                                .clamp(0.0, 1.0) as f64;
                            rail_resp
                                .clone()
                                .on_hover_text(format_timestamp(frac * duration));
                        }
                        if rail_resp.clicked() || rail_resp.drag_stopped() {
                            if let Some(pos) = rail_resp.interact_pointer_pos() {
                                let frac = ((pos.x - rail_rect.min.x) / rail_rect.width())
                                    .clamp(0.0, 1.0)
                                    as f64;
                                let _ = self.controller.seek(frac * duration, SeekMode::Absolute);
                            }
                        }
                    }

                    // Return to Video Viewport button
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::icon_text_button(
                            ui,
                            Icon::Fullscreen,
                            "Return to Video",
                            "Switch back to Player view",
                        )
                        .clicked()
                        {
                            self.current_view = AppView::Player;
                        }

                        // Mini volume slider
                        let mut vol = self.controller.volume();
                        let vol_label = format!("{:.0}%", vol);
                        let max_volume = self.controller.volume_boost_max().max(100.0);
                        let vol_slider = egui::Slider::new(&mut vol, 0.0..=max_volume)
                            .show_value(false)
                            .text(vol_label);
                        if ui.add_sized([50.0, 16.0], vol_slider).changed() {
                            let _ = self.controller.set_volume(vol);
                        }
                    });
                });

                ui.add_space(4.0);
            });
    }
}
