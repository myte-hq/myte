use std::fmt::Display;
use std::marker::PhantomData;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::directive::Directives;
use crate::icons;
use crate::lore::LoreKind;
use crate::lore::character::Character;
use crate::lore::item::Item;
use crate::lore::location::Location;
use crate::lore::region::Region;
use crate::rule::HouseRule;

/// Enumerates over all categories of campaign entries.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema, TS,
)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    Directives,
    HouseRule,
    Lore(LoreKind),
}

impl Category {
    pub fn name(&self) -> CategoryName<Lowercase, Singular> {
        CategoryName::new(*self)
    }
}

/// Static associated features to for categorizing campaign entries.
pub trait Categorize {
    /// Singular form of the category name of this entry.
    const SINGULAR: &str;
    /// Plural form of the category name of this entry.
    const PLURAL: &str;
    /// Leading article for the category name of this entry. "a" / "an".
    const ARTICLE: &str = "a";

    /// Returns the category of this entry type as an enum value.
    fn category() -> Category;

    /// Returns an emoji to display for this entry category.
    fn icon() -> &'static str {
        icons::unknown()
    }
}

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
        fn fmt_category<T: Categorize>(
            f: &mut std::fmt::Formatter<'_>,
            title: bool,
            plural: bool,
        ) -> std::fmt::Result {
            let base = if plural { T::PLURAL } else { T::SINGULAR };
            if title {
                let mut s = base.to_string();
                if let Some(c) = s.get_mut(0..1) {
                    c.make_ascii_uppercase();
                }
                write!(f, "{s}")
            } else {
                write!(f, "{base}")
            }
        }

        let title = C::TITLE;
        let plural = F::PLURAL;

        match self.category {
            Category::Directives => fmt_category::<Directives>(f, title, plural),
            Category::HouseRule => fmt_category::<HouseRule>(f, title, plural),
            Category::Lore(lore_kind) => match lore_kind {
                LoreKind::Region => fmt_category::<Region>(f, title, plural),
                LoreKind::Location => fmt_category::<Location>(f, title, plural),
                LoreKind::Character => fmt_category::<Character>(f, title, plural),
                LoreKind::Item => fmt_category::<Item>(f, title, plural),
            },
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
