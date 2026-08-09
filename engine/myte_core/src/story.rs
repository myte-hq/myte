use serde::{Deserialize, Serialize};

use crate::lore::Registry;
use scene::Scene;
use ts_rs::TS;

pub mod scene;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Story {
    pub chapters: Registry<Chapter>,
}

impl Story {
    pub fn active_chapter(&self) -> &Chapter {
        self.chapters.last().expect("Expected >0 chapters (pilot)")
    }
}

impl Default for Story {
    fn default() -> Self {
        Story {
            chapters: Registry::from_values(vec![Chapter::pilot()]),
        }
    }
}

/// Chapter structure to provide stages to a campaign while
/// worldbuilding or on the fly. Used for feature-gating
/// and as narrative flavor (current chapter surfaces its metadata)
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct Chapter {
    pub title: String,
    pub summary: String,
    scenes: Registry<Scene>,
}

impl Chapter {
    /// Construct a "pilot" chapter, a mechanical placeholder
    /// the user or DM can personalize later.
    pub fn pilot() -> Chapter {
        Chapter {
            title: "Pilot".to_string(),
            summary: "Initial chapter.".to_string(),
            scenes: Registry::default(),
        }
    }

    pub fn active_scene(&self) -> Option<&Scene> {
        self.scenes.last()
    }

    pub fn active_scene_mut(&mut self) -> Option<&mut Scene> {
        self.scenes.last_mut()
    }

    pub fn new_scene(&mut self, scene: Scene) {
        self.scenes.push(scene);
    }
}
