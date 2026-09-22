use color_eyre::eyre::Result;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, List, ListItem};

use crate::action::UserAction;
use crate::persistence::{SessionListItem, SessionListItemKind, find_sessions};
use crate::session::Session;
use crate::state::user_input::UserInput;

pub struct SessionPicker {
    choices: Vec<SessionListItem>,
    search: UserInput,
}

pub enum Effect {
    Close,
    Pick(Session),
}

impl SessionPicker {
    pub fn new() -> Result<Self> {
        Ok(Self {
            choices: find_sessions()?,
            search: UserInput::new(),
        })
    }

    pub fn on_user_action(&mut self, action: UserAction) -> Option<Effect> {
        match action {
            UserAction::Input(char) => self.search.push_symbol(char),
            UserAction::EraseSymbol => self.search.erase_symbol(),
            UserAction::EraseWord => self.search.erase_word(),
            UserAction::Clear => self.search.clear(),
            UserAction::Copy => self.search.copy(),
            UserAction::Paste(value) => self.search.paste(value),
            UserAction::Submit => {
                // The selection is the topmost visible entry: the first choice
                // that matches the search query (same predicate as render).
                let query = self.search.text.as_str();
                let idx = self
                    .choices
                    .iter()
                    .position(|item| item.key.contains(query))?;
                // Invalid and other-file rows carry no session; Enter is a no-op.
                if !matches!(self.choices[idx].kind, SessionListItemKind::Valid(_)) {
                    return None;
                }
                // Take the session out by value. The hole left in `choices` is
                // never rendered: the caller resets the popup as soon as it
                // receives the Pick effect.
                let SessionListItemKind::Valid(session) = self.choices.remove(idx).kind else {
                    return None;
                };
                return Some(Effect::Pick(session));
            }
            UserAction::Quit => return Some(Effect::Close),
            _ => return None,
        }
        None
    }

    pub fn render(&self, frame: &mut Frame) {
        // Center the popup on the frame, capped at 60x20 cells.
        let frame_area = frame.area();
        let width = frame_area.width.min(60);
        let height = frame_area.height.min(20);
        let area = Rect {
            x: frame_area.x + (frame_area.width - width) / 2,
            y: frame_area.y + (frame_area.height - height) / 2,
            width,
            height,
        };

        let block = Block::new()
            .title("Session picker...")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Gray));
        let inner = block.inner(area);

        frame.render_widget(Clear, area);
        frame.render_widget(block, area);

        // One line for the search header, the rest for the results.
        let [search_area, list_area] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(inner);

        let query = self.search.text.as_str();
        let matches: Vec<&SessionListItem> = self
            .choices
            .iter()
            .filter(|item| item.key.contains(query))
            .collect();

        let header = Line::from(vec![
            Span::styled("> ", Style::default().fg(Color::Yellow)),
            Span::raw(query.to_string()),
            Span::styled(
                format!("  {} results", matches.len()),
                Style::default().fg(Color::DarkGray),
            ),
        ]);
        frame.render_widget(header, search_area);
        // Pin the terminal cursor at the end of the query.
        frame.set_cursor_position(Position {
            x: search_area.x + 2 + query.chars().count() as u16,
            y: search_area.y,
        });

        let widget = List::new(matches.iter().map(|session| render_list_item(session)));
        frame.render_widget(widget, list_area);
    }
}

fn render_list_item<'a>(item: &'a SessionListItem) -> ListItem<'a> {
    let spans = vec![
        Span::from(item.key.as_str()).bold(),
        Span::from(" "),
        match &item.kind {
            SessionListItemKind::Valid(session) => Span::from(
                session
                    .title
                    .clone()
                    .unwrap_or("<unnamed session>".to_string()),
            )
            .gray(),
            SessionListItemKind::Invalid(error) => Span::from(error).red(),
            SessionListItemKind::OtherFileExtension => Span::from("<other file ext>").gray(),
        },
    ];
    ListItem::new(Line::from(spans))
}
