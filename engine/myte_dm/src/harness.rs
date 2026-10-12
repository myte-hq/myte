//! DM harness instance

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::channel::mpsc::UnboundedReceiver;
use futures::stream::{BoxStream, PollNext};
use futures::{StreamExt, stream};
use myte_core::campaign::Campaign;
use myte_core::command::{CommandEntry, CommandError, CommandOutput, CommandRegistry};
use rig::message::Message as RigMessage;

use crate::config::Config;
use crate::event::{EventSink, PromptEvent, StreamEvent, StreamMapper};
use crate::message::{Message, import_rig_messages};
use crate::persona::Persona;
use crate::prompt::{PromptInput, PromptOutput, extract_prompt_output};
use crate::provider::auth::CredentialHandle;
use crate::provider::{ProviderChoice, ProviderClient};
use crate::round::{AgentFactory, RoundLedger, RoundState};
use crate::session::{self, Awaiting, RoundEnd};
use crate::templating::{self, Templates};
use crate::tools::AgentToolEnv;
use crate::usage::TokenUsage;

/// Set to >1 to enable tool parallelism for all prompts.
const TOOL_CONCURRENCY: usize = 4;

/// A stream of LLM and game output created by prompting the harness.
pub type EventStream = BoxStream<'static, StreamEvent>;

/// Error type for [`Harness`](crate::harness::Harness) operations.
#[derive(Debug, thiserror::Error)]
pub enum HarnessError {
    /// JSON (de)serialization failure.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    /// Template rendering failure.
    #[error("template engine error: {0}")]
    Template(#[from] tera::Error),
    /// The input of a prompt is not valid, for example a `Reply` that the `Awaiting` does not accept.
    #[error("input error: {0}")]
    Input(String),
    /// Prompt failure from the agent loop.
    /// Boxed: the agent error carries the run's whole chat history.
    #[error("prompt error: {0}")]
    Prompt(Box<rig::completion::PromptError>),
}

impl From<rig::completion::PromptError> for HarnessError {
    fn from(error: rig::completion::PromptError) -> Self {
        Self::Prompt(Box::new(error))
    }
}

/// Result type for [`Harness`](crate::harness::Harness) operations.
pub type HarnessResult<T> = std::result::Result<T, HarnessError>;

/// Persistent harness state carrying a configuration for using a LLM provider
/// and a set of models for streaming Myte prompts.
///
/// To use a Harness it must be populated with templates for agent context generation,
/// matching what the dungeon master setup expects; see [`crate::persona`];
/// all templates are part of this collection of persona configurations.
///
/// Configuring templates lets you customize how Myte reacts to user input, by tweaking the instructions
/// of each persona and changing how campaign/session details are pulled into the context.
pub struct Harness {
    /// Shared harness configuration.
    config: Arc<Config>,
    /// A live connection to an LLM provider.
    client: ProviderClient,
    /// Registry for running commands on campaigns.
    commands: CommandRegistry,
    /// Cache of templates used to render agent context documents.
    templates: Templates,
}

impl Harness {
    /// Create a harness from a [`Config`], connecting to the configured LLM provider.
    /// Templates must be loaded with [`Harness::add_template`] before prompting.
    pub fn new(config: Config) -> HarnessResult<Self> {
        let client = ProviderClient::new(&config)?;
        Ok(Harness {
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

    /// Which LLM provider the harness connects to. Display code uses this to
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
    /// Fails with [`HarnessError::Input`] when the `Awaiting` of the input does not accept its `Reply`.
    pub async fn stream_prompt(&self, input: PromptInput) -> HarnessResult<EventStream> {
        let (input_text, history) =
            session::input_text(&input.awaiting, &input.reply, &input.history)?;
        let (event_tx, event_rx) = futures::channel::mpsc::unbounded();
        let sink = EventSink::from_sender(event_tx);
        let (persona, env) = self.prepare_round(&input, sink)?;
        stream_with(
            persona,
            env,
            event_rx,
            &input_text,
            history,
            input.awaiting.clone(),
        )
        .await
    }

    /// Start prompting the DM by just awaiting the end result without streaming.
    /// Bad UX; but useful for testing, experimentation, summaries
    pub async fn prompt(&self, input: PromptInput) -> HarnessResult<PromptOutput> {
        let (input_text, history) =
            session::input_text(&input.awaiting, &input.reply, &input.history)?;
        let (persona, env) = self.prepare_round(&input, EventSink::mute())?;
        prompt_with(persona, env, &input_text, history, &input.awaiting).await
    }

    /// Prepare a persona and environment for running the agent loop.
    /// May fail if creating a tera instance the from current list of templates fails.
    fn prepare_round(
        &self,
        input: &PromptInput,
        sink: EventSink,
    ) -> HarnessResult<(Persona, AgentToolEnv)> {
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
        Ok((session::master_persona(&input.awaiting, &input.mode), env))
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
/// `FinalResponse`, yield one [`StreamEvent::Failed`] carrying the
/// error description and every salvageable end-of-round asset (campaign
/// mutations, command log, transcripts of workers that finished).
/// Yield nothing if the round completed — the `End` event already fired.
fn failed_tail(
    completion: RoundCompletion,
    state: RoundState,
    ledger: RoundLedger,
    awaiting: Awaiting,
) -> impl futures::Stream<Item = StreamEvent> {
    stream::unfold(
        (completion, state, ledger, awaiting),
        |(completion, state, ledger, awaiting)| async move {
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
            // Master usage stays zero here: the harness cannot reconstruct
            // the partial master transcript nor its usage. The stream
            // consumer folds both and patches the payload.
            let partial = extract_prompt_output(
                Vec::new(),
                TokenUsage::default(),
                &state,
                &ledger,
                &awaiting,
                RoundEnd::Failed {
                    message: message.clone(),
                },
            );
            Some((
                StreamEvent::Failed { message, partial },
                (completion, state, ledger, awaiting),
            ))
        },
    )
}

/// Run a prompt through the configured provider, streaming events incrementally.
///
/// Shared machinery behind [`ProviderClient::stream_prompt`].
/// Builds the master agent, merges its stream with worker events from the tool
/// context channel, maps the master final response to [`StreamEvent::End`],
/// and appends a failure tail that emits [`StreamEvent::Failed`] when the
/// agent stream dies before producing a final response.
async fn stream_with(
    persona: Persona,
    env: AgentToolEnv,
    event_rx: UnboundedReceiver<StreamEvent>,
    input: &str,
    history: &[Message],
    awaiting: Awaiting,
) -> HarnessResult<EventStream> {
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
                    StreamEvent::master_prompt(ev)
                })
            }
        });

    let merged_stream = stream::select_with_strategy(event_rx, master_stream, always_first);

    // NOTE: The prompt stream is ended only when both of its inner streams are dropped,
    // which means this closure must never own a shared handle to any of them,
    // otherwise the stream *will* stall on end.
    // Clones for the failure tail; the map closure above owns the originals.
    let (tail_state, tail_ledger) = (state.clone(), ledger.clone());
    let value = awaiting.clone();
    let mapped_stream = merged_stream.map(move |event: StreamEvent| match event {
        StreamEvent::Prompt {
            ev:
                PromptEvent::FinalResponse {
                    new_messages,
                    usage,
                },
            worker_id: None,
        } => {
            // Map the Master Final Response (tm) to a richer type carrying full end-of-round details.
            map_completion.note_completed();
            let output = extract_prompt_output(
                new_messages,
                usage,
                &state,
                &ledger,
                &value,
                RoundEnd::Completed { op: None },
            );
            StreamEvent::End { output }
        }
        ev => ev,
    });

    Ok(Box::pin(mapped_stream.chain(failed_tail(
        completion,
        tail_state,
        tail_ledger,
        awaiting,
    ))))
}

/// Run a prompt through the configured provider, awaiting only the final output.
///
/// Shared machinery behind [`ProviderClient::prompt`].
async fn prompt_with(
    persona: Persona,
    env: AgentToolEnv,
    input: &str,
    history: &[Message],
    awaiting: &Awaiting,
) -> HarnessResult<PromptOutput> {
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
        awaiting,
        RoundEnd::Completed { op: None },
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
        let awaiting = Awaiting::Message;

        let tail = failed_tail(
            completion,
            RoundState::new(Campaign::default()),
            ledger,
            awaiting,
        );
        let items = futures::executor::block_on(async {
            futures::StreamExt::collect::<Vec<_>>(tail).await
        });

        let [StreamEvent::Failed { message, partial }] = &items[..] else {
            panic!("expected exactly one Failed event, got {items:?}");
        };
        assert_eq!(message, "boom");
        assert_eq!(partial.command_log.len(), 1);
        assert_eq!(partial.command_log[0].name, "set_campaign_title");
        assert!(partial.new_messages.is_empty());
        assert!(partial.campaign.is_none());
        assert!(matches!(partial.next, Awaiting::Recover { .. }));
    }

    #[test]
    fn yields_nothing_when_completed() {
        let completion = RoundCompletion::default();
        completion.note_completed();
        let awaiting = Awaiting::Message;

        let tail = failed_tail(
            completion,
            RoundState::new(Campaign::default()),
            RoundLedger::new(),
            awaiting,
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
            Awaiting::Message,
        );
        let items = futures::executor::block_on(async {
            futures::StreamExt::collect::<Vec<_>>(tail).await
        });
        let [StreamEvent::Failed { message, .. }] = &items[..] else {
            panic!("expected exactly one Failed event");
        };
        assert_eq!(message, "agent stream ended without a final response");
    }
}
