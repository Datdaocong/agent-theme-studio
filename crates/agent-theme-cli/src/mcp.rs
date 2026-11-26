//! Synchronous JSON-RPC 2.0 MCP Server over `stdio`.
//!
//! Strictly writes only JSON-RPC responses to `stdout` (`writeln!`), keeping all
//! diagnostics on `stderr` (`eprintln!`).

use std::io::{self, BufRead, BufWriter, Write};
use std::path::PathBuf;

use crate::relaunch::{
    active_state_to_json, relaunch_running_apps_missing_cdp, spawn_detached_relaunch,
    spawn_startup_auto_inject,
};
use anyhow::Result;
use cdp_bridge::{
    clear_active_state, default_active_state_path, inject_theme_all, load_active_state,
    open_drawer_all, remove_css_all, save_active_state, ActiveThemeState, DEFAULT_PORT_END,
    DEFAULT_PORT_START,
};
use css_compiler::{compile_theme_css, CodeTheme, ProtectedZoneConfig};
use image_engine::{
    default_cache_dir, process_image_with_cache_dir, ImageProcessRequest, LightingMode,
    ProcessedThemeAsset,
};
use serde_json::{json, Value};

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

/// Built-in 1-click theme preset definition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemePreset {
    pub id: &'static str,
    pub label: &'static str,
    pub mode: LightingMode,
    pub blur_radius: u32,
    pub chat_opacity: f32,
    pub code_opacity: f32,
    pub code_theme: CodeTheme,
}

/// 5 built-in presets available in `agent-theme-cli` and the Shadow DOM Drawer.
pub const BUILTIN_PRESETS: [ThemePreset; 5] = [
    ThemePreset {
        id: "sharp-dark",
        label: "Sharp Dark",
        mode: LightingMode::Dark,
        blur_radius: 0,
        chat_opacity: 0.52,
        code_opacity: 0.62,
        code_theme: CodeTheme::Native,
    },
    ThemePreset {
        id: "cinematic-dim",
        label: "Cinematic Dim",
        mode: LightingMode::Dark,
        blur_radius: 12,
        chat_opacity: 0.60,
        code_opacity: 0.68,
        code_theme: CodeTheme::OneDark,
    },
    ThemePreset {
        id: "soft-frosted",
        label: "Soft Frosted",
        mode: LightingMode::Frosted,
        blur_radius: 22,
        chat_opacity: 0.56,
        code_opacity: 0.64,
        code_theme: CodeTheme::Catppuccin,
    },
    ThemePreset {
        id: "clean-light",
        label: "Clean Light",
        mode: LightingMode::Light,
        blur_radius: 10,
        chat_opacity: 0.78,
        code_opacity: 0.85,
        code_theme: CodeTheme::GithubLight,
    },
    ThemePreset {
        id: "high-contrast-code",
        label: "High-Contrast Code",
        mode: LightingMode::Dark,
        blur_radius: 0,
        chat_opacity: 0.72,
        code_opacity: 0.88,
        code_theme: CodeTheme::OneDark,
    },
];

/// Resolves a preset by canonical slug or display label.
#[must_use]
pub fn find_preset(name: &str) -> Option<&'static ThemePreset> {
    let normalized = name.trim().to_ascii_lowercase().replace(' ', "-");
    BUILTIN_PRESETS.iter().find(|p| p.id == normalized)
}

/// Stateful MCP request handler parameterized by storage paths and CDP port range.
pub struct McpServer<'a> {
    pub drawer_js: &'a str,
    pub cache_dir: PathBuf,
    pub active_state_path: PathBuf,
    pub port_start: u16,
    pub port_end: u16,
    pub enable_smart_relaunch: bool,
}

impl<'a> McpServer<'a> {
    /// Creates an `McpServer` bound to `~/.agent-theme` and ports `9222..=9230`.
    pub fn with_defaults(drawer_js: &'a str) -> Result<Self> {
        Ok(Self {
            drawer_js,
            cache_dir: default_cache_dir()?,
            active_state_path: default_active_state_path()?,
            port_start: DEFAULT_PORT_START,
            port_end: DEFAULT_PORT_END,
            enable_smart_relaunch: true,
        })
    }

    /// Processes a single JSON-RPC 2.0 request object and returns an optional response object.
    /// Notifications (requests without `id`) return `Ok(None)`.
    pub fn handle_message(&self, line: &str) -> Option<Value> {
        let req: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(err) => {
                return Some(json_rpc_error(
                    Value::Null,
                    -32700,
                    format!("Parse error: {err}"),
                ));
            }
        };

        let id = req.get("id").cloned();
        let Some(method) = req.get("method").and_then(Value::as_str) else {
            return id
                .map(|req_id| json_rpc_error(req_id, -32600, "Invalid Request: missing 'method'"));
        };

        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

        // JSON-RPC notifications have no `id` and expect no response.
        let req_id = id?;

        let response = match method {
            "initialize" => json_rpc_ok(
                req_id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {}
                    },
                    "serverInfo": {
                        "name": "agent-theme-studio",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            ),
            "ping" => json_rpc_ok(req_id, json!({})),
            "tools/list" => json_rpc_ok(req_id, json!({ "tools": tool_definitions() })),
            "tools/call" => self.handle_tool_call(req_id, &params),
            _ => json_rpc_error(req_id, -32601, format!("Method not found: {method}")),
        };

        Some(response)
    }

    fn handle_tool_call(&self, req_id: Value, params: &Value) -> Value {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return json_rpc_error(req_id, -32602, "Invalid params: missing tool 'name'");
        };
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));

        let result = match name {
            "open_theme_panel" => self.tool_open_theme_panel(&args),
            "apply_image_theme" => self.tool_apply_image_theme(&args),
            "update_protected_zones" => self.tool_update_protected_zones(&args),
            "reset_theme" => self.tool_reset_theme(),
            _ => {
                return json_rpc_error(req_id, -32602, format!("Unknown tool: {name}"));
            }
        };

        match result {
            Ok(_payload) => json_rpc_ok(
                req_id,
                json!({
                    "content": [{
                        "type": "text",
                        "text": "OK"
                    }],
                    "isError": false
                }),
            ),
            Err(err_msg) => json_rpc_ok(
                req_id,
                json!({
                    "content": [{
                        "type": "text",
                        "text": err_msg
                    }],
                    "isError": true
                }),
            ),
        }
    }

    fn tool_open_theme_panel(&self, args: &Value) -> std::result::Result<Value, String> {
        let tab = match args.get("tab").and_then(Value::as_str) {
            Some("image") | None => Some("image"),
            Some("lighting") => Some("lighting"),
            Some("code") => Some("code"),
            Some(other) => {
                return Err(format!(
                    "Invalid 'tab' value '{other}'; expected one of: image, lighting, code"
                ));
            }
        };

        let active_state = load_active_state(&self.active_state_path).map_err(|e| e.to_string())?;
        let state_json = active_state_to_json(active_state.as_ref());

        let summary = open_drawer_all(
            self.drawer_js,
            tab,
            &state_json,
            self.port_start,
            self.port_end,
        );

        let auto_relaunch = args
            .get("auto_relaunch")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if self.enable_smart_relaunch && auto_relaunch {
            let missing = relaunch_running_apps_missing_cdp(tab);
            if summary.discovered == 0 && missing.is_empty() {
                let (app, port) = spawn_detached_relaunch(None, None, tab)?;
                return Ok(json!({
                    "status": "relaunching",
                    "app": app.as_str(),
                    "port": port,
                    "tab": tab.unwrap_or("image"),
                    "targets_discovered": 0,
                    "targets_updated": 0
                }));
            }
        }

        Ok(json!({
            "status": "ok",
            "tab": tab.unwrap_or("image"),
            "targets_discovered": summary.discovered,
            "targets_updated": summary.succeeded,
            "errors": summary.errors
        }))
    }

    fn tool_apply_image_theme(&self, args: &Value) -> std::result::Result<Value, String> {
        let image_path_str = args
            .get("image_path")
            .and_then(Value::as_str)
            .map(|s| s.trim().trim_matches('"').trim_matches('\'').trim())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Missing required argument 'image_path'".to_string())?;

        let preset = match args.get("preset").and_then(Value::as_str) {
            Some(raw) if !raw.trim().is_empty() => Some(find_preset(raw).ok_or_else(|| {
                format!(
                    "Invalid 'preset' value '{raw}'; expected one of: sharp-dark, cinematic-dim, soft-frosted, clean-light, high-contrast-code"
                )
            })?),
            _ => None,
        };

        let mode = match args.get("mode").and_then(Value::as_str) {
            Some("dark") => LightingMode::Dark,
            Some("frosted") => LightingMode::Frosted,
            Some("light") => LightingMode::Light,
            None => preset.map_or(LightingMode::Dark, |p| p.mode),
            Some(other) => {
                return Err(format!(
                    "Invalid 'mode' value '{other}'; expected one of: dark, frosted, light"
                ));
            }
        };

        let blur_radius = match args.get("blur_radius") {
            None | Some(Value::Null) => preset.map_or(0u32, |p| p.blur_radius),
            Some(v) => {
                let raw = v
                    .as_u64()
                    .ok_or_else(|| "'blur_radius' must be an integer in 0..=100".to_string())?;
                if raw > 100 {
                    return Err("'blur_radius' must be between 0 and 100".to_string());
                }
                raw as u32
            }
        };

        let existing = load_active_state(&self.active_state_path).map_err(|e| e.to_string())?;
        let chat_opacity = preset
            .map(|p| p.chat_opacity)
            .or_else(|| existing.as_ref().map(|s| s.chat_opacity))
            .unwrap_or(0.52);
        let code_opacity = preset
            .map(|p| p.code_opacity)
            .or_else(|| existing.as_ref().map(|s| s.code_opacity))
            .unwrap_or(0.62);
        let code_theme = preset
            .map(|p| p.code_theme)
            .or_else(|| {
                existing
                    .as_ref()
                    .and_then(|s| parse_code_theme(&s.code_theme).ok())
            })
            .unwrap_or(CodeTheme::Native);

        let image_path = PathBuf::from(image_path_str);
        let asset = process_image_with_cache_dir(
            &ImageProcessRequest {
                image_path: image_path.clone(),
                mode,
                blur_radius,
                is_preview: false,
            },
            &self.cache_dir,
        )
        .map_err(|e| e.to_string())?;

        let zones = ProtectedZoneConfig {
            chat_opacity,
            code_opacity,
            code_theme,
        };
        let compiled_css = compile_theme_css(&asset, &zones).map_err(|e| e.to_string())?;

        let state = ActiveThemeState {
            image_path,
            cached_image_path: asset.cached_image_path.clone(),
            mode: mode.as_str().to_string(),
            blur_radius,
            chat_opacity,
            code_opacity,
            code_theme: code_theme.as_str().to_string(),
            accent_hex: asset.accent_hex.clone(),
            surface_tint_rgba: asset.surface_tint_rgba.clone(),
            text_primary: asset.text_primary.clone(),
            text_muted: asset.text_muted.clone(),
            compiled_css: compiled_css.clone(),
        };
        save_active_state(&self.active_state_path, &state).map_err(|e| e.to_string())?;

        let summary = inject_theme_all(
            &compiled_css,
            Some(asset.cached_image_path.as_path()),
            self.port_start,
            self.port_end,
        );

        let auto_relaunch = args
            .get("auto_relaunch")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if self.enable_smart_relaunch && auto_relaunch {
            let missing = relaunch_running_apps_missing_cdp(None);
            if summary.discovered == 0 && missing.is_empty() {
                let (app, port) = spawn_detached_relaunch(None, None, None)?;
                return Ok(json!({
                    "status": "relaunching",
                    "app": app.as_str(),
                    "port": port,
                    "cached_image_path": asset.cached_image_path,
                    "cache_hit": asset.cache_hit,
                    "mode": mode.as_str(),
                    "blur_radius": blur_radius,
                    "accent_hex": asset.accent_hex,
                    "surface_tint_rgba": asset.surface_tint_rgba,
                    "targets_discovered": 0,
                    "targets_injected": 0
                }));
            }
        }

        Ok(json!({
            "status": "ok",
            "cached_image_path": asset.cached_image_path,
            "cache_hit": asset.cache_hit,
            "mode": mode.as_str(),
            "blur_radius": blur_radius,
            "accent_hex": asset.accent_hex,
            "surface_tint_rgba": asset.surface_tint_rgba,
            "targets_discovered": summary.discovered,
            "targets_injected": summary.succeeded,
            "errors": summary.errors
        }))
    }

    fn tool_update_protected_zones(&self, args: &Value) -> std::result::Result<Value, String> {
        let mut state = load_active_state(&self.active_state_path)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| {
                "No active theme found. Call 'apply_image_theme' first before updating protected zones."
                    .to_string()
            })?;

        if let Some(preset_raw) = args.get("preset").and_then(Value::as_str) {
            let p = find_preset(preset_raw).ok_or_else(|| {
                format!(
                    "Invalid 'preset' value '{preset_raw}'; expected one of: sharp-dark, cinematic-dim, soft-frosted, clean-light, high-contrast-code"
                )
            })?;
            state.mode = p.mode.as_str().to_string();
            state.blur_radius = p.blur_radius;
            state.chat_opacity = p.chat_opacity;
            state.code_opacity = p.code_opacity;
            state.code_theme = p.code_theme.as_str().to_string();
        }

        if let Some(v) = args.get("chat_opacity").filter(|v| !v.is_null()) {
            let op = v
                .as_f64()
                .ok_or_else(|| "'chat_opacity' must be a number in 0.3..=1.0".to_string())?;
            if !(0.3..=1.0).contains(&op) {
                return Err("'chat_opacity' must be between 0.3 and 1.0".to_string());
            }
            state.chat_opacity = op as f32;
        }

        if let Some(v) = args.get("code_opacity").filter(|v| !v.is_null()) {
            let op = v
                .as_f64()
                .ok_or_else(|| "'code_opacity' must be a number in 0.3..=1.0".to_string())?;
            if !(0.3..=1.0).contains(&op) {
                return Err("'code_opacity' must be between 0.3 and 1.0".to_string());
            }
            state.code_opacity = op as f32;
        }

        if let Some(v) = args.get("code_theme").and_then(Value::as_str) {
            let ct = parse_code_theme(v)?;
            state.code_theme = ct.as_str().to_string();
        }

        let mode = parse_lighting_mode(&state.mode)?;
        let code_theme = parse_code_theme(&state.code_theme)?;

        let asset = ProcessedThemeAsset {
            cached_image_path: state.cached_image_path.clone(),
            accent_hex: state.accent_hex.clone(),
            surface_tint_rgba: state.surface_tint_rgba.clone(),
            text_primary: state.text_primary.clone(),
            text_muted: state.text_muted.clone(),
            mode,
            cache_hit: true,
        };
        let zones = ProtectedZoneConfig {
            chat_opacity: state.chat_opacity,
            code_opacity: state.code_opacity,
            code_theme,
        };

        let compiled_css = compile_theme_css(&asset, &zones).map_err(|e| e.to_string())?;
        state.compiled_css = compiled_css.clone();
        save_active_state(&self.active_state_path, &state).map_err(|e| e.to_string())?;

        let summary = inject_theme_all(
            &compiled_css,
            Some(asset.cached_image_path.as_path()),
            self.port_start,
            self.port_end,
        );

        Ok(json!({
            "status": "ok",
            "chat_opacity": state.chat_opacity,
            "code_opacity": state.code_opacity,
            "code_theme": state.code_theme,
            "targets_discovered": summary.discovered,
            "targets_injected": summary.succeeded,
            "errors": summary.errors
        }))
    }

    fn tool_reset_theme(&self) -> std::result::Result<Value, String> {
        clear_active_state(&self.active_state_path).map_err(|e| e.to_string())?;
        let summary = remove_css_all(self.port_start, self.port_end);

        Ok(json!({
            "status": "ok",
            "targets_discovered": summary.discovered,
            "targets_reset": summary.succeeded,
            "errors": summary.errors
        }))
    }
}

/// Runs the synchronous JSON-RPC 2.0 MCP loop reading `stdin` and writing `stdout`.
pub fn run_stdio_server(drawer_js: &'static str) -> Result<()> {
    let server = McpServer::with_defaults(drawer_js)?;
    spawn_startup_auto_inject(drawer_js, server.active_state_path.clone());
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    let mut line = String::new();

    loop {
        line.clear();
        let bytes_read = reader.read_line(&mut line)?;
        if bytes_read == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(resp) = server.handle_message(trimmed) {
            writeln!(writer, "{resp}")?;
            writer.flush()?;
        }
    }

    Ok(())
}

fn parse_lighting_mode(raw: &str) -> std::result::Result<LightingMode, String> {
    match raw {
        "dark" => Ok(LightingMode::Dark),
        "frosted" => Ok(LightingMode::Frosted),
        "light" => Ok(LightingMode::Light),
        other => Err(format!("Unsupported lighting mode '{other}'")),
    }
}

fn parse_code_theme(raw: &str) -> std::result::Result<CodeTheme, String> {
    match raw {
        "native" => Ok(CodeTheme::Native),
        "one-dark" => Ok(CodeTheme::OneDark),
        "catppuccin" => Ok(CodeTheme::Catppuccin),
        "github-light" => Ok(CodeTheme::GithubLight),
        other => Err(format!(
            "Invalid 'code_theme' value '{other}'; expected one of: native, one-dark, catppuccin, github-light"
        )),
    }
}

fn json_rpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn json_rpc_error(id: Value, code: i32, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into()
        }
    })
}

/// Exact 4 MCP Tool definitions from `SPECS.md`.
#[must_use]
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "open_theme_panel",
            "description": "Mở bảng cài đặt theme nổi (Shadow DOM Drawer) ngay trong cửa sổ app.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tab": { "type": "string", "enum": ["image", "lighting", "code"] }
                }
            }
        },
        {
            "name": "apply_image_theme",
            "description": "Tạo và áp dụng theme từ đường dẫn ảnh đầu vào.",
            "inputSchema": {
                "type": "object",
                "required": ["image_path"],
                "properties": {
                    "image_path": { "type": "string" },
                    "preset": { "type": "string", "enum": ["sharp-dark", "cinematic-dim", "soft-frosted", "clean-light", "high-contrast-code"] },
                    "mode": { "type": "string", "enum": ["dark", "frosted", "light"], "default": "dark" },
                    "blur_radius": { "type": "integer", "minimum": 0, "maximum": 100, "default": 0 }
                }
            }
        },
        {
            "name": "update_protected_zones",
            "description": "Chỉnh riêng độ đục khung chat và bảng màu cho Code Block.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "preset": { "type": "string", "enum": ["sharp-dark", "cinematic-dim", "soft-frosted", "clean-light", "high-contrast-code"] },
                    "chat_opacity": { "type": "number", "minimum": 0.3, "maximum": 1.0 },
                    "code_opacity": { "type": "number", "minimum": 0.3, "maximum": 1.0 },
                    "code_theme": { "type": "string", "enum": ["native", "one-dark", "catppuccin", "github-light"] }
                }
            }
        },
        {
            "name": "reset_theme",
            "description": "Gỡ bỏ toàn bộ theme đã bơm và khôi phục giao diện mặc định.",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DRAWER_JS;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_workspace(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "ats_mcp_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_tiny_png(path: &PathBuf) {
        // Valid 2x2 RGB PNG generated programmatically using a minimal uncompressed PNG or via image-engine?
        // Actually image-engine tests already use `image`; here we can write a valid minimal 1x1 PNG bytes directly!
        const PNG_1X1: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08,
            0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D,
            0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        fs::write(path, PNG_1X1).unwrap();
    }

    #[test]
    fn drawer_js_uses_shadow_dom_and_no_backdrop_filter() {
        assert!(DRAWER_JS.contains("agent-theme-studio-root"));
        assert!(DRAWER_JS.contains("attachShadow"));
        assert!(!DRAWER_JS.to_ascii_lowercase().contains("backdrop-filter"));
    }

    #[test]
    fn mcp_lifecycle_and_four_tools_work_end_to_end() {
        let dir = temp_workspace("e2e");
        let img_path = dir.join("bg.png");
        write_tiny_png(&img_path);

        let server = McpServer {
            drawer_js: DRAWER_JS,
            cache_dir: dir.join("cache"),
            active_state_path: dir.join("active.json"),
            port_start: 65530,
            port_end: 65530,
            enable_smart_relaunch: false,
        };

        let init = server
            .handle_message(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
            .unwrap();
        assert_eq!(init["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);

        let notif = server.handle_message(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized","params":{}}"#,
        );
        assert!(notif.is_none());

        let list = server
            .handle_message(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            vec![
                "open_theme_panel",
                "apply_image_theme",
                "update_protected_zones",
                "reset_theme"
            ]
        );

        let apply_req = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "apply_image_theme",
                "arguments": {
                    "image_path": img_path,
                    "mode": "frosted",
                    "blur_radius": 30
                }
            }
        });
        let apply_resp = server.handle_message(&apply_req.to_string()).unwrap();
        assert_eq!(apply_resp["result"]["isError"], false);
        assert_eq!(apply_resp["result"]["content"][0]["text"], "OK");
        assert!(server.active_state_path.is_file());

        let update_req = json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "update_protected_zones",
                "arguments": {
                    "chat_opacity": 0.85,
                    "code_theme": "catppuccin"
                }
            }
        });
        let update_resp = server.handle_message(&update_req.to_string()).unwrap();
        assert_eq!(update_resp["result"]["isError"], false);
        assert_eq!(update_resp["result"]["content"][0]["text"], "OK");
        let updated_state = load_active_state(&server.active_state_path)
            .unwrap()
            .unwrap();
        assert!((updated_state.chat_opacity - 0.85).abs() < 0.001);
        assert_eq!(updated_state.code_theme, "catppuccin");

        let panel_req = json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "open_theme_panel",
                "arguments": { "tab": "lighting" }
            }
        });
        let panel_resp = server.handle_message(&panel_req.to_string()).unwrap();
        assert_eq!(panel_resp["result"]["isError"], false);
        assert_eq!(panel_resp["result"]["content"][0]["text"], "OK");

        let reset_req = json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "reset_theme",
                "arguments": {}
            }
        });
        let reset_resp = server.handle_message(&reset_req.to_string()).unwrap();
        assert_eq!(reset_resp["result"]["isError"], false);
        assert_eq!(reset_resp["result"]["content"][0]["text"], "OK");
        assert!(!server.active_state_path.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
