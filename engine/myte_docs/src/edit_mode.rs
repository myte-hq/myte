//! # **Edit Mode** - Myte as a worldbuilding tool
//!
//! In edit mode, the harness routes prompts
//! through the Lore Assistant persona, specialized
//! in being a flexible worldbuilding grunt and "creative" sparring partner.
//!
//! Example convo:
//! 1. DM greets player, tells what state the campaign is in and asks what to do
//! 2. Player comes with an idea/question/instructions/whatever
//! 3. DM responds and/or starts any amount of worker agents that can modify the campaign.
//! 4. Rinse and repeat, until either the chat history is too long, or the user starts a new
//!    checkpoint
//!
//! In this mode the checkpoint tree serves purely as rewind points. The user can manually
//! create new checkpoints when they want, each starting with a fresh chat history.
//! The user creates a checkpoint by hand with a stamp message, or the lore master
//! creates one through a session tool.
//! The purpose of checkpoints is to be able to undo campaign changes. Each checkpoint stores a
//! command log, so the user can inspect how the campaign was changed there.
//!
//! A game mode never flips inside a live checkpoint; each flip appends a new child checkpoint.
