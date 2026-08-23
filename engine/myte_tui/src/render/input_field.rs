use ratatui::style::{Color, Style};
use ratatui::text::{Line, Text};
use ratatui::widgets::{Block, Borders, Paragraph, Widget};

use crate::render::wrap::wrap_and_tint;

pub fn render_input_lines(user_input: &str, width: usize) -> Vec<Line<'_>> {
    // Use split('\n') instead of Text::from (which calls str::lines()).
    // str::lines() drops a trailing newline, so the cursor would land on
    // the wrong line when user_input ends with '\n'.
    wrap_and_tint(
        Text::from(user_input.split('\n').map(Line::from).collect::<Vec<_>>()),
        width,
        Style::default(),
    )
}

pub fn build_input_field(input_lines: Vec<Line<'_>>, border_color: Color) -> impl Widget {
    Paragraph::new(Text::from(input_lines)).block(
        Block::new()
            .borders(Borders::TOP | Borders::BOTTOM)
            .border_style(Style::default().fg(border_color)),
    )
}
