use ratatui::layout::{Constraint, Direction, Layout, Rect};

use crate::pane::PaneState;

/// Calculated layout areas for the interface.
pub struct UiLayout {
    /// Top bar
    pub top_bar: Rect,
    /// Pane area
    pub pane: Rect,
}

impl UiLayout {
    pub fn new(area: Rect) -> Self {
        let [top_bar, pane] = *Layout::new(
            Direction::Vertical,
            [Constraint::Length(3), Constraint::Fill(1)],
        )
        .split(area) else {
            unreachable!()
        };
        Self { top_bar, pane }
    }
}
