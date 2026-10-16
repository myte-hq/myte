//! Configuration for DM harness instance

use rig::completion::{Effort, Reasoning};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::provider::ProviderChoice;

/// Configuration for a harness instance.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
pub struct Config {
    /// Which LLM provider backend to use. See [`ProviderChoice`].
    pub provider_choice: ProviderChoice,
    /// Base URL of the provider API.
    pub base_url: String,
    /// API key for the provider.
    pub api_key: String,
    /// Model used for master personas (the orchestrator agents).
    /// See [`masters`](crate::persona::masters).
    pub master_model_id: String,
    /// Model used for worker personas (the specialist agents).
    /// See [`workers`](crate::persona::workers).
    pub worker_model_id: String,
    /// Model used for scout personas (the fast, cheap, read-only agents).
    /// See [`scouts`](crate::persona::scouts).
    pub scout_model_id: String,
    /// Thinking level of the master model.
    #[serde(default)]
    pub master_thinking: Thinking,
    /// Thinking level of the worker model.
    #[serde(default)]
    pub worker_thinking: Thinking,
    /// Thinking level of the scout model.
    #[serde(default)]
    pub scout_thinking: Thinking,
}

/// How much a model thinks before it answers.
///
/// Each level other than [`Thinking::Default`] goes to the provider as a typed
/// `rig` reasoning option. A provider or model that cannot honor the level
/// fails the request. Ollama is an exception: it uses the model default for
/// a level name that the model does not define.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(rename_all = "lowercase")]
pub enum Thinking {
    /// Send no level. The provider uses the default of the model.
    #[default]
    Default,
    /// No thinking.
    Off,
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

impl Thinking {
    /// Every level, lowest first, after [`Thinking::Default`].
    pub const ALL: [Thinking; 8] = [
        Thinking::Default,
        Thinking::Off,
        Thinking::Minimal,
        Thinking::Low,
        Thinking::Medium,
        Thinking::High,
        Thinking::XHigh,
        Thinking::Max,
    ];

    /// Lowercase name, as serde spells it.
    pub fn id(&self) -> &'static str {
        match self {
            Thinking::Default => "default",
            Thinking::Off => "off",
            Thinking::Minimal => "minimal",
            Thinking::Low => "low",
            Thinking::Medium => "medium",
            Thinking::High => "high",
            Thinking::XHigh => "xhigh",
            Thinking::Max => "max",
        }
    }

    /// Find a level by [`id`](Self::id). Case and separators are ignored.
    pub fn parse(name: &str) -> Option<Self> {
        let key: String = name
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect();
        Self::ALL.into_iter().find(|level| level.id() == key)
    }

    /// The level `step` places away, wrapping around.
    pub fn step(self, step: isize) -> Self {
        let at = Self::ALL
            .iter()
            .position(|level| *level == self)
            .unwrap_or(0);
        let len = Self::ALL.len() as isize;
        Self::ALL[(at as isize + step).rem_euclid(len) as usize]
    }

    /// The `rig` reasoning option of this level. `None` for [`Thinking::Default`].
    pub fn reasoning(&self) -> Option<Reasoning> {
        let effort = match self {
            Thinking::Default => return None,
            Thinking::Off => return Some(Reasoning::Off),
            Thinking::Minimal => Effort::Minimal,
            Thinking::Low => Effort::Low,
            Thinking::Medium => Effort::Medium,
            Thinking::High => Effort::High,
            Thinking::XHigh => Effort::XHigh,
            Thinking::Max => Effort::Max,
        };
        Some(Reasoning::Effort(effort))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_matches_every_id_loosely() {
        for level in Thinking::ALL {
            assert_eq!(Thinking::parse(level.id()), Some(level));
            assert_eq!(Thinking::parse(&level.id().to_uppercase()), Some(level));
        }
        assert_eq!(Thinking::parse("x-high"), Some(Thinking::XHigh));
        assert_eq!(Thinking::parse("loud"), None);
    }

    #[test]
    fn ids_match_the_serde_names() {
        for level in Thinking::ALL {
            assert_eq!(
                serde_json::to_value(level).unwrap(),
                serde_json::Value::from(level.id())
            );
        }
    }

    #[test]
    fn step_wraps_around() {
        assert_eq!(Thinking::Default.step(1), Thinking::Off);
        assert_eq!(Thinking::Default.step(-1), Thinking::Max);
        assert_eq!(Thinking::Max.step(1), Thinking::Default);
    }

    #[test]
    fn default_sends_no_reasoning_and_off_turns_it_off() {
        assert_eq!(Thinking::Default.reasoning(), None);
        assert_eq!(Thinking::Off.reasoning(), Some(Reasoning::Off));
        assert_eq!(
            Thinking::High.reasoning(),
            Some(Reasoning::Effort(Effort::High))
        );
    }

    #[test]
    fn a_config_without_thinking_fields_reads_as_default() {
        let config: Config = serde_json::from_value(serde_json::json!({
            "provider_choice": "ollama",
            "base_url": "",
            "api_key": "",
            "master_model_id": "m",
            "worker_model_id": "m",
            "scout_model_id": "m",
        }))
        .unwrap();
        assert_eq!(config.master_thinking, Thinking::Default);
        assert_eq!(config.worker_thinking, Thinking::Default);
        assert_eq!(config.scout_thinking, Thinking::Default);
    }
}
