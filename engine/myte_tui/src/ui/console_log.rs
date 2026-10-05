use std::collections::VecDeque;

use ratatui::Frame;
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};

use crate::action::Action;
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::wrap::wrap_and_tint;

#[derive(Default)]
pub struct ConsoleState {
    pub log_lines: VecDeque<String>,
    pub scroll: ScrollState,
}

impl ConsoleState {
    pub fn new() -> Self {
        Self::default()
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
        render_log(&mut self.scroll, frame, inner, &self.log_lines)
    }
}

fn render_log(
    scroll: &mut ScrollState,
    frame: &mut Frame,
    area: Rect,
    log_lines: &VecDeque<String>,
) {
    let text = Text::from(
        log_lines
            .iter()
            .map(|line| Line::from(line.as_str()).style(level_style(line)))
            .collect::<Vec<_>>(),
    );
    let lines = wrap_and_tint(text, area.width as usize, Style::default());
    scroll.readjust(area.height, lines.len() as u16);
    frame.render_widget(Paragraph::new(lines).scroll((scroll.offset, 0)), area);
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
