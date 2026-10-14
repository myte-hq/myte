use indexmap::IndexMap;
use myte_dm::message::Message;
use myte_dm::round::{AgentContext, CommandRecord};
use myte_dm::tools::WorkerId;
use serde::{Deserialize, Serialize};

/// Everything a single round gathered.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Transcript {
    /// Main chat with the master agent.
    pub chat: Vec<Message>,
    /// Worker run data, including message output.
    pub workers: IndexMap<WorkerId, WorkerRun>,
    /// Commands invoked by any agent for this round.
    pub commands: Vec<CommandRecord>,
    /// The rendered context of the master agent. Sessions from before this field have none.
    #[serde(default)]
    pub context: Option<AgentContext>,
}

impl Transcript {
    pub fn messages_of(&self, worker_id: Option<&WorkerId>) -> Option<&Vec<Message>> {
        match worker_id {
            Some(id) => self.workers.get(id).map(|w| &w.messages),
            None => Some(&self.chat),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorkerRun {
    pub name: String,
    pub title: String,
    pub prompt: String,
    pub parent: Option<WorkerId>,
    pub messages: Vec<Message>,
    /// The rendered context of the worker agent. Sessions from before this field have none.
    #[serde(default)]
    pub context: Option<AgentContext>,
}
