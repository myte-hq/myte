//! A text query over a list of results, with a selection.
//!
//! Up/Down and Ctrl+N/P move the selection over all results and wrap. An edit of the
//! query moves the selection back to the first result.

use myte_core::icons;
use ratatui::prelude::*;
use ratatui::widgets::{List, ListItem, ListState};

use crate::action::{Action, Select};
use crate::state::TextInputState;
use crate::ui::SELECTED_BG;

#[derive(Default)]
pub struct Picker {
    input: TextInputState,
    selected: usize,
}

/// The rows of a picker list: hint rows before and after the results.
/// Only results can be selected.
#[derive(Default)]
pub struct PickerRows<'a> {
    pub before: Vec<Line<'a>>,
    pub results: Vec<Line<'a>>,
    pub after: Vec<Line<'a>>,
}

impl Picker {
    /// A picker with `query` typed in.
    pub fn with_query(query: &str) -> Self {
        Self {
            input: TextInputState {
                text: query.to_string(),
            },
            selected: 0,
        }
    }

    /// The query as typed.
    pub fn raw(&self) -> &str {
        &self.input.text
    }

    /// The query with no whitespace at the ends.
    pub fn query(&self) -> &str {
        self.input.text.trim()
    }

    /// The selected result, when it is one of `count` results.
    pub fn selected(&self, count: usize) -> Option<usize> {
        (self.selected < count).then_some(self.selected)
    }

    pub fn clear(&mut self) {
        self.input.clear();
        self.selected = 0;
    }

    /// Apply edits and selection steps over `count` results.
    /// Returns the actions that the picker does not use.
    pub fn on_action(&mut self, action: Action, count: usize) -> Option<Action> {
        match action {
            Action::Edit(edit) => {
                self.input.process(edit);
                self.selected = 0;
            }
            Action::Select(Select::Next | Select::Down) => self.step(count, true),
            Action::Select(Select::Prev | Select::Up) => self.step(count, false),
            other => return Some(other),
        }
        None
    }

    fn step(&mut self, count: usize, forward: bool) {
        if count == 0 {
            self.selected = 0;
            return;
        }
        let at = self.selected(count).unwrap_or(0);
        self.selected = match forward {
            true => (at + 1) % count,
            false => (at + count - 1) % count,
        };
    }

    /// Draw the query line, then `rows`. The list scrolls to keep the selection in view.
    pub fn render(&self, frame: &mut Frame, area: Rect, rows: PickerRows, focused: bool) {
        let [search_area, list_area] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(area);

        let raw = self.raw();
        let count = rows.results.len();
        let mut status = format!("  {count} results");
        if let Some(at) = self.selected(count) {
            status = format!("  {}/{count}", at + 1);
        }
        let header = Line::from(vec![
            Span::styled(
                format!("{} ", icons::prompt()),
                Style::default().fg(Color::Yellow),
            ),
            Span::raw(raw.to_string()),
            Span::styled(status, Style::default().fg(Color::DarkGray)),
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

        let selected = self.selected(count).map(|at| rows.before.len() + at);
        let items: Vec<ListItem> = (rows.before.into_iter())
            .chain(rows.results)
            .chain(rows.after)
            .map(ListItem::new)
            .collect();
        let mut state = ListState::default().with_selected(selected);
        frame.render_stateful_widget(
            List::new(items).highlight_style(Style::new().bg(SELECTED_BG)),
            list_area,
            &mut state,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Edit;

    #[test]
    fn steps_wrap_both_ways() {
        let mut picker = Picker::default();
        picker.on_action(Action::Select(Select::Prev), 3);
        assert_eq!(picker.selected(3), Some(2));
        picker.on_action(Action::Select(Select::Next), 3);
        assert_eq!(picker.selected(3), Some(0));
        picker.on_action(Action::Select(Select::Next), 3);
        assert_eq!(picker.selected(3), Some(1));
    }

    #[test]
    fn up_and_down_step_like_prev_and_next() {
        let mut picker = Picker::default();
        picker.on_action(Action::Select(Select::Down), 3);
        assert_eq!(picker.selected(3), Some(1));
        picker.on_action(Action::Select(Select::Up), 3);
        picker.on_action(Action::Select(Select::Up), 3);
        assert_eq!(picker.selected(3), Some(2));
    }

    #[test]
    fn an_edit_selects_the_first_result() {
        let mut picker = Picker::default();
        picker.on_action(Action::Select(Select::Next), 3);
        picker.on_action(Action::Edit(Edit::Type('a')), 3);
        assert_eq!(picker.selected(3), Some(0));
        assert_eq!(picker.query(), "a");
    }

    #[test]
    fn a_selection_past_the_results_counts_as_none() {
        let mut picker = Picker::default();
        picker.on_action(Action::Select(Select::Prev), 5);
        assert_eq!(picker.selected(2), None);
        assert_eq!(picker.selected(0), None);
    }

    #[test]
    fn submit_passes_through() {
        let mut picker = Picker::default();
        assert!(matches!(
            picker.on_action(Action::Submit, 1),
            Some(Action::Submit)
        ));
    }
}
