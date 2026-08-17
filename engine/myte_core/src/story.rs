use serde::{Deserialize, Serialize};

use scene::Scene;
use ts_rs::TS;

pub mod scene;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Story {
    pub chapters: Vec<Chapter>,
}

impl Story {
    pub fn active_chapter(&self) -> &Chapter {
        self.chapters.last().expect("Expected >0 chapters (pilot)")
    }
}

impl Default for Story {
    fn default() -> Self {
        Story {
            chapters: vec![Chapter::pilot()],
        }
    }
}

/// Chapter structure to let users either pre-plan the campaign timeline or make it up on the go.
#[derive(Debug, Default, Clone, Serialize, Deserialize, TS)]
pub struct Chapter {
    pub title: Option<String>,
    pub summary: Option<String>,
    scenes: Vec<Scene>,
}

impl Chapter {
    /// Construct a "pilot" chapter, a mechanical placeholder
    /// the user or DM can personalize later.
    pub fn pilot() -> Chapter {
        Chapter {
            title: None,
            summary: None,
            scenes: Vec::new(), // No initial scene- start in pure worldbuilding.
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
