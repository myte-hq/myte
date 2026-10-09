//! Sign-in with a Claude Pro or Max subscription, and the requests that login sends.
//!
//! Sign-in uses the authorization-code flow with PKCE. The user opens a URL in a browser.
//! The browser returns to a local callback server. When the browser runs on another machine,
//! the user pastes the final redirect URL or the code instead.
//!
//! An access token from this flow contains `sk-ant-oat`. [`client`] sees that marker and sends
//! the token as a Bearer credential with the Claude Code identity the API expects from
//! subscription tokens. Other keys keep the normal `x-api-key` request.
//!
//! The endpoints, the client id and the identity are not public API. Anthropic can change them.
//! Everything that depends on them lives in this module.

use std::path::Path;
use std::time::Duration;

use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine as _};
use bytes::Bytes;
use rig::http_client::{
    DynHttpClient, HeaderMap, HeaderValue, HttpClientExt, HttpMiddleware, Method, Request,
    ReqwestClient, Uri,
};
use rig::providers::anthropic::{Anthropic, AnthropicConfig};
use rig::wasm_compat::WasmBoxedFuture;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;
use url::Url;

use crate::provider::auth::{AuthError, Credentials, ensure_private_dir};

/// Name of the file that holds the stored login, inside the provider directory.
pub(crate) const LOGIN_FILE: &str = "auth.json";

const CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const AUTHORIZE_URL: &str = "https://claude.ai/oauth/authorize";
const TOKEN_URL: &str = "https://platform.claude.com/v1/oauth/token";
const CALLBACK_PORT: u16 = 53692;
const CALLBACK_PATH: &str = "/callback";
const REDIRECT_URI: &str = "http://localhost:53692/callback";
const SCOPES: &str = "org:create_api_key user:profile user:inference user:sessions:claude_code user:mcp_servers user:file_upload";

/// Access tokens of a subscription login contain this text.
const TOKEN_MARKER: &str = "sk-ant-oat";
const USER_AGENT: &str = "claude-cli/2.1.280";
/// The first system block of every request. The API expects it from subscription tokens.
const IDENTITY_PROMPT: &str = "You are Claude Code, Anthropic's official CLI for Claude.";
const BETAS: [&str; 2] = ["claude-code-20250219", "oauth-2025-04-20"];

/// The user has this long to finish the browser step.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);
/// A callback connection has this long to send its request line.
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_REQUEST_HEAD: usize = 8192;

/// A refresh starts when the access token has this many seconds left.
const REFRESH_MARGIN_SECS: i64 = 300;
/// A refresh task wakes this many seconds before the margin starts.
const WAKE_EARLY_SECS: i64 = 10;
const MIN_REFRESH: Duration = Duration::from_secs(15);
const MAX_REFRESH: Duration = Duration::from_secs(3600);
/// Wait before a failed refresh runs again while the access token still works.
const RETRY_REFRESH: Duration = Duration::from_secs(60);

/// The tokens of a signed-in account, as stored on disk.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredLogin {
    access_token: String,
    refresh_token: String,
    /// Unix time in seconds at which the access token stops working.
    expires_at: i64,
}

impl std::fmt::Debug for StoredLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredLogin")
            .field("access_token", &"<redacted>")
            .field("refresh_token", &"<redacted>")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Deserialize)]
struct TokenReply {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: i64,
}

fn fail(message: impl Into<String>) -> AuthError {
    AuthError::Anthropic(message.into())
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// True when `api_key` is an access token of a subscription login.
pub fn is_oauth_token(api_key: &str) -> bool {
    api_key.contains(TOKEN_MARKER)
}

/// The Anthropic client for `credentials`.
///
/// A subscription token sends as a Bearer credential with the Claude Code identity.
/// Any other key sends as `x-api-key`.
pub fn client(credentials: &Credentials) -> Anthropic {
    let mut config = AnthropicConfig::new(credentials.api_key.as_str());
    if !credentials.base_url.is_empty() {
        config = config.with_base_url(credentials.base_url.as_str());
    }
    if !is_oauth_token(&credentials.api_key) {
        return config.client();
    }
    for beta in BETAS {
        config = config.with_beta(beta);
    }
    config.connect(DynHttpClient::new(ReqwestClient::default()).with_middleware(ClaudeCodeIdentity))
}

/// Turns the API-key request of `rig` into the request of a subscription token.
struct ClaudeCodeIdentity;

impl HttpMiddleware for ClaudeCodeIdentity {
    fn before_request_headers<'a>(
        &'a self,
        _method: &'a Method,
        _uri: &'a Uri,
        headers: &'a mut HeaderMap,
    ) -> WasmBoxedFuture<'a, rig::http_client::Result<()>> {
        Box::pin(async move {
            if let Some(key) = headers.remove("x-api-key") {
                let mut bearer = HeaderValue::from_bytes(&[b"Bearer ", key.as_bytes()].concat())?;
                bearer.set_sensitive(true);
                headers.insert("authorization", bearer);
            }
            headers.insert("user-agent", HeaderValue::from_static(USER_AGENT));
            headers.insert("x-app", HeaderValue::from_static("cli"));
            headers.insert(
                "anthropic-dangerous-direct-browser-access",
                HeaderValue::from_static("true"),
            );
            Ok(())
        })
    }

    fn before_request_body<'a>(
        &'a self,
        _method: &'a Method,
        uri: &'a Uri,
        _headers: &'a HeaderMap,
        body: Bytes,
    ) -> WasmBoxedFuture<'a, rig::http_client::Result<Bytes>> {
        Box::pin(async move { Ok(with_identity_prompt(uri.path(), body)) })
    }
}

/// Put the identity prompt ahead of the system prompt of a Messages request.
/// Other requests and unreadable bodies pass through unchanged.
fn with_identity_prompt(path: &str, body: Bytes) -> Bytes {
    if !path.ends_with("/messages") {
        return body;
    }
    let Ok(Value::Object(mut request)) = serde_json::from_slice::<Value>(&body) else {
        return body;
    };
    let identity = json!({ "type": "text", "text": IDENTITY_PROMPT });
    let blocks = match request.remove("system") {
        None | Some(Value::Null) => vec![identity],
        Some(Value::String(text)) if text.is_empty() => vec![identity],
        Some(Value::String(text)) => vec![identity, json!({ "type": "text", "text": text })],
        Some(Value::Array(mut blocks)) => {
            if blocks.first().and_then(|block| block["text"].as_str()) == Some(IDENTITY_PROMPT) {
                return body;
            }
            blocks.insert(0, identity);
            blocks
        }
        Some(_) => return body,
    };
    request.insert("system".into(), Value::Array(blocks));
    serde_json::to_vec(&request)
        .map(Bytes::from)
        .unwrap_or(body)
}

struct Pkce {
    verifier: String,
    challenge: String,
}

impl Pkce {
    fn generate() -> Result<Self, AuthError> {
        Ok(Self::from_verifier(random_token()?))
    }

    fn from_verifier(verifier: String) -> Self {
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Self {
            verifier,
            challenge,
        }
    }
}

/// 32 random bytes, base64url encoded.
fn random_token() -> Result<String, AuthError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|err| fail(format!("no random source: {err}")))?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

fn authorize_url(challenge: &str, state: &str) -> Result<String, AuthError> {
    Url::parse_with_params(
        AUTHORIZE_URL,
        [
            ("code", "true"),
            ("client_id", CLIENT_ID),
            ("response_type", "code"),
            ("redirect_uri", REDIRECT_URI),
            ("scope", SCOPES),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
            ("state", state),
        ],
    )
    .map(String::from)
    .map_err(|err| fail(format!("bad authorize URL: {err}")))
}

/// Read a pasted redirect URL, a `code#state` pair, a query string or a bare code.
fn parse_authorization_input(input: &str) -> Option<(String, Option<String>)> {
    let value = input.trim();
    if value.is_empty() {
        return None;
    }
    let from_pairs = |pairs: &mut dyn Iterator<Item = (String, String)>| {
        let (mut code, mut state) = (None, None);
        for (key, value) in pairs {
            match key.as_str() {
                "code" => code = Some(value),
                "state" => state = Some(value),
                _ => {}
            }
        }
        code.map(|code| (code, state))
    };
    if value.starts_with("http")
        && let Ok(url) = Url::parse(value)
    {
        return from_pairs(
            &mut url
                .query_pairs()
                .map(|(key, value)| (key.into_owned(), value.into_owned())),
        );
    }
    if let Some((code, state)) = value.split_once('#') {
        return Some((code.to_string(), Some(state.to_string())));
    }
    if value.contains("code=") {
        return from_pairs(
            &mut url::form_urlencoded::parse(value.as_bytes())
                .map(|(key, value)| (key.into_owned(), value.into_owned())),
        );
    }
    Some((value.to_string(), None))
}

/// What the callback page answered, and the sign-in outcome it carries.
struct Reply {
    status: &'static str,
    message: String,
    outcome: Option<Result<(String, String), String>>,
}

fn route(target: &str, expected_state: &str) -> Reply {
    let bad = |message: &str| Reply {
        status: "400 Bad Request",
        message: message.into(),
        outcome: None,
    };
    let Ok(url) = Url::parse(&format!("http://localhost{target}")) else {
        return bad("Unreadable request.");
    };
    if url.path() != CALLBACK_PATH {
        return Reply {
            status: "404 Not Found",
            message: "Callback route not found.".into(),
            outcome: None,
        };
    }
    let param = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if let Some(error) = param("error") {
        return Reply {
            outcome: Some(Err(format!("Anthropic sign-in did not complete: {error}"))),
            ..bad(&format!("Anthropic sign-in did not complete: {error}"))
        };
    }
    let (Some(code), Some(state)) = (param("code"), param("state")) else {
        return bad("Missing code or state.");
    };
    if state != expected_state {
        return bad("State mismatch.");
    }
    Reply {
        status: "200 OK",
        message: "Anthropic sign-in completed. You can close this window.".into(),
        outcome: Some(Ok((code, state))),
    }
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn render(reply: &Reply) -> String {
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>myte</title></head>\
         <body><p>{}</p></body></html>",
        escape_html(&reply.message)
    );
    format!(
        "HTTP/1.1 {}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        reply.status,
        body.len()
    )
}

/// The request target of the first line, for a GET request.
async fn read_target(stream: &mut TcpStream) -> Option<String> {
    let mut head = Vec::new();
    let mut chunk = [0u8; 1024];
    while !head.contains(&b'\n') && head.len() < MAX_REQUEST_HEAD {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 {
            break;
        }
        head.extend_from_slice(&chunk[..read]);
    }
    let text = String::from_utf8_lossy(&head);
    let mut parts = text.lines().next()?.split_whitespace();
    (parts.next()? == "GET").then_some(())?;
    parts.next().map(str::to_string)
}

async fn answer(
    mut stream: TcpStream,
    expected_state: String,
    outcomes: UnboundedSender<Result<(String, String), String>>,
) {
    let target = tokio::time::timeout(CONNECTION_TIMEOUT, read_target(&mut stream)).await;
    let Ok(Some(target)) = target else {
        return;
    };
    let reply = route(&target, &expected_state);
    let _ = stream.write_all(render(&reply).as_bytes()).await;
    let _ = stream.shutdown().await;
    if let Some(outcome) = reply.outcome {
        let _ = outcomes.send(outcome);
    }
}

async fn serve(
    listener: TcpListener,
    expected_state: String,
    outcomes: UnboundedSender<Result<(String, String), String>>,
) {
    while let Ok((stream, _)) = listener.accept().await {
        tokio::spawn(answer(stream, expected_state.clone(), outcomes.clone()));
    }
}

/// Aborts its task when dropped.
struct AbortOnDrop(JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Wait for the callback or for pasted input, whichever comes first.
async fn wait_for_code(
    callbacks: &mut UnboundedReceiver<Result<(String, String), String>>,
    manual: &mut UnboundedReceiver<String>,
    expected_state: &str,
) -> Result<(String, String), AuthError> {
    let mut manual_open = true;
    loop {
        tokio::select! {
            Some(outcome) = callbacks.recv() => return outcome.map_err(fail),
            input = manual.recv(), if manual_open => match input {
                None => manual_open = false,
                Some(text) => {
                    let Some((code, state)) = parse_authorization_input(&text) else {
                        continue;
                    };
                    if state.as_deref().is_some_and(|state| state != expected_state) {
                        return Err(fail("the pasted login does not match this sign-in"));
                    }
                    return Ok((code, expected_state.to_string()));
                }
            },
            else => return Err(fail("the sign-in ended without a code")),
        }
    }
}

/// Run the interactive browser sign-in and store the login in `dir`.
///
/// `on_url` runs once with the URL the user must open. Text sent on `manual` is read as a
/// pasted redirect URL or code. The future ends after the tokens are stored.
/// When the callback port is busy, only pasted input can finish the sign-in.
pub async fn sign_in(
    dir: &Path,
    on_url: impl Fn(String),
    mut manual: UnboundedReceiver<String>,
) -> Result<(), AuthError> {
    let pkce = Pkce::generate()?;
    let state = random_token()?;
    let (outcome_tx, mut outcome_rx) = unbounded_channel();
    let _server = TcpListener::bind(("127.0.0.1", CALLBACK_PORT))
        .await
        .ok()
        .map(|listener| {
            AbortOnDrop(tokio::spawn(serve(
                listener,
                state.clone(),
                outcome_tx.clone(),
            )))
        });
    on_url(authorize_url(&pkce.challenge, &state)?);

    let wait = wait_for_code(&mut outcome_rx, &mut manual, &state);
    let (code, state) = tokio::time::timeout(SIGN_IN_TIMEOUT, wait)
        .await
        .map_err(|_| fail("the sign-in timed out"))??;
    let login = exchange_code(&code, &state, &pkce.verifier).await?;
    save(dir, &login)
}

async fn post_token(body: Value) -> Result<TokenReply, String> {
    let request = Request::builder()
        .method(Method::POST)
        .uri(TOKEN_URL)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body(serde_json::to_vec(&body).map_err(|err| err.to_string())?)
        .map_err(|err| err.to_string())?;
    let http = ReqwestClient::default();
    let call = async {
        let response = http
            .send::<_, Vec<u8>>(request)
            .await
            .map_err(|err| err.to_string())?;
        response.into_body().await.map_err(|err| err.to_string())
    };
    let bytes = tokio::time::timeout(HTTP_TIMEOUT, call)
        .await
        .map_err(|_| "the request timed out".to_string())??;
    serde_json::from_slice(&bytes).map_err(|err| format!("unreadable reply: {err}"))
}

fn login_from(reply: TokenReply, previous_refresh: Option<&str>) -> Result<StoredLogin, AuthError> {
    let refresh_token = reply
        .refresh_token
        .or_else(|| previous_refresh.map(str::to_string))
        .ok_or_else(|| fail("the token reply has no refresh token"))?;
    Ok(StoredLogin {
        access_token: reply.access_token,
        refresh_token,
        expires_at: now_secs() + reply.expires_in,
    })
}

async fn exchange_code(code: &str, state: &str, verifier: &str) -> Result<StoredLogin, AuthError> {
    let reply = post_token(json!({
        "grant_type": "authorization_code",
        "client_id": CLIENT_ID,
        "code": code,
        "state": state,
        "redirect_uri": REDIRECT_URI,
        "code_verifier": verifier,
    }))
    .await
    .map_err(|err| fail(format!("token exchange failed: {err}")))?;
    login_from(reply, None)
}

async fn refresh(login: &StoredLogin) -> Result<StoredLogin, AuthError> {
    let reply = post_token(json!({
        "grant_type": "refresh_token",
        "client_id": CLIENT_ID,
        "refresh_token": login.refresh_token,
    }))
    .await
    .map_err(|err| fail(format!("token refresh failed: {err}")))?;
    login_from(reply, Some(&login.refresh_token))
}

fn load(dir: &Path) -> Result<StoredLogin, AuthError> {
    let bytes = std::fs::read(dir.join(LOGIN_FILE)).map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => fail("not signed in"),
        _ => AuthError::Io(err),
    })?;
    serde_json::from_slice(&bytes)
        .map_err(|err| fail(format!("the stored login is unreadable: {err}")))
}

fn save(dir: &Path, login: &StoredLogin) -> Result<(), AuthError> {
    ensure_private_dir(dir)?;
    let bytes = serde_json::to_vec_pretty(login).map_err(|err| fail(err.to_string()))?;
    let temporary = dir.join(format!("{LOGIN_FILE}.tmp"));
    write_private(&temporary, &bytes)?;
    std::fs::rename(temporary, dir.join(LOGIN_FILE))?;
    Ok(())
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)
}

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, bytes)
}

/// Serializes refreshes. A refresh token works once, so two refreshes at the same time would
/// leave one of them with a dead token.
static REFRESH_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Load the stored login, refresh the access token when it runs low, and return the
/// credentials with the time to wait before the next call.
pub async fn resolve(dir: &Path) -> Result<(Credentials, Duration), AuthError> {
    let _guard = REFRESH_LOCK.lock().await;
    let mut login = load(dir)?;
    if login.expires_at - now_secs() <= REFRESH_MARGIN_SECS {
        match refresh(&login).await {
            Ok(fresh) => {
                save(dir, &fresh)?;
                login = fresh;
            }
            Err(_) if login.expires_at > now_secs() => {
                return Ok((credentials(&login), RETRY_REFRESH));
            }
            Err(err) => return Err(err),
        }
    }
    let wait = refresh_in(login.expires_at - now_secs());
    Ok((credentials(&login), wait))
}

fn credentials(login: &StoredLogin) -> Credentials {
    Credentials {
        api_key: login.access_token.clone(),
        ..Credentials::default()
    }
}

fn refresh_in(remaining_secs: i64) -> Duration {
    let wait = remaining_secs - REFRESH_MARGIN_SECS + WAKE_EARLY_SECS;
    Duration::from_secs(wait.max(0) as u64).clamp(MIN_REFRESH, MAX_REFRESH)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("myte-anthropic-{}", nanoid::nanoid!(8)))
    }

    fn sample_login(expires_at: i64) -> StoredLogin {
        StoredLogin {
            access_token: "sk-ant-oat01-secret".into(),
            refresh_token: "refresh-secret".into(),
            expires_at,
        }
    }

    #[test]
    fn pkce_challenge_matches_the_rfc_vector() {
        let pkce = Pkce::from_verifier("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into());
        assert_eq!(
            pkce.challenge,
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn random_tokens_differ_and_are_url_safe() {
        let (a, b) = (random_token().unwrap(), random_token().unwrap());
        assert_ne!(a, b);
        assert_eq!(a.len(), 43);
        assert!(
            a.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
        );
    }

    #[test]
    fn authorize_url_carries_every_parameter() {
        let url = Url::parse(&authorize_url("challenge", "state").unwrap()).unwrap();
        assert_eq!(url.host_str(), Some("claude.ai"));
        let pairs: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(pairs["client_id"], CLIENT_ID);
        assert_eq!(pairs["response_type"], "code");
        assert_eq!(pairs["redirect_uri"], REDIRECT_URI);
        assert_eq!(pairs["scope"], SCOPES);
        assert_eq!(pairs["code_challenge"], "challenge");
        assert_eq!(pairs["code_challenge_method"], "S256");
        assert_eq!(pairs["state"], "state");
        assert_eq!(pairs["code"], "true");
    }

    #[test]
    fn pasted_input_takes_every_shape() {
        let some =
            |code: &str, state: Option<&str>| Some((code.to_string(), state.map(String::from)));
        assert_eq!(parse_authorization_input("  "), None);
        assert_eq!(parse_authorization_input("abc"), some("abc", None));
        assert_eq!(
            parse_authorization_input("abc#xyz"),
            some("abc", Some("xyz"))
        );
        assert_eq!(
            parse_authorization_input("code=abc&state=xyz"),
            some("abc", Some("xyz"))
        );
        assert_eq!(
            parse_authorization_input("http://localhost:53692/callback?code=abc&state=xyz"),
            some("abc", Some("xyz"))
        );
        assert_eq!(
            parse_authorization_input("http://localhost:53692/callback"),
            None
        );
    }

    #[test]
    fn callback_accepts_only_a_matching_state() {
        let ok = route("/callback?code=abc&state=s1", "s1");
        assert_eq!(ok.status, "200 OK");
        assert_eq!(ok.outcome, Some(Ok(("abc".into(), "s1".into()))));

        let wrong = route("/callback?code=abc&state=other", "s1");
        assert_eq!(wrong.status, "400 Bad Request");
        assert!(wrong.outcome.is_none());

        assert!(route("/callback?code=abc", "s1").outcome.is_none());
        assert_eq!(route("/favicon.ico", "s1").status, "404 Not Found");
    }

    #[test]
    fn callback_error_ends_the_sign_in_and_the_page_escapes_it() {
        let reply = route("/callback?error=%3Cscript%3E", "s1");
        assert!(matches!(reply.outcome, Some(Err(_))));
        let page = render(&reply);
        assert!(page.contains("&lt;script&gt;"));
        assert!(!page.contains("<script>"));
    }

    #[tokio::test]
    async fn callback_server_answers_a_browser_and_reports_the_code() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, mut rx) = unbounded_channel();
        let _server = AbortOnDrop(tokio::spawn(serve(listener, "s1".into(), tx)));

        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        stream
            .write_all(b"GET /callback?code=abc&state=s1 HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .await
            .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.unwrap();
        assert!(answer.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(rx.recv().await, Some(Ok(("abc".into(), "s1".into()))));
    }

    #[tokio::test]
    async fn pasted_login_finishes_the_wait() {
        let (_callback_tx, mut callbacks) = unbounded_channel();
        let (manual_tx, mut manual) = unbounded_channel();
        manual_tx.send("   ".into()).unwrap();
        manual_tx.send("abc#s1".into()).unwrap();
        let outcome = wait_for_code(&mut callbacks, &mut manual, "s1")
            .await
            .unwrap();
        assert_eq!(outcome, ("abc".to_string(), "s1".to_string()));
    }

    #[tokio::test]
    async fn pasted_login_of_another_sign_in_is_rejected() {
        let (_callback_tx, mut callbacks) = unbounded_channel();
        let (manual_tx, mut manual) = unbounded_channel();
        manual_tx.send("abc#other".into()).unwrap();
        assert!(
            wait_for_code(&mut callbacks, &mut manual, "s1")
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn callback_wins_when_the_paste_channel_is_closed() {
        let (callback_tx, mut callbacks) = unbounded_channel();
        let (manual_tx, mut manual) = unbounded_channel::<String>();
        drop(manual_tx);
        callback_tx.send(Ok(("abc".into(), "s1".into()))).unwrap();
        let outcome = wait_for_code(&mut callbacks, &mut manual, "s1")
            .await
            .unwrap();
        assert_eq!(outcome.0, "abc");
    }

    #[test]
    fn only_subscription_tokens_are_detected() {
        assert!(is_oauth_token("sk-ant-oat01-abc"));
        assert!(!is_oauth_token("sk-ant-api03-abc"));
        assert!(!is_oauth_token(""));
    }

    #[tokio::test]
    async fn middleware_swaps_the_api_key_for_a_bearer_token() {
        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", HeaderValue::from_static("sk-ant-oat01-abc"));
        let uri = "https://api.anthropic.com/v1/messages".parse().unwrap();
        ClaudeCodeIdentity
            .before_request_headers(&Method::POST, &uri, &mut headers)
            .await
            .unwrap();
        assert!(!headers.contains_key("x-api-key"));
        assert_eq!(headers["authorization"], "Bearer sk-ant-oat01-abc");
        assert!(headers["authorization"].is_sensitive());
        assert_eq!(headers["user-agent"], USER_AGENT);
        assert_eq!(headers["x-app"], "cli");
    }

    fn system_of(body: &Bytes) -> Value {
        serde_json::from_slice::<Value>(body).unwrap()["system"].clone()
    }

    #[test]
    fn identity_prompt_leads_an_array_system_prompt() {
        let body = Bytes::from(
            json!({ "model": "m", "system": [{ "type": "text", "text": "Be a DM." }] }).to_string(),
        );
        let out = with_identity_prompt("/v1/messages", body);
        assert_eq!(
            system_of(&out),
            json!([
                { "type": "text", "text": IDENTITY_PROMPT },
                { "type": "text", "text": "Be a DM." },
            ])
        );
    }

    #[test]
    fn identity_prompt_covers_a_string_and_a_missing_system_prompt() {
        let text = Bytes::from(json!({ "system": "Be a DM." }).to_string());
        assert_eq!(
            system_of(&with_identity_prompt("/v1/messages", text)),
            json!([
                { "type": "text", "text": IDENTITY_PROMPT },
                { "type": "text", "text": "Be a DM." },
            ])
        );
        let none = Bytes::from(json!({ "model": "m" }).to_string());
        assert_eq!(
            system_of(&with_identity_prompt("/v1/messages", none)),
            json!([{ "type": "text", "text": IDENTITY_PROMPT }])
        );
    }

    #[test]
    fn identity_prompt_is_added_once_and_only_to_messages() {
        let body = Bytes::from(json!({ "system": "x" }).to_string());
        let once = with_identity_prompt("/v1/messages", body.clone());
        assert_eq!(with_identity_prompt("/v1/messages", once.clone()), once);
        assert_eq!(with_identity_prompt("/v1/models", body.clone()), body);
        let junk = Bytes::from_static(b"not json");
        assert_eq!(with_identity_prompt("/v1/messages", junk.clone()), junk);
    }

    #[test]
    fn login_survives_a_round_trip_with_private_permissions() {
        let dir = scratch_dir();
        let login = sample_login(now_secs() + 3600);
        save(&dir, &login).unwrap();
        assert_eq!(load(&dir).unwrap(), login);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join(LOGIN_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_login_says_so() {
        let err = load(&scratch_dir()).unwrap_err();
        assert_eq!(err.to_string(), "not signed in");
    }

    #[tokio::test]
    async fn a_fresh_login_resolves_without_a_network_call() {
        let dir = scratch_dir();
        save(&dir, &sample_login(now_secs() + 20_000)).unwrap();
        let (credentials, wait) = resolve(&dir).await.unwrap();
        assert_eq!(credentials.api_key, "sk-ant-oat01-secret");
        assert!(credentials.base_url.is_empty());
        assert_eq!(wait, MAX_REFRESH);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refresh_waits_until_just_before_the_margin() {
        assert_eq!(refresh_in(20_000), MAX_REFRESH);
        assert_eq!(
            refresh_in(REFRESH_MARGIN_SECS + 600),
            Duration::from_secs(610)
        );
        assert_eq!(refresh_in(0), MIN_REFRESH);
        assert_eq!(refresh_in(-50), MIN_REFRESH);
    }

    #[test]
    fn a_reply_without_a_refresh_token_keeps_the_old_one() {
        let reply = || TokenReply {
            access_token: "a".into(),
            refresh_token: None,
            expires_in: 60,
        };
        assert_eq!(
            login_from(reply(), Some("old")).unwrap().refresh_token,
            "old"
        );
        assert!(login_from(reply(), None).is_err());
    }

    #[test]
    fn debug_output_hides_the_tokens() {
        let text = format!("{:?}", sample_login(1));
        assert!(!text.contains("secret"));
    }

    #[test]
    fn a_subscription_token_builds_a_client() {
        let credentials = Credentials {
            api_key: "sk-ant-oat01-abc".into(),
            ..Credentials::default()
        };
        assert_eq!(client(&credentials).config().betas, BETAS);
        let keyed = Credentials {
            api_key: "sk-ant-api03-abc".into(),
            ..Credentials::default()
        };
        assert!(client(&keyed).config().betas.is_empty());
    }
}
