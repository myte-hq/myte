//! The table popup: the seats of the session. Each party member is a player character of
//! the one player seat, or a companion that the Dungeon Master plays in the World slot.
//! Space or Enter switches the member under the cursor. The hub opens it with `t`.

use myte_core::icons;
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear};

use crate::action::{Action, Edit, Select};
use crate::state::{AppData, Effect};
use crate::ui::{INTERACTIVE, SELECTED, draw_lines};

const WIDTH: u16 = 56;

#[derive(Default)]
pub struct Table {
    cursor: usize,
}

impl Table {
    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        let members: Vec<_> = data.session.active_campaign().members().cloned().collect();
        match action {
            Action::Select(Select::Up | Select::Prev) | Action::Edit(Edit::Type('k')) => {
                self.cursor = self.cursor.saturating_sub(1);
            }
            Action::Select(Select::Down | Select::Next) | Action::Edit(Edit::Type('j')) => {
                self.cursor = (self.cursor + 1).min(members.len().saturating_sub(1));
            }
            Action::Submit | Action::Edit(Edit::Type(' ')) => {
                return members
                    .get(self.cursor)
                    .cloned()
                    .map(Effect::ToggleCompanion);
            }
            _ => {}
        }
        None
    }

    pub fn render(&self, frame: &mut Frame, data: &AppData) {
        let campaign = data.session.active_campaign();
        let roster = &data.session.roster;
        let mut lines = vec![
            Line::from("Press Enter on a character to toggle who controls it.".gray()),
            Line::from("Companions are played by the dungeon master.".gray()),
            Line::default(),
        ];
        let members: Vec<_> = campaign.members().collect();
        if members.is_empty() {
            lines.push(Line::from(
                "The party has no members. Add them in edit mode.".yellow(),
            ));
        }
        for (at, member) in members.into_iter().enumerate() {
            let companion = roster.companions.contains(member);
            let role = match companion {
                true => "companion".magenta(),
                false => "player   ".green(),
            };
            let name = format!(
                " {} {}",
                icons::character(),
                campaign.character_name(member)
            );
            let row = Line::from(vec![role, Span::from(name)]);
            lines.push(match at == self.cursor {
                true => row.style(SELECTED),
                false => row,
            });
        }

        let frame_area = frame.area();
        let width = frame_area.width.min(WIDTH);
        let height = frame_area.height.min(lines.len() as u16 + 2);
        let area = Rect {
            x: frame_area.x + (frame_area.width - width) / 2,
            y: frame_area.y + (frame_area.height - height) / 2,
            width,
            height,
        };
        let block = Block::new()
            .title(" Table ".fg(INTERACTIVE).bold())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(INTERACTIVE));
        let inner = block.inner(area).inner(Margin::new(1, 0));
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);
        draw_lines(frame, inner, lines);
    }
}
