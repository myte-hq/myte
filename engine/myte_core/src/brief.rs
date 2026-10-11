//! Campaign brief - guidelines for the DM

use crate::command::Register;
use crate::crud::Edit;
use crate::entry::{Category, entry};
use crate::field::{LineField, TextField};
use crate::icons;

/// Brief editing commands
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(Brief::build_edit_command());
}

entry! {
    /// Campaign-level direction and tone: title, premise, genre and voice.
    /// A singleton entry of the campaign, edited through the `edit_brief` command.
    #[derive(Default)]
    pub struct Brief {
        /// The title of this campaign.
        pub title: Option<LineField>,
        /// A short premise for the campaign; what's the hook?
        pub premise: Option<TextField>,
        /// A genre of list of genres to lean towards within the campaign world.
        /// Guides the overall campaign mood, setting and use of genre tropes.
        /// Use niche subgenres and genre combos to provoke nuance and originality.
        pub genre: Option<TextField>,
        /// Instructions for how the DM should speak; tone, humor, writing style.
        pub voice: Option<TextField>,
    },
    singleton,
    stored = brief,
    categorize = {
        Category::Brief,
        icons::brief(),
        // Reads as "modified the campaign brief", etc.
        "the campaign",
        "brief",
        "brief",
    }
}
