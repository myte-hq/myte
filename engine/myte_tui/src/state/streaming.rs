use std::collections::HashMap;
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use myte_dm::engine::{EngineEvent, EnginePromptEvent};
use myte_dm::message::{
    AssistantContent, Message, Reasoning, ReasoningContent, ToolCall, ToolFunction, ToolResult,
    UserContent,
};
use myte_dm::prompt::{PromptEvent, PromptOutput};
use myte_dm::tools::WorkerId;
use ratatui::style::{Color, Stylize};
use ratatui::text::Span;
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use crate::session::Session;
use crate::state::WorkerNode;

pub struct StreamingState {
    pub started_at: Instant,
    pub messages: IndexMap<Option<WorkerId>, Vec<Message>>,
    pub status: StreamingStatus,
    pub last_event: Instant,
    pub worker_status: HashMap<WorkerId, WorkerStream>,
    pub live_workers: HashMap<WorkerId, Option<WorkerId>>,
    pub pipe: UnboundedSender<EnginePromptEvent>,
    pub pending_tool_calls: HashMap<String, PendingToolCall>,
    pub active_worker: Option<WorkerId>,
    pub cancel_token: CancellationToken,
}

impl StreamingState {
    pub fn new(pipe: UnboundedSender<EnginePromptEvent>) -> Self {
        Self {
            started_at: Instant::now(),
            messages: IndexMap::new(),
            status: StreamingStatus::default(),
            last_event: Instant::now(),
            worker_status: HashMap::new(),
            live_workers: HashMap::new(),
            pipe,
            pending_tool_calls: HashMap::new(),
            active_worker: None,
            cancel_token: CancellationToken::new(),
        }
    }

    pub fn reset(&mut self) {
        self.started_at = Instant::now();
        self.messages.clear();
        self.status = StreamingStatus::Ready;
        self.last_event = Instant::now();
        self.worker_status.clear();
        self.live_workers.clear();
        self.pending_tool_calls.clear();
        self.active_worker = None;
        self.cancel_token.cancel();
        self.cancel_token = CancellationToken::new();
    }

    pub fn is_streaming(&self) -> bool {
        !matches!(
            self.status,
            StreamingStatus::Ready | StreamingStatus::Error(..)
        )
    }

    fn is_delegated(&self, me: Option<&WorkerId>) -> bool {
        match me {
            None => !self.live_workers.is_empty(),
            Some(me) => self
                .live_workers
                .keys()
                .any(|w| self.has_live_ancestor(w, me)),
        }
    }

    fn has_live_ancestor(&self, w: &WorkerId, anc: &WorkerId) -> bool {
        let mut cur = self.live_workers.get(w);
        while let Some(parent) = cur.and_then(Option::as_ref) {
            if parent == anc {
                return true;
            }
            cur = self.live_workers.get(parent);
        }
        false
    }

    fn last_activity(&self, agent: Option<&WorkerId>) -> Instant {
        agent
            .and_then(|id| self.worker_status.get(id))
            .map(|w| w.last_event)
            .unwrap_or(self.last_event)
    }

    pub fn status_for(&self, agent: Option<&WorkerId>) -> &StreamingStatus {
        if self.is_delegated(agent) {
            return &StreamingStatus::Paused;
        }

        let base = match agent {
            None => &self.status,
            Some(id) => self
                .worker_status
                .get(id)
                .map(|s| &s.status)
                .unwrap_or(&StreamingStatus::Waiting),
        };

        const PROVIDER_SILENCE_AFTER: Duration = Duration::from_secs(1);
        match base {
            StreamingStatus::Typing | StreamingStatus::Thinking | StreamingStatus::Calling
                if self.last_activity(agent).elapsed() > PROVIDER_SILENCE_AFTER =>
            {
                &StreamingStatus::Waiting
            }
            other => other,
        }
    }

    pub fn on_stream_event(
        &mut self,
        event: EnginePromptEvent,
        session: &mut Session,
        worker_tree: &mut IndexMap<WorkerId, WorkerNode>,
    ) {
        if !self.is_streaming() {
            // Prevent "stale" events from cancelled streams
            return;
        }

        match event {
            EnginePromptEvent::Prompt { ev, worker_id } => {
                if let Some(id) = &worker_id {
                    if let Some(w) = self.worker_status.get_mut(id) {
                        if let Some(status) = status_from_event(&ev) {
                            w.status = status;
                        }
                        w.last_event = Instant::now();
                    } else {
                        self.worker_status.insert(
                            id.clone(),
                            WorkerStream {
                                last_event: Instant::now(),
                                status: status_from_event(&ev).unwrap_or(StreamingStatus::Waiting),
                            },
                        );
                    }
                } else {
                    self.update_streaming_status(&ev);
                }
                self.accumulate_prompt_event(&ev, worker_id);
            }
            EnginePromptEvent::Engine { ev } => {
                match &ev {
                    EngineEvent::WorkerStart { id, parent_id, .. } => {
                        // Feed the delegation tree. The parent's Paused
                        // state is derived from live_workers in
                        // status_for, never written directly.
                        self.live_workers.insert(id.clone(), parent_id.clone());
                        self.worker_status.insert(
                            id.clone(),
                            WorkerStream {
                                status: StreamingStatus::Working,
                                last_event: Instant::now(),
                            },
                        );
                    }
                    EngineEvent::WorkerEnd { id } => {
                        self.live_workers.remove(id);
                        // Keep the entry: "done" must outlive the worker.
                        if let Some(w) = self.worker_status.get_mut(id) {
                            w.status = StreamingStatus::Done;
                        }
                    }
                    _ => {}
                }
                accumulate_engine_event(ev, session, worker_tree);
            }
            EnginePromptEvent::End { output } => self.on_stream_end(Ok(output), session),
        }
        self.last_event = Instant::now();
    }

    fn on_stream_end(&mut self, result: Result<PromptOutput, String>, session: &mut Session) {
        self.pending_tool_calls.clear();
        // Worker entries persist: WorkerEnd has already marked them Done
        // and the status line needs them after the stream ends.

        self.status = if let Err(error) = &result {
            // The stream died; any worker still running died with it.
            for w in self.worker_status.values_mut() {
                if w.status.is_running() {
                    w.status = StreamingStatus::Error(error.clone());
                }
            }
            StreamingStatus::Error(error.clone())
        } else {
            StreamingStatus::Ready
        };

        if let Ok(output) = result {
            self.messages.clear();

            session
                .active_chat_history_mut(None)
                .extend(output.new_messages);

            for (worker_id, worker_msgs) in output.worker_messages {
                session
                    .active_chat_history_mut(Some(worker_id))
                    .extend(worker_msgs);
            }

            if let Some(campaign) = output.campaign {
                session.set_campaign(campaign);
            }
        }
    }

    fn update_streaming_status(&mut self, event: &PromptEvent) {
        if let Some(status) = status_from_event(event) {
            self.status = status;
        }
    }

    fn accumulate_prompt_event(&mut self, event: &PromptEvent, worker_id: Option<WorkerId>) {
        fn last_assistant_message_content(
            messages: &mut Vec<Message>,
        ) -> &mut Vec<AssistantContent> {
            if messages
                .last_mut()
                .is_none_or(|m| !matches!(m, Message::Assistant { .. }))
            {
                messages.push(Message::Assistant {
                    id: None,
                    content: Vec::new(),
                });
            }
            match messages.last_mut() {
                Some(Message::Assistant { content, .. }) => content,
                _ => unreachable!(),
            }
        }
        let messages = self.messages.entry(worker_id).or_default();
        let pending_tool_calls = &mut self.pending_tool_calls;

        let content = last_assistant_message_content(messages);
        match event {
            PromptEvent::TextDelta { text } => push_text_delta(text, content),
            PromptEvent::ReasoningDelta { id, reasoning } => {
                push_reasoning_delta(id, reasoning, content)
            }
            PromptEvent::ReasoningBlock { reasoning: block } => {
                push_reasoning_block(block, content)
            }
            PromptEvent::ToolCallBegin {
                id,
                internal_call_id,
                name,
            } => {
                push_tool_call_begin(id, internal_call_id, name, content);
                pending_tool_calls.insert(
                    internal_call_id.clone(),
                    PendingToolCall {
                        content_index: content.len() - 1,
                        arg_buffer: String::new(),
                    },
                );
            }
            PromptEvent::ToolCallDelta {
                id: _,
                text,
                internal_call_id,
            } => {
                if let Some(pending) = pending_tool_calls.get_mut(internal_call_id) {
                    update_pending_tool_call(text, pending, content);
                }
            }
            PromptEvent::ToolCall {
                tool_call: final_tool_call,
                internal_call_id,
            } => {
                push_tool_call(
                    pending_tool_calls.remove(internal_call_id),
                    final_tool_call,
                    content,
                );
            }
            PromptEvent::ToolExecution { .. } => {}
            PromptEvent::ToolResult { tool_result, .. } => push_tool_result(tool_result, messages),
            PromptEvent::FinalResponse { .. } => {
                // TODO: Are final responses useful for tui?
            }
            PromptEvent::Error { message: _ } => {
                // TODO: What do do with errors?
                // There is no error variant of Message or user/assistant content at all..
            }
        }
    }
}

pub struct PendingToolCall {
    /// Index into the assistant message's content Vec.
    content_index: usize,
    // Raw accumulated argument text.
    arg_buffer: String,
}

pub struct WorkerStream {
    pub status: StreamingStatus,
    pub last_event: Instant,
}

fn status_from_event(event: &PromptEvent) -> Option<StreamingStatus> {
    match event {
        PromptEvent::TextDelta { .. } => Some(StreamingStatus::Typing),
        PromptEvent::ReasoningDelta { .. } | PromptEvent::ReasoningBlock { .. } => {
            Some(StreamingStatus::Thinking)
        }
        PromptEvent::ToolCallBegin { .. } | PromptEvent::ToolCallDelta { .. } => {
            Some(StreamingStatus::Calling)
        }
        PromptEvent::ToolCall { .. } | PromptEvent::ToolExecution { .. } => {
            Some(StreamingStatus::Working)
        }
        PromptEvent::ToolResult { .. } => Some(StreamingStatus::Waiting),
        PromptEvent::Error { message } => Some(StreamingStatus::Error(message.clone())),
        _ => None,
    }
}

fn accumulate_engine_event(
    event: EngineEvent,
    session: &mut Session,
    worker_tree: &mut IndexMap<WorkerId, WorkerNode>,
) {
    match event {
        EngineEvent::Command { record } => {
            session.active_turn_mut().command_log.push(record);
        }
        EngineEvent::WorkerStart {
            id,
            name,
            title,
            prompt,
            parent_id,
        } => {
            worker_tree.insert(
                id,
                WorkerNode {
                    name,
                    title,
                    prompt,
                    parent: parent_id,
                },
            );
        }
        EngineEvent::WorkerEnd { id: _ } => {}
    }
}

fn push_text_delta(delta: &str, content: &mut Vec<AssistantContent>) {
    match content.last_mut() {
        Some(AssistantContent::Text { text }) => text.push_str(delta),
        _ => content.push(AssistantContent::Text {
            text: delta.to_string(),
        }),
    }
}

fn push_reasoning_delta(id: &Option<String>, delta: &str, content: &mut Vec<AssistantContent>) {
    match content.last_mut() {
        // NOTE: Reasoning looks for a block with matching reasoning ID, otherwise creates new block
        Some(AssistantContent::Reasoning { reasoning }) if &reasoning.id == id => {
            match reasoning.content.last_mut() {
                Some(ReasoningContent::Text { text, .. }) => text.push_str(delta),
                _ => reasoning.content.push(ReasoningContent::Text {
                    text: delta.to_string(),
                    signature: None,
                }),
            }
        }
        _ => content.push(AssistantContent::Reasoning {
            reasoning: Reasoning {
                id: id.clone(),
                content: vec![ReasoningContent::Text {
                    text: delta.to_string(),
                    signature: None,
                }],
            },
        }),
    }
}

fn push_reasoning_block(block: &Reasoning, content: &mut Vec<AssistantContent>) {
    match content.last_mut() {
        Some(AssistantContent::Reasoning { reasoning }) if reasoning.id == block.id => {
            *reasoning = block.clone();
        }
        _ => content.push(AssistantContent::Reasoning {
            reasoning: block.clone(),
        }),
    }
}

fn push_tool_call_begin(
    id: &str,
    internal_call_id: &str,
    name: &str,
    content: &mut Vec<AssistantContent>,
) {
    content.push(AssistantContent::ToolCall {
        tool_call: ToolCall {
            id: id.to_string(),
            call_id: None,
            // The final ToolCall event re-stamps this on replacement; the
            // placeholder must already carry it so a result can never
            // arrive to a keyless call.
            internal_call_id: internal_call_id.to_string(),
            function: ToolFunction {
                name: name.to_string(),
                arguments: serde_json::Value::Null,
            },
            signature: None,
        },
    });
}

fn update_pending_tool_call(
    text: &str,
    pending: &mut PendingToolCall,
    content: &mut [AssistantContent],
) {
    pending.arg_buffer.push_str(text);
    if let AssistantContent::ToolCall { tool_call } = &mut content[pending.content_index] {
        tool_call.function.arguments = serde_json::from_str(&pending.arg_buffer)
            .unwrap_or(serde_json::Value::String(pending.arg_buffer.clone()))
    }
}

fn push_tool_call(
    pending_tool_call: Option<PendingToolCall>,
    final_tool_call: &ToolCall,
    content: &mut Vec<AssistantContent>,
) {
    if let Some(pending) = pending_tool_call {
        if let AssistantContent::ToolCall { tool_call } = &mut content[pending.content_index] {
            *tool_call = final_tool_call.clone();
        }
    } else {
        // No pending tool call, we can safely assume tool streaming is unsupported.
        content.push(AssistantContent::ToolCall {
            tool_call: final_tool_call.clone(),
        });
    }
}

fn push_tool_result(tool_result: &ToolResult, messages: &mut Vec<Message>) {
    messages.push(Message::User {
        content: vec![UserContent::ToolResult {
            result: tool_result.clone(),
        }],
    });
}

#[derive(Clone, Default, PartialEq, Eq)]
pub enum StreamingStatus {
    /// Nothing is happening
    #[default]
    Ready,
    /// Engine is executing tools
    Working,
    /// Provider streams reasoning
    Thinking,
    /// Provider streams text
    Typing,
    /// Provider streams tool call args
    Calling,
    /// Request in flight, no recent events
    Waiting,
    /// The stream is paused due to a worker being active.
    Paused,
    /// A worker finished streaming. The master never uses this.
    Done,
    Error(String),
}

impl StreamingStatus {
    /// Actively part of the ongoing stream; counts in the status line.
    pub fn is_running(&self) -> bool {
        matches!(
            self,
            StreamingStatus::Working
                | StreamingStatus::Thinking
                | StreamingStatus::Typing
                | StreamingStatus::Calling
                | StreamingStatus::Waiting
                | StreamingStatus::Paused
        )
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self,
            StreamingStatus::Working
                | StreamingStatus::Thinking
                | StreamingStatus::Typing
                | StreamingStatus::Waiting
        )
    }

    pub fn is_paused(&self) -> bool {
        matches!(self, StreamingStatus::Paused)
    }

    pub fn short_label(&self) -> Option<&str> {
        match self {
            StreamingStatus::Ready => None,
            StreamingStatus::Working => Some("working"),
            StreamingStatus::Thinking => Some("thinking"),
            StreamingStatus::Typing => Some("typing"),
            StreamingStatus::Calling => Some("calling"),
            StreamingStatus::Waiting => Some("waiting"),
            StreamingStatus::Paused => Some("paused"),
            StreamingStatus::Done => Some("done"),
            StreamingStatus::Error(_) => Some("error"),
        }
    }

    pub fn displayed_message(&self) -> Option<Span<'_>> {
        match self {
            StreamingStatus::Ready => Some(Span::from("⏺  Ready.").fg(Color::Green).bold()),
            StreamingStatus::Working => Some(Span::from("⏭  Working…").fg(Color::Blue).italic()),
            StreamingStatus::Thinking => Some(Span::from("▶  Thinking…").fg(Color::Gray).italic()),
            StreamingStatus::Typing => Some(Span::from("⏩︎ Typing…").fg(Color::LightBlue).italic()),
            StreamingStatus::Calling => Some(Span::from("⏭  Calling…").fg(Color::Magenta).italic()),
            StreamingStatus::Waiting => {
                Some(Span::from("🔃︎ Waiting…").fg(Color::LightGreen).italic())
            }
            StreamingStatus::Paused => Some(Span::from("⏸ Paused.").fg(Color::Yellow).italic()),
            StreamingStatus::Done => Some(Span::from("✓ Done.").fg(Color::DarkGray).italic()),
            StreamingStatus::Error(error) => Some(Span::from(error.as_str()).fg(Color::Red).bold()),
        }
    }
}
