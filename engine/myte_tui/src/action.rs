/// Enum covering all user actions
#[derive(Debug, Clone)]
pub enum Action {
    Submit,
    /// Submit that forces the create path instead of opening a match
    /// (session picker: Ctrl+Enter).
    SubmitNew,
    Select(Select),
    /// Move the focus between the parts of a component.
    Focus(Focus),
    /// Text edit related actions
    Edit(Edit),
    /// Scroll related actions
    Scroll(Scroll),
    /// Global actions; handled by the app, never forwarded to panes or popups.
    Global(Global),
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
    /// Show the context overlay of the shown chat pane.
    ShowContext,
    ShowHelp,
    ShowConfig,
}

/// Focus actions
#[derive(Debug, Clone)]
pub enum Focus {
    Next,
    Prev,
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
