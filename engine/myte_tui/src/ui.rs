use ratatui::layout::Margin;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders};

use crate::state::{AppState, Popup};
use crate::ui::chat_history::build_chat_history_pane;
use crate::ui::command_log::{build_command_log_pane, render_command_log};
use crate::ui::input_field::{build_input_field, render_input_lines};
use crate::ui::layout::PaneLayout;
use crate::ui::status::{build_status_pane, render_status_lines};
use crate::ui::work_tree::{build_worker_tree_pane, render_worker_tree};

mod chat_history;
mod command_log;
mod input_field;
mod layout;
mod status;
mod work_tree;
mod wrap;

pub mod save_as;
pub mod session_picker;

pub fn render(frame: &mut Frame, state: &mut AppState) {
    let area = frame.area();

    // Wrap to the main column's width, not the full frame width.
    // In landscape the sidebar takes a third of the frame, and a wider
    // wrap width makes lines overflow into it and get clipped.
    let line_width = PaneLayout::main_width(area).saturating_sub(2) as usize;

    // Build the pane layout - affected by status + input line count, so they are rendered first.
    let input_lines = render_input_lines(&state.user_input.text, line_width);
    let status_lines = render_status_lines(state.session.active_campaign());
    let layout = PaneLayout::new(frame.area(), input_lines.len(), status_lines.lines.len());

    // Side effect: using this layout, set the cursor position
    update_cursor_pos(frame, &layout, &input_lines);

    // Status head
    frame.render_widget(build_status_pane(status_lines), layout.status_head);

    // Worker tree
    frame.render_widget(
        build_worker_tree_pane(render_worker_tree(state), layout.worker_tree),
        layout.worker_tree,
    );

    // Command log
    frame.render_widget(
        build_command_log_pane(
            render_command_log(&state.session.active_turn().command_log, &state.worker_list),
            layout.command_log,
        ),
        layout.command_log,
    );

    // Input field
    let input_border_color = if state.streaming.is_streaming() {
        Color::Gray
    } else {
        Color::Blue
    };
    frame.render_widget(
        build_input_field(input_lines, input_border_color),
        layout.input_field,
    );

    // Chat history
    frame.render_widget(
        build_chat_history_pane(state, &layout),
        layout.chat_history.inner(Margin::new(1, 0)),
    );

    // Popup as overlay
    if let Some(popup) = &state.popup {
        match popup {
            Popup::SessionPicker(p) => p.render(frame),
            Popup::SaveAs(p) => p.render(frame),
        }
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

fn update_cursor_pos(frame: &mut Frame, layout: &PaneLayout, input_lines: &[Line<'_>]) {
    let last_line_width = input_lines.last().map(|l| l.width()).unwrap_or(0);
    let cursor_y = layout.input_field.y + layout.input_field.height.saturating_sub(2);
    frame.set_cursor_position((last_line_width as u16, cursor_y));
}
