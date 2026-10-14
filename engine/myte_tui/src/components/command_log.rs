use indexmap::IndexMap;
use myte_core::icons;
use myte_dm::round::CommandRecord;
use myte_dm::tools::WorkerId;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget};

use crate::session::transcript::WorkerRun;
use crate::ui::wrap::wrap_and_tint;

pub fn render_command_log<'a>(
    log: &'a [CommandRecord],
    worker_list: &'a IndexMap<WorkerId, WorkerRun>,
) -> Text<'a> {
    let mut lines = Vec::new();
    for entry in log {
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
                Some(
                    Span::from(format!("{}  {}", icons::start(), name))
                        .fg(color)
                        .bold(),
                ),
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
            Color::Gray
        } else {
            Color::Red
        };

        for msg_line in entry.message.lines() {
            lines.push(Line::from(msg_line).fg(color));
        }
    }
    Text::from(lines)
}

pub fn build_command_log_pane<'a>(text: Text<'a>, area: Rect, _focused: bool) -> impl Widget {
    let lines = wrap_and_tint(text, area.width as usize, Style::default());
    let log_scroll = (lines.len() as u16).saturating_sub(area.height);
    Paragraph::new(lines).scroll((log_scroll, 0))
}
