use std::collections::HashMap;
use std::sync::Arc;

use futures::StreamExt;
use myte_dm::harness::Harness;
use myte_dm::prompt::{Prompt, PromptEvent, PromptInput};
use myte_dm::transcript::{
    AssistantContent, Message, Reasoning, ReasoningContent, ToolCall, ToolFunction, Transcript,
    UserContent,
};
use tokio::sync::mpsc::UnboundedSender;

use crate::action::UserAction;
use crate::scroll::Scroll;
use crate::session::{GameMode, Session};

pub struct AppState {
    pub harness: Arc<Harness>,
    pub session: Session,
    pub scroll: Scroll,
    pub user_input: String,
    pub streaming: Transcript,
    pub streaming_status: StreamingStatus,
    pub streaming_pipe: UnboundedSender<PromptEvent>,
    pub pending_tool_calls: HashMap<String, PendingToolCall>,
    pub quit: bool,
}

struct PendingToolCall {
    /// Index into the assistant message's content Vec.
    content_index: usize,
    // Raw accumulated argument text.
    arg_buffer: String,
}

impl AppState {
    pub fn new(harness: Harness, streaming_pipe: UnboundedSender<PromptEvent>) -> Self {
        AppState {
            harness: Arc::new(harness),
            session: Session::default(),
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

    pub fn on_prompt_event(&mut self, event: PromptEvent) {
        self.streaming_status = match event {
            PromptEvent::TextDelta { .. } => StreamingStatus::Typing,
            PromptEvent::ReasoningDelta { .. } => StreamingStatus::Thinking,
            _ => StreamingStatus::Working,
        };

        stream_into_transcript(&event, &mut self.streaming);

        if let PromptEvent::End { result } = event {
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
        }
    }

    pub fn handle_submit(&mut self) {
        if self.user_input.trim().is_empty() {
            return;
        }

        let input = self.user_input.trim().to_string();
        let harness = self.harness.clone();

        let prompt = Prompt::new(
            match self.session.mode {
                GameMode::Edit => PromptInput::Lore {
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
            match harness.stream_prompt(prompt).await {
                Ok(mut stream) => {
                    while let Some(event) = stream.next().await {
                        result_sender.send(event).expect("Stream channel closed");
                    }
                }
                Err(error) => {
                    result_sender
                        .send(PromptEvent::End {
                            result: Err(error.to_string()),
                        })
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
    Error(String),
}

impl StreamingStatus {
    pub fn displayed_message(&self) -> Option<&str> {
        match self {
            StreamingStatus::Ready => None,
            StreamingStatus::Working => Some("Working..."),
            StreamingStatus::Thinking => Some("Thinking..."),
            StreamingStatus::Typing => None,
            StreamingStatus::Error(error) => Some(error),
        }
    }

    pub fn is_error(&self) -> bool {
        matches!(self, StreamingStatus::Error(..))
    }
}

fn stream_into_transcript(event: &PromptEvent, transcript: &mut Transcript) {
    match event {
        PromptEvent::TextDelta { text: delta } => match transcript.messages.last_mut() {
            Some(Message::Assistant { content, .. }) => match content.last_mut() {
                Some(AssistantContent::Text { text }) => text.push_str(delta),
                _ => content.push(AssistantContent::Text {
                    text: delta.to_string(),
                }),
            },
            _ => transcript.messages.push(Message::Assistant {
                id: None,
                content: vec![AssistantContent::Text {
                    text: delta.to_string(),
                }],
            }),
        },
        PromptEvent::ReasoningDelta {
            id,
            reasoning: delta,
        } => match transcript.messages.last_mut() {
            Some(Message::Assistant { content, .. }) => match content.last_mut() {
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
            },
            _ => transcript.messages.push(Message::Assistant {
                id: None,
                content: vec![AssistantContent::Reasoning {
                    reasoning: Reasoning {
                        id: id.clone(),
                        content: vec![ReasoningContent::Text {
                            text: delta.to_string(),
                            signature: None,
                        }],
                    },
                }],
            }),
        },
        PromptEvent::ReasoningBlock { reasoning: block } => match transcript.messages.last_mut() {
            Some(Message::Assistant { content, .. }) => match content.last_mut() {
                Some(AssistantContent::Reasoning { reasoning }) if reasoning.id == block.id => {
                    *reasoning = block.clone();
                }
                _ => content.push(AssistantContent::Reasoning {
                    reasoning: block.clone(),
                }),
            },
            _ => transcript.messages.push(Message::Assistant {
                id: None,
                content: vec![AssistantContent::Reasoning {
                    reasoning: block.clone(),
                }],
            }),
        },
        PromptEvent::ToolCallBegin {
            id,
            internal_call_id: _,
            name,
        } => match transcript.messages.last_mut() {
            Some(Message::Assistant { id: _, content }) => {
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
            }
            _ => transcript.messages.push(Message::Assistant {
                id: None,
                content: vec![AssistantContent::ToolCall {
                    tool_call: ToolCall {
                        id: "id".to_string(),
                        call_id: None,
                        function: ToolFunction {
                            name: name.clone(),
                            arguments: serde_json::Value::Null,
                        },
                        signature: None,
                    },
                }],
            }),
        },
        PromptEvent::ToolCallDelta {
            id,
            text,
            internal_call_id,
        } => {}
        PromptEvent::ToolCallEnd {
            tool_call,
            internal_call_id,
        } => {}
        PromptEvent::ToolExecution {
            tool_call,
            internal_call_id,
        } => {}
        PromptEvent::ToolResult { tool_result, .. } => {
            transcript.messages.push(Message::User {
                content: vec![UserContent::ToolResult {
                    result: tool_result.clone(),
                }],
            });
        }
        PromptEvent::EngineCommandOutput { .. } => {}
        PromptEvent::End { .. } => {}
    }
}
