use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::field::Name;
use crate::lore::Lore;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Region {
    pub name: Name,
}

impl Lore for Region {
    const CATEGORY_NAME: &str = "region";
    const CATEGORY_NAME_PLURAL: &str = "regions";

    fn name(&self) -> &Name {
        &self.name
    }

    fn name_mut(&mut self) -> &mut Name {
        &mut self.name
    }

    fn table(lorebook: &super::Lorebook) -> &crate::table::Table<Self> {
        &lorebook.regions
    }
}
