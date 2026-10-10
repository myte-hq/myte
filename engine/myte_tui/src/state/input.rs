use crate::action::Edit;

#[derive(Debug, Default, Clone)]
pub struct TextInputState {
    pub text: String,
}

impl TextInputState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Process a [`Edit`] user action.
    pub fn process(&mut self, action: Edit) {
        match action {
            Edit::Type(char) => self.push_symbol(char),
            Edit::Paste(text) => self.paste(text),
            Edit::EraseSymbol => self.erase_symbol(),
            Edit::EraseWord => self.erase_word(),
            Edit::Clear => self.clear(),
            Edit::Copy => self.copy(),
        }
    }

    pub fn push_symbol(&mut self, symbol: char) {
        self.text.push(symbol);
    }

    pub fn erase_symbol(&mut self) {
        self.text.pop();
    }

    pub fn erase_word(&mut self) {
        let end = self.text.trim_end().len();
        let cut = self.text[..end]
            .char_indices()
            .rfind(|(_, c)| c.is_whitespace())
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(0);
        self.text.truncate(cut);
    }

    pub fn clear(&mut self) {
        self.text.clear();
    }

    pub fn copy(&mut self) {
        use crossterm::clipboard::CopyToClipboard;
        let yanked = &self.text;
        let _ = crossterm::execute!(
            std::io::stdout(),
            CopyToClipboard::to_clipboard_from(yanked)
        );
    }

    pub fn paste(&mut self, value: String) {
        self.text = value;
    }
}
