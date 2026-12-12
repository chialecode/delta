//! Shell settings persistence (`<data_dir>/settings/layout.json` and `shell-state.json`) with
//! atomic writes, channel data isolation, and corrupt-file recovery (`D-37`, `D-43`).

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use chrono::Utc;
use delta_app::{BuildChannel, ErrorEnvelope};
use serde::{Deserialize, Serialize};

use crate::tray::CloseAction;

pub const LAYOUT_SCHEMA_VERSION: u32 = 1;
pub const SHELL_STATE_SCHEMA_VERSION: u32 = 1;

/// Persisted shell layout and close-button policy (`<data_dir>/settings/layout.json`).
///
/// Unknown fields from older or future versions are preserved cleanly via `extra` so upgrades
/// never fail to load `close_action`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellLayoutConfig {
    pub version: u32,
    #[serde(default)]
    pub close_action: CloseAction,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl Default for ShellLayoutConfig {
    fn default() -> Self {
        Self {
            version: LAYOUT_SCHEMA_VERSION,
            close_action: CloseAction::default(),
            extra: BTreeMap::new(),
        }
    }
}

pub fn layout_config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("settings").join("layout.json")
}

/// Atomically persist `<data_dir>/settings/layout.json` after verifying channel isolation.
pub fn save_layout_config(
    data_dir: &Path,
    config: &ShellLayoutConfig,
) -> Result<PathBuf, ErrorEnvelope> {
    let path = layout_config_path(data_dir);
    let bytes = serde_json::to_vec_pretty(config)
        .map_err(|e| ErrorEnvelope::new("LAYOUT_SAVE_FAILED", e.to_string(), false))?;
    write_settings_atomic(&path, "layout", &bytes, "LAYOUT_SAVE_FAILED")?;
    Ok(path)
}

/// Load `<data_dir>/settings/layout.json`, falling back to defaults if the file is corrupted or
/// carries an unsupported schema version.
pub fn load_or_default_layout(data_dir: &Path) -> (ShellLayoutConfig, Option<String>) {
    let path = layout_config_path(data_dir);
    if !path.exists() {
        return (ShellLayoutConfig::default(), None);
    }
    let raw = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            return (
                ShellLayoutConfig::default(),
                Some(format!("读取 layout.json 失败 ({e})，已回退默认配置")),
            );
        }
    };
    match serde_json::from_str::<ShellLayoutConfig>(&raw) {
        Ok(cfg) if cfg.version == LAYOUT_SCHEMA_VERSION => (cfg, None),
        Ok(cfg) => (
            ShellLayoutConfig::default(),
            Some(format!(
                "layout.json 版本 ({}) 不受支持，已恢复默认配置",
                cfg.version
            )),
        ),
        Err(e) => (
            ShellLayoutConfig::default(),
            Some(format!("layout.json 解析失败 ({e})，已恢复默认配置")),
        ),
    }
}

/// Persisted shell state snapshot (`<data_dir>/settings/shell-state.json`), flushed atomically
/// before graceful exit and verified across upgrades (`M3-A-04`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellStateSnapshot {
    pub schema_version: u32,
    pub saved_at: String,
    pub pending_state: String,
}

impl ShellStateSnapshot {
    pub fn new(pending_state: impl Into<String>) -> Self {
        Self {
            schema_version: SHELL_STATE_SCHEMA_VERSION,
            saved_at: Utc::now().to_rfc3339(),
            pending_state: pending_state.into(),
        }
    }
}

pub fn shell_state_path(data_dir: &Path) -> PathBuf {
    data_dir.join("settings").join("shell-state.json")
}

pub fn save_shell_state(
    data_dir: &Path,
    snapshot: &ShellStateSnapshot,
) -> Result<PathBuf, ErrorEnvelope> {
    let path = shell_state_path(data_dir);
    let bytes = serde_json::to_vec_pretty(snapshot)
        .map_err(|e| ErrorEnvelope::new("STATE_SAVE_FAILED", e.to_string(), false))?;
    write_settings_atomic(&path, "shell-state", &bytes, "STATE_SAVE_FAILED")?;
    Ok(path)
}

pub fn load_shell_state(data_dir: &Path) -> Option<ShellStateSnapshot> {
    let path = shell_state_path(data_dir);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub(crate) fn write_settings_atomic(
    path: &Path,
    stem: &str,
    bytes: &[u8],
    error_code: &str,
) -> Result<(), ErrorEnvelope> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| ErrorEnvelope::new(error_code, e.to_string(), false))?;
    }
    delta_app::ensure_channel_data_isolation(path, BuildChannel::current())
        .map_err(|e| ErrorEnvelope::new(error_code, e.to_string(), false))?;
    let temporary = path.with_file_name(format!("{stem}-{}.tmp", uuid::Uuid::new_v4().simple()));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(ErrorEnvelope::new(error_code, error.to_string(), true));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::var_os("DELTA_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!(
                "delta_settings_{tag}_{}",
                uuid::Uuid::new_v4().simple()
            ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn layout_defaults_to_minimize_to_tray_and_reads_legacy_json() {
        let tmp = temp_dir("legacy");
        let (default_cfg, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_none());
        assert_eq!(default_cfg.close_action, CloseAction::MinimizeToTray);

        let path = layout_config_path(&tmp);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            serde_json::to_vec_pretty(&json!({
                "version": LAYOUT_SCHEMA_VERSION,
                "active_nav": "nav.overview",
                "locale": "zh_cn"
            }))
            .unwrap(),
        )
        .unwrap();
        let (loaded, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_none());
        assert_eq!(loaded.close_action, CloseAction::MinimizeToTray);

        let mut updated = loaded;
        updated.close_action = CloseAction::Quit;
        save_layout_config(&tmp, &updated).unwrap();
        let (reloaded, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_none());
        assert_eq!(reloaded.close_action, CloseAction::Quit);

        // Corrupt JSON falls back cleanly.
        fs::write(&path, b"{corrupt!!!").unwrap();
        let (recovered, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_some());
        assert_eq!(recovered.close_action, CloseAction::MinimizeToTray);

        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn shell_state_snapshot_roundtrips_atomically() {
        let tmp = temp_dir("state");
        assert!(load_shell_state(&tmp).is_none());
        let snap = ShellStateSnapshot::new("unsaved shell preference");
        save_shell_state(&tmp, &snap).unwrap();
        let loaded = load_shell_state(&tmp).expect("shell state persisted");
        assert_eq!(loaded.pending_state, "unsaved shell preference");
        assert_eq!(loaded.schema_version, SHELL_STATE_SCHEMA_VERSION);
        fs::remove_dir_all(&tmp).unwrap();
    }
}
