//! A popup that asks the user to confirm a change that undo cannot take back.
//! Enter or y applies the effect. Any other key closes the popup.

use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear};

use crate::action::{Action, Edit};
use crate::state::Effect;
use crate::ui::draw_lines;
use crate::ui::wrap::wrap_and_tint;

const WIDTH: u16 = 64;

pub struct Confirm {
    title: String,
    /// What Enter does, for the hint bar.
    verb: &'static str,
    body: Vec<Line<'static>>,
    effect: Option<Effect>,
}

impl Confirm {
    pub fn new(
        title: String,
        verb: &'static str,
        body: Vec<Line<'static>>,
        effect: Effect,
    ) -> Self {
        Self {
            title,
            verb,
            body,
            effect: Some(effect),
        }
    }

    pub fn verb(&self) -> &'static str {
        self.verb
    }

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        match action {
            Action::Submit | Action::Edit(Edit::Type('y')) => self.effect.take(),
            _ => Some(Effect::ClosePopup),
        }
    }

    pub fn render(&self, frame: &mut Frame) {
        let frame_area = frame.area();
        let width = frame_area.width.min(WIDTH);
        let inner_width = width.saturating_sub(4).max(1) as usize;

        let mut lines = Vec::new();
        for (index, line) in self.body.iter().enumerate() {
            if index > 0 {
                lines.push(Line::default());
            }
            lines.extend(wrap_and_tint(
                Text::from(line.clone()),
                inner_width,
                Style::new(),
            ));
        }

        let height = frame_area.height.min(lines.len() as u16 + 2);
        let area = Rect {
            x: frame_area.x + (frame_area.width - width) / 2,
            y: frame_area.y + (frame_area.height - height) / 2,
            width,
            height,
        };
        let block = Block::new()
            .title(format!(" {} ", self.title).red().bold())
            .title_bottom(format!(" Enter: {}, Esc: cancel ", self.verb.to_lowercase()).red())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().red());
        let inner = block.inner(area).inner(Margin::new(1, 0));
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);
        draw_lines(frame, inner, lines);
    }
}
