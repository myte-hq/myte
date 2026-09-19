use indexmap::IndexMap;
use myte_dm::prompt::CommandLogEntry;
use myte_dm::tools::WorkerId;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget};

use crate::render::wrap::wrap_and_tint;
use crate::state::WorkerNode;

pub fn render_command_log<'a>(
    log: &'a [CommandLogEntry],
    worker_list: &'a IndexMap<WorkerId, WorkerNode>,
) -> Text<'a> {
    let mut lines = Vec::new();
    for entry in log {
        // lines.push(Line::from(std::iter::repeat_n('-', 32).collect::<String>()).fg(Color::Gray));
        let (name, color) = if let Some(worker_id) = &entry.worker_id {
            (
                worker_list
                    .get(worker_id)
                    .map(|node| node.name.as_str())
                    .unwrap_or("Worker"),
                Color::Cyan,
            )
        } else {
            ("Master", Color::Yellow)
        };

        lines.push(Line::from(
            [
                Some(Span::from(name).fg(color).bold()),
                entry
                    .worker_id
                    .as_ref()
                    .map(|id| Span::from(format!(" [{id}]")).fg(Color::Gray)),
                Some(Span::from(" executed").fg(Color::Gray)),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>(),
        ));

        lines.push(
            Line::from(vec![
                Span::from(entry.icon.as_str()),
                Span::from(" "),
                Span::from(entry.summary.as_str()),
            ])
            .bold(),
        );

        let color = if entry.success {
            Color::default()
        } else {
            Color::Red
        };

        for msg_line in entry.message.lines() {
            lines.push(Line::from(msg_line).fg(color));
        }
        // if let Some(data) = &entry.data {
        //     for line in format_tool_arguments(data).lines() {
        //         lines.push(Line::from(line.to_owned()).fg(Color::Gray));
        //     }
        // }
    }
    Text::from(lines)
}

pub fn build_command_log_pane<'a>(text: Text<'a>, area: Rect) -> impl Widget {
    let block = crate::render::sidebar_block("Command log");

    // Derive the inner rect from the block itself: its TOP border eats one
    // row from the text area, so scroll math based on the raw `area` height
    // lands one short of the tail and hides the newest line.
    let inner = block.inner(area);

    // Wrap before the scroll math: the wrapped line count is the true text
    // height. A plain Paragraph clips lines at the widget edge instead.
    let lines = wrap_and_tint(text, inner.width as usize, Style::default());

    // Pin the scroll offset to the tail of the log.
    let log_scroll = (lines.len() as u16).saturating_sub(inner.height);

    Paragraph::new(lines)
        .scroll((log_scroll, 0))
        .block(block)
}
