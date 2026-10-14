//! Find on rendered rows: the search runs on the text that a view draws, so a hit is a
//! byte range of one row of one buffer. Search and render agree 1:1.

use std::borrow::Cow;
use std::ops::Range;

use ratatui::prelude::*;

pub const MATCH: Style = Style::new().fg(Color::Black).bg(Color::Yellow);
pub const CURRENT: Style = Style::new()
    .fg(Color::Black)
    .bg(Color::LightRed)
    .add_modifier(Modifier::BOLD);

/// The rendered rows of one part of a chat pane. The derived order is the order on screen,
/// and the jump order: the context, then the transcript of each round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BufferId {
    /// The agent context of the latest round.
    Context,
    /// The messages of one round, by the index of the round in the active checkpoint.
    /// The round in flight comes last.
    Transcript(usize),
}

/// A place in a buffer: a row, and a byte of the joined text of that row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Loc {
    pub buffer: BufferId,
    pub row: usize,
    pub byte: usize,
}

/// A match of the query. The jumplist sorts hits by their start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub buffer: BufferId,
    pub row: usize,
    pub bytes: Range<usize>,
}

impl Hit {
    pub fn loc(&self) -> Loc {
        Loc {
            buffer: self.buffer,
            row: self.row,
            byte: self.bytes.start,
        }
    }
}

/// A query, ready to search. A query with no capital letter ignores ASCII case.
pub struct Needle {
    text: String,
    fold: bool,
}

impl Needle {
    /// `None` for an empty query.
    pub fn new(query: &str) -> Option<Self> {
        if query.is_empty() {
            return None;
        }
        let fold = !query.chars().any(char::is_uppercase);
        let text = if fold {
            query.to_ascii_lowercase()
        } else {
            query.to_string()
        };
        Some(Self { text, fold })
    }

    /// The byte ranges of the matches in `hay`, in order, with no overlap.
    /// ASCII case folding keeps byte lengths, so the ranges fit `hay` itself.
    pub fn find(&self, hay: &str) -> Vec<Range<usize>> {
        let folded;
        let hay = if self.fold {
            folded = hay.to_ascii_lowercase();
            &folded
        } else {
            hay
        };
        let mut found = Vec::new();
        let mut from = 0;
        while let Some(at) = hay[from..].find(&self.text) {
            let start = from + at;
            found.push(start..start + self.text.len());
            from = start + self.text.len();
        }
        found
    }

    /// The hits in `rows`, given as `(buffer, row, line)`.
    pub fn hits<'a, 'b: 'a>(
        &self,
        rows: impl IntoIterator<Item = (BufferId, usize, &'a Line<'b>)>,
    ) -> Vec<Hit> {
        let mut hits = Vec::new();
        for (buffer, row, line) in rows {
            hits.extend(self.find(&row_text(line)).into_iter().map(|bytes| Hit {
                buffer,
                row,
                bytes,
            }));
        }
        hits
    }
}

/// The text of a row: the contents of its spans, joined.
pub fn row_text(line: &Line) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

/// The hits of a jumplist that a view draws, and the current hit.
#[derive(Clone, Copy, Default)]
pub struct Marks<'a> {
    hits: &'a [Hit],
    current: Option<usize>,
}

impl<'a> Marks<'a> {
    pub fn new(hits: &'a [Hit], current: Option<usize>) -> Self {
        Self { hits, current }
    }

    /// The marks of one row, as byte ranges with their style.
    pub fn row(&self, buffer: BufferId, row: usize) -> Vec<(Range<usize>, Style)> {
        let first = self
            .hits
            .partition_point(|hit| (hit.buffer, hit.row) < (buffer, row));
        self.hits[first..]
            .iter()
            .take_while(|hit| hit.buffer == buffer && hit.row == row)
            .enumerate()
            .map(|(i, hit)| {
                let style = if self.current == Some(first + i) {
                    CURRENT
                } else {
                    MATCH
                };
                (hit.bytes.clone(), style)
            })
            .collect()
    }

    /// `line` at `buffer` and `row`, as is when it has no marks.
    pub fn apply<'l>(&self, buffer: BufferId, row: usize, line: &'l Line<'l>) -> Cow<'l, Line<'l>> {
        if self.hits.is_empty() {
            return Cow::Borrowed(line);
        }
        let marks = self.row(buffer, row);
        if marks.is_empty() {
            Cow::Borrowed(line)
        } else {
            Cow::Owned(highlight(line, &marks))
        }
    }
}

/// `line` with the style of each mark patched over the bytes of the mark.
/// The marks are in order, with no overlap, and on char boundaries of [`row_text`].
pub fn highlight(line: &Line, marks: &[(Range<usize>, Style)]) -> Line<'static> {
    let mut spans = Vec::new();
    let mut marks = marks.iter().peekable();
    let mut base = 0;
    for span in &line.spans {
        let text = span.content.as_ref();
        let end = base + text.len();
        let mut at = base;
        while at < end {
            while marks.next_if(|(bytes, _)| bytes.end <= at).is_some() {}
            let (cut, style) = match marks.peek() {
                Some((bytes, style)) if bytes.start <= at => {
                    (bytes.end.min(end), span.style.patch(*style))
                }
                Some((bytes, _)) => (bytes.start.min(end), span.style),
                None => (end, span.style),
            };
            spans.push(Span::styled(text[at - base..cut - base].to_string(), style));
            at = cut;
        }
        base = end;
    }
    Line {
        style: line.style,
        alignment: line.alignment,
        spans,
    }
}

/// Draw `rows` in `area`, one per row, from the top.
pub fn draw_rows<'a>(
    frame: &mut Frame,
    area: Rect,
    rows: impl IntoIterator<Item = Cow<'a, Line<'a>>>,
) {
    for (y, line) in (area.y..area.bottom()).zip(rows) {
        frame.render_widget(
            line.as_ref(),
            Rect {
                y,
                height: 1,
                ..area
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(line: &Line) -> Vec<(String, Style)> {
        line.spans
            .iter()
            .map(|span| (span.content.to_string(), span.style))
            .collect()
    }

    #[test]
    fn a_lowercase_query_ignores_case() {
        let needle = Needle::new("seat").unwrap();
        assert_eq!(needle.find("Seat seat SEAT").len(), 3);
        let exact = Needle::new("Seat").unwrap().find("Seat seat SEAT");
        assert_eq!((exact.len(), exact[0].clone()), (1, 0..4));
        assert!(Needle::new("").is_none());
    }

    #[test]
    fn matches_do_not_overlap() {
        assert_eq!(Needle::new("aa").unwrap().find("aaaaa"), [0..2, 2..4]);
    }

    #[test]
    fn ranges_fit_multibyte_text() {
        let hay = "Æble · gate · æble";
        let found = Needle::new("gate").unwrap().find(hay);
        assert_eq!(&hay[found[0].clone()], "gate");
    }

    #[test]
    fn the_row_text_joins_the_spans() {
        let line = Line::from(vec![Span::raw("│ "), "bold".bold(), Span::raw(" end")]);
        assert_eq!(row_text(&line), "│ bold end");
    }

    #[test]
    fn a_hit_across_two_spans_splits_both() {
        let red = Style::new().fg(Color::Red);
        let line = Line::from(vec![Span::raw("ab"), Span::styled("cd", red)]);
        let marked = highlight(&line, &[(1..3, MATCH)]);
        assert_eq!(
            spans(&marked),
            [
                ("a".to_string(), Style::new()),
                ("b".to_string(), MATCH),
                ("c".to_string(), red.patch(MATCH)),
                ("d".to_string(), red),
            ]
        );
    }

    #[test]
    fn highlights_keep_the_text_and_multibyte_chars() {
        let line = Line::from(vec![Span::raw("│ æble "), Span::raw("æble │")]);
        let text = row_text(&line);
        let marks: Vec<_> = Needle::new("æble")
            .unwrap()
            .find(&text)
            .into_iter()
            .map(|bytes| (bytes, MATCH))
            .collect();
        assert_eq!(marks.len(), 2);
        let marked = highlight(&line, &marks);
        assert_eq!(row_text(&marked), text);
        let styled: Vec<_> = spans(&marked)
            .into_iter()
            .filter(|(_, style)| *style == MATCH)
            .map(|(text, _)| text)
            .collect();
        assert_eq!(styled, ["æble", "æble"]);
    }

    #[test]
    fn marks_find_the_hits_of_a_row_and_the_current_hit() {
        let at = |buffer, row, bytes| Hit { buffer, row, bytes };
        let hits = [
            at(BufferId::Context, 2, 0..1),
            at(BufferId::Transcript(0), 2, 0..1),
            at(BufferId::Transcript(0), 2, 3..4),
            at(BufferId::Transcript(1), 0, 0..1),
        ];
        let marks = Marks::new(&hits, Some(2));
        let buffer = BufferId::Transcript(0);
        assert_eq!(marks.row(buffer, 2), [(0..1, MATCH), (3..4, CURRENT)]);
        assert!(marks.row(buffer, 3).is_empty());
    }

    #[test]
    fn the_context_sorts_before_every_transcript() {
        let mut ids = [
            BufferId::Transcript(1),
            BufferId::Context,
            BufferId::Transcript(0),
        ];
        ids.sort();
        assert_eq!(
            ids,
            [
                BufferId::Context,
                BufferId::Transcript(0),
                BufferId::Transcript(1),
            ]
        );
    }
}
