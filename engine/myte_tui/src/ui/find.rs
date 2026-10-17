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
