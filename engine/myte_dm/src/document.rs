//! Utility for writing markdown documents using text borrowed from a campaign view.
//!
//! This is the bridge between [`view`](crate::view) and the [`persona`](crate::persona) system,
//! wherein context consistency helps the agent stay well behaved.

use std::borrow::Cow;

/// Accumulates structured borrowed text for rendering to markdown.
pub struct Document<'a> {
    pub title: Cow<'a, str>,
    pub sections: Vec<Section<'a>>,
}

/// Print a document-representation of this type. Printed docs borrow data from their source.
/// Documents can be combined to form longer documents, and rendered as Markdown-ready strings.
pub trait Print {
    /// Print this type into a [`Document`] accumulator.
    fn print<'a>(&'a self, doc: &mut Document<'a>);
}

/// Sections within documents.
#[derive(Default)]
pub struct Section<'a> {
    pub header: Option<Cow<'a, str>>,
    pub blocks: Vec<Block<'a>>,
}

/// Blocks within sections.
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
    // TODO: Tables? idk
}

impl<'a> Document<'a> {
    pub fn new<S: Into<Cow<'a, str>>>(title: S) -> Self {
        Self {
            title: title.into(),
            sections: Vec::new(),
        }
    }

    fn push_block(&mut self, block: Block<'a>) {
        if let Some(last_section) = self.sections.last_mut() {
            last_section.blocks.push(block);
        } else {
            let prelude_section = self.sections.push_mut(Section::default());
            prelude_section.blocks.push(block);
        }
    }

    pub fn print<P: Print>(&mut self, p: &'a P) {
        p.print(self)
    }

    /// Begin a new section with a header.
    pub fn section<S: Into<Cow<'a, str>>>(&mut self, header: S) {
        self.sections.push(Section {
            header: Some(header.into()),
            blocks: Vec::new(),
        });
    }

    /// Push a paragraph block from `text`.
    pub fn paragraph<S: Into<Cow<'a, str>>>(&mut self, text: S) {
        self.push_block(Block::Paragraph(text.into()));
    }

    /// Push a list of pairs built from an iterator over `&str`.
    ///
    /// ```
    /// use myte_dm::document::Document;
    /// let mut doc = Document::new("Pairs");
    /// doc.pairs(vec![("one", "two"), ("three", "four")]);
    /// let md = doc.render_markdown();
    ///
    /// assert_eq!(md, r#"# Pairs
    ///
    /// *one*: two
    /// *three*: four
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
    /// assert_eq!(md, r#"# List
    ///
    /// - one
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

    pub fn render_markdown(&self) -> String {
        let mut s = String::new();
        s.push_str("# ");
        s.push_str(&self.title);
        s.push_str("\n\n");
        for section in &self.sections {
            if let Some(header) = &section.header {
                s.push_str("## ");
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
                }
                s.push('\n'); // Newline after block contents
                s.push('\n'); // Blank line btwn blocks
            }
        }
        s
    }
}
