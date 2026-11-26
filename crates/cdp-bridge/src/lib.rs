//! Zero-touch Chromium DevTools Protocol (CDP) bridge and `--shim` launcher.
//!
//! Uses purely synchronous `std::net::TcpStream` and sync `tungstenite` WebSockets
//! with zero async runtime dependencies.

pub mod cdp;
pub mod discovery;
pub mod shim;
pub mod state;

use thiserror::Error;

pub use cdp::{
    build_inject_css_script, build_inject_css_with_blob_script, build_mount_drawer_script,
    build_open_drawer_script, build_remove_css_script, encode_base64, evaluate_and_persist_js,
    evaluate_js, inject_css_all, inject_theme_all, mount_drawer_all, open_drawer_all,
    remove_css_all, wait_for_document_complete, InjectionSummary, EMBEDDED_DRAWER_JS,
    STYLE_ELEMENT_ID,
};
pub use discovery::{
    discover_targets, find_first_free_port, CdpTarget, DEFAULT_PORT_END, DEFAULT_PORT_START,
};
pub use shim::{run_shim, ShimReport};
pub use state::{
    clear_active_state, default_active_state_path, load_active_state, save_active_state,
    ActiveThemeState,
};

/// Errors produced by `cdp-bridge`.
#[derive(Debug, Error)]
pub enum CdpBridgeError {
    #[error("unable to locate user home directory for ~/.agent-theme")]
    HomeDirectoryNotFound,
    #[error("state I/O error at '{path}': {source}")]
    StateIo {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("state JSON error at '{path}': {source}")]
    StateJson {
        path: std::path::PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("CDP WebSocket error for '{url}': {reason}")]
    WebSocket { url: String, reason: String },
    #[error("CDP evaluation failed: {0}")]
    CdpEval(String),
    #[error("failed to spawn target application '{path}': {source}")]
    SpawnApp {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("timed out waiting for CDP debug port {port} after {timeout_ms}ms")]
    DebugPortTimeout { port: u16, timeout_ms: u64 },
}
