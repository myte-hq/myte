use color_eyre::eyre::Result;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc;

use futures::StreamExt;
use myte_dm::engine::{Engine, EnginePromptEvent};
use myte_dm::message::{Message, UserContent};
use myte_dm::prompt::{PromptEvent, PromptInput, PromptMode};
use tokio::sync::mpsc::UnboundedSender;

use crate::action::UserAction;
use crate::pane::{Pane, Panes};
use crate::persistence::{self, SessionListItem, SessionListItemKind, find_sessions};
use crate::session::{GameMode, Session};
use crate::state::streaming::{StreamingState, StreamingStatus};
use crate::ui::hub;
use crate::ui::save_as;
use crate::ui::session_picker;

pub mod streaming;
pub mod user_input;

pub type StreamingPipe = UnboundedSender<EnginePromptEvent>;

pub struct AppState {
    // Model
    pub quit: bool,
    pub engine: Arc<Engine>,
    pub streaming_pipe: StreamingPipe,
    pub session_dir: Vec<SessionListItem>,
    pub session: Option<LiveSession>,
    pub log_lines: VecDeque<String>,

    // Configuration
    pub show_reasoning: bool,

    // Presentation
    pub panes: Panes,
    pub popup: Option<Popup>,
}

pub type LiveSession = (Session, StreamingState);

/// Max retained trace lines. Diagnostics must not grow memory without bound.
const LOG_LINE_CAP: usize = 5_000;

pub enum Popup {
    SaveAs(save_as::SaveAs),
}

impl AppState {
    pub fn new(engine: Engine, streaming_pipe: StreamingPipe) -> Result<Self> {
        Ok(AppState {
            quit: false,
            engine: Arc::new(engine),
            session_dir: find_sessions()?,
            session: None,
            log_lines: VecDeque::new(),

            show_reasoning: false,

            panes: Panes::new(),
            popup: None,
            streaming_pipe,
        })
    }

    /// Persist the live session. Errors are logged, not raised: a
    /// failed save must not block navigation or quit.
    fn autosave_session(&self) {
        if let Some((session, streaming)) = &self.session
            && let Err(err) = persistence::save_session(session, &streaming.session_key)
        {
            tracing::warn!("cannot save {}: {err}", streaming.session_key);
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
            Some(Popup::SaveAs(popup)) => {
                if let Some(effect) = popup.on_user_action(action) {
                    match effect {
                        save_as::Effect::Close => {
                            self.popup = None;
                        }
                        save_as::Effect::Submit(key) => {
                            self.popup = None;
                            // Save-as copies: the new key becomes current,
                            // the old file stays on disk as an archive.
                            if let Some((session, streaming)) = &mut self.session {
                                streaming.session_key = key.clone();
                                if let Err(err) = persistence::save_session(session, &key) {
                                    tracing::warn!("cannot save {key}: {err}");
                                }
                                if !self.session_dir.iter().any(|item| item.key == key) {
                                    self.session_dir.push(SessionListItem {
                                        key,
                                        kind: SessionListItemKind::Valid {
                                            title: session.active_campaign().title.to_string(),
                                        },
                                    });
                                }
                            }
                        }
                    }
                }
            }
            None => match action {
                UserAction::Down => self.panes.focused_state_mut().select_next(),
                UserAction::Up => self.panes.focused_state_mut().select_prev(),
                UserAction::Left => self.panes.focused_state_mut().select_left(),
                UserAction::Right => self.panes.focused_state_mut().select_right(),

                UserAction::Next => self.panes.focus_next(),
                UserAction::Prev => self.panes.focus_prev(),

                UserAction::Close => {
                    // Every ESC is a safe point: persist the live session
                    // before the pane tree changes or the app quits.
                    self.autosave_session();
                    if let Some(new_pane) = self.panes.focused_pane().zoom_out() {
                        self.panes.replace_focused(new_pane);
                    } else if self.panes.close_focused().is_none() {
                        self.quit = true
                    }
                }

                UserAction::Submit => match self.panes.focused_pane() {
                    Pane::SessionPicker => self.on_pick_session(),
                    Pane::Hub => self.on_pick_checkpoint(),
                    _ => self.on_submit(),
                },
                UserAction::Open => match self.panes.focused_pane() {
                    _ => {}
                },
                // Spawn inserts at the focused index, so the console log
                // lands focused. A second press is a no-op (single pane).
                UserAction::ConsoleLog => {
                    self.panes.spawn(Pane::ConsoleLog);
                }
                UserAction::Cancel => match self.panes.focused_pane() {
                    _ => self.on_cancel(),
                },

                UserAction::Input(char) => self.panes.focused_state_mut().input.push_symbol(char),
                UserAction::EraseSymbol => self.panes.focused_state_mut().input.erase_symbol(),
                UserAction::EraseWord => self.panes.focused_state_mut().input.erase_word(),
                UserAction::Clear => self.panes.focused_state_mut().input.clear(),
                UserAction::Copy => self.panes.focused_state_mut().input.copy(),
                UserAction::Paste(value) => self.panes.focused_state_mut().input.paste(value),

                UserAction::PageUp => self.panes.focused_state_mut().scroll.page_up(),
                UserAction::PageDown => self.panes.focused_state_mut().scroll.page_down(),
                UserAction::JumpUp => self.panes.focused_state_mut().scroll.jump_up(),
                UserAction::JumpDown => self.panes.focused_state_mut().scroll.jump_down(),
                UserAction::LineUp => self.panes.focused_state_mut().scroll.line_up(),
                UserAction::LineDown => self.panes.focused_state_mut().scroll.line_down(),
                UserAction::ScrollUp => self.panes.focused_state_mut().scroll.scroll_up(),
                UserAction::ScrollDown => self.panes.focused_state_mut().scroll.scroll_down(),
                UserAction::Top => self.panes.focused_state_mut().scroll.top(),
                UserAction::Bottom => self.panes.focused_state_mut().scroll.bottom(),
                UserAction::ShowReasoning => self.show_reasoning = !self.show_reasoning,
                UserAction::SaveAs => {
                    if let Some((_, streaming)) = &self.session {
                        self.popup =
                            Some(Popup::SaveAs(save_as::SaveAs::new(&streaming.session_key)))
                    }
                }
            },
        }
    }

    fn on_pick_session(&mut self) {
        let input = &self.panes.focused_state_mut().input;
        let effect = session_picker::submit(&self.session_dir, input);
        let key = match &effect {
            Some(session_picker::Effect::Load(key)) | Some(session_picker::Effect::Create(key)) => {
                key.clone()
            }
            None => return,
        };

        // The live session is the source of truth for its key: re-picking
        // the same key resumes it instead of reloading staler disk state.
        let current_key = self.session.as_ref().map(|(_, s)| s.session_key.as_str());
        if current_key != Some(key.as_str()) {
            // Stream events land in the single session slot. Switching
            // mid-stream would route the old stream into the new session,
            // so the picker refuses to switch until the stream ends.
            // Same-key picks resume and stay allowed.
            if self.session.as_ref().is_some_and(|(_, s)| s.is_streaming()) {
                tracing::warn!("cannot switch sessions while streaming");
                return;
            }
            // Switching sessions evicts the old one from memory. Persist it
            // first so a later pick loads fresh state.
            self.autosave_session();

            let session = match effect {
                Some(session_picker::Effect::Load(_)) => match persistence::load_session(&key) {
                    Ok(session) => session,
                    Err(err) => {
                        tracing::warn!("cannot load {key}: {err}");
                        return;
                    }
                },
                // submit only yields Create for keys absent from session_dir,
                // so this is a genuinely new session.
                _ => Session::new(Box::default()),
            };

            // The picker renders session_dir only: register new sessions
            // there, or they vanish from the list.
            if !self.session_dir.iter().any(|item| item.key == key) {
                self.session_dir.push(SessionListItem {
                    key: key.clone(),
                    kind: SessionListItemKind::Valid {
                        title: session.active_campaign().title.to_string(),
                    },
                });
            }

            self.session = Some((
                session,
                StreamingState::new(key.clone(), self.streaming_pipe.clone()),
            ));
        }

        self.panes.replace_focused(Pane::Hub);
    }

    /// Rewind to the selected checkpoint and swap the tree pane for its
    /// chat history.
    fn on_pick_checkpoint(&mut self) {
        if self.panes.focused_pane() != &Pane::Hub {
            return;
        }
        let selection = self.panes.focused_state().selection;
        let Some((session, streaming)) = &mut self.session else {
            return;
        };
        let Some(checkpoint_id) = hub::selected_checkpoint(session, selection) else {
            return;
        };
        // Streaming writes into the cursor checkpoint, so rewinding
        // mid-stream would reroute engine output into the wrong tree node.
        // Entering the cursor checkpoint itself moves nothing: safe.
        if streaming.is_streaming() && checkpoint_id != session.checkpoint_cursor {
            return;
        }
        // Chat renders the cursor checkpoint: moving the cursor is the rewind.
        session.checkpoint_cursor = checkpoint_id;
        self.panes.replace_focused(Pane::Chat);
    }

    pub fn on_cancel(&mut self) {
        if let Some((_, streaming)) = &mut self.session {
            streaming.reset();
        }
    }

    pub fn on_submit(&mut self) {
        let Some((session, streaming)) = &mut self.session else {
            return;
        };

        let input_text = self.panes.focused_state_mut().input.text.trim().to_string();

        if streaming.is_streaming() || input_text.is_empty() {
            return;
        }

        self.panes.focused_state_mut().input.clear();

        let prompt = PromptInput::new(
            match session.active_checkpoint().mode {
                GameMode::Edit => PromptMode::Edit {
                    message: input_text.clone(),
                },
            },
            session.active_chat(None).to_vec(),
            session.active_campaign().clone(),
        );
        self.begin_streaming(prompt);
    }

    pub fn begin_streaming(&mut self, prompt: PromptInput) {
        let Some((_, streaming)) = &mut self.session else {
            return;
        };

        let input_text = prompt.mode.as_input_text();
        let result_sender = streaming.pipe.clone();

        streaming.reset();
        streaming.messages.insert(
            None,
            vec![Message::User {
                content: vec![UserContent::Text { text: input_text }],
            }],
        );
        streaming.status = StreamingStatus::Waiting;

        // Streaming runs as a detached async task and reports back to the app via a channel.
        let engine = self.engine.clone();
        let cancel = streaming.cancel_token.clone();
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

    pub fn on_stream_event(&mut self, ev: EnginePromptEvent) {
        if let Some((session, streaming)) = &mut self.session {
            streaming.on_stream_event(ev, session)
        }
    }
}
