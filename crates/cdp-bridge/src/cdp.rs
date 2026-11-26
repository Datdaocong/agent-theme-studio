//! Sync WebSocket CDP evaluation and idempotent CSS / Shadow DOM Drawer injection.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{connect, Message};

use crate::discovery::{discover_targets, CdpTarget};
use crate::CdpBridgeError;

/// Fixed DOM id for the injected theme `<style>` element.
pub const STYLE_ELEMENT_ID: &str = "ats-injected-theme";

/// Summary of a broadcast injection/removal operation across discovered CDP targets.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InjectionSummary {
    pub discovered: usize,
    pub succeeded: usize,
    pub errors: Vec<String>,
}

/// Encodes raw bytes into standard Base64 without external dependencies.
#[must_use]
pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn infer_mime_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        _ => "image/webp",
    }
}

/// Embedded Shadow DOM Settings Drawer (`assets/drawer.js`) for persistent reload re-mounting.
pub const EMBEDDED_DRAWER_JS: &str = include_str!("../../../assets/drawer.js");

/// Evaluates a JavaScript expression on a CDP WebSocket target using blocking I/O.
pub fn evaluate_js(ws_url: &str, expression: &str) -> Result<Value, CdpBridgeError> {
    evaluate_cdp_commands(ws_url, expression, false)
}

/// Registers `expression` via `Page.addScriptToEvaluateOnNewDocument` so every reload/navigation
/// automatically re-applies the Blob wallpaper, `<style id="ats-injected-theme">`, and Shadow DOM Drawer,
/// and also immediately executes `Runtime.evaluate` on the current document.
pub fn evaluate_and_persist_js(ws_url: &str, expression: &str) -> Result<Value, CdpBridgeError> {
    evaluate_cdp_commands(ws_url, expression, true)
}

fn evaluate_cdp_commands(
    ws_url: &str,
    expression: &str,
    persist_on_new_doc: bool,
) -> Result<Value, CdpBridgeError> {
    let (mut socket, _) = connect(ws_url).map_err(|e| CdpBridgeError::WebSocket {
        url: ws_url.to_string(),
        reason: e.to_string(),
    })?;

    if let MaybeTlsStream::Plain(stream) = socket.get_mut() {
        let _ = stream.set_read_timeout(Some(Duration::from_millis(2000)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(2000)));
    }

    let eval_id = if persist_on_new_doc {
        let page_enable = json!({
            "id": 1,
            "method": "Page.enable",
            "params": {}
        });
        let add_script = json!({
            "id": 2,
            "method": "Page.addScriptToEvaluateOnNewDocument",
            "params": {
                "source": expression
            }
        });
        let _ = socket.send(Message::Text(page_enable.to_string()));
        let _ = socket.send(Message::Text(add_script.to_string()));
        3i64
    } else {
        1i64
    };

    let request = json!({
        "id": eval_id,
        "method": "Runtime.evaluate",
        "params": {
            "expression": expression,
            "returnByValue": true,
            "awaitPromise": true
        }
    });

    socket
        .send(Message::Text(request.to_string()))
        .map_err(|e| CdpBridgeError::WebSocket {
            url: ws_url.to_string(),
            reason: e.to_string(),
        })?;

    for _ in 0..64 {
        let msg = socket.read().map_err(|e| CdpBridgeError::WebSocket {
            url: ws_url.to_string(),
            reason: e.to_string(),
        })?;

        match msg {
            Message::Text(text) => {
                let val: Value =
                    serde_json::from_str(text.as_ref()).map_err(|e| CdpBridgeError::WebSocket {
                        url: ws_url.to_string(),
                        reason: e.to_string(),
                    })?;

                if val.get("id").and_then(Value::as_i64) == Some(eval_id) {
                    let _ = socket.close(None);
                    if let Some(err) = val.get("error") {
                        return Err(CdpBridgeError::CdpEval(err.to_string()));
                    }
                    if let Some(exc) = val.pointer("/result/exceptionDetails") {
                        return Err(CdpBridgeError::CdpEval(exc.to_string()));
                    }
                    return Ok(val);
                }
            }
            Message::Close(_) => break,
            Message::Ping(payload) => {
                let _ = socket.send(Message::Pong(payload));
            }
            _ => {}
        }
    }

    Err(CdpBridgeError::WebSocket {
        url: ws_url.to_string(),
        reason: "did not receive matching Runtime.evaluate response".to_string(),
    })
}

/// Polls `document.readyState === 'complete'` (and `#root` mount if `#root` exists) on `ws_url`
/// up to `timeout` (e.g. 3 seconds) so `--shim` does not inject before React/Electron finishes mounting.
pub fn wait_for_document_complete(ws_url: &str, timeout: Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    let check_expr = "(() => {\
        if (document.readyState !== 'complete' || !document.body) return false;\
        const root = document.getElementById('root');\
        return !root || root.childElementCount > 0;\
    })()";
    let mut ready_state_only = false;
    loop {
        if let Ok(resp) = evaluate_js(ws_url, check_expr) {
            if resp
                .pointer("/result/result/value")
                .and_then(Value::as_bool)
                == Some(true)
            {
                return true;
            }
        }
        if let Ok(resp) = evaluate_js(ws_url, "document.readyState === 'complete'") {
            if resp
                .pointer("/result/result/value")
                .and_then(Value::as_bool)
                == Some(true)
            {
                ready_state_only = true;
            }
        }
        if std::time::Instant::now() >= deadline {
            return ready_state_only;
        }
        std::thread::sleep(Duration::from_millis(75));
    }
}

/// Builds an idempotent JS snippet that creates or replaces `<style id="ats-injected-theme">`.
#[must_use]
pub fn build_inject_css_script(css: &str) -> String {
    build_inject_css_with_blob_script(css, None)
}

/// Builds an idempotent JS snippet that injects `<style id="ats-injected-theme">` and, if cached
/// image bytes are available, creates an in-browser `Blob` + `URL.createObjectURL(blob)` and binds
/// `--ats-bg-image: url("blob:...")` on `:root` (`document.documentElement`).
#[must_use]
pub fn build_inject_css_with_blob_script(css: &str, cached_image_path: Option<&Path>) -> String {
    let escaped_css = serde_json::to_string(css).unwrap_or_else(|_| "\"\"".to_string());
    let escaped_id = serde_json::to_string(STYLE_ELEMENT_ID)
        .unwrap_or_else(|_| "\"ats-injected-theme\"".to_string());

    let blob_hydration = cached_image_path
        .and_then(|path| fs::read(path).ok().map(|bytes| (infer_mime_type(path), bytes)))
        .map(|(mime, bytes)| {
            let b64 = encode_base64(&bytes);
            format!(
                "try {{\
                    let blobUrl = window.__ATS_BG_BLOB_URL__;\
                    if (!blobUrl) {{\
                        const bin = atob(\"{b64}\");\
                        const len = bin.length;\
                        const arr = new Uint8Array(len);\
                        for (let i = 0; i < len; i++) arr[i] = bin.charCodeAt(i);\
                        const blob = new Blob([arr], {{ type: \"{mime}\" }});\
                        blobUrl = URL.createObjectURL(blob);\
                        window.__ATS_BG_BLOB_URL__ = blobUrl;\
                    }}\
                    const blobCssValue = 'url(\"' + blobUrl + '\")';\
                    const hydratedCss = cssText.replace(/--ats-bg-image:\\s*url\\([^)]+\\)\\s*;/, '--ats-bg-image: ' + blobCssValue + ' !important;');\
                    if (el.textContent !== hydratedCss) el.textContent = hydratedCss;\
                    document.documentElement.style.setProperty('--ats-bg-image', blobCssValue, 'important');\
                }} catch (_e) {{\
                    if (el.textContent !== cssText) el.textContent = cssText;\
                }}"
            )
        })
        .unwrap_or_else(|| "if (el.textContent !== cssText) el.textContent = cssText;".to_string());

    format!(
        "(() => {{\
            if (window.__ATS_BG_BLOB_URL__) {{\
                try {{ URL.revokeObjectURL(window.__ATS_BG_BLOB_URL__); }} catch (_e) {{}}\
                window.__ATS_BG_BLOB_URL__ = null;\
            }}\
            const applyTheme = () => {{\
                const root = document.head || document.documentElement;\
                if (!root) return false;\
                const id = {escaped_id};\
                const cssText = {escaped_css};\
                let el = document.getElementById(id);\
                if (!el) {{\
                    el = document.createElement('style');\
                    el.id = id;\
                    root.appendChild(el);\
                }}\
                {blob_hydration}\
                const discoverShells = () => {{\
                    try {{\
                        if (!document.body) return;\
                        const vw = Math.max(window.innerWidth || 0, 300);\
                        const vh = Math.max(window.innerHeight || 0, 300);\
                        const excluded = new Set(['PRE', 'CODE', 'ARTICLE', 'ASIDE', 'NAV', 'HEADER', 'AGENT-THEME-STUDIO-ROOT', 'SCRIPT', 'STYLE']);\
                        const mains = document.querySelectorAll('main, [role=\"main\"], [data-testid=\"conversation-view\"], [data-testid*=\"thread\"]');\
                        mains.forEach((m) => {{\
                            let cur = m;\
                            while (cur && cur !== document.body && cur !== document.documentElement) {{\
                                if (!excluded.has(cur.tagName) && cur.getAttribute('role') !== 'dialog') {{\
                                    cur.setAttribute('data-ats-transparent-shell', '1');\
                                }}\
                                cur = cur.parentElement;\
                            }}\
                        }});\
                        const walk = (node, depth) => {{\
                            if (!node || depth > 4 || !node.children) return;\
                            for (let i = 0; i < node.children.length; i++) {{\
                                const child = node.children[i];\
                                if (!child || excluded.has(child.tagName)) continue;\
                                const role = child.getAttribute('role');\
                                if (role === 'dialog' || role === 'navigation' || role === 'complementary') continue;\
                                const tid = (child.getAttribute('data-testid') || '').toLowerCase();\
                                if (tid.includes('message') || tid.includes('response') || tid.includes('composer') || tid.includes('sidebar')) continue;\
                                const rect = child.getBoundingClientRect();\
                                if (rect.width >= vw * 0.55 && rect.height >= vh * 0.70) {{\
                                    child.setAttribute('data-ats-transparent-shell', '1');\
                                    walk(child, depth + 1);\
                                }}\
                            }}\
                        }};\
                        walk(document.body, 0);\
                        document.querySelectorAll('.bg-surface').forEach((node) => {{\
                            if (!node.closest('article, aside, nav, pre, code, [role=\"dialog\"]')) {{\
                                node.setAttribute('data-ats-transparent-shell', '1');\
                            }}\
                        }});\
                    }} catch (_e) {{}}\
                }};\
                discoverShells();\
                const existingHost = document.querySelector('agent-theme-studio-root');\
                if (existingHost && (!existingHost.shadowRoot || !existingHost.shadowRoot.querySelector('.ats-resizer'))) {{\
                    existingHost.remove();\
                    window.__ATS_DRAWER__ = null;\
                }}\
                if (!window.__ATS_DRAWER__ && document.documentElement) {{\
                    try {{ {drawer_js} }} catch (_e) {{}}\
                }}\
                if (!window.__ATS_OBSERVER__ && document.documentElement) {{\
                    const obs = new MutationObserver(() => {{\
                        if (!document.getElementById(id)) {{\
                            applyTheme();\
                        }} else {{\
                            discoverShells();\
                            if (window.__ATS_BG_BLOB_URL__) {{\
                                const cur = document.documentElement.style.getPropertyValue('--ats-bg-image');\
                                const expected = 'url(\"' + window.__ATS_BG_BLOB_URL__ + '\")';\
                                if (cur !== expected) {{\
                                    document.documentElement.style.setProperty('--ats-bg-image', expected, 'important');\
                                }}\
                            }}\
                        }}\
                    }});\
                    obs.observe(document.documentElement, {{ childList: true, subtree: true, attributes: true, attributeFilter: ['style', 'class'] }});\
                    window.__ATS_OBSERVER__ = obs;\
                }}\
                return true;\
            }};\
            if (!applyTheme()) {{\
                window.addEventListener('DOMContentLoaded', applyTheme, {{ once: true }});\
            }} else {{\
                window.addEventListener('DOMContentLoaded', applyTheme, {{ once: true }});\
                window.addEventListener('load', applyTheme, {{ once: true }});\
            }}\
            return true;\
        }})()",
        drawer_js = EMBEDDED_DRAWER_JS
    )
}

/// Builds a JS snippet that removes `<style id="ats-injected-theme">` without restarting the app.
#[must_use]
pub fn build_remove_css_script() -> String {
    let escaped_id = serde_json::to_string(STYLE_ELEMENT_ID)
        .unwrap_or_else(|_| "\"ats-injected-theme\"".to_string());
    format!(
        "(() => {{\
            if (window.__ATS_OBSERVER__) {{\
                try {{ window.__ATS_OBSERVER__.disconnect(); }} catch (_e) {{}}\
                window.__ATS_OBSERVER__ = null;\
            }}\
            const el = document.getElementById({escaped_id});\
            if (el) el.remove();\
            if (window.__ATS_BG_BLOB_URL__) {{\
                URL.revokeObjectURL(window.__ATS_BG_BLOB_URL__);\
                window.__ATS_BG_BLOB_URL__ = null;\
            }}\
            document.documentElement.style.removeProperty('--ats-bg-image');\
            document.documentElement.style.removeProperty('--ats-chat-opacity');\
            document.documentElement.style.removeProperty('--ats-code-opacity');\
            document.querySelectorAll('[data-ats-transparent-shell]').forEach((n) => n.removeAttribute('data-ats-transparent-shell'));\
            if (window.__ATS_DRAWER__ && typeof window.__ATS_DRAWER__.updateState === 'function') {{\
                window.__ATS_DRAWER__.updateState(null);\
            }}\
            return true;\
        }})()"
    )
}

/// Builds a JS snippet that mounts the Shadow DOM Drawer (if needed) and opens it to `tab`.
#[must_use]
pub fn build_open_drawer_script(drawer_js: &str, tab: Option<&str>, state_json: &Value) -> String {
    let tab_json = match tab {
        Some(t) => serde_json::to_string(t).unwrap_or_else(|_| "\"image\"".to_string()),
        None => "\"image\"".to_string(),
    };
    let state_serialized = serde_json::to_string(state_json).unwrap_or_else(|_| "null".to_string());
    format!(
        "(() => {{\
            const existingHost = document.querySelector('agent-theme-studio-root');\
            if (existingHost && (!existingHost.shadowRoot || !existingHost.shadowRoot.getElementById('ats-preset-grid') || !existingHost.shadowRoot.querySelector('.ats-resizer'))) {{\
                existingHost.remove();\
                window.__ATS_DRAWER__ = null;\
            }}\
            if (!window.__ATS_DRAWER__) {{\
                {drawer_js}\
            }}\
            if (window.__ATS_DRAWER__ && typeof window.__ATS_DRAWER__.open === 'function') {{\
                window.__ATS_DRAWER__.open({{ tab: {tab_json}, state: {state_serialized} }});\
            }}\
            return true;\
        }})()"
    )
}

/// Injects compiled CSS into all discovered page targets in `port_start..=port_end`.
#[must_use]
pub fn inject_css_all(css: &str, port_start: u16, port_end: u16) -> InjectionSummary {
    let script = build_inject_css_script(css);
    broadcast_script(&script, port_start, port_end)
}

/// Builds an idempotent JS snippet that injects `<style id="ats-injected-theme">` and streams
/// the 4K/720p pre-baked wallpaper from an ephemeral local HTTP endpoint (`http://127.0.0.1:<temp_port>/bg.webp`)
/// via `fetch(...).then(r => r.blob()).then(URL.createObjectURL)` without blocking V8.
#[must_use]
pub fn build_inject_css_with_ephemeral_url_script(css: &str, http_url: Option<&str>) -> String {
    let escaped_css = serde_json::to_string(css).unwrap_or_else(|_| "\"\"".to_string());
    let escaped_id = serde_json::to_string(STYLE_ELEMENT_ID)
        .unwrap_or_else(|_| "\"ats-injected-theme\"".to_string());

    let fetch_hydration = http_url
        .map(|url| {
            format!(
                "if (el.textContent !== cssText) el.textContent = cssText;\
                const hydratePromise = fetch(\"{url}\", {{ cache: \"no-store\" }})\
                    .then((r) => {{\
                        if (!r.ok) throw new Error(\"HTTP \" + r.status);\
                        return r.blob();\
                    }})\
                    .then((blob) => {{\
                        if (window.__ATS_BG_BLOB_URL__) {{\
                            try {{ URL.revokeObjectURL(window.__ATS_BG_BLOB_URL__); }} catch (_e) {{}}\
                        }}\
                        const blobUrl = URL.createObjectURL(blob);\
                        window.__ATS_BG_BLOB_URL__ = blobUrl;\
                        const blobCssValue = 'url(\"' + blobUrl + '\")';\
                        const hydratedCss = cssText.replace(/--ats-bg-image:\\s*url\\([^)]+\\)\\s*;/, '--ats-bg-image: ' + blobCssValue + ' !important;');\
                        if (el.textContent !== hydratedCss) el.textContent = hydratedCss;\
                        document.documentElement.style.setProperty('--ats-bg-image', blobCssValue, 'important');\
                        if (window.__ATS_DRAWER__ && typeof window.__ATS_DRAWER__.updateState === 'function') {{\
                            const thumb = document.querySelector('agent-theme-studio-root')?.shadowRoot?.getElementById('ats-thumb');\
                            if (thumb) thumb.src = blobUrl;\
                        }}\
                        return true;\
                    }})\
                    .catch(() => true);"
            )
        })
        .unwrap_or_else(|| {
            "if (el.textContent !== cssText) el.textContent = cssText;\
             const hydratePromise = Promise.resolve(true);"
                .to_string()
        });

    format!(
        "(() => {{\
            const applyTheme = () => {{\
                const root = document.head || document.documentElement;\
                if (!root) return Promise.resolve(false);\
                const id = {escaped_id};\
                const cssText = {escaped_css};\
                let el = document.getElementById(id);\
                if (!el) {{\
                    el = document.createElement('style');\
                    el.id = id;\
                    root.appendChild(el);\
                }}\
                {fetch_hydration}\
                const discoverShells = () => {{\
                    try {{\
                        if (!document.body) return;\
                        const vw = Math.max(window.innerWidth || 0, 300);\
                        const vh = Math.max(window.innerHeight || 0, 300);\
                        const excluded = new Set(['PRE', 'CODE', 'ARTICLE', 'ASIDE', 'NAV', 'HEADER', 'AGENT-THEME-STUDIO-ROOT', 'SCRIPT', 'STYLE']);\
                        const mains = document.querySelectorAll('main, [role=\"main\"], [data-testid=\"conversation-view\"], [data-testid*=\"thread\"]');\
                        mains.forEach((m) => {{\
                            let cur = m;\
                            while (cur && cur !== document.body && cur !== document.documentElement) {{\
                                if (!excluded.has(cur.tagName) && cur.getAttribute('role') !== 'dialog') {{\
                                    cur.setAttribute('data-ats-transparent-shell', '1');\
                                }}\
                                cur = cur.parentElement;\
                            }}\
                        }});\
                        const walk = (node, depth) => {{\
                            if (!node || depth > 4 || !node.children) return;\
                            for (let i = 0; i < node.children.length; i++) {{\
                                const child = node.children[i];\
                                if (!child || excluded.has(child.tagName)) continue;\
                                const role = child.getAttribute('role');\
                                if (role === 'dialog' || role === 'navigation' || role === 'complementary') continue;\
                                const tid = (child.getAttribute('data-testid') || '').toLowerCase();\
                                if (tid.includes('message') || tid.includes('response') || tid.includes('composer') || tid.includes('sidebar')) continue;\
                                const rect = child.getBoundingClientRect();\
                                if (rect.width >= vw * 0.55 && rect.height >= vh * 0.70) {{\
                                    child.setAttribute('data-ats-transparent-shell', '1');\
                                    walk(child, depth + 1);\
                                }}\
                            }}\
                        }};\
                        walk(document.body, 0);\
                        document.querySelectorAll('.bg-surface').forEach((node) => {{\
                            if (!node.closest('article, aside, nav, pre, code, [role=\"dialog\"]')) {{\
                                node.setAttribute('data-ats-transparent-shell', '1');\
                            }}\
                        }});\
                    }} catch (_e) {{}}\
                }};\
                discoverShells();\
                const existingHost = document.querySelector('agent-theme-studio-root');\
                if (existingHost && (!existingHost.shadowRoot || !existingHost.shadowRoot.querySelector('.ats-resizer'))) {{\
                    existingHost.remove();\
                    window.__ATS_DRAWER__ = null;\
                }}\
                if (!window.__ATS_DRAWER__ && document.documentElement) {{\
                    try {{ {drawer_js} }} catch (_e) {{}}\
                }}\
                if (!window.__ATS_OBSERVER__ && document.documentElement) {{\
                    const obs = new MutationObserver(() => {{\
                        if (!document.getElementById(id)) {{\
                            applyTheme();\
                        }} else {{\
                            discoverShells();\
                            if (window.__ATS_BG_BLOB_URL__) {{\
                                const cur = document.documentElement.style.getPropertyValue('--ats-bg-image');\
                                const expected = 'url(\"' + window.__ATS_BG_BLOB_URL__ + '\")';\
                                if (cur !== expected) {{\
                                    document.documentElement.style.setProperty('--ats-bg-image', expected, 'important');\
                                }}\
                            }}\
                        }}\
                    }});\
                    obs.observe(document.documentElement, {{ childList: true, subtree: true, attributes: true, attributeFilter: ['style', 'class'] }});\
                    window.__ATS_OBSERVER__ = obs;\
                }}\
                return hydratePromise;\
            }};\
            const p = applyTheme();\
            window.addEventListener('DOMContentLoaded', () => {{ applyTheme(); }}, {{ once: true }});\
            window.addEventListener('load', () => {{ applyTheme(); }}, {{ once: true }});\
            return p;\
        }})()",
        drawer_js = EMBEDDED_DRAWER_JS
    )
}

/// Injects compiled CSS and hydrates `--ats-bg-image` with an in-browser Blob URL streamed from an
/// ephemeral local HTTP server (`127.0.0.1:0/bg.webp`) created from `cached_image_path`.
/// Also registers the script via `Page.addScriptToEvaluateOnNewDocument` so reloads/navigations persist the theme.
#[must_use]
pub fn inject_theme_all(
    css: &str,
    cached_image_path: Option<&Path>,
    port_start: u16,
    port_end: u16,
) -> InjectionSummary {
    if let Some(path) = cached_image_path {
        if let Ok(image_bytes) = fs::read(path) {
            if let Ok(listener) = TcpListener::bind("127.0.0.1:0") {
                let _ = listener.set_nonblocking(true);
                if let Ok(local_addr) = listener.local_addr() {
                    let temp_port = local_addr.port();
                    let mime = infer_mime_type(path);
                    let http_url = format!("http://127.0.0.1:{temp_port}/bg.webp");
                    let script = build_inject_css_with_ephemeral_url_script(css, Some(&http_url));
                    let done = AtomicBool::new(false);

                    return std::thread::scope(|s| {
                        let bytes_ref = &image_bytes;
                        let done_ref = &done;
                        s.spawn(move || {
                            let max_deadline = Instant::now() + Duration::from_millis(2500);
                            let mut grace_deadline: Option<Instant> = None;
                            loop {
                                match listener.accept() {
                                    Ok((mut stream, _)) => {
                                        let _ = stream.set_nonblocking(false);
                                        let _ = stream
                                            .set_read_timeout(Some(Duration::from_millis(200)));
                                        let _ = stream
                                            .set_write_timeout(Some(Duration::from_millis(1000)));
                                        let mut req_buf = [0u8; 1024];
                                        let n = stream.read(&mut req_buf).unwrap_or(0);
                                        let req_str = String::from_utf8_lossy(&req_buf[..n]);
                                        if req_str.starts_with("OPTIONS ") {
                                            let preflight = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, OPTIONS\r\nAccess-Control-Allow-Headers: *\r\nAccess-Control-Allow-Private-Network: true\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                                            let _ = stream.write_all(preflight.as_bytes());
                                        } else {
                                            let header = format!(
                                                "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Private-Network: true\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                                bytes_ref.len()
                                            );
                                            let _ = stream.write_all(header.as_bytes());
                                            let _ = stream.write_all(bytes_ref);
                                        }
                                        let _ = stream.flush();
                                    }
                                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                                        if done_ref.load(Ordering::Acquire) {
                                            let gd = *grace_deadline.get_or_insert_with(|| {
                                                Instant::now() + Duration::from_millis(30)
                                            });
                                            if Instant::now() >= gd {
                                                break;
                                            }
                                        }
                                        if Instant::now() >= max_deadline {
                                            break;
                                        }
                                        std::thread::sleep(Duration::from_millis(2));
                                    }
                                    Err(_) => break,
                                }
                            }
                        });

                        let summary =
                            broadcast_script_with_mode(&script, port_start, port_end, true);
                        done.store(true, Ordering::Release);
                        summary
                    });
                }
            }
        }
    }

    let script = build_inject_css_with_blob_script(css, cached_image_path);
    broadcast_script_with_mode(&script, port_start, port_end, true)
}

/// Removes the injected theme `<style>` from all discovered page targets in `port_start..=port_end`.
#[must_use]
pub fn remove_css_all(port_start: u16, port_end: u16) -> InjectionSummary {
    let script = build_remove_css_script();
    broadcast_script(&script, port_start, port_end)
}

/// Builds a JS snippet that mounts the Shadow DOM Drawer (if needed) without opening it,
/// so keyboard shortcuts (`Alt+Shift+T`) are active immediately.
#[must_use]
pub fn build_mount_drawer_script(drawer_js: &str, state_json: &Value) -> String {
    let state_serialized = serde_json::to_string(state_json).unwrap_or_else(|_| "null".to_string());
    format!(
        "(() => {{\
            const mount = () => {{\
                if (!document.documentElement) return false;\
                const existingHost = document.querySelector('agent-theme-studio-root');\
                if (existingHost && (!existingHost.shadowRoot || !existingHost.shadowRoot.getElementById('ats-preset-grid') || !existingHost.shadowRoot.querySelector('.ats-resizer'))) {{\
                    existingHost.remove();\
                    window.__ATS_DRAWER__ = null;\
                }}\
                if (!window.__ATS_DRAWER__) {{\
                    try {{ {drawer_js} }} catch (_e) {{}}\
                }}\
                if (window.__ATS_DRAWER__ && typeof window.__ATS_DRAWER__.updateState === 'function') {{\
                    window.__ATS_DRAWER__.updateState({state_serialized});\
                }}\
                return true;\
            }};\
            if (!mount()) {{\
                window.addEventListener('DOMContentLoaded', mount, {{ once: true }});\
            }}\
            return true;\
        }})()"
    )
}

/// Mounts and opens the Shadow DOM Drawer on all discovered page targets in `port_start..=port_end`.
#[must_use]
pub fn open_drawer_all(
    drawer_js: &str,
    tab: Option<&str>,
    state_json: &Value,
    port_start: u16,
    port_end: u16,
) -> InjectionSummary {
    let script = build_open_drawer_script(drawer_js, tab, state_json);
    broadcast_script(&script, port_start, port_end)
}

/// Mounts the Shadow DOM Drawer (and keyboard shortcut) on all discovered page targets without opening it,
/// and registers it via `Page.addScriptToEvaluateOnNewDocument` so reloads preserve the shortcut.
#[must_use]
pub fn mount_drawer_all(
    drawer_js: &str,
    state_json: &Value,
    port_start: u16,
    port_end: u16,
) -> InjectionSummary {
    let script = build_mount_drawer_script(drawer_js, state_json);
    broadcast_script_with_mode(&script, port_start, port_end, true)
}

fn broadcast_script(script: &str, port_start: u16, port_end: u16) -> InjectionSummary {
    broadcast_script_with_mode(script, port_start, port_end, false)
}

fn broadcast_script_with_mode(
    script: &str,
    port_start: u16,
    port_end: u16,
    persist_on_new_doc: bool,
) -> InjectionSummary {
    let targets: Vec<CdpTarget> = discover_targets(port_start, port_end)
        .into_iter()
        .filter(|t| {
            t.target_type.eq_ignore_ascii_case("page")
                && t.web_socket_debugger_url
                    .as_deref()
                    .is_some_and(|u| !u.is_empty())
        })
        .collect();

    let mut summary = InjectionSummary {
        discovered: targets.len(),
        succeeded: 0,
        errors: Vec::new(),
    };

    if targets.is_empty() {
        return summary;
    }

    let results: Vec<Result<(), String>> = std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(targets.len());
        for target in &targets {
            let handle = s.spawn(move || {
                let Some(ws_url) = target.web_socket_debugger_url.as_deref() else {
                    return Err(format!("{}: missing webSocketDebuggerUrl", target.url));
                };
                let res = if persist_on_new_doc {
                    evaluate_and_persist_js(ws_url, script)
                } else {
                    evaluate_js(ws_url, script)
                };
                match res {
                    Ok(_) => Ok(()),
                    Err(err) => Err(format!("{}: {err}", target.url)),
                }
            });
            handles.push(handle);
        }

        let mut out = Vec::with_capacity(handles.len());
        for h in handles {
            out.push(
                h.join()
                    .unwrap_or_else(|_| Err("target injection thread panicked".to_string())),
            );
        }
        out
    });

    for res in results {
        match res {
            Ok(()) => summary.succeeded += 1,
            Err(err) => summary.errors.push(err),
        }
    }

    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use tungstenite::accept;

    #[test]
    fn discovery_and_idempotent_css_injection_against_mock_cdp() {
        let ws_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ws_port = ws_listener.local_addr().unwrap().port();
        let ws_url = format!("ws://127.0.0.1:{ws_port}/devtools/page/TEST1");

        let http_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let http_port = http_listener.local_addr().unwrap().port();

        let ws_url_for_http = ws_url.clone();
        let http_handle = thread::spawn(move || {
            for _ in 0..2 {
                if let Ok((mut stream, _)) = http_listener.accept() {
                    let mut buf = [0u8; 512];
                    let _ = stream.read(&mut buf);
                    let json_body = format!(
                        r#"[
                            {{"id":"DEV","type":"page","title":"DevTools","url":"devtools://devtools/bundled/inspector.html","webSocketDebuggerUrl":"ws://127.0.0.1:{ws_port}/devtools/page/DEV"}},
                            {{"id":"TEST1","type":"page","title":"Agent App","url":"https://app.local/","webSocketDebuggerUrl":"{ws_url_for_http}"}}
                        ]"#
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        json_body.len(),
                        json_body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                }
            }
        });

        let ws_handle = thread::spawn(move || {
            let mut captured = Vec::new();
            for _ in 0..2 {
                let (stream, _) = ws_listener.accept().unwrap();
                let mut ws = accept(stream).unwrap();
                while let Ok(msg) = ws.read() {
                    if let Message::Text(text) = msg {
                        let parsed: Value = serde_json::from_str(text.as_ref()).unwrap();
                        let id = parsed["id"].as_i64().unwrap();
                        let method = parsed["method"].as_str().unwrap_or("");
                        if method == "Runtime.evaluate" {
                            let expr = parsed["params"]["expression"].as_str().unwrap().to_string();
                            captured.push(expr);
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
            }
            captured
        });

        let inject_summary = inject_css_all("body { color: #fff; }", http_port, http_port);
        assert_eq!(inject_summary.discovered, 1);
        assert_eq!(inject_summary.succeeded, 1);
        assert!(inject_summary.errors.is_empty());

        let remove_summary = remove_css_all(http_port, http_port);
        assert_eq!(remove_summary.discovered, 1);
        assert_eq!(remove_summary.succeeded, 1);

        let captured = ws_handle.join().unwrap();
        let _ = http_handle.join();

        assert_eq!(captured.len(), 2);
        assert!(captured[0].contains("ats-injected-theme"));
        assert!(captured[0].contains("body { color: #fff; }"));
        assert!(captured[1].contains("ats-injected-theme"));
        assert!(captured[1].contains(".remove()"));
    }
}
