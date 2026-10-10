use std::collections::HashSet;
use std::convert::Infallible;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::campaign::{Campaign, Category, Label};
use crate::command::{Command, Query};
use crate::document::{Document, Print};
use crate::icons;
use crate::lore::{LoreId, LoreRef};

/// Capacity to match a case-insensitive substring search.
///
/// The `needle` argument must already be lowercase.
/// [`Search`] lowercases the needle once, so implementors only lowercase their own text.
pub trait Mentions {
    /// Returns `true` if `needle` is a substring of any text in `self`.
    fn mentions(&self, needle: &str) -> bool;
}

impl Mentions for str {
    fn mentions(&self, needle: &str) -> bool {
        self.to_lowercase().contains(needle)
    }
}

impl Mentions for String {
    fn mentions(&self, needle: &str) -> bool {
        self.as_str().mentions(needle)
    }
}

impl<T: Mentions> Mentions for Option<T> {
    fn mentions(&self, needle: &str) -> bool {
        self.as_ref().is_some_and(|t| t.mentions(needle))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchArgs {
    /// Search is filtered by entries with content or metadata text matching `text` as a substring.
    #[serde(default)]
    pub text: Option<String>,
    /// Search is filtered to only categories named in this array, unless the array is empty.
    #[serde(default)]
    pub in_categories: HashSet<Category>,
}

impl SearchArgs {
    fn includes(&self, category: &Category) -> bool {
        self.in_categories.is_empty() || self.in_categories.contains(category)
    }
}

pub struct Search;
impl Command for Search {
    const CMD_NAME: &str = "search";

    fn description(&self) -> String {
        "Search through campagin content for matching text. Matches IDs, names, text fields and text metadata using a substring search. Search is case-insensitive. For a quick scan through all the lore and world, leave arguments as `{}`."
            .to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        icons::search().into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        let scope = if args.in_categories.is_empty() {
            "all lore".to_string()
        } else {
            let mut categories: Vec<_> = args.in_categories.iter().collect();
            categories.sort();
            categories
                .iter()
                .map(|c| c.name().plural().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        match &args.text {
            Some(text) => format!("Search {scope} for \"{text}\""),
            None => format!("List {scope}"),
        }
    }
}

impl Query for Search {
    type Args = SearchArgs;
    type Output<'c> = SearchResults<'c>;
    type Error = Infallible;

    fn query<'c>(
        &self,
        args: Self::Args,
        c: &'c Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        let needle = args.text.as_deref().map(str::to_lowercase);
        let hits = c
            .lore
            .iter()
            .filter(|(id, _)| args.includes(&id.kind().category()))
            .filter(|(id, entry)| match &needle {
                Some(needle) => {
                    id.mentions(needle)
                        || entry.mentions(needle)
                        || c.meta
                            .list_fields(id)
                            .any(|(_, value)| value.mentions(needle))
                }
                None => true,
            })
            .collect();
        Ok(SearchResults { hits })
    }
}

/// Lore entries that matched a [`Search`], in lorebook order.
pub struct SearchResults<'c> {
    hits: Vec<(LoreId, LoreRef<'c>)>,
}

impl Print for SearchResults<'_> {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        if self.hits.is_empty() {
            doc.paragraph("No lore entries matched the search.");
            return;
        }
        for group in self.hits.chunk_by(|(a, _), (b, _)| a.kind() == b.kind()) {
            let kind = group[0].0.kind();
            let header = format!(
                "{} ({})",
                kind.category().name().title_case().plural(),
                group.len()
            );
            doc.section(header, |doc| {
                doc.fields(
                    group
                        .iter()
                        .map(|(id, entry)| (id.as_plain_str(), entry.short_label())),
                );
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::Stored;
    use crate::field::NameField;
    use crate::lore::LoreKind;
    use crate::lore::character::Character;
    use crate::lore::item::Item;
    use crate::metadata::schema::{FieldKind, FieldValue, SchemaField};

    fn campaign() -> Campaign {
        let mut c = Campaign::default();
        for (key, kind) in [("origin", FieldKind::Text), ("weight", FieldKind::Integer)] {
            let field = SchemaField {
                kind,
                summary: String::new(),
            };
            c.meta.create_schema_field(LoreKind::Item, key, field);
        }
        Character {
            name: NameField::new("Brannoc".into()).with_alt("The Grey".into()),
            description: Some("A tired ferryman.".into()),
            personality: None,
            background: None,
        }
        .insert_new(&mut c);
        let bell = Item {
            name: NameField::new("Ferry Bell".into()),
            description: None,
        }
        .insert_new(&mut c);
        c.meta
            .set_field(
                bell.clone(),
                "origin".into(),
                FieldValue::Text("Cast in Highmoor".into()),
            )
            .unwrap();
        c.meta
            .set_field(bell, "weight".into(), FieldValue::Integer(4217))
            .unwrap();
        c
    }

    fn search(text: Option<&str>, categories: &[Category]) -> Vec<LoreKind> {
        let c = campaign();
        let args = SearchArgs {
            text: text.map(Into::into),
            in_categories: categories.iter().copied().collect(),
        };
        let results = Search.query(args, &c).unwrap();
        results.hits.iter().map(|(id, _)| id.kind()).collect()
    }

    #[test]
    fn empty_args_list_all_lore() {
        assert_eq!(search(None, &[]), [LoreKind::Character, LoreKind::Item]);
    }

    #[test]
    fn text_matches_case_insensitive_across_fields() {
        assert_eq!(
            search(Some("FERRY"), &[]),
            [LoreKind::Character, LoreKind::Item]
        );
    }

    #[test]
    fn text_matches_alt_names() {
        assert_eq!(search(Some("grey"), &[]), [LoreKind::Character]);
    }

    #[test]
    fn text_matches_metadata_text() {
        assert_eq!(search(Some("highmoor"), &[]), [LoreKind::Item]);
    }

    #[test]
    fn text_ignores_metadata_keys_and_non_text_values() {
        assert_eq!(search(Some("origin"), &[]), []);
        assert_eq!(search(Some("4217"), &[]), []);
    }

    #[test]
    fn categories_filter_results() {
        let items = [LoreKind::Item.category()];
        assert_eq!(search(Some("ferry"), &items), [LoreKind::Item]);
    }
}
