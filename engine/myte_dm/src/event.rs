use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rig::agent::MultiTurnStreamItem;
use rig::completion::PromptError;
use rig::message::AssistantContent;
use rig::streaming::{Item, Part, PartKind, StreamEvent as RigStreamEvent};
use rig::{ErrorKind, ErrorReport, ProviderError};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::message::{Message, Reasoning, ToolCall, ToolResult, import_rig_messages};
use crate::prompt::PromptOutput;
use crate::round::CommandRecord;
use crate::session::FailureCause;
use crate::tools::WorkerId;
use crate::usage::TokenUsage;

/// Union of stream events sent by the backing LLM provider and events sent by the harness.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")] // Collapses into a single `PromptEvent | HarnessEvent` typedef in TS
pub enum StreamEvent {
    /// An event from an LLM agent, tagged with the agent it came from.
    Prompt {
        /// The underlying provider stream event.
        ev: PromptEvent,
        /// The [`WorkerId`] of the worker agent that emitted this event.
        /// `None` marks the master agent.
        worker_id: Option<WorkerId>,
    },
    /// An event emitted by the harness itself. See [`HarnessEvent`].
    Harness {
        /// The harness event payload.
        ev: HarnessEvent,
    },
    /// Marks the end of the stream; carries the authoritative output of the round.
    /// Consumers should drop their accumulated delta state in favor of this payload.
    ///
    /// Every stream that is not cancelled ends with one `End`. A failed round ends
    /// the same way: `output.end` says how the round ended, and `output.new_messages`
    /// holds the transcript that the engine folded before the failure.
    End {
        /// The final, authoritative output of the agent round.
        output: PromptOutput,
    },
}

impl From<HarnessEvent> for StreamEvent {
    fn from(ev: HarnessEvent) -> Self {
        Self::harness(ev)
    }
}

impl From<PromptOutput> for StreamEvent {
    fn from(output: PromptOutput) -> Self {
        Self::End { output }
    }
}

impl StreamEvent {
    /// Wrap a [`HarnessEvent`] as a stream event.
    pub fn harness(ev: HarnessEvent) -> Self {
        Self::Harness { ev }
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

/// Special harness events. Used to improve UX by sharing details
/// that would otherwise be lost or hard to parse from the `rig` event stream.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HarnessEvent {
    /// The harness has executed a campaign command.
    Command {
        /// A user-inspectable record of the executed command.
        record: CommandRecord,
        // internal_call_id: String,
    },
    /// A worker agent has started streaming due to a tool call by its parent agent.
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

/// An union type expressing streaming events coming from `rig`.
///
/// The events can be folded together to display agent output on the fly, but do not carry full
/// detail. Because of this, when the End event arrives, it's best practice to drop the
/// accumulated stream transcript and instead append what arrives in `new_messages` to the full history.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PromptEvent {
    /// The agent has emitted normal text tokens.
    TextDelta {
        /// The emitted text fragment.
        text: String,
    },
    /// The agent has emitted reasoning tokens, i.e. "thinking".
    ReasoningDelta {
        /// Harness-minted reasoning block identifier, correlating deltas of one block.
        id: Option<String>,
        /// The reasoning fragment.
        reasoning: String,
    },
    /// The agent has emitted a full reasoning block, carrying the complete
    /// structured reasoning content that deltas can't reconstruct.
    ReasoningBlock {
        /// The full reasoning block.
        reasoning: Reasoning,
    },
    /// The agent has started constructing a tool call.
    ToolCallBegin {
        /// Stream correlation key of the call. A provider call ID arrives
        /// only once the call completes, on the following
        /// [`PromptEvent::ToolCall`].
        id: String,
        /// Name of the tool being called.
        name: String,
        /// Harness-internal ID for correlating tool call events.
        internal_call_id: String,
    },
    /// The agent is filling in tool call args.
    ToolCallDelta {
        /// Stream correlation key of the call.
        id: String,
        /// The arg JSON fragment.
        text: String,
        /// Harness-internal ID for correlating tool call events.
        internal_call_id: String,
    },
    /// The agent is done constructing a tool call.
    ToolCall {
        /// The finished tool call.
        tool_call: ToolCall,
        /// Harness-internal ID for correlating tool call events.
        internal_call_id: String,
    },
    /// The agent loop has routed a tool call of a committed model turn to execution.
    ToolExecution {
        /// The tool call being executed.
        tool_call: ToolCall,
        /// Harness-internal ID for correlating tool call events.
        internal_call_id: String,
    },
    /// The agent is done running a tool call. The event comes the moment the call
    /// resolves, so the results of one turn come in the order they resolve, not in
    /// call order. Each call has at most one `ToolResult` event.
    ToolResult {
        /// The result of the tool call.
        tool_result: ToolResult,
        /// Harness-internal ID for correlating tool call events.
        internal_call_id: String,
    },
    /// A completion request finished; the provider reported token usage for it.
    /// Fires once per provider call, so one agent run emits one per turn.
    Usage {
        /// Token usage of the completed request.
        usage: TokenUsage,
    },
    /// The provider or the agent loop reported an error.
    Error {
        /// Error description.
        message: String,
        /// The kind of the error.
        cause: FailureCause,
    },
    /// The agent is done streaming.
    FinalResponse {
        /// Transcript of all messages from this agent run.
        /// Authoritative over the folded delta events.
        new_messages: Vec<Message>,
        /// Token usage aggregated over this agent run.
        /// Authoritative over the summed `Usage` events.
        usage: TokenUsage,
    },
}

/// Stream-lifetime event pipe. Clones of this value may only life inside
/// the master stream's ownership tree, to avoid stalling the harness.
#[derive(Clone)]
pub struct EventSink(Option<futures::channel::mpsc::UnboundedSender<StreamEvent>>);

impl EventSink {
    pub fn from_sender(tx: futures::channel::mpsc::UnboundedSender<StreamEvent>) -> Self {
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
        let _ = tx.unbounded_send(HarnessEvent::Command { record }.into());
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
            HarnessEvent::WorkerStart {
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
        let _ = tx.unbounded_send(HarnessEvent::WorkerEnd { id: id.clone() }.into());
    }

    pub fn worker_prompt_event(&self, ev: PromptEvent, worker_id: &WorkerId) {
        self.prompt_event(ev, Some(worker_id));
    }

    /// Send an event of an agent. `None` marks the master agent.
    pub fn prompt_event(&self, ev: PromptEvent, worker_id: Option<&WorkerId>) {
        let Some(tx) = &self.0 else {
            return;
        };
        let _ = tx.unbounded_send(StreamEvent::Prompt {
            ev,
            worker_id: worker_id.cloned(),
        });
    }
}

/// The tool calls of one agent run, shared by its [`StreamMapper`] and its
/// [`SettledResults`](crate::round::SettledResults) hook.
///
/// The mapper records the correlation key of each finished call. The hook sends the
/// result of a call the moment the call resolves, and marks it as sent. `rig` yields
/// the same result again after the whole batch resolves. The mapper drops that copy,
/// so each call has one `ToolResult` event.
#[derive(Debug, Clone, Default)]
pub struct CallBook(Arc<Mutex<CallBookEntries>>);

#[derive(Debug, Default)]
struct CallBookEntries {
    /// Correlation key of each finished call, by provider id.
    keys: HashMap<String, String>,
    /// Results sent early that `rig` did not yield yet, by provider id.
    sent: HashMap<String, usize>,
}

impl CallBook {
    /// Record the correlation key of a finished call.
    pub fn record(&self, call_id: &str, key: &str) {
        self.0
            .lock()
            .unwrap()
            .keys
            .insert(call_id.to_string(), key.to_string());
    }

    /// The correlation key of a finished call.
    pub fn key(&self, call_id: &str) -> Option<String> {
        self.0.lock().unwrap().keys.get(call_id).cloned()
    }

    /// Mark the result of a call as sent and give its correlation key.
    /// Gives `None` and marks nothing for a call that the mapper never recorded.
    pub fn send(&self, call_id: &str) -> Option<String> {
        let mut entries = self.0.lock().unwrap();
        let key = entries.keys.get(call_id).cloned()?;
        *entries.sent.entry(call_id.to_string()).or_default() += 1;
        Some(key)
    }

    /// `true` if the result of a call was sent early. Each early result
    /// answers one `true`: the copy that `rig` yields later.
    fn take_sent(&self, call_id: &str) -> bool {
        let mut entries = self.0.lock().unwrap();
        match entries.sent.get_mut(call_id) {
            Some(count) if *count > 1 => {
                *count -= 1;
                true
            }
            Some(_) => {
                entries.sent.remove(call_id);
                true
            }
            None => false,
        }
    }
}

/// Map a `rig` agent stream to myte [`PromptEvent`]s.
///
/// `rig` correlates streamed content by stream part, not by tool call id:
/// a tool call part opens under a name, grows with argument fragments and
/// only carries its provider call id once it ends. The mapper therefore
/// mints one harness correlation key per part and stamps it onto every
/// event of that call: begin, deltas, the finished call, and its result.
/// One mapper lives per agent stream.
///
/// The mapper drops a tool result that the engine already sent, see [`CallBook`].
#[derive(Default)]
pub struct StreamMapper {
    /// Open stream parts and their harness correlation keys.
    parts: HashMap<Part, String>,
    /// Finished tool calls, shared with the hook of the agent.
    calls: CallBook,
}

impl StreamMapper {
    /// A mapper that shares `calls` with the hook of its agent.
    pub fn new(calls: CallBook) -> Self {
        Self {
            parts: HashMap::new(),
            calls,
        }
    }

    /// Map a single `rig` agent stream item to a potential myte `PromptEvent`.
    pub fn map_to_event(
        &mut self,
        stream_item: Result<MultiTurnStreamItem, PromptError>,
    ) -> Option<PromptEvent> {
        match stream_item {
            Ok(stream_item) => self.map_item(stream_item),
            Err(error) => Some(PromptEvent::Error {
                message: error.to_string(),
                cause: failure_cause(&error),
            }),
        }
    }

    fn map_item(&mut self, stream_item: MultiTurnStreamItem) -> Option<PromptEvent> {
        match stream_item {
            // LLM items
            MultiTurnStreamItem::StreamAssistantItem(item) => self.map_rig_stream_event(item),
            MultiTurnStreamItem::CompletionCall(call) => Some(PromptEvent::Usage {
                usage: TokenUsage::from(call.usage),
            }),

            // Tool exec handling
            MultiTurnStreamItem::ToolCall { tool_call } => {
                let mut tool_call = ToolCall::from(tool_call);
                tool_call.internal_call_id = self.correlate(&tool_call.id);
                Some(PromptEvent::ToolExecution {
                    internal_call_id: tool_call.internal_call_id.clone(),
                    tool_call,
                })
            }
            MultiTurnStreamItem::ToolResult { tool_result } => {
                let mut tool_result = ToolResult::from(tool_result);
                if self.calls.take_sent(&tool_result.id) {
                    return None;
                }
                tool_result.internal_call_id = self.correlate(&tool_result.id);
                Some(PromptEvent::ToolResult {
                    internal_call_id: tool_result.internal_call_id.clone(),
                    tool_result,
                })
            }
            // Execution confirmations arrive with their results, after the
            // whole tool batch settles; the ToolCall event already covered
            // execution start.
            MultiTurnStreamItem::ToolExecutionCommitted { .. } => None,
            // No myte hook rejects a turn, so the loop never retries one.
            MultiTurnStreamItem::ModelTurnRetried { .. } => None,

            MultiTurnStreamItem::FinalResponse(fin) => Some(PromptEvent::FinalResponse {
                new_messages: import_rig_messages(fin.messages),
                usage: TokenUsage::from(fin.usage),
            }),
            // Non-exhaustive enum: the match handles all current existing cases,
            // but for future rig updates, a panic is appropirate on unknown variants.
            _ => todo!(),
        }
    }

    fn map_rig_stream_event(&mut self, item: Item<RigStreamEvent>) -> Option<PromptEvent> {
        let Item::Event(event) = item else {
            // Unknown provider payloads are discarded.
            return None;
        };
        match event {
            RigStreamEvent::Start {
                part,
                kind: PartKind::ToolCall,
                name,
            } => {
                // A tool call opens once its tool is named.
                let name = name.expect("a tool call part opens with its tool named");
                let key = nanoid::nanoid!();
                self.parts.insert(part, key.clone());
                Some(PromptEvent::ToolCallBegin {
                    id: key.clone(),
                    name: name.to_string(),
                    internal_call_id: key,
                })
            }
            RigStreamEvent::Start { .. } => None,
            RigStreamEvent::Text { text, .. } => Some(PromptEvent::TextDelta { text }),
            RigStreamEvent::Reasoning { part, text } => {
                let id = self.reasoning_key(part);
                Some(PromptEvent::ReasoningDelta {
                    id: Some(id),
                    reasoning: text,
                })
            }
            RigStreamEvent::Arguments { part, json } => {
                let key = self.tool_key(part);
                Some(PromptEvent::ToolCallDelta {
                    id: key.clone(),
                    text: json,
                    internal_call_id: key,
                })
            }
            RigStreamEvent::End { part, content } => self.map_part_end(part, content),
        }
    }

    fn map_part_end(&mut self, part: Part, content: AssistantContent) -> Option<PromptEvent> {
        match content {
            AssistantContent::ToolCall(tool_call) => {
                let mut tool_call = ToolCall::from(tool_call);
                let key = self.parts.remove(&part).unwrap_or_else(|| {
                    // No Begin event was mapped (e.g. an unstreamed call);
                    // correlate everything that follows by the call id.
                    nanoid::nanoid!()
                });
                self.calls.record(&tool_call.id, &key);
                tool_call.internal_call_id = key.clone();
                Some(PromptEvent::ToolCall {
                    tool_call,
                    internal_call_id: key,
                })
            }
            AssistantContent::Reasoning(reasoning) => {
                let key = self.parts.remove(&part);
                Some(PromptEvent::ReasoningBlock {
                    reasoning: Reasoning {
                        id: key,
                        text: reasoning.text,
                        redacted: reasoning.redacted,
                    },
                })
            }
            // Text deltas already covered the content; images and provider
            // items are not mirrored.
            _ => None,
        }
    }

    /// The harness correlation key of a tool call's stream part.
    fn tool_key(&mut self, part: Part) -> String {
        self.parts.get(&part).cloned().unwrap_or_default()
    }

    /// The harness correlation key of a reasoning part, minted on first delta.
    fn reasoning_key(&mut self, part: Part) -> String {
        self.parts
            .entry(part)
            .or_insert_with(|| nanoid::nanoid!())
            .clone()
    }

    /// The harness correlation key of a call by its provider id, minting a
    /// fresh key for calls that never streamed.
    fn correlate(&mut self, call_id: &str) -> String {
        self.calls.key(call_id).unwrap_or_else(|| nanoid::nanoid!())
    }
}

/// Sort a `rig` error into a [`FailureCause`]. `rig` marks the errors that a retry can fix.
/// Of the others, a rejected request or a reply with a 4xx status means a setup error.
pub fn failure_cause(error: &PromptError) -> FailureCause {
    match error {
        PromptError::Provider(error) => provider_cause(error),
        PromptError::Report(report) => report_cause(report),
        _ => FailureCause::Agent,
    }
}

fn provider_cause(error: &ProviderError) -> FailureCause {
    if error.is_retryable() {
        return FailureCause::Transient;
    }
    match error {
        ProviderError::Relayed(report) => report_cause(report),
        ProviderError::Http(_)
        | ProviderError::Url(_)
        | ProviderError::Request(_)
        | ProviderError::InvalidAuthentication(_)
        | ProviderError::UnsupportedOption(_) => FailureCause::Setup,
        _ if error
            .provider_response_status()
            .is_some_and(|status| status.is_client_error()) =>
        {
            FailureCause::Setup
        }
        _ => FailureCause::Agent,
    }
}

fn report_cause(report: &ErrorReport) -> FailureCause {
    let client_error = report
        .http_status
        .is_some_and(|status| (400..500).contains(&status));
    if report.retryable {
        FailureCause::Transient
    } else if client_error
        || matches!(
            report.kind,
            ErrorKind::Http | ErrorKind::Url | ErrorKind::Request
        )
    {
        FailureCause::Setup
    } else {
        FailureCause::Agent
    }
}

#[cfg(test)]
mod mapper_tests {
    use rig::message::{CallId, Text, ToolName, ToolResult as RigToolResult, ToolResultContent};

    use super::*;

    fn rig_item(call_id: &str) -> MultiTurnStreamItem {
        MultiTurnStreamItem::ToolResult {
            tool_result: RigToolResult {
                call: CallId::from_wire(call_id),
                name: ToolName::new("edit_brief").unwrap(),
                content: vec![ToolResultContent::Text(Text::new("brief set"))],
                is_error: false,
            },
        }
    }

    #[test]
    fn the_mapper_drops_a_result_that_was_sent_early() {
        let calls = CallBook::default();
        calls.record("call_1", "k1");
        let mut mapper = StreamMapper::new(calls.clone());

        assert_eq!(calls.send("call_1").as_deref(), Some("k1"));
        assert!(mapper.map_to_event(Ok(rig_item("call_1"))).is_none());
    }

    #[test]
    fn the_mapper_passes_a_result_that_was_not_sent_early() {
        let calls = CallBook::default();
        calls.record("call_1", "k1");
        let mut mapper = StreamMapper::new(calls);

        let Some(PromptEvent::ToolResult {
            internal_call_id, ..
        }) = mapper.map_to_event(Ok(rig_item("call_1")))
        else {
            panic!("expected the result to pass");
        };
        assert_eq!(internal_call_id, "k1");
    }

    #[test]
    fn each_early_result_drops_one_late_copy() {
        let calls = CallBook::default();
        calls.record("call_1", "k1");
        let mut mapper = StreamMapper::new(calls.clone());

        calls.send("call_1");
        assert!(mapper.map_to_event(Ok(rig_item("call_1"))).is_none());
        assert!(mapper.map_to_event(Ok(rig_item("call_1"))).is_some());
    }

    #[test]
    fn a_call_the_mapper_never_recorded_is_not_sent() {
        let calls = CallBook::default();
        let mut mapper = StreamMapper::new(calls.clone());

        assert!(calls.send("call_1").is_none());
        assert!(mapper.map_to_event(Ok(rig_item("call_1"))).is_some());
    }

    fn report(kind: ErrorKind, retryable: bool, http_status: Option<u16>) -> PromptError {
        let mut report = ErrorReport::new(kind, "boom");
        report.retryable = retryable;
        report.http_status = http_status;
        PromptError::Report(report)
    }

    #[test]
    fn a_retryable_error_is_transient() {
        let error = report(ErrorKind::ProviderResponse, true, Some(503));
        assert_eq!(failure_cause(&error), FailureCause::Transient);
    }

    #[test]
    fn a_rejected_request_is_a_setup_error() {
        for error in [
            report(ErrorKind::ProviderResponse, false, Some(401)),
            report(ErrorKind::ProviderResponse, false, Some(404)),
            report(ErrorKind::Request, false, None),
            report(ErrorKind::Url, false, None),
            PromptError::Provider(ProviderError::Url(url::ParseError::RelativeUrlWithoutBase)),
        ] {
            assert_eq!(failure_cause(&error), FailureCause::Setup, "{error}");
        }
    }

    #[test]
    fn an_agent_error_is_an_agent_failure() {
        let error = PromptError::MaxTurns {
            max_turns: 3,
            chat_history: Vec::new(),
            prompt: rig::message::Message::user("go"),
        };
        assert_eq!(failure_cause(&error), FailureCause::Agent);
        let error = report(ErrorKind::Response, false, None);
        assert_eq!(failure_cause(&error), FailureCause::Agent);
    }
}
