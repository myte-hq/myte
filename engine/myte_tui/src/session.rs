use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use myte_core::campaign::Campaign;
use myte_dm::message::Message;
use myte_dm::session::{Awaiting, GameMode, SessionOp, kickoff_context};
use myte_dm::tools::WorkerId;
use serde::{Deserialize, Serialize};

pub use crate::session::checkpoint::{Checkpoint, CheckpointId, NodeId, Round, RoundStats};
pub use crate::session::transcript::Transcript;

pub mod checkpoint;
pub mod transcript;

/// Session key, plain string.
pub type SessionKey = String;

/// Identifies one `Session` value in this process. Each new, loaded or cloned session gets
/// a new identity, and no setter exists. Node and checkpoint IDs are unique only within one
/// session, so render caches that key by them also compare the identity: when a session
/// replaces another, the caches see a new identity and drop their content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionIdentity(u64);

impl SessionIdentity {
    fn mint() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// Identifies the node list of one checkpoint in a session. Nodes never change, and a new
/// node gets a new ID, so the length and the last ID tell apart append, undo and redo.
#[derive(Debug, Clone, PartialEq)]
pub struct NodesKey {
    session: SessionIdentity,
    checkpoint: CheckpointId,
    len: usize,
    last: Option<NodeId>,
}

/// Persistent session state.
///
/// The session consists of a `tree` of checkpoints and a `cursor` pointing to the active checkpoint.
/// The active checkpoint selects which checkpoint is displayed in UI and streamed into.
/// It is an error to change the active checkpoint while streaming is in progress.
#[derive(Debug, Serialize, Deserialize)]
pub struct Session {
    #[serde(skip, default = "SessionIdentity::mint")]
    identity: SessionIdentity,
    /// Checkpoints branching off from the root of this session.
    pub tree: HashMap<CheckpointId, Checkpoint>,
    /// Cursor pointing at the current checkpoint.
    /// UI may view other checkpoints, but streaming only ever hits one at a time.
    pub cursor: CheckpointId,
}

/// A clone is another session value: it gets its own identity.
impl Clone for Session {
    fn clone(&self) -> Self {
        Self {
            identity: SessionIdentity::mint(),
            tree: self.tree.clone(),
            cursor: self.cursor.clone(),
        }
    }
}

impl Default for Session {
    fn default() -> Self {
        Session::new(Box::default())
    }
}

impl Session {
    pub fn new(seed: Box<Campaign>) -> Self {
        let id = CheckpointId::mint();
        Session {
            identity: SessionIdentity::mint(),
            tree: {
                let mut map = HashMap::new();
                map.insert(id.clone(), Checkpoint::root(seed));
                map
            },
            cursor: id,
        }
    }

    /// See [`SessionIdentity`].
    pub fn identity(&self) -> SessionIdentity {
        self.identity
    }

    pub fn is_empty(&self) -> bool {
        self.tree
            .values()
            .all(|c| c.nodes().is_empty() && c.undone().is_empty())
    }

    pub fn active_campaign(&self) -> &Campaign {
        self.active_checkpoint().1.active_campaign()
    }

    pub fn active_checkpoint(&self) -> (&CheckpointId, &Checkpoint) {
        (&self.cursor, self.tree.get(&self.cursor).unwrap())
    }

    pub fn active_game_mode(&self) -> &GameMode {
        &self.active_checkpoint().1.mode
    }

    /// What the next round on the active checkpoint accepts.
    pub fn awaiting(&self) -> &Awaiting {
        self.active_checkpoint().1.awaiting()
    }

    /// See [`NodesKey`]. An unknown ID gives the key of an empty checkpoint.
    pub fn nodes_key(&self, id: &CheckpointId) -> NodesKey {
        let nodes = self.tree.get(id).map_or(&[][..], Checkpoint::nodes);
        NodesKey {
            session: self.identity,
            checkpoint: id.clone(),
            len: nodes.len(),
            last: nodes.last().map(|node| node.id().clone()),
        }
    }

    pub fn active_checkpoint_mut(&mut self) -> &mut Checkpoint {
        self.tree.get_mut(&self.cursor).unwrap()
    }

    /// Master or worker chat of the active checkpoint, accumulated over
    /// every node transcript. Owned callers clone; the chat pane iterates.
    pub fn active_chat(&self, worker_id: Option<&WorkerId>) -> Vec<&Message> {
        self.active_checkpoint().1.chat(worker_id)
    }

    /// Commit an ended round as one node on the active checkpoint.
    /// A locked checkpoint takes no round: the round is dropped.
    pub fn append_round(&mut self, round: Round) {
        if !self.active_checkpoint_mut().append_round(round) {
            tracing::warn!("the active checkpoint is locked: the round is dropped");
        }
    }

    /// Rewind the active checkpoint by one node. Returns false at the checkpoint root,
    /// and on a locked checkpoint.
    pub fn undo(&mut self) -> bool {
        self.active_checkpoint_mut().undo()
    }

    /// Restore the most recently undone node on the active checkpoint.
    /// Returns false on a locked checkpoint.
    pub fn redo(&mut self) -> bool {
        self.active_checkpoint_mut().redo()
    }

    /// The checkpoint with no parent.
    pub fn root(&self) -> &CheckpointId {
        self.tree
            .iter()
            .find(|(_, checkpoint)| checkpoint.parent.is_none())
            .map(|(id, _)| id)
            .unwrap_or(&self.cursor)
    }

    /// The children of a checkpoint, oldest first.
    pub fn children(&self, id: &CheckpointId) -> Vec<&CheckpointId> {
        let mut children = self
            .tree
            .iter()
            .filter(|(_, checkpoint)| checkpoint.parent.as_ref() == Some(id))
            .collect::<Vec<_>>();
        children.sort_by(|(a_id, a), (b_id, b)| {
            a.created_at.cmp(&b.created_at).then_with(|| a_id.cmp(b_id))
        });
        children.into_iter().map(|(id, _)| id).collect()
    }

    /// See [`Checkpoint::is_locked`]. An unknown ID is not locked.
    pub fn is_locked(&self, id: &CheckpointId) -> bool {
        self.tree.get(id).is_some_and(Checkpoint::is_locked)
    }

    pub fn active_locked(&self) -> bool {
        self.is_locked(&self.cursor)
    }

    /// Point the cursor at another checkpoint. Returns false for an unknown ID.
    pub fn move_cursor(&mut self, id: &CheckpointId) -> bool {
        if !self.tree.contains_key(id) {
            return false;
        }
        self.cursor = id.clone();
        true
    }

    /// Stamp and lock the active checkpoint, then open a child of it in the given game mode
    /// and move the cursor there. The child is seeded from the active campaign. Its first round
    /// is a kickoff with the context of the parent chat and the message.
    ///
    /// A locked checkpoint keeps its first stamp: each further child is a branch with
    /// the same stamp and context. See the checkpoints chapter of [`myte_dm::session`].
    pub fn create_checkpoint(&mut self, mode: GameMode, stamp: String, message: Option<String>) {
        let parent = self.active_checkpoint_mut();
        parent.lock(stamp);
        let initial = Awaiting::Kickoff {
            context: kickoff_context(parent.chat(None)),
            message,
        };
        let new_checkpoint = checkpoint::spawn_child(
            self.cursor.clone(),
            mode,
            Box::new(self.active_campaign().clone()),
            initial,
        );
        let new_id = CheckpointId::mint();
        self.tree.insert(new_id.clone(), new_checkpoint);
        self.cursor = new_id;
    }

    /// Apply the session op of a completed round, see [`SessionOp`].
    /// A checkpoint op locks the active checkpoint and opens a child. A choices op touches no
    /// session state: the next `Awaiting` of the round already carries the choices.
    pub fn apply_session_op(&mut self, op: &SessionOp) {
        match op {
            SessionOp::Checkpoint {
                stamp,
                message,
                game_mode,
            } => {
                let mode = game_mode
                    .clone()
                    .unwrap_or_else(|| self.active_game_mode().clone());
                self.create_checkpoint(mode, stamp.clone(), message.clone());
            }
            SessionOp::Choices { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use myte_dm::message::AssistantContent;
    use myte_dm::session::RoundEnd;

    use super::*;
    use crate::session::checkpoint::tests::completed;

    fn said(text: &str) -> Round {
        Round {
            transcript: Transcript {
                chat: vec![
                    Message::user_text("Where are we?"),
                    Message::Assistant {
                        content: vec![AssistantContent::Text {
                            text: text.to_string(),
                        }],
                    },
                ],
                ..Default::default()
            },
            ..completed()
        }
    }

    #[test]
    fn a_checkpoint_stamps_the_parent_and_kicks_off_the_child() {
        let mut session = Session::default();
        let root = session.cursor.clone();
        session.append_round(said("The gate opens."));

        session.create_checkpoint(
            GameMode::Play,
            "At the gate".to_string(),
            Some("Open with the guards.".to_string()),
        );

        let (child_id, child) = session.active_checkpoint();
        assert_eq!(child.parent.as_ref(), Some(&root));
        assert!(matches!(child.mode, GameMode::Play));
        assert!(child.nodes().is_empty());
        assert!(matches!(
            session.awaiting(),
            Awaiting::Kickoff { context, message }
                if context == "The gate opens."
                    && message.as_deref() == Some("Open with the guards.")
        ));
        assert!(!session.is_locked(child_id));
        assert!(session.is_locked(&root));
        assert_eq!(session.tree[&root].stamp(), Some("At the gate"));
        assert!(matches!(session.tree[&root].awaiting(), Awaiting::Nothing));
    }

    #[test]
    fn a_parent_locks_and_refuses_undo() {
        let mut session = Session::default();
        let root = session.cursor.clone();
        session.append_round(completed());
        session.create_checkpoint(GameMode::Edit, "Done".to_string(), None);
        let child = session.cursor.clone();

        assert_eq!(session.children(&root), vec![&child]);
        assert_eq!(session.root(), &root);

        assert!(session.move_cursor(&root));
        assert!(session.active_locked());
        assert!(!session.undo());
        assert_eq!(session.active_checkpoint().1.rounds().count(), 1);
    }

    #[test]
    fn a_branch_keeps_the_first_stamp_and_context() {
        let mut session = Session::default();
        let root = session.cursor.clone();
        session.append_round(said("The gate opens."));
        session.create_checkpoint(GameMode::Edit, "At the gate".to_string(), None);
        session.move_cursor(&root);

        session.create_checkpoint(GameMode::Edit, "Elsewhere".to_string(), None);

        assert_eq!(session.children(&root).len(), 2);
        assert_eq!(session.tree[&root].stamp(), Some("At the gate"));
        assert!(matches!(
            session.awaiting(),
            Awaiting::Kickoff { context, message: None } if context == "The gate opens."
        ));
    }

    #[test]
    fn a_checkpoint_op_opens_a_child_in_the_parent_mode() {
        let mut session = Session::default();
        let op = SessionOp::Checkpoint {
            stamp: "At the gate".to_string(),
            message: None,
            game_mode: None,
        };
        session.append_round(Round {
            end: RoundEnd::Completed {
                op: Some(op.clone()),
            },
            next: Awaiting::Nothing,
            ..said("The gate opens.")
        });

        session.apply_session_op(&op);

        assert!(matches!(session.active_game_mode(), GameMode::Edit));
        assert!(matches!(session.awaiting(), Awaiting::Kickoff { .. }));
    }
}
