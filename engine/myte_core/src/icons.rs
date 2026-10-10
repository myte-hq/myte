//! Icon (emoji) helpers for user-facing messages.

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
    "⚠️"
}

/// Icon prefix for create commands.
pub const fn create() -> &'static str {
    "➕"
}

/// Icon prefix for edit commands.
pub const fn edit() -> &'static str {
    "✏️"
}

/// Icon for [`Region`](crate::lore::region::Region) entries.
pub const fn region() -> &'static str {
    "⛰️"
}

/// Icon for [`Location`](crate::lore::location::Location) entries.
pub const fn location() -> &'static str {
    "🏠"
}

/// Icon for [`Character`](crate::lore::character::Character) entries.
pub const fn character() -> &'static str {
    "👤"
}

/// Icon for [`Item`](crate::lore::item::Item) entries.
pub const fn item() -> &'static str {
    "🎈"
}

/// Icon for [`Brief`](crate::brief::Brief).
pub const fn brief() -> &'static str {
    "📋"
}

/// Icon for [`HouseRule`](crate::rule::HouseRule).
pub const fn rules() -> &'static str {
    "📜"
}

/// Icon for link and connect operations.
pub const fn link() -> &'static str {
    "🔗"
}

/// Icon for unlink and disconnect operations.
pub const fn unlink() -> &'static str {
    "⛓️‍💥"
}

/// Icon for [`Id`](crate::id) and its string form.
pub const fn id() -> &'static str {
    "🔑"
}

/// Alt icon for link operations that act like pinning.
pub const fn pin() -> &'static str {
    "📌"
}

/// Icon for deletion operations.
pub const fn delete() -> &'static str {
    "🗑️"
}

/// Icon for metadata operations.
pub const fn metadata() -> &'static str {
    "🏷️"
}

/// Icon for campaign identity operations.
pub const fn campaign() -> &'static str {
    "🎫"
}

/// Icon for search operations. (Querying and filtering campaign data.)
pub const fn search() -> &'static str {
    "🔍"
}

/// Icon for inspect operations. (Revealing lore entry details.)
pub const fn inspect() -> &'static str {
    "👁️"
}

/// Icon for the "talk" character action.
pub const fn talk() -> &'static str {
    "👄"
}

/// Icon for the "emote" character action.
pub const fn emote() -> &'static str {
    "🖐️"
}

/// Icon for the "interact" character action.
pub const fn interact() -> &'static str {
    "✳️"
}

/// Icon for the "attack" character action.
pub const fn attack() -> &'static str {
    "⚔️"
}

/// Icon for the "travel" character action.
pub const fn travel() -> &'static str {
    "🦶"
}

/// Icon for dialogue choices.
pub const fn dialogue() -> &'static str {
    "💬"
}
