use std::sync::Arc;

use myte_dm::engine::Engine;
use myte_dm::prompt::{PromptInput, PromptMode};

use crate::persistence;
use crate::session::{GameMode, Session, SessionKey};
use crate::state::EventPipe;
use crate::state::streaming::Streaming;

pub struct LoadedSession {
    /// Key the session was loaded from and/or will save to.
    /// None means ephemeral session, persisted to a secret autosave-only slot.
    pub key: Option<SessionKey>,
    pub session: Session,
}

impl LoadedSession {
    pub fn new(key: SessionKey, session: Session) -> Self {
        Self {
            key: Some(key),
            session,
        }
    }
}
