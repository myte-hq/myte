//! Backends for supported LLM providers
//!
//! Every provider client is erased down to a model factory:
//! a function mapping a model id to a [`DynModel`], the one type the
//! [`Harness`](crate::harness::Harness) builds agents from. Provider clients
//! are concrete per-vendor types, so the enum only remains for
//! [`Config`](crate::config::Config) serialization and display.

use std::sync::Arc;

use futures::channel::mpsc::UnboundedReceiver;
use rig::providers::anthropic::completion::claude_spec;
use rig::providers::chatgpt;
use rig::providers::gemini::GeminiConfig;
use rig::providers::ollama::OllamaConfig;
use rig::providers::openai;
use rig::providers::openai::OpenAIConfig;
use rig::providers::openai::wire::Dialect;
use rig::{DynModel, operation::Completion};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;

use crate::config::Config;
use crate::harness::{HarnessPromptEvent, HarnessPromptStream};
use crate::message::Message;
use crate::persona::Persona;
use crate::prompt::PromptOutput;
use crate::provider::auth::{CredentialHandle, Credentials};
use crate::tools::AgentToolEnv;

pub mod anthropic;
pub mod auth;
pub mod copilot;

/// Builds the model of `model_id` for the configured provider.
type ModelFactory = Arc<dyn Fn(&str) -> DynModel<Completion> + Send + Sync>;

/// Selects which supported LLM provider a [`Harness`](crate::harness::Harness) connects to.
/// Set inside [`Config`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(rename_all = "snake_case")]
pub enum ProviderChoice {
    /// Anthropic API.
    Anthropic,
    /// Azure OpenAPI Client
    Azure,
    /// ChatGPT subscription
    Chatgpt,
    /// GitHub Copilot.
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

impl ProviderChoice {
    /// Every provider, in display order.
    pub const ALL: [ProviderChoice; 10] = [
        ProviderChoice::Anthropic,
        ProviderChoice::Azure,
        ProviderChoice::Chatgpt,
        ProviderChoice::Copilot,
        ProviderChoice::DeepSeek,
        ProviderChoice::Gemini,
        ProviderChoice::Groq,
        ProviderChoice::HuggingFace,
        ProviderChoice::Mistral,
        ProviderChoice::Ollama,
    ];

    /// Human-readable provider name.
    pub fn label(&self) -> &'static str {
        match self {
            ProviderChoice::Anthropic => "Anthropic",
            ProviderChoice::Azure => "Azure OpenAI",
            ProviderChoice::Chatgpt => "ChatGPT",
            ProviderChoice::Copilot => "GitHub Copilot",
            ProviderChoice::DeepSeek => "DeepSeek",
            ProviderChoice::Gemini => "Gemini",
            ProviderChoice::Groq => "Groq",
            ProviderChoice::HuggingFace => "Hugging Face",
            ProviderChoice::Mistral => "Mistral",
            ProviderChoice::Ollama => "Ollama",
        }
    }

    /// Short lowercase name for env vars and display of settings.
    pub fn id(&self) -> &'static str {
        match self {
            ProviderChoice::Anthropic => "anthropic",
            ProviderChoice::Azure => "azure",
            ProviderChoice::Chatgpt => "chatgpt",
            ProviderChoice::Copilot => "copilot",
            ProviderChoice::DeepSeek => "deepseek",
            ProviderChoice::Gemini => "gemini",
            ProviderChoice::Groq => "groq",
            ProviderChoice::HuggingFace => "huggingface",
            ProviderChoice::Mistral => "mistral",
            ProviderChoice::Ollama => "ollama",
        }
    }

    /// Find a provider by [`id`](Self::id). Case and separators are ignored.
    pub fn parse(name: &str) -> Option<Self> {
        let key: String = name
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect();
        Self::ALL.into_iter().find(|choice| choice.id() == key)
    }

    /// True when the provider signs in through [`auth`](crate::provider::auth) instead of an API key.
    pub fn uses_oauth(&self) -> bool {
        matches!(self, ProviderChoice::Chatgpt | ProviderChoice::Copilot)
    }

    /// True when the provider can sign in through [`auth`](crate::auth).
    /// Anthropic is the one provider that also takes an API key.
    pub fn can_sign_in(&self) -> bool {
        self.uses_oauth() || matches!(self, ProviderChoice::Anthropic)
    }

    /// True when the sign-in runs in a browser instead of with a device code.
    pub fn signs_in_with_browser(&self) -> bool {
        matches!(self, ProviderChoice::Anthropic)
    }

    /// True when the provider works without an API key.
    pub fn key_is_optional(&self) -> bool {
        matches!(self, ProviderChoice::Ollama)
    }

    /// Extra request parameters for an agent on `model_id`.
    ///
    /// Anthropic models with adaptive thinking get it turned on with summarized text.
    /// Newer models omit the thinking text by default, and some keep thinking off.
    /// Models without adaptive thinking (e.g. Haiku 4.5) reject it, so they get nothing.
    pub fn agent_params(&self, model_id: &str) -> Option<Value> {
        match self {
            ProviderChoice::Anthropic => claude_spec(model_id)
                .is_none_or(|spec| spec.compat.adaptive_thinking)
                .then(|| json!({ "thinking": { "type": "adaptive", "display": "summarized" } })),
            _ => None,
        }
    }
}

/// A live connection to an LLM provider, erased to a model factory.
#[derive(Clone)]
pub struct ProviderClient {
    models: ModelFactory,
    credentials: CredentialHandle,
}

impl ProviderClient {
    /// Build a provider client from a [`Config`].
    pub fn new(config: &Config) -> crate::HarnessResult<Self> {
        let credentials = CredentialHandle::new(Credentials {
            api_key: config.api_key.clone(),
            base_url: config.base_url.clone(),
            account_id: None,
            copilot: None,
        });
        let models = build_model_factory(&config.provider_choice, &credentials)?;
        Ok(ProviderClient {
            models,
            credentials,
        })
    }

    /// The credentials every model of this client sends with. Replace them to rotate a token.
    pub fn credentials(&self) -> CredentialHandle {
        self.credentials.clone()
    }

    /// The model of `model_id` on this provider.
    pub fn model(&self, model_id: &str) -> DynModel<Completion> {
        (self.models)(model_id)
    }

    /// Prompt the provider, awaiting only the final output.
    /// Shared machinery lives in [`crate::harness::prompt_with`].
    pub async fn prompt(
        &self,
        persona: Persona,
        env: AgentToolEnv,
        input: &str,
        history: &[Message],
    ) -> crate::HarnessResult<PromptOutput> {
        crate::harness::prompt_with(persona, env, input, history).await
    }

    /// Prompt the provider, streaming events incrementally.
    /// Shared machinery lives in [`crate::harness::stream_with`].
    pub async fn stream_prompt(
        &self,
        persona: Persona,
        env: AgentToolEnv,
        event_rx: UnboundedReceiver<HarnessPromptEvent>,
        input: &str,
        history: &[Message],
    ) -> crate::HarnessResult<HarnessPromptStream> {
        crate::harness::stream_with(persona, env, event_rx, input, history).await
    }
}

/// Build the model factory of one provider: a client on its default
/// transport, erased to "model id to model". Every call reads the live
/// credentials, so a rotated token reaches the next model without a rebuild.
fn build_model_factory(
    choice: &ProviderChoice,
    credentials: &CredentialHandle,
) -> crate::HarnessResult<ModelFactory> {
    // An OpenAI-dialect vendor: the dialect's own completion route
    // (Responses for ChatGPT, Chat Completions for most gateways).
    fn openai_dialect(
        dialect: &'static Dialect,
        credentials: CredentialHandle,
    ) -> impl Fn(&str) -> DynModel<Completion> + Send + Sync {
        move |model_id: &str| {
            let creds = credentials.get();
            let mut cfg = OpenAIConfig::with_key(dialect, creds.api_key.as_str());
            if !creds.base_url.is_empty() {
                cfg = cfg.with_base_url(creds.base_url.as_str());
            }
            cfg.account_id = creds.account_id;
            cfg.client().completion(model_id).erase()
        }
    }

    let handle = credentials.clone();
    let factory: ModelFactory = match choice {
        ProviderChoice::Anthropic => Arc::new(move |model_id: &str| {
            anthropic::client(&handle.get())
                .completion(model_id)
                .erase()
        }),
        // Azure needs a deployment name as the "model id".
        ProviderChoice::Azure => Arc::new(openai_dialect(&openai::wire::AZURE, handle)),
        ProviderChoice::Chatgpt => Arc::new(openai_dialect(&chatgpt::DIALECT, handle)),
        ProviderChoice::Copilot => {
            Arc::new(move |model_id: &str| copilot::completion_model(&handle, model_id))
        }
        ProviderChoice::DeepSeek => Arc::new(openai_dialect(&openai::wire::DEEPSEEK, handle)),
        ProviderChoice::Gemini => Arc::new(move |model_id: &str| {
            let creds = handle.get();
            let mut cfg = GeminiConfig::new(creds.api_key.as_str());
            if !creds.base_url.is_empty() {
                cfg = cfg.with_base_url(creds.base_url.as_str());
            }
            cfg.client().completion(model_id).erase()
        }),
        ProviderChoice::Groq => Arc::new(openai_dialect(&openai::wire::GROQ, handle)),
        ProviderChoice::HuggingFace => Arc::new(openai_dialect(&openai::wire::HUGGINGFACE, handle)),
        ProviderChoice::Mistral => Arc::new(openai_dialect(&openai::wire::MISTRAL, handle)),
        ProviderChoice::Ollama => Arc::new(move |model_id: &str| {
            let creds = handle.get();
            let mut cfg = OllamaConfig::new();
            if !creds.base_url.is_empty() {
                cfg = cfg.with_base_url(creds.base_url.as_str());
            }
            if !creds.api_key.is_empty() {
                cfg = cfg.with_api_key(creds.api_key.as_str());
            }
            cfg.client().completion(model_id).erase()
        }),
    };
    Ok(factory)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_matches_every_id_loosely() {
        for choice in ProviderChoice::ALL {
            assert_eq!(ProviderChoice::parse(choice.id()), Some(choice.clone()));
            assert_eq!(
                ProviderChoice::parse(&choice.id().to_uppercase()),
                Some(choice)
            );
        }
        assert_eq!(
            ProviderChoice::parse("Hugging-Face"),
            Some(ProviderChoice::HuggingFace)
        );
        assert_eq!(ProviderChoice::parse("nope"), None);
    }

    #[test]
    fn only_subscription_providers_use_oauth() {
        let oauth: Vec<_> = ProviderChoice::ALL
            .into_iter()
            .filter(ProviderChoice::uses_oauth)
            .collect();
        assert_eq!(oauth, [ProviderChoice::Chatgpt, ProviderChoice::Copilot]);
    }

    #[test]
    fn anthropic_takes_a_key_or_a_browser_login() {
        let can: Vec<_> = ProviderChoice::ALL
            .into_iter()
            .filter(ProviderChoice::can_sign_in)
            .collect();
        assert_eq!(
            can,
            [
                ProviderChoice::Anthropic,
                ProviderChoice::Chatgpt,
                ProviderChoice::Copilot
            ]
        );
        assert!(ProviderChoice::Anthropic.signs_in_with_browser());
        assert!(!ProviderChoice::Anthropic.uses_oauth());
        assert!(!ProviderChoice::Copilot.signs_in_with_browser());
    }

    #[test]
    fn factory_reads_rotated_credentials_without_a_rebuild() {
        let config = Config {
            provider_choice: ProviderChoice::Ollama,
            base_url: "http://127.0.0.1:1".into(),
            api_key: String::new(),
            master_model_id: "m".into(),
            worker_model_id: "m".into(),
            scout_model_id: "m".into(),
        };
        let client = ProviderClient::new(&config).unwrap();
        let handle = client.credentials();
        assert!(handle.get().api_key.is_empty());
        handle.set(Credentials {
            api_key: "rotated".into(),
            ..handle.get()
        });
        assert_eq!(client.credentials().get().api_key, "rotated");
        let _model = client.model("m");
    }
}
