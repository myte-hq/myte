use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Text};
use ratatui::widgets::Paragraph;

use crate::session::Session;

pub fn render(frame: &mut Frame, area: Rect, session: &Session) {
    let mut lines = Vec::new();

    for (id, checkpoint) in session.checkpoint_tree.iter() {
        lines.push(Line::from("checkpoint!"))
    }

    frame.render_widget(Text::from(lines), area);
}
