use myte_core::icons;
use ratatui::prelude::*;

use crate::state::{AppState, Popup};
use crate::ui::hint::HintLine;
use crate::ui::status::StatusLine;

mod hint;
mod status;

pub mod find;
pub mod json;
pub mod markdown;
pub mod wrap;

/// The widest a line of prose gets, in columns.
pub const PROSE_WIDTH: usize = 80;

/// The widest a reading column gets, in columns. Frames, tables and code blocks take all of it.
pub const COLUMN_WIDTH: usize = 120;

/// A column of `area`, at most `max` columns wide, centered with even margins.
pub fn column(area: Rect, max: usize) -> Rect {
    let width = area.width.min(u16::try_from(max).unwrap_or(u16::MAX));
    Rect {
        x: area.x + (area.width - width) / 2,
        width,
        ..area
    }
}

/// Stylish middle dot separator for one-line listings.
pub const MID_DOT: &str = " · ";

/// The color of what takes input: focused panes, popups and inputs.
pub const INTERACTIVE: Color = Color::Green;

/// The default style of a selected line: reversed colors on [`INTERACTIVE`].
pub const SELECTED: Style = Style::new().fg(Color::Black).bg(INTERACTIVE);

/// The background of a selected row in a list of styled rows.
pub const SELECTED_BG: Color = Color::Indexed(237);

/// Arrow key glyphs for key hints.
pub const UP: &str = icons::key_up();
pub const DOWN: &str = icons::key_down();
pub const UP_DOWN: &str = icons::keys_up_down();
pub const LEFT_RIGHT: &str = icons::keys_left_right();
pub const ARROWS: &str = icons::keys_arrows();

/// The first line of `text`, cut to `width` display columns with an ellipsis,
/// then padded with spaces to exactly `width` columns.
///
/// Measures each grapheme as the buffer does, so that an emoji with a variation
/// selector, such as "✏️", counts as two columns.
pub fn fit(text: &str, width: usize) -> String {
    use ratatui::buffer::CellWidth;

    let line = Span::raw(text.lines().next().unwrap_or(""));
    let graphemes = line
        .styled_graphemes(Style::default())
        .map(|g| (g.symbol, usize::from(g.symbol.cell_width())))
        .collect::<Vec<_>>();
    let mut out = String::new();
    let mut used = 0;
    let total: usize = graphemes.iter().map(|(_, w)| w).sum();
    let budget = if total > width {
        width.saturating_sub(1)
    } else {
        width
    };
    for (symbol, w) in graphemes {
        if used + w > budget {
            break;
        }
        out.push_str(symbol);
        used += w;
    }
    if total > width && width > 0 {
        out.push('…');
        used += 1;
    }
    out.push_str(&" ".repeat(width.saturating_sub(used)));
    out
}

/// Time since `at`, for example "12s ago" or "1h 3m ago".
/// Past the first minute, the seconds are left out.
pub fn age(at: jiff::Timestamp) -> String {
    let seconds = jiff::Timestamp::now().duration_since(at).as_secs().max(0) as u64;
    let seconds = if seconds < 60 {
        seconds
    } else {
        seconds - seconds % 60
    };
    let elapsed = std::time::Duration::from_secs(seconds);
    format!("{} ago", humantime::format_duration(elapsed))
}

/// Draw one line per row of `area`, from the top. Lines past the bottom are not read,
/// so `lines` can be a lazy window into a long cached list.
pub fn draw_lines<W: Widget>(frame: &mut Frame, area: Rect, lines: impl IntoIterator<Item = W>) {
    for (y, line) in (area.y..area.bottom()).zip(lines) {
        frame.render_widget(
            line,
            Rect {
                y,
                height: 1,
                ..area
            },
        );
    }
}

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
    state.pane.sync(&state.data.session);
    let area = frame.area();

    let layout = UiLayout::new(area);
    frame.render_widget(
        StatusLine::new(&state.data, state.pane.shown().checkpoint()),
        layout.top_bar,
    );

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
            Popup::Menu(p) => p.render(frame, &state.data),
            Popup::CreateBranch(p) => p.render(frame),
            Popup::Help(p) => p.render(frame),
            Popup::Search(p) => p.render(frame, &state.data),
            Popup::Confirm(p) => p.render(frame),
            Popup::Snake(p) => p.render(frame),
            Popup::Table(p) => p.render(frame, &state.data),
        }
    }
}
