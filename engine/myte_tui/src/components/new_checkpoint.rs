use myte_dm::session::GameMode;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::action::{Action, Select};
use crate::state::{Effect, TextInputState};

/// Popup that opens a child checkpoint of the active checkpoint.
/// An empty stamp opens a plain child. A stamp opens a child whose first round
/// is a kickoff with the stamp as its kickoff message.
pub struct NewCheckpoint {
    mode: GameMode,
    stamp: TextInputState,
}

impl NewCheckpoint {
    pub fn new(mode: GameMode) -> Self {
        Self {
            mode,
            stamp: TextInputState::new(),
        }
    }

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        match action {
            Action::Edit(edit) => self.stamp.process(edit),
            Action::Select(Select::Left | Select::Right | Select::Up | Select::Down) => {
                self.mode = match self.mode {
                    GameMode::Edit => GameMode::Play,
                    GameMode::Play => GameMode::Edit,
                }
            }
            Action::Submit => {
                let stamp = self.stamp.text.trim();
                return Some(Effect::CreateCheckpoint {
                    mode: self.mode.clone(),
                    stamp: (!stamp.is_empty()).then(|| stamp.to_string()),
                });
            }
            _ => {}
        }
        None
    }

    pub fn render(&self, frame: &mut Frame) {
        let frame_area = frame.area();
        let width = frame_area.width.min(60);
        let inner_width = width.saturating_sub(2).max(1);

        let stamp_prefix = "Stamp: ";
        let stamp_line = Line::from(vec![
            Span::styled(stamp_prefix, Style::new().gray()),
            Span::raw(self.stamp.text.as_str()),
        ]);
        let stamp_rows = (stamp_line.width() as u16 / inner_width) + 1;

        let note = if self.stamp.text.trim().is_empty() {
            "No stamp: the child starts with an empty chat and waits for a message."
        } else {
            "The stamp is the kickoff message of the first round in the child."
        };

        let height = frame_area.height.min(stamp_rows + 7);
        let area = Rect {
            x: frame_area.x + (frame_area.width - width) / 2,
            y: frame_area.y + (frame_area.height - height) / 2,
            width,
            height,
        };

        let block = Block::new()
            .title("New checkpoint")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Gray));
        let inner = block.inner(area);

        frame.render_widget(Clear, area);
        frame.render_widget(block, area);

        let [mode_area, _, stamp_area, _, note_area] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(stamp_rows),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .areas(inner);

        let (edit, play) = match self.mode {
            GameMode::Edit => (Style::new().cyan().bold().reversed(), Style::new().gray()),
            GameMode::Play => (Style::new().gray(), Style::new().green().bold().reversed()),
        };
        frame.render_widget(
            Line::from(vec![
                Span::styled("Mode:  ", Style::new().gray()),
                Span::styled(" Edit ", edit),
                Span::raw(" "),
                Span::styled(" Play ", play),
            ]),
            mode_area,
        );

        frame.render_widget(
            Paragraph::new(stamp_line).wrap(Wrap { trim: false }),
            stamp_area,
        );
        let typed = stamp_prefix.len() as u16 + self.stamp.text.chars().count() as u16;
        frame.set_cursor_position(Position {
            x: stamp_area.x + typed % inner_width,
            y: stamp_area.y + typed / inner_width,
        });

        frame.render_widget(
            Paragraph::new(note)
                .style(Style::new().dark_gray().italic())
                .wrap(Wrap { trim: true }),
            note_area,
        );
    }
}
