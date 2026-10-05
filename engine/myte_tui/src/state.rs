use color_eyre::eyre::Result;
use myte_dm::prompt::{PromptInput, PromptMode};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc;

use myte_dm::engine::{Engine, EnginePromptEvent};
use tokio::sync::mpsc::UnboundedSender;

use crate::action::{Action, Global};
use crate::pane::{Pane, PaneState};
use crate::persistence::{self, SessionKind, SessionListItem, SessionListItemKind};
use crate::session::{CheckpointId, GameMode, Session, SessionKey};
use crate::state::streaming::Streaming;
use crate::ui::save_as;

pub mod streaming;

pub type EventPipe = UnboundedSender<EnginePromptEvent>;

/// Full live application state bundle.
pub struct AppState {
    pub engine: Arc<Engine>,
    pub pane: PaneState,
    pub popup: Option<Popup>,
    pub quit: bool,
    pub data: AppData,
}

/// Subset of app state that can be shared with ui components.
pub struct AppData {
    pub session_dir: Vec<SessionListItem>,
    pub session_key: Option<SessionKey>,
    pub session: Session,
    pub streaming: Streaming,
    pub log_lines: VecDeque<String>,
    pub show_tool_calls: bool,
    pub show_reasoning: bool,
    pub show_console: bool,
}

/// Elm-inspired app effects created by UI components in response to user actions.
/// This allows components to run code that affect other parts of app state, without closures or pointer aliasing.
pub enum AppEffect {
    Quit,
    SendMessage(String),
    Show(Pane),
    OpenPopup(Popup),
    ClosePopup,
    LoadSession(SessionKey),
    CreateSession(SessionKey),
    SaveSessionAs(SessionKey),
    ContinueActiveSession,
    RewindTo(CheckpointId),
    StopStreaming,
}

impl AppEffect {
    pub fn apply(self, state: &mut AppState) {
        match self {
            AppEffect::Quit => state.quit = true,
            AppEffect::SendMessage(text) => {
                if state.data.submit_input_text(text, &state.engine) {
                    state.pane.clear_chat_input();
                }
            }
            AppEffect::Show(pane) => state.pane.show(pane),
            AppEffect::OpenPopup(popup) => state.popup = Some(popup),
            AppEffect::ClosePopup => state.popup = None,
            AppEffect::LoadSession(_) => todo!(),
            AppEffect::CreateSession(_) => todo!(),
            AppEffect::SaveSessionAs(new_key) => {
                state.popup = None; // NOTE: side effect; close assumed save-as popup.

                // Save-as copies: the new key becomes current,
                // the old file stays on disk as an archive.
                if let Err(err) = persistence::save_session(&state.data.session, &new_key) {
                    tracing::warn!("cannot save {new_key}: {err}");
                }
                state.data.session_key = Some(new_key.clone());
                if !state
                    .data
                    .session_dir
                    .iter()
                    .any(|item| item.key == *new_key)
                {
                    state.data.session_dir.push(SessionListItem {
                        key: new_key.to_string(),
                        kind: SessionListItemKind::Valid {
                            title: state.data.session.active_campaign().title.to_string(),
                            kind: SessionKind::default(),
                        },
                    });
                }
            }
            AppEffect::ContinueActiveSession => todo!(),
            AppEffect::RewindTo(_) => todo!(),
            AppEffect::StopStreaming => todo!(),
        }
    }
}

/// Max retained trace lines. Diagnostics must not grow memory without bound.
const LOG_LINE_CAP: usize = 5_000;

pub enum Popup {
    SaveAs(save_as::SaveAs),
}

impl AppState {
    pub fn new(engine: Engine, ev_pipe: EventPipe) -> Result<Self> {
        Ok(AppState {
            engine: Arc::new(engine),
            pane: PaneState::new(Pane::Chat), // Start directly in chat
            popup: None,
            quit: false,
            data: AppData {
                session_dir: persistence::find_sessions()?,
                session_key: None,
                session: persistence::load_anon_session(),
                streaming: Streaming::new(ev_pipe),
                log_lines: VecDeque::new(),
                show_tool_calls: true,
                show_reasoning: false,
                show_console: false,
            },
        })
    }

    pub fn on_action(&mut self, action: Action) {
        match action {
            Action::Global(action) => self.on_global_action(action),
            _ => {
                let effect = match &mut self.popup {
                    Some(Popup::SaveAs(popup)) => popup.on_action(action),
                    None => self.pane.on_action(action),
                };

                if let Some(effect) = effect {
                    effect.apply(self);
                }
            }
        }
    }

    pub fn on_global_action(&mut self, action: Global) {
        match action {
            Global::ShowReasoning => self.data.show_reasoning = !self.data.show_reasoning,
            Global::ConsoleLog => self.data.show_console = !self.data.show_console,
            Global::SaveAs => self.on_save_as(),
            Global::Close => self.on_close(),
            Global::Cancel => self.on_cancel(),
        }
    }

    fn on_save_as(&mut self) {
        self.popup = Some(Popup::SaveAs(save_as::SaveAs::new(self.data.save_as())))
    }

    fn on_close(&mut self) {
        self.data.autosave_session();
        if self.popup.is_some() {
            self.popup = None;
        } else {
            match self.pane.zoom_out() {
                Some(new_pane) => self.pane.show(new_pane),
                None => self.quit = true,
            }
        }
    }

    fn on_cancel(&mut self) {
        self.data.streaming.reset();
    }

    // fn on_pick_session(&mut self) {
    //     let input = &self.pane.focused_state_mut().input;
    //     let effect = session_picker::submit(&self.session_dir, input);
    //     let key = match &effect {
    //         Some(session_picker::Effect::Load(key)) | Some(session_picker::Effect::Create(key)) => {
    //             key.clone()
    //         }
    //         Some(session_picker::Effect::Continue) => {
    //             self.pane.focus_pane(Pane::SessionHub, focus);
    //             return;
    //         }
    //         None => return,
    //     };
    //
    //     if self.loaded.key.as_ref() != Some(&key) {
    //         if self.loaded.streaming.is_streaming() {
    //             tracing::warn!("cannot switch sessions while streaming");
    //             return;
    //         }
    //         // Switching sessions evicts the old one from memory. Persist it
    //         // first so a later pick loads fresh state.
    //         self.autosave_session();
    //
    //         let session = match effect {
    //             Some(session_picker::Effect::Load(_)) => match persistence::load_session(&key) {
    //                 Ok(session) => session,
    //                 Err(err) => {
    //                     tracing::warn!("cannot load {key}: {err}");
    //                     return;
    //                 }
    //             },
    //             // submit only yields Create for keys absent from session_dir,
    //             // so this is a genuinely new session.
    //             _ => Session::new(Box::default()),
    //         };
    //
    //         // The picker renders session_dir only: register new sessions
    //         // there, or they vanish from the list.
    //         if !self.session_dir.iter().any(|item| item.key == key) {
    //             self.session_dir.push(SessionListItem {
    //                 key: key.clone(),
    //                 kind: SessionListItemKind::Valid {
    //                     title: session.active_campaign().title.to_string(),
    //                 },
    //             });
    //         }
    //
    //         self.loaded = LoadedSession::new(key.clone(), session, self.streaming_pipe.clone());
    //     }
    //
    //     self.pane.focus_pane(Pane::Chat, focus);
    // }
    //
    // /// Rewind to the selected checkpoint and swap the tree pane for its
    // /// chat history.
    // fn on_pick_checkpoint(&mut self, focus: FocusMode) {
    //     if self.pane.focused_pane() != &Pane::SessionHub {
    //         return;
    //     }
    //
    //     let selection = &mut self.pane.focused_state_mut().selection;
    //     let LoadedSession {
    //         session, streaming, ..
    //     } = &mut self.loaded;
    //
    //     let Some(checkpoint_id) = checkpoints::selected_checkpoint(session, selection) else {
    //         return;
    //     };
    //
    //     // Streaming writes into the cursor checkpoint, so rewinding
    //     // mid-stream would reroute engine output into the wrong tree node.
    //     // Entering the cursor checkpoint itself moves nothing: safe.
    //     if streaming.is_streaming() && checkpoint_id != session.cursor {
    //         return;
    //     }
    //
    //     // Chat renders the cursor checkpoint: moving the cursor is the rewind.
    //     session.cursor = checkpoint_id;
    //     self.pane.focus_pane(Pane::Chat, focus);
    // }
    //
    // fn on_submit_chat(&mut self) {
    //     let input_text = self.pane.focused_state_mut().input.text.trim().to_string();
    //
    //     if self.loaded.submit_input_text(input_text, &self.engine) {
    //         self.pane.focused_state_mut().input.clear();
    //     }
    // }
}

impl AppData {
    /// Submit some input text for streaming via `engine`. Uses app data to fill out a [`PromptInput`].
    /// Returns `true` if input was accepted and the engine has initiated a prompt.
    pub fn submit_input_text(&mut self, input_text: String, engine: &Arc<Engine>) -> bool {
        if self.streaming.is_streaming() || input_text.is_empty() {
            return false;
        }

        let prompt = PromptInput::new(
            match self.session.active_checkpoint().mode {
                GameMode::Edit => PromptMode::Edit {
                    message: input_text.clone(),
                },
            },
            self.session.active_chat(None).to_vec(),
            self.session.active_campaign().clone(),
        );
        self.streaming.begin_streaming(prompt, engine.clone());
        true
    }

    /// Returns the key this session will autosave as.
    pub fn save_as(&self) -> &str {
        self.session_key.as_deref().unwrap_or(persistence::ANON_KEY)
    }

    fn autosave_session(&self) {
        if self.session.is_empty() {
            return;
        }
        if let Err(err) = persistence::save_session(&self.session, self.save_as()) {
            tracing::warn!("cannot save {}: {err}", self.save_as());
        }
    }

    /// Pull pending trace lines into `log_lines`.
    pub fn drain_logs(&mut self, log_rx: &mpsc::Receiver<String>) {
        let lines: Vec<String> = log_rx
            .try_iter()
            .flat_map(|chunk| chunk.lines().map(str::to_owned).collect::<Vec<_>>())
            .collect();
        self.log_lines.extend(lines);
        let overflow = self.log_lines.len().saturating_sub(LOG_LINE_CAP);
        self.log_lines.drain(..overflow);
    }

    pub fn on_stream_event(&mut self, ev: EnginePromptEvent) {
        let is_end = matches!(ev, EnginePromptEvent::End { .. });
        self.streaming.on_stream_event(ev, &mut self.session);
        if is_end {
            // Autosave once *after* every End event folded into the session,
            // ensures a finished prompt is never accidentally forgotten
            self.autosave_session();
        }
    }
}
