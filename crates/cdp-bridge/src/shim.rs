//! Zero-idle `--shim` launcher: spawns target Electron app, injects active theme, exits immediately.

use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::cdp::{inject_theme_all, wait_for_document_complete};
use crate::discovery::{
    discover_targets, find_first_free_port, DEFAULT_PORT_END, DEFAULT_PORT_START,
};
use crate::state::load_active_state;
use crate::CdpBridgeError;

const SHIM_TIMEOUT: Duration = Duration::from_millis(15000);
const READY_STATE_TIMEOUT: Duration = Duration::from_millis(3000);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Result of running the `--shim` launch sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShimReport {
    pub port: u16,
    pub injected_targets: usize,
    pub had_active_theme: bool,
}

/// Launches `app_path` with `--remote-debugging-port=<port>` (or attaches if an instance is already
/// listening on `9222..=9230`), waits for the main target page to reach `document.readyState === 'complete'`
/// (up to 3 seconds), injects `~/.agent-theme/active.json` via both `Page.addScriptToEvaluateOnNewDocument`
/// and `Runtime.evaluate`, and returns immediately so the process can exit(0).
pub fn run_shim(
    app_path: &Path,
    extra_args: &[String],
    active_state_path: &Path,
) -> Result<ShimReport, CdpBridgeError> {
    let existing_targets = discover_targets(DEFAULT_PORT_START, DEFAULT_PORT_END);
    let (port, mut spawned_child) = if !existing_targets.is_empty() {
        // An instance is already running with CDP enabled; still forward launch args if any.
        if !extra_args.is_empty() && app_path.exists() {
            let mut cmd = Command::new(app_path);
            cmd.args(extra_args);
            cmd.stdin(Stdio::null());
            cmd.stdout(Stdio::null());
            cmd.stderr(Stdio::null());
            let _ = cmd.spawn();
        }
        (DEFAULT_PORT_START, None)
    } else {
        let chosen_port = find_first_free_port(DEFAULT_PORT_START, DEFAULT_PORT_END)
            .unwrap_or(DEFAULT_PORT_START);

        let mut cmd = Command::new(app_path);
        cmd.arg(format!("--remote-debugging-port={chosen_port}"));
        cmd.args(extra_args);
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::null());
        cmd.stderr(Stdio::null());

        let child = cmd.spawn().map_err(|source| CdpBridgeError::SpawnApp {
            path: app_path.to_path_buf(),
            source,
        })?;
        (chosen_port, Some(child))
    };

    let deadline = Instant::now() + SHIM_TIMEOUT;
    let discovered = loop {
        let targets = discover_targets(port, DEFAULT_PORT_END);
        if !targets.is_empty() {
            break targets;
        }
        // If the spawned Electron child exited immediately, another single-instance process
        // was already running without `--remote-debugging-port`. Wait briefly and check once more.
        if let Some(child) = spawned_child.as_mut() {
            if let Ok(Some(_)) = child.try_wait() {
                thread::sleep(Duration::from_millis(250));
                let retry = discover_targets(DEFAULT_PORT_START, DEFAULT_PORT_END);
                if !retry.is_empty() {
                    break retry;
                }
                return Err(CdpBridgeError::DebugPortTimeout {
                    port,
                    timeout_ms: 250,
                });
            }
        }
        if Instant::now() >= deadline {
            return Err(CdpBridgeError::DebugPortTimeout {
                port,
                timeout_ms: SHIM_TIMEOUT.as_millis() as u64,
            });
        }
        thread::sleep(POLL_INTERVAL);
    };

    // Wait up to 3 seconds for target page(s) to reach `document.readyState === 'complete'`
    // (and React `#root` mount) before injecting CSS and exiting in parallel.
    std::thread::scope(|s| {
        for target in &discovered {
            if let Some(ws_url) = target.web_socket_debugger_url.as_deref() {
                s.spawn(move || {
                    let _ = wait_for_document_complete(ws_url, READY_STATE_TIMEOUT);
                });
            }
        }
    });

    let Some(state) = load_active_state(active_state_path)? else {
        return Ok(ShimReport {
            port,
            injected_targets: 0,
            had_active_theme: false,
        });
    };

    let summary = inject_theme_all(
        &state.compiled_css,
        Some(state.cached_image_path.as_path()),
        port,
        DEFAULT_PORT_END,
    );
    Ok(ShimReport {
        port,
        injected_targets: summary.succeeded,
        had_active_theme: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{save_active_state, ActiveThemeState};
    use serde_json::{json, Value};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use tungstenite::{accept, Message};

    #[test]
    fn inject_theme_all_sends_page_add_script_on_new_document_and_runtime_evaluate() {
        let ws_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ws_port = ws_listener.local_addr().unwrap().port();
        let ws_url = format!("ws://127.0.0.1:{ws_port}/devtools/page/MAIN");

        let http_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let http_port = http_listener.local_addr().unwrap().port();

        let ws_url_for_http = ws_url.clone();
        let http_handle = thread::spawn(move || {
            if let Ok((mut stream, _)) = http_listener.accept() {
                let mut buf = [0u8; 512];
                let _ = stream.read(&mut buf);
                let json_body = format!(
                    r#"[{{"id":"MAIN","type":"page","title":"Antigravity","url":"https://127.0.0.1:63200/","webSocketDebuggerUrl":"{ws_url_for_http}"}}]"#
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    json_body.len(),
                    json_body
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        let ws_handle = thread::spawn(move || {
            let mut methods = Vec::new();
            let (stream, _) = ws_listener.accept().unwrap();
            let mut ws = accept(stream).unwrap();
            while let Ok(msg) = ws.read() {
                if let Message::Text(text) = msg {
                    let parsed: Value = serde_json::from_str(text.as_ref()).unwrap();
                    let id = parsed["id"].as_i64().unwrap();
                    let method = parsed["method"].as_str().unwrap().to_string();
                    methods.push(method.clone());
                    if method == "Runtime.evaluate" {
                        let reply = json!({
                            "id": id,
                            "result": { "result": { "type": "boolean", "value": true } }
                        });
                        let _ = ws.send(Message::Text(reply.to_string()));
                        let _ = ws.close(None);
                        break;
                    } else {
                        let reply = json!({
                            "id": id,
                            "result": { "identifier": "1" }
                        });
                        let _ = ws.send(Message::Text(reply.to_string()));
                    }
                }
            }
            methods
        });

        let dir = std::env::temp_dir().join(format!("ats_shim_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let state_path = dir.join("active.json");
        let cached_webp = dir.join("cached.webp");
        std::fs::write(&cached_webp, b"RIFF\x00\x00\x00\x00WEBPVP8 ").unwrap();

        let state = ActiveThemeState {
            image_path: PathBuf::from("meo.jpg"),
            cached_image_path: cached_webp.clone(),
            mode: "dark".to_string(),
            blur_radius: 0,
            chat_opacity: 0.52,
            code_opacity: 0.62,
            code_theme: "native".to_string(),
            accent_hex: "#2681fe".to_string(),
            surface_tint_rgba: "rgba(15, 26, 6, 0.68)".to_string(),
            text_primary: "#f3f5f9".to_string(),
            text_muted: "#b8c2d1".to_string(),
            compiled_css: ":root { --ats-bg-image: url('file:///cached.webp'); }".to_string(),
        };
        save_active_state(&state_path, &state).unwrap();

        let loaded = load_active_state(&state_path).unwrap().unwrap();
        let summary = inject_theme_all(
            &loaded.compiled_css,
            Some(loaded.cached_image_path.as_path()),
            http_port,
            http_port,
        );
        assert_eq!(summary.discovered, 1);
        assert_eq!(summary.succeeded, 1);

        let methods = ws_handle.join().unwrap();
        let _ = http_handle.join();
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(
            methods,
            vec![
                "Page.enable",
                "Page.addScriptToEvaluateOnNewDocument",
                "Runtime.evaluate"
            ]
        );
    }
}
