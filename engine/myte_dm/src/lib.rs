//! This crate uses [`myte_core`] to build a LLM-driven game engine
//! capable of driving a full gameplay loop for campaign edits and play.
//!
//! The central type is [`harness::Harness`], a custom built dungeon master "LLM harness".
//! It handles agent loop, tools, context etc via `rig`.
//!
//! Create a `Harness`, add the templates, then call `prompt(..)` or `stream_prompt(..)`.
//!
//! The harness keeps no session state. Each round takes all it needs as a
//! [`PromptInput`](prompt::PromptInput), see [`session`] for the round protocol.

pub mod config;
pub mod event;
pub mod extra;
pub mod fold;
pub mod harness;
pub mod message;
pub mod models;
pub mod persona;
pub mod prompt;
pub mod provider;
pub mod round;
pub mod session;
pub mod table;
pub mod templating;
pub mod tools;
pub mod usage;

#[cfg(test)]
mod test_util;
