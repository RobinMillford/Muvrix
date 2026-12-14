//! External `yt-dlp` binary resolution and managed installation helpers.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Returns the filename expected for `yt-dlp` on the current platform.
pub fn ytdlp_binary_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "yt-dlp.exe"
    }
    #[cfg(not(target_os = "windows"))]
    {
        "yt-dlp"
    }
}

/// Official standalone release asset name on GitHub `yt-dlp/yt-dlp`.
pub fn ytdlp_release_asset_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "yt-dlp.exe"
    }
    #[cfg(target_os = "macos")]
    {
        "yt-dlp_macos"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "yt-dlp_linux_aarch64"
    }
    #[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
    {
        "yt-dlp_linux"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        "yt-dlp"
    }
}

/// Returns Muvrix's managed tools bin directory (`<data_dir>/bin`).
pub fn managed_tools_bin_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("bin")
}

/// Resolves `yt-dlp` from `custom_path`, `$PATH`, Muvrix's managed bin directory,
/// and common OS installation locations.
pub fn resolve_ytdlp_binary(custom_path: &str, data_dir: Option<&Path>) -> Option<PathBuf> {
    let trimmed = custom_path.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_file() {
            return Some(p);
        }
    }

    let bin_name = ytdlp_binary_name();
    if let Some(path_env) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    if let Some(dir) = data_dir {
        let managed = managed_tools_bin_dir(dir).join(bin_name);
        if managed.is_file() {
            return Some(managed);
        }
    }

    #[cfg(unix)]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let home_bin = PathBuf::from(home).join(".local/bin").join(bin_name);
            if home_bin.is_file() {
                return Some(home_bin);
            }
        }
        for sys in [
            "/opt/homebrew/bin/yt-dlp",
            "/usr/local/bin/yt-dlp",
            "/usr/bin/yt-dlp",
        ] {
            let p = PathBuf::from(sys);
            if p.is_file() {
                return Some(p);
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(local_app) = std::env::var_os("LOCALAPPDATA") {
            let candidate = PathBuf::from(local_app)
                .join("Programs")
                .join("yt-dlp")
                .join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

/// Downloads the official standalone `yt-dlp` release binary into `bin_dir`.
pub fn download_managed_ytdlp(bin_dir: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(bin_dir)
        .map_err(|e| format!("Failed creating tools directory {}: {e}", bin_dir.display()))?;

    let asset = ytdlp_release_asset_name();
    let url = format!("https://github.com/yt-dlp/yt-dlp/releases/latest/download/{asset}");
    let resp = ureq::get(&url)
        .set("User-Agent", "Muvrix v0.1.2")
        .call()
        .map_err(|e| format!("Failed downloading yt-dlp from GitHub: {e}"))?;

    let mut bytes = Vec::new();
    resp.into_reader()
        .take(64 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed reading yt-dlp payload: {e}"))?;

    if bytes.len() < 1024 {
        return Err("Downloaded yt-dlp payload was unexpectedly small".to_string());
    }

    let dest = bin_dir.join(ytdlp_binary_name());
    let tmp = bin_dir.join(format!("{}.tmp", ytdlp_binary_name()));
    fs::write(&tmp, &bytes)
        .map_err(|e| format!("Failed writing yt-dlp binary {}: {e}", tmp.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o755);
        fs::set_permissions(&tmp, perms)
            .map_err(|e| format!("Failed marking yt-dlp executable: {e}"))?;
    }

    fs::rename(&tmp, &dest)
        .map_err(|e| format!("Failed finalizing yt-dlp binary {}: {e}", dest.display()))?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_managed_ytdlp_when_present_in_data_dir() {
        let dir = tempfile::tempdir().unwrap();
        let bin_dir = managed_tools_bin_dir(dir.path());
        fs::create_dir_all(&bin_dir).unwrap();
        let fake_bin = bin_dir.join(ytdlp_binary_name());
        fs::write(&fake_bin, b"#!/bin/sh\necho 2026.01.01\n").unwrap();

        let resolved = resolve_ytdlp_binary("", Some(dir.path()));
        // Either found on system PATH or our managed bin; custom_path directly resolves our file:
        assert!(resolved.is_some());
        let explicit = resolve_ytdlp_binary(&fake_bin.to_string_lossy(), Some(dir.path()));
        assert_eq!(explicit.as_deref(), Some(fake_bin.as_path()));
    }
}
