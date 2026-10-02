use indexmap::IndexMap;
use myte_dm::tools::WorkerId;

use crate::scroll::Scroll;
use crate::session::{CheckpointId, SessionKey};
use crate::state::user_input::UserInput;

pub struct Panes {
    open: IndexMap<Pane, PaneState>,
    /// **Invariant**: Operations must keep `focused` must stay within the bounds of `open`.
    focused: usize,
}

impl Panes {
    pub fn new() -> Self {
        let mut open = IndexMap::new();
        open.insert(Pane::Sessions, PaneState::default());
        Self { open, focused: 0 }
    }

    pub fn count(&self) -> usize {
        self.open.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Pane, &PaneState)> {
        self.open.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Pane, &mut PaneState)> {
        self.open.iter_mut()
    }

    /// Returns the pane id of the currently focused pane.
    pub fn focused_pane(&self) -> &Pane {
        self.open
            .get_index(self.focused)
            .map(|(pane, _)| pane)
            .expect("focused must remain within bounds")
    }

    /// Borrow the state of the focused pane
    pub fn focused_state(&mut self) -> &PaneState {
        self.open
            .get_index(self.focused)
            .map(|(_, state)| state)
            .expect("focused must remain within bounds")
    }

    /// Mutably borrow the state of the focused pane
    pub fn focused_state_mut(&mut self) -> &mut PaneState {
        self.open
            .get_index_mut(self.focused)
            .map(|(_, state)| state)
            .expect("focused must remain within bounds")
    }

    fn next(&self) -> usize {
        if self.focused >= self.open.len() - 1 {
            0
        } else {
            self.focused + 1
        }
    }

    fn prev(&self) -> usize {
        if self.focused > 0 {
            self.focused - 1
        } else {
            self.open.len() - 1
        }
    }

    pub fn focus_next(&mut self) {
        self.focused = self.next();
    }

    pub fn focus_prev(&mut self) {
        self.focused = self.prev();
    }

    pub fn spawn(&mut self, pane: Pane) -> bool {
        if !self.open.contains_key(&pane) {
            self.open
                .shift_insert(self.focused, pane, PaneState::default());
            true
        } else {
            false
        }
    }

    pub fn replace_focused(&mut self, pane: Pane) -> Option<Pane> {
        if self.open.contains_key(&pane) {
            return None;
        }

        self.open
            .shift_insert(self.focused, pane, PaneState::default());

        self.open
            .shift_remove_index(self.focused + 1)
            .map(|(old, _)| old)
    }

    pub fn close_focused(&mut self) -> Option<Pane> {
        // Never close the last pane: `focused` must stay in bounds, and
        // an empty map would make `len() - 1` below underflow.
        if self.open.len() <= 1 {
            return None;
        }
        self.focused = self.focused.min(self.open.len() - 1);
        self.open.shift_remove_index(self.focused).map(|(k, _)| k)
    }
}

/// Pane identifier, used to select pane widget + data source
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Pane {
    /// Tracing output
    ConsoleLog,
    /// Session picker - outermost layer
    Sessions,
    /// Session checkpoint tree
    Checkpoints(SessionKey),
    /// Session checkpoint tree
    Hub(SessionKey, CheckpointId),
    /// Dungeon master chat - main screen of a checkpoint
    Chat(SessionKey, CheckpointId),
    /// Campaign state browser for this checkpoint
    Campaign(SessionKey, CheckpointId),
    /// Commands invoked in this checkpoint
    CommandLog(SessionKey, CheckpointId),
    /// View agent run tree for this checkpoint
    Agents(SessionKey, CheckpointId),
    /// View worker chat log with live streaming
    WorkerChat(SessionKey, CheckpointId, WorkerId),
    /// View commands invoked by a specific worker agent
    WorkerCommands(SessionKey, CheckpointId, WorkerId),
}

impl Pane {
    pub fn session_key(&self) -> Option<&SessionKey> {
        match self {
            Pane::Sessions => None,
            Pane::Checkpoints(sid) => Some(sid),
            Pane::Hub(sid, ..) => Some(sid),
            Pane::Chat(sid, ..) => Some(sid),
            Pane::Campaign(sid, ..) => Some(sid),
            Pane::CommandLog(sid, ..) => Some(sid),
            Pane::Agents(sid, ..) => Some(sid),
            Pane::WorkerChat(sid, ..) => Some(sid),
            Pane::WorkerCommands(sid, ..) => Some(sid),
            Pane::ConsoleLog => None,
        }
    }

    pub fn checkpoint_id(&self) -> Option<&CheckpointId> {
        match self {
            Pane::ConsoleLog => None,
            Pane::Sessions => None,
            Pane::Checkpoints(..) => None,
            Pane::Hub(_, cid, ..) => Some(cid),
            Pane::Chat(_, cid, ..) => Some(cid),
            Pane::Campaign(_, cid, ..) => Some(cid),
            Pane::CommandLog(_, cid, ..) => Some(cid),
            Pane::Agents(_, cid, ..) => Some(cid),
            Pane::WorkerChat(_, cid, ..) => Some(cid),
            Pane::WorkerCommands(_, cid, ..) => Some(cid),
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Pane::ConsoleLog => "Console Log",
            Pane::Sessions => "Sessions",
            Pane::Checkpoints(..) => "Checkpoints",
            Pane::Hub(..) => "Hub",
            Pane::Chat(..) => "Chat",
            Pane::Campaign(..) => "Campaign",
            Pane::CommandLog(..) => "Commands",
            Pane::Agents(..) => "Agents",
            Pane::WorkerChat(..) => "Worker Chat",
            Pane::WorkerCommands(..) => "Worker Commands",
        }
    }

    pub fn zoom_out(&self) -> Option<Pane> {
        match self {
            Pane::ConsoleLog => None,
            Pane::Sessions => None,
            Pane::Checkpoints(..) => Some(Pane::Sessions),
            Pane::Hub(sid, ..) => Some(Pane::Checkpoints(sid.clone())),
            Pane::Chat(sid, cid)
            | Pane::Campaign(sid, cid)
            | Pane::CommandLog(sid, cid)
            | Pane::Agents(sid, cid) => Some(Pane::Checkpoints(sid.clone())),
            Pane::WorkerChat(sid, cid, ..) | Pane::WorkerCommands(sid, cid, ..) => {
                Some(Pane::Agents(sid.clone(), cid.clone()))
            }
        }
    }
}

/// Bag of per-panel state used to drive panel behaviour.
#[derive(Default)]
pub struct PaneState {
    /// Line-based scroll state.
    pub scroll: Scroll,
    /// User text input.
    pub input: UserInput,
    /// Selected row for list-style panes. `None` lets the pane pick a
    /// data-driven default (e.g. the active checkpoint).
    pub selection: Option<u16>,
}

impl PaneState {
    /// Move the selection one row down, keeping it inside the viewport.
    pub fn select_next(&mut self) {
        let next = self.selection.map_or(0, |i| i.saturating_add(1));
        self.selection = Some(next);
        // `viewport_height` is the render loop's last measurement, the same
        // convention the scroll jump actions already rely on.
        let viewport = self.scroll.viewport_height;
        if viewport > 0 && next >= self.scroll.offset + viewport {
            self.scroll.offset = next + 1 - viewport;
        }
        self.scroll.sticky = false;
    }

    /// Move the selection one row up, keeping it inside the viewport.
    pub fn select_prev(&mut self) {
        let prev = self.selection.map_or(0, |i| i.saturating_sub(1));
        self.selection = Some(prev);
        if prev < self.scroll.offset {
            self.scroll.offset = prev;
        }
        self.scroll.sticky = false;
    }
}
