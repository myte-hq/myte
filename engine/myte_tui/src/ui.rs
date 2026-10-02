use std::time::Duration;

use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders};
use tui_spinner::CircleSpinner;

use crate::pane::Pane;
use crate::state::{AppState, Popup};
use crate::ui::layout::UiLayout;
use crate::ui::status::StatusLine;

mod chat;
mod command_log;
mod console_log;
pub mod hub;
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

    if let Some((session, streaming)) = &state.session {
        frame.render_widget(StatusLine::for_session(session, streaming), layout.top_bar);
    } else {
        frame.render_widget(
            StatusLine::new(
                Line::from("MYTE ENGINE").green().bold(),
                Line::from("by mytesmedjen").blue().italic(),
            ),
            layout.top_bar,
        );
    }

    let live = state.session.as_ref();
    let focused_pane = state.panes.focused_pane().clone();
    for (pane, pane_state, area) in state
        .panes
        .iter_mut()
        .zip(layout.panes)
        .map(|((k, v), a)| (k, v, a))
    {
        let focused = pane == &focused_pane;
        match &pane {
            Pane::SessionPicker => {
                session_picker::render(frame, area, &state.session_dir, &pane_state.input, focused)
            }
            Pane::ConsoleLog => {
                console_log::render(frame, pane_state, focused, area, &state.log_lines)
            }
            Pane::Chat => {
                if let Some((session, streaming)) = live {
                    chat::render(
                        frame,
                        pane_state,
                        focused,
                        area,
                        session,
                        streaming,
                        &None,
                        state.show_reasoning,
                    )
                }
            }
            Pane::Hub => {
                if let Some((session, _)) = live {
                    hub::render(frame, pane_state, focused, area, session);
                }
            }
            Pane::Campaign => todo!(),
            Pane::Worker(worker_id) => {
                if let Some((session, streaming)) = live {
                    chat::render(
                        frame,
                        pane_state,
                        focused,
                        area,
                        session,
                        streaming,
                        &Some(worker_id.clone()),
                        state.show_reasoning,
                    )
                }
            }
        }
    }

    // Popup as overlay
    if let Some(popup) = &state.popup {
        match popup {
            Popup::SaveAs(p) => p.render(frame),
        }
    }

    // Spinner as overlay
    if let Some((_, streaming)) = &state.session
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

fn pane_block<'a, T>(title: T, focused: bool) -> Block<'a>
where
    T: Into<Line<'a>>,
{
    Block::new()
        .title(title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(if focused { Color::Blue } else { Color::Gray }))
}

fn update_cursor_pos(frame: &mut Frame, input_area: Rect, input_lines: &[Line<'_>]) {
    let last_line_width = input_lines.last().map(|l| l.width()).unwrap_or(0);
    let cursor_y = input_area.y + input_area.height.saturating_sub(2);
    // The input block borders top and bottom only, so the cursor column
    // needs the pane offset, no border offset.
    frame.set_cursor_position((input_area.x + last_line_width as u16, cursor_y));
}
