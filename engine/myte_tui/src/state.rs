use std::sync::Arc;
use std::sync::mpsc;

use color_eyre::eyre::Result;
use myte_dm::event::StreamEvent;
use myte_dm::harness::Harness;
use myte_dm::prompt::PromptInput;
use myte_dm::provider::{ProviderChoice, auth};
use myte_dm::session::{Awaiting, GameMode, Reply};
use tokio::sync::mpsc::UnboundedSender;

use crate::action::{Action, Global};
use crate::components::console::ConsoleState;
use crate::components::help::Help;
use crate::components::new_checkpoint::NewCheckpoint;
use crate::components::save_as::SaveAs;
use crate::components::settings::SettingsMenu;
use crate::config::{self, ClientConfig};
use crate::log::LogEntry;
use crate::pane::{Pane, PaneState};
use crate::persistence::{self, ANON_KEY, SessionKind, SessionListItem, SessionListItemKind};
use crate::session::{CheckpointId, Session, SessionKey};
use crate::state::streaming::{MAX_RECOVERIES, Streaming, TaggedStreamEvent, empty_prompt_output};
use crate::tasks::{self, AbortOnDrop, TaskEvent};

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

pub type EventPipe = UnboundedSender<TaggedStreamEvent>;
pub type TaskPipe = UnboundedSender<TaskEvent>;

/// Full live application state bundle.
pub struct AppState {
    pub harness: Arc<Harness>,
    pub pane: PaneState,
    pub popup: Option<Popup>,
    pub console: ConsoleState,
    pub quit: bool,
    pub data: AppData,
    /// Saved provider settings; the active provider is the one the harness runs on.
    pub settings: ClientConfig,
    task_pipe: TaskPipe,
    /// Keeps the OAuth session token of the harness fresh. Dropping it stops the refresh.
    oauth_session: Option<AbortOnDrop>,
}

/// Subset of app state that is often given as argument in component methods as a mutable borrow.
pub struct AppData {
    pub session_dir: Vec<SessionListItem>,
    pub session_key: Option<SessionKey>,
    pub session: Session,
    pub streaming: Streaming,
    /// Provider the harness runs on; picks the token usage display formula.
    pub provider: ProviderChoice,
    pub show_tool_calls: bool,
    pub show_reasoning: bool,
    pub show_console: bool,
    /// Why the OAuth session could not refresh, until it recovers.
    pub auth_error: Option<String>,
}

pub enum Popup {
    SaveAs(SaveAs),
    NewCheckpoint(NewCheckpoint),
    Help(Help),
    Config(Box<SettingsMenu>),
}

impl AppState {
    pub fn new(
        harness: Harness,
        ev_pipe: EventPipe,
        task_pipe: TaskPipe,
        settings: ClientConfig,
    ) -> Result<Self> {
        let provider = harness.provider_choice().clone();
        Ok(AppState {
            harness: Arc::new(harness),
            pane: PaneState::new(Pane::SessionHub),
            popup: None,
            console: ConsoleState::new(),
            quit: false,
            data: AppData {
                session_dir: persistence::find_sessions()?,
                session_key: None,
                session: persistence::load_anon_session(),
                streaming: Streaming::new(ev_pipe),
                provider,
                show_tool_calls: false,
                show_reasoning: false,
                show_console: false,
                auth_error: None,
            },
            settings,
            task_pipe,
            oauth_session: None,
        })
    }

    /// Open the provider settings popup, with an optional message at the bottom.
    pub fn open_config(&mut self, notice: Option<String>) {
        self.popup = Some(Popup::Config(Box::new(SettingsMenu::new(
            self.settings.clone(),
            self.task_pipe.clone(),
            notice,
        ))));
    }

    /// Start the task that keeps the OAuth session token of the harness fresh.
    /// Does nothing when the active provider has no stored login.
    pub fn restart_oauth_session(&mut self) {
        self.oauth_session = None;
        let choice = self.settings.active.clone();
        let Some(root) = config::oauth_root() else {
            return;
        };
        if !choice.can_sign_in() || !auth::has_login(&choice, &root) {
            return;
        }
        let base_url = self.settings.profile(&choice).base_url.trim().to_string();
        self.oauth_session = Some(tasks::spawn_session(
            choice,
            root,
            self.harness.credentials(),
            base_url,
            self.task_pipe.clone(),
        ));
    }

    pub fn on_task_event(&mut self, event: TaskEvent) {
        match event {
            TaskEvent::SessionReady => {
                tracing::info!("{} session ready", self.data.provider.label());
                self.data.auth_error = None;
            }
            TaskEvent::SessionFailed(message) => {
                tracing::warn!("{} session failed: {message}", self.data.provider.label());
                self.data.auth_error = Some(message);
            }
            other => {
                if let Some(Popup::Config(popup)) = &mut self.popup {
                    popup.on_task_event(other);
                }
            }
        }
    }

    pub fn on_action(&mut self, action: Action) {
        match action {
            Action::Global(action) => handle_global_action(self, action),
            _ => {
                let effect = match &mut self.popup {
                    Some(Popup::SaveAs(popup)) => popup.on_action(action),
                    Some(Popup::NewCheckpoint(popup)) => popup.on_action(action),
                    Some(Popup::Help(popup)) => popup.on_action(action),
                    Some(Popup::Config(popup)) => popup.on_action(action),
                    None if self.data.show_console => self.console.on_action(action, &self.data),
                    None => self.pane.on_action(action, &self.data),
                };

                if let Some(effect) = effect {
                    effect.apply(self);
                }
            }
        }
    }

    /// Fold a stream event into the session. When the event ends the round,
    /// a recovery round may start at once.
    pub fn on_stream_event(&mut self, ev: TaggedStreamEvent) {
        if self.data.on_stream_event(ev) {
            after_round(self);
        }
    }

    /// Pull pending trace records into the console log.
    pub fn drain_logs(&mut self, log_rx: &mpsc::Receiver<LogEntry>) {
        self.console.push(log_rx.try_iter());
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

    /// Fold a stream event into the session. Returns true when the event
    /// ended the round in flight and committed it.
    pub fn on_stream_event(&mut self, ev: TaggedStreamEvent) -> bool {
        // Autosave after every round-terminal event folded into the session;
        // a failed round commits its salvage, so it must persist too.
        let is_end = matches!(
            ev.event,
            StreamEvent::End { .. } | StreamEvent::Failed { .. }
        );
        let was_streaming = self.streaming.is_streaming();
        self.streaming.on_stream_event(ev, &mut self.session);
        if is_end {
            // Autosave once *after* every End event folded into the session,
            // ensures a finished prompt is never accidentally forgotten
            self.autosave_session();
        }
        is_end && was_streaming && !self.streaming.is_streaming()
    }
}

/// Elm-inspired app effects created by UI components in response to user actions.
/// This allows components to run code that affect other parts of app state, without closures or pointer aliasing.
pub enum Effect {
    Quit,
    /// Start a round that answers the current `Awaiting` of the session.
    SendReply(Reply),
    OpenNewCheckpoint,
    CreateCheckpoint {
        mode: GameMode,
        stamp: Option<String>,
    },
    Show(Pane),
    EnterSession(SessionKey),
    SaveSessionAs(SessionKey),
    ContinueActiveSession,
    RewindTo(CheckpointId),
    ClosePopup,
    /// Save the settings and switch the harness to the active provider in them.
    ApplyConfig(Box<ClientConfig>),
}

impl Effect {
    pub fn apply(self, state: &mut AppState) {
        match self {
            Effect::Quit => save_and_quit(state),
            Effect::SendReply(reply) => submit_reply(state, reply),
            Effect::OpenNewCheckpoint => open_new_checkpoint(state),
            Effect::CreateCheckpoint { mode, stamp } => create_checkpoint(state, mode, stamp),
            Effect::Show(pane) => init_and_show(state, pane),
            Effect::EnterSession(key) => enter_session(state, key),
            Effect::ContinueActiveSession => state.pane.show(Pane::SessionHub),
            Effect::SaveSessionAs(new_key) => save_session_as(state, new_key),
            Effect::RewindTo(_) => todo!(),
            Effect::ClosePopup => state.popup = None,
            Effect::ApplyConfig(settings) => apply_settings(state, *settings),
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
                title: state
                    .data
                    .session
                    .active_campaign()
                    .brief
                    .title
                    .as_ref()
                    .map(|title| title.to_string()),
                kind: SessionKind::default(),
            },
        });
    }
}

fn handle_global_action(state: &mut AppState, action: Global) {
    match action {
        Global::ShowReasoning => state.data.show_reasoning = !state.data.show_reasoning,
        Global::ShowToolCalls => state.data.show_tool_calls = !state.data.show_tool_calls,
        Global::ShowConsole => state.data.show_console = !state.data.show_console,
        Global::ShowHelp => toggle_help(state),
        Global::ShowConfig => toggle_config(state),
        Global::SaveAs => open_save_as(state),
        Global::Close => context_aware_close(state),
        Global::Quit => save_and_quit(state),
        Global::Cancel => cancel_streaming(state),
        Global::Interrupt => interrupt_streaming(state),
        Global::Undo => undo_node(state),
        Global::Redo => redo_node(state),
    }
}

fn toggle_help(state: &mut AppState) {
    if state.popup.is_some() {
        if matches!(state.popup, Some(Popup::Help(..))) {
            state.popup = None;
        }
    } else {
        state.popup = Some(Popup::Help(Help::default()));
    }
}

fn toggle_config(state: &mut AppState) {
    match state.popup {
        Some(Popup::Config(..)) => state.popup = None,
        Some(_) => {}
        None => state.open_config(None),
    }
}

/// Switch to the provider in `settings`. A round already in flight keeps the old harness,
/// since it holds its own handle. The next round uses the new one.
fn apply_settings(state: &mut AppState, settings: ClientConfig) {
    let mut harness = match Harness::new(settings.config()) {
        Ok(harness) => harness,
        Err(err) => {
            tracing::error!("cannot start engine: {err}");
            if let Some(Popup::Config(popup)) = &mut state.popup {
                popup.show_error(format!("Cannot start the engine: {err}"));
            }
            return;
        }
    };
    crate::app::load_templates(&mut harness);

    if let Err(err) = settings.save() {
        tracing::warn!("cannot save settings: {err:#}");
    }
    state.data.provider = settings.active.clone();
    state.data.auth_error = None;
    state.harness = Arc::new(harness);
    state.settings = settings;
    state.restart_oauth_session();
    state.popup = None;
    tracing::info!("switched to {}", state.data.provider.label());
}

fn open_new_checkpoint(state: &mut AppState) {
    if state.popup.is_some() {
        return;
    }
    if state.data.streaming.is_streaming() {
        tracing::warn!("cannot create a checkpoint while streaming");
        return;
    }
    state.popup = Some(Popup::NewCheckpoint(NewCheckpoint::new(
        state.data.session.active_game_mode().clone(),
    )));
}

fn create_checkpoint(state: &mut AppState, mode: GameMode, stamp: Option<String>) {
    state.popup = None;
    if state.data.streaming.is_streaming() {
        tracing::warn!("cannot create a checkpoint while streaming");
        return;
    }
    state.data.session.create_checkpoint(mode, stamp);
    state.data.streaming.reset();
    state.data.streaming.recoveries = 0;
    state.pane.clear_chat_input();
    state.data.autosave_session();
}

fn open_save_as(state: &mut AppState) {
    if state.popup.is_some() {
        return;
    }

    state.popup = Some(Popup::SaveAs(SaveAs::new(
        state.data.session_key.as_deref().unwrap_or(""),
    )))
}

fn context_aware_close(state: &mut AppState) {
    if let Some(Popup::Config(popup)) = &mut state.popup
        && popup.on_close()
    {
        return;
    }
    if state.popup.is_some() {
        state.popup = None;
    } else if state.data.show_console {
        // Console takes focus from pane; must close first
        state.data.show_console = false;
    } else {
        match state.pane.zoom_out() {
            Some(new_pane) => init_and_show(state, new_pane),
            None => save_and_quit(state),
        }
    }
}

fn save_and_quit(state: &mut AppState) {
    state.data.autosave_session();
    state.quit = true;
}

/// True cancel: forget the in-flight round entirely and roll back. The
/// round state dies with the stream and the fold dies with `reset`, so
/// nothing commits; the only surviving artifact is the prompt itself,
/// restored to the input field for editing and resubmitting.
fn cancel_streaming(state: &mut AppState) {
    if !state.data.streaming.is_streaming() {
        return;
    }
    let prompt = state.data.streaming.last_input.take();
    state.data.streaming.reset();
    if let Some(text) = prompt {
        state.pane.set_chat_input(text);
    }
}

/// Manual lever for the stream-failure path. The pump dies through the
/// cancel token but the fold survives, and a synthetic `Failed` event
/// rides the pipe like a real one. The round then dies through the exact
/// salvage path a stream failure runs, so recovery can be tested on
/// demand. A no-op unless a round is in flight.
fn interrupt_streaming(state: &mut AppState) {
    let streaming = &mut state.data.streaming;
    if !streaming.is_streaming() {
        return;
    }
    streaming.cancel_token.cancel();
    streaming
        .pipe
        .send(TaggedStreamEvent {
            generation: streaming.generation,
            event: StreamEvent::Failed {
                message: "interrupted by user".to_string(),
                partial: empty_prompt_output(),
            },
        })
        .ok();
}

/// Undo rewinds the active checkpoint by one node. A round in flight dies
/// through the true-cancel path first, so its fold can never commit onto
/// the rewound state.
fn undo_node(state: &mut AppState) {
    cancel_streaming(state);
    state.data.streaming.recoveries = 0;
    state.pane.reset_choice();
    state.data.session.undo();
    state.data.autosave_session();
}

/// Redo restores the most recently undone node. A round in flight dies
/// first, for the same reason as undo.
fn redo_node(state: &mut AppState) {
    cancel_streaming(state);
    state.data.streaming.recoveries = 0;
    state.pane.reset_choice();
    state.data.session.redo();
    state.data.autosave_session();
}

fn submit_reply(state: &mut AppState, reply: Reply) {
    if state.data.streaming.is_streaming() {
        return;
    }
    if let Reply::Message { text } = &reply
        && text.trim().is_empty()
    {
        return;
    }
    if start_round(state, reply) {
        state.pane.clear_chat_input();
    }
}

/// Start a round that answers the current `Awaiting` of the session.
/// Returns false when the engine rejects the reply.
fn start_round(state: &mut AppState, reply: Reply) -> bool {
    let session = &state.data.session;
    let prompt = PromptInput::new(
        session.active_game_mode().clone(),
        session.awaiting().clone(),
        reply,
        session.active_chat(None).into_iter().cloned().collect(),
        session.active_campaign().clone(),
    );
    match state
        .data
        .streaming
        .begin_streaming(prompt, state.harness.clone())
    {
        Ok(()) => true,
        Err(err) => {
            tracing::warn!("cannot start round: {err}");
            false
        }
    }
}

/// After a committed round: a failed round starts a recovery round at once,
/// up to [`MAX_RECOVERIES`] in a row. Then the user decides: retry or undo.
fn after_round(state: &mut AppState) {
    if !matches!(state.data.session.awaiting(), Awaiting::Recover { .. }) {
        state.data.streaming.recoveries = 0;
        return;
    }
    if state.data.streaming.recoveries >= MAX_RECOVERIES {
        tracing::warn!("recovery stopped after {MAX_RECOVERIES} tries");
        return;
    }
    state.data.streaming.recoveries += 1;
    start_round(state, Reply::Continue);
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
    // Autosave current session *first* to ensure no data loss
    state.data.autosave_session();

    let is_anon = key == ANON_KEY;

    // The filesystem decides load-vs-create. The in-memory session list
    // can hold sessions that were never persisted, since empty sessions
    // are not autosaved; loading those must fall back to a fresh session,
    // not a dead Enter.
    let session = if persistence::session_exists(&key) {
        match persistence::load_session(&key) {
            Ok(session) => session,
            Err(err) => {
                tracing::warn!("cannot load {key}: {err}");
                return;
            }
        }
    } else {
        if !state.data.session_dir.iter().any(|item| item.key == key) {
            state.data.session_dir.push(SessionListItem {
                key: key.clone(),
                kind: SessionListItemKind::Valid {
                    title: None,
                    kind: if is_anon {
                        SessionKind::Anon
                    } else {
                        SessionKind::Standard
                    },
                },
            });
        }
        Session::new(Box::default())
    };

    state.data.session_key = if is_anon { None } else { Some(key) };
    state.data.session = session;
    state.data.streaming.reset();
    state.data.streaming.recoveries = 0;
    state.pane.show(Pane::SessionHub);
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
//     // mid-stream would reroute harness output into the wrong tree node.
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
//     if self.loaded.submit_input_text(input_text, &self.harness) {
//         self.pane.focused_state_mut().input.clear();
//     }
// }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Edit;
    use crate::session::{Author, Transcript};
    use crate::state::streaming::StreamingStatus;
    use myte_core::campaign::Campaign;
    use myte_dm::config::Config;
    use myte_dm::message::{AssistantContent, Message, UserContent};
    use myte_dm::provider::ProviderChoice;
    use myte_dm::session::{Awaiting, GameMode, Reply};

    /// Tests that touch the environment serialize through this lock:
    /// `set_var` must never race an environment reader in another test.
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Build the app with a dummy offline harness.
    fn app() -> AppState {
        let harness = Harness::new(Config {
            provider_choice: ProviderChoice::Ollama,
            base_url: "http://127.0.0.1:11434".into(),
            api_key: "unused".into(),
            master_model_id: "unused".into(),
            worker_model_id: "unused".into(),
            scout_model_id: "unused".into(),
        })
        .unwrap();
        let (event_pipe, _rx) = tokio::sync::mpsc::unbounded_channel();
        let (task_pipe, _task_rx) = tokio::sync::mpsc::unbounded_channel();
        AppState::new(harness, event_pipe, task_pipe, ClientConfig::default()).unwrap()
    }

    /// Redirect session storage to a fresh scratch dir. Callers must hold
    /// `ENV_LOCK`.
    fn redirect_data_dir(name: &str) {
        let data_dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&data_dir);
        std::fs::create_dir_all(&data_dir).unwrap();
        // SAFETY: every test that touches the environment holds ENV_LOCK.
        unsafe { std::env::set_var("XDG_DATA_HOME", &data_dir) };
    }

    /// Chat -> Hub -> SessionSelect.
    fn open_picker(state: &mut AppState) {
        state.on_action(Action::Global(Global::Close));
        state.on_action(Action::Global(Global::Close));
    }

    /// Type a key into the picker and submit it.
    fn enter_via_picker(state: &mut AppState, key: &str) {
        for ch in key.chars() {
            state.on_action(Action::Edit(Edit::Type(ch)));
        }
        state.on_action(Action::Submit);
    }

    #[test]
    fn reentering_a_never_saved_session_recreates_it() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_state_test");

        let mut state = app();

        open_picker(&mut state);
        enter_via_picker(&mut state, "a");
        assert_eq!(state.data.session_key, Some("a".to_string()));

        open_picker(&mut state);
        enter_via_picker(&mut state, "b");
        assert_eq!(state.data.session_key, Some("b".to_string()));

        // Both sessions are empty, so neither was ever autosaved to disk.
        // The in-memory session list still offers "a"; entering it must
        // create a fresh session instead of failing to load a missing file.
        open_picker(&mut state);
        enter_via_picker(&mut state, "a");
        assert_eq!(state.data.session_key, Some("a".to_string()));
    }

    #[test]
    fn interrupt_runs_the_stream_failure_path() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_interrupt_test");

        let harness = Harness::new(Config {
            provider_choice: ProviderChoice::Ollama,
            base_url: "http://127.0.0.1:11434".into(),
            api_key: "unused".into(),
            master_model_id: "unused".into(),
            worker_model_id: "unused".into(),
            scout_model_id: "unused".into(),
        })
        .unwrap();
        let (event_pipe, mut event_rx) = tokio::sync::mpsc::unbounded_channel();
        let (task_pipe, _task_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut state =
            AppState::new(harness, event_pipe, task_pipe, ClientConfig::default()).unwrap();

        // A round in flight with a folded partial response.
        state.data.streaming.generation = 1;
        state.data.streaming.status = StreamingStatus::Typing;
        state
            .data
            .streaming
            .transcript
            .chat
            .push(Message::Assistant {
                content: vec![AssistantContent::Text {
                    text: "partial".to_string(),
                }],
            });

        state.on_action(Action::Global(Global::Interrupt));

        assert!(state.data.streaming.cancel_token.is_cancelled());

        // The main loop drains the pipe; mirror it here.
        while let Ok(ev) = event_rx.try_recv() {
            state.data.on_stream_event(ev);
        }

        assert!(matches!(
            state.data.streaming.status,
            StreamingStatus::Error(ref message) if message == "interrupted by user"
        ));
        let (_, checkpoint) = state.data.session.active_checkpoint();
        let node = checkpoint.nodes.last().expect("salvage node committed");
        assert!(matches!(node.author, Author::Engine));
        let chat = &node
            .transcript
            .as_ref()
            .expect("salvage node has a transcript")
            .chat;
        assert!(
            chat.iter().all(|m| !matches!(m, Message::User { .. })),
            "the client must not write user messages: {chat:?}"
        );
        assert!(matches!(chat.last(), Some(Message::Assistant { content })
                if matches!(&content[0], AssistantContent::Text { text } if text == "partial")));
    }

    fn commit_failed_round(state: &mut AppState) {
        let failure = "boom".to_string();
        state.data.session.append_node(
            Author::Engine,
            Transcript::new(),
            None,
            None,
            Some((
                myte_dm::session::RoundEnd::Failed {
                    message: failure.clone(),
                },
                Awaiting::Recover {
                    failure,
                    after: Box::new(Awaiting::Message),
                },
            )),
        );
    }

    #[tokio::test]
    async fn a_failed_round_starts_recovery_until_the_cap() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_recovery_test");

        let mut state = app();
        commit_failed_round(&mut state);

        for attempt in 1..=MAX_RECOVERIES {
            after_round(&mut state);
            assert!(state.data.streaming.is_streaming());
            assert_eq!(state.data.streaming.recoveries, attempt);
            state.data.streaming.reset();
        }

        after_round(&mut state);
        assert!(!state.data.streaming.is_streaming());
        assert_eq!(state.data.streaming.recoveries, MAX_RECOVERIES);
    }

    #[tokio::test]
    async fn a_round_that_does_not_fail_clears_the_recovery_count() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_recovery_clear_test");

        let mut state = app();
        state.data.streaming.recoveries = 2;
        after_round(&mut state);

        assert!(!state.data.streaming.is_streaming());
        assert_eq!(state.data.streaming.recoveries, 0);
    }

    #[test]
    fn hub_key_opens_a_stamped_checkpoint() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_checkpoint_test");

        let mut state = app();
        assert_eq!(state.pane.shown(), &Pane::SessionHub);
        let root = state.data.session.cursor.clone();

        state.on_action(Action::Edit(Edit::Type('c')));
        assert!(matches!(state.popup, Some(Popup::NewCheckpoint(..))));

        state.on_action(Action::Select(crate::action::Select::Right));
        for ch in "The party reaches the gate.".chars() {
            state.on_action(Action::Edit(Edit::Type(ch)));
        }
        state.on_action(Action::Submit);

        assert!(state.popup.is_none());
        let (_, child) = state.data.session.active_checkpoint();
        assert_eq!(child.parent.as_ref(), Some(&root));
        assert!(matches!(child.mode, GameMode::Play));
        assert!(matches!(
            state.data.session.awaiting(),
            Awaiting::Kickoff { stamp } if stamp == "The party reaches the gate."
        ));
    }

    #[tokio::test]
    async fn undo_cancels_streaming_and_rewinds_the_last_node() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_undo_test");

        let mut state = app();
        state
            .data
            .session
            .append_node(Author::User, Transcript::new(), None, None, None);

        let prompt = PromptInput::new(
            GameMode::Edit,
            Awaiting::Message,
            Reply::Message {
                text: "draft".to_string(),
            },
            vec![],
            Campaign::default(),
        );
        state
            .data
            .streaming
            .begin_streaming(prompt, state.harness.clone())
            .unwrap();
        assert!(state.data.streaming.is_streaming());

        state.on_action(Action::Global(Global::Undo));

        assert!(!state.data.streaming.is_streaming());
        assert_eq!(state.pane.chat_input(), "draft");
        let (_, checkpoint) = state.data.session.active_checkpoint();
        assert!(checkpoint.nodes.is_empty());
        assert_eq!(checkpoint.redo.len(), 1);

        state.on_action(Action::Global(Global::Redo));
        let (_, checkpoint) = state.data.session.active_checkpoint();
        assert_eq!(checkpoint.nodes.len(), 1);
        assert!(checkpoint.redo.is_empty());
    }
}
