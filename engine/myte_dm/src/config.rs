use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::provider::ProviderChoice;

/// Configuration for an agent harness instance.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub provider_choice: ProviderChoice,
    pub base_url: String,
    pub api_key: String,
    pub model_id: String,
}
