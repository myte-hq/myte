use rig_core::prelude::PromptError;

pub mod acting;
pub mod config;
pub mod event_stream;
pub mod harness;
pub mod persona;
pub mod provider;
pub mod tools;
pub mod transcript;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("http client error: {0}")]
    Http(#[from] rig_core::http_client::Error),
    #[error("llm streaming error: {0}")]
    Streaming(#[from] rig_core::agent::StreamingError),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("template engine error: {0}")]
    Template(#[from] tera::Error),
    #[error("prompt error: {0}")]
    Prompt(#[from] PromptError),
}

pub type Result<T> = std::result::Result<T, Error>;
