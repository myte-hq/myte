use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::lore::Lorebook;
use crate::meta::Metadata;
use crate::story::Story;

/// Represents the world, lore and story of an ongoing myte campaign.
#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
pub struct Campaign {
    pub meta: Metadata,
    pub lore: Lorebook,
    pub story: Story,
}
