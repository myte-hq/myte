use crate::brief::Brief;
use crate::campaign::Campaign;

pub trait View<'a> {
    fn view(campaign: &'a Campaign) -> Self;
}

/// Campaign manifest view.
pub struct CampaignManifest<'a> {
    pub brief: &'a Brief,
}

impl<'a> View<'a> for CampaignManifest<'a> {
    fn view(campaign: &'a Campaign) -> Self {
        Self {
            brief: &campaign.brief,
        }
    }
}
