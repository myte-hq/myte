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
//!
//! In debug builds, open mode with an empty query shows a dev row first. It opens or
//! creates the session of the code version, see [`dev_session_key`].

use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear};

use crate::action::{Action, Edit};
use crate::components::picker::{Picker, PickerRows};
use crate::persistence::{
    SessionKind, SessionListItem, SessionListItemKind, dev_session_key, is_valid_key,
};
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
    dev_key: Option<String>,
}

impl Sessions {
    /// Start with `query` typed in.
    pub fn new(mode: Mode, query: &str) -> Self {
        Self {
            mode,
            picker: Picker::with_query(query),
            deleting: None,
            dev_key: dev_session_key(),
        }
    }

    /// The key of the dev row, when the row shows.
    fn dev_row(&self) -> Option<&str> {
        let shows = self.mode == Mode::Open && self.picker.query().is_empty();
        self.dev_key.as_deref().filter(|_| shows)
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
        let count = entries(choices, self.picker.query(), self.dev_row()).len();
        match self.picker.on_action(action, count)? {
            Action::Submit => submit(self.mode, choices, &self.picker, self.dev_row()),
            Action::Delete => {
                self.deleting = deletable(choices, &self.picker, self.dev_row(), data.save_as());
                None
            }
            _ => None,
        }
    }

    /// Whether Delete acts on the selected row.
    pub fn can_delete(&self, data: &AppData) -> bool {
        deletable(&data.session_dir, &self.picker, self.dev_row(), data.save_as()).is_some()
    }

    /// What Enter does on the selected row, if anything.
    pub fn enter_hint(&self, data: &AppData) -> Option<&'static str> {
        let entries = entries(&data.session_dir, self.picker.query(), self.dev_row());
        let entry = entries.get(self.picker.selected(entries.len())?)?;
        match (self.mode, entry) {
            (_, Entry::Dev(key)) if is_taken(&data.session_dir, key) => Some("Open"),
            (_, Entry::Dev(..)) => Some("Create"),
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

        let rows = rows(self.mode, &data.session_dir, &self.picker, self.dev_row());
        self.picker.render(frame, inner, rows, true);
    }
}

enum Entry<'a> {
    Session(&'a SessionListItem),
    Create,
    Dev(&'a str),
}

/// The selectable rows: the dev row, the best match, then the create row, then the other
/// matches. The create row shows only for a valid key that is not taken.
fn entries<'a>(
    choices: &'a [SessionListItem],
    query: &str,
    dev: Option<&'a str>,
) -> Vec<Entry<'a>> {
    let mut entries: Vec<Entry> = matches(choices, query)
        .into_iter()
        .map(Entry::Session)
        .collect();
    if is_valid_key(query) && !is_taken(choices, query) {
        entries.insert(entries.len().min(1), Entry::Create);
    }
    if let Some(key) = dev {
        entries.insert(0, Entry::Dev(key));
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
fn deletable(
    choices: &[SessionListItem],
    picker: &Picker,
    dev: Option<&str>,
    current: &str,
) -> Option<String> {
    let entries = entries(choices, picker.query(), dev);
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
fn submit(
    mode: Mode,
    choices: &[SessionListItem],
    picker: &Picker,
    dev: Option<&str>,
) -> Option<Effect> {
    let query = picker.query();
    let entries = entries(choices, query, dev);
    let key = match entries.get(picker.selected(entries.len())?)? {
        Entry::Session(item) if is_valid(item) => item.key.clone(),
        Entry::Session(..) => return None,
        Entry::Create => query.to_string(),
        Entry::Dev(key) => key.to_string(),
    };
    Some(match mode {
        Mode::Open => Effect::EnterSession(key),
        Mode::Save => Effect::SaveSessionAs(key),
    })
}

fn rows<'a>(
    mode: Mode,
    choices: &'a [SessionListItem],
    picker: &Picker,
    dev: Option<&'a str>,
) -> PickerRows<'a> {
    let query = picker.query();
    let create = match mode {
        Mode::Open => "+ New session ",
        Mode::Save => "+ Save as ",
    };
    let mut rows = PickerRows {
        results: entries(choices, query, dev)
            .into_iter()
            .map(|entry| match entry {
                Entry::Session(item) => render_list_item(item),
                Entry::Dev(key) => Line::from(vec![
                    Span::from("+ Dev session ").magenta().italic(),
                    Span::from(key).magenta().bold(),
                ]),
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
