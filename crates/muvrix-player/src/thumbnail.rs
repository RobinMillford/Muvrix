//! Thumbnail extraction provider using native libmpv library image rendering (`vo=image`).

use crate::handle::MpvHandle;
use muvrix_core::thumbnails::{
    calculate_thumbnail_seek_seconds, FallbackThumbnailExtractor, ThumbnailExtractor,
    ThumbnailResult,
};
use std::fs;
use std::path::Path;
use std::process::Command;

/// Thumbnail extraction provider utilizing libmpv's image video output driver (`vo=image`).
///
/// Attempts native in-process extraction via an isolated `libmpv` worker handle first,
/// falling back to the `mpv` CLI executable if available, and finally to a deterministic
/// fallback frame with explicit error classification.
#[derive(Debug, Default, Clone)]
pub struct MpvThumbnailExtractor;

impl MpvThumbnailExtractor {
    pub fn new() -> Self {
        Self
    }

    /// Extracts a frame at an explicit timestamp (`seek_secs`), optionally scaling
    /// to `width_px` wide while preserving aspect ratio (`0` = native size).
    pub fn extract_frame_at(
        &self,
        media_path: &Path,
        seek_secs: f64,
        width_px: u32,
        out_path: &Path,
    ) -> ThumbnailResult<()> {
        let pid = std::process::id();
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("muvrix_thumb_{}_{}", pid, timestamp));
        let _ = fs::create_dir_all(&temp_dir);

        let success = if let Some(frame) =
            self.extract_via_libmpv_handle(media_path, seek_secs, width_px, &temp_dir)
        {
            if let Some(parent) = out_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            fs::rename(&frame, out_path).is_ok()
        } else {
            false
        };

        let _ = fs::remove_dir_all(&temp_dir);
        if success {
            Ok(())
        } else {
            Err(muvrix_core::thumbnails::ThumbnailError::Extraction(
                "libmpv frame extraction returned no image".to_string(),
            ))
        }
    }

    /// Attempts extraction using an isolated in-process `libmpv` instance.
    fn extract_via_libmpv_handle(
        &self,
        media_path: &Path,
        seek_secs: f64,
        width_px: u32,
        temp_dir: &Path,
    ) -> Option<std::path::PathBuf> {
        let handle = MpvHandle::new().ok()?;
        let temp_dir_str = temp_dir.to_str()?;
        let seek_str = format!("{:.2}", seek_secs.max(0.0));
        let media_str = media_path.to_str()?;

        handle.set_option_string("vo", "image").ok()?;
        handle.set_option_string("vo-image-format", "png").ok()?;
        handle
            .set_option_string("vo-image-outdir", temp_dir_str)
            .ok()?;
        handle.set_option_string("frames", "1").ok()?;
        handle.set_option_string("start", &seek_str).ok()?;
        handle.set_option_string("ao", "null").ok()?;
        if width_px > 0 {
            let _ = handle.set_option_string("hr-seek", "no");
            let _ = handle.set_option_string("aid", "no");
            let _ = handle.set_option_string("sid", "no");
            let _ = handle.set_option_string("vd-lavc-fast", "yes");
            let _ = handle.set_option_string("vd-lavc-skiploopfilter", "all");
            let _ = handle.set_option_string("vf", &format!("scale={width_px}:-2"));
        }
        // `osc` only exists in Lua-enabled libmpv builds; never let its
        // absence abort thumbnail generation.
        let _ = handle.set_option_string("video-osd", "no");
        let _ = handle.set_option_string("osc", "no");

        handle.initialize().ok()?;
        handle.command(&["loadfile", media_str]).ok()?;

        // Wait up to 1.0s for the frame to be emitted
        let generated_frame = temp_dir.join("00000001.png");
        for _ in 0..20 {
            if generated_frame.is_file() {
                return Some(generated_frame);
            }
            let _ = handle.wait_event(0.05);
        }

        if generated_frame.is_file() {
            Some(generated_frame)
        } else {
            None
        }
    }
}

impl ThumbnailExtractor for MpvThumbnailExtractor {
    fn extract_thumbnail(
        &self,
        media_path: &Path,
        duration_ms: u64,
        out_path: &Path,
    ) -> ThumbnailResult<()> {
        let seek_secs = calculate_thumbnail_seek_seconds(duration_ms);
        let pid = std::process::id();
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("muvrix_thumb_{}_{}", pid, timestamp));
        let _ = fs::create_dir_all(&temp_dir);

        // 1. Primary Strategy: Native in-process libmpv handle (fully portable)
        let native_frame = self.extract_via_libmpv_handle(media_path, seek_secs, 0, &temp_dir);

        let success = if let Some(frame) = native_frame {
            if let Some(parent) = out_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            fs::rename(&frame, out_path).is_ok()
        } else {
            // 2. Secondary Fallback: external CLI mpv if available
            let media_str = media_path.to_string_lossy().to_string();
            let temp_dir_str = temp_dir.to_string_lossy().to_string();
            let seek_str = format!("{:.2}", seek_secs);

            let output = Command::new("mpv")
                .arg("--vo=image")
                .arg("--vo-image-format=png")
                .arg(format!("--vo-image-outdir={}", temp_dir_str))
                .arg("--frames=1")
                .arg(format!("--start={}", seek_str))
                .arg("--ao=null")
                .arg("--video-osd=no")
                .arg("--osc=no")
                .arg(&media_str)
                .output();

            let generated_frame = temp_dir.join("00000001.png");
            match output {
                Ok(o) if o.status.success() && generated_frame.is_file() => {
                    if let Some(parent) = out_path.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    fs::rename(&generated_frame, out_path).is_ok()
                }
                _ => false,
            }
        };

        let _ = fs::remove_dir_all(&temp_dir);

        if success {
            Ok(())
        } else {
            // 3. Final Fallback: deterministic placeholder frame
            let fallback = FallbackThumbnailExtractor;
            fallback.extract_thumbnail(media_path, duration_ms, out_path)
        }
    }
}

/// Decoded RGBA frame produced in-memory by [`SeekPreviewWorker`].
#[derive(Debug, Clone)]
pub struct SeekPreviewFrame {
    pub file_path: String,
    pub bucket_sec: i64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct SwPreviewSession {
    handle: MpvHandle,
    render_ctx: *mut libmpv_sys::mpv_render_context,
    loaded_file: Option<String>,
    video_w: u32,
    video_h: u32,
}

impl SwPreviewSession {
    fn open() -> Option<Self> {
        let handle = MpvHandle::new().ok()?;
        handle.set_option_string("vo", "libmpv").ok()?;
        handle.set_option_string("ao", "null").ok()?;
        let _ = handle.set_option_string("aid", "no");
        let _ = handle.set_option_string("sid", "no");
        let _ = handle.set_option_string("pause", "yes");
        let _ = handle.set_option_string("keep-open", "yes");
        let _ = handle.set_option_string("hr-seek", "no");
        let _ = handle.set_option_string("vd-lavc-fast", "yes");
        let _ = handle.set_option_string("vd-lavc-skiploopfilter", "all");
        let _ = handle.set_option_string("video-osd", "no");
        let _ = handle.set_option_string("osc", "no");
        let _ = handle.set_option_string("hwdec", "no");
        handle.initialize().ok()?;

        let mut render_ctx: *mut libmpv_sys::mpv_render_context = std::ptr::null_mut();
        let mut init_params = [
            libmpv_sys::mpv_render_param {
                type_: libmpv_sys::mpv_render_param_type::MPV_RENDER_PARAM_API_TYPE,
                data: libmpv_sys::MPV_RENDER_API_TYPE_SW.as_ptr() as *mut std::ffi::c_void,
            },
            libmpv_sys::mpv_render_param {
                type_: libmpv_sys::mpv_render_param_type::MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        let rc = unsafe {
            libmpv_sys::mpv_render_context_create(
                &mut render_ctx,
                handle.as_ptr(),
                init_params.as_mut_ptr(),
            )
        };
        if rc < 0 || render_ctx.is_null() {
            return None;
        }

        Some(Self {
            handle,
            render_ctx,
            loaded_file: None,
            video_w: 0,
            video_h: 0,
        })
    }

    fn extract_frame(
        &mut self,
        file_path: &str,
        seek_secs: f64,
        target_width_px: u32,
    ) -> Option<SeekPreviewFrame> {
        let mut need_load = self.loaded_file.as_deref() != Some(file_path);
        if need_load {
            self.handle.command(&["loadfile", file_path]).ok()?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1800);
            let mut loaded = false;
            while std::time::Instant::now() < deadline {
                match self.handle.wait_event(0.02) {
                    crate::event::Event::FileLoaded | crate::event::Event::PlaybackRestart => {
                        loaded = true;
                        break;
                    }
                    crate::event::Event::EndFile { .. } => break,
                    _ => {}
                }
            }
            if !loaded {
                return None;
            }
            self.loaded_file = Some(file_path.to_string());
            self.video_w = self
                .handle
                .get_property::<i64>("video-params/w")
                .ok()
                .filter(|&w| w > 0)
                .unwrap_or(320) as u32;
            self.video_h = self
                .handle
                .get_property::<i64>("video-params/h")
                .ok()
                .filter(|&h| h > 0)
                .unwrap_or(180) as u32;
            need_load = false;
        }
        let _ = need_load;

        let seek_str = format!("{:.2}", seek_secs.max(0.0));
        self.handle
            .command(&["seek", &seek_str, "absolute+keyframes"])
            .ok()?;

        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(750);
        while std::time::Instant::now() < deadline {
            let ev = self.handle.wait_event(0.015);
            let flags = unsafe { libmpv_sys::mpv_render_context_update(self.render_ctx) };
            let has_frame =
                (flags & libmpv_sys::mpv_render_update_flag::MPV_RENDER_UPDATE_FRAME as u64) != 0;
            if matches!(
                ev,
                crate::event::Event::PlaybackRestart | crate::event::Event::Seek
            ) && has_frame
            {
                break;
            }
            if has_frame && matches!(ev, crate::event::Event::None) {
                break;
            }
        }

        let w = target_width_px.max(32);
        let src_w = self.video_w.max(1) as f64;
        let src_h = self.video_h.max(1) as f64;
        let h = ((w as f64) * (src_h / src_w)).round().max(18.0) as u32;

        let stride = (w as usize) * 4;
        let mut rgba = vec![0_u8; stride * (h as usize)];
        let mut size = [w as std::os::raw::c_int, h as std::os::raw::c_int];
        let mut stride_val = stride;
        let mut render_params = [
            libmpv_sys::mpv_render_param {
                type_: libmpv_sys::mpv_render_param_type::MPV_RENDER_PARAM_SW_SIZE,
                data: size.as_mut_ptr() as *mut std::ffi::c_void,
            },
            libmpv_sys::mpv_render_param {
                type_: libmpv_sys::mpv_render_param_type::MPV_RENDER_PARAM_SW_FORMAT,
                data: c"rgba".as_ptr() as *mut std::ffi::c_void,
            },
            libmpv_sys::mpv_render_param {
                type_: libmpv_sys::mpv_render_param_type::MPV_RENDER_PARAM_SW_STRIDE,
                data: (&mut stride_val as *mut usize) as *mut std::ffi::c_void,
            },
            libmpv_sys::mpv_render_param {
                type_: libmpv_sys::mpv_render_param_type::MPV_RENDER_PARAM_SW_POINTER,
                data: rgba.as_mut_ptr() as *mut std::ffi::c_void,
            },
            libmpv_sys::mpv_render_param {
                type_: libmpv_sys::mpv_render_param_type::MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];

        let rc = unsafe {
            libmpv_sys::mpv_render_context_render(self.render_ctx, render_params.as_mut_ptr())
        };
        if rc < 0 {
            return None;
        }

        Some(SeekPreviewFrame {
            file_path: file_path.to_string(),
            bucket_sec: seek_secs.round() as i64,
            width: w,
            height: h,
            rgba,
        })
    }
}

impl Drop for SwPreviewSession {
    fn drop(&mut self) {
        if !self.render_ctx.is_null() {
            unsafe {
                libmpv_sys::mpv_render_context_free(self.render_ctx);
            }
            self.render_ctx = std::ptr::null_mut();
        }
    }
}

struct PreviewMailbox {
    pending: std::sync::Mutex<Option<(String, i64, u32)>>,
    stop: std::sync::atomic::AtomicBool,
    cvar: std::sync::Condvar,
}

/// Persistent background seek-preview decoder that keeps a single initialized `libmpv`
/// software-render session alive across seeks, eliminating per-bucket handle startup and disk I/O.
pub struct SeekPreviewWorker {
    mailbox: std::sync::Arc<PreviewMailbox>,
    result_rx: std::sync::mpsc::Receiver<(String, i64, Option<SeekPreviewFrame>)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl SeekPreviewWorker {
    pub fn start<F>(on_frame_ready: F) -> Self
    where
        F: Fn() + Send + 'static,
    {
        let mailbox = std::sync::Arc::new(PreviewMailbox {
            pending: std::sync::Mutex::new(None),
            stop: std::sync::atomic::AtomicBool::new(false),
            cvar: std::sync::Condvar::new(),
        });
        let worker_box = std::sync::Arc::clone(&mailbox);
        let (tx, rx) = std::sync::mpsc::channel();

        let thread = std::thread::Builder::new()
            .name("muvrix-seek-preview".to_string())
            .spawn(move || {
                let mut session: Option<SwPreviewSession> = None;

                loop {
                    let req = {
                        let Ok(mut guard) = worker_box.pending.lock() else {
                            break;
                        };
                        while guard.is_none()
                            && !worker_box.stop.load(std::sync::atomic::Ordering::Acquire)
                        {
                            guard = match worker_box.cvar.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        if worker_box.stop.load(std::sync::atomic::Ordering::Acquire) {
                            break;
                        }
                        guard.take()
                    };

                    let Some((file_path, bucket_sec, width_px)) = req else {
                        continue;
                    };

                    if session.is_none() {
                        session = SwPreviewSession::open();
                    }

                    let frame = if let Some(sess) = session.as_mut() {
                        sess.extract_frame(&file_path, bucket_sec as f64, width_px)
                    } else {
                        None
                    };

                    let _ = tx.send((file_path, bucket_sec, frame));
                    on_frame_ready();
                }
            })
            .ok();

        Self {
            mailbox,
            result_rx: rx,
            thread,
        }
    }

    /// Submits a seek-preview request, coalescing any unstarted older request.
    pub fn request(&self, file_path: String, bucket_sec: i64, width_px: u32) {
        if let Ok(mut guard) = self.mailbox.pending.lock() {
            *guard = Some((file_path, bucket_sec, width_px));
            self.mailbox.cvar.notify_one();
        }
    }

    pub fn try_recv(&self) -> Option<(String, i64, Option<SeekPreviewFrame>)> {
        self.result_rx.try_recv().ok()
    }
}

impl Drop for SeekPreviewWorker {
    fn drop(&mut self) {
        self.mailbox
            .stop
            .store(true, std::sync::atomic::Ordering::Release);
        self.mailbox.cvar.notify_all();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistent_seek_preview_worker_extracts_in_memory_rgba_frames() {
        let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/test_video.mp4");
        if !fixture.is_file() {
            return;
        }
        let path_str = fixture.to_string_lossy().to_string();
        let worker = SeekPreviewWorker::start(|| {});
        worker.request(path_str.clone(), 0, 160);

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut received = None;
        while std::time::Instant::now() < deadline {
            if let Some(res) = worker.try_recv() {
                received = Some(res);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        let (p, bucket, frame_opt) = received.expect("seek preview frame response");
        assert_eq!(p, path_str);
        assert_eq!(bucket, 0);
        let frame = frame_opt.expect("rendered RGBA frame");
        assert_eq!(frame.width, 160);
        assert!(frame.height >= 18);
        assert_eq!(frame.rgba.len(), (frame.width * frame.height * 4) as usize);

        // Second seek reuses the already-opened session.
        worker.request(path_str, 2, 160);
        let deadline2 = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let mut second = None;
        while std::time::Instant::now() < deadline2 {
            if let Some(res) = worker.try_recv() {
                second = Some(res);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let (_, b2, f2) = second.expect("second seek preview response");
        assert_eq!(b2, 2);
        assert!(f2.is_some());
    }
}
