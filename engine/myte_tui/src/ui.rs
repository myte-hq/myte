use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders};

use crate::pane::Pane;
use crate::state::{AppState, Popup};
use crate::ui::layout::UiLayout;
use crate::ui::status::StatusLine;

mod command_log;
mod console_log;
mod layout;
mod markdown;
mod status;
mod work_tree;
mod wrap;

pub mod chat;
pub mod checkpoints;
pub mod save_as;
pub mod session_picker;

/// Stylish middle dot separator for one-line listings.
pub const MID_DOT: &str = " · ";

/// Render the entire interface onto `frame` using `state`.
pub fn render(frame: &mut Frame, state: &mut AppState) {
    let area = frame.area();

    let layout = UiLayout::new(area, &state.pane);

    frame.render_widget(StatusLine::for_session(&state.loaded), layout.top_bar);

    let focused_pane = state.pane.focused_pane().clone();
    for (pane, pane_state, area) in state
        .pane
        .iter_mut()
        .zip(layout.panes)
        .map(|((k, v), a)| (k, v, a))
    {
        let focused = pane == &focused_pane;
        match &pane {
            Pane::SessionSelect => {
                session_picker::render(frame, area, &state.session_dir, &pane_state.input, focused)
            }
            Pane::ConsoleLog => {
                console_log::render(frame, pane_state, focused, area, &state.log_lines)
            }
            Pane::Chat => chat::render(
                frame,
                pane_state,
                focused,
                area,
                &state.loaded.session,
                &state.loaded.streaming,
                &None,
                state.show_reasoning,
            ),
            Pane::SessionHub => {
                checkpoints::render(frame, pane_state, focused, area, &state.loaded.session);
            }
            Pane::Campaign => {}
            Pane::Timeline => {}
            Pane::Worker(worker_id) => chat::render(
                frame,
                pane_state,
                focused,
                area,
                &state.loaded.session,
                &state.loaded.streaming,
                &Some(worker_id.clone()),
                state.show_reasoning,
            ),
        }
    }

    // Popup as overlay
    if let Some(popup) = &state.popup {
        match popup {
            Popup::SaveAs(p) => p.render(frame),
        }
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
