use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::Campaign;
use crate::field::Name;
use crate::id::Id;
use crate::lore::{Entity, Lore, impl_lore};
use crate::table::Table;

use super::Lorebook;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Character {
    pub name: Name,
}

impl_lore!(Character, characters, name, "character", "characters");
