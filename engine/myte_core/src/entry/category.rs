use std::fmt::Display;
use std::marker::PhantomData;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::icons;
use crate::lore::LoreKind;

/// Enumerates over all categories of campaign entries.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema, TS,
)]
#[ts(export_to = "core/")]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Brief,
    HouseRule,
    Lore(LoreKind),
}

impl Category {
    /// Formatter for the category name; starts as lowercase and singular.
    pub fn name(&self) -> CategoryName<Lowercase, Singular> {
        CategoryName::new(*self)
    }

    /// Singular form of the category name, in lowercase.
    pub const fn singular(&self) -> &'static str {
        match self {
            Category::Brief => "brief",
            Category::HouseRule => "house rule",
            Category::Lore(LoreKind::Region) => "region",
            Category::Lore(LoreKind::Location) => "location",
            Category::Lore(LoreKind::Character) => "character",
            Category::Lore(LoreKind::Item) => "item",
        }
    }

    /// Plural form of the category name, in lowercase.
    pub const fn plural(&self) -> &'static str {
        match self {
            Category::Brief => "brief",
            Category::HouseRule => "house rules",
            Category::Lore(LoreKind::Region) => "regions",
            Category::Lore(LoreKind::Location) => "locations",
            Category::Lore(LoreKind::Character) => "characters",
            Category::Lore(LoreKind::Item) => "items",
        }
    }

    /// Leading article for the singular category name: "a" / "an".
    /// The brief is a singleton and reads as "the campaign brief".
    pub const fn article(&self) -> &'static str {
        match self {
            Category::Brief => "the campaign",
            Category::Lore(LoreKind::Item) => "an",
            Category::HouseRule | Category::Lore(_) => "a",
        }
    }

    /// Emoji to display for this category.
    pub const fn icon(&self) -> &'static str {
        match self {
            Category::Brief => icons::brief(),
            Category::HouseRule => icons::rules(),
            Category::Lore(LoreKind::Region) => icons::region(),
            Category::Lore(LoreKind::Location) => icons::location(),
            Category::Lore(LoreKind::Character) => icons::character(),
            Category::Lore(LoreKind::Item) => icons::item(),
        }
    }
}

/// Ties a campaign entry type to its [`Category`].
pub trait Categorize {
    /// The category of this entry type.
    const CATEGORY: Category;
}

/// Zero size helper for picking casing and form of a category name.
pub struct CategoryName<Casing, Form> {
    category: Category,
    casing: PhantomData<Casing>,
    form: PhantomData<Form>,
}

impl<Casing, Form> CategoryName<Casing, Form> {
    /// Create a new kind name formatter; starts as lowercase and singular.
    pub fn new(category: Category) -> Self {
        Self {
            category,
            casing: PhantomData,
            form: PhantomData,
        }
    }
}

impl<Form> CategoryName<Lowercase, Form> {
    /// Switch to title case: `character` becomes `Character`.
    pub fn title_case(self) -> CategoryName<TitleCase, Form> {
        CategoryName {
            category: self.category,
            casing: PhantomData,
            form: self.form,
        }
    }
}

impl<Casing> CategoryName<Casing, Singular> {
    /// Switch to plural form: `character` becomes `characters`.
    pub fn plural(self) -> CategoryName<Casing, Plural> {
        CategoryName {
            category: self.category,
            casing: self.casing,
            form: PhantomData,
        }
    }
}

trait Casing {
    const TITLE: bool;
}
trait Form {
    const PLURAL: bool;
}

impl Casing for Lowercase {
    const TITLE: bool = false;
}
impl Casing for TitleCase {
    const TITLE: bool = true;
}
impl Form for Singular {
    const PLURAL: bool = false;
}
impl Form for Plural {
    const PLURAL: bool = true;
}

impl<C: Casing, F: Form> Display for CategoryName<C, F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let base = if F::PLURAL {
            self.category.plural()
        } else {
            self.category.singular()
        };
        if C::TITLE {
            let mut s = base.to_string();
            if let Some(c) = s.get_mut(0..1) {
                c.make_ascii_uppercase();
            }
            write!(f, "{s}")
        } else {
            write!(f, "{base}")
        }
    }
}

/// Casing marker for [`CategoryName`]: renders the entry category name in lowercase.
pub struct Lowercase;
/// Casing marker for [`CategoryName`]: renders the entry category name in title case.
pub struct TitleCase;
/// Form marker for [`CategoryName`]: renders the entry category name in singular form.
pub struct Singular;
/// Form marker for [`CategoryName`]: renders the entry category name in plural form.
pub struct Plural;
