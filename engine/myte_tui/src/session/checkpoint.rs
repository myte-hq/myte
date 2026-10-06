use indexmap::IndexMap;
use jiff::Timestamp;
use myte_core::campaign::Campaign;
use myte_core::id::Id;
use myte_dm::acting::PlayerAction;
use myte_dm::message::Message;
use myte_dm::round::CommandRecord;
use myte_dm::tools::WorkerId;
use serde::{Deserialize, Serialize};

/// Checkpoint identifier, unique within a session.
pub type CheckpointId = Id<Checkpoint>;

/// A checkpoint is a discrete step in the session where an user prompt or action triggers
/// a new checkpoint to be child of the current, allowing to rewind to before key decisions or
/// creative/descructive campaign commands.
/// A checkpoint represents either a gameplay seat turn or an edit-mode point of undo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Checkpoint {
    /// Creation timestamp.
    pub created_at: jiff::Timestamp,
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

impl Default for Checkpoint {
    fn default() -> Self {
        Self {
            created_at: Timestamp::now(),
            parent: None,
            mode: GameMode::default(),
            seed: Box::default(),
            edited: None,
            chat: ChatLog::default(),
            action: None,
            command_log: Vec::new(),
            workers: IndexMap::new(),
        }
    }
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

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub enum GameMode {
    #[default]
    Edit,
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
