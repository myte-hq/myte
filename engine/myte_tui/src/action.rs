/// Enum covering all user actions
#[derive(Debug, Clone)]
pub enum Action {
    Submit,
    Select(Select),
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
    ConsoleLog,
    SaveAs,
    ShowReasoning,
    Close,
    Cancel,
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
    ScrollUp,
    ScrollDown,
}
