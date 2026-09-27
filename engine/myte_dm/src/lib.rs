//! This crate uses [`myte_core`] to build a LLM-driven game engine
//! capable of driving a full gameplay loop for campaign edits and play.
//!
//! The central type is [`engine::Engine`], a custom built dungeon master "LLM harness".
//! It handles agent loop, tools, context etc via `rig`.
//!
//! It's simple to use - create an `Engine` instance, fill in templates, then call `prompt(..)` or `stream_prompt(..)` and handle the output.
//!
//! It does not track sessions, turns or anything of that kind, and instead
//! takes in all nessecary state as arguments in `prompt` and `stream_prompt.

use rig_core::prelude::PromptError;

pub mod acting;
pub mod config;
pub mod document;
pub mod engine;
pub mod message;
pub mod persona;
pub mod prompt;
pub mod provider;
pub mod round;
pub mod templating;
pub mod tools;

/// Error type for [`Engine`](crate::engine::Engine) operations.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// HTTP client error from the LLM provider.
    #[error("http client error: {0}")]
    Http(#[from] rig_core::http_client::Error),
    /// Error from the streaming agent loop.
    #[error("llm streaming error: {0}")]
    Streaming(#[from] rig_core::agent::StreamingError),
    /// JSON (de)serialization failure.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    /// Template rendering failure.
    #[error("template engine error: {0}")]
    Template(#[from] tera::Error),
    /// Prompt failure from the non-streaming agent loop.
    #[error("prompt error: {0}")]
    Prompt(#[from] PromptError),
}

/// Result type for [`Engine`](crate::engine::Engine) operations.
pub type EngineResult<T> = std::result::Result<T, EngineError>;
