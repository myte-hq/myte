/// Implements `Address` for an addressable type.
macro_rules! address {
    ($target:ty, $($path:ident).+, $type:ty) => {
        impl crate::campaign::Address<$type> for $target {
            fn address(&self) -> &$type {
                &self.$($path).+
            }
        }
    };
    ($target:ty, singleton) => {
        impl crate::campaign::Address<crate::campaign::Singleton> for $target {
            fn address(&self) -> &crate::campaign::Singleton {
                &crate::campaign::Singleton
            }
        }
    };
}
pub(crate) use address;

/// Implement [`Categorize`] for a lore entry.
macro_rules! categorize {
    ($entry:ty, $category:expr, $icon:expr, $article:literal, $singular:literal, $plural:literal $(,)?) => {
        impl $crate::campaign::Categorize for $entry {
            const SINGULAR: &str = $singular;
            const PLURAL: &str = $plural;
            const ARTICLE: &str = $article;

            fn category() -> $crate::campaign::Category {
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
        impl $crate::campaign::Stored for $entry {
            type Address = $addr;

            fn store(
                campaign: &crate::campaign::Campaign
            ) -> &impl $crate::campaign::Store<Self::Address, Self> {
                &campaign.$($field).+
            }

            fn store_mut(
                campaign: &mut crate::campaign::Campaign,
            ) -> &mut impl $crate::campaign::Store<Self::Address, Self> {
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
                    use crate::campaign::Label;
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
        impl crate::search::Mentions for $entry {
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

            impl crate::campaign::Label for $entry {
                fn label(&self) -> std::borrow::Cow<'_, str> {
                    self.$($label).+ .label()
                }
            }

            crate::campaign::print!($entry, $($field),*);
            crate::campaign::searchable!($entry, $($field),*);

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

            impl crate::campaign::Label for [<Create $entry Args>] {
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

                fn validate_create(args: &Self::CreateArgs, issues: &mut crate::crud::Issues) {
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

            crate::campaign::address!(
                [<Edit $entry Args>], target, crate::id::Id<$entry>
            );

            impl crate::crud::Edit for $entry {
                const EDIT_CMD_NAME: &'static str = stringify!([<edit_ $entry:lower>]);
                type EditArgs = [<Edit $entry Args>];

                fn edit(&mut self, args: Self::EditArgs,
                    report: &mut crate::crud::EditReport) {
                    $(report.add_field(stringify!($field), args.$field.apply(&mut self.$field));)*
                }

                fn validate_edit(args: &Self::EditArgs, issues: &mut crate::crud::Issues) {
                    $(issues.field(stringify!($field), &args.$field);)*
                }
            }

            crate::campaign::stored!(
                $entry,
                crate::id::Id<$entry>,
                $($stored).+
            );

            crate::campaign::categorize!(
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

            impl crate::campaign::Label for $entry {
                fn label(&self) -> std::borrow::Cow<'_, str> {
                    use $crate::campaign::Categorize;
                    Self::SINGULAR.into()
                }
            }

            crate::campaign::print!($entry, $($field),*);
            crate::campaign::searchable!($entry, $($field),*);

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

            crate::campaign::address!(
                [<Edit $entry Args>], singleton
            );

            impl crate::crud::Edit for $entry {
                const EDIT_CMD_NAME: &'static str = stringify!([<edit_ $entry:lower>]);
                type EditArgs = [<Edit $entry Args>];

                fn edit(&mut self, args: Self::EditArgs,
                    report: &mut crate::crud::EditReport) {
                    $(report.add_field(stringify!($field), args.$field.apply(&mut self.$field));)*
                }

                fn validate_edit(args: &Self::EditArgs, issues: &mut crate::crud::Issues) {
                    $(issues.field(stringify!($field), &args.$field);)*
                }
            }

            // Singleton types are their own "store" and so implement store for `Self`.
            impl crate::campaign::Store<crate::campaign::Singleton, $entry> for $entry {
                fn get(&self, _: &crate::campaign::Singleton) -> Option<&$entry> {
                    Some(self)
                }

                fn get_mut(&mut self, _: &crate::campaign::Singleton) -> Option<&mut $entry> {
                    Some(self)
                }

                fn insert_new(&mut self, t: $entry) -> crate::campaign::Singleton {
                    *self = t;
                    crate::campaign::Singleton
                }

                fn insert_at(&mut self, _: crate::campaign::Singleton, t: $entry) -> Option<$entry> {
                    Some(std::mem::replace(self, t))
                }

                fn remove(&mut self, _: &crate::campaign::Singleton) -> Option<$entry> {
                    None
                }
        }

            crate::campaign::stored!(
                $entry,
                crate::campaign::Singleton,
                $($stored).+
            );

            crate::campaign::categorize!(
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
