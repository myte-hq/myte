//! Export the campaign of the active checkpoint. Work in progress: the popup is empty.

use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear};

use crate::action::Action;
use crate::state::Effect;
use crate::ui::INTERACTIVE;

const MAX_WIDTH: u16 = 60;
const MAX_HEIGHT: u16 = 12;

#[derive(Default)]
pub struct Export;

impl Export {
    pub fn on_action(&mut self, _action: Action) -> Option<Effect> {
        None
    }

    pub fn render(&self, frame: &mut Frame) {
        let frame_area = frame.area();
        let width = frame_area.width.min(MAX_WIDTH);
        let height = frame_area.height.min(MAX_HEIGHT);
        let area = Rect {
            x: frame_area.x + (frame_area.width - width) / 2,
            y: frame_area.y + (frame_area.height - height) / 2,
            width,
            height,
        };

        let block = Block::new()
            .title("Export".fg(INTERACTIVE).bold())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(INTERACTIVE));
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);
    }
}
