use std::sync::Arc;

use myte_dm::engine::Engine;
use myte_dm::prompt::{PromptInput, PromptMode};

use crate::persistence;
use crate::session::{GameMode, SessionKey, SessionState};
use crate::state::StreamingPipe;
use crate::state::streaming::StreamingState;

pub struct LoadedSession {
    pub key: SessionKey,
    pub session: SessionState,
    pub streaming: StreamingState,
}

const EPHEMERAL_KEY: &str = "_autosave";

impl LoadedSession {
    pub fn ephemeral(pipe: StreamingPipe) -> Self {
        let session = persistence::load_session(EPHEMERAL_KEY).unwrap_or_default();
        Self {
            key: EPHEMERAL_KEY.to_string(),
            session,
            streaming: StreamingState::new(pipe),
        }
    }

    pub fn new(key: SessionKey, session: SessionState, pipe: StreamingPipe) -> Self {
        Self {
            key,
            session,
            streaming: StreamingState::new(pipe),
        }
    }

    /// Returns `true` if input was accepted and the engine has initiated a prompt.
    pub fn submit_input_text(&mut self, input_text: String, engine: &Arc<Engine>) -> bool {
        if self.streaming.is_streaming() || input_text.is_empty() {
            return false;
        }

        let prompt = PromptInput::new(
            match self.session.active_checkpoint().mode {
                GameMode::Edit => PromptMode::Edit {
                    message: input_text.clone(),
                },
            },
            self.session.active_chat(None).to_vec(),
            self.session.active_campaign().clone(),
        );
        self.streaming.begin_streaming(prompt, engine.clone());
        true
    }
}
