//! Backends for supported LLM providers
//!
//! Inner provider logic of the engine; allows using it with many providers using [`ProviderChoice`].
//!
//! `rig` is generic over providers, but because of how Rust generics work,
//! each individual agent and stream needs a concrete provider type somewhere in the call stack.
//! So we use an enum, exposing a hard coded subset of rig's supported providers.
//!
// TODO: Mock backend for unit testing. May require macro changes or a new trait

// Macro assumes each client:
// - has a builder api:
//     <$client>::builder()
//         .base_url(..)
//         .api_key(..)
//         .build()? -> crate::EngineResult<Self>,
// - implements rig_core::client::CompletionClient (and send+sync+'static)

use std::sync::Arc;

use futures::channel::mpsc::UnboundedReceiver;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::config::Config;
use crate::engine::{EnginePromptEvent, EnginePromptStream};
use crate::message::Message;
use crate::persona::Persona;
use crate::prompt::PromptOutput;
use crate::tools::AgentToolEnv;

macro_rules! providers {
    ($(
        $(#[$struct_attr:meta])*
        $name:ident : $client:ty $(,)?
    )+) => {
        /// Abstracts over myte's supported LLM providers. Built from a DM Config object.
        pub enum ProviderClient {
            $(
                $(#[$struct_attr])*
                $name(Arc<$client>)
            ),+
        }

        /// Selects which supported LLM provider an [`Engine`](crate::engine::Engine) connects to.
        /// Set inside [`Config`].
        #[derive(Clone, Debug, Serialize, Deserialize, TS)]
        #[serde(rename_all = "camelCase")]
        pub enum ProviderChoice {
            $(
                $(#[$struct_attr])*
                $name
            ),+
        }

        impl ProviderClient {
            /// Build a provider client from a [`Config`].
            pub fn new(config: &Config) -> crate::EngineResult<Self> {
                let client = match &config.provider_choice {
                    $(
                        ProviderChoice::$name => ProviderClient::$name(Arc::new(
                            <$client>::builder()
                                .base_url(config.base_url.as_str())
                                .api_key(config.api_key.as_str())
                                .build()?,
                        )),
                    )+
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
                    $(
                        ProviderClient::$name(client) => {
                            crate::engine::prompt_with(Arc::clone(client), persona, env, input, history).await
                        }
                    )+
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
                    $(
                        ProviderClient::$name(client) => {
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
                    )+
                }
            }
        }
    };
}

providers! {
    /// Anthropic. Note that anthropic reserves the right to ban any third party harness' access to
    /// their API. For example pi-coding-agent is blocked. Block is based on known context matches.
    Anthropic: rig_core::providers::anthropic::Client,
    /// Azure OpenAPI Client
    Azure: rig_core::providers::azure::Client,
    /// ChatGPT subscription
    Chatgpt: rig_core::providers::chatgpt::Client,
    /// GitHub Copilot.
    /// NOTE: Copilot does not support creating developer API keys directly.
    /// Keys must instead be generated via oauth flow, by the backend.
    Copilot: rig_core::providers::copilot::Client,
    /// DeepSeek API.
    DeepSeek: rig_core::providers::deepseek::Client,
    /// Gemini API.
    Gemini: rig_core::providers::gemini::Client,
    /// Groq API.
    Groq: rig_core::providers::groq::Client,
    /// HuggingFace API.
    HuggingFace: rig_core::providers::huggingface::Client,
    /// Mistral API.
    Mistral: rig_core::providers::mistral::Client,
    /// [Ollama](https://ollama.com) via cloud or a local instance.
    Ollama: rig_core::providers::ollama::Client,

    // TODO: Paint the rest of the owl

}
