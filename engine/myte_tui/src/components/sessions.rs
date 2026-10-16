//! Open a session, or save the current session to a session file. One picker serves both
//! modes. A switch of mode keeps the query.
//!
//! Open loads the selected session, or starts a new session with the typed key. A new
//! session is empty, and an empty session has no file. So a new key writes nothing.
//!
//! Save writes the current session to the selected file, or to a new file with the typed key.
//! The key becomes the key of the current session. The file of the old key stays.
//!
//! Delete moves the selected session file to the trash dir, after a confirm. The current
//! session cannot go: autosave would write it again.

use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear};

use crate::action::{Action, Edit};
use crate::components::picker::{Picker, PickerRows};
use crate::persistence::{SessionKind, SessionListItem, SessionListItemKind, is_valid_key};
use crate::state::{AppData, Effect};
use crate::ui::INTERACTIVE;

const MAX_WIDTH: u16 = 80;
const MAX_HEIGHT: u16 = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Open,
    Save,
}

pub struct Sessions {
    mode: Mode,
    picker: Picker,
    /// The key that waits for the confirm of a delete.
    deleting: Option<String>,
}

impl Sessions {
    /// Start with `query` typed in.
    pub fn new(mode: Mode, query: &str) -> Self {
        Self {
            mode,
            picker: Picker::with_query(query),
            deleting: None,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Keep the query, and select the first row.
    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.picker = Picker::with_query(self.picker.raw());
        self.deleting = None;
    }

    pub fn is_deleting(&self) -> bool {
        self.deleting.is_some()
    }

    /// Esc cancels a delete. Returns false when no delete waits.
    pub fn on_close(&mut self) -> bool {
        self.deleting.take().is_some()
    }

    /// While a delete waits, Enter or y confirms it. Any other key cancels it.
    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        if let Some(key) = self.deleting.take() {
            return match action {
                Action::Submit | Action::Edit(Edit::Type('y')) => {
                    self.picker = Picker::with_query(self.picker.raw());
                    Some(Effect::DeleteSession(key))
                }
                _ => None,
            };
        }
        let choices = &data.session_dir;
        let count = entries(choices, self.picker.query()).len();
        match self.picker.on_action(action, count)? {
            Action::Submit => submit(self.mode, choices, &self.picker),
            Action::Delete => {
                self.deleting = deletable(choices, &self.picker, data.save_as());
                None
            }
            _ => None,
        }
    }

    /// Whether Delete acts on the selected row.
    pub fn can_delete(&self, data: &AppData) -> bool {
        deletable(&data.session_dir, &self.picker, data.save_as()).is_some()
    }

    /// What Enter does on the selected row, if anything.
    pub fn enter_hint(&self, data: &AppData) -> Option<&'static str> {
        let entries = entries(&data.session_dir, self.picker.query());
        let entry = entries.get(self.picker.selected(entries.len())?)?;
        match (self.mode, entry) {
            (_, Entry::Session(item)) if !is_valid(item) => None,
            (Mode::Open, Entry::Session(..)) => Some("Open"),
            (Mode::Save, Entry::Session(item)) if item.key == data.save_as() => Some("Save"),
            (Mode::Save, Entry::Session(..)) => Some("Overwrite"),
            (Mode::Open, Entry::Create) => Some("Create"),
            (Mode::Save, Entry::Create) => Some("Save"),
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

        let title = match self.mode {
            Mode::Open => "Open session",
            Mode::Save => "Save session",
        };
        let mut block = Block::new()
            .title(title.fg(INTERACTIVE).bold())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(INTERACTIVE));
        if let Some(key) = &self.deleting {
            block = block.title_bottom(
                format!(" Delete '{key}'? Enter: yes, Esc: no ")
                    .red()
                    .bold(),
            );
        }
        let inner = block.inner(area).inner(Margin::new(1, 0));
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);

        let rows = rows(self.mode, &data.session_dir, &self.picker);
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
/// that load come before files that do not.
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
        (rank, !is_valid(item))
    });
    matches
}

fn is_valid(item: &SessionListItem) -> bool {
    matches!(item.kind, SessionListItemKind::Valid { .. })
}

/// A taken key has a json file on disk. Save overwrites only a valid session file,
/// so a file that does not load blocks its key. Non-json files never block.
fn is_taken(choices: &[SessionListItem], query: &str) -> bool {
    choices.iter().any(|item| {
        item.key == query && !matches!(item.kind, SessionListItemKind::OtherFileExtension)
    })
}

/// The key of the selected row, when it is a json file and not the `current` session.
fn deletable(choices: &[SessionListItem], picker: &Picker, current: &str) -> Option<String> {
    let entries = entries(choices, picker.query());
    match entries.get(picker.selected(entries.len())?)? {
        Entry::Session(item)
            if item.key != current
                && !matches!(item.kind, SessionListItemKind::OtherFileExtension) =>
        {
            Some(item.key.clone())
        }
        _ => None,
    }
}

/// Enter acts on the selected row. A row that is not a valid session file does nothing.
fn submit(mode: Mode, choices: &[SessionListItem], picker: &Picker) -> Option<Effect> {
    let query = picker.query();
    let entries = entries(choices, query);
    let key = match entries.get(picker.selected(entries.len())?)? {
        Entry::Session(item) if is_valid(item) => item.key.clone(),
        Entry::Session(..) => return None,
        Entry::Create => query.to_string(),
    };
    Some(match mode {
        Mode::Open => Effect::EnterSession(key),
        Mode::Save => Effect::SaveSessionAs(key),
    })
}

fn rows<'a>(mode: Mode, choices: &'a [SessionListItem], picker: &Picker) -> PickerRows<'a> {
    let query = picker.query();
    let create = match mode {
        Mode::Open => "+ New session ",
        Mode::Save => "+ Save as ",
    };
    let mut rows = PickerRows {
        results: entries(choices, query)
            .into_iter()
            .map(|entry| match entry {
                Entry::Session(item) => render_list_item(item),
                Entry::Create => Line::from(vec![
                    Span::from(create).green().italic(),
                    Span::from(format!("'{query}'")).green().bold(),
                ]),
            })
            .collect(),
        ..Default::default()
    };
    if !query.is_empty() && !is_valid_key(query) {
        rows.after.push(Line::from(Span::styled(
            "Invalid session name",
            Style::default().fg(Color::Red).italic(),
        )));
    }
    rows
}

fn render_list_item(item: &SessionListItem) -> Line<'_> {
    let name = match item.kind {
        SessionListItemKind::Valid {
            kind: SessionKind::Anon,
            ..
        } => Span::from("Anonymous Session").blue().bold().italic(),
        _ => Span::from(item.key.as_str()).bold(),
    };
    let detail = match &item.kind {
        SessionListItemKind::Valid { title, .. } => {
            Span::from(title.as_deref().unwrap_or("<Untitled campaign>")).gray()
        }
        SessionListItemKind::Invalid { error } => Span::from(error.as_str()).red(),
        SessionListItemKind::OtherFileExtension => Span::from("<other file ext>").gray(),
    };
    Line::from(vec![name, Span::from(" "), detail])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Edit, Select};

    fn valid(key: &str) -> SessionListItem {
        SessionListItem {
            key: key.to_string(),
            kind: SessionListItemKind::Valid {
                title: None,
                kind: SessionKind::Standard,
            },
        }
    }

    fn invalid(key: &str) -> SessionListItem {
        SessionListItem {
            key: key.to_string(),
            kind: SessionListItemKind::Invalid {
                error: "bad json".to_string(),
            },
        }
    }

    fn other(key: &str) -> SessionListItem {
        SessionListItem {
            key: key.to_string(),
            kind: SessionListItemKind::OtherFileExtension,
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

    fn opened(effect: &Option<Effect>, key: &str) -> bool {
        matches!(effect, Some(Effect::EnterSession(k)) if k == key)
    }

    fn saved(effect: &Option<Effect>, key: &str) -> bool {
        matches!(effect, Some(Effect::SaveSessionAs(k)) if k == key)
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
        assert!(opened(
            &submit(Mode::Open, &choices, &input("foo")),
            "foobar"
        ));
    }

    #[test]
    fn the_create_row_sits_below_the_best_match() {
        let choices = [valid("foobar")];
        let mut picker = input("foo");
        select(&mut picker, &choices, 1);
        assert!(opened(&submit(Mode::Open, &choices, &picker), "foo"));
        assert!(saved(&submit(Mode::Save, &choices, &picker), "foo"));
    }

    #[test]
    fn the_create_row_comes_first_with_no_matches() {
        assert!(opened(&submit(Mode::Open, &[], &input("foo")), "foo"));
    }

    #[test]
    fn matches_rank_exact_then_prefix_then_substring() {
        let choices = [valid("afoo"), valid("foobar"), valid("foo")];
        assert_eq!(keys(&choices, "foo"), ["foo", "foobar", "afoo"]);
    }

    #[test]
    fn sessions_rank_before_files_that_do_not_load() {
        let choices = [invalid("foo-bad"), valid("foo-ok")];
        assert_eq!(keys(&choices, "foo"), ["foo-ok", "+", "foo-bad"]);
    }

    #[test]
    fn no_create_row_on_a_taken_key() {
        assert_eq!(keys(&[valid("foo")], "foo"), ["foo"]);
        assert_eq!(keys(&[invalid("foo")], "foo"), ["foo"]);
    }

    #[test]
    fn no_create_row_on_an_invalid_or_empty_key() {
        assert!(keys(&[], "fo.o").is_empty());
        assert!(keys(&[], "").is_empty());
        assert!(submit(Mode::Open, &[], &input("fo.o")).is_none());
        assert!(submit(Mode::Save, &[], &input("fo.o")).is_none());
    }

    #[test]
    fn other_file_extension_does_not_block() {
        let choices = [other("foo")];
        let mut picker = input("foo");
        select(&mut picker, &choices, 1);
        assert!(opened(&submit(Mode::Open, &choices, &picker), "foo"));
    }

    #[test]
    fn enter_with_an_empty_query_takes_the_first_session() {
        let choices = [valid("foo"), valid("bar")];
        assert!(opened(&submit(Mode::Open, &choices, &input("")), "foo"));
    }

    #[test]
    fn a_file_that_does_not_load_is_never_opened_or_overwritten() {
        let choices = [invalid("foo-bad"), valid("foo-ok")];
        let mut picker = input("foo");
        select(&mut picker, &choices, 2);
        assert!(submit(Mode::Open, &choices, &picker).is_none());
        assert!(submit(Mode::Save, &choices, &picker).is_none());
    }

    #[test]
    fn save_overwrites_the_selected_session() {
        let choices = [valid("foo"), valid("foobar")];
        let mut picker = input("foo");
        select(&mut picker, &choices, 1);
        assert!(saved(&submit(Mode::Save, &choices, &picker), "foobar"));
    }

    fn data(choices: Vec<SessionListItem>, current: Option<&str>) -> AppData {
        let mut data = crate::testing::app_data(crate::session::Session::default());
        data.session_dir = choices;
        data.session_key = current.map(str::to_string);
        data
    }

    fn deleted(effect: &Option<Effect>, key: &str) -> bool {
        matches!(effect, Some(Effect::DeleteSession(k)) if k == key)
    }

    #[test]
    fn delete_waits_for_a_confirm() {
        let data = data(vec![valid("foo"), invalid("bar")], None);
        for confirm in [Action::Submit, Action::Edit(Edit::Type('y'))] {
            let mut sessions = Sessions::new(Mode::Open, "");
            assert!(sessions.on_action(Action::Delete, &data).is_none());
            assert!(sessions.is_deleting());
            assert!(deleted(&sessions.on_action(confirm, &data), "foo"));
            assert!(!sessions.is_deleting());
        }

        let mut sessions = Sessions::new(Mode::Open, "bar");
        sessions.on_action(Action::Delete, &data);
        assert!(deleted(&sessions.on_action(Action::Submit, &data), "bar"));
    }

    #[test]
    fn esc_or_another_key_cancels_a_delete() {
        let data = data(vec![valid("foo")], None);
        let mut sessions = Sessions::new(Mode::Open, "");
        sessions.on_action(Action::Delete, &data);
        assert!(sessions.on_close());
        assert!(!sessions.on_close());

        sessions.on_action(Action::Delete, &data);
        assert!(
            sessions
                .on_action(Action::Edit(Edit::Type('n')), &data)
                .is_none()
        );
        assert!(!sessions.is_deleting());
        assert_eq!(sessions.picker.raw(), "");
    }

    #[test]
    fn the_current_session_and_other_files_cannot_go() {
        let data = data(vec![valid("foo"), other("bar")], Some("foo"));
        for query in ["foo", "bar", "new"] {
            let mut sessions = Sessions::new(Mode::Open, query);
            sessions.on_action(Action::Delete, &data);
            assert!(!sessions.is_deleting(), "{query}");
        }
    }

    #[test]
    fn a_mode_switch_keeps_the_query_and_selects_the_first_row() {
        let choices = [valid("foo-a"), valid("foo-b")];
        let mut sessions = Sessions::new(Mode::Open, "foo");
        select(&mut sessions.picker, &choices, 1);
        sessions.set_mode(Mode::Save);
        assert_eq!(sessions.picker.raw(), "foo");
        assert!(saved(
            &submit(sessions.mode(), &choices, &sessions.picker),
            "foo-a"
        ));
    }
}
