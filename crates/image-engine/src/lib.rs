//! High-speed pre-baking image engine for AgentTheme Studio.
//!
//! Performs `blake3` 0ms cache lookup, Downscale-Before-Blur (`fast_image_resize`),
//! OKLCH palette extraction, O(1) StackBlur (`fastblur`), lighting scrim pre-baking,
//! and fast preview JPEG / lossless WebP encoding.

pub mod oklch;
pub mod pipeline;

pub use pipeline::{
    compute_cache_key, compute_target_dimensions, default_app_data_dir, default_cache_dir,
    process_image, process_image_with_cache_dir, ImageEngineError, ImageProcessRequest,
    LightingMode, ProcessedThemeAsset, DARK_SCRIM_OPACITY, DEFAULT_BLUR_RADIUS, MAX_PREBAKE_HEIGHT,
    MAX_PREBAKE_WIDTH,
};
