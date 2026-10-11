//! This crate uses [`myte_core`] to build a LLM-driven game engine
//! capable of driving a full gameplay loop for campaign edits and play.
//!
//! The central type is [`harness::Harness`], a custom built dungeon master "LLM harness".
//! It handles agent loop, tools, context etc via `rig`.
//!
//! It's simple to use - create a `Harness` instance, fill in templates, then call `prompt(..)` or `stream_prompt(..)` and handle the output.
//!
//! It does not track sessions, turns or anything of that kind, and instead
//! takes in all nessecary state as arguments in `prompt` and `stream_prompt.

use myte_core::command::Register;

pub mod acting;
pub mod config;
pub mod harness;
pub mod message;
pub mod models;
pub mod persona;
pub mod prompt;
pub mod provider;
pub mod round;
pub mod templating;
pub mod tools;
pub mod usage;

/// Error type for [`Harness`](crate::harness::Harness) operations.
#[derive(Debug, thiserror::Error)]
pub enum HarnessError {
    /// JSON (de)serialization failure.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    /// Template rendering failure.
    #[error("template engine error: {0}")]
    Template(#[from] tera::Error),
    /// Prompt failure from the agent loop.
    /// Boxed: the agent error carries the run's whole chat history.
    #[error("prompt error: {0}")]
    Prompt(Box<rig::completion::PromptError>),
}

impl From<rig::completion::PromptError> for HarnessError {
    fn from(error: rig::completion::PromptError) -> Self {
        Self::Prompt(Box::new(error))
    }
}

/// Result type for [`Harness`](crate::harness::Harness) operations.
pub type HarnessResult<T> = std::result::Result<T, HarnessError>;
