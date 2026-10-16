use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use color_eyre::eyre::Result;
use myte_dm::event::StreamEvent;
use myte_dm::harness::Harness;
use myte_dm::prompt::PromptInput;
use myte_dm::provider::{ProviderChoice, auth};
use myte_dm::session::{Author, Awaiting, GameMode, Reply};
use ratatui::style::Stylize;
use ratatui::text::Line;
use tokio::sync::mpsc::UnboundedSender;

use crate::action::{Action, Global};
use crate::components::confirm::Confirm;
use crate::components::console::ConsoleState;
use crate::components::create_branch::CreateBranch;
use crate::components::export::{self, Export};
use crate::components::help::Help;
use crate::components::lore_search::LoreSearch;
use crate::components::menu::{Menu, Sub, SubMenu};
use crate::components::sessions::{self, Sessions};
use crate::components::settings::SettingsMenu;
use crate::components::snake::Snake;
use crate::config::{self, ClientConfig};
use crate::log::LogEntry;
use crate::pane::{LoreAnchor, Pane, PaneState};
use crate::persistence::{
    self, ANON_KEY, CampaignListItem, SessionKind, SessionListItem, SessionListItemKind,
};
use crate::session::{BRANCH_KICKOFF, CheckpointId, Session, SessionKey, referral};
use crate::state::streaming::{RoundEvent, Streaming, TaggedRoundEvent};
use crate::tasks::{self, AbortOnDrop, TaskEvent};

/// User input state
pub mod input;
/// Text scrolling state
pub mod scroll;
/// LLM output streaming
pub mod streaming;

pub use input::TextInputState;
pub use scroll::ScrollState;

pub type EventPipe = UnboundedSender<TaggedRoundEvent>;
pub type TaskPipe = UnboundedSender<TaskEvent>;

/// Full live application state bundle.
pub struct AppState {
    pub harness: Arc<Harness>,
    pub pane: PaneState,
    pub popup: Option<Popup>,
    pub console: ConsoleState,
    /// The secret game. It takes all input while it plays.
    pub snake: Option<Snake>,
    pub quit: bool,
    pub data: AppData,
    /// Persistent client config. The harness runs on its active provider.
    pub settings: ClientConfig,
    task_pipe: TaskPipe,
    /// Keeps the OAuth session token of the harness fresh. Dropping it stops the refresh.
    oauth_session: Option<AbortOnDrop>,
}

/// The part of app state that components read.
pub struct AppData {
    pub session_dir: Vec<SessionListItem>,
    /// The campaign files, as the export popup last listed them.
    pub campaign_dir: Vec<CampaignListItem>,
    pub session_key: Option<SessionKey>,
    pub session: Session,
    pub streaming: Streaming,
    /// Provider the harness runs on; picks the token usage display formula.
    pub provider: ProviderChoice,
    pub detail: Detail,
    pub show_console: bool,
    /// Why the OAuth session could not refresh, until it recovers.
    pub auth_error: Option<String>,
}

/// How much of the tool calls and the reasoning a chat shows. Ctrl+R steps through the levels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Detail {
    /// A one-line note for each tool call, and a placeholder for each reasoning block.
    #[default]
    Slim,
    /// The tool calls with their arguments and results, and a placeholder for each reasoning block.
    Tools,
    /// The tool calls and the reasoning in full.
    Full,
}

impl Detail {
    pub fn next(self) -> Self {
        match self {
            Detail::Slim => Detail::Tools,
            Detail::Tools => Detail::Full,
            Detail::Full => Detail::Slim,
        }
    }

    pub fn tool_calls(self) -> bool {
        self != Detail::Slim
    }

    pub fn reasoning(self) -> bool {
        self == Detail::Full
    }

    pub fn label(self) -> &'static str {
        match self {
            Detail::Slim => "Slim",
            Detail::Tools => "Tools",
            Detail::Full => "Full",
        }
    }
}

pub enum Popup {
    Menu(Menu),
    CreateBranch(CreateBranch),
    Help(Help),
    Search(LoreSearch),
    Confirm(Confirm),
}

impl AppState {
    pub fn new(
        harness: Harness,
        ev_pipe: EventPipe,
        task_pipe: TaskPipe,
        settings: ClientConfig,
    ) -> Result<Self> {
        let provider = harness.provider_choice().clone();
        let (session_key, session) = restore_session(settings.last_session.clone());
        Ok(AppState {
            harness: Arc::new(harness),
            pane: PaneState::new(Pane::Hub(session.cursor.clone())),
            popup: None,
            console: ConsoleState::new(),
            snake: None,
            quit: false,
            data: AppData {
                session_dir: persistence::find_sessions()?,
                campaign_dir: Vec::new(),
                session_key,
                session,
                streaming: Streaming::new(ev_pipe),
                provider,
                detail: Detail::default(),
                show_console: false,
                auth_error: None,
            },
            settings,
            task_pipe,
            oauth_session: None,
        })
    }

    /// Open the provider settings, with an optional message at the bottom.
    pub fn open_config(&mut self, notice: Option<String>) {
        let settings = SettingsMenu::new(self.settings.clone(), self.task_pipe.clone(), notice);
        self.show_sub_menu(SubMenu::Settings(Box::new(settings)));
    }

    /// Show `sub` in the open menu, or open a menu with only `sub`.
    fn show_sub_menu(&mut self, sub: SubMenu) {
        match &mut self.popup {
            Some(Popup::Menu(menu)) => menu.open(sub),
            _ => self.popup = Some(Popup::Menu(Menu::standalone(sub))),
        }
    }

    fn settings_menu(&mut self) -> Option<&mut SettingsMenu> {
        match &mut self.popup {
            Some(Popup::Menu(menu)) => menu.settings_mut(),
            _ => None,
        }
    }

    /// Start the task that keeps the OAuth session token of the harness fresh.
    /// Does nothing when the active provider has no stored login.
    pub fn restart_oauth_session(&mut self) {
        self.oauth_session = None;
        let choice = self.settings.provider.active.clone();
        let Some(root) = config::oauth_root() else {
            return;
        };
        if !choice.can_sign_in() || !auth::has_login(&choice, &root) {
            return;
        }
        let base_url = self
            .settings
            .provider
            .profile(&choice)
            .base_url
            .trim()
            .to_string();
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
                if let Some(settings) = self.settings_menu() {
                    settings.on_task_event(other);
                }
            }
        }
    }

    /// Advance what moves on its own. Returns true when the screen changed.
    pub fn on_tick(&mut self) -> bool {
        self.snake.as_mut().is_some_and(Snake::step)
    }

    pub fn on_action(&mut self, action: Action) {
        self.pane.sync(&self.data.session);
        if let Some(snake) = &mut self.snake {
            match action {
                Action::Global(Global::Quit) => save_and_quit(self),
                Action::Global(Global::Close) => self.snake = None,
                action => snake.on_action(action),
            }
            return;
        }
        match action {
            Action::Global(action) => handle_global_action(self, action),
            _ => {
                let effect = match &mut self.popup {
                    Some(Popup::Menu(popup)) => popup.on_action(action, &self.data),
                    Some(Popup::CreateBranch(popup)) => popup.on_action(action),
                    Some(Popup::Help(popup)) => popup.on_action(action),
                    Some(Popup::Search(popup)) => popup.on_action(action, &self.data),
                    Some(Popup::Confirm(popup)) => popup.on_action(action),
                    None if self.data.show_console => self.console.on_action(action, &self.data),
                    None => self.pane.on_action(action, &self.data),
                };

                if let Some(effect) = effect {
                    effect.apply(self);
                }
            }
        }
    }

    /// Fold an event of the round in flight. When the event ends the round,
    /// a recovery round may start at once. Events of other rounds are dropped.
    pub fn on_round_event(&mut self, ev: TaggedRoundEvent) {
        if !self.data.streaming.is_current(ev.generation) {
            return;
        }
        match ev.event {
            RoundEvent::Stream(event) => {
                let cursor = self.data.session.cursor.clone();
                if self.data.on_stream_event(event) {
                    if self.data.session.cursor != cursor {
                        follow_chat(self, cursor);
                    }
                    after_round(self);
                }
            }
            RoundEvent::Abort { message } => abort_round(self, message),
        }
    }

    /// Pull pending trace records into the console log.
    /// Returns true when new records show on screen.
    pub fn drain_logs(&mut self, log_rx: &mpsc::Receiver<LogEntry>) -> bool {
        self.console.push(log_rx.try_iter()) && self.data.show_console
    }

    /// How often the screen changes with no event: the spinner of a round in flight,
    /// or the age labels of the hub, the timeline and the console. `None` when nothing moves.
    ///
    /// The main loop draws only after an event, or when this interval is due. Add each new
    /// thing that changes on screen with no event, for example a clock: else it stops.
    pub fn redraw_every(&self) -> Option<Duration> {
        if self.data.streaming.is_streaming() {
            Some(Duration::from_millis(100))
        } else if self.data.show_console
            || matches!(
                self.pane.shown(),
                Pane::Hub(..) | Pane::Timeline(..) | Pane::Agents(..)
            )
        {
            Some(Duration::from_secs(1))
        } else {
            None
        }
    }

    /// Store the current session as the one to open at the next start.
    fn remember_session(&mut self) {
        if self.settings.last_session == self.data.session_key {
            return;
        }
        self.settings.last_session = self.data.session_key.clone();
        if let Err(err) = self.settings.save() {
            tracing::warn!("cannot save settings: {err:#}");
        }
    }
}

/// Open the last opened session. Without a valid key, or without a file that loads,
/// open the anonymous session. Empty sessions have no file, so they do not come back.
fn restore_session(key: Option<SessionKey>) -> (Option<SessionKey>, Session) {
    let Some(key) = key.filter(|key| key != ANON_KEY && persistence::is_valid_key(key)) else {
        return (None, persistence::load_anon_session());
    };
    if !persistence::session_exists(&key) {
        return (None, persistence::load_anon_session());
    }
    match persistence::load_session(&key) {
        Ok(session) => (Some(key), session),
        Err(err) => {
            tracing::warn!("cannot restore {key}: {err}");
            (None, persistence::load_anon_session())
        }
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

    /// Fold an event of the round in flight into the session. Returns true
    /// when the event ended the round and committed it.
    pub fn on_stream_event(&mut self, event: StreamEvent) -> bool {
        let is_end = matches!(event, StreamEvent::End { .. });
        self.streaming.on_stream_event(event, &mut self.session);
        if is_end {
            // Autosave once *after* every End event folded into the session,
            // ensures a finished prompt is never accidentally forgotten
            self.autosave_session();
        }
        is_end
    }
}

/// Elm-inspired app effects created by UI components in response to user actions.
/// This allows components to run code that affect other parts of app state, without closures or pointer aliasing.
pub enum Effect {
    Quit,
    /// Start a round that answers the current `Awaiting` of the session.
    SendReply(Reply),
    OpenCreateBranch,
    StartSnake,
    /// Stamp and lock the active checkpoint, and open a branch of it.
    CreateBranch {
        mode: GameMode,
        stamp: String,
    },
    /// Close the popup and show a pane.
    Show(Pane),
    /// Show a pane in place of the shown pane, with no history entry.
    Replace(Pane),
    /// Close the popup and inspect a lore entry.
    Inspect(LoreAnchor),
    /// Open the session with this key, or start a new one.
    EnterSession(SessionKey),
    /// Write the session to the file of this key, and keep the key.
    SaveSessionAs(SessionKey),
    /// Write the campaign of the viewed checkpoint to a campaign file.
    ExportCampaign(String),
    /// Replace the campaign of the viewed checkpoint with a campaign file.
    ImportCampaign(String),
    /// Move the session file of this key to the trash dir. The current session stays.
    DeleteSession(SessionKey),
    /// Move the campaign file of this key to the trash dir.
    DeleteCampaign(String),
    /// Delete a checkpoint with no children, after a confirm when it holds nodes.
    /// The root deletes the session. See [`ask_delete_checkpoint`].
    AskDeleteCheckpoint(CheckpointId),
    /// Delete a checkpoint with no children. The root deletes the session.
    DeleteCheckpoint(CheckpointId),
    /// Show a sub-menu of the main menu.
    OpenSubMenu(Sub),
    ClosePopup,
    /// Close the popup and show the console.
    ShowConsole,
    /// Show the help in place of the popup.
    ShowHelp,
    /// Save the settings and switch the harness to the active provider in them.
    ApplyConfig(Box<ClientConfig>),
}

impl Effect {
    pub fn apply(self, state: &mut AppState) {
        match self {
            Effect::Quit => save_and_quit(state),
            Effect::SendReply(reply) => submit_reply(state, reply),
            Effect::OpenCreateBranch => open_create_branch(state),
            Effect::StartSnake => state.snake = Some(Snake::default()),
            Effect::CreateBranch { mode, stamp } => create_branch(state, mode, stamp),
            Effect::Show(pane) => {
                state.popup = None;
                state.pane.show(pane);
            }
            Effect::Replace(pane) => state.pane.replace(pane),
            Effect::Inspect(anchor) => {
                state.popup = None;
                state.pane.show(Pane::Inspect(anchor));
            }
            Effect::EnterSession(key) => enter_session(state, key),
            Effect::SaveSessionAs(new_key) => save_session_as(state, new_key),
            Effect::ExportCampaign(key) => export_campaign(state, key),
            Effect::ImportCampaign(key) => import_campaign(state, key),
            Effect::DeleteSession(key) => delete_session(state, key),
            Effect::DeleteCampaign(key) => delete_campaign(state, key),
            Effect::AskDeleteCheckpoint(id) => ask_delete_checkpoint(state, id),
            Effect::DeleteCheckpoint(id) => {
                state.popup = None;
                delete_checkpoint(state, id);
            }
            Effect::OpenSubMenu(sub) => open_sub_menu(state, sub),
            Effect::ClosePopup => state.popup = None,
            Effect::ShowConsole => {
                state.popup = None;
                state.data.show_console = true;
            }
            Effect::ShowHelp => state.popup = Some(Popup::Help(Help::default())),
            Effect::ApplyConfig(settings) => apply_settings(state, *settings),
        }
    }
}

/// Undo, redo, a reply and a new checkpoint write to the cursor checkpoint. They act on
/// the viewed checkpoint, so the user sees what they change: move the cursor there first.
/// Returns false when the cursor cannot move, while a round streams elsewhere.
fn adopt(state: &mut AppState) -> bool {
    let viewed = state.pane.shown().checkpoint().clone();
    viewed == state.data.session.cursor || move_cursor(state, viewed)
}

/// Alt+Left and Alt+Right. A popup or the console keeps the shown pane.
fn walk_history(state: &mut AppState, step: fn(&mut PaneState) -> bool) {
    if state.popup.is_some() || state.data.show_console {
        return;
    }
    step(&mut state.pane);
}

/// Save copies: the key becomes current, and the file of the old key stays on disk.
/// Save writes an empty session too. The key of the anonymous session clears the key.
fn save_session_as(state: &mut AppState, key: SessionKey) {
    state.popup = None;
    if let Err(err) = persistence::save_session(&state.data.session, &key) {
        tracing::error!("cannot save the session to {key}: {err:#}");
        return;
    }
    tracing::info!("session saved to {key}");
    state.data.session_key = (key != ANON_KEY).then_some(key);
    state.remember_session();
}

fn handle_global_action(state: &mut AppState, action: Global) {
    match action {
        Global::CycleDetail => state.data.detail = state.data.detail.next(),
        Global::ShowConsole => state.data.show_console = !state.data.show_console,
        Global::Find => toggle_find(state),
        Global::Back => walk_history(state, PaneState::back),
        Global::Forward => walk_history(state, PaneState::forward),
        Global::ShowHelp => toggle_help(state),
        Global::Open if state.data.streaming.is_streaming() => {}
        Global::Open => toggle_sub_menu(state, Sub::Open),
        Global::Save => toggle_sub_menu(state, Sub::Save),
        Global::Import if state.data.streaming.is_streaming() => {}
        Global::Import => toggle_sub_menu(state, Sub::Import),
        Global::Export => toggle_sub_menu(state, Sub::Export),
        Global::ShowConfig => toggle_sub_menu(state, Sub::Settings),
        Global::Close => context_aware_close(state),
        Global::Quit => save_and_quit(state),
        Global::Interrupt => interrupt_streaming(state),
        Global::Undo if state.data.streaming.is_streaming() => cancel_streaming(state),
        Global::Redo if state.data.streaming.is_streaming() => {}
        Global::Undo | Global::Redo if !state.pane.allows_undo(&state.data.session) => {}
        Global::Undo => undo_node(state),
        Global::Redo => redo_node(state),
        Global::JumpActive => jump_active(state),
        Global::ToggleAgentView => {
            let pane = state.pane.toggle_agent_view();
            show_from_global(state, pane);
        }
        Global::ShowAgents => {
            let pane = Pane::Agents(state.pane.shown().checkpoint().clone());
            show_from_global(state, Some(pane));
        }
        Global::Doctor => refer_to_doctor(state),
    }
}

/// Tab and Ctrl+A. A popup or the console keeps the shown pane, as with the pane history.
fn show_from_global(state: &mut AppState, pane: Option<Pane>) {
    if state.popup.is_some() || state.data.show_console {
        return;
    }
    if let Some(pane) = pane {
        state.pane.show(pane);
    }
}

/// Ctrl+G: show the active version of the shown view, see [`crate::pane::ViewStatus`].
/// A popup or the console keeps the shown pane, as with the pane history.
fn jump_active(state: &mut AppState) {
    if state.popup.is_some() || state.data.show_console {
        return;
    }
    if let Some(pane) = state.pane.status(&state.data.session).into_jump() {
        state.pane.show(pane);
    }
}

/// Ctrl+F: find in a chat pane, or search the lorebook from the hub and from inspect.
fn toggle_find(state: &mut AppState) {
    match &state.popup {
        Some(Popup::Search(..)) => state.popup = None,
        Some(..) => {}
        None if state.data.show_console => {}
        None => match state.pane.shown() {
            shown @ (Pane::Hub(..) | Pane::Inspect(..)) => {
                let checkpoint = shown.checkpoint().clone();
                state.popup = Some(Popup::Search(LoreSearch::new(checkpoint)))
            }
            _ => state.pane.toggle_find(),
        },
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

/// Ctrl+O, Ctrl+S, Ctrl+I, Ctrl+E and Ctrl+V. Over the menu or over no popup, open the sub-menu.
/// When it is open, close it as Esc does, but without the inner close of the settings.
fn toggle_sub_menu(state: &mut AppState, sub: Sub) {
    match &mut state.popup {
        Some(Popup::Menu(menu)) if menu.sub().is_some_and(|open| open.kind() == sub) => {
            if !menu.leave_sub() {
                state.popup = None;
            }
        }
        Some(Popup::Menu(..)) | None => open_sub_menu(state, sub),
        Some(..) => {}
    }
}

fn open_sub_menu(state: &mut AppState, sub: Sub) {
    match sub {
        Sub::Open => open_sessions(state, sessions::Mode::Open),
        Sub::Save => open_sessions(state, sessions::Mode::Save),
        Sub::Import => open_export(state, export::Mode::Import),
        Sub::Export => open_export(state, export::Mode::Export),
        Sub::Settings => state.open_config(None),
    }
}

/// List the session files, then show the session picker in `mode`. An open picker switches
/// its mode and keeps its query. A new save starts with the key of the current session.
fn open_sessions(state: &mut AppState, mode: sessions::Mode) {
    match persistence::find_sessions() {
        Ok(dir) => state.data.session_dir = dir,
        Err(err) => tracing::error!("{err}"),
    }
    if let Some(Popup::Menu(menu)) = &mut state.popup
        && let Some(sessions) = menu.sessions_mut()
    {
        sessions.set_mode(mode);
        return;
    }
    let query = match mode {
        sessions::Mode::Open => "",
        sessions::Mode::Save => state.data.session_key.as_deref().unwrap_or(""),
    };
    state.show_sub_menu(SubMenu::Sessions(Sessions::new(mode, query)));
}

/// List the campaign files, then show the export popup in `mode`. An open export popup
/// switches its mode and keeps its query. A new export starts with the key of the last export.
fn open_export(state: &mut AppState, mode: export::Mode) {
    match persistence::find_campaigns() {
        Ok(dir) => state.data.campaign_dir = dir,
        Err(err) => tracing::error!("{err}"),
    }
    if let Some(Popup::Menu(menu)) = &mut state.popup
        && let Some(export) = menu.export_mut()
    {
        export.set_mode(mode);
        return;
    }
    let query = match mode {
        export::Mode::Export => state.data.session.export_key.as_deref().unwrap_or(""),
        export::Mode::Import => "",
    };
    state.show_sub_menu(SubMenu::Export(Export::new(mode, query)));
}

/// Export reads the viewed checkpoint, so the cursor stays. The session remembers the key.
fn export_campaign(state: &mut AppState, key: String) {
    state.popup = None;
    let viewed = state.pane.shown().checkpoint();
    let Some(checkpoint) = state.data.session.tree.get(viewed) else {
        tracing::warn!("no checkpoint {viewed} in this session");
        return;
    };
    if let Err(err) = persistence::save_campaign(checkpoint.active_campaign(), &key) {
        tracing::error!("cannot export the campaign to {key}: {err:#}");
        return;
    }
    tracing::info!("campaign exported to {key}");
    state.data.session.export_key = Some(key);
    state.data.autosave_session();
}

/// Import writes to the viewed checkpoint: the cursor moves there, as with undo. It moves
/// only after the checks and the load, so a failed import keeps the cursor.
/// The import is a node, so undo removes it again.
fn import_campaign(state: &mut AppState, key: String) {
    state.popup = None;
    if state.data.streaming.is_streaming() {
        tracing::warn!("cannot import a campaign while a round streams");
        return;
    }
    if state
        .data
        .session
        .is_locked(state.pane.shown().checkpoint())
    {
        tracing::warn!("this checkpoint is locked: branch from it in the hub");
        return;
    }
    let campaign = match persistence::load_campaign(&key) {
        Ok(campaign) => campaign,
        Err(err) => {
            tracing::error!("cannot import the campaign {key}: {err:#}");
            return;
        }
    };
    if !adopt(state) {
        return;
    }
    state
        .data
        .session
        .import_campaign(key.clone(), Box::new(campaign));
    tracing::info!("campaign imported from {key}");
    state.data.autosave_session();
}

/// The picker stays open, and lists the session files again.
/// Autosave would write the current session again, so it stays.
fn delete_session(state: &mut AppState, key: SessionKey) {
    if key == state.data.save_as() {
        tracing::warn!("cannot delete the current session {key}");
        return;
    }
    match persistence::delete_session(&key) {
        Ok(path) => tracing::info!("session {key} moved to {}", path.display()),
        Err(err) => tracing::error!("cannot delete the session {key}: {err:#}"),
    }
    match persistence::find_sessions() {
        Ok(dir) => state.data.session_dir = dir,
        Err(err) => tracing::error!("{err}"),
    }
}

/// The picker stays open, and lists the campaign files again.
fn delete_campaign(state: &mut AppState, key: String) {
    match persistence::delete_campaign(&key) {
        Ok(path) => tracing::info!("campaign {key} moved to {}", path.display()),
        Err(err) => tracing::error!("cannot delete the campaign {key}: {err:#}"),
    }
    match persistence::find_campaigns() {
        Ok(dir) => state.data.campaign_dir = dir,
        Err(err) => tracing::error!("{err}"),
    }
}

/// Whether a delete of the checkpoint `id` can go now. Logs the reason when it cannot.
fn deletable(state: &AppState, id: &CheckpointId) -> bool {
    let session = &state.data.session;
    if state.data.streaming.is_streaming() {
        tracing::warn!("cannot delete a checkpoint while a round streams");
        false
    } else if !session.tree.contains_key(id) {
        tracing::warn!("no checkpoint {id} in this session");
        false
    } else if session.is_locked(id) {
        tracing::warn!("checkpoint {id} has branches: delete them first");
        false
    } else {
        true
    }
}

/// Del in the hub. Undo cannot take a delete back, so a popup asks first. A checkpoint
/// with no nodes holds nothing to lose: it goes at once. The root deletes the session.
fn ask_delete_checkpoint(state: &mut AppState, id: CheckpointId) {
    if state.popup.is_some() || !deletable(state, &id) {
        return;
    }
    let session = &state.data.session;
    let checkpoint = &session.tree[&id];
    let name = |id: &CheckpointId| id.as_str().to_string().magenta();

    let Some(parent) = checkpoint.parent.clone() else {
        let body = vec![
            Line::from(vec![
                "This is the root checkpoint. Its delete deletes the session ".into(),
                state.data.save_as().to_string().magenta(),
                ".".into(),
            ]),
            Line::from(
                "The session file moves to the trash dir. \
                 An empty session with the same name takes its place."
                    .gray(),
            ),
        ];
        let confirm = Confirm::new(
            "Delete session".to_string(),
            "Delete",
            body,
            Effect::DeleteCheckpoint(id),
        );
        state.popup = Some(Popup::Confirm(confirm));
        return;
    };

    if checkpoint.nodes().is_empty() && checkpoint.undone().is_empty() {
        delete_checkpoint(state, id);
        return;
    }
    let rounds = checkpoint.rounds().count();
    let mut body = vec![
        Line::from(vec![
            "Delete the checkpoint ".into(),
            name(&id),
            format!("? It holds {rounds} round(s).").into(),
        ]),
        Line::from("Undo cannot bring it back.".red()),
    ];
    if session.children(&parent).len() == 1 {
        body.push(Line::from(vec![
            "The parent ".gray(),
            name(&parent),
            " has no other branch, so it unlocks. \
             To play on there, undo its lock in its chat."
                .gray(),
        ]));
    }
    let confirm = Confirm::new(
        "Delete checkpoint".to_string(),
        "Delete",
        body,
        Effect::DeleteCheckpoint(id),
    );
    state.popup = Some(Popup::Confirm(confirm));
}

/// Delete a checkpoint with no children. The views of it go from the pane history, and
/// a shown view of it goes to the hub of the parent. The root deletes the session.
fn delete_checkpoint(state: &mut AppState, id: CheckpointId) {
    if !deletable(state, &id) {
        return;
    }
    if state.data.session.tree[&id].parent.is_none() {
        delete_current_session(state);
        return;
    }
    let Some(parent) = state.data.session.delete_checkpoint(&id) else {
        return;
    };
    state.pane.forget(&id, Pane::Hub(parent));
    state.data.streaming.reset();
    state.data.autosave_session();
    tracing::info!("checkpoint {id} deleted");
}

/// The delete of the root: the session file moves to the trash dir, and an empty session
/// with the same key takes its place. An empty session gets no file until its first round.
fn delete_current_session(state: &mut AppState) {
    let key = state.data.save_as().to_string();
    if persistence::session_exists(&key) {
        match persistence::delete_session(&key) {
            Ok(path) => tracing::info!("session {key} moved to {}", path.display()),
            Err(err) => {
                tracing::error!("cannot delete the session {key}: {err:#}");
                return;
            }
        }
    }
    state.data.session = Session::default();
    state.data.streaming.reset();
    state.pane = PaneState::new(Pane::Hub(state.data.session.cursor.clone()));
    match persistence::find_sessions() {
        Ok(dir) => state.data.session_dir = dir,
        Err(err) => tracing::error!("{err}"),
    }
}

/// Switch to the provider in `settings`. A round already in flight keeps the old harness,
/// since it holds its own handle. The next round uses the new one.
/// The automatic part of the config stays as the state has it, not as the popup copied it.
fn apply_settings(state: &mut AppState, mut settings: ClientConfig) {
    settings.last_session = state.settings.last_session.clone();
    let mut harness = match Harness::new(settings.provider.config()) {
        Ok(harness) => harness,
        Err(err) => {
            tracing::error!("cannot start engine: {err}");
            if let Some(settings) = state.settings_menu() {
                settings.show_error(format!("Cannot start the engine: {err}"));
            }
            return;
        }
    };
    crate::app::load_templates(&mut harness);

    if let Err(err) = settings.save() {
        tracing::warn!("cannot save settings: {err:#}");
    }
    state.data.provider = settings.provider.active.clone();
    state.data.auth_error = None;
    state.harness = Arc::new(harness);
    state.settings = settings;
    state.restart_oauth_session();
    state.popup = None;
    tracing::info!("switched to {}", state.data.provider.label());
}

/// A new branch of the viewed checkpoint.
fn open_create_branch(state: &mut AppState) {
    if state.popup.is_some() {
        return;
    }
    if state.data.streaming.is_streaming() {
        tracing::warn!("cannot create a branch while streaming");
        return;
    }
    if !adopt(state) {
        return;
    }
    let (_, active) = state.data.session.active_checkpoint();
    state.popup = Some(Popup::CreateBranch(CreateBranch::new(
        active.mode.clone(),
        active.stamp(),
    )));
}

/// The branch kicks off with [`BRANCH_KICKOFF`], or with the [`referral`] message in debug
/// mode. A hub of the parent moves to the branch.
fn create_branch(state: &mut AppState, mode: GameMode, stamp: String) {
    state.popup = None;
    let Some(parent) = open_branch(state, mode, Some(stamp)) else {
        return;
    };
    if *state.pane.shown() == Pane::Hub(parent) {
        let child = state.data.session.cursor.clone();
        state.pane.replace(Pane::Hub(child));
    }
}

/// F12, from any screen: lock the viewed checkpoint and open a debug branch of it, with the
/// stamp and the message of its [`referral`]. The chat of the branch shows, and its kickoff
/// waits for the user. Does nothing while a round streams.
fn refer_to_doctor(state: &mut AppState) {
    if state.data.streaming.is_streaming() {
        tracing::warn!("the Dungeon Doctor waits until the round ends");
        return;
    }
    state.popup = None;
    state.data.show_console = false;
    if open_branch(state, GameMode::Debug, None).is_some() {
        let child = state.data.session.cursor.clone();
        state.pane.show(Pane::Chat(child));
    }
}

/// Lock the viewed checkpoint and open a branch of it. The branch kicks off with
/// [`BRANCH_KICKOFF`], or with the [`referral`] message in debug mode. With no `stamp`, the
/// stamp of the referral goes on the parent. A locked parent keeps its stamp. The draft of
/// the parent goes: its chat is locked now. Returns the parent, or `None` while a round streams.
fn open_branch(
    state: &mut AppState,
    mode: GameMode,
    stamp: Option<String>,
) -> Option<CheckpointId> {
    if state.data.streaming.is_streaming() {
        tracing::warn!("cannot create a branch while streaming");
        return None;
    }
    if !adopt(state) {
        return None;
    }
    let parent = state.data.session.cursor.clone();
    let referral = referral(state.data.session.active_checkpoint().1);
    let message = match mode {
        GameMode::Debug => referral.message,
        _ => BRANCH_KICKOFF.to_string(),
    };
    let stamp = stamp.unwrap_or(referral.stamp);
    state
        .data
        .session
        .create_checkpoint(mode, stamp, Some(message), Author::Engine);
    state.data.streaming.reset();
    state.pane.clear_draft(&parent);
    state.data.autosave_session();
    Some(parent)
}

/// Move the session cursor. Each checkpoint keeps its chat draft.
/// Returns false while a round streams, and for an unknown checkpoint.
fn move_cursor(state: &mut AppState, id: CheckpointId) -> bool {
    if state.data.streaming.is_streaming() {
        tracing::warn!("cannot move to another checkpoint while a round streams");
        return false;
    }
    if !state.data.session.move_cursor(&id) {
        tracing::warn!("no checkpoint {id} in this session");
        return false;
    }
    state.data.streaming.reset();
    state.data.autosave_session();
    true
}

fn context_aware_close(state: &mut AppState) {
    let inner_close = match &mut state.popup {
        Some(Popup::Menu(menu)) => menu.on_close(),
        Some(Popup::CreateBranch(popup)) => popup.on_close(),
        _ => false,
    };
    if inner_close {
        return;
    }
    if state.popup.is_some() {
        state.popup = None;
    } else if state.data.show_console {
        // Console takes focus from pane; must close first
        state.data.show_console = false;
    } else if state.pane.close_find() {
        // Find covers its chat pane; it closes before the pane.
    } else {
        match state.pane.zoom_out() {
            Some(new_pane) => state.pane.show(new_pane),
            None => state.popup = Some(Popup::Menu(Menu::default())),
        }
    }
}

fn save_and_quit(state: &mut AppState) {
    state.data.autosave_session();
    state.quit = true;
}

/// True cancel: forget the round in flight. `reset` drops the task and the folds,
/// so nothing commits. The input field gets the text from before the round. So a
/// cancel ends where an interrupt and an undo of the committed round end.
fn cancel_streaming(state: &mut AppState) {
    if !state.data.streaming.is_streaming() {
        return;
    }
    let input = std::mem::take(&mut state.data.streaming.input_before);
    state.data.streaming.reset();
    let cursor = state.data.session.cursor.clone();
    state.pane.set_chat_input(&cursor, input);
}

/// Interrupt: stop the round and keep what happened. The engine ends the
/// stream with an interrupted `End`, which commits like any other round.
/// The prompt does not go back into the input: it is in the chat.
fn interrupt_streaming(state: &mut AppState) {
    let streaming = &mut state.data.streaming;
    if !streaming.is_streaming() {
        return;
    }
    if let Some(interrupt) = streaming.interrupt.take() {
        tracing::info!("interrupting the round");
        interrupt.interrupt();
    }
}

/// The round stopped before the engine could end it. Nothing of the round commits, as
/// with a cancel: the typed text goes back into the input. A fault node keeps the error.
fn abort_round(state: &mut AppState, message: String) {
    tracing::error!("round stopped: {message}");
    cancel_streaming(state);
    record_fault(state, message);
}

/// Keep the error of a round that stopped as a fault node on the active checkpoint.
fn record_fault(state: &mut AppState, message: String) {
    if !state.data.session.active_checkpoint_mut().fault(message) {
        tracing::warn!("the active checkpoint is locked: the fault is dropped");
    }
    state.data.autosave_session();
}

/// Undo rewinds the viewed checkpoint by one node. The chat input gets the text
/// from before the round, and the round keeps the current text for redo.
/// While a round streams, undo cancels it instead: see [`cancel_streaming`].
fn undo_node(state: &mut AppState) {
    swap_node(state, Session::undo);
}

/// Redo restores the most recently undone node of the viewed checkpoint. The chat input
/// gets the text from before the undo, and the round keeps the current text for the next
/// undo. Redo does nothing while a round streams.
fn redo_node(state: &mut AppState) {
    swap_node(state, Session::redo);
}

fn swap_node(state: &mut AppState, step: fn(&mut Session, &mut String) -> bool) {
    if !adopt(state) {
        return;
    }
    let cursor = state.data.session.cursor.clone();
    state.pane.reset_choice(&cursor);
    let mut input = state.pane.chat_input(&cursor).to_string();
    if step(&mut state.data.session, &mut input) {
        state.pane.set_chat_input(&cursor, input);
    }
    state.data.autosave_session();
}

/// Send a reply from the chat of the viewed checkpoint. A locked checkpoint keeps the cursor.
fn submit_reply(state: &mut AppState, reply: Reply) {
    if state.data.streaming.is_streaming() {
        return;
    }
    if state
        .data
        .session
        .is_locked(state.pane.shown().checkpoint())
    {
        tracing::warn!("this checkpoint is locked: branch from it in the hub");
        return;
    }
    if !adopt(state) {
        return;
    }
    if let Reply::Message { text } = &reply
        && text.trim().is_empty()
    {
        return;
    }
    if start_round(state, reply) {
        let cursor = state.data.session.cursor.clone();
        state.pane.clear_draft(&cursor);
    }
}

/// Start a round that answers the current `Awaiting` of the session.
/// Returns false when the engine rejects the reply, or when the active checkpoint is locked.
fn start_round(state: &mut AppState, reply: Reply) -> bool {
    let session = &state.data.session;
    if session.active_locked() {
        tracing::warn!("the active checkpoint is locked: branch from it in the hub");
        return false;
    }
    let mut prompt = PromptInput::new(
        session.active_game_mode().clone(),
        session.awaiting().clone(),
        reply,
        session.active_chat(None).into_iter().cloned().collect(),
        session.active_campaign().clone(),
        serde_json::to_value(session.prompt_facts()).expect("prompt facts serialize to JSON"),
    );
    if let Some(record) = session.patient_record() {
        prompt = prompt.with_extra_context(record);
    }
    let input = state.pane.chat_input(&session.cursor).to_string();
    let result = state
        .data
        .streaming
        .begin_streaming(prompt, input, state.harness.clone());
    match result {
        Ok(()) => true,
        Err(err) => {
            tracing::warn!("cannot start round: {err}");
            record_fault(state, err.to_string());
            false
        }
    }
}

/// A checkpoint op of the agent moved the cursor away from `old`. A shown chat of `old`
/// follows the cursor. No other pane follows. Alt+Left goes back to the old chat.
/// The draft of `old` goes: its chat is locked now.
fn follow_chat(state: &mut AppState, old: CheckpointId) {
    state.pane.clear_draft(&old);
    if *state.pane.shown() != Pane::Chat(old) {
        return;
    }
    state.pane.close_find();
    state
        .pane
        .show(Pane::Chat(state.data.session.cursor.clone()));
}

/// After a committed round: a failed round starts a recovery round at once when
/// the engine allows it. Else the user decides: retry or undo.
/// Stale choice marks never survive a commit: a fresh `Awaiting` starts fresh.
fn after_round(state: &mut AppState) {
    let cursor = state.data.session.cursor.clone();
    state.pane.reset_choice(&cursor);
    if let Awaiting::Recover { auto, failures, .. } = state.data.session.awaiting() {
        if !auto {
            tracing::warn!("recovery waits for the user after {failures} failed rounds");
            return;
        }
        start_round(state, Reply::Continue);
    }
}

/// The menu greys out Open while a round streams. The check here is a fallback.
fn enter_session(state: &mut AppState, key: SessionKey) {
    if state.data.session_key.as_ref().is_some_and(|sk| sk == &key) {
        state.popup = None;
        state
            .pane
            .show(Pane::Chat(state.data.session.cursor.clone()));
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

    state.popup = None;
    state.data.session_key = if is_anon { None } else { Some(key) };
    state.data.session = session;
    state.data.streaming.reset();
    state.remember_session();
    state.pane = PaneState::new(Pane::Hub(state.data.session.cursor.clone()));
    tracing::info!(
        "Session entered: {}",
        state
            .data
            .session_key
            .as_ref()
            .map_or("<anonymous session>", |v| v)
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Edit;
    use crate::action::Select;
    use crate::pane::ViewStatus;
    use crate::pane::status::StaleReason;
    use crate::session::checkpoint::tests::{completed, round};
    use crate::session::checkpoint::{Node, NodeKind};
    use myte_core::campaign::Campaign;
    use myte_core::entry::Stored;
    use myte_core::lore::LoreId;
    use myte_core::lore::{Character, Item};
    use myte_dm::config::Config;
    use myte_dm::provider::ProviderChoice;
    use myte_dm::session::{Awaiting, FailureCause, GameMode, Reply};
    use myte_dm::tools::WorkerId;

    /// Tests that touch the environment serialize through this lock:
    /// `set_var` must never race an environment reader in another test.
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Build the app with a dummy offline harness.
    fn app() -> AppState {
        app_with_events().0
    }

    /// Build the app with a dummy offline harness, and keep the receiver of its round events.
    fn app_with_events() -> (
        AppState,
        tokio::sync::mpsc::UnboundedReceiver<TaggedRoundEvent>,
    ) {
        let mut harness = Harness::new(Config {
            provider_choice: ProviderChoice::Ollama,
            base_url: "http://127.0.0.1:11434".into(),
            api_key: "unused".into(),
            master_model_id: "unused".into(),
            worker_model_id: "unused".into(),
            scout_model_id: "unused".into(),
            master_thinking: Default::default(),
            worker_thinking: Default::default(),
            scout_thinking: Default::default(),
        })
        .unwrap();
        let templates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates");
        crate::app::load_templates_from(&mut harness, &templates);
        let (event_pipe, rx) = tokio::sync::mpsc::unbounded_channel();
        let (task_pipe, _task_rx) = tokio::sync::mpsc::unbounded_channel();
        let state = AppState::new(harness, event_pipe, task_pipe, ClientConfig::default()).unwrap();
        (state, rx)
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

    /// The hub of the cursor checkpoint.
    fn hub(state: &AppState) -> Pane {
        Pane::Hub(state.data.session.cursor.clone())
    }

    /// The chat draft of the cursor checkpoint.
    fn input(state: &AppState) -> &str {
        state.pane.chat_input(&state.data.session.cursor)
    }

    fn set_input(state: &mut AppState, text: &str) {
        let cursor = state.data.session.cursor.clone();
        state.pane.set_chat_input(&cursor, text.to_string());
    }

    /// Hub -> menu -> Open.
    fn open_picker(state: &mut AppState) {
        state.on_action(Action::Global(Global::Close));
        state.on_action(Action::Edit(Edit::Type('2')));
        assert_eq!(open_menu(state), Some((Some(Sub::Open), false)));
    }

    /// The open sub-menu of the menu popup, and whether it is standalone.
    fn open_menu(state: &AppState) -> Option<(Option<Sub>, bool)> {
        match &state.popup {
            Some(Popup::Menu(menu)) => Some((menu.sub().map(SubMenu::kind), menu.is_standalone())),
            _ => None,
        }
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
    fn a_confirmed_delete_moves_the_session_file_to_the_trash_dir() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_delete_test");

        let mut state = app();
        persistence::save_session(&state.data.session, "gone").unwrap();
        open_picker(&mut state);
        for ch in "gone".chars() {
            state.on_action(Action::Edit(Edit::Type(ch)));
        }
        state.on_action(Action::Delete);
        assert!(persistence::session_exists("gone"));
        state.on_action(Action::Submit);

        assert!(!persistence::session_exists("gone"));
        assert!(!state.data.session_dir.iter().any(|item| item.key == "gone"));
        assert_eq!(open_menu(&state), Some((Some(Sub::Open), false)));
        let trash = std::env::temp_dir().join("myte_tui_delete_test/myte/sessions/.deleted");
        assert!(trash.join("gone.json").exists());
    }

    /// Start a round on a dummy offline harness, with a typed message.
    fn start_draft(state: &mut AppState) {
        let prompt = PromptInput::new(
            GameMode::Edit,
            Awaiting::Message,
            Reply::Message {
                text: "draft".to_string(),
            },
            vec![],
            Campaign::default(),
            serde_json::Value::Null,
        );
        state
            .data
            .streaming
            .begin_streaming(prompt, "draft".to_string(), state.harness.clone())
            .unwrap();
    }

    #[tokio::test]
    async fn an_aborted_round_commits_a_fault_node_only() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_abort_test");

        let mut state = app();
        start_draft(&mut state);
        let generation = state.data.streaming.generation;

        state.on_round_event(TaggedRoundEvent {
            generation,
            event: RoundEvent::Abort {
                message: "no engine".to_string(),
            },
        });

        assert!(!state.data.streaming.is_streaming());
        assert_eq!(input(&state), "draft");
        let (_, checkpoint) = state.data.session.active_checkpoint();
        assert!(checkpoint.chat(None).is_empty());
        assert!(matches!(
            checkpoint.nodes().last().map(Node::kind),
            Some(NodeKind::Fault { .. })
        ));
        assert_eq!(checkpoint.failure(), Some("no engine"));
    }

    #[tokio::test]
    async fn events_of_a_stale_round_are_dropped() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_stale_test");

        let mut state = app();
        start_draft(&mut state);
        let generation = state.data.streaming.generation;
        let end = |generation| TaggedRoundEvent {
            generation,
            event: RoundEvent::Stream(StreamEvent::End {
                output: crate::state::streaming::tests::output(
                    myte_dm::session::RoundEnd::Completed { op: None },
                    Awaiting::Message,
                ),
            }),
        };

        state.on_round_event(end(generation - 1));
        assert!(state.data.streaming.is_streaming());
        assert!(state.data.session.is_empty());

        state.on_round_event(end(generation));
        assert!(!state.data.streaming.is_streaming());
        assert!(!state.data.session.is_empty());
    }

    fn commit_failed_round(state: &mut AppState, cause: FailureCause) {
        let end = myte_dm::session::RoundEnd::Failed {
            message: "boom".to_string(),
            cause,
        };
        let next = state.data.session.awaiting().next(&end);
        state.data.session.append_round(round(end, next));
    }

    #[tokio::test]
    async fn a_failed_round_starts_recovery_while_the_engine_allows_it() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_recovery_test");

        let mut state = app();
        for _ in 0..FailureCause::Transient.auto_recoveries() {
            commit_failed_round(&mut state, FailureCause::Transient);
            after_round(&mut state);
            assert!(state.data.streaming.is_streaming());
            state.data.streaming.reset();
        }

        commit_failed_round(&mut state, FailureCause::Transient);
        after_round(&mut state);
        assert!(!state.data.streaming.is_streaming());
    }

    #[tokio::test]
    #[expect(
        clippy::await_holding_lock,
        reason = "ENV_LOCK serializes environment access across test threads, each test has its own runtime"
    )]
    async fn an_interrupted_round_commits_and_awaits_a_follow_up() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_interrupt_test");

        let (mut state, mut rx) = app_with_events();
        assert!(start_round(&mut state, Reply::Continue));
        // The test runtime has one thread: the round task has not run yet.
        interrupt_streaming(&mut state);
        assert!(state.data.streaming.interrupt.is_none());

        while state.data.streaming.is_streaming() {
            let event = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
                .await
                .expect("the round must end after an interrupt")
                .unwrap();
            state.on_round_event(event);
        }

        assert!(matches!(state.data.session.awaiting(), Awaiting::FollowUp));
        assert!(input(&state).is_empty());
        let chat = state.data.session.active_chat(None);
        assert!(matches!(
            chat.first(),
            Some(myte_dm::message::Message::User { .. })
        ));
    }

    #[tokio::test]
    async fn a_setup_failure_waits_for_the_user() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_recovery_setup_test");

        let mut state = app();
        commit_failed_round(&mut state, FailureCause::Setup);
        after_round(&mut state);

        assert!(!state.data.streaming.is_streaming());
    }

    #[tokio::test]
    async fn a_round_that_does_not_fail_starts_nothing() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_recovery_clear_test");

        let mut state = app();
        after_round(&mut state);

        assert!(!state.data.streaming.is_streaming());
    }

    #[test]
    fn hub_key_stamps_the_checkpoint_and_opens_a_branch() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_checkpoint_test");

        let mut state = app();
        assert_eq!(state.pane.shown(), &hub(&state));
        let root = state.data.session.cursor.clone();

        state.on_action(Action::Edit(Edit::Type('c')));
        assert!(matches!(state.popup, Some(Popup::CreateBranch(..))));

        let type_text = |state: &mut AppState, text: &str| {
            for ch in text.chars() {
                state.on_action(Action::Edit(Edit::Type(ch)));
            }
        };
        state.on_action(Action::Select(Select::Down));
        state.on_action(Action::Submit);
        state.on_action(Action::Submit);
        assert!(state.popup.is_some(), "a stamp is required");

        type_text(&mut state, "At the gate");
        state.on_action(Action::Global(Global::Close));
        assert!(state.popup.is_some(), "Esc goes back to the mode step");
        state.on_action(Action::Submit);
        state.on_action(Action::Submit);

        assert!(state.popup.is_none());
        assert_eq!(state.data.session.tree[&root].stamp(), Some("At the gate"));
        assert_eq!(
            state.pane.shown(),
            &hub(&state),
            "the hub moves to the child"
        );
        let (_, child) = state.data.session.active_checkpoint();
        assert_eq!(child.parent.as_ref(), Some(&root));
        assert!(matches!(child.mode, GameMode::Play));
        assert!(matches!(
            state.data.session.awaiting(),
            Awaiting::Kickoff { context, message, author: Author::Engine }
                if context.is_empty() && message.as_deref() == Some(BRANCH_KICKOFF)
        ));

        state.pane.show(Pane::Hub(root.clone()));
        state.on_action(Action::Edit(Edit::Type('c')));
        state.on_action(Action::Submit);
        assert!(
            state.popup.is_none(),
            "a locked checkpoint creates in one step"
        );
        assert_eq!(state.data.session.tree[&root].stamp(), Some("At the gate"));
        let (_, branch) = state.data.session.active_checkpoint();
        assert_eq!(branch.parent.as_ref(), Some(&root));
        assert!(
            matches!(branch.mode, GameMode::Edit),
            "the popup starts on the mode of root"
        );
    }

    #[test]
    fn del_in_the_hub_deletes_a_leaf_after_a_confirm() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_delete_checkpoint_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        state.data.session.append_round(completed());
        state.data.session.create_checkpoint(
            GameMode::Edit,
            "Done".to_string(),
            None,
            Author::User,
        );
        let child = state.data.session.cursor.clone();
        state.data.session.append_round(completed());
        state.pane.show(Pane::Chat(child.clone()));
        state.pane.show(Pane::Hub(root.clone()));
        state.on_action(Action::Delete);
        assert!(state.popup.is_none(), "a locked checkpoint stays");

        state.pane.show(Pane::Hub(child.clone()));
        state.on_action(Action::Delete);
        assert!(matches!(state.popup, Some(Popup::Confirm(..))));
        state.on_action(Action::Edit(Edit::Type('n')));
        assert!(state.popup.is_none());
        assert!(state.data.session.tree.contains_key(&child));

        state.on_action(Action::Delete);
        state.on_action(Action::Submit);
        assert!(state.popup.is_none());
        assert!(!state.data.session.tree.contains_key(&child));
        assert_eq!(state.data.session.cursor, root);
        assert!(!state.data.session.active_locked());
        assert_eq!(state.pane.shown(), &Pane::Hub(root.clone()));
        while state.pane.back() {
            assert_ne!(state.pane.shown().checkpoint(), &child);
        }

        let saved = persistence::load_session(state.data.save_as()).unwrap();
        assert_eq!(saved.tree.len(), 1);
    }

    #[test]
    fn del_in_the_hub_deletes_an_empty_branch_at_once() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_delete_empty_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        state.on_action(Action::Edit(Edit::Type('c')));
        state.on_action(Action::Submit);
        for ch in "At the gate".chars() {
            state.on_action(Action::Edit(Edit::Type(ch)));
        }
        state.on_action(Action::Submit);
        let child = state.data.session.cursor.clone();
        assert_eq!(state.pane.shown(), &Pane::Hub(child.clone()));

        state.on_action(Action::Delete);
        assert!(state.popup.is_none());
        assert_eq!(state.data.session.tree.len(), 1);
        assert_eq!(state.pane.shown(), &Pane::Hub(root.clone()));

        state.pane.show(Pane::Chat(root));
        state.on_action(Action::Global(Global::Undo));
        assert_eq!(state.data.session.active_checkpoint().1.stamp(), None);
        assert!(matches!(
            state.data.session.awaiting(),
            Awaiting::Kickoff { .. }
        ));
    }

    #[test]
    fn del_on_the_root_deletes_the_session() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_delete_root_test");

        let mut state = app();
        state.data.session_key = Some("doomed".to_string());
        state.data.session.append_round(completed());
        state.data.autosave_session();
        assert!(persistence::session_exists("doomed"));
        let old = state.data.session.identity();

        state.on_action(Action::Delete);
        assert!(matches!(state.popup, Some(Popup::Confirm(..))));
        state.on_action(Action::Edit(Edit::Type('y')));

        assert!(state.popup.is_none());
        assert!(!persistence::session_exists("doomed"));
        let trash = std::env::temp_dir().join("myte_tui_delete_root_test/myte/sessions/.deleted");
        assert!(trash.join("doomed.json").exists());
        assert_eq!(state.data.session_key.as_deref(), Some("doomed"));
        assert_ne!(state.data.session.identity(), old);
        assert!(state.data.session.is_empty());
        assert_eq!(state.pane.shown(), &hub(&state));
    }

    #[test]
    fn f12_refers_the_viewed_checkpoint_to_the_doctor() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_doctor_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        let end = myte_dm::session::RoundEnd::Failed {
            message: "boom".to_string(),
            cause: FailureCause::Setup,
        };
        let next = Awaiting::Message.next(&end);
        state.data.session.append_round(round(end, next));
        state.data.show_console = true;

        state.on_action(Action::Global(Global::Doctor));

        assert!(!state.data.show_console);
        assert_eq!(
            state.data.session.tree[&root].stamp(),
            Some("Referred: failure")
        );
        let (child_id, child) = state.data.session.active_checkpoint();
        assert_eq!(child.parent.as_ref(), Some(&root));
        assert!(matches!(child.mode, GameMode::Debug));
        assert_eq!(state.pane.shown(), &Pane::Chat(child_id.clone()));
        let expected = referral(&state.data.session.tree[&root]).message;
        assert!(matches!(
            state.data.session.awaiting(),
            Awaiting::Kickoff { message: Some(message), author: Author::Engine, .. }
                if *message == expected
        ));
        let record = state.data.session.patient_record().unwrap();
        assert!(record.contains("- Last failure: boom"));
    }

    #[tokio::test]
    async fn f12_waits_while_a_round_streams() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_doctor_wait_test");

        let mut state = app();
        start_draft(&mut state);
        state.on_action(Action::Global(Global::Doctor));
        assert_eq!(state.data.session.tree.len(), 1);
        assert!(!state.data.session.active_locked());
    }

    #[test]
    fn hub_keys_view_checkpoints_and_never_move_the_cursor() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_navigation_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        state.data.session.create_checkpoint(
            GameMode::Edit,
            "Done".to_string(),
            None,
            Author::User,
        );
        let child = state.data.session.cursor.clone();
        assert_eq!(state.pane.shown(), &Pane::Hub(root.clone()));

        state.on_action(Action::Select(Select::Right));
        assert_eq!(state.pane.shown(), &Pane::Hub(child.clone()));
        state.on_action(Action::Select(Select::Left));
        assert_eq!(state.pane.shown(), &Pane::Hub(root.clone()));
        state.on_action(Action::Global(Global::Back));
        assert_eq!(
            state.pane.shown(),
            &Pane::Hub(root.clone()),
            "hub steps add no history"
        );

        state.on_action(Action::Submit);
        assert_eq!(state.pane.shown(), &Pane::Chat(root));
        assert_eq!(state.data.session.cursor, child);
    }

    #[test]
    fn back_returns_to_the_timeline_that_the_user_left() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_anchor_back_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        state.on_action(Action::Global(Global::ToggleAgentView));
        assert_eq!(state.pane.shown(), &Pane::Timeline(root.clone()));
        state.on_action(Action::Global(Global::Close));
        state.data.session.create_checkpoint(
            GameMode::Edit,
            "Done".to_string(),
            None,
            Author::User,
        );

        state.on_action(Action::Global(Global::Back));
        assert_eq!(state.pane.shown(), &Pane::Timeline(root));
    }

    #[test]
    fn tab_goes_from_the_hub_to_the_timeline_then_swaps_it_with_the_agents() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_toggle_timeline_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        state.on_action(Action::Global(Global::Close));
        state.on_action(Action::Global(Global::ToggleAgentView));
        assert_eq!(state.pane.shown(), &hub(&state), "the menu keeps the pane");
        state.on_action(Action::Global(Global::Close));

        state.on_action(Action::Global(Global::ToggleAgentView));
        assert_eq!(state.pane.shown(), &Pane::Timeline(root.clone()));
        state.on_action(Action::Global(Global::ToggleAgentView));
        assert_eq!(state.pane.shown(), &Pane::Agents(root.clone()));
        state.on_action(Action::Global(Global::ToggleAgentView));
        assert_eq!(state.pane.shown(), &Pane::Timeline(root.clone()));

        state.pane.show(Pane::Worker(root.clone(), WorkerId::new()));
        state.on_action(Action::Global(Global::ToggleAgentView));
        assert_eq!(state.pane.shown(), &Pane::Timeline(root.clone()));

        state.pane.show(Pane::Chat(root.clone()));
        state.on_action(Action::Global(Global::ShowAgents));
        assert_eq!(state.pane.shown(), &Pane::Agents(root));
    }

    #[tokio::test]
    #[expect(
        clippy::await_holding_lock,
        reason = "ENV_LOCK serializes environment access across test threads, each test has its own runtime"
    )]
    async fn undo_while_streaming_ends_where_interrupt_and_undo_end() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_undo_test");

        #[derive(Clone, Copy)]
        enum Keys {
            Undo,
            InterruptThenUndo,
            InterruptWaitUndo,
        }

        async fn run(keys: Keys) -> AppState {
            let (mut state, mut rx) = app_with_events();
            state.data.session.append_round(completed());
            set_input(&mut state, "hello");
            submit_reply(
                &mut state,
                Reply::Message {
                    text: "hello".to_string(),
                },
            );
            assert!(state.data.streaming.is_streaming());
            assert!(input(&state).is_empty());

            if !matches!(keys, Keys::Undo) {
                state.on_action(Action::Global(Global::Interrupt));
            }
            if matches!(keys, Keys::InterruptWaitUndo) {
                while state.data.streaming.is_streaming() {
                    let event = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
                        .await
                        .expect("the round must end after an interrupt")
                        .unwrap();
                    state.on_round_event(event);
                }
                assert_eq!(state.data.session.active_checkpoint().1.nodes().len(), 2);
            }
            state.on_action(Action::Global(Global::Undo));
            state
        }

        for keys in [Keys::Undo, Keys::InterruptThenUndo, Keys::InterruptWaitUndo] {
            let state = run(keys).await;
            assert!(!state.data.streaming.is_streaming());
            assert_eq!(input(&state), "hello");
            assert_eq!(state.data.session.active_checkpoint().1.nodes().len(), 1);
            assert!(matches!(state.data.session.awaiting(), Awaiting::Message));
        }
    }

    #[tokio::test]
    async fn redo_does_nothing_while_streaming() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_redo_streaming_test");

        let mut state = app();
        state.data.session.append_round(completed());
        state.data.session.undo(&mut String::new());
        start_draft(&mut state);

        state.on_action(Action::Global(Global::Redo));

        assert!(state.data.streaming.is_streaming());
        let (_, checkpoint) = state.data.session.active_checkpoint();
        assert!(checkpoint.nodes().is_empty());
        assert_eq!(checkpoint.undone().len(), 1);
    }

    #[tokio::test]
    async fn undo_and_redo_swap_the_chat_input_with_the_round() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_undo_input_test");

        let mut state = app();
        start_draft(&mut state);
        state.on_round_event(TaggedRoundEvent {
            generation: state.data.streaming.generation,
            event: RoundEvent::Stream(StreamEvent::End {
                output: crate::state::streaming::tests::output(
                    myte_dm::session::RoundEnd::Completed { op: None },
                    Awaiting::Message,
                ),
            }),
        });
        set_input(&mut state, "next idea");

        state.on_action(Action::Global(Global::Undo));
        assert_eq!(input(&state), "draft");

        set_input(&mut state, "draft, edited");
        state.on_action(Action::Global(Global::Redo));
        assert_eq!(input(&state), "next idea");

        state.on_action(Action::Global(Global::Undo));
        assert_eq!(input(&state), "draft, edited");
    }

    fn lore_app() -> (AppState, myte_core::lore::LoreId, myte_core::lore::LoreId) {
        let mut state = app();
        let (campaign, ferryman, bell) = crate::testing::lorebook();
        state.data.session = Session::new(Box::new(campaign));
        state.pane = PaneState::new(hub(&state));
        (state, ferryman, bell)
    }

    fn inspect(state: &AppState, id: LoreId) -> Pane {
        let session = &state.data.session;
        Pane::Inspect(LoreAnchor::head(session, &session.cursor, id))
    }

    fn search_and_enter(state: &mut AppState, query: &str) {
        state.on_action(Action::Global(Global::Find));
        for ch in query.chars() {
            state.on_action(Action::Edit(Edit::Type(ch)));
        }
        state.on_action(Action::Submit);
    }

    #[test]
    fn ctrl_f_on_the_hub_searches_lore_and_enter_inspects() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_lore_search_test");

        let (mut state, ferryman, bell) = lore_app();
        assert_eq!(state.pane.shown(), &hub(&state));
        state.on_action(Action::Global(Global::Find));
        assert!(matches!(state.popup, Some(Popup::Search(..))));
        state.on_action(Action::Global(Global::Find));
        assert!(state.popup.is_none(), "Ctrl+F closes the search");

        search_and_enter(&mut state, "brannoc");
        assert!(state.popup.is_none());
        assert_eq!(state.pane.shown(), &inspect(&state, ferryman));

        search_and_enter(&mut state, "bell");
        assert_eq!(state.pane.shown(), &inspect(&state, bell));

        state.on_action(Action::Global(Global::Close));
        assert_eq!(state.pane.shown(), &hub(&state), "Esc zooms out");
    }

    #[test]
    fn back_walks_the_inspected_entries_and_the_zoom_out() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_history_test");

        let (mut state, ferryman, bell) = lore_app();
        search_and_enter(&mut state, "brannoc");
        search_and_enter(&mut state, "bell");
        state.on_action(Action::Global(Global::Close));

        state.on_action(Action::Global(Global::Back));
        assert_eq!(state.pane.shown(), &inspect(&state, bell.clone()));
        state.on_action(Action::Global(Global::Back));
        assert_eq!(state.pane.shown(), &inspect(&state, ferryman));
        state.on_action(Action::Global(Global::Back));
        assert_eq!(state.pane.shown(), &hub(&state));
        state.on_action(Action::Global(Global::Forward));
        state.on_action(Action::Global(Global::Forward));
        assert_eq!(state.pane.shown(), &inspect(&state, bell));
    }

    #[test]
    fn a_popup_keeps_the_pane_history_inert() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_history_popup_test");

        let (mut state, ferryman, _) = lore_app();
        search_and_enter(&mut state, "brannoc");
        state.on_action(Action::Global(Global::Find));
        state.on_action(Action::Global(Global::Back));
        assert_eq!(state.pane.shown(), &inspect(&state, ferryman));
        assert!(state.popup.is_some());
    }

    fn view_status(state: &mut AppState) -> ViewStatus {
        state.pane.sync(&state.data.session);
        state.pane.status(&state.data.session)
    }

    /// Commit a round that changes the active campaign.
    fn edit_campaign(state: &mut AppState, change: impl FnOnce(&mut Campaign)) {
        let mut campaign = state.data.session.active_campaign().clone();
        change(&mut campaign);
        state.data.session.append_round(crate::session::Round {
            campaign: Some(Box::new(campaign)),
            ..completed()
        });
    }

    fn character(id: &LoreId) -> myte_core::id::Id<Character> {
        match id {
            LoreId::Character(id) => id.clone(),
            _ => panic!("{id} is no character"),
        }
    }

    fn stale(reason: StaleReason, jump: Option<Pane>) -> ViewStatus {
        ViewStatus {
            stale: Some(reason),
            jump,
        }
    }

    #[test]
    fn inspect_moves_to_the_head_when_the_entry_reads_the_same() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_inspect_same_test");

        let (mut state, ferryman, bell) = lore_app();
        search_and_enter(&mut state, "brannoc");
        let seed = inspect(&state, ferryman.clone());
        edit_campaign(&mut state, |campaign| {
            let LoreId::Item(bell) = &bell else {
                unreachable!()
            };
            Item::find_mut(bell, campaign).unwrap().description = Some("Cracked.".into());
        });
        assert_ne!(state.pane.shown(), &inspect(&state, ferryman.clone()));

        assert_eq!(view_status(&mut state), ViewStatus::CURRENT);
        assert_eq!(state.pane.shown(), &inspect(&state, ferryman));
        assert_ne!(state.pane.shown(), &seed);
        state.on_action(Action::Global(Global::Back));
        assert_eq!(state.pane.shown(), &hub(&state), "the move adds no history");
    }

    #[test]
    fn inspect_goes_stale_when_the_entry_changes() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_inspect_changed_test");

        let (mut state, ferryman, _) = lore_app();
        search_and_enter(&mut state, "brannoc");
        let seed = inspect(&state, ferryman.clone());
        edit_campaign(&mut state, |campaign| {
            Character::find_mut(&character(&ferryman), campaign)
                .unwrap()
                .description = Some("A rested ferryman.".into());
        });
        let head = inspect(&state, ferryman.clone());

        assert_eq!(
            view_status(&mut state),
            stale(StaleReason::Changed, Some(head.clone()))
        );
        assert_eq!(state.pane.shown(), &seed);
        state.on_action(Action::Global(Global::JumpActive));
        assert_eq!(state.pane.shown(), &head);
        state.on_action(Action::Global(Global::Back));
        assert_eq!(state.pane.shown(), &seed);
    }

    #[test]
    fn inspect_of_a_removed_entry_has_no_jump() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_inspect_removed_test");

        let (mut state, ferryman, _) = lore_app();
        search_and_enter(&mut state, "brannoc");
        let seed = inspect(&state, ferryman.clone());
        edit_campaign(&mut state, |campaign| {
            Character::remove(&character(&ferryman), campaign).unwrap();
        });

        assert_eq!(view_status(&mut state), stale(StaleReason::Removed, None));
        state.on_action(Action::Global(Global::JumpActive));
        assert_eq!(state.pane.shown(), &seed);
    }

    #[test]
    fn inspect_of_an_undone_version_is_current_again_after_redo() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_inspect_undone_test");

        let (mut state, ferryman, _) = lore_app();
        edit_campaign(&mut state, |campaign| {
            Character::find_mut(&character(&ferryman), campaign)
                .unwrap()
                .description = Some("A rested ferryman.".into());
        });
        search_and_enter(&mut state, "brannoc");
        let edited = inspect(&state, ferryman.clone());
        state.data.session.undo(&mut String::new());
        let seed = inspect(&state, ferryman.clone());

        assert_eq!(
            view_status(&mut state),
            stale(StaleReason::Undone, Some(seed))
        );
        state.data.session.redo(&mut String::new());
        assert_eq!(view_status(&mut state), ViewStatus::CURRENT);
        assert_eq!(state.pane.shown(), &edited);
    }

    #[test]
    fn inspect_takes_no_undo_or_redo() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_inspect_undo_test");

        let (mut state, ferryman, _) = lore_app();
        state.data.session.append_round(completed());
        state.data.session.append_round(completed());
        state.data.session.undo(&mut String::new());
        search_and_enter(&mut state, "brannoc");

        state.on_action(Action::Global(Global::Undo));
        state.on_action(Action::Global(Global::Redo));
        let (_, checkpoint) = state.data.session.active_checkpoint();
        assert_eq!(checkpoint.nodes().len(), 1);
        assert_eq!(checkpoint.undone().len(), 1);
        assert_eq!(state.pane.shown(), &inspect(&state, ferryman));
        let hints = screen(&mut state);
        let hints = hints.lines().last().unwrap();
        assert!(!hints.contains("Z:") && !hints.contains("Y:"), "{hints}");
    }

    #[test]
    fn ctrl_g_takes_a_stale_worker_view_to_the_active_chat() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_jump_worker_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        let worker = Pane::Worker(root.clone(), WorkerId::new());
        state.pane.show(worker.clone());
        assert_eq!(view_status(&mut state), ViewStatus::CURRENT);
        state.data.session.create_checkpoint(
            GameMode::Edit,
            "Done".to_string(),
            None,
            Author::User,
        );
        let child = state.data.session.cursor.clone();

        state.on_action(Action::Global(Global::JumpActive));
        assert_eq!(state.pane.shown(), &Pane::Chat(child));
        state.on_action(Action::Global(Global::Back));
        assert_eq!(state.pane.shown(), &worker);

        state.data.session.move_cursor(&root);
        assert_eq!(view_status(&mut state), stale(StaleReason::Locked, None));
        state.on_action(Action::Global(Global::JumpActive));
        assert_eq!(state.pane.shown(), &worker);
    }

    /// Draw the app on a screen of 100 by 30 cells.
    fn screen(state: &mut AppState) -> String {
        let screen = crate::testing::draw(100, 30, |frame| crate::ui::render(frame, state));
        crate::testing::text(&screen)
    }

    /// The bottom border of the pane.
    fn bottom_border(state: &mut AppState) -> String {
        screen(state).lines().nth(28).unwrap().to_string()
    }

    #[test]
    fn the_tip_shows_on_the_border_of_a_stale_view_only() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_tip_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        state.pane.show(Pane::Chat(root));
        assert!(!bottom_border(&mut state).contains("Ctrl+G"));

        state.data.session.create_checkpoint(
            GameMode::Edit,
            "Done".to_string(),
            None,
            Author::User,
        );
        let border = bottom_border(&mut state);
        assert!(border.contains("Locked · Ctrl+G: Active"), "{border}");
    }

    #[test]
    fn a_locked_chat_changes_nothing() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_locked_chat_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        state.data.session.append_round(completed());
        state.data.session.create_checkpoint(
            GameMode::Edit,
            "Done".to_string(),
            None,
            Author::User,
        );
        let child = state.data.session.cursor.clone();

        state.pane.show(Pane::Chat(root.clone()));
        state.on_action(Action::Edit(Edit::Type('x')));
        state.on_action(Action::Submit);
        state.on_action(Action::Global(Global::Undo));
        Effect::SendReply(Reply::Message {
            text: "hi".to_string(),
        })
        .apply(&mut state);

        assert!(!state.data.streaming.is_streaming());
        assert_eq!(state.data.session.cursor, child);
        assert!(state.pane.chat_input(&root).is_empty());
        assert_eq!(state.data.session.tree[&root].nodes().len(), 2);

        let screen = screen(&mut state);
        assert!(screen.contains("This checkpoint is locked."), "{screen}");
        let hints = screen.lines().last().unwrap();
        assert!(hints.contains("Ctrl+G: Active"), "{hints}");

        state.on_action(Action::Global(Global::JumpActive));
        assert_eq!(state.pane.shown(), &Pane::Chat(child));
    }

    #[test]
    fn writes_from_another_open_checkpoint_move_the_cursor_there_first() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_adopt_test");

        let mut state = app();
        let session = &mut state.data.session;
        let root = session.cursor.clone();
        session.create_checkpoint(GameMode::Edit, "Fork".to_string(), None, Author::User);
        let a = session.cursor.clone();
        session.append_round(completed());
        session.move_cursor(&root);
        session.create_checkpoint(GameMode::Edit, "Fork".to_string(), None, Author::User);
        let b = session.cursor.clone();
        session.append_round(completed());

        state.pane.show(Pane::Chat(a.clone()));
        assert_eq!(
            view_status(&mut state),
            ViewStatus {
                stale: None,
                jump: Some(Pane::Chat(b.clone())),
            }
        );
        state.on_action(Action::Edit(Edit::Type('x')));
        assert_eq!(state.pane.chat_input(&a), "x");
        assert!(
            state.pane.chat_input(&b).is_empty(),
            "each chat has its own draft"
        );

        state.on_action(Action::Global(Global::Undo));
        assert_eq!(state.data.session.cursor, a);
        let tree = &state.data.session.tree;
        assert!(tree[&a].nodes().is_empty());
        assert_eq!(tree[&b].nodes().len(), 1);
        assert_eq!(view_status(&mut state), ViewStatus::CURRENT);
    }

    #[tokio::test]
    async fn writes_wait_while_a_round_streams_elsewhere() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_adopt_streaming_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        state.data.session.append_round(completed());
        state.data.session.create_checkpoint(
            GameMode::Edit,
            "Done".to_string(),
            None,
            Author::User,
        );
        let child = state.data.session.cursor.clone();
        state.data.session.move_cursor(&root);
        state.data.session.create_checkpoint(
            GameMode::Edit,
            "Done".to_string(),
            None,
            Author::User,
        );
        start_draft(&mut state);

        state.pane.show(Pane::Hub(child.clone()));
        state.on_action(Action::Edit(Edit::Type('c')));
        assert!(state.popup.is_none());
        assert_ne!(state.data.session.cursor, child);
        assert!(state.data.streaming.is_streaming());
    }

    /// Run a round that ends with a checkpoint op. Returns the new cursor.
    fn agent_checkpoint(state: &mut AppState) -> CheckpointId {
        let old = state.data.session.cursor.clone();
        start_draft(state);
        let op = myte_dm::session::SessionOp::Checkpoint {
            stamp: "At the gate".to_string(),
            message: None,
            author: "Lore Master".to_string(),
            game_mode: None,
        };
        let end = myte_dm::session::RoundEnd::Completed { op: Some(op) };
        let next = Awaiting::Message.next(&end);
        state.on_round_event(TaggedRoundEvent {
            generation: state.data.streaming.generation,
            event: RoundEvent::Stream(StreamEvent::End {
                output: crate::state::streaming::tests::output(end, next),
            }),
        });
        let new = state.data.session.cursor.clone();
        assert_ne!(new, old);
        new
    }

    #[tokio::test]
    async fn the_chat_follows_an_agent_checkpoint() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_chat_follow_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        state.pane.show(Pane::Chat(root.clone()));
        state.pane.toggle_find();
        set_input(&mut state, "half a thought");

        let child = agent_checkpoint(&mut state);
        assert_eq!(state.pane.shown(), &Pane::Chat(child));
        assert!(!state.pane.find_open());
        assert!(input(&state).is_empty());
        assert!(state.pane.chat_input(&root).is_empty());
        assert_eq!(view_status(&mut state), ViewStatus::CURRENT);

        state.on_action(Action::Global(Global::Back));
        assert_eq!(state.pane.shown(), &Pane::Chat(root));
    }

    #[tokio::test]
    async fn only_the_chat_of_the_old_cursor_follows() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_chat_no_follow_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        state.pane.show(Pane::Timeline(root.clone()));
        agent_checkpoint(&mut state);
        assert_eq!(state.pane.shown(), &Pane::Timeline(root.clone()));

        let child = state.data.session.cursor.clone();
        state.data.session.move_cursor(&root);
        state.data.session.create_checkpoint(
            GameMode::Edit,
            "Fork".to_string(),
            None,
            Author::User,
        );
        state.pane.show(Pane::Chat(child.clone()));
        agent_checkpoint(&mut state);
        assert_eq!(state.pane.shown(), &Pane::Chat(child));
    }

    #[tokio::test]
    async fn an_agent_checkpoint_keeps_the_hub_on_its_checkpoint() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_hub_selection_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        screen(&mut state);
        assert_eq!(view_status(&mut state), ViewStatus::CURRENT);
        let child = agent_checkpoint(&mut state);

        assert_eq!(state.pane.shown(), &Pane::Hub(root.clone()));
        assert_eq!(
            view_status(&mut state),
            stale(StaleReason::Locked, Some(Pane::Hub(child.clone())))
        );
        let screen = screen(&mut state);
        assert!(screen.contains(&format!("Child 1 {child}")), "{screen}");

        state.on_action(Action::Global(Global::ToggleAgentView));
        assert_eq!(state.pane.shown(), &Pane::Timeline(root.clone()));
        state.on_action(Action::Global(Global::Close));
        assert_eq!(state.pane.shown(), &Pane::Hub(root));
        state.on_action(Action::Global(Global::JumpActive));
        assert_eq!(state.pane.shown(), &Pane::Hub(child));
        assert_eq!(view_status(&mut state), ViewStatus::CURRENT);
    }

    #[test]
    fn ctrl_g_on_the_hub_views_the_cursor() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_hub_jump_test");

        let mut state = app();
        let root = state.data.session.cursor.clone();
        state.data.session.create_checkpoint(
            GameMode::Edit,
            "Done".to_string(),
            None,
            Author::User,
        );
        assert_eq!(state.pane.shown(), &Pane::Hub(root.clone()));
        assert!(!view_status(&mut state).is_current());
        state.on_action(Action::Global(Global::JumpActive));
        assert_eq!(view_status(&mut state), ViewStatus::CURRENT);
        assert_eq!(state.pane.shown(), &hub(&state));
        state.on_action(Action::Global(Global::Back));
        assert_eq!(state.pane.shown(), &Pane::Hub(root));
    }

    #[test]
    fn entering_another_session_forgets_the_history() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_history_session_test");

        let (mut state, ..) = lore_app();
        search_and_enter(&mut state, "brannoc");
        state.on_action(Action::Global(Global::Close));
        assert_eq!(state.pane.shown(), &hub(&state));
        open_picker(&mut state);
        enter_via_picker(&mut state, "other");
        assert!(state.popup.is_none(), "entering a session closes the menu");
        assert_eq!(state.pane.shown(), &hub(&state));

        state.on_action(Action::Global(Global::Back));
        assert_eq!(state.pane.shown(), &hub(&state));
    }

    #[test]
    fn esc_on_the_hub_opens_the_menu_and_esc_again_resumes() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_menu_resume_test");

        let mut state = app();
        state.on_action(Action::Global(Global::Close));
        assert_eq!(open_menu(&state), Some((None, false)));
        state.on_action(Action::Global(Global::Close));
        assert!(state.popup.is_none());
        assert_eq!(state.pane.shown(), &hub(&state));
        assert!(!state.quit);

        state.on_action(Action::Global(Global::Close));
        state.on_action(Action::Submit);
        assert!(state.popup.is_none(), "Resume closes the menu");
    }

    #[test]
    fn esc_from_a_menu_entry_goes_back_to_the_menu_with_its_cursor_kept() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_menu_back_test");

        let mut state = app();
        state.on_action(Action::Global(Global::Close));
        state.on_action(Action::Edit(Edit::Type('j')));
        state.on_action(Action::Edit(Edit::Type(' ')));
        assert_eq!(open_menu(&state), Some((Some(Sub::Open), false)));

        state.on_action(Action::Global(Global::Close));
        assert_eq!(open_menu(&state), Some((None, false)));
        state.on_action(Action::Submit);
        assert_eq!(open_menu(&state), Some((Some(Sub::Open), false)));
    }

    #[test]
    fn a_reopened_menu_starts_on_resume() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_menu_cursor_test");

        let mut state = app();
        state.on_action(Action::Global(Global::Close));
        state.on_action(Action::Select(Select::Down));
        state.on_action(Action::Global(Global::Close));
        state.on_action(Action::Global(Global::Close));
        state.on_action(Action::Submit);
        assert!(state.popup.is_none());
    }

    #[test]
    fn a_key_bind_opens_its_entry_alone_and_esc_closes_it_all() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_menu_standalone_test");

        let mut state = app();
        state.on_action(Action::Global(Global::Open));
        assert_eq!(open_menu(&state), Some((Some(Sub::Open), true)));
        state.on_action(Action::Global(Global::Export));
        assert_eq!(open_menu(&state), Some((Some(Sub::Export), true)));
        state.on_action(Action::Global(Global::Save));
        assert_eq!(open_menu(&state), Some((Some(Sub::Save), true)));
        state.on_action(Action::Global(Global::Close));
        assert!(state.popup.is_none());
    }

    #[test]
    fn a_key_bind_in_the_menu_opens_its_entry_and_toggles_back() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_menu_bind_test");

        let mut state = app();
        state.on_action(Action::Global(Global::Close));
        state.on_action(Action::Global(Global::ShowConfig));
        assert_eq!(open_menu(&state), Some((Some(Sub::Settings), false)));
        state.on_action(Action::Global(Global::ShowConfig));
        assert_eq!(open_menu(&state), Some((None, false)));

        state.on_action(Action::Global(Global::Close));
        state.on_action(Action::Global(Global::ShowConfig));
        state.on_action(Action::Global(Global::ShowConfig));
        assert!(state.popup.is_none());
    }

    #[test]
    fn other_popups_block_the_menu_key_binds() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_menu_blocked_test");

        let mut state = app();
        state.on_action(Action::Global(Global::ShowHelp));
        state.on_action(Action::Global(Global::Export));
        assert!(matches!(state.popup, Some(Popup::Help(..))));
    }

    #[tokio::test]
    async fn open_is_blocked_while_a_round_streams() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_menu_streaming_test");

        let mut state = app();
        start_draft(&mut state);
        state.on_action(Action::Global(Global::Open));
        assert!(state.popup.is_none(), "Ctrl+O waits for the round");
        state.on_action(Action::Global(Global::Close));
        state.on_action(Action::Global(Global::Open));
        assert_eq!(open_menu(&state), Some((None, false)));
        state.on_action(Action::Edit(Edit::Type('2')));
        assert_eq!(open_menu(&state), Some((None, false)));
        state.on_action(Action::Submit);
        assert_eq!(open_menu(&state), Some((None, false)));
    }

    #[test]
    fn an_import_replaces_the_campaign_and_undo_reverts_it() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_campaign_import_test");

        let (campaign, ferryman, _) = crate::testing::lorebook();
        persistence::save_campaign(&campaign, "ferry").unwrap();
        let mut state = app();
        let has_ferryman =
            |state: &AppState| (state.data.session.active_campaign().lore).exists(&ferryman);

        state.on_action(Action::Global(Global::Import));
        assert_eq!(open_menu(&state), Some((Some(Sub::Import), true)));
        enter_via_picker(&mut state, "fer");
        assert!(state.popup.is_none());
        assert!(has_ferryman(&state));

        state.on_action(Action::Global(Global::Undo));
        assert!(!has_ferryman(&state));
        state.on_action(Action::Global(Global::Redo));
        assert!(has_ferryman(&state));
    }

    #[test]
    fn an_export_overwrites_and_the_next_export_starts_with_its_key() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_campaign_export_test");

        let (campaign, ferryman, _) = crate::testing::lorebook();
        let mut state = app();
        state.data.session = Session::new(Box::new(campaign));
        state.pane = PaneState::new(hub(&state));

        state.on_action(Action::Global(Global::Export));
        enter_via_picker(&mut state, "ferry");
        assert!(state.popup.is_none());
        assert_eq!(state.data.session.export_key.as_deref(), Some("ferry"));
        assert!(
            persistence::load_campaign("ferry")
                .unwrap()
                .lore
                .exists(&ferryman)
        );

        persistence::save_campaign(&Campaign::default(), "ferry").unwrap();
        state.on_action(Action::Global(Global::Export));
        state.on_action(Action::Submit);
        assert!(
            persistence::load_campaign("ferry")
                .unwrap()
                .lore
                .exists(&ferryman)
        );

        state.on_action(Action::Global(Global::Export));
        state.on_action(Action::Global(Global::Import));
        assert_eq!(open_menu(&state), Some((Some(Sub::Import), true)));
        state.on_action(Action::Global(Global::Export));
        assert_eq!(open_menu(&state), Some((Some(Sub::Export), true)));
        state.on_action(Action::Global(Global::Export));
        assert!(state.popup.is_none());
    }

    #[test]
    fn the_cursor_moves_only_for_an_import_that_lands() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_campaign_adopt_test");

        let mut state = app();
        let session = &mut state.data.session;
        let root = session.cursor.clone();
        session.create_checkpoint(GameMode::Edit, "Fork".to_string(), None, Author::User);
        let a = session.cursor.clone();
        session.move_cursor(&root);
        session.create_checkpoint(GameMode::Edit, "Fork".to_string(), None, Author::User);
        let b = session.cursor.clone();
        state.pane.show(Pane::Hub(a.clone()));

        Effect::ImportCampaign("missing".to_string()).apply(&mut state);
        assert_eq!(state.data.session.cursor, b);

        state.pane.show(Pane::Hub(root.clone()));
        persistence::save_campaign(&Campaign::default(), "ferry").unwrap();
        Effect::ImportCampaign("ferry".to_string()).apply(&mut state);
        assert_eq!(state.data.session.cursor, b, "the root is locked");

        state.pane.show(Pane::Hub(a.clone()));
        Effect::ImportCampaign("ferry".to_string()).apply(&mut state);
        assert_eq!(state.data.session.cursor, a);
        assert_eq!(state.data.session.tree[&a].nodes().len(), 1);
    }

    #[tokio::test]
    async fn import_is_blocked_while_a_round_streams() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_campaign_streaming_test");

        let mut state = app();
        start_draft(&mut state);
        state.on_action(Action::Global(Global::Import));
        assert!(state.popup.is_none(), "Ctrl+I waits for the round");
        state.on_action(Action::Global(Global::Export));
        assert_eq!(open_menu(&state), Some((Some(Sub::Export), true)));
    }

    #[test]
    fn save_writes_the_session_and_keeps_its_key() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_session_save_test");

        let mut state = app();
        state.on_action(Action::Global(Global::Save));
        assert_eq!(open_menu(&state), Some((Some(Sub::Save), true)));
        enter_via_picker(&mut state, "keep");
        assert!(state.popup.is_none());
        assert_eq!(state.data.session_key.as_deref(), Some("keep"));
        assert!(persistence::session_exists("keep"));

        state.on_action(Action::Global(Global::Save));
        state.on_action(Action::Global(Global::Open));
        assert_eq!(open_menu(&state), Some((Some(Sub::Open), true)));
        state.on_action(Action::Global(Global::Save));
        state.on_action(Action::Global(Global::Close));

        Effect::SaveSessionAs(ANON_KEY.to_string()).apply(&mut state);
        assert_eq!(state.data.session_key, None);
        assert!(persistence::session_exists(ANON_KEY));
    }

    #[test]
    fn open_with_a_new_key_writes_nothing() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_session_open_test");

        let mut state = app();
        state.on_action(Action::Global(Global::Open));
        enter_via_picker(&mut state, "fresh");
        assert_eq!(state.data.session_key.as_deref(), Some("fresh"));
        assert!(!persistence::session_exists("fresh"));
    }

    #[test]
    fn save_and_quit_from_the_menu() {
        let _guard = ENV_LOCK.lock().unwrap();
        redirect_data_dir("myte_tui_menu_quit_test");

        let mut state = app();
        state.on_action(Action::Global(Global::Close));
        state.on_action(Action::Edit(Edit::Type('9')));
        assert!(state.quit);
    }
}
