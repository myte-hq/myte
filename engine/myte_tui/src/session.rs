use indexmap::IndexMap;
use myte_core::campaign::Campaign;
use myte_dm::acting::PlayerAction;
use myte_dm::message::Message;
use myte_dm::prompt::CommandLogEntry;
use myte_dm::tools::WorkerId;
use nonempty::NonEmpty;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub mode: GameMode,
    pub rounds: NonEmpty<Round>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub enum GameMode {
    #[default]
    Edit,
}

impl Default for Session {
    fn default() -> Self {
        Session::new(GameMode::Edit, Box::default())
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
    pub play_chat: IndexMap<Option<WorkerId>, Vec<Message>>,
    /// History for when edit mode is enabled (= edit context cleared every turn)
    pub edit_chat: IndexMap<Option<WorkerId>, Vec<Message>>,
    /// Player action decision for this turn if any, used for `PromptMode::Dungeon`
    pub action: Option<PlayerAction>,
    /// List of commands ran by DM this turn.
    pub command_log: Vec<CommandLogEntry>,
}

impl Turn {
    pub fn new(seed: Box<Campaign>) -> Self {
        Turn {
            seed,
            edited: None,
            play_chat: IndexMap::new(),
            edit_chat: IndexMap::new(),
            action: None,
            command_log: Vec::new(),
        }
    }
}

impl Session {
    pub fn new(mode: GameMode, seed: Box<Campaign>) -> Self {
        Session {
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
                .get(&worker_id)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        }
    }

    pub fn active_chat_history_mut(&mut self, worker_id: Option<WorkerId>) -> &mut Vec<Message> {
        let active_turn = self.active_turn_mut();
        match self.mode {
            GameMode::Edit => active_turn.edit_chat.entry(worker_id).or_default(),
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
