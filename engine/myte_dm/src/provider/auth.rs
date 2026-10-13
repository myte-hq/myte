//! OAuth sign-in for subscription providers, and the live credentials a harness sends with.
//!
//! Copilot and ChatGPT sign in with the device-code flow of `rig`. The user opens a URL and types
//! a short code. Anthropic signs in through the browser, see [`sign_in_browser`].
//! Tokens stay in a directory the caller chooses. Frontends call [`sign_in`] once, then
//! [`resolve`] whenever the session token needs a refresh.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use rig::providers::chatgpt;
use rig::providers::copilot::CopilotConfig;
use rig::providers::copilot::auth as copilot_auth;
use rig::providers::openai::OpenAIConfig;

use crate::provider::ProviderChoice;
use crate::provider::anthropic;
use crate::provider::copilot::{self, CopilotSession};
use tokio::sync::mpsc::UnboundedReceiver;

/// Shortest wait between two refreshes of a session token.
const MIN_REFRESH: Duration = Duration::from_secs(15);
/// Longest wait between two refreshes of a session token.
const MAX_REFRESH: Duration = Duration::from_secs(3600);
/// Refresh wait when the token record has no readable expiry.
const FALLBACK_REFRESH: Duration = Duration::from_secs(600);
/// A refresh starts this long before the token expires.
const REFRESH_MARGIN_SECS: i64 = 30;

const COPILOT_ACCESS_TOKEN_FILE: &str = "access-token";
const COPILOT_SESSION_FILE: &str = "api-key.json";
const CHATGPT_AUTH_FILE: &str = "auth.json";

/// Device authorization details. The user opens `verification_uri` and types `user_code`.
#[derive(Clone, Debug)]
pub struct DeviceCode {
    pub verification_uri: String,
    pub user_code: String,
}

/// Failure of a sign-in or token refresh.
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    /// The provider has no OAuth sign-in.
    #[error("{0} does not support OAuth sign-in")]
    Unsupported(&'static str),
    /// The provider signs in through the browser, not with a device code.
    #[error("{0} signs in through the browser, not with a device code")]
    BrowserOnly(&'static str),
    /// The provider rejected the sign-in or the token exchange.
    #[error("{0}")]
    Provider(Box<copilot_auth::AuthError>),
    /// Anthropic rejected the sign-in or the token exchange, or the stored login is unusable.
    #[error("{0}")]
    Anthropic(String),
    /// The token directory could not be read or written.
    #[error("token storage: {0}")]
    Io(#[from] std::io::Error),
}

impl From<copilot_auth::AuthError> for AuthError {
    fn from(err: copilot_auth::AuthError) -> Self {
        Self::Provider(Box::new(err))
    }
}

/// What a provider client sends with each request.
#[derive(Clone, Default)]
pub struct Credentials {
    /// API key, or the session token of an OAuth provider.
    pub api_key: String,
    /// Base URL override. Empty selects the provider default.
    pub base_url: String,
    /// Account the token belongs to, for providers that ask.
    pub account_id: Option<String>,
    /// The Copilot auto session. `None` for other providers, or when Copilot gave none.
    pub copilot: Option<Arc<CopilotSession>>,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("api_key", &"<redacted>")
            .field("base_url", &self.base_url)
            .field("account_id", &self.account_id)
            .field("copilot", &self.copilot)
            .finish()
    }
}

/// Shared, replaceable [`Credentials`]. A provider client reads the handle on every
/// request, so a refresh task can swap the token while a harness stays in use.
#[derive(Clone, Debug, Default)]
pub struct CredentialHandle(Arc<RwLock<Credentials>>);

impl CredentialHandle {
    pub fn new(credentials: Credentials) -> Self {
        Self(Arc::new(RwLock::new(credentials)))
    }

    pub fn get(&self) -> Credentials {
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set(&self, credentials: Credentials) {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = credentials;
    }
}

/// A resolved session token and the time to wait before the next refresh.
#[derive(Clone, Debug)]
pub struct Session {
    pub credentials: Credentials,
    pub refresh_in: Duration,
}

fn provider_dir(choice: &ProviderChoice, root: &Path) -> Result<PathBuf, AuthError> {
    match choice {
        ProviderChoice::Anthropic => Ok(root.join("anthropic")),
        ProviderChoice::Copilot => Ok(root.join("copilot")),
        ProviderChoice::Chatgpt => Ok(root.join("chatgpt")),
        other => Err(AuthError::Unsupported(other.label())),
    }
}

/// True when `root` holds a stored login for `choice`.
pub fn has_login(choice: &ProviderChoice, root: &Path) -> bool {
    let Ok(dir) = provider_dir(choice, root) else {
        return false;
    };
    let file = match choice {
        ProviderChoice::Anthropic => anthropic::LOGIN_FILE,
        ProviderChoice::Copilot => COPILOT_ACCESS_TOKEN_FILE,
        _ => CHATGPT_AUTH_FILE,
    };
    std::fs::read_to_string(dir.join(file)).is_ok_and(|text| !text.trim().is_empty())
}

/// Delete the stored login of `choice`.
pub fn sign_out(choice: &ProviderChoice, root: &Path) -> Result<(), AuthError> {
    let dir = provider_dir(choice, root)?;
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

/// Run the interactive device-code sign-in. `on_code` runs once the user must act.
/// The future ends after the user approves and the tokens are stored.
/// Anthropic has no device code. Use [`sign_in_browser`] for it.
pub async fn sign_in(
    choice: &ProviderChoice,
    root: &Path,
    on_code: impl Fn(DeviceCode) + Send + Sync + 'static,
) -> Result<(), AuthError> {
    let dir = provider_dir(choice, root)?;
    if matches!(choice, ProviderChoice::Anthropic) {
        return Err(AuthError::BrowserOnly(choice.label()));
    }
    let handler = copilot_auth::DeviceCodeHandler::new(move |prompt| {
        on_code(DeviceCode {
            verification_uri: prompt.verification_uri,
            user_code: prompt.user_code,
        })
    });
    authenticate(choice, &dir, handler, true).await?;
    Ok(())
}

/// Run the interactive browser sign-in of Anthropic. `on_url` runs once with the URL the user
/// must open. Text sent on `manual` is read as a pasted redirect URL or code, for a browser on
/// another machine. The future ends after the user approves and the tokens are stored.
pub async fn sign_in_browser(
    choice: &ProviderChoice,
    root: &Path,
    on_url: impl Fn(String),
    manual: UnboundedReceiver<String>,
) -> Result<(), AuthError> {
    if !matches!(choice, ProviderChoice::Anthropic) {
        return Err(AuthError::Unsupported(choice.label()));
    }
    let dir = provider_dir(choice, root)?;
    anthropic::sign_in(&dir, on_url, manual).await?;
    restrict_files(&dir);
    Ok(())
}

/// Resolve the stored login into a usable session without user interaction.
/// With `force_refresh`, a Copilot session token is exchanged again before expiry.
/// An Anthropic token refreshes only when it runs low, so `force_refresh` has no effect on it.
pub async fn resolve(
    choice: &ProviderChoice,
    root: &Path,
    force_refresh: bool,
) -> Result<Session, AuthError> {
    let dir = provider_dir(choice, root)?;
    if matches!(choice, ProviderChoice::Anthropic) {
        let (credentials, refresh_in) = anthropic::resolve(&dir).await?;
        restrict_files(&dir);
        return Ok(Session {
            credentials,
            refresh_in,
        });
    }
    if force_refresh && matches!(choice, ProviderChoice::Copilot) {
        let _ = std::fs::remove_file(dir.join(COPILOT_SESSION_FILE));
    }
    let credentials = authenticate(
        choice,
        &dir,
        copilot_auth::DeviceCodeHandler::default(),
        false,
    )
    .await?;
    let mut refresh_in = refresh_in(choice, &dir);
    if let Some(session) = &credentials.copilot {
        refresh_in = refresh_in.min(session.refresh_in());
    }
    Ok(Session {
        credentials,
        refresh_in,
    })
}

async fn authenticate(
    choice: &ProviderChoice,
    dir: &Path,
    handler: copilot_auth::DeviceCodeHandler,
    allow_device_flow: bool,
) -> Result<Credentials, AuthError> {
    ensure_private_dir(dir)?;
    let credentials = match choice {
        ProviderChoice::Copilot => {
            let authenticator = copilot_auth::Authenticator::new(
                copilot_auth::AuthSource::OAuth,
                Some(dir.join(COPILOT_ACCESS_TOKEN_FILE)),
                Some(dir.join(COPILOT_SESSION_FILE)),
                handler,
                allow_device_flow,
            );
            let client = CopilotConfig::new("")
                .client()
                .authenticate(&authenticator)
                .await?;
            let config = client.config();
            let api_key = config.api_key.expose().to_string();
            let base_url = config.base_url.clone();
            // Without a session, named models keep working on plans that allow them.
            let session = copilot::fetch_session(&api_key, &base_url).await.ok();
            Credentials {
                api_key,
                base_url,
                account_id: None,
                copilot: session.map(Arc::new),
            }
        }
        ProviderChoice::Chatgpt => {
            let authenticator = chatgpt::auth::Authenticator::new(
                chatgpt::auth::AuthSource::OAuth,
                Some(dir.join(CHATGPT_AUTH_FILE)),
                handler,
                allow_device_flow,
            );
            let client = OpenAIConfig::with_key(&chatgpt::DIALECT, "")
                .client()
                .authenticate(&authenticator)
                .await?;
            let config = client.config();
            Credentials {
                api_key: config.api_key.expose().to_string(),
                base_url: String::new(),
                account_id: config.account_id.clone(),
                copilot: None,
            }
        }
        other => return Err(AuthError::Unsupported(other.label())),
    };
    restrict_files(dir);
    Ok(credentials)
}

fn refresh_in(choice: &ProviderChoice, dir: &Path) -> Duration {
    let file = match choice {
        ProviderChoice::Copilot => COPILOT_SESSION_FILE,
        _ => CHATGPT_AUTH_FILE,
    };
    let expires_at = std::fs::read(dir.join(file))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|json| json.get("expires_at")?.as_i64());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default();
    match expires_at {
        Some(exp) => Duration::from_secs((exp - now - REFRESH_MARGIN_SECS).max(0) as u64)
            .clamp(MIN_REFRESH, MAX_REFRESH),
        None => FALLBACK_REFRESH,
    }
}

#[cfg(unix)]
pub(crate) fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
pub(crate) fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)
}

#[cfg(unix)]
fn restrict_files(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let _ = std::fs::set_permissions(entry.path(), std::fs::Permissions::from_mode(0o600));
    }
}

#[cfg(not(unix))]
fn restrict_files(_dir: &Path) {}
