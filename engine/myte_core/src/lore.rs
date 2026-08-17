use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub mod catalog;
pub mod naming;

use catalog::Catalog;
use character::Character;
use location::Location;
use region::Region;

/// A collection of registries making up the backing lore of a campaign.
/// May be built in edit mode and modified during play.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct Lorebook {
    regions: Catalog<Region>,
    locations: Catalog<Location>,
    characters: Catalog<Character>,
}

pub mod category;

pub mod region {
    use serde::{Deserialize, Serialize};
    use ts_rs::TS;

    use crate::field::{Field, ReqField};
    use crate::lore::category::Lore;
    use crate::lore::naming::Name;

    #[derive(Debug, Clone, Serialize, Deserialize, TS)]
    pub struct Region {
        pub name: ReqField<Name>,
    }

    impl Lore for Region {
        const NAME: &str = "region";
        const NAME_PLURAL: &str = "regions";

        fn name(&self) -> &Name {
            self.name.get()
        }

        fn name_mut(&mut self) -> &mut Name {
            self.name.get_mut()
        }
    }
}

pub mod location {
    use serde::{Deserialize, Serialize};
    use ts_rs::TS;

    use crate::field::{Field, ReqField};
    use crate::lore::category::Lore;
    use crate::lore::naming::Name;

    #[derive(Debug, Clone, Serialize, Deserialize, TS)]
    pub struct Location {
        pub name: ReqField<Name>,
    }

    impl Lore for Location {
        const NAME: &str = "location";
        const NAME_PLURAL: &str = "locations";

        fn name(&self) -> &Name {
            self.name.get()
        }

        fn name_mut(&mut self) -> &mut Name {
            self.name.get_mut()
        }
    }
}

pub mod character {
    use serde::{Deserialize, Serialize};
    use ts_rs::TS;

    use crate::field::{Field, ReqField};
    use crate::lore::category::Lore;
    use crate::lore::naming::Name;

    #[derive(Debug, Clone, Serialize, Deserialize, TS)]
    pub struct Character {
        pub name: ReqField<Name>,
    }

    impl Lore for Character {
        const NAME: &str = "character";
        const NAME_PLURAL: &str = "characters";

        fn name(&self) -> &Name {
            self.name.get()
        }

        fn name_mut(&mut self) -> &mut Name {
            self.name.get_mut()
        }
    }
}
