//! Configuration loading and filesystem path resolution (technical design §5).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use cloudall_core::{ConflictPolicy, ProviderKind, SyncMode};
use serde::{Deserialize, Serialize};

pub const DEFAULT_LISTEN: &str = "127.0.0.1:47890";

#[derive(Clone, Debug)]
pub struct Paths {
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub state_db: PathBuf,
    pub pairs_dir: PathBuf,
    pub remotes_dir: PathBuf,
    pub trash_dir: PathBuf,
    pub use_keyring: bool,
}

impl Paths {
    pub fn from_env() -> Self {
        if let Some(home) = std::env::var_os("CLOUDALL_HOME") {
            return Self::from_root(PathBuf::from(home));
        }
        let home = default_home();
        let config_dir = env_path("XDG_CONFIG_HOME")
            .unwrap_or_else(|| home.join(".config"))
            .join("cloudall");
        let data_dir = env_path("XDG_DATA_HOME")
            .unwrap_or_else(|| home.join(".local/share"))
            .join("cloudall");
        let mut paths = Self::from_dirs(config_dir, data_dir);
        paths.use_keyring = true;
        paths
    }

    pub fn from_root(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            config_file: root.join("config.toml"),
            data_dir: root.join("data"),
            state_db: root.join("data/state.db"),
            pairs_dir: root.join("data/pairs"),
            remotes_dir: root.join("data/remotes"),
            trash_dir: root.join("data/trash"),
            use_keyring: false,
        }
    }

    pub fn from_dirs(config_dir: PathBuf, data_dir: PathBuf) -> Self {
        Self {
            config_file: config_dir.join("config.toml"),
            state_db: data_dir.join("state.db"),
            pairs_dir: data_dir.join("pairs"),
            remotes_dir: data_dir.join("remotes"),
            trash_dir: data_dir.join("trash"),
            data_dir,
            use_keyring: false,
        }
    }

    pub fn ensure_dirs(&self) -> io::Result<()> {
        if let Some(parent) = self.config_file.parent() {
            fs::create_dir_all(parent)?;
        }
        for dir in [
            &self.data_dir,
            &self.pairs_dir,
            &self.remotes_dir,
            &self.trash_dir,
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn pair_db(&self, pair_id: &str) -> PathBuf {
        self.pairs_dir.join(format!("{pair_id}.db"))
    }

    pub fn remote_root(&self, remote_id: &str) -> PathBuf {
        self.remotes_dir.join(remote_id)
    }
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

fn default_home() -> PathBuf {
    env_path("HOME")
        .or_else(|| env_path("USERPROFILE"))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub daemon: DaemonConfig,
    pub remotes: Vec<RemoteConfig>,
    pub pairs: Vec<PairConfig>,
    #[serde(flatten)]
    pub extra: toml::Table,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            daemon: DaemonConfig::default(),
            remotes: Vec::new(),
            pairs: Vec::new(),
            extra: toml::Table::new(),
        }
    }
}

impl Config {
    pub fn load_or_create(path: &Path) -> io::Result<Self> {
        if !path.exists() {
            let config = Self::default();
            config.save(path)?;
            return Ok(config);
        }
        let raw = fs::read_to_string(path)?;
        toml::from_str(&raw).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid config {}: {error}", path.display()),
            )
        })
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let raw = toml::to_string_pretty(self).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("failed to encode config: {error}"),
            )
        })?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, raw)?;
        fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn remote(&self, id: &str) -> Option<&RemoteConfig> {
        self.remotes.iter().find(|remote| remote.id == id)
    }

    pub fn pair(&self, id: &str) -> Option<&PairConfig> {
        self.pairs.iter().find(|pair| pair.id == id)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DaemonConfig {
    pub log_level: String,
    pub telemetry: bool,
    pub ipc_protocol: String,
    pub max_parallel_transfers: u32,
    pub poll_interval: String,
    pub debounce: String,
    pub temp_suffix: String,
    pub listen: String,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            log_level: "info".to_owned(),
            telemetry: false,
            ipc_protocol: "1.0".to_owned(),
            max_parallel_transfers: 4,
            poll_interval: "5m".to_owned(),
            debounce: "1500ms".to_owned(),
            temp_suffix: ".cloudall-tmp".to_owned(),
            listen: DEFAULT_LISTEN.to_owned(),
        }
    }
}

impl DaemonConfig {
    pub fn poll_interval_ms(&self) -> u64 {
        parse_duration_ms(&self.poll_interval)
            .unwrap_or(300_000)
            .max(50)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RemoteConfig {
    pub id: String,
    pub kind: ProviderKind,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub account: Option<String>,
    #[serde(default)]
    pub endpoint: Option<String>,
    #[serde(default)]
    pub secret_ref: String,
    #[serde(default)]
    pub options: BTreeMap<String, toml::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PairConfig {
    pub id: String,
    pub remote: String,
    pub remote_root: String,
    pub local_root: String,
    pub mode: SyncMode,
    pub conflict_policy: ConflictPolicy,
    pub ignore_file: String,
    pub enabled: bool,
    #[serde(flatten)]
    pub extra: toml::Table,
}

impl Default for PairConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            remote: String::new(),
            remote_root: "/".to_owned(),
            local_root: String::new(),
            mode: SyncMode::Bidirectional,
            conflict_policy: ConflictPolicy::KeepBoth,
            ignore_file: ".cloudallignore".to_owned(),
            enabled: true,
            extra: toml::Table::new(),
        }
    }
}

/// Parses values such as `"50ms"`, `"1500ms"`, `"30s"`, `"5m"`, `"1h"`.
pub fn parse_duration_ms(raw: &str) -> Option<u64> {
    let text = raw.trim().to_ascii_lowercase();
    if text.is_empty() {
        return None;
    }
    let (number, multiplier) = if let Some(value) = text.strip_suffix("ms") {
        (value, 1.0)
    } else if let Some(value) = text.strip_suffix('s') {
        (value, 1000.0)
    } else if let Some(value) = text.strip_suffix('m') {
        (value, 60_000.0)
    } else if let Some(value) = text.strip_suffix('h') {
        (value, 3_600_000.0)
    } else {
        (text.as_str(), 1.0)
    };
    number
        .trim()
        .parse::<f64>()
        .ok()
        .map(|value| (value * multiplier) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_durations() {
        assert_eq!(parse_duration_ms("50ms"), Some(50));
        assert_eq!(parse_duration_ms("1500ms"), Some(1500));
        assert_eq!(parse_duration_ms("30s"), Some(30_000));
        assert_eq!(parse_duration_ms("5m"), Some(300_000));
        assert_eq!(parse_duration_ms("1h"), Some(3_600_000));
        assert_eq!(parse_duration_ms("nope"), None);
    }

    #[test]
    fn config_round_trips_and_preserves_unknown_sections() {
        let root = std::env::temp_dir().join(format!("cloudall-cfg-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let paths = Paths::from_root(&root);
        paths.ensure_dirs().unwrap();

        let mut config = Config::default();
        config.remotes.push(RemoteConfig {
            id: "gd".to_owned(),
            kind: ProviderKind::Gdrive,
            display_name: "Google Drive".to_owned(),
            account: Some("user@example.com".to_owned()),
            endpoint: None,
            secret_ref: "cloudall/remotes/gd".to_owned(),
            options: BTreeMap::new(),
        });
        config.pairs.push(PairConfig {
            id: "p1".to_owned(),
            remote: "gd".to_owned(),
            remote_root: "/CloudAll".to_owned(),
            local_root: "/tmp/local".to_owned(),
            ..PairConfig::default()
        });
        config
            .extra
            .insert("custom".to_owned(), toml::Value::String("kept".to_owned()));
        config.save(&paths.config_file).unwrap();

        let loaded = Config::load_or_create(&paths.config_file).unwrap();
        assert_eq!(loaded.remotes.len(), 1);
        assert_eq!(loaded.pairs.len(), 1);
        assert_eq!(
            loaded.extra.get("custom").and_then(toml::Value::as_str),
            Some("kept")
        );
        let _ = fs::remove_dir_all(&root);
    }
}
