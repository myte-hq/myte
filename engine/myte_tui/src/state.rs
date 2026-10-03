use color_eyre::eyre::Result;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc;

use myte_dm::engine::{Engine, EnginePromptEvent};
use tokio::sync::mpsc::UnboundedSender;

use crate::action::UserAction;
use crate::pane::{Pane, Panes};
use crate::persistence::{self, SessionListItem, SessionListItemKind, find_sessions};
use crate::session::SessionState;
use crate::state::loaded::LoadedSession;
use crate::ui::session_picker;
use crate::ui::{checkpoints, save_as};

pub mod loaded;
pub mod streaming;
pub mod user_input;

pub type StreamingPipe = UnboundedSender<EnginePromptEvent>;

pub struct AppState {
    /// Quit flag for exiting the event loop.
    pub quit: bool,
    /// Engine handle for prompting agents.
    pub engine: Arc<Engine>,
    /// Cloneable pipe for sending stream results back to wake the app event loop.
    pub streaming_pipe: StreamingPipe,
    /// Loaded session dir items for the session picker.
    pub session_dir: Vec<SessionListItem>,
    /// Loaded session slot. By default this is an "ephemeral" session that saves to an autosave key.
    /// App supports only a single loaded session at a time and blocks switching while streaming.
    pub loaded: LoadedSession,
    /// Log lines accumulated from tracing output.
    pub log_lines: VecDeque<String>,

    /// App-wide reasoning text toggle. At some point, replace this with a full client config object.
    pub show_reasoning: bool,

    pub panes: Panes,
    pub popup: Option<Popup>,
}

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
            loaded: LoadedSession::ephemeral(streaming_pipe.clone()),
            log_lines: VecDeque::new(),

            show_reasoning: false,

            panes: Panes::new(),
            popup: None,
            streaming_pipe,
        })
    }

    fn autosave_session(&self) {
        if self.loaded.session.is_empty() {
            return;
        }
        if let Err(err) = persistence::save_session(&self.loaded.session, &self.loaded.save_as()) {
            tracing::warn!("cannot save {}: {err}", self.loaded.save_as());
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
                        save_as::Effect::Submit(new_key) => {
                            let LoadedSession {
                                key: loaded_key,
                                session,
                                ..
                            } = &mut self.loaded;
                            self.popup = None;
                            // Save-as copies: the new key becomes current,
                            // the old file stays on disk as an archive.
                            if let Err(err) = persistence::save_session(session, &new_key) {
                                tracing::warn!("cannot save {new_key}: {err}");
                            }
                            *loaded_key = Some(new_key.clone());
                            if !self.session_dir.iter().any(|item| item.key == *new_key) {
                                self.session_dir.push(SessionListItem {
                                    key: new_key.to_string(),
                                    kind: SessionListItemKind::Valid {
                                        title: session.active_campaign().title.to_string(),
                                    },
                                });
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
                    self.popup = Some(Popup::SaveAs(save_as::SaveAs::new(&self.loaded.save_as())))
                }
            },
        }
    }

    pub fn on_cancel(&mut self) {
        self.loaded.streaming.reset();
    }

    pub fn on_submit(&mut self) {
        match self.panes.focused_pane() {
            Pane::SessionPicker => self.on_pick_session(),
            Pane::Hub => self.on_pick_checkpoint(),
            Pane::Chat => self.on_submit_chat(),
            _ => {}
        }
    }

    fn on_pick_session(&mut self) {
        let input = &self.panes.focused_state_mut().input;
        let effect = session_picker::submit(&self.session_dir, input);
        let key = match &effect {
            Some(session_picker::Effect::Load(key)) | Some(session_picker::Effect::Create(key)) => {
                key.clone()
            }
            Some(session_picker::Effect::Continue) => {
                self.panes.replace_focused(Pane::Hub);
                return;
            }
            None => return,
        };

        if self.loaded.key.as_ref() != Some(&key) {
            if self.loaded.streaming.is_streaming() {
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
                _ => SessionState::new(Box::default()),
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

            self.loaded = LoadedSession::new(key.clone(), session, self.streaming_pipe.clone());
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
        let LoadedSession {
            session, streaming, ..
        } = &mut self.loaded;
        let Some(checkpoint_id) = checkpoints::selected_checkpoint(session, selection) else {
            return;
        };
        // Streaming writes into the cursor checkpoint, so rewinding
        // mid-stream would reroute engine output into the wrong tree node.
        // Entering the cursor checkpoint itself moves nothing: safe.
        if streaming.is_streaming() && checkpoint_id != session.cursor {
            return;
        }
        // Chat renders the cursor checkpoint: moving the cursor is the rewind.
        session.cursor = checkpoint_id;
        self.panes.replace_focused(Pane::Chat);
    }

    fn on_submit_chat(&mut self) {
        let input_text = self.panes.focused_state_mut().input.text.trim().to_string();

        if self.loaded.submit_input_text(input_text, &self.engine) {
            self.panes.focused_state_mut().input.clear();
        }
    }

    pub fn on_stream_event(&mut self, ev: EnginePromptEvent) {
        self.loaded
            .streaming
            .on_stream_event(ev, &mut self.loaded.session)
    }
}
