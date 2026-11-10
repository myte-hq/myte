//! Combat in the open scene: the characters of a fight, grouped into sides.
//!
//! Two sides are hostile unless they have a truce. Each character is on at most one side.
//! Combat does not change the turn order in v1.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Campaign;
use crate::campaign::lore::Character;
use crate::campaign::scene::{PlayError, check, require_character, require_scene};
use crate::command::{Register, command};
use crate::field::LineField;
use crate::icons;
use crate::id::Id;
use crate::table::Table;
use crate::validate::Issues;

/// Combat commands.
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(StartCombat);
    reg.register(JoinSide);
    reg.register(Truce);
    reg.register(EndCombat);
}

/// A fight in the open scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct Combat {
    pub sides: Table<Side>,
    /// Pairs of sides that do not fight each other.
    pub truces: Vec<(Id<Side>, Id<Side>)>,
}

/// One side of a fight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct Side {
    pub name: LineField,
    pub members: Vec<Id<Character>>,
}

impl Combat {
    /// The side of `character`, if it fights.
    pub fn side_of(&self, character: &Id<Character>) -> Option<(&Id<Side>, &Side)> {
        self.sides
            .iter()
            .find(|(_, side)| side.members.contains(character))
    }

    /// True when sides `a` and `b` have a truce.
    pub fn at_peace(&self, a: &Id<Side>, b: &Id<Side>) -> bool {
        self.truces
            .iter()
            .any(|(x, y)| (x == a && y == b) || (x == b && y == a))
    }
}

/// A side in the args of [`StartCombat`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export_to = "core/commands/")]
pub struct SideArgs {
    /// The side name; hard cap at 80 characters. For example "Harbor watch".
    pub name: LineField,
    /// The characters on this side.
    pub members: Vec<Id<Character>>,
}

fn require_combat(c: &Campaign) -> Result<&Combat, PlayError> {
    require_scene(c)?
        .combat
        .as_ref()
        .ok_or_else(|| PlayError::rejected("No combat runs. Start one with start_combat."))
}

fn combat_mut(c: &mut Campaign) -> &mut Combat {
    let scene = c.scene.as_mut().expect("checked by require_combat");
    scene.combat.as_mut().expect("checked by require_combat")
}

command! {
    /// Command: start a fight in the open scene.
    pub struct StartCombat,
    args = {
        /// Two or more sides. Each character is on at most one side.
        sides: Vec<SideArgs>,
    },
    description = "Start combat in the open scene with two or more sides. Sides are hostile unless they make a truce.",
    icon = [icons::combat(), icons::start()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl StartCombat {
    fn summarize(&self, args: &StartCombatArgs, _: &Campaign) -> String {
        let names: Vec<_> = args.sides.iter().map(|s| s.name.as_str()).collect();
        format!("Start combat: {}", names.join(" vs "))
    }

    fn apply(&self, args: StartCombatArgs, c: &mut Campaign) -> Result<String, PlayError> {
        let mut issues = Issues::new();
        if args.sides.len() < 2 {
            issues.add("sides", "needs two or more sides");
        }
        let mut seen = Vec::new();
        for side in &args.sides {
            issues.field("name", &side.name);
            if side.name.as_str().trim().is_empty() {
                issues.add("name", "must not be empty");
            }
            for member in &side.members {
                if seen.contains(&member) {
                    issues.add("members", format!("character {member} is on two sides"));
                }
                seen.push(member);
            }
        }
        check(issues)?;
        if require_scene(c)?.combat.is_some() {
            return Err(PlayError::rejected("Combat runs already."));
        }
        for member in seen {
            require_character(c, member)?;
        }
        let sides = Table::from_values(args.sides.into_iter().map(|side| Side {
            name: side.name,
            members: side.members,
        }));
        let mut report = String::from("Combat started. Sides:");
        for (id, side) in sides.iter() {
            report.push_str(&format!("\n- {} (side {id})", side.name));
        }
        c.scene.as_mut().expect("checked above").combat = Some(Combat {
            sides,
            truces: Vec::new(),
        });
        Ok(report)
    }
}

command! {
    /// Command: put a character on a combat side.
    pub struct JoinSide,
    args = {
        /// The character. It leaves any other side.
        character: Id<Character>,
        /// The side id, from start_combat or the scene view.
        side: Id<Side>,
    },
    description = "Put a character on a side of the running combat. The character leaves any other side.",
    icon = [icons::character(), icons::combat()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl JoinSide {
    fn summarize(&self, args: &JoinSideArgs, c: &Campaign) -> String {
        format!(
            "Put {} on side {}",
            c.character_name(&args.character),
            args.side
        )
    }

    fn apply(&self, args: JoinSideArgs, c: &mut Campaign) -> Result<String, PlayError> {
        require_character(c, &args.character)?;
        if require_combat(c)?.sides.get(&args.side).is_none() {
            return Err(PlayError::rejected(format!("No side {} exists.", args.side)));
        }
        let combat = combat_mut(c);
        for (_, side) in combat.sides.iter_mut() {
            side.members.retain(|m| m != &args.character);
        }
        let side = combat.sides.get_mut(&args.side).expect("checked above");
        side.members.push(args.character);
        Ok(format!("The character is on side {} now.", side.name))
    }
}

command! {
    /// Command: make a truce between two combat sides.
    pub struct Truce,
    args = {
        /// One side id.
        a: Id<Side>,
        /// The other side id.
        b: Id<Side>,
    },
    description = "Make a truce between two sides of the running combat. They stop being hostile.",
    icon = [icons::combat(), icons::truce()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl Truce {
    fn summarize(&self, args: &TruceArgs, _: &Campaign) -> String {
        format!("Truce between sides {} and {}", args.a, args.b)
    }

    fn apply(&self, args: TruceArgs, c: &mut Campaign) -> Result<String, PlayError> {
        let combat = require_combat(c)?;
        if args.a == args.b {
            return Err(PlayError::rejected("A truce needs two different sides."));
        }
        for side in [&args.a, &args.b] {
            if combat.sides.get(side).is_none() {
                return Err(PlayError::rejected(format!("No side {side} exists.")));
            }
        }
        if combat.at_peace(&args.a, &args.b) {
            return Ok("The sides have a truce already.".to_string());
        }
        combat_mut(c).truces.push((args.a, args.b));
        Ok("Truce made.".to_string())
    }
}

command! {
    /// Command: end the running combat.
    pub struct EndCombat,
    args = {},
    description = "End the running combat in the open scene.",
    icon = [icons::combat(), icons::stopped()],
    output = String,
    error = PlayError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl EndCombat {
    fn summarize(&self, _: &EndCombatArgs, _: &Campaign) -> String {
        "End combat".to_string()
    }

    fn apply(&self, _: EndCombatArgs, c: &mut Campaign) -> Result<String, PlayError> {
        require_combat(c)?;
        c.scene.as_mut().expect("checked above").combat = None;
        Ok("Combat ended.".to_string())
    }
}
