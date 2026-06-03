use serde::{Deserialize, Serialize};

use crate::lore::Lorebook;
use crate::meta::Metadata;
use crate::ops::{CampaignOp, Outcome};
use crate::story::Story;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Campaign {
    pub title: String,
    pub meta: Metadata,
    pub lore: Lorebook,
    pub story: Story,
}

pub struct RenameCampaign;

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RenameCampaignArgs {
    title: String,
}

impl CampaignOp for RenameCampaign {
    const NAME: &'static str = "rename_campaign";
    type Args = RenameCampaignArgs;

    fn description(&self) -> String {
        "Rename the campaign".to_string()
    }

    fn summary(&self, args: &Self::Args) -> String {
        format!("Rename campaign to '{0}'", args.title)
    }

    fn apply(&self, args: Self::Args, campaign: &mut Campaign) -> crate::ops::Result {
        let msg = format!("The campaign has been renamed to \"{0}\"", args.title);
        campaign.title = args.title;
        Ok(Outcome::builder().icon("✅").message(msg).build())
    }
}
