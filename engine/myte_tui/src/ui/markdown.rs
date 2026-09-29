//! The markdown palette for the chat panes.
//!
//! `tui_markdown::from_str` hardwires the crate's `DefaultStyleSheet`.
//! This module spells out the same defaults locally, so each value is
//! tweakable in one place. Output stays identical to `from_str` until
//! you change a value.
//!
//! Every call site must go through [`render`]. That keeps the crate
//! defaults out of the chat panes.

use ratatui::prelude::*;
use tui_markdown::{AlertKind, Options, StyleSheet, from_str_with_options};

/// The markdown palette. Adjust colors and markers here.
#[derive(Clone, Copy)]
pub struct Styles;

impl StyleSheet for Styles {
    /// Style for a heading. `level` is one-based: 1 for `# H1`.
    fn heading(&self, level: u8) -> Style {
        match level {
            1 => Style::new().bold().underlined(),
            2 => Style::new().bold(),
            3 => Style::new().bold().italic(),
            4 => Style::new().white().italic(),
            5 => Style::new().white().italic(),
            _ => Style::new().white().italic(),
        }
    }

    /// Style for inline code and code fences without highlighting.
    fn code(&self) -> Style {
        Style::new().white().on_black()
    }

    /// Style for link labels and destinations.
    fn link(&self) -> Style {
        Style::new().blue().underlined()
    }

    /// Base style for blockquotes.
    fn blockquote(&self) -> Style {
        Style::new().green()
    }

    /// Style for heading attribute metadata.
    fn heading_meta(&self) -> Style {
        Style::new().dim()
    }

    /// Style for front matter blocks.
    fn metadata_block(&self) -> Style {
        Style::new().light_yellow()
    }

    /// Marker before a heading. Empty string omits the marker and its space.
    fn heading_marker(&self, _: u8) -> &str {
        ""
        // match level {
        //     1 => "#",
        //     2 => "##",
        //     3 => "###",
        //     4 => "####",
        //     5 => "#####",
        //     _ => "######",
        // }
    }

    /// Delimiter lines above and below block code.
    fn code_block_fence(&self) -> &str {
        "```"
    }

    /// Style for raw HTML.
    fn html(&self) -> Style {
        Style::new().dim()
    }

    /// Style for inline math.
    fn math_inline(&self) -> Style {
        Style::new().italic().magenta()
    }

    /// Style for display math.
    fn math_display(&self) -> Style {
        Style::new().magenta()
    }

    /// Style for footnote references.
    fn footnote_ref(&self) -> Style {
        Style::new().dim().italic()
    }

    /// Style for footnote definitions.
    fn footnote_def(&self) -> Style {
        Style::new().dim()
    }

    /// Style for definition list terms.
    fn definition_term(&self) -> Style {
        Style::new().bold()
    }

    /// Style for definition list descriptions.
    fn definition_description(&self) -> Style {
        Style::default()
    }

    /// Style for a GFM alert heading and body. Icon and label add bold.
    fn alert(&self, kind: AlertKind) -> Style {
        match kind {
            AlertKind::Note => Style::new().fg(Color::Blue),
            AlertKind::Tip => Style::new().fg(Color::Green),
            AlertKind::Important => Style::new().fg(Color::Magenta),
            AlertKind::Warning => Style::new().fg(Color::Yellow),
            AlertKind::Caution => Style::new().fg(Color::Red),
        }
    }

    /// Icon before a GFM alert label. Empty string omits the icon.
    fn alert_icon(&self, kind: AlertKind) -> &str {
        match kind {
            AlertKind::Note => "\u{2139}\u{FE0F}",
            AlertKind::Tip => "\u{1F4A1}",
            AlertKind::Important => "\u{2757}",
            AlertKind::Warning => "\u{26A0}\u{FE0F}",
            AlertKind::Caution => "\u{1F534}",
        }
    }

    /// Label after a GFM alert icon. Empty string omits the label.
    fn alert_label(&self, kind: AlertKind) -> &str {
        kind.label()
    }

    /// Style for table header cells.
    fn table_header(&self) -> Style {
        Style::new().bold().cyan()
    }

    /// Style for ordinary table cells.
    fn table_cell(&self) -> Style {
        Style::default()
    }

    /// Style for table border characters.
    fn table_border(&self) -> Style {
        Style::new().dark_gray()
    }

    /// Style for image fallback text.
    fn image_alt(&self) -> Style {
        Style::new().dim().italic()
    }
}

/// Render markdown with the local palette.
/// The returned text borrows from `text`.
pub fn render(text: &str) -> Text<'_> {
    from_str_with_options(text, &Options::new(Styles))
}
