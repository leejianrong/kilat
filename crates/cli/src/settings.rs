// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! Saved settings and the API key. The settings go in a file, the key only in the system keyring (Secret Service),
//! so the key never lands in a config file, a trace or a log.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use serde::{Deserialize, Serialize};

pub const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";

/// Shown once, and again whenever the stored acknowledgement is missing.
pub const PRIVACY_NOTICE: &str = "Kilat sends screenshots of your screen to the model you configure, and clicks and types for you. \
Screenshots can show private content (messages, documents, passwords on screen); they are kept on this computer under \
~/.local/state/kilat/sessions. Use a model and provider you trust. Prompt injection cannot be fully prevented, so do not run \
Kilat where a mistake would be costly.";

/// What is saved in the settings file. Nothing in it is secret.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stored {
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub no_tools: bool,
    /// A key was saved in the keyring, so there is something to look up.
    pub key_stored: bool,
    pub acknowledged: bool,
    /// Quirks of particular models by name, applied whenever that model runs.
    pub profiles: std::collections::BTreeMap<String, Profile>,
}

/// How a model has to be talked to. Either flag on the request or in the profile turns the quirk on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Answers with coordinates on a 1000x1000 grid (Qwen-VL).
    pub relative_coords: bool,
    /// No tool calling: the action comes back as JSON text.
    pub no_tools: bool,
    /// US dollars per million input and output tokens, for the cost shown and capped in the companion.
    pub price_in: Option<f64>,
    pub price_out: Option<f64>,
}

impl Stored {
    pub fn load(path: &Path) -> Stored {
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        std::fs::create_dir_all(path.parent().unwrap_or(path)).map_err(|e| e.to_string())?;
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| format!("{}: {e}", path.display()))?;
        // On Windows the file sits in the user's own profile folder, which other users cannot read.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<(), String> {
        if let Some(url) = &self.base_url {
            let host = url
                .strip_prefix("https://")
                .or_else(|| url.strip_prefix("http://"));
            if !host.is_some_and(|h| {
                !h.is_empty() && !h.starts_with('/') && !h.contains(char::is_whitespace)
            }) {
                return Err(format!(
                    "base URL must start with http:// or https:// and name a host: {url}"
                ));
            }
        }
        if self.model.as_deref().is_some_and(|m| m.trim().is_empty()) {
            return Err("the model name is empty".into());
        }
        Ok(())
    }
}

pub fn path() -> PathBuf {
    crate::config_dir().join("settings.json")
}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// Where the API key lives. The real one is the system keyring; tests use memory.
pub trait Keys: Send + Sync + 'static {
    fn get(&self) -> Fut<'_, Option<String>>;
    fn set(&self, key: &str) -> Fut<'_, ()>;
    fn delete(&self) -> Fut<'_, ()>;
}

#[cfg(target_os = "linux")]
pub struct Keyring;

#[cfg(target_os = "linux")]
impl Keyring {
    const LABEL: &'static str = "Kilat API key";
    fn attrs() -> std::collections::HashMap<&'static str, &'static str> {
        [("application", "kilat"), ("kind", "api-key")].into()
    }
}

#[cfg(target_os = "linux")]
fn keyring_err(e: impl std::fmt::Display) -> String {
    format!("the system keyring said: {e}")
}

#[cfg(target_os = "linux")]
impl Keys for Keyring {
    fn get(&self) -> Fut<'_, Option<String>> {
        Box::pin(async {
            use secret_service::{EncryptionType, SecretService};
            let ss = SecretService::connect(EncryptionType::Dh)
                .await
                .map_err(keyring_err)?;
            let found = ss.search_items(Self::attrs()).await.map_err(keyring_err)?;
            let Some(item) = found.unlocked.first().or(found.locked.first()) else {
                return Ok(None);
            };
            item.ensure_unlocked().await.map_err(keyring_err)?;
            let secret = item.get_secret().await.map_err(keyring_err)?;
            Ok(Some(String::from_utf8_lossy(&secret).into_owned()))
        })
    }

    fn set(&self, key: &str) -> Fut<'_, ()> {
        let key = key.to_owned();
        Box::pin(async move {
            use secret_service::{EncryptionType, SecretService};
            let ss = SecretService::connect(EncryptionType::Dh)
                .await
                .map_err(keyring_err)?;
            let collection = ss.get_default_collection().await.map_err(keyring_err)?;
            collection.ensure_unlocked().await.map_err(keyring_err)?;
            collection
                .create_item(
                    Self::LABEL,
                    Self::attrs(),
                    key.as_bytes(),
                    true,
                    "text/plain",
                )
                .await
                .map(|_| ())
                .map_err(keyring_err)
        })
    }

    fn delete(&self) -> Fut<'_, ()> {
        Box::pin(async {
            use secret_service::{EncryptionType, SecretService};
            let ss = SecretService::connect(EncryptionType::Dh)
                .await
                .map_err(keyring_err)?;
            let found = ss.search_items(Self::attrs()).await.map_err(keyring_err)?;
            for item in found.unlocked.iter().chain(found.locked.iter()) {
                item.ensure_unlocked().await.map_err(keyring_err)?;
                item.delete().await.map_err(keyring_err)?;
            }
            Ok(())
        })
    }
}

/// No keyring backend on this OS yet.
#[cfg(not(target_os = "linux"))]
pub struct Keyring;

#[cfg(not(target_os = "linux"))]
impl Keys for Keyring {
    fn get(&self) -> Fut<'_, Option<String>> {
        Box::pin(async { Err("no keyring backend for this OS yet".into()) })
    }
    fn set(&self, _: &str) -> Fut<'_, ()> {
        Box::pin(async { Err("no keyring backend for this OS yet".into()) })
    }
    fn delete(&self) -> Fut<'_, ()> {
        Box::pin(async { Err("no keyring backend for this OS yet".into()) })
    }
}

/// In-memory keys for tests.
#[cfg(test)]
#[derive(Default)]
pub struct MemoryKeys(pub std::sync::Mutex<Option<String>>);

#[cfg(test)]
impl Keys for MemoryKeys {
    fn get(&self) -> Fut<'_, Option<String>> {
        Box::pin(async { Ok(self.0.lock().unwrap().clone()) })
    }
    fn set(&self, key: &str) -> Fut<'_, ()> {
        *self.0.lock().unwrap() = Some(key.to_owned());
        Box::pin(async { Ok(()) })
    }
    fn delete(&self) -> Fut<'_, ()> {
        *self.0.lock().unwrap() = None;
        Box::pin(async { Ok(()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(url: Option<&str>, model: Option<&str>) -> Stored {
        Stored {
            base_url: url.map(Into::into),
            model: model.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn validation_catches_bad_urls_and_empty_models() {
        assert!(with(Some("http://localhost:11434/v1"), Some("llava"))
            .validate()
            .is_ok());
        assert!(with(Some("https://api.openai.com/v1"), None)
            .validate()
            .is_ok());
        for bad in [
            "localhost:11434",
            "ftp://x",
            "https://",
            "http:///v1",
            "https://a b",
        ] {
            assert!(with(Some(bad), None).validate().is_err(), "{bad}");
        }
        assert!(with(None, Some("  ")).validate().is_err());
    }

    #[test]
    fn saves_and_loads_with_owner_only_permissions() {
        let dir = std::env::temp_dir().join(format!("kilat-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        let s = Stored {
            model: Some("m".into()),
            acknowledged: true,
            ..Default::default()
        };
        s.save(&path).unwrap();
        assert_eq!(Stored::load(&path), s);
        #[cfg(unix)]
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(
                &std::fs::metadata(&path).unwrap().permissions()
            ) & 0o777,
            0o600
        );
        assert_eq!(Stored::load(&dir.join("missing.json")), Stored::default());
        let _ = std::fs::remove_dir_all(dir);
    }
}
