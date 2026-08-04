use std::sync::Arc;

use futures::StreamExt;
use myte_core::campaign::Campaign;
use myte_dm::event_stream::StreamEvent;
use myte_dm::harness::{Harness, Prompt, PromptMode};
use myte_dm::transcript::Exchange;
use tokio::sync::mpsc::UnboundedSender;

use crate::action::UserAction;
use crate::scroll::Scroll;
use crate::session::{GameMode, Session};

pub struct AppState {
    pub harness: Arc<Harness>,
    pub session: Session,
    pub scroll: Scroll,
    pub user_input: String,
    pub streaming: Option<Exchange>,
    pub streaming_pipe: UnboundedSender<StreamEvent>,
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

impl AppState {
    pub fn new(harness: Harness, streaming_pipe: UnboundedSender<StreamEvent>) -> Self {
        AppState {
            harness: Arc::new(harness),
            session: Session::default(),
            scroll: Scroll::default(),
            user_input: String::new(),
            streaming: None,
            streaming_pipe,
            quit: false,
        }
    }

    pub fn is_streaming(&self) -> bool {
        self.streaming.is_some()
    }

    pub fn on_dm_event(&mut self, event: StreamEvent) {
        if let Some(streaming) = &mut self.streaming {
            streaming.append_from_stream(&event);
        }

        if let StreamEvent::End { result } = event
            && let Ok(output) = result
        {
            self.session
                .active_chat_history_mut()
                .extend(output.new_messages);
            self.streaming = None;

            if let Some(campaign) = output.campaign {
                self.session.push_campaign(campaign);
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
        self.streaming = Some(Exchange::new(prompt.input().to_string()));

        tokio::spawn(async move {
            match harness.stream_prompt(prompt).await {
                Ok(mut stream) => {
                    while let Some(event) = stream.next().await {
                        result_sender.send(event).expect("Stream channel closed");
                    }
                }
                Err(error) => {
                    result_sender
                        .send(StreamEvent::End { result: Err(error) })
                        .expect("Stream channel closed");
                }
            }
        });
    }
}
