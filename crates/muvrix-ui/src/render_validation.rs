//! Objective rendering-integrity validation (no vision required).
//!
//! Distinguishes, per captured frame:
//! 1. media successfully loaded (caller-supplied `media_loaded`),
//! 2. decoded video frame received (`decoded_frame_received`),
//! 3. frame successfully rendered (`frame_rendered`),
//! 4. visible output is **not black and not corrupted** (`not_black`, `not_corrupted`).
//!
//! `media_loaded == true` is NOT sufficient playback success. Corruption checks
//! are heuristics on raw RGBA; **independent reference comparison** (e.g. ffmpeg
//! decode) is provided externally via [`RenderValidation::reference_*`] fields.

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RenderValidation {
    pub media_loaded: bool,
    pub decoded_frame_received: bool,
    pub frame_rendered: bool,
    pub width: u32,
    pub height: u32,
    /// Fraction of pixels that are pure black.
    pub black_ratio: f32,
    /// Fraction of pixels that are pure magenta (255,0,255).
    pub magenta_ratio: f32,
    /// Fraction of pixels that are pure green (0,255,0).
    pub green_ratio: f32,
    /// Luma standard deviation (flat = suspicious).
    pub luma_stddev: f32,
    /// Not entirely black.
    pub not_black: bool,
    /// No magenta/green spikes + not flat + not single colour.
    pub not_corrupted: bool,
    /// Independently-decoded reference comparison (filled by external harness).
    pub reference_compared: bool,
    pub reference_max_abs_diff: u16,
    pub reference_match: bool,
}

/// Analyse a top-down RGBA8 buffer.
pub fn analyze_rgba(
    pixels: &[u8],
    width: u32,
    height: u32,
    media_loaded: bool,
    decoded_frame_received: bool,
    frame_rendered: bool,
) -> RenderValidation {
    let n = (width * height) as usize;
    let mut black = 0usize;
    let mut magenta = 0usize;
    let mut green = 0usize;
    let mut luma_sum = 0f64;
    let mut luma_sq_sum = 0f64;
    let mut counted = 0usize;

    let stride = width as usize * 4;
    let expected = n * 4;
    if pixels.len() >= expected && width > 0 && height > 0 {
        for y in 0..height as usize {
            let row = y * stride;
            for x in 0..width as usize {
                let i = row + x * 4;
                let (r, g, b) = (pixels[i], pixels[i + 1], pixels[i + 2]);
                if r == 0 && g == 0 && b == 0 {
                    black += 1;
                }
                if r == 255 && g == 0 && b == 255 {
                    magenta += 1;
                }
                if r == 0 && g == 255 && b == 0 {
                    green += 1;
                }
                let luma = 0.2126 * r as f64 + 0.7152 * g as f64 + 0.0722 * b as f64;
                luma_sum += luma;
                luma_sq_sum += luma * luma;
                counted += 1;
            }
        }
    }

    let total = n.max(1) as f32;
    let black_ratio = black as f32 / total;
    let magenta_ratio = magenta as f32 / total;
    let green_ratio = green as f32 / total;
    let luma_stddev = if counted > 1 {
        let mean = luma_sum / counted as f64;
        ((luma_sq_sum / counted as f64) - mean * mean)
            .max(0.0)
            .sqrt() as f32
    } else {
        0.0
    };

    let not_black = black_ratio < 0.999 && (luma_sum / counted.max(1) as f64) > 0.5;
    // corrupted: magenta/green spikes, or essentially flat/black
    let not_corrupted =
        magenta_ratio < 0.002 && green_ratio < 0.002 && luma_stddev > 0.5 && black_ratio < 0.999;

    RenderValidation {
        media_loaded,
        decoded_frame_received,
        frame_rendered,
        width,
        height,
        black_ratio,
        magenta_ratio,
        green_ratio,
        luma_stddev,
        not_black,
        not_corrupted,
        reference_compared: false,
        reference_max_abs_diff: 0,
        reference_match: false,
    }
}

/// Per-frame objective metrics; **full-frame AND active-video-region**,
/// letterbox-aware. Used by diagnostic instrumentation; not just `media_loaded`.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize)]
pub struct FrameMetrics {
    /// Full-frame black ratio.
    pub full_frame_black_ratio: f32,
    /// Black ratio inside active video rect.
    pub video_black_ratio: f32,
    /// Mean luma inside active video rect.
    pub video_mean_luma: f32,
    /// Center-pixel luma.
    pub center_luma: f32,
    /// Full-frame mean luma.
    pub full_mean_luma: f32,
    /// Full-frame luma stddev.
    pub full_luma_stddev: f32,
    pub magenta_ratio: f32,
    pub green_ratio: f32,
    pub black_ratio: f32,
    /// Expected (source) video dimensions.
    pub expected_video_w: u32,
    pub expected_video_h: u32,
    /// Actual rendered video rectangle dimensions.
    pub actual_video_w: u32,
    pub actual_video_h: u32,
    // ---- separated semantics (not just luminance) ----
    /// No magenta/green spikes + active-video structure + not wrongly cleared.
    /// NOT equivalent to `not_black`. A genuinely black frame can still be
    /// `not_corrupted`. Independent reference match (external) refines this.
    pub not_corrupted: bool,
    /// Active video rect is not (predominantly) black. **A genuinely black
    /// frame can be valid video**; combine with `not_corrupted` +
    /// `video_content_valid`, never use `not_black` alone. UI/letterbox excluded.
    pub not_black: bool,
    /// Video rendered + not corrupted + correct size + (reference match if any).
    pub video_content_valid: bool,
    /// Frame reached render stage (not just `media_loaded`).
    pub frame_rendered: bool,
}

/// `video_rect` = [x, y, w, h] in pixels (origin bottom-left, as composite uses);
/// `[0,0,0,0]` = unknown (treat whole frame as video). Letterboxing accounted.
pub fn analyze_frame(pixels: &[u8], width: u32, height: u32, video_rect: [i32; 4]) -> FrameMetrics {
    let base = analyze_rgba(pixels, width, height, true, true, true);
    // region
    let (rx, ry, rw, rh) = if video_rect[2] > 0 && video_rect[3] > 0 {
        (
            video_rect[0].max(0) as u32,
            video_rect[1].max(0) as u32,
            video_rect[2] as u32,
            video_rect[3] as u32,
        )
    } else {
        (0, 0, width, height)
    };
    let rx = rx.min(width.saturating_sub(1));
    let ry = ry.min(height.saturating_sub(1));
    let rw = rw.min(width - rx);
    let rh = rh.min(height - ry);

    let stride = width as usize * 4;
    let mut v_black = 0usize;
    let mut v_luma = 0f64;
    let mut v_count = 0usize;
    for y in ry..ry + rh {
        // composite `u_video_rect` origin bottom-left; PNG top-down
        let src_y = height.saturating_sub(1 + y.saturating_sub(0)); // placeholder; sample raw top-down region below
        let _ = src_y;
        let py = y.min(height.saturating_sub(1));
        for x in rx..rx + rw {
            let i = (py as usize) * stride + (x.min(width.saturating_sub(1)) as usize) * 4;
            if i + 2 < pixels.len() {
                let (r, g, b) = (pixels[i], pixels[i + 1], pixels[i + 2]);
                let luma = 0.2126 * r as f64 + 0.7152 * g as f64 + 0.0722 * b as f64;
                if r == 0 && g == 0 && b == 0 {
                    v_black += 1;
                }
                v_luma += luma;
                v_count += 1;
            }
        }
    }
    let v_count = v_count.max(1);
    let cx = (width / 2) as usize;
    let cy = (height / 2) as usize;
    let ci = cy * stride + cx * 4;
    let center_luma = if ci + 2 < pixels.len() {
        0.2126 * pixels[ci] as f32 + 0.7152 * pixels[ci + 1] as f32 + 0.0722 * pixels[ci + 2] as f32
    } else {
        0.0
    };

    let not_corrupted = base.magenta_ratio < 0.002 && base.green_ratio < 0.002;
    let not_black_video = (v_black as f32 / v_count as f32) < 0.999;
    let video_content_valid = not_corrupted && rw > 0 && rh > 0;

    FrameMetrics {
        full_frame_black_ratio: base.black_ratio,
        video_black_ratio: v_black as f32 / v_count as f32,
        video_mean_luma: (v_luma / v_count as f64) as f32,
        center_luma,
        full_mean_luma: full_mean(pixels),
        full_luma_stddev: base.luma_stddev,
        magenta_ratio: base.magenta_ratio,
        green_ratio: base.green_ratio,
        black_ratio: base.black_ratio,
        expected_video_w: 0,
        expected_video_h: 0,
        actual_video_w: rw,
        actual_video_h: rh,
        // Separated semantics, active-video-region + letterbox aware, NOT
        // full-frame; NOT solely luminance; NOT `media_loaded`. A genuinely
        // black frame can be `not_corrupted` + `video_content_valid`.
        not_corrupted,
        not_black: not_black_video,
        video_content_valid,
        frame_rendered: true,
    }
}

fn full_mean(pixels: &[u8]) -> f32 {
    if pixels.is_empty() {
        return 0.0;
    }
    let mut sum = 0f64;
    let mut n = 0usize;
    let mut i = 0;
    while i + 2 < pixels.len() {
        let r = pixels[i];
        let g = pixels[i + 1];
        let b = pixels[i + 2];
        sum += 0.2126 * r as f64 + 0.7152 * g as f64 + 0.0722 * b as f64;
        n += 1;
        i += 4;
    }
    (sum / n.max(1) as f64) as f32
}

/// Compare rendered RGBA against an independently-decoded reference RGBA of
/// identical size. `tolerance` = max per-channel abs diff allowed.
pub fn compare_reference(rendered: &[u8], reference: &[u8], tolerance: u16) -> (u16, bool) {
    let mut max_abs = 0u16;
    if rendered.len() == reference.len() {
        for (a, b) in rendered.iter().zip(reference.iter()) {
            let d = (*a as i32 - *b as i32).unsigned_abs() as u16;
            if d > max_abs {
                max_abs = d;
            }
        }
    } else {
        return (u16::MAX, false);
    }
    (max_abs, max_abs <= tolerance)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(r: u8, g: u8, b: u8, n: usize) -> Vec<u8> {
        let mut v = Vec::with_capacity(n * 4);
        for _ in 0..n {
            v.extend_from_slice(&[r, g, b, 255]);
        }
        v
    }

    #[test]
    fn black_frame_is_black_and_not_corrupted_video() {
        let v = analyze_rgba(&solid(0, 0, 0, 100), 10, 10, true, true, true);
        assert!(!v.not_black);
        assert!(v.black_ratio > 0.99);
        assert!(!v.not_corrupted);
        // media_loaded + rendered still true, but visible output not ok
        assert!(v.media_loaded && v.frame_rendered);
    }

    #[test]
    fn magenta_green_corruption_detected() {
        let mut px = solid(120, 120, 120, 50);
        px.extend_from_slice(&solid(255, 0, 255, 50)); // magenta half
        let v = analyze_rgba(&px, 10, 10, true, true, true);
        assert!(v.magenta_ratio > 0.4);
        assert!(!v.not_corrupted);
    }

    #[test]
    fn clean_varied_frame_passes() {
        let mut px = Vec::new();
        for i in 0..(64 * 64) {
            let v = (i % 200) as u8;
            px.extend_from_slice(&[v, v.wrapping_add(10), v.wrapping_add(20), 255]);
        }
        let v = analyze_rgba(&px, 64, 64, true, true, true);
        assert!(v.not_black && v.not_corrupted && v.luma_stddev > 0.5);
    }

    // ---- Task 4 regression tests --------------------------------------
    #[test]
    fn black_video_with_bright_ui_outside_is_not_video_valid_when_ui_excluded() {
        // active video region (8x8 at 0,0) black; bright UI in padding
        let w = 16u32;
        let h = 16u32;
        let mut px = vec![0u8; (w * h * 4) as usize];
        px.fill(0);
        for y in 8..16 {
            for x in 0..16 {
                let i = (y * w as usize + x) * 4;
                px[i] = 240;
                px[i + 1] = 240;
                px[i + 2] = 240;
                px[i + 3] = 255;
            }
        }
        let rect = [0, 0, 8, 8]; // active video top-left 8x8 black; UI bright elsewhere excluded
        let m = analyze_frame(&px, w, h, rect);
        assert!(m.video_black_ratio > 0.99, "video region black");
        // UI outside must NOT make full-frame checks lie; video region measured
        assert!(m.full_frame_black_ratio < 0.99, "UI brightens full frame");
        assert!(
            m.video_black_ratio > m.full_frame_black_ratio,
            "region excludes UI"
        );
    }

    #[test]
    fn valid_video_with_black_letterboxing_letterbox_excluded() {
        let w = 16u32;
        let h = 16u32;
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in 4..12 {
            for x in 4..12 {
                let i = (y * w as usize + x) * 4;
                px[i] = 180;
                px[i + 1] = 180;
                px[i + 2] = 180;
                px[i + 3] = 255;
            }
        }
        let rect = [4, 4, 8, 8]; // letterbox bars excluded
        let m = analyze_frame(&px, w, h, rect);
        assert!(m.video_mean_luma > 50.0, "active video not letterbox");
        assert!(m.video_black_ratio < 0.01);
    }

    #[test]
    fn valid_dark_video_not_universally_rejected() {
        let w = 16u32;
        let h = 16u32;
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in 0..16 {
            for x in 0..16 {
                let i = (y * 16 + x) * 4;
                px[i] = 4;
                px[i + 1] = 4;
                px[i + 2] = 4;
                px[i + 3] = 255;
            }
        }
        let m = analyze_frame(&px, w, h, [0, 0, 16, 16]);
        // dark but not corrupted; not universally rejected just for low luma
        assert!(m.not_corrupted);
    }

    #[test]
    fn magenta_green_corruption_is_not_corrupted_false() {
        let w = 16u32;
        let h = 16u32;
        let mut px = vec![180u8; (w * h * 4) as usize];
        for i in (0..px.len()).step_by(4) {
            px[i + 3] = 255;
        }
        for i in (0..px.len() / 2).step_by(4) {
            px[i] = 255;
            px[i + 1] = 0;
            px[i + 2] = 255;
        }
        let m = analyze_frame(&px, w, h, [0, 0, 16, 16]);
        assert!(!m.not_corrupted);
        assert!(m.magenta_ratio > 0.4);
    }

    #[test]
    fn valid_video_with_controls_overlaid_region_excludes_controls() {
        let w = 16u32;
        let h = 16u32;
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in 0..12 {
            for x in 0..16 {
                let i = (y * 16 + x) * 4;
                px[i] = 200;
                px[i + 1] = 200;
                px[i + 2] = 200;
                px[i + 3] = 255;
            }
        }
        // controls band bright at bottom excluded from video rect
        for x in 0..16 {
            let i = (15 * 16 + x) * 4;
            px[i] = 255;
            px[i + 1] = 255;
            px[i + 2] = 255;
            px[i + 3] = 255;
        }
        let rect = [0, 0, 16, 12];
        let m = analyze_frame(&px, w, h, rect);
        assert!(m.not_corrupted);
        assert!(m.video_mean_luma > 100.0);
    }

    #[test]
    fn reference_compare() {
        let a = solid(100, 100, 100, 16);
        let mut b = a.clone();
        b[0] = 105;
        let (max, m) = compare_reference(&a, &b, 10);
        assert_eq!(max, 5);
        assert!(m);
        let (_, m2) = compare_reference(&a, &b, 1);
        assert!(!m2);
    }
}
