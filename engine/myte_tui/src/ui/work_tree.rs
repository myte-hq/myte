use indexmap::IndexMap;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget};

use crate::session::WorkerNode;
use crate::state::streaming::{StreamingState, StreamingStatus};
use myte_dm::tools::WorkerId;

pub fn render_worker_tree<'a>(
    workers: &IndexMap<WorkerId, WorkerNode>,
    streaming: &'a StreamingState,
) -> Text<'a> {
    let mut lines = Vec::new();
    let selected = None;

    let master_selected = selected.is_none();
    lines.push(worker_line(
        "<Master>",
        None,
        Color::Yellow,
        None,
        &streaming.status,
        0,
        master_selected,
    ));
    render_children(workers, streaming, None, 1, selected, &mut lines);

    Text::from(lines)
}

fn render_children(
    workers: &IndexMap<WorkerId, WorkerNode>,
    streaming: &StreamingState,
    parent: Option<&WorkerId>,
    depth: usize,
    selected: Option<&WorkerId>,
    lines: &mut Vec<Line<'static>>,
) {
    for (id, node) in workers {
        if node.parent.as_ref() == parent {
            let status = streaming.status_for(Some(id));
            lines.push(worker_line(
                &node.name,
                Some(&node.title),
                Color::Cyan,
                Some(id),
                status,
                depth,
                selected == Some(id),
            ));
            render_children(workers, streaming, Some(id), depth + 1, selected, lines);
        }
    }
}

fn worker_line(
    name: &str,
    title: Option<&str>,
    color: Color,
    id: Option<&WorkerId>,
    status: &StreamingStatus,
    depth: usize,
    selected: bool,
) -> Line<'static> {
    let indent = "  ".repeat(depth);
    let (status_symbol, status_color) = match status {
        StreamingStatus::Typing
        | StreamingStatus::Thinking
        | StreamingStatus::Working
        | StreamingStatus::Calling
        | StreamingStatus::Waiting => ("\u{25b6}", Color::Green),
        StreamingStatus::Paused => ("\u{23f8}", Color::Yellow),
        StreamingStatus::Done => ("\u{2713}", Color::DarkGray),
        StreamingStatus::Ready => ("", Color::DarkGray),
        StreamingStatus::Error(_) => ("\u{2717}", Color::Red),
    };
    let label = status.short_label();
    let spans = [
        Some(Span::from(indent)),
        match status_symbol {
            "" => None,
            symbol => Some(Span::from(format!("{symbol} ")).fg(status_color)),
        },
        Some(Span::from(name.to_string()).fg(color).bold()),
        title.map(|title| Span::from(format!(": {title}")).fg(Color::Gray)),
        id.map(|id| Span::from(format!(" [{id}]")).fg(Color::Gray)),
        label.map(|label| Span::from(format!(" ({label})")).fg(status_color)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();

    let line = Line::from(spans);
    if selected {
        line.bg(Color::Black)
    } else {
        line
    }
}

pub fn build_worker_tree_pane<'a>(text: Text<'a>, area: Rect) -> impl Widget {
    let inner_pane = area.inner(Margin::new(1, 0));
    let content_height = text.lines.len() as u16;
    let v_scroll = content_height.saturating_sub(inner_pane.height);

    Paragraph::new(text)
        .scroll((v_scroll, 0))
        .block(crate::ui::pane_block("Work tree", false))
}
