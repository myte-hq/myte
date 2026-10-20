//! # **Campaign** - the living, structured tabletop world
//!
//! This page states what a [`Campaign`](myte_core::Campaign) contains today
//! and how commands change it. Keep it in sync with `myte_core`.
//!
//! ## Structure
//!
//! A campaign is a clone-able snapshot with six parts:
//!
//! - [`Brief`](myte_core::campaign::brief::Brief) - campaign-level settings.
//! - [`Clock`](myte_core::campaign::clock::Clock) - the in-world date and time.
//! - A rules table of [`HouseRule`](myte_core::campaign::rule::HouseRule) entries - rules beyond the base ruleset.
//! - [`Lorebook`](myte_core::campaign::lore::Lorebook) - the authored world content.
//! - [`WorldGraph`](myte_core::campaign::graph::WorldGraph) - links between lore entries.
//! - [`Metadata`](myte_core::campaign::metadata::Metadata) - structured per-entry fields, validated by schema.
//!
//! The whole blob is serde- and TS-compatible. A backend stores and restores it as one value.
//! A `version` number tags the format. A campaign of another format version fails to load,
//! see [campaign formats](myte_core#campaign-formats).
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
//! 30 days, 24-hour days. The Lore Master sets fields with `set_clock` and moves time
//! forward with `advance_clock`, which takes a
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
//! and optional prose fields ([`TextField`](myte_core::field::TextField)).
//!
//! - [`Character`](myte_core::campaign::lore::character::Character): `description`, `personality`, `background`.
//! - [`Location`](myte_core::campaign::lore::location::Location): `description`.
//! - [`Region`](myte_core::campaign::lore::region::Region): `description`.
//! - [`Item`](myte_core::campaign::lore::item::Item): `description`.
//!
//! ## The world graph
//!
//! The graph keeps relationship data out of the lore tables. Link tables store ids only.
//! Resolve ids to entries through the campaign.
//!
//! - `location_links`: symmetric adjacency between locations. The edge carries a
//!   free-text `distance`. The writer inserts both directions, so neighbor lookup needs
//!   no reverse scan.
//! - `region_map`: ties a location to at most one region. The edge carries an optional
//!   `role` label, a map marker on the region. Insertion with
//!   `insert_unique_src` enforces this.
//!
//! ## Metadata
//!
//! [`Metadata`](myte_core::campaign::metadata::Metadata) attaches structured fields to lore entries. Each lore
//! kind gets its own schema, and any write to a meta field validates against that schema.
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
