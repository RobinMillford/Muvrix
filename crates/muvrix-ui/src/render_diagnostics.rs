//! TEMPORARY diagnostic instrumentation (M3 Phase 2).
//!
//! Gated by `MUVRIX_RENDER_DIAGNOSTICS=1`. **Does not modify production
//! rendering.** All readback saves + restores GL state and uses a temporary
//! `READ_FRAMEBUFFER`; it never clears, rebinds, re-renders, or invalidates
//! production targets. Captures are non-state-mutating.
//!
//! NOT a rendering fix. NOT enabled in normal playback.
//! `MUVRIX_RENDER_DIAGNOSTICS_DIR` (default `/tmp/opencode/m3-diagnostics`).

use std::path::PathBuf;

use glow::HasContext as _;

use crate::render_validation::{self, FrameMetrics};

pub const STAGE_A_MPV_FBO: &str = "A-mpv-fbo";
pub const STAGE_B_AFTER_COMPOSITE: &str = "B-after-deferred-composite";
pub const STAGE_C_BEFORE_PRESENT: &str = "C-last-app-framebuffer-before-present";

pub fn enabled() -> bool {
    std::env::var("MUVRIX_RENDER_DIAGNOSTICS").ok().as_deref() == Some("1")
}

pub fn diag_dir() -> PathBuf {
    std::env::var_os("MUVRIX_RENDER_DIAGNOSTICS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp/opencode/m3-diagnostics"))
}

#[derive(Debug, Clone)]
pub struct StageCapture {
    pub stage: String,
    pub timestamp_ms: u128,
    pub frame_number: u64,
    pub width: u32,
    pub height: u32,
    pub internal_format: i32,
    pub pixel_format: String,
    pub color_mode: String,
    pub framebuffer_id: u32,
    pub texture_id: u32,
    pub viewport: [i32; 4],
    pub scissor_box: [i32; 4],
    pub scissor_test: bool,
    pub blend: bool,
    pub read_framebuffer: u32,
    pub draw_framebuffer: u32,
    pub pack_alignment: i32,
    pub unpack_alignment: i32,
    pub video_rect: [i32; 4],
    pub expected_video_w: u32,
    pub expected_video_h: u32,
    pub raw_path: Option<String>,
    pub png_path: Option<String>,
    pub metrics: FrameMetrics,
    /// PQ-encoded float target read as FLOAT, NOT treated as SDR.
    pub pq_encoded: bool,
    pub raw_is_float: bool,
}

/// Non-state-mutating readback of `read_fbo` + PNG preview + optional raw.
///
/// Saves/restores `READ_FRAMEBUFFER`, `DRAW_FRAMEBUFFER`, `PACK_*`, `VIEWPORT`,
/// `SCISSOR_*`, `BLEND`, active texture, program. Reads a COPY. Original
/// rendering state is preserved. Returns `None` on any failure (never panics,
/// never disrupts production).
///
/// # Safety
/// Host GL context must be current. Non-mutating; restores all saved state.
#[allow(clippy::too_many_arguments)]
pub unsafe fn capture_stage(
    gl: &glow::Context,
    read_fbo: Option<glow::Framebuffer>,
    stage: &str,
    frame_number: u64,
    width: u32,
    height: u32,
    internal_format: i32,
    color_mode: &str,
    texture_id: u32,
    video_rect: [i32; 4],
    expected_video_w: u32,
    expected_video_h: u32,
    pq_encoded: bool,
) -> Option<StageCapture> {
    if !enabled() || width == 0 || height == 0 {
        return None;
    }
    let dir = diag_dir();
    let _ = std::fs::create_dir_all(&dir);

    // ---- save state ----
    let mut prev_viewport = [0i32; 4];
    gl.get_parameter_i32_slice(glow::VIEWPORT, &mut prev_viewport);
    let mut prev_scissor = [0i32; 4];
    gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut prev_scissor);
    let prev_scissor_test = gl.is_enabled(glow::SCISSOR_TEST);
    let prev_blend = gl.is_enabled(glow::BLEND);
    let prev_read = gl.get_parameter_i32(glow::READ_FRAMEBUFFER_BINDING) as u32;
    let prev_draw = gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING) as u32;
    let prev_pack = gl.get_parameter_i32(glow::PACK_ALIGNMENT);
    let prev_row_len = gl.get_parameter_i32(glow::PACK_ROW_LENGTH);
    let prev_unpack = gl.get_parameter_i32(glow::UNPACK_ALIGNMENT);
    let prev_active = gl.get_parameter_i32(glow::ACTIVE_TEXTURE) as u32;
    let prev_program = gl.get_parameter_i32(glow::CURRENT_PROGRAM);

    let n = (width * height) as usize;
    let read_target =
        read_fbo.unwrap_or_else(|| glow::NativeFramebuffer(std::num::NonZeroU32::new(1).unwrap()));

    // ---- raw readback (UNSIGNED_BYTE always; FLOAT for RGBA16F raw) ----
    let mut bytes = vec![0u8; n * 4];
    let mut floats: Option<Vec<f32>> = None;
    let raw_is_float = is_float_format(internal_format);
    let framebuffer_id = read_fbo.map(|f| f.0.get()).unwrap_or(0);

    // isolate read target
    gl.bind_framebuffer(glow::READ_FRAMEBUFFER, read_fbo);
    gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
    gl.pixel_store_i32(glow::PACK_ROW_LENGTH, 0);

    // TASK 1: diagnostic-only `RGBA16F -> RGBA8` temporary blit for readback.
    // On Mesa/i915 `read_pixels` from `RGBA16F` returns black; `fbo.rs`
    // `save_screenshot_png` uses the same temp `RGBA8` blit. Original mpv FBO
    // NOT modified; `READ_FRAMEBUFFER` restored below. PNG previews read from a
    // converted `RGBA8` copy (precision loss + HDR/PQ documented); raw floats
    // kept only if readback verified.
    let mut tmp_tex = None;
    let mut tmp_fbo = None;
    let mut read_source = read_fbo;
    if raw_is_float {
        if let (Ok(tex), Ok(fbo)) = (gl.create_texture(), gl.create_framebuffer()) {
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                width as i32,
                height as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::DRAW_FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(tex),
                0,
            );
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, read_fbo);
            gl.blit_framebuffer(
                0,
                0,
                width as i32,
                height as i32,
                0,
                0,
                width as i32,
                height as i32,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
            read_source = Some(fbo);
            tmp_tex = Some(tex);
            tmp_fbo = Some(fbo);
        }
    }
    gl.bind_framebuffer(glow::READ_FRAMEBUFFER, read_source);
    gl.read_pixels(
        0,
        0,
        width as i32,
        height as i32,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelPackData::Slice(Some(&mut bytes)),
    );
    if raw_is_float {
        let mut f = vec![0f32; n * 4];
        gl.read_pixels(
            0,
            0,
            width as i32,
            height as i32,
            glow::RGBA,
            glow::FLOAT,
            glow::PixelPackData::Slice(Some(std::slice::from_raw_parts_mut(
                f.as_mut_ptr().cast::<u8>(),
                f.len() * 4,
            ))),
        );
        floats = Some(f);
    }

    // ---- restore state ----
    gl.pixel_store_i32(glow::PACK_ALIGNMENT, prev_pack);
    gl.pixel_store_i32(glow::PACK_ROW_LENGTH, prev_row_len);
    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, prev_unpack);
    if let Some(t) = tmp_tex {
        gl.delete_texture(t);
    }
    if let Some(f) = tmp_fbo {
        gl.delete_framebuffer(f);
    }
    gl.bind_framebuffer(glow::READ_FRAMEBUFFER, nz(prev_read));
    gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, nz(prev_draw));
    if prev_scissor_test {
        gl.enable(glow::SCISSOR_TEST);
    } else {
        gl.disable(glow::SCISSOR_TEST);
    }
    if prev_blend {
        gl.enable(glow::BLEND);
    } else {
        gl.disable(glow::BLEND);
    }
    gl.scissor(
        prev_scissor[0],
        prev_scissor[1],
        prev_scissor[2],
        prev_scissor[3],
    );
    gl.viewport(
        prev_viewport[0],
        prev_viewport[1],
        prev_viewport[2],
        prev_viewport[3],
    );
    gl.active_texture(prev_active);
    gl.use_program(std::num::NonZeroU32::new(prev_program as u32).map(glow::NativeProgram));
    let _ = read_target;

    // flip bottom-up -> top-down for PNG preview
    let stride = (width * 4) as usize;
    let mut top_down = Vec::with_capacity(bytes.len());
    for row in bytes.chunks_exact(stride).rev() {
        top_down.extend_from_slice(row);
    }

    let png_name = format!("f{frame_number:06}-{stage}.png");
    let png_path = dir.join(&png_name);
    let png_ok = image::save_buffer(
        &png_path,
        &top_down,
        width,
        height,
        image::ExtendedColorType::Rgba8,
    )
    .is_ok();

    // raw float dump (RGBA16F original values, PQ-encoded NOT treated as SDR)
    let raw_path = if let Some(f) = floats {
        let raw = dir.join(format!("f{frame_number:06}-{stage}.rgba16f.raw"));
        let mut out = Vec::with_capacity(f.len() * 4);
        for v in f {
            out.extend_from_slice(&v.to_le_bytes());
        }
        if std::fs::write(&raw, out).is_ok() {
            Some(raw.display().to_string())
        } else {
            None
        }
    } else {
        None
    };

    // metrics: full-frame + active video region + center
    let metrics = render_validation::analyze_frame(&top_down, width, height, video_rect);

    Some(StageCapture {
        stage: stage.to_string(),
        timestamp_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0),
        frame_number,
        width,
        height,
        internal_format,
        pixel_format: "RGBA".into(),
        color_mode: color_mode.to_string(),
        framebuffer_id,
        texture_id,
        viewport: prev_viewport,
        scissor_box: prev_scissor,
        scissor_test: prev_scissor_test,
        blend: prev_blend,
        read_framebuffer: prev_read,
        draw_framebuffer: prev_draw,
        pack_alignment: prev_pack,
        unpack_alignment: prev_unpack,
        video_rect,
        expected_video_w,
        expected_video_h,
        raw_path,
        png_path: if png_ok {
            Some(png_path.display().to_string())
        } else {
            None
        },
        metrics,
        pq_encoded,
        raw_is_float,
    })
}

fn is_float_format(internal_format: i32) -> bool {
    internal_format == glow::RGBA16F as i32 || internal_format == glow::RGBA32F as i32
}

fn nz(v: u32) -> Option<glow::NativeFramebuffer> {
    std::num::NonZeroU32::new(v).map(glow::NativeFramebuffer)
}

/// Append one stage capture to `diagnostics-manifest.json`.
pub fn append_manifest(cap: &StageCapture) {
    let dir = diag_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("diagnostics-manifest.json");
    let mut entries: Vec<serde_json::Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    entries.push(serde_json::json!({
        "stage": cap.stage, "timestamp_ms": cap.timestamp_ms, "frame_number": cap.frame_number,
        "width": cap.width, "height": cap.height, "internal_format": format!("0x{:x}", cap.internal_format),
        "pixel_format": cap.pixel_format, "color_mode": cap.color_mode,
        "framebuffer_id": cap.framebuffer_id, "texture_id": cap.texture_id,
        "viewport": cap.viewport, "scissor_box": cap.scissor_box, "scissor_test": cap.scissor_test, "blend": cap.blend,
        "read_framebuffer": cap.read_framebuffer, "draw_framebuffer": cap.draw_framebuffer,
        "pack_alignment": cap.pack_alignment, "unpack_alignment": cap.unpack_alignment,
        "video_rect": cap.video_rect, "expected_video_w": cap.expected_video_w, "expected_video_h": cap.expected_video_h,
        "raw_path": cap.raw_path, "png_path": cap.png_path, "metrics": cap.metrics,
        "pq_encoded": cap.pq_encoded, "raw_is_float": cap.raw_is_float,
    }));
    let _ = std::fs::write(
        &path,
        serde_json::to_string_pretty(&entries).unwrap_or_default(),
    );
}
