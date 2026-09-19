//! Backends for supported LLM providers

use std::sync::Arc;

/// Inner provider logic of the engine; allows using it with many providers using [`ProviderChoice`].
///
/// `rig` is generic over providers, but because of how Rust generics work,
/// each individual agent and stream needs a concrete provider type somewhere in the call stack.
/// So we use an enum, exposing a hard coded subset of rig's supported providers.
use rig_core::providers::copilot;
use rig_core::providers::ollama;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::config::Config;
use crate::engine::EnginePromptStream;
use crate::message::Message;
use crate::persona::Persona;
use crate::prompt::{PromptContext, PromptOutput};

/// Abstracts over myte's supported LLM providers. Built from a DM Config object.
pub enum ProviderClient {
    Ollama(Arc<rig_core::providers::ollama::Client>),
    Copilot(Arc<rig_core::providers::copilot::Client>),
    // TODO: Mock backend for unit testing.
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ProviderChoice {
    Ollama,
    Copilot,
}

impl ProviderClient {
    pub fn new(config: &Config) -> crate::EngineResult<Self> {
        let client = match &config.provider_choice {
            ProviderChoice::Ollama => ProviderClient::Ollama(Arc::new(
                ollama::Client::builder()
                    .base_url(config.base_url.as_str())
                    .api_key(config.api_key.as_str())
                    .build()?,
            )),
            ProviderChoice::Copilot => ProviderClient::Copilot(Arc::new(
                copilot::Client::builder()
                    .base_url(config.base_url.as_str())
                    .api_key(config.api_key.as_str())
                    .build()?,
            )),
        };
        Ok(client)
    }

    pub async fn prompt(
        &self,
        persona: Persona,
        prompt_cx: PromptContext,
        input: &str,
        history: &[Message],
    ) -> crate::EngineResult<PromptOutput> {
        match self {
            ProviderClient::Ollama(client) => {
                crate::engine::prompt_with(Arc::clone(client), persona, prompt_cx, input, history)
                    .await
            }
            ProviderClient::Copilot(client) => {
                crate::engine::prompt_with(Arc::clone(client), persona, prompt_cx, input, history)
                    .await
            }
        }
    }

    pub async fn stream_prompt(
        &self,
        persona: Persona,
        prompt_cx: PromptContext,
        input: &str,
        history: &[Message],
    ) -> crate::EngineResult<EnginePromptStream> {
        match self {
            ProviderClient::Ollama(client) => {
                crate::engine::stream_with(Arc::clone(client), persona, prompt_cx, input, history)
                    .await
            }
            ProviderClient::Copilot(client) => {
                crate::engine::stream_with(Arc::clone(client), persona, prompt_cx, input, history)
                    .await
            }
        }
    }
}
