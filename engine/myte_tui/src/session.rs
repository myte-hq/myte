use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use myte_core::campaign::Campaign;
use myte_dm::message::Message;
use myte_dm::session::{
    Author, Awaiting, GameMode, HistoryLoad, SessionOp, history_load, kickoff_context,
};
use myte_dm::tools::WorkerId;
use serde::{Deserialize, Serialize};

pub use crate::session::checkpoint::{Checkpoint, CheckpointId, NodeId, Round, RoundStats};
pub use crate::session::transcript::Transcript;
use crate::session::transcript::{context_bytes, message_bytes};

pub mod checkpoint;
pub mod transcript;

/// Session key, plain string.
pub type SessionKey = String;

/// The kickoff message of a branch that the user creates in the hub. The user can replace
/// it before the kickoff round starts.
pub const BRANCH_KICKOFF: &str = "The user opened this branch by hand. \
     Before you reply, read up on the campaign: use `search` and `inspect` on the key lore entries. \
     Then sum up where the campaign stands, and ask the user how to go on.";

/// The session facts that each prompt carries, see `PromptInput::session`.
/// The template `docs/session.md` renders them for master agents.
///
/// Each change of these facts changes the context docs, which come before the chat
/// in a request. That drops the prompt cache of the chat, so keep the facts stable
/// from round to round.
#[derive(Debug, Serialize)]
pub struct PromptFacts<'a> {
    pub checkpoint: CheckpointFacts<'a>,
}

#[derive(Debug, Serialize)]
pub struct CheckpointFacts<'a> {
    /// The stamps of the ancestors of the active checkpoint, root first.
    pub path: Vec<&'a str>,
    /// The 1-based position of the active checkpoint among its siblings, oldest first.
    pub branch: usize,
    /// The count of children of the parent. 1 for the root.
    pub branches: usize,
    /// The rounds that undo removed from the active checkpoint and redo can restore.
    /// The next round clears them.
    pub undone: usize,
    /// The size of the master history, next to the master context of the last round with
    /// one. See [`history_load`].
    pub history: HistoryLoad,
}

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
    /// The campaign file of the last export. The next export starts with it.
    #[serde(default)]
    pub export_key: Option<String>,
}

/// A clone is another session value: it gets its own identity.
impl Clone for Session {
    fn clone(&self) -> Self {
        Self {
            identity: SessionIdentity::mint(),
            tree: self.tree.clone(),
            cursor: self.cursor.clone(),
            export_key: self.export_key.clone(),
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
            export_key: None,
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

    /// What the next round on a checkpoint accepts. An unknown ID awaits nothing.
    pub fn awaiting_at(&self, id: &CheckpointId) -> &Awaiting {
        self.tree
            .get(id)
            .map_or(&checkpoint::NOTHING, Checkpoint::awaiting)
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

    /// The campaign of the round of `node` on a checkpoint, live or undone.
    /// `node == None` names the seed. `None` for an unknown checkpoint or node.
    pub fn campaign_at(
        &self,
        checkpoint: &CheckpointId,
        node: Option<&NodeId>,
    ) -> Option<&Campaign> {
        self.tree.get(checkpoint)?.campaign_at(node)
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

    /// Replace the campaign of the active checkpoint with an import node.
    /// Returns false on a locked checkpoint.
    pub fn import_campaign(&mut self, key: String, campaign: Box<Campaign>) -> bool {
        self.active_checkpoint_mut().import(key, campaign)
    }

    /// Rewind the active checkpoint by one node, and swap its input with the chat `input`.
    /// Returns false at the checkpoint root, and on a locked checkpoint.
    pub fn undo(&mut self, input: &mut String) -> bool {
        self.active_checkpoint_mut().undo(input)
    }

    /// Restore the most recently undone node on the active checkpoint, and swap its input
    /// with the chat `input`. Returns false on a locked checkpoint.
    pub fn redo(&mut self, input: &mut String) -> bool {
        self.active_checkpoint_mut().redo(input)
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

    /// See [`PromptFacts`].
    pub fn prompt_facts(&self) -> PromptFacts<'_> {
        let (id, active) = self.active_checkpoint();
        let mut path = Vec::new();
        let mut parent = active.parent.as_ref();
        while let Some(parent_id) = parent {
            let Some(checkpoint) = self.tree.get(parent_id) else {
                break;
            };
            path.extend(checkpoint.stamp());
            parent = checkpoint.parent.as_ref();
        }
        path.reverse();

        let (branch, branches) = match &active.parent {
            Some(parent_id) => {
                let siblings = self.children(parent_id);
                let position = siblings.iter().position(|sibling| *sibling == id);
                (position.map_or(1, |p| p + 1), siblings.len())
            }
            None => (1, 1),
        };

        let history = (active.chat(None).into_iter()).map(message_bytes).sum();
        let context = (active.nodes().iter().rev())
            .find_map(|node| node.round()?.transcript.context.as_ref())
            .map_or(0, context_bytes);

        PromptFacts {
            checkpoint: CheckpointFacts {
                path,
                branch,
                branches,
                undone: active
                    .undone()
                    .iter()
                    .filter(|node| node.round().is_some())
                    .count(),
                history: history_load(history, context),
            },
        }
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
    /// The `author` wrote the message. The user can replace the message when the kickoff starts.
    ///
    /// A locked checkpoint keeps its first stamp: each further child is a branch with
    /// the same stamp and context. See the checkpoints chapter of [`myte_dm::session`].
    pub fn create_checkpoint(
        &mut self,
        mode: GameMode,
        stamp: String,
        message: Option<String>,
        author: Author,
    ) {
        let parent = self.active_checkpoint_mut();
        parent.lock(stamp);
        let initial = Awaiting::Kickoff {
            context: kickoff_context(parent.chat(None)),
            message,
            author,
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
                author,
                game_mode,
            } => {
                let mode = game_mode
                    .clone()
                    .unwrap_or_else(|| self.active_game_mode().clone());
                let author = Author::Persona {
                    name: author.clone(),
                };
                self.create_checkpoint(mode, stamp.clone(), message.clone(), author);
            }
            SessionOp::Choices { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use myte_dm::message::AssistantContent;
    use myte_dm::prompt::PromptInput;
    use myte_dm::round::RoundState;
    use myte_dm::session::{Reply, RoundEnd};
    use myte_dm::templating::{self, Templates};

    use super::*;
    use crate::session::checkpoint::tests::completed;

    /// Render `docs/session.md` the way the harness renders it for a master agent.
    fn session_doc(mode: GameMode, session: serde_json::Value) -> String {
        let mut templates = Templates::new();
        templates.insert(
            "docs/session.md",
            include_str!("../../templates/docs/session.md"),
        );
        let input = PromptInput::new(
            mode,
            Awaiting::Message,
            Reply::Message {
                text: String::new(),
            },
            vec![],
            Campaign::default(),
            session,
        );
        let state = RoundState::new(Campaign::default());
        let tera = templating::create_tera_instance(&templates, &state).unwrap();
        let round_cx = templating::create_round_context(&input, None);
        tera.render(
            "docs/session.md",
            &templating::create_tera_context(&round_cx, &state),
        )
        .unwrap()
    }

    fn facts_doc(session: &Session) -> String {
        session_doc(
            session.active_game_mode().clone(),
            serde_json::to_value(session.prompt_facts()).unwrap(),
        )
    }

    const LIGHT: &str = "- History load: light. The chat of this checkpoint is short next to your docs. Your docs lead.";

    fn current(doc: &str) -> &str {
        doc.split("## Current checkpoint").nth(1).unwrap().trim()
    }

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
    fn the_session_doc_renders_with_no_session_facts() {
        let doc = session_doc(GameMode::Play, serde_json::Value::Null);
        assert_eq!(current(&doc), "- Game mode: play.");
    }

    #[test]
    fn the_session_doc_shows_the_root() {
        let doc = facts_doc(&Session::default());
        assert_eq!(
            current(&doc),
            format!("- Game mode: edit.\n- This is the root checkpoint of the session.\n{LIGHT}")
        );
    }

    #[test]
    fn the_session_doc_shows_the_path_and_the_branches() {
        let mut session = Session::default();
        let root = session.cursor.clone();
        session.append_round(said("The gate opens."));
        session.create_checkpoint(
            GameMode::Edit,
            "At the gate".to_string(),
            None,
            Author::User,
        );
        session.append_round(said("The hall is dark."));
        session.create_checkpoint(
            GameMode::Play,
            "In the hall".to_string(),
            None,
            Author::User,
        );
        session.move_cursor(&root);
        session.create_checkpoint(
            GameMode::Edit,
            "At the gate".to_string(),
            None,
            Author::User,
        );

        let doc = facts_doc(&session);
        assert_eq!(
            current(&doc),
            format!(
                "- Game mode: edit.\n\
                 - Path from the root: At the gate > (this checkpoint)\n\
                 - The parent has 2 branches. This is branch 2, by age.\n{LIGHT}"
            )
        );
    }

    #[test]
    fn the_session_doc_shows_undone_rounds_until_the_next_round() {
        let mut session = Session::default();
        session.append_round(said("The gate opens."));
        session.append_round(said("The gate closes."));
        session.undo(&mut String::new());
        session.undo(&mut String::new());

        let doc = facts_doc(&session);
        assert!(current(&doc).contains(
            "- Just before this round, the user undid 2 round(s) of this checkpoint. \
             The user may want a different result.\n"
        ));

        session.append_round(said("The gate stays shut."));
        assert!(!facts_doc(&session).contains("undid"));
    }

    #[test]
    fn the_session_doc_names_the_history_load_against_the_last_context() {
        use myte_dm::session::HISTORY_BASE;

        let load = |session: &Session| {
            let doc = facts_doc(session);
            let line = current(&doc).lines().last().unwrap().to_string();
            line.split('.').next().unwrap().to_string()
        };
        let mut session = Session::default();
        session.append_round(said(&"a".repeat(HISTORY_BASE)));
        assert_eq!(load(&session), "- History load: medium");

        let mut round = said("b");
        round.transcript.context = Some(crate::state::streaming::tests::context(
            "Lore Master",
            &"c".repeat(4 * HISTORY_BASE),
        ));
        session.append_round(round);
        assert_eq!(load(&session), "- History load: light");

        session.append_round(said(&"d".repeat(10 * HISTORY_BASE)));
        assert_eq!(load(&session), "- History load: loaded");
        session.append_round(said(&"e".repeat(20 * HISTORY_BASE)));
        assert_eq!(load(&session), "- History load: bloated");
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
            Author::User,
        );

        let (child_id, child) = session.active_checkpoint();
        assert_eq!(child.parent.as_ref(), Some(&root));
        assert!(matches!(child.mode, GameMode::Play));
        assert!(child.nodes().is_empty());
        assert!(matches!(
            session.awaiting(),
            Awaiting::Kickoff { context, message, author: Author::User }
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
        session.create_checkpoint(GameMode::Edit, "Done".to_string(), None, Author::User);
        let child = session.cursor.clone();

        assert_eq!(session.children(&root), vec![&child]);
        assert_eq!(session.root(), &root);

        assert!(session.move_cursor(&root));
        assert!(session.active_locked());
        assert!(!session.undo(&mut String::new()));
        assert_eq!(session.active_checkpoint().1.rounds().count(), 1);
    }

    #[test]
    fn a_branch_keeps_the_first_stamp_and_context() {
        let mut session = Session::default();
        let root = session.cursor.clone();
        session.append_round(said("The gate opens."));
        session.create_checkpoint(
            GameMode::Edit,
            "At the gate".to_string(),
            None,
            Author::User,
        );
        session.move_cursor(&root);

        session.create_checkpoint(GameMode::Edit, "Elsewhere".to_string(), None, Author::User);

        assert_eq!(session.children(&root).len(), 2);
        assert_eq!(session.tree[&root].stamp(), Some("At the gate"));
        assert!(matches!(
            session.awaiting(),
            Awaiting::Kickoff { context, message: None, .. } if context == "The gate opens."
        ));
    }

    #[test]
    fn a_checkpoint_op_opens_a_child_in_the_parent_mode() {
        let mut session = Session::default();
        let op = SessionOp::Checkpoint {
            stamp: "At the gate".to_string(),
            message: None,
            author: "Lore Master".to_string(),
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
