use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::{Campaign, Entity};
use crate::field::Name;
use crate::id::Id;
use crate::lore::{Lore, Lorebook, impl_lore};
use crate::table::Table;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Item {
    pub name: Name,
}

impl_lore!(Item, items, name, "item", "items");
