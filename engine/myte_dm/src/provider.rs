/// Inner provider logic of the harness; allows using it with multiple backends
///
/// `rig` is generic over providers, but because of how Rust generics work,
/// each individual agent and stream needs a concrete provider type somewhere in the call stack.
/// So we use an enum, exposing a hard coded subset of rig's supported providers.
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use futures::StreamExt;
use rig_core::client::CompletionClient;
use rig_core::prelude::{Prompt, StreamingPrompt};
use rig_core::providers::copilot;
use rig_core::providers::ollama;
use rig_core::tool::ToolCallExtensions;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::config::Config;
use crate::persona::PersonaRender;
use crate::prompt::PromptOutput;
use crate::prompt::{CommandLogEntry, PromptEvent, PromptStream};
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
        history: &Transcript,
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
        cmd_log_rx: Receiver<CommandLogEntry>,
        config: &Config,
        input: &str,
        history: &Transcript,
    ) -> PromptStream {
        match self {
            ProviderBackend::Ollama(client) => {
                Self::stream_with(client, persona, tool_cx, cmd_log_rx, config, input, history)
                    .await
            }
            ProviderBackend::Copilot(client) => {
                Self::stream_with(client, persona, tool_cx, cmd_log_rx, config, input, history)
                    .await
            }
        }
    }

    async fn prompt_with<C>(
        client: &C,
        persona: PersonaRender,
        tool_cx: ToolContext,
        config: &Config,
        input: &str,
        history: &Transcript,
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

        Ok(crate::prompt::extract_prompt_output(response, &tool_cx))
    }

    async fn stream_with<C>(
        client: &C,
        persona: PersonaRender,
        tool_cx: ToolContext,
        cmd_rx: Receiver<CommandLogEntry>,
        config: &Config,
        input: &str,
        history: &Transcript,
    ) -> PromptStream
    where
        C: CompletionClient,
        C::CompletionModel: 'static,
    {
        let cmd_log_rx = Arc::new(Mutex::new(cmd_rx));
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

        Box::pin(
            stream
                .filter_map(move |item| {
                    let cx = tool_cx.clone();
                    let rx = cmd_log_rx.clone();

                    async move {
                        let event = crate::prompt::map_to_event(item, &cx);
                        let mut events: Vec<PromptEvent> = Vec::new();

                        // Have to capture engine commands first and emit them before the provider events;
                        // prevents accidental cmd's after End and is safe because cmds coincide with tool result stream events from rig.
                        while let Ok(entry) = rx.lock().unwrap().try_recv() {
                            events.push(PromptEvent::EngineCommandOutput { output: entry });
                        }
                        if let Some(e) = event {
                            events.push(e);
                        }

                        if events.is_empty() {
                            None
                        } else {
                            Some(events)
                        }
                    }
                })
                .flat_map(futures::stream::iter),
        )
    }
}
