//! 3-Layer CSS compiler with Protected Zones and WCAG AA enforcement.
//!
//! Never emits `backdrop-filter`, `filter: blur`, or `data:image/` URLs.

pub mod wcag;

use std::fmt::Write;
use std::path::Path;

use image_engine::{LightingMode, ProcessedThemeAsset};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::wcag::ensure_wcag_aa;

/// Code block theme preset for Protected Zones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum CodeTheme {
    #[default]
    Native,
    OneDark,
    Catppuccin,
    GithubLight,
}

impl CodeTheme {
    /// Canonical kebab-case identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::OneDark => "one-dark",
            Self::Catppuccin => "catppuccin",
            Self::GithubLight => "github-light",
        }
    }
}

/// Configuration for Layer 2 Protected Zones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProtectedZoneConfig {
    pub chat_opacity: f32,
    #[serde(default = "default_code_opacity")]
    pub code_opacity: f32,
    pub code_theme: CodeTheme,
}

const fn default_code_opacity() -> f32 {
    0.62
}

impl Default for ProtectedZoneConfig {
    fn default() -> Self {
        Self {
            chat_opacity: 0.52,
            code_opacity: 0.62,
            code_theme: CodeTheme::Native,
        }
    }
}

/// Errors produced by `css-compiler`.
#[derive(Debug, Error)]
pub enum CssCompilerError {
    #[error("cached image path cannot be represented as UTF-8")]
    NonUtf8Path,
}

/// Converts a local filesystem path into a properly escaped `file:///` URL.
pub fn path_to_file_url(path: &Path) -> Result<String, CssCompilerError> {
    let raw = path.to_str().ok_or(CssCompilerError::NonUtf8Path)?;
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(raw);
    let normalized = stripped.replace('\\', "/");

    let mut encoded = String::with_capacity(normalized.len() + 16);
    for ch in normalized.chars() {
        match ch {
            ' ' => encoded.push_str("%20"),
            '%' => encoded.push_str("%25"),
            '#' => encoded.push_str("%23"),
            '?' => encoded.push_str("%3F"),
            '\'' => encoded.push_str("%27"),
            '"' => encoded.push_str("%22"),
            '(' => encoded.push_str("%28"),
            ')' => encoded.push_str("%29"),
            _ => encoded.push(ch),
        }
    }

    if encoded.starts_with('/') {
        Ok(format!("file://{encoded}"))
    } else {
        Ok(format!("file:///{encoded}"))
    }
}

/// Compiles a `ProcessedThemeAsset` and `ProtectedZoneConfig` into 3-Layer CSS.
pub fn compile_theme_css(
    asset: &ProcessedThemeAsset,
    zones: &ProtectedZoneConfig,
) -> Result<String, CssCompilerError> {
    let file_url = path_to_file_url(&asset.cached_image_path)?;
    let opacity = zones.chat_opacity.clamp(0.30, 1.00);
    let code_opacity = zones.code_opacity.clamp(0.30, 1.00);

    let (chat_rgb, chrome_border, scrollbar_thumb) = match asset.mode {
        LightingMode::Dark => (
            [10u8, 14, 22],
            "rgba(255, 255, 255, 0.10)",
            "rgba(255, 255, 255, 0.22)",
        ),
        LightingMode::Frosted => (
            [14u8, 18, 28],
            "rgba(255, 255, 255, 0.14)",
            "rgba(255, 255, 255, 0.24)",
        ),
        LightingMode::Light => (
            [248u8, 250, 252],
            "rgba(15, 23, 42, 0.12)",
            "rgba(15, 23, 42, 0.22)",
        ),
    };

    let text_primary = ensure_wcag_aa(&asset.text_primary, chat_rgb, false);
    let text_muted = ensure_wcag_aa(&asset.text_muted, chat_rgb, true);

    let mut css = String::with_capacity(3584);

    // :root variables
    // Note: `--ats-bg-image` is dynamically hydrated at runtime in the browser with a `blob:` URL
    // created from the cached `.webp` image bytes (so Chromium does not block `file:///` on https:// origins).
    let _ = writeln!(
        css,
        ":root, [data-theme] {{\n\
         \x20 --ats-bg-image: url('{file_url}');\n\
         \x20 --ats-accent: {};\n\
         \x20 --ats-surface-tint: {};\n\
         \x20 --ats-chat-opacity: {opacity:.2};\n\
         \x20 --ats-code-opacity: {code_opacity:.2};\n\
         \x20 --ats-chat-rgb: {}, {}, {};\n\
         \x20 --ats-chat-bg: rgba({}, {}, {}, var(--ats-chat-opacity, 0.52));\n\
         \x20 --ats-code-block-bg: rgba(10, 14, 22, var(--ats-code-opacity, 0.62));\n\
         \x20 --ats-inline-code-bg: rgba(15, 20, 32, 0.42);\n\
         \x20 --ats-text-primary: {text_primary};\n\
         \x20 --ats-text-muted: {text_muted};\n\
         \x20 --ats-border-subtle: {chrome_border};\n\
         \x20 --accent: var(--ats-accent) !important;\n\
         \x20 --color-accent: var(--ats-accent) !important;\n\
         \x20 --background: transparent !important;\n\
         \x20 --body-background: transparent !important;\n\
         \x20 --content: transparent !important;\n\
         \x20 --shell: transparent !important;\n\
         \x20 --shell-canvas: transparent !important;\n\
         \x20 --color-surface: transparent !important;\n\
         \x20 --color-surface-canvas: transparent !important;\n\
         \x20 --app-color-background-surface: transparent !important;\n\
         \x20 --app-color-background-surface-under: transparent !important;\n\
         \x20 --app-shell-page-window-fill: transparent !important;\n\
         \x20 --app-shell-sidebar-docked-background: var(--ats-surface-tint) !important;\n\
         \x20 --bg-primary: transparent !important;\n\
         \x20 --bg-secondary: var(--ats-surface-tint) !important;\n\
         \x20 --bg-tertiary: var(--ats-surface-tint) !important;\n\
         \x20 --main-surface-primary: transparent !important;\n\
         \x20 --main-surface-secondary: var(--ats-chat-bg) !important;\n\
         \x20 --main-surface-tertiary: var(--ats-surface-tint) !important;\n\
         \x20 --sidebar-surface-primary: var(--ats-surface-tint) !important;\n\
         \x20 --sidebar-surface-secondary: var(--ats-surface-tint) !important;\n\
         \x20 --composer-surface-primary: var(--ats-surface-tint) !important;\n\
         \x20 --editor-code-block-background: var(--ats-code-block-bg) !important;\n\
         }}",
        asset.accent_hex,
        asset.surface_tint_rgba,
        chat_rgb[0],
        chat_rgb[1],
        chat_rgb[2],
        chat_rgb[0],
        chat_rgb[1],
        chat_rgb[2],
    );

    // Layer 0 — Global Canvas & Center Viewport Transparency
    css.push_str(
        "\n/* Layer 0: Global Canvas */\n\
         html,\n\
         body,\n\
         #root,\n\
         #app,\n\
         [data-testid=\"app-root\"] {\n\
         \x20 background-color: transparent !important;\n\
         \x20 background-image: var(--ats-bg-image) !important;\n\
         \x20 background-size: cover !important;\n\
         \x20 background-position: center center !important;\n\
         \x20 background-repeat: no-repeat !important;\n\
         \x20 background-attachment: fixed !important;\n\
         }\n\
         \n\
         /* Transparent Center Shell & Split Containers */\n\
         [data-ats-transparent-shell=\"1\"],\n\
         .bg-surface,\n\
         .agy-shell,\n\
         .agy-inset-shell,\n\
         .agy-sheet,\n\
         .browser-hole-ancestor,\n\
         .browser-hole-opaque,\n\
         .bg-token-main-surface-primary,\n\
         .bg-token-bg-primary,\n\
         [data-main-content-body],\n\
         [data-side-panel-body],\n\
         [data-split-root],\n\
         [data-split-fill-edge],\n\
         [data-tiling-pane],\n\
         [data-pane-id],\n\
         [data-testid=\"sidebar-split\"],\n\
         [data-testid=\"aux-pane-split\"],\n\
         [data-testid=\"overview-panel-host\"],\n\
         [data-testid=\"conversation-view\"],\n\
         [data-testid=\"autoscroll-viewport\"],\n\
         [data-testid=\"conversation-list-sidebar\"],\n\
         [data-testid=\"user-input-step\"],\n\
         [data-testid=\"agent-input-box\"],\n\
         iframe,\n\
         webview {\n\
         \x20 --background: transparent !important;\n\
         \x20 --shell: transparent !important;\n\
         \x20 --shell-canvas: transparent !important;\n\
         \x20 background-color: transparent !important;\n\
         \x20 background-image: none !important;\n\
         }\n\
         \n\
         [data-tiling-pane]::after {\n\
         \x20 box-shadow: none !important;\n\
         }\n",
    );

    // Layer 1 — Navigation & Chrome + Bottom Prompt Composer Highlight
    css.push_str(
        "\n/* Layer 1: Navigation & Chrome */\n\
         nav,\n\
         aside,\n\
         header,\n\
         [role=\"navigation\"],\n\
         [role=\"complementary\"],\n\
         [role=\"banner\"],\n\
         .bg-sidebar,\n\
         .app-shell-left-panel,\n\
         .sidebar-navigation,\n\
         .bg-token-sidebar-surface-primary,\n\
         [data-sidebar],\n\
         [data-testid=\"sidebar\"],\n\
         [data-testid*=\"sidebar\"] {\n\
         \x20 background-color: var(--ats-surface-tint) !important;\n\
         \x20 border-color: var(--ats-border-subtle) !important;\n\
         }\n\
         \n\
         /* Highlighted Bottom Prompt Input Box with 1px accent border & soft elevation shadow */\n\
         .surface-composer,\n\
         #antigravity\\.agentSidePanelInputBox,\n\
         [class*=\"ComposerLayoutBody\"],\n\
         [class*=\"bg-background-composer\"],\n\
         [data-testid*=\"composer\"],\n\
         [data-testid*=\"prompt-input\"] {\n\
         \x20 background-color: var(--ats-surface-tint) !important;\n\
         \x20 border: 1px solid var(--ats-accent) !important;\n\
         \x20 box-shadow: 0 8px 32px rgba(0, 0, 0, 0.45) !important;\n\
         }\n",
    );

    // Layer 2 — Protected Zones (Edge-to-Edge Canvas + Individual Translucent Message Cards + Code Isolation)
    css.push_str(
        "\n/* Layer 2: Protected Zones — keep center column transparent, style individual message cards */\n\
         main,\n\
         [role=\"main\"],\n\
         [role=\"log\"] {\n\
         \x20 background-color: transparent !important;\n\
         }\n\
         \n\
         [data-testid=\"user-message-bubble\"],\n\
         [data-testid=\"agent-response\"],\n\
         [data-testid=\"step-plan\"],\n\
         [data-message-author-role],\n\
         [data-testid*=\"conversation-turn\"],\n\
         article {\n\
         \x20 background-color: var(--ats-chat-bg) !important;\n\
         \x20 max-width: 820px;\n\
         \x20 margin-left: auto;\n\
         \x20 margin-right: auto;\n\
         \x20 border-radius: 12px;\n\
         \x20 border: 1px solid rgba(255, 255, 255, 0.08);\n\
         }\n\
         \n\
         [data-testid=\"agent-response\"] {\n\
         \x20 padding: 10px 14px;\n\
         }\n\
         \n\
         body :not(pre):not(code):not([class*=\"hljs\"]):not([class*=\"shiki\"]):not([class*=\"cm-\"]) {\n\
         \x20 scrollbar-color: ",
    );
    css.push_str(scrollbar_thumb);
    css.push_str(" transparent;\n}\n");

    css.push_str(
        "\n\
         [role=\"main\"] :not(pre):not(code):not([class*=\"hljs\"]):not([class*=\"shiki\"]):not([class*=\"cm-\"]):not([class*=\"diff\"]):not([data-diff]),\n\
         [role=\"log\"] :not(pre):not(code):not([class*=\"hljs\"]):not([class*=\"shiki\"]):not([class*=\"cm-\"]):not([class*=\"diff\"]):not([data-diff]),\n\
         article :not(pre):not(code):not([class*=\"hljs\"]):not([class*=\"shiki\"]):not([class*=\"cm-\"]):not([class*=\"diff\"]):not([data-diff]) {\n\
         \x20 color: var(--ats-text-primary);\n\
         \x20 text-shadow: 0 1px 2px rgba(0, 0, 0, 0.9);\n\
         }\n\
         \n\
         /* Crisp readability shadow inside chat & code without touching syntax token colors */\n\
         [data-testid=\"conversation-view\"],\n\
         [data-testid=\"user-message-bubble\"],\n\
         [data-testid=\"agent-response\"],\n\
         [data-testid=\"step-plan\"],\n\
         pre,\n\
         code,\n\
         [class*=\"hljs\"],\n\
         [class*=\"shiki\"] {\n\
         \x20 text-shadow: 0 1px 2px rgba(0, 0, 0, 0.9);\n\
         }\n\
         \n\
         /* Translucent Code Block & Inline Code surfaces (syntax text colors remain untouched) */\n\
         pre,\n\
         [class*=\"hljs\"],\n\
         [class*=\"shiki\"] {\n\
         \x20 background-color: rgba(10, 14, 22, var(--ats-code-opacity, 0.62)) !important;\n\
         \x20 border: 1px solid rgba(255, 255, 255, 0.12) !important;\n\
         \x20 text-shadow: 0 1px 2px rgba(0, 0, 0, 0.9) !important;\n\
         }\n\
         \n\
         pre code {\n\
         \x20 background-color: transparent !important;\n\
         \x20 border: none !important;\n\
         }\n\
         \n\
         :not(pre) > code {\n\
         \x20 background-color: rgba(15, 20, 32, 0.42) !important;\n\
         \x20 border: 1px solid rgba(255, 255, 255, 0.1) !important;\n\
         }\n\
         \n\
         [role=\"main\"] a:not(pre a):not(code a),\n\
         [role=\"log\"] a:not(pre a):not(code a) {\n\
         \x20 color: var(--ats-accent);\n\
         }\n\
         \n\
         [data-testid*=\"timestamp\"],\n\
         [data-testid*=\"subtitle\"] {\n\
         \x20 color: var(--ats-text-muted);\n\
         }\n",
    );

    // Optional curated container background for Code Blocks (never touches syntax token spans or diff colors).
    match zones.code_theme {
        CodeTheme::Native => {}
        CodeTheme::OneDark => {
            css.push_str(
                "\npre,\n\
                 pre > code {\n\
                 \x20 background-color: rgba(40, 44, 52, var(--ats-code-opacity, 0.62)) !important;\n\
                 \x20 color: #abb2bf;\n\
                 }\n",
            );
        }
        CodeTheme::Catppuccin => {
            css.push_str(
                "\npre,\n\
                 pre > code {\n\
                 \x20 background-color: rgba(30, 30, 46, var(--ats-code-opacity, 0.62)) !important;\n\
                 \x20 color: #cdd6f4;\n\
                 }\n",
            );
        }
        CodeTheme::GithubLight => {
            css.push_str(
                "\npre,\n\
                 pre > code {\n\
                 \x20 background-color: rgba(246, 248, 250, var(--ats-code-opacity, 0.62)) !important;\n\
                 \x20 color: #24292f;\n\
                 }\n",
            );
        }
    }

    Ok(css)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wcag::{contrast_ratio, parse_hex_rgb};
    use std::path::PathBuf;

    fn sample_asset(mode: LightingMode) -> ProcessedThemeAsset {
        ProcessedThemeAsset {
            cached_image_path: PathBuf::from(r"C:\Users\Test User\.agent-theme\cache\abc123.jpg"),
            accent_hex: "#7aa2f7".to_string(),
            surface_tint_rgba: "rgba(24, 28, 40, 0.68)".to_string(),
            text_primary: if mode == LightingMode::Light {
                "#151923".to_string()
            } else {
                "#f3f5f9".to_string()
            },
            text_muted: if mode == LightingMode::Light {
                "#475266".to_string()
            } else {
                "#b8c2d1".to_string()
            },
            mode,
            cache_hit: false,
        }
    }

    #[test]
    fn compiled_css_obeys_hard_constraints() {
        for mode in [
            LightingMode::Dark,
            LightingMode::Frosted,
            LightingMode::Light,
        ] {
            for code_theme in [
                CodeTheme::Native,
                CodeTheme::OneDark,
                CodeTheme::Catppuccin,
                CodeTheme::GithubLight,
            ] {
                let css = compile_theme_css(
                    &sample_asset(mode),
                    &ProtectedZoneConfig {
                        chat_opacity: 0.92,
                        code_opacity: 0.58,
                        code_theme,
                    },
                )
                .unwrap();

                let lower = css.to_ascii_lowercase();
                assert!(
                    !lower.contains("backdrop-filter"),
                    "forbidden backdrop-filter found"
                );
                assert!(
                    !lower.contains("filter: blur"),
                    "forbidden filter: blur found"
                );
                assert!(
                    !lower.contains("data:image/"),
                    "forbidden data:image/ found"
                );
                assert!(css.contains("file:///C:/Users/Test%20User/.agent-theme/cache/abc123.jpg"));
                assert!(css.contains("--ats-chat-opacity: 0.92;"));
                assert!(css.contains(
                    ":not(pre):not(code):not([class*=\"hljs\"]):not([class*=\"shiki\"]):not([class*=\"cm-\"])"
                ));
            }
        }
    }

    #[test]
    fn wcag_aa_auto_corrects_low_contrast_colors() {
        let dark_bg = [17, 20, 28];
        let fixed_dark = ensure_wcag_aa("#1e2028", dark_bg, false);
        assert!(contrast_ratio(parse_hex_rgb(&fixed_dark).unwrap(), dark_bg) >= 4.5);

        let light_bg = [248, 250, 252];
        let fixed_light = ensure_wcag_aa("#e2e8f0", light_bg, true);
        assert!(contrast_ratio(parse_hex_rgb(&fixed_light).unwrap(), light_bg) >= 4.5);
    }

    #[test]
    fn path_to_file_url_strips_verbatim_prefix_and_escapes_spaces() {
        let p = Path::new(r"\\?\D:\My Wallpapers\test (1)#v2.webp");
        let url = path_to_file_url(p).unwrap();
        assert_eq!(url, "file:///D:/My%20Wallpapers/test%20%281%29%23v2.webp");
    }
}
