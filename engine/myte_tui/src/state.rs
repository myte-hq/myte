use std::collections::HashMap;
use std::sync::Arc;

use futures::StreamExt;
use myte_dm::engine::{Engine, EnginePromptEvent};
use myte_dm::message::{Message, UserContent};
use myte_dm::prompt::{PromptEvent, PromptInput, PromptMode};
use tokio::sync::mpsc::UnboundedSender;

use crate::action::UserAction;
use crate::scroll::Scroll;
use crate::session::{GameMode, Session};
use crate::state::streaming::StreamingStatus;

mod streaming;

pub struct AppState {
    pub engine: Arc<Engine>,
    pub session: Session,
    pub scroll: Scroll,
    pub user_input: String,
    pub streaming: Vec<Message>,
    pub streaming_status: StreamingStatus,
    pub streaming_pipe: UnboundedSender<EnginePromptEvent>,
    pub pending_tool_calls: HashMap<String, streaming::PendingToolCall>,
    pub quit: bool,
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
            streaming: Vec::new(),
            streaming_status: StreamingStatus::default(),
            streaming_pipe,
            pending_tool_calls: HashMap::new(),
            quit: false,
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
        self.streaming.push(Message::User {
            content: vec![UserContent::Text { text: input }],
        });
        self.streaming_status = StreamingStatus::Working;

        // Streaming runs as a detached async task and reports back to the app via a channel.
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
