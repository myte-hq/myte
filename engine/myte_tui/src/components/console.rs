use std::collections::VecDeque;
use std::time::{Duration, SystemTime};

use humantime::format_duration;
use ratatui::Frame;
use ratatui::prelude::*;
use ratatui::widgets::{Block, BorderType, Borders};
use tracing::Level;

use crate::action::Action;
use crate::log::LogEntry;
use crate::state::{AppData, Effect, ScrollState};
use crate::ui::draw_lines;
use crate::ui::wrap::wrap_and_tint;

/// Width of the relative age column; the longest sub-day age is `23h 59m 59s`.
const AGE_WIDTH: usize = 11;
/// Width of the level column; the longest level name is `ERROR`.
const LEVEL_WIDTH: usize = 5;
/// Width of the tracing target column; longer targets truncate.
const TARGET_WIDTH: usize = 24;
/// Max retained log entries. Diagnostics must not grow memory without bound.
const LOG_ENTRY_CAP: usize = 5_000;

/// The log, with the message of each entry wrapped once per width.
///
/// Entries are private and never change after they arrive, so the width is the only key.
/// `height` must follow each change to `entries`. The age column changes over time, so it
/// builds at draw time for the visible rows only. Debug builds check the cache, see
/// [`ConsoleState::audit`].
#[derive(Default)]
pub struct ConsoleState {
    entries: VecDeque<Entry>,
    scroll: ScrollState,
    /// The message width that the wrapped lines fit. `None` until the first render.
    width: Option<usize>,
    /// The rows of all entries together.
    height: usize,
    /// Counts the audits, see [`ConsoleState::audit`].
    #[cfg(debug_assertions)]
    audits: usize,
}

struct Entry {
    log: LogEntry,
    /// The wrapped message. The first line gets the age, level and target columns.
    lines: Vec<Line<'static>>,
}

impl Entry {
    fn new(log: LogEntry, width: Option<usize>) -> Self {
        let lines = width.map_or_else(Vec::new, |width| wrap(&log, width));
        Self { log, lines }
    }

    /// The row `index` of this entry. Only the visible rows are built, so the age stays fresh.
    fn row(&self, index: usize) -> Line<'static> {
        let mut spans = if index == 0 {
            let log = &self.log;
            vec![
                Span::styled(
                    fit_column(&age(log), AGE_WIDTH),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::raw(" "),
                Span::styled(
                    fit_column(&log.level.to_string(), LEVEL_WIDTH),
                    level_style(log.level),
                ),
                Span::raw(" "),
                Span::styled(
                    fit_column(&log.target, TARGET_WIDTH),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::raw(" "),
            ]
        } else {
            // Continuation lines align under the message column.
            vec![Span::raw(" ".repeat(PREFIX_WIDTH))]
        };
        spans.extend(self.lines[index].spans.iter().cloned());
        Line::from(spans)
    }
}

impl ConsoleState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add log entries. Returns false when there were none.
    pub fn push(&mut self, entries: impl IntoIterator<Item = LogEntry>) -> bool {
        let before = self.entries.len();
        for log in entries {
            let entry = Entry::new(log, self.width);
            self.height += entry.lines.len();
            self.entries.push_back(entry);
        }
        let added = self.entries.len() > before;
        let overflow = self.entries.len().saturating_sub(LOG_ENTRY_CAP);
        for entry in self.entries.drain(..overflow) {
            self.height -= entry.lines.len();
        }
        added
    }

    pub fn on_action(&mut self, action: Action, _data: &AppData) -> Option<Effect> {
        match action {
            Action::Scroll(scroll) => {
                self.scroll.process(scroll);
                None
            }
            _ => None,
        }
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect) {
        let block = Block::new()
            .title(vec!["Console".bold()])
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(Color::Magenta));

        let inner = block.inner(area);

        frame.render_widget(block, area);
        self.render_log(frame, inner);
    }

    fn render_log(&mut self, frame: &mut Frame, area: Rect) {
        let width = (area.width as usize).saturating_sub(PREFIX_WIDTH);
        if self.width != Some(width) {
            self.width = Some(width);
            for entry in &mut self.entries {
                entry.lines = wrap(&entry.log, width);
            }
            self.height = self.entries.iter().map(|entry| entry.lines.len()).sum();
        }
        #[cfg(debug_assertions)]
        self.audit(width);

        // Scroll by wrapped lines, not by entries, so viewport bounds hold.
        self.scroll.readjust(area.height, self.height);
        draw_lines(frame, area, self.rows(self.scroll.offset));
    }

    /// Debug builds only: wrap the next entry again, and panic when it differs from its
    /// cached lines. Also check the row count.
    #[cfg(debug_assertions)]
    fn audit(&mut self, width: usize) {
        let height: usize = self.entries.iter().map(|entry| entry.lines.len()).sum();
        assert_eq!(
            self.height, height,
            "stale console cache: the row count is off"
        );
        if self.entries.is_empty() {
            return;
        }
        let entry = &self.entries[self.audits % self.entries.len()];
        self.audits += 1;
        assert!(
            wrap(&entry.log, width) == entry.lines,
            "stale console cache: an entry differs from a fresh wrap"
        );
    }

    /// The rows from `offset` on.
    fn rows(&self, offset: usize) -> impl Iterator<Item = Line<'static>> {
        let mut skip = offset;
        let first = self
            .entries
            .iter()
            .position(|entry| {
                let inside = skip < entry.lines.len();
                if !inside {
                    skip -= entry.lines.len();
                }
                inside
            })
            .unwrap_or(self.entries.len());
        self.entries
            .range(first..)
            .flat_map(|entry| (0..entry.lines.len()).map(|index| entry.row(index)))
            .skip(skip)
    }
}

/// Columns before the message: `age level target `.
const PREFIX_WIDTH: usize = AGE_WIDTH + 1 + LEVEL_WIDTH + 1 + TARGET_WIDTH + 1;

fn wrap(log: &LogEntry, width: usize) -> Vec<Line<'static>> {
    wrap_and_tint(Text::from(message(log)), width, level_style(log.level))
}

/// Truncate to `width` chars, then pad with spaces to exactly `width`.
fn fit_column(text: &str, width: usize) -> String {
    let truncated: String = text.chars().take(width).collect();
    format!("{truncated:<width$}")
}

fn age(entry: &LogEntry) -> String {
    let elapsed = SystemTime::now()
        .duration_since(entry.timestamp)
        .unwrap_or_default();
    format_duration(Duration::from_secs(elapsed.as_secs())).to_string()
}

fn message(entry: &LogEntry) -> String {
    entry.message.lines().collect::<Vec<_>>().join(" ")
}

fn level_style(level: Level) -> Style {
    match level {
        Level::ERROR => Style::default().fg(Color::Red),
        Level::WARN => Style::default().fg(Color::Yellow),
        Level::INFO => Style::default().fg(Color::Green),
        Level::DEBUG => Style::default().fg(Color::Cyan),
        Level::TRACE => Style::default().fg(Color::DarkGray).italic(),
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::testing::draw;

    /// An entry from the future: its age is zero for the whole test.
    fn entry(n: usize) -> LogEntry {
        LogEntry {
            timestamp: SystemTime::now() + Duration::from_secs(3600),
            level: [Level::INFO, Level::WARN, Level::ERROR][n % 3],
            target: format!("myte_tui::module_{n}"),
            message: format!("Entry {n}: {}", "the quick brown fox jumps. ".repeat(n % 5)),
        }
    }

    /// The renderer from before the cache: wrap and prefix every entry.
    fn expected(entries: Range<usize>, width: usize) -> Vec<Line<'static>> {
        let mut lines = Vec::new();
        for n in entries {
            let log = entry(n);
            let entry = Entry {
                lines: wrap(&log, width),
                log,
            };
            lines.extend((0..entry.lines.len()).map(|index| entry.row(index)));
        }
        lines
    }

    fn check(console: &mut ConsoleState, entries: Range<usize>, width: u16) {
        draw(width, 10, |frame| console.render_log(frame, frame.area()));
        let expected = expected(entries, usize::from(width).saturating_sub(PREFIX_WIDTH));
        assert_eq!(console.height, expected.len());
        for offset in [0, 1, 7, expected.len() / 2, expected.len()] {
            let rows: Vec<Line> = console.rows(offset).take(12).collect();
            let wanted: Vec<Line> = expected.iter().skip(offset).take(12).cloned().collect();
            assert_eq!(rows, wanted, "offset {offset}");
        }
    }

    #[test]
    fn the_rows_match_a_full_render_through_pushes_and_resizes() {
        let mut console = ConsoleState::new();
        console.push((0..20).map(entry));
        check(&mut console, 0..20, 80);

        console.push((20..40).map(entry));
        check(&mut console, 0..40, 80);
        check(&mut console, 0..40, 140);
        check(&mut console, 0..40, 50);
    }

    #[test]
    fn the_cap_drops_the_oldest_rows() {
        let mut console = ConsoleState::new();
        check(&mut console, 0..0, 90);
        console.push((0..LOG_ENTRY_CAP + 30).map(entry));
        check(&mut console, 30..LOG_ENTRY_CAP + 30, 90);
    }
}
