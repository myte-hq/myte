use std::collections::BTreeMap;
use std::path::Path;

use myte_dm::config::{Config, Thinking};
use myte_dm::provider::ProviderChoice;
use myte_dm::provider::auth;
use serde::{Deserialize, Serialize};

use super::oauth_root;

/// Saved settings of one provider.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderProfile {
    pub base_url: String,
    pub api_key: String,
    pub master_model_id: String,
    pub worker_model_id: String,
    pub scout_model_id: String,
    pub master_thinking: Thinking,
    pub worker_thinking: Thinking,
    pub scout_thinking: Thinking,
}

impl ProviderProfile {
    pub fn trimmed(&self) -> Self {
        Self {
            base_url: self.base_url.trim().to_string(),
            api_key: self.api_key.trim().to_string(),
            master_model_id: self.master_model_id.trim().to_string(),
            worker_model_id: self.worker_model_id.trim().to_string(),
            scout_model_id: self.scout_model_id.trim().to_string(),
            ..self.clone()
        }
    }
}

/// The active provider, and the saved profile of each provider.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub active: ProviderChoice,
    #[serde(default)]
    pub providers: BTreeMap<String, ProviderProfile>,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            active: ProviderChoice::Copilot,
            providers: BTreeMap::new(),
        }
    }
}

impl ProviderConfig {
    /// Read the environment variables `PROVIDER`, `BASE_URL`, `API_KEY`, `MODEL_ID`,
    /// `MASTER_MODEL_ID`, `WORKER_MODEL_ID` and `SCOUT_MODEL_ID`.
    /// `THINKING`, `MASTER_THINKING`, `WORKER_THINKING` and `SCOUT_THINKING`
    /// take the same shape. An unknown thinking level is ignored.
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).ok();
        let active = var("PROVIDER")
            .and_then(|name| ProviderChoice::parse(&name))
            .unwrap_or(ProviderChoice::Copilot);
        let mut profile = ProviderProfile::default();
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
        let thinking = |name: &str| {
            var(name)
                .or_else(|| var("THINKING"))
                .and_then(|value| Thinking::parse(&value))
                .unwrap_or_default()
        };
        profile.master_thinking = thinking("MASTER_THINKING");
        profile.worker_thinking = thinking("WORKER_THINKING");
        profile.scout_thinking = thinking("SCOUT_THINKING");
        let mut provider = Self {
            active: active.clone(),
            providers: BTreeMap::new(),
        };
        provider.set_profile(&active, profile);
        provider
    }

    /// Saved settings of `choice`, or fresh defaults.
    pub fn profile(&self, choice: &ProviderChoice) -> ProviderProfile {
        self.providers.get(choice.id()).cloned().unwrap_or_default()
    }

    pub fn set_profile(&mut self, choice: &ProviderChoice, profile: ProviderProfile) {
        self.providers.insert(choice.id().to_string(), profile);
    }

    /// Harness configuration of the active provider.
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
            master_thinking: profile.master_thinking,
            worker_thinking: profile.worker_thinking,
            scout_thinking: profile.scout_thinking,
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
}
