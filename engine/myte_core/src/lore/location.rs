use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::field::Name;
use crate::lore::Lore;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Location {
    pub name: Name,
}

impl Lore for Location {
    const CATEGORY_NAME: &str = "location";
    const CATEGORY_NAME_PLURAL: &str = "locations";

    fn name(&self) -> &Name {
        &self.name
    }

    fn name_mut(&mut self) -> &mut Name {
        &mut self.name
    }

    fn table(lorebook: &super::Lorebook) -> &crate::table::Table<Self> {
        &lorebook.locations
    }
}
