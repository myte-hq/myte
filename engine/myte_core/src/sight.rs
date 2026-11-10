//! What a viewer sees of the campaign: the fixed field rule of v1.
//!
//! A [`Viewer`] is omniscient, or it is a character. A character sees only its *scene set*,
//! and each entry of the set at one [`Access`] level:
//!
//! | Entry                                    | Access  | Fields                                    |
//! |------------------------------------------|---------|-------------------------------------------|
//! | self, party members, items they hold     | `Full`  | all fields and metadata                   |
//! | other characters at the scene location   | `Outer` | name, voice, visual                       |
//! | visible items here or held by others here| `Outer` | name, visual                              |
//! | the scene location and its region        | `Outer` | name, visual, social                      |
//! | exits, locations of off-screen members   | `Named` | name                                      |
//! | everything else                          | `Hidden`| nothing                                   |
//!
//! An item with no visual is invisible: it is `Hidden`, unless the viewer or a party member
//! holds it. A viewer sees only the log entries that it witnessed.
//!
//! The view builder, the lookup commands and the action validation all ask a [`Sight`],
//! so a later rule (depth, reveal marks) replaces this module and keeps its callers.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::Campaign;
use crate::campaign::graph::placement::Holder;
use crate::campaign::lore::{Character, LoreId, LoreRef};
use crate::campaign::story::LogEntry;
use crate::id::Id;
use crate::text::{Label, Mentions};

/// Who looks at the campaign.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Viewer {
    #[default]
    Omniscient,
    Character(Id<Character>),
}

/// How much of an entry a viewer sees. See the [module docs](self).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    Hidden,
    Named,
    Outer,
    Full,
}

/// The access of one viewer to every entry of the campaign.
#[derive(Debug, Clone)]
pub struct Sight {
    viewer: Viewer,
    /// Only for a character viewer. A missing entry is `Hidden`.
    set: HashMap<LoreId, Access>,
}

impl Sight {
    pub fn new(c: &Campaign, viewer: Viewer) -> Self {
        let set = match &viewer {
            Viewer::Omniscient => HashMap::new(),
            Viewer::Character(me) => scene_set(c, me),
        };
        Self { viewer, set }
    }

    pub fn omniscient() -> Self {
        Self {
            viewer: Viewer::Omniscient,
            set: HashMap::new(),
        }
    }

    pub fn viewer(&self) -> &Viewer {
        &self.viewer
    }

    pub fn is_omniscient(&self) -> bool {
        self.viewer == Viewer::Omniscient
    }

    pub fn access(&self, id: &LoreId) -> Access {
        match self.viewer {
            Viewer::Omniscient => Access::Full,
            Viewer::Character(_) => self.set.get(id).copied().unwrap_or(Access::Hidden),
        }
    }

    /// True when the viewer sees `field` of entry `id`.
    pub fn shows(&self, id: &LoreId, field: &str) -> bool {
        let access = self.access(id);
        match access {
            Access::Full => true,
            Access::Hidden => false,
            Access::Named => field == "name",
            Access::Outer => public_fields(id).contains(&field),
        }
    }

    /// The fields of entry `id` that the viewer sees, labeled, with empty fields left out.
    /// `None` when the entry is missing or hidden.
    pub fn fields<'c>(&self, c: &'c Campaign, id: &LoreId) -> Option<Vec<(&'static str, Cow<'c, str>)>> {
        let entry = c.lore.find(id)?;
        if self.access(id) == Access::Hidden {
            return None;
        }
        Some(
            entry_fields(&entry)
                .into_iter()
                .filter(|(name, _)| self.shows(id, name))
                .collect(),
        )
    }

    /// True when the visible fields of `id`, its id or (with full access) its metadata mention `needle`.
    pub fn mentions(&self, c: &Campaign, id: &LoreId, needle: &str) -> bool {
        let Some(fields) = self.fields(c, id) else {
            return false;
        };
        id.mentions(needle)
            || fields.iter().any(|(_, text)| text.mentions(needle))
            || (self.access(id) == Access::Full
                && c.meta.list_fields(id).any(|(_, value)| value.mentions(needle)))
    }

    /// True when the viewer witnessed the log entry.
    pub fn witnessed(&self, entry: &LogEntry) -> bool {
        match &self.viewer {
            Viewer::Omniscient => true,
            Viewer::Character(me) => entry.witnessed_by(me),
        }
    }
}

/// The fields that `Outer` access shows: the public part of an entry.
pub fn public_fields(id: &LoreId) -> &'static [&'static str] {
    match id {
        LoreId::Region(_) => &["name", "visual", "social"],
        LoreId::Location(_) => &["name", "visual", "social"],
        LoreId::Character(_) => &["name", "voice", "visual"],
        LoreId::Item(_) => &["name", "visual"],
    }
}

/// All non-empty fields of an entry, by field name, in declaration order.
pub fn entry_fields<'c>(entry: &LoreRef<'c>) -> Vec<(&'static str, Cow<'c, str>)> {
    fn opt<'c, T: Label>(name: &'static str, field: &'c Option<T>) -> Option<(&'static str, Cow<'c, str>)> {
        field.as_ref().map(|f| (name, f.label()))
    }
    let fields = match entry {
        LoreRef::Region(r) => vec![
            Some(("name", r.name.label())),
            opt("visual", &r.visual),
            opt("social", &r.social),
        ],
        LoreRef::Location(l) => vec![
            Some(("name", l.name.label())),
            opt("visual", &l.visual),
            opt("social", &l.social),
        ],
        LoreRef::Character(ch) => vec![
            Some(("name", ch.name.label())),
            opt("voice", &ch.voice),
            opt("visual", &ch.visual),
            opt("personality", &ch.personality),
            opt("background", &ch.background),
        ],
        LoreRef::Item(i) => vec![
            Some(("name", i.name.label())),
            (i.use_cases.iter().next().is_some()).then(|| ("use_cases", i.use_cases.label())),
            opt("visual", &i.visual),
            opt("physical", &i.physical),
        ],
    };
    fields
        .into_iter()
        .flatten()
        .filter(|(_, text)| !text.trim().is_empty())
        .collect()
}

/// True when an item has a visual, so a character viewer can see it.
fn visible_item(c: &Campaign, id: &LoreId) -> bool {
    matches!(c.lore.find(id), Some(LoreRef::Item(item)) if item.visual.is_some())
}

fn scene_set(c: &Campaign, me: &Id<Character>) -> HashMap<LoreId, Access> {
    let mut set = HashMap::new();
    let grant = |set: &mut HashMap<LoreId, Access>, id: LoreId, access: Access| {
        let level = set.entry(id).or_insert(Access::Hidden);
        *level = (*level).max(access);
    };
    let held = |holder: &Id<Character>| -> Vec<LoreId> {
        (c.graph.item_placement.children(&Holder::Character(holder.clone())))
            .map(|(item, _)| LoreId::from(item.clone()))
            .collect()
    };

    let mut own = vec![me.clone()];
    own.extend(c.members().filter(|m| *m != me).cloned());
    for character in &own {
        grant(&mut set, character.clone().into(), Access::Full);
        for item in held(character) {
            grant(&mut set, item, Access::Full);
        }
        let placed = c.graph.character_placement.parent(character);
        if let Some((location, _)) = placed {
            grant(&mut set, location.clone().into(), Access::Named);
        }
    }

    if let Some(scene) = &c.scene {
        let here = &scene.location;
        grant(&mut set, here.clone().into(), Access::Outer);
        if let Some((region, _)) = c.graph.location_map.parent(here) {
            grant(&mut set, region.clone().into(), Access::Outer);
        }
        for (exit, _) in c.graph.location_links.neighbors(here) {
            grant(&mut set, exit.clone().into(), Access::Named);
        }
        for character in c.characters_here() {
            grant(&mut set, character.clone().into(), Access::Outer);
            for item in held(&character) {
                if visible_item(c, &item) {
                    grant(&mut set, item, Access::Outer);
                }
            }
        }
        for (item, _) in c.graph.item_placement.children(&Holder::Location(here.clone())) {
            let item = LoreId::from(item.clone());
            if visible_item(c, &item) {
                grant(&mut set, item, Access::Outer);
            }
        }
    }
    set
}
