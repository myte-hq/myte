use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders};

use crate::session::Session;
use crate::state::streaming::StreamingState;

pub struct StatusLine<'a> {
    left: Line<'a>,
    right: Line<'a>,
}

impl<'a> StatusLine<'a> {
    pub fn new(left: Line<'a>, right: Line<'a>) -> Self {
        Self { left, right }
    }

    pub fn for_session(session: &'a Session, streaming: &'a StreamingState) -> Self {
        let mut left = Vec::new();

        let campaign = session.active_campaign();
        let title = campaign.title.to_string();

        left.push(Span::from(&streaming.session_key).fg(Color::Cyan).italic());
        if !title.is_empty() {
            left.push(Span::from(title).fg(Color::Blue).bold());
        }

        let mut right = Vec::new();

        if let Some(status_msg) = streaming.status_for(None).displayed_message() {
            right.push(status_msg);
        }

        let worker_count = streaming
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

        StatusLine {
            left: Line::from(itertools::intersperse(left, Span::from(" · ")).collect::<Vec<_>>()),
            right: Line::from(itertools::intersperse(right, Span::from(" · ")).collect::<Vec<_>>()),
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

        let (left_w, right_w) = resolve_areas(inner.width, self.right.width() as u16);

        self.left.render(
            Rect {
                x: inner.x,
                y: inner.y,
                width: left_w,
                height: 1,
            },
            buf,
        );

        if right_w > 0 {
            self.right.render(
                Rect {
                    x: inner.x + inner.width - right_w,
                    y: inner.y,
                    width: right_w,
                    height: 1,
                },
                buf,
            )
        }
    }
}

fn resolve_areas(inner_w: u16, right_w: u16) -> (u16, u16) {
    match inner_w.checked_sub(right_w + 1) {
        Some(left_budget) => (left_budget, right_w),
        None => (0, inner_w),
    }
}
