pub enum UserAction {
    Down,
    Up,
    Left,
    Right,

    Cancel,
    Submit,

    Open,
    Close,
    SaveAs,

    Next,
    Prev,

    // Pane spawns
    ConsoleLog,

    // Option toggle binds
    ShowReasoning,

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
