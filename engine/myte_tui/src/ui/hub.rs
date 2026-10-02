use std::collections::{HashMap, HashSet};

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::pane::PaneState;
use crate::session::{Checkpoint, CheckpointId, Session};

/// One visible row: a checkpoint plus the tree guides needed to draw it.
struct Row<'a> {
    id: &'a CheckpointId,
    checkpoint: &'a Checkpoint,
    /// One entry per ancestor: true while that ancestor still has a later
    /// sibling, which keeps its `│` guide alive through this row.
    guides: Vec<bool>,
    /// Last child of its parent: closes the branch with `└─`.
    last: bool,
}

pub fn render(
    frame: &mut Frame,
    pane_state: &mut PaneState,
    focused: bool,
    area: Rect,
    session: &Session,
) {
    let rows = build_rows(session);
    if rows.is_empty() {
        frame.render_widget(Paragraph::new("no checkpoints"), area);
        return;
    }
    let total = rows.len();

    // Selection is clamped and stored back, so Next/Prev steps start from
    // what is actually highlighted.
    let selected = selected_row(&rows, &session.checkpoint_cursor, pane_state.selection);
    pane_state.selection = Some(selected as u16);
    let cursor_row = rows
        .iter()
        .position(|row| row.id == &session.checkpoint_cursor);

    let lines = rows
        .iter()
        .enumerate()
        .map(|(i, row)| row_line(row, Some(i) == cursor_row, i == selected))
        .collect::<Vec<_>>();

    let block = Block::new()
        .title("Session Hub")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if focused { Color::Blue } else { Color::Gray }));
    let inner = block.inner(area);
    pane_state.scroll.readjust(inner.height, total as u16);

    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(block)
            .scroll((pane_state.scroll.offset, 0)),
        area,
    );
}

/// The checkpoint the pane's selection points at, resolved with the same
/// default (cursor row) and clamping as the render. Submit resolves through
/// here so the action and the highlight can never disagree.
pub fn selected_checkpoint(session: &Session, selection: Option<u16>) -> Option<CheckpointId> {
    let rows = build_rows(session);
    if rows.is_empty() {
        return None;
    }
    Some(
        rows[selected_row(&rows, &session.checkpoint_cursor, selection)]
            .id
            .clone(),
    )
}

/// Display-tree rows, depth-first, ids sorted within each level.
fn build_rows(session: &Session) -> Vec<Row<'_>> {
    let mut rows = Vec::new();
    let mut visited = HashSet::new();
    let roots = sorted_children(&session.checkpoint_tree, None);
    let root_count = roots.len();
    for (i, id) in roots.into_iter().enumerate() {
        collect_rows(
            &session.checkpoint_tree,
            id,
            vec![],
            i + 1 == root_count,
            &mut visited,
            &mut rows,
        );
    }
    rows
}

/// Row under the selection: clamped to bounds, a `None` selection
/// inherits the session cursor's row. `rows` must not be empty.
fn selected_row(rows: &[Row], cursor: &CheckpointId, selection: Option<u16>) -> usize {
    let cursor_row = rows.iter().position(|row| row.id == cursor).unwrap_or(0);
    selection
        .map_or(cursor_row, |i| i as usize)
        .min(rows.len() - 1)
}

/// Depth-first walk pushing one row per checkpoint, parents before children.
fn collect_rows<'a>(
    tree: &'a HashMap<CheckpointId, Checkpoint>,
    id: &'a CheckpointId,
    guides: Vec<bool>,
    last: bool,
    visited: &mut HashSet<&'a CheckpointId>,
    rows: &mut Vec<Row<'a>>,
) {
    // A corrupt session file could cycle; the guard keeps the walk finite.
    if !visited.insert(id) {
        return;
    }
    let Some(checkpoint) = tree.get(id) else {
        return;
    };
    rows.push(Row {
        id,
        checkpoint,
        guides: guides.clone(),
        last,
    });

    let children = sorted_children(tree, Some(id));
    let count = children.len();
    for (i, child) in children.into_iter().enumerate() {
        let mut guides = guides.clone();
        guides.push(!last);
        collect_rows(tree, child, guides, i + 1 == count, visited, rows);
    }
}

/// Children of `parent`, sorted by id for a stable display order.
/// `None` lists roots, including orphans whose parent is missing.
fn sorted_children<'a>(
    tree: &'a HashMap<CheckpointId, Checkpoint>,
    parent: Option<&CheckpointId>,
) -> Vec<&'a CheckpointId> {
    let mut children: Vec<_> = tree
        .iter()
        .filter(|(_, c)| match (&c.parent, parent) {
            (None, None) => true,
            (Some(p), None) => !tree.contains_key(p),
            (child, Some(q)) => child.as_ref() == Some(q),
        })
        .map(|(id, _)| id)
        .collect();
    children.sort();
    children
}

fn row_line(row: &Row, cursor: bool, selected: bool) -> Line<'static> {
    let mut spans = vec![if selected {
        Span::from("❯ ").fg(Color::Yellow)
    } else {
        Span::from("  ")
    }];

    for &guide in &row.guides {
        spans.push(Span::from(if guide { "│  " } else { "   " }).fg(Color::Gray));
    }
    if !row.guides.is_empty() {
        spans.push(Span::from(if row.last { "└─ " } else { "├─ " }).fg(Color::Gray));
    }

    spans.push(Span::from(if cursor { "● " } else { "○ " }).fg(if cursor {
        Color::Green
    } else {
        Color::Gray
    }));
    spans.push(Span::from(row.id.to_string()).fg(Color::Cyan).bold());

    let mut tags = vec![format!("{:?}", row.checkpoint.mode).to_lowercase()];
    if !row.checkpoint.chat.master.is_empty() {
        tags.push(format!("{} msgs", row.checkpoint.chat.master.len()));
    }
    if !row.checkpoint.command_log.is_empty() {
        tags.push(format!("{} cmds", row.checkpoint.command_log.len()));
    }
    if !row.checkpoint.workers.is_empty() {
        tags.push(format!("{} workers", row.checkpoint.workers.len()));
    }
    if row.checkpoint.edited.is_some() {
        tags.push("edited".to_string());
    }
    spans.push(Span::from(format!("  {}", tags.join(" · "))).fg(Color::Gray));

    if cursor {
        spans.push(Span::from(" (current)").fg(Color::Green));
    }

    let line = Line::from(spans);
    if selected { line.bold() } else { line }
}
