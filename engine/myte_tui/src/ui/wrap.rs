use ratatui::prelude::*;
use unicode_width::UnicodeWidthStr;

use crate::ui::PROSE_WIDTH;

// ! AI Generated territory mostly. thread carefully
// (accomplishes text wrapping with markdown formatting, pure magic)

/// A table line split into its non-table prefix and its frame.
type SplitLine = (Vec<(String, Style)>, Vec<(String, Style)>);

/// Box-drawing chars tui-markdown draws table frames with.
const BOX_CHARS: &[char] = &['─', '│', '┌', '┐', '├', '┤', '└', '┴', '┘', '┬', '┼'];

/// A line is a table line if it contains any Unicode box-drawing char.
/// This catches both border rows (`┌───┬───┐`) and content rows (`│ A │ B │`).
fn is_table_line(graphemes: &[(String, Style)]) -> bool {
    graphemes
        .iter()
        .any(|(s, _)| s.chars().any(|c| BOX_CHARS.contains(&c)))
}

/// Group consecutive graphemes with the same style into styled spans.
fn graphemes_to_spans(graphemes: &[(String, Style)]) -> Vec<Span<'static>> {
    let mut spans: Vec<Span> = Vec::new();
    let mut text = String::new();
    let mut style = graphemes.first().map(|(_, s)| *s).unwrap_or_default();

    for (symbol, st) in graphemes {
        if *st != style {
            if !text.is_empty() {
                spans.push(Span::styled(std::mem::take(&mut text), style));
            }
            style = *st;
        }
        text.push_str(symbol);
    }

    if !text.is_empty() {
        spans.push(Span::styled(text, style));
    }

    spans
}

/// The line widths of rendered markdown. Prose wraps at `prose`.
/// Tables and code blocks wrap at `wide`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measure {
    pub prose: usize,
    pub wide: usize,
}

impl Measure {
    /// The measure of a column `width` columns wide: prose stops at [`PROSE_WIDTH`].
    pub fn of(width: usize) -> Self {
        Self {
            prose: width.min(PROSE_WIDTH),
            wide: width,
        }
    }
}

/// The delimiter line of a code block, as `markdown::Styles` draws it.
/// A blockquote or a list adds a prefix of `>` and spaces before it.
fn is_fence_line(graphemes: &[(String, Style)]) -> bool {
    let text: String = graphemes.iter().map(|(s, _)| s.as_str()).collect();
    text.trim_start_matches(|c: char| c == '>' || c.is_whitespace())
        .starts_with("```")
}

/// Wrap a `Text` to `width` columns, applying `base` as a default style.
/// Existing span and line styles override `base`. Returns owned lines.
pub fn wrap_and_tint(text: Text, width: usize, base: Style) -> Vec<Line<'static>> {
    wrap_markdown(
        text,
        Measure {
            prose: width,
            wide: width,
        },
        base,
    )
}

/// Wrap rendered markdown to `measure`, applying `base` as a default style.
/// Existing span and line styles override `base`. Returns owned lines.
///
/// Table lines form a box frame that word wrap would destroy, so
/// consecutive table lines are buffered and refit as a unit by
/// [`refit_table_run`]. Other lines get greedy word wrap.
pub fn wrap_markdown(text: Text, measure: Measure, base: Style) -> Vec<Line<'static>> {
    let mut result: Vec<Line> = Vec::new();
    let mut table_run: Vec<Vec<(String, Style)>> = Vec::new();
    let mut in_code = false;

    for line in text.lines {
        // `styled_graphemes(base)` yields `base.patch(span.style)` per grapheme,
        // so span styles override the base tint. We fold `line.style` into the
        // base so the effective style is `base -> line.style -> span.style`.
        let effective_base = base.patch(line.style);

        let graphemes: Vec<(String, Style)> = line
            .spans
            .iter()
            .flat_map(|span| {
                span.styled_graphemes(effective_base)
                    .map(|sg| (sg.symbol.to_string(), sg.style))
            })
            .collect();

        if !in_code && !graphemes.is_empty() && is_table_line(&graphemes) {
            table_run.push(graphemes);
            continue;
        }
        if !table_run.is_empty() {
            result.extend(refit_table_run(
                std::mem::take(&mut table_run),
                measure.wide,
            ));
        }

        if graphemes.is_empty() {
            result.push(Line::default());
            continue;
        }

        let fence = is_fence_line(&graphemes);
        let width = match in_code || fence {
            true => measure.wide,
            false => measure.prose,
        };
        in_code ^= fence;
        result.extend(wrap_line(graphemes, width));
    }

    if !table_run.is_empty() {
        result.extend(refit_table_run(table_run, measure.wide));
    }

    result
}

/// Greedy word wrap for one non-table line. A word wider than `width`
/// keeps its own oversized line; Paragraph clips the overflow.
fn wrap_line(graphemes: Vec<(String, Style)>, width: usize) -> Vec<Line<'static>> {
    let total_width: usize = graphemes.iter().map(|(s, _)| s.width()).sum();
    if total_width <= width {
        return vec![Line::from(graphemes_to_spans(&graphemes))];
    }
    wrap_graphemes(&graphemes, width)
        .into_iter()
        .filter(|chunk| !chunk.is_empty())
        .map(|chunk| Line::from(graphemes_to_spans(&chunk)))
        .collect()
}

/// Greedy word wrap over styled graphemes. Returns the wrapped chunks.
/// Always returns at least one chunk so table code can derive a row
/// height even for an empty cell.
fn wrap_graphemes(graphemes: &[(String, Style)], width: usize) -> Vec<Vec<(String, Style)>> {
    // Tokenize into words and spaces for greedy word wrap.
    enum Token {
        Word(Vec<(String, Style)>),
        Space(String, Style),
    }

    let mut tokens: Vec<Token> = Vec::new();
    let mut current_word: Vec<(String, Style)> = Vec::new();

    for (symbol, style) in graphemes {
        if symbol.chars().all(|c| c.is_whitespace()) {
            if !current_word.is_empty() {
                tokens.push(Token::Word(std::mem::take(&mut current_word)));
            }
            // Space graphemes carry the patched style (e.g. bg color).
            // Keeping it prevents gaps in filled-background blocks.
            tokens.push(Token::Space(symbol.clone(), *style));
        } else {
            current_word.push((symbol.clone(), *style));
        }
    }
    if !current_word.is_empty() {
        tokens.push(Token::Word(current_word));
    }

    // Greedy pack: accumulate words until one does not fit, then flush.
    let mut chunks: Vec<Vec<(String, Style)>> = Vec::new();
    let mut chunk: Vec<(String, Style)> = Vec::new();
    let mut chunk_width = 0;

    for token in tokens {
        match token {
            Token::Word(word) => {
                let word_width: usize = word.iter().map(|(s, _)| s.width()).sum();

                if chunk_width > 0 && chunk_width + word_width > width {
                    chunks.push(std::mem::take(&mut chunk));
                    chunk_width = 0;
                }

                chunk.extend(word);
                chunk_width += word_width;
            }
            Token::Space(symbol, style) => {
                let sw = symbol.width();
                if chunk_width + sw <= width {
                    chunk.push((symbol, style));
                    chunk_width += sw;
                } else {
                    chunks.push(std::mem::take(&mut chunk));
                    chunk_width = 0;
                }
            }
        }
    }

    if !chunk.is_empty() {
        chunks.push(chunk);
    }
    if chunks.is_empty() {
        chunks.push(Vec::new());
    }
    chunks
}

// ---- Responsive tables ----
//
// tui-markdown sizes tables to content width, not the viewport. It
// emits a rigid frame we can parse back: a `┌─┬─┐` top border that pins
// every column boundary, `│ content │` rows, one `├─┼─┤` header
// separator, and a `└─┴─┘` bottom border. Cell content never contains
// box-drawing chars (an escaped pipe renders as ASCII `|`), so slicing
// rows at the boundary columns is lossless for the styled graphemes.
//
// A run wider than `width` is parsed, its columns shrink (widest first,
// down to a per-column floor), cell content re-wraps, and the frame is
// redrawn. If the parse fails or the floors cannot fit, the run passes
// through unchanged and Paragraph clips it - never worse than the old
// behavior, and safe against upstream format churn.

/// Readability floor for one column.
const MIN_COL_WIDTH: usize = 3;
/// Floor cap: an unbreakable word longer than this does not get to keep
/// its full width at the expense of every other column; the cell
/// truncates instead.
const MAX_FLOOR: usize = 12;

#[derive(Clone, Copy)]
enum ColAlign {
    Left,
    Right,
    Center,
}

struct ParsedCell {
    /// Cell text without the margins and alignment padding.
    content: Vec<(String, Style)>,
    /// Style of the stripped margin spaces (carries the cell background).
    pad_style: Style,
}

struct ParsedTable {
    /// Prefix of the first line (e.g. a "- " list marker).
    marker_prefix: Vec<(String, Style)>,
    /// Prefix of every later line (list continuation indent, blockquote).
    prefix: Vec<(String, Style)>,
    border_style: Style,
    /// Content width per column (interior minus the two margin spaces).
    widths: Vec<usize>,
    aligns: Vec<ColAlign>,
    header: Vec<Vec<ParsedCell>>,
    body: Vec<Vec<ParsedCell>>,
}

/// Refit a contiguous run of table lines to `width`. A run that already
/// fits, or one that does not parse as a tui-markdown frame, passes
/// through unchanged.
fn refit_table_run(run: Vec<Vec<(String, Style)>>, width: usize) -> Vec<Line<'static>> {
    let fits = run
        .iter()
        .all(|line| line.iter().map(|(s, _)| s.width()).sum::<usize>() <= width);
    if fits {
        return run
            .into_iter()
            .map(|line| Line::from(graphemes_to_spans(&line)))
            .collect();
    }

    let refit = parse_table(&run).and_then(|table| {
        let prefix_width: usize = table.prefix.iter().map(|(s, _)| s.width()).sum();
        table.refit(width.saturating_sub(prefix_width))
    });

    match refit {
        Some(lines) => lines,
        None => run
            .into_iter()
            .map(|line| Line::from(graphemes_to_spans(&line)))
            .collect(),
    }
}

/// Parse a run of consecutive table lines. Any deviation from the
/// tui-markdown frame format returns `None`.
fn parse_table(run: &[Vec<(String, Style)>]) -> Option<ParsedTable> {
    // Top border, header, separator, bottom border as a minimum.
    if run.len() < 4 {
        return None;
    }

    // Split each line into a non-table prefix (list marker, blockquote
    // "> ", continuation indent) and the frame. The prefix must have the
    // same display width on every line, or the boundaries drift.
    let (_, prefix_width) = table_start(&run[0])?;
    let mut parts: Vec<SplitLine> = Vec::with_capacity(run.len());
    for line in run {
        let (idx, width) = table_start(line)?;
        if width != prefix_width {
            return None;
        }
        parts.push((line[..idx].to_vec(), line[idx..].to_vec()));
    }

    let bounds = border_bounds(&parts[0].1, '┌', '┬', '┐')?;
    let last = run.len() - 1;
    if border_bounds(&parts[last].1, '└', '┴', '┘')? != bounds {
        return None;
    }

    let widths: Option<Vec<usize>> = bounds
        .windows(2)
        .map(|w| (w[1] - w[0]).checked_sub(2).filter(|&w| w >= 1))
        .collect();
    let widths = widths?;
    let border_style = parts[0].1.first()?.1;

    // Exactly one header separator; rows above it are the header, rows
    // below are the body. A second separator would fail the content-row
    // parse below and reject the table.
    let middle = &parts[1..last];
    let sep = middle
        .iter()
        .position(|(_, part)| border_bounds(part, '├', '┼', '┤') == Some(bounds.clone()))?;

    let parse_rows = |slice: &[SplitLine]| {
        slice
            .iter()
            .map(|(_, part)| {
                let cells: Vec<(ParsedCell, usize, usize)> = split_content_row(part, &bounds)?
                    .into_iter()
                    .map(trim_cell)
                    .collect::<Option<_>>()?;
                Some(cells)
            })
            .collect::<Option<Vec<_>>>()
    };
    let header = parse_rows(&middle[..sep])?;
    let body = parse_rows(&middle[sep + 1..])?;

    // Alignment is not stored in the frame; recover it per column from
    // where the header padding sits. (0, 0) means content fills the
    // column, so Left is as good a default as any.
    let aligns: Vec<ColAlign> = header
        .first()?
        .iter()
        .map(|(_, lead, trail)| match (*lead, *trail) {
            (0, _) => ColAlign::Left,
            (_, 0) => ColAlign::Right,
            _ => ColAlign::Center,
        })
        .collect();

    let keep = |rows: Vec<Vec<(ParsedCell, usize, usize)>>| -> Vec<Vec<ParsedCell>> {
        rows.into_iter()
            .map(|row| row.into_iter().map(|(cell, _, _)| cell).collect())
            .collect()
    };

    Some(ParsedTable {
        marker_prefix: parts[0].0.clone(),
        prefix: parts[1].0.clone(),
        border_style,
        widths,
        aligns,
        header: keep(header),
        body: keep(body),
    })
}

/// (grapheme index, display width) of the first box-drawing char, or
/// `None` for a line with no frame at all.
fn table_start(line: &[(String, Style)]) -> Option<(usize, usize)> {
    let mut width = 0;
    for (i, (symbol, _)) in line.iter().enumerate() {
        if symbol.chars().any(|c| BOX_CHARS.contains(&c)) {
            return Some((i, width));
        }
        width += symbol.width();
    }
    None
}

/// Display offsets of the column boundaries of a border row, or `None`
/// if the row is not an exact `left ─ mid ─ right` frame.
fn border_bounds(
    part: &[(String, Style)],
    left: char,
    mid: char,
    right: char,
) -> Option<Vec<usize>> {
    let mut bounds: Vec<(usize, char)> = Vec::new();
    let mut acc = 0usize;
    for (symbol, _) in part {
        let mut chars = symbol.chars();
        let c = chars.next()?;
        // Frame graphemes are single width-1 chars; anything else breaks
        // the column arithmetic.
        if chars.next().is_some() || symbol.width() != 1 {
            return None;
        }
        if c == left || c == mid || c == right {
            bounds.push((acc, c));
        } else if c != '─' {
            return None;
        }
        acc += 1;
    }

    match bounds.first() {
        Some(&(0, c)) if c == left => {}
        _ => return None,
    }
    match bounds.last() {
        Some(&(off, c)) if c == right && off == acc - 1 => {}
        _ => return None,
    }
    if bounds[1..bounds.len() - 1].iter().any(|&(_, c)| c != mid) {
        return None;
    }
    Some(bounds.into_iter().map(|(off, _)| off).collect())
}

/// Slice one `│ … │` row into raw cell interiors (margins included) at
/// the column boundaries taken from the top border.
fn split_content_row(
    part: &[(String, Style)],
    bounds: &[usize],
) -> Option<Vec<Vec<(String, Style)>>> {
    let columns = bounds.len() - 1;
    let mut cells: Vec<Vec<(String, Style)>> = vec![Vec::new(); columns];
    let mut next = 0; // index into bounds expected at the current offset
    let mut acc = 0;

    for (symbol, style) in part {
        let sw = symbol.width();
        if next < bounds.len() && acc == bounds[next] {
            if symbol.as_str() != "│" {
                return None;
            }
            next += 1;
        } else {
            // Inside a cell: a grapheme straddling a boundary means the
            // row is not display-width aligned, so the frame is foreign.
            if next == 0 || next >= bounds.len() || acc + sw > bounds[next] {
                return None;
            }
            cells[next - 1].push((symbol.clone(), *style));
        }
        acc += sw;
    }

    // The row is complete only if the closing border was consumed.
    if next != bounds.len() {
        return None;
    }
    Some(cells)
}

/// Strip the two mandatory margin spaces, then the alignment padding.
/// Returns the cell plus the (left, right) pad counts so the caller can
/// recover the column alignment.
fn trim_cell(mut raw: Vec<(String, Style)>) -> Option<(ParsedCell, usize, usize)> {
    // tui-markdown always emits one margin space on each side.
    if raw.first()?.0.as_str() != " " || raw.last()?.0.as_str() != " " {
        return None;
    }
    let pad_style = raw.first()?.1;
    raw.remove(0);
    raw.pop();

    let lead = raw.iter().take_while(|(s, _)| s.as_str() == " ").count();
    let trail = raw
        .iter()
        .rev()
        .take_while(|(s, _)| s.as_str() == " ")
        .count();
    // An all-space cell would be double-counted otherwise.
    let lead = lead.min(raw.len());
    let trail = trail.min(raw.len() - lead);

    let content: Vec<(String, Style)> = raw[lead..raw.len() - trail].to_vec();
    Some((ParsedCell { content, pad_style }, lead, trail))
}

/// Longest unbreakable word in a styled grapheme run.
fn longest_word_width(graphemes: &[(String, Style)]) -> usize {
    let mut best = 0;
    let mut current = 0;
    for (symbol, _) in graphemes {
        if symbol.chars().all(|c| c.is_whitespace()) {
            best = best.max(current);
            current = 0;
        } else {
            current += symbol.width();
        }
    }
    best.max(current)
}

/// Drop graphemes past `max` columns. Guards the frame against words the
/// floor cap let through: an over-wide chunk would push the right border
/// out, breaking the frame worse than a cut word does.
fn truncate_to_width(chunk: &[(String, Style)], max: usize) -> Vec<(String, Style)> {
    let mut out = Vec::new();
    let mut acc = 0;
    for (symbol, style) in chunk {
        let sw = symbol.width();
        if acc + sw > max {
            break;
        }
        acc += sw;
        out.push((symbol.clone(), *style));
    }
    out
}

impl ParsedTable {
    /// sum(content widths) + 2 margins per column + inner separators +
    /// outer borders.
    fn frame_width(widths: &[usize]) -> usize {
        widths.iter().sum::<usize>() + 3 * widths.len() + 1
    }

    /// Shrink columns to `budget`, wrap cells, and redraw the frame.
    /// Returns `None` when the per-column floors cannot fit the budget.
    fn refit(self, budget: usize) -> Option<Vec<Line<'static>>> {
        let columns = self.widths.len();

        // Floor: longest unbreakable word per column, clamped. The clamp
        // keeps one giant word from eating the whole frame.
        let mut floors = vec![MIN_COL_WIDTH; columns];
        for row in self.header.iter().chain(self.body.iter()) {
            for (i, cell) in row.iter().enumerate() {
                floors[i] = floors[i].max(longest_word_width(&cell.content).min(MAX_FLOOR));
            }
        }
        if Self::frame_width(&floors) > budget {
            return None;
        }

        // Shrink widest-first: the column with the most slack gives up
        // one cell at a time. The longest cells wrap first and columns
        // stay as even as the floors allow.
        let mut widths = self.widths.clone();
        while Self::frame_width(&widths) > budget {
            let widest = (0..columns)
                .filter(|&i| widths[i] > floors[i])
                .max_by_key(|&i| widths[i]);
            match widest {
                Some(i) => widths[i] -= 1,
                None => return None,
            }
        }

        let border = |left: char, mid: char, right: char| -> Vec<(String, Style)> {
            let mut s = String::new();
            s.push(left);
            for (i, w) in widths.iter().enumerate() {
                s.push_str(&"─".repeat(w + 2));
                s.push(if i + 1 < columns { mid } else { right });
            }
            vec![(s, self.border_style)]
        };

        // Wrap every cell to its new width; row height is the tallest
        // cell. Truncation keeps unbreakable overflow inside the frame.
        let render_rows = |rows: &[Vec<ParsedCell>], out: &mut Vec<Vec<(String, Style)>>| {
            for row in rows {
                let cells: Vec<Vec<Vec<(String, Style)>>> = row
                    .iter()
                    .enumerate()
                    .map(|(i, cell)| {
                        wrap_graphemes(&cell.content, widths[i])
                            .into_iter()
                            .map(|chunk| truncate_to_width(&chunk, widths[i]))
                            .collect()
                    })
                    .collect();
                let height = cells.iter().map(Vec::len).max().unwrap_or(1);

                for line_idx in 0..height {
                    let mut line: Vec<(String, Style)> = self.prefix.clone();
                    line.push(("│".into(), self.border_style));
                    for (i, cell) in row.iter().enumerate() {
                        let chunk = cells[i].get(line_idx).cloned().unwrap_or_default();
                        let chunk_width: usize = chunk.iter().map(|(s, _)| s.width()).sum();
                        let pad = widths[i] - chunk_width;
                        let (lead, trail) = match self.aligns[i] {
                            ColAlign::Left => (0, pad),
                            ColAlign::Right => (pad, 0),
                            ColAlign::Center => (pad / 2, pad - pad / 2),
                        };
                        line.push((" ".repeat(lead + 1), cell.pad_style));
                        line.extend(chunk);
                        line.push((" ".repeat(trail + 1), cell.pad_style));
                        line.push(("│".into(), self.border_style));
                    }
                    out.push(line);
                }
            }
        };

        let mut out: Vec<Vec<(String, Style)>> = Vec::new();

        let mut top = self.marker_prefix.clone();
        top.extend(border('┌', '┬', '┐'));
        out.push(top);

        render_rows(&self.header, &mut out);

        let mut separator = self.prefix.clone();
        separator.extend(border('├', '┼', '┤'));
        out.push(separator);

        render_rows(&self.body, &mut out);

        let mut bottom = self.prefix.clone();
        bottom.extend(border('└', '┴', '┘'));
        out.push(bottom);

        Some(
            out.into_iter()
                .map(|g| Line::from(graphemes_to_spans(&g)))
                .collect(),
        )
    }
}

/// The content width of [`bordered_lines`] at `width`.
pub fn bordered_inner(width: usize) -> usize {
    width.saturating_sub(4)
}

/// The content width of [`box_lines`] at `width`.
pub fn box_inner(width: usize) -> usize {
    width.saturating_sub(2)
}

/// Surround wrapped text with single-line box-drawing borders.
/// `border` styles the frame, `base` styles the padded interior.
/// `label`, when given, is drawn into the top border as
/// `┌─ label ────┐` with the span styles the caller supplies; the body
/// starts below it. Emits only the frame; callers insert surrounding
/// blank lines.
pub fn bordered_lines(
    text: Text<'_>,
    width: usize,
    label: Option<Vec<Span<'_>>>,
    border: Style,
    base: Style,
) -> Vec<Line<'static>> {
    // "│ " + content + " │" consumes 4 columns.
    let inner = bordered_inner(width);
    let wrapped = wrap_and_tint(text, inner, base);

    let bar = "─".repeat(width.saturating_sub(2));
    let mut out = Vec::with_capacity(wrapped.len() + 2);

    // Top border: plain, or labeled. Labeled overhead beyond the label
    // is 5 columns (`┌─ `, ` `, `┐`). A label that cannot fit falls back
    // to the plain frame rather than breaking the width contract.
    fn label_width(spans: &[Span<'_>]) -> usize {
        spans.iter().fold(0, |accum, span| accum + span.width())
    }

    let top = match label {
        Some(label) if width >= label_width(&label) + 5 => Line::from({
            let mut vec = Vec::new();
            vec.push(Span::styled("┌─ ", border));
            let label_width = label_width(&label);
            vec.extend(
                label
                    .into_iter()
                    .map(|s| Span::styled(s.content.into_owned(), s.style)),
            );
            vec.push(Span::styled(
                format!(" {}┐", "─".repeat(width - label_width - 5)),
                border,
            ));
            vec
        }),
        _ => Line::from(Span::styled(format!("┌{bar}┐"), border)),
    };
    out.push(top);

    for line in wrapped {
        let mut spans = vec![Span::styled("│ ", border)];
        let lw = line.width();
        spans.extend(line.spans);
        // saturating_sub keeps the pad at zero when a line overflows
        // `inner` (a table that refused to refit); Paragraph clips the
        // right border of such rows instead of pushing it off-screen.
        spans.push(Span::styled(" ".repeat(inner.saturating_sub(lw)), base));
        spans.push(Span::styled(" │", border));
        out.push(Line::from(spans));
    }

    out.push(Line::from(Span::styled(format!("└{bar}┘"), border)));
    out
}

/// Draw the background of a Text / base style as a rectangular box.
pub fn box_lines(text: Text<'_>, width: usize, base: Style) -> Vec<Line<'static>> {
    let inner = box_inner(width);
    let wrapped = wrap_and_tint(text, inner, base);

    let padded: Vec<Line<'static>> = wrapped
        .into_iter()
        .map(|mut line| {
            let mut spans = vec![Span::styled(" ", base)];
            spans.append(&mut line.spans);
            let lw = 1 + line.width();
            if lw < width {
                spans.push(Span::styled(" ".repeat(width - lw), base));
            }
            Line::from(spans)
        })
        .collect();

    let blank = Line::from(Span::styled(" ".repeat(width), base));
    let mut result = Vec::with_capacity(padded.len() + 2);
    result.push(blank.clone());
    result.extend(padded);
    result.push(blank);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a Text from raw lines, the way the table emitter would.
    fn lines(text: &str) -> Text<'static> {
        Text::from(
            text.lines()
                .map(|l| Line::from(l.to_string()))
                .collect::<Vec<_>>(),
        )
    }

    fn render(out: &[Line]) -> String {
        out.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// 18 columns wide: content widths 6 and 5, frame overhead 7.
    const TABLE: &str = "\
┌────────┬───────┐
│ Name   │ Value │
├────────┼───────┤
│ alpha  │ red   │
│ beta   │ blue  │
└────────┴───────┘";

    #[test]
    fn fitting_table_passes_through_unchanged() {
        let out = wrap_and_tint(lines(TABLE), 30, Style::default());
        assert_eq!(render(&out), TABLE);
    }

    #[test]
    fn wide_table_refits_within_bounds() {
        // Budget 17 fits floors of 5 + 5 + 7 overhead; the widest column
        // gives up one cell and every line lands at 17 columns.
        let out = wrap_and_tint(lines(TABLE), 17, Style::default());
        let expected = "\
┌───────┬───────┐
│ Name  │ Value │
├───────┼───────┤
│ alpha │ red   │
│ beta  │ blue  │
└───────┴───────┘";
        assert_eq!(render(&out), expected);
        assert!(out.iter().all(|line| line.width() <= 17));
    }

    #[test]
    fn right_aligned_column_keeps_alignment() {
        let table = "\
┌───────┐
│  Item │
├───────┤
│    xy │
└───────┘";
        let out = wrap_and_tint(lines(table), 8, Style::default());
        let expected = "\
┌──────┐
│ Item │
├──────┤
│   xy │
└──────┘";
        assert_eq!(render(&out), expected);
    }

    #[test]
    fn shrunken_columns_wrap_cell_words() {
        // Natural frame is 21; floors are 4 + 6 + 7 overhead = 17.
        // Budget 17 shrinks column 1 to 4 and column 2 to 6, so
        // "open lid" wraps onto two physical lines.
        let table = "\
┌────────┬──────────┐
│ Step   │ Action   │
├────────┼──────────┤
│ one    │ open lid │
└────────┴──────────┘";
        let out = wrap_and_tint(lines(table), 17, Style::default());
        assert!(out.iter().all(|line| line.width() <= 17));
        assert!(render(&out).contains("open"));
        assert!(render(&out).contains("lid"));
    }

    #[test]
    fn table_too_narrow_for_floors_passes_through() {
        // Floors (5 + 5) + overhead 7 = 17 > 12: no legal layout, keep
        // the original lines and let Paragraph clip, as before.
        let out = wrap_and_tint(lines(TABLE), 12, Style::default());
        assert_eq!(render(&out), TABLE);
    }

    #[test]
    fn stray_box_chars_are_not_a_table() {
        // A lone line with a box char is not a frame; it must survive
        // untouched even when it exceeds the width.
        let out = wrap_and_tint(lines("a ─ b"), 2, Style::default());
        assert_eq!(render(&out), "a ─ b");
    }

    #[test]
    fn plain_text_still_wraps_greedily() {
        let out = wrap_and_tint(lines("the quick brown fox"), 9, Style::default());
        assert_eq!(render(&out), "the quick\nbrown fox");
    }
}
