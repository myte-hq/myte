use color_eyre::eyre::Result;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear};

use crate::action::UserAction;
use crate::state::user_input::UserInput;

pub struct SaveAs {
    input: UserInput,
}

pub enum Effect {
    Close,
    Submit(String),
}

impl SaveAs {
    pub fn new(key: &str) -> Self {
        Self {
            input: UserInput {
                text: key.to_string(),
            },
        }
    }

    pub fn on_user_action(&mut self, action: UserAction) -> Option<Effect> {
        match action {
            UserAction::Input(char) => self.input.push_symbol(char),
            UserAction::EraseSymbol => self.input.erase_symbol(),
            UserAction::EraseWord => self.input.erase_word(),
            UserAction::Clear => self.input.clear(),
            UserAction::Copy => self.input.copy(),
            UserAction::Paste(value) => self.input.paste(value),
            UserAction::Submit => return Some(Effect::Submit(self.input.text.clone())),
            UserAction::Quit => return Some(Effect::Close),
            _ => return None,
        }
        None
    }

    pub fn render(&self, frame: &mut Frame) {
        // Center the popup on the frame, capped at 60x20 cells.
        let frame_area = frame.area();
        let width = frame_area.width.min(60);
        let height = frame_area.height.min(3);
        let area = Rect {
            x: frame_area.x + (frame_area.width - width) / 2,
            y: frame_area.y + (frame_area.height - height) / 2,
            width,
            height,
        };

        let block = Block::new()
            .title("Save session as...")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Gray));
        let inner = block.inner(area);

        frame.render_widget(Clear, area);
        frame.render_widget(block, area);

        let text = self.input.text.as_str();

        let header = Line::from(vec![
            Span::styled("> ", Style::default().fg(Color::Yellow)),
            Span::raw(text.to_string()),
        ]);
        frame.render_widget(header, inner);
        // Pin the terminal cursor at the end of the query.
        frame.set_cursor_position(Position {
            x: inner.x + 2 + text.chars().count() as u16,
            y: inner.y,
        });
    }
}
