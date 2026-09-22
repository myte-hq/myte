use indexmap::IndexMap;
use myte_core::campaign::Campaign;
use myte_dm::acting::PlayerAction;
use myte_dm::message::Message;
use myte_dm::prompt::CommandLogEntry;
use myte_dm::tools::WorkerId;
use nonempty::NonEmpty;
use serde::{Deserialize, Serialize};

pub const DEFAULT_SESSION_KEY: &str = "default";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    /// String key to use when saving this session.
    pub key: String,
    /// Optional session title, separate from campaign title.
    pub title: Option<String>,
    /// Game mode as a flip toggle (TODO: Replace)
    pub mode: GameMode,
    /// Rounds with turns (TODO: Turns only, rounds as a concept within campaign combat turns
    pub rounds: NonEmpty<Round>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub enum GameMode {
    #[default]
    Edit,
}

impl Default for Session {
    fn default() -> Self {
        Session::new(
            DEFAULT_SESSION_KEY.to_string(),
            GameMode::Edit,
            Box::default(),
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Round {
    pub turns: NonEmpty<Turn>,
}

impl Round {
    pub fn new(campaign: Box<Campaign>) -> Self {
        Self {
            turns: nonempty::nonempty![Turn::new(campaign)],
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Turn {
    /// The campaign snapshot this turn was constructed from
    pub seed: Box<Campaign>,
    /// A snapshot with all user-initiated campaign edits made while this turn is current
    pub edited: Option<Box<Campaign>>,
    /// History for the normal turn chat (action assistant + dungeon master)
    pub play_chat: ChatLog,
    /// History for when edit mode is enabled (= edit context cleared every turn)
    pub edit_chat: ChatLog,
    /// Player action decision for this turn if any, used for [`myte_dm::prompt::PromptMode::Commit`]
    pub action: Option<PlayerAction>,
    /// List of commands ran by DM this turn.
    pub command_log: Vec<CommandLogEntry>,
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

    pub fn messages(&self, worker_id: Option<WorkerId>) -> Option<&Vec<Message>> {
        match worker_id {
            Some(id) => self.workers.get(&id),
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

impl Turn {
    pub fn new(seed: Box<Campaign>) -> Self {
        Turn {
            seed,
            edited: None,
            play_chat: ChatLog::new(),
            edit_chat: ChatLog::new(),
            action: None,
            command_log: Vec::new(),
        }
    }
}

impl Session {
    pub fn new(key: String, mode: GameMode, seed: Box<Campaign>) -> Self {
        Session {
            key,
            title: None,
            mode,
            rounds: nonempty::nonempty![Round::new(seed)],
        }
    }

    pub fn is_empty(&self) -> bool {
        let turn = self.active_turn();
        self.rounds.len() == 1
            && self.active_round().turns.len() == 1
            && turn.edited.is_none()
            && turn.play_chat.is_empty()
            && turn.edit_chat.is_empty()
            && turn.command_log.is_empty()
    }

    pub fn active_campaign(&self) -> &Campaign {
        self.active_turn()
            .edited
            .as_ref()
            .unwrap_or(&self.active_turn().seed)
    }

    pub fn active_round(&self) -> &Round {
        self.rounds.last()
    }

    pub fn active_round_mut(&mut self) -> &mut Round {
        self.rounds.last_mut()
    }

    pub fn active_turn(&self) -> &Turn {
        self.active_round().turns.last()
    }

    pub fn active_turn_mut(&mut self) -> &mut Turn {
        self.active_round_mut().turns.last_mut()
    }

    pub fn active_chat_history(&self, worker_id: Option<WorkerId>) -> &[Message] {
        let active_turn = self.active_turn();
        match self.mode {
            GameMode::Edit => active_turn
                .edit_chat
                .messages(worker_id)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        }
    }

    pub fn active_chat_history_mut(&mut self, worker_id: Option<WorkerId>) -> &mut Vec<Message> {
        let active_turn = self.active_turn_mut();
        match self.mode {
            GameMode::Edit => active_turn.edit_chat.messages_mut(worker_id),
        }
    }

    pub fn set_campaign(&mut self, campaign: Box<Campaign>) {
        let mode = match self.mode {
            GameMode::Edit => SetCampaignMode::Edit,
        };
        match mode {
            SetCampaignMode::NewTurn => self.active_round_mut().turns.push(Turn::new(campaign)),
            SetCampaignMode::NewRound => self.rounds.push(Round::new(campaign)),
            SetCampaignMode::Edit => self.active_turn_mut().edited = Some(campaign),
        }
    }
}

enum SetCampaignMode {
    NewTurn,
    NewRound,
    Edit,
}
