//! The current scene: where the party plays now, and the log of what happens there.
//!
//! A campaign has at most one [`Scene`]. A new campaign has none, and edit mode needs none.
//! Play mode needs a scene and a non-empty party. Closing a scene archives it into the
//! [story](crate::campaign::story) with a public summary.
//!
//! The scene does not move characters. Its location must exist, and the members whose
//! characters are placed there are on-screen. [`moves`] places members and sets the
//! scene location in one command. [`combat`] groups the characters of a fight into sides.

pub mod combat;
pub mod moves;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Campaign;
use crate::campaign::lore::{Character, Location, LoreId};
use crate::campaign::scene::combat::Combat;
use crate::campaign::story::{Chapter, LogEntry, SceneRecord};
use crate::command::{Register, command};
use crate::crud::Patch;
use crate::entry::Stored;
use crate::field::{LineField, TextField};
use crate::icons;
use crate::id::Id;
use crate::table::Table;
use crate::validate::Issues;

/// Scene commands that play mode allows: open a new scene, and edit the open scene.
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(SetScene);
    reg.register(EditScene);
}

/// Close the scene with no new scene. Edit mode only: play mode always has a scene.
pub fn clear_commands<T: Register>(reg: &mut T) {
    reg.register(ClearScene);
}

/// The scene that plays now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct Scene {
    pub location: Id<Location>,
    pub title: LineField,
    /// Secrets and plans of the Dungeon Master. Players never see it.
    pub notebook: Option<TextField>,
    pub combat: Option<Combat>,
    /// Set when this scene starts a chapter.
    pub opens: Option<Chapter>,
    /// What happened in this scene, oldest first.
    pub log: Table<LogEntry>,
}

/// Errors of the party, scene, story and combat commands.
#[derive(Debug, thiserror::Error)]
pub enum PlayError {
    /// A named entry does not exist in the lorebook.
    #[error("Missing {0}. The campaign was not modified.")]
    MissingEntry(LoreId),
    #[error("No scene is open. Open one with set_scene first. The campaign was not modified.")]
    NoScene,
    #[error("{0} The campaign was not modified.")]
    Rejected(String),
    #[error("{0}")]
    Validation(Issues),
}

impl PlayError {
    pub(crate) fn rejected(reason: impl Into<String>) -> Self {
        PlayError::Rejected(reason.into())
    }
}

pub(crate) fn require(c: &Campaign, id: impl Into<LoreId>) -> Result<(), PlayError> {
    let id = id.into();
    match c.lore.exists(&id) {
        true => Ok(()),
        false => Err(PlayError::MissingEntry(id)),
    }
}

pub(crate) fn require_character(c: &Campaign, id: &Id<Character>) -> Result<(), PlayError> {
    require(c, id.clone())
}

pub(crate) fn require_scene(c: &Campaign) -> Result<&Scene, PlayError> {
    c.scene.as_ref().ok_or(PlayError::NoScene)
}

pub(crate) fn require_text(issues: &mut Issues, name: &str, text: &TextField) {
    if text.as_str().trim().is_empty() {
        issues.add(name, "must not be empty");
    }
}

pub(crate) fn check(issues: Issues) -> Result<(), PlayError> {
    match issues.is_empty() {
        true => Ok(()),
        false => Err(PlayError::Validation(issues)),
    }
}

impl Campaign {
    /// The name of a character, or its id when the character is gone.
    pub fn character_name(&self, id: &Id<Character>) -> String {
        match Character::find(id, self) {
            Some(character) => character.name.as_str().to_string(),
            None => format!("character {id}"),
        }
    }

    /// The name of a location, or its id when the location is gone.
    pub fn location_name(&self, id: &Id<Location>) -> String {
        match Location::find(id, self) {
            Some(location) => location.name.as_str().to_string(),
            None => format!("location {id}"),
        }
    }

    /// The characters placed at the scene location, in placement order.
    pub fn characters_here(&self) -> Vec<Id<Character>> {
        match &self.scene {
            Some(scene) => (self.graph.character_placement.children(&scene.location))
                .map(|(id, _)| id.clone())
                .collect(),
            None => Vec::new(),
        }
    }

    /// Close the open scene into the story with `summary`. Then open the chapter of the next
    /// scene, if `chapter` is set. See [`Chapter`] for the rules of `chapter_summary`.
    fn archive_scene(&mut self, summary: TextField) {
        if let Some(scene) = self.scene.take() {
            self.story.insert_new(SceneRecord {
                title: scene.title,
                location: Some(scene.location),
                opens: scene.opens,
                summary,
                notebook: scene.notebook,
                log: scene.log,
            });
        }
    }

    /// The chapter of the last scene that opens one, current scene included.
    pub fn open_chapter(&self) -> Option<&Chapter> {
        let current = self.scene.as_ref().and_then(|s| s.opens.as_ref());
        current.or_else(|| {
            let mut records = self.story.iter().rev();
            records.find_map(|(_, record)| record.opens.as_ref())
        })
    }

    fn open_chapter_mut(&mut self) -> Option<&mut Chapter> {
        if let Some(chapter) = self.scene.as_mut().and_then(|s| s.opens.as_mut()) {
            return Some(chapter);
        }
        let mut records = self.story.iter_mut().rev();
        records.find_map(|(_, record)| record.opens.as_mut())
    }
}

command! {
    /// Command: open a new scene, and archive the open scene into the story.
    pub struct SetScene,
    args = {
        /// The location of the new scene. The command does not move characters: use move_party.
        location: Id<Location>,
        /// The title of the new scene; hard cap at 80 characters.
        title: LineField,
        /// The public summary of the open scene, which this call closes. Required when a scene
        /// is open. Write it as narration for the party, and name no secrets.
        summary: Option<TextField>,
        /// The title of a new chapter that the new scene opens; hard cap at 80 characters.
        /// Omit it to stay in the open chapter.
        chapter: Option<LineField>,
        /// The public summary of the open chapter, which a new chapter closes. Required with
        /// `chapter` when a chapter is open.
        chapter_summary: Option<TextField>,
    },
    description = "Open a new scene at a location. Archives the open scene into the story with its summary. \
                   Can start a new chapter. Fails while combat runs.",
    icon = [icons::scene(), icons::create()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl SetScene {
    fn summarize(&self, args: &SetSceneArgs, c: &Campaign) -> String {
        format!(
            "Open scene \"{}\" at {}",
            args.title,
            c.location_name(&args.location)
        )
    }

    fn apply(&self, args: SetSceneArgs, c: &mut Campaign) -> Result<String, PlayError> {
        let mut issues = Issues::new();
        issues.field("title", &args.title);
        issues.field("chapter", &args.chapter);
        if args.title.as_str().trim().is_empty() {
            issues.add("title", "must not be empty");
        }
        if let Some(summary) = &args.summary {
            require_text(&mut issues, "summary", summary);
        }
        if let Some(summary) = &args.chapter_summary {
            require_text(&mut issues, "chapter_summary", summary);
        }
        check(issues)?;
        require(c, args.location.clone())?;

        if c.scene.as_ref().is_some_and(|s| s.combat.is_some()) {
            return Err(PlayError::rejected(
                "Combat runs in the open scene. End it with end_combat first.",
            ));
        }
        if c.scene.is_some() && args.summary.is_none() {
            return Err(PlayError::rejected(
                "A scene is open. Give its public summary in `summary`.",
            ));
        }
        if c.scene.is_none() && args.summary.is_some() {
            return Err(PlayError::rejected("No scene is open. Omit `summary`."));
        }
        match (&args.chapter, &args.chapter_summary, c.open_chapter()) {
            (None, Some(_), _) => {
                return Err(PlayError::rejected(
                    "`chapter_summary` closes the open chapter, so it needs a new `chapter`.",
                ));
            }
            (Some(_), None, Some(_)) => {
                return Err(PlayError::rejected(
                    "A chapter is open. Give its public summary in `chapter_summary`.",
                ));
            }
            (Some(_), Some(_), None) => {
                return Err(PlayError::rejected(
                    "No chapter is open. Omit `chapter_summary`.",
                ));
            }
            _ => {}
        }

        let mut report = Vec::new();
        if let Some(summary) = args.summary {
            c.archive_scene(summary);
            report.push("The open scene went into the story.");
        }
        if let Some(summary) = args.chapter_summary
            && let Some(open) = c.open_chapter_mut()
        {
            open.summary = Some(summary);
            report.push("The open chapter closed.");
        }
        let opens = args.chapter.map(|title| Chapter {
            title,
            summary: None,
        });
        if opens.is_some() {
            report.push("A new chapter opened.");
        }
        c.scene = Some(Scene {
            location: args.location,
            title: args.title,
            notebook: None,
            combat: None,
            opens,
            log: Table::new(),
        });
        report.push("The new scene opened.");
        Ok(report.join(" "))
    }
}

command! {
    /// Command: edit the title and the notebook of the open scene.
    pub struct EditScene,
    args = {
        /// The scene title; hard cap at 80 characters. Omit to keep.
        #[serde(default, skip_serializing_if = "Patch::is_keep")]
        title: Patch<LineField>,
        /// Secrets and plans of the Dungeon Master for this scene. Players never see it.
        /// Omit to keep, null to clear.
        #[serde(default, skip_serializing_if = "Patch::is_keep")]
        #[ts(optional = nullable)]
        notebook: Patch<Option<TextField>>,
    },
    description = "Edit the title or the DM notebook of the open scene.",
    icon = [icons::scene(), icons::edit()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl EditScene {
    fn summarize(&self, args: &EditSceneArgs, _: &Campaign) -> String {
        let mut fields = Vec::new();
        if !args.title.is_keep() {
            fields.push("title");
        }
        if !args.notebook.is_keep() {
            fields.push("notebook");
        }
        match fields.is_empty() {
            true => "Edit the scene".to_string(),
            false => format!("Edit the scene: {}", fields.join(", ")),
        }
    }

    fn apply(&self, args: EditSceneArgs, c: &mut Campaign) -> Result<String, PlayError> {
        let mut issues = Issues::new();
        issues.field("title", &args.title);
        check(issues)?;
        require_scene(c)?;
        let scene = c.scene.as_mut().expect("checked above");
        let title = args.title.apply(&mut scene.title);
        let notebook = args.notebook.apply(&mut scene.notebook);
        let changed = [title, notebook]
            .iter()
            .any(|report| matches!(report, crate::crud::FieldReport::Changed { .. }));
        Ok(match changed {
            true => "Scene edited.".to_string(),
            false => "The scene did not change.".to_string(),
        })
    }
}

command! {
    /// Command: close the open scene with no new scene.
    pub struct ClearScene,
    args = {
        /// The public summary of the scene. Write it as narration for the party, and name no secrets.
        summary: TextField,
    },
    description = "Close the open scene into the story, and leave the campaign with no scene. \
                   Play mode needs a scene, so use this in edit mode only. Fails while combat runs.",
    icon = [icons::scene(), icons::delete()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl ClearScene {
    fn summarize(&self, _: &ClearSceneArgs, _: &Campaign) -> String {
        "Close the scene".to_string()
    }

    fn apply(&self, args: ClearSceneArgs, c: &mut Campaign) -> Result<String, PlayError> {
        let mut issues = Issues::new();
        require_text(&mut issues, "summary", &args.summary);
        check(issues)?;
        let scene = require_scene(c)?;
        if scene.combat.is_some() {
            return Err(PlayError::rejected(
                "Combat runs in the open scene. End it with end_combat first.",
            ));
        }
        c.archive_scene(args.summary);
        Ok("The scene went into the story. No scene is open.".to_string())
    }
}
