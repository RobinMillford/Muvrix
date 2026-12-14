use eframe::egui::{self, RichText};
use muvrix_core::network::{
    redact_credentials_from_url, JellyfinProvider, NetworkConnection, NetworkProvider, NfsProvider,
    NfsVersion, PlexProvider, SftpProvider, SmbProvider, WebDavProvider,
};

use crate::app::{format_timestamp, MuvrixApp};
use crate::remote_playback::build_remote_stream_with_telemetry;
use crate::ui_components::BrandPalette;
use crate::views::{format_file_size, AppView};

impl MuvrixApp {
    pub(crate) fn render_settings_network(&mut self, ui: &mut egui::Ui) {
        // Section 5: Network Media Connections (WebDAV)
        ui.group(|ui| {
                        ui.label(
                            RichText::new("5. Network Media Connections & Streaming")
                                .strong()
                                .size(14.0)
                                .color(BrandPalette::ACCENT_BLUE),
                        );
                        ui.label(
                            RichText::new(
                                "Configure WebDAV, SMB, SFTP, NFS, Jellyfin, and Plex endpoints. Saved passwords and tokens are stored in your OS keyring (secret-service / Credential Manager / Keychain).",
                            )
                            .size(12.0)
                            .color(BrandPalette::SECONDARY_TEXT),
                        );

                        ui.add_space(8.0);

                        let connections = self.db.list_connections().unwrap_or_default();
                        let mut delete_conn_id: Option<i64> = None;
                        let mut edit_conn: Option<NetworkConnection> = None;

                        if connections.is_empty() {
                            ui.label(RichText::new("No network connections configured.").italics().color(BrandPalette::SECONDARY_TEXT));
                        } else {
                            let mut stream_target: Option<(NetworkConnection, String)> = None;
                            let mut browse_toggle: Option<(i64, String)> = None;

                            for conn in &connections {
                                ui.group(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            let proto_str = conn.protocol.to_lowercase();
                                            let (badge_text, badge_color) = match proto_str.as_str() {
                                                "webdav" | "http" | "https" => ("[WEBDAV]", BrandPalette::INFO_BLUE),
                                                "smb" => ("[SMB2/3]", BrandPalette::OK_GREEN),
                                                "sftp" => ("[SFTP]", BrandPalette::VIOLET),
                                                "nfs" => ("[NFSv4]", BrandPalette::PINK),
                                                "jellyfin" => ("[JELLYFIN]", BrandPalette::VIOLET),
                                                "plex" => ("[PLEX]", BrandPalette::GOLD),
                                                _ => ("[REMOTE]", BrandPalette::GOLD),
                                            };

                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(badge_text)
                                                        .size(11.0)
                                                        .color(badge_color),
                                                );
                                                ui.label(RichText::new(&conn.name).strong());
                                            });
                                            let raw_url = format!("{}://{}:{}{}", conn.protocol, conn.host, conn.port, conn.remote_path);
                                            let redacted = redact_credentials_from_url(&raw_url);
                                            ui.label(RichText::new(redacted).size(11.0).color(BrandPalette::SECONDARY_TEXT));
                                        });

                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.button("Delete").clicked() {
                                                delete_conn_id = Some(conn.id);
                                            }
                                            if ui.button("Edit").clicked() {
                                                edit_conn = Some(conn.clone());
                                            }
                                            if ui.button("Stream").on_hover_text("Open network stream directly in Muvrix player").clicked() {
                                                stream_target = Some((conn.clone(), conn.remote_path.clone()));
                                            }
                                            let is_browsing = self.browsing_conn_id == Some(conn.id);
                                            let b_label = if is_browsing { "Close browser" } else { "Browse" };
                                            if ui.button(b_label).clicked() {
                                                browse_toggle = Some((conn.id, conn.remote_path.clone()));
                                            }
                                        });
                                    });

                                    // Render Remote Media Browser when active for this connection
                                    if self.browsing_conn_id == Some(conn.id) {
                                        ui.add_space(4.0);
                                        ui.separator();
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Path:").color(BrandPalette::SECONDARY_TEXT));
                                            ui.label(RichText::new(&self.browsing_path).monospace().color(BrandPalette::PRIMARY_TEXT));

                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if ui.button("Refresh").clicked() {
                                                    self.refresh_remote_directory(conn, ui.ctx());
                                                }
                                                if self.browsing_path != "/" && ui.button("Up").clicked() {
                                                    if let Some(idx) = self.browsing_path.trim_end_matches('/').rfind('/') {
                                                        let parent = &self.browsing_path[..idx];
                                                        self.browsing_path = if parent.is_empty() { "/".to_string() } else { parent.to_string() };
                                                    } else {
                                                        self.browsing_path = "/".to_string();
                                                    }
                                                    self.refresh_remote_directory(conn, ui.ctx());
                                                }
                                            });
                                        });

                                        if self.browsing_loading {
                                            ui.horizontal(|ui| {
                                                ui.spinner();
                                                ui.label(RichText::new("Loading directory...").italics().color(BrandPalette::SECONDARY_TEXT));
                                            });
                                        } else if let Some(ref err) = self.browsing_error {
                                            ui.label(RichText::new(err.clone()).color(BrandPalette::DANGER_RED).size(11.5));
                                        } else if self.browsing_entries.is_empty() {
                                            ui.label(RichText::new("No entries found in this directory.").italics().color(BrandPalette::SECONDARY_TEXT));
                                        } else {
                                            egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                                                for entry in &self.browsing_entries.clone() {
                                                    ui.horizontal(|ui| {
                                                        if entry.is_dir {
                                                            if ui.button(entry.name.clone()).clicked() {
                                                                self.browsing_path = entry.remote_path.clone();
                                                                self.refresh_remote_directory(conn, ui.ctx());
                                                            }
                                                        } else {
                                                            ui.label(entry.name.clone());
                                                            ui.label(RichText::new(format_file_size(entry.size_bytes)).size(10.5).color(BrandPalette::SECONDARY_TEXT));

                                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                                if ui.button("Play").clicked() {
                                                                    stream_target = Some((conn.clone(), entry.remote_path.clone()));
                                                                }
                                                            });
                                                        }
                                                    });
                                                }
                                            });
                                        }
                                    }
                                });
                                ui.add_space(4.0);
                            }

                            if let Some((id, path)) = browse_toggle {
                                if self.browsing_conn_id == Some(id) {
                                    self.browsing_conn_id = None;
                                } else {
                                    self.browsing_conn_id = Some(id);
                                    if let Some(conn) = connections.iter().find(|c| c.id == id) {
                                        self.browsing_path = if conn.protocol.eq_ignore_ascii_case("smb")
                                        {
                                            // The share is carried in conn.remote_path;
                                            // browsing starts at the share root.
                                            "/".to_string()
                                        } else if path.is_empty() {
                                            "/".to_string()
                                        } else {
                                            path
                                        };
                                        self.refresh_remote_directory(conn, ui.ctx());
                                    }
                                }
                            }

                            if let Some(conn) = edit_conn {
                                self.editing_network_conn_id = Some(conn.id);
                                self.network_name_input = conn.name.clone();
                                self.network_protocol_input = match conn.protocol.to_lowercase().as_str() {
                                    "https" => {
                                        self.network_https_input = true;
                                        "webdav".to_string()
                                    }
                                    "http" => {
                                        self.network_https_input = false;
                                        "webdav".to_string()
                                    }
                                    other => {
                                        self.network_https_input = conn.port == 443 || conn.port == 8920;
                                        other.to_string()
                                    }
                                };
                                self.network_host_input = conn.host.clone();
                                self.network_port_input = conn.port;
                                self.network_path_input = conn.remote_path.clone();
                                self.network_user_input = conn
                                    .credential_ref
                                    .as_deref()
                                    .and_then(|r| r.split(':').next_back())
                                    .unwrap_or("")
                                    .to_string();
                                self.network_pass_input.clear();
                                self.add_network_open = true;
                            }

                            if let Some((conn, target)) = stream_target {
                                let telemetry = muvrix_player::StreamTelemetry::new();
                                self.controller.set_stream_telemetry(Some(telemetry.clone()));
                                let policy = muvrix_player::StreamRetryPolicy {
                                    max_retries: self.stream_max_retries,
                                    ..Default::default()
                                };
                                match build_remote_stream_with_telemetry(
                                    &conn,
                                    &target,
                                    &self.db,
                                    &self.network_vault,
                                    policy,
                                    Some(telemetry),
                                ) {
                                    Ok(stream) => {
                                        let uri = self.stream_bridge.register(stream);
                                        self.browsing_error = None;
                                        self.load_file(&uri);
                                        self.current_view = AppView::Player;
                                    }
                                    Err(e) => {
                                        let message = format!("Remote playback failed: {e}");
                                        self.browsing_error = Some(message.clone());
                                        self.status_message = message;
                                    }
                                }
                            }
                        }

                        if let Some(id) = delete_conn_id {
                            if let Some(conn) = connections.iter().find(|c| c.id == id) {
                                if let Some(ref cred_ref) = conn.credential_ref {
                                    let _ = self.network_vault.remove_native(cred_ref);
                                }
                            }
                            let _ = self.db.delete_connection(id);
                        }

                        // Trusted SSH Host Fingerprints (TOFU Database)
                        let trusted_hosts = self.db.list_ssh_host_trust().unwrap_or_default();
                        if !trusted_hosts.is_empty() {
                            ui.add_space(8.0);
                            ui.separator();
                            ui.label(RichText::new("Trusted SSH Host Fingerprints (TOFU Database):").strong().size(12.5));
                            let mut revoke_target: Option<(String, u16)> = None;
                            egui::Grid::new("ssh_trusted_hosts_grid").striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
                                ui.label(RichText::new("Host:Port").strong());
                                ui.label(RichText::new("Algorithm").strong());
                                ui.label(RichText::new("Fingerprint (SHA256)").strong());
                                ui.label(RichText::new("Action").strong());
                                ui.end_row();

                                for trust in &trusted_hosts {
                                    ui.label(format!("{}:{}", trust.host, trust.port));
                                    ui.label(&trust.key_algorithm);
                                    ui.label(RichText::new(&trust.fingerprint_sha256).monospace().size(11.0));
                                    if ui.button("Revoke").clicked() {
                                        revoke_target = Some((trust.host.clone(), trust.port));
                                    }
                                    ui.end_row();
                                }
                            });
                            if let Some((h, p)) = revoke_target {
                                let _ = self.db.revoke_ssh_host_trust(&h, p);
                                self.network_status_msg = Some("SSH host fingerprint trust revoked.".to_string());
                            }
                        }

                        ui.add_space(6.0);

                        let add_label = if self.add_network_open {
                            "Hide Connection Form"
                        } else {
                            "Add network connection"
                        };
                        if ui.button(add_label).clicked() {
                            self.add_network_open = !self.add_network_open;
                            if !self.add_network_open {
                                self.editing_network_conn_id = None;
                            }
                        }

                        if self.add_network_open {
                            ui.add_space(6.0);
                            let form_group = ui.group(|ui| {
                                let form_title = if self.editing_network_conn_id.is_some() {
                                    "Edit Network Remote Endpoint"
                                } else {
                                    "New Network Remote Endpoint"
                                };
                                ui.label(RichText::new(form_title).strong().size(12.5));

                                ui.horizontal(|ui| {
                                    ui.label("Protocol:   ");
                                    let cur_proto = self.network_protocol_input.clone();
                                    let proto_label = match cur_proto.as_str() {
                                        "smb" => "SMB / Samba Share (Windows / NAS)",
                                        "sftp" => "SFTP (SSH File Transfer Protocol)",
                                        "nfs" => "NFS (Network File System v4 / Unix)",
                                        "jellyfin" => "Jellyfin / Emby Media Server",
                                        "plex" => "Plex Media Server",
                                        _ => "WebDAV / Nextcloud / ownCloud",
                                    };
                                    let mut switched_to: Option<(&str, u16, &str)> = None;
                                    egui::ComboBox::from_id_salt("net_proto_combo")
                                        .selected_text(proto_label)
                                        .show_ui(ui, |ui| {
                                            if ui.selectable_label(self.network_protocol_input == "webdav", "WebDAV / Nextcloud").clicked() {
                                                let port = if self.network_https_input { 443 } else { 80 };
                                                switched_to = Some(("webdav", port, "/remote.php/webdav/Media/"));
                                            }
                                            if ui.selectable_label(self.network_protocol_input == "smb", "SMB / Samba Share").clicked() {
                                                switched_to = Some(("smb", 445, "ShareName/"));
                                            }
                                            if ui.selectable_label(self.network_protocol_input == "sftp", "SFTP (SSH File Transfer)").clicked() {
                                                switched_to = Some(("sftp", 22, "/"));
                                            }
                                            if ui.selectable_label(self.network_protocol_input == "nfs", "NFS (Network File System v4)").clicked() {
                                                switched_to = Some(("nfs", 2049, "/"));
                                            }
                                            if ui.selectable_label(self.network_protocol_input == "jellyfin", "Jellyfin / Emby Media Server").clicked() {
                                                let port = if self.network_https_input { 8920 } else { 8096 };
                                                switched_to = Some(("jellyfin", port, "/"));
                                            }
                                            if ui.selectable_label(self.network_protocol_input == "plex", "Plex Media Server").clicked() {
                                                let port = if self.network_https_input { 443 } else { 32400 };
                                                switched_to = Some(("plex", port, "/"));
                                            }
                                        });
                                    if let Some((proto, port, default_path)) = switched_to {
                                        let is_default_or_empty = matches!(
                                            self.network_path_input.trim(),
                                            "" | "/" | "/remote.php/webdav/Media/" | "ShareName/"
                                        );
                                        self.network_protocol_input = proto.to_string();
                                        self.network_port_input = port;
                                        if is_default_or_empty {
                                            self.network_path_input = default_path.to_string();
                                        }
                                    }
                                });

                                ui.horizontal(|ui| {
                                    ui.label("Name:       ");
                                    ui.add(egui::TextEdit::singleline(&mut self.network_name_input).hint_text("My NAS / Server"));
                                });

                                ui.horizontal(|ui| {
                                    ui.label("Host / IP:  ");
                                    ui.add(egui::TextEdit::singleline(&mut self.network_host_input).hint_text("nas.local or 192.168.1.100"));
                                });

                                ui.horizontal(|ui| {
                                    ui.label("Port:       ");
                                    ui.add(egui::DragValue::new(&mut self.network_port_input).range(1..=65535));
                                    if (self.network_protocol_input == "webdav" || self.network_protocol_input == "jellyfin" || self.network_protocol_input == "plex")
                                        && ui
                                            .checkbox(&mut self.network_https_input, "Use HTTPS")
                                            .changed()
                                    {
                                        if self.network_protocol_input == "webdav" {
                                            self.network_port_input = if self.network_https_input { 443 } else { 80 };
                                        } else if self.network_protocol_input == "jellyfin" {
                                            self.network_port_input = if self.network_https_input { 8920 } else { 8096 };
                                        } else if self.network_protocol_input == "plex" {
                                            self.network_port_input = if self.network_https_input { 443 } else { 32400 };
                                        }
                                    }
                                });

                                ui.horizontal(|ui| {
                                    let path_label = match self.network_protocol_input.as_str() {
                                        "nfs" => "Export Path: ",
                                        "jellyfin" | "plex" => "Library Path:",
                                        _ => "Path/Share: ",
                                    };
                                    ui.label(path_label);
                                    let hint = match self.network_protocol_input.as_str() {
                                        "smb" => "ShareName/Movies/video.mp4",
                                        "sftp" => "/home/user/media/video.mkv",
                                        "nfs" => "/volume1/video or /export/media",
                                        "jellyfin" => "/ (all libraries) or /items/{id}",
                                        "plex" => "/ (all sections) or /library/sections/{id}",
                                        _ => "/remote.php/webdav/Media/",
                                    };
                                    ui.add(egui::TextEdit::singleline(&mut self.network_path_input).hint_text(hint));
                                });

                                if self.network_protocol_input == "nfs" {
                                    ui.horizontal(|ui| {
                                        ui.label("NFS Version: ");
                                        ui.radio_value(&mut self.network_nfs_version, NfsVersion::V4, "NFSv4 (Default)");
                                        ui.radio_value(&mut self.network_nfs_version, NfsVersion::V3, "NFSv3 (Legacy)");
                                    });
                                }

                                if self.network_protocol_input == "sftp" {
                                    ui.horizontal(|ui| {
                                        ui.label("Host Key:   ");
                                        ui.add(egui::TextEdit::singleline(&mut self.network_host_key_input).hint_text("SHA256:... (pinned server fingerprint)"));
                                        if ui.button("Probe Host Key").clicked() && !self.network_host_input.trim().is_empty() {
                                            match SftpProvider::inspect_host_key(&self.network_host_input, self.network_port_input) {
                                                Ok(presented) => {
                                                    self.pending_ssh_host_trust = Some(presented);
                                                    self.ssh_host_trust_error = None;
                                                }
                                                Err(e) => {
                                                    self.ssh_host_trust_error = Some(format!("Failed to probe host key: {e}"));
                                                }
                                            }
                                        }
                                    });

                                    if let Some(presented) = self.pending_ssh_host_trust.clone() {
                                        let mut clear_trust_prompt = false;
                                        let mut approved = false;
                                        ui.group(|ui| {
                                            ui.label(RichText::new("SSH host key verification (trust on first use)").strong().color(BrandPalette::GOLD));
                                            ui.label(format!("Endpoint: {}:{}", presented.host, presented.port));
                                            ui.label(format!("Key Type: {}", presented.algorithm));
                                            ui.label(RichText::new(format!("SHA-256 Fingerprint: {}", presented.fingerprint)).monospace().strong());
                                            ui.label(RichText::new("CRITICAL: Verify this fingerprint matches your server's host key using a trusted out-of-band channel (e.g. server console, physical terminal, or verified administrator call). Never approve an unexpected fingerprint. Approving stores persistent trust in the local database.").size(11.0).color(BrandPalette::GOLD));

                                            ui.horizontal(|ui| {
                                                if ui.button(RichText::new("Approve and trust host").strong().color(BrandPalette::OK_GREEN)).clicked() {
                                                    approved = true;
                                                    clear_trust_prompt = true;
                                                }
                                                if ui.button("Reject").clicked() {
                                                    clear_trust_prompt = true;
                                                    self.network_status_msg = Some("SSH Host verification rejected by user.".to_string());
                                                }
                                            });
                                        });
                                        if approved {
                                            let _ = self.db.record_ssh_host_trust(
                                                &presented.host,
                                                presented.port,
                                                &presented.algorithm,
                                                &presented.fingerprint,
                                                None,
                                            );
                                            self.network_host_key_input = presented.fingerprint.clone();
                                            self.network_status_msg = Some(format!("SSH Host {}:{} trusted in database.", presented.host, presented.port));
                                        }
                                        if clear_trust_prompt {
                                            self.pending_ssh_host_trust = None;
                                        }
                                    }

                                    if let Some(ref err) = self.ssh_host_trust_error {
                                        ui.label(RichText::new(err.clone()).color(BrandPalette::DANGER_RED).size(11.5));
                                    }
                                }

                                ui.horizontal(|ui| {
                                    let user_label = match self.network_protocol_input.as_str() {
                                        "jellyfin" => "User ID (opt):",
                                        "nfs" => "Unix User:  ",
                                        _ => "Username:   ",
                                    };
                                    ui.label(user_label);
                                    ui.add(egui::TextEdit::singleline(&mut self.network_user_input));
                                });

                                ui.horizontal(|ui| {
                                    let pass_label = match self.network_protocol_input.as_str() {
                                        "jellyfin" | "plex" => "API Token:  ",
                                        "nfs" => "Secret (opt):",
                                        _ => "Password:   ",
                                    };
                                    ui.label(pass_label);
                                    ui.add(egui::TextEdit::singleline(&mut self.network_pass_input).password(true));
                                });

                                ui.add_space(4.0);

                                ui.horizontal(|ui| {
                                    if ui.button(RichText::new("Save Connection").strong()).clicked()
                                        && !self.network_host_input.trim().is_empty()
                                    {
                                        let proto = self.network_protocol_input.clone();
                                        // Persist the HTTPS checkbox for WebDAV so a
                                        // non-standard port does not get treated as HTTP.
                                        let connection_protocol = if proto == "webdav"
                                            && self.network_https_input
                                        {
                                            "https".to_string()
                                        } else {
                                            proto.clone()
                                        };
                                        let existing_cred_ref = self
                                            .editing_network_conn_id
                                            .and_then(|id| self.db.get_connection_by_id(id).ok().flatten())
                                            .and_then(|c| c.credential_ref);
                                        let cred_ref = if !self.network_pass_input.is_empty() {
                                            let key = muvrix_core::network::generate_credential_ref(
                                                &proto,
                                                self.network_host_input.trim(),
                                                self.network_port_input,
                                                self.network_user_input.trim(),
                                            );
                                            match self.network_vault.store_native(&key, &self.network_pass_input) {
                                                Ok(()) => Some(key),
                                                Err(e) => {
                                                    self.network_status_msg = Some(format!("Failed to save credential to secure storage: {e}"));
                                                    return;
                                                }
                                            }
                                        } else {
                                            existing_cred_ref
                                        };
                                        let conn = NetworkConnection {
                                            id: self.editing_network_conn_id.unwrap_or(0),
                                            name: if self.network_name_input.trim().is_empty() {
                                                format!("{} ({})", proto.to_uppercase(), self.network_host_input)
                                            } else {
                                                self.network_name_input.trim().to_string()
                                            },
                                            protocol: connection_protocol,
                                            host: self.network_host_input.trim().to_string(),
                                            port: self.network_port_input,
                                            remote_path: if self.network_path_input.trim().is_empty() {
                                                "/".to_string()
                                            } else {
                                                self.network_path_input.trim().to_string()
                                            },
                                            auth_type: if cred_ref.is_none() { "anonymous".to_string() } else { "basic".to_string() },
                                            credential_ref: cred_ref.clone(),
                                            is_anonymous: cred_ref.is_none(),
                                            auto_connect: false,
                                            last_connected_at: 0,
                                        };
                                        if self.editing_network_conn_id.is_some() {
                                            match self.db.update_connection(&conn) {
                                                Ok(()) => {
                                                    self.network_status_msg = Some("Connection updated successfully".to_string());
                                                    self.editing_network_conn_id = None;
                                                    self.add_network_open = false;
                                                }
                                                Err(e) => {
                                                    self.network_status_msg = Some(format!("Failed to update connection: {e}"));
                                                }
                                            }
                                        } else if let Ok(Some(existing)) = self.db.find_connection_by_endpoint(
                                            &conn.protocol,
                                            &conn.host,
                                            conn.port,
                                            &conn.remote_path,
                                        ) {
                                            self.network_status_msg = Some(format!(
                                                "Connection already exists (ID {}: {}). Duplicate prevented.",
                                                existing.id, existing.name
                                            ));
                                        } else {
                                            let _ = self.db.insert_connection(&conn);
                                            self.network_status_msg = Some("Connection saved successfully".to_string());
                                            self.add_network_open = false;
                                        }
                                    }

                                    let test_clicked = ui
                                        .add_enabled(
                                            !self.network_testing,
                                            egui::Button::new(if self.network_testing {
                                                "Testing..."
                                            } else {
                                                "Test Endpoint"
                                            }),
                                        )
                                        .clicked();
                                    if self.network_testing {
                                        ui.spinner();
                                    }
                                    if test_clicked {
                                        let proto = self.network_protocol_input.clone();
                                        let host = self.network_host_input.trim().to_string();
                                        let port = self.network_port_input;
                                        let path = self.network_path_input.clone();
                                        let user = self.network_user_input.clone();
                                        let pass = self.network_pass_input.clone();
                                        let https = self.network_https_input;
                                        let nfs_version = self.network_nfs_version;
                                        let host_key_hint = self.network_host_key_input.trim().to_string();
                                        let vault = self.network_vault.clone();
                                        let db = self.db.clone();
                                        if !pass.is_empty() && (proto == "sftp" || proto == "smb" || proto == "webdav") {
                                            let key = muvrix_core::network::generate_credential_ref(
                                                &proto,
                                                &host,
                                                port,
                                                user.trim(),
                                            );
                                            vault.store_ephemeral(&key, &pass);
                                        }
                                        let (tx, rx) = std::sync::mpsc::channel();
                                        self.network_testing = true;
                                        self.network_test_rx = Some(rx);
                                        let repaint = ui.ctx().clone();
                                        std::thread::spawn(move || {
                                            let msg = match proto.as_str() {
                                                "sftp" => {
                                                    let fp = (!host_key_hint.is_empty()).then_some(host_key_hint);
                                                    let cred = (!pass.is_empty()).then(|| muvrix_core::network::generate_credential_ref("sftp", &host, port, user.trim()));
                                                    let provider = SftpProvider::new(&host, port, &path, &user, cred, None, fp, vault).with_database(db);
                                                    match provider.test_connection() {
                                                        Ok(true) => format!("Success: SFTP endpoint {}:{} verified with host-key security", host, port),
                                                        Ok(false) => "Connection test returned negative".to_string(),
                                                        Err(e) => format!("SFTP Error: {}", e),
                                                    }
                                                }
                                                "smb" => {
                                                    let cred = (!pass.is_empty()).then(|| muvrix_core::network::generate_credential_ref("smb", &host, port, user.trim()));
                                                    let provider = SmbProvider::new(
                                                        &host,
                                                        port,
                                                        if path.is_empty() { "Share" } else { &path },
                                                        "/",
                                                        (!user.is_empty()).then_some(user),
                                                        None,
                                                        cred,
                                                        pass.is_empty(),
                                                        vault,
                                                    );
                                                    match provider.test_connection() {
                                                        Ok(true) => format!("Success: SMB share on {} verified", host),
                                                        Ok(false) => "Connection test returned negative".to_string(),
                                                        Err(e) => format!("SMB Error: {}", e),
                                                    }
                                                }
                                                "nfs" => {
                                                    let provider = NfsProvider::new(
                                                        &host,
                                                        port,
                                                        if path.is_empty() { "/" } else { &path },
                                                        nfs_version,
                                                        (!user.is_empty()).then_some(user),
                                                        None,
                                                        vault,
                                                    );
                                                    match provider.test_connection() {
                                                        Ok(true) => format!("Success: {} export on {}:{} verified via RPC NULL probe", nfs_version, host, port),
                                                        Ok(false) => "Connection test returned negative".to_string(),
                                                        Err(e) => format!("NFS Error: {}", e),
                                                    }
                                                }
                                                "jellyfin" => {
                                                    let provider = JellyfinProvider::new(
                                                        &host,
                                                        port,
                                                        https || port == 8920,
                                                        (!pass.is_empty()).then_some(pass),
                                                        None,
                                                        (!user.is_empty()).then_some(user),
                                                        vault,
                                                    );
                                                    match provider.test_connection() {
                                                        Ok(true) => format!("Success: Jellyfin server at {} verified", provider.base_url()),
                                                        Ok(false) => "Connection test returned negative".to_string(),
                                                        Err(e) => format!("Jellyfin Error: {}", e),
                                                    }
                                                }
                                                "plex" => {
                                                    let provider = PlexProvider::new(
                                                        &host,
                                                        port,
                                                        https || port == 443,
                                                        (!pass.is_empty()).then_some(pass),
                                                        None,
                                                        vault,
                                                    );
                                                    match provider.test_connection() {
                                                        Ok(true) => format!("Success: Plex Media Server at {} verified", provider.base_url()),
                                                        Ok(false) => "Connection test returned negative".to_string(),
                                                        Err(e) => format!("Plex Error: {}", e),
                                                    }
                                                }
                                                _ => {
                                                    let cred = (!pass.is_empty()).then(|| muvrix_core::network::generate_credential_ref("webdav", &host, port, user.trim()));
                                                    let provider = WebDavProvider::new(
                                                        &host,
                                                        port,
                                                        &path,
                                                        https,
                                                        (!user.is_empty()).then_some(user),
                                                        cred,
                                                        vault,
                                                    );
                                                    match provider.test_connection() {
                                                        Ok(true) => format!("Success: WebDAV endpoint {} verified", provider.base_url()),
                                                        Ok(false) => "Connection test returned negative".to_string(),
                                                        Err(e) => format!("WebDAV Error: {}", e),
                                                    }
                                                }
                                            };
                                            let _ = tx.send(msg);
                                            repaint.request_repaint();
                                        });
                                    }
                                });
                            })
                            .response;
                            if std::env::var("MUVRIX_SCROLL_TO_FORM").is_ok() {
                                form_group.scroll_to_me(Some(egui::Align::Center));
                            }
                        }

                        if let Some(ref msg) = self.network_status_msg {
                            ui.add_space(4.0);
                            ui.label(RichText::new(msg).color(BrandPalette::OK_GREEN).size(11.5));
                        }
                    });

        // Section 5.1: Network Streaming Hardening, Buffering & Telemetry
        ui.add_space(10.0);
        ui.group(|ui| {
            ui.label(
                RichText::new("5.1 Streaming Hardening, Demuxer Cache & Auto-Reconnect")
                    .strong()
                    .size(14.0)
                    .color(BrandPalette::ACCENT_BLUE),
            );
            ui.label(
                RichText::new(
                    "Configure forward stream buffering, backwards seek cache, read-ahead window, and transient reconnect policies for remote media (WebDAV, SMB, SFTP).",
                )
                .size(12.0)
                .color(BrandPalette::SECONDARY_TEXT),
            );

            ui.add_space(8.0);

            let mut changed = false;

            // Stream Buffer Size (Forward Cache)
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Stream Buffer Size:")
                        .strong()
                        .color(BrandPalette::PRIMARY_TEXT),
                );
                let slider = egui::Slider::new(&mut self.stream_buffer_mb, 50..=500)
                    .suffix(" MiB")
                    .text("Forward Demuxer Cache");
                if ui.add(slider).changed() {
                    changed = true;
                }
            });

            // Back-Buffer Size (Reverse Seek Cache)
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Back-Buffer Size:")
                        .strong()
                        .color(BrandPalette::PRIMARY_TEXT),
                );
                let slider = egui::Slider::new(&mut self.stream_back_buffer_mb, 20..=150)
                    .suffix(" MiB")
                    .text("Reverse Seek Memory");
                if ui.add(slider).changed() {
                    changed = true;
                }
            });

            // Read-Ahead Window
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Read-Ahead Window:")
                        .strong()
                        .color(BrandPalette::PRIMARY_TEXT),
                );
                let slider = egui::Slider::new(&mut self.stream_readahead_secs, 5..=60)
                    .suffix(" s")
                    .text("Demuxer Prefetch Time");
                if ui.add(slider).changed() {
                    changed = true;
                }
            });

            // Max Reconnect Attempts
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Max Reconnect Retries:")
                        .strong()
                        .color(BrandPalette::PRIMARY_TEXT),
                );
                let slider = egui::Slider::new(&mut self.stream_max_retries, 1..=10)
                    .text("Attempts Before Failure");
                if ui.add(slider).changed() {
                    changed = true;
                }
            });

            if changed {
                self.apply_stream_buffering_settings();
            }

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);

            // Live Demuxer & Stream Telemetry Status Card
            ui.label(
                RichText::new("Live Stream & Demuxer Telemetry")
                    .strong()
                    .size(12.5)
                    .color(BrandPalette::ELECTRIC_LIME),
            );

            let cache_duration = self.controller.demuxer_cache_duration();
            let cache_time = self.controller.demuxer_cache_time();
            let is_idle = self.controller.demuxer_cache_idle();
            let is_buffering = self.controller.is_paused_for_cache();

            let demuxer_status = if is_buffering {
                ("Buffering (Stalled)", BrandPalette::GOLD)
            } else if is_idle {
                ("Idle (Buffer Full)", BrandPalette::OK_GREEN)
            } else {
                ("Active (Prefetching)", BrandPalette::ACCENT_BLUE)
            };

            egui::Grid::new("stream_telemetry_grid")
                .num_columns(2)
                .spacing([20.0, 4.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Demuxer Status:").color(BrandPalette::SECONDARY_TEXT));
                    ui.label(RichText::new(demuxer_status.0).strong().color(demuxer_status.1));
                    ui.end_row();

                    ui.label(RichText::new("Cached Duration:").color(BrandPalette::SECONDARY_TEXT));
                    ui.label(
                        RichText::new(format!("{:.1} s ahead of playhead", cache_duration))
                            .color(BrandPalette::PRIMARY_TEXT),
                    );
                    ui.end_row();

                    ui.label(RichText::new("Buffer End Position:").color(BrandPalette::SECONDARY_TEXT));
                    ui.label(
                        RichText::new(format_timestamp(cache_time))
                            .monospace()
                            .color(BrandPalette::INFO_BLUE),
                    );
                    ui.end_row();

                    if let Some(telemetry) = self.controller.stream_telemetry() {
                        let state = telemetry.current_state();
                        let (state_text, state_col) = match state {
                            muvrix_player::RecoveryState::Connected => (
                                "Connected & Streaming".to_string(),
                                BrandPalette::OK_GREEN,
                            ),
                            muvrix_player::RecoveryState::Reconnecting {
                                attempt,
                                max_attempts,
                            } => (
                                format!("Reconnecting ({attempt}/{max_attempts})"),
                                BrandPalette::GOLD,
                            ),
                            muvrix_player::RecoveryState::Failed(msg) => {
                                (format!("Failed: {msg}"), BrandPalette::DANGER_RED)
                            }
                            muvrix_player::RecoveryState::Closed => {
                                ("Closed".to_string(), BrandPalette::SECONDARY_TEXT)
                            }
                        };

                        ui.label(RichText::new("Transport State:").color(BrandPalette::SECONDARY_TEXT));
                        ui.label(RichText::new(state_text).strong().color(state_col));
                        ui.end_row();

                        ui.label(RichText::new("Bytes Streamed:").color(BrandPalette::SECONDARY_TEXT));
                        ui.label(
                            RichText::new(format_file_size(telemetry.bytes_read()))
                                .monospace()
                                .color(BrandPalette::PRIMARY_TEXT),
                        );
                        ui.end_row();

                        ui.label(RichText::new("Reconnect Attempts:").color(BrandPalette::SECONDARY_TEXT));
                        ui.label(
                            RichText::new(format!("{}", telemetry.reconnect_attempts()))
                                .monospace()
                                .color(if telemetry.reconnect_attempts() > 0 {
                                    BrandPalette::GOLD
                                } else {
                                    BrandPalette::PRIMARY_TEXT
                                }),
                        );
                        ui.end_row();
                    } else {
                        ui.label(RichText::new("Transport Stream:").color(BrandPalette::SECONDARY_TEXT));
                        ui.label(
                            RichText::new("Local file playback / no custom stream mounted")
                                .italics()
                                .color(BrandPalette::SECONDARY_TEXT),
                        );
                        ui.end_row();
                    }
                });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            // Connection Pool & WAN Keep-Alive Status Card
            let pool_card = ui
                .group(|ui| {
                    ui.label(
                        RichText::new("Connection Pool & WAN Keep-Alive Monitor")
                            .strong()
                            .size(12.5)
                            .color(BrandPalette::OK_GREEN),
                    );

                    let pool_telemetry = self.connection_pool.telemetry();

                    egui::Grid::new("connection_pool_telemetry_grid")
                        .num_columns(2)
                        .spacing([20.0, 4.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Active Sockets:").color(BrandPalette::SECONDARY_TEXT));
                            ui.label(
                                RichText::new(format!("{}", pool_telemetry.active_connections))
                                    .monospace()
                                    .color(BrandPalette::PRIMARY_TEXT),
                            );
                            ui.end_row();

                            ui.label(RichText::new("Pooled Idle Sockets:").color(BrandPalette::SECONDARY_TEXT));
                            ui.label(
                                RichText::new(format!("{}", pool_telemetry.idle_connections))
                                    .monospace()
                                    .color(BrandPalette::INFO_BLUE),
                            );
                            ui.end_row();

                            ui.label(RichText::new("Recycled Connections:").color(BrandPalette::SECONDARY_TEXT));
                            ui.label(
                                RichText::new(format!("{}", pool_telemetry.recycled_count))
                                    .monospace()
                                    .color(BrandPalette::PRIMARY_TEXT),
                            );
                            ui.end_row();

                            ui.label(RichText::new("Keep-Alive Probes Sent:").color(BrandPalette::SECONDARY_TEXT));
                            ui.label(
                                RichText::new(format!(
                                    "{}/{} successful",
                                    pool_telemetry.probes_successful, pool_telemetry.probes_sent
                                ))
                                .monospace()
                                .color(BrandPalette::OK_GREEN),
                            );
                            ui.end_row();

                            ui.label(RichText::new("Socket Reuses:").color(BrandPalette::SECONDARY_TEXT));
                            ui.label(
                                RichText::new(format!("{}", pool_telemetry.socket_reuse_count))
                                    .monospace()
                                    .color(BrandPalette::ELECTRIC_LIME),
                            );
                            ui.end_row();

                            ui.label(RichText::new("Average Link Latency:").color(BrandPalette::SECONDARY_TEXT));
                            let latency_color = if pool_telemetry.average_rtt_ms > 200.0 {
                                BrandPalette::GOLD
                            } else {
                                BrandPalette::OK_GREEN
                            };
                            let latency_mode = if pool_telemetry.average_rtt_ms > 200.0 {
                                " (High-Latency WAN Compensation Active)"
                            } else if pool_telemetry.average_rtt_ms > 0.0 {
                                " (LAN / Low-Latency)"
                            } else {
                                " (Idle / No Active Probe)"
                            };
                            ui.label(
                                RichText::new(format!(
                                    "{:.1} ms{}",
                                    pool_telemetry.average_rtt_ms, latency_mode
                                ))
                                .monospace()
                                .color(latency_color),
                            );
                            ui.end_row();
                        });
                })
                .response;

            if std::env::var("MUVRIX_SCROLL_TO_POOL").is_ok() {
                pool_card.scroll_to_me(Some(egui::Align::Center));
            }
        });

        // Section 5.2: Web Streaming & yt-dlp Integration
        ui.add_space(10.0);
        ui.group(|ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("5.2 Web Streaming & yt-dlp Integration")
                    .strong()
                    .size(14.0)
                    .color(BrandPalette::ACCENT_BLUE),
            );
            ui.label(
                RichText::new(
                    "Resolve YouTube, Twitch, Vimeo, and HTTP web URLs with quality selection and optional browser cookies.",
                )
                .size(12.0)
                .color(BrandPalette::SECONDARY_TEXT),
            );
            ui.add_space(6.0);

            let mut ytdl_changed = false;
            if ui
                .checkbox(&mut self.ytdl_enabled, "Enable yt-dlp / ytdl:// Stream Resolver")
                .changed()
            {
                ytdl_changed = true;
            }

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Stream Quality:");
                let presets = [
                    ("bestvideo+bestaudio/best", "Best Available"),
                    (
                        "bestvideo[height<=2160]+bestaudio/best[height<=2160]",
                        "4K UHD (<=2160p)",
                    ),
                    (
                        "bestvideo[height<=1080]+bestaudio/best[height<=1080]",
                        "1080p Full HD",
                    ),
                    (
                        "bestvideo[height<=720]+bestaudio/best[height<=720]",
                        "720p HD",
                    ),
                    (
                        "bestvideo[height<=480]+bestaudio/best[height<=480]",
                        "480p SD",
                    ),
                    ("bestaudio/best", "Audio Only"),
                ];
                let current_label = presets
                    .iter()
                    .find(|(fmt, _)| *fmt == self.ytdl_format)
                    .map(|(_, l)| *l)
                    .unwrap_or("Custom Format");
                egui::ComboBox::from_id_salt("ytdl_quality_preset_combo")
                    .selected_text(current_label)
                    .show_ui(ui, |ui| {
                        for (fmt, lbl) in presets {
                            if ui
                                .selectable_label(self.ytdl_format == fmt, lbl)
                                .clicked()
                            {
                                self.ytdl_format = fmt.to_string();
                                ytdl_changed = true;
                            }
                        }
                    });

                ui.add_space(8.0);
                ui.label("Format String:");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.ytdl_format)
                            .desired_width(240.0),
                    )
                    .changed()
                {
                    ytdl_changed = true;
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Browser Cookies:");
                let browsers = [
                    ("", "None"),
                    ("firefox", "Firefox"),
                    ("chromium", "Chromium"),
                    ("chrome", "Google Chrome"),
                    ("brave", "Brave"),
                    ("edge", "Microsoft Edge"),
                ];
                let browser_label = browsers
                    .iter()
                    .find(|(id, _)| *id == self.ytdl_cookies_browser)
                    .map(|(_, l)| *l)
                    .unwrap_or("Custom");
                egui::ComboBox::from_id_salt("ytdl_cookies_browser_combo")
                    .selected_text(browser_label)
                    .show_ui(ui, |ui| {
                        for (id, lbl) in browsers {
                            if ui
                                .selectable_label(self.ytdl_cookies_browser == id, lbl)
                                .clicked()
                            {
                                self.ytdl_cookies_browser = id.to_string();
                                ytdl_changed = true;
                            }
                        }
                    });
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Custom yt-dlp Binary:");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.ytdl_custom_path)
                            .hint_text("Leave empty for system PATH yt-dlp")
                            .desired_width(230.0),
                    )
                    .changed()
                {
                    ytdl_changed = true;
                }
                if ui.button("Browse...").clicked() {
                    if let Some(file) = rfd::FileDialog::new()
                        .set_title("Select yt-dlp Executable")
                        .pick_file()
                    {
                        self.ytdl_custom_path = file.to_string_lossy().to_string();
                        ytdl_changed = true;
                    }
                }
                if ui.button("Check yt-dlp").clicked() {
                    let data_dir = crate::crash::data_dir();
                    if let Some(bin) = muvrix_core::ytdl_tools::resolve_ytdlp_binary(
                        &self.ytdl_custom_path,
                        Some(&data_dir),
                    ) {
                        self.ytdl_probe_status = Some(
                            match std::process::Command::new(&bin).arg("--version").output() {
                                Ok(out) if out.status.success() => format!(
                                    "Detected: {} ({})",
                                    bin.display(),
                                    String::from_utf8_lossy(&out.stdout).trim()
                                ),
                                Ok(out) => format!(
                                    "Exited with {} ({})",
                                    out.status,
                                    String::from_utf8_lossy(&out.stderr).trim()
                                ),
                                Err(e) => format!("Failed launching {}: {e}", bin.display()),
                            },
                        );
                    } else {
                        self.ytdl_probe_status = Some(
                            "yt-dlp not found on PATH or in Muvrix tools folder. Click 'Download yt-dlp' to install it.".to_string(),
                        );
                    }
                }
                if ui
                    .add_enabled(
                        !self.ytdl_installing,
                        egui::Button::new(if self.ytdl_installing {
                            "Downloading yt-dlp..."
                        } else {
                            "Download yt-dlp"
                        }),
                    )
                    .on_hover_text("Downloads official standalone yt-dlp into Muvrix's local tools folder.")
                    .clicked()
                {
                    let bin_dir =
                        muvrix_core::ytdl_tools::managed_tools_bin_dir(&crate::crash::data_dir());
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.ytdl_installing = true;
                    self.ytdl_install_rx = Some(rx);
                    self.ytdl_probe_status =
                        Some("Downloading standalone yt-dlp release...".to_string());
                    let repaint = ui.ctx().clone();
                    std::thread::spawn(move || {
                        let res = muvrix_core::ytdl_tools::download_managed_ytdlp(&bin_dir);
                        let _ = tx.send(res);
                        repaint.request_repaint();
                    });
                }
            });
            if let Some(ref status) = self.ytdl_probe_status {
                ui.label(
                    RichText::new(status)
                        .size(11.0)
                        .color(BrandPalette::SECONDARY_TEXT),
                );
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Quick Play URL:");
                let url_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.ytdl_quick_url_input)
                        .hint_text("https://... or ytdl://...")
                        .desired_width(280.0),
                );
                let url_trimmed = self.ytdl_quick_url_input.trim().to_string();
                let trigger = !url_trimmed.is_empty()
                    && (ui.button("Play Stream").clicked()
                        || (url_resp.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))));
                if trigger {
                    self.load_file(&url_trimmed);
                    self.current_view = crate::views::AppView::Player;
                }
            });

            if ytdl_changed {
                self.apply_ytdl_settings();
                self.save_media_settings();
            }
        });
    }
}
