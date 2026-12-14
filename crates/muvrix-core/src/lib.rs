//! `muvrix-core`: Core shared data structures, platform detection and error handling.

pub mod backup;
pub mod browser;
pub mod database;
pub mod devices_and_cast;
pub mod error;
pub mod history;
pub mod lyrics;
pub mod metadata;
pub mod network;
pub mod online_subtitles;
pub mod path;
pub mod platform;
pub mod playlist;
pub mod scanner;
pub mod search;
pub mod thumbnails;
pub mod ytdl_tools;

pub use backup::{BackupError, BackupSettings, CURRENT_BACKUP_SCHEMA};
pub use browser::{EntryKind, MediaBrowser, MediaBrowserEntry, MediaFilter, SortBy};
pub use database::{
    models::*, BatchMetadataRequest, BatchUpdateResult, CleanupPreview, DatabaseError,
    DatabaseManager, DbResult, DuplicateCandidate, FieldAction, FieldMixedState,
    IntegrityScanProgress, MediaReachability, RelinkCandidate, Repository, RuleCombinationMode,
    RuleDefinition, RuleField, SelectedMetadataSummary, SmartCollection, SmartRule,
    LATEST_SCHEMA_VERSION,
};
pub use devices_and_cast::{
    cast_url_to_chromecast, cast_url_to_dlna, cast_url_to_renderer, detect_local_media_devices,
    discover_cast_renderers, discover_chromecast_renderers, discover_dlna_renderers,
    CastProtocol, CastRenderer, DetectedMediaDevice, LocalMediaCastServer, MediaDeviceKind,
};
pub use error::{MuvrixError, Result};
pub use history::{
    default_history_store_path, HistoryStore, MediaHistoryEntry, CURRENT_HISTORY_SCHEMA_VERSION,
};
pub use lyrics::{
    detector::find_sidecar_lrc, detector::find_sidecar_txt, resolve_lyrics, LrcFile, LrcParseError,
    LyricLine, LyricSource,
};
pub use metadata::{
    FallbackMetadataExtractor, MediaMetadataExtractor, MetadataError, MetadataResult,
};
pub use network::{
    credential_ref_username, generate_credential_ref, redact_credentials_from_url, CredentialError,
    CredentialVault, MockNetworkProvider, NetworkError, NetworkProvider, NetworkResult,
    PresentedHostKey, RemoteFileEntry, SftpProvider, SmbProvider, WebDavProvider,
};
pub use online_subtitles::{
    compute_opensubtitles_hash, download_subtitle, search_subtitles, OnlineSubtitleResult,
};
pub use path::{
    expand_tilde, find_project_root, is_disc_or_capture_uri, is_streaming_url, resolve_media_path,
    resolve_preset, MediaPathError,
};
pub use platform::{DistroInfo, PlatformInfo, SessionType};
pub use playlist::{
    export_m3u, export_pls, export_xspf, generate_m3u, generate_pls, generate_xspf,
    load_playlist_file_or_url, parse_m3u, parse_playlist_auto, parse_pls, parse_xspf, M3uEntry,
    PlaylistEntry,
};
pub use scanner::{ScanOptions, ScanProgress, ScanSummary, ScannerService};
pub use search::sanitize_fts5_query;
pub use thumbnails::{
    calculate_thumbnail_seek_seconds, FallbackThumbnailExtractor, ThumbnailCache, ThumbnailError,
    ThumbnailExtractor, ThumbnailResult,
};
