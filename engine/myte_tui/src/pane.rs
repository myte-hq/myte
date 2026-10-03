use indexmap::IndexMap;
use myte_dm::tools::WorkerId;

use crate::scroll::Scroll;
use crate::select::Selection;
use crate::state::user_input::UserInput;

/// Flexible developer UI using a horizontal scrolling grid of panes, similar to a flavor of linux window managers.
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

    /// Open a pane right of the focused one and move focus onto it.
    /// Pane order is the drill-down trail: outermost view on the left,
    /// innermost on the right. Spawning follows the new pane so the user
    /// interacts with what they just opened.
    pub fn spawn(&mut self, pane: Pane) {
        if let Some((index, ..)) = self.open.get_full(&pane) {
            // Already open: reuse it, do not push a duplicate onto the trail.
            self.focused = index;
            return;
        }
        self.open
            .shift_insert(self.focused + 1, pane, PaneState::default());
        self.focused += 1;
    }

    /// Swap the focused pane for `pane`, keeping its slot in the trail.
    /// Insert right of the focused slot, then remove the old pane: the new
    /// pane lands at the same index, so neighbors never shift visually.
    pub fn replace_focused(&mut self, pane: Pane) -> Option<Pane> {
        if self.open.contains_key(&pane) {
            return None;
        }

        self.open
            .shift_insert(self.focused + 1, pane, PaneState::default());

        self.open
            .shift_remove_index(self.focused)
            .map(|(old, _)| old)
    }

    pub fn close_focused(&mut self) -> Option<Pane> {
        // Never close the last pane: `focused` must stay in bounds, and
        // an empty map would make `len() - 1` below underflow.
        if self.open.len() <= 1 {
            return None;
        }
        let removed = self.open.shift_remove_index(self.focused).map(|(k, _)| k);
        // Clamp after removal: closing the rightmost pane drops focus onto
        // its left neighbor, one zoom level out.
        self.focused = self.focused.min(self.open.len() - 1);
        removed
    }

    pub fn focus_pane(&mut self, pane: Pane, behaviour: FocusMode) {
        match behaviour {
            FocusMode::Spawn => self.spawn(pane),
            FocusMode::Replace => match self.open.get_full(&pane) {
                Some((index, ..)) if index == self.focused => {}
                Some((index, ..)) => {
                    self.open.shift_remove_index(self.focused);
                    self.focused = if index > self.focused {
                        index - 1
                    } else {
                        index
                    };
                }
                None => {
                    self.replace_focused(pane);
                }
            },
        }
    }
}

pub enum FocusMode {
    Spawn,
    Replace,
}

/// Pane identifier, used to select pane widget + data source.
/// There is exactly one live session, so panes carry no session key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Pane {
    /// Tracing output
    ConsoleLog,
    /// Session picker - replace loaded session or create new
    Sessions,
    /// Session hub view - shows session stats and lists checkpoints.
    /// Entry point to chats, campaign, command logs.
    Checkpoints,
    /// Browse campaign state
    Campaign,
    /// Master agent chat
    Chat,
    /// Worker and command timeline
    Timeline,
    /// View full worker chat history
    Worker(WorkerId),
}

impl Pane {
    pub fn title(&self) -> &'static str {
        match self {
            Pane::ConsoleLog => "Console Log",
            Pane::Sessions => "Sessions",
            Pane::Checkpoints => "Checkpoints",
            Pane::Chat => "Chat",
            Pane::Campaign => "Campaign",
            Pane::Timeline => "Timeline",
            Pane::Worker(..) => "Worker Output",
        }
    }

    pub fn zoom_out(&self) -> Option<Pane> {
        match self {
            Pane::ConsoleLog => None,
            Pane::Sessions => None,
            Pane::Checkpoints => Some(Pane::Sessions),
            Pane::Campaign | Pane::Chat | Pane::Timeline | Pane::Worker(..) => {
                Some(Pane::Checkpoints)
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
    /// Selection state for lists or grids.
    pub selection: Selection,
}
