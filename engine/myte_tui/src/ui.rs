use std::time::{Duration, Instant};

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders};
use tui_spinner::CircleSpinner;

use crate::pane::Pane;
use crate::state::{AppState, Popup};
use crate::ui::chat_history::{build_chat_history_pane, render_transcript};
use crate::ui::command_log::{build_command_log_pane, render_command_log};
use crate::ui::input_field::{build_input_field, render_input_lines};
use crate::ui::layout::UiLayout;
use crate::ui::status::build_status_line;
use crate::ui::work_tree::{build_worker_tree_pane, render_worker_tree};

mod chat_history;
mod command_log;
mod input_field;
mod layout;
mod markdown;
mod status;
mod work_tree;
mod wrap;

pub mod save_as;
pub mod session_picker;

/// Render the entire interface onto `frame` using `state`.
pub fn render(frame: &mut Frame, state: &mut AppState) {
    let area = frame.area();

    let layout = UiLayout::new(area, &state.panes);

    frame.render_widget(
        build_status_line(&state.session, &state.streaming),
        layout.top_bar,
    );

    for (pane, pane_state, area) in state
        .panes
        .iter_mut()
        .zip(layout.panes)
        .map(|((k, v), a)| (k, v, a))
    {
        match pane {
            Pane::Chat => {
                let input_lines = render_input_lines(&pane_state.input.text, area.width as usize);

                let [chat_area, input_area] = *Layout::new(
                    Direction::Vertical,
                    [
                        Constraint::Fill(1),
                        Constraint::Length(input_lines.len() as u16 + 2),
                    ],
                )
                .split(area) else {
                    unreachable!()
                };

                // Trimming
                let chat_area = chat_area.inner(Margin::new(1, 0));

                update_cursor_pos(frame, input_area, &input_lines);

                let input_border_color = if state.streaming.is_streaming() {
                    Color::Gray
                } else {
                    Color::Blue
                };
                frame.render_widget(
                    build_input_field(input_lines, input_border_color),
                    input_area,
                );

                let stable_msgs = state
                    .session
                    .active_chat_history(state.selected_worker.as_ref());

                let streaming_msgs = state
                    .streaming
                    .messages
                    .get(&state.selected_worker)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);

                let messages = stable_msgs.iter().chain(streaming_msgs.iter());

                let transcript =
                    render_transcript(messages, state.show_reasoning, chat_area.width.into());

                pane_state
                    .scroll
                    .readjust(chat_area.height, transcript.len() as u16);

                frame.render_widget(build_chat_history_pane(transcript, pane_state), chat_area);
            }
            Pane::Checkpoints => todo!(),
            Pane::Campaign => todo!(),
            Pane::Agents => todo!(),
            Pane::Log => todo!(),
        }
    }

    // Popup as overlay
    if let Some(popup) = &state.popup {
        match popup {
            Popup::SessionPicker(p) => p.render(frame),
            Popup::SaveAs(p) => p.render(frame),
        }
    }

    // Spinner as overlay
    if state.streaming.is_streaming() {
        const SPINNER_FRAME: Duration = Duration::from_millis(100);

        let tick = state.streaming.started_at.elapsed().as_millis() as u64
            / SPINNER_FRAME.as_millis() as u64;

        let spinner = CircleSpinner::new(tick)
            .radius(3)
            .arc_color(Color::Green)
            .dim_color(Color::DarkGray);
        frame.render_widget(
            spinner,
            Rect {
                x: area.width - 4,
                y: 3,
                width: 4,
                height: 4,
            },
        );
    }
}

fn sidebar_block<'a, T>(title: T) -> Block<'a>
where
    T: Into<Line<'a>>,
{
    Block::new()
        .title(title)
        .borders(Borders::LEFT | Borders::TOP)
        .border_style(Style::default().fg(Color::Gray))
}

fn update_cursor_pos(frame: &mut Frame, input_area: Rect, input_lines: &[Line<'_>]) {
    let last_line_width = input_lines.last().map(|l| l.width()).unwrap_or(0);
    let cursor_y = input_area.y + input_area.height.saturating_sub(2);
    // The input block borders top and bottom only, so the cursor column
    // needs the pane offset, no border offset.
    frame.set_cursor_position((input_area.x + last_line_width as u16, cursor_y));
}
