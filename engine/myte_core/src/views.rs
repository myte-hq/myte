//! Views into campaign data, used as agent context.

use ts_rs::TS;

use crate::campaign::{Campaign, Categorize};
use crate::document::{Document, Print};
use crate::lore::LoreKind;
use crate::rule::HouseRule;
use crate::table::Table;

/// Trait implemented for "views" of the campaign used for creating markdown text for agent context and tool results.
pub trait CampaignView {
    /// Create a [`Document`] using data borrowed from the campaign.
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

/// View of entry counts across the campaign.
pub fn stats<'a>(c: &'a Campaign, doc: &mut Document<'a>) {
    let lore = [
        LoreKind::Region,
        LoreKind::Location,
        LoreKind::Character,
        LoreKind::Item,
    ]
    .map(|kind| {
        let count = c.lore.iter().filter(|(id, _)| id.kind() == kind).count();
        let label = kind.category().name().title_case().plural().to_string();
        (label, count)
    });
    let rules = (
        HouseRule::category().name().title_case().plural().to_string(),
        c.rules.iter().count(),
    );
    let graph = [
        (
            "Location links".to_string(),
            c.graph.location_links.link_count(),
        ),
        (
            "Locations in regions".to_string(),
            c.graph.location_map.link_count(),
        ),
    ];

    doc.section("Stats", |doc| {
        doc.fields(
            lore.into_iter()
                .chain([rules])
                .chain(graph)
                .map(|(label, count)| (label, count.to_string())),
        );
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

impl<T: TS + Print> Print for Table<T> {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        for (id, entry) in self.iter() {
            doc.section(id.as_str(), |doc| {
                doc.print(entry);
            });
        }
    }
}
