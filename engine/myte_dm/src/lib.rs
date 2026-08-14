//! # Myte Dungeon Master
//!
//! This crate uses [`myte_core`] to build an LLM agent harness capable
//! of driving a full gameplay loop for campaign edits and play.
//!
//! The central type is [`harness::Harness`], a custom built dungeon master "LLM harness":
//! - Stores a provider connection
//! - Stores cached prompt context templates
//! - Stores a campaign command registry for dynamic dispatch
//! - Handles agent loop, tools, context etc via `rig`
//!
//! Its simple to use - create a `Harness` instance, fill in templates, then call `prompt(..)` or `stream_prompt(..)` and handle the output.
//!
//! It does not track sessions, turns or anything of that kind, and instead
//! takes in all nessecary state as arguments when prompting the LLM.

use rig_core::prelude::PromptError;

/// Types related to player/character actions in gameplay
pub mod acting;
/// Configuration for a harness instance
pub mod config;
/// Harness instance
pub mod harness;
/// Agent persona system
pub mod persona;
/// Input and output types for harness prompting
pub mod prompt;
/// Backends for supported LLM providers
pub mod provider;
/// Agent tools for use in personas
pub mod tools;
/// LLM message history types mirrored from `rig`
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
