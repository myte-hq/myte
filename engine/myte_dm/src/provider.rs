use futures::StreamExt;
use rig_core::client::CompletionClient;
use rig_core::prelude::{Prompt, StreamingPrompt};
use rig_core::providers::copilot;
use rig_core::providers::ollama;
use rig_core::tool::ToolCallExtensions;

use crate::config::Config;
use crate::event_stream::EventStream;
use crate::harness::{PromptOutput, extract_prompt_output};
use crate::persona::PersonaRender;
use crate::tools::ToolContext;
use crate::transcript::History;

pub enum ProviderBackend {
    Ollama(rig_core::providers::ollama::Client),
    Copilot(rig_core::providers::copilot::Client),
}

pub enum ProviderChoice {
    Ollama,
    Copilot,
}

impl ProviderBackend {
    pub fn new(config: &Config) -> crate::Result<Self> {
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
        history: &History,
    ) -> crate::Result<PromptOutput> {
        match self {
            ProviderBackend::Ollama(client) => {
                Self::prompt_with(client, persona, tool_cx, config, input, history).await
            }
            ProviderBackend::Copilot(client) => {
                Self::prompt_with(client, persona, tool_cx, config, input, history).await
            }
        }
    }

    pub async fn stream_prompt(
        &self,
        persona: PersonaRender,
        tool_cx: ToolContext,
        config: &Config,
        input: &str,
        history: &History,
    ) -> EventStream {
        match self {
            ProviderBackend::Ollama(client) => {
                Self::stream_with(client, persona, tool_cx, config, input, history).await
            }
            ProviderBackend::Copilot(client) => {
                Self::stream_with(client, persona, tool_cx, config, input, history).await
            }
        }
    }

    async fn prompt_with<C>(
        client: &C,
        persona: PersonaRender,
        tool_cx: ToolContext,
        config: &Config,
        input: &str,
        history: &History,
    ) -> crate::Result<PromptOutput>
    where
        C: CompletionClient,
        C::CompletionModel: 'static,
    {
        let agent = persona.build_agent(client, config);

        let response = agent
            .prompt(input)
            .history(history.messages.clone())
            .max_turns(10)
            .extended_details()
            .tool_extensions({
                let mut exts = ToolCallExtensions::new();
                exts.insert(tool_cx.clone());
                exts
            })
            .await?;

        Ok(extract_prompt_output(response, &tool_cx))
    }

    async fn stream_with<C>(
        client: &C,
        persona: PersonaRender,
        tool_cx: ToolContext,
        config: &Config,
        input: &str,
        history: &History,
    ) -> EventStream
    where
        C: CompletionClient,
        C::CompletionModel: 'static,
    {
        let agent = persona.build_agent(client, config);

        let stream = agent
            .stream_prompt(input)
            .history(history.messages.clone())
            .max_turns(10)
            .tool_extensions({
                let mut exts = ToolCallExtensions::new();
                exts.insert(tool_cx.clone());
                exts
            })
            .await;

        Box::pin(stream.filter_map(move |item| {
            let cx = tool_cx.clone();
            async move { crate::event_stream::map_to_event(item, &cx) }
        }))
    }
}
