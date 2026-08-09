use serde::{Deserialize, Serialize};

use crate::icons;
use crate::lore::Lorebook;
use crate::meta::Metadata;
use crate::ops::{CampaignOp, Success};
use crate::story::Story;

#[derive(Debug, Default, Clone, Serialize, Deserialize, ts_rs::TS)]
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

    fn icon(&self) -> &'static str {
        icons::rename()
    }

    fn summary(&self, args: &Self::Args) -> String {
        format!("Rename campaign to '{0}'", args.title)
    }

    fn apply(&self, args: Self::Args, campaign: &mut Campaign) -> crate::ops::Result {
        campaign.title = args.title;
        Ok(Success {
            mutated: true,
            message: "Successfully renamed".to_string(),
        })
    }
}
