use myte_core::icons;
use std::time::Duration;

use myte_core::Campaign;
use myte_dm::session::GameMode;
use myte_dm::table::{Slot, next_slot};
use myte_dm::usage::TokenUsage;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};
use tui_spinner::FluxSpinner;

use crate::session::{CheckpointId, RoundStats};
use crate::state::AppData;
use crate::ui::MID_DOT;

pub struct StatusLine<'a> {
    left: Line<'a>,
    right: Line<'a>,
    spinner: Spinner,
    /// The failure of the viewed checkpoint, shown on the bottom border.
    failure: Option<&'a str>,
}

enum Spinner {
    Off,
    On { tick: u64 },
}

impl<'a> StatusLine<'a> {
    /// The campaign, the mode and the usage of the `viewed` checkpoint. The spinner, the
    /// status and the workers belong to the round in flight, wherever it runs.
    pub fn new(data: &'a AppData, viewed: &CheckpointId) -> Self {
        let mut left = Vec::new();

        let (cursor, active) = data.session.active_checkpoint();
        let checkpoint = data.session.tree.get(viewed).unwrap_or(active);
        let live = data.streaming.is_streaming() && viewed == cursor;
        let campaign = checkpoint.active_campaign();
        let title = campaign
            .title()
            .map(|title| title.blue().bold())
            .unwrap_or("<Untitled Campaign>".gray().italic());

        if let Some(key) = &data.session_key {
            left.push(Span::from(key).fg(Color::Cyan).italic());
        }
        left.push(title);
        match &campaign.clock {
            Some(clock) => {
                if let Some(era) = clock.era() {
                    left.push(Span::from(era).fg(Color::Magenta).italic());
                }
                left.push(Span::from(clock.compact()).fg(Color::Gray));
            }
            None => left.push("time unset".dark_gray().italic()),
        }
        left.push(match checkpoint.mode {
            GameMode::Edit => "edit".yellow(),
            GameMode::Play => "play".green(),
            GameMode::Debug => "debug".red(),
        });
        let table = data.session.table_view_at(viewed);
        if let Some((table, slot)) = table.as_ref().and_then(|t| Some((t, t.active.as_ref()?))) {
            let next = next_slot(table, campaign);
            left.push(Span::from(format!(
                "{} · next: {}",
                slot_name(slot, campaign),
                slot_name(&next, campaign)
            )));
        }

        let mut right = Vec::new();

        if myte_core::UNSTABLE {
            let version = myte_core::campaign::VERSION;
            right.push(format!("unstable format v{version}").yellow().bold());
        }

        let worker_count = data.streaming.running_workers();

        if worker_count > 0 {
            right.push(
                Span::from(format!(
                    "{} {} running",
                    worker_count,
                    if worker_count == 1 {
                        "worker"
                    } else {
                        "workers"
                    }
                ))
                .fg(Color::Yellow)
                .italic(),
            );
        } else if let Some(status_msg) = data.streaming.status_for(None).displayed_message() {
            right.push(status_msg);
        }

        // Live tick while streaming here, last committed round otherwise.
        let usage = if live {
            data.streaming.round_usage()
        } else {
            checkpoint
                .last_stats()
                .map(RoundStats::total)
                .unwrap_or_default()
        };
        if usage.has_values() {
            right.push(
                Span::from(format!("{} in", compact_tokens(usage.input_tokens))).fg(Color::Gray),
            );
            right.push(
                Span::from(format!("{} out", compact_tokens(usage.output_tokens))).fg(Color::Gray),
            );
            if let Some(cache) = cache_percent(&usage) {
                right.push(Span::from(cache).fg(Color::Gray));
            }
        }

        if data.auth_error.is_some() {
            right.push(Span::from("sign-in failed, Ctrl+V").fg(Color::Red));
        }

        right.push(Span::from(data.provider.label()).fg(Color::DarkGray));

        let spinner = if data.streaming.is_streaming() {
            const SPINNER_FRAME: Duration = Duration::from_millis(100);

            let tick = data.streaming.started_at.elapsed().as_millis() as u64
                / SPINNER_FRAME.as_millis() as u64;

            Spinner::On { tick }
        } else {
            Spinner::Off
        };

        Self {
            left: Line::from(itertools::intersperse(left, Span::from(MID_DOT)).collect::<Vec<_>>()),
            right: Line::from(
                itertools::intersperse(right, Span::from(MID_DOT)).collect::<Vec<_>>(),
            ),
            spinner,
            failure: checkpoint.failure(),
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
        if let Some(failure) = self.failure {
            render_on_bottom_border(failure_line(failure), area, buf);
        }

        let [status, spinner] = Layout::new(
            Direction::Horizontal,
            [Constraint::Fill(1), Constraint::Length(3)],
        )
        .areas(inner);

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

/// The failure as one line: a mark and the message, with line breaks folded into spaces.
fn failure_line(failure: &str) -> Line<'_> {
    let message = failure.split_whitespace().collect::<Vec<_>>().join(" ");
    Line::from(vec![
        Span::from(format!(" {} ", icons::failure()))
            .fg(Color::Red)
            .bold(),
        Span::from(message).fg(Color::Red),
        Span::from(" "),
    ])
}

/// Render a line centered on the bottom border of `area`. The line covers only
/// border cells: it keeps two cells of border on each side, and a long line is cut.
fn render_on_bottom_border(line: Line<'_>, area: Rect, buf: &mut Buffer) {
    if area.height < 2 {
        return;
    }
    let width = (line.width() as u16).min(area.width.saturating_sub(4));
    if width == 0 {
        return;
    }
    let row = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + area.height - 1,
        width,
        height: 1,
    };
    line.render(row, buf);
}

fn resolve_areas(status_w: u16, right_w: u16) -> (u16, u16) {
    match status_w.checked_sub(right_w + 1) {
        Some(left_budget) => (left_budget, right_w),
        None => (0, status_w),
    }
}

/// Compact token count: `12.4k`, `1.5M`.
fn compact_tokens(tokens: u64) -> String {
    let (div, unit) = match tokens {
        0..=999 => return tokens.to_string(),
        1_000..=999_999 => (1_000, "k"),
        _ => (1_000_000, "M"),
    };
    let value = format!("{:.1}", tokens as f64 / div as f64);
    let value = value.strip_suffix(".0").unwrap_or(&value);
    format!("{value}{unit}")
}

/// Share of input tokens served from the provider cache, as a percent string.
/// Input counts every prompt token, cache reads included.
fn cache_percent(usage: &TokenUsage) -> Option<String> {
    let cached = usage.cached_input_tokens;
    if cached == 0 {
        return None;
    }
    let input = usage.input_tokens;
    if input == 0 {
        return None;
    }
    let percent = cached * 100 / input;
    Some(if percent == 0 {
        "<1% cache".to_string()
    } else {
        format!("{percent}% cache")
    })
}

/// The short name of a slot: the character name, or "World".
fn slot_name(slot: &Slot, campaign: &Campaign) -> String {
    match slot.character() {
        Some(character) => campaign.character_name(character),
        None => "World".to_string(),
    }
}
