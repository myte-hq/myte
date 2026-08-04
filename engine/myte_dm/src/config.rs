use crate::provider::ProviderChoice;

/// Configuration for an agent harness instance.
pub struct Config {
    pub provider_choice: ProviderChoice,
    pub base_url: String,
    pub api_key: String,
    pub model_id: String,
}
