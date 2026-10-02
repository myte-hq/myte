use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, List, ListItem};

use crate::persistence::{SessionListItem, SessionListItemKind, is_valid_key};
use crate::state::user_input::UserInput;
use crate::ui;

pub enum Effect {
    Load(String),
    Create(String),
}

pub fn submit(choices: &[SessionListItem], input: &UserInput) -> Option<Effect> {
    let query = input.text.trim();
    match choices
        .iter()
        .position(|i| matches!(i.kind, SessionListItemKind::Valid { .. }) && i.key.contains(query))
    {
        Some(idx) => Some(Effect::Load(choices[idx].key.clone())),
        None if is_valid_key(query) => Some(Effect::Create(query.to_string())),
        None => None,
    }
}

pub fn render(
    frame: &mut Frame,
    area: Rect,
    choices: &[SessionListItem],
    input: &UserInput,
    focused: bool,
) {
    let block = ui::pane_block("Session Select", focused);
    let inner = block.inner(area);

    frame.render_widget(Clear, area);
    frame.render_widget(block, area);

    // One line for the search header, the rest for the results.
    let [search_area, list_area] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(inner);

    // The filter predicate must match on_user_action: the top visible row is
    // always what Enter submits. Whitespace never becomes a session key.
    let raw = input.text.as_str();
    let query = raw.trim();
    let matches: Vec<&SessionListItem> = choices
        .iter()
        .filter(|item| item.key.contains(query))
        .collect();

    let header = Line::from(vec![
        Span::styled("> ", Style::default().fg(Color::Yellow)),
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

    let mut items: Vec<ListItem> = matches
        .iter()
        .map(|session| render_list_item(session))
        .collect();

    // Zero matches on a non-empty query: Enter would create a fresh
    // session under that key. Valid keys show a create hint, invalid
    // keys show why Enter does nothing.
    if items.is_empty() && !query.is_empty() {
        let (text, style) = if is_valid_key(query) {
            ("Enter: new session", Style::default().fg(Color::DarkGray))
        } else {
            ("Invalid session key", Style::default().fg(Color::Red))
        };
        items.push(ListItem::new(Line::from(Span::styled(text, style))));
    }
    let widget = List::new(items);
    frame.render_widget(widget, list_area);
}

fn render_list_item<'a>(item: &'a SessionListItem) -> ListItem<'a> {
    let spans = vec![
        Span::from(item.key.as_str()).bold(),
        Span::from(" "),
        match &item.kind {
            SessionListItemKind::Valid { title } => Span::from(title).gray(),
            SessionListItemKind::Invalid { error } => Span::from(error).red(),
            SessionListItemKind::OtherFileExtension => Span::from("<other file ext>").gray(),
        },
    ];
    ListItem::new(Line::from(spans))
}
