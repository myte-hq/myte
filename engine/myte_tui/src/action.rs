pub enum UserAction {
    Next,
    Prev,
    Cancel,
    Submit,
    Open,
    Close,
    SaveAs,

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
