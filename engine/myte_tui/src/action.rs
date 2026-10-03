pub enum UserAction {
    // Misc binds
    ConsoleLog,
    SaveAs,
    ShowReasoning,

    // Pane binds
    Next,
    Prev,

    // Action binds
    Submit,
    Cancel,
    Open,
    Close,

    // Selection binds
    Down,
    Up,
    Left,
    Right,

    // Input binds
    Input(char),
    Paste(String),
    EraseSymbol,
    EraseWord,
    Clear,
    Copy,

    // Scroll binds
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
