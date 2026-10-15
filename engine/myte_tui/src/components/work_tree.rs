//! The agents of one round as a tree: the master agent, then the workers below their parents.

use myte_core::icons;
use myte_dm::tools::WorkerId;
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::session::CheckpointId;
use crate::session::transcript::WorkerRun;
use crate::state::AppData;
use crate::state::streaming::{Streaming, StreamingStatus};
use crate::ui::fit;

/// One agent of the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentRow {
    /// `None` marks the master agent.
    pub id: Option<WorkerId>,
    pub name: String,
    pub title: String,
    pub depth: usize,
}

/// The agents of the round in flight, or else of the latest round of a checkpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentTree {
    /// Names the round.
    pub label: String,
    /// `true` for the round in flight. Only its agents show a live status.
    pub live: bool,
    /// The master first, then the workers in depth-first start order.
    pub rows: Vec<AgentRow>,
}

impl AgentTree {
    /// The tree of `checkpoint`. The round in flight counts only when `checkpoint` is the
    /// cursor. `None` when no such round is in flight and the checkpoint has no rounds.
    pub fn of(data: &AppData, checkpoint: &CheckpointId) -> Option<Self> {
        let streaming = &data.streaming;
        if streaming.is_streaming() && data.session.cursor == *checkpoint {
            let master = streaming.context(None).map(|context| &context.persona);
            let workers: Vec<_> = streaming
                .workers()
                .map(|live| (live.id, live.run))
                .collect();
            return Some(Self::build(
                "Live round".to_string(),
                true,
                master,
                &workers,
            ));
        }
        let checkpoint = data.session.tree.get(checkpoint)?;
        let count = checkpoint.rounds().count();
        let round = checkpoint.rounds().last()?;
        let master = round
            .transcript
            .context
            .as_ref()
            .map(|context| &context.persona);
        let workers: Vec<_> = round.transcript.workers.iter().collect();
        Some(Self::build(
            format!("Round {count}"),
            false,
            master,
            &workers,
        ))
    }

    fn build(
        label: String,
        live: bool,
        master: Option<&String>,
        workers: &[(&WorkerId, &WorkerRun)],
    ) -> Self {
        let mut rows = vec![AgentRow {
            id: None,
            name: master.map_or("Master", |name| name.as_str()).to_string(),
            title: String::new(),
            depth: 0,
        }];
        push_children(workers, None, 1, &mut rows);
        Self { label, live, rows }
    }
}

fn push_children(
    workers: &[(&WorkerId, &WorkerRun)],
    parent: Option<&WorkerId>,
    depth: usize,
    rows: &mut Vec<AgentRow>,
) {
    for (id, run) in workers {
        if run.parent.as_ref() != parent {
            continue;
        }
        let name = if run.name.is_empty() {
            "worker"
        } else {
            &run.name
        };
        rows.push(AgentRow {
            id: Some((*id).clone()),
            name: name.to_string(),
            title: run.title.clone(),
            depth,
        });
        push_children(workers, Some(id), depth + 1, rows);
    }
}

/// One line per agent, `width` columns wide, with the live status of each agent.
pub fn render_agent_tree(
    tree: &AgentTree,
    streaming: &Streaming,
    selected: Option<usize>,
    width: usize,
    selected_bg: Color,
) -> Vec<Line<'static>> {
    tree.rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let status = match tree.live {
                true => streaming.status_for(row.id.as_ref()),
                false => &StreamingStatus::Ready,
            };
            let line = agent_line(row, status, width);
            if selected == Some(i) {
                line.bg(selected_bg)
            } else {
                line
            }
        })
        .collect()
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

    #[test]
    fn the_tree_lists_the_latest_round_depth_first() {
        let (outer, inner, other) = (WorkerId::new(), WorkerId::new(), WorkerId::new());
        let mut round = completed();
        round.transcript.context = Some(context("Lore Master", ""));
        let workers = &mut round.transcript.workers;
        workers.insert(outer.clone(), run("worldsmith", None));
        workers.insert(other.clone(), run("insight", None));
        workers.insert(inner.clone(), run("scout", Some(&outer)));
        let mut session = Session::default();
        session.append_round(completed());
        session.append_round(round);

        let data = app_data(session);
        let tree = AgentTree::of(&data, &data.session.cursor).unwrap();
        assert_eq!(tree.label, "Round 2");
        let rows: Vec<_> = tree
            .rows
            .iter()
            .map(|row| (row.name.as_str(), row.depth))
            .collect();
        assert_eq!(
            rows,
            [
                ("Lore Master", 0),
                ("worldsmith", 1),
                ("scout", 2),
                ("insight", 1)
            ]
        );
        assert_eq!(tree.rows[2].id.as_ref(), Some(&inner));
    }

    #[test]
    fn an_empty_checkpoint_has_no_tree() {
        let data = app_data(Session::default());
        assert!(AgentTree::of(&data, &data.session.cursor).is_none());
    }
}
