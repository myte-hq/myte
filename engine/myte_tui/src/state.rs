use std::collections::HashMap;
use std::sync::Arc;

use futures::StreamExt;
use myte_dm::engine::{Engine, EngineEvent, EnginePromptEvent};
use myte_dm::prompt::{PromptEvent, PromptInput, PromptMode, PromptOutput};
use myte_dm::transcript::{
    AssistantContent, Message, Reasoning, ReasoningContent, ToolCall, ToolFunction, Transcript,
    UserContent,
};
use ratatui::style::{Color, Stylize};
use ratatui::text::Line;
use tokio::sync::mpsc::UnboundedSender;

use crate::action::UserAction;
use crate::scroll::Scroll;
use crate::session::{GameMode, Session};

pub struct AppState {
    pub engine: Arc<Engine>,
    pub session: Session,
    pub scroll: Scroll,
    pub user_input: String,
    pub streaming: Transcript,
    pub streaming_status: StreamingStatus,
    pub streaming_pipe: UnboundedSender<EnginePromptEvent>,
    pub pending_tool_calls: HashMap<String, PendingToolCall>,
    pub quit: bool,
}

pub struct PendingToolCall {
    /// Index into the assistant message's content Vec.
    content_index: usize,
    // Raw accumulated argument text.
    arg_buffer: String,
}

impl AppState {
    pub fn new(engine: Engine, streaming_pipe: UnboundedSender<EnginePromptEvent>) -> Self {
        Self::with_session(engine, streaming_pipe, Session::default())
    }

    pub fn with_session(
        engine: Engine,
        streaming_pipe: UnboundedSender<EnginePromptEvent>,
        session: Session,
    ) -> Self {
        AppState {
            engine: Arc::new(engine),
            session,
            scroll: Scroll::default(),
            user_input: String::new(),
            streaming: Transcript::new(),
            streaming_status: StreamingStatus::default(),
            streaming_pipe,
            pending_tool_calls: HashMap::new(),
            quit: false,
        }
    }

    pub fn is_streaming(&self) -> bool {
        !matches!(
            self.streaming_status,
            StreamingStatus::Ready | StreamingStatus::Error(..)
        )
    }

    pub fn on_stream_event(&mut self, event: EnginePromptEvent) {
        match &event {
            EnginePromptEvent::Prompt(ev) => {
                self.accumulate_prompt_event(ev);
                self.update_streaming_status(ev);
            }
            EnginePromptEvent::Engine(ev) => self.accumulate_engine_event(ev),
        }

        if let EnginePromptEvent::Prompt(PromptEvent::End { result }) = event {
            self.on_stream_end(result);
        }
    }

    fn on_stream_end(&mut self, result: Result<PromptOutput, String>) {
        self.pending_tool_calls.clear();

        self.streaming_status = if let Err(error) = &result {
            StreamingStatus::Error(error.clone())
        } else {
            StreamingStatus::Ready
        };

        if let Ok(output) = result {
            self.streaming.clear();

            self.session
                .active_chat_history_mut()
                .messages
                .extend(output.new_messages.messages);

            if let Some(campaign) = output.campaign {
                self.session.push_campaign(campaign);
            }
        }
    }

    fn update_streaming_status(&mut self, event: &PromptEvent) {
        self.streaming_status = match event {
            PromptEvent::TextDelta { .. } => StreamingStatus::Typing,
            PromptEvent::ReasoningDelta { .. } => StreamingStatus::Thinking,
            PromptEvent::ToolCall { .. } => StreamingStatus::Waiting,
            _ => StreamingStatus::Working,
        };
    }

    fn accumulate_prompt_event(&mut self, event: &PromptEvent) {
        fn last_assistant_message_content(
            transcript: &mut Transcript,
        ) -> &mut Vec<AssistantContent> {
            if transcript
                .messages
                .last_mut()
                .is_none_or(|m| !matches!(m, Message::Assistant { .. }))
            {
                transcript.messages.push(Message::Assistant {
                    id: None,
                    content: Vec::new(),
                });
            }
            match transcript.messages.last_mut() {
                Some(Message::Assistant { content, .. }) => content,
                _ => unreachable!(),
            }
        }
        let streaming = &mut self.streaming;
        let pending_tool_calls = &mut self.pending_tool_calls;

        match event {
            PromptEvent::TextDelta { text: delta } => {
                let content = last_assistant_message_content(streaming);
                match content.last_mut() {
                    Some(AssistantContent::Text { text }) => text.push_str(delta),
                    _ => content.push(AssistantContent::Text {
                        text: delta.to_string(),
                    }),
                }
            }
            PromptEvent::ReasoningDelta {
                id,
                reasoning: delta,
            } => {
                let content = last_assistant_message_content(streaming);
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
            PromptEvent::ReasoningBlock { reasoning: block } => {
                let content = last_assistant_message_content(streaming);
                match content.last_mut() {
                    Some(AssistantContent::Reasoning { reasoning }) if reasoning.id == block.id => {
                        *reasoning = block.clone();
                    }
                    _ => content.push(AssistantContent::Reasoning {
                        reasoning: block.clone(),
                    }),
                }
            }
            PromptEvent::ToolCallBegin {
                id,
                internal_call_id,
                name,
            } => {
                let content = last_assistant_message_content(streaming);
                content.push(AssistantContent::ToolCall {
                    tool_call: ToolCall {
                        id: id.clone(),
                        call_id: None,
                        function: ToolFunction {
                            name: name.clone(),
                            arguments: serde_json::Value::Null,
                        },
                        signature: None,
                    },
                });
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
                    pending.arg_buffer.push_str(text);
                    let content = last_assistant_message_content(streaming);
                    if let AssistantContent::ToolCall { tool_call } =
                        &mut content[pending.content_index]
                    {
                        tool_call.function.arguments = serde_json::from_str(&pending.arg_buffer)
                            .unwrap_or(serde_json::Value::String(pending.arg_buffer.clone()))
                    }
                }
            }
            PromptEvent::ToolCall {
                tool_call: final_tool_call,
                internal_call_id,
            } => {
                if let Some(pending) = pending_tool_calls.remove(internal_call_id) {
                    let content = last_assistant_message_content(streaming);
                    if let AssistantContent::ToolCall { tool_call } =
                        &mut content[pending.content_index]
                    {
                        *tool_call = final_tool_call.clone();
                    }
                } else {
                    // No pending tool call, we can safely assume tool streaming is unsupported.
                    let content = last_assistant_message_content(streaming);
                    content.push(AssistantContent::ToolCall {
                        tool_call: final_tool_call.clone(),
                    });
                }
            }
            PromptEvent::ToolExecution { .. } => {}
            PromptEvent::ToolResult { tool_result, .. } => {
                self.streaming.messages.push(Message::User {
                    content: vec![UserContent::ToolResult {
                        result: tool_result.clone(),
                    }],
                });
            }
            PromptEvent::End { .. } => {}
        }
    }

    fn accumulate_engine_event(&mut self, event: &EngineEvent) {
        match event {
            EngineEvent::Command { log_entry } => {
                self.session
                    .active_turn_mut()
                    .command_log
                    .push(log_entry.clone());
            }
            EngineEvent::WorkerStackPush { name, prompt } => {}
            EngineEvent::WorkerStackPop => {}
        }
    }

    pub fn on_user_action(&mut self, action: UserAction) {
        match action {
            UserAction::Quit => {
                self.quit = true;
            }
            UserAction::Input(char) => {
                self.user_input.push(char);
            }
            UserAction::EraseSymbol => {
                self.user_input.pop();
            }
            UserAction::EraseWord => {
                let end = self.user_input.trim_end().len();
                let cut = self.user_input[..end]
                    .char_indices()
                    .rfind(|(_, c)| c.is_whitespace())
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                self.user_input.truncate(cut);
            }
            UserAction::Clear => {
                self.user_input.clear();
            }
            UserAction::Submit => {
                if !self.is_streaming() {
                    self.handle_submit()
                }
            }

            UserAction::PageUp => self.scroll.page_up(),
            UserAction::PageDown => self.scroll.page_down(),
            UserAction::JumpUp => self.scroll.jump_up(),
            UserAction::JumpDown => self.scroll.jump_down(),
            UserAction::LineUp => self.scroll.line_up(),
            UserAction::LineDown => self.scroll.line_down(),
            UserAction::Top => self.scroll.top(),
            UserAction::Bottom => self.scroll.bottom(),
            UserAction::Copy => {
                use crossterm::clipboard::CopyToClipboard;
                let yanked = &self.user_input;
                let _ = crossterm::execute!(
                    std::io::stdout(),
                    CopyToClipboard::to_clipboard_from(yanked)
                );
            }
            UserAction::Paste(value) => {
                self.user_input = value;
            }
            UserAction::Cancel => todo!(),
        }
    }

    pub fn handle_submit(&mut self) {
        if self.user_input.trim().is_empty() {
            return;
        }

        let input = self.user_input.trim().to_string();
        let engine = self.engine.clone();

        let prompt = PromptInput::new(
            match self.session.mode {
                GameMode::Edit => PromptMode::Lore {
                    message: input.clone(),
                },
            },
            self.session.active_chat_history().clone(),
            self.session.active_campaign().clone(),
        );
        let result_sender = self.streaming_pipe.clone();

        self.user_input.clear();
        self.streaming.clear();
        self.streaming.messages.push(Message::User {
            content: vec![UserContent::Text { text: input }],
        });
        self.streaming_status = StreamingStatus::Working;

        tokio::spawn(async move {
            match engine.stream_prompt(prompt).await {
                Ok(mut stream) => {
                    while let Some(event) = stream.next().await {
                        result_sender.send(event).expect("Stream channel closed");
                    }
                }
                Err(error) => {
                    result_sender
                        .send(
                            PromptEvent::End {
                                result: Err(error.to_string()),
                            }
                            .into(),
                        )
                        .expect("Stream channel closed");
                }
            }
        });
    }
}

#[derive(Default)]
pub enum StreamingStatus {
    #[default]
    Ready,
    Working,
    Thinking,
    Typing,
    Waiting,
    Error(String),
}

impl StreamingStatus {
    pub fn displayed_message(&self) -> Option<Line<'_>> {
        match self {
            StreamingStatus::Ready => None,
            StreamingStatus::Working => Some(Line::from("Working...").fg(Color::Blue).italic()),
            StreamingStatus::Thinking => Some(Line::from("Thinking...").fg(Color::Gray).italic()),
            StreamingStatus::Typing => Some(Line::from("Typing...").fg(Color::LightBlue).italic()),
            StreamingStatus::Waiting => {
                Some(Line::from("Waiting...").fg(Color::LightGreen).italic())
            }
            StreamingStatus::Error(error) => Some(Line::from(error.as_str()).fg(Color::Red).bold()),
        }
    }
}
