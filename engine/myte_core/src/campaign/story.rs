//! The story: closed scenes, chapters and the log of in-world events.
//!
//! [`Campaign::story`] holds the closed scenes, oldest first. Each scene has a log of
//! [`LogEntry`] values. The *chronicle* is every log entry in order: closed scenes first,
//! then the open scene. It is derived, not stored a second time.
//!
//! A [`Chapter`] is a marker over scenes, not a table. It starts at a scene whose `opens` is
//! set, and it continues until the next scene that opens a chapter. A campaign can have
//! scenes before its first chapter.
//!
//! Summaries are public: the writer names no secrets in them. Secrets that must outlive a
//! scene go into its notebook, which the record keeps. Storage stays complete. The views
//! limit what agents get.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Campaign;
use crate::campaign::clock::Clock;
use crate::campaign::lore::{Character, Location, LoreId};
use crate::campaign::scene::{
    PlayError, check, require, require_character, require_scene, require_text,
};
use crate::command::{Register, command};
use crate::crud::Patch;
use crate::field::{LineField, TextField};
use crate::icons;
use crate::id::Id;
use crate::table::Table;
use crate::validate::Issues;

/// The log command that play mode allows.
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(LogEvent);
}

/// Log correction commands. Edit mode only.
pub fn correction_commands<T: Register>(reg: &mut T) {
    reg.register(EditLogEntry);
    reg.register(DeleteLogEntry);
}

/// A closed scene in [`Campaign::story`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct SceneRecord {
    pub title: LineField,
    /// The scene location at close. `None` when the location is gone.
    pub location: Option<Id<Location>>,
    pub opens: Option<Chapter>,
    /// Public.
    pub summary: TextField,
    /// DM only, copied from the scene.
    pub notebook: Option<TextField>,
    pub log: Table<LogEntry>,
}

/// A chapter, opened by a scene. See the [module docs](self).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct Chapter {
    pub title: LineField,
    /// Public, written when the chapter closes.
    pub summary: Option<TextField>,
}

/// One in-world event in a scene log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct LogEntry {
    /// In-world time at write.
    pub at: Clock,
    /// `None` for a world event.
    pub actor: Option<Id<Character>>,
    /// What the actor tried, as text. For a seat turn, the text of the confirmed action.
    pub action: Option<TextField>,
    /// What happened.
    pub outcome: TextField,
    /// The lore entries that the entry touches.
    pub refs: Vec<LoreId>,
    /// The characters who perceived the entry. The actor is always one of them.
    pub witnesses: Vec<Id<Character>>,
}

impl LogEntry {
    /// True when `character` perceived this entry.
    pub fn witnessed_by(&self, character: &Id<Character>) -> bool {
        self.witnesses.contains(character)
    }
}

/// The fields of a new log entry. [`Campaign::write_log`] checks them and fills the rest.
#[derive(Debug, Clone, Default)]
pub struct NewEntry {
    pub actor: Option<Id<Character>>,
    pub action: Option<TextField>,
    pub outcome: TextField,
    pub refs: Vec<LoreId>,
    /// `None` for the default: every character placed at the scene location.
    pub witnesses: Option<Vec<Id<Character>>>,
}

impl Campaign {
    /// Every log entry in order: closed scenes first, then the open scene.
    pub fn chronicle(&self) -> impl Iterator<Item = &LogEntry> {
        let closed = self.story.iter().flat_map(|(_, r)| r.log.iter());
        let open = self.scene.iter().flat_map(|s| s.log.iter());
        closed.chain(open).map(|(_, entry)| entry)
    }

    /// Check a new entry and append it to the open scene log. The actor becomes a witness.
    pub fn write_log(&mut self, entry: NewEntry) -> Result<Id<LogEntry>, PlayError> {
        let mut issues = Issues::new();
        require_text(&mut issues, "outcome", &entry.outcome);
        check(issues)?;
        require_scene(self)?;
        let Some(at) = self.clock.clone() else {
            return Err(PlayError::rejected(
                "The clock is unset, so the log has no time. Seed it with set_clock first.",
            ));
        };
        check_refs(self, &entry.actor, &entry.refs, entry.witnesses.as_deref())?;
        let mut witnesses = match entry.witnesses {
            Some(witnesses) => witnesses,
            None => self.characters_here(),
        };
        if let Some(actor) = &entry.actor
            && !witnesses.contains(actor)
        {
            witnesses.insert(0, actor.clone());
        }
        let mut unique = Vec::with_capacity(witnesses.len());
        for witness in witnesses {
            if !unique.contains(&witness) {
                unique.push(witness);
            }
        }
        let witnesses = unique;
        let entry = LogEntry {
            at,
            actor: entry.actor,
            action: entry.action,
            outcome: entry.outcome,
            refs: entry.refs,
            witnesses,
        };
        let scene = self.scene.as_mut().expect("checked above");
        Ok(scene.log.insert_new(entry))
    }

    fn log_mut(&mut self, scene: Option<&Id<SceneRecord>>) -> Result<&mut Table<LogEntry>, PlayError> {
        match scene {
            None => match self.scene.as_mut() {
                Some(scene) => Ok(&mut scene.log),
                None => Err(PlayError::NoScene),
            },
            Some(id) => match self.story.get_mut(id) {
                Some(record) => Ok(&mut record.log),
                None => Err(PlayError::rejected(format!("No closed scene {id} exists."))),
            },
        }
    }
}

fn check_refs(
    c: &Campaign,
    actor: &Option<Id<Character>>,
    refs: &[LoreId],
    witnesses: Option<&[Id<Character>]>,
) -> Result<(), PlayError> {
    if let Some(actor) = actor {
        require_character(c, actor)?;
    }
    for id in refs {
        require(c, id.clone())?;
    }
    for witness in witnesses.unwrap_or_default() {
        require_character(c, witness)?;
    }
    Ok(())
}

command! {
    /// Command: append an in-world event to the scene log.
    pub struct LogEvent,
    args = {
        /// What happened, as narration. For example "Sera slips a note under the blade."
        pub outcome: TextField,
        /// The character who acted. Omit it for a world event.
        pub actor: Option<Id<Character>>,
        /// What the actor tried, in a few words.
        pub action: Option<TextField>,
        /// The lore entries that the event touches.
        #[serde(default)]
        #[ts(optional = nullable)]
        pub refs: Vec<LoreId>,
        /// The characters who perceived the event. Omit it for every character at the scene location.
        /// The actor always perceives its own event. Off-screen characters perceive nothing.
        pub witnesses: Option<Vec<Id<Character>>>,
    },
    description = "Append an in-world event to the log of the open scene: an NPC action or a world event. \
                   Characters only remember the events that they witness.",
    icon = [icons::log(), icons::create()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl LogEvent {
    fn summarize(&self, args: &LogEventArgs, c: &Campaign) -> String {
        match &args.actor {
            Some(actor) => format!("Log an event of {}", c.character_name(actor)),
            None => "Log a world event".to_string(),
        }
    }

    fn apply(&self, args: LogEventArgs, c: &mut Campaign) -> Result<String, PlayError> {
        let id = c.write_log(NewEntry {
            actor: args.actor,
            action: args.action,
            outcome: args.outcome,
            refs: args.refs,
            witnesses: args.witnesses,
        })?;
        Ok(format!("Logged entry {id}."))
    }
}

command! {
    /// Command: correct a log entry.
    pub struct EditLogEntry,
    args = {
        /// A closed scene id from the story. Omit it for the open scene.
        scene: Option<Id<SceneRecord>>,
        /// The entry id.
        entry: Id<LogEntry>,
        /// What happened. Omit to keep.
        #[serde(default, skip_serializing_if = "Patch::is_keep")]
        outcome: Patch<TextField>,
        /// The lore entries that the event touches. Omit to keep.
        #[serde(default, skip_serializing_if = "Patch::is_keep")]
        refs: Patch<Vec<LoreId>>,
        /// The characters who perceived the event. Omit to keep. The actor stays a witness.
        #[serde(default, skip_serializing_if = "Patch::is_keep")]
        witnesses: Patch<Vec<Id<Character>>>,
    },
    description = "Correct the outcome, refs or witnesses of a log entry, in the open scene or a closed scene.",
    icon = [icons::log(), icons::edit()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl EditLogEntry {
    fn summarize(&self, args: &EditLogEntryArgs, _: &Campaign) -> String {
        format!("Correct log entry {}", args.entry)
    }

    fn apply(&self, args: EditLogEntryArgs, c: &mut Campaign) -> Result<String, PlayError> {
        let mut issues = Issues::new();
        if let Some(outcome) = &args.outcome.0 {
            require_text(&mut issues, "outcome", outcome);
        }
        check(issues)?;
        let refs = args.refs.0.as_deref().unwrap_or_default();
        check_refs(c, &None, refs, args.witnesses.0.as_deref())?;
        let log = c.log_mut(args.scene.as_ref())?;
        let Some(entry) = log.get_mut(&args.entry) else {
            return Err(PlayError::rejected(format!("No log entry {} exists.", args.entry)));
        };
        if let Some(outcome) = args.outcome.0 {
            entry.outcome = outcome;
        }
        if let Some(refs) = args.refs.0 {
            entry.refs = refs;
        }
        if let Some(mut witnesses) = args.witnesses.0 {
            if let Some(actor) = &entry.actor
                && !witnesses.contains(actor)
            {
                witnesses.insert(0, actor.clone());
            }
            entry.witnesses = witnesses;
        }
        Ok("Log entry corrected.".to_string())
    }
}

command! {
    /// Command: delete a log entry.
    pub struct DeleteLogEntry,
    args = {
        /// A closed scene id from the story. Omit it for the open scene.
        scene: Option<Id<SceneRecord>>,
        /// The entry id.
        entry: Id<LogEntry>,
    },
    description = "Delete a log entry, in the open scene or a closed scene.",
    icon = [icons::log(), icons::delete()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl DeleteLogEntry {
    fn summarize(&self, args: &DeleteLogEntryArgs, _: &Campaign) -> String {
        format!("Delete log entry {}", args.entry)
    }

    fn apply(&self, args: DeleteLogEntryArgs, c: &mut Campaign) -> Result<String, PlayError> {
        let log = c.log_mut(args.scene.as_ref())?;
        match log.remove(&args.entry) {
            Some(_) => Ok("Log entry deleted.".to_string()),
            None => Err(PlayError::rejected(format!("No log entry {} exists.", args.entry))),
        }
    }
}
