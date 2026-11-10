//! Campaign state simulation and gameplay systems.
//!
//! These are the internal logic functions and surrounding utils
//! that make up the gameplay system of Myte's play mode, where the campaign
//! becomes a "simulated" game world through the use of command tool calls.
//!
//! The central pillars of Myte as a game engine are:
//! - **Invention tools**: Commands the DM will be able to use to assist in coming up with new lore and scenarios.
//!   Random, seeded algorithms might help in coming up with names, location clusters or other odd details.
//! - **Chance and consequences**: Other commands allow the DM to inject chance into the scenario,
//!   built on primitives like random dice-rolling, and act on the outcome to harm, heal or
//!   whatever, by simulating the health of every character in the campaign.
//! - **Persistence**: Character actions are remembered. Places visited become places known.
//!   The world advances and expands as you explore and every character has the potential to become recurring.
//! - **Time-keeping**: Some actions advance the world time, meaning time will advance mostly by
//!   itself, outside of intentional skips. The campaign may also potentially store triggers for
//!   calendar dates, timers, countdowns etc, all built on the time-keeping system.
//! - **Character actions**: The DM helps ensure character actions are valid within the campaign
//!   world and uphold house rules. The [`acting`] module provides the framework for determining what
//!   is a valid action and what is not.
//! - **Turn resolutions**: The DM's most complex job is resolving character actions as a full turn;
//!   for an LLM to do this well requires very clear guidance and avoiding information overload. The
//!   goal is to evaluate all of the campaign world's responses to the character's action, making them
//!   canon in the campaign using various workers, then round off with prose that describes what
//!   happened without being too stale, confusing or over-explainatory.

pub mod acting;
pub mod readiness;
