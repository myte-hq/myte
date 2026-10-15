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
    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        let choices = &data.session_dir;
        let count = entries(choices, self.picker.query()).len();
        match self.picker.on_action(action, count)? {
            Action::Submit => submit(choices, &mut self.picker),
            _ => None,
        }
    }

    /// What Enter does on the selected row, if anything.
    pub fn enter_hint(&self, data: &AppData) -> Option<&'static str> {
        let entries = entries(&data.session_dir, self.picker.query());
        match entries.get(self.picker.selected(entries.len())?)? {
            Entry::Session(item) => is_enterable(item).then_some("Open"),
            Entry::Create => Some("Create"),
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

enum Entry<'a> {
    Session(&'a SessionListItem),
    Create,
}

/// The selectable rows: the best match, then the create row, then the other matches.
/// The create row shows only for a valid key that is not taken.
fn entries<'a>(choices: &'a [SessionListItem], query: &str) -> Vec<Entry<'a>> {
    let mut entries: Vec<Entry> = matches(choices, query)
        .into_iter()
        .map(Entry::Session)
        .collect();
    if is_valid_key(query) && !is_taken(choices, query) {
        entries.insert(entries.len().min(1), Entry::Create);
    }
    entries
}

/// Matches rank exact, then prefix, then substring. Inside a rank, sessions
/// that open come before files that do not.
fn matches<'a>(choices: &'a [SessionListItem], query: &str) -> Vec<&'a SessionListItem> {
    let mut matches: Vec<_> = choices
        .iter()
        .filter(|item| item.key.contains(query))
        .collect();
    matches.sort_by_key(|item| {
        let rank = if item.key == query {
            0
        } else if item.key.starts_with(query) {
            1
        } else {
            2
        };
        (rank, !is_enterable(item))
    });
    matches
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

/// Enter acts on the selected row. A row that is not a session does nothing.
fn submit(choices: &[SessionListItem], picker: &mut Picker) -> Option<Effect> {
    let query = picker.query();
    let entries = entries(choices, query);
    let effect = match entries.get(picker.selected(entries.len())?)? {
        Entry::Session(item) => {
            is_enterable(item).then(|| Effect::EnterSession(item.key.clone()))
        }
        Entry::Create => Some(Effect::EnterSession(query.to_string())),
    };
    if effect.is_some() {
        picker.clear();
    }
    effect
}

fn rows<'a>(choices: &'a [SessionListItem], picker: &Picker) -> PickerRows<'a> {
    let query = picker.query();
    let mut rows = PickerRows {
        results: entries(choices, query)
            .into_iter()
            .map(|entry| match entry {
                Entry::Session(item) => render_list_item(item),
                Entry::Create => Line::from(vec![
                    Span::from("+ New session ").green().italic(),
                    Span::from(query.to_string()).green().bold(),
                ]),
            })
            .collect(),
        ..Default::default()
    };
    if !query.is_empty() && !is_valid_key(query) {
        rows.after.push(Line::from(Span::styled(
            "Invalid session key",
            Style::default().fg(Color::Red).italic(),
        )));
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
        let count = entries(choices, picker.query()).len();
        for _ in 0..steps {
            picker.on_action(Action::Select(Select::Next), count);
        }
    }

    fn entered(effect: &Option<Effect>, key: &str) -> bool {
        matches!(effect, Some(Effect::EnterSession(k)) if k == key)
    }

    fn has_create(choices: &[SessionListItem], query: &str) -> bool {
        entries(choices, query)
            .iter()
            .any(|entry| matches!(entry, Entry::Create))
    }

    fn keys(choices: &[SessionListItem], query: &str) -> Vec<String> {
        entries(choices, query)
            .iter()
            .map(|entry| match entry {
                Entry::Session(item) => item.key.clone(),
                Entry::Create => "+".to_string(),
            })
            .collect()
    }

    #[test]
    fn enter_opens_the_best_match() {
        let choices = [valid("foobar")];
        let mut state = input("foo");
        assert!(entered(&submit(&choices, &mut state), "foobar"));
        assert_eq!(state.raw(), "");
    }

    #[test]
    fn the_create_row_sits_below_the_best_match() {
        let choices = [valid("foobar")];
        let mut state = input("foo");
        select(&mut state, &choices, 1);
        assert!(entered(&submit(&choices, &mut state), "foo"));
    }

    #[test]
    fn the_create_row_comes_first_with_no_matches() {
        let mut state = input("foo");
        assert!(entered(&submit(&[], &mut state), "foo"));
    }

    #[test]
    fn matches_rank_exact_then_prefix_then_substring() {
        let choices = [valid("afoo"), valid("foobar"), valid("foo")];
        assert_eq!(keys(&choices, "foo"), ["foo", "foobar", "afoo"]);
    }

    #[test]
    fn sessions_rank_before_files_that_do_not_open() {
        let choices = [
            SessionListItem {
                key: "foo-bad".to_string(),
                kind: SessionListItemKind::Invalid {
                    error: "bad json".to_string(),
                },
            },
            valid("foo-ok"),
        ];
        assert_eq!(keys(&choices, "foo"), ["foo-ok", "+", "foo-bad"]);
    }

    #[test]
    fn no_create_row_on_a_taken_key() {
        let choices = [valid("foo")];
        assert!(!has_create(&choices, "foo"));
    }

    #[test]
    fn no_create_row_on_an_unparsable_session_file() {
        let choices = [SessionListItem {
            key: "foo".to_string(),
            kind: SessionListItemKind::Invalid {
                error: "bad json".to_string(),
            },
        }];
        assert!(!has_create(&choices, "foo"));
        let mut state = input("foo");
        assert!(submit(&choices, &mut state).is_none());
    }

    #[test]
    fn no_create_row_on_an_invalid_or_empty_key() {
        assert!(!has_create(&[], "fo.o"));
        assert!(!has_create(&[], ""));
        let mut state = input("fo.o");
        assert!(submit(&[], &mut state).is_none());
        assert_eq!(state.raw(), "fo.o");
    }

    #[test]
    fn other_file_extension_does_not_block() {
        let choices = [SessionListItem {
            key: "foo".to_string(),
            kind: SessionListItemKind::OtherFileExtension,
        }];
        let mut state = input("foo");
        select(&mut state, &choices, 1);
        assert!(entered(&submit(&choices, &mut state), "foo"));
    }

    #[test]
    fn enter_with_an_empty_query_opens_the_first_session() {
        let choices = [valid("foo"), valid("bar")];
        let mut state = input("");
        assert!(entered(&submit(&choices, &mut state), "foo"));
    }

    #[test]
    fn enter_opens_the_selected_session() {
        let choices = [valid("foo-a"), valid("foo-b")];
        let mut state = input("foo");
        select(&mut state, &choices, 2);
        assert!(entered(&submit(&choices, &mut state), "foo-b"));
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
        select(&mut state, &choices, 2);
        assert!(submit(&choices, &mut state).is_none());
        assert_eq!(state.raw(), "foo");
    }
}
