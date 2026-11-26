//! Core pre-baking image pipeline: decode -> downscale -> OKLCH -> StackBlur -> scrim -> encode.

use std::fs;
use std::path::{Path, PathBuf};

use fast_image_resize::images::Image as FirImage;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use fastblur::gaussian_blur;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::webp::WebPEncoder;
use image::{ExtendedColorType, ImageEncoder};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

use crate::oklch::extract_palette;

/// Default blur radius (`0` preserves crisp original wallpaper detail until user adjusts slider).
pub const DEFAULT_BLUR_RADIUS: u32 = 0;
/// Blur radius threshold (`<= 4` preserves sharp 4K resolution up to `3840x2160` and skips StackBlur).
pub const SHARP_BLUR_THRESHOLD: u32 = 4;
/// Dark mode scrim opacity (`0.32` = 32% dark veil, keeping 68% artwork brightness).
pub const DARK_SCRIM_OPACITY: f32 = 0.32;
/// Maximum pre-baked width after Downscale-Before-Blur (`blur_radius > 4`).
pub const MAX_PREBAKE_WIDTH: u32 = 1280;
/// Maximum pre-baked height after Downscale-Before-Blur (`blur_radius > 4`).
pub const MAX_PREBAKE_HEIGHT: u32 = 720;
/// Maximum pre-baked width when `blur_radius <= 4` (sharp 4K mode).
pub const MAX_SHARP_WIDTH: u32 = 3840;
/// Maximum pre-baked height when `blur_radius <= 4` (sharp 4K mode).
pub const MAX_SHARP_HEIGHT: u32 = 2160;

/// Lighting scrim mode pre-baked directly into the cached wallpaper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LightingMode {
    #[default]
    Dark,
    Frosted,
    Light,
}

impl LightingMode {
    /// Canonical lowercase mode identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Frosted => "frosted",
            Self::Light => "light",
        }
    }
}

/// Request parameters for image pre-baking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageProcessRequest {
    pub image_path: PathBuf,
    pub mode: LightingMode,
    pub blur_radius: u32,
    pub is_preview: bool,
}

/// Output asset produced by `image-engine`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessedThemeAsset {
    pub cached_image_path: PathBuf,
    pub accent_hex: String,
    pub surface_tint_rgba: String,
    pub text_primary: String,
    pub text_muted: String,
    pub mode: LightingMode,
    #[serde(default)]
    pub cache_hit: bool,
}

/// Errors returned by `image-engine`.
#[derive(Debug, Error)]
pub enum ImageEngineError {
    #[error("unable to locate user home directory for ~/.agent-theme")]
    HomeDirectoryNotFound,
    #[error("failed to read source image '{path}': {source}")]
    ReadImage {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to decode image '{path}': {reason}")]
    DecodeImage { path: PathBuf, reason: String },
    #[error("image '{path}' has invalid zero dimensions")]
    ZeroDimensions { path: PathBuf },
    #[error("failed to resize image: {0}")]
    Resize(String),
    #[error("failed to encode cached image '{path}': {reason}")]
    EncodeImage { path: PathBuf, reason: String },
    #[error("cache I/O error at '{path}': {source}")]
    CacheIo {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Returns `~/.agent-theme` using standard environment variables (`USERPROFILE` / `HOME`).
pub fn default_app_data_dir() -> Result<PathBuf, ImageEngineError> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .filter(|s| !s.is_empty())
        .ok_or(ImageEngineError::HomeDirectoryNotFound)?;
    Ok(PathBuf::from(home).join(".agent-theme"))
}

/// Returns `~/.agent-theme/cache`.
pub fn default_cache_dir() -> Result<PathBuf, ImageEngineError> {
    Ok(default_app_data_dir()?.join("cache"))
}

/// Computes the deterministic `blake3` cache key over raw bytes, lighting mode, blur radius, and preview flag.
#[must_use]
pub fn compute_cache_key(
    raw_bytes: &[u8],
    mode: LightingMode,
    blur_radius: u32,
    is_preview: bool,
) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"ats-scrim-v4-4k-adaptive");
    hasher.update(raw_bytes);
    hasher.update(mode.as_str().as_bytes());
    hasher.update(&blur_radius.to_le_bytes());
    hasher.update(&[u8::from(is_preview)]);
    hasher.finalize().to_hex().to_string()
}

/// Computes sharp-mode target dimensions bounded by 4K (`3840x2160`) while preserving native resolution and aspect ratio.
#[must_use]
pub fn compute_sharp_dimensions(src_w: u32, src_h: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 {
        return (0, 0);
    }
    if src_w <= MAX_SHARP_WIDTH && src_h <= MAX_SHARP_HEIGHT {
        return (src_w, src_h);
    }
    let scale_w = f64::from(MAX_SHARP_WIDTH) / f64::from(src_w);
    let scale_h = f64::from(MAX_SHARP_HEIGHT) / f64::from(src_h);
    let scale = scale_w.min(scale_h);

    let dst_w = ((f64::from(src_w) * scale).round() as u32).clamp(1, MAX_SHARP_WIDTH);
    let dst_h = ((f64::from(src_h) * scale).round() as u32).clamp(1, MAX_SHARP_HEIGHT);
    (dst_w, dst_h)
}

/// Computes Downscale-Before-Blur target dimensions bounded by `1280x720` while preserving aspect ratio.
#[must_use]
pub fn compute_target_dimensions(src_w: u32, src_h: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 {
        return (0, 0);
    }
    if src_w <= MAX_PREBAKE_WIDTH && src_h <= MAX_PREBAKE_HEIGHT {
        return (src_w, src_h);
    }
    let scale_w = f64::from(MAX_PREBAKE_WIDTH) / f64::from(src_w);
    let scale_h = f64::from(MAX_PREBAKE_HEIGHT) / f64::from(src_h);
    let scale = scale_w.min(scale_h);

    let dst_w = ((f64::from(src_w) * scale).round() as u32).clamp(1, MAX_PREBAKE_WIDTH);
    let dst_h = ((f64::from(src_h) * scale).round() as u32).clamp(1, MAX_PREBAKE_HEIGHT);
    (dst_w, dst_h)
}

/// Processes an image using the default `~/.agent-theme/cache` directory.
pub fn process_image(
    request: &ImageProcessRequest,
) -> Result<ProcessedThemeAsset, ImageEngineError> {
    let cache_dir = default_cache_dir()?;
    process_image_with_cache_dir(request, &cache_dir)
}

/// Processes an image and stores/reads pre-baked assets from `cache_dir`.
pub fn process_image_with_cache_dir(
    request: &ImageProcessRequest,
    cache_dir: &Path,
) -> Result<ProcessedThemeAsset, ImageEngineError> {
    let blur_radius = request.blur_radius.min(100);
    let raw_bytes =
        fs::read(&request.image_path).map_err(|source| ImageEngineError::ReadImage {
            path: request.image_path.clone(),
            source,
        })?;

    let key = compute_cache_key(&raw_bytes, request.mode, blur_radius, request.is_preview);
    let ext = if request.is_preview { "jpg" } else { "webp" };
    let cached_image_path = cache_dir.join(format!("{key}.{ext}"));
    let cached_meta_path = cache_dir.join(format!("{key}.json"));

    // Fast path: 0ms cache hit when both pre-baked image and sidecar metadata exist.
    if cached_image_path.is_file() && cached_meta_path.is_file() {
        if let Ok(meta_bytes) = fs::read(&cached_meta_path) {
            if let Ok(mut asset) = serde_json::from_slice::<ProcessedThemeAsset>(&meta_bytes) {
                asset.cached_image_path = cached_image_path;
                asset.cache_hit = true;
                return Ok(asset);
            }
        }
    }

    fs::create_dir_all(cache_dir).map_err(|source| ImageEngineError::CacheIo {
        path: cache_dir.to_path_buf(),
        source,
    })?;

    let (src_w, src_h, src_rgba) = decode_to_rgba8(&raw_bytes, &request.image_path)?;
    // Drop raw file bytes immediately after decoding so peak RAM stays minimal.
    drop(raw_bytes);
    if src_w == 0 || src_h == 0 {
        return Err(ImageEngineError::ZeroDimensions {
            path: request.image_path.clone(),
        });
    }

    let is_sharp_mode = blur_radius <= SHARP_BLUR_THRESHOLD && !request.is_preview;
    let (dst_w, dst_h) = if is_sharp_mode {
        compute_sharp_dimensions(src_w, src_h)
    } else {
        compute_target_dimensions(src_w, src_h)
    };
    let downscaled_rgba = if dst_w == src_w && dst_h == src_h {
        src_rgba
    } else {
        downscale_rgba8(src_w, src_h, src_rgba, dst_w, dst_h)?
    };
    let mut downscaled = rgba_to_rgb(&downscaled_rgba);
    drop(downscaled_rgba);

    // Extract OKLCH palette before applying dark/light scrims so colors reflect the artwork.
    let palette = extract_palette(&downscaled, request.mode);

    // Apply O(1) StackBlur only when blur_radius > SHARP_BLUR_THRESHOLD (4).
    if blur_radius > SHARP_BLUR_THRESHOLD {
        let ratio = (dst_w as f32 / src_w.max(1) as f32).clamp(0.25, 1.0);
        let scaled_radius = (blur_radius as f32) * ratio;
        apply_stack_blur(
            &mut downscaled,
            dst_w as usize,
            dst_h as usize,
            scaled_radius,
        );
    }

    // Pre-bake lighting scrim directly into the image pixels.
    apply_lighting_scrim(&mut downscaled, request.mode);

    // Encode to fast preview JPEG or lossless WebP preset, then immediately free pixel buffer.
    encode_cached_image(
        &downscaled,
        dst_w,
        dst_h,
        request.is_preview,
        &cached_image_path,
    )?;
    drop(downscaled);

    let asset = ProcessedThemeAsset {
        cached_image_path,
        accent_hex: palette.accent_hex,
        surface_tint_rgba: palette.surface_tint_rgba,
        text_primary: palette.text_primary,
        text_muted: palette.text_muted,
        mode: request.mode,
        cache_hit: false,
    };

    if let Ok(meta_json) = serde_json::to_vec(&asset) {
        let _ = fs::write(&cached_meta_path, meta_json);
    }

    Ok(asset)
}

fn decode_to_rgba8(raw_bytes: &[u8], path: &Path) -> Result<(u32, u32, Vec<u8>), ImageEngineError> {
    if raw_bytes.starts_with(&[0xFF, 0xD8]) {
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(raw_bytes), options);
        if let Ok(pixels) = decoder.decode() {
            if let Some(info) = decoder.info() {
                let w = u32::from(info.width);
                let h = u32::from(info.height);
                if pixels.len() == (w as usize) * (h as usize) * 4 {
                    return Ok((w, h, pixels));
                }
            }
        }
    }

    let dyn_img =
        image::load_from_memory(raw_bytes).map_err(|e| ImageEngineError::DecodeImage {
            path: path.to_path_buf(),
            reason: e.to_string(),
        })?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok((w, h, rgba.into_raw()))
}

fn downscale_rgba8(
    src_w: u32,
    src_h: u32,
    src_rgba: Vec<u8>,
    dst_w: u32,
    dst_h: u32,
) -> Result<Vec<u8>, ImageEngineError> {
    let src_image = FirImage::from_vec_u8(src_w, src_h, src_rgba, PixelType::U8x4)
        .map_err(|e| ImageEngineError::Resize(e.to_string()))?;
    let mut dst_image = FirImage::new(dst_w, dst_h, PixelType::U8x4);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Box));
    let mut resizer = Resizer::new();
    resizer
        .resize(&src_image, &mut dst_image, Some(&options))
        .map_err(|e| ImageEngineError::Resize(e.to_string()))?;
    Ok(dst_image.into_vec())
}

fn rgba_to_rgb(rgba: &[u8]) -> Vec<u8> {
    let (chunks, _) = rgba.as_chunks::<4>();
    let mut rgb = Vec::with_capacity(chunks.len() * 3);
    for px in chunks {
        rgb.push(px[0]);
        rgb.push(px[1]);
        rgb.push(px[2]);
    }
    rgb
}

fn apply_stack_blur(rgb_bytes: &mut [u8], width: usize, height: usize, radius: f32) {
    let mut pixels = rgb_bytes.as_chunks::<3>().0.to_vec();
    gaussian_blur(&mut pixels, width, height, radius);
    rgb_bytes.as_chunks_mut::<3>().0.copy_from_slice(&pixels);
}

fn build_scrim_luts(veil: [u8; 3], alpha: f32) -> ([u8; 256], [u8; 256], [u8; 256]) {
    let inv = 1.0 - alpha;
    let vr = f32::from(veil[0]) * alpha;
    let vg = f32::from(veil[1]) * alpha;
    let vb = f32::from(veil[2]) * alpha;
    let lut_r = std::array::from_fn(|i| ((i as f32) * inv + vr).round().clamp(0.0, 255.0) as u8);
    let lut_g = std::array::from_fn(|i| ((i as f32) * inv + vg).round().clamp(0.0, 255.0) as u8);
    let lut_b = std::array::from_fn(|i| ((i as f32) * inv + vb).round().clamp(0.0, 255.0) as u8);
    (lut_r, lut_g, lut_b)
}

fn apply_lighting_scrim(rgb_bytes: &mut [u8], mode: LightingMode) {
    let (pixels, _) = rgb_bytes.as_chunks_mut::<3>();
    match mode {
        LightingMode::Dark => {
            // Light 0.32 (32%) dark scrim -> keep 68% brightness (174/256) with subtle 6% desaturation (15/256).
            for px in pixels {
                let r = i32::from(px[0]);
                let g = i32::from(px[1]);
                let b = i32::from(px[2]);
                let luma = (54 * r + 183 * g + 19 * b) >> 8;
                let dr = r + (((luma - r) * 15) >> 8);
                let dg = g + (((luma - g) * 15) >> 8);
                let db = b + (((luma - b) * 15) >> 8);
                px[0] = ((dr * 174) >> 8).clamp(0, 255) as u8;
                px[1] = ((dg * 174) >> 8).clamp(0, 255) as u8;
                px[2] = ((db * 174) >> 8).clamp(0, 255) as u8;
            }
        }
        LightingMode::Frosted => {
            // Neutral veil #1e2432 at 24% opacity keeping Frosted slightly brighter than Dark (0.32) while vibrant.
            let (lut_r, lut_g, lut_b) = build_scrim_luts([30, 36, 50], 0.24);
            for px in pixels {
                px[0] = lut_r[usize::from(px[0])];
                px[1] = lut_g[usize::from(px[1])];
                px[2] = lut_b[usize::from(px[2])];
            }
        }
        LightingMode::Light => {
            // Soft white scrim #f8fafc at 80% opacity (within 75-85%).
            let (lut_r, lut_g, lut_b) = build_scrim_luts([248, 250, 252], 0.80);
            for px in pixels {
                px[0] = lut_r[usize::from(px[0])];
                px[1] = lut_g[usize::from(px[1])];
                px[2] = lut_b[usize::from(px[2])];
            }
        }
    }
}

fn encode_cached_image(
    rgb_bytes: &[u8],
    width: u32,
    height: u32,
    is_preview: bool,
    output_path: &Path,
) -> Result<(), ImageEngineError> {
    let mut encoded = Vec::with_capacity(128 * 1024);

    if is_preview {
        let mut encoder = JpegEncoder::new_with_quality(&mut encoded, 90);
        encoder
            .encode(rgb_bytes, width, height, ExtendedColorType::Rgb8)
            .map_err(|e| ImageEngineError::EncodeImage {
                path: output_path.to_path_buf(),
                reason: e.to_string(),
            })?;
    } else {
        let encoder = WebPEncoder::new_lossless(&mut encoded);
        encoder
            .write_image(rgb_bytes, width, height, ExtendedColorType::Rgb8)
            .map_err(|e| ImageEngineError::EncodeImage {
                path: output_path.to_path_buf(),
                reason: e.to_string(),
            })?;
    }

    fs::write(output_path, &encoded).map_err(|source| ImageEngineError::CacheIo {
        path: output_path.to_path_buf(),
        source,
    })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oklch::{oklab_to_srgb, srgb_to_oklab};
    use image::{ImageBuffer, Rgb};
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "ats_img_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_synthetic_png(path: &Path, width: u32, height: u32) {
        let img = ImageBuffer::from_fn(width, height, |x, y| {
            let r = ((x * 255) / width.max(1)) as u8;
            let g = ((y * 255) / height.max(1)) as u8;
            let b = 180u8;
            Rgb([r, g, b])
        });
        img.save(path).unwrap();
    }

    #[test]
    fn downscale_before_blur_bounds_1080p_and_4k() {
        assert_eq!(compute_target_dimensions(1920, 1080), (1280, 720));
        assert_eq!(compute_target_dimensions(3840, 2160), (1280, 720));
        assert_eq!(compute_target_dimensions(7680, 4320), (1280, 720));
        assert_eq!(compute_target_dimensions(800, 600), (800, 600));
        assert_eq!(compute_target_dimensions(640, 480), (640, 480));
        assert_eq!(compute_sharp_dimensions(3840, 2160), (3840, 2160));
        assert_eq!(compute_sharp_dimensions(7680, 4320), (3840, 2160));
    }

    #[test]
    fn oklch_round_trip_preserves_srgb_colors() {
        for sample in [
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [18, 22, 34],
            [240, 244, 248],
            [130, 90, 210],
        ] {
            let round = oklab_to_srgb(srgb_to_oklab(sample));
            for i in 0..3 {
                assert!(
                    sample[i].abs_diff(round[i]) <= 2,
                    "channel {i} mismatch for {sample:?}: got {round:?}"
                );
            }
        }
    }

    #[test]
    fn cache_key_varies_by_mode_blur_and_preview() {
        let bytes = b"sample-image-bytes";
        let k1 = compute_cache_key(bytes, LightingMode::Dark, 24, true);
        let k2 = compute_cache_key(bytes, LightingMode::Frosted, 24, true);
        let k3 = compute_cache_key(bytes, LightingMode::Dark, 25, true);
        let k4 = compute_cache_key(bytes, LightingMode::Dark, 24, false);
        assert_eq!(k1.len(), 64);
        assert_ne!(k1, k2);
        assert_ne!(k1, k3);
        assert_ne!(k1, k4);
    }

    #[test]
    fn blake3_cache_hit_skips_reencoding_and_preserves_file() {
        let dir = temp_dir("cache_hit");
        let cache_dir = dir.join("cache");
        let src_path = dir.join("wall.png");
        write_synthetic_png(&src_path, 1920, 1080);

        let req = ImageProcessRequest {
            image_path: src_path.clone(),
            mode: LightingMode::Dark,
            blur_radius: 24,
            is_preview: true,
        };

        let first = process_image_with_cache_dir(&req, &cache_dir).unwrap();
        assert!(!first.cache_hit);
        assert!(first.cached_image_path.is_file());
        assert_eq!(
            first.cached_image_path.extension().and_then(|e| e.to_str()),
            Some("jpg")
        );
        assert!(first.accent_hex.starts_with('#'));
        assert_eq!(first.accent_hex.len(), 7);
        assert!(first.surface_tint_rgba.starts_with("rgba("));

        let decoded = image::open(&first.cached_image_path).unwrap();
        assert_eq!(decoded.width(), 1280);
        assert_eq!(decoded.height(), 720);

        let first_bytes = fs::read(&first.cached_image_path).unwrap();
        let start = Instant::now();
        let second = process_image_with_cache_dir(&req, &cache_dir).unwrap();
        let hit_elapsed = start.elapsed();

        assert!(second.cache_hit);
        assert_eq!(first.cached_image_path, second.cached_image_path);
        assert_eq!(first.accent_hex, second.accent_hex);
        assert_eq!(first_bytes, fs::read(&second.cached_image_path).unwrap());
        assert!(hit_elapsed.as_millis() < 20);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preset_webp_and_scrim_luminance_ordering() {
        let dir = temp_dir("scrim_modes");
        let cache_dir = dir.join("cache");
        let src_path = dir.join("wall.png");
        write_synthetic_png(&src_path, 1280, 720);

        let mut avg_luma = Vec::new();
        for mode in [
            LightingMode::Dark,
            LightingMode::Frosted,
            LightingMode::Light,
        ] {
            let req = ImageProcessRequest {
                image_path: src_path.clone(),
                mode,
                blur_radius: 16,
                is_preview: false,
            };
            let asset = process_image_with_cache_dir(&req, &cache_dir).unwrap();
            assert_eq!(
                asset.cached_image_path.extension().and_then(|e| e.to_str()),
                Some("webp")
            );
            let img = image::open(&asset.cached_image_path).unwrap().to_rgb8();
            let total: u64 = img
                .pixels()
                .map(|p| u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]))
                .sum();
            let mean = total as f64 / (img.pixels().len() as f64 * 3.0);
            avg_luma.push(mean);
        }

        assert!(
            avg_luma[0] < avg_luma[1] && avg_luma[1] < avg_luma[2],
            "expected Dark < Frosted < Light luminance, got {avg_luma:?}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preview_1080p_jpeg_pipeline_timing() {
        let dir = temp_dir("jpeg_timing");
        let cache_dir = dir.join("cache");
        let src_path = dir.join("wall_1080p.jpg");

        let img = ImageBuffer::from_fn(1920, 1080, |x, y| {
            let r = ((x * 255) / 1920) as u8;
            let g = ((y * 255) / 1080) as u8;
            let b = (((x + y) * 255) / 3000) as u8;
            Rgb([r, g, b])
        });
        img.save(&src_path).unwrap();

        // Stage-by-stage timing breakdown (in-memory CPU pipeline + disk I/O).
        let t0 = Instant::now();
        let raw_bytes = fs::read(&src_path).unwrap();
        let t_read = t0.elapsed();

        let t1 = Instant::now();
        let _key = compute_cache_key(&raw_bytes, LightingMode::Dark, 24, true);
        let t_blake3 = t1.elapsed();

        let t2 = Instant::now();
        let (src_w, src_h, src_rgba) = decode_to_rgba8(&raw_bytes, &src_path).unwrap();
        let t_decode = t2.elapsed();

        let t3 = Instant::now();
        let (dst_w, dst_h) = compute_target_dimensions(src_w, src_h);
        let downscaled_rgba = downscale_rgba8(src_w, src_h, src_rgba, dst_w, dst_h).unwrap();
        let mut downscaled = rgba_to_rgb(&downscaled_rgba);
        let t_downscale = t3.elapsed();

        let t4 = Instant::now();
        let _palette = extract_palette(&downscaled, LightingMode::Dark);
        let t_oklch = t4.elapsed();

        let t5 = Instant::now();
        let scaled_radius = 24.0 * (dst_w as f32 / src_w.max(1) as f32).clamp(0.25, 1.0);
        apply_stack_blur(
            &mut downscaled,
            dst_w as usize,
            dst_h as usize,
            scaled_radius,
        );
        let t_blur = t5.elapsed();

        let t6 = Instant::now();
        apply_lighting_scrim(&mut downscaled, LightingMode::Dark);
        let t_scrim = t6.elapsed();

        let t7 = Instant::now();
        let mut jpeg_buf = Vec::with_capacity(64 * 1024);
        let mut encoder = JpegEncoder::new_with_quality(&mut jpeg_buf, 82);
        encoder
            .encode(&downscaled, dst_w, dst_h, ExtendedColorType::Rgb8)
            .unwrap();
        let t_jpeg_encode = t7.elapsed();

        let t8 = Instant::now();
        let bench_out = dir.join("bench_preview.jpg");
        fs::write(&bench_out, &jpeg_buf).unwrap();
        let t_disk_write = t8.elapsed();

        let total_cpu_ms = (t_decode + t_downscale + t_oklch + t_blur + t_scrim + t_jpeg_encode)
            .as_secs_f64()
            * 1000.0;

        let req = ImageProcessRequest {
            image_path: src_path,
            mode: LightingMode::Dark,
            blur_radius: 24,
            is_preview: true,
        };

        let start = Instant::now();
        let asset = process_image_with_cache_dir(&req, &cache_dir).unwrap();
        let cold_elapsed = start.elapsed();

        let hit_start = Instant::now();
        let hit_asset = process_image_with_cache_dir(&req, &cache_dir).unwrap();
        let hit_elapsed = hit_start.elapsed();

        eprintln!(
            "[image-engine timing] 1920x1080 JPEG: read={:.2}ms blake3={:.2}ms decode={:.2}ms downscale={:.2}ms oklch={:.2}ms blur={:.2}ms scrim={:.2}ms jpeg_encode={:.2}ms disk_write={:.2}ms total_cpu={:.2}ms | full_cold={:.2}ms cache_hit={:.2}ms",
            t_read.as_secs_f64() * 1000.0,
            t_blake3.as_secs_f64() * 1000.0,
            t_decode.as_secs_f64() * 1000.0,
            t_downscale.as_secs_f64() * 1000.0,
            t_oklch.as_secs_f64() * 1000.0,
            t_blur.as_secs_f64() * 1000.0,
            t_scrim.as_secs_f64() * 1000.0,
            t_jpeg_encode.as_secs_f64() * 1000.0,
            t_disk_write.as_secs_f64() * 1000.0,
            total_cpu_ms,
            cold_elapsed.as_secs_f64() * 1000.0,
            hit_elapsed.as_secs_f64() * 1000.0
        );

        assert!(!asset.cache_hit);
        assert!(hit_asset.cache_hit);
        assert!(hit_elapsed.as_millis() < 25);
        #[cfg(not(debug_assertions))]
        assert!(
            total_cpu_ms < 30.0,
            "expected < 30ms release CPU processing time, got {:.2}ms",
            total_cpu_ms
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
