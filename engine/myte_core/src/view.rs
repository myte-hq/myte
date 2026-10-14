//! Views into campaign data, used as agent context.

use crate::campaign::Campaign;
use crate::document::Document;
use crate::entry::Categorize;
use crate::lore::LoreKind;
use crate::rule::HouseRule;

/// Trait implemented for "views" of the campaign used for creating markdown text for agent context and tool results.
///
/// Implemented for any function that borrows (or clones) data from a [`Campaign`] by writing it to a [`Document`].
pub trait CampaignView {
    /// Fill a [`Document`] using data borrowed from the campaign.
    fn campaign_view<'a>(&'a self, campaign: &'a Campaign, doc: &mut Document<'a>);
}

impl<F> CampaignView for F
where
    F: for<'a> Fn(&'a Campaign, &mut Document<'a>),
{
    fn campaign_view<'a>(&'a self, campaign: &'a Campaign, doc: &mut Document<'a>) {
        self(campaign, doc)
    }
}

/// View of the campaign brief.
pub fn brief<'a>(c: &'a Campaign, doc: &mut Document<'a>) {
    doc.section("Brief", |doc| {
        doc.print(&c.brief);
    });
}

/// Entry counts across the campaign. Data source for the [`stats`] view and UI widgets.
#[derive(Debug, Clone, Copy)]
pub struct Stats {
    /// Entry count per lore kind, in [`LoreKind`] order.
    pub lore: [(LoreKind, usize); 4],
    pub house_rules: usize,
    pub location_links: usize,
    pub locations_in_regions: usize,
    pub placed_characters: usize,
    pub placed_items: usize,
}

impl Stats {
    /// Count the entries of `c`.
    pub fn of(c: &Campaign) -> Self {
        Self {
            lore: [
                LoreKind::Region,
                LoreKind::Location,
                LoreKind::Character,
                LoreKind::Item,
            ]
            .map(|kind| {
                let count = c.lore.iter().filter(|(id, _)| id.kind() == kind).count();
                (kind, count)
            }),
            house_rules: c.rules.iter().count(),
            location_links: c.graph.location_links.link_count(),
            locations_in_regions: c.graph.location_map.link_count(),
            placed_characters: c.graph.character_placement.link_count(),
            placed_items: c.graph.item_placement.link_count(),
        }
    }
}

/// View of entry counts across the campaign.
pub fn stats<'a>(c: &'a Campaign, doc: &mut Document<'a>) {
    let stats = Stats::of(c);
    let lore = stats.lore.map(|(kind, count)| {
        let label = kind.category().name().title_case().plural().to_string();
        (label, count)
    });
    let rest = [
        (
            HouseRule::CATEGORY.name().title_case().plural().to_string(),
            stats.house_rules,
        ),
        ("Location links".to_string(), stats.location_links),
        (
            "Locations in regions".to_string(),
            stats.locations_in_regions,
        ),
        ("Placed characters".to_string(), stats.placed_characters),
        ("Placed items".to_string(), stats.placed_items),
    ];

    doc.section("Stats", |doc| {
        doc.fields(
            lore.into_iter()
                .chain(rest)
                .map(|(label, count)| (label, count.to_string())),
        );
    });
}

/// View of the metadata schemas, with kind and summary for each field.
pub fn metadata<'a>(c: &'a Campaign, doc: &mut Document<'a>) {
    doc.section("Metadata", |doc| {
        let mut schemas = c
            .meta
            .schemas()
            .filter(|(_, schema)| !schema.is_empty())
            .peekable();
        if schemas.peek().is_none() {
            doc.paragraph("No metadata schemas.");
        }
        for (kind, schema) in schemas {
            let header = kind.category().name().title_case().plural().to_string();
            doc.section(header, |doc| {
                doc.fields(
                    schema.fields().map(|(name, field)| {
                        (name, format!("`{}` · {}", field.kind, field.summary))
                    }),
                );
            });
        }
    });
}

/// View of the campaign house rules, with full instructions for each rule.
pub fn house_rules<'a>(c: &'a Campaign, doc: &mut Document<'a>) {
    doc.section("House Rules", |doc| {
        if c.rules.iter().next().is_none() {
            doc.paragraph("No house rules.");
        }
        for (_, rule) in c.rules.iter() {
            doc.section(rule.name.as_str(), |doc| {
                doc.paragraph(rule.instructions.as_str());
            });
        }
    });
}
