use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders};

use crate::state::{AppState, Popup};
use crate::ui::layout::UiLayout;
use crate::ui::status::StatusLine;

mod command_log;
mod console_log;
mod layout;
mod status;
mod work_tree;

pub mod checkpoints;
pub mod markdown;
pub mod save_as;
pub mod session_picker;
pub mod wrap;

/// Stylish middle dot separator for one-line listings.
pub const MID_DOT: &str = " · ";

/// Render the entire interface onto `frame` using `state`.
pub fn render(frame: &mut Frame, state: &mut AppState) {
    let area = frame.area();

    let layout = UiLayout::new(area);
    frame.render_widget(StatusLine::new(&state.data), layout.top_bar);
    state
        .pane
        .render(frame, layout.pane, &state.data, state.popup.is_none());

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

pub fn update_cursor_pos(frame: &mut Frame, input_area: Rect, input_lines: &[Line<'_>]) {
    let last_line_width = input_lines.last().map(|l| l.width()).unwrap_or(0);
    let cursor_y = input_area.y + input_area.height.saturating_sub(2);
    // The input block borders top and bottom only, so the cursor column
    // needs the pane offset, no border offset.
    frame.set_cursor_position((input_area.x + last_line_width as u16, cursor_y));
}
