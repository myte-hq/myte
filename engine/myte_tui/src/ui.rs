use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders};

use crate::state::{AppState, Popup};
use crate::ui::status::StatusLine;

mod command_log;
mod status;
mod work_tree;

pub mod checkpoints;
pub mod console_log;
pub mod markdown;
pub mod save_as;
pub mod session_picker;
pub mod wrap;

/// Stylish middle dot separator for one-line listings.
pub const MID_DOT: &str = " · ";

/// Calculated layout areas for the interface.
struct UiLayout {
    /// Top bar
    pub top_bar: Rect,
    /// Pane area
    pub pane: Rect,
    /// Console log area
    pub console: Option<Rect>,
    /// Bottom bar
    pub bottom_bar: Rect,
}

impl UiLayout {
    pub fn new(area: Rect, show_console: bool) -> Self {
        let [top_bar, main_area, bottom_bar] = Layout::new(
            Direction::Vertical,
            [
                Constraint::Length(3),
                Constraint::Fill(1),
                Constraint::Length(1),
            ],
        )
        .areas(area);

        if !show_console {
            Self {
                top_bar,
                pane: main_area,
                console: None,
                bottom_bar,
            }
        } else {
            let [pane, console] = Layout::new(
                if main_area.width > 100 {
                    Direction::Horizontal
                } else {
                    Direction::Vertical
                },
                [Constraint::Fill(1), Constraint::Fill(1)],
            )
            .areas(main_area);

            Self {
                top_bar,
                pane,
                console: Some(console),
                bottom_bar,
            }
        }
    }
}

/// Render the entire interface onto `frame` using `state`.
pub fn render(frame: &mut Frame, state: &mut AppState) {
    let area = frame.area();

    let layout = UiLayout::new(area, state.data.show_console);
    frame.render_widget(StatusLine::new(&state.data), layout.top_bar);
    state.pane.render(
        frame,
        layout.pane,
        &state.data,
        state.popup.is_none() && !state.data.show_console,
    );

    if let Some(console_area) = layout.console {
        state.console.render(frame, console_area);
    }

    // Popup as overlay
    if let Some(popup) = &state.popup {
        match popup {
            Popup::SaveAs(p) => p.render(frame),
        }
    }
}
