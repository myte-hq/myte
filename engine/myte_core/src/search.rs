use std::borrow::Cow;
use std::convert::Infallible;

use crate::Campaign;
use crate::campaign::lore::{LoreId, LoreRef};
use crate::command::query;
use crate::document::{Document, Print};
use crate::entry::Category;
use crate::icons;
use crate::sight::{Access, Sight, Viewer};
use crate::text::{Label, Mentions};

query! {
    /// Command: Search the campaign for entries by matching text or using filters.
    /// A character viewer finds only the entries and fields that [`Sight`] shows it.
    pub struct Search { pub viewer: Viewer },
    args = {
        /// Search is filtered by entries with content or metadata text matching `text` as a substring.
        #[serde(default)]
        pub text: Option<String>,
        /// Search is filtered to only categories named in this array, unless the array is empty.
        #[serde(default)]
        #[ts(optional = nullable)]
        pub in_categories: Vec<Category>,
    },
    description = "Search through campagin content for matching text. Matches IDs, names, text fields and text metadata using a substring search. Search is case-insensitive. For a quick scan through all the lore and world, leave arguments as `{}`.",
    icon = [icons::search()],
    output = SearchResults<'c>,
    summary = Self::summarize,
    query = Self::read,
}

impl SearchArgs {
    fn includes(&self, category: &Category) -> bool {
        self.in_categories.is_empty() || self.in_categories.contains(category)
    }
}

impl Search {
    fn summarize(&self, args: &SearchArgs, _: &Campaign) -> String {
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

    pub fn new(viewer: Viewer) -> Self {
        Self { viewer }
    }

    fn read<'c>(&self, args: SearchArgs, c: &'c Campaign) -> Result<SearchResults<'c>, Infallible> {
        let needle = args.text.as_deref().map(str::to_lowercase);
        if self.viewer != Viewer::Omniscient {
            let sight = Sight::new(c, self.viewer.clone());
            let hits = (c.lore.iter())
                .filter(|(id, _)| args.includes(&id.kind().category()))
                .filter(|(id, _)| sight.access(id) > Access::Hidden)
                .filter(|(id, _)| match &needle {
                    Some(needle) => sight.mentions(c, id, needle),
                    None => true,
                })
                .collect();
            return Ok(SearchResults { hits });
        }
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

impl<'c> SearchResults<'c> {
    pub fn hits(&self) -> &[(LoreId, LoreRef<'c>)] {
        &self.hits
    }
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
                doc.pairs(
                    group
                        .iter()
                        .map(|(id, entry)| (Cow::from(id.as_plain_str()), entry.short_label())),
                );
            });
        }
    }
}
