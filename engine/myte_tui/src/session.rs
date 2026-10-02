use std::collections::HashMap;

use indexmap::IndexMap;
use myte_core::campaign::Campaign;
use myte_core::id::Id;
use myte_dm::acting::PlayerAction;
use myte_dm::message::Message;
use myte_dm::prompt::PromptOutput;
use myte_dm::round::CommandRecord;
use myte_dm::tools::WorkerId;
use serde::{Deserialize, Serialize};

pub const DEFAULT_SESSION_KEY: &str = "default";

/// Checkpoint identifier, unique within a session.
pub type CheckpointId = Id<Checkpoint>;

/// Session key, plain string.
pub type SessionKey = String;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    /// Checkpoints branching off from the root of this session.
    pub checkpoint_tree: HashMap<CheckpointId, Checkpoint>,
    /// Cursor pointing at the current checkpoint.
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

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub enum GameMode {
    #[default]
    Edit,
}

/// A checkpoint is a discrete step in the session where an user prompt or action triggers
/// a new checkpoint to be child of the current, allowing to rewind to before key decisions or
/// creative/descructive campaign commands.
/// A checkpoint represents either a gameplay seat turn or an edit-mode point of undo.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Checkpoint {
    /// The checkpoint this one was born from. `None` only for the session root.
    pub parent: Option<CheckpointId>,
    /// Game mode enabled for this checkpoint.
    pub mode: GameMode,
    /// The campaign snapshot this turn was constructed from.
    pub seed: Box<Campaign>,
    /// A snapshot with all campaign edits made while this checkpoint is current.
    pub edited: Option<Box<Campaign>>,
    /// Chat logs for master and workers prompted within this checkpoint.
    pub chat: ChatLog,
    /// Player action decision for this turn if any, used for [`myte_dm::prompt::PromptMode::Commit`]
    pub action: Option<PlayerAction>,
    /// List of commands run by agents in this checkpoint.
    pub command_log: Vec<CommandRecord>,
    /// List of worker runs for this checkpoint.
    pub workers: IndexMap<WorkerId, WorkerNode>,
}

impl Checkpoint {
    pub fn root(seed: Box<Campaign>) -> Self {
        Checkpoint {
            // TODO: Select GameMode depending on seed data (scene readyness, or some flag idk)
            mode: GameMode::Edit,
            seed,
            ..Default::default()
        }
    }

    pub fn active_campaign(&self) -> &Campaign {
        self.edited.as_ref().unwrap_or(&self.seed)
    }

    pub fn selectable_workers(&self) -> Vec<Option<WorkerId>> {
        let mut workers = vec![None];
        workers.extend(self.workers.keys().map(|id| Some(id.clone())));
        workers
    }

    pub fn spawn_child(&self, parent_id: CheckpointId, mode: GameMode) -> Checkpoint {
        let seed = Box::new(self.active_campaign().clone());
        Checkpoint {
            parent: Some(parent_id),
            mode,
            seed,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkerNode {
    pub name: String,
    pub title: String,
    pub prompt: String,
    pub parent: Option<WorkerId>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct ChatLog {
    pub master: Vec<Message>,
    pub workers: IndexMap<WorkerId, Vec<Message>>,
}

impl ChatLog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.master.is_empty() && self.workers.values().all(|chat| chat.is_empty())
    }

    pub fn messages(&self, worker_id: Option<&WorkerId>) -> Option<&Vec<Message>> {
        match worker_id {
            Some(id) => self.workers.get(id),
            None => Some(&self.master),
        }
    }

    /// Mutate chat messages for a worker (master if None).
    /// Will insert a new message vec if one does not exist yet for the given worker ID.
    pub fn messages_mut(&mut self, worker_id: Option<WorkerId>) -> &mut Vec<Message> {
        match worker_id {
            Some(id) => self.workers.entry(id).or_default(),
            None => &mut self.master,
        }
    }
}
