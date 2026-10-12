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

pub mod config;
pub mod event;
pub mod fold;
pub mod harness;
pub mod message;
pub mod models;
pub mod persona;
pub mod prompt;
pub mod provider;
pub mod round;
pub mod session;
pub mod templating;
pub mod tools;
pub mod usage;
