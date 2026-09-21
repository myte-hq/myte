use ratatui::layout::{Constraint, Direction, Layout, Rect};

pub struct PaneLayout {
    // Main column
    pub status_head: Rect,
    pub chat_history: Rect,
    pub input_field: Rect,

    // Side column
    pub worker_tree: Rect,
    pub command_log: Rect,
}

#[derive(Clone, Copy)]
enum LayoutMode {
    Portrait,
    Landscape,
}

/// Single source of truth for the column split. Depends only on `area`,
/// so it is safe to call before input/status line counts are known.
/// Returns the layout mode and `[main_area, side_area]`.
fn split_columns(area: Rect) -> (LayoutMode, [Rect; 2]) {
    let layout_mode = if area.width > 80 {
        LayoutMode::Landscape
    } else {
        LayoutMode::Portrait
    };

    let layout = match layout_mode {
        LayoutMode::Portrait => Layout::new(
            Direction::Vertical,
            [Constraint::Fill(3), Constraint::Fill(1)],
        ),
        LayoutMode::Landscape => Layout::new(
            Direction::Horizontal,
            [Constraint::Fill(2), Constraint::Fill(1)],
        ),
    }
    .split(area);

    let [main_area, side_area] = *layout else {
        unreachable!()
    };

    (layout_mode, [main_area, side_area])
}

impl PaneLayout {
    /// Width of the main column. Text wrapping for panes in the main column
    /// must use this width, not the full frame width - in landscape the
    /// sidebar takes a third of the frame.
    pub fn main_width(area: Rect) -> u16 {
        split_columns(area).1[0].width
    }

    pub fn new(area: Rect, input_line_count: usize, status_line_count: usize) -> Self {
        let (layout_mode, [main_area, side_area]) = split_columns(area);

        let main_pane = Layout::new(
            Direction::Vertical,
            vec![
                Constraint::Max(2 + status_line_count as u16),
                Constraint::Fill(1),
                Constraint::Max(2 + input_line_count as u16),
            ],
        )
        .split(main_area);

        let [status_head, chat_history, input_field] = *main_pane else {
            unreachable!()
        };

        let side_panes = Layout::new(
            match layout_mode {
                LayoutMode::Portrait => Direction::Horizontal,
                LayoutMode::Landscape => Direction::Vertical,
            },
            vec![Constraint::Fill(1), Constraint::Fill(1)],
        )
        .split(side_area);

        let [worker_tree, command_log] = *side_panes else {
            unreachable!()
        };

        Self {
            chat_history,
            input_field,
            worker_tree,
            command_log,
            status_head,
        }
    }
}
