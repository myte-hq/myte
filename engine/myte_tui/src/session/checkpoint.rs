use indexmap::IndexMap;
use jiff::Timestamp;
use myte_core::campaign::Campaign;
use myte_core::id::Id;
use myte_dm::message::Message;
use myte_dm::round::CommandRecord;
use myte_dm::session::{Author, Awaiting, GameMode, RoundEnd};
use myte_dm::tools::WorkerId;
use myte_dm::usage::TokenUsage;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::session::transcript::{Transcript, WorkerRun};

/// Checkpoint identifier, unique within a session.
pub type CheckpointId = Id<Checkpoint>;

/// Node identifier, unique within a session. A node keeps its ID through undo and redo.
pub type NodeId = Id<Node>;

/// What a stamped checkpoint awaits.
pub(crate) static NOTHING: Awaiting = Awaiting::Nothing;

/// A node of the session tree. A new checkpoint marks a point to rewind to: before a key
/// decision, a destructive campaign edit, a mode switch or the next seat turn.
/// See the backend chapter of `myte_docs`.
///
/// The seed and the nodes are private: they never change after they are made.
/// The render caches key their lines by node ID and rely on this.
/// Undo and redo move whole nodes, and a new node always gets a new ID.
/// The one exception is [`Round::input`]: undo and redo swap it with the chat input.
/// No view renders it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Checkpoint {
    /// Creation timestamp.
    pub created_at: jiff::Timestamp,
    /// The checkpoint this one was born from. `None` only for the session root.
    pub parent: Option<CheckpointId>,
    /// Game mode enabled for this checkpoint.
    pub mode: GameMode,
    /// The campaign snapshot this checkpoint was constructed from.
    seed: Box<Campaign>,
    /// What the first round of this checkpoint accepts: the kickoff that opened it.
    pub initial: Awaiting,
    /// A list of nodes, the latest node being active.
    /// Each node is created as a self contained event applied to the checkpoint.
    nodes: Vec<Node>,
    /// Nodes removed by undo, in restore order: the last element comes back first.
    /// A lock keeps them on record for the Dungeon Doctor. Redo restores them again only
    /// after undo removes the lock.
    redo: Vec<Node>,
}

impl Default for Checkpoint {
    fn default() -> Self {
        Self {
            created_at: Timestamp::now(),
            parent: None,
            mode: GameMode::default(),
            seed: Box::default(),
            initial: Awaiting::Kickoff {
                context: String::new(),
                message: Some(
                    "Introduce the user to Myte in this newly created empty session.".to_string(),
                ),
                author: Author::Engine,
            },
            nodes: Vec::new(),
            redo: Vec::new(),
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

    /// The live nodes of this checkpoint, in order.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// The nodes that redo can restore. The last element comes back first.
    pub fn undone(&self) -> &[Node] {
        &self.redo
    }

    /// The round nodes of this checkpoint, in order.
    pub fn rounds(&self) -> impl DoubleEndedIterator<Item = &Round> {
        self.nodes.iter().filter_map(Node::round)
    }

    /// Returns the the campaign snapshot this checkpoint will use
    /// as input for agent prompts and user commands.
    pub fn active_campaign(&self) -> &Campaign {
        self.nodes
            .iter()
            .rev()
            .find_map(Node::campaign)
            .unwrap_or(&self.seed)
    }

    /// The node whose campaign [`Checkpoint::active_campaign`] returns.
    /// `None` when it returns the seed.
    pub fn active_campaign_node(&self) -> Option<&NodeId> {
        self.nodes
            .iter()
            .rev()
            .find(|node| node.campaign().is_some())
            .map(|node| &node.id)
    }

    /// The campaign of `node`, live or undone. `node == None` names the seed.
    /// `None` when no node of this checkpoint has that ID and a campaign.
    pub fn campaign_at(&self, node: Option<&NodeId>) -> Option<&Campaign> {
        let Some(node) = node else {
            return Some(&self.seed);
        };
        (self.nodes.iter().chain(&self.redo))
            .find(|candidate| &candidate.id == node)
            .and_then(Node::campaign)
    }

    /// `true` when `node` is on the redo stack.
    pub fn is_undone(&self, node: &NodeId) -> bool {
        self.redo.iter().any(|candidate| &candidate.id == node)
    }

    /// What the engine currently expects as its input format for the next round.
    /// A stamped checkpoint awaits nothing. An import or a fault keeps the `Awaiting`
    /// of the node before it.
    pub fn awaiting(&self) -> &Awaiting {
        let last = (self.nodes.iter().rev())
            .map(|node| &node.kind)
            .find(|kind| !kind.is_passive());
        match last {
            None => &self.initial,
            Some(NodeKind::Round(round)) => &round.next,
            Some(NodeKind::Lock { .. }) => &NOTHING,
            Some(NodeKind::Import { .. } | NodeKind::Fault { .. }) => {
                unreachable!("passive nodes are skipped")
            }
        }
    }

    /// The stamp of the lock node that ends this checkpoint. `None` with no lock node.
    ///
    /// A checkpoint with children is locked, see [`crate::session::Session::is_locked`].
    /// A locked checkpoint is always stamped. A stamped checkpoint with no children is closed:
    /// it takes no new node, and undo removes the lock node.
    pub fn stamp(&self) -> Option<&str> {
        match self.nodes.last().map(|node| &node.kind) {
            Some(NodeKind::Lock { stamp }) => Some(stamp),
            _ => None,
        }
    }

    fn is_stamped(&self) -> bool {
        self.stamp().is_some()
    }

    /// The error to show for this checkpoint: the fault of a round that stopped, or the
    /// failure that the next round recovers from. A stamped checkpoint shows none.
    pub fn failure(&self) -> Option<&str> {
        if self.is_stamped() {
            return None;
        }
        self.last_failure()
    }

    /// The error of the last node that is a fault or a round: the fault, or the failure
    /// of the round. An import or a lock does not hide it.
    pub fn last_failure(&self) -> Option<&str> {
        let last = (self.nodes.iter().rev())
            .map(|node| &node.kind)
            .find(|kind| matches!(kind, NodeKind::Round(..) | NodeKind::Fault { .. }));
        match last? {
            NodeKind::Fault { message } => Some(message),
            NodeKind::Round(round) => match &round.end {
                RoundEnd::Failed { message, .. } => Some(message),
                _ => None,
            },
            NodeKind::Import { .. } | NodeKind::Lock { .. } => None,
        }
    }

    /// Append a round node, clobbering any redo history.
    /// Returns false on a stamped checkpoint.
    pub fn append_round(&mut self, round: Round) -> bool {
        self.push(NodeKind::Round(Box::new(round)))
    }

    /// Append an import node: `campaign` replaces the active campaign. Undo brings back the
    /// campaign from before. Returns false on a stamped checkpoint.
    pub fn import(&mut self, key: String, campaign: Box<Campaign>) -> bool {
        self.push(NodeKind::Import { key, campaign })
    }

    /// Append a fault node: a round that stopped before the engine could end it.
    /// The chat, the campaign and the `Awaiting` stay as they are, and redo keeps its nodes.
    /// Returns false on a stamped checkpoint.
    pub fn fault(&mut self, message: String) -> bool {
        self.push(NodeKind::Fault { message })
    }

    /// Lock this checkpoint with a stamp. Returns false when it is stamped already:
    /// a checkpoint keeps its stamp. The undone nodes stay on record.
    pub fn lock(&mut self, stamp: String) -> bool {
        self.push(NodeKind::Lock { stamp })
    }

    /// Only a round or an import clears the redo stack.
    fn push(&mut self, kind: NodeKind) -> bool {
        if self.is_stamped() {
            return false;
        }
        if matches!(kind, NodeKind::Round(..) | NodeKind::Import { .. }) {
            self.redo.clear();
        }
        self.nodes.push(Node {
            id: NodeId::mint(),
            at: Timestamp::now(),
            kind,
        });
        true
    }

    /// Rewind the latest live node onto the redo stack, and swap its [`Round::input`] with
    /// `input`. Returns false at the checkpoint root.
    ///
    /// Undo of a lock node drops it: redo cannot bring back a lock with no child. The caller
    /// must refuse undo on a checkpoint with children, see [`crate::session::Session::undo`].
    pub fn undo(&mut self, input: &mut String) -> bool {
        match self.nodes.pop() {
            Some(Node {
                kind: NodeKind::Lock { .. },
                ..
            }) => true,
            Some(mut node) => {
                node.swap_input(input);
                self.redo.push(node);
                true
            }
            None => false,
        }
    }

    /// Restore the most recently undone node, and swap its [`Round::input`] with `input`.
    /// Returns false when the redo stack is empty, and on a stamped checkpoint.
    pub fn redo(&mut self, input: &mut String) -> bool {
        if self.is_stamped() {
            return false;
        }
        match self.redo.pop() {
            Some(mut node) => {
                node.swap_input(input);
                self.nodes.push(node);
                true
            }
            None => false,
        }
    }

    /// Master or worker chat, accumulated over every round transcript in node order.
    pub fn chat(&self, worker_id: Option<&WorkerId>) -> Vec<&Message> {
        self.rounds()
            .filter_map(|round| round.transcript.messages_of(worker_id))
            .flatten()
            .collect()
    }

    /// Worker runs accumulated over every round transcript, in first-seen
    /// order. A later round replaces the entry for the same worker ID.
    pub fn workers(&self) -> IndexMap<WorkerId, &WorkerRun> {
        let mut workers = IndexMap::new();
        for round in self.rounds() {
            for (id, run) in &round.transcript.workers {
                workers.insert(id.clone(), run);
            }
        }
        workers
    }

    /// Command records accumulated over every round transcript, in order.
    pub fn commands(&self) -> Vec<&CommandRecord> {
        self.rounds()
            .flat_map(|round| round.transcript.commands.iter())
            .collect()
    }

    /// Token stats of the most recent round that reported any, if any.
    pub fn last_stats(&self) -> Option<&RoundStats> {
        self.rounds().rev().find_map(|round| round.stats.as_ref())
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

/// One step on a checkpoint. The chat, campaign and `Awaiting` of a checkpoint
/// accumulate over its nodes in order.
///
/// A node is read-only once made: the fields are private, and the getters lend shared
/// references only. So a [`Round`] inside a node cannot change either.
/// Only undo and redo swap [`Round::input`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    id: NodeId,
    /// When this node was created.
    at: jiff::Timestamp,
    kind: NodeKind,
}

impl Node {
    /// Unique within a session. The node keeps it through undo and redo.
    pub fn id(&self) -> &NodeId {
        &self.id
    }

    /// When this node was created.
    pub fn at(&self) -> jiff::Timestamp {
        self.at
    }

    pub fn kind(&self) -> &NodeKind {
        &self.kind
    }

    pub fn round(&self) -> Option<&Round> {
        match &self.kind {
            NodeKind::Round(round) => Some(round),
            NodeKind::Lock { .. } | NodeKind::Import { .. } | NodeKind::Fault { .. } => None,
        }
    }

    /// The campaign that this node sets: the edit of a round, or an import.
    pub fn campaign(&self) -> Option<&Campaign> {
        match &self.kind {
            NodeKind::Round(round) => round.campaign.as_deref(),
            NodeKind::Import { campaign, .. } => Some(campaign),
            NodeKind::Lock { .. } | NodeKind::Fault { .. } => None,
        }
    }

    /// Only a round holds an input. Other nodes leave `input` as it is.
    fn swap_input(&mut self, input: &mut String) {
        if let NodeKind::Round(round) = &mut self.kind {
            std::mem::swap(&mut round.input, input);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NodeKind {
    /// A round that the engine ended.
    Round(Box<Round>),
    /// The stamp that closed the checkpoint. Always the last node: nothing appends after it.
    /// Undo removes it only when the checkpoint has no children left. Redo cannot restore it.
    Lock { stamp: String },
    /// A campaign that the user imported from the campaign file `key`. It replaces the
    /// active campaign. The chat and the `Awaiting` stay as they are.
    Import {
        key: String,
        campaign: Box<Campaign>,
    },
    /// A round that stopped before the engine could end it: the engine did not start it,
    /// or the client failed. Nothing of the round commits. The chat and the `Awaiting`
    /// stay as they are.
    Fault { message: String },
}

impl NodeKind {
    /// A passive node keeps the `Awaiting` of the node before it.
    fn is_passive(&self) -> bool {
        matches!(self, NodeKind::Import { .. } | NodeKind::Fault { .. })
    }
}

/// One round on a checkpoint, as the engine ended it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Round {
    /// Everything the round gathered.
    pub transcript: Transcript,
    /// The campaign edit the round committed, if any.
    pub campaign: Option<Box<Campaign>>,
    /// Token usage reported for this round, if the provider reported usage.
    pub stats: Option<RoundStats>,
    /// How the round ended.
    pub end: RoundEnd,
    /// What the next round accepts.
    pub next: Awaiting,
    /// The chat input text on the far side of this round. On a live round, it is the text
    /// from just before the round started. On an undone round, it is the text from just
    /// before the undo.
    pub input: String,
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

#[cfg(test)]
impl Checkpoint {
    /// Move each timestamp that is less than an hour old two hours back. Past the first
    /// minute, age labels leave out the seconds, so two draws in a row show the same ages.
    /// A timestamp moves only once, so a node keeps its content between two calls.
    pub fn backdate(&mut self) {
        let now = Timestamp::now();
        let shift = |at: &mut Timestamp| {
            if now.duration_since(*at) < jiff::SignedDuration::from_hours(1) {
                *at -= jiff::SignedDuration::from_hours(2);
            }
        };
        shift(&mut self.created_at);
        for node in self.nodes.iter_mut().chain(self.redo.iter_mut()) {
            shift(&mut node.at);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A round with an empty transcript and no campaign edit.
    pub(crate) fn round(end: RoundEnd, next: Awaiting) -> Round {
        Round {
            transcript: Transcript::default(),
            campaign: None,
            stats: None,
            end,
            next,
            input: String::new(),
        }
    }

    pub(crate) fn completed() -> Round {
        round(RoundEnd::Completed { op: None }, Awaiting::Message)
    }

    fn failed(after: &Awaiting) -> Round {
        let end = RoundEnd::Failed {
            message: "boom".to_string(),
            cause: myte_dm::session::FailureCause::Transient,
        };
        let next = after.next(&end);
        round(end, next)
    }

    #[test]
    fn undo_redo_moves_nodes_in_order() {
        let mut checkpoint = Checkpoint::default();
        assert!(!checkpoint.undo(&mut String::new()));

        checkpoint.append_round(completed());
        checkpoint.append_round(failed(&Awaiting::Message));

        assert!(checkpoint.undo(&mut String::new()));
        assert_eq!(checkpoint.nodes().len(), 1);
        assert!(checkpoint.undo(&mut String::new()));
        assert!(checkpoint.nodes().is_empty());
        assert_eq!(checkpoint.undone().len(), 2);

        assert!(checkpoint.redo(&mut String::new()));
        assert!(matches!(checkpoint.awaiting(), Awaiting::Message));
        assert!(checkpoint.redo(&mut String::new()));
        assert!(matches!(checkpoint.awaiting(), Awaiting::Recover { .. }));
        assert!(!checkpoint.redo(&mut String::new()));
    }

    #[test]
    fn undo_and_redo_swap_the_input() {
        let mut checkpoint = Checkpoint::default();
        checkpoint.append_round(Round {
            input: "first".to_string(),
            ..completed()
        });
        checkpoint.append_round(Round {
            input: "second".to_string(),
            ..completed()
        });

        let mut input = "draft".to_string();
        assert!(checkpoint.undo(&mut input));
        assert_eq!(input, "second");
        assert!(checkpoint.undo(&mut input));
        assert_eq!(input, "first");
        assert!(!checkpoint.undo(&mut input));
        assert_eq!(input, "first");

        assert!(checkpoint.redo(&mut input));
        assert_eq!(input, "second");
        assert!(checkpoint.redo(&mut input));
        assert_eq!(input, "draft");
        assert_eq!(checkpoint.rounds().last().unwrap().input, "second");
    }

    #[test]
    fn append_clobbers_redo_stack() {
        let mut checkpoint = Checkpoint::default();
        checkpoint.append_round(completed());
        checkpoint.undo(&mut String::new());

        checkpoint.append_round(failed(&Awaiting::Message));

        assert!(checkpoint.undone().is_empty());
        assert_eq!(checkpoint.nodes().len(), 1);
        assert!(matches!(
            checkpoint.rounds().next().map(|round| &round.end),
            Some(RoundEnd::Failed { .. })
        ));
        assert!(!checkpoint.redo(&mut String::new()));
    }

    #[test]
    fn undo_brings_back_the_earlier_awaiting() {
        let mut checkpoint = Checkpoint::default();
        checkpoint.append_round(completed());
        checkpoint.append_round(completed());
        checkpoint.append_round(failed(&Awaiting::Message));
        assert!(matches!(checkpoint.awaiting(), Awaiting::Recover { .. }));

        checkpoint.undo(&mut String::new());
        assert!(matches!(checkpoint.awaiting(), Awaiting::Message));

        checkpoint.undo(&mut String::new());
        checkpoint.undo(&mut String::new());
        assert!(matches!(checkpoint.awaiting(), Awaiting::Kickoff { .. }));
    }

    #[test]
    fn the_failure_is_the_stopped_round_or_the_recovery() {
        let mut checkpoint = Checkpoint::default();
        assert_eq!(checkpoint.failure(), None);

        checkpoint.append_round(failed(&Awaiting::Message));
        assert_eq!(checkpoint.failure(), Some("boom"));

        assert!(checkpoint.fault("no engine".to_string()));
        assert_eq!(checkpoint.failure(), Some("no engine"));
        checkpoint.import("saved".to_string(), Box::default());
        assert_eq!(checkpoint.failure(), Some("no engine"));

        checkpoint.undo(&mut String::new());
        checkpoint.undo(&mut String::new());
        assert_eq!(checkpoint.failure(), Some("boom"));
        checkpoint.undo(&mut String::new());
        assert_eq!(checkpoint.failure(), None);
    }

    #[test]
    fn a_fault_keeps_the_awaiting_and_the_redo_stack() {
        let mut checkpoint = Checkpoint::default();
        checkpoint.append_round(Round {
            input: "first".to_string(),
            ..completed()
        });
        checkpoint.append_round(completed());
        checkpoint.undo(&mut String::new());

        let mut input = "draft".to_string();
        assert!(checkpoint.fault("no engine".to_string()));
        assert!(matches!(checkpoint.awaiting(), Awaiting::Message));
        assert_eq!(checkpoint.undone().len(), 1);
        assert!(checkpoint.chat(None).is_empty());

        assert!(checkpoint.undo(&mut input));
        assert_eq!(input, "draft");
        assert_eq!(checkpoint.undone().len(), 2);
    }

    #[test]
    fn a_lock_hides_the_failure_but_keeps_the_last_failure() {
        let mut checkpoint = Checkpoint::default();
        checkpoint.append_round(failed(&Awaiting::Message));
        checkpoint.lock("Broken".to_string());
        assert_eq!(checkpoint.failure(), None);
        assert_eq!(checkpoint.last_failure(), Some("boom"));
    }

    #[test]
    fn a_fault_survives_a_save() {
        let mut checkpoint = Checkpoint::default();
        checkpoint.fault("no engine".to_string());
        let json = serde_json::to_string(&checkpoint).unwrap();
        let loaded: Checkpoint = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.failure(), Some("no engine"));
    }

    #[test]
    fn undo_rewinds_active_campaign_to_seed() {
        let mut checkpoint = Checkpoint::default();
        let seed = checkpoint.active_campaign() as *const Campaign;

        checkpoint.append_round(Round {
            campaign: Some(Box::default()),
            ..completed()
        });
        assert!(!std::ptr::eq(checkpoint.active_campaign(), seed));

        checkpoint.undo(&mut String::new());
        assert!(std::ptr::eq(checkpoint.active_campaign(), seed));
    }

    #[test]
    fn campaign_at_finds_the_seed_live_and_undone_nodes() {
        let mut checkpoint = Checkpoint::default();
        let seed = checkpoint.campaign_at(None).unwrap() as *const Campaign;
        assert!(std::ptr::eq(checkpoint.active_campaign(), seed));

        checkpoint.append_round(Round {
            campaign: Some(Box::default()),
            ..completed()
        });
        checkpoint.append_round(completed());
        let edit = checkpoint.active_campaign_node().unwrap().clone();
        let plain = checkpoint.nodes()[1].id().clone();
        assert!(checkpoint.campaign_at(Some(&edit)).is_some());
        assert!(checkpoint.campaign_at(Some(&plain)).is_none());
        assert!(!checkpoint.is_undone(&edit));

        checkpoint.undo(&mut String::new());
        checkpoint.undo(&mut String::new());
        assert!(checkpoint.campaign_at(Some(&edit)).is_some());
        assert!(checkpoint.is_undone(&edit));

        checkpoint.append_round(completed());
        assert!(checkpoint.campaign_at(Some(&edit)).is_none());
        assert!(!checkpoint.is_undone(&edit));
    }

    #[test]
    fn an_import_replaces_the_campaign_until_undo() {
        let mut checkpoint = Checkpoint::default();
        checkpoint.append_round(Round {
            campaign: Some(Box::default()),
            ..completed()
        });
        let edit = checkpoint.active_campaign() as *const Campaign;

        let mut imported = Campaign::default();
        imported.brief.title = Some("Imported".to_string().into());
        assert!(checkpoint.import("saved".to_string(), Box::new(imported)));
        assert_eq!(checkpoint.active_campaign().title(), Some("Imported"));
        let import = checkpoint.active_campaign_node().unwrap().clone();
        assert_eq!(&import, checkpoint.nodes()[1].id());
        assert!(checkpoint.campaign_at(Some(&import)).is_some());

        let mut input = "draft".to_string();
        assert!(checkpoint.undo(&mut input));
        assert_eq!(input, "draft");
        assert!(std::ptr::eq(checkpoint.active_campaign(), edit));
        assert!(checkpoint.is_undone(&import));

        assert!(checkpoint.redo(&mut input));
        assert_eq!(checkpoint.active_campaign().title(), Some("Imported"));
    }

    #[test]
    fn an_import_keeps_the_awaiting_and_a_round_edit_replaces_it() {
        let mut checkpoint = Checkpoint::default();
        assert!(checkpoint.import("saved".to_string(), Box::default()));
        assert!(matches!(checkpoint.awaiting(), Awaiting::Kickoff { .. }));

        checkpoint.append_round(failed(&Awaiting::Message));
        checkpoint.import("saved".to_string(), Box::default());
        assert!(matches!(checkpoint.awaiting(), Awaiting::Recover { .. }));
        assert_eq!(checkpoint.failure(), Some("boom"));

        checkpoint.append_round(Round {
            campaign: Some(Box::default()),
            ..completed()
        });
        assert_eq!(
            checkpoint.active_campaign_node(),
            Some(checkpoint.nodes()[3].id())
        );
    }

    #[test]
    fn a_locked_checkpoint_refuses_an_import() {
        let mut checkpoint = Checkpoint::default();
        checkpoint.lock("Done".to_string());
        assert!(!checkpoint.import("saved".to_string(), Box::default()));
        assert_eq!(checkpoint.nodes().len(), 1);
    }

    #[test]
    fn a_lock_closes_the_checkpoint() {
        let mut checkpoint = Checkpoint::default();
        checkpoint.append_round(completed());
        checkpoint.undo(&mut String::new());
        assert_eq!(checkpoint.stamp(), None);

        assert!(checkpoint.lock("At the gate".to_string()));
        assert_eq!(checkpoint.undone().len(), 1);
        assert_eq!(checkpoint.stamp(), Some("At the gate"));
        assert!(matches!(checkpoint.awaiting(), Awaiting::Nothing));

        assert!(!checkpoint.lock("Elsewhere".to_string()));
        assert!(!checkpoint.append_round(completed()));
        assert!(!checkpoint.redo(&mut String::new()));
        assert_eq!(checkpoint.stamp(), Some("At the gate"));
        assert_eq!(checkpoint.nodes().len(), 1);
    }

    #[test]
    fn undo_drops_the_lock_and_gives_back_the_redo_stack() {
        let mut checkpoint = Checkpoint::default();
        checkpoint.append_round(completed());
        checkpoint.undo(&mut String::new());
        checkpoint.lock("At the gate".to_string());

        let mut input = "draft".to_string();
        assert!(checkpoint.undo(&mut input));
        assert_eq!(input, "draft");
        assert_eq!(checkpoint.stamp(), None);
        assert!(checkpoint.nodes().is_empty());
        assert_eq!(checkpoint.undone().len(), 1);
        assert!(matches!(checkpoint.awaiting(), Awaiting::Kickoff { .. }));

        assert!(checkpoint.redo(&mut input));
        assert!(
            !checkpoint.redo(&mut input),
            "redo never brings back the lock"
        );
        assert_eq!(checkpoint.stamp(), None);
        assert!(checkpoint.append_round(completed()));
    }
}
