//! Utilities for producing markdown "briefs" from campaign structures.

use crate::campaign::Campaign;

/// A structured "brief" object. Serves as an intermediate representation
/// of some source data that can be rendered as markdown.
pub struct Brief {
    pub blocks: Vec<Block>,
}

impl Brief {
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

pub enum Block {
    /// Plain text paragraph.
    Paragraph { text: String },
    /// A section header.
    Section { title: String },
    /// A list of text items.
    List { items: Vec<String> },
    /// A list of nested blocks.
    Nested { brief: Brief },
}

pub trait IntoBrief {
    fn into_brief(self) -> Brief;
}

impl IntoBrief for Brief {
    fn into_brief(self) -> Brief {
        self
    }
}

pub trait Resolve {
    type Resolved<'a>: IntoBrief;

    fn resolve<'a>(self, campaign: &'a Campaign) -> Self::Resolved<'a>;
}
