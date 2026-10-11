use std::collections::HashMap;

use rig::agent::MultiTurnStreamItem;
use rig::completion::PromptError;
use rig::message::AssistantContent;
use rig::streaming::{Item, Part, PartKind, StreamEvent as RigStreamEvent};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::message::{Message, Reasoning, ToolCall, ToolResult, import_rig_messages};
use crate::prompt::PromptOutput;
use crate::round::CommandRecord;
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
    End {
        /// The final, authoritative output of the agent round.
        output: PromptOutput,
    },
    /// Marks the end of a failed stream; the agent round died before producing
    /// a final response.
    ///
    /// Carries every salvageable end-of-round asset: campaign mutations
    /// committed by commands that ran, the command log, and transcripts of
    /// workers that finished. `partial.new_messages` is empty: the harness
    /// cannot reconstruct the partial master transcript. Stream consumers
    /// fold it themselves; commit what you folded, plus this error marker.
    Failed {
        /// Error description.
        message: String,
        /// Salvaged end-of-round state; `new_messages` is always empty.
        partial: PromptOutput,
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
    /// The agent is done running a tool call.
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
        let Some(tx) = &self.0 else {
            return;
        };
        let _ = tx.unbounded_send(StreamEvent::Prompt {
            ev,
            worker_id: Some(worker_id.clone()),
        });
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
#[derive(Default)]
pub struct StreamMapper {
    /// Open stream parts and their harness correlation keys.
    parts: HashMap<Part, String>,
    /// Finished tool call ids and the correlation key of their stream part.
    calls: HashMap<String, String>,
}

impl StreamMapper {
    /// Map a single `rig` agent stream item to a potential myte `PromptEvent`.
    pub fn map_to_event(
        &mut self,
        stream_item: Result<MultiTurnStreamItem, PromptError>,
    ) -> Option<PromptEvent> {
        match stream_item {
            Ok(stream_item) => self.map_item(stream_item),
            Err(error) => Some(PromptEvent::Error {
                message: error.to_string(),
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
                self.calls.insert(tool_call.id.clone(), key.clone());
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
        self.calls
            .get(call_id)
            .cloned()
            .unwrap_or_else(|| nanoid::nanoid!())
    }
}
