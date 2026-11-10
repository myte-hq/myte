use crate::action::{Caret, Edit};

/// Typed text and a text cursor. Edits apply at the cursor.
/// Only [`Self::move_caret`] moves the cursor away from the end, so inputs
/// that never call it stay append-only.
#[derive(Debug, Default, Clone)]
pub struct TextInputState {
    pub text: String,
    /// A byte offset into `text`. Read it through [`Self::cursor`], which
    /// clamps it after a direct write to `text`.
    cursor: usize,
}

impl TextInputState {
    pub fn new() -> Self {
        Self::default()
    }

    /// An input with `text` typed in, the cursor at the end.
    pub fn with_text(text: String) -> Self {
        let mut input = Self::new();
        input.set(text);
        input
    }

    /// Replace the text and put the cursor at the end.
    pub fn set(&mut self, text: String) {
        self.cursor = text.len();
        self.text = text;
    }

    /// The cursor as a byte offset on a char boundary of `text`.
    pub fn cursor(&self) -> usize {
        self.text.floor_char_boundary(self.cursor)
    }

    /// Process a [`Edit`] user action.
    /// [`Input::process`], with the text kept to at most `cap` chars.
    pub fn process_capped(&mut self, action: Edit, cap: Option<usize>) {
        let Some(cap) = cap else {
            return self.process(action);
        };
        let room = cap.saturating_sub(self.text.chars().count());
        match action {
            Edit::Type(_) if room == 0 => {}
            Edit::Paste(text) => self.process(Edit::Paste(text.chars().take(cap).collect())),
            action => self.process(action),
        }
    }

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

    pub fn move_caret(&mut self, caret: Caret) {
        let at = self.cursor();
        self.cursor = match caret {
            Caret::Left => self.prev_char(at),
            Caret::Right => self.text[at..]
                .chars()
                .next()
                .map_or(at, |c| at + c.len_utf8()),
            Caret::WordLeft => self.word_start(at),
            Caret::WordRight => self.word_end(at),
            Caret::Home => self.text[..at].rfind('\n').map_or(0, |i| i + 1),
            Caret::End => self.text[at..]
                .find('\n')
                .map_or(self.text.len(), |i| at + i),
        };
    }

    pub fn push_symbol(&mut self, symbol: char) {
        let at = self.cursor();
        self.text.insert(at, symbol);
        self.cursor = at + symbol.len_utf8();
    }

    pub fn erase_symbol(&mut self) {
        let at = self.cursor();
        self.erase(self.prev_char(at), at);
    }

    pub fn erase_word(&mut self) {
        let at = self.cursor();
        self.erase(self.word_start(at), at);
    }

    pub fn clear(&mut self) {
        self.set(String::new());
    }

    pub fn copy(&mut self) {
        use crossterm::clipboard::CopyToClipboard;
        let yanked = &self.text;
        let _ = crossterm::execute!(
            std::io::stdout(),
            CopyToClipboard::to_clipboard_from(yanked)
        );
    }

    /// Replace the whole text with `value`.
    pub fn paste(&mut self, value: String) {
        self.set(value);
    }

    fn erase(&mut self, from: usize, to: usize) {
        self.text.replace_range(from..to, "");
        self.cursor = from;
    }

    fn prev_char(&self, at: usize) -> usize {
        self.text[..at].char_indices().next_back().map_or(0, |(i, _)| i)
    }

    /// The start of the word before `at`, past any whitespace before `at`.
    fn word_start(&self, at: usize) -> usize {
        let before = self.text[..at].trim_end();
        before
            .char_indices()
            .rfind(|(_, c)| c.is_whitespace())
            .map_or(0, |(i, c)| i + c.len_utf8())
    }

    /// The end of the word after `at`, past any whitespace after `at`.
    fn word_end(&self, at: usize) -> usize {
        let rest = &self.text[at..];
        let word = rest.trim_start();
        let start = at + rest.len() - word.len();
        start + word.find(char::is_whitespace).unwrap_or(word.len())
    }
}
