use indexmap::IndexMap;
use jiff::Timestamp;
use myte_core::acting::PlayerAction;
use myte_core::campaign::Campaign;
use myte_core::id::Id;
use myte_dm::message::Message;
use myte_dm::round::CommandRecord;
use myte_dm::session::{Awaiting, GameMode, RoundEnd};
use myte_dm::tools::WorkerId;
use myte_dm::usage::TokenUsage;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::session::transcript::{Transcript, WorkerRun};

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
    /// The campaign snapshot this checkpoint was constructed from.
    pub seed: Box<Campaign>,
    /// What the first round of this checkpoint accepts.
    pub initial: Awaiting,
    /// A list of nodes, the latest node being active.
    /// Each node is created as a self contained event applied to the checkpoint.
    pub nodes: Vec<Node>,
    /// Nodes removed by undo, in restore order: the last element comes back first.
    pub redo: Vec<Node>,
    /// Player action decision for this turn if any, used for [`myte_dm::session::Awaiting::Commit`]
    pub action: Option<PlayerAction>,
    /// The error of a round that stopped before the engine could end it: the engine
    /// did not start it, or the client failed. No node holds such a round. Not saved.
    #[serde(skip)]
    pub error: Option<String>,
}

impl Default for Checkpoint {
    fn default() -> Self {
        Self {
            created_at: Timestamp::now(),
            parent: None,
            mode: GameMode::default(),
            seed: Box::default(),
            initial: Awaiting::Message,
            nodes: Vec::new(),
            redo: Vec::new(),
            action: None,
            error: None,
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

    /// Returns the the campaign snapshot this checkpoint will use
    /// as input for agent prompts and user commands.
    pub fn active_campaign(&self) -> &Campaign {
        self.nodes
            .iter()
            .rev()
            .find_map(|n| n.campaign.as_ref())
            .unwrap_or(&self.seed)
    }

    /// What the engine currently expects as its input format for the next round.
    pub fn awaiting(&self) -> &Awaiting {
        self.nodes
            .iter()
            .rev()
            .find_map(|n| n.next.as_ref())
            .unwrap_or(&self.initial)
    }

    /// The error to show for this checkpoint: a round that stopped, or the
    /// failure that the next round recovers from.
    pub fn failure(&self) -> Option<&str> {
        self.error.as_deref().or(match self.awaiting() {
            Awaiting::Recover { failure, .. } => Some(failure.as_str()),
            _ => None,
        })
    }

    /// Append a new node to this checkpoint, clobbering any redo history.
    pub fn append_node(
        &mut self,
        author: Author,
        transcript: Option<Transcript>,
        campaign: Option<Box<Campaign>>,
        stats: Option<RoundStats>,
        round: Option<(RoundEnd, Awaiting)>,
    ) {
        let (end, next) = round.unzip();
        self.redo.clear();
        self.nodes.push(Node {
            at: jiff::Timestamp::now(),
            author,
            transcript,
            campaign,
            stats,
            end,
            next,
        });
    }

    /// Rewind the latest live node onto the redo stack. Returns false at the checkpoint root.
    /// Clears the error: it belongs to the state before the move.
    pub fn undo(&mut self) -> bool {
        self.error = None;
        match self.nodes.pop() {
            Some(node) => {
                self.redo.push(node);
                true
            }
            None => false,
        }
    }

    /// Restore the most recently undone node. Returns false when the redo stack is empty.
    /// Clears the error, as undo does.
    pub fn redo(&mut self) -> bool {
        self.error = None;
        match self.redo.pop() {
            Some(node) => {
                self.nodes.push(node);
                true
            }
            None => false,
        }
    }

    /// Master or worker chat, accumulated over every node transcript in
    /// node order. Nodes without a transcript contribute nothing.
    pub fn chat(&self, worker_id: Option<&WorkerId>) -> Vec<&Message> {
        self.nodes
            .iter()
            .filter_map(|node| node.transcript.as_ref())
            .filter_map(|transcript| transcript.messages_of(worker_id))
            .flatten()
            .collect()
    }

    /// Worker runs accumulated over every node transcript, in first-seen
    /// order. A later node replaces the entry for the same worker ID.
    pub fn workers(&self) -> IndexMap<WorkerId, &WorkerRun> {
        let mut workers = IndexMap::new();
        for node in &self.nodes {
            let Some(transcript) = node.transcript.as_ref() else {
                continue;
            };
            for (id, run) in &transcript.workers {
                workers.insert(id.clone(), run);
            }
        }
        workers
    }

    /// Command records accumulated over every node transcript, in order.
    pub fn commands(&self) -> Vec<&CommandRecord> {
        self.nodes
            .iter()
            .filter_map(|node| node.transcript.as_ref())
            .flat_map(|transcript| transcript.commands.iter())
            .collect()
    }

    /// Token stats of the most recent node that reported any, if any.
    pub fn last_stats(&self) -> Option<&RoundStats> {
        self.nodes.iter().rev().find_map(|node| node.stats.as_ref())
    }
}

/// Spawn a child of this checkpoint, using the active campaign as a seed
/// but with a fresh transcript and new game mode. The first round of the
/// child answers `initial`.
pub fn spawn_child(
    parent_id: CheckpointId,
    mode: GameMode,
    seed: Box<Campaign>,
    initial: Awaiting,
) -> Checkpoint {
    Checkpoint {
        parent: Some(parent_id),
        mode,
        seed,
        initial,
        ..Default::default()
    }
}

/// Nodes act as a boundary between actions taken in the session within a single
/// active checkpoint, storing a timestamp along with authorship, optionally a transcript and/or
/// campaign snapshot.
///
/// Full checkpoint history becomes an accumulator over each node's inner history in order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    /// When this node was created.
    pub at: jiff::Timestamp,
    /// Author of this node.
    pub author: Author,
    /// The transcript segment carried by this node, if any.
    pub transcript: Option<Transcript>,
    /// Campaign edit committed by this node, if any.
    pub campaign: Option<Box<Campaign>>,
    /// Token usage reported for this round, if the author talked to an LLM
    /// and the provider reported usage.
    pub stats: Option<RoundStats>,
    /// What state the last round ended in.
    pub end: Option<RoundEnd>,
    /// What the engine expects as input for the next round.
    pub next: Option<Awaiting>,
}

impl Node {
    pub fn message(&self) -> &'static str {
        match &self.author {
            Author::AgentRound => "Agent round",
            Author::User => "User edit",
            Author::Engine => "Engine stall",
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct RoundStats {
    /// Token usage of the master agent run.
    pub master: TokenUsage,
    /// Token usage per worker run, keyed by worker ID.
    pub workers: HashMap<WorkerId, TokenUsage>,
}

impl RoundStats {
    /// Whether any agent in the round reported usage at all.
    pub fn has_values(&self) -> bool {
        self.master.has_values() || self.workers.values().any(TokenUsage::has_values)
    }

    /// Aggregate token usage across master and workers.
    pub fn total(&self) -> TokenUsage {
        self.master
            + self
                .workers
                .values()
                .copied()
                .fold(TokenUsage::default(), |acc, usage| acc + usage)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    /// Node was authored by a completed agent round.
    AgentRound,
    /// Node was authored by the user, as a manual campaign edit.
    User,
    /// Node was authored by the engine in response to a stall, for example on stream failure.
    Engine,
}

#[cfg(test)]
mod undo_redo_tests {
    use super::*;

    #[test]
    fn undo_redo_moves_nodes_in_order() {
        let mut checkpoint = Checkpoint::default();
        assert!(!checkpoint.undo());

        checkpoint.append_node(Author::User, None, None, None, None);
        checkpoint.append_node(Author::AgentRound, None, None, None, None);

        assert!(checkpoint.undo());
        assert!(matches!(checkpoint.nodes[0].author, Author::User));
        assert!(checkpoint.undo());
        assert!(checkpoint.nodes.is_empty());
        assert_eq!(checkpoint.redo.len(), 2);

        assert!(checkpoint.redo());
        assert!(matches!(checkpoint.nodes[0].author, Author::User));
        assert!(checkpoint.redo());
        assert!(matches!(checkpoint.nodes[1].author, Author::AgentRound));
        assert!(!checkpoint.redo());
    }

    #[test]
    fn append_clobbers_redo_stack() {
        let mut checkpoint = Checkpoint::default();
        checkpoint.append_node(Author::User, None, None, None, None);
        checkpoint.undo();

        checkpoint.append_node(Author::Engine, None, None, None, None);

        assert!(checkpoint.redo.is_empty());
        assert_eq!(checkpoint.nodes.len(), 1);
        assert!(matches!(checkpoint.nodes[0].author, Author::Engine));
        assert!(!checkpoint.redo());
    }

    #[test]
    fn undo_brings_back_the_earlier_awaiting() {
        let mut checkpoint = Checkpoint {
            initial: Awaiting::Kickoff {
                stamp: "The gate.".to_string(),
            },
            ..Default::default()
        };
        checkpoint.append_node(
            Author::AgentRound,
            None,
            None,
            None,
            Some((RoundEnd::Completed { op: None }, Awaiting::Message)),
        );
        checkpoint.append_node(Author::User, None, None, None, None);
        checkpoint.append_node(
            Author::Engine,
            None,
            None,
            None,
            Some((
                RoundEnd::Failed {
                    message: "boom".to_string(),
                },
                Awaiting::Recover {
                    failure: "boom".to_string(),
                    after: Box::new(Awaiting::Message),
                },
            )),
        );
        assert!(matches!(checkpoint.awaiting(), Awaiting::Recover { .. }));

        checkpoint.undo();
        assert!(matches!(checkpoint.awaiting(), Awaiting::Message));

        checkpoint.undo();
        checkpoint.undo();
        assert!(matches!(checkpoint.awaiting(), Awaiting::Kickoff { .. }));
    }

    #[test]
    fn the_failure_is_the_stopped_round_or_the_recovery() {
        let mut checkpoint = Checkpoint::default();
        assert_eq!(checkpoint.failure(), None);

        checkpoint.append_node(
            Author::Engine,
            None,
            None,
            None,
            Some((
                RoundEnd::Failed {
                    message: "boom".to_string(),
                },
                Awaiting::Recover {
                    failure: "boom".to_string(),
                    after: Box::new(Awaiting::Message),
                },
            )),
        );
        assert_eq!(checkpoint.failure(), Some("boom"));

        checkpoint.error = Some("no engine".to_string());
        assert_eq!(checkpoint.failure(), Some("no engine"));

        checkpoint.undo();
        assert_eq!(checkpoint.failure(), None);
    }

    #[test]
    fn undo_rewinds_active_campaign_to_seed() {
        let mut checkpoint = Checkpoint::default();
        let seed = checkpoint.active_campaign() as *const Campaign;

        checkpoint.append_node(Author::User, None, Some(Box::default()), None, None);
        assert!(!std::ptr::eq(checkpoint.active_campaign(), seed));

        checkpoint.undo();
        assert!(std::ptr::eq(checkpoint.active_campaign(), seed));
    }
}
