//! The harness runs one round per prompt. It builds the master agent, merges its
//! stream with the events that tools send through the [`EventSink`], and closes the
//! round with one [`StreamEvent::End`]. The round protocol lives in [`crate::session`].

use std::sync::{Arc, Mutex};

use futures::channel::mpsc::UnboundedReceiver;
use futures::stream::{AbortHandle, AbortRegistration, Abortable, BoxStream, PollNext};
use futures::{Stream, StreamExt, future, stream};
use myte_core::Campaign;
use myte_core::command::{CommandEntry, CommandError, CommandOutput, CommandRegistry};
use rig::agent::MultiTurnStreamItem;
use rig::completion::PromptError;
use rig::message::Message as RigMessage;

use crate::config::Config;
use crate::event::{CallBook, EventSink, HarnessEvent, PromptEvent, StreamEvent, StreamMapper};
use crate::extra::ExtraContext;
use crate::fold::TranscriptFold;
use crate::message::{AssistantContent, Message, Target, UserContent, import_rig_messages};
use crate::persona::Persona;
use crate::prompt::{PromptInput, PromptOutput, extract_prompt_output};
use crate::provider::auth::CredentialHandle;
use crate::provider::{ProviderChoice, ProviderClient};
use crate::round::{AgentFactory, PlayFacts, RoundLedger, RoundState};
use crate::session::{self, Awaiting, FailureCause, GameMode, RoundEnd, SessionOp};
use myte_core::sight::Viewer;
use crate::templating::{self, Templates};
use crate::tools::AgentToolEnv;
use crate::usage::TokenUsage;

/// Set to >1 to enable tool parallelism for all prompts.
const TOOL_CONCURRENCY: usize = 4;

/// A stream of LLM and game output created by prompting the harness.
pub type EventStream = BoxStream<'static, StreamEvent>;

/// The engine side of an interrupt. Make one for each round, keep its
/// [`handle`](Self::handle), and pass it to [`Harness::stream_prompt`].
/// See [cancel and interrupt](crate::session#cancel-and-interrupt).
pub struct Interrupt(AbortRegistration);

impl Interrupt {
    pub fn new() -> Self {
        Self(AbortHandle::new_pair().1)
    }

    /// The handle that interrupts the round of this `Interrupt`.
    pub fn handle(&self) -> InterruptHandle {
        InterruptHandle(self.0.handle())
    }
}

impl Default for Interrupt {
    fn default() -> Self {
        Self::new()
    }
}

/// Interrupts a round: the stream stops and ends with [`RoundEnd::Interrupted`].
/// An interrupt after the `End` of the round does nothing.
/// Dropping the handle does not interrupt.
#[derive(Clone, Debug)]
pub struct InterruptHandle(AbortHandle);

impl InterruptHandle {
    pub fn interrupt(&self) {
        self.0.abort();
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HarnessError {
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("template engine error: {0}")]
    Template(#[from] tera::Error),
    /// The input of a prompt is not valid, for example a `Reply` that the `Awaiting` does not accept.
    #[error("input error: {0}")]
    Input(String),
    /// Boxed: the agent error carries the whole chat history of the run.
    #[error("prompt error: {0}")]
    Prompt(Box<rig::completion::PromptError>),
}

impl From<rig::completion::PromptError> for HarnessError {
    fn from(error: rig::completion::PromptError) -> Self {
        Self::Prompt(Box::new(error))
    }
}

pub type HarnessResult<T> = std::result::Result<T, HarnessError>;

/// A provider connection, plus the templates and commands that rounds use.
///
/// Personas render their preamble and context documents from templates, see
/// [`crate::persona`]. Add every template that the personas name before the first prompt.
pub struct Harness {
    /// Shared with the [`AgentFactory`] of each round.
    config: Arc<Config>,
    client: ProviderClient,
    commands: CommandRegistry,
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
    /// `StreamEvent::End` marks the end of the stream.
    /// The handle of `interrupt` stops the round, see [`InterruptHandle`].
    /// Fails with [`HarnessError::Input`] when the `Awaiting` of the input does not accept its `Reply`.
    pub async fn stream_prompt(
        &self,
        input: PromptInput,
        interrupt: Interrupt,
    ) -> HarnessResult<EventStream> {
        let input_message = session::input_message(
            &input.awaiting,
            &input.reply,
            &input.mode,
            input.table.as_ref(),
        )?;
        let (event_tx, event_rx) = futures::channel::mpsc::unbounded();
        let sink = EventSink::from_sender(event_tx);
        let (persona, env, phase) = self.prepare_round(&input, sink)?;
        let history = round_history(&phase, &input.history, &input_message);
        stream_with(
            persona,
            env,
            event_rx,
            input_message,
            history,
            phase,
            interrupt,
        )
        .await
    }

    /// Start prompting the DM by just awaiting the end result without streaming.
    /// Bad UX; but useful for testing, experimentation, summaries
    pub async fn prompt(&self, input: PromptInput) -> HarnessResult<PromptOutput> {
        let input_message = session::input_message(
            &input.awaiting,
            &input.reply,
            &input.mode,
            input.table.as_ref(),
        )?;
        let (persona, env, phase) = self.prepare_round(&input, EventSink::mute())?;
        let history = round_history(&phase, &input.history, &input_message);
        prompt_with(persona, env, input_message, history, &phase).await
    }

    /// The master persona of the round, the env that its agent and tools share, and the
    /// [phase](Awaiting::phase) that the round answers.
    /// Fails when a play prompt has no table view or no active slot, or when the templates
    /// do not compile into a tera instance.
    fn prepare_round(
        &self,
        input: &PromptInput,
        sink: EventSink,
    ) -> HarnessResult<(Persona, AgentToolEnv, Awaiting)> {
        let play = matches!(input.mode, GameMode::Play);
        let table = input.table.as_ref();
        if play && table.and_then(|t| t.active.as_ref()).is_none() {
            return Err(HarnessError::Input(
                "a play prompt needs a table view with an active slot".to_string(),
            ));
        }
        let phase = input.awaiting.phase(&input.reply, table);
        let persona = session::master_persona(&input.awaiting, &input.reply, &input.mode, table);
        let state = RoundState::with_table(
            input.campaign.clone(),
            input.table.clone(),
            play_facts(input, &phase),
        );
        let ledger = RoundLedger::new();
        let extra = (input.extra_context.as_deref())
            .map(ExtraContext::new)
            .map(Arc::new);
        let factory = AgentFactory::new(
            Arc::new(templating::create_tera_instance(&self.templates, &state)?),
            Arc::new(templating::create_round_context(input, extra.as_deref())),
            self.config.clone(),
            self.client.clone(),
            state,
            extra,
        );
        let env = AgentToolEnv {
            worker_id: None,
            ledger,
            sink,
            factory,
            calls: CallBook::default(),
        };
        Ok((persona, env, phase))
    }
}

/// The play facts of a round, see [`PlayFacts`]. Default outside play mode.
fn play_facts(input: &PromptInput, phase: &Awaiting) -> PlayFacts {
    let slot = (input.table.as_ref()).and_then(|t| t.active.as_ref());
    let Some(slot) = slot.filter(|_| matches!(input.mode, GameMode::Play)) else {
        return PlayFacts::default();
    };
    let resolve = phase.is_resolve() || slot.is_world();
    let proposal = phase.resolve_proposal().cloned();
    let action_time = (proposal.as_ref())
        .map(|p| p.action.duration(&input.campaign))
        .unwrap_or_default();
    let lookup = match (resolve, slot.character()) {
        (false, Some(character)) => Viewer::Character(character.clone()),
        _ => Viewer::Omniscient,
    };
    PlayFacts {
        lookup,
        proposal,
        requires_end_turn: resolve,
        action_time,
    }
}

/// The history that the master of a round reads. In a resolve phase, the dungeon master reads
/// the chat only from the last [`UserContent::Action`] on, so the player chat of the discussion
/// never reaches it. See [turns](crate::session#turns).
fn round_history<'h>(phase: &Awaiting, history: &'h [Message], input: &Message) -> &'h [Message] {
    if !phase.is_resolve() {
        return history;
    }
    if has_action(input) {
        return &[];
    }
    match history.iter().rposition(has_action) {
        Some(start) => &history[start..],
        None => history,
    }
}

fn has_action(message: &Message) -> bool {
    matches!(message, Message::User { content }
        if content.iter().any(|item| matches!(item, UserContent::Action { .. })))
}

/// Put the input message back as the first message of the round. `rig` reads an action
/// item as a note, so its copy of the input loses the [`UserContent::Action`].
fn restore_input(new_messages: &mut [Message], input: &Message) {
    if has_action(input)
        && let Some(first @ Message::User { .. }) = new_messages.first_mut()
    {
        *first = input.clone();
    }
}

/// Round-shared state of the master stream: whether a `FinalResponse` arrived,
/// the message of the last master stream error, and the master fold.
///
/// The merged stream feeds it the master events: the master stream, and the tool
/// results that the hook sends early through the sink. The tail of [`stream_with`] reads it. It lives
/// in shared handles, not on the stack of a stream future, so it outlives the stream.
#[derive(Clone)]
struct RoundCompletion(Arc<Mutex<CompletionInner>>);

struct CompletionInner {
    completed: bool,
    failure: Option<(String, FailureCause)>,
    fold: TranscriptFold,
}

impl RoundCompletion {
    fn new(input: Message) -> Self {
        Self(Arc::new(Mutex::new(CompletionInner {
            completed: false,
            failure: None,
            fold: TranscriptFold::new(input),
        })))
    }

    /// Fold one master event. `rig` streams end right after an error item,
    /// so the message of an error is the failure of the round.
    fn feed(&self, event: &PromptEvent) {
        let mut inner = self.0.lock().unwrap();
        if let PromptEvent::Error { message, cause } = event {
            inner.failure = Some((message.clone(), *cause));
        }
        inner.fold.feed(event);
    }

    fn note_completed(&self) {
        self.0.lock().unwrap().completed = true;
    }
}

/// Tail of [`stream_with`]. When the merged stream ends without a master
/// `FinalResponse`, the round is unfinished: yield a `WorkerEnd` for each worker
/// that did not end, then one `End`. The round end is [`RoundEnd::Interrupted`]
/// after an interrupt, and [`RoundEnd::Failed`] otherwise. An interrupt wins over a failure.
///
/// The output holds the folded master transcript, the worker transcripts
/// (folded for the workers that died), the command log and the campaign
/// mutations. Yield nothing if the round completed: the `End` event already fired.
fn unfinished_tail(
    completion: RoundCompletion,
    state: RoundState,
    ledger: RoundLedger,
    awaiting: Awaiting,
    interrupt: AbortHandle,
) -> impl Stream<Item = StreamEvent> {
    stream::once(
        async move { unfinished_events(&completion, &state, &ledger, &awaiting, &interrupt) },
    )
    .flat_map(stream::iter)
}

fn unfinished_events(
    completion: &RoundCompletion,
    state: &RoundState,
    ledger: &RoundLedger,
    awaiting: &Awaiting,
    interrupt: &AbortHandle,
) -> Vec<StreamEvent> {
    let mut completion = completion.0.lock().unwrap();
    if completion.completed {
        return Vec::new();
    }
    let end = if interrupt.is_aborted() {
        RoundEnd::Interrupted
    } else {
        let (message, cause) = completion.failure.take().unwrap_or_else(|| {
            (
                "agent stream ended without a final response".to_string(),
                FailureCause::Agent,
            )
        });
        RoundEnd::Failed { message, cause }
    };

    let mut events: Vec<StreamEvent> = ledger
        .close_open_workers()
        .into_iter()
        .map(|id| HarnessEvent::WorkerEnd { id }.into())
        .collect();

    let fold = std::mem::take(&mut completion.fold);
    let (messages, usage) = fold.finish(ledger.take_settled(None));
    let output = Box::new(extract_prompt_output(
        messages, usage, state, ledger, awaiting, end,
    ));
    events.push(StreamEvent::End { output });
    events
}

/// Build the master agent and hand its stream to [`round_stream`].
async fn stream_with(
    persona: Persona,
    env: AgentToolEnv,
    event_rx: UnboundedReceiver<StreamEvent>,
    input: Message,
    history: &[Message],
    awaiting: Awaiting,
    interrupt: Interrupt,
) -> HarnessResult<EventStream> {
    let (agent, context) = env.factory.build_agent(persona, &env)?;
    let target = env.factory.target(&context.model_id);
    env.sink.agent_context(None, context);
    let round = RoundHandles {
        state: env.factory.state().clone(),
        ledger: env.ledger.clone(),
        calls: env.calls.clone(),
    };
    // `env` holds an `EventSink`. A sink that lives in the round stream keeps
    // `event_rx` open, and the stream never ends.
    drop(env);

    let master = agent
        .prompt(RigMessage::from(input.clone()))
        .history(outbound_history(history, &target))
        .tool_concurrency(TOOL_CONCURRENCY)
        .stream();
    Ok(round_stream(
        master, event_rx, round, input, awaiting, interrupt,
    ))
}

/// The round-shared handles of the master agent env that the round stream needs.
struct RoundHandles {
    state: RoundState,
    ledger: RoundLedger,
    calls: CallBook,
}

/// Merge the `rig` stream of the master agent with the events that tools send
/// through the sink, and map the master final response to [`StreamEvent::End`].
/// When the merged stream stops before a final response, because of an error or an
/// interrupt, the [unfinished tail](unfinished_tail) emits an `End` with the folded output.
fn round_stream<S>(
    master: S,
    event_rx: UnboundedReceiver<StreamEvent>,
    round: RoundHandles,
    input: Message,
    awaiting: Awaiting,
    interrupt: Interrupt,
) -> EventStream
where
    S: Stream<Item = Result<MultiTurnStreamItem, PromptError>> + Send + 'static,
{
    let RoundHandles {
        state,
        ledger,
        calls,
    } = round;

    fn always_first(_: &mut ()) -> PollNext {
        PollNext::Left
    }

    let input_copy = input.clone();
    let completion = RoundCompletion::new(input);
    let map_completion = completion.clone();

    // One mapper per master stream: it correlates tool call and reasoning
    // events by stream part, so it must live as long as the stream.
    //
    // The master stream yields one item for each `rig` item, also for the items that
    // map to no event. A `filter_map` would poll `rig` on past a dropped late tool
    // result, into the next turn, and the text of that turn would pass the early
    // result that waits in `event_rx`. One item per `rig` item lets the select below
    // drain `event_rx` first.
    let mut mapper = StreamMapper::new(calls);
    let master_stream = master.map(move |stream_item| {
        mapper
            .map_to_event(stream_item)
            .map(StreamEvent::master_prompt)
    });

    // Abort the merged stream, not only the master stream: tools that run keep
    // `event_rx` open. Dropping the merged stream drops the running tools and workers.
    let interrupted = interrupt.0.handle();
    let merged_stream = Abortable::new(
        stream::select_with_strategy(event_rx.map(Some), master_stream, always_first),
        interrupt.0,
    )
    .filter_map(future::ready);

    // NOTE: The merged stream ends only when the master stream ends and every
    // `EventSink` is dropped. Never move a sink into the closures below,
    // or the stream *will* stall on end.
    let (tail_state, tail_ledger) = (state.clone(), ledger.clone());
    let end_awaiting = awaiting.clone();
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
                // Only the master FinalResponse ends the round. Worker final responses pass through.
                map_completion.note_completed();
                let mut new_messages = new_messages;
                restore_input(&mut new_messages, &input_copy);
                let end = completion_end(&state, &new_messages);
                let output = Box::new(extract_prompt_output(
                    new_messages,
                    usage,
                    &state,
                    &ledger,
                    &end_awaiting,
                    end,
                ));
                StreamEvent::End { output }
            }
            ev => ev,
        }
    });

    Box::pin(mapped_stream.chain(unfinished_tail(
        completion,
        tail_state,
        tail_ledger,
        awaiting,
        interrupted,
    )))
}

/// Build the master agent and await only the final output.
async fn prompt_with(
    persona: Persona,
    env: AgentToolEnv,
    input: Message,
    history: &[Message],
    awaiting: &Awaiting,
) -> HarnessResult<PromptOutput> {
    let (agent, context) = env.factory.build_agent(persona, &env)?;
    let target = env.factory.target(&context.model_id);
    let input_copy = input.clone();
    let response = agent
        .prompt(RigMessage::from(input))
        .history(outbound_history(history, &target))
        .tool_concurrency(TOOL_CONCURRENCY)
        .await?;

    let mut new_messages = import_rig_messages(response.messages);
    restore_input(&mut new_messages, &input_copy);
    let end = completion_end(env.factory.state(), &new_messages);

    Ok(extract_prompt_output(
        new_messages,
        TokenUsage::from(response.usage),
        env.factory.state(),
        &env.ledger,
        awaiting,
        end,
    ))
}

/// The end of a run that produced a final response: [`RoundEnd::Completed`]
/// with the session op the master set, if any.
///
/// A final response can hold no message text: the model can leave its whole
/// reply in reasoning, which the user never sees. With no session op either,
/// such a round gives the user nothing to read or act on, so it fails with
/// [`FailureCause::Agent`] and the backend recovers it, see
/// [recovery](crate::session#recovery). A round that set an op completes as
/// before: its choices or its checkpoint give the user the next step.
///
/// A dungeon master round in play mode fails the same way when it did not set
/// [`SessionOp::EndTurn`], see [turns](crate::session#turns).
fn completion_end(state: &RoundState, new_messages: &[Message]) -> RoundEnd {
    let op = state.take_op();
    if state.play().requires_end_turn && !matches!(op, Some(SessionOp::EndTurn { .. })) {
        return RoundEnd::Failed {
            message: NO_END_TURN.to_string(),
            cause: FailureCause::Agent,
        };
    }
    if op.is_none() && !has_output_text(new_messages) {
        return RoundEnd::Failed {
            message: SILENT_ROUND.to_string(),
            cause: FailureCause::Agent,
        };
    }
    RoundEnd::Completed { op }
}

/// The failure message of a dungeon master round in play mode that did not close its turn.
const NO_END_TURN: &str = "the dungeon master round ended without end_turn: \
     resolve the turn, then call end_turn";

/// The failure message of a silent round, see [`completion_end`]. The client
/// shows it, and the note of the recovery round quotes it.
const SILENT_ROUND: &str = "the round ended with no message text and no choices: \
     reasoning never reaches the user";

/// `true` when an assistant message of the round holds text the user can read.
/// Reasoning and tool calls do not count.
fn has_output_text(messages: &[Message]) -> bool {
    messages.iter().any(|message| match message {
        Message::Assistant { content, .. } => content.iter().any(
            |item| matches!(item, AssistantContent::Text { text, .. } if !text.trim().is_empty()),
        ),
        _ => false,
    })
}

/// The history a `rig` prompt run on `target` starts from: only messages that convert,
/// with no reasoning from turns that `target` did not write.
fn outbound_history(history: &[Message], target: &Target) -> Vec<RigMessage> {
    history
        .iter()
        .cloned()
        .map(|message| message.without_foreign_reasoning(target))
        .filter(Message::has_content)
        .map(RigMessage::from)
        .collect()
}

#[cfg(test)]
mod unfinished_tail_tests {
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
        collect_with(completion, ledger, awaiting, AbortHandle::new_pair().0)
    }

    fn collect_with(
        completion: RoundCompletion,
        ledger: RoundLedger,
        awaiting: Awaiting,
        interrupt: AbortHandle,
    ) -> Vec<StreamEvent> {
        let tail = unfinished_tail(
            completion,
            RoundState::new(Campaign::default()),
            ledger,
            awaiting,
            interrupt,
        );
        futures::executor::block_on(tail.collect::<Vec<_>>())
    }

    fn interrupted() -> AbortHandle {
        let handle = AbortHandle::new_pair().0;
        handle.abort();
        handle
    }

    fn failed_output(events: &[StreamEvent]) -> (&String, &PromptOutput) {
        match events.last() {
            Some(StreamEvent::End { output }) => match &output.end {
                RoundEnd::Failed { message, .. } => (message, output),
                other => panic!("expected a failed round end, got {other:?}"),
            },
            other => panic!("expected an End event last, got {other:?}"),
        }
    }

    #[test]
    fn a_failed_round_ends_with_its_folded_transcript() {
        let completion = RoundCompletion::new(Message::user_text("go"));
        completion.feed(&text("partial"));
        completion.feed(&PromptEvent::ToolCall {
            tool_call: ToolCall {
                id: "p1".to_string(),
                internal_call_id: "k1".to_string(),
                function: ToolFunction {
                    name: "set_campaign_title".to_string(),
                    arguments: serde_json::json!({}),
                },
                native: None,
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
            cause: FailureCause::Transient,
        });
        let ledger = RoundLedger::new();
        ledger.record_command(record("set_campaign_title"), || {});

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
        assert!(matches!(assistant, Message::Assistant { content, .. }
            if matches!(&content[0], AssistantContent::Text { text, .. } if text == "partial")));
        assert!(matches!(answer, Message::User { content }
            if matches!(&content[0], UserContent::ToolResult { result } if result.is_error)));
    }

    #[test]
    fn a_failed_round_answers_a_resolved_call_with_its_settled_result() {
        let completion = RoundCompletion::new(Message::user_text("go"));
        completion.feed(&PromptEvent::ToolCall {
            tool_call: ToolCall {
                id: "p1".to_string(),
                internal_call_id: "k1".to_string(),
                function: ToolFunction {
                    name: "set_campaign_title".to_string(),
                    arguments: serde_json::json!({}),
                },
                native: None,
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
        ledger.open_worker(&worker, "look up the gate", || {});
        ledger.feed_worker(&worker, &text("the gate is"));

        let events = collect(
            RoundCompletion::new(Message::user_text("go")),
            ledger,
            Awaiting::Message,
        );

        assert!(matches!(&events[0],
            StreamEvent::Harness { ev: HarnessEvent::WorkerEnd { id } } if *id == worker));
        let (_, output) = failed_output(&events);
        let transcript = &output.worker_messages[&worker];
        assert_eq!(transcript.len(), 2);
        assert!(matches!(&transcript[1], Message::Assistant { content, .. }
            if matches!(&content[0], AssistantContent::Text { text, .. } if text == "the gate is")));
    }

    #[test]
    fn a_failed_recovery_keeps_the_awaiting_it_recovers() {
        let awaiting = Awaiting::Message.next(&RoundEnd::Failed {
            message: "first".to_string(),
            cause: FailureCause::Transient,
        });
        let events = collect(
            RoundCompletion::new(Message::user_text("retry")),
            RoundLedger::new(),
            awaiting,
        );
        let (_, output) = failed_output(&events);
        assert!(
            matches!(&output.next, Awaiting::Recover { after, failures: 2, .. }
            if matches!(**after, Awaiting::Message))
        );
    }

    #[test]
    fn yields_nothing_when_completed() {
        let completion = RoundCompletion::new(Message::user_text("go"));
        completion.note_completed();
        assert!(collect(completion, RoundLedger::new(), Awaiting::Message).is_empty());
    }

    #[test]
    fn an_interrupt_after_the_end_yields_nothing() {
        let completion = RoundCompletion::new(Message::user_text("go"));
        completion.note_completed();
        let events = collect_with(
            completion,
            RoundLedger::new(),
            Awaiting::Message,
            interrupted(),
        );
        assert!(events.is_empty());
    }

    #[test]
    fn an_interrupt_wins_over_a_failure() {
        let completion = RoundCompletion::new(Message::user_text("go"));
        completion.feed(&PromptEvent::Error {
            message: "connection reset".to_string(),
            cause: FailureCause::Transient,
        });
        let awaiting = Awaiting::Message.next(&RoundEnd::Failed {
            message: "first".to_string(),
            cause: FailureCause::Transient,
        });

        let events = collect_with(completion, RoundLedger::new(), awaiting, interrupted());

        let Some(StreamEvent::End { output }) = events.last() else {
            panic!("expected an End event last, got {events:?}");
        };
        assert!(matches!(output.end, RoundEnd::Interrupted));
        assert!(matches!(output.next, Awaiting::FollowUp));
    }

    #[test]
    fn falls_back_to_generic_message() {
        let events = collect(
            RoundCompletion::new(Message::user_text("go")),
            RoundLedger::new(),
            Awaiting::Message,
        );
        let (message, output) = failed_output(&events);
        assert_eq!(message, "agent stream ended without a final response");
        assert!(matches!(
            output.end,
            RoundEnd::Failed {
                cause: FailureCause::Agent,
                ..
            }
        ));
    }
}

#[cfg(test)]
mod interrupt_tests {
    use std::time::Duration;

    use rig::agent::AgentBuilder;
    use rig::test_utils::{MockCompletionModel, MockStreamEvent, MockToolError};
    use rig::tool::{Tool, ToolContext};
    use serde::Deserialize;
    use serde_json::json;

    use super::*;
    use crate::fold::UNANSWERED_CALL;
    use crate::message::{AssistantContent, UserContent};
    use crate::round::{CommandRecord, SettledResults};
    use crate::test_util::{answer, text_of};
    use crate::tools::WorkerId;

    #[derive(Deserialize)]
    struct NoArgs {}

    fn no_parameters() -> serde_json::Value {
        json!({ "type": "object", "properties": {} })
    }

    /// Records a command and resolves at once.
    struct Brief(RoundLedger);

    impl Tool for Brief {
        const NAME: &'static str = "edit_brief";
        type Error = MockToolError;
        type Args = NoArgs;
        type Output = String;

        fn description(&self) -> String {
            "brief".to_string()
        }

        fn parameters(&self) -> serde_json::Value {
            no_parameters()
        }

        async fn call(&self, _: &mut ToolContext, _: NoArgs) -> Result<String, MockToolError> {
            self.0.record_command(
                CommandRecord {
                    worker_id: None,
                    cmd_id: "c1".to_string(),
                    name: "edit_brief".to_string(),
                    icon: "i".to_string(),
                    summary: "s".to_string(),
                    success: true,
                    mutated: true,
                    message: "m".to_string(),
                },
                || {},
            );
            Ok("brief set".to_string())
        }
    }

    /// Starts a worker that streams some text and never ends.
    struct Worldsmith {
        ledger: RoundLedger,
        sink: EventSink,
    }

    impl Tool for Worldsmith {
        const NAME: &'static str = "worldsmith";
        type Error = MockToolError;
        type Args = NoArgs;
        type Output = String;

        fn description(&self) -> String {
            "worker".to_string()
        }

        fn parameters(&self) -> serde_json::Value {
            no_parameters()
        }

        async fn call(&self, _: &mut ToolContext, _: NoArgs) -> Result<String, MockToolError> {
            let id = WorkerId::new();
            let ev = PromptEvent::TextDelta {
                text: "the gate is".to_string(),
            };
            self.ledger.open_worker(&id, "build the gate", || {});
            self.ledger.feed_worker(&id, &ev);
            self.sink.worker_started(
                &id,
                None,
                "worldsmith".to_string(),
                "the gate".to_string(),
                "build the gate".to_string(),
            );
            self.sink.worker_prompt_event(ev, &id);
            std::future::pending().await
        }
    }

    /// Run a round on the mock model. `stop` sees each event and the handle.
    fn run_round(
        turns: Vec<Vec<MockStreamEvent>>,
        stop: impl FnMut(&StreamEvent, &InterruptHandle),
    ) -> Vec<StreamEvent> {
        run_round_with(Message::user_text("go"), turns, stop)
    }

    fn run_round_with(
        input: Message,
        turns: Vec<Vec<MockStreamEvent>>,
        mut stop: impl FnMut(&StreamEvent, &InterruptHandle),
    ) -> Vec<StreamEvent> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let _runtime = runtime.enter();
        let (tx, rx) = futures::channel::mpsc::unbounded();
        let sink = EventSink::from_sender(tx);
        let round = RoundHandles {
            state: RoundState::new(Campaign::default()),
            ledger: RoundLedger::new(),
            calls: CallBook::default(),
        };
        let agent = AgentBuilder::new(MockCompletionModel::from_stream_turns(turns))
            .tool(Brief(round.ledger.clone()))
            .tool(Worldsmith {
                ledger: round.ledger.clone(),
                sink: sink.clone(),
            })
            .add_hook(SettledResults {
                worker_id: None,
                ledger: round.ledger.clone(),
                sink,
                calls: round.calls.clone(),
            })
            .build();
        let master = agent
            .prompt(RigMessage::from(input.clone()))
            .max_turns(3)
            .tool_concurrency(TOOL_CONCURRENCY)
            .stream();
        drop(agent);

        let interrupt = Interrupt::new();
        let handle = interrupt.handle();
        let mut stream = round_stream(master, rx, round, input, Awaiting::Message, interrupt);

        let mut events = Vec::new();
        runtime
            .block_on(tokio::time::timeout(Duration::from_secs(5), async {
                while let Some(event) = stream.next().await {
                    stop(&event, &handle);
                    events.push(event);
                }
            }))
            .expect("the round did not end");
        events
    }

    fn interrupted_output(events: &[StreamEvent]) -> &PromptOutput {
        let Some(StreamEvent::End { output }) = events.last() else {
            panic!("expected an End event last, got {events:?}");
        };
        assert!(
            matches!(output.end, RoundEnd::Interrupted),
            "{:?}",
            output.end
        );
        assert!(matches!(output.next, Awaiting::FollowUp));
        output
    }

    fn is_result_of(event: &StreamEvent, call_id: &str) -> bool {
        matches!(event, StreamEvent::Prompt {
            ev: PromptEvent::ToolResult { tool_result, .. }, ..
        } if tool_result.id == call_id)
    }

    #[test]
    fn an_interrupt_during_a_worker_run_keeps_the_round() {
        let turns = vec![
            vec![
                MockStreamEvent::tool_call("tc_brief", "edit_brief", json!({})),
                MockStreamEvent::tool_call("tc_world", "worldsmith", json!({})),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
            vec![
                MockStreamEvent::text("done"),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
        ];
        let (mut started, mut briefed) = (false, false);
        let events = run_round(turns, |event, handle| {
            started |= matches!(
                event,
                StreamEvent::Harness {
                    ev: HarnessEvent::WorkerStart { .. }
                }
            );
            briefed |= is_result_of(event, "tc_brief");
            if started && briefed {
                handle.interrupt();
            }
        });

        let output = interrupted_output(&events);
        let worker = events
            .iter()
            .find_map(|event| match event {
                StreamEvent::Harness {
                    ev: HarnessEvent::WorkerStart { id, .. },
                } => Some(id.clone()),
                _ => None,
            })
            .unwrap();
        assert!(events.iter().any(|event| matches!(event,
            StreamEvent::Harness { ev: HarnessEvent::WorkerEnd { id } } if *id == worker)));

        let messages = &output.new_messages;
        assert_eq!(text_of(answer(messages, "tc_brief")), "brief set");
        assert_eq!(text_of(answer(messages, "tc_world")), UNANSWERED_CALL);
        assert_eq!(output.command_log.len(), 1);
        let transcript = &output.worker_messages[&worker];
        assert!(
            matches!(&transcript[..], [_, Message::Assistant { content, .. }]
            if matches!(&content[..], [AssistantContent::Text { text, .. }] if text == "the gate is"))
        );
    }

    #[test]
    fn an_interrupt_in_the_next_turn_keeps_the_turns_before() {
        let turns = vec![
            vec![
                MockStreamEvent::tool_call("tc_brief", "edit_brief", json!({})),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
            vec![
                MockStreamEvent::text("the gate"),
                MockStreamEvent::text(" is open"),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
        ];
        let events = run_round(turns, |event, handle| {
            if matches!(
                event,
                StreamEvent::Prompt {
                    ev: PromptEvent::TextDelta { .. },
                    worker_id: None,
                }
            ) {
                handle.interrupt();
            }
        });

        let output = interrupted_output(&events);
        let messages = &output.new_messages;
        assert_eq!(text_of(answer(messages, "tc_brief")), "brief set");
        let Some(Message::Assistant { content, .. }) = messages.last() else {
            panic!("expected the partial answer last: {messages:?}");
        };
        assert!(
            matches!(&content[..], [AssistantContent::Text { text, .. }] if text == "the gate")
        );
        assert_eq!(output.command_log.len(), 1);
    }

    #[test]
    fn an_early_result_comes_before_the_next_turn() {
        let turns = vec![
            vec![
                MockStreamEvent::tool_call("tc_brief", "edit_brief", json!({})),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
            vec![
                MockStreamEvent::text("the gate is open"),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
        ];
        let events = run_round(turns, |_, _| {});

        let result = events
            .iter()
            .position(|event| is_result_of(event, "tc_brief"));
        let text = events.iter().position(|event| {
            matches!(
                event,
                StreamEvent::Prompt {
                    ev: PromptEvent::TextDelta { .. },
                    ..
                }
            )
        });
        assert!(result.is_some() && result < text, "{events:?}");
    }

    #[test]
    fn a_completed_round_keeps_the_note_of_its_input() {
        let input = Message::User {
            content: vec![
                UserContent::Note {
                    text: "The round before failed.".to_string(),
                },
                UserContent::Text {
                    text: "go on".to_string(),
                },
            ],
        };
        let turns = vec![vec![
            MockStreamEvent::text("on it"),
            MockStreamEvent::final_response_with_total_tokens(0),
        ]];
        let events = run_round_with(input, turns, |_, _| {});

        let Some(StreamEvent::End { output }) = events.last() else {
            panic!("expected an End event last, got {events:?}");
        };
        let Some(Message::User { content }) = output.new_messages.first() else {
            panic!("expected the input first: {:?}", output.new_messages);
        };
        assert!(matches!(&content[..], [
            UserContent::Note { text: note },
            UserContent::Text { text },
        ] if note == "The round before failed." && text == "go on"));
    }

    #[test]
    fn a_round_with_no_interrupt_completes() {
        let turns = vec![vec![
            MockStreamEvent::text("the gate is open"),
            MockStreamEvent::final_response_with_total_tokens(0),
        ]];
        let events = run_round(turns, |_, _| {});
        assert!(matches!(events.last(),
            Some(StreamEvent::End { output }) if matches!(output.end, RoundEnd::Completed { .. })));
    }
}

#[cfg(test)]
mod session_tool_tests {
    use rig::agent::AgentBuilder;
    use rig::test_utils::{MockCompletionModel, MockStreamEvent};
    use serde_json::json;

    use super::*;
    use crate::message::Message;
    use crate::session::SessionOp;
    use crate::test_util::{answer, text_of};
    use crate::tools::{
        CHECKPOINT_RESULT, CHOICES_RESULT, CheckpointTool, ChoicesTool, REPLACED_NOTE,
        SessionToolEnv,
    };

    /// Run a round on the mock model, with the two session tools on the master.
    fn run_ops(turns: Vec<Vec<MockStreamEvent>>) -> (Vec<StreamEvent>, RoundState) {
        // No tool here sends through the sink: drop the sender so the merged
        // stream ends with the master stream.
        let (_dropped, rx) = futures::channel::mpsc::unbounded();
        drop(_dropped);
        let state = RoundState::new(Campaign::default());
        let session_env = SessionToolEnv::new(state.clone(), crate::tools::CmdToolEnv::detached(state.clone()), None, "Lore Master");
        let round = RoundHandles {
            state: state.clone(),
            ledger: RoundLedger::new(),
            calls: CallBook::default(),
        };
        let agent = AgentBuilder::new(MockCompletionModel::from_stream_turns(turns))
            .tool(CheckpointTool::<crate::tools::EditMode>::new(&session_env))
            .tool(ChoicesTool::new(&session_env))
            .build();
        let input = Message::user_text("go");
        let master = agent
            .prompt(RigMessage::from(input.clone()))
            .max_turns(4)
            .tool_concurrency(TOOL_CONCURRENCY)
            .stream();
        drop(agent);

        let interrupt = Interrupt::new();
        let stream = round_stream(master, rx, round, input, Awaiting::Message, interrupt);
        let ends = futures::executor::block_on(stream.collect::<Vec<_>>());
        assert!(matches!(ends.last(), Some(StreamEvent::End { .. })));
        (ends, state)
    }

    fn end_output(events: &[StreamEvent]) -> &PromptOutput {
        let Some(StreamEvent::End { output }) = events.last() else {
            panic!("expected an End event last, got {events:?}");
        };
        output
    }

    #[test]
    fn a_checkpoint_op_rides_the_end_and_closes_the_checkpoint() {
        let turns = vec![
            vec![
                MockStreamEvent::tool_call(
                    "tc_cp",
                    "open_edit_checkpoint",
                    json!({ "stamp": "At the gate", "instructions": "Open with the guards." }),
                ),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
            vec![
                MockStreamEvent::text("The guards wait at the gate."),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
        ];

        let (events, _) = run_ops(turns);
        let output = end_output(&events);

        let Some(SessionOp::Checkpoint {
            stamp,
            message,
            game_mode,
            ..
        }) = output.session_op()
        else {
            panic!("expected a checkpoint op, got {:?}", output.end);
        };
        assert_eq!(stamp, "At the gate");
        assert_eq!(message.as_deref(), Some("Open with the guards."));
        assert!(matches!(game_mode, Some(crate::session::GameMode::Edit)));
        assert!(matches!(&output.next, Awaiting::Nothing));
        assert_eq!(
            crate::session::kickoff_context(&output.new_messages),
            "The guards wait at the gate."
        );
        assert_eq!(
            text_of(answer(&output.new_messages, "tc_cp")),
            CHECKPOINT_RESULT
        );
        // A session op is no campaign command: the log stays empty.
        assert!(output.command_log.is_empty());
    }

    #[test]
    fn the_last_op_wins_and_the_tool_reports_the_replace() {
        let turns = vec![
            vec![
                MockStreamEvent::tool_call(
                    "tc_choice",
                    "offer_choices",
                    json!({ "choices": ["Stay", "Leave"], "multiple_choice": false }),
                ),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
            vec![
                MockStreamEvent::tool_call(
                    "tc_cp",
                    "open_edit_checkpoint",
                    json!({ "stamp": "At the gate" }),
                ),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
            vec![
                MockStreamEvent::text("checkpoint set"),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
        ];

        let (events, _) = run_ops(turns);
        let output = end_output(&events);

        let Some(SessionOp::Checkpoint { game_mode, .. }) = output.session_op() else {
            panic!("expected the checkpoint op to win, got {:?}", output.end);
        };
        assert!(matches!(game_mode, Some(crate::session::GameMode::Edit)));
        assert_eq!(
            text_of(answer(&output.new_messages, "tc_choice")),
            CHOICES_RESULT
        );
        assert_eq!(
            text_of(answer(&output.new_messages, "tc_cp")),
            format!("{CHECKPOINT_RESULT} {REPLACED_NOTE}")
        );
    }

    #[test]
    fn a_choices_op_awaits_a_choice() {
        let turns = vec![
            vec![
                MockStreamEvent::tool_call(
                    "tc_choice",
                    "offer_choices",
                    json!({ "choices": ["Rest", "Push on"], "multiple_choice": true }),
                ),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
            vec![
                MockStreamEvent::text("What do you do?"),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
        ];

        let (events, _) = run_ops(turns);
        let output = end_output(&events);

        assert!(
            output
                .session_op()
                .is_some_and(|op| matches!(op, SessionOp::Choices { .. }))
        );
        let Awaiting::Choice {
            choices,
            multiple_choice,
        } = &output.next
        else {
            panic!("expected a choice awaiting, got {:?}", output.next);
        };
        assert_eq!(*choices, ["Rest".to_string(), "Push on".to_string()]);
        assert!(multiple_choice);
    }

    #[test]
    fn a_round_with_no_op_completes_with_none() {
        let turns = vec![vec![
            MockStreamEvent::text("the gate is open"),
            MockStreamEvent::final_response_with_total_tokens(0),
        ]];

        let (events, _) = run_ops(turns);
        let output = end_output(&events);

        assert!(output.session_op().is_none());
        assert!(matches!(output.next, Awaiting::Message));
    }
}

#[cfg(test)]
mod silent_round_tests {
    use rig::agent::AgentBuilder;
    use rig::test_utils::{MockCompletionModel, MockStreamEvent};
    use serde_json::json;

    use super::*;
    use crate::session::{RoundEnd, SessionOp};
    use crate::tools::{ChoicesTool, SessionToolEnv};

    /// Run a round on the mock model with `offer_choices` on the master.
    /// No tool sends through the sink: drop the sender so the merged stream
    /// ends with the master stream.
    fn run(turns: Vec<Vec<MockStreamEvent>>) -> PromptOutput {
        let (_dropped, rx) = futures::channel::mpsc::unbounded();
        drop(_dropped);
        let state = RoundState::new(Campaign::default());
        let session_env = SessionToolEnv::new(state.clone(), crate::tools::CmdToolEnv::detached(state.clone()), None, "Lore Master");
        let round = RoundHandles {
            state,
            ledger: RoundLedger::new(),
            calls: CallBook::default(),
        };
        let agent = AgentBuilder::new(MockCompletionModel::from_stream_turns(turns))
            .tool(ChoicesTool::new(&session_env))
            .build();
        let input = Message::user_text("go");
        let master = agent
            .prompt(RigMessage::from(input.clone()))
            .max_turns(4)
            .tool_concurrency(TOOL_CONCURRENCY)
            .stream();
        drop(agent);

        let interrupt = Interrupt::new();
        let stream = round_stream(master, rx, round, input, Awaiting::Message, interrupt);
        let events = futures::executor::block_on(stream.collect::<Vec<_>>());
        let Some(StreamEvent::End { output }) = events.last() else {
            panic!("expected an End event last, got {events:?}");
        };
        *output.clone()
    }

    fn reasoning(id: &str, text: &str) -> MockStreamEvent {
        MockStreamEvent::Reasoning {
            id: id.to_string(),
            text: text.to_string(),
        }
    }

    fn offer_choices(call_id: &str) -> MockStreamEvent {
        MockStreamEvent::tool_call(
            call_id,
            "offer_choices",
            json!({ "choices": ["Stay", "Leave"], "multiple_choice": false }),
        )
    }

    /// A round in the horse.json shape: the reply lands in reasoning, sealed
    /// by stray tokens, and the final response holds no text.
    #[test]
    fn a_reasoning_only_round_fails_with_the_agent_cause() {
        let output = run(vec![vec![
            reasoning("r0", "The gate creaks open.<|close|>response<|sep|>"),
            MockStreamEvent::final_response_with_total_tokens(0),
        ]]);

        assert!(
            matches!(&output.end, RoundEnd::Failed { message, cause }
                if message == SILENT_ROUND && matches!(cause, FailureCause::Agent)),
            "{:?}",
            output.end
        );
        assert!(
            matches!(&output.next, Awaiting::Recover {
                auto: true,
                failures: 1,
                after,
                ..
            } if matches!(**after, Awaiting::Message)),
            "{:?}",
            output.next
        );
    }

    /// Whitespace is not output text.
    #[test]
    fn a_blank_text_round_fails() {
        let output = run(vec![vec![
            MockStreamEvent::text("   \n  "),
            MockStreamEvent::final_response_with_total_tokens(0),
        ]]);

        assert!(
            matches!(&output.end, RoundEnd::Failed { message, .. } if message == SILENT_ROUND),
            "{:?}",
            output.end
        );
    }

    /// The choices exception: a silent round that set an op still completes,
    /// and the user picks from the choices.
    #[test]
    fn a_silent_round_with_a_choices_op_completes() {
        let output = run(vec![
            vec![
                offer_choices("tc_choice"),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
            vec![MockStreamEvent::final_response_with_total_tokens(0)],
        ]);

        assert!(
            matches!(output.session_op(), Some(SessionOp::Choices { .. })),
            "{:?}",
            output.end
        );
        assert!(matches!(output.next, Awaiting::Choice { .. }));
    }

    /// Text anywhere in the round counts: a round that spoke and then ended on
    /// a silent tool turn completed its say, so it completes.
    #[test]
    fn mid_run_text_counts_as_output() {
        let output = run(vec![
            vec![
                MockStreamEvent::text("on it"),
                offer_choices("tc_choice"),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
            vec![
                reasoning("r1", "hmm"),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
        ]);

        assert!(
            matches!(output.end, RoundEnd::Completed { .. }),
            "{:?}",
            output.end
        );
    }

    #[test]
    fn has_output_text_rules() {
        let text = |text: &str| Message::Assistant {
            content: vec![AssistantContent::Text {
                text: text.to_string(),
                native: None,
            }],
            origin: None,
        };
        let thinking = Message::Assistant {
            content: vec![AssistantContent::Reasoning {
                reasoning: crate::message::Reasoning {
                    id: None,
                    text: "hmm".to_string(),
                    redacted: false,
                    native: None,
                },
            }],
            origin: None,
        };

        assert!(!has_output_text(&[]));
        assert!(!has_output_text(std::slice::from_ref(&thinking)));
        assert!(!has_output_text(&[text("  \n ")]));
        assert!(has_output_text(std::slice::from_ref(&text("the gate"))));
        assert!(has_output_text(&[text("the gate"), thinking]));
    }
}

#[cfg(test)]
mod context_tests {
    use super::*;
    use crate::config::Thinking;
    use crate::persona::{Role, TemplateRef};
    use crate::provider::ProviderChoice;
    use crate::round::AgentContext;
    use crate::session::{GameMode, Reply};
    use crate::tools::CheckpointTool;
    use crate::tools::WorkerId;

    fn harness() -> Harness {
        let mut harness = Harness::new(Config {
            provider_choice: ProviderChoice::Ollama,
            base_url: "http://127.0.0.1:11434".into(),
            api_key: "unused".into(),
            master_model_id: "master-model".into(),
            worker_model_id: "worker-model".into(),
            scout_model_id: "scout-model".into(),
            master_thinking: Default::default(),
            worker_thinking: Default::default(),
            scout_thinking: Default::default(),
        })
        .unwrap();
        harness.add_template("preamble/test.md", "You are a test in {{ mode }} mode.");
        harness.add_template("docs/session.md", "Seat: {{ session.seat }}");
        harness
    }

    fn persona(role: Role) -> Persona {
        Persona::new(
            role,
            "Tester",
            "Tests.",
            TemplateRef::from("preamble/test.md"),
        )
        .with_doc(TemplateRef::from("docs/session.md"))
    }

    fn input() -> PromptInput {
        PromptInput::new(
            GameMode::Edit,
            Awaiting::Message,
            Reply::Message {
                text: "hi".to_string(),
            },
            vec![],
            Campaign::default(),
            serde_json::json!({ "seat": "north" }),
        )
    }

    /// Add each file below `engine/templates`, named by its path below it with `/` separators.
    fn add_engine_templates(harness: &mut Harness, dir: &std::path::Path, root: &std::path::Path) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                add_engine_templates(harness, &path, root);
            } else {
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .components()
                    .map(|part| part.as_os_str().to_str().unwrap())
                    .collect::<Vec<_>>()
                    .join("/");
                harness.add_template(&name, &std::fs::read_to_string(&path).unwrap());
            }
        }
    }

    #[test]
    fn the_engine_templates_render_for_each_master() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates");
        let mut harness = harness();
        add_engine_templates(&mut harness, &root, &root);

        let patient = serde_json::json!({
            "checkpoint": { "path": ["Start"], "branch": 1, "branches": 1, "undone": 0, "history": "light" },
            "patient": { "stamp": "Start", "mode": "edit", "failure": "boom", "rounds": 2, "undone": 1 },
        });
        let record = "# Round 1\nok\n# Round 2 \u{b7} failed\nboom".to_string();
        for mode in [GameMode::Edit, GameMode::Play, GameMode::Debug] {
            for (session, extra) in [
                (serde_json::Value::Null, None),
                (patient.clone(), Some(record.clone())),
            ] {
                let mut input = input();
                if matches!(mode, GameMode::Play) {
                    input = input.with_table(crate::table::TableView {
                        initiative: Vec::new(),
                        active: Some(crate::table::Slot::World),
                    });
                }
                input.mode = mode.clone();
                input.session = session;
                input.extra_context = extra.clone();
                let (persona, env, _) = harness.prepare_round(&input, EventSink::mute()).unwrap();
                let (_, context) = env.factory.build_agent(persona, &env).unwrap();

                let clinic = context
                    .docs
                    .iter()
                    .find(|doc| doc.template == "docs/clinic.md");
                assert_eq!(clinic.is_some(), matches!(mode, GameMode::Debug));
                if let Some(clinic) = clinic {
                    assert_eq!(clinic.text.contains("- 3-4: Round 2"), extra.is_some());
                    assert_eq!(clinic.text.contains("Last failure: boom"), extra.is_some());
                }
            }
        }
    }

    #[test]
    fn templates_read_the_outline_of_the_extra_context() {
        let mut harness = harness();
        harness.add_template(
            "docs/extra.md",
            "{% if extra %}{{ extra.lines }} lines\n{{ extra.outline }}{% else %}none{% endif %}",
        );
        let with_extra = persona(Role::Master).with_doc(TemplateRef::from("docs/extra.md"));
        let render = |input: PromptInput, persona: Persona| {
            let (_, env, _) = harness.prepare_round(&input, EventSink::mute()).unwrap();
            let (_, context) = env.factory.build_agent(persona, &env).unwrap();
            (context.docs[1].text.clone(), env.factory.extra().is_some())
        };

        let (text, has_extra) = render(
            input().with_extra_context("# Patient\nok\n## Round 1\nboom".to_string()),
            with_extra,
        );
        assert_eq!(text, "4 lines\n- 1-4: Patient\n  - 3-4: Round 1\n");
        assert!(has_extra);

        let with_extra = persona(Role::Master).with_doc(TemplateRef::from("docs/extra.md"));
        assert_eq!(render(input(), with_extra), ("none".to_string(), false));
    }

    #[tokio::test]
    async fn each_built_agent_leaves_its_rendered_context_in_the_output() {
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let (_, env, _) = harness()
            .prepare_round(&input(), EventSink::from_sender(tx))
            .unwrap();

        let (_, master) = env
            .factory
            .build_agent(persona(Role::Master), &env)
            .unwrap();
        assert_eq!(master.persona, "Tester");
        assert_eq!(master.model_id, "master-model");
        assert_eq!(master.preamble.template, "preamble/test.md");
        assert_eq!(master.preamble.text, "You are a test in edit mode.");
        assert_eq!(master.docs.len(), 1);
        assert_eq!(master.docs[0].template, "docs/session.md");
        assert_eq!(master.docs[0].text, "Seat: north");

        let worker = WorkerId::new();
        let child = env.child_env(&worker);
        let (_, worker_cx) = env
            .factory
            .build_agent(persona(Role::Worker), &child)
            .unwrap();
        assert_eq!(worker_cx.model_id, "worker-model");

        env.sink.agent_context(Some(&worker), worker_cx.clone());
        let event = rx.try_recv().unwrap();
        assert!(matches!(event, StreamEvent::Harness {
            ev: HarnessEvent::AgentContext { worker_id: Some(id), context },
        } if id == worker && context == worker_cx));

        let output = extract_prompt_output(
            vec![],
            TokenUsage::default(),
            env.factory.state(),
            &env.ledger,
            &Awaiting::Message,
            RoundEnd::Completed { op: None },
        );
        assert_eq!(output.context.as_ref(), Some(&master));
        assert_eq!(output.worker_contexts.len(), 1);
        assert_eq!(output.worker_contexts[&worker], worker_cx);
    }

    /// A master persona with a session tool and a scout.
    fn tooled_persona() -> Persona {
        persona(Role::Master)
            .with_session_tool(CheckpointTool::<crate::tools::EditMode>::new)
            .with_worker(|| persona(Role::Scout))
    }

    /// The JSON body of the one completion request that [`tooled_persona`] at `thinking`
    /// sends to Ollama's OpenAI-compatible API, and the context of the agent.
    async fn sent_request(thinking: Thinking) -> (serde_json::Value, AgentContext) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            let mut chunk = [0u8; 4096];
            let (head, length) = loop {
                let read = socket.read(&mut chunk).await.unwrap();
                bytes.extend_from_slice(&chunk[..read]);
                let text = String::from_utf8_lossy(&bytes);
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    break (end + 4, length);
                }
            };
            while bytes.len() < head + length {
                let read = socket.read(&mut chunk).await.unwrap();
                bytes.extend_from_slice(&chunk[..read]);
            }
            let reply = serde_json::json!({
                "id": "c0",
                "object": "chat.completion",
                "created": 0,
                "model": "master-model",
                "choices": [{
                    "index": 0,
                    "message": { "role": "assistant", "content": "ok" },
                    "finish_reason": "stop",
                }],
                "usage": { "prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2 },
            })
            .to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            );
            socket.write_all(response.as_bytes()).await.unwrap();
            serde_json::from_slice(&bytes[head..head + length]).unwrap()
        });

        let mut harness = Harness::new(Config {
            provider_choice: ProviderChoice::Ollama,
            base_url: format!("http://{address}"),
            api_key: String::new(),
            master_model_id: "master-model".into(),
            worker_model_id: "worker-model".into(),
            scout_model_id: "scout-model".into(),
            master_thinking: thinking,
            worker_thinking: Thinking::Default,
            scout_thinking: Thinking::Default,
        })
        .unwrap();
        harness.add_template("preamble/test.md", "You are a test in {{ mode }} mode.");
        harness.add_template("docs/session.md", "Seat: {{ session.seat }}");
        let (tx, _rx) = futures::channel::mpsc::unbounded();
        let (_, env, _) = harness
            .prepare_round(&input(), EventSink::from_sender(tx))
            .unwrap();
        let (agent, context) = env.factory.build_agent(tooled_persona(), &env).unwrap();
        assert_eq!(context.thinking, thinking);
        let _ = agent.prompt("hi").await;
        (server.await.unwrap(), context)
    }

    async fn sent_body(thinking: Thinking) -> serde_json::Value {
        sent_request(thinking).await.0
    }

    #[tokio::test]
    async fn the_context_holds_the_tools_that_reach_the_wire() {
        let (body, context) = sent_request(Thinking::Default).await;
        let names: Vec<&str> = context
            .tools
            .iter()
            .map(|tool| tool.name.as_str())
            .collect();
        assert_eq!(names, ["open_edit_checkpoint", "tester"]);

        let sent = body["tools"].as_array().unwrap();
        assert_eq!(sent.len(), context.tools.len());
        for (tool, wire) in context.tools.iter().zip(sent) {
            let function = &wire["function"];
            assert_eq!(function["name"], tool.name.as_str());
            assert_eq!(function["description"], tool.description.as_str());
            assert_eq!(function["parameters"], tool.parameters);
        }
    }

    #[test]
    fn tool_schemas_hold_no_rust_names_or_doc_comments() {
        let (_, env, _) = harness()
            .prepare_round(&input(), EventSink::mute())
            .unwrap();
        let (_, context) = env.factory.build_agent(tooled_persona(), &env).unwrap();
        for tool in &context.tools {
            assert!(tool.parameters.get("title").is_none(), "{tool:?}");
            assert!(tool.parameters.get("description").is_none(), "{tool:?}");
        }
        let scout = &context.tools[1].description;
        assert!(
            scout.starts_with("Prompt a fast, read-only scout"),
            "{scout:?}"
        );
        assert!(
            scout.lines().all(|line| line.trim_start() == line),
            "{scout:?}"
        );
    }

    #[tokio::test]
    async fn the_thinking_level_reaches_the_ollama_wire() {
        assert_eq!(sent_body(Thinking::High).await["reasoning_effort"], "high");
        assert_eq!(sent_body(Thinking::Off).await["reasoning_effort"], "none");
        assert!(
            sent_body(Thinking::Default)
                .await
                .get("reasoning_effort")
                .is_none()
        );
    }
}
