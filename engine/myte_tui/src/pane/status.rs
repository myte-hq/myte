//! The status of the shown view: current or stale, and where Ctrl+G goes from it.
//! A stale view and a view away from the cursor show a tip on their border.
//!
//! The status is computed at each use and never stored. So undo and redo need no extra code:
//! redo restores a node, and a view of it becomes current again.

use myte_core::Campaign;
use myte_core::campaign::lore::LoreId;
use myte_core::command::Query;
use myte_core::inspect::{Inspect, InspectArgs, Inspection};
use ratatui::style::Stylize;
use ratatui::text::Line;

use crate::pane::{LoreAnchor, Pane};
use crate::session::{CheckpointId, Session};
use crate::ui::MID_DOT;

/// The key that jumps to the active version of the shown view.
pub const JUMP_KEY: &str = "Ctrl+G";

/// The action name of [`JUMP_KEY`].
pub const JUMP_ACTION: &str = "Active";

#[derive(Debug, Clone, PartialEq)]
pub struct ViewStatus {
    /// Why the view is stale. `None` for a current view.
    pub stale: Option<StaleReason>,
    /// The pane that [`JUMP_KEY`] shows.
    pub jump: Option<Pane>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaleReason {
    /// The checkpoint is stamped. It takes no more rounds.
    Locked,
    /// The head campaign of the checkpoint has another version of the entry.
    Changed,
    /// Undo took back the campaign version, or a new round replaced it.
    Undone,
    /// The head campaign of the checkpoint has no such entry.
    Removed,
}

impl StaleReason {
    pub fn label(self) -> &'static str {
        match self {
            StaleReason::Locked => "Locked",
            StaleReason::Changed => "Changed",
            StaleReason::Undone => "Undone",
            StaleReason::Removed => "Removed",
        }
    }
}

impl ViewStatus {
    pub const CURRENT: Self = Self {
        stale: None,
        jump: None,
    };

    pub fn is_current(&self) -> bool {
        self.stale.is_none()
    }

    pub fn into_jump(self) -> Option<Pane> {
        self.jump
    }

    pub fn has_jump(&self) -> bool {
        self.jump.is_some()
    }

    /// The reason and the jump key, for the bottom border of the pane.
    /// `None` when the view has neither.
    pub fn tip(&self) -> Option<Line<'static>> {
        let mut spans = Vec::new();
        if let Some(reason) = self.stale {
            spans.push(reason.label().yellow().bold());
        }
        if self.jump.is_some() {
            if !spans.is_empty() {
                spans.push(MID_DOT.gray());
            }
            spans.extend([JUMP_KEY.green(), ": ".gray(), JUMP_ACTION.bold()]);
        }
        (!spans.is_empty()).then(|| Line::from(spans).right_aligned())
    }
}

/// The status of `pane`.
pub fn status(pane: &Pane, session: &Session) -> ViewStatus {
    let cursor = &session.cursor;
    match pane {
        Pane::Hub(anchor) => checkpoint_status(session, anchor, Pane::Hub(cursor.clone())),
        Pane::Chat(anchor) | Pane::Worker(anchor, _) => {
            checkpoint_status(session, anchor, Pane::Chat(cursor.clone()))
        }
        Pane::Timeline(anchor) => {
            checkpoint_status(session, anchor, Pane::Timeline(cursor.clone()))
        }
        Pane::Agents(anchor) => checkpoint_status(session, anchor, Pane::Agents(cursor.clone())),
        Pane::Inspect(anchor) => inspect_status(session, anchor),
    }
}

/// A checkpoint view is stale only on a locked checkpoint. Writes from an open checkpoint
/// move the cursor there first. The jump goes to the cursor, from any other checkpoint.
fn checkpoint_status(session: &Session, anchor: &CheckpointId, jump: Pane) -> ViewStatus {
    ViewStatus {
        stale: session.is_locked(anchor).then_some(StaleReason::Locked),
        jump: (*anchor != session.cursor).then_some(jump),
    }
}

/// An inspect view is current on the head campaign of its checkpoint. Before this runs,
/// the sync of [`crate::pane::PaneState`] moves an anchor whose entry reads the same as
/// in the head.
fn inspect_status(session: &Session, anchor: &LoreAnchor) -> ViewStatus {
    let head = LoreAnchor::head(session, &anchor.checkpoint, anchor.id.clone());
    if *anchor == head {
        return ViewStatus::CURRENT;
    }
    let to_head = Some(Pane::Inspect(head));
    let exists = (session.tree.get(&anchor.checkpoint))
        .is_some_and(|checkpoint| checkpoint.active_campaign().lore.exists(&anchor.id));
    let (reason, jump) = if !exists {
        (StaleReason::Removed, None)
    } else if is_undone(session, anchor) {
        (StaleReason::Undone, to_head)
    } else {
        (StaleReason::Changed, to_head)
    };
    ViewStatus {
        stale: Some(reason),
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

/// `true` when the entry of `anchor` reads the same in its campaign and in the head campaign
/// of its checkpoint. The comparison covers all that inspect shows, see [`Inspection`].
pub fn same_inspection(session: &Session, anchor: &LoreAnchor) -> bool {
    let Some(checkpoint) = session.tree.get(&anchor.checkpoint) else {
        return false;
    };
    let Some(campaign) = checkpoint.campaign_at(anchor.node.as_ref()) else {
        return false;
    };
    inspect(campaign, &anchor.id) == inspect(checkpoint.active_campaign(), &anchor.id)
}

fn inspect<'c>(campaign: &'c Campaign, id: &LoreId) -> Inspection<'c> {
    let args = InspectArgs { id: id.clone() };
    Inspect::default()
        .query(args, campaign)
        .unwrap_or_else(|never| match never {})
}
