//! The agents of a checkpoint as a tree: one group per round, oldest first, with the workers
//! below their parents. The master agent comes last: one master chat spans all rounds.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use myte_core::icons;
use myte_dm::tools::WorkerId;
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::session::CheckpointId;
use crate::session::transcript::WorkerRun;
use crate::state::AppData;
use crate::state::streaming::{Streaming, StreamingStatus};
use crate::ui::{age, fit};

/// One agent of the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentRow {
    /// `None` marks the master agent.
    pub id: Option<WorkerId>,
    pub name: String,
    pub title: String,
    pub depth: usize,
}

/// The text of a round divider. The ages in it change over time, so it builds at draw time.
#[derive(Debug, Clone, PartialEq)]
pub enum RoundLabel {
    Round(usize, Timestamp),
    Locked(Timestamp),
    Imported(Timestamp),
    Faulted(Timestamp),
    Live(usize, Instant),
}

impl RoundLabel {
    pub fn text(&self) -> String {
        match self {
            RoundLabel::Round(n, at) => format!("Round {n} · {}", age(*at)),
            RoundLabel::Locked(at) => format!("Locked · {}", age(*at)),
            RoundLabel::Imported(at) => format!("Imported · {}", age(*at)),
            RoundLabel::Faulted(at) => format!("Fault · {}", age(*at)),
            RoundLabel::Live(n, started) => {
                let elapsed = Duration::from_secs(started.elapsed().as_secs());
                format!(
                    "Round {n} · live for {}",
                    humantime::format_duration(elapsed)
                )
            }
        }
    }

    pub fn style(&self) -> Style {
        match self {
            RoundLabel::Round(..) => Style::new().gray().bold(),
            RoundLabel::Locked(..) => Style::new().magenta().bold(),
            RoundLabel::Imported(..) => Style::new().cyan().bold(),
            RoundLabel::Faulted(..) => Style::new().red().bold(),
            RoundLabel::Live(..) => Style::new().yellow().bold(),
        }
    }

    /// `── label ───`, `width` columns wide.
    pub fn divider(&self, width: usize) -> Line<'static> {
        let text = format!("── {} ", self.text());
        let rest = width.saturating_sub(text.width());
        Line::from(vec![
            Span::styled(text, self.style()),
            "─".repeat(rest).dark_gray(),
        ])
    }
}

/// The workers of one round.
#[derive(Debug, Clone, PartialEq)]
pub struct RoundGroup {
    pub label: RoundLabel,
    /// The workers in depth-first start order.
    pub rows: Vec<AgentRow>,
}

impl RoundGroup {
    /// `true` for the round in flight. Only its agents show a live status.
    pub fn is_live(&self) -> bool {
        matches!(self.label, RoundLabel::Live(..))
    }
}

/// All rounds of a checkpoint, and the round in flight when the checkpoint is the cursor.
/// Each worker shows once, in the first round that has it.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentTree {
    pub rounds: Vec<RoundGroup>,
    pub master: AgentRow,
}

impl AgentTree {
    pub fn of(data: &AppData, checkpoint: &CheckpointId) -> Self {
        let mut seen = HashSet::new();
        let mut rounds = Vec::new();
        let mut persona = None;
        let mut count = 0;
        if let Some(checkpoint) = data.session.tree.get(checkpoint) {
            for node in checkpoint.nodes() {
                let Some(round) = node.round() else {
                    continue;
                };
                count += 1;
                if let Some(context) = &round.transcript.context {
                    persona = Some(&context.persona);
                }
                let workers: Vec<_> = round.transcript.workers.iter().collect();
                rounds.push(RoundGroup {
                    label: RoundLabel::Round(count, node.at()),
                    rows: worker_rows(&workers, &mut seen),
                });
            }
        }

        let streaming = &data.streaming;
        if streaming.is_streaming() && data.session.cursor == *checkpoint {
            if let Some(context) = streaming.context(None) {
                persona = Some(&context.persona);
            }
            let workers: Vec<_> = streaming
                .workers()
                .map(|live| (live.id, live.run))
                .collect();
            rounds.push(RoundGroup {
                label: RoundLabel::Live(count + 1, streaming.started_at),
                rows: worker_rows(&workers, &mut seen),
            });
        }

        let master = AgentRow {
            id: None,
            name: persona.map_or("Master", |name| name.as_str()).to_string(),
            title: String::new(),
            depth: 0,
        };
        Self { rounds, master }
    }

    /// `true` while the round in flight is part of the tree.
    pub fn is_live(&self) -> bool {
        self.rounds.last().is_some_and(RoundGroup::is_live)
    }

    /// The agents from top to bottom: the workers of each round, then the master.
    pub fn agents(&self) -> impl DoubleEndedIterator<Item = &AgentRow> {
        (self.rounds.iter())
            .flat_map(|group| &group.rows)
            .chain([&self.master])
    }

    pub fn count(&self) -> usize {
        self.rounds
            .iter()
            .map(|group| group.rows.len())
            .sum::<usize>()
            + 1
    }

    /// The index in [`AgentTree::agents`] of `worker`. The master is last, and stands in for
    /// a worker that the tree does not have.
    pub fn position(&self, worker: Option<&WorkerId>) -> usize {
        (self.agents())
            .position(|row| row.id.as_ref() == worker)
            .unwrap_or(self.count() - 1)
    }

    pub fn agent(&self, index: usize) -> &AgentRow {
        self.agents().nth(index).unwrap_or(&self.master)
    }

    /// The round dividers and the workers, `width` columns wide, with the live status of each
    /// agent of the round in flight. Returns the lines and the line of the agent at `selected`.
    /// The master does not show here, see [`AgentTree::master_line`].
    pub fn round_lines(
        &self,
        streaming: &Streaming,
        selected: usize,
        width: usize,
        selected_bg: Color,
    ) -> (Vec<Line<'static>>, Option<usize>) {
        let mut lines = Vec::new();
        let mut selected_line = None;
        let mut index = 0;
        for group in &self.rounds {
            lines.push(group.label.divider(width));
            for row in &group.rows {
                let status = match group.is_live() {
                    true => streaming.status_for(row.id.as_ref()),
                    false => &StreamingStatus::Ready,
                };
                let line = agent_line(row, status, width);
                if index == selected {
                    selected_line = Some(lines.len());
                    lines.push(line.bg(selected_bg));
                } else {
                    lines.push(line);
                }
                index += 1;
            }
        }
        (lines, selected_line)
    }

    pub fn master_line(
        &self,
        streaming: &Streaming,
        selected: bool,
        width: usize,
        selected_bg: Color,
    ) -> Line<'static> {
        let status = match self.is_live() {
            true => streaming.status_for(None),
            false => &StreamingStatus::Ready,
        };
        let line = agent_line(&self.master, status, width);
        if selected { line.bg(selected_bg) } else { line }
    }
}

/// The rows of the workers that `seen` does not have yet. A worker whose parent is not in
/// `workers` shows at the top level.
fn worker_rows(workers: &[(&WorkerId, &WorkerRun)], seen: &mut HashSet<WorkerId>) -> Vec<AgentRow> {
    let workers: Vec<_> = (workers.iter())
        .filter(|(id, _)| seen.insert((*id).clone()))
        .copied()
        .collect();
    let ids: HashSet<_> = workers.iter().map(|(id, _)| *id).collect();
    let mut rows = Vec::new();
    for (id, run) in &workers {
        if run
            .parent
            .as_ref()
            .is_none_or(|parent| !ids.contains(parent))
        {
            push_worker(&workers, id, run, 1, &mut rows);
        }
    }
    rows
}

fn push_worker(
    workers: &[(&WorkerId, &WorkerRun)],
    id: &WorkerId,
    run: &WorkerRun,
    depth: usize,
    rows: &mut Vec<AgentRow>,
) {
    let name = if run.name.is_empty() {
        "worker"
    } else {
        &run.name
    };
    rows.push(AgentRow {
        id: Some(id.clone()),
        name: name.to_string(),
        title: run.title.clone(),
        depth,
    });
    for (child, run) in workers {
        if run.parent.as_ref() == Some(id) {
            push_worker(workers, child, run, depth + 1, rows);
        }
    }
}

fn agent_line(row: &AgentRow, status: &StreamingStatus, width: usize) -> Line<'static> {
    let (symbol, color) = match status {
        StreamingStatus::Typing
        | StreamingStatus::Thinking
        | StreamingStatus::Working
        | StreamingStatus::Calling
        | StreamingStatus::Waiting => (icons::running(), Color::Green),
        StreamingStatus::Paused => (icons::paused(), Color::Yellow),
        StreamingStatus::Done => (icons::stopped(), Color::DarkGray),
        StreamingStatus::Ready => ("", Color::DarkGray),
        StreamingStatus::Failed => (icons::failure(), Color::Red),
    };
    let name_color = if row.id.is_none() {
        Color::Yellow
    } else {
        Color::Cyan
    };
    let mut spans: Vec<Span<'static>> = vec![
        "  ".repeat(row.depth).into(),
        match symbol {
            "" => Span::raw(""),
            symbol => format!("{symbol} ").fg(color),
        },
        row.name.clone().fg(name_color).bold(),
    ];
    if let Some(label) = status.short_label() {
        spans.push(format!(" ({label})").fg(color));
    }
    let used: usize = spans.iter().map(|span| span.content.width()).sum();
    let room = width.saturating_sub(used + 1);
    if !row.title.is_empty() && room > 0 {
        spans.push(" ".into());
        spans.push(fit(&row.title, room).gray());
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::transcript::tests::{feed, live_events};
    use crate::session::Session;
    use crate::session::checkpoint::tests::completed;
    use crate::state::streaming::tests::context;
    use crate::testing::app_data;

    fn run(name: &str, parent: Option<&WorkerId>) -> WorkerRun {
        WorkerRun {
            name: name.to_string(),
            title: format!("{name} task"),
            parent: parent.cloned(),
            ..Default::default()
        }
    }

    fn names(tree: &AgentTree) -> Vec<(&str, usize)> {
        (tree.agents())
            .map(|row| (row.name.as_str(), row.depth))
            .collect()
    }

    #[test]
    fn the_tree_lists_every_round_depth_first_and_the_master_last() {
        let (outer, inner, other, early) = (
            WorkerId::new(),
            WorkerId::new(),
            WorkerId::new(),
            WorkerId::new(),
        );
        let mut first = completed();
        first
            .transcript
            .workers
            .insert(early.clone(), run("herald", None));
        let mut second = completed();
        second.transcript.context = Some(context("Lore Master", ""));
        let workers = &mut second.transcript.workers;
        workers.insert(outer.clone(), run("worldsmith", None));
        workers.insert(other.clone(), run("insight", None));
        workers.insert(inner.clone(), run("scout", Some(&outer)));
        let mut session = Session::default();
        session.append_round(first);
        session.append_round(second);

        let data = app_data(session);
        let tree = AgentTree::of(&data, &data.session.cursor);
        assert_eq!(tree.rounds.len(), 2);
        assert!(!tree.is_live());
        assert_eq!(
            names(&tree),
            [
                ("herald", 1),
                ("worldsmith", 1),
                ("scout", 2),
                ("insight", 1),
                ("Lore Master", 0),
            ]
        );
        assert_eq!(tree.position(Some(&inner)), 2);
        assert_eq!(tree.position(None), 4);
        assert_eq!(
            tree.position(Some(&WorkerId::new())),
            4,
            "unknown: the master"
        );
    }

    #[test]
    fn the_round_in_flight_comes_after_the_committed_rounds() {
        let mut session = Session::default();
        session.append_round(completed());
        let mut data = app_data(session);
        feed(&mut data, None, live_events()[0].clone());
        let tree = AgentTree::of(&data, &data.session.cursor);
        assert_eq!(tree.rounds.len(), 2);
        assert!(tree.is_live());
        assert!(matches!(tree.rounds[1].label, RoundLabel::Live(2, _)));
    }

    #[test]
    fn an_empty_checkpoint_has_only_the_master() {
        let data = app_data(Session::default());
        let tree = AgentTree::of(&data, &data.session.cursor);
        assert!(tree.rounds.is_empty());
        assert_eq!(names(&tree), [("Master", 0)]);
    }
}
