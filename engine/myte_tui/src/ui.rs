use std::time::Duration;

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};
use tui_spinner::CircleSpinner;

use crate::pane::Pane;
use crate::state::{self, AppState, Popup};
use crate::ui::layout::UiLayout;
use crate::ui::status::StatusLine;

mod chat;
pub mod checkpoints;
mod command_log;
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

    if let Some((session, streaming)) = state::active_session(&state.panes, &state.sessions) {
        frame.render_widget(StatusLine::for_session(session, streaming), layout.top_bar);
    } else {
        match state.panes.focused_pane() {
            Pane::Sessions => frame.render_widget(
                StatusLine::new(Line::from("MYTE").green(), Line::from("ENGINE").blue()),
                layout.top_bar,
            ),
            Pane::ConsoleLog => frame.render_widget(
                StatusLine::new(Line::from("Console log").green(), Line::default()),
                layout.top_bar,
            ),
            _ => {}
        }
    }

    for (pane, pane_state, area) in state
        .panes
        .iter_mut()
        .zip(layout.panes)
        .map(|((k, v), a)| (k, v, a))
    {
        match &pane {
            Pane::Sessions => {
                session_picker::render(frame, area, &state.session_dir, &pane_state.input)
            }
            Pane::Chat(sid, cid) => {
                if let Some((session, streaming)) = state.sessions.get(sid) {
                    chat::render(
                        frame,
                        pane_state,
                        area,
                        session,
                        streaming,
                        &None,
                        state.show_reasoning,
                    )
                }
            }
            Pane::Checkpoints(sid) => {
                if let Some((session, _)) = state.sessions.get(sid) {
                    checkpoints::render(frame, pane_state, area, session);
                }
            }
            Pane::ConsoleLog => {
                frame.render_widget(Paragraph::new("Log"), area);
            }
            Pane::Hub(sid, cid) => todo!(),
            Pane::Campaign(sid, cid) => todo!(),
            Pane::CommandLog(sid, cid) => todo!(),
            Pane::Agents(sid, cid) => todo!(),
            Pane::WorkerChat(sid, cid, worker_id) => {
                if let Some((session, streaming)) = state.sessions.get(sid) {
                    chat::render(
                        frame,
                        pane_state,
                        area,
                        session,
                        streaming,
                        &Some(worker_id.clone()),
                        state.show_reasoning,
                    )
                }
            }
            Pane::WorkerCommands(sid, cid, worker_id) => todo!(),
        }
    }

    // Popup as overlay
    if let Some(popup) = &state.popup {
        match popup {
            Popup::SaveAs(p) => p.render(frame),
        }
    }

    // Spinner as overlay
    if let Some((_, streaming)) = state::active_session(&state.panes, &state.sessions)
        && streaming.is_streaming()
    {
        const SPINNER_FRAME: Duration = Duration::from_millis(100);

        let tick =
            streaming.started_at.elapsed().as_millis() as u64 / SPINNER_FRAME.as_millis() as u64;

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
