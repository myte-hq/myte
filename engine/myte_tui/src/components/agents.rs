//! The agents of a checkpoint in a popup: the agent tree on the left, and the chat of the
//! selected agent on the right. Peek at the agents of a round in flight with it.
//! The agents come from [`AgentTree::of`]: the round in flight, or else the latest round.

use myte_core::icons;
use myte_dm::tools::WorkerId;
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};

use crate::action::{Action, Select};
use crate::components::transcript::TranscriptView;
use crate::components::work_tree::{AgentTree, render_agent_tree};
use crate::pane::Pane;
use crate::session::CheckpointId;
use crate::state::{AppData, Effect};
use crate::ui::{INTERACTIVE, MID_DOT, SELECTED_BG, draw_lines, fit};

/// Width of the agent list, without the popup border.
const LIST_WIDTH: u16 = 34;

pub struct AgentsPopup {
    checkpoint: CheckpointId,
    /// The row of the selected agent in the [`AgentTree`].
    selected: usize,
    /// The chat of the selected agent. A new selection gets a new preview at the bottom.
    preview: TranscriptView,
    /// The agent that `preview` shows. `None` names the master.
    target: Option<WorkerId>,
}

impl AgentsPopup {
    pub fn new(checkpoint: CheckpointId) -> Self {
        let mut preview = TranscriptView::new(None);
        preview.on_show();
        Self {
            checkpoint,
            selected: 0,
            preview,
            target: None,
        }
    }

    /// The agent tree, with the selection kept inside it and the preview on the selection.
    fn sync(&mut self, data: &AppData) -> Option<AgentTree> {
        let tree = AgentTree::of(data, &self.checkpoint)?;
        self.selected = self.selected.min(tree.rows.len() - 1);
        let target = &tree.rows[self.selected].id;
        if *target != self.target {
            self.target = target.clone();
            self.preview = TranscriptView::new(target.clone());
            self.preview.on_show();
        }
        Some(tree)
    }

    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        let tree = self.sync(data)?;
        if let Some(scroll) = action.view_scroll() {
            self.preview.on_scroll(scroll);
            return None;
        }
        match action {
            Action::Select(Select::Up | Select::Prev) => {
                self.selected = self.selected.saturating_sub(1)
            }
            Action::Select(Select::Down | Select::Next) => {
                self.selected = (self.selected + 1).min(tree.rows.len() - 1)
            }
            Action::Submit => {
                let checkpoint = self.checkpoint.clone();
                return Some(Effect::Show(match &tree.rows[self.selected].id {
                    None => Pane::Chat(checkpoint),
                    Some(id) => Pane::Worker(checkpoint, id.clone()),
                }));
            }
            _ => {}
        }
        None
    }

    pub fn render(&mut self, frame: &mut Frame, data: &AppData) {
        let frame_area = frame.area();
        let area = frame_area.inner(Margin::new(2, 1));
        let tree = self.sync(data);

        let mut title = vec![
            format!("{} Agents", icons::delegate())
                .fg(INTERACTIVE)
                .bold(),
            MID_DOT.gray(),
            self.checkpoint.as_str().to_string().magenta(),
        ];
        if let Some(tree) = &tree {
            title.extend([MID_DOT.gray(), tree.label.clone().gray()]);
        }
        let block = Block::new()
            .title(Line::from(title))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(INTERACTIVE));
        let inner = block.inner(area);
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);

        let Some(tree) = tree else {
            frame.render_widget(
                Paragraph::new("No agent ran on this checkpoint yet.".gray().italic()),
                inner.inner(Margin::new(1, 0)),
            );
            return;
        };

        let [list, preview] =
            Layout::horizontal([Constraint::Length(LIST_WIDTH), Constraint::Fill(1)]).areas(inner);
        let list = list.inner(Margin::new(1, 0));
        let rows = render_agent_tree(
            &tree,
            &data.streaming,
            Some(self.selected),
            list.width.into(),
            SELECTED_BG,
        );
        let skip = (self.selected + 1).saturating_sub(list.height.into());
        draw_lines(frame, list, rows.into_iter().skip(skip));

        let row = &tree.rows[self.selected];
        let mut label = vec![row.name.clone().bold()];
        if !row.title.is_empty() {
            let room = usize::from(preview.width).saturating_sub(row.name.len() + 6);
            label.extend([
                MID_DOT.gray(),
                fit(&row.title, room).trim_end().to_string().gray(),
            ]);
        }
        let block = Block::new()
            .title(Line::from(label))
            .borders(Borders::LEFT)
            .border_style(Style::default().gray());
        let chat = block.inner(preview).inner(Margin::new(1, 0));
        frame.render_widget(block, preview);
        self.preview.render(frame, chat, data, &self.checkpoint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;
    use crate::session::checkpoint::tests::completed;
    use crate::session::transcript::WorkerRun;
    use crate::testing::{app_data, draw, text};

    fn data() -> (AppData, WorkerId) {
        let scout = WorkerId::new();
        let mut round = completed();
        round.transcript.workers.insert(
            scout.clone(),
            WorkerRun {
                name: "scout".to_string(),
                title: "Map the keep".to_string(),
                ..Default::default()
            },
        );
        let mut session = Session::default();
        session.append_round(round);
        (app_data(session), scout)
    }

    #[test]
    fn enter_opens_the_chat_of_the_selected_agent() {
        let (data, scout) = data();
        let anchor = data.session.cursor.clone();
        let mut popup = AgentsPopup::new(anchor.clone());
        assert!(matches!(
            popup.on_action(Action::Submit, &data),
            Some(Effect::Show(Pane::Chat(id))) if id == anchor
        ));
        popup.on_action(Action::Select(Select::Down), &data);
        popup.on_action(Action::Select(Select::Down), &data);
        assert!(matches!(
            popup.on_action(Action::Submit, &data),
            Some(Effect::Show(Pane::Worker(id, worker))) if id == anchor && worker == scout
        ));
    }

    #[test]
    fn the_popup_lists_the_agents_and_previews_the_selection() {
        let (data, _) = data();
        let mut popup = AgentsPopup::new(data.session.cursor.clone());
        popup.on_action(Action::Select(Select::Down), &data);
        let screen = text(&draw(100, 20, |frame| popup.render(frame, &data)));
        assert!(screen.contains("Round 1"), "{screen}");
        assert!(screen.contains("Master"), "{screen}");
        assert!(screen.contains("scout · Map the keep"), "{screen}");
    }

    #[test]
    fn a_checkpoint_with_no_rounds_says_so() {
        let data = app_data(Session::default());
        let mut popup = AgentsPopup::new(data.session.cursor.clone());
        assert!(popup.on_action(Action::Submit, &data).is_none());
        let screen = text(&draw(100, 20, |frame| popup.render(frame, &data)));
        assert!(screen.contains("No agent ran"), "{screen}");
    }
}
