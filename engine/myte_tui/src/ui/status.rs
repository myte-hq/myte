use myte_core::campaign::Campaign;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::session::Session;

pub fn render_status_lines<'a>(session: &'a Session, campaign: &'a Campaign) -> Text<'a> {
    let mut first_line = Vec::new();

    // if let Some(session_title) = session.title

    let title: String = campaign
        .directives
        .title
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or("<untitled campaign>".to_string());

    first_line.push(Span::from(title).fg(Color::Blue));

    Text::from(vec![Line::from(first_line)])
}

pub fn build_status_pane(status: Text<'_>) -> impl Widget {
    Paragraph::new(status).block(
        Block::new()
            .borders(Borders::TOP | Borders::BOTTOM)
            .border_style(Style::default().fg(Color::Gray)),
    )
}
