/// Enum covering all user actions
#[derive(Debug, Clone)]
pub enum Action {
    Submit,
    /// Submit that forces the create path instead of opening a match
    /// (session picker: Ctrl+Enter).
    SubmitNew,
    Select(Select),
    /// Text edit related actions
    Edit(Edit),
    /// Scroll related actions
    Scroll(Scroll),
    /// Global actions; handled by the app, never forwarded to panes or popups.
    Global(Global),
}

impl Action {
    /// The scroll for a pager, a view with nothing to select.
    /// Up/Down scroll one line, Prev/Next scroll half a page.
    pub fn pager_scroll(&self) -> Option<Scroll> {
        match self {
            Action::Scroll(scroll) => Some(scroll.clone()),
            Action::Select(Select::Up) => Some(Scroll::LineUp),
            Action::Select(Select::Down) => Some(Scroll::LineDown),
            Action::Select(Select::Prev) => Some(Scroll::JumpUp),
            Action::Select(Select::Next) => Some(Scroll::JumpDown),
            _ => None,
        }
    }
}

/// Global app actions
#[derive(Debug, Clone)]
pub enum Global {
    Close,
    Quit,
    Cancel,
    Interrupt,
    Undo,
    Redo,
    SaveAs,
    ShowReasoning,
    ShowToolCalls,
    ShowConsole,
    /// Open or close find in the shown chat pane.
    Find,
    ShowHelp,
    ShowConfig,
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
