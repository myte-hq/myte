//! Player actions: the bounded set of things a character can try in a seat turn.
//!
//! The Action Master proposes a [`CharacterAction`], and [`CharacterAction::validate`] checks
//! it against the campaign and the [`Sight`] of the actor. The Dungeon Master reads the
//! [`describe`](CharacterAction::describe) text, never the raw player chat. Each action takes
//! in-world time, see [`CharacterAction::duration`].

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Campaign;
use crate::campaign::clock::{TimeSpan, Unit};
use crate::campaign::lore::{Character, Location, LoreId, LoreRef};
use crate::icons;
use crate::id::Id;
use crate::sight::{Access, Sight, Viewer};
use crate::text::Label;

/// The longest dialogue or emote text, in chars.
pub const ACTION_TEXT_CAP: usize = 500;

/// A bounded set of possible actions a player can make as a character.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PlayerAction {
    /// Say something out loud.
    Talk { dialogue: String },
    /// Express something non-verbally.
    Emote { emote: String },
    /// Interact with a nearby character or item.
    Interact { with: LoreId },
    /// Attack a nearby character.
    Attack { target: Id<Character> },
    /// Travel to a connected location.
    Travel { to: Id<Location> },
    /// Look closely at an entry of the scene.
    Inspect { target: LoreId },
    /// Search the current location.
    Search,
}

/// The kind of a [`PlayerAction`], for flat tool args.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export_to = "dm/")]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Talk,
    Emote,
    Interact,
    Attack,
    Travel,
    Inspect,
    Search,
}

impl PlayerAction {
    /// Build an action from flat args. Fails when the args do not fit the kind.
    pub fn from_parts(
        kind: ActionKind,
        text: Option<String>,
        target: Option<LoreId>,
    ) -> Result<Self, String> {
        let text = text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        let needs_text = |text: Option<String>| text.ok_or_else(|| format!("`{}` needs `text`", kind.name()));
        let needs_target = |target: Option<LoreId>| {
            target.ok_or_else(|| format!("`{}` needs `target`", kind.name()))
        };
        let unexpected = match kind {
            ActionKind::Talk | ActionKind::Emote => target.is_some().then_some("target"),
            ActionKind::Search => text
                .is_some()
                .then_some("text")
                .or(target.is_some().then_some("target")),
            _ => text.is_some().then_some("text"),
        };
        if let Some(field) = unexpected {
            return Err(format!("`{}` takes no `{field}`", kind.name()));
        }
        Ok(match kind {
            ActionKind::Talk => PlayerAction::Talk {
                dialogue: needs_text(text)?,
            },
            ActionKind::Emote => PlayerAction::Emote {
                emote: needs_text(text)?,
            },
            ActionKind::Interact => PlayerAction::Interact {
                with: needs_target(target)?,
            },
            ActionKind::Attack => match needs_target(target)? {
                LoreId::Character(target) => PlayerAction::Attack { target },
                _ => return Err("`attack` needs a character as `target`".to_string()),
            },
            ActionKind::Travel => match needs_target(target)? {
                LoreId::Location(to) => PlayerAction::Travel { to },
                _ => return Err("`travel` needs a location as `target`".to_string()),
            },
            ActionKind::Inspect => PlayerAction::Inspect {
                target: needs_target(target)?,
            },
            ActionKind::Search => PlayerAction::Search,
        })
    }

    pub fn kind(&self) -> ActionKind {
        match self {
            PlayerAction::Talk { .. } => ActionKind::Talk,
            PlayerAction::Emote { .. } => ActionKind::Emote,
            PlayerAction::Interact { .. } => ActionKind::Interact,
            PlayerAction::Attack { .. } => ActionKind::Attack,
            PlayerAction::Travel { .. } => ActionKind::Travel,
            PlayerAction::Inspect { .. } => ActionKind::Inspect,
            PlayerAction::Search => ActionKind::Search,
        }
    }

    pub fn name(&self) -> &'static str {
        self.kind().title()
    }

    pub fn icon(&self) -> &'static str {
        match self {
            PlayerAction::Talk { .. } => icons::talk(),
            PlayerAction::Emote { .. } => icons::emote(),
            PlayerAction::Interact { .. } => icons::interact(),
            PlayerAction::Attack { .. } => icons::attack(),
            PlayerAction::Travel { .. } => icons::travel(),
            PlayerAction::Inspect { .. } => icons::inspect(),
            PlayerAction::Search => icons::search(),
        }
    }
}

impl ActionKind {
    pub fn name(self) -> &'static str {
        match self {
            ActionKind::Talk => "talk",
            ActionKind::Emote => "emote",
            ActionKind::Interact => "interact",
            ActionKind::Attack => "attack",
            ActionKind::Travel => "travel",
            ActionKind::Inspect => "inspect",
            ActionKind::Search => "search",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            ActionKind::Talk => "Talk",
            ActionKind::Emote => "Emote",
            ActionKind::Interact => "Interact",
            ActionKind::Attack => "Attack",
            ActionKind::Travel => "Travel",
            ActionKind::Inspect => "Inspect",
            ActionKind::Search => "Search",
        }
    }
}

impl std::fmt::Display for PlayerAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{0} {1}", self.icon(), self.name())
    }
}

/// A player action tied to the character that acts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
pub struct CharacterAction {
    pub character: Id<Character>,
    pub action: PlayerAction,
}

impl std::fmt::Display for CharacterAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "character action: {}", self.action)
    }
}

fn name_of(c: &Campaign, id: &LoreId) -> String {
    match c.lore.find(id) {
        Some(entry) => entry.label().to_string(),
        None => id.to_string(),
    }
}

fn unknown(id: &LoreId) -> String {
    format!("[{id}] is unknown to the character")
}

impl CharacterAction {
    /// The action as one line of text with names, for the log and the Dungeon Master.
    /// For example `Talk "Two ales."`, `Attack Falk`, `Search the Drowned Goat`.
    pub fn describe(&self, c: &Campaign) -> String {
        match &self.action {
            PlayerAction::Talk { dialogue } => format!("Talk \"{dialogue}\""),
            PlayerAction::Emote { emote } => format!("Emote \"{emote}\""),
            PlayerAction::Interact { with } => format!("Interact with {}", name_of(c, with)),
            PlayerAction::Attack { target } => format!("Attack {}", c.character_name(target)),
            PlayerAction::Travel { to } => format!("Travel to {}", c.location_name(to)),
            PlayerAction::Inspect { target } => format!("Inspect {}", name_of(c, target)),
            PlayerAction::Search => match &c.scene {
                Some(scene) => format!("Search {}", c.location_name(&scene.location)),
                None => "Search".to_string(),
            },
        }
    }

    /// Check the action against the campaign, as `actor` sees it. `actor` is the character
    /// of the active seat link. The error text tells the agent what to fix, and it names
    /// no entry that the actor does not see.
    pub fn validate(&self, c: &Campaign, actor: &Id<Character>) -> Result<(), String> {
        if &self.character != actor {
            return Err(format!(
                "only {} acts in this turn",
                c.character_name(actor)
            ));
        }
        let scene = c
            .scene
            .as_ref()
            .ok_or_else(|| "no scene is open".to_string())?;
        let sight = Sight::new(c, Viewer::Character(actor.clone()));
        let here = |id: &LoreId| {
            let at_scene = |id: &LoreId| {
                let location = LoreId::from(scene.location.clone());
                c.graph.ancestors(id).any(|a| a == location)
            };
            sight.access(id) >= Access::Outer && at_scene(id)
        };
        match &self.action {
            PlayerAction::Talk { dialogue: text } | PlayerAction::Emote { emote: text } => {
                let length = text.chars().count();
                if text.trim().is_empty() {
                    return Err("the text is empty".to_string());
                }
                if length > ACTION_TEXT_CAP {
                    return Err(format!(
                        "the text has {length} chars, the cap is {ACTION_TEXT_CAP}"
                    ));
                }
            }
            PlayerAction::Interact { with } => {
                if !matches!(with, LoreId::Character(_) | LoreId::Item(_)) {
                    return Err("interact needs a character or an item".to_string());
                }
                if with == &LoreId::from(actor.clone()) {
                    return Err("the character cannot interact with itself".to_string());
                }
                if !here(with) {
                    return Err(format!("{} is not here", unknown_or_name(c, &sight, with)));
                }
            }
            PlayerAction::Attack { target } => {
                let id = LoreId::from(target.clone());
                if target == actor {
                    return Err("the character cannot attack itself".to_string());
                }
                if !here(&id) {
                    return Err(format!("{} is not here", unknown_or_name(c, &sight, &id)));
                }
            }
            PlayerAction::Travel { to } => {
                let id = LoreId::from(to.clone());
                if sight.access(&id) == Access::Hidden {
                    return Err(unknown(&id));
                }
                if !c.graph.location_links.edge_exists(&scene.location, to) {
                    return Err(format!(
                        "no exit leads from {} to {}",
                        c.location_name(&scene.location),
                        c.location_name(to)
                    ));
                }
            }
            PlayerAction::Inspect { target } => {
                if sight.access(target) == Access::Hidden {
                    return Err(unknown(target));
                }
            }
            PlayerAction::Search => {}
        }
        Ok(())
    }

    /// The in-world time that the action takes. Travel takes the travel time of its link.
    pub fn duration(&self, c: &Campaign) -> TimeSpan {
        let minutes = |n: u64| TimeSpan::from_seconds(n * Unit::Minute.seconds());
        match &self.action {
            PlayerAction::Talk { .. } => minutes(1),
            PlayerAction::Emote { .. } => TimeSpan::from_seconds(10),
            PlayerAction::Interact { .. } => minutes(1),
            PlayerAction::Attack { .. } => TimeSpan::from_seconds(6),
            PlayerAction::Inspect { .. } => minutes(1),
            PlayerAction::Search => minutes(10),
            PlayerAction::Travel { to } => {
                let link = (c.scene.as_ref())
                    .and_then(|scene| c.graph.location_links.edge(&scene.location, to));
                link.map(|link| link.travel).unwrap_or_default()
            }
        }
    }
}

fn unknown_or_name(c: &Campaign, sight: &Sight, id: &LoreId) -> String {
    match sight.access(id) {
        Access::Hidden => format!("[{id}]"),
        _ => match c.lore.find(id) {
            Some(LoreRef::Character(ch)) => ch.name.as_str().to_string(),
            Some(entry) => entry.label().to_string(),
            None => format!("[{id}]"),
        },
    }
}
