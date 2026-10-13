use myte_dm::session::GameMode;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::action::{Action, Select};
use crate::state::{Effect, TextInputState};

/// Popup that stamps and locks the active checkpoint, and opens a child of it.
/// The child kicks off with the context of the parent chat and the optional message.
/// A locked checkpoint keeps its stamp: the popup then opens a branch, and only
/// the message is open to edits.
pub struct NewCheckpoint {
    mode: GameMode,
    stamp: TextInputState,
    message: TextInputState,
    field: Field,
    /// True when the active checkpoint is locked already.
    stamp_fixed: bool,
    /// True after a submit with no stamp.
    stamp_missing: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Stamp,
    Message,
}

impl NewCheckpoint {
    /// `stamp` is the stamp of the active checkpoint, when it is locked.
    pub fn new(mode: GameMode, stamp: Option<&str>) -> Self {
        let stamp_fixed = stamp.is_some();
        Self {
            mode,
            stamp: TextInputState {
                text: stamp.unwrap_or_default().to_string(),
            },
            message: TextInputState::new(),
            field: if stamp_fixed {
                Field::Message
            } else {
                Field::Stamp
            },
            stamp_fixed,
            stamp_missing: false,
        }
    }

    /// True when Up and Down move between the stamp and the message.
    pub fn switches_fields(&self) -> bool {
        !self.stamp_fixed
    }

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        match action {
            Action::Edit(edit) => match self.field {
                Field::Stamp => self.stamp.process(edit),
                Field::Message => self.message.process(edit),
            },
            Action::Select(Select::Left | Select::Right) => {
                self.mode = match self.mode {
                    GameMode::Edit => GameMode::Play,
                    GameMode::Play => GameMode::Edit,
                }
            }
            Action::Select(Select::Up | Select::Down) if self.switches_fields() => {
                self.field = match self.field {
                    Field::Stamp => Field::Message,
                    Field::Message => Field::Stamp,
                }
            }
            Action::Submit => {
                let stamp = self.stamp.text.trim();
                if stamp.is_empty() {
                    self.stamp_missing = true;
                    self.field = Field::Stamp;
                    return None;
                }
                let message = self.message.text.trim();
                return Some(Effect::CreateCheckpoint {
                    mode: self.mode.clone(),
                    stamp: stamp.to_string(),
                    message: (!message.is_empty()).then(|| message.to_string()),
                });
            }
            _ => {}
        }
        None
    }

    fn note(&self) -> Span<'static> {
        if self.stamp_fixed {
            "This checkpoint is stamped already. The child is a branch with the same stamp and context."
                .dark_gray()
                .italic()
        } else if self.stamp_missing && self.stamp.text.trim().is_empty() {
            "Write a stamp: it labels the current checkpoint, which closes."
                .red()
                .italic()
        } else {
            "The stamp labels and closes the current checkpoint. The child kicks off with \
             the last reply here as context, and the message as instructions."
                .dark_gray()
                .italic()
        }
    }

    pub fn render(&self, frame: &mut Frame) {
        let frame_area = frame.area();
        let width = frame_area.width.min(60);
        let inner_width = width.saturating_sub(2).max(1);

        let stamp_style = if self.stamp_fixed {
            Style::new().magenta()
        } else {
            Style::new()
        };
        let stamp = TextField::new("Stamp:   ", &self.stamp.text, stamp_style, inner_width);
        let message = TextField::new("Message: ", &self.message.text, Style::new(), inner_width);
        let note = self.note();
        // Word wrap can take one row more than the plain width needs.
        let note_rows = note.width() as u16 / inner_width + 2;
        let note = Paragraph::new(note).wrap(Wrap { trim: true });

        let height = frame_area
            .height
            .min(stamp.rows + message.rows + note_rows + 6);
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

        let [mode_area, _, stamp_area, message_area, _, note_area] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(stamp.rows),
            Constraint::Length(message.rows),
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
                Span::styled("Mode:    ", Style::new().gray()),
                Span::styled(" Edit ", edit),
                Span::raw(" "),
                Span::styled(" Play ", play),
            ]),
            mode_area,
        );

        stamp.render(frame, stamp_area, self.field == Field::Stamp);
        message.render(frame, message_area, self.field == Field::Message);
        frame.render_widget(note, note_area);
    }
}

/// One labeled text input of the popup, wrapped to the popup width.
struct TextField<'a> {
    label: &'static str,
    text: &'a str,
    style: Style,
    width: u16,
    rows: u16,
}

impl<'a> TextField<'a> {
    fn new(label: &'static str, text: &'a str, style: Style, width: u16) -> Self {
        let typed = (label.len() + text.chars().count()) as u16;
        Self {
            label,
            text,
            style,
            width,
            rows: typed / width + 1,
        }
    }

    fn render(&self, frame: &mut Frame, area: Rect, focused: bool) {
        let label = if focused {
            Style::new().yellow().bold()
        } else {
            Style::new().gray()
        };
        let line = Line::from(vec![
            Span::styled(self.label, label),
            Span::styled(self.text, self.style),
        ]);
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
        if focused {
            let typed = (self.label.len() + self.text.chars().count()) as u16;
            frame.set_cursor_position(Position {
                x: area.x + typed % self.width,
                y: area.y + typed / self.width,
            });
        }
    }
}
