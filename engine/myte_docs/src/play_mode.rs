//! # **Play Mode** - Myte as an interactive text adventure
//!
//! A play checkpoint holds one turn of one slot: a seat link, or the World. The backend sends
//! a [`TableView`](myte_dm::table::TableView) with an active slot in each play prompt, see
//! [`myte_dm::table`].
//!
//! ## A seat turn
//!
//! 1. The Action Master talks with the player. It sees the scene as the active character sees
//!    it, through the [`sight`](myte_core::sight) rule. Its lookups are filtered the same way.
//! 2. It proposes a [`PlayerAction`](myte_core::sim::acting::PlayerAction) with `propose_action`.
//!    The engine validates the action against what the character sees.
//! 3. The player confirms. The confirm writes the action into the chat, and the Dungeon Master
//!    phase starts. The Dungeon Master reads the chat only from the confirmed action on, so
//!    the player chat never reaches it.
//! 4. The Dungeon Master resolves the action with its workers. The Director runs the party,
//!    the scene, the log, moves and combat.
//! 5. `end_turn` writes the log entry of the turn, advances the clock, and closes the
//!    checkpoint. The backend opens the next slot.
//!
//! ## The World turn
//!
//! After the seat links of a pass, the Dungeon Master plays the World slot: the NPCs, the
//! companions and the world. It has no discussion phase. The user starts it with one key.
//!
//! ## Time
//!
//! Each action takes time: Talk 1m, Emote 10s, Interact 1m, Attack 6s, Inspect 1m,
//! Search 10m, Travel the travel of its link. `move_party` advances the clock by its route.
//! `end_turn` adds the part of the action time that the commands of the round did not cover.
//!
//! ## Safety
//!
//! The split between the Action Master and the Dungeon Master limits what a player can push
//! into the world. The player talks only to the Action Master, which sees only what the
//! character sees and can only propose a bounded action. No play persona can leave play mode.
//! In play mode, the engine cuts user messages to
//! [`PLAY_MESSAGE_CAP`](myte_dm::session::PLAY_MESSAGE_CAP) chars.
