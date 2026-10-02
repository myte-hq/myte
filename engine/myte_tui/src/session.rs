use std::collections::HashMap;

use myte_core::campaign::Campaign;
use myte_dm::message::Message;
use myte_dm::prompt::PromptOutput;
use myte_dm::tools::WorkerId;
use serde::{Deserialize, Serialize};

use crate::session::checkpoint::{Checkpoint, CheckpointId, GameMode};

pub mod checkpoint;

pub const DEFAULT_SESSION_KEY: &str = "default";

/// Session key, plain string.
pub type SessionKey = String;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    /// Checkpoints branching off from the root of this session.
    pub checkpoint_tree: HashMap<CheckpointId, Checkpoint>,
    /// Cursor pointing at the current checkpoint.
    /// UI may view other checkpoints, but streaming only ever hits one at a time.
    pub checkpoint_cursor: CheckpointId,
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
            checkpoint_tree: {
                let mut map = HashMap::new();
                map.insert(id.clone(), Checkpoint::root(seed));
                map
            },
            checkpoint_cursor: id,
        }
    }

    pub fn is_empty(&self) -> bool {
        let checkpoint = self.active_checkpoint();
        checkpoint.edited.is_none()
            && checkpoint.chat.is_empty()
            && checkpoint.command_log.is_empty()
    }

    pub fn active_campaign(&self) -> &Campaign {
        self.active_checkpoint().active_campaign()
    }

    pub fn active_checkpoint(&self) -> &Checkpoint {
        self.checkpoint_tree.get(&self.checkpoint_cursor).unwrap()
    }

    pub fn active_checkpoint_mut(&mut self) -> &mut Checkpoint {
        self.checkpoint_tree
            .get_mut(&self.checkpoint_cursor)
            .unwrap()
    }

    pub fn active_chat(&self, worker_id: Option<&WorkerId>) -> &[Message] {
        self.active_checkpoint()
            .chat
            .messages(worker_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn active_chat_history_mut(&mut self, worker_id: Option<WorkerId>) -> &mut Vec<Message> {
        self.active_checkpoint_mut().chat.messages_mut(worker_id)
    }

    pub fn on_prompt_end(&mut self, output: PromptOutput) {
        self.active_chat_history_mut(None)
            .extend(output.new_messages);

        for (worker_id, worker_msgs) in output.worker_messages {
            self.active_chat_history_mut(Some(worker_id))
                .extend(worker_msgs);
        }

        if let Some(campaign) = output.campaign {
            self.active_checkpoint_mut().edited = Some(campaign);
        }
    }

    /// Spawns a child checkpoint cloned from the current checkpoint with the given game mode.
    /// Cursor is pointed to the new checkpoint
    pub fn create_checkpoint(&mut self, mode: GameMode) {
        let new_checkpoint = self
            .active_checkpoint()
            .spawn_child(self.checkpoint_cursor.clone(), mode);
        let new_id = CheckpointId::mint();
        self.checkpoint_tree.insert(new_id.clone(), new_checkpoint);
        self.checkpoint_cursor = new_id;
    }
}
