use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::{Campaign, Entry, GetAddress, Label};
use crate::command::{ArgsSchema, CommandError, Register};
use crate::crud::create::Create;
use crate::crud::edit::{Edit, EditReport};
use crate::field::NameField;
use crate::id::Id;
use crate::table::Table;

use character::Character;
use item::Item;
use location::Location;
use region::Region;

/// Lorebook editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Region::build_create_command());
    reg.register(Region::build_edit_command());
    reg.register(Location::build_create_command());
    reg.register(Location::build_edit_command());
    reg.register(Character::build_create_command());
    reg.register(Character::build_edit_command());
    reg.register(Item::build_create_command());
    reg.register(Item::build_edit_command());
}

/// A collection of registries making up the backing lore of a campaign.
/// May be built in edit mode and modified during play.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct Lorebook {
    regions: Table<Region>,
    locations: Table<Location>,
    characters: Table<Character>,
    items: Table<Item>,
}

pub mod character;
pub mod item;
pub mod location;
pub mod region;

/// Implemented for the entry type in each category of lore.
pub trait LoreEntry: Entry<Address = Id<Self>> + Label {
    /// Get a reference to the `NameField` of this lore entry.
    fn name(&self) -> &NameField;

    /// Get a mutable reference to the `NameField` of this lore entry.
    fn name_mut(&mut self) -> &mut NameField;

    /// Access the lorebook table of this lore category.
    fn table(lorebook: &Lorebook) -> &Table<Self>;

    /// Mutably acceess the lorebook table of this lore category.
    fn table_mut(lorebook: &mut Lorebook) -> &mut Table<Self>;

    // TODO: Produce str refs of all search-able text for querying
}

macro_rules! impl_lore_entry {
    ($entry:ty, $table:ident, $name:ident, $singular:literal, $plural:literal, $icon:expr) => {
        impl crate::campaign::Entry for $entry {
            const SINGULAR: &str = $singular;
            const PLURAL: &str = $plural;
            type Address = crate::id::Id<$entry>;
            /// Returns an emoji to display for this entry kind.
            fn icon() -> &'static str {
                $icon
            }
            fn find<'a>(
                addr: &Self::Address,
                c: &'a crate::campaign::Campaign,
            ) -> Option<&'a Self> {
                c.lore.$table.get(addr)
            }
            fn find_mut<'a>(
                addr: &Self::Address,
                c: &'a mut crate::campaign::Campaign,
            ) -> Option<&'a mut Self> {
                c.lore.$table.get_mut(addr)
            }
        }
        impl crate::lore::LoreEntry for $entry {
            fn name(&self) -> &crate::field::NameField {
                &self.$name
            }
            fn name_mut(&mut self) -> &mut crate::field::NameField {
                &mut self.$name
            }
            fn table(lb: &crate::lore::Lorebook) -> &crate::table::Table<Self> {
                &lb.$table
            }
            fn table_mut(lb: &mut crate::lore::Lorebook) -> &mut crate::table::Table<Self> {
                &mut lb.$table
            }
        }
    };
}
pub(crate) use impl_lore_entry;

pub trait CreateLoreEntry: LoreEntry {
    const CREATE_CMD_NAME: &'static str;
    type CreateArgs: ArgsSchema;

    fn create(args: Self::CreateArgs) -> Result<Self, CommandError>;
}

impl<T: CreateLoreEntry> Create for T {
    const CREATE_CMD_NAME: &str = T::CREATE_CMD_NAME;
    type CreateArgs = T::CreateArgs;

    fn create(args: Self::CreateArgs) -> Result<Self, CommandError> {
        T::create(args)
    }

    fn insert(addr: Self::Address, entry: Self, campaign: &mut Campaign) {
        Self::table_mut(&mut campaign.lore).insert_at(addr, entry);
    }
}

pub trait EditLoreEntry: LoreEntry {
    const EDIT_CMD_NAME: &'static str;
    type EditArgs: ArgsSchema + GetAddress<Address = Self::Address>;

    fn diff(&self, args: &Self::EditArgs, report: &mut EditReport);

    fn apply(&mut self, args: Self::EditArgs);
}

impl<T: EditLoreEntry> Edit for T {
    const EDIT_CMD_NAME: &str = T::EDIT_CMD_NAME;
    type EditArgs = T::EditArgs;

    fn diff(&self, args: &Self::EditArgs, report: &mut EditReport) {
        T::diff(self, args, report)
    }

    fn apply(&mut self, args: Self::EditArgs) {
        T::apply(self, args)
    }
}

macro_rules! lore_entry {
    (
        $entry:ident, $table:ident,
        $singular:literal, $plural:literal, $icon:expr,
        fields {
            $(
                $(#[$attr:meta])*
                $vis:vis $field:ident: $ty:ty
            ),* $(,)?
        }
    ) => {
        #[derive(Debug, Clone, Serialize, Deserialize, TS)]
        pub struct $entry {
            $(
                $(#[$attr])*
                $vis $field: $ty,
            )*
        }

        impl crate::campaign::Label for $entry {
            fn label(&self) -> String {
                self.name.to_string()
            }
        }

        crate::lore::impl_lore_entry!(
            $entry, $table, name, $singular, $plural, $icon
        );

        ::paste::paste! {
            #[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
            pub struct [<Create $entry Args>] {
                $(
                    $(#[$attr])*
                    $vis $field: $ty,
                )*
            }

            impl crate::lore::CreateLoreEntry for $entry {
                const CREATE_CMD_NAME: &'static str = stringify!([<create_ $entry:lower>]);
                type CreateArgs = [<Create $entry Args>];

                fn create(args: Self::CreateArgs)
                    -> Result<Self, crate::command::CommandError>
                {
                    Ok($entry {
                        $($field: args.$field,)*
                    })
                }
            }

            #[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
            pub struct [<Edit $entry Args>] {
                /// ID to edit.
                pub target: crate::id::Id<$entry>,
                $(
                    $(#[$attr])*
                    $vis $field: crate::crud::Patch<$ty>,
                )*
            }

            crate::campaign::impl_address!(
                [<Edit $entry Args>], crate::id::Id<$entry>, target
            );

            impl crate::lore::EditLoreEntry for $entry {
                const EDIT_CMD_NAME: &'static str = stringify!([<edit_ $entry:lower>]);
                type EditArgs = [<Edit $entry Args>];

                fn diff(&self, args: &Self::EditArgs,
                    report: &mut crate::crud::edit::EditReport)
                {
                    $(report.add_field(stringify!($field), args.$field.diff(&self.$field));)*
                }
                fn apply(&mut self, args: Self::EditArgs) {
                    $(args.$field.apply(&mut self.$field);)*
                }
            }
        }
    };
}
pub(crate) use lore_entry;
