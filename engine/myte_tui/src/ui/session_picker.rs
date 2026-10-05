use ratatui::prelude::*;
use ratatui::widgets::{Clear, List, ListItem};

use crate::action::Action;
use crate::persistence::{SessionKind, SessionListItem, SessionListItemKind, is_valid_key};
use crate::state::{AppData, Effect};
use crate::user_input::UserInput;

#[derive(Default)]
pub struct SessionPicker {
    input: UserInput,
}

impl SessionPicker {
    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        match action {
            Action::Edit(edit) => {
                self.input.process(edit);
                None
            }
            Action::Submit => submit(&data.session_dir, &mut self.input),
            _ => None,
        }
    }

    pub fn render(&self, frame: &mut Frame, area: Rect, data: &AppData, focused: bool) {
        render(frame, area, &data.session_dir, &self.input, focused)
    }
}

fn is_enter_target(item: &SessionListItem, query: &str) -> bool {
    matches!(item.kind, SessionListItemKind::Valid { .. }) && item.key.contains(query)
}

fn submit(choices: &[SessionListItem], input: &mut UserInput) -> Option<Effect> {
    let query = input.text.trim();
    if query.is_empty() {
        return Some(Effect::ContinueActiveSession);
    }
    let effect = match choices.iter().position(|i| is_enter_target(i, query)) {
        Some(idx) => Some(Effect::EnterSession(choices[idx].key.clone())),
        None if is_valid_key(query) => Some(Effect::EnterSession(query.to_string())),
        None => None,
    };
    if effect.is_some() {
        input.clear()
    };
    effect
}

fn render(
    frame: &mut Frame,
    area: Rect,
    choices: &[SessionListItem],
    input: &UserInput,
    focused: bool,
) {
    // One line for the search header, the rest for the results.
    let [search_area, list_area] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(area);

    // The filter predicate must match on_user_action: the top visible row is
    // always what Enter submits. Whitespace never becomes a session key.
    let raw = input.text.as_str();
    let query = raw.trim();
    let matches: Vec<&SessionListItem> = choices
        .iter()
        .filter(|item| is_enter_target(item, query))
        .collect();

    let header = Line::from(vec![
        Span::styled("❯ ", Style::default().fg(Color::Yellow)),
        Span::raw(raw.to_string()),
        Span::styled(
            format!("  {} results", matches.len()),
            Style::default().fg(Color::DarkGray),
        ),
    ]);
    frame.render_widget(header, search_area);
    // Pin the terminal cursor at the end of the query, but only while
    // focused: an unfocused pane must not own the cursor.
    if focused {
        frame.set_cursor_position(Position {
            x: search_area.x + 2 + raw.chars().count() as u16,
            y: search_area.y,
        });
    }

    let mut items: Vec<ListItem> = Vec::new();
    if query.is_empty() {
        items.push(ListItem::new(Line::from(vec![
            Span::from("Enter: Continue active session")
                .yellow()
                .italic(),
        ])));
    }

    items.extend(matches.iter().map(|session| render_list_item(session)));

    // Zero matches on a non-empty query: Enter would create a fresh
    // session under that key. Valid keys show a create hint, invalid
    // keys show why Enter does nothing.
    if items.is_empty() && !query.is_empty() {
        let (text, style) = if is_valid_key(query) {
            (
                "Enter: New session",
                Style::default().fg(Color::Green).italic(),
            )
        } else {
            (
                "Invalid session key",
                Style::default().fg(Color::Red).italic(),
            )
        };
        items.push(ListItem::new(Line::from(Span::styled(text, style))));
    }
    let widget = List::new(items);
    frame.render_widget(widget, list_area);
}

fn render_list_item<'a>(item: &'a SessionListItem) -> ListItem<'a> {
    let spans: Vec<Span> = vec![
        Some(
            if matches!(
                item.kind,
                SessionListItemKind::Valid {
                    kind: SessionKind::Anon,
                    ..
                }
            ) {
                Span::from("Anonymous Session").blue().bold().italic()
            } else {
                Span::from(item.key.as_str()).bold()
            },
        ),
        Some(Span::from(" ")),
        match &item.kind {
            SessionListItemKind::Valid { title, .. } => Some(Span::from(title).gray()),
            SessionListItemKind::Invalid { error } => Some(Span::from(error).red()),
            SessionListItemKind::OtherFileExtension => Some(Span::from("<other file ext>").gray()),
        },
    ]
    .into_iter()
    .flatten()
    .collect();
    ListItem::new(Line::from(spans))
}
