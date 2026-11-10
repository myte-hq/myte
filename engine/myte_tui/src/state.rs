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
use crate::components::table::Table;
use crate::components::export::{self, Export};
use crate::components::help::Help;
use crate::components::lore_search::LoreSearch;
use crate::components::menu::{Menu, Sub, SubMenu};
use crate::components::sessions::{self, Sessions};
use crate::components::settings::SettingsMenu;
use crate::components::snake::Snake;
use crate::components::transcript::ChapterTarget;
use crate::config::{self, ClientConfig};
use crate::log::LogEntry;
use crate::pane::{LoreAnchor, Pane, PaneState};
use crate::persistence::{
    self, ANON_KEY, CampaignListItem, SessionKind, SessionListItem, SessionListItemKind,
};
use crate::session::{BRANCH_KICKOFF, CheckpointId, PLAY_KICKOFF, Session, SessionKey, referral};
use myte_dm::tools::play_blocker;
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
    /// The secret game of the hub.
    Snake(Snake),
    Table(Table),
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
        match &mut self.popup {
            Some(Popup::Snake(snake)) => snake.step(),
            _ => false,
        }
    }

    pub fn on_action(&mut self, action: Action) {
        self.pane.sync(&self.data.session);
        match action {
            Action::Global(action) => handle_global_action(self, action),
            _ => {
                let effect = match &mut self.popup {
                    Some(Popup::Menu(popup)) => popup.on_action(action, &self.data),
                    Some(Popup::CreateBranch(popup)) => popup.on_action(action),
                    Some(Popup::Help(popup)) => popup.on_action(action),
                    Some(Popup::Search(popup)) => popup.on_action(action, &self.data),
                    Some(Popup::Confirm(popup)) => popup.on_action(action),
                    Some(Popup::Snake(popup)) => popup.on_action(action),
                    Some(Popup::Table(popup)) => popup.on_action(action, &self.data),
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
                        drop_draft(self, cursor);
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
    OpenTable,
    /// Switch a party member between player and companion, see [`crate::session::Roster`].
    ToggleCompanion(myte_core::id::Id<myte_core::campaign::lore::Character>),
    /// Stamp and lock the active checkpoint, and open a branch of it.
    CreateBranch {
        mode: GameMode,
        stamp: String,
    },
    /// Close the popup and show a pane.
    Show(Pane),
    /// Close the popup and show a chat pane, scrolled to a chapter of its transcript.
    ShowAt(Pane, ChapterTarget),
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
            Effect::StartSnake => state.popup = Some(Popup::Snake(Snake::default())),
            Effect::OpenTable => state.popup = Some(Popup::Table(Table::default())),
            Effect::ToggleCompanion(character) => {
                state.data.session.roster.toggle(&character);
                state.data.autosave_session();
            }
            Effect::CreateBranch { mode, stamp } => create_branch(state, mode, stamp),
            Effect::Show(pane) => {
                state.popup = None;
                state.pane.show(pane);
            }
            Effect::ShowAt(pane, target) => {
                state.popup = None;
                state.pane.show_at(pane, target);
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
        Global::CycleView => {
            let pane = state.pane.cycle_view(&state.data);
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
    if matches!(mode, GameMode::Play)
        && let Some(blocker) = play_blocker(state.data.session.active_campaign())
    {
        tracing::warn!("cannot open a play branch: {blocker}");
        return None;
    }
    let parent = state.data.session.cursor.clone();
    let referral = referral(state.data.session.active_checkpoint().1);
    let message = match mode {
        GameMode::Debug => referral.message,
        GameMode::Play => PLAY_KICKOFF.to_string(),
        GameMode::Edit => BRANCH_KICKOFF.to_string(),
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
        serde_json::to_value(
            session
                .prompt_facts()
                .named(state.data.session_key.as_deref()),
        )
        .expect("prompt facts serialize to JSON"),
    );
    if let Some(record) = session.patient_record() {
        prompt = prompt.with_extra_context(record);
    }
    if let Some(table) = session.table_view() {
        prompt = prompt.with_table(table);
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

/// A checkpoint op of the agent moved the cursor away from `old`. The shown pane stays.
/// The draft of `old` goes: its chat is locked now.
fn drop_draft(state: &mut AppState, old: CheckpointId) {
    state.pane.clear_draft(&old);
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
