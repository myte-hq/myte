//! Utilities for producing markdown "briefs" from campaign structures.

use crate::campaign::Campaign;

/// A structured "brief" object. Serves as an intermediate representation
/// of some source data that can be rendered as markdown.
pub struct Brief {
    /// Content blocks of this brief, rendered top to bottom.
    pub blocks: Vec<Block>,
}

impl Brief {
    /// Render this brief as markdown text.
    ///
    /// Blocks are emitted top to bottom, separated by newlines.
    /// [`Block::Nested`] briefs are rendered inline where they appear.
    pub fn render_markdown(&self) -> String {
        let mut output = String::new();
        for block in &self.blocks {
            if !output.is_empty() {
                output.push('\n');
            }
            match block {
                Block::Paragraph { text } => {
                    output.push_str(text);
                }
                Block::Section { title: header } => {
                    output.push_str("# ");
                    output.push_str(header);
                }
                Block::List { items } => {
                    let mut first = true;
                    for item in items {
                        if !first {
                            output.push('\n');
                        }
                        output.push_str("- ");
                        output.push_str(item);
                        first = false;
                    }
                }
                Block::Nested { brief } => {
                    let text = brief.render_markdown();
                    output.push_str(&text);
                }
            }
        }

        output
    }
}

/// A single content block inside a [`Brief`].
pub enum Block {
    /// Plain text paragraph.
    Paragraph {
        /// Paragraph text.
        text: String,
    },
    /// A section header.
    Section {
        /// Header text, rendered after a `#` prefix.
        title: String,
    },
    /// A list of text items.
    List {
        /// Item texts, rendered one per line after a `-` prefix.
        items: Vec<String>,
    },
    /// A list of nested blocks.
    Nested {
        /// The nested brief.
        brief: Brief,
    },
}

/// Conversion into a [`Brief`].
///
/// Lets generic rendering and command code accept anything that can
/// produce a brief, including a [`Brief`] itself.
pub trait IntoBrief {
    /// Convert this value into a [`Brief`].
    fn into_brief(self) -> Brief;
}

impl IntoBrief for Brief {
    fn into_brief(self) -> Brief {
        self
    }
}

/// Resolution of owned data into a renderable form by looking it up against a [`Campaign`].
///
/// Some campaign data stores only [`Id`](crate::id::Id) references, for example
/// the link tables in the [`WorldGraph`](crate::graph::WorldGraph).
/// Implementors resolve those references into fuller views that can be rendered.
pub trait Resolve {
    /// The resolved form of `Self`, borrowing from the [`Campaign`].
    type Resolved<'a>: IntoBrief;

    /// Resolve this value, using the given [`Campaign`] as the lookup source.
    fn resolve<'a>(self, campaign: &'a Campaign) -> Self::Resolved<'a>;
}
