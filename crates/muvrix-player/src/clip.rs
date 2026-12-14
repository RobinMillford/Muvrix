//! Lossless A-B segment clip export using `ffmpeg` CLI when available, with an
//! in-process `libmpv` encoding (`o` + `ovc=copy` + `oac=copy`) fallback when `ffmpeg`
//! is not installed on `$PATH`.

use crate::event::{EndFileReason, Event};
use crate::handle::MpvHandle;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Exports `[start_secs, end_secs]` from `input_file` to `out_file` losslessly.
///
/// Uses external `ffmpeg -c copy` if present on `$PATH`, and seamlessly falls back
/// to an in-process `libmpv` stream-copy encoding session if `ffmpeg` is unavailable.
pub fn export_ab_clip(
    input_file: &str,
    out_file: &Path,
    start_secs: f64,
    end_secs: f64,
) -> Result<PathBuf, String> {
    let start = start_secs.max(0.0);
    let end = end_secs.max(start + 0.1);
    let out_str = out_file.to_string_lossy();

    match Command::new("ffmpeg")
        .args([
            "-y",
            "-ss",
            &format!("{start:.3}"),
            "-to",
            &format!("{end:.3}"),
            "-i",
            input_file,
            "-c",
            "copy",
            out_str.as_ref(),
        ])
        .output()
    {
        Ok(output) if output.status.success() => return Ok(out_file.to_path_buf()),
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            log::warn!(
                "ffmpeg CLI clip export failed ({}); trying in-process libmpv fallback",
                stderr.lines().last().unwrap_or("unknown error")
            );
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            log::info!("ffmpeg CLI not found on PATH; using in-process libmpv clip export");
        }
        Err(e) => {
            log::warn!("ffmpeg CLI spawn failed ({e}); trying in-process libmpv fallback");
        }
    }

    export_ab_clip_with_libmpv(input_file, out_file, start, end)
}

/// Performs lossless A-B clip export in-process using `libmpv`'s `o` muxer (`ovc=copy`, `oac=copy`).
pub fn export_ab_clip_with_libmpv(
    input_file: &str,
    out_file: &Path,
    start_secs: f64,
    end_secs: f64,
) -> Result<PathBuf, String> {
    let start = start_secs.max(0.0);
    let end = end_secs.max(start + 0.1);
    let out_str = out_file
        .to_str()
        .ok_or_else(|| "Output path is not valid UTF-8".to_string())?;

    if let Some(parent) = out_file.parent().filter(|p| !p.as_os_str().is_empty()) {
        let _ = std::fs::create_dir_all(parent);
    }

    let handle = MpvHandle::new().map_err(|e| format!("Failed creating libmpv encoder: {e}"))?;
    let _ = handle.request_log_messages("error");
    handle
        .set_option_string("o", out_str)
        .map_err(|e| format!("libmpv encode output ('o') unavailable: {e}"))?;
    let _ = handle.set_option_string("start", &format!("{start:.3}"));
    let _ = handle.set_option_string("end", &format!("{end:.3}"));
    let _ = handle.set_option_string("osc", "no");
    let _ = handle.set_option_string("ytdl", "no");

    handle
        .initialize()
        .map_err(|e| format!("Failed initializing libmpv encoder: {e}"))?;
    handle
        .command(&["loadfile", input_file])
        .map_err(|e| format!("Failed loading input media for clip export: {e}"))?;

    let mut last_err = String::new();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while std::time::Instant::now() < deadline {
        match handle.wait_event(0.1) {
            Event::LogMessage {
                prefix,
                level,
                text,
                ..
            } => {
                if level == "error" || level == "fatal" {
                    last_err.push_str(&format!("[{prefix}] {} | ", text.trim()));
                }
            }
            Event::EndFile { reason, .. } => {
                if reason == EndFileReason::Error {
                    return Err(format!(
                        "libmpv clip export failed ({})",
                        if last_err.is_empty() {
                            "file error"
                        } else {
                            last_err.trim()
                        }
                    ));
                }
                break;
            }
            Event::Shutdown => break,
            _ => {}
        }
    }

    let ok_size = std::fs::metadata(out_file)
        .map(|m| m.len() > 0)
        .unwrap_or(false);
    if ok_size {
        Ok(out_file.to_path_buf())
    } else {
        Err("Clip export produced no output bytes".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn libmpv_in_process_ab_clip_export_works_without_ffmpeg_cli() {
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/test_video.mp4");
        if !fixture.is_file() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let out_path = dir.path().join("clip.mp4");
        let res =
            export_ab_clip_with_libmpv(fixture.to_string_lossy().as_ref(), &out_path, 0.0, 1.5);
        assert!(res.is_ok(), "libmpv clip export failed: {res:?}");
        assert!(out_path.is_file());
        assert!(std::fs::metadata(&out_path).unwrap().len() > 1024);
    }
}
