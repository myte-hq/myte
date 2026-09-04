use std::collections::HashMap;

use indexmap::IndexMap;
use myte_dm::engine::{EngineEvent, EnginePromptEvent};
use myte_dm::message::{
    AssistantContent, Message, Reasoning, ReasoningContent, ToolCall, ToolFunction, ToolResult,
    UserContent,
};
use myte_dm::prompt::{PromptEvent, PromptOutput};
use myte_dm::tools::WorkerId;
use ratatui::style::{Color, Stylize};
use ratatui::text::Line;
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use crate::session::Session;
use crate::state::WorkerNode;

pub struct StreamingState {
    pub messages: IndexMap<Option<WorkerId>, Vec<Message>>,
    pub status: StreamingStatus,
    pub worker_status: HashMap<WorkerId, StreamingStatus>,
    pub pipe: UnboundedSender<EnginePromptEvent>,
    pub pending_tool_calls: HashMap<String, PendingToolCall>,
    pub active_worker: Option<WorkerId>,
    pub cancel_token: CancellationToken,
}

pub struct PendingToolCall {
    /// Index into the assistant message's content Vec.
    content_index: usize,
    // Raw accumulated argument text.
    arg_buffer: String,
}

#[derive(Default)]
pub enum StreamingStatus {
    #[default]
    Ready,
    Working,
    Thinking,
    Typing,
    Waiting,
    Paused,
    Error(String),
}

impl StreamingStatus {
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
            StreamingStatus::Waiting => Some("waiting"),
            StreamingStatus::Paused => Some("paused"),
            StreamingStatus::Error(_) => Some("error"),
        }
    }

    pub fn displayed_message(&self) -> Option<Line<'_>> {
        match self {
            StreamingStatus::Ready => None,
            StreamingStatus::Working => Some(Line::from("Working...").fg(Color::Blue).italic()),
            StreamingStatus::Thinking => Some(Line::from("Thinking...").fg(Color::Gray).italic()),
            StreamingStatus::Typing => Some(Line::from("Typing...").fg(Color::LightBlue).italic()),
            StreamingStatus::Waiting => {
                Some(Line::from("Waiting...").fg(Color::LightGreen).italic())
            }
            StreamingStatus::Paused => Some(Line::from("Paused...").fg(Color::Yellow).italic()),
            StreamingStatus::Error(error) => Some(Line::from(error.as_str()).fg(Color::Red).bold()),
        }
    }
}

impl StreamingState {
    pub fn new(pipe: UnboundedSender<EnginePromptEvent>) -> Self {
        Self {
            messages: IndexMap::new(),
            status: StreamingStatus::default(),
            worker_status: HashMap::new(),
            pipe,
            pending_tool_calls: HashMap::new(),
            active_worker: None,
            cancel_token: CancellationToken::new(),
        }
    }

    pub fn reset(&mut self) {
        self.messages.clear();
        self.status = StreamingStatus::Ready;
        self.worker_status.clear();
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
                    self.worker_status
                        .insert(id.clone(), status_from_event(&ev));
                } else {
                    self.update_streaming_status(&ev);
                }
                self.accumulate_prompt_event(&ev, worker_id);
            }
            EnginePromptEvent::Engine { ev } => {
                match &ev {
                    EngineEvent::WorkerStart { id, parent_id, .. } => {
                        self.worker_status
                            .insert(id.clone(), StreamingStatus::Working);
                        match parent_id {
                            None => self.status = StreamingStatus::Paused,
                            Some(pid) => {
                                self.worker_status
                                    .insert(pid.clone(), StreamingStatus::Paused);
                            }
                        }
                    }
                    EngineEvent::WorkerEnd { id } => {
                        self.worker_status
                            .insert(id.clone(), StreamingStatus::Ready);
                    }
                    _ => {}
                }
                accumulate_engine_event(ev, session, worker_tree);
            }
            EnginePromptEvent::End { output } => self.on_stream_end(Ok(output), session),
        }
    }

    fn on_stream_end(&mut self, result: Result<PromptOutput, String>, session: &mut Session) {
        self.pending_tool_calls.clear();
        self.worker_status.clear();

        self.status = if let Err(error) = &result {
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
        self.status = status_from_event(event);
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
                push_tool_call_begin(id, name, content);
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

fn status_from_event(event: &PromptEvent) -> StreamingStatus {
    match event {
        PromptEvent::TextDelta { .. } => StreamingStatus::Typing,
        PromptEvent::ReasoningDelta { .. } => StreamingStatus::Thinking,
        PromptEvent::ToolCall { .. } => StreamingStatus::Waiting,
        _ => StreamingStatus::Working,
    }
}

fn accumulate_engine_event(
    event: EngineEvent,
    session: &mut Session,
    worker_tree: &mut IndexMap<WorkerId, WorkerNode>,
) {
    match event {
        EngineEvent::Command { log_entry } => {
            session.active_turn_mut().command_log.push(log_entry);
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

fn push_tool_call_begin(id: &str, name: &str, content: &mut Vec<AssistantContent>) {
    content.push(AssistantContent::ToolCall {
        tool_call: ToolCall {
            id: id.to_string(),
            call_id: None,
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
