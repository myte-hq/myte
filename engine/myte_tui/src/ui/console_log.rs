use std::collections::VecDeque;
use std::time::{Duration, SystemTime};

use humantime::format_duration;
use ratatui::Frame;
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Row, Table};
use tracing::Level;

use crate::action::Action;
use crate::log::LogEntry;
use crate::state::{AppData, Effect, ScrollState};

/// Width of the relative age column; the longest sub-day age is `23h 59m 59s`.
const AGE_WIDTH: u16 = 11;
/// Width of the level column; the longest level name is `ERROR`.
const LEVEL_WIDTH: u16 = 5;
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

    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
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
            .title("Console")
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(Color::Magenta));

        let inner = block.inner(area);

        frame.render_widget(block, area);
        render_log(&mut self.scroll, frame, inner, &self.entries)
    }
}

fn render_log(
    scroll: &mut ScrollState,
    frame: &mut Frame,
    area: Rect,
    entries: &VecDeque<LogEntry>,
) {
    scroll.readjust(area.height, entries.len() as u16);

    let rows = entries
        .iter()
        .skip(scroll.offset as usize)
        .take(area.height as usize)
        .map(|entry| {
            Row::new([
                Line::from(age(entry)).dark_gray(),
                Line::from(entry.level.to_string()).style(level_style(entry.level)),
                Line::from(entry.target.as_str()).dark_gray(),
                Line::from(message(entry)),
            ])
        });

    let widths = [
        Constraint::Length(AGE_WIDTH),
        Constraint::Length(LEVEL_WIDTH),
        Constraint::Fill(1),
        Constraint::Fill(2),
    ];

    frame.render_widget(Table::new(rows, widths), area);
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