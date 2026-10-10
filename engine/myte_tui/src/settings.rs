use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use color_eyre::eyre::{Context, Result};
use directories::ProjectDirs;
use myte_dm::config::Config;
use myte_dm::provider::ProviderChoice;
use myte_dm::provider::auth;
use serde::{Deserialize, Serialize};

fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "myte", "myte")
}

fn settings_path() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.config_dir().join("settings.json"))
}

/// Directory that holds the OAuth logins, one subdirectory per provider.
pub fn oauth_root() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.config_dir().join("oauth"))
}

/// Saved settings of one provider.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderSettings {
    pub base_url: String,
    pub api_key: String,
    pub master_model_id: String,
    pub worker_model_id: String,
    pub scout_model_id: String,
}

impl ProviderSettings {
    pub fn trimmed(&self) -> Self {
        Self {
            base_url: self.base_url.trim().to_string(),
            api_key: self.api_key.trim().to_string(),
            master_model_id: self.master_model_id.trim().to_string(),
            worker_model_id: self.worker_model_id.trim().to_string(),
            scout_model_id: self.scout_model_id.trim().to_string(),
        }
    }
}

/// Provider choice and the saved settings of every provider the user set up.
/// Switching provider keeps the settings of the others.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub active: ProviderChoice,
    #[serde(default)]
    pub providers: BTreeMap<String, ProviderSettings>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            active: ProviderChoice::Copilot,
            providers: BTreeMap::new(),
        }
    }
}

impl Settings {
    /// Read the settings file. Without one, start from the environment variables
    /// (`PROVIDER`, `BASE_URL`, `API_KEY`, `MODEL_ID`, `MASTER_MODEL_ID`, `WORKER_MODEL_ID`,
    /// `SCOUT_MODEL_ID`).
    pub fn load() -> Self {
        match read_file() {
            Ok(Some(settings)) => settings,
            Ok(None) => Self::from_env(),
            Err(err) => {
                tracing::warn!("ignoring unreadable settings file: {err:#}");
                Self::from_env()
            }
        }
    }

    fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).ok();
        let active = var("PROVIDER")
            .and_then(|name| ProviderChoice::parse(&name))
            .unwrap_or(ProviderChoice::Copilot);
        let mut profile = ProviderSettings::default();
        if let Some(value) = var("BASE_URL") {
            profile.base_url = value;
        }
        if let Some(value) = var("API_KEY") {
            profile.api_key = value;
        }
        let model = var("MODEL_ID");
        if let Some(value) = var("MASTER_MODEL_ID").or(model.clone()) {
            profile.master_model_id = value;
        }
        if let Some(value) = var("WORKER_MODEL_ID").or(model.clone()) {
            profile.worker_model_id = value;
        }
        if let Some(value) = var("SCOUT_MODEL_ID").or(model) {
            profile.scout_model_id = value;
        }
        let mut settings = Self {
            active: active.clone(),
            providers: BTreeMap::new(),
        };
        settings.set_profile(&active, profile);
        settings
    }

    /// Saved settings of `choice`, or fresh defaults.
    pub fn profile(&self, choice: &ProviderChoice) -> ProviderSettings {
        self.providers.get(choice.id()).cloned().unwrap_or_default()
    }

    pub fn set_profile(&mut self, choice: &ProviderChoice, profile: ProviderSettings) {
        self.providers.insert(choice.id().to_string(), profile);
    }

    /// Engine configuration of the active provider.
    /// A provider that uses its login leaves the API key empty: its session token comes from the login.
    pub fn config(&self) -> Config {
        self.config_in(oauth_root().as_deref())
    }

    /// True when the active provider sends the stored login instead of an API key.
    /// Anthropic uses its login only while one is stored.
    fn uses_login_in(&self, root: Option<&Path>) -> bool {
        self.active.uses_oauth()
            || (self.active.can_sign_in()
                && root.is_some_and(|root| auth::has_login(&self.active, root)))
    }

    /// Empty model ids fall back down the chain: scout to worker, worker to master.
    pub(crate) fn config_in(&self, root: Option<&Path>) -> Config {
        let profile = self.profile(&self.active).trimmed();
        let worker = if profile.worker_model_id.is_empty() {
            profile.master_model_id.clone()
        } else {
            profile.worker_model_id
        };
        let scout = if profile.scout_model_id.is_empty() {
            worker.clone()
        } else {
            profile.scout_model_id
        };
        Config {
            provider_choice: self.active.clone(),
            base_url: profile.base_url,
            api_key: if self.uses_login_in(root) {
                String::new()
            } else {
                profile.api_key
            },
            master_model_id: profile.master_model_id,
            worker_model_id: worker,
            scout_model_id: scout,
        }
    }

    /// True when the active provider has everything a prompt needs.
    pub fn is_ready(&self) -> bool {
        let profile = self.profile(&self.active).trimmed();
        let root = oauth_root();
        let has_credential = if self.active.uses_oauth() {
            root.as_deref()
                .is_some_and(|root| auth::has_login(&self.active, root))
        } else {
            !profile.api_key.is_empty()
                || self.active.key_is_optional()
                || self.uses_login_in(root.as_deref())
        };
        has_credential && !profile.master_model_id.is_empty()
    }

    /// Write the settings file. Only the owner can read it, since it holds API keys.
    pub fn save(&self) -> Result<()> {
        let path = settings_path().ok_or_else(|| color_eyre::eyre::eyre!("no config directory"))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).wrap_err("cannot create config directory")?;
        }
        let json = serde_json::to_string_pretty(self).wrap_err("cannot serialize settings")?;
        write_private(&path, json.as_bytes())
            .wrap_err_with(|| format!("cannot write {}", path.display()))
    }
}

fn read_file() -> Result<Option<Settings>> {
    let Some(path) = settings_path() else {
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
    use super::*;

    #[test]
    fn oauth_provider_config_has_no_api_key() {
        let mut settings = Settings::default();
        settings.set_profile(
            &ProviderChoice::Copilot,
            ProviderSettings {
                api_key: "stale".into(),
                master_model_id: " m ".into(),
                ..ProviderSettings::default()
            },
        );
        let config = settings.config();
        assert!(config.api_key.is_empty());
        assert_eq!(config.master_model_id, "m");
        assert_eq!(config.worker_model_id, "m");
        assert_eq!(config.scout_model_id, "m");
    }

    #[test]
    fn scout_model_falls_back_to_worker_model() {
        let mut settings = Settings::default();
        settings.set_profile(
            &ProviderChoice::Copilot,
            ProviderSettings {
                master_model_id: "big".into(),
                worker_model_id: "mid".into(),
                ..ProviderSettings::default()
            },
        );
        let config = settings.config_in(None);
        assert_eq!(config.worker_model_id, "mid");
        assert_eq!(config.scout_model_id, "mid");
    }

    #[test]
    fn anthropic_uses_its_login_only_while_one_is_stored() {
        let root = std::env::temp_dir().join("myte_settings_anthropic");
        let _ = std::fs::remove_dir_all(&root);
        let mut settings = Settings::default();
        settings.active = ProviderChoice::Anthropic;
        settings.set_profile(
            &ProviderChoice::Anthropic,
            ProviderSettings {
                api_key: "sk-ant-api03-key".into(),
                master_model_id: "m".into(),
                ..ProviderSettings::default()
            },
        );
        assert_eq!(settings.config_in(Some(&root)).api_key, "sk-ant-api03-key");

        let dir = root.join("anthropic");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("auth.json"), "{}").unwrap();
        assert!(settings.config_in(Some(&root)).api_key.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn profiles_stay_separate_per_provider() {
        let mut settings = Settings::default();
        settings.set_profile(
            &ProviderChoice::Groq,
            ProviderSettings {
                api_key: "groq-key".into(),
                ..ProviderSettings::default()
            },
        );
        assert_eq!(settings.profile(&ProviderChoice::Groq).api_key, "groq-key");
        assert!(
            settings
                .profile(&ProviderChoice::Mistral)
                .api_key
                .is_empty()
        );
        assert!(
            settings
                .profile(&ProviderChoice::Chatgpt)
                .master_model_id
                .is_empty()
        );
    }

    #[test]
    fn settings_round_trip_through_json() {
        let mut settings = Settings {
            active: ProviderChoice::HuggingFace,
            ..Settings::default()
        };
        settings.set_profile(
            &ProviderChoice::HuggingFace,
            ProviderSettings {
                api_key: "k".into(),
                master_model_id: "m".into(),
                ..ProviderSettings::default()
            },
        );
        let json = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.active, ProviderChoice::HuggingFace);
        assert_eq!(back.profile(&ProviderChoice::HuggingFace).api_key, "k");
    }
}
