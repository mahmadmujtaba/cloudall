//! Secret storage abstraction. Uses the OS keyring when available and falls
//! back to a 0600 JSON file under the data directory (portable/dev homes).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use cloudall_providers::error::ErrorClass;
use cloudall_providers::gdrive::{GdriveTokenStore, GdriveTokens};
use cloudall_providers::ProviderError;

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn delete(&self, key: &str) -> Result<(), String>;

    fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
}

pub struct FileSecretStore {
    path: PathBuf,
    entries: Mutex<BTreeMap<String, String>>,
}

impl FileSecretStore {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let entries = match fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(error),
        };
        Ok(Self {
            path,
            entries: Mutex::new(entries),
        })
    }

    fn persist(&self, entries: &BTreeMap<String, String>) -> Result<(), String> {
        let raw = serde_json::to_string_pretty(entries).map_err(|error| error.to_string())?;
        let tmp = self.path.with_extension("json.tmp");
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut file = fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .mode(0o600)
                .open(&tmp)
                .map_err(|error| error.to_string())?;
            file.write_all(raw.as_bytes())
                .map_err(|error| error.to_string())?;
        }
        #[cfg(not(unix))]
        fs::write(&tmp, raw).map_err(|error| error.to_string())?;
        fs::rename(&tmp, &self.path).map_err(|error| error.to_string())?;
        Ok(())
    }
}

impl SecretStore for FileSecretStore {
    fn get(&self, key: &str) -> Option<String> {
        self.entries
            .lock()
            .ok()
            .and_then(|entries| entries.get(key).cloned())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let mut entries = self.entries.lock().map_err(|error| error.to_string())?;
        entries.insert(key.to_owned(), value.to_owned());
        self.persist(&entries)
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        let mut entries = self.entries.lock().map_err(|error| error.to_string())?;
        entries.remove(key);
        self.persist(&entries)
    }
}

pub struct SystemSecretStore {
    service: &'static str,
    use_keyring: bool,
    fallback: FileSecretStore,
}

impl SystemSecretStore {
    pub fn open(data_dir: &Path, use_keyring: bool) -> io::Result<Self> {
        Ok(Self {
            service: "cloudall",
            use_keyring,
            fallback: FileSecretStore::open(data_dir.join("secrets.json"))?,
        })
    }
}

impl SecretStore for SystemSecretStore {
    fn get(&self, key: &str) -> Option<String> {
        if self.use_keyring {
            if let Ok(entry) = keyring::Entry::new(self.service, key) {
                if let Ok(value) = entry.get_password() {
                    return Some(value);
                }
            }
        }
        self.fallback.get(key)
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        if self.use_keyring {
            if let Ok(entry) = keyring::Entry::new(self.service, key) {
                if entry.set_password(value).is_ok() {
                    return Ok(());
                }
            }
        }
        self.fallback.set(key, value)
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        if self.use_keyring {
            if let Ok(entry) = keyring::Entry::new(self.service, key) {
                let _ = entry.delete_password();
            }
        }
        self.fallback.delete(key)
    }
}

/// Adapter exposing a secret entry as a Google Drive token store.
pub struct SecretGdriveTokenStore {
    pub secrets: std::sync::Arc<SystemSecretStore>,
    pub key: String,
}

impl GdriveTokenStore for SecretGdriveTokenStore {
    fn load(&self) -> Result<Option<GdriveTokens>, ProviderError> {
        let Some(raw) = self.secrets.get(&self.key) else {
            return Ok(None);
        };
        serde_json::from_str(&raw).map(Some).map_err(|error| {
            ProviderError::new(
                ErrorClass::AuthRequired,
                format!("stored Google Drive token is invalid: {error}"),
            )
        })
    }

    fn save(&self, tokens: &GdriveTokens) -> Result<(), ProviderError> {
        let raw = serde_json::to_string(tokens)
            .map_err(|error| ProviderError::new(ErrorClass::Local, error.to_string()))?;
        self.secrets.set(&self.key, &raw).map_err(|error| {
            ProviderError::new(
                ErrorClass::Local,
                format!("failed to save Google Drive token: {error}"),
            )
        })
    }
}
