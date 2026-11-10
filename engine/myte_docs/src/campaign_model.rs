//! # **Campaign** - the living, structured tabletop world
//!
//! This page states what a [`Campaign`](myte_core::Campaign) contains today
//! and how commands change it. Keep it in sync with `myte_core`.
//!
//! ## Structure
//!
//! A campaign is a clone-able snapshot with nine parts:
//!
//! - [`Brief`](myte_core::campaign::brief::Brief) - campaign-level settings.
//! - [`Clock`](myte_core::campaign::clock::Clock) - the in-world date and time.
//! - A rules table of [`HouseRule`](myte_core::campaign::rule::HouseRule) entries - rules beyond the base ruleset.
//! - [`Lorebook`](myte_core::campaign::lore::Lorebook) - the authored world content.
//! - [`WorldGraph`](myte_core::campaign::graph::WorldGraph) - links between lore entries.
//! - [`Metadata`](myte_core::campaign::metadata::Metadata) - structured per-entry fields, validated by schema.
//! - The [`Party`](myte_core::campaign::party::Party) - the characters that the players and their companions play.
//! - An optional [`Scene`](myte_core::campaign::scene::Scene) - where the party plays now, with its log.
//! - The [story](myte_core::campaign::story) - closed scenes with their summaries and logs.
//!
//! The whole blob is serde- and TS-compatible. A backend stores and restores it as one value.
//! A `version` number tags the format. A campaign of another format version fails to load,
//! see [campaign format](myte_core::campaign#format).
//!
//! ## Brief
//!
//! [`Brief`](myte_core::campaign::brief::Brief) is a *singleton* entry: there is exactly one
//! per campaign, addressed by [`Singleton`](myte_core::entry::Singleton) instead of an id.
//!
//! It holds campaign-level direction text, split into names fields that the agent can use
//! as inspiration when writing the brief details, making the output very regular thus easier to read.
//!
//! ## Clock
//!
//! [`Clock`](myte_core::campaign::clock::Clock) holds an optional `era` name for flavor, and `year`,
//! `month`, `day`, `hour`, `minute`, `second`. The calendar is uniform: 12 months of
//! 30 days, 24-hour days. A new campaign has no clock. The first `set_clock` seeds it and
//! needs a date. Play needs a seeded clock. The Lore Master sets fields with `set_clock` and
//! moves time forward with `advance_clock`, which takes a
//! [`TimeSpan`](myte_core::campaign::clock::TimeSpan) such as `2d 6h 30m`.
//! Units: `y`, `mo`, `d`, `h`, `m`, `s`.
//!
//! ## House rules
//!
//! The `rules` table holds [`HouseRule`](myte_core::campaign::rule::HouseRule) entries: an expanded ruleset
//! that the DM and players should uphold during the campaign. Like lore entries, house rules are
//! addressed by [`Id`](myte_core::id::Id).
//!
//! ## The lorebook
//!
//! The lorebook holds four ordered tables: `regions`, `locations`, `characters`, `items`.
//! Each table is a [`Table<T>`](myte_core::table::Table): an ordered map keyed by
//! [`Id<T>`](myte_core::id::Id), a six-character generated string.
//! A table serializes as an array of rows, where each row carries an `id` column.
//!
//! All four entry kinds share one shape: a required
//! [`NameField`](myte_core::field::NameField) (`base` name plus `alts` for nicknames)
//! and optional prose fields. A `visual` field holds what anyone can see. Other fields can be
//! hidden from a character, see [`sight`](myte_core::sight).
//!
//! - [`Region`](myte_core::campaign::lore::region::Region): `visual`, `social`.
//! - [`Location`](myte_core::campaign::lore::location::Location): `visual`, `social`.
//! - [`Character`](myte_core::campaign::lore::character::Character): `voice`, `visual`, `personality`, `background`.
//! - [`Item`](myte_core::campaign::lore::item::Item): `use_cases`, `visual`, `physical`. An item with no visual is invisible.
//!
//! ## The world graph
//!
//! The graph keeps relationship data out of the lore tables. Link tables store ids only.
//! Resolve ids to entries through the campaign.
//!
//! - `location_links`: symmetric adjacency between locations. The edge carries a
//!   free-text `distance` and a `travel` time span. Party moves advance the clock by the travel
//!   of the fastest route.
//! - `location_map`: ties a location to at most one region.
//! - `character_placement`: where each character is.
//! - `item_placement`: who or what holds each item: a character or a location.
//!
//! ## Metadata
//!
//! [`Metadata`](myte_core::campaign::metadata::Metadata) attaches structured fields to lore entries. Each lore
//! kind gets its own schema, and any write to a meta field validates against that schema.
//!
//! ## Party, scene and story
//!
//! Membership is a world fact: the party table lists characters. Who plays a member is a
//! session fact, see the table view in [`vocab`](crate::vocab). A member is *on-screen* when its
//! character is placed at the scene location.
//!
//! A new campaign has no scene. Play mode needs a scene and a party with members.
//! `set_scene` closes the open scene into the story with a public summary, and can open a
//! chapter. A chapter is a marker on the scene that opens it, not a table.
//!
//! Each scene has a log of [`LogEntry`](myte_core::campaign::story::LogEntry) values: the time,
//! the actor, the action text, the outcome, refs to lore entries and the witnesses. Characters
//! remember only the entries that they witnessed. The log entries of all scenes in order form
//! the chronicle. The `end_turn` tool writes one entry per seat turn.
//!
//! ## Commands
//!
//! A [`Command`](myte_core::command::Command) takes JSON args, declared as a Rust type
//! with a `schemars` schema. `parameters()` renders that schema for LLM tool calls with
//! inlined subschemas, since some providers drop `$ref`. Commands implement either
//! [`Invoke`](myte_core::command::Invoke) if they mutate the campaign,
//! or [`Query`](myte_core::command::Query) if they only read.
//!
//! Commands live by snake_case name in a
//! [`CommandRegistry`](myte_core::command::CommandRegistry). The
//! [`Register`](myte_core::command::Register) trait abstracts over the registry and the
//! persona tool builder, so one group function feeds both.
