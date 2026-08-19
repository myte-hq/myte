use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::field::Name;
use crate::lore::Lore;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Item {
    pub name: Name,
}

impl Lore for Item {
    const CATEGORY_NAME: &str = "item";
    const CATEGORY_NAME_PLURAL: &str = "items";

    fn name(&self) -> &Name {
        &self.name
    }

    fn name_mut(&mut self) -> &mut Name {
        &mut self.name
    }

    fn table(lorebook: &super::Lorebook) -> &crate::table::Table<Self> {
        &lorebook.items
    }
}
