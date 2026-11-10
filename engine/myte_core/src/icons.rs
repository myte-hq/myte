//! Icon helpers for user-facing messages.

/// Icon for an unknown or unclassified entry kind.
pub const fn unknown() -> &'static str {
    "❓"
}

/// Icon for successful operations.
pub const fn success() -> &'static str {
    "✅"
}

/// Icon for failed operations.
pub const fn failure() -> &'static str {
    "🏮"
}

/// Icon prefix for create commands.
pub const fn create() -> &'static str {
    "➕"
}

/// Icon prefix for edit commands.
pub const fn edit() -> &'static str {
    "📝"
}

/// WIP
pub const fn rumor() -> &'static str {
    ""
}

/// WIP
pub const fn event() -> &'static str {
    ""
}

/// Icon for [`Region`](crate::campaign::lore::Region) entries.
pub const fn region() -> &'static str {
    "🗻"
}

/// Icon for [`Location`](crate::campaign::lore::Location) entries.
pub const fn location() -> &'static str {
    "🏠"
}

/// Icon for [`Character`](crate::campaign::lore::Character) entries.
pub const fn character() -> &'static str {
    "👤"
}

/// Icon for [`Item`](crate::campaign::lore::Item) entries.
pub const fn item() -> &'static str {
    "🔱"
}

/// Icon for container/character currency counts.
pub const fn currency() -> &'static str {
    "💰"
}

/// Text glyph for a link between two entries of the same kind.
pub const fn link_glyph() -> &'static str {
    "─"
}

/// Text glyph for an entry that is a member of a group.
pub const fn member_glyph() -> &'static str {
    "∈"
}

/// Text glyph for an entry that is placed with a holder.
pub const fn placed_glyph() -> &'static str {
    "@"
}

/// Icon for [`Brief`](crate::campaign::brief::Brief).
pub const fn brief() -> &'static str {
    "📋"
}

/// Icon for [`HouseRule`](crate::campaign::rule::HouseRule).
pub const fn rules() -> &'static str {
    "📜"
}

/// Icon for link and connect operations.
pub const fn link() -> &'static str {
    "🔗"
}

/// Icon for unlink and disconnect operations.
pub const fn unlink() -> &'static str {
    "🔓"
}

/// Icon for [`Id`](crate::id) and its string form.
pub const fn id() -> &'static str {
    "🔑"
}

/// Icon for the campaign [`Clock`](crate::campaign::clock::Clock).
pub const fn clock() -> &'static str {
    "🕓"
}

/// Icon suffix for commands that move the clock forward.
pub const fn forward() -> &'static str {
    "⏩"
}

/// Alt icon for link operations that act like pinning.
pub const fn pin() -> &'static str {
    "📌"
}

/// Icon for deletion operations.
pub const fn delete() -> &'static str {
    "🧹"
}

/// Icon for metadata operations.
pub const fn metadata() -> &'static str {
    "🔖"
}

/// Icon for campaign identity operations.
pub const fn campaign() -> &'static str {
    "🎫"
}

/// Icon for search operations.
pub const fn search() -> &'static str {
    "🔎"
}

/// Icon for inspect operations. (Revealing lore entry details.)
pub const fn inspect() -> &'static str {
    "🔬"
}

/// Icon for the "talk" character action.
pub const fn talk() -> &'static str {
    "👄"
}

/// Icon for the "emote" character action.
pub const fn emote() -> &'static str {
    "👋"
}

/// Icon for the "interact" character action.
pub const fn interact() -> &'static str {
    "✨"
}

/// Icon for the "attack" character action.
pub const fn attack() -> &'static str {
    "💥"
}

/// Icon for the "travel" character action.
pub const fn travel() -> &'static str {
    "🦶"
}

/// Icon for the party of player characters.
pub const fn party() -> &'static str {
    "👥"
}

/// Icon for the current scene.
pub const fn scene() -> &'static str {
    "🎬"
}

/// Icon for the scene log and the story.
pub const fn log() -> &'static str {
    "📜"
}

/// Icon for combat.
pub const fn combat() -> &'static str {
    "⚔️"
}

/// Icon for a truce between combat sides.
pub const fn truce() -> &'static str {
    "🕊️"
}

/// Icon for dialogue choices.
pub const fn dialogue() -> &'static str {
    "💬"
}

/// Icon for an agent or stream that runs.
pub const fn running() -> &'static str {
    "⏵"
}

/// Icon for an agent that waits for another agent, and for interrupts.
pub const fn paused() -> &'static str {
    "⏸"
}

/// Icon for an agent that is done, and for cancels.
pub const fn stopped() -> &'static str {
    "⏹"
}

/// Icon for the start of a round, a worker or a command.
pub const fn start() -> &'static str {
    "▶"
}

/// Icon for an agent that hands work to a worker.
pub const fn delegate() -> &'static str {
    "⤷"
}

/// Icon for a round that completed.
pub const fn check() -> &'static str {
    "✓"
}

/// Marks the selected line.
pub const fn cursor() -> &'static str {
    "❯"
}

/// Marks a text prompt.
pub const fn prompt() -> &'static str {
    "❯"
}

/// Marks that the left key moves the value or view.
pub const fn caret_left() -> &'static str {
    "‹"
}

/// Marks that the right key moves the value or view.
pub const fn caret_right() -> &'static str {
    "›"
}

pub const fn dot() -> &'static str {
    "•"
}

pub const fn circle() -> &'static str {
    "○"
}

pub const fn filled_circle() -> &'static str {
    "●"
}

pub const fn dotted_circle() -> &'static str {
    "◌"
}

pub const fn key_up() -> &'static str {
    "⏶"
}

pub const fn key_down() -> &'static str {
    "⏷"
}

pub const fn keys_up_down() -> &'static str {
    "⏶⏷"
}

pub const fn keys_left_right() -> &'static str {
    "⏴⏵"
}

pub const fn keys_arrows() -> &'static str {
    "⏶⏷⏴⏵"
}

pub const fn undo() -> &'static str {
    "↩"
}

pub const fn redo() -> &'static str {
    "↪"
}

pub const fn save() -> &'static str {
    "💾"
}

pub const fn session() -> &'static str {
    "📂"
}

pub const fn export() -> &'static str {
    "📤"
}

pub const fn import() -> &'static str {
    "📥"
}

pub const fn config() -> &'static str {
    "🔧"
}

pub const fn console() -> &'static str {
    "🪧"
}

pub const fn help() -> &'static str {
    "❓"
}

pub const fn quit() -> &'static str {
    "🚪"
}
