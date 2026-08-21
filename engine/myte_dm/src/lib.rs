//! # Myte Dungeon Master
//!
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

/// Types related to player/character actions in gameplay
pub mod acting;
/// Configuration for DM engine instance
pub mod config;
/// DM Engine instance
pub mod engine;
/// LLM message history types mirrored from `rig`
pub mod message;
/// Agent persona system
pub mod persona;
/// Input and output types for LLM prompting
pub mod prompt;
/// Backends for supported LLM providers
pub mod provider;
/// Agent tools for use in personas
pub mod tools;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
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

pub type EngineResult<T> = std::result::Result<T, EngineError>;
