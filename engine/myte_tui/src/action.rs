/// Enum covering all user actions
#[derive(Debug, Clone)]
pub enum Action {
    Submit,
    /// Ctrl+Enter. The settings popup applies with it.
    SubmitNew,
    /// The Delete key. The session and campaign pickers delete the selected file with it.
    Delete,
    Select(Select),
    /// Text edit related actions
    Edit(Edit),
    /// Text cursor moves. Only the chat input uses them. The chat also moves its
    /// cursor on [`Select::Left`] and [`Select::Right`].
    Caret(Caret),
    /// Scroll related actions
    Scroll(Scroll),
    /// Global actions; handled by the app, never forwarded to panes or popups.
    Global(Global),
}

impl Action {
    /// The scroll for a view with no text input. k/j scroll one line.
    pub fn view_scroll(&self) -> Option<Scroll> {
        match self {
            Action::Scroll(scroll) => Some(scroll.clone()),
            Action::Edit(Edit::Type('k')) => Some(Scroll::LineUp),
            Action::Edit(Edit::Type('j')) => Some(Scroll::LineDown),
            _ => None,
        }
    }

    /// The scroll for a pager, a view with no text input and nothing to select.
    /// Up/Down scroll like the mouse wheel, k/j scroll one line, Prev/Next scroll half a page.
    pub fn pager_scroll(&self) -> Option<Scroll> {
        match self {
            Action::Select(Select::Up) => Some(Scroll::WheelUp),
            Action::Select(Select::Down) => Some(Scroll::WheelDown),
            Action::Select(Select::Prev) => Some(Scroll::JumpUp),
            Action::Select(Select::Next) => Some(Scroll::JumpDown),
            _ => self.view_scroll(),
        }
    }
}

/// Global app actions
#[derive(Debug, Clone)]
pub enum Global {
    Close,
    Quit,
    Interrupt,
    Undo,
    Redo,
    /// Open or close the session picker in open mode. Does nothing while a round streams.
    Open,
    /// Open or close the session picker in save mode.
    Save,
    /// Open or close the export of the viewed campaign.
    Export,
    /// Open or close the import into the viewed checkpoint. Does nothing while a round streams.
    Import,
    /// Step to the next chat detail level, see [`crate::state::Detail`].
    CycleDetail,
    ShowConsole,
    /// Open or close find in the shown chat pane, or the lore search.
    Find,
    /// Show the previous pane in the pane history.
    Back,
    /// Show the next pane in the pane history, after a [`Global::Back`].
    Forward,
    ShowHelp,
    ShowConfig,
    /// From a stale view, show the current version of it.
    JumpActive,
    /// Show the next pane of the cycle timeline, agents, chat of the selected agent.
    CycleView,
    /// Show the agents of the viewed checkpoint.
    ShowAgents,
    /// Refer the viewed checkpoint to the Dungeon Doctor. Does nothing while a round streams.
    Doctor,
}

/// Selection actions
#[derive(Debug, Clone)]
pub enum Select {
    Next,
    Prev,
    Down,
    Up,
    Left,
    Right,
}

/// Text edit actions
#[derive(Debug, Clone)]
pub enum Edit {
    Type(char),
    Paste(String),
    EraseSymbol,
    EraseWord,
    Clear,
    Copy,
}

/// Text cursor moves
#[derive(Debug, Clone)]
pub enum Caret {
    Left,
    Right,
    WordLeft,
    WordRight,
    /// The start of the line, as split by newlines.
    Home,
    /// The end of the line, as split by newlines.
    End,
}

/// Scroll actions
#[derive(Debug, Clone)]
pub enum Scroll {
    Top,
    Bottom,
    PageUp,
    PageDown,
    JumpUp,
    JumpDown,
    LineUp,
    LineDown,
    WheelUp,
    WheelDown,
}
