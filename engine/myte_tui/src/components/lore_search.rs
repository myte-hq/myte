//! Search the lorebook of the active campaign, with the `search` tool. Enter inspects
//! the selected result, else the first one.

use std::collections::HashSet;

use myte_core::campaign::Campaign;
use myte_core::command::Query;
use myte_core::icons;
use myte_core::lore::{LoreId, LoreKind, LoreRef};
use myte_core::search::{Search, SearchArgs, SearchResults};
use myte_core::text::Label;
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear};
use unicode_width::UnicodeWidthStr;

use crate::action::Action;
use crate::components::picker::{Picker, PickerRows};
use crate::state::{AppData, Effect};
use crate::ui::{INTERACTIVE, fit};

const MAX_WIDTH: u16 = 80;
const MAX_HEIGHT: u16 = 24;

#[derive(Default)]
pub struct LoreSearch {
    picker: Picker,
}

impl LoreSearch {
    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        let results = search(data.session.active_campaign(), self.picker.query());
        let hits = results.hits();
        match self.picker.on_action(action, hits.len())? {
            Action::Submit => {
                let at = self.picker.selected(hits.len()).unwrap_or(0);
                let (id, _) = hits.get(at)?;
                Some(Effect::Inspect(id.clone()))
            }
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
            .title(
                format!("{} Search lore", icons::search())
                    .fg(INTERACTIVE)
                    .bold(),
            )
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(INTERACTIVE));
        let inner = block.inner(area).inner(Margin::new(1, 0));
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);

        let results = search(data.session.active_campaign(), self.picker.query());
        let mut rows = PickerRows {
            results: (results.hits().iter())
                .map(|(id, entry)| row(id, entry, inner.width.into()))
                .collect(),
            ..PickerRows::default()
        };
        if rows.results.is_empty() {
            rows.after.push(Line::from(
                "No lore entries matched the search.".gray().italic(),
            ));
        }
        self.picker.render(frame, inner, rows, true);
    }
}

fn search<'c>(campaign: &'c Campaign, query: &str) -> SearchResults<'c> {
    let args = SearchArgs {
        text: (!query.is_empty()).then(|| query.to_string()),
        in_categories: HashSet::new(),
    };
    Search
        .query(args, campaign)
        .unwrap_or_else(|never| match never {})
}

/// `<icon> <kind> <label> <id>`, cut to `width` columns. The kinds line up in a column.
fn row(id: &LoreId, entry: &LoreRef, width: usize) -> Line<'static> {
    let kind_width = (LoreKind::ALL.iter())
        .map(|kind| kind.singular().width())
        .max()
        .unwrap_or(0);
    let kind = id.kind();
    let plain_id = id.as_plain_str();
    let label_width = width.saturating_sub(kind_width + plain_id.width() + 6);
    Line::from(vec![
        format!("{} ", kind.icon()).into(),
        fit(kind.singular(), kind_width).cyan(),
        " ".into(),
        fit(&entry.short_label(), label_width).bold(),
        " ".into(),
        plain_id.to_string().dark_gray(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Edit, Select};
    use crate::session::Session;
    use crate::testing::{app_data, draw, lorebook, text};

    fn data() -> (AppData, LoreId, LoreId) {
        let (campaign, ferryman, bell) = lorebook();
        (app_data(Session::new(Box::new(campaign))), ferryman, bell)
    }

    fn inspected(effect: Option<Effect>) -> Option<LoreId> {
        match effect? {
            Effect::Inspect(id) => Some(id),
            _ => None,
        }
    }

    fn search_for(search: &mut LoreSearch, data: &AppData, query: &str) {
        for c in query.chars() {
            search.on_action(Action::Edit(Edit::Type(c)), data);
        }
    }

    #[test]
    fn an_empty_query_lists_all_lore() {
        let (data, ..) = data();
        let search = LoreSearch::default();
        let screen = text(&draw(80, 20, |frame| search.render(frame, &data)));
        assert!(screen.contains("Brannoc"), "{screen}");
        assert!(screen.contains("Ferry Bell"), "{screen}");
        assert!(screen.contains("2 results"), "{screen}");
    }

    #[test]
    fn enter_with_no_selection_inspects_the_first_hit() {
        let (data, ferryman, _) = data();
        let mut search = LoreSearch::default();
        search_for(&mut search, &data, "ferry");
        let effect = search.on_action(Action::Submit, &data);
        assert_eq!(inspected(effect), Some(ferryman));
    }

    #[test]
    fn enter_inspects_the_selected_hit() {
        let (data, _, bell) = data();
        let mut search = LoreSearch::default();
        search.on_action(Action::Select(Select::Prev), &data);
        let effect = search.on_action(Action::Submit, &data);
        assert_eq!(inspected(effect), Some(bell));
    }

    #[test]
    fn enter_with_no_hits_does_nothing() {
        let (data, ..) = data();
        let mut search = LoreSearch::default();
        search_for(&mut search, &data, "dragon");
        assert!(search.on_action(Action::Submit, &data).is_none());
        let screen = text(&draw(80, 20, |frame| search.render(frame, &data)));
        assert!(screen.contains("No lore entries matched"), "{screen}");
    }
}
