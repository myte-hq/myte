use derive_more::From;
use futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender};
use futures::stream::{BoxStream, PollNext};
use futures::{StreamExt, stream};
use myte_core::campaign::Campaign;
use myte_core::command::{CommandEntry, CommandRegistry, CommandResult};
use rig_core::agent::{MultiTurnStreamItem, StreamingError};
use rig_core::client::CompletionClient;
use rig_core::prelude::{Prompt, StreamingPrompt};
use rig_core::tool::ToolCallExtensions;
use serde::{Deserialize, Serialize};
use tera::Tera;
use ts_rs::TS;

use crate::EngineResult;
use crate::config::Config;
use crate::message::Message;
use crate::persona::PersonaRender;
use crate::prompt::{CommandLogEntry, PromptEvent, PromptInput, PromptOutput};
use crate::provider::ProviderBackend;
use crate::tools::ToolContext;

/// Persistent engine state; holds several key assets:
/// - engine configuration
/// - a connection to an LLM provider
/// - a command registry for running commands on campaigns
/// - a templating engine (`tera`) where templates are cached
pub struct Engine {
    backend: ProviderBackend,
    commands: CommandRegistry,
    config: Config,
    tera: Tera,
}

/// A stream of LLM and game output created by prompting the engine.
pub type EnginePromptStream = BoxStream<'static, EnginePromptEvent>;

/// Union of events sent by the backing LLM provider and events sent by the game engine.
#[derive(Clone, Debug, Serialize, Deserialize, TS, From)]
#[serde(untagged)] // Collapses into a single `PromptEvent | EngineEvent` typedef in TS
pub enum EnginePromptEvent {
    Prompt(PromptEvent),
    Engine(EngineEvent),
}

/// Special engine events. Used to improve UX by sharing details
/// that would otherwise be lost or hard to parse from the `rig` event stream.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EngineEvent {
    /// The engine has executed a campaign command.
    Command {
        log_entry: CommandLogEntry,
        // internal_call_id: String,
    },
    /// A worker agent has started streaming due to a tool call by master.
    WorkerStackPush {
        name: String,
        prompt: String,
        // internal_call_id: String,
    },
    /// A worker agent is done streaming.
    WorkerStackPop,
}

impl Engine {
    pub fn new(config: Config) -> EngineResult<Self> {
        let backend = ProviderBackend::new(&config)?;
        Ok(Engine {
            backend,
            commands: CommandRegistry::default(),
            config,
            tera: Tera::new(),
        })
    }

    /// Insert (or replace) a LLM context template.
    pub fn add_template(&mut self, name: &str, content: &str) {
        self.tera.add_raw_template(name, content).unwrap();
    }

    /// List loaded LLM context templates.
    pub fn list_loaded_templates(&self) -> impl Iterator<Item = &str> {
        self.tera.get_template_names()
    }

    /// Get a command by name if it exists (snake_case)
    pub fn get_command(&self, name: &str) -> Option<&CommandEntry> {
        self.commands.get(name)
    }

    /// List available commands as an iterator of refs: (name, entry)
    pub fn list_commands(&self) -> impl Iterator<Item = (&str, &CommandEntry)> {
        self.commands.list()
    }

    /// Run a command by name with a set of args and a target campaign.
    /// Fails if the args do not match the command parameters shape.
    pub fn invoke_command(
        &self,
        name: &str,
        args: &serde_json::Value,
        campaign: &mut Campaign,
    ) -> CommandResult<serde_json::Value> {
        self.commands.invoke(name, args, campaign)
    }

    /// Start prompting the DM, streaming events incrementally.
    /// `PromptEvent::End` marks the end of the stream.
    pub async fn stream_prompt(&self, input: PromptInput) -> EngineResult<EnginePromptStream> {
        let (event_tx, event_rx) = mpsc::unbounded();
        let (persona, tool_cx) = self.prepare(&input, Some(event_tx))?;
        let input_text = input.mode.to_string();
        let stream = self
            .backend
            .stream_prompt(
                persona,
                tool_cx,
                event_rx,
                &self.config,
                &input_text,
                &input.history,
            )
            .await;

        Ok(stream)
    }

    /// Start prompting the DM by just awaiting the end result without streaming.
    /// Bad UX; but useful for testing & experimentation
    pub async fn prompt(&self, input: PromptInput) -> EngineResult<PromptOutput> {
        let (persona, tool_cx) = self.prepare(&input, None)?;
        let input_text = input.mode.to_string();
        self.backend
            .prompt(persona, tool_cx, &self.config, &input_text, &input.history)
            .await
    }

    fn prepare(
        &self,
        input: &PromptInput,
        event_tx: Option<UnboundedSender<EnginePromptEvent>>,
    ) -> EngineResult<(PersonaRender, ToolContext)> {
        let mut tera_cx = tera::Context::new();
        tera_cx.insert("campaign", &input.campaign);
        let persona = input.mode.persona().render(&self.tera, &tera_cx)?;
        let tool_cx = ToolContext::new(input.campaign.clone(), event_tx);
        Ok((persona, tool_cx))
    }
}

pub async fn stream_with<C>(
    client: &C,
    persona: PersonaRender,
    tool_cx: ToolContext,
    event_rx: UnboundedReceiver<EnginePromptEvent>,
    config: &Config,
    input: &str,
    history: &Vec<Message>,
) -> EnginePromptStream
where
    C: CompletionClient,
    C::CompletionModel: 'static,
{
    let agent = persona.build_agent(client, config);

    fn always_first(_: &mut ()) -> PollNext {
        PollNext::Left
    }

    enum MergedItem<R> {
        Master(Result<MultiTurnStreamItem<R>, StreamingError>),
        Worker(PromptEvent),
        Engine(EngineEvent),
    }

    let master_stream = agent
        .stream_prompt(input)
        .history(history.clone())
        .max_turns(10)
        .tool_extensions({
            let mut exts = ToolCallExtensions::new();
            exts.insert(tool_cx.clone());
            exts
        })
        .await;

    let merged_stream = stream::select_with_strategy(
        event_rx.map(|ev| match ev {
            EnginePromptEvent::Prompt(ev) => MergedItem::Worker(ev),
            EnginePromptEvent::Engine(ev) => MergedItem::Engine(ev),
        }),
        master_stream.map(MergedItem::Master),
        always_first,
    );

    Box::pin(merged_stream.filter_map(move |item| {
        let cx = tool_cx.clone();

        async move {
            match item {
                MergedItem::Master(multi_turn_stream_item) => {
                    crate::prompt::map_to_event(multi_turn_stream_item, &cx)
                        .map(EnginePromptEvent::from)
                }
                MergedItem::Worker(prompt_event) => Some(prompt_event.into()),
                MergedItem::Engine(engine_event) => Some(engine_event.into()),
            }
        }
    }))
}

pub async fn prompt_with<C>(
    client: &C,
    persona: PersonaRender,
    tool_cx: ToolContext,
    config: &Config,
    input: &str,
    history: &Vec<Message>,
) -> crate::EngineResult<PromptOutput>
where
    C: CompletionClient,
    C::CompletionModel: 'static,
{
    let agent = persona.build_agent(client, config);

    let response = agent
        .prompt(input)
        .history(history.clone())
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
