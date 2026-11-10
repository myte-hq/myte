//! Play readiness: the hard goals that a campaign must meet before play mode starts.
//!
//! | Goal      | Done when                        | Blocked by |
//! |-----------|----------------------------------|------------|
//! | Clock     | the clock is seeded              | -          |
//! | Location  | the lorebook has a location      | -          |
//! | Character | the lorebook has a character     | -          |
//! | Party     | the party has a member           | Character  |
//! | Scene     | a scene is open                  | Location   |
//!
//! Play needs the clock, the party and the scene. Locations and characters are prerequisites.

use crate::Campaign;
use crate::campaign::lore::LoreKind;
use crate::document::{Document, Print};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goal {
    Clock,
    Location,
    Character,
    Party,
    Scene,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalState {
    /// Met, with a short fact about it, for example "3 locations".
    Done(String),
    /// Not met, and nothing blocks it.
    Open,
    /// Not met, and it waits for another goal.
    Blocked(Goal),
}

impl Goal {
    pub const ALL: [Goal; 5] = [
        Goal::Clock,
        Goal::Location,
        Goal::Character,
        Goal::Party,
        Goal::Scene,
    ];

    /// What the goal needs, as a noun phrase.
    pub fn need(self) -> &'static str {
        match self {
            Goal::Clock => "a seeded clock",
            Goal::Location => "a location",
            Goal::Character => "a character",
            Goal::Party => "a party member",
            Goal::Scene => "an open scene",
        }
    }

    /// The task that meets the goal, for the Lore Master.
    pub fn task(self) -> &'static str {
        match self {
            Goal::Clock => "Seed the clock with `set_clock`: the date and time when play starts.",
            Goal::Location => "Create a location: ask the Worldsmith.",
            Goal::Character => "Create a character: ask the Worldsmith.",
            Goal::Party => "Add a character to the party with `join_party`.",
            Goal::Scene => "Open a scene at a location with `set_scene`.",
        }
    }
}

/// The state of each [`Goal`] of a campaign, in [`Goal::ALL`] order.
#[derive(Debug, Clone)]
pub struct Readiness {
    pub goals: Vec<(Goal, GoalState)>,
}

impl Readiness {
    pub fn of(c: &Campaign) -> Self {
        let count = |kind: LoreKind| c.lore.iter().filter(|(id, _)| id.kind() == kind).count();
        let plural = |n: usize, one: &str, many: &str| match n {
            1 => format!("1 {one}"),
            n => format!("{n} {many}"),
        };
        let locations = count(LoreKind::Location);
        let characters = count(LoreKind::Character);
        let goals = Goal::ALL
            .into_iter()
            .map(|goal| {
                let state = match goal {
                    Goal::Clock if c.clock.is_some() => {
                        let clock = c.clock.as_ref().expect("checked by the guard");
                        GoalState::Done(format!("clock at {clock}"))
                    }
                    Goal::Location if locations > 0 => {
                        GoalState::Done(plural(locations, "location", "locations"))
                    }
                    Goal::Character if characters > 0 => {
                        GoalState::Done(plural(characters, "character", "characters"))
                    }
                    Goal::Party if c.party.iter().next().is_some() => {
                        let names: Vec<_> = c.members().map(|m| c.character_name(m)).collect();
                        GoalState::Done(format!("party of {}", names.join(", ")))
                    }
                    Goal::Scene if c.scene.is_some() => {
                        let scene = c.scene.as_ref().expect("checked by the guard");
                        GoalState::Done(format!(
                            "scene \"{}\" at {}",
                            scene.title,
                            c.location_name(&scene.location)
                        ))
                    }
                    Goal::Party if characters == 0 => GoalState::Blocked(Goal::Character),
                    Goal::Scene if locations == 0 => GoalState::Blocked(Goal::Location),
                    _ => GoalState::Open,
                };
                (goal, state)
            })
            .collect();
        Self { goals }
    }

    pub fn is_ready(&self) -> bool {
        self.goals
            .iter()
            .all(|(_, state)| matches!(state, GoalState::Done(_)))
    }

    /// Why play cannot start, for example "the campaign needs a party member and an open scene".
    /// `None` when play is ready.
    pub fn blocker(&self) -> Option<String> {
        let needs: Vec<_> = (self.goals.iter())
            .filter(|(_, state)| !matches!(state, GoalState::Done(_)))
            .map(|(goal, _)| goal.need())
            .collect();
        (!needs.is_empty()).then(|| format!("the campaign needs {}", needs.join(" and ")))
    }
}

impl Print for Readiness {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        let done = self
            .goals
            .iter()
            .filter(|(_, state)| matches!(state, GoalState::Done(_)))
            .count();
        doc.paragraph(match self.is_ready() {
            true => "Play is ready: all goals are done.".to_string(),
            false => format!("Play is not ready: {done} of {} goals are done.", self.goals.len()),
        });
        let group = |pick: fn(&GoalState) -> Option<String>| -> String {
            (self.goals.iter())
                .filter_map(|(goal, state)| pick(state).map(|text| (goal, text)))
                .map(|(goal, text)| match text.is_empty() {
                    true => format!("- {}", goal.task()),
                    false => format!("- {text}"),
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let done = group(|state| match state {
            GoalState::Done(fact) => Some(fact.clone()),
            _ => None,
        });
        let now = group(|state| matches!(state, GoalState::Open).then(String::new));
        let later: Vec<_> = (self.goals.iter())
            .filter_map(|(goal, state)| match state {
                GoalState::Blocked(by) => Some(format!("- {} Needs {} first.", goal.task(), by.need())),
                _ => None,
            })
            .collect();
        for (title, body) in [("Done", done), ("Now", now), ("Later", later.join("\n"))] {
            if !body.is_empty() {
                doc.paragraph(format!("**{title}**\n{body}"));
            }
        }
    }
}
