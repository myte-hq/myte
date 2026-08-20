/// Inner provider logic of the engine; allows using it with multiple backends
///
/// `rig` is generic over providers, but because of how Rust generics work,
/// each individual agent and stream needs a concrete provider type somewhere in the call stack.
/// So we use an enum, exposing a hard coded subset of rig's supported providers.
use futures::channel::mpsc::UnboundedReceiver;
use rig_core::providers::copilot;
use rig_core::providers::ollama;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::config::Config;
use crate::engine::{EnginePromptEvent, EnginePromptStream};
use crate::persona::PersonaRender;
use crate::prompt::PromptOutput;
use crate::tools::ToolContext;
use crate::transcript::Transcript;

/// Abstracts over myte's supported LLM providers. Built from a DM Config object.
pub enum ProviderBackend {
    Ollama(rig_core::providers::ollama::Client),
    Copilot(rig_core::providers::copilot::Client),
    // TODO: Mock backend for unit testing.
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ProviderChoice {
    Ollama,
    Copilot,
}

impl ProviderBackend {
    pub fn new(config: &Config) -> crate::EngineResult<Self> {
        let backend = match &config.provider_choice {
            ProviderChoice::Ollama => ProviderBackend::Ollama(
                ollama::Client::builder()
                    .base_url(config.base_url.as_str())
                    .api_key(config.api_key.as_str())
                    .build()?,
            ),
            ProviderChoice::Copilot => ProviderBackend::Copilot(
                copilot::Client::builder()
                    .base_url(config.base_url.as_str())
                    .api_key(config.api_key.as_str())
                    .build()?,
            ),
        };
        Ok(backend)
    }

    pub async fn prompt(
        &self,
        persona: PersonaRender,
        tool_cx: ToolContext,
        config: &Config,
        input: &str,
        history: &Transcript,
    ) -> crate::EngineResult<PromptOutput> {
        match self {
            ProviderBackend::Ollama(client) => {
                crate::engine::prompt_with(client, persona, tool_cx, config, input, history).await
            }
            ProviderBackend::Copilot(client) => {
                crate::engine::prompt_with(client, persona, tool_cx, config, input, history).await
            }
        }
    }

    pub async fn stream_prompt(
        &self,
        persona: PersonaRender,
        tool_cx: ToolContext,
        event_rx: UnboundedReceiver<EnginePromptEvent>,
        config: &Config,
        input: &str,
        history: &Transcript,
    ) -> EnginePromptStream {
        match self {
            ProviderBackend::Ollama(client) => {
                crate::engine::stream_with(
                    client, persona, tool_cx, event_rx, config, input, history,
                )
                .await
            }
            ProviderBackend::Copilot(client) => {
                crate::engine::stream_with(
                    client, persona, tool_cx, event_rx, config, input, history,
                )
                .await
            }
        }
    }
}
