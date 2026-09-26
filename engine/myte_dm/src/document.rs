//! Utility for writing markdown documents using text borrowed from a campaign view.
//!
//! This is the bridge between [`myte_core::views`] and the [`persona`](crate::persona) system,
//! wherein context consistency helps the agent stay well behaved.

use myte_core::views::CampaignManifest;

/// Accumulates structured borrowed text for rendering to markdown.
pub struct Document<'a> {
    title: &'a str,
    blocks: Vec<Block<'a>>,
    sections: Vec<Section<'a>>,
}

/// Sections within documents.
pub struct Section<'a> {
    header: &'a str,
    blocks: Vec<Block<'a>>,
}

/// Blocks within sections.
pub enum Block<'a> {
    /// Plain text paragraph, nicely formatted with word wrapping.
    Paragraph(&'a str),
    /// Key-value pairs as a list.
    Pairs(Vec<(&'a str, &'a str)>),
    /// Unordered list.
    List(Vec<&'a str>),
    /// Ordered list.
    Ordered(Vec<&'a str>),
    // TODO: Tables? idk
}

impl<'a> Document<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            blocks: Vec::new(),
            sections: Vec::new(),
        }
    }

    fn push_block(&'a mut self, block: Block<'a>) {
        if let Some(section) = self.sections.last_mut() {
            section.blocks.push(block);
        } else {
            self.blocks.push(block);
        }
    }

    /// Begin a new section.
    pub fn section(&'a mut self, header: &'a str) {
        self.sections.push(Section {
            header,
            blocks: Vec::new(),
        });
    }

    /// Push a paragraph block from `text`.
    pub fn paragraph(&'a mut self, text: &'a str) {
        self.push_block(Block::Paragraph(text));
    }

    /// Push a list block built from an iterator over `&str`.
    pub fn pairs(&'a mut self, items: impl IntoIterator<Item = (&'a str, &'a str)> + 'a) {
        self.push_block(Block::Pairs(items.into_iter().collect()));
    }

    /// Push a list block built from an iterator over `&str`.
    pub fn list(&'a mut self, items: impl IntoIterator<Item = &'a str> + 'a) {
        self.push_block(Block::List(items.into_iter().collect()));
    }

    /// Push an ordered list block built from an iterator over `&str`.
    pub fn ordered(&'a mut self, items: impl IntoIterator<Item = &'a str> + 'a) {
        self.push_block(Block::Ordered(items.into_iter().collect()));
    }
}

/// Print a document-representation of this type. Printed docs borrow data from their source.
/// Documents can be combined to form longer documents, and rendered as Markdown-ready strings.
pub trait Print<'a> {
    /// Print this type a [`Document`] accumulator.
    fn print(&'a self, doc: &'a mut Document<'a>);
}

impl<'a> Print<'a> for CampaignManifest<'a> {
    fn print(&'a self, doc: &'a mut Document<'a>) {
        doc.pairs(vec![
            ("Title", self.brief.title.text.as_str()),
            (
                "Premise",
                self.brief
                    .premise
                    .as_ref()
                    .map(|field| field.text.as_str())
                    .unwrap_or("<none>"),
            ),
        ]);
    }
}
