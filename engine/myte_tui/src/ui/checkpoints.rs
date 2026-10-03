use std::collections::{HashMap, HashSet};

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::prelude::*;
use ratatui::text::ToSpan;
use ratatui::widgets::Paragraph;

use crate::pane::PaneState;
use crate::select::Selection;
use crate::session::{Checkpoint, CheckpointId, SessionState};
use crate::ui::{MID_DOT, pane_block};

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
    session: &SessionState,
) {
    let rows = build_rows(session);
    if rows.is_empty() {
        frame.render_widget(Paragraph::new("no checkpoints"), area);
        return;
    }
    let total = rows.len();

    // `selected_row` clamps into `pane_state.selection`, so Next/Prev steps
    // start from what is actually highlighted.
    let selected = selected_row(&rows, &mut pane_state.selection);
    let cursor_row = rows.iter().position(|row| row.id == &session.cursor);

    let lines = rows
        .iter()
        .enumerate()
        .map(|(i, row)| row_line(row, Some(i) == cursor_row, i == selected))
        .collect::<Vec<_>>();

    let block = pane_block(
        vec![
            "Sessions".gray(),
            MID_DOT.to_span(),
            "Checkpoints".green().bold(),
        ],
        focused,
    );
    let inner = block.inner(area);
    pane_state.scroll.readjust(inner.height, total as u16);

    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(block)
            .scroll((pane_state.scroll.offset, 0)),
        area,
    );
}

/// The checkpoint the pane's selection points at, clamped exactly like the
/// render. Submit resolves through here so the action and the highlight
/// can never disagree.
pub fn selected_checkpoint(
    session: &SessionState,
    selection: &mut Selection,
) -> Option<CheckpointId> {
    let rows = build_rows(session);
    if rows.is_empty() {
        return None;
    }
    Some(rows[selected_row(&rows, selection)].id.clone())
}

/// Row index of the session cursor, to pin a fresh Hub selection: Enter
/// then re-enters the chat the user just left.
pub fn cursor_row(session: &SessionState) -> i16 {
    let rows = build_rows(session);
    rows.iter()
        .position(|row| row.id == &session.cursor)
        .unwrap_or(0) as i16
}

/// Display-tree rows, depth-first, ids sorted within each level.
fn build_rows(session: &SessionState) -> Vec<Row<'_>> {
    let mut rows = Vec::new();
    let mut visited = HashSet::new();
    let roots = sorted_children(&session.tree, None);
    let root_count = roots.len();
    for (i, id) in roots.into_iter().enumerate() {
        collect_rows(
            &session.tree,
            id,
            vec![],
            i + 1 == root_count,
            &mut visited,
            &mut rows,
        );
    }
    rows
}

/// Row under the selection, clamped into `selection` so the stored value
/// stays a valid row index. `rows` must not be empty.
fn selected_row(rows: &[Row], selection: &mut Selection) -> usize {
    // Clamp first: y must be within usize bounds.
    selection.clamp_y(0, rows.len() as i16 - 1);
    selection.y as usize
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
    spans.push(Span::from(format!("  {}", tags.join(MID_DOT))).fg(Color::Gray));

    if cursor {
        spans.push(Span::from(" (current)").fg(Color::Green));
    }

    let line = Line::from(spans);
    if selected { line.bold() } else { line }
}
