//! The agents of a checkpoint: the agent tree on the left, and the chat of the selected agent
//! on the right. The tree holds all rounds and the round in flight, see [`AgentTree::of`].
//!
//! The master row stays at the bottom, below the rounds, and a checkpoint with no
//! [`AgentSelection`] entry selects it. While the master is selected, the rounds stay
//! scrolled to the bottom and follow the round in flight. A selected worker stays in view.

use myte_dm::tools::WorkerId;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::action::{Action, Select};
use crate::components::transcript::TranscriptView;
use crate::components::work_tree::AgentTree;
use crate::pane::{AgentSelection, Pane};
use crate::session::CheckpointId;
use crate::state::{AppData, Effect};
use crate::ui::{MID_DOT, SELECTED_BG, draw_lines, fit};

/// Width of the agent list.
const LIST_WIDTH: u16 = 34;

pub struct Agents {
    /// The first line of the rounds in view.
    offset: usize,
    /// The chat of the selected agent. A new selection gets a new preview at the bottom.
    preview: TranscriptView,
    /// The checkpoint and the agent that `preview` shows. `None` before the first sync.
    previewed: Option<(CheckpointId, Option<WorkerId>)>,
}

impl Default for Agents {
    fn default() -> Self {
        Self {
            offset: usize::MAX,
            preview: TranscriptView::new(None),
            previewed: None,
        }
    }
}

impl Agents {
    /// Start with the rounds and the preview at the bottom.
    pub fn on_show(&mut self) {
        self.offset = usize::MAX;
        self.previewed = None;
    }

    /// The tree, the index of the selected agent in it, and the preview on that agent.
    fn sync(
        &mut self,
        data: &AppData,
        anchor: &CheckpointId,
        selection: &AgentSelection,
    ) -> (AgentTree, usize) {
        let tree = AgentTree::of(data, anchor);
        let selected = tree.position(selection.get(anchor));
        let target = (anchor.clone(), tree.agent(selected).id.clone());
        if self.previewed.as_ref() != Some(&target) {
            self.preview = TranscriptView::new(target.1.clone());
            self.preview.on_show();
            self.previewed = Some(target);
        }
        (tree, selected)
    }

    pub fn on_action(
        &mut self,
        action: Action,
        data: &AppData,
        anchor: &CheckpointId,
        selection: &mut AgentSelection,
    ) -> Option<Effect> {
        let (tree, selected) = self.sync(data, anchor, selection);
        if let Some(scroll) = action.view_scroll() {
            self.preview.on_scroll(scroll);
            return None;
        }
        let next = match action {
            Action::Select(Select::Up | Select::Prev) => selected.saturating_sub(1),
            Action::Select(Select::Down | Select::Next) => (selected + 1).min(tree.count() - 1),
            Action::Submit => {
                let anchor = anchor.clone();
                return Some(Effect::Show(match &tree.agent(selected).id {
                    None => Pane::Chat(anchor),
                    Some(id) => Pane::Worker(anchor, id.clone()),
                }));
            }
            _ => return None,
        };
        selection.set(anchor, tree.agent(next).id.clone());
        None
    }

    pub fn render(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        data: &AppData,
        anchor: &CheckpointId,
        selection: &AgentSelection,
    ) {
        let (tree, selected) = self.sync(data, anchor, selection);
        let master_selected = selected == tree.count() - 1;

        let [list, preview] =
            Layout::horizontal([Constraint::Length(LIST_WIDTH), Constraint::Fill(1)]).areas(area);
        let list = list.inner(Margin::new(1, 0));
        let [rounds, rule, master] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(list);
        let width = usize::from(list.width);

        if tree.rounds.is_empty() {
            frame.render_widget(
                Paragraph::new("No agent ran on this checkpoint yet.".gray().italic())
                    .wrap(Default::default()),
                rounds,
            );
        } else {
            let (lines, line) = tree.round_lines(&data.streaming, selected, width, SELECTED_BG);
            let height = usize::from(rounds.height);
            let last = lines.len().saturating_sub(height);
            self.offset = match line {
                None => last,
                Some(line) => (self.offset.min(last))
                    .min(line)
                    .max((line + 1).saturating_sub(height)),
            };
            draw_lines(frame, rounds, lines.into_iter().skip(self.offset));
        }
        frame.render_widget(Line::from("─".repeat(width)).dark_gray(), rule);
        frame.render_widget(
            tree.master_line(&data.streaming, master_selected, width, SELECTED_BG),
            master,
        );

        let row = tree.agent(selected);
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
        self.preview.render(frame, chat, data, anchor);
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

    fn screen(agents: &mut Agents, data: &AppData, selection: &AgentSelection) -> String {
        let anchor = &data.session.cursor;
        text(&draw(100, 20, |frame| {
            agents.render(frame, frame.area(), data, anchor, selection)
        }))
    }

    #[test]
    fn enter_opens_the_chat_of_the_selected_agent() {
        let (data, scout) = data();
        let anchor = data.session.cursor.clone();
        let mut selection = AgentSelection::default();
        let mut agents = Agents::default();
        assert!(matches!(
            agents.on_action(Action::Submit, &data, &anchor, &mut selection),
            Some(Effect::Show(Pane::Chat(id))) if id == anchor
        ));
        agents.on_action(Action::Select(Select::Up), &data, &anchor, &mut selection);
        assert_eq!(selection.get(&anchor), Some(&scout));
        assert!(matches!(
            agents.on_action(Action::Submit, &data, &anchor, &mut selection),
            Some(Effect::Show(Pane::Worker(id, worker))) if id == anchor && worker == scout
        ));
        agents.on_action(Action::Select(Select::Down), &data, &anchor, &mut selection);
        assert_eq!(selection.get(&anchor), None);
    }

    #[test]
    fn the_pane_lists_the_rounds_above_the_master_and_previews_the_selection() {
        let (data, scout) = data();
        let mut selection = AgentSelection::default();
        selection.set(&data.session.cursor, Some(scout));
        let screen = screen(&mut Agents::default(), &data, &selection);
        let round = screen.find("Round 1").expect(&screen);
        let worker = screen.find("scout").expect(&screen);
        let master = screen.find("Master").expect(&screen);
        assert!(round < worker && worker < master, "{screen}");
        assert!(screen.contains("scout · Map the keep"), "{screen}");
    }

    #[test]
    fn a_selected_worker_that_the_tree_lacks_shows_the_master_and_stays_selected() {
        let (data, _) = data();
        let anchor = data.session.cursor.clone();
        let mut selection = AgentSelection::default();
        let ghost = WorkerId::new();
        selection.set(&anchor, Some(ghost.clone()));
        let mut agents = Agents::default();
        assert!(matches!(
            agents.on_action(Action::Submit, &data, &anchor, &mut selection),
            Some(Effect::Show(Pane::Chat(_)))
        ));
        screen(&mut agents, &data, &selection);
        assert_eq!(selection.get(&anchor), Some(&ghost));
    }

    #[test]
    fn a_checkpoint_with_no_rounds_says_so_and_opens_the_master_chat() {
        let data = app_data(Session::default());
        let anchor = data.session.cursor.clone();
        let mut selection = AgentSelection::default();
        let mut agents = Agents::default();
        assert!(matches!(
            agents.on_action(Action::Submit, &data, &anchor, &mut selection),
            Some(Effect::Show(Pane::Chat(_)))
        ));
        let screen = screen(&mut agents, &data, &selection);
        assert!(screen.contains("No agent ran"), "{screen}");
        assert!(screen.contains("Master"), "{screen}");
    }
}
