use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct PersistedSettings {
    #[serde(default)]
    pub theme_idx: usize,
    #[serde(default = "default_true")]
    pub dark_mode: bool,
    #[serde(default = "default_zoom")]
    pub zoom_percent: u32,
    #[serde(default)]
    pub selected_font: String,
    #[serde(default = "default_true")]
    pub pause_on_metered: bool,
    #[serde(default)]
    pub upload_limit: u32,
    #[serde(default)]
    pub download_limit: u32,
}

impl Default for PersistedSettings {
    fn default() -> Self {
        Self {
            theme_idx: 0,
            dark_mode: true,
            zoom_percent: 100,
            selected_font: String::new(),
            pause_on_metered: true,
            upload_limit: 0,
            download_limit: 0,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_zoom() -> u32 {
    100
}

pub fn load() -> Option<PersistedSettings> {
    let path = config_path();
    let data = fs::read_to_string(path).ok()?;
    serde_json::from_str(&data).ok()
}

pub fn save(settings: &PersistedSettings) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(data) = serde_json::to_string_pretty(settings) {
        let _ = fs::write(path, data);
    }
}

fn config_path() -> PathBuf {
    let base = if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
    }
    .unwrap_or_else(|| PathBuf::from("."));
    base.join("cloudall").join("gui-settings.json")
}
