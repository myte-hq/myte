//! DM Engine instance

use std::sync::Arc;

use futures::channel::mpsc::UnboundedReceiver;
use futures::stream::{BoxStream, PollNext};
use futures::{StreamExt, stream};
use myte_core::campaign::Campaign;
use myte_core::command::{CommandEntry, CommandError, CommandOutput, CommandRegistry};
use rig_core::agent::PromptResponse;
use rig_core::client::CompletionClient;
use rig_core::prelude::{Prompt, StreamingPrompt};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::config::Config;
use crate::message::{Message, import_rig_messages};
use crate::persona::Persona;
use crate::prompt::{PromptEvent, PromptInput, PromptOutput, extract_prompt_output, stamp_prompt_outcomes};
use crate::provider::ProviderClient;
use crate::round::{AgentFactory, CommandRecord, RoundLedger, RoundState};
use crate::templating::Templates;
use crate::tools::{AgentToolEnv, WorkerId};
use crate::{EngineResult, templating};

/// Set to >1 to enable tool parallelism for all prompts.
const TOOL_CONCURRENCY: usize = 4;

/// A stream of LLM and game output created by prompting the engine.
pub type EnginePromptStream = BoxStream<'static, EnginePromptEvent>;

/// Persistent engine state; holds several key assets:
pub struct Engine {
    /// Shared engine configuration.
    config: Arc<Config>,
    /// A live connection to an LLM provider.
    client: ProviderClient,
    /// Registry for running commands on campaigns.
    commands: CommandRegistry,
    /// Cache of templates used to render agent context documents.
    templates: Templates,
}

impl Engine {
    /// Create an engine from a [`Config`], connecting to the configured LLM provider.
    /// Templates must be loaded with [`Engine::add_template`] before prompting.
    pub fn new(config: Config) -> EngineResult<Self> {
        let client = ProviderClient::new(&config)?;
        Ok(Engine {
            client,
            commands: CommandRegistry::default(),
            config: Arc::new(config),
            templates: Templates::new(),
        })
    }

    /// Insert (or replace) a LLM context template.
    pub fn add_template(&mut self, name: &str, content: &str) {
        self.templates.insert(name, content);
    }

    /// List loaded LLM context templates.
    pub fn list_loaded_templates(&self) -> impl Iterator<Item = &str> {
        self.templates.list_names()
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
    ) -> Result<CommandOutput, CommandError> {
        self.commands.invoke(name, args, campaign)
    }

    /// Start prompting the DM, streaming events incrementally.
    /// `PromptEvent::End` marks the end of the stream.
    pub async fn stream_prompt(&self, input: PromptInput) -> EngineResult<EnginePromptStream> {
        let (event_tx, event_rx) = futures::channel::mpsc::unbounded();
        let sink = EventSink::from_sender(event_tx);
        let (persona, env) = self.prepare_round(&input, sink)?;
        let input_text = input.mode.as_input_text();
        let stream = self
            .client
            .stream_prompt(persona, env, event_rx, &input_text, &input.history)
            .await?;

        Ok(stream)
    }

    /// Start prompting the DM by just awaiting the end result without streaming.
    /// Bad UX; but useful for testing, experimentation, summaries
    pub async fn prompt(&self, input: PromptInput) -> EngineResult<PromptOutput> {
        let (persona, prompt_cx) = self.prepare_round(&input, EventSink::mute())?;
        let input_text = input.mode.as_input_text();
        self.client
            .prompt(persona, prompt_cx, &input_text, &input.history)
            .await
    }

    /// Prepare a persona and environment for running the agent loop.
    /// May fail if creating a tera instance the from current list of templates fails.
    fn prepare_round(
        &self,
        input: &PromptInput,
        sink: EventSink,
    ) -> EngineResult<(Persona, AgentToolEnv)> {
        let state = RoundState::new(input.campaign.clone());
        let ledger = RoundLedger::new();
        let factory = AgentFactory::new(
            Arc::new(templating::create_tera_instance(&self.templates, &state)?),
            self.config.clone(),
            state,
        );
        let env = AgentToolEnv {
            worker_id: None,
            ledger,
            sink,
            factory,
        };
        Ok((input.mode.build_persona(), env))
    }
}

/// Run a prompt through any concrete `rig` client, streaming events incrementally.
///
/// Shared machinery behind [`ProviderClient::stream_prompt`].
/// Builds the master agent, merges its stream with worker events from the tool
/// context channel, and maps the master final response to [`EnginePromptEvent::End`].
pub async fn stream_with<C>(
    client: Arc<C>,
    persona: Persona,
    env: AgentToolEnv,
    event_rx: UnboundedReceiver<EnginePromptEvent>,
    input: &str,
    history: &[Message],
) -> EngineResult<EnginePromptStream>
where
    C: CompletionClient + Send + Sync + 'static,
    C::CompletionModel: 'static,
{
    let (agent, outcome_log) = env.factory.build_agent(client, persona, &env)?;

    // Clone the inner env handles used to handle stream end.
    let state = env.factory.state().clone();
    let ledger = env.ledger.clone();
    drop(env); // Avoids the closure below ever capturing env by mistake (would stall the stream)

    fn always_first(_: &mut ()) -> PollNext {
        PollNext::Left
    }

    let master_stream = agent
        .stream_prompt(input)
        .history(history.to_vec())
        .tool_concurrency(TOOL_CONCURRENCY)
        .await
        .filter_map(move |stream_item| {
            let outcome_log = outcome_log.clone();
            async move {
                crate::prompt::map_to_event(stream_item).map(|mut ev| {
                    stamp_prompt_outcomes(&mut ev, &outcome_log);
                    EnginePromptEvent::master_prompt(ev)
                })
            }
        });

    let merged_stream = stream::select_with_strategy(event_rx, master_stream, always_first);

    // NOTE: The prompt stream is ended only when both of its inner streams are dropped,
    // which means this closure must never own a shared handle to any of them,
    // otherwise the stream *will* stall on end.
    Ok(Box::pin(merged_stream.map(
        move |event: EnginePromptEvent| match event {
            EnginePromptEvent::Prompt {
                ev: PromptEvent::FinalResponse { new_messages },
                worker_id: None,
            } => {
                // Map the Master Final Response (tm) to a richer type carrying full end-of-round details.
                let output = extract_prompt_output(new_messages, &state, &ledger);
                EnginePromptEvent::End { output }
            }
            ev => ev,
        },
    )))
}

/// Run a prompt through any concrete `rig` client, awaiting only the final output.
///
/// Shared machinery behind [`ProviderClient::prompt`].
pub async fn prompt_with<C>(
    client: Arc<C>,
    persona: Persona,
    env: AgentToolEnv,
    input: &str,
    history: &[Message],
) -> crate::EngineResult<PromptOutput>
where
    C: CompletionClient + Send + Sync + 'static,
    C::CompletionModel: 'static,
{
    let (agent, outcome_log) = env.factory.build_agent(client, persona, &env)?;
    let response: PromptResponse = agent
        .prompt(input)
        .history(history.to_vec())
        .tool_concurrency(TOOL_CONCURRENCY)
        .extended_details()
        .await?;

    let mut new_messages = import_rig_messages(response.messages.unwrap_or_default());
    outcome_log.stamp_messages(&mut new_messages);

    Ok(extract_prompt_output(
        new_messages,
        env.factory.state(),
        &env.ledger,
    ))
}

/// Union of events sent by the backing LLM provider and events sent by the game engine.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")] // Collapses into a single `PromptEvent | EngineEvent` typedef in TS
pub enum EnginePromptEvent {
    /// An event from an LLM agent, tagged with the agent it came from.
    #[serde(rename_all = "camelCase")]
    Prompt {
        /// The underlying provider stream event.
        ev: PromptEvent,
        /// The [`WorkerId`] of the worker agent that emitted this event.
        /// `None` marks the master agent.
        worker_id: Option<WorkerId>,
    },
    /// An event emitted by the game engine itself. See [`EngineEvent`].
    Engine {
        /// The engine event payload.
        ev: EngineEvent,
    },
    /// Marks the end of the stream; carries the authoritative output of the round.
    /// Consumers should drop their accumulated delta state in favor of this payload.
    End {
        /// The final, authoritative output of the agent round.
        output: PromptOutput,
    },
}

impl From<EngineEvent> for EnginePromptEvent {
    fn from(ev: EngineEvent) -> Self {
        Self::engine(ev)
    }
}

impl From<PromptOutput> for EnginePromptEvent {
    fn from(output: PromptOutput) -> Self {
        Self::End { output }
    }
}

impl EnginePromptEvent {
    /// Wrap an [`EngineEvent`] as a stream event.
    pub fn engine(ev: EngineEvent) -> Self {
        Self::Engine { ev }
    }

    /// Wrap a [`PromptEvent`] emitted by the master agent.
    pub fn master_prompt(ev: PromptEvent) -> Self {
        Self::Prompt {
            ev,
            worker_id: None,
        }
    }

    /// Wrap a [`PromptEvent`] emitted by a worker agent, tagged by its [`WorkerId`].
    pub fn worker_prompt(ev: PromptEvent, id: WorkerId) -> Self {
        Self::Prompt {
            ev,
            worker_id: Some(id),
        }
    }
}

/// Special engine events. Used to improve UX by sharing details
/// that would otherwise be lost or hard to parse from the `rig` event stream.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EngineEvent {
    /// The engine has executed a campaign command.
    Command {
        /// A user-inspectable record of the executed command.
        record: CommandRecord,
        // internal_call_id: String,
    },
    /// A worker agent has started streaming due to a tool call by its parent agent.
    #[serde(rename_all = "camelCase")]
    WorkerStart {
        /// Unique id of the worker agent that started.
        id: WorkerId,
        /// Id of the worker that spawned this worker, if any.
        /// `None` marks a worker spawned by the master agent.
        parent_id: Option<WorkerId>,
        /// Name of the worker persona.
        name: String,
        /// User-facing title of the task given to the worker.
        title: String,
        /// Instruction text given to the worker.
        prompt: String,
        // internal_call_id: String,
    },
    /// A worker agent is done streaming.
    WorkerEnd {
        /// Unique id of the worker agent that finished.
        id: WorkerId,
    },
}

/// Stream-lifetime event pipe. Clones of this value may only life inside
/// the master stream's ownership tree, to avoid stalling the engine.
#[derive(Clone)]
pub struct EventSink(Option<futures::channel::mpsc::UnboundedSender<EnginePromptEvent>>);

impl EventSink {
    pub fn from_sender(tx: futures::channel::mpsc::UnboundedSender<EnginePromptEvent>) -> Self {
        Self(Some(tx))
    }

    pub fn mute() -> Self {
        Self(None)
    }

    pub fn is_live(&self) -> bool {
        self.0.is_some()
    }

    pub fn command(&self, record: CommandRecord) {
        let Some(tx) = &self.0 else {
            return;
        };
        let _ = tx.unbounded_send(EngineEvent::Command { record }.into());
    }

    pub fn worker_started(
        &self,
        id: &WorkerId,
        parent_id: Option<&WorkerId>,
        name: String,
        title: String,
        prompt: String,
    ) {
        let Some(tx) = &self.0 else {
            return;
        };
        let _ = tx.unbounded_send(
            EngineEvent::WorkerStart {
                id: id.clone(),
                parent_id: parent_id.cloned(),
                name,
                title,
                prompt,
            }
            .into(),
        );
    }

    pub fn worker_ended(&self, id: &WorkerId) {
        let Some(tx) = &self.0 else {
            return;
        };
        let _ = tx.unbounded_send(EngineEvent::WorkerEnd { id: id.clone() }.into());
    }

    pub fn worker_prompt_event(&self, ev: PromptEvent, worker_id: &WorkerId) {
        let Some(tx) = &self.0 else {
            return;
        };
        let _ = tx.unbounded_send(EnginePromptEvent::Prompt {
            ev,
            worker_id: Some(worker_id.clone()),
        });
    }
}
