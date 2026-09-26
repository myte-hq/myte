//! Campaign views that can be printed as documents, for use
//! as structured agent context.

use myte_core::brief::Brief;
use myte_core::campaign::Campaign;
use myte_core::rule::HouseRule;
use myte_core::table::Table;

use crate::document::{Document, Print};

/// Create a view using data borrowed from the campaign.
pub trait View<'a> {
    fn view(campaign: &'a Campaign) -> Self;
}

/// Campaign manifest view.
pub struct CampaignManifest<'a> {
    pub brief: &'a Brief,
    pub rules: &'a Table<HouseRule>,
}

impl<'a> View<'a> for CampaignManifest<'a> {
    fn view(campaign: &'a Campaign) -> Self {
        Self {
            brief: &campaign.brief,
            rules: &campaign.rules,
            // TODO: Schema definitions, rendered nicely
        }
    }
}

impl<'a> Print<'a> for CampaignManifest<'a> {
    fn print(&'a self, doc: &'a mut Document<'a>) {
        doc.section("Brief");
        doc.pairs(vec![
            ("Title", self.brief.title.text.as_str()),
            (
                "Premise",
                self.brief
                    .premise
                    .as_ref()
                    .map(|field| field.text.as_str())
                    .unwrap_or("<none>"),
            ),
        ]);

        doc.section("House Rules");
        doc.pairs(
            self.rules
                .iter()
                .map(|(_, rule)| (rule.name.base.as_str(), rule.summary.text.as_str())),
        );
    }
}
