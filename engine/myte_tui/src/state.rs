use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc;

use futures::StreamExt;
use indexmap::IndexMap;
use myte_dm::engine::{Engine, EnginePromptEvent};
use myte_dm::message::{Message, UserContent};
use myte_dm::prompt::{PromptEvent, PromptInput, PromptMode};
use myte_dm::tools::WorkerId;
use tokio::sync::mpsc::UnboundedSender;

use crate::action::UserAction;
use crate::persistence;
use crate::scroll::Scroll;
use crate::session::{GameMode, Session};
use crate::state::streaming::{StreamingState, StreamingStatus};
use crate::state::user_input::UserInput;
use crate::ui::save_as;
use crate::ui::session_picker;

pub mod streaming;
pub mod user_input;

pub struct AppState {
    pub engine: Arc<Engine>,
    pub session: Session,
    pub scroll: Scroll,
    pub selected_worker: Option<WorkerId>,
    pub worker_list: IndexMap<WorkerId, WorkerNode>,
    pub user_input: UserInput,
    pub streaming: StreamingState,
    pub quit: bool,
    pub show_reasoning: bool,
    pub popup: Option<Popup>,
    /// Trace lines routed away from the terminal, newest last.
    pub log_lines: VecDeque<String>,
}

/// Max retained trace lines. Diagnostics must not grow memory without bound.
const LOG_LINE_CAP: usize = 5_000;

pub enum Popup {
    SessionPicker(session_picker::SessionPicker),
    SaveAs(save_as::SaveAs),
}

#[derive(Clone, Debug)]
pub struct WorkerNode {
    pub name: String,
    pub title: String,
    pub prompt: String,
    pub parent: Option<WorkerId>,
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
            selected_worker: None,
            worker_list: IndexMap::new(),
            user_input: UserInput::new(),
            streaming: StreamingState::new(streaming_pipe),
            quit: false,
            show_reasoning: false,
            popup: None,
            log_lines: VecDeque::new(),
        }
    }

    /// Pull pending trace lines into `log_lines`.
    pub fn drain_logs(&mut self, log_rx: &mpsc::Receiver<String>) {
        // try_iter does not block: the draw loop must never wait on logs.
        let lines: Vec<String> = log_rx
            .try_iter()
            .flat_map(|chunk| chunk.lines().map(str::to_owned).collect::<Vec<_>>())
            .collect();
        self.log_lines.extend(lines);
        let overflow = self.log_lines.len().saturating_sub(LOG_LINE_CAP);
        self.log_lines.drain(..overflow);
    }

    pub fn on_user_action(&mut self, action: UserAction) {
        match &mut self.popup {
            Some(Popup::SessionPicker(popup)) => {
                if let Some(effect) = popup.on_user_action(action) {
                    match effect {
                        session_picker::Effect::Close => {
                            self.popup = None;
                        }
                        session_picker::Effect::Pick(session) => {
                            self.popup = None;
                            self.streaming.reset();
                            self.scroll.bottom();
                            self.session = session;
                        }
                    }
                }
            }
            Some(Popup::SaveAs(popup)) => {
                if let Some(effect) = popup.on_user_action(action) {
                    match effect {
                        save_as::Effect::Close => {
                            self.popup = None;
                        }
                        save_as::Effect::Submit(key) => {
                            self.popup = None;
                            self.session.key = key;
                            let _ = persistence::save_session(&self.session);
                        }
                    }
                }
            }
            None => match action {
                UserAction::Quit => self.quit = true,

                UserAction::Submit => self.on_submit(),
                UserAction::Cancel => self.on_cancel(),

                UserAction::Input(char) => self.user_input.push_symbol(char),
                UserAction::EraseSymbol => self.user_input.erase_symbol(),
                UserAction::EraseWord => self.user_input.erase_word(),
                UserAction::Clear => self.user_input.clear(),
                UserAction::Copy => self.user_input.copy(),
                UserAction::Paste(value) => self.user_input.paste(value),

                UserAction::PageUp => self.scroll.page_up(),
                UserAction::PageDown => self.scroll.page_down(),
                UserAction::JumpUp => self.scroll.jump_up(),
                UserAction::JumpDown => self.scroll.jump_down(),
                UserAction::LineUp => self.scroll.line_up(),
                UserAction::LineDown => self.scroll.line_down(),
                UserAction::ScrollUp => self.scroll.scroll_up(),
                UserAction::ScrollDown => self.scroll.scroll_down(),
                UserAction::Top => self.scroll.top(),
                UserAction::Bottom => self.scroll.bottom(),
                UserAction::Next => self.select_next_worker(),
                UserAction::Prev => self.select_prev_worker(),
                UserAction::ShowReasoning => self.show_reasoning = !self.show_reasoning,
                UserAction::SessionPicker => match session_picker::SessionPicker::new() {
                    Ok(p) => {
                        self.popup = Some(Popup::SessionPicker(p));
                    }
                    Err(err) => {
                        tracing::warn!("Cannot open session picker: {err}");
                    }
                },
                UserAction::SaveAs => {
                    self.popup = Some(Popup::SaveAs(save_as::SaveAs::new(&self.session.key)))
                }
            },
        }
    }

    pub fn on_cancel(&mut self) {
        self.streaming.reset();
    }

    fn selectable_workers(&self) -> Vec<Option<WorkerId>> {
        let mut workers = vec![None];
        workers.extend(self.worker_list.keys().map(|id| Some(id.clone())));
        workers
    }

    pub fn select_next_worker(&mut self) {
        let workers = self.selectable_workers();
        if workers.len() <= 1 {
            return;
        }

        let cur_idx = workers
            .iter()
            .position(|w| *w == self.selected_worker)
            .unwrap_or(0);
        let next_idx = if cur_idx >= workers.len() - 1 {
            0
        } else {
            cur_idx + 1
        };
        self.selected_worker = workers[next_idx].clone();
    }

    pub fn select_prev_worker(&mut self) {
        let workers = self.selectable_workers();
        if workers.len() <= 1 {
            return;
        }

        let cur_idx = workers
            .iter()
            .position(|w| *w == self.selected_worker)
            .unwrap_or(0);
        let prev_idx = if cur_idx < 1 {
            workers.len() - 1
        } else {
            cur_idx - 1
        };
        self.selected_worker = workers[prev_idx].clone();
    }

    pub fn on_submit(&mut self) {
        let input_text = self.user_input.text.trim().to_string();

        if self.streaming.is_streaming() || input_text.is_empty() {
            return;
        }

        self.user_input.clear();

        let prompt = PromptInput::new(
            match self.session.mode {
                GameMode::Edit => PromptMode::Edit {
                    message: input_text.clone(),
                },
            },
            self.session.active_chat_history(None).to_vec(),
            self.session.active_campaign().clone(),
        );
        self.begin_streaming(prompt);
    }

    pub fn begin_streaming(&mut self, prompt: PromptInput) {
        let input_text = prompt.mode.as_input_text();
        let result_sender = self.streaming.pipe.clone();

        self.selected_worker = None;
        self.streaming.active_worker = None;
        self.streaming.messages.clear();
        self.streaming.messages.insert(
            None,
            vec![Message::User {
                content: vec![UserContent::Text { text: input_text }],
            }],
        );
        self.streaming.status = StreamingStatus::Working;

        // Streaming runs as a detached async task and reports back to the app via a channel.
        let engine = self.engine.clone();
        let cancel = self.streaming.cancel_token.clone();
        tokio::spawn(async move {
            match engine.stream_prompt(prompt).await {
                Ok(mut stream) => loop {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => break,
                        event = stream.next() => {
                            match event {
                                Some(ev) => {result_sender.send(ev).ok();}
                                None => break,
                            }
                        }
                    }
                },
                Err(error) => {
                    result_sender
                        .send(EnginePromptEvent::master_prompt(PromptEvent::Error {
                            message: error.to_string(),
                        }))
                        .expect("Stream channel closed");
                }
            }
        });
    }
}
