//! OKLCH color space conversions and deterministic K-Means palette extraction.

use crate::pipeline::LightingMode;

/// Color represented in OKLab perceptual space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklab {
    pub l: f32,
    pub a: f32,
    pub b: f32,
}

/// Color represented in OKLCH cylindrical perceptual space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    pub l: f32,
    pub c: f32,
    pub h_rad: f32,
}

/// Extracted theme palette formatted for CSS consumption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedPalette {
    pub accent_hex: String,
    pub surface_tint_rgba: String,
    pub text_primary: String,
    pub text_muted: String,
}

#[inline]
fn srgb_channel_to_linear(c: u8) -> f32 {
    let x = f32::from(c) / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_channel_to_srgb(x: f32) -> u8 {
    let clamped = x.clamp(0.0, 1.0);
    let srgb = if clamped <= 0.003_130_8 {
        12.92 * clamped
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Converts 8-bit sRGB `[r, g, b]` to OKLab.
#[must_use]
pub fn srgb_to_oklab(rgb: [u8; 3]) -> Oklab {
    let r = srgb_channel_to_linear(rgb[0]);
    let g = srgb_channel_to_linear(rgb[1]);
    let b = srgb_channel_to_linear(rgb[2]);

    let l = 0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;

    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();

    Oklab {
        l: 0.210_454_26 * l_ + 0.793_617_8 * m_ - 0.004_072_047 * s_,
        a: 1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_,
        b: 0.025_904_037 * l_ + 0.782_771_77 * m_ - 0.808_675_77 * s_,
    }
}

/// Converts OKLab to 8-bit sRGB `[r, g, b]`.
#[must_use]
pub fn oklab_to_srgb(lab: Oklab) -> [u8; 3] {
    let l_ = lab.l + 0.396_337_78 * lab.a + 0.215_803_76 * lab.b;
    let m_ = lab.l - 0.105_561_346 * lab.a - 0.063_854_17 * lab.b;
    let s_ = lab.l - 0.089_484_18 * lab.a - 1.291_485_5 * lab.b;

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    let r = 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s;
    let g = -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s;
    let b = -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s;

    [
        linear_channel_to_srgb(r),
        linear_channel_to_srgb(g),
        linear_channel_to_srgb(b),
    ]
}

/// Converts OKLab to OKLCH.
#[must_use]
pub fn oklab_to_oklch(lab: Oklab) -> Oklch {
    let c = (lab.a * lab.a + lab.b * lab.b).sqrt();
    let h_rad = lab.b.atan2(lab.a);
    Oklch { l: lab.l, c, h_rad }
}

/// Converts OKLCH to OKLab.
#[must_use]
pub fn oklch_to_oklab(lch: Oklch) -> Oklab {
    Oklab {
        l: lch.l,
        a: lch.c * lch.h_rad.cos(),
        b: lch.c * lch.h_rad.sin(),
    }
}

/// Formats `[r, g, b]` as lowercase `#rrggbb`.
#[must_use]
pub fn format_hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// Formats `[r, g, b]` and alpha as CSS `rgba(r, g, b, a)`.
#[must_use]
pub fn format_rgba(rgb: [u8; 3], alpha: f32) -> String {
    format!("rgba({}, {}, {}, {:.2})", rgb[0], rgb[1], rgb[2], alpha)
}

/// Extracts an accent color, surface tint, and foreground colors from an RGB8 buffer.
#[must_use]
pub fn extract_palette(rgb_pixels: &[u8], mode: LightingMode) -> ExtractedPalette {
    let total_pixels = rgb_pixels.len() / 3;
    if total_pixels == 0 {
        return default_palette(mode);
    }

    let max_samples = 1500usize;
    let step = (total_pixels / max_samples).max(1);
    let mut samples = Vec::with_capacity(max_samples.min(total_pixels));

    for idx in (0..total_pixels).step_by(step) {
        let off = idx * 3;
        let rgb = [rgb_pixels[off], rgb_pixels[off + 1], rgb_pixels[off + 2]];
        samples.push(srgb_to_oklab(rgb));
    }

    if samples.is_empty() {
        return default_palette(mode);
    }

    const K: usize = 5;
    let k = K.min(samples.len());
    let mut centroids = Vec::with_capacity(k);
    for i in 0..k {
        let sample_idx = (i * samples.len()) / k;
        centroids.push(samples[sample_idx]);
    }

    let mut counts = vec![0usize; k];
    for _ in 0..8 {
        let mut sums = vec![
            Oklab {
                l: 0.0,
                a: 0.0,
                b: 0.0,
            };
            k
        ];
        counts.fill(0);

        for &sample in &samples {
            let mut best_idx = 0usize;
            let mut best_dist = f32::MAX;
            for (ci, &centroid) in centroids.iter().enumerate() {
                let dl = sample.l - centroid.l;
                let da = sample.a - centroid.a;
                let db = sample.b - centroid.b;
                let dist = dl * dl + da * da + db * db;
                if dist < best_dist {
                    best_dist = dist;
                    best_idx = ci;
                }
            }
            sums[best_idx].l += sample.l;
            sums[best_idx].a += sample.a;
            sums[best_idx].b += sample.b;
            counts[best_idx] += 1;
        }

        for ci in 0..k {
            if counts[ci] > 0 {
                let n = counts[ci] as f32;
                centroids[ci] = Oklab {
                    l: sums[ci].l / n,
                    a: sums[ci].a / n,
                    b: sums[ci].b / n,
                };
            }
        }
    }

    // Dominant cluster determines the surface tint hue.
    let dominant_idx = counts
        .iter()
        .enumerate()
        .max_by_key(|(_, &c)| c)
        .map_or(0, |(idx, _)| idx);
    let dominant_lch = oklab_to_oklch(centroids[dominant_idx]);

    // Vibrant cluster (chroma weighted by presence) determines the accent color.
    let mut best_accent_idx = dominant_idx;
    let mut best_accent_score = -1.0f32;
    let total_samples = samples.len() as f32;

    for (ci, &centroid) in centroids.iter().enumerate() {
        if counts[ci] == 0 {
            continue;
        }
        let lch = oklab_to_oklch(centroid);
        let weight = (counts[ci] as f32 / total_samples).sqrt();
        let lightness_balance = 1.0 - (lch.l - 0.62).abs().min(0.62);
        let score = lch.c * weight * lightness_balance;
        if score > best_accent_score {
            best_accent_score = score;
            best_accent_idx = ci;
        }
    }

    let raw_accent_lch = oklab_to_oklch(centroids[best_accent_idx]);
    let accent_lch = match mode {
        LightingMode::Dark | LightingMode::Frosted => Oklch {
            l: raw_accent_lch.l.clamp(0.62, 0.78),
            c: raw_accent_lch.c.clamp(0.08, 0.22),
            h_rad: raw_accent_lch.h_rad,
        },
        LightingMode::Light => Oklch {
            l: raw_accent_lch.l.clamp(0.42, 0.56),
            c: raw_accent_lch.c.clamp(0.10, 0.22),
            h_rad: raw_accent_lch.h_rad,
        },
    };
    let accent_rgb = oklab_to_srgb(oklch_to_oklab(accent_lch));

    let (tint_l, tint_c, tint_alpha) = match mode {
        LightingMode::Dark => (0.20, dominant_lch.c.min(0.04), 0.68),
        LightingMode::Frosted => (0.28, dominant_lch.c.min(0.04), 0.58),
        LightingMode::Light => (0.94, dominant_lch.c.min(0.03), 0.72),
    };
    let tint_rgb = oklab_to_srgb(oklch_to_oklab(Oklch {
        l: tint_l,
        c: tint_c,
        h_rad: dominant_lch.h_rad,
    }));

    let (text_primary, text_muted) = match mode {
        LightingMode::Dark | LightingMode::Frosted => ("#f3f5f9", "#b8c2d1"),
        LightingMode::Light => ("#151923", "#475266"),
    };

    ExtractedPalette {
        accent_hex: format_hex(accent_rgb),
        surface_tint_rgba: format_rgba(tint_rgb, tint_alpha),
        text_primary: text_primary.to_string(),
        text_muted: text_muted.to_string(),
    }
}

fn default_palette(mode: LightingMode) -> ExtractedPalette {
    match mode {
        LightingMode::Dark => ExtractedPalette {
            accent_hex: "#6ea8fe".to_string(),
            surface_tint_rgba: "rgba(20, 24, 34, 0.68)".to_string(),
            text_primary: "#f3f5f9".to_string(),
            text_muted: "#b8c2d1".to_string(),
        },
        LightingMode::Frosted => ExtractedPalette {
            accent_hex: "#7fb5ff".to_string(),
            surface_tint_rgba: "rgba(38, 44, 58, 0.58)".to_string(),
            text_primary: "#f3f5f9".to_string(),
            text_muted: "#b8c2d1".to_string(),
        },
        LightingMode::Light => ExtractedPalette {
            accent_hex: "#2563eb".to_string(),
            surface_tint_rgba: "rgba(241, 245, 249, 0.72)".to_string(),
            text_primary: "#151923".to_string(),
            text_muted: "#475266".to_string(),
        },
    }
}
