use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use myte_dm::auth::{self, CredentialHandle, DeviceCode};
use myte_dm::provider::ProviderChoice;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;

/// Wait before a failed token refresh runs again.
const RETRY_AFTER: Duration = Duration::from_secs(60);

/// Messages from background auth tasks to the app loop.
#[derive(Debug)]
pub enum AuthEvent {
    /// A sign-in needs the user to open a URL and type a code.
    DeviceCode { login: u64, code: DeviceCode },
    /// A sign-in finished and the login is stored.
    SignedIn { login: u64 },
    /// A sign-in failed or timed out.
    SignInFailed { login: u64, message: String },
    /// The refresh task stored a fresh session token in the engine.
    SessionReady,
    /// The refresh task could not get a session token.
    SessionFailed(String),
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

/// Identify one sign-in attempt, so late events from an old attempt are ignored.
pub fn next_login_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Run the interactive sign-in of `choice` in the background.
pub fn spawn_sign_in(
    choice: ProviderChoice,
    root: PathBuf,
    login: u64,
    tx: UnboundedSender<AuthEvent>,
) -> AbortOnDrop {
    AbortOnDrop::new(tokio::spawn(async move {
        let code_tx = tx.clone();
        let result = auth::sign_in(&choice, &root, move |code| {
            let _ = code_tx.send(AuthEvent::DeviceCode { login, code });
        })
        .await;
        let _ = tx.send(match result {
            Ok(()) => AuthEvent::SignedIn { login },
            Err(err) => AuthEvent::SignInFailed {
                login,
                message: err.to_string(),
            },
        });
    }))
}

/// Keep the engine credentials fresh for an OAuth provider.
/// The task loads the stored login, then refreshes the session token before it expires.
/// A non-empty `base_url` overrides the endpoint the provider names.
pub fn spawn_session(
    choice: ProviderChoice,
    root: PathBuf,
    credentials: CredentialHandle,
    base_url: String,
    tx: UnboundedSender<AuthEvent>,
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
                    let _ = tx.send(AuthEvent::SessionReady);
                    session.refresh_in
                }
                Err(err) => {
                    let _ = tx.send(AuthEvent::SessionFailed(err.to_string()));
                    RETRY_AFTER
                }
            };
            tokio::time::sleep(wait).await;
        }
    }))
}
