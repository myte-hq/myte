//! GitHub Copilot "auto" sessions.
//!
//! Student and free plans cannot pick a model by name. Copilot answers a named model with
//! `model_not_supported` unless the request carries a session token from `POST /models/session`.
//! The reply lists the models that session may use. Some of them speak only the Responses API.
//!
//! The endpoint and its headers are not public API. GitHub can change them.
//! Everything that depends on them lives in this module.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use std::time::Duration;

use rig::DynModel;
use rig::driver::Model;
use rig::http_client::middleware::HttpMiddleware;
use rig::http_client::{
    DynHttpClient, HeaderMap, HeaderValue, HttpClientExt, Method, ReqwestClient, Request,
};
use rig::operation::Completion;
use rig::providers::copilot::wire::{CopilotWire, DIALECT};
use rig::providers::copilot::{CopilotConfig, CopilotIntent};
use rig::providers::openai::wire::OpenAiWire;
use rig::providers::openai::{OpenAIConfig, Route};
use rig::wasm_compat::WasmBoxedFuture;
use serde_json::{Value, json};

use crate::auth::{CredentialHandle, Credentials};

/// The model id that means "let the server pick".
pub const AUTO_MODEL: &str = "auto";

const DEFAULT_BASE_URL: &str = "https://api.githubcopilot.com";
const INTEGRATION_ID: &str = "vscode-chat";
const EDITOR_VERSION: &str = "vscode/1.107.0";
const EDITOR_PLUGIN_VERSION: &str = "copilot-chat/0.35.0";
const USER_AGENT: &str = "GitHubCopilotChat/0.35.0";
const API_VERSION: &str = "2026-08-01";

/// A refresh starts this long before the session token expires.
const REFRESH_MARGIN_SECS: i64 = 300;
const MIN_REFRESH: Duration = Duration::from_secs(15);

/// What an auto session allows: a token, the models it may use and how to reach them.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct CopilotSession {
    /// Sent as `Copilot-Session-Token` on every request.
    pub session_token: String,
    /// Unix time in seconds at which the session token stops working.
    pub expires_at: i64,
    /// Model ids the session may use, in the order the server prefers them.
    pub available_models: Vec<String>,
    /// The model the server picks for [`AUTO_MODEL`].
    pub selected_model: Option<String>,
    /// Display names by model id.
    pub names: HashMap<String, String>,
    /// Models that have no Chat Completions endpoint.
    pub responses_only: HashSet<String>,
}

impl std::fmt::Debug for CopilotSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CopilotSession")
            .field("session_token", &"<redacted>")
            .field("expires_at", &self.expires_at)
            .field("available_models", &self.available_models)
            .field("selected_model", &self.selected_model)
            .finish_non_exhaustive()
    }
}

impl CopilotSession {
    /// Read the reply of `POST /models/session`, with the reply of `GET /models` when known.
    pub fn from_replies(session: &Value, catalog: Option<&Value>) -> Result<Self, String> {
        let session_token = session
            .get("session_token")
            .and_then(Value::as_str)
            .filter(|token| !token.is_empty())
            .ok_or("the session reply has no session token")?
            .to_string();
        let ids = |key: &str| -> Vec<String> {
            session
                .get(key)
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|id| id.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        let available_models = ids("available_models");
        if available_models.is_empty() {
            return Err("the session lists no models".into());
        }

        let mut names = HashMap::new();
        let mut responses_only = HashSet::new();
        let entries = catalog
            .and_then(|catalog| catalog.get("data"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        for entry in entries {
            let Some(id) = entry.get("id").and_then(Value::as_str) else {
                continue;
            };
            if let Some(name) = entry.get("name").and_then(Value::as_str) {
                names.insert(id.to_string(), name.to_string());
            }
            let endpoints: Vec<&str> = entry
                .get("supported_endpoints")
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            if endpoints.contains(&"/responses") && !endpoints.contains(&"/chat/completions") {
                responses_only.insert(id.to_string());
            }
        }

        Ok(Self {
            session_token,
            expires_at: session
                .get("expires_at")
                .and_then(Value::as_i64)
                .unwrap_or_default(),
            selected_model: session
                .get("selected_model")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| available_models.first().cloned()),
            available_models,
            names,
            responses_only,
        })
    }

    /// The model id a request for `requested` goes out with.
    pub fn resolve(&self, requested: &str) -> String {
        if requested == AUTO_MODEL
            && let Some(selected) = &self.selected_model
        {
            return selected.clone();
        }
        requested.to_string()
    }

    /// The endpoint `model` needs, when it differs from the default routing.
    pub fn route(&self, model: &str) -> Option<Route> {
        self.responses_only
            .contains(model)
            .then_some(Route::Responses)
    }

    /// How long until the session token needs a refresh.
    pub fn refresh_in(&self) -> Duration {
        let ttl = self.expires_at - now_secs();
        let wait = (ttl - REFRESH_MARGIN_SECS).max(ttl / 2).max(0);
        Duration::from_secs(wait as u64).max(MIN_REFRESH)
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// Ask Copilot for an auto session.
pub async fn fetch_session(api_key: &str, base_url: &str) -> Result<CopilotSession, String> {
    let base = if base_url.is_empty() {
        DEFAULT_BASE_URL
    } else {
        base_url
    }
    .trim_end_matches('/');
    let http = ReqwestClient::default();
    let session = send_json(
        &http,
        api_key,
        Method::POST,
        format!("{base}/models/session"),
        Some(json!({ "auto_mode": { "model_hints": [AUTO_MODEL] } })),
    )
    .await?;
    // The catalog adds display names and endpoints. The session works without it.
    let catalog = send_json(&http, api_key, Method::GET, format!("{base}/models"), None)
        .await
        .ok();
    CopilotSession::from_replies(&session, catalog.as_ref())
}

async fn send_json(
    http: &impl HttpClientExt,
    api_key: &str,
    method: Method,
    uri: String,
    body: Option<Value>,
) -> Result<Value, String> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {api_key}"))
        .header("copilot-integration-id", INTEGRATION_ID)
        .header("editor-version", EDITOR_VERSION)
        .header("editor-plugin-version", EDITOR_PLUGIN_VERSION)
        .header("user-agent", USER_AGENT)
        .header("accept", "application/json");
    for (name, value) in identity_headers() {
        builder = builder.header(name, value);
    }
    let payload = match body {
        Some(body) => {
            builder = builder.header("content-type", "application/json");
            serde_json::to_vec(&body).map_err(|err| err.to_string())?
        }
        None => Vec::new(),
    };
    let request = builder.body(payload).map_err(|err| err.to_string())?;
    let response = http
        .send::<_, Vec<u8>>(request)
        .await
        .map_err(|err| err.to_string())?;
    let bytes = response
        .into_body()
        .await
        .map_err(|err| err.to_string())?;
    serde_json::from_slice(&bytes).map_err(|err| format!("unreadable reply: {err}"))
}

/// Ids that stay the same for the life of the process, as an editor session keeps them.
fn identity_headers() -> [(&'static str, String); 4] {
    static IDS: OnceLock<(String, String)> = OnceLock::new();
    let (session, machine) = IDS.get_or_init(|| (uuid_like(), uuid_like()));
    [
        ("x-github-api-version", API_VERSION.to_string()),
        ("vscode-sessionid", session.clone()),
        ("vscode-machineid", machine.clone()),
        ("editor-device-id", machine.clone()),
    ]
}

fn uuid_like() -> String {
    const HEX: [char; 16] = [
        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
    ];
    let raw = nanoid::format(nanoid::rngs::default, &HEX, 32);
    format!(
        "{}-{}-4{}-a{}-{}",
        &raw[0..8],
        &raw[8..12],
        &raw[13..16],
        &raw[17..20],
        &raw[20..32]
    )
}

/// Adds the editor identity and the live session token to every Copilot request.
struct SessionHeaders {
    credentials: CredentialHandle,
}

impl HttpMiddleware for SessionHeaders {
    fn before_request_headers<'a>(
        &'a self,
        _method: &'a Method,
        _uri: &'a rig::http_client::Uri,
        headers: &'a mut HeaderMap,
    ) -> WasmBoxedFuture<'a, rig::http_client::Result<()>> {
        let session = self.credentials.get().copilot;
        Box::pin(async move {
            for (name, value) in identity_headers() {
                headers.insert(name, HeaderValue::from_str(&value)?);
            }
            if let Some(session) = session {
                let mut token = HeaderValue::from_str(&session.session_token)?;
                token.set_sensitive(true);
                headers.insert("copilot-session-token", token);
            }
            Ok(())
        })
    }
}

fn transport(credentials: CredentialHandle) -> DynHttpClient {
    DynHttpClient::new(ReqwestClient::default()).with_middleware(SessionHeaders { credentials })
}

/// The Copilot model for `requested`, built from the live credentials.
///
/// Without a session, Copilot behaves as before: `rig` picks the endpoint from the model id.
pub fn completion_model(handle: &CredentialHandle, requested: &str) -> DynModel<Completion> {
    let creds: Credentials = handle.get();
    let model = match &creds.copilot {
        Some(session) => session.resolve(requested),
        None => requested.to_string(),
    };
    let mut config = CopilotConfig::new(creds.api_key.as_str());
    if !creds.base_url.is_empty() {
        config = config.with_base_url(creds.base_url.as_str());
    }
    let mut openai = OpenAIConfig::with_key(&DIALECT, config.api_key.clone())
        .with_base_url(config.base_url.clone());
    if let Some(route) = creds.copilot.as_ref().and_then(|s| s.route(&model)) {
        openai = openai.with_route(route);
    }
    let wire = CopilotWire {
        wire: OpenAiWire::new(openai, model),
        intent: CopilotIntent::default(),
    };
    Model::new(wire, transport(handle.clone())).erase()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn session_reply() -> Value {
        json!({
            "available_models": ["mai-code-1.1-flash", "gpt-5-mini", "claude-haiku-4.5"],
            "selected_model": "mai-code-1.1-flash",
            "session_token": "secret",
            "expires_at": now_secs() + 3600,
        })
    }

    fn catalog_reply() -> Value {
        json!({ "data": [
            { "id": "mai-code-1.1-flash", "name": "MAI Code", "supported_endpoints": ["/responses", "ws:/responses"] },
            { "id": "gpt-5-mini", "name": "GPT-5 mini", "supported_endpoints": ["/chat/completions", "/responses"] },
            { "id": "claude-haiku-4.5", "supported_endpoints": ["/chat/completions", "/v1/messages"] },
            { "id": "gpt-4.1" },
        ]})
    }

    #[test]
    fn only_models_without_chat_completions_take_the_responses_route() {
        let session =
            CopilotSession::from_replies(&session_reply(), Some(&catalog_reply())).unwrap();
        assert_eq!(session.route("mai-code-1.1-flash"), Some(Route::Responses));
        assert_eq!(session.route("gpt-5-mini"), None);
        assert_eq!(session.route("claude-haiku-4.5"), None);
        assert_eq!(session.route("gpt-4.1"), None);
    }

    #[test]
    fn auto_resolves_to_the_server_pick() {
        let session = CopilotSession::from_replies(&session_reply(), None).unwrap();
        assert_eq!(session.resolve(AUTO_MODEL), "mai-code-1.1-flash");
        assert_eq!(session.resolve("gpt-5-mini"), "gpt-5-mini");
    }

    #[test]
    fn auto_falls_back_to_the_first_model_when_the_server_names_none() {
        let mut reply = session_reply();
        reply.as_object_mut().unwrap().remove("selected_model");
        let session = CopilotSession::from_replies(&reply, None).unwrap();
        assert_eq!(session.resolve(AUTO_MODEL), "mai-code-1.1-flash");
    }

    #[test]
    fn a_reply_without_token_or_models_is_an_error() {
        assert!(CopilotSession::from_replies(&json!({}), None).is_err());
        let empty = json!({ "session_token": "x", "available_models": [] });
        assert!(CopilotSession::from_replies(&empty, None).is_err());
    }

    #[test]
    fn refresh_comes_before_expiry_and_never_below_the_minimum() {
        let session = CopilotSession::from_replies(&session_reply(), None).unwrap();
        let wait = session.refresh_in();
        assert!(wait > Duration::from_secs(3000) && wait < Duration::from_secs(3600));
        let expired = CopilotSession {
            expires_at: 0,
            ..session
        };
        assert_eq!(expired.refresh_in(), MIN_REFRESH);
    }

    #[test]
    fn debug_output_hides_the_token() {
        let session = CopilotSession::from_replies(&session_reply(), None).unwrap();
        assert!(!format!("{session:?}").contains("secret"));
    }

    #[test]
    fn ids_look_like_uuids() {
        let id = uuid_like();
        assert_eq!(id.len(), 36);
        assert_eq!(id.matches('-').count(), 4);
    }

    #[tokio::test]
    async fn middleware_adds_the_session_token_and_identity() {
        let session = CopilotSession::from_replies(&session_reply(), None).unwrap();
        let handle = CredentialHandle::new(Credentials {
            copilot: Some(Arc::new(session)),
            ..Credentials::default()
        });
        let hook = SessionHeaders {
            credentials: handle.clone(),
        };
        let mut headers = HeaderMap::new();
        let uri = "https://example.test".parse().unwrap();
        hook.before_request_headers(&Method::POST, &uri, &mut headers)
            .await
            .unwrap();
        assert_eq!(headers["copilot-session-token"], "secret");
        assert_eq!(headers["x-github-api-version"], API_VERSION);
        assert!(headers.contains_key("vscode-machineid"));

        handle.set(Credentials::default());
        let mut headers = HeaderMap::new();
        hook.before_request_headers(&Method::POST, &uri, &mut headers)
            .await
            .unwrap();
        assert!(!headers.contains_key("copilot-session-token"));
    }
}
