use indexmap::IndexMap;
use myte_dm::message::Message;
use myte_dm::round::CommandRecord;
use myte_dm::tools::WorkerId;
use serde::{Deserialize, Serialize};

/// Container storing everyhing gathered from a single harness prompt run.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Transcript {
    /// Main chat with the master agent.
    pub chat: Vec<Message>,
    /// Worker run data, including message output.
    pub workers: IndexMap<WorkerId, WorkerRun>,
    /// Commands invoked by any agent for this round.
    pub commands: Vec<CommandRecord>,
}

impl Transcript {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.chat.is_empty() && self.workers.values().all(|run| run.messages.is_empty())
    }

    pub fn messages_of(&self, worker_id: Option<&WorkerId>) -> Option<&Vec<Message>> {
        match worker_id {
            Some(id) => self.workers.get(id).map(|w| &w.messages),
            None => Some(&self.chat),
        }
    }

    /// Mutate the message vec for a worker (master if None).
    /// Inserts a bare worker run if none exists for the given worker ID;
    /// `WorkerStart` events own the metadata and fill it in.
    pub fn messages_of_mut(&mut self, worker_id: Option<WorkerId>) -> &mut Vec<Message> {
        match worker_id {
            Some(id) => &mut self.workers.entry(id).or_default().messages,
            None => &mut self.chat,
        }
    }

    pub fn clear(&mut self) {
        self.chat.clear();
        self.workers.clear();
        self.commands.clear();
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorkerRun {
    pub name: String,
    pub title: String,
    pub prompt: String,
    pub parent: Option<WorkerId>,
    pub messages: Vec<Message>,
}
