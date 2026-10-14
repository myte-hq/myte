use myte_core::icons;
use ratatui::prelude::*;
use ratatui::widgets::{List, ListItem};

use crate::action::Action;
use crate::persistence::{SessionKind, SessionListItem, SessionListItemKind, is_valid_key};
use crate::state::{AppData, Effect, TextInputState};

#[derive(Default)]
pub struct SessionPicker {
    input: TextInputState,
}

impl SessionPicker {
    pub fn input(&self) -> &str {
        &self.input.text
    }

    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        match action {
            Action::Edit(edit) => {
                self.input.process(edit);
                None
            }
            Action::Submit => submit(&data.session_dir, &mut self.input),
            Action::SubmitNew => submit_new(&data.session_dir, &mut self.input),
            _ => None,
        }
    }

    pub fn render(&self, frame: &mut Frame, area: Rect, data: &AppData, focused: bool) {
        render(
            frame,
            area.inner(Margin::new(1, 0)),
            &data.session_dir,
            &self.input,
            focused,
        )
    }
}

fn is_enter_target(item: &SessionListItem, query: &str) -> bool {
    matches!(item.kind, SessionListItemKind::Valid { .. }) && item.key.contains(query)
}

/// A taken key has a session file on disk. Non-json files never block:
/// they are not sessions, so `enter_session` still creates the json.
fn is_taken(choices: &[SessionListItem], query: &str) -> bool {
    choices.iter().any(|item| {
        item.key == query && !matches!(item.kind, SessionListItemKind::OtherFileExtension)
    })
}

fn submit(choices: &[SessionListItem], input: &mut TextInputState) -> Option<Effect> {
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

/// Ctrl+Enter creates under the typed key, even when a match would
/// hijack plain Enter. Taken keys and invalid keys do nothing.
fn submit_new(choices: &[SessionListItem], input: &mut TextInputState) -> Option<Effect> {
    let query = input.text.trim().to_string();
    if is_valid_key(&query) && !is_taken(choices, &query) {
        input.clear();
        return Some(Effect::EnterSession(query));
    }
    None
}

fn render(
    frame: &mut Frame,
    area: Rect,
    choices: &[SessionListItem],
    input: &TextInputState,
    focused: bool,
) {
    let [search_area, list_area] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(area);

    let raw = input.text.as_str();
    let query = raw.trim();
    let matches: Vec<&SessionListItem> = choices
        .iter()
        .filter(|item| item.key.contains(query))
        .collect();

    let header = Line::from(vec![
        Span::styled(
            format!("{} ", icons::prompt()),
            Style::default().fg(Color::Yellow),
        ),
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

    // Matched sessions block Enter from creating under the typed key.
    // Ctrl+Enter is the escape hatch; a taken key keeps the hint hidden.
    if !matches.is_empty() && is_valid_key(query) && !is_taken(choices, query) {
        items.push(ListItem::new(Line::from(Span::styled(
            "Ctrl+Enter: New session",
            Style::default().fg(Color::Gray).italic(),
        ))));
    }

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
            SessionListItemKind::Valid { title, .. } => {
                Some(Span::from(title.as_deref().unwrap_or("<Untitled campaign>")).gray())
            }
            SessionListItemKind::Invalid { error } => Some(Span::from(error).red()),
            SessionListItemKind::OtherFileExtension => Some(Span::from("<other file ext>").gray()),
        },
    ]
    .into_iter()
    .flatten()
    .collect();
    ListItem::new(Line::from(spans))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Effect;

    fn valid(key: &str) -> SessionListItem {
        SessionListItem {
            key: key.to_string(),
            kind: SessionListItemKind::Valid {
                title: None,
                kind: SessionKind::Standard,
            },
        }
    }

    fn input(text: &str) -> TextInputState {
        TextInputState {
            text: text.to_string(),
        }
    }

    fn entered(effect: &Option<Effect>, key: &str) -> bool {
        matches!(effect, Some(Effect::EnterSession(k)) if k == key)
    }

    #[test]
    fn ctrl_enter_creates_despite_substring_match() {
        let choices = [valid("foobar")];
        let mut state = input("foo");
        let effect = submit_new(&choices, &mut state);
        assert!(entered(&effect, "foo"));
        assert_eq!(state.text, "");
    }

    #[test]
    fn ctrl_enter_blocked_on_taken_key() {
        let choices = [valid("foo")];
        let mut state = input(" foo ");
        assert!(submit_new(&choices, &mut state).is_none());
        assert_eq!(state.text, " foo ");
    }

    #[test]
    fn ctrl_enter_blocked_on_unparsable_session_file() {
        let choices = [SessionListItem {
            key: "foo".to_string(),
            kind: SessionListItemKind::Invalid {
                error: "bad json".to_string(),
            },
        }];
        let mut state = input("foo");
        assert!(submit_new(&choices, &mut state).is_none());
    }

    #[test]
    fn ctrl_enter_blocked_on_invalid_or_empty_key() {
        let mut state = input("fo.o");
        assert!(submit_new(&[], &mut state).is_none());
        state = input("");
        assert!(submit_new(&[], &mut state).is_none());
    }

    #[test]
    fn other_file_extension_does_not_block() {
        let choices = [SessionListItem {
            key: "foo".to_string(),
            kind: SessionListItemKind::OtherFileExtension,
        }];
        let mut state = input("foo");
        let effect = submit_new(&choices, &mut state);
        assert!(entered(&effect, "foo"));
    }
}
