//! Persistence for active theme state in `~/.agent-theme/active.json`.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::CdpBridgeError;

/// Active theme snapshot persisted for `--shim` auto-reapply and partial updates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveThemeState {
    pub image_path: PathBuf,
    pub cached_image_path: PathBuf,
    pub mode: String,
    pub blur_radius: u32,
    pub chat_opacity: f32,
    #[serde(default = "default_code_opacity")]
    pub code_opacity: f32,
    pub code_theme: String,
    pub accent_hex: String,
    pub surface_tint_rgba: String,
    #[serde(default)]
    pub text_primary: String,
    #[serde(default)]
    pub text_muted: String,
    pub compiled_css: String,
}

const fn default_code_opacity() -> f32 {
    0.62
}

/// Returns `~/.agent-theme/active.json` using standard environment variables.
pub fn default_active_state_path() -> Result<PathBuf, CdpBridgeError> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .filter(|s| !s.is_empty())
        .ok_or(CdpBridgeError::HomeDirectoryNotFound)?;
    Ok(PathBuf::from(home).join(".agent-theme").join("active.json"))
}

/// Saves `ActiveThemeState` atomically-friendly (creating parent directories if needed).
pub fn save_active_state(path: &Path, state: &ActiveThemeState) -> Result<(), CdpBridgeError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| CdpBridgeError::StateIo {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let payload = serde_json::to_vec_pretty(state).map_err(|source| CdpBridgeError::StateJson {
        path: path.to_path_buf(),
        source,
    })?;
    fs::write(path, payload).map_err(|source| CdpBridgeError::StateIo {
        path: path.to_path_buf(),
        source,
    })
}

/// Loads `ActiveThemeState` if present, returning `Ok(None)` when the file does not exist.
pub fn load_active_state(path: &Path) -> Result<Option<ActiveThemeState>, CdpBridgeError> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path).map_err(|source| CdpBridgeError::StateIo {
        path: path.to_path_buf(),
        source,
    })?;
    let state = serde_json::from_slice(&bytes).map_err(|source| CdpBridgeError::StateJson {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(Some(state))
}

/// Deletes `active.json` if it exists.
pub fn clear_active_state(path: &Path) -> Result<(), CdpBridgeError> {
    if path.exists() {
        fs::remove_file(path).map_err(|source| CdpBridgeError::StateIo {
            path: path.to_path_buf(),
            source,
        })?;
    }
    Ok(())
}
