//! Backends for supported LLM providers

use std::sync::Arc;

use futures::channel::mpsc::UnboundedReceiver;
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
use crate::engine::{EnginePromptEvent, EnginePromptStream};
use crate::message::Message;
use crate::persona::Persona;
use crate::prompt::PromptOutput;
use crate::tools::AgentToolEnv;

/// Abstracts over myte's supported LLM providers. Built from a DM Config object.
pub enum ProviderClient {
    /// Client for an [Ollama](https://ollama.com) provider.
    Ollama(Arc<rig_core::providers::ollama::Client>),
    /// Client for a GitHub Copilot provider.
    Copilot(Arc<rig_core::providers::copilot::Client>),
    // TODO: Mock backend for unit testing.
}

/// Selects which supported LLM provider an [`Engine`](crate::engine::Engine) connects to.
/// Set inside [`Config`].
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ProviderChoice {
    /// Use an [Ollama](https://ollama.com) provider.
    Ollama,
    /// Use a GitHub Copilot provider.
    /// NOTE: Copilot does not support creating developer API keys directly.
    /// Keys must instead be generated via oauth flow, by the backend.
    Copilot,
}

impl ProviderClient {
    /// Build a provider client from a [`Config`].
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

    /// Prompt the provider, awaiting only the final output.
    /// Shared machinery lives in [`crate::engine::prompt_with`].
    pub async fn prompt(
        &self,
        persona: Persona,
        env: AgentToolEnv,
        input: &str,
        history: &[Message],
    ) -> crate::EngineResult<PromptOutput> {
        match self {
            ProviderClient::Ollama(client) => {
                crate::engine::prompt_with(Arc::clone(client), persona, env, input, history).await
            }
            ProviderClient::Copilot(client) => {
                crate::engine::prompt_with(Arc::clone(client), persona, env, input, history).await
            }
        }
    }

    /// Prompt the provider, streaming events incrementally.
    /// Shared machinery lives in [`crate::engine::stream_with`].
    pub async fn stream_prompt(
        &self,
        persona: Persona,
        env: AgentToolEnv,
        event_rx: UnboundedReceiver<EnginePromptEvent>,
        input: &str,
        history: &[Message],
    ) -> crate::EngineResult<EnginePromptStream> {
        match self {
            ProviderClient::Ollama(client) => {
                crate::engine::stream_with(
                    Arc::clone(client),
                    persona,
                    env,
                    event_rx,
                    input,
                    history,
                )
                .await
            }
            ProviderClient::Copilot(client) => {
                crate::engine::stream_with(
                    Arc::clone(client),
                    persona,
                    env,
                    event_rx,
                    input,
                    history,
                )
                .await
            }
        }
    }
}
