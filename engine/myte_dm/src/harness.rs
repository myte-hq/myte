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
use crate::event::{CallBook, EventSink, HarnessEvent, PromptEvent, StreamEvent, StreamMapper};
use crate::fold::TranscriptFold;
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
        let input_text = session::input_text(&input.awaiting, &input.reply, &input.history)?;
        let (event_tx, event_rx) = futures::channel::mpsc::unbounded();
        let sink = EventSink::from_sender(event_tx);
        let (persona, env) = self.prepare_round(&input, sink)?;
        stream_with(
            persona,
            env,
            event_rx,
            &input_text,
            &input.history,
            input.awaiting.clone(),
        )
        .await
    }

    /// Start prompting the DM by just awaiting the end result without streaming.
    /// Bad UX; but useful for testing, experimentation, summaries
    pub async fn prompt(&self, input: PromptInput) -> HarnessResult<PromptOutput> {
        let input_text = session::input_text(&input.awaiting, &input.reply, &input.history)?;
        let (persona, env) = self.prepare_round(&input, EventSink::mute())?;
        prompt_with(persona, env, &input_text, &input.history, &input.awaiting).await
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
            calls: CallBook::default(),
        };
        Ok((session::master_persona(&input.awaiting, &input.mode), env))
    }
}

/// Round-shared state of the master stream: whether a `FinalResponse` arrived,
/// the message of the last master stream error, and the master fold.
///
/// The merged stream feeds it the master events: the master stream, and the tool
/// results that the hook sends early through the sink. The tail of [`stream_with`] reads it. It lives
/// in shared handles, not on the stack of a stream future, so it outlives the stream.
#[derive(Clone)]
struct RoundCompletion {
    completed: Arc<AtomicBool>,
    failure: Arc<Mutex<Option<String>>>,
    fold: Arc<Mutex<TranscriptFold>>,
}

impl RoundCompletion {
    fn new(input_text: &str) -> Self {
        Self {
            completed: Arc::default(),
            failure: Arc::default(),
            fold: Arc::new(Mutex::new(TranscriptFold::new(input_text))),
        }
    }

    /// Fold one master event. `rig` streams end right after an error item,
    /// so the message of an error is the failure of the round.
    fn feed(&self, event: &PromptEvent) {
        if let PromptEvent::Error { message } = event {
            *self.failure.lock().unwrap() = Some(message.clone());
        }
        self.fold.lock().unwrap().feed(event);
    }

    fn note_completed(&self) {
        self.completed.store(true, Ordering::Relaxed);
    }
}

/// Tail of [`stream_with`]. When the merged stream ends without a master
/// `FinalResponse`, the round failed: yield a `WorkerEnd` for each worker
/// that did not end, then one `End` with [`RoundEnd::Failed`].
///
/// The output holds the folded master transcript, the worker transcripts
/// (folded for the workers that died), the command log and the campaign
/// mutations. Yield nothing if the round completed: the `End` event already fired.
fn failed_tail(
    completion: RoundCompletion,
    state: RoundState,
    ledger: RoundLedger,
    awaiting: Awaiting,
) -> impl futures::Stream<Item = StreamEvent> {
    stream::once(async move { failed_events(&completion, &state, &ledger, &awaiting) })
        .flat_map(stream::iter)
}

fn failed_events(
    completion: &RoundCompletion,
    state: &RoundState,
    ledger: &RoundLedger,
    awaiting: &Awaiting,
) -> Vec<StreamEvent> {
    if completion.completed.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let message = completion
        .failure
        .lock()
        .unwrap()
        .take()
        .unwrap_or_else(|| "agent stream ended without a final response".to_string());

    let mut events: Vec<StreamEvent> = ledger
        .close_open_workers()
        .into_iter()
        .map(|id| HarnessEvent::WorkerEnd { id }.into())
        .collect();

    let fold = std::mem::take(&mut *completion.fold.lock().unwrap());
    let (messages, usage) = fold.finish(ledger.take_settled(None));
    let output = extract_prompt_output(
        messages,
        usage,
        state,
        ledger,
        awaiting,
        RoundEnd::Failed { message },
    );
    events.push(StreamEvent::End { output });
    events
}

/// Run a prompt through the configured provider, streaming events incrementally.
///
/// Shared machinery behind [`ProviderClient::stream_prompt`].
/// Builds the master agent, merges its stream with worker events from the tool
/// context channel, and maps the master final response to [`StreamEvent::End`].
/// When the agent stream dies before a final response, a failure tail emits
/// an `End` with the folded output and [`RoundEnd::Failed`].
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
    let calls = env.calls.clone();
    drop(env); // Avoids the closure below ever capturing env by mistake (would stall the stream)

    fn always_first(_: &mut ()) -> PollNext {
        PollNext::Left
    }

    let completion = RoundCompletion::new(input);
    let map_completion = completion.clone();

    // One mapper per master stream: it correlates tool call and reasoning
    // events by stream part, so it must live as long as the stream. The
    // filter never holds the lock across an await, and one poller drives it.
    let mapper = Arc::new(Mutex::new(StreamMapper::new(calls)));
    let master_stream = agent
        .prompt(input)
        .history(outbound_history(history))
        .tool_concurrency(TOOL_CONCURRENCY)
        .stream()
        .filter_map(move |stream_item| {
            let mapper = mapper.clone();
            async move {
                mapper
                    .lock()
                    .unwrap()
                    .map_to_event(stream_item)
                    .map(StreamEvent::master_prompt)
            }
        });

    let merged_stream = stream::select_with_strategy(event_rx, master_stream, always_first);

    // NOTE: The prompt stream is ended only when both of its inner streams are dropped,
    // which means this closure must never own a shared handle to any of them,
    // otherwise the stream *will* stall on end.
    // Clones for the failure tail; the map closure above owns the originals.
    let (tail_state, tail_ledger) = (state.clone(), ledger.clone());
    let value = awaiting.clone();
    let mapped_stream = merged_stream.map(move |event: StreamEvent| {
        if let StreamEvent::Prompt {
            ev,
            worker_id: None,
        } = &event
        {
            map_completion.feed(ev);
        }
        match event {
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
        }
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
    use crate::message::{
        AssistantContent, ToolCall, ToolFunction, ToolResult, ToolResultContent, UserContent,
    };
    use crate::round::{CommandRecord, RoundLedger, RoundState};
    use crate::tools::WorkerId;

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

    fn text(text: &str) -> PromptEvent {
        PromptEvent::TextDelta {
            text: text.to_string(),
        }
    }

    fn collect(
        completion: RoundCompletion,
        ledger: RoundLedger,
        awaiting: Awaiting,
    ) -> Vec<StreamEvent> {
        let tail = failed_tail(
            completion,
            RoundState::new(Campaign::default()),
            ledger,
            awaiting,
        );
        futures::executor::block_on(tail.collect::<Vec<_>>())
    }

    fn failed_output(events: &[StreamEvent]) -> (&String, &PromptOutput) {
        match events.last() {
            Some(StreamEvent::End { output }) => match &output.end {
                RoundEnd::Failed { message } => (message, output),
                other => panic!("expected a failed round end, got {other:?}"),
            },
            other => panic!("expected an End event last, got {other:?}"),
        }
    }

    #[test]
    fn a_failed_round_ends_with_its_folded_transcript() {
        let completion = RoundCompletion::new("go");
        completion.feed(&text("partial"));
        completion.feed(&PromptEvent::ToolCall {
            tool_call: ToolCall {
                id: "p1".to_string(),
                internal_call_id: "k1".to_string(),
                function: ToolFunction {
                    name: "set_campaign_title".to_string(),
                    arguments: serde_json::json!({}),
                },
            },
            internal_call_id: "k1".to_string(),
        });
        completion.feed(&PromptEvent::Usage {
            usage: TokenUsage {
                input_tokens: 12,
                ..Default::default()
            },
        });
        completion.feed(&PromptEvent::Error {
            message: "boom".to_string(),
        });
        let ledger = RoundLedger::new();
        ledger.record_command(record("set_campaign_title"));

        let events = collect(completion, ledger, Awaiting::Message);
        assert_eq!(events.len(), 1);
        let (message, output) = failed_output(&events);

        assert_eq!(message, "boom");
        assert_eq!(output.usage.input_tokens, 12);
        assert_eq!(output.command_log.len(), 1);
        assert!(output.campaign.is_none());
        assert!(matches!(output.next, Awaiting::Recover { .. }));

        let [first, assistant, answer] = &output.new_messages[..] else {
            panic!(
                "expected input, partial answer and a synthetic result: {:?}",
                output.new_messages
            );
        };
        assert!(matches!(first, Message::User { content }
            if matches!(&content[0], UserContent::Text { text } if text == "go")));
        assert!(matches!(assistant, Message::Assistant { content }
            if matches!(&content[0], AssistantContent::Text { text } if text == "partial")));
        assert!(matches!(answer, Message::User { content }
            if matches!(&content[0], UserContent::ToolResult { result } if result.is_error)));
    }

    #[test]
    fn a_failed_round_answers_a_resolved_call_with_its_settled_result() {
        let completion = RoundCompletion::new("go");
        completion.feed(&PromptEvent::ToolCall {
            tool_call: ToolCall {
                id: "p1".to_string(),
                internal_call_id: "k1".to_string(),
                function: ToolFunction {
                    name: "set_campaign_title".to_string(),
                    arguments: serde_json::json!({}),
                },
            },
            internal_call_id: "k1".to_string(),
        });
        let ledger = RoundLedger::new();
        ledger.settle_call(
            None,
            ToolResult {
                id: "p1".to_string(),
                name: "set_campaign_title".to_string(),
                internal_call_id: String::new(),
                is_error: false,
                content: vec![ToolResultContent::Text {
                    text: "title set".to_string(),
                }],
            },
        );

        let events = collect(completion, ledger, Awaiting::Message);
        let (_, output) = failed_output(&events);

        let Some(Message::User { content }) = output.new_messages.last() else {
            panic!("expected the answers last: {:?}", output.new_messages);
        };
        let [UserContent::ToolResult { result }] = &content[..] else {
            panic!("expected one tool result: {content:?}");
        };
        assert_eq!(result.internal_call_id, "k1");
        assert!(!result.is_error);
        assert!(matches!(&result.content[..],
            [ToolResultContent::Text { text }] if text == "title set"));
    }

    #[test]
    fn a_failed_round_closes_its_open_workers() {
        let ledger = RoundLedger::new();
        let worker = WorkerId::new();
        ledger.open_worker(&worker, "look up the gate");
        ledger.feed_worker(&worker, &text("the gate is"));

        let events = collect(RoundCompletion::new("go"), ledger, Awaiting::Message);

        assert!(matches!(&events[0],
            StreamEvent::Harness { ev: HarnessEvent::WorkerEnd { id } } if *id == worker));
        let (_, output) = failed_output(&events);
        let transcript = &output.worker_messages[&worker];
        assert_eq!(transcript.len(), 2);
        assert!(matches!(&transcript[1], Message::Assistant { content }
            if matches!(&content[0], AssistantContent::Text { text } if text == "the gate is")));
    }

    #[test]
    fn a_failed_recovery_keeps_the_awaiting_it_recovers() {
        let awaiting = Awaiting::Recover {
            failure: "first".to_string(),
            after: Box::new(Awaiting::Message),
        };
        let events = collect(RoundCompletion::new("retry"), RoundLedger::new(), awaiting);
        let (_, output) = failed_output(&events);
        assert!(matches!(&output.next, Awaiting::Recover { after, .. }
            if matches!(**after, Awaiting::Message)));
    }

    #[test]
    fn yields_nothing_when_completed() {
        let completion = RoundCompletion::new("go");
        completion.note_completed();
        assert!(collect(completion, RoundLedger::new(), Awaiting::Message).is_empty());
    }

    #[test]
    fn falls_back_to_generic_message() {
        let events = collect(
            RoundCompletion::new("go"),
            RoundLedger::new(),
            Awaiting::Message,
        );
        let (message, _) = failed_output(&events);
        assert_eq!(message, "agent stream ended without a final response");
    }
}
