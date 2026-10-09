//! DM Engine instance

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::channel::mpsc::UnboundedReceiver;
use futures::stream::{BoxStream, PollNext};
use futures::{StreamExt, stream};
use myte_core::campaign::Campaign;
use myte_core::command::{CommandEntry, CommandError, CommandOutput, CommandRegistry};
use rig::message::Message as RigMessage;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::config::Config;
use crate::message::{Message, import_rig_messages};
use crate::persona::Persona;
use crate::prompt::{PromptEvent, PromptInput, PromptOutput, StreamMapper, extract_prompt_output};
use crate::provider::auth::CredentialHandle;
use crate::provider::{ProviderChoice, ProviderClient};
use crate::round::{AgentFactory, CommandRecord, RoundLedger, RoundState};
use crate::templating::Templates;
use crate::tools::{AgentToolEnv, WorkerId};
use crate::usage::TokenUsage;
use crate::{EngineResult, templating};

/// Set to >1 to enable tool parallelism for all prompts.
const TOOL_CONCURRENCY: usize = 4;

/// A stream of LLM and game output created by prompting the engine.
pub type EnginePromptStream = BoxStream<'static, EnginePromptEvent>;

/// Persistent engine state carrying a configuration for using a LLM provider
/// and a set of models for streaming Myte prompts.
///
/// To use an Engine it must be populated with templates for agent context generation,
/// matching what the dungeon master setup expects; see [`crate::persona`];
/// all templates are part of this collection of persona configurations.
///
/// Configuring templates lets you customize how Myte reacts to user input, by tweaking the instructions
/// of each persona and changing how campaign/session details are pulled into the context.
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

    /// Live credentials of the provider connection. Replace them to rotate a token in place.
    pub fn credentials(&self) -> CredentialHandle {
        self.client.credentials()
    }

    /// Which LLM provider the engine connects to. Display code uses this to
    /// pick provider-specific interpretations of token usage.
    pub fn provider_choice(&self) -> &ProviderChoice {
        &self.config.provider_choice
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
            self.client.clone(),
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

/// Round-completion tracking shared between the master stream map and the
/// failure tail of [`stream_with`]: whether a `FinalResponse` arrived, and
/// the message of the last master stream error if one did not.
#[derive(Clone, Default)]
struct RoundCompletion {
    completed: Arc<AtomicBool>,
    failure: Arc<Mutex<Option<String>>>,
}

impl RoundCompletion {
    fn note_error(&self, message: &str) {
        *self.failure.lock().unwrap() = Some(message.to_string());
    }

    fn note_completed(&self) {
        self.completed.store(true, Ordering::Relaxed);
    }
}

/// Tail of [`stream_with`]: when the merged stream ends without a master
/// `FinalResponse`, yield one [`EnginePromptEvent::Failed`] carrying the
/// error description and every salvageable end-of-round asset (campaign
/// mutations, command log, transcripts of workers that finished).
/// Yield nothing if the round completed — the `End` event already fired.
fn failed_tail(
    completion: RoundCompletion,
    state: RoundState,
    ledger: RoundLedger,
) -> impl futures::Stream<Item = EnginePromptEvent> {
    stream::unfold(
        (completion, state, ledger),
        |(completion, state, ledger)| async move {
            // Yield exactly one Failed event: `swap` reads and consumes in one
            // step, so a completed round yields nothing and the tail ends
            // after its first (and only) event.
            if completion.completed.swap(true, Ordering::Relaxed) {
                return None;
            }
            let message = completion
                .failure
                .lock()
                .unwrap()
                .take()
                .unwrap_or_else(|| "agent stream ended without a final response".to_string());
            // Master usage stays zero here: the engine cannot reconstruct
            // the partial master transcript nor its usage. The stream
            // consumer folds both and patches the payload.
            let partial = extract_prompt_output(Vec::new(), TokenUsage::default(), &state, &ledger);
            Some((
                EnginePromptEvent::Failed { message, partial },
                (completion, state, ledger),
            ))
        },
    )
}

/// Run a prompt through the configured provider, streaming events incrementally.
///
/// Shared machinery behind [`ProviderClient::stream_prompt`].
/// Builds the master agent, merges its stream with worker events from the tool
/// context channel, maps the master final response to [`EnginePromptEvent::End`],
/// and appends a failure tail that emits [`EnginePromptEvent::Failed`] when the
/// agent stream dies before producing a final response.
pub async fn stream_with(
    persona: Persona,
    env: AgentToolEnv,
    event_rx: UnboundedReceiver<EnginePromptEvent>,
    input: &str,
    history: &[Message],
) -> EngineResult<EnginePromptStream> {
    let agent = env.factory.build_agent(persona, &env)?;

    // Clone the inner env handles used to handle stream end.
    let state = env.factory.state().clone();
    let ledger = env.ledger.clone();
    drop(env); // Avoids the closure below ever capturing env by mistake (would stall the stream)

    fn always_first(_: &mut ()) -> PollNext {
        PollNext::Left
    }

    let completion = RoundCompletion::default();
    let filter_completion = completion.clone();
    let map_completion = completion.clone();

    // One mapper per master stream: it correlates tool call and reasoning
    // events by stream part, so it must live as long as the stream. The
    // filter never holds the lock across an await, and one poller drives it.
    let mapper = Arc::new(Mutex::new(StreamMapper::default()));
    let master_stream = agent
        .prompt(input)
        .history(outbound_history(history))
        .tool_concurrency(TOOL_CONCURRENCY)
        .stream()
        .filter_map(move |stream_item| {
            let mapper = mapper.clone();
            let completion = filter_completion.clone();
            async move {
                mapper.lock().unwrap().map_to_event(stream_item).map(|ev| {
                    // `rig` streams end right after an error item; remember the
                    // message for the failure tail of this stream.
                    if let PromptEvent::Error { message } = &ev {
                        completion.note_error(message);
                    }
                    EnginePromptEvent::master_prompt(ev)
                })
            }
        });

    let merged_stream = stream::select_with_strategy(event_rx, master_stream, always_first);

    // NOTE: The prompt stream is ended only when both of its inner streams are dropped,
    // which means this closure must never own a shared handle to any of them,
    // otherwise the stream *will* stall on end.
    // Clones for the failure tail; the map closure above owns the originals.
    let (tail_state, tail_ledger) = (state.clone(), ledger.clone());
    let mapped_stream = merged_stream.map(move |event: EnginePromptEvent| match event {
        EnginePromptEvent::Prompt {
            ev:
                PromptEvent::FinalResponse {
                    new_messages,
                    usage,
                },
            worker_id: None,
        } => {
            // Map the Master Final Response (tm) to a richer type carrying full end-of-round details.
            map_completion.note_completed();
            let output = extract_prompt_output(new_messages, usage, &state, &ledger);
            EnginePromptEvent::End { output }
        }
        ev => ev,
    });

    Ok(Box::pin(mapped_stream.chain(failed_tail(
        completion,
        tail_state,
        tail_ledger,
    ))))
}

/// Run a prompt through the configured provider, awaiting only the final output.
///
/// Shared machinery behind [`ProviderClient::prompt`].
pub async fn prompt_with(
    persona: Persona,
    env: AgentToolEnv,
    input: &str,
    history: &[Message],
) -> crate::EngineResult<PromptOutput> {
    let agent = env.factory.build_agent(persona, &env)?;
    let response = agent
        .prompt(input)
        .history(outbound_history(history))
        .tool_concurrency(TOOL_CONCURRENCY)
        .await?;

    let new_messages = import_rig_messages(response.messages);

    Ok(extract_prompt_output(
        new_messages,
        TokenUsage::from(response.usage),
        env.factory.state(),
        &env.ledger,
    ))
}

/// The history a `rig` prompt run starts from: only messages that convert.
fn outbound_history(history: &[Message]) -> Vec<RigMessage> {
    history
        .iter()
        .filter(|message| message.has_content())
        .cloned()
        .map(RigMessage::from)
        .collect()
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
    /// Marks the end of a failed stream; the agent round died before producing
    /// a final response.
    ///
    /// Carries every salvageable end-of-round asset: campaign mutations
    /// committed by commands that ran, the command log, and transcripts of
    /// workers that finished. `partial.new_messages` is empty: the engine
    /// cannot reconstruct the partial master transcript. Stream consumers
    /// fold it themselves; commit what you folded, plus this error marker.
    #[serde(rename_all = "camelCase")]
    Failed {
        /// Error description.
        message: String,
        /// Salvaged end-of-round state; `new_messages` is always empty.
        partial: PromptOutput,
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

#[cfg(test)]
mod failed_tail_tests {
    use super::*;
    use crate::round::{CommandRecord, RoundLedger, RoundState};

    fn record(name: &str) -> CommandRecord {
        CommandRecord {
            worker_id: None,
            cmd_id: "c1".to_string(),
            name: name.to_string(),
            icon: "i".to_string(),
            summary: "s".to_string(),
            success: true,
            mutated: true,
            message: "m".to_string(),
        }
    }

    #[test]
    fn yields_failed_once_with_salvage() {
        let completion = RoundCompletion::default();
        completion.note_error("boom");
        let ledger = RoundLedger::new();
        ledger.record_command(record("set_campaign_title"));

        let tail = failed_tail(completion, RoundState::new(Campaign::default()), ledger);
        let items = futures::executor::block_on(async {
            futures::StreamExt::collect::<Vec<_>>(tail).await
        });

        let [EnginePromptEvent::Failed { message, partial }] = &items[..] else {
            panic!("expected exactly one Failed event, got {items:?}");
        };
        assert_eq!(message, "boom");
        assert_eq!(partial.command_log.len(), 1);
        assert_eq!(partial.command_log[0].name, "set_campaign_title");
        assert!(partial.new_messages.is_empty());
        assert!(partial.campaign.is_none());
    }

    #[test]
    fn yields_nothing_when_completed() {
        let completion = RoundCompletion::default();
        completion.note_completed();

        let tail = failed_tail(
            completion,
            RoundState::new(Campaign::default()),
            RoundLedger::new(),
        );
        let items = futures::executor::block_on(async {
            futures::StreamExt::collect::<Vec<_>>(tail).await
        });
        assert!(items.is_empty());
    }

    #[test]
    fn falls_back_to_generic_message() {
        let tail = failed_tail(
            RoundCompletion::default(),
            RoundState::new(Campaign::default()),
            RoundLedger::new(),
        );
        let items = futures::executor::block_on(async {
            futures::StreamExt::collect::<Vec<_>>(tail).await
        });
        let [EnginePromptEvent::Failed { message, .. }] = &items[..] else {
            panic!("expected exactly one Failed event");
        };
        assert_eq!(message, "agent stream ended without a final response");
    }
}
