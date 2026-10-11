//! Configuration for DM harness instance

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
}
