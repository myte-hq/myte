//! Configuration for DM engine instance

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::provider::ProviderChoice;

/// Configuration for an engine instance.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub provider_choice: ProviderChoice,
    pub base_url: String,
    pub api_key: String,
    pub master_model_id: String,
    pub worker_model_id: String,
}
