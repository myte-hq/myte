use std::path::PathBuf;

use color_eyre::eyre::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

pub use crate::config::provider::{ProviderConfig, ProviderProfile};
use crate::session::SessionKey;

/// LLM provider settings
pub mod provider;

fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "myte", "myte")
}

fn config_path() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.config_dir().join("settings.json"))
}

/// Directory that holds the OAuth logins, one subdirectory per provider.
pub fn oauth_root() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.config_dir().join("oauth"))
}

/// Persistent state of the TUI client, kept in one `settings.json`.
///
/// Holds user settings, such as the provider, and automatic state,
/// such as the last opened session.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ClientConfig {
    pub provider: ProviderConfig,
    /// Key of the session to open at start. `None` is the anonymous session.
    #[serde(default)]
    pub last_session: Option<SessionKey>,
}

impl ClientConfig {
    /// Read the settings file. Without one, take the provider from the environment variables,
    /// see [`ProviderConfig::from_env`].
    pub fn load() -> Self {
        match read_file() {
            Ok(Some(config)) => config,
            Ok(None) => Self::from_env(),
            Err(err) => {
                tracing::warn!("ignoring unreadable settings file: {err:#}");
                Self::from_env()
            }
        }
    }

    fn from_env() -> Self {
        Self {
            provider: ProviderConfig::from_env(),
            last_session: None,
        }
    }

    /// Write the config file. Only the owner can read it, since it holds API keys.
    pub fn save(&self) -> Result<()> {
        let path = config_path().ok_or_else(|| color_eyre::eyre::eyre!("no config directory"))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).wrap_err("cannot create config directory")?;
        }
        let json = serde_json::to_string_pretty(self).wrap_err("cannot serialize config")?;
        write_private(&path, json.as_bytes())
            .wrap_err_with(|| format!("cannot write {}", path.display()))
    }
}

fn read_file() -> Result<Option<ClientConfig>> {
    let Some(path) = config_path() else {
        return Ok(None);
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            Ok(Some(serde_json::from_str(&text).wrap_err_with(|| {
                format!("invalid JSON in {}", path.display())
            })?))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).wrap_err_with(|| format!("cannot read {}", path.display())),
    }
}

#[cfg(unix)]
fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    file.write_all(bytes)
}

#[cfg(not(unix))]
fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use myte_dm::provider::ProviderChoice;

    use super::*;

    #[test]
    fn config_round_trips_through_json() {
        let mut config = ClientConfig {
            provider: ProviderConfig {
                active: ProviderChoice::HuggingFace,
                ..ProviderConfig::default()
            },
            last_session: Some("dragon keep".into()),
        };
        config.provider.set_profile(
            &ProviderChoice::HuggingFace,
            ProviderProfile {
                api_key: "k".into(),
                master_model_id: "m".into(),
                ..ProviderProfile::default()
            },
        );
        let json = serde_json::to_string(&config).unwrap();
        let back: ClientConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.provider.active, ProviderChoice::HuggingFace);
        assert_eq!(
            back.provider.profile(&ProviderChoice::HuggingFace).api_key,
            "k"
        );
        assert_eq!(back.last_session.as_deref(), Some("dragon keep"));
    }
}
