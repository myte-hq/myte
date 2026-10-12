use ratatui::prelude::*;

use crate::state::{AppState, Popup};
use crate::ui::hint::HintLine;
use crate::ui::status::StatusLine;

mod hint;
mod status;

pub mod markdown;
pub mod wrap;

/// Stylish middle dot separator for one-line listings.
pub const MID_DOT: &str = " · ";

/// Calculated layout areas for the interface.
struct UiLayout {
    /// Top bar
    pub top_bar: Rect,
    /// Main area
    pub main_area: Rect,
    /// Bottom bar
    pub bottom_bar: Rect,
}

impl UiLayout {
    pub fn new(area: Rect) -> Self {
        let [top_bar, main_area, bottom_bar] = Layout::new(
            Direction::Vertical,
            [
                Constraint::Length(3),
                Constraint::Fill(1),
                Constraint::Length(1),
            ],
        )
        .areas(area);

        Self {
            top_bar,
            main_area,
            bottom_bar,
        }
    }
}

/// Render the entire interface onto `frame` using `state`.
pub fn render(frame: &mut Frame, state: &mut AppState) {
    let area = frame.area();

    let layout = UiLayout::new(area);
    frame.render_widget(StatusLine::new(&state.data), layout.top_bar);

    if state.data.show_console {
        state.console.render(frame, layout.main_area);
    } else {
        state.pane.render(
            frame,
            layout.main_area,
            &state.data,
            state.popup.is_none() && !state.data.show_console,
        );
    }

    frame.render_widget(
        HintLine::new(state),
        layout.bottom_bar.inner(Margin::new(1, 0)),
    );

    // Popup as overlay
    if let Some(popup) = &mut state.popup {
        match popup {
            Popup::SaveAs(p) => p.render(frame),
            Popup::NewCheckpoint(p) => p.render(frame),
            Popup::Help(p) => p.render(frame),
            Popup::Config(p) => p.render(frame),
        }
    }
}
