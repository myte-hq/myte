use std::sync::Arc;

use futures::StreamExt;
use myte_dm::harness::Harness;
use myte_dm::prompt::{Prompt, PromptEvent, PromptMode};
use myte_dm::transcript::Message;
use tokio::sync::mpsc::UnboundedSender;

use crate::action::UserAction;
use crate::scroll::Scroll;
use crate::session::{GameMode, Session};

pub struct AppState {
    pub harness: Arc<Harness>,
    pub session: Session,
    pub scroll: Scroll,
    pub user_input: String,
    pub streaming: Option<Vec<Message>>,
    pub streaming_status: StreamingStatus,
    pub streaming_pipe: UnboundedSender<PromptEvent>,
    pub quit: bool,
}

#[derive(Default)]
pub enum StreamingStatus {
    #[default]
    Ready,
    Working,
    Thinking,
    Typing,
}

impl StreamingStatus {
    pub fn displayed_message(&self) -> Option<&str> {
        match self {
            StreamingStatus::Ready => None,
            StreamingStatus::Working => Some("Working..."),
            StreamingStatus::Thinking => Some("Thinking..."),
            StreamingStatus::Typing => None,
        }
    }
}

impl AppState {
    pub fn new(harness: Harness, streaming_pipe: UnboundedSender<PromptEvent>) -> Self {
        AppState {
            harness: Arc::new(harness),
            session: Session::default(),
            scroll: Scroll::default(),
            user_input: String::new(),
            streaming: None,
            streaming_status: StreamingStatus::default(),
            streaming_pipe,
            quit: false,
        }
    }

    pub fn is_streaming(&self) -> bool {
        !matches!(self.streaming_status, StreamingStatus::Ready)
    }

    pub fn on_dm_event(&mut self, event: PromptEvent) {
        self.streaming_status = match event {
            PromptEvent::TextDelta { .. } => StreamingStatus::Typing,
            PromptEvent::ReasoningDelta { .. } => StreamingStatus::Thinking,
            _ => StreamingStatus::Working,
        };

        if let Some(streaming) = &mut self.streaming {
            todo!();
            // streaming.append_from_stream(&event);
        }

        if let PromptEvent::End { result } = event {
            self.streaming_status = StreamingStatus::Ready;

            if let Ok(output) = result {
                self.streaming = None;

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

        let harness = self.harness.clone();

        let prompt = Prompt::new_owned(
            match self.session.mode {
                GameMode::Edit => PromptMode::Lore,
            },
            self.user_input.trim().to_string(),
            self.session.active_chat_history().clone(),
            self.session.active_campaign().clone(),
        );
        let result_sender = self.streaming_pipe.clone();

        self.user_input.clear();
        self.streaming = Some(todo!());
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
