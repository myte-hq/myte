//! # **Edit Mode** - Myte as a worldbuilding tool
//!
//! When a session is set to Edit Mode, the game engine will route
//! prompts through the Lore Assistant persona, specialized
//! in being a flexible worldbuilding grunt and "creative" sparring partner.
//!
//! Example convo:
//! 1. DM greets player, tells what state the campaign is in and asks what to do
//! 2. Player comes with an idea/question/instructions/whatever
//! 3. DM responds and/or starts any amount of worker agents that can modify the campaign.
//! 4. Rinse and repeat, until either the chat history is too long, or the user starts a new turn
//!
//! In this mode, the backend's turn system is used for "rewind points"/"checkpoints", and the user can manually
//! create new checkpoints when they want, with a fresh chat history.
//! The purpose of checkpoints is to be able to undo campaign changes. Each turn stores a command
//! log, so the user can inspect how the campaign was changed during a turn.
//!
//! It would not make much sense to switch game mode *within* a turn; each flip should start a new
//! fresh turn.
