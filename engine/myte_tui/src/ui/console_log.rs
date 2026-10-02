use std::collections::VecDeque;

use ratatui::Frame;
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

use crate::pane::PaneState;
use crate::ui::wrap::wrap_and_tint;

pub fn render(
    frame: &mut Frame,
    pane_state: &mut PaneState,
    focused: bool,
    area: Rect,
    log_lines: &VecDeque<String>,
) {
    let block = crate::ui::pane_block("Console log", focused);
    // Derive the inner rect from the block: its TOP border eats one row,
    // so scroll math on the raw area hides the newest line.
    let inner = block.inner(area);

    let text = Text::from(
        log_lines
            .iter()
            .map(|line| Line::from(line.as_str()).style(level_style(line)))
            .collect::<Vec<_>>(),
    );

    // Wrap before the scroll math: the wrapped line count is the true
    // text height. A plain Paragraph clips long traces at the widget edge.
    let lines = wrap_and_tint(text, inner.width as usize, Style::default());

    // Sticky scroll pins a fresh pane to the tail, so the log live-tails.
    // The first upward scroll unsticks it (Scroll::readjust).
    pane_state.scroll.readjust(inner.height, lines.len() as u16);

    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .scroll((pane_state.scroll.offset, 0)),
        area,
    );
}

/// Tint by tracing level. The fmt layer writes "{timestamp} {LEVEL}
/// {target}:", so the second whitespace field is the level token.
fn level_style(line: &str) -> Style {
    match line.split_whitespace().nth(1) {
        Some("ERROR") => Style::default().fg(Color::Red),
        Some("WARN") => Style::default().fg(Color::Yellow),
        Some("DEBUG") => Style::default().fg(Color::DarkGray),
        Some("TRACE") => Style::default().fg(Color::DarkGray).italic(),
        _ => Style::default().fg(Color::Gray),
    }
}
