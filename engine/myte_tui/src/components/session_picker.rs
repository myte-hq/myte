use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear};

use crate::action::Action;
use crate::components::picker::{Picker, PickerRows};
use crate::persistence::{SessionKind, SessionListItem, SessionListItemKind, is_valid_key};
use crate::state::{AppData, Effect};
use crate::ui::INTERACTIVE;

const MAX_WIDTH: u16 = 80;
const MAX_HEIGHT: u16 = 24;

#[derive(Default)]
pub struct SessionPicker {
    picker: Picker,
}

impl SessionPicker {
    pub fn input(&self) -> &str {
        self.picker.raw()
    }

    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        let choices = &data.session_dir;
        let count = matches(choices, self.picker.query()).len();
        match self.picker.on_action(action, count)? {
            Action::Submit => submit(choices, &mut self.picker),
            Action::SubmitNew => submit_new(choices, &mut self.picker),
            _ => None,
        }
    }

    pub fn render(&self, frame: &mut Frame, data: &AppData) {
        let frame_area = frame.area();
        let width = frame_area.width.saturating_sub(4).min(MAX_WIDTH);
        let height = frame_area.height.saturating_sub(4).min(MAX_HEIGHT);
        let area = Rect {
            x: frame_area.x + (frame_area.width - width) / 2,
            y: frame_area.y + (frame_area.height - height) / 2,
            width,
            height,
        };

        let block = Block::new()
            .title("Sessions".fg(INTERACTIVE).bold())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(INTERACTIVE));
        let inner = block.inner(area).inner(Margin::new(1, 0));
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);

        let rows = rows(&data.session_dir, &self.picker);
        self.picker.render(frame, inner, rows, true);
    }
}

fn matches<'a>(choices: &'a [SessionListItem], query: &str) -> Vec<&'a SessionListItem> {
    choices
        .iter()
        .filter(|item| item.key.contains(query))
        .collect()
}

fn is_enterable(item: &SessionListItem) -> bool {
    matches!(item.kind, SessionListItemKind::Valid { .. })
}

/// A taken key has a session file on disk. Non-json files never block:
/// they are not sessions, so `enter_session` still creates the json.
fn is_taken(choices: &[SessionListItem], query: &str) -> bool {
    choices.iter().any(|item| {
        item.key == query && !matches!(item.kind, SessionListItemKind::OtherFileExtension)
    })
}

/// Enter opens the selected session. A selected row that is not a session does nothing.
/// With no selection, Enter opens the first matching session, else creates the typed key.
/// An empty query with no selection does nothing.
fn submit(choices: &[SessionListItem], picker: &mut Picker) -> Option<Effect> {
    let query = picker.query();
    let matches = matches(choices, query);
    let effect = match picker.selected(matches.len()) {
        Some(at) => {
            is_enterable(matches[at]).then(|| Effect::EnterSession(matches[at].key.clone()))
        }
        None if query.is_empty() => None,
        None => match matches.iter().find(|item| is_enterable(item)) {
            Some(item) => Some(Effect::EnterSession(item.key.clone())),
            None if is_valid_key(query) => Some(Effect::EnterSession(query.to_string())),
            None => None,
        },
    };
    if effect.is_some() {
        picker.clear();
    }
    effect
}

/// Ctrl+Enter creates under the typed key, even when a match would
/// hijack plain Enter. Taken keys and invalid keys do nothing.
fn submit_new(choices: &[SessionListItem], picker: &mut Picker) -> Option<Effect> {
    let query = picker.query().to_string();
    if is_valid_key(&query) && !is_taken(choices, &query) {
        picker.clear();
        return Some(Effect::EnterSession(query));
    }
    None
}

fn rows<'a>(choices: &'a [SessionListItem], picker: &Picker) -> PickerRows<'a> {
    let query = picker.query();
    let matches = matches(choices, query);
    let mut rows = PickerRows {
        results: matches
            .iter()
            .map(|session| render_list_item(session))
            .collect(),
        ..Default::default()
    };

    // Matched sessions block Enter from creating under the typed key.
    // Ctrl+Enter is the escape hatch; a taken key keeps the hint hidden.
    if !matches.is_empty() && is_valid_key(query) && !is_taken(choices, query) {
        rows.after.push(Line::from(Span::styled(
            "Ctrl+Enter: New session",
            Style::default().fg(Color::Gray).italic(),
        )));
    }

    // Zero matches on a non-empty query: Enter would create a fresh
    // session under that key. Valid keys show a create hint, invalid
    // keys show why Enter does nothing.
    if matches.is_empty() && !query.is_empty() {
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
        rows.after.push(Line::from(Span::styled(text, style)));
    }
    rows
}

fn render_list_item<'a>(item: &'a SessionListItem) -> Line<'a> {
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
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Edit, Select};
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

    fn input(text: &str) -> Picker {
        let mut picker = Picker::default();
        picker.on_action(Action::Edit(Edit::Paste(text.to_string())), 0);
        picker
    }

    fn select(picker: &mut Picker, choices: &[SessionListItem], steps: usize) {
        let count = matches(choices, picker.query()).len();
        for _ in 0..steps {
            picker.on_action(Action::Select(Select::Next), count);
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
        assert_eq!(state.raw(), "");
    }

    #[test]
    fn ctrl_enter_blocked_on_taken_key() {
        let choices = [valid("foo")];
        let mut state = input(" foo ");
        assert!(submit_new(&choices, &mut state).is_none());
        assert_eq!(state.raw(), " foo ");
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

    #[test]
    fn enter_with_no_selection_opens_the_first_session() {
        let choices = [valid("foo-a"), valid("foo-b")];
        let mut state = input("foo");
        assert!(entered(&submit(&choices, &mut state), "foo-a"));
        assert_eq!(state.raw(), "");
    }

    #[test]
    fn enter_with_an_empty_query_and_no_selection_does_nothing() {
        let choices = [valid("foo")];
        let mut state = input("");
        assert!(submit(&choices, &mut state).is_none());
    }

    #[test]
    fn enter_opens_the_selected_session() {
        let choices = [valid("foo-a"), valid("foo-b")];
        let mut state = input("foo");
        select(&mut state, &choices, 2);
        assert!(entered(&submit(&choices, &mut state), "foo-b"));
    }

    #[test]
    fn enter_on_a_selected_session_with_an_empty_query_opens_it() {
        let choices = [valid("foo"), valid("bar")];
        let mut state = input("");
        select(&mut state, &choices, 2);
        assert!(entered(&submit(&choices, &mut state), "bar"));
    }

    #[test]
    fn enter_on_a_selected_invalid_file_does_nothing() {
        let choices = [
            SessionListItem {
                key: "foo-bad".to_string(),
                kind: SessionListItemKind::Invalid {
                    error: "bad json".to_string(),
                },
            },
            valid("foo-ok"),
        ];
        let mut state = input("foo");
        select(&mut state, &choices, 1);
        assert!(submit(&choices, &mut state).is_none());
        assert_eq!(state.raw(), "foo");
    }
}
