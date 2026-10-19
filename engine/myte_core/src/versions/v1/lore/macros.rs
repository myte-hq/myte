/// Generates the lorebook and all shared lore infrastructure from one list of lore kinds.
///
/// Each line names an entry type, its table field and its display data:
///
/// ```ignore
/// lorebook! {
///     Region in regions { singular: "region", plural: "regions", article: "a", icon: icons::region() },
/// }
/// ```
///
/// Generates [`Lorebook`](crate::versions::v1::lore::Lorebook), [`LoreKind`](crate::versions::v1::lore::LoreKind),
/// [`LoreId`](crate::versions::v1::lore::LoreId), [`LoreRef`](crate::versions::v1::lore::LoreRef), `commands()`,
/// and the `Stored` and `Categorize` impls of each entry type.
///
/// Declaration order sets the `LoreKind` ordering and the `Lorebook::iter` order.
/// Each entry type must live in a sibling module named after it in snake case.
macro_rules! lorebook {
    ($(
        $kind:ident in $table:ident {
            singular: $singular:literal,
            plural: $plural:literal,
            article: $article:literal,
            icon: $icon:expr $(,)?
        }
    ),+ $(,)?) => {
        ::paste::paste! {
            /// Full set of lorebook editing commands.
            pub fn commands<T: $crate::command::Register>(reg: &mut T) {
                $(reg.register_group([<$kind:snake>]::commands);)+
            }
        }

        /// A collection of registries making up the backing lore of a campaign.
        /// May be built in edit mode and modified during play.
        #[derive(Debug, Default, Clone, ::serde::Serialize, ::serde::Deserialize, ::ts_rs::TS)]
        #[ts(export_to = "core/")]
        pub struct Lorebook {
            $($table: $crate::table::Table<$kind>,)+
        }

        impl Lorebook {
            /// Find any kind of lore by its ID.
            pub fn find<'a>(&'a self, id: &LoreId) -> Option<LoreRef<'a>> {
                match id {
                    $(LoreId::$kind(id) => self.$table.get(id).map(Into::into),)+
                }
            }

            /// Returns `true` if this lorebook contains an entry of matching kind and ID.
            pub fn exists(&self, id: &LoreId) -> bool {
                self.find(id).is_some()
            }

            /// Iterate all lore entries, grouped by kind in `LoreKind` order.
            pub fn iter(&self) -> impl Iterator<Item = (LoreId, LoreRef<'_>)> {
                ::std::iter::empty()
                    $(.chain(
                        self.$table
                            .iter()
                            .map(|(id, entry)| (LoreId::from(id.clone()), LoreRef::from(entry)))
                    ))+
            }
        }

        $(
            $crate::entry::stored!($kind, $crate::id::Id<$kind>, lore.$table);
            $crate::entry::categorize!(
                $kind,
                $crate::entry::Category::Lore(LoreKind::$kind)
            );
        )+

        /// Enumerates all kinds of lore.
        #[derive(
            Debug,
            ::derive_more::Display,
            Clone,
            Copy,
            PartialEq,
            Eq,
            Hash,
            PartialOrd,
            Ord,
            ::serde::Serialize,
            ::serde::Deserialize,
            ::schemars::JsonSchema,
            ::ts_rs::TS,
        )]
        #[ts(export_to = "core/")]
        #[serde(rename_all = "snake_case")]
        #[display(rename_all = "snake_case")]
        pub enum LoreKind {
            $($kind,)+
        }

        impl LoreKind {
            /// Number of lore kinds.
            pub const COUNT: usize = [$(LoreKind::$kind),+].len();

            /// All lore kinds, in declaration order.
            pub const ALL: [LoreKind; LoreKind::COUNT] = [$(LoreKind::$kind),+];

            /// Wraps the lore kind in a `Category`.
            pub const fn category(&self) -> $crate::entry::Category {
                $crate::entry::Category::Lore(*self)
            }

            /// Singular form of the kind name, in lowercase.
            pub const fn singular(&self) -> &'static str {
                match self {
                    $(LoreKind::$kind => $singular,)+
                }
            }

            /// Plural form of the kind name, in lowercase.
            pub const fn plural(&self) -> &'static str {
                match self {
                    $(LoreKind::$kind => $plural,)+
                }
            }

            /// Leading article for the singular kind name: "a" / "an".
            pub const fn article(&self) -> &'static str {
                match self {
                    $(LoreKind::$kind => $article,)+
                }
            }

            /// Emoji to display for this kind.
            pub const fn icon(&self) -> &'static str {
                match self {
                    $(LoreKind::$kind => $icon,)+
                }
            }
        }

        /// Enumerates all address identifiers for lore.
        #[derive(
            Debug,
            Clone,
            ::derive_more::From,
            PartialEq,
            Eq,
            Hash,
            PartialOrd,
            Ord,
            ::schemars::JsonSchema,
            ::ts_rs::TS,
        )]
        #[ts(export_to = "core/")]
        #[ts(as = "LoreIdRepr")]
        #[schemars(with = "LoreIdRepr")]
        pub enum LoreId {
            $($kind($crate::id::Id<$kind>),)+
        }

        impl LoreId {
            /// Build a lore ID from its kind and plain ID string.
            pub fn from_parts(kind: LoreKind, id: String) -> Self {
                match kind {
                    $(LoreKind::$kind => LoreId::$kind($crate::id::Id::from(id)),)+
                }
            }

            pub fn kind(&self) -> LoreKind {
                match self {
                    $(LoreId::$kind(_) => LoreKind::$kind,)+
                }
            }

            pub fn as_plain_str(&self) -> &str {
                match self {
                    $(LoreId::$kind(id) => id.as_str(),)+
                }
            }
        }

        impl ::std::fmt::Display for LoreId {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                let kind = self.kind();
                let id = self.as_plain_str();
                write!(f, "{kind} {id}")
            }
        }

        impl $crate::text::Mentions for LoreId {
            fn mentions(&self, needle: &str) -> bool {
                match self {
                    $(LoreId::$kind(id) => id.mentions(needle),)+
                }
            }
        }

        /// Address a lore entry by its kind and ID.
        #[derive(::serde::Serialize, ::serde::Deserialize, ::schemars::JsonSchema, ::ts_rs::TS)]
        #[ts(export_to = "core/", rename = "LoreId")]
        #[schemars(rename = "LoreId")]
        struct LoreIdRepr {
            /// Which lore category this id addresses.
            kind: LoreKind,
            /// Id string, local to the category named in `kind`.
            id: String,
        }

        impl ::serde::Serialize for LoreId {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
            where
                S: ::serde::Serializer,
            {
                LoreIdRepr {
                    kind: self.kind(),
                    id: self.as_plain_str().to_owned(),
                }
                .serialize(serializer)
            }
        }

        impl<'de> ::serde::Deserialize<'de> for LoreId {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: ::serde::Deserializer<'de>,
            {
                let repr = LoreIdRepr::deserialize(deserializer)?;
                Ok(LoreId::from_parts(repr.kind, repr.id))
            }
        }

        /// Enumerates lore references for all lore kinds.
        #[derive(Debug, PartialEq, ::derive_more::From)]
        pub enum LoreRef<'a> {
            $($kind(&'a $kind),)+
        }

        impl LoreRef<'_> {
            pub fn kind(&self) -> LoreKind {
                match self {
                    $(LoreRef::$kind(_) => LoreKind::$kind,)+
                }
            }
        }

        impl $crate::text::Label for LoreRef<'_> {
            fn label(&self) -> ::std::borrow::Cow<'_, str> {
                match self {
                    $(LoreRef::$kind(entry) => entry.label(),)+
                }
            }
        }

        impl $crate::text::Mentions for LoreRef<'_> {
            fn mentions(&self, needle: &str) -> bool {
                match self {
                    $(LoreRef::$kind(entry) => entry.mentions(needle),)+
                }
            }
        }

        impl $crate::document::Print for LoreRef<'_> {
            fn print<'a>(&'a self, doc: &mut $crate::document::Document<'a>) {
                match self {
                    $(LoreRef::$kind(entry) => entry.print(doc),)+
                }
            }
        }
    };
}
pub(crate) use lorebook;
