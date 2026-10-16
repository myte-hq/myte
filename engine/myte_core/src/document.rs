//! Utility for writing markdown documents using text borrowed from a campaign view.

use std::borrow::Cow;

use serde::Serialize;

/// Print a document-representation of this type. Printed docs borrow data from their source.
/// Documents can be combined to form longer documents, and rendered as Markdown-ready strings.
pub trait Print {
    /// Print this type into a [`Document`] accumulator.
    fn print<'a>(&'a self, doc: &mut Document<'a>);

    fn to_markdown(&self) -> String
    where
        Self: Sized,
    {
        let mut doc = Document::new();
        doc.print(self);
        doc.render_markdown(0)
    }
}

impl Print for String {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        doc.paragraph(self.as_str());
    }
}

impl Print for &str {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        doc.paragraph(*self)
    }
}

/// Accumulates structured borrowed text for rendering to markdown.
/// The document consists of sections, each with blocks. Blocks may contain nested sections.
#[derive(Serialize)]
pub struct Document<'a> {
    sections: Vec<Section<'a>>,
}

/// Sections within documents.
#[derive(Default, Serialize)]
pub struct Section<'a> {
    header: Option<Cow<'a, str>>,
    blocks: Vec<Block<'a>>,
    /// Ended marker used internally by [`Document`] as a nesting cursor.
    #[serde(skip)]
    ended: bool,
}

/// Blocks within sections.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Block<'a> {
    /// Plain text paragraph. Renderers wrap it to their own width.
    Paragraph(Cow<'a, str>),
    /// Block quote.
    Quote(Cow<'a, str>),
    /// Key-value pairs, compact on a single line.
    Pairs(Vec<(Cow<'a, str>, Cow<'a, str>)>),
    /// Key-value pairs, one row per line.
    Fields(Vec<(Cow<'a, str>, Cow<'a, str>)>),
    /// Unordered list.
    List(Vec<Cow<'a, str>>),
    /// Ordered list.
    Ordered(Vec<Cow<'a, str>>),
    /// Nested section.
    Nested(Section<'a>),
    /// Separator
    Separator,
}

impl<'a> Section<'a> {
    fn open_cursor(&mut self) -> Option<&mut Self> {
        if self.ended {
            return None;
        }
        let Some(child) = self
            .blocks
            .iter()
            .rposition(|b| matches!(b, Block::Nested(s) if !s.ended))
        else {
            return Some(self);
        };
        if let Block::Nested(inner) = &mut self.blocks[child] {
            return inner.open_cursor();
        }
        unreachable!("rposition only matches Nested blocks")
    }
}

impl<'a> Document<'a> {
    pub fn new() -> Self {
        Self {
            sections: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.sections.iter().all(|s| s.blocks.is_empty())
    }

    fn open_cursor(&mut self) -> Option<&mut Section<'a>> {
        self.sections
            .iter_mut()
            .rev()
            .find_map(Section::open_cursor)
    }

    fn push_block(&mut self, block: Block<'a>) {
        if let Some(cursor) = self.open_cursor() {
            cursor.blocks.push(block);
        } else {
            self.sections
                .push_mut(Section::default())
                .blocks
                .push(block);
        }
    }

    /// Print a printable type into the document.
    pub fn print<P: Print>(&mut self, p: &'a P) {
        p.print(self)
    }

    /// Begin a new section with a header.
    fn begin<S: Into<Cow<'a, str>>>(&mut self, header: S) {
        if let Some(last) = self.sections.last_mut()
            && last.header.is_none()
        {
            last.ended = true;
        }

        let section = Section {
            header: Some(header.into()),
            blocks: Vec::new(),
            ended: false,
        };

        match self.open_cursor() {
            Some(cursor) => cursor.blocks.push(Block::Nested(section)),
            None => self.sections.push(section),
        }
    }

    /// Ends the current section.
    fn end(&mut self) {
        if let Some(cursor) = self.open_cursor() {
            cursor.ended = true;
        }
    }

    /// Begins and ends a section at the edges of a closure.
    pub fn section<S, F, R>(&mut self, header: S, f: F) -> R
    where
        S: Into<Cow<'a, str>>,
        F: FnOnce(&mut Document<'a>) -> R,
    {
        self.begin(header);
        let out = f(&mut *self);
        self.end();
        out
    }

    /// Push a separator.
    pub fn separator(&mut self) {
        self.push_block(Block::Separator);
    }

    /// Push a paragraph block from `text`.
    pub fn paragraph<S: Into<Cow<'a, str>>>(&mut self, text: S) {
        self.push_block(Block::Paragraph(text.into()));
    }

    /// Push a list of pairs built from an iterator over `&str`.
    pub fn pairs<S: Into<Cow<'a, str>>>(&mut self, items: impl IntoIterator<Item = (S, S)> + 'a) {
        self.push_block(Block::Pairs(
            items
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
        ));
    }

    /// Push a block of named fields, one `**name**: value` row per line.
    /// Rows are separated by a hard line break, unlike [`Document::paragraph`].
    pub fn fields<K: Into<Cow<'a, str>>, V: Into<Cow<'a, str>>>(
        &mut self,
        items: impl IntoIterator<Item = (K, V)> + 'a,
    ) {
        self.push_block(Block::Fields(
            items
                .into_iter()
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
        ));
    }

    /// Push an unordered list built from an iterator over `&str`.
    pub fn list(&mut self, items: impl IntoIterator<Item = &'a str> + 'a) {
        self.push_block(Block::List(items.into_iter().map(Into::into).collect()));
    }

    /// Push an ordered list block built from an iterator over `&str`.
    pub fn ordered_list(&mut self, items: impl IntoIterator<Item = &'a str> + 'a) {
        self.push_block(Block::Ordered(items.into_iter().map(Into::into).collect()));
    }

    pub fn render_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn render_markdown(&self, initial_depth: usize) -> String {
        let mut s = String::new();
        fn render_section(depth: usize, section: &Section, s: &mut String) {
            if let Some(header) = &section.header {
                for _ in 0..depth + 1 {
                    s.push('#');
                }
                s.push(' ');
                s.push_str(header);
                s.push_str("\n\n");
            }
            for block in &section.blocks {
                match block {
                    Block::Quote(text) => {
                        let mut lines = text.lines().peekable();
                        while let Some(line) = lines.next() {
                            s.push_str("> ");
                            s.push_str(line);
                            if lines
                                .peek()
                                .is_some_and(|next| !line.is_empty() && !next.is_empty())
                            {
                                s.push('\\'); // Hard break between quote lines
                            }
                            s.push('\n');
                        }
                    }

                    Block::Paragraph(text) => s.push_str(text),

                    Block::Pairs(items) => {
                        let mut first = true;
                        for (k, v) in items {
                            if !first {
                                s.push_str(" · ");
                            }
                            s.push('*');
                            s.push_str(k);
                            s.push_str("*: ");
                            s.push_str(v);
                            first = false;
                        }
                    }

                    Block::Fields(items) => {
                        let mut first = true;
                        for (name, value) in items {
                            if !first {
                                s.push_str("\n\n");
                            }
                            s.push('*');
                            s.push_str(name);
                            s.push_str("*: ");
                            s.push_str(value);
                            first = false;
                        }
                    }

                    Block::List(items) => {
                        let mut first = true;
                        for i in items {
                            if !first {
                                s.push('\n');
                            }
                            push_item(s, "- ", i);
                            first = false;
                        }
                    }

                    Block::Ordered(items) => {
                        let mut first = true;
                        for (n, i) in items.iter().enumerate() {
                            if !first {
                                s.push('\n');
                            }
                            push_item(s, &format!("{}. ", n + 1), i);
                            first = false;
                        }
                    }
                    Block::Nested(section) => render_section(depth + 1, section, s),
                    Block::Separator => s.push_str("---"),
                }
                s.push('\n'); // Newline after block contents
                s.push('\n'); // Blank line btwn blocks
            }
        }
        for section in &self.sections {
            render_section(initial_depth, section, &mut s);
        }
        s
    }
}

/// Push a list item: `marker`, then `text`. Each later line of `text` gets an indent
/// as wide as `marker`, so that it stays inside the item. Blank lines stay blank.
fn push_item(s: &mut String, marker: &str, text: &str) {
    s.push_str(marker);
    let mut lines = text.lines();
    s.push_str(lines.next().unwrap_or_default());
    for line in lines {
        s.push('\n');
        if !line.is_empty() {
            s.push_str(&" ".repeat(marker.len()));
            s.push_str(line);
        }
    }
}

impl<'a> Default for Document<'a> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_render_as_bold_key_value_pairs() {
        let mut doc = Document::new();
        doc.pairs(vec![("one", "two"), ("three", "four")]);
        assert_eq!(doc.render_markdown(0), "*one*: two · *three*: four\n\n");
    }

    #[test]
    fn fields_render_one_row_per_line() {
        let mut doc = Document::new();
        doc.fields(vec![("one", "two"), ("three", "four")]);
        assert_eq!(doc.render_markdown(0), "*one*: two\n\n*three*: four\n\n");
    }

    #[test]
    fn quote_renders_one_line_per_row() {
        let mut doc = Document::new();
        doc.push_block(Block::Quote("one\ntwo".into()));
        assert_eq!(doc.render_markdown(0), "> one\\\n> two\n\n\n");
    }

    #[test]
    fn list_renders_as_unordered_list() {
        let mut doc = Document::new();
        doc.list(vec!["one", "two", "three"]);
        assert_eq!(doc.render_markdown(0), "- one\n- two\n- three\n\n");
    }

    #[test]
    fn ordered_list_renders_as_numbered_list() {
        let mut doc = Document::new();
        doc.ordered_list(vec!["one", "two", "three"]);
        assert_eq!(doc.render_markdown(0), "1. one\n2. two\n3. three\n\n");
    }

    #[test]
    fn list_indents_the_later_lines_of_an_item() {
        let mut doc = Document::new();
        doc.list(vec!["one\n\n# two", "three"]);
        assert_eq!(doc.render_markdown(0), "- one\n\n  # two\n- three\n\n");
    }

    #[test]
    fn ordered_list_indents_to_the_width_of_the_number() {
        let mut doc = Document::new();
        let items: Vec<&str> = std::iter::repeat_n("a\nb", 10).collect();
        doc.ordered_list(items);
        let md = doc.render_markdown(0);
        assert!(md.starts_with("1. a\n   b\n2. a\n"), "{md}");
        assert!(md.ends_with("10. a\n    b\n\n"), "{md}");
    }
}
