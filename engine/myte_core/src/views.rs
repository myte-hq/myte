//! Views into campaign data, used as agent context.

use ts_rs::TS;

use crate::campaign::Campaign;
use crate::document::{Document, Print};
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

/// View of the campaign house rules.
pub fn house_rules<'a>(c: &'a Campaign, doc: &mut Document<'a>) {
    doc.section("House Rules", |doc| {
        doc.fields(
            c.rules
                .iter()
                .map(|(_, rule)| (rule.name.as_str(), rule.summary.as_str())),
        );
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
