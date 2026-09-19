//! Utilities for producing markdown "briefs" from campaign structures.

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
                        output.push_str("- ");
                        output.push_str(item);
                        if !first {
                            output.push('\n');
                        }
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
