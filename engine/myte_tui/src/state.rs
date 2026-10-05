use color_eyre::eyre::Result;
use myte_core::campaign::NONE;
use myte_dm::prompt::{PromptInput, PromptMode};
use std::sync::Arc;
use std::sync::mpsc;

use myte_dm::engine::{Engine, EnginePromptEvent};
use tokio::sync::mpsc::UnboundedSender;

use crate::action::{Action, Global};
use crate::pane::{Pane, PaneState};
use crate::persistence::{self, ANON_KEY, SessionKind, SessionListItem, SessionListItemKind};
use crate::session::{CheckpointId, GameMode, Session, SessionKey};
use crate::state::streaming::Streaming;
use crate::ui::console_log::ConsoleState;
use crate::ui::save_as;

/// User input state
pub mod input;
/// Text scrolling state
pub mod scroll;
/// UI element selection
pub mod select;
/// LLM output streaming
pub mod streaming;

pub use input::TextInputState;
pub use scroll::ScrollState;
pub use select::SelectionState;

pub type EventPipe = UnboundedSender<EnginePromptEvent>;

/// Full live application state bundle.
pub struct AppState {
    pub engine: Arc<Engine>,
    pub pane: PaneState,
    pub popup: Option<Popup>,
    pub console: ConsoleState,
    pub quit: bool,
    pub data: AppData,
}

/// Subset of app state that can be shared with ui components.
pub struct AppData {
    pub session_dir: Vec<SessionListItem>,
    pub session_key: Option<SessionKey>,
    pub session: Session,
    pub streaming: Streaming,
    pub show_tool_calls: bool,
    pub show_reasoning: bool,
    pub show_console: bool,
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
            console: ConsoleState::new(),
            quit: false,
            data: AppData {
                session_dir: persistence::find_sessions()?,
                session_key: None,
                session: persistence::load_anon_session(),
                streaming: Streaming::new(ev_pipe),
                show_tool_calls: true,
                show_reasoning: false,
                show_console: false,
            },
        })
    }

    pub fn on_action(&mut self, action: Action) {
        match action {
            Action::Global(action) => handle_global_action(self, action),
            _ => {
                let effect = match &mut self.popup {
                    Some(Popup::SaveAs(popup)) => popup.on_action(action),
                    None if self.data.show_console => self.console.on_action(action, &self.data),
                    None => self.pane.on_action(action, &self.data),
                };

                if let Some(effect) = effect {
                    effect.apply(self);
                }
            }
        }
    }

    /// Pull pending trace lines into `log_lines`.
    pub fn drain_logs(&mut self, log_rx: &mpsc::Receiver<String>) {
        let lines: Vec<String> = log_rx
            .try_iter()
            .flat_map(|chunk| chunk.lines().map(str::to_owned).collect::<Vec<_>>())
            .collect();
        self.console.log_lines.extend(lines);
        let overflow = self.console.log_lines.len().saturating_sub(LOG_LINE_CAP);
        self.console.log_lines.drain(..overflow);
    }
}

impl AppData {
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

/// Elm-inspired app effects created by UI components in response to user actions.
/// This allows components to run code that affect other parts of app state, without closures or pointer aliasing.
pub enum Effect {
    Quit,
    SendMessage(String),
    Show(Pane),
    OpenPopup(Popup),
    ClosePopup,
    EnterSession(SessionKey),
    SaveSessionAs(SessionKey),
    ContinueActiveSession,
    RewindTo(CheckpointId),
    StopStreaming,
}

impl Effect {
    pub fn apply(self, state: &mut AppState) {
        match self {
            Effect::Quit => state.quit = true,
            Effect::StopStreaming => state.data.streaming.reset(),
            Effect::SendMessage(text) => submit_input_text(state, text),
            Effect::Show(pane) => init_and_show(state, pane),
            Effect::OpenPopup(popup) => state.popup = Some(popup),
            Effect::ClosePopup => state.popup = None,
            Effect::EnterSession(key) => enter_session(state, key),
            Effect::ContinueActiveSession => state.pane.show(Pane::Chat),
            Effect::SaveSessionAs(new_key) => save_session_as(state, new_key),
            Effect::RewindTo(_) => todo!(),
        }
    }
}

fn init_and_show(state: &mut AppState, pane: Pane) {
    if pane == Pane::SessionSelect {
        let reloaded = persistence::find_sessions();
        match reloaded {
            Ok(dir) => {
                state.data.session_dir = dir;
            }
            Err(err) => {
                tracing::error!("{err}");
            }
        }
    }
    state.pane.show(pane);
}

fn save_session_as(state: &mut AppState, new_key: SessionKey) {
    state.popup = None; // NOTE: side effect; close assumes a save-as popup.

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

fn handle_global_action(state: &mut AppState, action: Global) {
    match action {
        Global::ShowReasoning => state.data.show_reasoning = !state.data.show_reasoning,
        Global::ConsoleLog => state.data.show_console = !state.data.show_console,
        Global::SaveAs => open_save_as(state),
        Global::Close => context_aware_close(state),
        Global::Cancel => cancel_streaming(state),
    }
}

fn open_save_as(state: &mut AppState) {
    state.popup = Some(Popup::SaveAs(save_as::SaveAs::new(state.data.save_as())))
}

fn context_aware_close(state: &mut AppState) {
    state.data.autosave_session();
    if state.popup.is_some() {
        state.popup = None;
    } else if state.data.show_console {
        // Console takes focus from pane; must close first
        state.data.show_console = false;
    } else {
        match state.pane.zoom_out() {
            Some(new_pane) => state.pane.show(new_pane),
            None => state.quit = true,
        }
    }
}

fn cancel_streaming(state: &mut AppState) {
    state.data.streaming.reset();
}

/// Submit some input text for streaming via `engine`. Uses app data to fill out a [`PromptInput`].
/// Returns `true` if input was accepted and the engine has initiated a prompt.
fn submit_input_text(state: &mut AppState, input_text: String) {
    if state.data.streaming.is_streaming() || input_text.is_empty() {
        return;
    }

    let prompt = PromptInput::new(
        match state.data.session.active_checkpoint().mode {
            GameMode::Edit => PromptMode::Edit {
                message: input_text.clone(),
            },
        },
        state.data.session.active_chat(None).to_vec(),
        state.data.session.active_campaign().clone(),
    );
    state
        .data
        .streaming
        .begin_streaming(prompt, state.engine.clone());
    state.pane.clear_chat_input();
}

fn enter_session(state: &mut AppState, key: SessionKey) {
    if state.data.session_key.as_ref().is_some_and(|sk| sk == &key) {
        state.pane.show(Pane::Chat);
        return;
    }

    if state.data.streaming.is_streaming() {
        tracing::warn!("cannot switch sessions while streaming");
        return;
    }
    state.data.autosave_session();

    let is_anon = key == ANON_KEY;

    // Use session_dir as a source of truth for whether to load or create fresh.
    let session = if state.data.session_dir.iter().any(|item| item.key == key) {
        match persistence::load_session(&key) {
            Ok(session) => session,
            Err(err) => {
                tracing::warn!("cannot load {key}: {err}");
                return;
            }
        }
    } else {
        state.data.session_dir.push(SessionListItem {
            key: key.clone(),
            kind: SessionListItemKind::Valid {
                title: NONE.to_string(),
                kind: if is_anon {
                    SessionKind::Anon
                } else {
                    SessionKind::Standard
                },
            },
        });
        Session::new(Box::default())
    };

    state.data.session_key = if is_anon { None } else { Some(key) };
    state.data.session = session;
    state.pane.show(Pane::Chat);
    tracing::info!(
        "Session entered: {}",
        state
            .data
            .session_key
            .as_ref()
            .map_or("<anonymous session>", |v| v)
    );
}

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
