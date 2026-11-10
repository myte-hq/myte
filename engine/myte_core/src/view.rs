//! Views into campaign data, used as agent context.

pub mod scene;

use crate::Campaign;
use crate::campaign::graph::LinkKind;
use crate::campaign::lore::LoreKind;
use crate::campaign::rule::HouseRule;
use crate::document::Document;
use crate::entry::Categorize;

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

/// View of the campaign clock and the calendar rules.
pub fn clock<'a>(c: &'a Campaign, doc: &mut Document<'a>) {
    doc.section("Clock", |doc| {
        match &c.clock {
            Some(clock) => doc.print(clock),
            None => doc.paragraph("Unset. Seed it with `set_clock` before play."),
        }
        doc.paragraph("Calendar: 12 months of 30 days, 24-hour days.");
    });
}

/// Entry counts across the campaign. Data source for the [`stats`] view and UI widgets.
#[derive(Debug, Clone, Copy)]
pub struct Stats {
    /// Entry count per lore kind, in [`LoreKind`] order.
    pub lore: [(LoreKind, usize); LoreKind::COUNT],
    pub house_rules: usize,
    /// Link count per world graph link kind, in [`LinkKind`] order.
    pub graph: [(LinkKind, usize); LinkKind::COUNT],
}

impl Stats {
    /// Count the entries of `c`.
    pub fn of(c: &Campaign) -> Self {
        Self {
            lore: LoreKind::ALL.map(|kind| {
                let count = c.lore.iter().filter(|(id, _)| id.kind() == kind).count();
                (kind, count)
            }),
            house_rules: c.rules.iter().count(),
            graph: LinkKind::ALL.map(|link| (link, link.link_count(&c.graph))),
        }
    }

    /// The link counts sorted into one bucket per lore kind, by the subject of each link kind.
    /// The buckets are in [`LoreKind`] order. A kind that is the subject of no link kind has no bucket.
    pub fn graph_by_subject(&self) -> Vec<(LoreKind, Vec<(LinkKind, usize)>)> {
        LoreKind::ALL
            .into_iter()
            .map(|kind| {
                let links = (self.graph.iter())
                    .filter(|(link, _)| link.subject() == kind)
                    .copied()
                    .collect::<Vec<_>>();
                (kind, links)
            })
            .filter(|(_, links)| !links.is_empty())
            .collect()
    }
}

/// View of entry counts across the campaign.
pub fn stats<'a>(c: &'a Campaign, doc: &mut Document<'a>) {
    let stats = Stats::of(c);
    let lore = stats.lore.map(|(kind, count)| {
        let label = kind.category().name().title_case().plural().to_string();
        (label, count)
    });
    let rules = (
        HouseRule::CATEGORY.name().title_case().plural().to_string(),
        stats.house_rules,
    );
    let graph = (stats.graph).map(|(link, count)| (link.label().to_string(), count));

    doc.section("Stats", |doc| {
        doc.fields(
            lore.into_iter()
                .chain([rules])
                .chain(graph)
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

/// View of the play readiness goals, see [`Readiness`](crate::sim::readiness::Readiness).
pub fn play_readiness<'a>(c: &'a Campaign, doc: &mut Document<'a>) {
    let readiness = crate::sim::readiness::Readiness::of(c);
    doc.section("Goals", |doc| {
        let mut inner = Document::new();
        inner.print(&readiness);
        doc.paragraph(inner.render_markdown(0).trim_end().to_string());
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
