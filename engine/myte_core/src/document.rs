//! Utility for writing markdown documents using text borrowed from a campaign view.
//!
//! This is the bridge between [`view`](crate::view) and the [`persona`](crate::persona) system,
//! wherein context consistency helps the agent stay well behaved.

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
        doc.render_markdown()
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
#[serde(rename_all = "camelCase")]
pub enum Block<'a> {
    /// Plain text paragraph, nicely formatted with word wrapping.
    Paragraph(Cow<'a, str>),
    /// Block quote.
    Quote(Cow<'a, str>),
    /// Key-value pairs as a list.
    Pairs(Vec<(Cow<'a, str>, Cow<'a, str>)>),
    /// Unordered list.
    List(Vec<Cow<'a, str>>),
    /// Ordered list.
    Ordered(Vec<Cow<'a, str>>),
    /// Nested section.
    Nested(Section<'a>),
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

    /// Push a paragraph block from `text`.
    pub fn paragraph<S: Into<Cow<'a, str>>>(&mut self, text: S) {
        self.push_block(Block::Paragraph(text.into()));
    }

    /// Push a list of pairs built from an iterator over `&str`.
    ///
    /// ```
    /// use myte_dm::document::Document;
    /// let mut doc = Document::new();
    /// doc.pairs(vec![("one", "two"), ("three", "four")]);
    /// assert_eq!(md, r#"**one**: two
    /// **three**: four
    /// "#);
    //  ```
    pub fn pairs<S: Into<Cow<'a, str>>>(&mut self, items: impl IntoIterator<Item = (S, S)> + 'a) {
        self.push_block(Block::Pairs(
            items
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
        ));
    }

    /// Push an unordered list built from an iterator over `&str`.
    ///
    /// ```
    /// use myte_dm::document::Document;
    /// let mut doc = Document::new("List");
    /// doc.list(vec!["one", "two", "three"]);
    /// let md = doc.render_markdown();
    ///
    /// assert_eq!(md, r#"- one
    /// - two
    /// - three
    /// "#);
    /// ```
    pub fn list(&mut self, items: impl IntoIterator<Item = &'a str> + 'a) {
        self.push_block(Block::List(items.into_iter().map(Into::into).collect()));
    }

    /// Push an ordered list block built from an iterator over `&str`.
    ///
    /// ```
    /// use myte_dm::document::Document;
    /// let mut doc = Document::new("List");
    /// doc.ordered_list(vec!["one", "two", "three"]);
    /// let md = doc.render_markdown();
    ///
    /// assert_eq!(md, r#"# List
    ///
    /// 1. one
    /// 2. two
    /// 3. three
    /// "#);
    /// ```
    pub fn ordered_list(&mut self, items: impl IntoIterator<Item = &'a str> + 'a) {
        self.push_block(Block::Ordered(items.into_iter().map(Into::into).collect()));
    }

    pub fn render_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn render_markdown(&self) -> String {
        let mut s = String::new();
        fn render_section(depth: usize, section: &Section, s: &mut String) {
            if let Some(header) = &section.header {
                for _ in 0..depth + 2 {
                    s.push('#');
                }
                s.push(' ');
                s.push_str(header);
                s.push_str("\n\n");
            }
            for block in &section.blocks {
                match block {
                    Block::Quote(text) => {
                        s.push_str("> ");
                        s.push_str(text);
                    }

                    Block::Paragraph(text) => s.push_str(text),

                    Block::Pairs(items) => {
                        let mut first = true;
                        for (k, v) in items {
                            if !first {
                                s.push('\n');
                            }
                            s.push('*');
                            s.push_str(k);
                            s.push_str("*: ");
                            s.push_str(v);
                            first = false;
                        }
                    }

                    Block::List(items) => {
                        let mut first = true;
                        for i in items {
                            if !first {
                                s.push('\n');
                            }
                            s.push_str("- ");
                            s.push_str(i);
                            first = false;
                        }
                    }

                    Block::Ordered(items) => {
                        let mut first = true;
                        for (n, i) in items.iter().enumerate() {
                            if !first {
                                s.push('\n');
                            }
                            s.push_str(&(n + 1).to_string());
                            s.push_str(". ");
                            s.push_str(i);
                            first = false;
                        }
                    }
                    Block::Nested(section) => render_section(depth + 1, section, s),
                }
                s.push('\n'); // Newline after block contents
                s.push('\n'); // Blank line btwn blocks
            }
        }
        for section in &self.sections {
            render_section(0, section, &mut s);
        }
        s
    }
}

impl<'a> Default for Document<'a> {
    fn default() -> Self {
        Self::new()
    }
}
