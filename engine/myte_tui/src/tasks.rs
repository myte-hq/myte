use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use myte_dm::models::{self, ModelListing};
use myte_dm::provider::ProviderChoice;
use myte_dm::provider::auth::{self, CredentialHandle, Credentials, DeviceCode};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;

/// Wait before a failed token refresh runs again.
const RETRY_AFTER: Duration = Duration::from_secs(60);

/// Messages from background auth tasks to the app loop.
#[derive(Debug)]
pub enum TaskEvent {
    /// A sign-in needs the user to open a URL and type a code.
    DeviceCode { login: u64, code: DeviceCode },
    /// A browser sign-in needs the user to open a URL.
    BrowserUrl { login: u64, url: String },
    /// A sign-in finished and the login is stored.
    SignedIn { login: u64 },
    /// A sign-in failed or timed out.
    SignInFailed { login: u64, message: String },
    /// The refresh task stored a fresh session token in the harness.
    SessionReady,
    /// The refresh task could not get a session token.
    SessionFailed(String),
    /// The model list a picker asked for.
    Models {
        request: u64,
        result: Result<ModelListing, String>,
    },
}

/// How a model lookup gets its credentials.
pub enum ModelAccess {
    /// Typed in by the user.
    Keyed(Credentials),
    /// The stored OAuth login. A non-empty `base_url` overrides the endpoint the login names.
    Login { root: PathBuf, base_url: String },
}

/// Aborts its task when dropped. Closing a popup or replacing a session stops the work.
pub struct AbortOnDrop(JoinHandle<()>);

impl AbortOnDrop {
    pub fn new(handle: JoinHandle<()>) -> Self {
        Self(handle)
    }
}

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Identify one background request, so late events from an old request are ignored.
pub fn next_request_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Run the interactive sign-in of `choice` in the background.
pub fn spawn_sign_in(
    choice: ProviderChoice,
    root: PathBuf,
    login: u64,
    tx: UnboundedSender<TaskEvent>,
) -> AbortOnDrop {
    AbortOnDrop::new(tokio::spawn(async move {
        let code_tx = tx.clone();
        let result = auth::sign_in(&choice, &root, move |code| {
            let _ = code_tx.send(TaskEvent::DeviceCode { login, code });
        })
        .await;
        let _ = tx.send(match result {
            Ok(()) => TaskEvent::SignedIn { login },
            Err(err) => TaskEvent::SignInFailed {
                login,
                message: err.to_string(),
            },
        });
    }))
}

/// Run the browser sign-in of `choice` in the background.
/// Text sent on the returned channel is read as a pasted redirect URL or code.
pub fn spawn_browser_sign_in(
    choice: ProviderChoice,
    root: PathBuf,
    login: u64,
    tx: UnboundedSender<TaskEvent>,
) -> (AbortOnDrop, UnboundedSender<String>) {
    let (manual_tx, manual_rx) = unbounded_channel();
    let task = AbortOnDrop::new(tokio::spawn(async move {
        let url_tx = tx.clone();
        let result = auth::sign_in_browser(
            &choice,
            &root,
            move |url| {
                let _ = url_tx.send(TaskEvent::BrowserUrl { login, url });
            },
            manual_rx,
        )
        .await;
        let _ = tx.send(match result {
            Ok(()) => TaskEvent::SignedIn { login },
            Err(err) => TaskEvent::SignInFailed {
                login,
                message: err.to_string(),
            },
        });
    }));
    (task, manual_tx)
}

/// Keep the harness credentials fresh for an OAuth provider.
/// The task loads the stored login, then refreshes the session token before it expires.
/// A non-empty `base_url` overrides the endpoint the provider names.
pub fn spawn_session(
    choice: ProviderChoice,
    root: PathBuf,
    credentials: CredentialHandle,
    base_url: String,
    tx: UnboundedSender<TaskEvent>,
) -> AbortOnDrop {
    AbortOnDrop::new(tokio::spawn(async move {
        let mut refresh = false;
        loop {
            let wait = match auth::resolve(&choice, &root, refresh).await {
                Ok(session) => {
                    let mut fresh = session.credentials;
                    if !base_url.is_empty() {
                        fresh.base_url = base_url.clone();
                    }
                    credentials.set(fresh);
                    refresh = true;
                    let _ = tx.send(TaskEvent::SessionReady);
                    session.refresh_in
                }
                Err(err) => {
                    let _ = tx.send(TaskEvent::SessionFailed(err.to_string()));
                    RETRY_AFTER
                }
            };
            tokio::time::sleep(wait).await;
        }
    }))
}

/// List the models of `choice` in the background.
pub fn spawn_models(
    choice: ProviderChoice,
    access: ModelAccess,
    request: u64,
    tx: UnboundedSender<TaskEvent>,
) -> AbortOnDrop {
    AbortOnDrop::new(tokio::spawn(async move {
        let result = match resolve_access(&choice, access).await {
            Ok(credentials) => models::list(&choice, &credentials)
                .await
                .map_err(|err| err.to_string()),
            Err(message) => Err(message),
        };
        let _ = tx.send(TaskEvent::Models { request, result });
    }))
}

async fn resolve_access(
    choice: &ProviderChoice,
    access: ModelAccess,
) -> Result<Credentials, String> {
    match access {
        ModelAccess::Keyed(credentials) => Ok(credentials),
        ModelAccess::Login { root, base_url } => {
            let session = auth::resolve(choice, &root, false)
                .await
                .map_err(|err| err.to_string())?;
            let mut credentials = session.credentials;
            if !base_url.is_empty() {
                credentials.base_url = base_url;
            }
            Ok(credentials)
        }
    }
}
