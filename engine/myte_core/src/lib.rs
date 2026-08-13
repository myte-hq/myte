/// Self-contained game state snapshot
pub mod campaign;
/// Functions that modify campaigns
pub mod command;
pub mod icons;
/// Identifier for lore registry entries
pub mod id;
/// Lorebook; the backing "database" for user-authored worldbuilding
pub mod lore;
/// Campaign metadata to set genre, rules, voice etc.
pub mod meta;
/// Represents the ongoing tale in play mode taking place in a campaign
pub mod story;
