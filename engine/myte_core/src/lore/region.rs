use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::{Campaign, Entity};
use crate::field::Name;
use crate::id::Id;
use crate::lore::{Lore, impl_lore};
use crate::table::Table;

use super::Lorebook;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Region {
    pub name: Name,
}

impl_lore!(Region, regions, name, "region", "regions");
