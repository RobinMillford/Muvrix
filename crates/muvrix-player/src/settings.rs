//! Restart-level persistence and restoration for video adjustments, Anime4K shaders,
//! libplacebo tone-mapping, 10-band equalizer, audio DSP, and audio device preferences.

use crate::equalizer::{AudioDeviceInfo, EqualizerSettings};
use crate::shader::{Anime4KPreset, ShaderQuality, VideoAdjustmentSettings};
use crate::track::SubtitleStyling;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const CURRENT_SETTINGS_VERSION: u32 = 2;

fn default_volume() -> f64 {
    100.0
}

fn default_true() -> bool {
    true
}

fn default_audio_boost_cap() -> i32 {
    30
}

fn default_stream_buffer_mb() -> u32 {
    150
}

fn default_stream_back_buffer_mb() -> u32 {
    50
}

fn default_stream_readahead_secs() -> u32 {
    10
}

fn default_stream_max_retries() -> u32 {
    5
}

fn default_gapless_mode() -> String {
    "yes".to_string()
}

fn default_hwdec_mode() -> String {
    "auto".to_string()
}

fn default_osd_autohide_ms() -> u64 {
    3000
}

/// Audio channel routing mode for the playback engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioChannelsSetting {
    #[default]
    Auto,
    AutoSafe,
    Mono,
    Stereo,
    ReverseStereo,
    Surround51,
    Surround71,
}

impl AudioChannelsSetting {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::AutoSafe => "Auto Safe",
            Self::Mono => "Mono",
            Self::Stereo => "Stereo",
            Self::ReverseStereo => "Reversed Stereo",
            Self::Surround51 => "5.1 Surround",
            Self::Surround71 => "7.1 Surround",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::Auto => "Allow playback engine to determine appropriate channel configuration.",
            Self::AutoSafe => "Use a safe automatic channel configuration avoiding exotic layouts.",
            Self::Mono => "Downmix audio stream into a single mono channel.",
            Self::Stereo => "Downmix audio stream into standard 2-channel stereo.",
            Self::ReverseStereo => {
                "Swap left and right audio channels for inverted speaker/headphone setups."
            }
            Self::Surround51 => "Configure 5.1 multi-channel surround speaker layout.",
            Self::Surround71 => "Configure 7.1 multi-channel surround speaker layout.",
        }
    }

    pub fn mpv_channels_option(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::AutoSafe => "auto-safe",
            Self::Mono => "mono",
            Self::Stereo => "stereo",
            Self::ReverseStereo => "stereo",
            Self::Surround51 => "5.1",
            Self::Surround71 => "7.1",
        }
    }

    pub fn needs_pan_filter(&self) -> bool {
        matches!(self, Self::ReverseStereo)
    }
}

/// Application appearance mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Obsidian,
    Dark,
    Light,
    Amoled,
    Custom,
}

/// Accent color used by the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentColor {
    #[default]
    Lime,
    Blue,
    Purple,
    Teal,
    Green,
    Orange,
    Red,
}

/// Action mapped to a pointer click or side button in the player viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButtonAction {
    #[default]
    None,
    PlayPause,
    ToggleFullscreen,
    ToggleMute,
    ToggleControls,
    SeekForward,
    SeekBackward,
    NextTrack,
    PreviousTrack,
    Screenshot,
}

impl MouseButtonAction {
    pub const ALL: &'static [MouseButtonAction] = &[
        Self::None,
        Self::PlayPause,
        Self::ToggleFullscreen,
        Self::ToggleMute,
        Self::ToggleControls,
        Self::SeekForward,
        Self::SeekBackward,
        Self::NextTrack,
        Self::PreviousTrack,
        Self::Screenshot,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::None => "Do Nothing",
            Self::PlayPause => "Play / Pause",
            Self::ToggleFullscreen => "Toggle Fullscreen",
            Self::ToggleMute => "Mute / Unmute",
            Self::ToggleControls => "Show / Hide Controls",
            Self::SeekForward => "Seek Forward",
            Self::SeekBackward => "Seek Backward",
            Self::NextTrack => "Next Track",
            Self::PreviousTrack => "Previous Track",
            Self::Screenshot => "Take Screenshot",
        }
    }
}

/// Action mapped to mouse wheel or trackpad scroll gestures over the video viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WheelAction {
    #[default]
    None,
    Volume,
    Seek,
    Speed,
}

impl WheelAction {
    pub const ALL: &'static [WheelAction] = &[Self::None, Self::Volume, Self::Seek, Self::Speed];

    pub fn label(&self) -> &'static str {
        match self {
            Self::None => "Do Nothing",
            Self::Volume => "Adjust Volume",
            Self::Seek => "Seek Timeline",
            Self::Speed => "Adjust Playback Speed",
        }
    }
}

/// User-configurable pointer button and trackpad gesture bindings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MouseBindingsConfig {
    #[serde(default = "default_single_click_action")]
    pub single_click: MouseButtonAction,
    #[serde(default = "default_double_click_action")]
    pub double_click: MouseButtonAction,
    #[serde(default = "default_middle_click_action")]
    pub middle_click: MouseButtonAction,
    #[serde(default = "default_side_back_action")]
    pub side_back: MouseButtonAction,
    #[serde(default = "default_side_forward_action")]
    pub side_forward: MouseButtonAction,
    #[serde(default = "default_wheel_vertical_action")]
    pub wheel_vertical: WheelAction,
    #[serde(default = "default_wheel_horizontal_action")]
    pub wheel_horizontal: WheelAction,
    #[serde(default = "default_true")]
    pub pinch_to_zoom: bool,
    #[serde(default)]
    pub invert_wheel_y: bool,
    #[serde(default)]
    pub trackpad_swipe_track: bool,
    #[serde(default = "default_wheel_volume_step")]
    pub wheel_volume_step: f64,
    #[serde(default = "default_wheel_seek_secs")]
    pub wheel_seek_secs: f64,
}

fn default_single_click_action() -> MouseButtonAction {
    MouseButtonAction::PlayPause
}
fn default_double_click_action() -> MouseButtonAction {
    MouseButtonAction::ToggleFullscreen
}
fn default_middle_click_action() -> MouseButtonAction {
    MouseButtonAction::ToggleMute
}
fn default_side_back_action() -> MouseButtonAction {
    MouseButtonAction::PreviousTrack
}
fn default_side_forward_action() -> MouseButtonAction {
    MouseButtonAction::NextTrack
}
fn default_wheel_vertical_action() -> WheelAction {
    WheelAction::Volume
}
fn default_wheel_horizontal_action() -> WheelAction {
    WheelAction::Seek
}
fn default_wheel_volume_step() -> f64 {
    2.5
}
fn default_wheel_seek_secs() -> f64 {
    5.0
}

impl Default for MouseBindingsConfig {
    fn default() -> Self {
        Self {
            single_click: default_single_click_action(),
            double_click: default_double_click_action(),
            middle_click: default_middle_click_action(),
            side_back: default_side_back_action(),
            side_forward: default_side_forward_action(),
            wheel_vertical: default_wheel_vertical_action(),
            wheel_horizontal: default_wheel_horizontal_action(),
            pinch_to_zoom: true,
            invert_wheel_y: false,
            trackpad_swipe_track: false,
            wheel_volume_step: default_wheel_volume_step(),
            wheel_seek_secs: default_wheel_seek_secs(),
        }
    }
}

/// ReplayGain normalization policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplayGainMode {
    #[default]
    Off,
    Track,
    Album,
}

impl ReplayGainMode {
    pub const ALL: &'static [ReplayGainMode] = &[Self::Off, Self::Track, Self::Album];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Track => "Track Gain",
            Self::Album => "Album Gain",
        }
    }

    pub fn mpv_value(&self) -> &'static str {
        match self {
            Self::Off => "no",
            Self::Track => "track",
            Self::Album => "album",
        }
    }
}

fn default_ytdl_format() -> String {
    "bestvideo+bestaudio/best".to_string()
}

/// Top-level persisted multimedia and engine configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PersistedMediaSettings {
    pub schema_version: u32,
    pub video_adjustments: VideoAdjustmentSettings,
    pub anime4k_preset: Anime4KPreset,
    pub anime4k_quality: ShaderQuality,
    pub equalizer: EqualizerSettings,
    pub selected_audio_device: String,
    #[serde(default = "default_volume")]
    pub volume: f64,
    #[serde(default)]
    pub subtitle_styling: SubtitleStyling,
    #[serde(default)]
    pub theme_mode: ThemeMode,
    #[serde(default)]
    pub accent_color: AccentColor,
    #[serde(default)]
    pub audio_channels: AudioChannelsSetting,
    #[serde(default)]
    pub volume_normalization: bool,
    #[serde(default = "default_true")]
    pub audio_pitch_correction: bool,
    #[serde(default)]
    pub preferred_audio_languages: String,
    #[serde(default)]
    pub default_audio_delay_ms: i32,
    #[serde(default = "default_audio_boost_cap")]
    pub volume_boost_cap: i32,
    #[serde(default = "default_gapless_mode")]
    pub gapless_audio_mode: String,
    #[serde(default = "default_hwdec_mode")]
    pub hwdec_mode: String,
    #[serde(default)]
    pub deinterlace: bool,
    #[serde(default = "default_osd_autohide_ms")]
    pub osd_autohide_ms: u64,
    #[serde(default)]
    pub mouse_bindings: MouseBindingsConfig,
    #[serde(default)]
    pub borderless_window: bool,
    #[serde(default = "default_true")]
    pub system_tray_enabled: bool,
    #[serde(default = "default_true")]
    pub ytdl_enabled: bool,
    #[serde(default = "default_ytdl_format")]
    pub ytdl_format: String,
    #[serde(default)]
    pub ytdl_cookies_browser: String,
    #[serde(default)]
    pub ytdl_custom_path: String,
    #[serde(default)]
    pub audio_spdif: String,
    #[serde(default)]
    pub audio_exclusive: bool,
    #[serde(default)]
    pub replaygain_mode: ReplayGainMode,
    #[serde(default)]
    pub replaygain_preamp_db: f64,
    #[serde(default)]
    pub replaygain_clip: bool,
    #[serde(default)]
    pub opensubtitles_api_key: String,
    #[serde(default = "default_true")]
    pub background_audio: bool,
    #[serde(default)]
    pub verbose_logging: bool,
    #[serde(default)]
    pub reduce_motion: bool,
    #[serde(default = "default_stream_buffer_mb")]
    pub stream_buffer_mb: u32,
    #[serde(default = "default_stream_back_buffer_mb")]
    pub stream_back_buffer_mb: u32,
    #[serde(default = "default_stream_readahead_secs")]
    pub stream_readahead_secs: u32,
    #[serde(default = "default_stream_max_retries")]
    pub stream_max_retries: u32,
}

impl Default for PersistedMediaSettings {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SETTINGS_VERSION,
            video_adjustments: VideoAdjustmentSettings::default(),
            anime4k_preset: Anime4KPreset::default(),
            anime4k_quality: ShaderQuality::default(),
            equalizer: EqualizerSettings::default(),
            selected_audio_device: "auto".to_string(),
            volume: 100.0,
            subtitle_styling: SubtitleStyling::default(),
            theme_mode: ThemeMode::Obsidian,
            accent_color: AccentColor::Lime,
            audio_channels: AudioChannelsSetting::default(),
            volume_normalization: false,
            audio_pitch_correction: true,
            preferred_audio_languages: String::new(),
            default_audio_delay_ms: 0,
            volume_boost_cap: 30,
            gapless_audio_mode: default_gapless_mode(),
            hwdec_mode: default_hwdec_mode(),
            deinterlace: false,
            osd_autohide_ms: default_osd_autohide_ms(),
            mouse_bindings: MouseBindingsConfig::default(),
            borderless_window: false,
            system_tray_enabled: true,
            ytdl_enabled: true,
            ytdl_format: default_ytdl_format(),
            ytdl_cookies_browser: String::new(),
            ytdl_custom_path: String::new(),
            audio_spdif: String::new(),
            audio_exclusive: false,
            replaygain_mode: ReplayGainMode::Off,
            replaygain_preamp_db: 0.0,
            replaygain_clip: false,
            opensubtitles_api_key: String::new(),
            background_audio: true,
            verbose_logging: false,
            reduce_motion: false,
            stream_buffer_mb: 150,
            stream_back_buffer_mb: 50,
            stream_readahead_secs: 10,
            stream_max_retries: 5,
        }
    }
}

impl PersistedMediaSettings {
    /// Resolves the default persistent settings file path following platform standards.
    pub fn default_settings_path() -> PathBuf {
        #[cfg(target_os = "windows")]
        {
            if let Ok(app_data) = std::env::var("APPDATA") {
                return PathBuf::from(app_data).join("Muvrix").join("settings.json");
            }
        }

        #[cfg(target_os = "macos")]
        {
            if let Ok(home) = std::env::var("HOME") {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("Muvrix")
                    .join("settings.json");
            }
        }

        if let Ok(xdg_config) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg_config.trim().is_empty() {
                return PathBuf::from(xdg_config)
                    .join("muvrix")
                    .join("settings.json");
            }
        }

        if let Ok(home) = std::env::var("HOME") {
            PathBuf::from(home)
                .join(".config")
                .join("muvrix")
                .join("settings.json")
        } else {
            PathBuf::from(".muvrix_settings.json")
        }
    }

    /// Loads settings from disk, falling back safely to defaults if missing or corrupted.
    pub fn load(path: Option<&Path>) -> Self {
        let file_path = path
            .map(|p| p.to_path_buf())
            .unwrap_or_else(Self::default_settings_path);

        if !file_path.exists() {
            return Self::default();
        }

        match fs::read_to_string(&file_path) {
            Ok(content) => match serde_json::from_str::<PersistedMediaSettings>(&content) {
                Ok(settings) => settings,
                Err(e) => {
                    log::warn!(
                        "Failed to deserialize settings from {}: {e}. Falling back to defaults.",
                        file_path.display()
                    );
                    Self::default()
                }
            },
            Err(e) => {
                log::warn!(
                    "Failed to read settings from {}: {e}. Falling back to defaults.",
                    file_path.display()
                );
                Self::default()
            }
        }
    }

    /// Atomically persists settings to disk using a temporary file and rename.
    pub fn save(&self, path: Option<&Path>) -> io::Result<()> {
        let file_path = path
            .map(|p| p.to_path_buf())
            .unwrap_or_else(Self::default_settings_path);

        if let Some(parent) = file_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let json = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

        let temp_path = file_path.with_extension("json.tmp");
        fs::write(&temp_path, json.as_bytes())?;
        fs::rename(&temp_path, &file_path)?;

        Ok(())
    }

    /// Validates loaded configuration against available audio hardware and system state.
    /// If a previously selected audio device is disconnected or unavailable,
    /// safely falls back to `"auto"`.
    pub fn validate_and_fallback(&mut self, available_devices: &[AudioDeviceInfo]) {
        if self.selected_audio_device != "auto" {
            let is_available = available_devices
                .iter()
                .any(|d| d.name == self.selected_audio_device);
            if !is_available {
                log::info!(
                    "Previously selected audio device '{}' not available at startup; falling back to 'auto'",
                    self.selected_audio_device
                );
                self.selected_audio_device = "auto".to_string();
            }
        }
    }
}
