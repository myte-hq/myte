#[derive(Debug, Clone)]
pub enum Action {
    Submit,
    Cancel,
    Open,
    Close,
    Select(Select),
    Edit(Edit),
    Scroll(Scroll),
    ConsoleLog,
    SaveAs,
    ShowReasoning,
}

#[derive(Debug, Clone)]
pub enum Select {
    Next,
    Prev,
    Down,
    Up,
    Left,
    Right,
}

#[derive(Debug, Clone)]
pub enum Edit {
    Type(char),
    Paste(String),
    EraseSymbol,
    EraseWord,
    Clear,
    Copy,
}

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
