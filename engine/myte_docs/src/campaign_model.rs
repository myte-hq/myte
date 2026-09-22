//! # **Campaign** - the living, structured tabletop world
//!
//! This page states what a [`Campaign`](myte_core::campaign::Campaign) contains today
//! and how commands change it. Keep it in sync with `myte_core`.
//!
//! ## Structure
//!
//! A campaign is a clone-able snapshot with five parts:
//!
//! - [`Directives`](myte_core::directive::Directives) - campaign-level settings.
//! - A rules table of [`HouseRule`](myte_core::rule::HouseRule) entries - rules beyond the base ruleset.
//! - [`Lorebook`](myte_core::lore::Lorebook) - the authored world content.
//! - [`WorldGraph`](myte_core::graph::WorldGraph) - links between lore entries.
//! - [`Metadata`](myte_core::meta::Metadata) - structured per-entry fields, validated by schema.
//!
//! The whole blob is serde- and TS-compatible. A backend stores and restores it as one value.
//!
//! ## Directives
//!
//! [`Directives`](myte_core::directive::Directives) holds four optional fields: `title`,
//! `premise`, `genre`, `voice`. It is a *singleton* entry: there is exactly one
//! per campaign, addressed by [`Singleton`](myte_core::campaign::Singleton) instead of an id.
//!
//! ## House rules
//!
//! The `rules` table holds [`HouseRule`](myte_core::rule::HouseRule) entries: an expanded ruleset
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
//! - [`Character`](myte_core::lore::character::Character): `description`, `personality`, `background`.
//! - [`Location`](myte_core::lore::location::Location): `description`.
//! - [`Region`](myte_core::lore::region::Region): `description`.
//! - [`Item`](myte_core::lore::item::Item): `description`.
//!
//! ## The world graph
//!
//! The graph keeps relationship data out of the lore tables. Link tables store ids only.
//! Resolve ids to entries through the lorebook.
//!
//! This may come across as over engineering compared to just storing foreign keys
//! or nested data in the lorebook models. The two big non-obvious advantages are
//! **connections as a separate layer**: lore entries themselves stay 100% independent from each other,
//! and **atomic link editing**: each edit operation does one thing only and only has a few error
//! cases; the alternative approach of assigning and validating foreign keys in lore editing commands would result in high per-command complexity.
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
//! [`Metadata`](myte_core::meta::Metadata) attaches structured fields to lore entries. Each lore
//! kind gets its own schema, and any write to a meta field validates against that schema.
//!
//! ## Entries and addresses
//!
//! Generic command code talks about lore and directives through the
//! [`Entry`](myte_core::campaign::Entry) trait. An entry declares:
//!
//! - Display data: `SINGULAR` / `PLURAL` names, an `ARTICLE`, an emoji `icon`.
//! - An `Address` type used to find the entry in a campaign.
//!   Lore entries use [`Id<T>`](myte_core::id::Id). Directives uses the singleton marker.
//! - `find` / `find_mut` to resolve an address against a campaign.
//!
//! Two helper traits complete the picture. [`Label`](myte_core::campaign::Label) gives an
//! instance a display name. [`Mint`](myte_core::campaign::Mint) generates a fresh address.
//!
//! ## Commands
//!
//! A [`Command`](myte_core::command::Command) takes JSON args, declared as a Rust type
//! with a `schemars` schema. `parameters()` renders that schema for LLM tool calls with
//! inlined subschemas, since some providers drop `$ref`. Invoke gets read-only access to
//! the campaign.
//!
//! A command returns a [`CommandOutput`](myte_core::command::CommandOutput):
//!
//! - `data`: structured JSON output, meant for agents and programs.
//! - `message`: plain text, meant for users.
//! - An optional [`CampaignMutation`](myte_core::command::CampaignMutation): an infallible
//!   closure that the caller applies to the campaign. A failed command has no mutation,
//!   so it changes nothing.
//!
//! Commands live by snake_case name in a
//! [`CommandRegistry`](myte_core::command::CommandRegistry). The
//! [`Register`](myte_core::command::Register) trait abstracts over the registry and the
//! persona tool builder, so one group function feeds both.
//!
//! ## Lore commands so far
//!
//! The `lore_entry!` macro generates each lore kind plus its create and edit commands
//! from a single field list. Both commands reuse the generic CRUD traits in
//! [`myte_core::crud`]:
//!
//! - `create_<kind>` ([`Create`](myte_core::crud::create::Create)): mints a fresh id,
//!   builds the entry from args (fallible), returns a `CreateReport` with kind, address
//!   and label. The mutation inserts the entry into its table.
//! - `edit_<kind>` ([`Edit`](myte_core::crud::edit::Edit)): args carry a `target` id and
//!   one [`Patch`](myte_core::crud::Patch) per field. Omit a patch to keep the value.
//!   For optional fields, `null` clears the value and a given value replaces it.
//!   Invoke finds the entry, diffs the args against it and returns an `EditReport`
//!   listing each field as unchanged or changed (from -> to). The mutation re-finds the
//!   entry and applies the patches.
//!
//! Current command set: `create_` and `edit_` for character, item, location and region,
//! plus `edit_directives`. Note the split in registration: the engine's default registry
//! (`CommandRegistry::default`) holds only the directives commands today. The lore commands
//! reach agents through worker personas. The worldsmith registers `directive::commands` and
//! `lore::commands` as its tool set.
