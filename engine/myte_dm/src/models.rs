//! Model lists of the supported providers.
//!
//! [`list`] asks the provider for the models the credentials can use.
//! When that fails, it falls back to the model catalog that ships with `rig`.

use std::collections::HashMap;
use std::sync::Arc;

use rig::catalog::Catalog;
use rig::model::ModelList;
use rig::providers::chatgpt;
use rig::providers::copilot::CopilotConfig;
use rig::providers::gemini::GeminiConfig;
use rig::providers::ollama::OllamaConfig;
use rig::providers::openai::OpenAIConfig;
use rig::providers::openai::wire::Dialect;
use rig::providers::openai::{self};

use crate::provider::ProviderChoice;
use crate::provider::anthropic;
use crate::provider::auth::Credentials;
use crate::provider::copilot::{self, CopilotSession};

/// One model a provider offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelChoice {
    pub id: String,
    /// Display name, when it differs from the id.
    pub name: Option<String>,
    /// Whether the model calls tools. `None` when the catalog does not know the model.
    pub tools: Option<bool>,
}

/// Where a model list came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelSource {
    /// The provider answered.
    Live,
    /// The provider did not answer. The list comes from the catalog in this build.
    BuiltIn { reason: String },
}

#[derive(Clone, Debug)]
pub struct ModelListing {
    pub models: Vec<ModelChoice>,
    pub source: ModelSource,
}

/// The provider has no usable list and the catalog has no models for it.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ModelsError(pub String);

/// Name of the provider in the model catalog.
fn catalog_vendor(choice: &ProviderChoice) -> Option<&'static str> {
    match choice {
        ProviderChoice::Anthropic => Some("anthropic"),
        ProviderChoice::Azure => None,
        ProviderChoice::Chatgpt => Some("chatgpt"),
        ProviderChoice::Copilot => Some("copilot"),
        ProviderChoice::DeepSeek => Some("deepseek"),
        ProviderChoice::Gemini => Some("gcp.gemini"),
        ProviderChoice::Groq => Some("groq"),
        ProviderChoice::HuggingFace => Some("huggingface"),
        ProviderChoice::Mistral => Some("mistral"),
        // A server lists its own models. Catalog entries would mislead.
        ProviderChoice::Ollama => None,
    }
}

/// List the models `credentials` can use on `choice`.
pub async fn list(
    choice: &ProviderChoice,
    credentials: &Credentials,
) -> Result<ModelListing, ModelsError> {
    if *choice == ProviderChoice::Azure {
        return Err(ModelsError(
            "Azure OpenAI uses your own deployment names. Type the deployment name.".into(),
        ));
    }
    let tools = tool_support(choice);
    if *choice == ProviderChoice::Copilot
        && let Some(listing) = copilot_listing(credentials, &tools).await
    {
        return Ok(listing);
    }
    match fetch(choice, credentials).await {
        Ok(listed) => {
            let models = from_live(listed, &tools);
            if models.is_empty() {
                fall_back(choice, "the provider returned no models".into())
            } else {
                Ok(ModelListing {
                    models,
                    source: ModelSource::Live,
                })
            }
        }
        Err(reason) => fall_back(choice, reason),
    }
}

/// The models of a Copilot auto session, led by the `auto` entry. `None` when Copilot gives no session.
async fn copilot_listing(
    creds: &Credentials,
    tools: &HashMap<&'static str, bool>,
) -> Option<ModelListing> {
    let session = match &creds.copilot {
        Some(session) => session.clone(),
        None => Arc::new(
            copilot::fetch_session(&creds.api_key, &creds.base_url)
                .await
                .ok()?,
        ),
    };
    Some(ModelListing {
        models: from_session(&session, tools),
        source: ModelSource::Live,
    })
}

fn from_session(session: &CopilotSession, tools: &HashMap<&'static str, bool>) -> Vec<ModelChoice> {
    let picked = session.resolve(copilot::AUTO_MODEL);
    let auto = ModelChoice {
        id: copilot::AUTO_MODEL.into(),
        name: Some(format!("Auto (the server picks, now {picked})")),
        tools: None,
    };
    let named = session
        .available_models
        .iter()
        .filter(|id| id.as_str() != copilot::AUTO_MODEL)
        .map(|id| ModelChoice {
            id: id.clone(),
            name: session.names.get(id).filter(|name| *name != id).cloned(),
            tools: tools.get(id.as_str()).copied(),
        });
    std::iter::once(auto).chain(named).collect()
}

fn fall_back(choice: &ProviderChoice, reason: String) -> Result<ModelListing, ModelsError> {
    let models = from_catalog(choice);
    if models.is_empty() {
        return Err(ModelsError(reason));
    }
    Ok(ModelListing {
        models,
        source: ModelSource::BuiltIn { reason },
    })
}

async fn fetch(choice: &ProviderChoice, creds: &Credentials) -> Result<ModelList, String> {
    #[allow(clippy::result_large_err)]
    fn openai_dialect(
        dialect: &'static Dialect,
        creds: &Credentials,
    ) -> impl std::future::Future<Output = Result<ModelList, rig::ProviderError>> {
        let mut cfg = OpenAIConfig::with_key(dialect, creds.api_key.as_str());
        if !creds.base_url.is_empty() {
            cfg = cfg.with_base_url(creds.base_url.as_str());
        }
        cfg.account_id = creds.account_id.clone();
        let client = cfg.client();
        async move { client.list_models().await }
    }

    let result = match choice {
        ProviderChoice::Anthropic => anthropic::client(creds).list_models().await,
        ProviderChoice::Azure => unreachable!("Azure is handled before the fetch"),
        ProviderChoice::Chatgpt => openai_dialect(&chatgpt::DIALECT, creds).await,
        ProviderChoice::Copilot => {
            let mut cfg = CopilotConfig::new(creds.api_key.as_str());
            if !creds.base_url.is_empty() {
                cfg = cfg.with_base_url(creds.base_url.as_str());
            }
            cfg.client().list_models().await
        }
        ProviderChoice::DeepSeek => openai_dialect(&openai::wire::DEEPSEEK, creds).await,
        ProviderChoice::Gemini => {
            let mut cfg = GeminiConfig::new(creds.api_key.as_str());
            if !creds.base_url.is_empty() {
                cfg = cfg.with_base_url(creds.base_url.as_str());
            }
            cfg.client().list_models().await
        }
        ProviderChoice::Groq => openai_dialect(&openai::wire::GROQ, creds).await,
        ProviderChoice::HuggingFace => openai_dialect(&openai::wire::HUGGINGFACE, creds).await,
        ProviderChoice::Mistral => openai_dialect(&openai::wire::MISTRAL, creds).await,
        ProviderChoice::Ollama => {
            let mut cfg = OllamaConfig::new();
            if !creds.base_url.is_empty() {
                cfg = cfg.with_base_url(creds.base_url.as_str());
            }
            if !creds.api_key.is_empty() {
                cfg = cfg.with_api_key(creds.api_key.as_str());
            }
            cfg.client().list_models().await
        }
    };
    result.map_err(|err| err.to_string())
}

/// Tool support by model id, as the catalog knows it.
fn tool_support(choice: &ProviderChoice) -> HashMap<&'static str, bool> {
    let Some(vendor) = catalog_vendor(choice) else {
        return HashMap::new();
    };
    Catalog::builtin()
        .iter()
        .filter(|spec| spec.provider.vendor() == vendor)
        .map(|spec| (spec.id.as_str(), spec.tools))
        .collect()
}

/// Chat models of a live list: sorted by id, without duplicates and without embedding models.
fn from_live(listed: ModelList, tools: &HashMap<&'static str, bool>) -> Vec<ModelChoice> {
    let mut models: Vec<ModelChoice> = listed
        .into_iter()
        .filter(|info| {
            let typed_embedding = info
                .r#type
                .as_deref()
                .is_some_and(|kind| kind.to_ascii_lowercase().contains("embed"));
            !typed_embedding && !is_embedding_id(&info.id)
        })
        .map(|info| ModelChoice {
            name: info.name.filter(|name| *name != info.id),
            tools: tools.get(info.id.as_str()).copied(),
            id: info.id,
        })
        .collect();
    sort_unique(&mut models);
    models
}

fn from_catalog(choice: &ProviderChoice) -> Vec<ModelChoice> {
    let Some(vendor) = catalog_vendor(choice) else {
        return Vec::new();
    };
    let mut models: Vec<ModelChoice> = Catalog::builtin()
        .iter()
        .filter(|spec| {
            spec.provider.vendor() == vendor && !spec.deprecated && !is_embedding_id(&spec.id)
        })
        .map(|spec| ModelChoice {
            id: spec.id.clone(),
            name: Some(spec.display_name.clone()).filter(|name| *name != spec.id),
            tools: Some(spec.tools),
        })
        .collect();
    sort_unique(&mut models);
    models
}

/// Embedding models cannot chat. Providers rarely mark them, so the id decides.
fn is_embedding_id(id: &str) -> bool {
    id.to_ascii_lowercase().contains("embed")
}

fn sort_unique(models: &mut Vec<ModelChoice>) {
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models.dedup_by(|a, b| a.id == b.id);
}
