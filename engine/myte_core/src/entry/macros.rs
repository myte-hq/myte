/// Implements `Address` for an addressable type.
macro_rules! address {
    ($target:ty, $($path:ident).+, $type:ty) => {
        impl crate::entry::Address<$type> for $target {
            fn address(&self) -> &$type {
                &self.$($path).+
            }
        }
    };
    ($target:ty, singleton) => {
        impl crate::entry::Address<crate::entry::Singleton> for $target {
            fn address(&self) -> &crate::entry::Singleton {
                &crate::entry::Singleton
            }
        }
    };
}
pub(crate) use address;

/// Implement [`Categorize`] for a lore entry.
macro_rules! categorize {
    ($entry:ty, $category:expr, $icon:expr, $article:literal, $singular:literal, $plural:literal $(,)?) => {
        impl $crate::entry::Categorize for $entry {
            const SINGULAR: &str = $singular;
            const PLURAL: &str = $plural;
            const ARTICLE: &str = $article;

            fn category() -> $crate::entry::Category {
                $category
            }

            fn icon() -> &'static str {
                $icon
            }
        }
    };
}
pub(crate) use categorize;

/// Implement [`Stored`] for a lore entry.
macro_rules! stored {
    ($entry:ty, $addr:ty, $($field:ident).+) => {
        impl $crate::entry::Stored for $entry {
            type Address = $addr;

            fn store(
                campaign: &crate::campaign::Campaign
            ) -> &impl $crate::entry::Store<Self::Address, Self> {
                &campaign.$($field).+
            }

            fn store_mut(
                campaign: &mut crate::campaign::Campaign,
            ) -> &mut impl $crate::entry::Store<Self::Address, Self> {
                &mut campaign.$($field).+
            }
        }
    };
}
pub(crate) use stored;

/// Implement [`Print`](crate::document::Print) for an entry as one labeled row per field.
macro_rules! print {
    ($entry:ty, $($field:ident),* $(,)?) => {
        ::paste::paste! {
            impl crate::document::Print for $entry {
                fn print<'a>(&'a self, doc: &mut crate::document::Document<'a>) {
                    use crate::text::Label;
                    doc.fields(vec![
                        $((stringify!([<$field:camel>]), self.$field.label()),)*
                    ]);
                }
            }
        }
    };
}
pub(crate) use print;

/// Implement [`Mentions`](crate::search::Mentions) for an entry; true if any field mentions the needle.
macro_rules! searchable {
    ($entry:ty, $($field:ident),* $(,)?) => {
        impl crate::text::Mentions for $entry {
            fn mentions(&self, needle: &str) -> bool {
                false $(|| self.$field.mentions(needle))*
            }
        }
    };
}
pub(crate) use searchable;

/// Generates a full campaign entry implementation.
macro_rules! entry {
    (
        $(#[$struct_attr:meta])*
        $struct_vis:vis struct $entry:ident {
            $(
                $(#[$attr:meta])*
                $vis:vis $field:ident: $ty:ty
            ),* $(,)?
        },
        label = $($label:ident).+,
        stored = $($stored:ident).+,
        categorize = {
            $category:expr,
            $icon:expr,
            $article:literal,
            $singular:literal,
            $plural:literal
            $(,)?
        }
    ) => {
        ::paste::paste! {
            #[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
            #[ts(export_to = "core/")]
            $(#[$struct_attr])*
            $struct_vis struct $entry {
                $(
                    $(#[$attr])*
                    $vis $field: $ty,
                )*
            }

            impl crate::text::Label for $entry {
                fn label(&self) -> std::borrow::Cow<'_, str> {
                    self.$($label).+ .label()
                }
            }

            crate::entry::print!($entry, $($field),*);
            crate::entry::searchable!($entry, $($field),*);

            #[doc = "Create args for [`"]
            #[doc = stringify!($entry)]
            #[doc = "`]."]
            #[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
            pub struct [<Create $entry Args>] {
                $(
                    $(#[$attr])*
                    $vis $field: $ty,
                )*
            }

            impl crate::text::Label for [<Create $entry Args>] {
                fn label(&self) -> std::borrow::Cow<'_, str> {
                    self.$($label).+ .label()
                }
            }

            impl crate::crud::Create for $entry {
                const CREATE_CMD_NAME: &'static str = stringify!([<create_ $entry:lower>]);
                type CreateArgs = [<Create $entry Args>];

                fn create(args: Self::CreateArgs)
                    -> Self
                {
                    $entry {
                        $($field: args.$field,)*
                    }
                }

                fn validate_create(args: &Self::CreateArgs, issues: &mut crate::validate::Issues) {
                    $(issues.field(stringify!($field), &args.$field);)*
                }
            }

            #[doc = "Edit args for [`"]
            #[doc = stringify!($entry)]
            #[doc = "`]."]
            #[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
            pub struct [<Edit $entry Args>] {
                /// ID to edit.
                pub target: crate::id::Id<$entry>,
                $(
                    #[serde(default)]
                    $(#[$attr])*
                    $vis $field: crate::crud::Patch<$ty>,
                )*
            }

            crate::entry::address!(
                [<Edit $entry Args>], target, crate::id::Id<$entry>
            );

            impl crate::crud::Edit for $entry {
                const EDIT_CMD_NAME: &'static str = stringify!([<edit_ $entry:lower>]);
                type EditArgs = [<Edit $entry Args>];

                fn edit(&mut self, args: Self::EditArgs,
                    report: &mut crate::crud::EditReport) {
                    $(report.add_field(stringify!($field), args.$field.apply(&mut self.$field));)*
                }

                fn validate_edit(args: &Self::EditArgs, issues: &mut crate::validate::Issues) {
                    $(issues.field(stringify!($field), &args.$field);)*
                }
            }

            crate::entry::stored!(
                $entry,
                crate::id::Id<$entry>,
                $($stored).+
            );

            crate::entry::categorize!(
                $entry,
                $category,
                $icon,
                $article,
                $singular,
                $plural
            );
        }

    };
    // Singleton version - no Create, no ID, no label.
    (
        $(#[$struct_attr:meta])*
        $struct_vis:vis struct $entry:ident {
            $(
                $(#[$attr:meta])*
                $vis:vis $field:ident: $ty:ty
            ),* $(,)?
        },
        singleton,
        stored = $($stored:ident).+,
        categorize = {
            $category:expr,
            $icon:expr,
            $article:literal,
            $singular:literal,
            $plural:literal
            $(,)?
        }
    ) => {
        ::paste::paste! {
            #[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
            #[ts(export_to = "core/")]
            $(#[$struct_attr])*
            $struct_vis struct $entry {
                $(
                    $(#[$attr])*
                    $vis $field: $ty,
                )*
            }

            impl crate::text::Label for $entry {
                fn label(&self) -> std::borrow::Cow<'_, str> {
                    use $crate::entry::Categorize;
                    Self::SINGULAR.into()
                }
            }

            crate::entry::print!($entry, $($field),*);
            crate::entry::searchable!($entry, $($field),*);

            #[doc = "Edit args for singleton [`"]
            #[doc = stringify!($entry)]
            #[doc = "`]."]
            #[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
            pub struct [<Edit $entry Args>] {
                $(
                    #[serde(default)]
                    $(#[$attr])*
                    $vis $field: crate::crud::Patch<$ty>,
                )*
            }

            crate::entry::address!(
                [<Edit $entry Args>], singleton
            );

            impl crate::crud::Edit for $entry {
                const EDIT_CMD_NAME: &'static str = stringify!([<edit_ $entry:lower>]);
                type EditArgs = [<Edit $entry Args>];

                fn edit(&mut self, args: Self::EditArgs,
                    report: &mut crate::crud::EditReport) {
                    $(report.add_field(stringify!($field), args.$field.apply(&mut self.$field));)*
                }

                fn validate_edit(args: &Self::EditArgs, issues: &mut crate::validate::Issues) {
                    $(issues.field(stringify!($field), &args.$field);)*
                }
            }

            // Singleton types are their own "store" and so implement store for `Self`.
            impl crate::entry::Store<crate::entry::Singleton, $entry> for $entry {
                fn get(&self, _: &crate::entry::Singleton) -> Option<&$entry> {
                    Some(self)
                }

                fn get_mut(&mut self, _: &crate::entry::Singleton) -> Option<&mut $entry> {
                    Some(self)
                }

                fn insert_new(&mut self, t: $entry) -> crate::entry::Singleton {
                    *self = t;
                    crate::entry::Singleton
                }

                fn insert_at(&mut self, _: crate::entry::Singleton, t: $entry) -> Option<$entry> {
                    Some(std::mem::replace(self, t))
                }

                fn remove(&mut self, _: &crate::entry::Singleton) -> Option<$entry> {
                    None
                }
        }

            crate::entry::stored!(
                $entry,
                crate::entry::Singleton,
                $($stored).+
            );

            crate::entry::categorize!(
                $entry,
                $category,
                $icon,
                $article,
                $singular,
                $plural
            );
        }

    };
}
pub(crate) use entry;
