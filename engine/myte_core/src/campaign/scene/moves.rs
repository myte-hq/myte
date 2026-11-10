//! Party moves: place party members, and move the scene with them.
//!
//! A move of the whole scene advances the clock by the travel time of the fastest route
//! over location links. A split moves a subset and leaves the clock alone, since the rest
//! of the party does not wait.

use std::collections::{BinaryHeap, HashMap};

use crate::Campaign;
use crate::campaign::clock::TimeSpan;
use crate::campaign::graph::placement::Placement;
use crate::campaign::lore::{Character, Location};
use crate::campaign::scene::{PlayError, require, require_scene};
use crate::command::{Register, command};
use crate::icons;
use crate::id::Id;

/// Party move commands.
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(MoveParty);
    reg.register(SplitParty);
}

/// The fastest route from `from` to `to` over location links, with its total travel time.
/// The route lists the locations after `from`. `None` when no route exists.
pub fn fastest_route(
    c: &Campaign,
    from: &Id<Location>,
    to: &Id<Location>,
) -> Option<(TimeSpan, Vec<Id<Location>>)> {
    #[derive(PartialEq, Eq)]
    struct Step(u64, Id<Location>);
    impl Ord for Step {
        fn cmp(&self, other: &Self) -> std::cmp::Ordering {
            other.0.cmp(&self.0)
        }
    }
    impl PartialOrd for Step {
        fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(other))
        }
    }

    let mut best: HashMap<Id<Location>, (u64, Option<Id<Location>>)> = HashMap::new();
    let mut queue = BinaryHeap::new();
    best.insert(from.clone(), (0, None));
    queue.push(Step(0, from.clone()));
    while let Some(Step(seconds, here)) = queue.pop() {
        if &here == to {
            let mut route = Vec::new();
            let mut cursor = here;
            while &cursor != from {
                let previous = best[&cursor].1.clone();
                route.push(cursor);
                cursor = previous.expect("each reached location but the start has a previous one");
            }
            route.reverse();
            return Some((TimeSpan::from_seconds(seconds), route));
        }
        if best.get(&here).is_some_and(|(known, _)| *known < seconds) {
            continue;
        }
        for (next, link) in c.graph.location_links.neighbors(&here) {
            let total = seconds.saturating_add(link.travel.seconds());
            if best.get(next).is_none_or(|(known, _)| total < *known) {
                best.insert(next.clone(), (total, Some(here.clone())));
                queue.push(Step(total, next.clone()));
            }
        }
    }
    None
}

fn require_members(c: &Campaign, members: &[Id<Character>]) -> Result<(), PlayError> {
    for member in members {
        if !c.in_party(member) {
            return Err(PlayError::rejected(format!(
                "{} is not in the party.",
                c.character_name(member)
            )));
        }
    }
    Ok(())
}

fn place(c: &mut Campaign, members: &[Id<Character>], location: &Id<Location>) {
    for member in members {
        (c.graph.character_placement).add(location.clone(), member.clone(), Placement::default());
    }
}

command! {
    /// Command: move party members and the scene to a location.
    pub struct MoveParty,
    args = {
        /// The destination. It becomes the scene location.
        location: Id<Location>,
        /// The members that go. Omit it to move all on-screen members.
        members: Option<Vec<Id<Character>>>,
        /// The travel time, for example `2h 30m`. Omit it to use the fastest route over location
        /// links. Required when no route exists. Give it when the trip takes longer or shorter
        /// than the links say.
        travel: Option<TimeSpan>,
    },
    description = "Move party members and the scene to a location. Advances the clock by the travel time \
                   of the fastest route over location links, when the clock is set. Do not also advance the clock for the trip.",
    icon = [icons::party(), icons::travel(), icons::location()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl MoveParty {
    fn summarize(&self, args: &MovePartyArgs, c: &Campaign) -> String {
        format!("Move the party to {}", c.location_name(&args.location))
    }

    fn apply(&self, args: MovePartyArgs, c: &mut Campaign) -> Result<String, PlayError> {
        require(c, args.location.clone())?;
        let from = require_scene(c)?.location.clone();
        let members = match args.members {
            Some(members) => members,
            None => c.members().filter(|m| c.on_screen(m)).cloned().collect(),
        };
        require_members(c, &members)?;
        if members.is_empty() {
            return Err(PlayError::rejected(
                "No member goes: no member is on-screen. Name the members in `members`.",
            ));
        }
        let (travel, route) = match (args.travel, fastest_route(c, &from, &args.location)) {
            (Some(travel), _) => (travel, None),
            (None, Some((travel, route))) => (travel, Some(route)),
            (None, None) => {
                return Err(PlayError::rejected(format!(
                    "No route of location links leads from {} to {}. Give the travel time in `travel`.",
                    c.location_name(&from),
                    c.location_name(&args.location)
                )));
            }
        };

        let clock = match c.clock.clone() {
            Some(mut clock) => {
                clock
                    .advance(travel)
                    .map_err(|error| PlayError::rejected(error.to_string()))?;
                Some(clock)
            }
            None => None,
        };
        let mut path = vec![c.location_name(&from)];
        if let Some(route) = &route {
            path.extend(route.iter().map(|l| c.location_name(l)));
        } else {
            path.push(c.location_name(&args.location));
        }
        place(c, &members, &args.location);
        c.scene.as_mut().expect("checked above").location = args.location;
        c.clock = clock;

        let names: Vec<_> = members.iter().map(|m| c.character_name(m)).collect();
        let time = match &c.clock {
            Some(clock) => format!(
                "The clock advanced by {travel} ({}). It is now {clock}.",
                path.join(" → ")
            ),
            None => format!(
                "The trip takes {travel} ({}), but the clock is unset, so no time passed.",
                path.join(" → ")
            ),
        };
        Ok(format!(
            "{} moved. The scene is at {} now. {time}",
            names.join(", "),
            path.last().expect("path holds the start"),
        ))
    }
}

command! {
    /// Command: move some party members away from the scene.
    pub struct SplitParty,
    args = {
        /// The members that go.
        members: Vec<Id<Character>>,
        /// Where they go.
        location: Id<Location>,
    },
    description = "Place some party members at another location. The scene stays, and the clock does not change. \
                   Members away from the scene location are off-screen and skip their turns.",
    icon = [icons::party(), icons::unlink(), icons::location()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl SplitParty {
    fn summarize(&self, args: &SplitPartyArgs, c: &Campaign) -> String {
        let names: Vec<_> = args.members.iter().map(|m| c.character_name(m)).collect();
        format!(
            "Send {} to {}",
            names.join(", "),
            c.location_name(&args.location)
        )
    }

    fn apply(&self, args: SplitPartyArgs, c: &mut Campaign) -> Result<String, PlayError> {
        require(c, args.location.clone())?;
        require_scene(c)?;
        require_members(c, &args.members)?;
        if args.members.is_empty() {
            return Err(PlayError::rejected("Name the members that go in `members`."));
        }
        place(c, &args.members, &args.location);
        Ok(format!(
            "The members are at {} now.",
            c.location_name(&args.location)
        ))
    }
}
