//! The scene view: the play context of an agent, as one viewer sees the campaign.
//!
//! The view prints only what the [`Sight`] of the viewer shows, in a fixed order. The story
//! and the logs come last, so they sit next to the chat:
//!
//! 1. Header: the heading, clock, scene, location, region, exits.
//! 2. You: the sheet of a character viewer.
//! 3. Party on-screen, then party off-screen.
//! 4. Others here, items here.
//! 5. Story so far, previous scene, this scene.
//! 6. Dungeon Master only, when [`SceneLens::dm`] is set: notebooks, hidden fields,
//!    hidden items and the entries that the viewer did not witness.
//!
//! Visible entries print their id, so that agents can name them in tool args.
//! Log entries print names only.

use std::fmt::Write;

use crate::Campaign;
use crate::campaign::clock::Clock;
use crate::campaign::graph::placement::Holder;
use crate::campaign::lore::{Character, Item, LoreId, LoreRef};
use crate::campaign::story::{Chapter, LogEntry, SceneRecord};
use crate::entry::Stored;
use crate::id::Id;
use crate::sight::{Access, Sight, Viewer, entry_fields, public_fields};
use crate::table::Table;

/// The number of witnessed entries of the previous scene that the view prints.
pub const TRAIL: usize = 5;

/// How to print a scene view.
#[derive(Debug, Clone, Default)]
pub struct SceneLens {
    pub viewer: Viewer,
    /// Print the Dungeon Master section.
    pub dm: bool,
    /// The seat label of each party member that a seat plays. Other members are companions.
    /// `None` when no table is known: the view prints no roles.
    pub seats: Option<Vec<(Id<Character>, String)>>,
    /// The first header line, for example "Alice (seat Ana) · next: World".
    pub heading: Option<String>,
}

impl SceneLens {
    fn seat(&self, id: &Id<Character>) -> Option<&str> {
        (self.seats.iter().flatten())
            .find(|(c, _)| c == id)
            .map(|(_, s)| s.as_str())
    }

    /// The role tag of a party member, for example " [player]". Empty with no table.
    fn role(&self, id: &Id<Character>) -> &'static str {
        match (&self.seats, self.seat(id)) {
            (None, _) => "",
            (Some(_), Some(_)) => " [player]",
            (Some(_), None) => " [companion]",
        }
    }
}

/// Render the scene view as markdown, with `##` section headers.
pub fn scene_view(c: &Campaign, lens: &SceneLens) -> String {
    let sight = Sight::new(c, lens.viewer.clone());
    let mut out = String::new();
    let view = View {
        c,
        lens,
        sight: &sight,
    };
    view.header(&mut out);
    view.party(&mut out);
    view.others(&mut out);
    view.items(&mut out);
    view.story(&mut out);
    view.previous(&mut out);
    view.current(&mut out);
    if lens.dm {
        view.dm(&mut out);
    }
    out
}

struct View<'a> {
    c: &'a Campaign,
    lens: &'a SceneLens,
    sight: &'a Sight,
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

impl View<'_> {
    fn me(&self) -> Option<&Id<Character>> {
        match &self.lens.viewer {
            Viewer::Character(me) => Some(me),
            Viewer::Omniscient => None,
        }
    }

    fn header(&self, out: &mut String) {
        let c = self.c;
        let heading = self.lens.heading.as_deref().unwrap_or("Scene");
        let _ = writeln!(out, "## {heading}\n");
        let time = match &c.clock {
            Some(clock) => clock.to_string(),
            None => "unset".to_string(),
        };
        let _ = writeln!(out, "**Time**: {time}  ");
        let Some(scene) = &c.scene else {
            let _ = writeln!(out, "**Scene**: none. No scene is open.\n");
            return;
        };
        let _ = writeln!(out, "**Scene**: {}  ", scene.title);
        let here = LoreId::from(scene.location.clone());
        let region = c.graph.location_map.parent(&scene.location);
        let region = match region {
            Some((region, _)) => format!(" — {}", self.label(&region.clone().into())),
            None => String::new(),
        };
        let _ = writeln!(out, "**Location**: {}{region}  ", self.label(&here));
        let exits: Vec<String> = (c.graph.location_links.neighbors(&scene.location))
            .map(|(exit, link)| {
                format!(
                    "{} ({}, {})",
                    self.label(&exit.clone().into()),
                    first_line(link.distance.as_str()),
                    link.travel
                )
            })
            .collect();
        let exits = match exits.is_empty() {
            true => "none".to_string(),
            false => exits.join(" · "),
        };
        let _ = writeln!(out, "**Exits**: {exits}\n");
        for (field, text) in self.sight.fields(c, &here).unwrap_or_default() {
            if field != "name" {
                let _ = writeln!(out, "*{field}*: {text}  ");
            }
        }
        if let Some((region, _)) = c.graph.location_map.parent(&scene.location) {
            let region = LoreId::from(region.clone());
            for (field, text) in self.sight.fields(c, &region).unwrap_or_default() {
                if field != "name" {
                    let _ = writeln!(out, "*region {field}*: {text}  ");
                }
            }
        }
        out.push('\n');
    }

    /// The name of an entry with its id, for example `Falk [character Ab3xYz]`.
    fn label(&self, id: &LoreId) -> String {
        match self.c.lore.find(id) {
            Some(entry) if self.sight.access(id) > Access::Hidden => {
                format!("{} [{id}]", crate::text::Label::label(&entry))
            }
            _ => "someone".to_string(),
        }
    }

    /// The name of a character in a log entry, or "someone" when the viewer does not know it.
    fn actor_name(&self, id: &Id<Character>) -> String {
        match Character::find(id, self.c) {
            Some(ch) if self.sight.is_omniscient() || self.known(id) => ch.name.as_str().to_string(),
            Some(_) => "someone".to_string(),
            None => "someone gone".to_string(),
        }
    }

    /// A character viewer knows the names of the characters it witnessed in the logs,
    /// and of those it sees.
    fn known(&self, id: &Id<Character>) -> bool {
        let lore = LoreId::from(id.clone());
        self.sight.access(&lore) > Access::Hidden
            || self
                .c
                .chronicle()
                .any(|e| self.sight.witnessed(e) && e.actor.as_ref() == Some(id))
    }

    fn party(&self, out: &mut String) {
        let c = self.c;
        if let Some(me) = self.me() {
            let _ = writeln!(out, "## You\n");
            self.sheet(out, me);
        }
        let on: Vec<_> = (c.members())
            .filter(|m| Some(*m) != self.me() && c.on_screen(m))
            .collect();
        let off: Vec<_> = (c.members())
            .filter(|m| Some(*m) != self.me() && !c.on_screen(m))
            .collect();
        if c.party.iter().next().is_none() {
            let _ = writeln!(out, "## Party\n\nThe party has no members.\n");
            return;
        }
        if !on.is_empty() {
            let _ = writeln!(out, "## Party · on-screen\n");
            for member in on {
                self.sheet(out, member);
            }
        }
        if !off.is_empty() {
            let _ = writeln!(out, "## Party · off-screen\n");
            for member in off {
                let place = match c.graph.character_placement.parent(member) {
                    Some((location, _)) => format!("at {}", c.location_name(location)),
                    None => "location unknown".to_string(),
                };
                let seat = match self.lens.seat(member) {
                    Some(seat) => format!(" (seat {seat} skips turns)"),
                    None => String::new(),
                };
                let _ = writeln!(
                    out,
                    "- {}{} — {place}{seat}",
                    self.label(&member.clone().into()),
                    self.lens.role(member)
                );
            }
            out.push('\n');
        }
    }

    /// The full sheet of a party member.
    fn sheet(&self, out: &mut String, id: &Id<Character>) {
        let c = self.c;
        let lore = LoreId::from(id.clone());
        let seat = match self.lens.seat(id) {
            Some(seat) => format!(" · seat {seat}"),
            None => String::new(),
        };
        let _ = writeln!(out, "### {}{}{seat}\n", self.label(&lore), self.lens.role(id));
        for (field, text) in self.sight.fields(c, &lore).unwrap_or_default() {
            if field != "name" {
                let _ = writeln!(out, "*{field}*: {text}  ");
            }
        }
        let meta: Vec<String> = (c.meta.list_fields(&lore))
            .map(|(k, v)| format!("{k} {v}"))
            .collect();
        if !meta.is_empty() {
            let _ = writeln!(out, "*meta*: {}  ", meta.join(" · "));
        }
        let held = self.held(id);
        if !held.is_empty() {
            let _ = writeln!(out, "*holds*:");
            for (item, position) in held {
                let fields: Vec<String> = (self.sight.fields(c, &item).unwrap_or_default())
                    .into_iter()
                    .filter(|(f, _)| *f != "name")
                    .map(|(f, t)| format!("{f}: {t}"))
                    .collect();
                let mut line = format!("- {}{position}", self.label(&item));
                if !fields.is_empty() {
                    line.push_str(&format!(". {}", fields.join(". ")));
                }
                let _ = writeln!(out, "{line}");
            }
        }
        out.push('\n');
    }

    /// The items that a character holds, with their position text.
    fn held(&self, id: &Id<Character>) -> Vec<(LoreId, String)> {
        (self.c.graph.item_placement.children(&Holder::Character(id.clone())))
            .map(|(item, placement)| {
                let position = match &placement.position {
                    Some(position) => format!(" ({position})"),
                    None => String::new(),
                };
                (LoreId::from(item.clone()), position)
            })
            .collect()
    }

    fn others_here(&self) -> Vec<Id<Character>> {
        (self.c.characters_here().into_iter())
            .filter(|ch| !self.c.in_party(ch) && Some(ch) != self.me())
            .collect()
    }

    fn others(&self, out: &mut String) {
        let c = self.c;
        let others = self.others_here();
        if others.is_empty() {
            return;
        }
        let _ = writeln!(out, "## Others here\n");
        for id in others {
            let lore = LoreId::from(id.clone());
            let position = match c.graph.character_placement.parent(&id) {
                Some((_, placement)) => match &placement.position {
                    Some(position) => format!(" — {position}"),
                    None => String::new(),
                },
                None => String::new(),
            };
            let _ = writeln!(out, "### {}{position}\n", self.label(&lore));
            for (field, text) in self.sight.fields(c, &lore).unwrap_or_default() {
                if field != "name" && self.outer(&lore, field) {
                    let _ = writeln!(out, "*{field}*: {text}  ");
                }
            }
            let held: Vec<String> = (self.held(&id).into_iter())
                .filter(|(item, _)| self.visible_item(item))
                .map(|(item, position)| format!("{}{position}", self.label(&item)))
                .collect();
            if !held.is_empty() {
                let _ = writeln!(out, "*holds*: {}  ", held.join(" · "));
            }
            if let Some(combat) = c.scene.as_ref().and_then(|s| s.combat.as_ref())
                && let Some((side_id, side)) = combat.side_of(&id)
            {
                let _ = writeln!(out, "*combat side*: {} [side {side_id}]  ", side.name);
            }
            out.push('\n');
        }
    }

    /// True when `field` belongs to the public part of an entry.
    fn outer(&self, id: &LoreId, field: &str) -> bool {
        public_fields(id).contains(&field)
    }

    fn visible_item(&self, id: &LoreId) -> bool {
        matches!(self.c.lore.find(id), Some(LoreRef::Item(item)) if item.visual.is_some())
    }

    fn items_here(&self) -> Vec<(Id<Item>, String)> {
        let Some(scene) = &self.c.scene else {
            return Vec::new();
        };
        (self.c.graph.item_placement.children(&Holder::Location(scene.location.clone())))
            .map(|(item, placement)| {
                let position = match &placement.position {
                    Some(position) => format!(" — {position}"),
                    None => String::new(),
                };
                (item.clone(), position)
            })
            .collect()
    }

    fn items(&self, out: &mut String) {
        let items: Vec<_> = (self.items_here().into_iter())
            .filter(|(item, _)| self.visible_item(&item.clone().into()))
            .collect();
        if items.is_empty() {
            return;
        }
        let _ = writeln!(out, "## Items here\n");
        for (item, position) in items {
            let lore = LoreId::from(item);
            let visual = match self.c.lore.find(&lore) {
                Some(LoreRef::Item(item)) => item
                    .visual
                    .as_ref()
                    .map(|v| format!(". {v}"))
                    .unwrap_or_default(),
                _ => String::new(),
            };
            let _ = writeln!(out, "- {}{position}{visual}", self.label(&lore));
        }
        out.push('\n');
    }

    /// The chapters of the story: each span of closed scenes, with the chapter that opens it.
    /// Scenes before the first chapter form a span with no chapter.
    fn chapters(&self) -> Vec<(Option<&Chapter>, Vec<&SceneRecord>)> {
        let mut spans: Vec<(Option<&Chapter>, Vec<&SceneRecord>)> = Vec::new();
        for (_, record) in self.c.story.iter() {
            match (&record.opens, spans.last_mut()) {
                (Some(chapter), _) => spans.push((Some(chapter), vec![record])),
                (None, Some((_, scenes))) => scenes.push(record),
                (None, None) => spans.push((None, vec![record])),
            }
        }
        if let Some(scene) = &self.c.scene
            && let Some(chapter) = &scene.opens
        {
            spans.push((Some(chapter), Vec::new()));
        }
        spans
    }

    fn story(&self, out: &mut String) {
        let spans = self.chapters();
        if spans.is_empty() {
            return;
        }
        let last = self.c.story.iter().next_back().map(|(_, r)| r);
        let _ = writeln!(out, "## Story so far\n");
        let count = spans.len();
        let mut number = 0;
        for (index, (chapter, scenes)) in spans.into_iter().enumerate() {
            let open = index + 1 == count;
            let title = match chapter {
                Some(chapter) => {
                    number += 1;
                    let state = if open { " (open)" } else { "" };
                    format!("Chapter {number} · {}{state}", chapter.title)
                }
                None => "Before the first chapter".to_string(),
            };
            let _ = writeln!(out, "**{title}**  ");
            let summary = chapter.and_then(|ch| ch.summary.as_ref());
            match (open, summary) {
                (false, Some(summary)) => {
                    let _ = writeln!(out, "{summary}\n");
                }
                _ => {
                    for scene in scenes {
                        if !last.is_some_and(|last| std::ptr::eq(last, scene)) {
                            let _ = writeln!(out, "- {} — {}", scene.title, scene.summary);
                        }
                    }
                    out.push('\n');
                }
            }
        }
    }

    fn previous(&self, out: &mut String) {
        let Some((_, record)) = self.c.story.iter().next_back() else {
            return;
        };
        let _ = writeln!(out, "## Previous scene · {}\n", record.title);
        let _ = writeln!(out, "{}\n", record.summary);
        let seen: Vec<_> = self.witnessed(&record.log).collect();
        let trail = &seen[seen.len().saturating_sub(TRAIL)..];
        self.entries(out, trail.iter().copied());
    }

    fn current(&self, out: &mut String) {
        let Some(scene) = &self.c.scene else {
            return;
        };
        let _ = writeln!(out, "## This scene · {}\n", scene.title);
        let seen: Vec<_> = self.witnessed(&scene.log).collect();
        if seen.is_empty() {
            let _ = writeln!(out, "Nothing happened yet.\n");
            return;
        }
        self.entries(out, seen.into_iter());
    }

    fn witnessed<'l>(&self, log: &'l Table<LogEntry>) -> impl Iterator<Item = &'l LogEntry> {
        let sight = self.sight.clone();
        log.iter()
            .map(|(_, e)| e)
            .filter(move |e| sight.witnessed(e))
    }

    fn entries<'l>(&self, out: &mut String, entries: impl Iterator<Item = &'l LogEntry>) {
        let mut date: Option<Clock> = None;
        let mut any = false;
        for entry in entries {
            any = true;
            let same_day = date.as_ref().is_some_and(|d| {
                (d.year, d.month, d.day) == (entry.at.year, entry.at.month, entry.at.day)
            });
            let time = match same_day {
                true => format!("{:02}:{:02}", entry.at.hour, entry.at.minute),
                false => format!(
                    "{}-{:02}-{:02} {:02}:{:02}",
                    entry.at.year, entry.at.month, entry.at.day, entry.at.hour, entry.at.minute
                ),
            };
            date = Some(entry.at.clone());
            let who = match &entry.actor {
                Some(actor) => self.actor_name(actor),
                None => "World".to_string(),
            };
            let action = match &entry.action {
                Some(action) => format!(" — {}", first_line(action.as_str())),
                None => String::new(),
            };
            let _ = writeln!(out, "- {time} {who}{action}\n  → {}", entry.outcome);
        }
        if any {
            out.push('\n');
        }
    }

    fn dm(&self, out: &mut String) {
        let c = self.c;
        let _ = writeln!(out, "## Dungeon Master only\n");
        let _ = writeln!(
            out,
            "The players never see this section. Do not reveal it in narration.\n"
        );
        if let Some(scene) = &c.scene {
            let notebook = scene.notebook.as_ref().map(|n| n.as_str()).unwrap_or("empty");
            let _ = writeln!(out, "**Notebook**: {notebook}\n");
        }
        if let Some((_, record)) = c.story.iter().next_back()
            && let Some(notebook) = &record.notebook
        {
            let _ = writeln!(out, "**Notebook of the previous scene**: {notebook}\n");
        }

        let omni = Sight::omniscient();
        for id in self.others_here() {
            let lore = LoreId::from(id.clone());
            let hidden: Vec<String> = (c.lore.find(&lore).map(|e| entry_fields(&e)))
                .unwrap_or_default()
                .into_iter()
                .filter(|(field, _)| !self.outer(&lore, field))
                .map(|(field, text)| format!("*{field}*: {text}  "))
                .collect();
            let meta: Vec<String> = (c.meta.list_fields(&lore))
                .map(|(k, v)| format!("{k} {v}"))
                .collect();
            if hidden.is_empty() && meta.is_empty() {
                continue;
            }
            let _ = writeln!(out, "### {}\n", self.dm_label(&omni, &lore));
            for line in hidden {
                let _ = writeln!(out, "{line}");
            }
            if !meta.is_empty() {
                let _ = writeln!(out, "*meta*: {}  ", meta.join(" · "));
            }
            let secret: Vec<String> = (self.held(&id).into_iter())
                .filter(|(item, _)| !self.visible_item(item))
                .map(|(item, position)| format!("{}{position}", self.dm_label(&omni, &item)))
                .collect();
            if !secret.is_empty() {
                let _ = writeln!(out, "*holds, invisible*: {}  ", secret.join(" · "));
            }
            out.push('\n');
        }

        let mut items: Vec<LoreId> = Vec::new();
        for (item, _) in self.items_here() {
            items.push(item.into());
        }
        for id in self.others_here() {
            items.extend(self.held(&id).into_iter().map(|(item, _)| item));
        }
        let details: Vec<String> = items
            .iter()
            .filter_map(|item| {
                let fields: Vec<String> = (c.lore.find(item).map(|e| entry_fields(&e)))
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|(field, _)| !["name", "visual"].contains(field))
                    .map(|(field, text)| format!("{field}: {text}"))
                    .collect();
                let meta: Vec<String> = (c.meta.list_fields(item))
                    .map(|(k, v)| format!("{k} {v}"))
                    .collect();
                let invisible = if self.visible_item(item) { "" } else { " (invisible)" };
                (!fields.is_empty() || !meta.is_empty() || !invisible.is_empty()).then(|| {
                    let mut line = format!("- {}{invisible}", self.dm_label(&omni, item));
                    if !fields.is_empty() {
                        line.push_str(&format!(". {}", fields.join(". ")));
                    }
                    if !meta.is_empty() {
                        line.push_str(&format!(". meta: {}", meta.join(" · ")));
                    }
                    line
                })
            })
            .collect();
        if !details.is_empty() {
            let _ = writeln!(out, "**Item details**:\n{}\n", details.join("\n"));
        }

        if !self.sight.is_omniscient()
            && let Some(scene) = &c.scene
        {
            let unseen: Vec<_> = (scene.log.iter())
                .map(|(_, e)| e)
                .filter(|e| !self.sight.witnessed(e))
                .collect();
            if !unseen.is_empty() {
                let _ = writeln!(out, "**Not witnessed by the active character**:\n");
                let lens = SceneLens {
                    viewer: Viewer::Omniscient,
                    ..SceneLens::default()
                };
                let view = View {
                    c,
                    lens: &lens,
                    sight: &omni,
                };
                view.entries(out, unseen.into_iter());
            }
        }
    }

    fn dm_label(&self, omni: &Sight, id: &LoreId) -> String {
        View {
            c: self.c,
            lens: self.lens,
            sight: omni,
        }
        .label(id)
    }
}
