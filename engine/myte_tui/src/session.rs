use myte_core::campaign::Campaign;
use myte_dm::acting::PlayerAction;
use myte_dm::transcript::Transcript;
use nonempty::NonEmpty;

#[derive(Debug, Clone)]
pub struct Session {
    pub mode: GameMode,
    pub rounds: NonEmpty<Round>,
}

#[derive(Debug, Default, Clone)]
pub enum GameMode {
    #[default]
    Edit,
}

impl Default for Session {
    fn default() -> Self {
        Session::new(GameMode::Edit, Box::default())
    }
}

#[derive(Debug, Clone)]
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

#[derive(Debug, Default, Clone)]
pub struct Turn {
    /// The campaign snapshot this turn was constructed from
    pub seed: Box<Campaign>,
    /// A snapshot with all user-initiated campaign edits made while this turn is current
    pub edited: Option<Box<Campaign>>,
    /// History for the normal turn chat (action assistant)
    pub chat: Transcript,
    /// History for when edit mode is enabled (= edit context cleared every turn)
    pub edit: Transcript,
    /// Player action decision for this turn if any, used for `PromptMode::Dungeon`
    pub action: Option<PlayerAction>,
}

impl Turn {
    pub fn new(seed: Box<Campaign>) -> Self {
        Turn {
            seed,
            edited: None,
            chat: Transcript::new(),
            edit: Transcript::new(),
            action: None,
        }
    }

    pub fn set_action(&mut self, action: PlayerAction) {
        self.action = Some(action);
    }

    pub fn clear_action(&mut self) {
        self.action = None;
    }
}

impl Session {
    pub fn new(mode: GameMode, seed: Box<Campaign>) -> Self {
        Session {
            mode,
            rounds: nonempty::nonempty![Round::new(seed)],
        }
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

    pub fn active_chat_history(&self) -> &Transcript {
        let active_turn = self.active_turn();
        match self.mode {
            GameMode::Edit => &active_turn.edit,
        }
    }

    pub fn active_chat_history_mut(&mut self) -> &mut Transcript {
        let active_turn = self.active_turn_mut();
        match self.mode {
            GameMode::Edit => &mut active_turn.edit,
        }
    }

    pub fn push_campaign(&mut self, campaign: Box<Campaign>) {
        let mode = match self.mode {
            GameMode::Edit => PushCampaignMode::Edit,
        };
        match mode {
            PushCampaignMode::NewTurn => self.active_round_mut().turns.push(Turn::new(campaign)),
            PushCampaignMode::NewRound => self.rounds.push(Round::new(campaign)),
            PushCampaignMode::Edit => self.active_turn_mut().edited = Some(campaign),
        }
    }
}

enum PushCampaignMode {
    NewTurn,
    NewRound,
    Edit,
}
