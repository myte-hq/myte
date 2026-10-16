//! The markdown palette for the chat panes.
//!
//! `tui_markdown::from_str` hardwires the crate's `DefaultStyleSheet`.
//! This module spells out the same defaults locally, so each value is
//! tweakable in one place. Output stays identical to `from_str` until
//! you change a value.
//!
//! Every call site must go through [`render`]. That keeps the crate
//! defaults out of the chat panes.
//!
//! [`render`] also draws mermaid diagrams with `mermaid_text`. A diagram
//! must fit the width of the call site, so each call site gives the width
//! that its frame leaves for content.

use mermaid_text::{RenderOptions, render_with_options};
use ratatui::prelude::*;
use tui_markdown::{AlertKind, Options, StyleSheet, from_str_with_options};

use crate::ui::wrap::{Measure, wrap_markdown};

/// The markdown palette. Adjust colors and markers here.
#[derive(Clone, Copy)]
pub struct Styles;

impl Styles {
    /// Style for a mermaid diagram.
    fn diagram(&self) -> Style {
        Style::default()
    }
}

impl StyleSheet for Styles {
    /// Style for a heading. `level` is one-based: 1 for `# H1`.
    fn heading(&self, level: u8) -> Style {
        match level {
            1 => Style::new().green().bold().underlined(),
            2 => Style::new().blue().bold(),
            3 => Style::new().yellow().bold(),
            4 => Style::new().bold(),
            5 => Style::new().bold(),
            _ => Style::new().bold(),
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
    fn heading_marker(&self, level: u8) -> &str {
        match level {
            1 => "█",
            2 => "▌",
            3 => "▎",
            4 => "▏",
            5 => "▏",
            _ => "▏",
        }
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

/// Render markdown with the local palette. The returned text borrows from `text`.
///
/// A closed `mermaid` fence at the left margin renders as a diagram, at most
/// `width` columns wide. A fence that does not parse or fit keeps its source.
/// An open fence also keeps its source, so a diagram shows only after the
/// stream closes it.
pub fn render(text: &str, width: usize) -> Text<'_> {
    let options = Options::new(Styles);
    let mut out = Text::default();
    let mut rest = 0;
    for fence in mermaid_fences(text) {
        let Some(diagram) = diagram(fence.body, width) else {
            continue;
        };
        append(
            &mut out,
            from_str_with_options(&text[rest..fence.start], &options),
        );
        append(&mut out, diagram);
        rest = fence.end;
    }
    append(&mut out, from_str_with_options(&text[rest..], &options));
    out
}

/// Render markdown into a column `width` columns wide, wrapped to [`Measure::of`] the column.
/// `base` is the default style, as in [`wrap_markdown`].
pub fn wrapped(text: &str, width: usize, base: Style) -> Vec<Line<'static>> {
    wrap_markdown(render(text, width), Measure::of(width), base)
}

/// Add the lines of `next` to `out`, with one blank line between two blocks.
fn append<'a>(out: &mut Text<'a>, next: Text<'a>) {
    if next.lines.is_empty() {
        return;
    }
    if !out.lines.is_empty() {
        out.lines.push(Line::default());
    }
    out.lines.extend(next.lines);
}

fn diagram(source: &str, width: usize) -> Option<Text<'static>> {
    let options = RenderOptions {
        max_width: Some(width),
        max_width_strict: true,
        ..RenderOptions::default()
    };
    let drawn = render_with_options(source, &options).ok()?;
    let style = Styles.diagram();
    let mut rows: Vec<&str> = Vec::new();
    for row in drawn.trim_start_matches('\n').trim_end().lines() {
        let row = row.trim_end();
        if is_rail(row) && rows.last() == Some(&row) {
            continue;
        }
        rows.push(row);
    }
    Some(
        rows.into_iter()
            .map(|row| Line::styled(row.to_owned(), style))
            .collect(),
    )
}

/// A row with only vertical strokes. mermaid-text spaces layers with runs of
/// such rows. One row of a run shows the same edges as the whole run.
fn is_rail(row: &str) -> bool {
    row.chars()
        .all(|c| matches!(c, ' ' | '│' | '┆' | '┃' | '║'))
}

/// A closed `mermaid` fence. `start..end` spans the fence lines too.
struct Fence<'a> {
    start: usize,
    end: usize,
    body: &'a str,
}

/// The opening line of a fenced code block.
struct Opening {
    marker: char,
    len: usize,
    mermaid: bool,
}

/// The closed `mermaid` fences of `text`. Only a fence at the left margin
/// counts: an indented fence can belong to a list item. The scan tracks all
/// other fences too, so a fence inside a code block does not count.
fn mermaid_fences(text: &str) -> Vec<Fence<'_>> {
    let mut fences = Vec::new();
    let mut open: Option<(Opening, usize, usize)> = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        match &open {
            None => open = opening(line).map(|opening| (opening, start, offset)),
            Some((opening, fence_start, body_start)) if closes(line, opening) => {
                if opening.mermaid {
                    fences.push(Fence {
                        start: *fence_start,
                        end: offset,
                        body: &text[*body_start..start],
                    });
                }
                open = None;
            }
            Some(_) => {}
        }
    }
    fences
}

/// Split a line into its indent, the marker char and the marker run length.
fn marker_run(line: &str) -> Option<(usize, char, usize, &str)> {
    let trimmed = line.trim_start_matches(' ');
    let indent = line.len() - trimmed.len();
    let marker = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let rest = trimmed.trim_start_matches(marker);
    (indent <= 3).then_some((indent, marker, trimmed.len() - rest.len(), rest))
}

fn opening(line: &str) -> Option<Opening> {
    let (indent, marker, len, info) = marker_run(line)?;
    let info = info.trim();
    if len < 3 || (marker == '`' && info.contains('`')) {
        return None;
    }
    Some(Opening {
        marker,
        len,
        mermaid: indent == 0 && info.split_whitespace().next() == Some("mermaid"),
    })
}

fn closes(line: &str, opening: &Opening) -> bool {
    marker_run(line).is_some_and(|(_, marker, len, rest)| {
        marker == opening.marker && len >= opening.len && rest.trim().is_empty()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::PROSE_WIDTH;

    fn plain(text: &Text) -> Vec<String> {
        text.lines.iter().map(ToString::to_string).collect()
    }

    const FLOW: &str = "graph LR\n    A[Gate] --> B[Mill]\n";

    #[test]
    fn text_without_diagrams_renders_as_before() {
        let text = "# Title\n\nSome *prose*.\n\n```rust\nfn main() {}\n```\n\n- one\n- two\n";
        assert_eq!(
            render(text, 80),
            from_str_with_options(text, &Options::new(Styles))
        );
    }

    #[test]
    fn a_closed_fence_renders_as_a_diagram() {
        let text = format!("Before.\n\n```mermaid\n{FLOW}```\n\nAfter.\n");
        let lines = plain(&render(&text, 80));
        assert_eq!(lines.first().map(String::as_str), Some("Before."));
        assert_eq!(lines.last().map(String::as_str), Some("After."));
        assert!(lines.iter().any(|line| line.contains("│ Gate │")));
        assert!(!lines.iter().any(|line| line.contains("mermaid")));
        assert_eq!(lines[1], "");
        assert_eq!(lines[lines.len() - 2], "");
    }

    #[test]
    fn a_diagram_fits_the_width_or_keeps_its_source() {
        let text = format!("```mermaid\n{FLOW}```\n");
        let wide = render(&text, 80);
        assert!(wide.lines.iter().all(|line| line.width() <= 80));
        assert!(!plain(&wide).iter().any(|line| line.contains("-->")));

        let narrow = plain(&render(&text, 8));
        assert!(
            narrow
                .iter()
                .any(|line| line.contains("A[Gate] --> B[Mill]"))
        );
    }

    #[test]
    fn a_diagram_has_no_repeated_rail_rows() {
        let text = "```mermaid\ngraph TD\n    R[Realm] --> N[North]\n    R --> S[South]\n    N --> K[Keep]\n```\n";
        let lines = plain(&render(text, 80));
        assert!(lines.iter().any(|line| line.contains("│ Keep │")));
        assert!(
            lines
                .windows(2)
                .all(|pair| !(is_rail(&pair[0]) && pair[0] == pair[1]))
        );
    }

    #[test]
    fn an_open_fence_keeps_its_source() {
        let text = format!("```mermaid\n{FLOW}");
        let lines = plain(&render(&text, 80));
        assert!(
            lines
                .iter()
                .any(|line| line.contains("A[Gate] --> B[Mill]"))
        );
    }

    #[test]
    fn only_top_level_fences_render() {
        let nested = format!("- item\n\n  ```mermaid\n  {FLOW}  ```\n");
        assert!(mermaid_fences(&nested).is_empty());

        let quoted = format!("````markdown\n```mermaid\n{FLOW}```\n````\n");
        assert!(mermaid_fences(&quoted).is_empty());

        let tilde = format!("~~~mermaid\n{FLOW}```\n~~~\n");
        let fences = mermaid_fences(&tilde);
        assert_eq!(fences.len(), 1);
        assert_eq!(fences[0].body, format!("{FLOW}```\n"));
    }

    fn widest(lines: &[Line]) -> usize {
        lines.iter().map(Line::width).max().unwrap_or(0)
    }

    fn words(n: usize) -> String {
        vec!["word"; n].join(" ")
    }

    #[test]
    fn prose_wraps_at_the_prose_width_in_a_wide_column() {
        let lines = wrapped(&words(60), 120, Style::default());
        assert_eq!(widest(&lines), PROSE_WIDTH);
        assert!(lines.len() > 1);
    }

    #[test]
    fn code_blocks_wrap_at_the_column_width() {
        let text = format!("```\n{}\n```\n\nAfter.\n", words(30));
        let lines = wrapped(&text, 120, Style::default());
        assert_eq!(lines[1].width(), 120);
        assert_eq!(lines.last().map(ToString::to_string), Some("After.".into()));
    }

    #[test]
    fn prose_after_a_code_block_wraps_at_the_prose_width() {
        let text = format!("```\nx\n```\n\n{}\n", words(60));
        let lines = wrapped(&text, 120, Style::default());
        assert_eq!(widest(&lines[3..]), PROSE_WIDTH, "{lines:?}");
    }

    #[test]
    fn code_blocks_in_a_quote_wrap_at_the_column_width() {
        let text = format!("> ```\n> {}\n> ```\n", words(30));
        let lines = wrapped(&text, 120, Style::default());
        assert!(widest(&lines) > PROSE_WIDTH, "{lines:?}");
    }

    #[test]
    fn tables_keep_the_column_width() {
        let cell = vec!["cell"; 4].join(" ");
        let text = format!(
            "| a | b | c | d |\n|---|---|---|---|\n| {cell} | {cell} | {cell} | {cell} |\n"
        );
        let lines = wrapped(&text, 120, Style::default());
        assert!(widest(&lines) > PROSE_WIDTH);
        assert!(widest(&lines) <= 120);
    }
}
