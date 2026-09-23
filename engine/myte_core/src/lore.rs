//! Lorebook and its content types; the backing "database" for user-authored worldbuilding.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::{Addressable, Campaign, Entry, Label};
use crate::command::{ArgsSchema, Register};
use crate::crud::create::Create;
use crate::crud::edit::{Edit, EditReport};
use crate::field::NameField;
use crate::id::{AnyLoreEntry, Id};
use crate::table::Table;

use character::Character;
use item::Item;
use location::Location;
use region::Region;

/// Full set of lorebook editing commands.
pub fn commands<T: Register>(reg: &mut T) {
    reg.register_group(region::commands);
    reg.register_group(location::commands);
    reg.register_group(character::commands);
    reg.register_group(item::commands);
}

/// Error type indicating a missing lorebook entry.
pub struct MissingLore {
    pub kind: LoreKind,
    pub id: Id<AnyLoreEntry>,
}

/// Type that discriminates between all known lore kinds.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema, TS,
)]
#[serde(rename_all = "camelCase")]
pub enum LoreKind {
    // NOTE: The `impl_lore_entry` macro expects these to match the struct names of each lore item.
    Region,
    Location,
    Character,
    Item,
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

impl Lorebook {
    /// Resolve the kind of entry an erased id points to.
    pub fn resolve_kind(&self, id: &Id<AnyLoreEntry>) -> Option<LoreKind> {
        fn probe<T: LoreEntry>(lb: &Lorebook, id: &Id<AnyLoreEntry>) -> Option<LoreKind> {
            T::table(lb)
                .get(&id.clone().cast_lore_kind::<T>())
                .map(|e| e.kind())
        }

        probe::<Region>(self, id)
            .or_else(|| probe::<Location>(self, id))
            .or_else(|| probe::<Character>(self, id))
            .or_else(|| probe::<Item>(self, id))
    }
}

pub mod character;
pub mod item;
pub mod location;
pub mod region;

/// Implemented for the entry type of each kind of lore.
pub trait LoreEntry: Entry<Address = Id<Self>> + Label {
    /// Get a reference to the `NameField` of this lore entry.
    fn name(&self) -> &NameField;

    /// Get a mutable reference to the `NameField` of this lore entry.
    fn name_mut(&mut self) -> &mut NameField;

    /// Get the lore kind of this entry.
    fn kind(&self) -> LoreKind;

    /// Access the lorebook table of this lore kind.
    fn table(lorebook: &Lorebook) -> &Table<Self>;

    /// Mutably access the lorebook table of this lore kind.
    fn table_mut(lorebook: &mut Lorebook) -> &mut Table<Self>;

    // TODO: Produce str refs of all search-able text for querying
}

macro_rules! impl_lore_entry {
    ($entry:ident, $table:ident, $name:ident, $singular:literal, $plural:literal, $icon:expr) => {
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
            fn kind(&self) -> crate::lore::LoreKind {
                crate::lore::LoreKind::$entry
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

/// Creation logic for a [`LoreEntry`].
/// Implement this trait to get the generic [`Create`] implementation for free.
pub trait CreateLoreEntry: LoreEntry {
    /// Command name of the create command for this lore kind.
    const CREATE_CMD_NAME: &'static str;
    /// Args accepted when creating an entry of this lore kind.
    type CreateArgs: ArgsSchema + Label;

    /// Create an entry from create command args.
    /// Fallible; insertion into the [`Lorebook`] is separate.
    fn create(args: Self::CreateArgs) -> Self;
}

impl<T: CreateLoreEntry> Create for T {
    const CREATE_CMD_NAME: &str = T::CREATE_CMD_NAME;
    type CreateArgs = T::CreateArgs;

    fn create(args: Self::CreateArgs) -> Self {
        T::create(args)
    }

    fn insert(addr: Self::Address, entry: Self, campaign: &mut Campaign) {
        Self::table_mut(&mut campaign.lore).insert_at(addr, entry);
    }
}

/// Edit logic for a [`LoreEntry`].
/// Implement this trait to get the generic [`Edit`] implementation for free.
pub trait EditLoreEntry: LoreEntry {
    /// Command name of the edit command for this lore kind.
    const EDIT_CMD_NAME: &'static str;
    /// Args accepted when editing an entry of this lore kind.
    /// Carries the target [`Id`] of the entry to edit.
    type EditArgs: ArgsSchema + Addressable<Address = Self::Address>;

    /// Compare edit args with the current entry, writing an [`EditReport`].
    fn diff(&self, args: &Self::EditArgs, report: &mut EditReport);

    /// Apply edit args to this entry. Infallible; the entry is found first.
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
        #[doc = concat!("A ", $singular, " entry in the [`Lorebook`](crate::lore::Lorebook), ",
            "addressed by its [`Id`](crate::id::Id).")]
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
            #[doc = concat!("Args for the generated `", stringify!([<create_ $entry:lower>]),
                "` command; creates a new [`", stringify!($entry), "`].")]
            #[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
            pub struct [<Create $entry Args>] {
                $(
                    $(#[$attr])*
                    $vis $field: $ty,
                )*
            }

            impl crate::campaign::Label for [<Create $entry Args>] {
                fn label(&self) -> String {
                    self.name.to_string()
                }
            }

            impl crate::lore::CreateLoreEntry for $entry {
                const CREATE_CMD_NAME: &'static str = stringify!([<create_ $entry:lower>]);
                type CreateArgs = [<Create $entry Args>];

                fn create(args: Self::CreateArgs)
                    -> Self
                {
                    $entry {
                        $($field: args.$field,)*
                    }
                }
            }

            #[doc = concat!("Args for the generated `", stringify!([<edit_ $entry:lower>]),
                "` command; edits fields of [`", stringify!($entry), "`]. ",
                "All fields are [`Patch`](crate::crud::Patch)es; omit a field to keep its current value. ",
                "See the defaults caveat in [`Command::parameters`](crate::command::Command::parameters).")]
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
