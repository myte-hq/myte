use myte_core::icons;
use std::cell::Cell;
use std::path::PathBuf;

use myte_dm::config::Thinking;
use myte_dm::models::{ModelChoice, ModelListing, ModelSource};
use myte_dm::provider::ProviderChoice;
use myte_dm::provider::auth::{self, Credentials, DeviceCode};
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use tokio::sync::mpsc::UnboundedSender;

use crate::action::{Action, Edit, Select};
use crate::config::{ClientConfig, ProviderProfile, oauth_root};
use crate::state::{Effect, TextInputState};
use crate::tasks::{
    AbortOnDrop, ModelAccess, TaskEvent, next_request_id, spawn_browser_sign_in, spawn_models,
    spawn_sign_in,
};
use crate::ui::{INTERACTIVE, SELECTED};

// TODO: This entire module is slop and due for a clean-up

const LABEL_WIDTH: u16 = 14;
const POPUP_WIDTH: u16 = 72;
const POPUP_HEIGHT: u16 = 20;
/// The browser sign-in shows a long URL and the steps below it.
const BROWSER_POPUP_HEIGHT: u16 = 24;
const PICKER_FOOTER_HEIGHT: u16 = 3;
const REASON_CHARS: usize = 160;
const SECRET_TAIL: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Provider,
    Credential,
    BaseUrl,
    MasterModel,
    MasterThinking,
    WorkerModel,
    WorkerThinking,
    ScoutModel,
    ScoutThinking,
    Apply,
}

const FIELDS: [Field; 10] = [
    Field::Provider,
    Field::Credential,
    Field::BaseUrl,
    Field::MasterModel,
    Field::MasterThinking,
    Field::WorkerModel,
    Field::WorkerThinking,
    Field::ScoutModel,
    Field::ScoutThinking,
    Field::Apply,
];

/// Sign-in state of the shown OAuth provider.
enum Account {
    SignedOut,
    SignedIn,
    Starting,
    Waiting(DeviceCode),
    /// A browser sign-in waits for the callback or for pasted text. Holds the URL to open.
    WaitingBrowser(String),
    Failed(String),
}

/// What the model picker has to show.
enum PickerState {
    Loading,
    Ready(ModelListing),
    Failed(String),
}

/// A filterable list of the models a provider offers, for one model field.
struct Picker {
    target: Field,
    filter: TextInputState,
    selected: usize,
    /// First visible row. Render updates it, so the selection stays in view.
    offset: Cell<usize>,
    state: PickerState,
    request: u64,
    /// Stops the lookup when the picker closes.
    _task: AbortOnDrop,
}

impl Picker {
    fn visible(&self) -> Vec<&ModelChoice> {
        let PickerState::Ready(listing) = &self.state else {
            return Vec::new();
        };
        let query = self.filter.text.trim().to_lowercase();
        listing
            .models
            .iter()
            .filter(|model| {
                query.is_empty()
                    || model.id.to_lowercase().contains(&query)
                    || model
                        .name
                        .as_deref()
                        .is_some_and(|name| name.to_lowercase().contains(&query))
            })
            .collect()
    }

    fn step(&mut self, delta: isize) {
        let count = self.visible().len();
        if count > 0 {
            self.selected = (self.selected as isize + delta).rem_euclid(count as isize) as usize;
        }
    }

    /// The id to use: the highlighted model, or the typed text when nothing matches.
    fn choice(&self) -> Option<String> {
        if let Some(model) = self.visible().get(self.selected) {
            return Some(model.id.clone());
        }
        let typed = self.filter.text.trim();
        (!typed.is_empty()).then(|| typed.to_string())
    }

    fn select_id(&mut self, id: &str) {
        if let Some(at) = self.visible().iter().position(|model| model.id == id) {
            self.selected = at;
        }
    }
}

/// Popup to pick the LLM provider and set how to reach it.
/// API-key providers take typed values. OAuth providers sign in with a device code.
/// Anthropic takes an API key, or a browser sign-in when the key is empty.
pub struct SettingsMenu {
    settings: ClientConfig,
    provider: ProviderChoice,
    focus: usize,
    api_key: TextInputState,
    base_url: TextInputState,
    master_model: TextInputState,
    worker_model: TextInputState,
    scout_model: TextInputState,
    master_thinking: Thinking,
    worker_thinking: Thinking,
    scout_thinking: Thinking,
    account: Account,
    oauth_root: Option<PathBuf>,
    task_tx: UnboundedSender<TaskEvent>,
    login: Option<(u64, AbortOnDrop)>,
    /// Sends pasted text to a running browser sign-in.
    manual_tx: Option<UnboundedSender<String>>,
    /// Text the user pastes while a browser sign-in waits.
    manual: TextInputState,
    picker: Option<Picker>,
    notice: Option<String>,
}

impl SettingsMenu {
    pub fn new(
        settings: ClientConfig,
        task_tx: UnboundedSender<TaskEvent>,
        notice: Option<String>,
    ) -> Self {
        Self::with_oauth_root(settings, task_tx, notice, oauth_root())
    }

    fn with_oauth_root(
        settings: ClientConfig,
        task_tx: UnboundedSender<TaskEvent>,
        notice: Option<String>,
        oauth_root: Option<PathBuf>,
    ) -> Self {
        let provider = settings.provider.active.clone();
        let mut popup = Self {
            settings,
            provider,
            focus: 0,
            api_key: TextInputState::new(),
            base_url: TextInputState::new(),
            master_model: TextInputState::new(),
            worker_model: TextInputState::new(),
            scout_model: TextInputState::new(),
            master_thinking: Thinking::Default,
            worker_thinking: Thinking::Default,
            scout_thinking: Thinking::Default,
            account: Account::SignedOut,
            oauth_root,
            task_tx,
            login: None,
            manual_tx: None,
            manual: TextInputState::new(),
            picker: None,
            notice,
        };
        popup.load_inputs();
        popup.account = popup.stored_account();
        popup
    }

    fn field(&self) -> Field {
        FIELDS[self.focus]
    }

    fn focus_on(&mut self, field: Field) {
        self.focus = FIELDS.iter().position(|f| *f == field).unwrap_or(0);
    }

    fn move_focus(&mut self, step: isize) {
        self.focus = (self.focus as isize + step).rem_euclid(FIELDS.len() as isize) as usize;
    }

    fn stored_account(&self) -> Account {
        let signed_in = self.provider.can_sign_in()
            && self
                .oauth_root
                .as_deref()
                .is_some_and(|root| auth::has_login(&self.provider, root));
        if signed_in {
            Account::SignedIn
        } else {
            Account::SignedOut
        }
    }

    fn load_inputs(&mut self) {
        let profile = self.settings.provider.profile(&self.provider);
        self.api_key.text = profile.api_key;
        self.base_url.text = profile.base_url;
        self.master_model.text = profile.master_model_id;
        self.worker_model.text = profile.worker_model_id;
        self.scout_model.text = profile.scout_model_id;
        self.master_thinking = profile.master_thinking;
        self.worker_thinking = profile.worker_thinking;
        self.scout_thinking = profile.scout_thinking;
    }

    fn store_inputs(&mut self) {
        let profile = ProviderProfile {
            base_url: self.base_url.text.clone(),
            api_key: self.api_key.text.clone(),
            master_model_id: self.master_model.text.clone(),
            worker_model_id: self.worker_model.text.clone(),
            scout_model_id: self.scout_model.text.clone(),
            master_thinking: self.master_thinking,
            worker_thinking: self.worker_thinking,
            scout_thinking: self.scout_thinking,
        };
        self.settings.provider.set_profile(&self.provider, profile);
    }

    fn switch_provider(&mut self, step: isize) {
        self.store_inputs();
        let all = &ProviderChoice::ALL;
        let at = all.iter().position(|p| *p == self.provider).unwrap_or(0);
        let next = (at as isize + step).rem_euclid(all.len() as isize) as usize;
        self.provider = all[next].clone();
        self.login = None;
        self.manual_tx = None;
        self.picker = None;
        self.load_inputs();
        self.account = self.stored_account();
    }

    /// True when the credential row is a text field, false when it shows the account.
    /// Anthropic shows the account while it holds a login or starts one.
    /// The thinking level a thinking row edits. `None` for every other row.
    fn thinking_mut(&mut self, field: Field) -> Option<&mut Thinking> {
        match field {
            Field::MasterThinking => Some(&mut self.master_thinking),
            Field::WorkerThinking => Some(&mut self.worker_thinking),
            Field::ScoutThinking => Some(&mut self.scout_thinking),
            _ => None,
        }
    }

    fn thinking(&self, field: Field) -> Option<Thinking> {
        match field {
            Field::MasterThinking => Some(self.master_thinking),
            Field::WorkerThinking => Some(self.worker_thinking),
            Field::ScoutThinking => Some(self.scout_thinking),
            _ => None,
        }
    }

    fn step_thinking(&mut self, step: isize) {
        if let Some(level) = self.thinking_mut(self.field()) {
            *level = level.step(step);
        }
    }

    fn credential_is_input(&self) -> bool {
        if self.provider.uses_oauth() {
            return false;
        }
        !(self.provider.can_sign_in()
            && matches!(self.account, Account::SignedIn | Account::Starting))
    }

    /// True when the popup lists models with the stored login instead of a typed key.
    fn uses_login(&self) -> bool {
        self.provider.uses_oauth()
            || (self.provider.can_sign_in() && matches!(self.account, Account::SignedIn))
    }

    fn focused_input(&mut self) -> Option<&mut TextInputState> {
        match self.field() {
            Field::Credential if matches!(self.account, Account::WaitingBrowser(_)) => {
                Some(&mut self.manual)
            }
            Field::Credential if self.credential_is_input() => Some(&mut self.api_key),
            Field::BaseUrl => Some(&mut self.base_url),
            Field::MasterModel => Some(&mut self.master_model),
            Field::WorkerModel => Some(&mut self.worker_model),
            Field::ScoutModel => Some(&mut self.scout_model),
            _ => None,
        }
    }

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        self.notice = None;
        if self.picker.is_some() {
            self.on_picker_action(action);
            return None;
        }
        match action {
            Action::Select(select) => {
                match select {
                    Select::Up | Select::Prev => self.move_focus(-1),
                    Select::Down | Select::Next => self.move_focus(1),
                    Select::Left if self.field() == Field::Provider => self.switch_provider(-1),
                    Select::Right if self.field() == Field::Provider => self.switch_provider(1),
                    Select::Left => self.step_thinking(-1),
                    Select::Right => self.step_thinking(1),
                }
                None
            }
            Action::Edit(edit) => {
                self.on_edit(edit);
                None
            }
            Action::Submit => self.on_submit(),
            Action::SubmitNew => self.apply(),
            _ => None,
        }
    }

    /// Close the model picker, or cancel a browser sign-in. Returns false when there was nothing
    /// to close.
    pub fn on_close(&mut self) -> bool {
        if self.picker.take().is_some() {
            return true;
        }
        let browser = self.provider.signs_in_with_browser()
            && matches!(self.account, Account::Starting | Account::WaitingBrowser(_));
        if browser {
            self.login = None;
            self.manual_tx = None;
            self.manual = TextInputState::new();
            self.account = Account::SignedOut;
        }
        browser
    }

    /// True while a browser sign-in runs. Esc cancels it.
    pub fn browser_sign_in_open(&self) -> bool {
        self.provider.signs_in_with_browser()
            && matches!(self.account, Account::Starting | Account::WaitingBrowser(_))
    }

    pub fn picker_open(&self) -> bool {
        self.picker.is_some()
    }

    /// What Alt+Y copies during a sign-in, for the hint bar. `None` outside a sign-in.
    pub fn sign_in_copy(&self) -> Option<&'static str> {
        match (self.field(), &self.account) {
            (Field::Credential, Account::Waiting(_)) => Some("Copy code"),
            (Field::Credential, Account::WaitingBrowser(_)) => Some("Copy URL"),
            _ => None,
        }
    }

    fn on_picker_action(&mut self, action: Action) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        match action {
            Action::Select(Select::Up | Select::Prev) => picker.step(-1),
            Action::Select(Select::Down | Select::Next) => picker.step(1),
            Action::Edit(Edit::Type('\n') | Edit::Copy) => {}
            Action::Edit(edit) => {
                match edit {
                    Edit::Paste(text) => picker.filter.paste(text.replace(['\n', '\r'], "")),
                    other => picker.filter.process(other),
                }
                picker.selected = 0;
            }
            Action::Submit => {
                if let Some(id) = picker.choice() {
                    let target = picker.target;
                    self.picker = None;
                    match target {
                        Field::MasterModel => self.master_model.text = id,
                        Field::WorkerModel => self.worker_model.text = id,
                        Field::ScoutModel => self.scout_model.text = id,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn open_picker(&mut self, target: Field) {
        let access = if self.uses_login() {
            let root = match (&self.account, &self.oauth_root) {
                (Account::SignedIn, Some(root)) => root.clone(),
                _ => {
                    self.focus_on(Field::Credential);
                    self.notice = Some("Sign in to list the models.".into());
                    return;
                }
            };
            ModelAccess::Login {
                root,
                base_url: self.base_url.text.trim().to_string(),
            }
        } else {
            let api_key = self.api_key.text.trim().to_string();
            if api_key.is_empty() && !self.provider.key_is_optional() {
                self.focus_on(Field::Credential);
                self.notice = Some("Enter the API key to list the models.".into());
                return;
            }
            ModelAccess::Keyed(Credentials {
                api_key,
                base_url: self.base_url.text.trim().to_string(),
                account_id: None,
                copilot: None,
            })
        };

        let request = next_request_id();
        let task = spawn_models(self.provider.clone(), access, request, self.task_tx.clone());
        self.picker = Some(Picker {
            target,
            filter: TextInputState::new(),
            selected: 0,
            offset: Cell::new(0),
            state: PickerState::Loading,
            request,
            _task: task,
        });
    }

    fn on_edit(&mut self, edit: Edit) {
        match edit {
            Edit::Copy => self.copy(),
            // Every field is a single line.
            Edit::Type('\n') => {}
            Edit::Paste(text) => {
                let line = text.replace(['\n', '\r'], "");
                if let Some(input) = self.focused_input() {
                    input.paste(line);
                }
            }
            other => {
                if let Some(input) = self.focused_input() {
                    input.process(other);
                }
            }
        }
    }

    fn copy(&mut self) {
        if let (Field::Credential, Account::Waiting(code)) = (self.field(), &self.account) {
            copy_to_clipboard(&code.user_code);
        } else if let (Field::Credential, Account::WaitingBrowser(url)) =
            (self.field(), &self.account)
        {
            copy_to_clipboard(url);
        } else if let Some(input) = self.focused_input() {
            input.copy();
        }
    }

    fn on_submit(&mut self) -> Option<Effect> {
        match self.field() {
            Field::Credential if self.provider.can_sign_in() => {
                match self.account {
                    Account::SignedIn => self.sign_out(),
                    Account::SignedOut | Account::Failed(_) => {
                        if self.provider.uses_oauth() || self.api_key.text.trim().is_empty() {
                            self.start_sign_in();
                        } else {
                            self.move_focus(1);
                        }
                    }
                    Account::WaitingBrowser(_) => self.send_manual(),
                    Account::Starting | Account::Waiting(_) => {}
                }
                None
            }
            Field::Apply => self.apply(),
            field @ (Field::MasterModel | Field::WorkerModel | Field::ScoutModel) => {
                self.open_picker(field);
                None
            }
            _ => {
                self.move_focus(1);
                None
            }
        }
    }

    fn start_sign_in(&mut self) {
        let Some(root) = self.oauth_root.clone() else {
            self.notice = Some("No config directory to store the login.".into());
            return;
        };
        if matches!(self.account, Account::Failed(_)) {
            let _ = auth::sign_out(&self.provider, &root);
        }
        let id = next_request_id();
        let task = if self.provider.signs_in_with_browser() {
            let (task, manual_tx) =
                spawn_browser_sign_in(self.provider.clone(), root, id, self.task_tx.clone());
            self.manual_tx = Some(manual_tx);
            self.manual = TextInputState::new();
            task
        } else {
            spawn_sign_in(self.provider.clone(), root, id, self.task_tx.clone())
        };
        self.login = Some((id, task));
        self.account = Account::Starting;
    }

    /// Hand the pasted text to the browser sign-in.
    fn send_manual(&mut self) {
        let text = self.manual.text.trim().to_string();
        if text.is_empty() {
            self.notice = Some("Paste the redirect URL or the code first.".into());
            return;
        }
        if let Some(tx) = &self.manual_tx {
            let _ = tx.send(text);
        }
        self.manual = TextInputState::new();
        self.account = Account::Starting;
    }

    fn sign_out(&mut self) {
        self.login = None;
        self.manual_tx = None;
        if let Some(root) = &self.oauth_root
            && let Err(err) = auth::sign_out(&self.provider, root)
        {
            self.notice = Some(format!("Sign-out failed: {err}"));
            return;
        }
        self.account = Account::SignedOut;
    }

    pub fn on_task_event(&mut self, event: TaskEvent) {
        let current = self.login.as_ref().map(|(id, _)| *id);
        match event {
            TaskEvent::DeviceCode { login, code } if Some(login) == current => {
                copy_to_clipboard(&code.user_code);
                self.account = Account::Waiting(code);
            }
            TaskEvent::BrowserUrl { login, url } if Some(login) == current => {
                copy_to_clipboard(&url);
                self.account = Account::WaitingBrowser(url);
            }
            TaskEvent::SignedIn { login } if Some(login) == current => {
                self.login = None;
                self.manual_tx = None;
                self.account = Account::SignedIn;
                if self.master_model.text.trim().is_empty() {
                    self.focus_on(Field::MasterModel);
                    self.open_picker(Field::MasterModel);
                }
            }
            TaskEvent::Models { request, result } => {
                if let Some(picker) = &mut self.picker
                    && picker.request == request
                {
                    picker.state = match result {
                        Ok(listing) => PickerState::Ready(listing),
                        Err(message) => PickerState::Failed(message),
                    };
                    let current = match picker.target {
                        Field::WorkerModel => self.worker_model.text.clone(),
                        Field::ScoutModel => self.scout_model.text.clone(),
                        _ => self.master_model.text.clone(),
                    };
                    picker.select_id(current.trim());
                }
            }
            TaskEvent::SignInFailed { login, message } if Some(login) == current => {
                self.login = None;
                self.manual_tx = None;
                self.account = Account::Failed(message);
            }
            _ => {}
        }
    }

    fn apply(&mut self) -> Option<Effect> {
        self.store_inputs();
        let mut profile = self.settings.provider.profile(&self.provider).trimmed();

        let signing_in = matches!(
            self.account,
            Account::Starting | Account::Waiting(_) | Account::WaitingBrowser(_)
        );
        if self.provider.uses_oauth() {
            if !matches!(self.account, Account::SignedIn) {
                return self.reject(Field::Credential, "Sign in before applying.");
            }
        } else if self.provider.can_sign_in() && signing_in {
            return self.reject(Field::Credential, "Finish the sign-in first, or press Esc.");
        } else if profile.api_key.is_empty()
            && !self.uses_login()
            && !self.provider.key_is_optional()
        {
            return self.reject(Field::Credential, "An API key is required.");
        }
        if profile.base_url.is_empty() && self.provider == ProviderChoice::Azure {
            return self.reject(Field::BaseUrl, "Azure OpenAI needs a base URL.");
        }
        if profile.master_model_id.is_empty() {
            return self.reject(Field::MasterModel, "A master model id is required.");
        }
        if profile.worker_model_id.is_empty() {
            profile.worker_model_id = profile.master_model_id.clone();
        }
        if profile.scout_model_id.is_empty() {
            profile.scout_model_id = profile.worker_model_id.clone();
        }

        let mut settings = self.settings.clone();
        settings.provider.set_profile(&self.provider, profile);
        settings.provider.active = self.provider.clone();
        Some(Effect::ApplyConfig(Box::new(settings)))
    }

    fn reject(&mut self, field: Field, message: &str) -> Option<Effect> {
        self.focus_on(field);
        self.notice = Some(message.to_string());
        None
    }

    /// Show why an apply failed, after the popup passed its own checks.
    pub fn show_error(&mut self, message: String) {
        self.notice = Some(message);
    }

    pub fn render(&self, frame: &mut Frame) {
        let frame_area = frame.area();
        let width = frame_area.width.min(POPUP_WIDTH);
        let wanted = if matches!(self.account, Account::WaitingBrowser(_)) {
            BROWSER_POPUP_HEIGHT
        } else {
            POPUP_HEIGHT
        };
        let height = frame_area.height.min(wanted);
        let area = Rect {
            x: frame_area.x + (frame_area.width - width) / 2,
            y: frame_area.y + (frame_area.height - height) / 2,
            width,
            height,
        };

        let block = Block::new()
            .title("Provider settings".fg(INTERACTIVE).bold())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(INTERACTIVE));
        let inner = block.inner(area).inner(Margin::new(1, 0));
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);

        let rows = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .split(inner);

        if let Some(picker) = &self.picker {
            self.render_row(frame, rows[0], Field::Provider, false);
            let area = Rect {
                y: rows[1].y,
                height: inner.bottom().saturating_sub(rows[1].y),
                ..inner
            };
            self.render_picker(frame, area, picker);
            return;
        }

        for (index, field) in FIELDS.iter().enumerate() {
            let row = rows[index + usize::from(*field == Field::Apply)];
            self.render_row(frame, row, *field, index == self.focus);
        }

        let message = Paragraph::new(Text::from(self.message())).wrap(Wrap { trim: true });
        frame.render_widget(message, rows[FIELDS.len() + 1]);
    }

    fn render_picker(&self, frame: &mut Frame, area: Rect, picker: &Picker) {
        let [header, list, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(PICKER_FOOTER_HEIGHT),
        ])
        .areas(area);

        let target = match picker.target {
            Field::WorkerModel => "worker model",
            Field::ScoutModel => "scout model",
            _ => "master model",
        };
        let typed = picker.filter.text.as_str();
        let prompt = format!("Pick the {target} ");
        frame.render_widget(
            Line::from(vec![
                format!("{} ", icons::prompt()).yellow(),
                prompt.clone().gray(),
                Span::from(typed.to_string()),
            ]),
            header,
        );
        frame.set_cursor_position(Position {
            x: header.x + 2 + prompt.chars().count() as u16 + typed.chars().count() as u16,
            y: header.y,
        });

        let visible = picker.visible();
        let height = list.height as usize;
        let selected = picker.selected.min(visible.len().saturating_sub(1));
        let offset = scroll_offset(selected, picker.offset.get(), height);
        picker.offset.set(offset);

        let lines: Vec<Line> = visible
            .iter()
            .enumerate()
            .skip(offset)
            .take(height)
            .map(|(index, model)| model_line(model, index == selected))
            .collect();
        frame.render_widget(Paragraph::new(lines), list);

        let note = match &picker.state {
            PickerState::Loading => vec![Line::from("Loading models…".yellow())],
            PickerState::Failed(reason) => vec![
                Line::from(truncate(reason, REASON_CHARS).red()),
                Line::from("Type a model id and press Enter to use it.".gray()),
            ],
            PickerState::Ready(listing) => {
                let count = format!("{} of {} models", visible.len(), listing.models.len());
                let mut lines = vec![match &listing.source {
                    ModelSource::Live => Line::from(count.gray()),
                    ModelSource::BuiltIn { reason } => Line::from(vec![
                        count.gray(),
                        "  Built-in list. Lookup failed: ".yellow(),
                        truncate(reason, REASON_CHARS).dark_gray(),
                    ]),
                }];
                if visible.is_empty() && !typed.trim().is_empty() {
                    lines.push(Line::from("No match. Enter uses the typed text.".gray()));
                }
                lines
            }
        };
        frame.render_widget(Paragraph::new(note).wrap(Wrap { trim: true }), footer);
    }

    fn render_row(&self, frame: &mut Frame, row: Rect, field: Field, focused: bool) {
        let marker = if focused {
            format!("{} ", icons::cursor()).yellow()
        } else {
            "  ".into()
        };

        if field == Field::Apply {
            let style = if focused {
                SELECTED.bold()
            } else {
                Style::default().fg(Color::Green)
            };
            frame.render_widget(
                Line::from(vec![marker, Span::styled(" Apply ", style)]),
                row,
            );
            return;
        }

        let label = match field {
            Field::Provider => "Provider",
            Field::Credential if matches!(self.account, Account::WaitingBrowser(_)) => "Code",
            Field::Credential if !self.credential_is_input() => "Account",
            Field::Credential => "API key",
            Field::BaseUrl => "Base URL",
            Field::MasterModel => "Master model",
            Field::WorkerModel => "Worker model",
            Field::ScoutModel => "Scout model",
            Field::MasterThinking | Field::WorkerThinking | Field::ScoutThinking => "  thinking",
            Field::Apply => "",
        };
        let label_style = if focused {
            Style::default().fg(Color::Yellow).bold()
        } else {
            Style::default().fg(Color::Gray)
        };
        let [label_area, value_area] =
            Layout::horizontal([Constraint::Length(2 + LABEL_WIDTH), Constraint::Fill(1)])
                .areas(row);
        frame.render_widget(
            Line::from(vec![
                marker,
                Span::styled(
                    format!("{label:<width$}", width = LABEL_WIDTH as usize),
                    label_style,
                ),
            ]),
            label_area,
        );

        let (spans, cursor) = self.value_spans(field, focused, value_area.width as usize);
        frame.render_widget(Line::from(spans), value_area);
        if focused && let Some(chars) = cursor {
            frame.set_cursor_position(Position {
                x: value_area.x + chars.min(value_area.width.saturating_sub(1) as usize) as u16,
                y: value_area.y,
            });
        }
    }

    /// Spans for the value column, and the cursor column when the field is a text input.
    fn value_spans(
        &self,
        field: Field,
        focused: bool,
        width: usize,
    ) -> (Vec<Span<'static>>, Option<usize>) {
        let text_field = |input: &TextInputState, placeholder: &str, secret: bool| {
            if input.text.is_empty() {
                return (
                    vec![Span::from(placeholder.to_string()).dark_gray()],
                    Some(0),
                );
            }
            let shown = if secret {
                mask(&input.text)
            } else {
                input.text.clone()
            };
            let shown = tail(&shown, width.saturating_sub(1));
            let count = shown.chars().count();
            (vec![Span::from(shown)], Some(count))
        };

        match field {
            Field::Provider => {
                let mode = if self.provider.uses_oauth() {
                    "OAuth".cyan()
                } else if self.provider.can_sign_in() {
                    "API key or OAuth".cyan()
                } else {
                    "API key".dark_gray()
                };
                let arrows = if focused {
                    Color::Yellow
                } else {
                    Color::DarkGray
                };
                (
                    vec![
                        Span::styled(
                            format!("{} ", icons::caret_left()),
                            Style::default().fg(arrows),
                        ),
                        Span::from(self.provider.label()).bold(),
                        Span::styled(
                            format!(" {}", icons::caret_right()),
                            Style::default().fg(arrows),
                        ),
                        Span::from("  "),
                        mode,
                    ],
                    None,
                )
            }
            Field::Credential if matches!(self.account, Account::WaitingBrowser(_)) => {
                text_field(&self.manual, "(paste the redirect URL or code)", true)
            }
            Field::Credential if !self.credential_is_input() => (self.account_spans(focused), None),
            Field::Credential => {
                let placeholder = if self.provider.can_sign_in() {
                    "(Enter on an empty field signs in)"
                } else if self.provider.key_is_optional() {
                    "(optional)"
                } else {
                    "(required)"
                };
                text_field(&self.api_key, placeholder, true)
            }
            Field::BaseUrl => text_field(&self.base_url, "(provider default)", false),
            Field::MasterModel => text_field(&self.master_model, "(required)", false),
            Field::WorkerModel => text_field(&self.worker_model, "(same as master)", false),
            Field::ScoutModel => text_field(&self.scout_model, "(same as worker)", false),
            Field::MasterThinking | Field::WorkerThinking | Field::ScoutThinking => {
                let level = self.thinking(field).unwrap_or_default();
                let arrows = if focused {
                    Color::Yellow
                } else {
                    Color::DarkGray
                };
                let shown = if level == Thinking::Default {
                    Span::from("model default").dark_gray()
                } else {
                    Span::from(level.id()).bold()
                };
                (
                    vec![
                        Span::styled(
                            format!("{} ", icons::caret_left()),
                            Style::default().fg(arrows),
                        ),
                        shown,
                        Span::styled(
                            format!(" {}", icons::caret_right()),
                            Style::default().fg(arrows),
                        ),
                    ],
                    None,
                )
            }
            Field::Apply => (Vec::new(), None),
        }
    }

    fn account_spans(&self, focused: bool) -> Vec<Span<'static>> {
        let hint = |text: &'static str| {
            if focused {
                Span::from(text).yellow()
            } else {
                Span::from("")
            }
        };
        match &self.account {
            Account::SignedIn => vec![
                Span::from(format!("{} Signed in", icons::filled_circle())).green(),
                hint("  Enter: sign out"),
            ],
            Account::SignedOut => vec![
                Span::from(format!("{} Not signed in", icons::circle())).gray(),
                hint("  Enter: sign in"),
            ],
            Account::Starting => {
                vec![Span::from(format!("{} Signing in…", icons::dotted_circle())).yellow()]
            }
            Account::Waiting(_) | Account::WaitingBrowser(_) => {
                vec![
                    Span::from(format!("{} Waiting for approval…", icons::dotted_circle()))
                        .yellow(),
                ]
            }
            Account::Failed(_) => {
                vec![
                    Span::from(format!("{} Sign-in failed", icons::failure())).red(),
                    hint("  Enter: retry"),
                ]
            }
        }
    }

    fn message(&self) -> Vec<Line<'static>> {
        if let Some(notice) = &self.notice {
            return vec![Line::from(notice.clone().red())];
        }
        if matches!(
            self.field(),
            Field::MasterModel | Field::WorkerModel | Field::ScoutModel
        ) {
            return vec![Line::from(
                "Enter lists the models of this provider. You can also type an id.".gray(),
            )];
        }
        if self.thinking(self.field()).is_some() {
            return vec![Line::from(
                "Left and Right set how much the model thinks. A level the provider or model cannot take fails the round."
                    .gray(),
            )];
        }
        if self.provider.can_sign_in() {
            match &self.account {
                Account::WaitingBrowser(url) => {
                    return vec![
                        Line::from("1. Open this URL and approve the access:".gray()),
                        Line::from(url.clone().cyan().underlined()),
                        Line::from(
                            "2. If the browser runs on another machine, paste the final redirect URL or the code above, then press Enter."
                                .gray(),
                        ),
                        Line::from(
                            "The URL is copied if your terminal allows it. Alt+Y copies it again. Esc cancels."
                                .dark_gray(),
                        ),
                    ];
                }
                Account::Waiting(code) => {
                    return vec![
                        Line::from(vec![
                            "1. Open ".gray(),
                            code.verification_uri.clone().cyan().underlined(),
                        ]),
                        Line::from(vec![
                            "2. Enter the code ".gray(),
                            code.user_code.clone().yellow().bold(),
                        ]),
                        Line::from(
                            "The code is copied if your terminal allows it. Alt+Y copies it again."
                                .dark_gray(),
                        ),
                    ];
                }
                Account::Failed(message) => return vec![Line::from(message.clone().red())],
                _ => {}
            }
        }
        vec![Line::from(provider_note(&self.provider).dark_gray())]
    }
}

fn provider_note(provider: &ProviderChoice) -> &'static str {
    match provider {
        ProviderChoice::Anthropic => {
            "Use an API key, or leave it empty and press Enter to sign in with a Claude Pro or Max account."
        }
        ProviderChoice::Azure => "The model id is the deployment name. A base URL is required.",
        ProviderChoice::Chatgpt => {
            "Uses your ChatGPT subscription through the OpenAI device login."
        }
        ProviderChoice::Copilot => {
            "Uses your GitHub Copilot subscription through the GitHub device login."
        }
        ProviderChoice::Ollama => "A local or cloud Ollama server. The API key is optional.",
        _ => "",
    }
}

fn model_line(model: &ModelChoice, selected: bool) -> Line<'static> {
    let marker = if selected {
        format!("{} ", icons::cursor())
    } else {
        "  ".to_string()
    };
    let id_style = if selected {
        Style::default().fg(Color::Yellow).bold()
    } else {
        Style::default()
    };
    let mut spans = vec![
        Span::styled(marker, Style::default().fg(Color::Yellow)),
        Span::styled(model.id.clone(), id_style),
    ];
    if let Some(name) = &model.name {
        spans.push(Span::from(format!("  {name}")).dark_gray());
    }
    if model.tools == Some(false) {
        spans.push(Span::from("  no tools").red());
    }
    Line::from(spans)
}

/// First visible row that keeps `selected` in view, moving as little as possible.
fn scroll_offset(selected: usize, offset: usize, height: usize) -> usize {
    if height == 0 || selected < offset {
        selected
    } else if selected >= offset + height {
        selected + 1 - height
    } else {
        offset
    }
}

fn truncate(text: &str, max: usize) -> String {
    let flat = text.replace('\n', " ");
    if flat.chars().count() <= max {
        return flat;
    }
    let cut: String = flat.chars().take(max).collect();
    format!("{cut}…")
}

/// Replace all but the last few characters with bullets.
fn mask(secret: &str) -> String {
    let count = secret.chars().count();
    if count <= SECRET_TAIL {
        return icons::dot().repeat(count);
    }
    let tail: String = secret.chars().skip(count - SECRET_TAIL).collect();
    format!("{}{tail}", icons::dot().repeat(count - SECRET_TAIL))
}

/// The last `width` characters of `text`.
fn tail(text: &str, width: usize) -> String {
    let count = text.chars().count();
    text.chars().skip(count.saturating_sub(width)).collect()
}

fn copy_to_clipboard(text: &str) {
    use crossterm::clipboard::CopyToClipboard;
    let _ = crossterm::execute!(std::io::stdout(), CopyToClipboard::to_clipboard_from(text));
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;

    fn popup_in(dir: &str) -> SettingsMenu {
        let root = std::env::temp_dir().join(dir);
        let _ = std::fs::remove_dir_all(&root);
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        SettingsMenu::with_oauth_root(ClientConfig::default(), tx, None, Some(root))
    }

    fn type_text(popup: &mut SettingsMenu, text: &str) {
        for c in text.chars() {
            popup.on_action(Action::Edit(Edit::Type(c)));
        }
    }

    fn press(popup: &mut SettingsMenu, select: Select) {
        popup.on_action(Action::Select(select));
    }

    fn goto(popup: &mut SettingsMenu, provider: ProviderChoice) {
        popup.focus_on(Field::Provider);
        while popup.provider != provider {
            press(popup, Select::Right);
        }
    }

    fn screen(popup: &SettingsMenu) -> String {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|frame| popup.render(frame)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn provider_arrows_cycle_and_keep_each_providers_input() {
        let mut popup = popup_in("myte_cfg_cycle");
        assert_eq!(popup.provider, ProviderChoice::Copilot);

        press(&mut popup, Select::Right);
        assert_eq!(popup.provider, ProviderChoice::DeepSeek);

        press(&mut popup, Select::Down);
        type_text(&mut popup, "sk-deep");

        press(&mut popup, Select::Up);
        press(&mut popup, Select::Left);
        assert_eq!(popup.provider, ProviderChoice::Copilot);
        press(&mut popup, Select::Right);
        assert_eq!(popup.provider, ProviderChoice::DeepSeek);
        assert_eq!(popup.api_key.text, "sk-deep");
    }

    #[test]
    fn apply_rejects_a_missing_api_key_and_focuses_the_field() {
        let mut popup = popup_in("myte_cfg_nokey");
        goto(&mut popup, ProviderChoice::Mistral);
        popup.master_model.text = "some-model".into();

        let effect = popup.on_action(Action::SubmitNew);
        assert!(effect.is_none());
        assert_eq!(popup.field(), Field::Credential);
        assert!(
            popup
                .notice
                .as_deref()
                .is_some_and(|n| n.contains("API key"))
        );
    }

    #[test]
    fn apply_trims_input_and_activates_the_shown_provider() {
        let mut popup = popup_in("myte_cfg_apply");
        goto(&mut popup, ProviderChoice::Anthropic);

        press(&mut popup, Select::Down);
        popup.on_action(Action::Edit(Edit::Paste("  sk-ant-123\n".into())));
        press(&mut popup, Select::Down);
        press(&mut popup, Select::Down);
        type_text(&mut popup, " claude-x ");

        let Some(Effect::ApplyConfig(settings)) = popup.on_action(Action::SubmitNew) else {
            panic!("expected ApplyConfig");
        };
        let config = settings.provider.config_in(None);
        assert_eq!(settings.provider.active, ProviderChoice::Anthropic);
        assert_eq!(config.api_key, "sk-ant-123");
        assert_eq!(config.master_model_id, "claude-x");
        assert_eq!(config.worker_model_id, "claude-x");
        assert_eq!(config.scout_model_id, "claude-x");
    }

    #[test]
    fn arrows_on_a_thinking_row_cycle_the_level_and_apply_keeps_it() {
        let mut popup = popup_in("myte_cfg_thinking");
        goto(&mut popup, ProviderChoice::Ollama);
        popup.master_model.text = "kimi-k3".into();
        popup.focus_on(Field::MasterThinking);
        press(&mut popup, Select::Right);
        press(&mut popup, Select::Right);
        assert_eq!(popup.master_thinking, Thinking::Minimal);
        press(&mut popup, Select::Left);
        assert_eq!(popup.master_thinking, Thinking::Off);
        assert!(screen(&popup).contains("off"));

        popup.focus_on(Field::ScoutThinking);
        press(&mut popup, Select::Left);
        assert_eq!(popup.scout_thinking, Thinking::Max);
        assert_eq!(popup.worker_thinking, Thinking::Default);

        let Some(Effect::ApplyConfig(settings)) = popup.on_action(Action::SubmitNew) else {
            panic!("expected ApplyConfig");
        };
        let config = settings.provider.config_in(None);
        assert_eq!(config.master_thinking, Thinking::Off);
        assert_eq!(config.worker_thinking, Thinking::Default);
        assert_eq!(config.scout_thinking, Thinking::Max);
    }

    #[test]
    fn azure_needs_a_base_url() {
        let mut popup = popup_in("myte_cfg_azure");
        goto(&mut popup, ProviderChoice::Azure);
        popup.api_key.text = "key".into();
        popup.master_model.text = "deployment".into();

        assert!(popup.on_action(Action::SubmitNew).is_none());
        assert_eq!(popup.field(), Field::BaseUrl);

        popup.base_url.text = "https://example.openai.azure.com".into();
        assert!(matches!(
            popup.on_action(Action::SubmitNew),
            Some(Effect::ApplyConfig(_))
        ));
    }

    #[test]
    fn oauth_provider_cannot_apply_until_signed_in() {
        let mut popup = popup_in("myte_cfg_oauth");
        assert!(matches!(popup.account, Account::SignedOut));
        let effect = popup.on_action(Action::SubmitNew);
        assert!(effect.is_none());
        assert_eq!(popup.field(), Field::Credential);

        popup.account = Account::SignedIn;
        assert!(popup.on_action(Action::SubmitNew).is_none());
        assert_eq!(popup.field(), Field::MasterModel);

        popup.master_model.text = "gpt-4.1".into();
        let Some(Effect::ApplyConfig(settings)) = popup.on_action(Action::SubmitNew) else {
            panic!("expected ApplyConfig");
        };
        let config = settings.provider.config();
        assert_eq!(config.provider_choice, ProviderChoice::Copilot);
        assert!(config.api_key.is_empty());
        assert_eq!(config.master_model_id, "gpt-4.1");
    }

    #[tokio::test]
    async fn auth_events_of_an_old_login_are_ignored() {
        let mut popup = popup_in("myte_cfg_events");
        let task = tokio::spawn(std::future::pending::<()>());
        popup.login = Some((7, AbortOnDrop::new(task)));
        popup.account = Account::Starting;

        popup.on_task_event(TaskEvent::SignInFailed {
            login: 6,
            message: "stale".into(),
        });
        assert!(matches!(popup.account, Account::Starting));

        popup.on_task_event(TaskEvent::DeviceCode {
            login: 7,
            code: DeviceCode {
                verification_uri: "https://example.test/device".into(),
                user_code: "ABCD-1234".into(),
            },
        });
        assert!(matches!(popup.account, Account::Waiting(_)));
        let shown = screen(&popup);
        assert!(shown.contains("https://example.test/device"));
        assert!(shown.contains("ABCD-1234"));

        popup.on_task_event(TaskEvent::SignedIn { login: 7 });
        assert!(matches!(popup.account, Account::SignedIn));
        assert!(popup.login.is_none());
    }

    fn anthropic_popup(dir: &str) -> SettingsMenu {
        let mut popup = popup_in(dir);
        goto(&mut popup, ProviderChoice::Anthropic);
        popup.focus_on(Field::Credential);
        popup
    }

    #[test]
    fn anthropic_credential_row_is_a_key_field_until_signed_in() {
        let mut popup = anthropic_popup("myte_cfg_ant1");
        assert!(popup.credential_is_input());
        type_text(&mut popup, "sk-ant-api03-key");
        assert_eq!(popup.api_key.text, "sk-ant-api03-key");
        popup.on_action(Action::Submit);
        assert_eq!(popup.field(), Field::BaseUrl);
        assert!(matches!(popup.account, Account::SignedOut));

        popup.account = Account::SignedIn;
        assert!(!popup.credential_is_input());
        assert!(screen(&popup).contains("Signed in"));
    }

    #[tokio::test]
    async fn enter_on_an_empty_anthropic_key_starts_the_browser_sign_in() {
        let mut popup = anthropic_popup("myte_cfg_ant2");
        popup.on_action(Action::Submit);
        assert!(matches!(popup.account, Account::Starting));
        assert!(popup.login.is_some());
        assert!(popup.manual_tx.is_some());

        assert!(popup.on_close());
        assert!(matches!(popup.account, Account::SignedOut));
        assert!(popup.login.is_none());
        assert!(!popup.on_close());
    }

    #[tokio::test]
    async fn browser_url_shows_the_steps_and_takes_pasted_text() {
        let mut popup = anthropic_popup("myte_cfg_ant3");
        let task = tokio::spawn(std::future::pending::<()>());
        popup.login = Some((9, AbortOnDrop::new(task)));
        let (manual_tx, mut manual_rx) = tokio::sync::mpsc::unbounded_channel();
        popup.manual_tx = Some(manual_tx);
        popup.account = Account::Starting;

        popup.on_task_event(TaskEvent::BrowserUrl {
            login: 8,
            url: "https://stale.test".into(),
        });
        assert!(matches!(popup.account, Account::Starting));

        popup.on_task_event(TaskEvent::BrowserUrl {
            login: 9,
            url: "https://claude.ai/oauth/authorize?code=true".into(),
        });
        assert!(matches!(popup.account, Account::WaitingBrowser(_)));
        let shown = screen(&popup);
        assert!(shown.contains("https://claude.ai/oauth/authorize?code=true"));
        assert!(shown.contains("Code"));

        popup.on_action(Action::Submit);
        assert!(matches!(popup.account, Account::WaitingBrowser(_)));
        assert!(manual_rx.try_recv().is_err());

        popup.on_action(Action::Edit(Edit::Paste(" abc#state\n".into())));
        assert!(popup.api_key.text.is_empty());
        popup.on_action(Action::Submit);
        assert_eq!(manual_rx.try_recv().unwrap(), "abc#state");
        assert!(matches!(popup.account, Account::Starting));
    }

    #[tokio::test]
    async fn anthropic_applies_with_a_login_and_no_key_but_not_while_signing_in() {
        let mut popup = anthropic_popup("myte_cfg_ant4");
        popup.master_model.text = "claude-x".into();

        popup.account = Account::Starting;
        assert!(popup.on_action(Action::SubmitNew).is_none());
        assert_eq!(popup.field(), Field::Credential);

        popup.account = Account::SignedOut;
        assert!(popup.on_action(Action::SubmitNew).is_none());

        popup.account = Account::SignedIn;
        assert!(matches!(
            popup.on_action(Action::SubmitNew),
            Some(Effect::ApplyConfig(_))
        ));
    }

    #[test]
    fn render_shows_provider_and_masks_the_key() {
        let mut popup = popup_in("myte_cfg_render");
        let shown = screen(&popup);
        assert!(shown.contains("Provider settings"));
        assert!(shown.contains("GitHub Copilot"));
        assert!(shown.contains("Not signed in"));

        press(&mut popup, Select::Right);
        press(&mut popup, Select::Down);
        type_text(&mut popup, "supersecretkey");
        let shown = screen(&popup);
        assert!(shown.contains("••••••••••tkey"));
        assert!(!shown.contains("supersecretkey"));
    }

    #[test]
    fn mask_and_tail_handle_short_and_wide_text() {
        assert_eq!(mask("abc"), "•••");
        assert_eq!(mask("abcdef"), "••cdef");
        assert_eq!(tail("abcdef", 3), "def");
        assert_eq!(tail("ab", 5), "ab");
    }

    fn listing(ids: &[&str]) -> ModelListing {
        ModelListing {
            models: ids
                .iter()
                .map(|id| ModelChoice {
                    id: id.to_string(),
                    name: None,
                    tools: Some(!id.contains("old")),
                })
                .collect(),
            source: ModelSource::Live,
        }
    }

    /// Popup on Ollama at a dead address: the lookup fails fast and offline.
    fn offline_popup(dir: &str) -> SettingsMenu {
        let mut popup = popup_in(dir);
        goto(&mut popup, ProviderChoice::Ollama);
        popup.base_url.text = "http://127.0.0.1:1".into();
        popup.focus_on(Field::MasterModel);
        popup
    }

    fn deliver(popup: &mut SettingsMenu, result: Result<ModelListing, String>) {
        let request = popup.picker.as_ref().expect("picker open").request;
        popup.on_task_event(TaskEvent::Models { request, result });
    }

    #[tokio::test]
    async fn enter_on_a_model_field_opens_the_picker_and_filters() {
        let mut popup = offline_popup("myte_cfg_pick1");
        popup.on_action(Action::Submit);
        assert!(popup.picker_open());

        deliver(
            &mut popup,
            Ok(listing(&["gpt-4.1", "gpt-4.1-mini", "claude-x"])),
        );
        let shown = screen(&popup);
        assert!(shown.contains("gpt-4.1-mini"));
        assert!(shown.contains("3 of 3 models"));

        type_text(&mut popup, "mini");
        assert_eq!(popup.picker.as_ref().unwrap().visible().len(), 1);
        popup.on_action(Action::Submit);
        assert!(!popup.picker_open());
        assert_eq!(popup.master_model.text, "gpt-4.1-mini");
    }

    #[tokio::test]
    async fn picker_moves_with_arrows_and_wraps() {
        let mut popup = offline_popup("myte_cfg_pick2");
        popup.on_action(Action::Submit);
        deliver(&mut popup, Ok(listing(&["a", "b", "c"])));

        press(&mut popup, Select::Up);
        popup.on_action(Action::Submit);
        assert_eq!(popup.master_model.text, "c");
    }

    #[tokio::test]
    async fn picker_preselects_the_current_model_and_targets_the_worker() {
        let mut popup = offline_popup("myte_cfg_pick3");
        popup.worker_model.text = "b".into();
        popup.focus_on(Field::WorkerModel);
        popup.on_action(Action::Submit);
        deliver(&mut popup, Ok(listing(&["a", "b", "c"])));
        assert_eq!(popup.picker.as_ref().unwrap().selected, 1);

        press(&mut popup, Select::Down);
        popup.on_action(Action::Submit);
        assert_eq!(popup.worker_model.text, "c");
        assert!(popup.master_model.text.is_empty());
    }

    #[tokio::test]
    async fn typed_text_is_used_when_nothing_matches_or_the_lookup_failed() {
        let mut popup = offline_popup("myte_cfg_pick4");
        popup.on_action(Action::Submit);
        deliver(&mut popup, Err("connection refused".into()));
        let shown = screen(&popup);
        assert!(shown.contains("connection refused"));
        assert!(shown.contains("Type a model id"));

        type_text(&mut popup, "my-model");
        popup.on_action(Action::Submit);
        assert_eq!(popup.master_model.text, "my-model");
    }

    #[tokio::test]
    async fn enter_with_nothing_to_use_keeps_the_picker_open() {
        let mut popup = offline_popup("myte_cfg_pick5");
        popup.on_action(Action::Submit);
        deliver(&mut popup, Err("down".into()));
        popup.on_action(Action::Submit);
        assert!(popup.picker_open());
    }

    #[tokio::test]
    async fn close_leaves_the_picker_before_the_popup() {
        let mut popup = offline_popup("myte_cfg_pick6");
        popup.on_action(Action::Submit);
        assert!(popup.on_close());
        assert!(!popup.picker_open());
        assert!(!popup.on_close());
    }

    #[tokio::test]
    async fn late_results_of_a_closed_picker_are_ignored() {
        let mut popup = offline_popup("myte_cfg_pick7");
        popup.on_action(Action::Submit);
        let stale = popup.picker.as_ref().unwrap().request;
        popup.on_close();
        popup.on_action(Action::Submit);

        popup.on_task_event(TaskEvent::Models {
            request: stale,
            result: Ok(listing(&["old"])),
        });
        assert!(matches!(
            popup.picker.as_ref().unwrap().state,
            PickerState::Loading
        ));
    }

    #[tokio::test]
    async fn switching_provider_closes_the_picker() {
        let mut popup = offline_popup("myte_cfg_pick8");
        popup.on_action(Action::Submit);
        popup.focus_on(Field::Provider);
        popup.switch_provider(1);
        assert!(!popup.picker_open());
    }

    #[test]
    fn picker_needs_a_login_or_a_key_first() {
        let mut popup = popup_in("myte_cfg_pick9");
        popup.focus_on(Field::MasterModel);
        popup.on_action(Action::Submit);
        assert!(!popup.picker_open());
        assert_eq!(popup.field(), Field::Credential);
        assert!(
            popup
                .notice
                .as_deref()
                .is_some_and(|n| n.contains("Sign in"))
        );

        goto(&mut popup, ProviderChoice::Groq);
        popup.focus_on(Field::MasterModel);
        popup.on_action(Action::Submit);
        assert!(!popup.picker_open());
        assert_eq!(popup.field(), Field::Credential);
        assert!(
            popup
                .notice
                .as_deref()
                .is_some_and(|n| n.contains("API key"))
        );
    }

    #[tokio::test]
    async fn signing_in_with_no_model_opens_the_picker() {
        let mut popup = popup_in("myte_cfg_pick10");
        let task = tokio::spawn(std::future::pending::<()>());
        popup.login = Some((3, AbortOnDrop::new(task)));
        popup.account = Account::Starting;

        popup.on_task_event(TaskEvent::SignedIn { login: 3 });
        assert!(popup.picker_open());
        assert_eq!(popup.picker.as_ref().unwrap().target, Field::MasterModel);
    }

    #[tokio::test]
    async fn signing_in_with_a_model_set_leaves_the_picker_closed() {
        let mut popup = popup_in("myte_cfg_pick11");
        popup.master_model.text = "gpt-4.1".into();
        let task = tokio::spawn(std::future::pending::<()>());
        popup.login = Some((3, AbortOnDrop::new(task)));

        popup.on_task_event(TaskEvent::SignedIn { login: 3 });
        assert!(!popup.picker_open());
    }

    #[tokio::test]
    async fn picker_flags_models_without_tools_and_a_built_in_source() {
        let mut popup = offline_popup("myte_cfg_pick12");
        popup.on_action(Action::Submit);
        let mut listed = listing(&["good", "old-model"]);
        listed.source = ModelSource::BuiltIn {
            reason: "HTTP 404".into(),
        };
        deliver(&mut popup, Ok(listed));
        let shown = screen(&popup);
        assert!(shown.contains("no tools"));
        assert!(shown.contains("Built-in list"));
        assert!(shown.contains("HTTP 404"));
    }

    #[tokio::test]
    async fn long_lists_scroll_with_the_selection() {
        let mut popup = offline_popup("myte_cfg_pick13");
        popup.on_action(Action::Submit);
        let ids: Vec<String> = (0..40).map(|n| format!("model-{n:02}")).collect();
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        deliver(&mut popup, Ok(listing(&refs)));

        for _ in 0..25 {
            press(&mut popup, Select::Down);
        }
        let shown = screen(&popup);
        assert!(shown.contains("model-25"));
        assert!(!shown.contains("model-00"));
    }

    #[test]
    fn scroll_offset_moves_only_as_far_as_needed() {
        assert_eq!(scroll_offset(0, 0, 5), 0);
        assert_eq!(scroll_offset(4, 0, 5), 0);
        assert_eq!(scroll_offset(5, 0, 5), 1);
        assert_eq!(scroll_offset(2, 6, 5), 2);
        assert_eq!(scroll_offset(7, 6, 5), 6);
        assert_eq!(scroll_offset(3, 0, 0), 3);
    }
}
