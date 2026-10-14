//! The context overlay of a chat pane: the rendered preamble and context docs of an agent,
//! with a substring search.
//!
//! The text shows as the templates rendered it, with no markdown. Rows wrap at spaces, and
//! keep every char, so each row is a byte range of its source line. A match that crosses a
//! row break highlights on both rows.

use std::ops::Range;

use myte_dm::round::AgentContext;
use myte_dm::tools::WorkerId;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::action::{Action, Edit, Select};
use crate::memo::Memo;
use crate::session::{NodeId, SessionIdentity};
use crate::state::{AppData, Effect, ScrollState, TextInputState};
use crate::ui::{MID_DOT, draw_lines};

const HEADER: Style = Style::new().fg(Color::Magenta).add_modifier(Modifier::BOLD);
const NOTE: Style = Style::new()
    .fg(Color::DarkGray)
    .add_modifier(Modifier::ITALIC);
const MATCH: Style = Style::new().fg(Color::Black).bg(Color::Yellow);
const CURRENT: Style = Style::new()
    .fg(Color::Black)
    .bg(Color::LightRed)
    .add_modifier(Modifier::BOLD);

const FIND_LABEL: &str = "Find: ";

/// Which agent context a page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PageKey {
    /// A committed round node.
    Node(NodeId),
    /// The round in flight, by streaming generation.
    Live(u64),
}

struct Page<'a> {
    key: PageKey,
    label: String,
    context: Option<&'a AgentContext>,
}

/// What the next render does to the current match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Jump {
    Stay,
    /// Go to the first match at or below the top visible row.
    FromOffset,
    /// Go to the next match, or to the previous one.
    Step {
        forward: bool,
    },
}

/// The context overlay of one agent: the master agent, or one worker.
/// The master overlay pages through the rounds of the active checkpoint.
pub struct ContextOverlay {
    /// The worker to show. `None` shows the master agent.
    target: Option<WorkerId>,
    open: bool,
    query: TextInputState,
    /// Index of the current match.
    current: usize,
    jump: Jump,
    scroll: ScrollState,
    /// The page to show. `None` follows the latest page.
    selected: Option<PageKey>,
    body: Memo<BodyKey, Body>,
}

impl Default for ContextOverlay {
    fn default() -> Self {
        Self::new(None)
    }
}

impl ContextOverlay {
    pub fn new(target: Option<WorkerId>) -> Self {
        Self {
            target,
            open: false,
            query: TextInputState::new(),
            current: 0,
            jump: Jump::Stay,
            scroll: ScrollState::pager(),
            selected: None,
            body: Memo::default(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    /// Close the overlay. Returns false when it was not open.
    pub fn close(&mut self) -> bool {
        std::mem::replace(&mut self.open, false)
    }

    /// The query is the only text input of the overlay.
    pub fn on_action(&mut self, action: Action, data: &AppData) -> Option<Effect> {
        match action {
            Action::Scroll(scroll) => self.scroll.process(scroll),
            Action::Select(Select::Left) => self.step_page(data, false),
            Action::Select(Select::Right) => self.step_page(data, true),
            Action::Submit | Action::Select(Select::Down | Select::Next) => {
                self.jump = Jump::Step { forward: true }
            }
            Action::Select(Select::Up | Select::Prev) => self.jump = Jump::Step { forward: false },
            Action::Edit(Edit::Type('\n') | Edit::Copy) => {}
            Action::Edit(Edit::Paste(text)) => {
                self.query
                    .paste(text.lines().next().unwrap_or_default().to_string());
                self.jump = Jump::FromOffset;
            }
            Action::Edit(edit) => {
                self.query.process(edit);
                self.jump = Jump::FromOffset;
            }
            Action::SubmitNew | Action::Focus(_) | Action::Global(_) => {}
        }
        None
    }

    fn step_page(&mut self, data: &AppData, forward: bool) {
        let pages = self.pages(data);
        if pages.is_empty() {
            return;
        }
        let at = self.page_index(&pages);
        let to = if forward {
            (at + 1).min(pages.len() - 1)
        } else {
            at.saturating_sub(1)
        };
        if to == at {
            return;
        }
        self.selected = (to + 1 < pages.len()).then(|| pages[to].key.clone());
        self.scroll.top();
        self.jump = Jump::FromOffset;
    }

    /// The master overlay has a page per round of the active checkpoint, then a page for the
    /// round in flight. A worker overlay has one page: the round of the worker.
    fn pages<'a>(&self, data: &'a AppData) -> Vec<Page<'a>> {
        let streaming = &data.streaming;
        let live = |context| Page {
            key: PageKey::Live(streaming.generation),
            label: "Live round".to_string(),
            context,
        };
        let rounds = data
            .session
            .active_checkpoint()
            .1
            .nodes()
            .iter()
            .filter_map(|node| node.round().map(|round| (node.id(), round)))
            .enumerate();
        let page = |n: usize, id: &NodeId, context| Page {
            key: PageKey::Node(id.clone()),
            label: format!("Round {}", n + 1),
            context,
        };

        match &self.target {
            None => {
                let mut pages: Vec<Page> = rounds
                    .map(|(n, (id, round))| page(n, id, round.transcript.context.as_ref()))
                    .collect();
                if streaming.is_streaming() {
                    pages.push(live(streaming.context(None)));
                }
                pages
            }
            Some(worker) => {
                if streaming.workers().any(|live| live.id == worker) {
                    return vec![live(streaming.context(Some(worker)))];
                }
                rounds
                    .filter_map(|(n, (id, round))| {
                        let run = round.transcript.workers.get(worker)?;
                        Some(page(n, id, run.context.as_ref()))
                    })
                    .take(1)
                    .collect()
            }
        }
    }

    fn page_index(&self, pages: &[Page]) -> usize {
        self.selected
            .as_ref()
            .and_then(|key| pages.iter().position(|page| &page.key == key))
            .unwrap_or(pages.len().saturating_sub(1))
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, focused: bool) {
        let pages = self.pages(data);
        let at = self.page_index(&pages);
        let page = pages.get(at);

        let [head_area, body_area, find_area] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(2),
        ])
        .areas(area);

        frame.render_widget(
            Paragraph::new(head_line(page, at, pages.len(), self.target.is_none())),
            head_area,
        );

        let width = body_area.width as usize;
        let key = BodyKey {
            session: data.session.identity(),
            page: page.map(|page| page.key.clone()),
            has_context: page.is_some_and(|page| page.context.is_some()),
            width,
        };
        let body = self
            .body
            .get(key, || Body::build(source_lines(page), width));

        let matches = find(&body.lines, &self.query.text);
        let height = body_area.height as usize;
        if matches.is_empty() {
            self.current = 0;
        } else {
            let count = matches.len();
            self.current = match self.jump {
                Jump::Stay => self.current.min(count - 1),
                Jump::FromOffset => matches
                    .iter()
                    .position(|(line, range)| body.row_of(*line, range.start) >= self.scroll.offset)
                    .unwrap_or(0),
                Jump::Step { forward: true } => (self.current + 1) % count,
                Jump::Step { forward: false } => (self.current + count - 1) % count,
            };
            if self.jump != Jump::Stay {
                let (line, range) = &matches[self.current];
                let row = body.row_of(*line, range.start);
                if row < self.scroll.offset || row >= self.scroll.offset + height {
                    self.scroll.offset = row.saturating_sub(height / 3);
                    self.scroll.sticky = false;
                }
            }
        }
        self.jump = Jump::Stay;
        self.scroll.readjust(body_area.height, body.rows.len());

        let current = (!matches.is_empty()).then_some(self.current);
        let rows =
            (self.scroll.offset..body.rows.len()).map(|row| body.row_line(row, &matches, current));
        draw_lines(frame, body_area, rows);

        self.render_find(frame, find_area, &matches, focused);
    }

    fn render_find(
        &self,
        frame: &mut Frame,
        area: Rect,
        matches: &[(usize, Range<usize>)],
        focused: bool,
    ) {
        let block = Block::new()
            .borders(Borders::TOP)
            .border_style(Style::new().fg(if focused { Color::Magenta } else { Color::Gray }));
        let inner = block.inner(area);
        frame.render_widget(block, area);

        let query = &self.query.text;
        let count = if query.is_empty() {
            "Type to search".dark_gray().italic()
        } else if matches.is_empty() {
            "No matches".red()
        } else {
            format!("{}/{}", self.current + 1, matches.len()).yellow()
        };
        frame.render_widget(
            Paragraph::new(Line::from(count)).alignment(Alignment::Right),
            inner,
        );
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                FIND_LABEL.magenta().bold(),
                query.clone().into(),
            ])),
            inner,
        );
        if focused {
            let x = inner.x + (FIND_LABEL.width() + query.width()) as u16;
            frame.set_cursor_position((x.min(inner.right().saturating_sub(1)), inner.y));
        }
    }
}

/// The page position, then the persona, model and size of the context.
fn head_line(page: Option<&Page>, at: usize, count: usize, paged: bool) -> Line<'static> {
    let mut spans = vec!["Context".magenta().bold(), MID_DOT.gray()];
    let Some(page) = page else {
        spans.push("No rounds in this checkpoint yet".dark_gray());
        return Line::from(spans);
    };
    if paged {
        let arrow = |show: bool, glyph: &'static str| {
            if show {
                glyph.yellow().bold()
            } else {
                glyph.dark_gray()
            }
        };
        spans.push(arrow(at > 0, "◀ "));
        spans.push(format!("{} ({}/{count})", page.label, at + 1).bold());
        spans.push(arrow(at + 1 < count, " ▶"));
    } else {
        spans.push(page.label.clone().bold());
    }
    if let Some(context) = page.context {
        let bytes = context.preamble.text.len()
            + context.docs.iter().map(|doc| doc.text.len()).sum::<usize>();
        spans.extend([
            MID_DOT.gray(),
            context.persona.clone().yellow(),
            MID_DOT.gray(),
            context.model_id.clone().cyan(),
            MID_DOT.gray(),
            format!("preamble + {} docs, {}", context.docs.len(), size(bytes)).gray(),
        ]);
    }
    Line::from(spans)
}

fn size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    }
}

/// The lines of a page: a header per template, then its text as rendered.
fn source_lines(page: Option<&Page>) -> Vec<(String, Style)> {
    let note = |text: &str| vec![(text.to_string(), NOTE)];
    let Some(page) = page else {
        return note("No rounds in this checkpoint yet.");
    };
    let Some(context) = page.context else {
        return note("No context recorded for this agent.");
    };

    let count = context.docs.len();
    let docs = std::iter::once(("Preamble".to_string(), &context.preamble)).chain(
        context
            .docs
            .iter()
            .enumerate()
            .map(|(i, doc)| (format!("Doc {}/{count}", i + 1), doc)),
    );
    let mut lines = Vec::new();
    for (n, (label, doc)) in docs.enumerate() {
        if n > 0 {
            lines.push((String::new(), Style::new()));
        }
        lines.push((
            format!("━━ {label} · {} · {}", doc.template, size(doc.text.len())),
            HEADER,
        ));
        if doc.text.trim().is_empty() {
            lines.push(("(blank)".to_string(), NOTE));
            continue;
        }
        lines.extend(
            doc.text
                .lines()
                .map(|line| (line.replace('\t', "    "), Style::new())),
        );
    }
    lines
}

/// Identifies the body of a page. Round nodes never change, and the round in flight gets
/// its context once, so the page and whether it has a context say what the body holds.
#[derive(PartialEq)]
struct BodyKey {
    session: SessionIdentity,
    page: Option<PageKey>,
    has_context: bool,
    width: usize,
}

/// The source lines of a page, wrapped to rows.
#[derive(Debug, PartialEq)]
struct Body {
    /// The search runs on these.
    lines: Vec<(String, Style)>,
    /// Each row is a byte range of a source line.
    rows: Vec<(usize, Range<usize>)>,
    /// The first row of each source line.
    line_rows: Vec<usize>,
}

impl Body {
    fn build(lines: Vec<(String, Style)>, width: usize) -> Self {
        let mut rows = Vec::new();
        let mut line_rows = Vec::with_capacity(lines.len());
        for (n, (text, _)) in lines.iter().enumerate() {
            line_rows.push(rows.len());
            rows.extend(wrap_line(text, width).into_iter().map(|range| (n, range)));
        }
        Self {
            lines,
            rows,
            line_rows,
        }
    }

    /// The row that shows byte `at` of source line `line`.
    fn row_of(&self, line: usize, at: usize) -> usize {
        let first = self.line_rows[line];
        let end = self
            .line_rows
            .get(line + 1)
            .copied()
            .unwrap_or(self.rows.len());
        (first..end)
            .find(|&row| self.rows[row].1.end > at)
            .unwrap_or(end - 1)
    }

    /// Row `row`, with the parts of `matches` in it highlighted.
    fn row_line(
        &self,
        row: usize,
        matches: &[(usize, Range<usize>)],
        current: Option<usize>,
    ) -> Line<'static> {
        let (line, range) = &self.rows[row];
        let (text, style) = &self.lines[*line];
        let first = matches.partition_point(|(other, found)| {
            *other < *line || (*other == *line && found.end <= range.start)
        });
        let mut spans = Vec::new();
        let mut at = range.start;
        for (i, (other, found)) in matches.iter().enumerate().skip(first) {
            if *other != *line || found.start >= range.end {
                break;
            }
            let start = found.start.max(range.start);
            let end = found.end.min(range.end);
            if start > at {
                spans.push(Span::styled(text[at..start].to_string(), *style));
            }
            let mark = if Some(i) == current { CURRENT } else { MATCH };
            spans.push(Span::styled(text[start..end].to_string(), mark));
            at = end;
        }
        if at < range.end {
            spans.push(Span::styled(text[at..range.end].to_string(), *style));
        }
        Line::from(spans)
    }
}

/// Split `line` into rows of at most `width` columns, as byte ranges. A row breaks after its
/// last space when it has one, else in the middle of a word. No char is dropped.
fn wrap_line(line: &str, width: usize) -> Vec<Range<usize>> {
    let width = width.max(1);
    let mut rows = Vec::new();
    let mut start = 0;
    let mut used = 0;
    let mut after_space = None;
    for (i, c) in line.char_indices() {
        let w = c.width().unwrap_or(0);
        while used + w > width && i > start {
            let cut = after_space.take().unwrap_or(i);
            rows.push(start..cut);
            start = cut;
            used = line[start..i].width();
        }
        used += w;
        if c == ' ' {
            after_space = Some(i + 1);
        }
    }
    rows.push(start..line.len());
    rows
}

/// The byte ranges of the matches of `query`, by source line, in order. A query with no
/// capital letter ignores ASCII case.
fn find(lines: &[(String, Style)], query: &str) -> Vec<(usize, Range<usize>)> {
    if query.is_empty() {
        return Vec::new();
    }
    let fold = !query.chars().any(char::is_uppercase);
    let needle = if fold {
        query.to_ascii_lowercase()
    } else {
        query.to_string()
    };
    let mut found = Vec::new();
    for (n, (text, _)) in lines.iter().enumerate() {
        let folded;
        let hay = if fold {
            folded = text.to_ascii_lowercase();
            &folded
        } else {
            text
        };
        let mut from = 0;
        while let Some(at) = hay[from..].find(&needle) {
            let start = from + at;
            found.push((n, start..start + needle.len()));
            from = start + needle.len();
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::checkpoint::tests::completed;
    use crate::session::{Round, Session};
    use crate::state::streaming::tests::context;
    use crate::testing::{app_data, draw, text};

    fn lines(texts: &[&str]) -> Vec<(String, Style)> {
        texts
            .iter()
            .map(|text| (text.to_string(), Style::new()))
            .collect()
    }

    fn row_texts(body: &Body) -> Vec<&str> {
        body.rows
            .iter()
            .map(|(line, range)| &body.lines[*line].0[range.clone()])
            .collect()
    }

    #[test]
    fn rows_break_after_spaces_and_keep_every_char() {
        let body = Body::build(lines(&["the quick brown fox", "", "abcdefghij"]), 8);
        assert_eq!(
            row_texts(&body),
            ["the ", "quick ", "brown ", "fox", "", "abcdefgh", "ij"]
        );
        assert_eq!(body.line_rows, [0, 4, 5]);
    }

    #[test]
    fn a_lowercase_query_ignores_case() {
        let source = lines(&["Seat seat SEAT", "none"]);
        assert_eq!(find(&source, "seat").len(), 3);
        assert_eq!(find(&source, "Seat"), [(0, 0..4)]);
        assert!(find(&source, "").is_empty());
    }

    #[test]
    fn a_match_across_a_row_break_highlights_on_both_rows() {
        let body = Body::build(lines(&["the quick brown fox"]), 8);
        let matches = find(&body.lines, "k br");
        assert_eq!(body.row_of(0, matches[0].1.start), 1);
        let marked = |row: usize| -> Vec<(String, Style)> {
            body.row_line(row, &matches, Some(0))
                .spans
                .into_iter()
                .map(|span| (span.content.to_string(), span.style))
                .collect()
        };
        assert_eq!(
            marked(1),
            [
                ("quic".to_string(), Style::new()),
                ("k ".to_string(), CURRENT)
            ]
        );
        assert_eq!(
            marked(2),
            [
                ("br".to_string(), CURRENT),
                ("own ".to_string(), Style::new())
            ]
        );
    }

    fn session_with(docs: &[&str]) -> Session {
        let mut session = Session::default();
        for doc in docs {
            let mut round: Round = completed();
            round.transcript.context = Some(context("Lore Master", doc));
            session.append_round(round);
        }
        session
    }

    fn type_query(overlay: &mut ContextOverlay, data: &AppData, query: &str) {
        for c in query.chars() {
            overlay.on_action(Action::Edit(Edit::Type(c)), data);
        }
    }

    #[test]
    fn the_master_overlay_pages_through_rounds_and_counts_matches() {
        let data = app_data(session_with(&["first gate", "second gate, gate"]));
        let mut overlay = ContextOverlay::new(None);
        let render = |overlay: &mut ContextOverlay| {
            text(&draw(80, 12, |frame| {
                overlay.render(frame, frame.area(), &data, true)
            }))
        };

        let screen = render(&mut overlay);
        assert!(screen.contains("Round 2 (2/2)"), "{screen}");
        assert!(screen.contains("second gate"), "{screen}");

        type_query(&mut overlay, &data, "gate");
        assert!(render(&mut overlay).contains("1/2"));
        overlay.on_action(Action::Submit, &data);
        assert!(render(&mut overlay).contains("2/2"));
        overlay.on_action(Action::Submit, &data);
        assert!(render(&mut overlay).contains("1/2"));

        overlay.on_action(Action::Select(Select::Left), &data);
        let screen = render(&mut overlay);
        assert!(screen.contains("Round 1 (1/2)"), "{screen}");
        assert!(screen.contains("first gate"), "{screen}");
        assert!(screen.contains("1/1"), "{screen}");
    }

    #[test]
    fn a_round_from_before_contexts_says_so() {
        let mut session = Session::default();
        session.append_round(completed());
        let data = app_data(session);
        let mut overlay = ContextOverlay::new(None);
        let screen = text(&draw(80, 8, |frame| {
            overlay.render(frame, frame.area(), &data, true)
        }));
        assert!(screen.contains("No context recorded"), "{screen}");
    }
}
