use derive_more::Display;
use indexmap::IndexMap;

use crate::scroll::Scroll;
use crate::state::user_input::UserInput;

pub struct Panes {
    open: IndexMap<Pane, PaneState>,
    /// **Invariant**: Operations must keep `focused` must stay within the bounds of `open`.
    focused: usize,
}

impl Panes {
    pub fn new() -> Self {
        let mut open = IndexMap::new();
        open.insert(Pane::Chat, PaneState::default());
        Self { open, focused: 0 }
    }

    pub fn count(&self) -> usize {
        self.open.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = (Pane, &PaneState)> {
        self.open.iter().map(|(k, v)| (*k, v))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (Pane, &mut PaneState)> {
        self.open.iter_mut().map(|(k, v)| (*k, v))
    }

    /// Returns the enum variant of the currently focused pane.
    pub fn focused_pane(&self) -> Pane {
        self.open
            .get_index(self.focused)
            .map(|(pane, _)| *pane)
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

    pub fn focus_next(&mut self) {
        if self.focused >= self.open.len() - 1 {
            self.focused = 0;
        } else {
            self.focused += 1;
        }
    }

    pub fn focus_prev(&mut self) {
        if self.focused > 0 {
            self.focused -= 1;
        } else {
            self.focused = self.open.len() - 1;
        }
    }

    pub fn close_focused(&mut self) {
        // Never close the last pane: `focused` must stay in bounds, and
        // an empty map would make `len() - 1` below underflow.
        if self.open.len() <= 1 {
            return;
        }
        self.open.shift_remove_index(self.focused);
        self.focused = self.focused.min(self.open.len() - 1);
    }

    pub fn open(&mut self, pane: Pane) {
        if !self.open.contains_key(&pane) {
            self.open
                .shift_insert(self.focused, pane, PaneState::default());
        }
    }
}

#[derive(Debug, Display, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pane {
    /// Dungeon master chat
    Chat,
    /// Session checkpoint tree
    Checkpoints,
    /// Campaign state browser
    Campaign,
    /// Per-agent command log and context dump
    Agents,
    /// Tracing output
    Log,
}

/// Bag of per-panel state.
#[derive(Debug, Default, Clone)]
pub struct PaneState {
    /// Line-based scroll state.
    pub scroll: Scroll,
    /// User text input.
    pub input: UserInput,
    /// String based user focus.
    pub focus: Option<String>,
}
