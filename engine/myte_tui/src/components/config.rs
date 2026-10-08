use std::path::PathBuf;

use myte_dm::auth::{self, DeviceCode};
use myte_dm::provider::ProviderChoice;
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use tokio::sync::mpsc::UnboundedSender;

use crate::action::{Action, Edit, Select};
use crate::oauth::{AbortOnDrop, AuthEvent, next_login_id, spawn_sign_in};
use crate::settings::{ProviderSettings, Settings, oauth_root};
use crate::state::{Effect, TextInputState};

const LABEL_WIDTH: u16 = 14;
const POPUP_WIDTH: u16 = 72;
const POPUP_HEIGHT: u16 = 15;
const SECRET_TAIL: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Provider,
    Credential,
    BaseUrl,
    MasterModel,
    WorkerModel,
    Apply,
}

const FIELDS: [Field; 6] = [
    Field::Provider,
    Field::Credential,
    Field::BaseUrl,
    Field::MasterModel,
    Field::WorkerModel,
    Field::Apply,
];

/// Sign-in state of the shown OAuth provider.
enum Account {
    SignedOut,
    SignedIn,
    Starting,
    Waiting(DeviceCode),
    Failed(String),
}

/// Popup to pick the LLM provider and set how to reach it.
/// API-key providers take typed values. OAuth providers sign in with a device code.
pub struct ConfigPopup {
    settings: Settings,
    provider: ProviderChoice,
    focus: usize,
    api_key: TextInputState,
    base_url: TextInputState,
    master_model: TextInputState,
    worker_model: TextInputState,
    account: Account,
    oauth_root: Option<PathBuf>,
    auth_tx: UnboundedSender<AuthEvent>,
    login: Option<(u64, AbortOnDrop)>,
    notice: Option<String>,
}

impl ConfigPopup {
    pub fn new(
        settings: Settings,
        auth_tx: UnboundedSender<AuthEvent>,
        notice: Option<String>,
    ) -> Self {
        Self::with_oauth_root(settings, auth_tx, notice, oauth_root())
    }

    fn with_oauth_root(
        settings: Settings,
        auth_tx: UnboundedSender<AuthEvent>,
        notice: Option<String>,
        oauth_root: Option<PathBuf>,
    ) -> Self {
        let provider = settings.active.clone();
        let mut popup = Self {
            settings,
            provider,
            focus: 0,
            api_key: TextInputState::new(),
            base_url: TextInputState::new(),
            master_model: TextInputState::new(),
            worker_model: TextInputState::new(),
            account: Account::SignedOut,
            oauth_root,
            auth_tx,
            login: None,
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
        let signed_in = self.provider.uses_oauth()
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
        let profile = self.settings.profile(&self.provider);
        self.api_key.text = profile.api_key;
        self.base_url.text = profile.base_url;
        self.master_model.text = profile.master_model_id;
        self.worker_model.text = profile.worker_model_id;
    }

    fn store_inputs(&mut self) {
        let profile = ProviderSettings {
            base_url: self.base_url.text.clone(),
            api_key: self.api_key.text.clone(),
            master_model_id: self.master_model.text.clone(),
            worker_model_id: self.worker_model.text.clone(),
        };
        self.settings.set_profile(&self.provider, profile);
    }

    fn switch_provider(&mut self, step: isize) {
        self.store_inputs();
        let all = &ProviderChoice::ALL;
        let at = all.iter().position(|p| *p == self.provider).unwrap_or(0);
        let next = (at as isize + step).rem_euclid(all.len() as isize) as usize;
        self.provider = all[next].clone();
        self.login = None;
        self.load_inputs();
        self.account = self.stored_account();
    }

    fn focused_input(&mut self) -> Option<&mut TextInputState> {
        match self.field() {
            Field::Credential if !self.provider.uses_oauth() => Some(&mut self.api_key),
            Field::BaseUrl => Some(&mut self.base_url),
            Field::MasterModel => Some(&mut self.master_model),
            Field::WorkerModel => Some(&mut self.worker_model),
            _ => None,
        }
    }

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        self.notice = None;
        match action {
            Action::Select(select) => {
                match select {
                    Select::Up | Select::Prev => self.move_focus(-1),
                    Select::Down | Select::Next => self.move_focus(1),
                    Select::Left if self.field() == Field::Provider => self.switch_provider(-1),
                    Select::Right if self.field() == Field::Provider => self.switch_provider(1),
                    _ => {}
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
        } else if let Some(input) = self.focused_input() {
            input.copy();
        }
    }

    fn on_submit(&mut self) -> Option<Effect> {
        match self.field() {
            Field::Credential if self.provider.uses_oauth() => {
                match self.account {
                    Account::SignedIn => self.sign_out(),
                    Account::SignedOut | Account::Failed(_) => self.start_sign_in(),
                    Account::Starting | Account::Waiting(_) => {}
                }
                None
            }
            Field::Apply => self.apply(),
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
        let id = next_login_id();
        let task = spawn_sign_in(self.provider.clone(), root, id, self.auth_tx.clone());
        self.login = Some((id, task));
        self.account = Account::Starting;
    }

    fn sign_out(&mut self) {
        self.login = None;
        if let Some(root) = &self.oauth_root
            && let Err(err) = auth::sign_out(&self.provider, root)
        {
            self.notice = Some(format!("Sign-out failed: {err}"));
            return;
        }
        self.account = Account::SignedOut;
    }

    pub fn on_auth_event(&mut self, event: AuthEvent) {
        let current = self.login.as_ref().map(|(id, _)| *id);
        match event {
            AuthEvent::DeviceCode { login, code } if Some(login) == current => {
                copy_to_clipboard(&code.user_code);
                self.account = Account::Waiting(code);
            }
            AuthEvent::SignedIn { login } if Some(login) == current => {
                self.login = None;
                self.account = Account::SignedIn;
            }
            AuthEvent::SignInFailed { login, message } if Some(login) == current => {
                self.login = None;
                self.account = Account::Failed(message);
            }
            _ => {}
        }
    }

    fn apply(&mut self) -> Option<Effect> {
        self.store_inputs();
        let mut profile = self.settings.profile(&self.provider).trimmed();

        if self.provider.uses_oauth() {
            if !matches!(self.account, Account::SignedIn) {
                return self.reject(Field::Credential, "Sign in before applying.");
            }
        } else if profile.api_key.is_empty() && !self.provider.key_is_optional() {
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

        let mut settings = self.settings.clone();
        settings.set_profile(&self.provider, profile);
        settings.active = self.provider.clone();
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
        let height = frame_area.height.min(POPUP_HEIGHT);
        let area = Rect {
            x: frame_area.x + (frame_area.width - width) / 2,
            y: frame_area.y + (frame_area.height - height) / 2,
            width,
            height,
        };

        let block = Block::new()
            .title("Provider settings".green().bold())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(Color::Green));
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
            Constraint::Min(0),
        ])
        .split(inner);

        for (index, field) in FIELDS.iter().enumerate() {
            let row = rows[index + usize::from(*field == Field::Apply)];
            self.render_row(frame, row, *field, index == self.focus);
        }

        let message = Paragraph::new(Text::from(self.message())).wrap(Wrap { trim: true });
        frame.render_widget(message, rows[8]);
    }

    fn render_row(&self, frame: &mut Frame, row: Rect, field: Field, focused: bool) {
        let marker = if focused {
            "❯ ".yellow()
        } else {
            "  ".into()
        };

        if field == Field::Apply {
            let style = if focused {
                Style::default().fg(Color::Black).bg(Color::Green).bold()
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
            Field::Credential if self.provider.uses_oauth() => "Account",
            Field::Credential => "API key",
            Field::BaseUrl => "Base URL",
            Field::MasterModel => "Master model",
            Field::WorkerModel => "Worker model",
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
                        Span::styled("‹ ", Style::default().fg(arrows)),
                        Span::from(self.provider.label()).bold(),
                        Span::styled(" ›", Style::default().fg(arrows)),
                        Span::from("  "),
                        mode,
                    ],
                    None,
                )
            }
            Field::Credential if self.provider.uses_oauth() => (self.account_spans(focused), None),
            Field::Credential => {
                let placeholder = if self.provider.key_is_optional() {
                    "(optional)"
                } else {
                    "(required)"
                };
                text_field(&self.api_key, placeholder, true)
            }
            Field::BaseUrl => text_field(&self.base_url, "(provider default)", false),
            Field::MasterModel => text_field(&self.master_model, "(required)", false),
            Field::WorkerModel => text_field(&self.worker_model, "(same as master)", false),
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
            Account::SignedIn => vec![Span::from("● Signed in").green(), hint("  Enter: sign out")],
            Account::SignedOut => vec![
                Span::from("○ Not signed in").gray(),
                hint("  Enter: sign in"),
            ],
            Account::Starting => vec![Span::from("◌ Requesting a device code…").yellow()],
            Account::Waiting(_) => vec![Span::from("◌ Waiting for approval…").yellow()],
            Account::Failed(_) => {
                vec![Span::from("✕ Sign-in failed").red(), hint("  Enter: retry")]
            }
        }
    }

    fn message(&self) -> Vec<Line<'static>> {
        if let Some(notice) = &self.notice {
            return vec![Line::from(notice.clone().red())];
        }
        if self.provider.uses_oauth() {
            match &self.account {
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
            "API key only. Anthropic does not allow subscription logins in third-party apps."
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

/// Replace all but the last few characters with bullets.
fn mask(secret: &str) -> String {
    let count = secret.chars().count();
    if count <= SECRET_TAIL {
        return "•".repeat(count);
    }
    let tail: String = secret.chars().skip(count - SECRET_TAIL).collect();
    format!("{}{tail}", "•".repeat(count - SECRET_TAIL))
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

    fn popup_in(dir: &str) -> ConfigPopup {
        let root = std::env::temp_dir().join(dir);
        let _ = std::fs::remove_dir_all(&root);
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        ConfigPopup::with_oauth_root(Settings::default(), tx, None, Some(root))
    }

    fn type_text(popup: &mut ConfigPopup, text: &str) {
        for c in text.chars() {
            popup.on_action(Action::Edit(Edit::Type(c)));
        }
    }

    fn press(popup: &mut ConfigPopup, select: Select) {
        popup.on_action(Action::Select(select));
    }

    fn goto(popup: &mut ConfigPopup, provider: ProviderChoice) {
        popup.focus_on(Field::Provider);
        while popup.provider != provider {
            press(popup, Select::Right);
        }
    }

    fn screen(popup: &ConfigPopup) -> String {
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
        let config = settings.config();
        assert_eq!(settings.active, ProviderChoice::Anthropic);
        assert_eq!(config.api_key, "sk-ant-123");
        assert_eq!(config.master_model_id, "claude-x");
        assert_eq!(config.worker_model_id, "claude-x");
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
        let Some(Effect::ApplyConfig(settings)) = popup.on_action(Action::SubmitNew) else {
            panic!("expected ApplyConfig");
        };
        let config = settings.config();
        assert_eq!(config.provider_choice, ProviderChoice::Copilot);
        assert!(config.api_key.is_empty());
        assert!(!config.master_model_id.is_empty());
    }

    #[tokio::test]
    async fn auth_events_of_an_old_login_are_ignored() {
        let mut popup = popup_in("myte_cfg_events");
        let task = tokio::spawn(std::future::pending::<()>());
        popup.login = Some((7, AbortOnDrop::new(task)));
        popup.account = Account::Starting;

        popup.on_auth_event(AuthEvent::SignInFailed {
            login: 6,
            message: "stale".into(),
        });
        assert!(matches!(popup.account, Account::Starting));

        popup.on_auth_event(AuthEvent::DeviceCode {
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

        popup.on_auth_event(AuthEvent::SignedIn { login: 7 });
        assert!(matches!(popup.account, Account::SignedIn));
        assert!(popup.login.is_none());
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
}
