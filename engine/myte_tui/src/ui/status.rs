use std::time::Duration;

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};
use tui_spinner::FluxSpinner;

use crate::state::loaded::LoadedSession;
use crate::ui::MID_DOT;

pub struct StatusLine<'a> {
    left: Line<'a>,
    right: Line<'a>,
    spinner: Spinner,
}

enum Spinner {
    Off,
    On { tick: u64 },
}

impl<'a> StatusLine<'a> {
    pub fn for_session(loaded: &'a LoadedSession) -> Self {
        let mut left = Vec::new();

        let campaign = loaded.session.active_campaign();
        let title = campaign.title.to_string();

        if let Some(key) = &loaded.key {
            left.push(Span::from(key).fg(Color::Cyan).italic());
        }
        if !title.is_empty() {
            left.push(Span::from(title).fg(Color::Blue).bold());
        }

        let mut right = Vec::new();

        if let Some(status_msg) = loaded.streaming.status_for(None).displayed_message() {
            right.push(status_msg);
        }

        let worker_count = loaded
            .streaming
            .worker_status
            .values()
            .filter(|w| w.status.is_running())
            .count();

        if worker_count > 0 {
            right.push(
                Span::from(format!(
                    "{} {} running.",
                    worker_count,
                    if worker_count == 1 {
                        "worker"
                    } else {
                        "workers"
                    }
                ))
                .fg(Color::Gray),
            );
        }

        let spinner = if loaded.streaming.is_streaming() {
            const SPINNER_FRAME: Duration = Duration::from_millis(100);

            let tick = loaded.streaming.started_at.elapsed().as_millis() as u64
                / SPINNER_FRAME.as_millis() as u64;

            Spinner::On { tick }
        } else {
            Spinner::Off
        };

        StatusLine {
            left: Line::from(itertools::intersperse(left, Span::from(MID_DOT)).collect::<Vec<_>>()),
            right: Line::from(
                itertools::intersperse(right, Span::from(MID_DOT)).collect::<Vec<_>>(),
            ),
            spinner,
        }
    }
}

impl Widget for StatusLine<'_> {
    fn render(self, area: Rect, buf: &mut Buffer)
    where
        Self: Sized,
    {
        let block = Block::new()
            .borders(Borders::TOP | Borders::BOTTOM)
            .border_style(Style::default().fg(Color::Gray));

        let inner = block.inner(area);
        block.render(area, buf);

        let [status, spinner] = *Layout::new(
            Direction::Horizontal,
            [Constraint::Fill(1), Constraint::Length(3)],
        )
        .split(inner) else {
            unreachable!()
        };

        let (left_w, right_w) = resolve_areas(status.width, self.right.width() as u16);

        self.left.render(
            Rect {
                x: status.x,
                y: status.y,
                width: left_w,
                height: 1,
            },
            buf,
        );

        if right_w > 0 {
            self.right.render(
                Rect {
                    x: status.x + status.width - right_w,
                    y: status.y,
                    width: right_w,
                    height: 1,
                },
                buf,
            )
        }

        let spinner = spinner.inner(Margin::new(1, 0));
        match self.spinner {
            Spinner::On { tick } => {
                FluxSpinner::new(tick)
                    .color(Color::Green)
                    .render(spinner, buf);
            }
            Spinner::Off => {
                Paragraph::new("⣿").dark_gray().render(spinner, buf);
            }
        }
    }
}

fn resolve_areas(status_w: u16, right_w: u16) -> (u16, u16) {
    match status_w.checked_sub(right_w + 1) {
        Some(left_budget) => (left_budget, right_w),
        None => (0, status_w),
    }
}
