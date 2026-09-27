//! Templating utilities for rendering agent context from campaign views
//!
//! - Campaign views that can be printed as documents, for use
//!   as structured agent context.
//!
use myte_core::brief::Brief;
use myte_core::campaign::{Campaign, Label};
use myte_core::rule::HouseRule;
use myte_core::table::Table;
use ts_rs::TS;

use crate::document::{Document, Print};
use crate::round::RoundState;

/// Produce and print a campaign view as markdown using a shared [`RoundState`].
pub fn render_campaign_view<V>(v: &V, state: &RoundState) -> String
where
    V: PrintView,
{
    state.with_campaign(|c| {
        let mut doc = Document::new(c.title.as_str());
        v.print_view(c, &mut doc);
        doc.render_markdown()
    })
}

/// Print a view to a [`Document`] using data borrowed from the campaign.
pub trait PrintView {
    fn print_view<'a>(&'a self, campaign: &'a Campaign, doc: &mut Document<'a>);
}

impl<F> PrintView for F
where
    F: for<'a> Fn(&'a Campaign, &mut Document<'a>),
{
    fn print_view<'a>(&'a self, campaign: &'a Campaign, doc: &mut Document<'a>) {
        self(campaign, doc)
    }
}

pub fn campaign_manifest<'a>(c: &'a Campaign, doc: &mut Document<'a>) {
    doc.section("Brief");
    c.brief.print(doc);

    doc.section("House Rules");
    doc.pairs(
        c.rules
            .iter()
            .map(|(_, rule)| (rule.name.as_str(), rule.summary.as_str())),
    );
}

impl Print for Brief {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        doc.pairs(vec![("Premise".into(), self.premise.label())]);
    }
}

impl<T: TS + Print> Print for Table<T> {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        for (id, entry) in self.iter() {
            doc.section(id.as_str());
            entry.print(doc)
        }
    }
}

impl Print for HouseRule {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        doc.paragraph(format!("**{0}**: {1}", self.name, self.summary));
    }
}
