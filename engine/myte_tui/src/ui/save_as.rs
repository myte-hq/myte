use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear};

use crate::action::UserAction;
use crate::persistence::is_valid_key;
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
            UserAction::Submit => {
                // Trimmed text becomes the key. Whitespace at the ends never
                // becomes part of a filename.
                let key = self.input.text.trim();
                // Invalid or empty keys do nothing. The render hint says why.
                if is_valid_key(key) {
                    return Some(Effect::Submit(key.to_string()));
                }
            }
            UserAction::Close => return Some(Effect::Close),
            _ => return None,
        }
        None
    }

    pub fn render(&self, frame: &mut Frame) {
        // Trimmed text is the key that Submit would write.
        let raw = self.input.text.as_str();
        let key = raw.trim();
        let invalid = !key.is_empty() && !is_valid_key(key);

        // Center the popup on the frame, capped at 60 cells wide. The popup
        // grows one row to hold the invalid-key hint.
        let frame_area = frame.area();
        let width = frame_area.width.min(60);
        let height = frame_area.height.min(if invalid { 4 } else { 3 });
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

        // One line for the input, one spare line for the hint. The hint area
        // is zero rows tall unless `invalid` grew the popup.
        let [input_area, hint_area] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(inner);

        let header = Line::from(vec![
            Span::styled("> ", Style::default().fg(Color::Yellow)),
            Span::raw(raw.to_string()),
        ]);
        frame.render_widget(header, input_area);
        // Pin the terminal cursor at the end of the input.
        frame.set_cursor_position(Position {
            x: input_area.x + 2 + raw.chars().count() as u16,
            y: input_area.y,
        });

        // Same hint as the session picker, so both popups explain a dead
        // Enter the same way.
        if invalid {
            frame.render_widget(
                Line::from(Span::styled(
                    format!("invalid key \"{key}\""),
                    Style::default().fg(Color::Red),
                )),
                hint_area,
            );
        }
    }
}
