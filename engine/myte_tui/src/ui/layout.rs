use ratatui::layout::{Constraint, Direction, Layout, Rect};

use crate::pane::PaneState;

/// Calculated layout areas for the interface.
pub struct UiLayout {
    /// Top bar: full width, fixed height
    pub top_bar: Rect,
    /// Evenly divided panes side by side
    pub panes: Vec<Rect>,
}

impl UiLayout {
    pub fn new(area: Rect, panes: &PaneState) -> Self {
        let [status_area, main_area] = *Layout::new(
            Direction::Vertical,
            [Constraint::Length(3), Constraint::Fill(1)],
        )
        .split(area) else {
            unreachable!()
        };

        const MIN_PANE_WIDTH: u16 = 50;
        let shown_panes =
            (area.width / MIN_PANE_WIDTH).clamp(1, panes.count().max(1) as u16) as usize;

        let pane_areas = Layout::new(
            Direction::Horizontal,
            std::iter::repeat_n(Constraint::Fill(1), shown_panes),
        )
        .split(main_area);

        Self {
            top_bar: status_area,
            panes: pane_areas.iter().copied().collect(),
        }
    }
}
