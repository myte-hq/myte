use std::collections::VecDeque;
use std::time::{Duration, SystemTime};

use humantime::format_duration;
use ratatui::Frame;
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};
use tracing::Level;

use crate::action::Action;
use crate::log::LogEntry;
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::wrap::wrap_and_tint;

/// Width of the relative age column; the longest sub-day age is `23h 59m 59s`.
const AGE_WIDTH: usize = 11;
/// Width of the level column; the longest level name is `ERROR`.
const LEVEL_WIDTH: usize = 5;
/// Width of the tracing target column; longer targets truncate.
const TARGET_WIDTH: usize = 24;
/// Max retained log entries. Diagnostics must not grow memory without bound.
const LOG_ENTRY_CAP: usize = 5_000;

#[derive(Default)]
pub struct ConsoleState {
    pub entries: VecDeque<LogEntry>,
    pub scroll: ScrollState,
}

impl ConsoleState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, entries: impl IntoIterator<Item = LogEntry>) {
        self.entries.extend(entries);
        let overflow = self.entries.len().saturating_sub(LOG_ENTRY_CAP);
        self.entries.drain(..overflow);
    }

    pub fn on_action(&mut self, action: Action, _data: &AppData) -> Option<Effect> {
        match action {
            Action::Scroll(scroll) => {
                self.scroll.process(scroll);
                None
            }
            _ => None,
        }
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect) {
        let block = Block::new()
            .title(vec!["Console".bold()])
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(Color::Magenta));

        let inner = block.inner(area);

        frame.render_widget(block, area);
        render_log(&mut self.scroll, frame, inner, &self.entries)
    }
}

/// Columns before the message: `age level target `.
const PREFIX_WIDTH: usize = AGE_WIDTH + 1 + LEVEL_WIDTH + 1 + TARGET_WIDTH + 1;

fn render_log(
    scroll: &mut ScrollState,
    frame: &mut Frame,
    area: Rect,
    entries: &VecDeque<LogEntry>,
) {
    let message_width = (area.width as usize).saturating_sub(PREFIX_WIDTH);

    let mut lines: Vec<Line> = Vec::new();
    for entry in entries {
        let wrapped = wrap_and_tint(
            Text::from(message(entry)),
            message_width,
            level_style(entry.level),
        );
        for (idx, line) in wrapped.into_iter().enumerate() {
            let mut spans = if idx == 0 {
                vec![
                    Span::styled(
                        fit_column(&age(entry), AGE_WIDTH),
                        Style::default().fg(Color::DarkGray),
                    ),
                    Span::raw(" "),
                    Span::styled(
                        fit_column(&entry.level.to_string(), LEVEL_WIDTH),
                        level_style(entry.level),
                    ),
                    Span::raw(" "),
                    Span::styled(
                        fit_column(&entry.target, TARGET_WIDTH),
                        Style::default().fg(Color::DarkGray),
                    ),
                    Span::raw(" "),
                ]
            } else {
                // Continuation lines align under the message column.
                vec![Span::raw(" ".repeat(PREFIX_WIDTH))]
            };
            spans.extend(line.spans);
            lines.push(Line::from(spans));
        }
    }

    // Scroll by wrapped lines, not by entries, so viewport bounds hold.
    scroll.readjust(area.height, lines.len() as u16);

    let visible: Vec<Line> = lines
        .into_iter()
        .skip(scroll.offset as usize)
        .take(area.height as usize)
        .collect();
    frame.render_widget(Paragraph::new(visible), area);
}

/// Truncate to `width` chars, then pad with spaces to exactly `width`.
fn fit_column(text: &str, width: usize) -> String {
    let truncated: String = text.chars().take(width).collect();
    format!("{truncated:<width$}")
}

fn age(entry: &LogEntry) -> String {
    let elapsed = SystemTime::now()
        .duration_since(entry.timestamp)
        .unwrap_or_default();
    format_duration(Duration::from_secs(elapsed.as_secs())).to_string()
}

fn message(entry: &LogEntry) -> String {
    entry.message.lines().collect::<Vec<_>>().join(" ")
}

fn level_style(level: Level) -> Style {
    match level {
        Level::ERROR => Style::default().fg(Color::Red),
        Level::WARN => Style::default().fg(Color::Yellow),
        Level::INFO => Style::default().fg(Color::Green),
        Level::DEBUG => Style::default().fg(Color::Cyan),
        Level::TRACE => Style::default().fg(Color::DarkGray).italic(),
    }
}
