//! Backends for supported LLM providers
//!
//! Every provider client is erased down to a model factory:
//! a function mapping a model id to a [`DynModel`], the one type the
//! [`Engine`](crate::engine::Engine) builds agents from. Provider clients
//! are concrete per-vendor types, so the enum only remains for
//! [`Config`](crate::config::Config) serialization and display.

use std::sync::Arc;

use futures::channel::mpsc::UnboundedReceiver;
use rig::providers::anthropic::AnthropicConfig;
use rig::providers::chatgpt;
use rig::providers::copilot::CopilotConfig;
use rig::providers::gemini::GeminiConfig;
use rig::providers::ollama::OllamaConfig;
use rig::providers::openai;
use rig::providers::openai::OpenAIConfig;
use rig::providers::openai::wire::Dialect;
use rig::{DynModel, operation::Completion};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::config::Config;
use crate::engine::{EnginePromptEvent, EnginePromptStream};
use crate::message::Message;
use crate::persona::Persona;
use crate::prompt::PromptOutput;
use crate::tools::AgentToolEnv;

/// Builds the model of `model_id` for the configured provider.
type ModelFactory = Arc<dyn Fn(&str) -> DynModel<Completion> + Send + Sync>;

/// Selects which supported LLM provider an [`Engine`](crate::engine::Engine) connects to.
/// Set inside [`Config`].
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ProviderChoice {
    /// Anthropic. Note that anthropic reserves the right to ban any third party harness' access to
    /// their API. For example pi-coding-agent is blocked. Block is based on known context matches.
    Anthropic,
    /// Azure OpenAPI Client
    Azure,
    /// ChatGPT subscription
    Chatgpt,
    /// GitHub Copilot.
    /// NOTE: Copilot does not support creating developer API keys directly.
    /// Keys must instead be generated via oauth flow, by the backend.
    Copilot,
    /// DeepSeek API.
    DeepSeek,
    /// Gemini API.
    Gemini,
    /// Groq API.
    Groq,
    /// HuggingFace API.
    HuggingFace,
    /// Mistral API.
    Mistral,
    /// [Ollama](https://ollama.com) via cloud or a local instance.
    Ollama,
}

/// A live connection to an LLM provider, erased to a model factory.
#[derive(Clone)]
pub struct ProviderClient {
    models: ModelFactory,
}

impl ProviderClient {
    /// Build a provider client from a [`Config`].
    pub fn new(config: &Config) -> crate::EngineResult<Self> {
        let models = build_model_factory(&config.provider_choice, config)?;
        Ok(ProviderClient { models })
    }

    /// The model of `model_id` on this provider.
    pub fn model(&self, model_id: &str) -> DynModel<Completion> {
        (self.models)(model_id)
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
        crate::engine::prompt_with(persona, env, input, history).await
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
        crate::engine::stream_with(persona, env, event_rx, input, history).await
    }
}

/// Build the model factory of one provider: a client on its default
/// transport, erased to "model id to model".
fn build_model_factory(
    choice: &ProviderChoice,
    config: &Config,
) -> crate::EngineResult<ModelFactory> {
    // An OpenAI-dialect vendor: the dialect's own completion route
    // (Responses for ChatGPT, Chat Completions for most gateways).
    fn openai_dialect(
        dialect: &'static Dialect,
        api_key: String,
        base_url: String,
    ) -> impl Fn(&str) -> DynModel<Completion> + Send + Sync {
        move |model_id: &str| {
            let mut cfg = OpenAIConfig::with_key(dialect, api_key.as_str());
            if !base_url.is_empty() {
                cfg = cfg.with_base_url(base_url.as_str());
            }
            cfg.client().completion(model_id).erase()
        }
    }

    let key = config.api_key.clone();
    let base_url = config.base_url.clone();
    let factory: ModelFactory = match choice {
        ProviderChoice::Anthropic => Arc::new(move |model_id: &str| {
            let mut cfg = AnthropicConfig::new(key.as_str());
            if !base_url.is_empty() {
                cfg = cfg.with_base_url(base_url.as_str());
            }
            cfg.client().completion(model_id).erase()
        }),
        // Azure needs a deployment name as the "model id".
        ProviderChoice::Azure => Arc::new(openai_dialect(
            &openai::wire::AZURE,
            config.api_key.clone(),
            config.base_url.clone(),
        )),
        ProviderChoice::Chatgpt => Arc::new(openai_dialect(
            &chatgpt::DIALECT,
            config.api_key.clone(),
            config.base_url.clone(),
        )),
        ProviderChoice::Copilot => Arc::new(move |model_id: &str| {
            let mut cfg = CopilotConfig::new(key.as_str());
            if !base_url.is_empty() {
                cfg = cfg.with_base_url(base_url.as_str());
            }
            cfg.client().completion(model_id).erase()
        }),
        ProviderChoice::DeepSeek => Arc::new(openai_dialect(
            &openai::wire::DEEPSEEK,
            config.api_key.clone(),
            config.base_url.clone(),
        )),
        ProviderChoice::Gemini => Arc::new(move |model_id: &str| {
            let mut cfg = GeminiConfig::new(key.as_str());
            if !base_url.is_empty() {
                cfg = cfg.with_base_url(base_url.as_str());
            }
            cfg.client().completion(model_id).erase()
        }),
        ProviderChoice::Groq => Arc::new(openai_dialect(
            &openai::wire::GROQ,
            config.api_key.clone(),
            config.base_url.clone(),
        )),
        ProviderChoice::HuggingFace => Arc::new(openai_dialect(
            &openai::wire::HUGGINGFACE,
            config.api_key.clone(),
            config.base_url.clone(),
        )),
        ProviderChoice::Mistral => Arc::new(openai_dialect(
            &openai::wire::MISTRAL,
            config.api_key.clone(),
            config.base_url.clone(),
        )),
        ProviderChoice::Ollama => Arc::new(move |model_id: &str| {
            let mut cfg = OllamaConfig::new();
            if !base_url.is_empty() {
                cfg = cfg.with_base_url(base_url.as_str());
            }
            if !key.is_empty() {
                cfg = cfg.with_api_key(key.as_str());
            }
            cfg.client().completion(model_id).erase()
        }),
    };
    Ok(factory)
}
