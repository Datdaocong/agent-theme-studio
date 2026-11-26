//! WCAG 2.1 relative luminance and AA contrast ratio enforcement.

/// Parses `#rrggbb` into `[r, g, b]`.
#[must_use]
pub fn parse_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let trimmed = hex.trim().strip_prefix('#')?;
    if trimmed.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&trimmed[0..2], 16).ok()?;
    let g = u8::from_str_radix(&trimmed[2..4], 16).ok()?;
    let b = u8::from_str_radix(&trimmed[4..6], 16).ok()?;
    Some([r, g, b])
}

#[inline]
fn linearize(channel: u8) -> f64 {
    let s = f64::from(channel) / 255.0;
    if s <= 0.03928 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// Computes WCAG 2.1 relative luminance in `[0.0, 1.0]`.
#[must_use]
pub fn relative_luminance(rgb: [u8; 3]) -> f64 {
    0.2126 * linearize(rgb[0]) + 0.7152 * linearize(rgb[1]) + 0.0722 * linearize(rgb[2])
}

/// Computes WCAG 2.1 contrast ratio in `[1.0, 21.0]`.
#[must_use]
pub fn contrast_ratio(fg: [u8; 3], bg: [u8; 3]) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (bright, dark) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (bright + 0.05) / (dark + 0.05)
}

/// Ensures `fg_hex` achieves at least WCAG AA (4.5:1) against `bg_rgb`.
///
/// If the supplied color is missing or fails WCAG AA, picks the highest-contrast
/// compliant fallback (`#f8fafc` or `#cbd5e1` on dark surfaces; `#0f172a` or `#334155`
/// on light surfaces).
#[must_use]
pub fn ensure_wcag_aa(fg_hex: &str, bg_rgb: [u8; 3], prefer_muted: bool) -> String {
    if let Some(fg_rgb) = parse_hex_rgb(fg_hex) {
        if contrast_ratio(fg_rgb, bg_rgb) >= 4.5 {
            return format!("#{:02x}{:02x}{:02x}", fg_rgb[0], fg_rgb[1], fg_rgb[2]);
        }
    }

    let bg_luma = relative_luminance(bg_rgb);
    let candidates: &[(&str, [u8; 3])] = if bg_luma < 0.5 {
        if prefer_muted {
            &[("#cbd5e1", [203, 213, 225]), ("#f8fafc", [248, 250, 252])]
        } else {
            &[("#f8fafc", [248, 250, 252]), ("#ffffff", [255, 255, 255])]
        }
    } else if prefer_muted {
        &[("#334155", [51, 65, 85]), ("#0f172a", [15, 23, 42])]
    } else {
        &[("#0f172a", [15, 23, 42]), ("#000000", [0, 0, 0])]
    };

    for &(hex, rgb) in candidates {
        if contrast_ratio(rgb, bg_rgb) >= 4.5 {
            return hex.to_string();
        }
    }

    if bg_luma < 0.5 {
        "#ffffff".to_string()
    } else {
        "#000000".to_string()
    }
}
