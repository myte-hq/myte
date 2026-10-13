use std::collections::HashMap;

use myte_core::campaign::Campaign;
use myte_dm::message::Message;
use myte_dm::session::{Awaiting, GameMode, RoundEnd, SessionOp};
use myte_dm::tools::WorkerId;
use serde::{Deserialize, Serialize};

pub use crate::session::checkpoint::{Author, Checkpoint, CheckpointId, RoundStats};
pub use crate::session::transcript::Transcript;

pub mod checkpoint;
pub mod transcript;

/// Session key, plain string.
pub type SessionKey = String;

/// Persistent session state.
///
/// The session consists of a `tree` of checkpoints and a `cursor` pointing to the active checkpoint.
/// The active checkpoint selects which checkpoint is displayed in UI and streamed into.
/// It is an error to change the active checkpoint while streaming is in progress.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    /// Checkpoints branching off from the root of this session.
    pub tree: HashMap<CheckpointId, Checkpoint>,
    /// Cursor pointing at the current checkpoint.
    /// UI may view other checkpoints, but streaming only ever hits one at a time.
    pub cursor: CheckpointId,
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
            tree: {
                let mut map = HashMap::new();
                map.insert(id.clone(), Checkpoint::root(seed));
                map
            },
            cursor: id,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tree
            .values()
            .all(|c| c.nodes.is_empty() && c.redo.is_empty())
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

    pub fn active_checkpoint_mut(&mut self) -> &mut Checkpoint {
        self.tree.get_mut(&self.cursor).unwrap()
    }

    /// View of the parent checkpoint of active, unless it is the root.
    pub fn active_checkpoint_parent(&self) -> Option<(&CheckpointId, &Checkpoint)> {
        let parent_id = self.tree.get(&self.cursor).unwrap().parent.as_ref();
        parent_id.map(|id| (id, self.tree.get(id).unwrap()))
    }

    /// Master or worker chat of the active checkpoint, accumulated over
    /// every node transcript. Owned callers clone; the chat pane iterates.
    pub fn active_chat(&self, worker_id: Option<&WorkerId>) -> Vec<&Message> {
        self.active_checkpoint().1.chat(worker_id)
    }

    /// Commit an ended round as one node on the active checkpoint.
    pub fn append_node(
        &mut self,
        author: Author,
        transcript: Transcript,
        campaign: Option<Box<Campaign>>,
        stats: Option<RoundStats>,
        round: Option<(RoundEnd, Awaiting)>,
    ) {
        self.active_checkpoint_mut()
            .append_node(author, Some(transcript), campaign, stats, round);
    }

    /// Rewind the active checkpoint by one node. Returns false at the checkpoint root.
    pub fn undo(&mut self) -> bool {
        self.active_checkpoint_mut().undo()
    }

    /// Restore the most recently undone node on the active checkpoint.
    pub fn redo(&mut self) -> bool {
        self.active_checkpoint_mut().redo()
    }

    /// Spawns a child checkpoint seeded from the current checkpoint and using the given game mode.
    /// The fresh checkpoint becomes the new active checkpoint for this session.
    ///
    /// With a stamp, the parent stores the stamp as its closing message, the chat
    /// of the child stays empty and its first round is `Awaiting::Kickoff`:
    /// the stamp becomes the input text of that round.
    pub fn create_checkpoint(&mut self, mode: GameMode, stamp: Option<String>) {
        if let Some(stamp) = &stamp {
            self.active_checkpoint_mut().stamp = Some(stamp.clone());
        }
        let initial = match stamp {
            Some(stamp) => Awaiting::Kickoff { stamp },
            None => Awaiting::Message,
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
    /// A checkpoint op stamps the active checkpoint, spawns its stamped child
    /// and moves the cursor to it. A choices op touches no session state:
    /// the next `Awaiting` of the round already carries the choices.
    pub fn apply_session_op(&mut self, op: &SessionOp) {
        match op {
            SessionOp::Checkpoint { stamp, game_mode } => {
                let mode = game_mode
                    .clone()
                    .unwrap_or_else(|| self.active_game_mode().clone());
                self.create_checkpoint(mode, Some(stamp.clone()));
            }
            SessionOp::Choices { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stamped_checkpoint_awaits_its_kickoff() {
        let mut session = Session::default();
        let root = session.cursor.clone();
        session.append_node(Author::User, Transcript::default(), None, None, None);

        session.create_checkpoint(
            GameMode::Play,
            Some("The party reaches the gate.".to_string()),
        );

        let (_, child) = session.active_checkpoint();
        assert_eq!(child.parent.as_ref(), Some(&root));
        assert!(matches!(child.mode, GameMode::Play));
        assert!(child.nodes.is_empty());
        assert_eq!(
            session.tree[&root].stamp.as_deref(),
            Some("The party reaches the gate.")
        );
        assert!(matches!(
            session.awaiting(),
            Awaiting::Kickoff { stamp } if stamp == "The party reaches the gate."
        ));
    }

    #[test]
    fn an_unstamped_checkpoint_awaits_a_message() {
        let mut session = Session::default();
        session.create_checkpoint(GameMode::Edit, None);
        assert!(matches!(session.awaiting(), Awaiting::Message));
    }
}
