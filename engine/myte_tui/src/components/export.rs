//! Export the campaign of the viewed checkpoint to a campaign file, or import a campaign file
//! into it. One picker serves both modes. A switch of mode keeps the query.
//!
//! Export writes to the selected file, or to a new file with the typed key. The session
//! remembers the key of the last export, and the next export starts with it.
//! Import reads a valid campaign file only. See [`crate::session::checkpoint::NodeKind::Import`].
//!
//! Delete moves the selected campaign file to the trash dir, after a confirm.

use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear};

use crate::action::{Action, Edit};
use crate::components::picker::{Picker, PickerRows};
use crate::persistence::{CampaignListItem, CampaignListItemKind, is_valid_key};
use crate::state::{AppData, Effect};
use crate::ui::INTERACTIVE;

const MAX_WIDTH: u16 = 80;
const MAX_HEIGHT: u16 = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Export,
    Import,
}

pub struct Export {
    mode: Mode,
    picker: Picker,
    /// The key that waits for the confirm of a delete.
    deleting: Option<String>,
}

impl Export {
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
                    Some(Effect::DeleteCampaign(key))
                }
                _ => None,
            };
        }
        let choices = &data.campaign_dir;
        let count = entries(self.mode, choices, self.picker.query()).len();
        match self.picker.on_action(action, count)? {
            Action::Submit => submit(self.mode, choices, &self.picker),
            Action::Delete => {
                self.deleting = deletable(self.mode, choices, &self.picker);
                None
            }
            _ => None,
        }
    }

    /// Whether Delete acts on the selected row.
    pub fn can_delete(&self, data: &AppData) -> bool {
        deletable(self.mode, &data.campaign_dir, &self.picker).is_some()
    }

    /// What Enter does on the selected row, if anything.
    pub fn enter_hint(&self, data: &AppData) -> Option<&'static str> {
        let entries = entries(self.mode, &data.campaign_dir, self.picker.query());
        match (
            self.mode,
            entries.get(self.picker.selected(entries.len())?)?,
        ) {
            (Mode::Export, Entry::Campaign(item)) => is_valid(item).then_some("Overwrite"),
            (Mode::Import, Entry::Campaign(item)) => is_valid(item).then_some("Import"),
            (_, Entry::Create) => Some("Export"),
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
            Mode::Export => "Export campaign",
            Mode::Import => "Import campaign",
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

        let rows = rows(self.mode, &data.campaign_dir, &self.picker);
        self.picker.render(frame, inner, rows, true);
    }
}

enum Entry<'a> {
    Campaign(&'a CampaignListItem),
    Create,
}

/// The selectable rows: the best match, then the create row, then the other matches.
/// The create row shows only on export, for a valid key that is not taken.
fn entries<'a>(mode: Mode, choices: &'a [CampaignListItem], query: &str) -> Vec<Entry<'a>> {
    let mut entries: Vec<Entry> = matches(choices, query)
        .into_iter()
        .map(Entry::Campaign)
        .collect();
    if mode == Mode::Export && is_valid_key(query) && !is_taken(choices, query) {
        entries.insert(entries.len().min(1), Entry::Create);
    }
    entries
}

/// Matches rank exact, then prefix, then substring. Inside a rank, valid campaign files
/// come before files that do not load, then the keys sort by name.
fn matches<'a>(choices: &'a [CampaignListItem], query: &str) -> Vec<&'a CampaignListItem> {
    let mut matches: Vec<_> = choices
        .iter()
        .filter(|item| item.key.contains(query))
        .collect();
    let rank = |item: &CampaignListItem| {
        let rank = if item.key == query {
            0
        } else if item.key.starts_with(query) {
            1
        } else {
            2
        };
        (rank, !is_valid(item))
    };
    matches.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.key.cmp(&b.key)));
    matches
}

fn is_valid(item: &CampaignListItem) -> bool {
    matches!(item.kind, CampaignListItemKind::Valid { .. })
}

/// A taken key has a json file on disk. Export overwrites only a valid campaign file,
/// so a file that does not load blocks its key.
fn is_taken(choices: &[CampaignListItem], query: &str) -> bool {
    choices.iter().any(|item| {
        item.key == query && !matches!(item.kind, CampaignListItemKind::OtherFileExtension)
    })
}

/// The key of the selected row, when it is a json file.
fn deletable(mode: Mode, choices: &[CampaignListItem], picker: &Picker) -> Option<String> {
    let entries = entries(mode, choices, picker.query());
    match entries.get(picker.selected(entries.len())?)? {
        Entry::Campaign(item) if !matches!(item.kind, CampaignListItemKind::OtherFileExtension) => {
            Some(item.key.clone())
        }
        _ => None,
    }
}

/// Enter acts on the selected row. A row that is not a valid campaign file does nothing.
fn submit(mode: Mode, choices: &[CampaignListItem], picker: &Picker) -> Option<Effect> {
    let query = picker.query();
    let entries = entries(mode, choices, query);
    let key = match entries.get(picker.selected(entries.len())?)? {
        Entry::Campaign(item) if is_valid(item) => item.key.clone(),
        Entry::Campaign(..) => return None,
        Entry::Create => query.to_string(),
    };
    Some(match mode {
        Mode::Export => Effect::ExportCampaign(key),
        Mode::Import => Effect::ImportCampaign(key),
    })
}

fn rows<'a>(mode: Mode, choices: &'a [CampaignListItem], picker: &Picker) -> PickerRows<'a> {
    let query = picker.query();
    let mut rows = PickerRows {
        results: entries(mode, choices, query)
            .into_iter()
            .map(|entry| match entry {
                Entry::Campaign(item) => render_list_item(item),
                Entry::Create => Line::from(vec![
                    Span::from("+ Export as ").green().italic(),
                    Span::from(format!("'{query}'")).green().bold(),
                ]),
            })
            .collect(),
        ..Default::default()
    };
    if mode == Mode::Export && !query.is_empty() && !is_valid_key(query) {
        rows.after.push(Line::from(Span::styled(
            "Invalid campaign name",
            Style::default().fg(Color::Red).italic(),
        )));
    }
    rows
}

fn render_list_item(item: &CampaignListItem) -> Line<'_> {
    let detail = match &item.kind {
        CampaignListItemKind::Valid { title } => {
            Span::from(title.as_deref().unwrap_or("<Untitled campaign>")).gray()
        }
        CampaignListItemKind::Invalid { error } => Span::from(error.as_str()).red(),
        CampaignListItemKind::OtherFileExtension => Span::from("<other file ext>").gray(),
    };
    Line::from(vec![
        Span::from(item.key.as_str()).bold(),
        Span::from(" "),
        detail,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Edit, Select};

    fn valid(key: &str) -> CampaignListItem {
        CampaignListItem {
            key: key.to_string(),
            kind: CampaignListItemKind::Valid { title: None },
        }
    }

    fn invalid(key: &str) -> CampaignListItem {
        CampaignListItem {
            key: key.to_string(),
            kind: CampaignListItemKind::Invalid {
                error: "bad json".to_string(),
            },
        }
    }

    fn input(text: &str) -> Picker {
        let mut picker = Picker::default();
        picker.on_action(Action::Edit(Edit::Paste(text.to_string())), 0);
        picker
    }

    fn select(mode: Mode, picker: &mut Picker, choices: &[CampaignListItem], steps: usize) {
        let count = entries(mode, choices, picker.query()).len();
        for _ in 0..steps {
            picker.on_action(Action::Select(Select::Next), count);
        }
    }

    fn exported(effect: &Option<Effect>, key: &str) -> bool {
        matches!(effect, Some(Effect::ExportCampaign(k)) if k == key)
    }

    fn imported(effect: &Option<Effect>, key: &str) -> bool {
        matches!(effect, Some(Effect::ImportCampaign(k)) if k == key)
    }

    fn keys(mode: Mode, choices: &[CampaignListItem], query: &str) -> Vec<String> {
        entries(mode, choices, query)
            .iter()
            .map(|entry| match entry {
                Entry::Campaign(item) => item.key.clone(),
                Entry::Create => "+".to_string(),
            })
            .collect()
    }

    #[test]
    fn export_overwrites_the_campaign_with_the_typed_key() {
        let choices = [valid("foobar"), valid("foo")];
        assert_eq!(keys(Mode::Export, &choices, "foo"), ["foo", "foobar"]);
        assert!(exported(
            &submit(Mode::Export, &choices, &input("foo")),
            "foo"
        ));
    }

    #[test]
    fn the_export_row_sits_below_the_best_match() {
        let choices = [valid("foobar")];
        assert_eq!(keys(Mode::Export, &choices, "foo"), ["foobar", "+"]);
        let mut picker = input("foo");
        select(Mode::Export, &mut picker, &choices, 1);
        assert!(exported(&submit(Mode::Export, &choices, &picker), "foo"));
    }

    #[test]
    fn export_does_not_overwrite_a_file_that_does_not_load() {
        let choices = [invalid("foo")];
        assert_eq!(keys(Mode::Export, &choices, "foo"), ["foo"]);
        assert!(submit(Mode::Export, &choices, &input("foo")).is_none());
    }

    #[test]
    fn no_export_row_on_an_invalid_or_empty_key() {
        assert!(keys(Mode::Export, &[], "fo.o").is_empty());
        assert!(keys(Mode::Export, &[], "").is_empty());
        assert!(submit(Mode::Export, &[], &input("fo.o")).is_none());
    }

    #[test]
    fn import_has_no_export_row() {
        let choices = [valid("foobar")];
        assert_eq!(keys(Mode::Import, &choices, "foo"), ["foobar"]);
        assert!(submit(Mode::Import, &[], &input("foo")).is_none());
    }

    #[test]
    fn import_takes_the_selected_valid_campaign_only() {
        let choices = [invalid("foo-bad"), valid("foo-ok")];
        assert_eq!(keys(Mode::Import, &choices, "foo"), ["foo-ok", "foo-bad"]);
        assert!(imported(
            &submit(Mode::Import, &choices, &input("foo")),
            "foo-ok"
        ));
        let mut picker = input("foo");
        select(Mode::Import, &mut picker, &choices, 1);
        assert!(submit(Mode::Import, &choices, &picker).is_none());
    }

    #[test]
    fn delete_waits_for_a_confirm_and_esc_cancels_it() {
        let mut data = crate::testing::app_data(crate::session::Session::default());
        data.campaign_dir = vec![valid("foo"), invalid("bar")];
        let deleted = |effect: Option<Effect>, key: &str| matches!(effect, Some(Effect::DeleteCampaign(k)) if k == key);

        let mut export = Export::new(Mode::Import, "bar");
        export.on_action(Action::Delete, &data);
        assert!(export.on_close());
        assert!(!export.on_close());
        export.on_action(Action::Delete, &data);
        assert!(deleted(export.on_action(Action::Submit, &data), "bar"));

        let mut export = Export::new(Mode::Export, "new");
        export.on_action(Action::Delete, &data);
        assert!(!export.is_deleting());
    }

    #[test]
    fn a_mode_switch_keeps_the_query_and_selects_the_first_row() {
        let choices = [valid("foo-a"), valid("foo-b")];
        let mut export = Export::new(Mode::Export, "foo");
        select(Mode::Export, &mut export.picker, &choices, 2);
        export.set_mode(Mode::Import);
        assert_eq!(export.picker.raw(), "foo");
        assert!(imported(
            &submit(export.mode(), &choices, &export.picker),
            "foo-a"
        ));
    }
}
