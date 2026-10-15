//! The status of the shown view: current, or stale. A stale view shows a tip on its border,
//! and Ctrl+G jumps to the current version of it, when one exists.
//!
//! The status is computed at each use and never stored. So undo and redo need no extra code:
//! redo restores a node, and a view of it becomes current again.

use myte_core::campaign::Campaign;
use myte_core::command::Query;
use myte_core::inspect::{Inspect, InspectArgs, Inspection};
use myte_core::lore::LoreId;
use ratatui::style::Stylize;
use ratatui::text::Line;

use crate::pane::{LoreAnchor, Pane};
use crate::session::{CheckpointId, Session};
use crate::ui::MID_DOT;

/// The key that jumps from a stale view to the current version of it.
pub const JUMP_KEY: &str = "Ctrl+G";

/// The action name of [`JUMP_KEY`].
pub const JUMP_ACTION: &str = "Active";

#[derive(Debug, Clone, PartialEq)]
pub enum ViewStatus {
    Current,
    Stale {
        /// `None` when the jump says it all, as on the hub.
        reason: Option<StaleReason>,
        jump: Option<Jump>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaleReason {
    /// The checkpoint is stamped. It takes no more rounds.
    Locked,
    /// The checkpoint is not the cursor.
    Inactive,
    /// The head campaign has another version of the entry.
    Changed,
    /// Undo took back the campaign version, or a new round replaced it.
    Undone,
    /// The head campaign has no such entry.
    Removed,
}

impl StaleReason {
    pub fn label(self) -> &'static str {
        match self {
            StaleReason::Locked => "Locked",
            StaleReason::Inactive => "Inactive",
            StaleReason::Changed => "Changed",
            StaleReason::Undone => "Undone",
            StaleReason::Removed => "Removed",
        }
    }
}

/// Where Ctrl+G goes from a stale view.
#[derive(Debug, Clone, PartialEq)]
pub enum Jump {
    Show(Pane),
    /// Put the hub selection on the cursor.
    HubToCursor,
}

impl ViewStatus {
    pub fn is_current(&self) -> bool {
        matches!(self, ViewStatus::Current)
    }

    pub fn into_jump(self) -> Option<Jump> {
        match self {
            ViewStatus::Current => None,
            ViewStatus::Stale { jump, .. } => jump,
        }
    }

    pub fn has_jump(&self) -> bool {
        matches!(self, ViewStatus::Stale { jump: Some(_), .. })
    }

    /// The reason and the jump key, for the bottom border of the pane.
    /// `None` for a current view.
    pub fn tip(&self) -> Option<Line<'static>> {
        let ViewStatus::Stale { reason, jump } = self else {
            return None;
        };
        let mut spans = Vec::new();
        if let Some(reason) = reason {
            spans.push(reason.label().yellow().bold());
        }
        if jump.is_some() {
            if !spans.is_empty() {
                spans.push(MID_DOT.gray());
            }
            spans.extend([JUMP_KEY.green(), ": ".gray(), JUMP_ACTION.bold()]);
        }
        Some(Line::from(spans).right_aligned())
    }
}

/// The status of `pane`. `hub_selection` is the checkpoint under the hub selection.
pub fn status(pane: &Pane, session: &Session, hub_selection: &CheckpointId) -> ViewStatus {
    let cursor = &session.cursor;
    match pane {
        Pane::SessionSelect => ViewStatus::Current,
        Pane::SessionHub if hub_selection == cursor => ViewStatus::Current,
        Pane::SessionHub => ViewStatus::Stale {
            reason: None,
            jump: Some(Jump::HubToCursor),
        },
        Pane::Chat(anchor) | Pane::Worker(anchor, _) => {
            checkpoint_status(session, anchor, Pane::Chat(cursor.clone()))
        }
        Pane::Timeline(anchor) => {
            checkpoint_status(session, anchor, Pane::Timeline(cursor.clone()))
        }
        Pane::Inspect(anchor) => inspect_status(session, anchor),
    }
}

/// A checkpoint view is current on the cursor, while the cursor takes rounds.
/// The jump exists only from another checkpoint.
fn checkpoint_status(session: &Session, anchor: &CheckpointId, jump: Pane) -> ViewStatus {
    let active = *anchor == session.cursor;
    let locked = session.is_locked(anchor);
    if active && !locked {
        return ViewStatus::Current;
    }
    let reason = match locked {
        true => StaleReason::Locked,
        false => StaleReason::Inactive,
    };
    ViewStatus::Stale {
        reason: Some(reason),
        jump: (!active).then_some(Jump::Show(jump)),
    }
}

/// An inspect view is current on the head campaign. Before this runs, the sync of
/// [`crate::pane::PaneState`] moves an anchor whose entry reads the same as in the head.
fn inspect_status(session: &Session, anchor: &LoreAnchor) -> ViewStatus {
    let head = LoreAnchor::head(session, anchor.id.clone());
    if *anchor == head {
        return ViewStatus::Current;
    }
    let to_head = Some(Jump::Show(Pane::Inspect(head)));
    let (reason, jump) = if !session.active_campaign().lore.exists(&anchor.id) {
        (StaleReason::Removed, None)
    } else if is_undone(session, anchor) {
        (StaleReason::Undone, to_head)
    } else {
        (StaleReason::Changed, to_head)
    };
    ViewStatus::Stale {
        reason: Some(reason),
        jump,
    }
}

/// `true` when the campaign of `anchor` is on the redo stack, or gone.
fn is_undone(session: &Session, anchor: &LoreAnchor) -> bool {
    let checkpoint = session.tree.get(&anchor.checkpoint);
    let campaign = session.campaign_at(&anchor.checkpoint, anchor.node.as_ref());
    campaign.is_none()
        || (anchor.node.as_ref())
            .is_some_and(|node| checkpoint.is_some_and(|checkpoint| checkpoint.is_undone(node)))
}

/// `true` when the entry of `anchor` reads the same in its campaign and in the head campaign.
/// The comparison covers all that inspect shows, see [`Inspection`].
pub fn same_inspection(session: &Session, anchor: &LoreAnchor) -> bool {
    let Some(campaign) = session.campaign_at(&anchor.checkpoint, anchor.node.as_ref()) else {
        return false;
    };
    inspect(campaign, &anchor.id) == inspect(session.active_campaign(), &anchor.id)
}

fn inspect<'c>(campaign: &'c Campaign, id: &LoreId) -> Inspection<'c> {
    let args = InspectArgs { id: id.clone() };
    Inspect
        .query(args, campaign)
        .unwrap_or_else(|never| match never {})
}
