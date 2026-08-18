use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::field::Name;
use crate::table::Table;

use character::Character;
use location::Location;
use region::Region;

/// A collection of registries making up the backing lore of a campaign.
/// May be built in edit mode and modified during play.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct Lorebook {
    regions: Table<Region>,
    locations: Table<Location>,
    characters: Table<Character>,
}

/// Implemented for the entry type in each category of lore.
pub trait Lore {
    /// Name of the lore category for labels etc.
    const CATEGORY_NAME: &str;
    /// Name of the lore category in plural for listings etc.
    const CATEGORY_NAME_PLURAL: &str;

    /// Returns the name of the category this item belongs to, for display.
    fn category_name(plural: bool, title_case: bool) -> String {
        let mut s = if plural {
            Self::CATEGORY_NAME_PLURAL
        } else {
            Self::CATEGORY_NAME
        }
        .to_string();

        if title_case && let Some(c) = s.get_mut(0..1) {
            c.make_ascii_uppercase();
        }

        s
    }

    /// Get a reference to the `Name` of this lore entry.
    fn name(&self) -> &Name;

    /// Get a mutable reference to the `Name` of this lore entry.
    fn name_mut(&mut self) -> &mut Name;

    /// Produce a text label for this lore entry.
    fn label(&self) -> String {
        // Default to just name - individual lore categories may overwrite.
        self.name().to_string()
    }

    // TODO: Produce str refs of all search-able text for querying
}

/// Dyn-compatible surface for any kind of lore item, useful in query listings etc.
pub trait LoreDyn {
    fn category(&self, plural: bool, title_case: bool) -> String;
    fn label(&self) -> String;
}

impl<T: Lore> LoreDyn for T {
    fn category(&self, plural: bool, title_case: bool) -> String {
        <T as Lore>::category_name(plural, title_case)
    }

    fn label(&self) -> String {
        Lore::label(self)
    }
}

pub mod region {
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
    }
}

pub mod location {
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
    }
}

pub mod character {
    use serde::{Deserialize, Serialize};
    use ts_rs::TS;

    use crate::field::Name;
    use crate::lore::Lore;

    #[derive(Debug, Clone, Serialize, Deserialize, TS)]
    pub struct Character {
        pub name: Name,
    }

    impl Lore for Character {
        const CATEGORY_NAME: &str = "character";
        const CATEGORY_NAME_PLURAL: &str = "characters";

        fn name(&self) -> &Name {
            &self.name
        }

        fn name_mut(&mut self) -> &mut Name {
            &mut self.name
        }
    }
}
