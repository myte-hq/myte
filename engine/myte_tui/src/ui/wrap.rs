use ratatui::prelude::*;
use unicode_width::UnicodeWidthStr;

// ! AI Generated territory mostly. thread carefully
// (accomplishes text wrapping with markdown formatting, pure magic)

/// A line is a table line if it contains any Unicode box-drawing char.
/// This catches both border rows (`┌───┬───┐`) and content rows (`│ A │ B │`).
fn is_table_line(graphemes: &[(String, Style)]) -> bool {
    const BOX_CHARS: &[char] = &['─', '│', '┌', '┐', '├', '┤', '└', '┴', '┘', '┬', '┼'];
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

/// Wrap a `Text` to `width` columns, applying `base` as a default style.
/// Existing span and line styles override `base`. Returns owned lines.
pub fn wrap_and_tint(text: Text, width: usize, base: Style) -> Vec<Line<'static>> {
    let mut result: Vec<Line> = Vec::new();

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

        if graphemes.is_empty() {
            result.push(Line::default());
            continue;
        }

        let total_width: usize = graphemes.iter().map(|(s, _)| s.width()).sum();
        if total_width <= width {
            result.push(Line::from(graphemes_to_spans(&graphemes)));
            continue;
        }

        // tui-markdown sizes tables to content width, not the viewport.
        // Wrapping their box-drawing lines breaks the frame. Let Paragraph
        // clip the overflow instead.
        if is_table_line(&graphemes) {
            result.push(Line::from(graphemes_to_spans(&graphemes)));
            continue;
        }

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
                let space_style = style;
                tokens.push(Token::Space(symbol, space_style));
            } else {
                current_word.push((symbol, style));
            }
        }
        if !current_word.is_empty() {
            tokens.push(Token::Word(current_word));
        }

        // Greedy pack: accumulate words until one does not fit, then flush.
        let mut line_spans: Vec<Span> = Vec::new();
        let mut line_width = 0;

        for token in tokens {
            match token {
                Token::Word(word) => {
                    let word_width: usize = word.iter().map(|(s, _)| s.width()).sum();

                    if line_width > 0 && line_width + word_width > width {
                        result.push(Line::from(std::mem::take(&mut line_spans)));
                        line_width = 0;
                    }

                    line_spans.extend(graphemes_to_spans(&word));
                    line_width += word_width;
                }
                Token::Space(symbol, style) => {
                    let sw = symbol.width();
                    if line_width + sw <= width {
                        line_spans.push(Span::styled(symbol, style));
                        line_width += sw;
                    } else {
                        result.push(Line::from(std::mem::take(&mut line_spans)));
                        line_width = 0;
                    }
                }
            }
        }

        if !line_spans.is_empty() {
            result.push(Line::from(line_spans));
        }
    }

    result
}

/// Surround wrapped text with single-line box-drawing borders.
/// `border` styles the frame, `base` styles the padded interior.
/// `label`, when given, is drawn bold into the top border as
/// `┌─ label ────┐` and the body starts below it. Emits only the
/// frame; callers insert surrounding blank lines.
pub fn bordered_lines(
    text: Text<'_>,
    width: usize,
    label: Option<&str>,
    border: Style,
    base: Style,
) -> Vec<Line<'static>> {
    // "│ " + content + " │" consumes 4 columns.
    let inner = width.saturating_sub(4);
    let wrapped = wrap_and_tint(text, inner, base);

    let bar = "─".repeat(width.saturating_sub(2));
    let mut out = Vec::with_capacity(wrapped.len() + 2);

    // Top border: plain, or labeled. Labeled overhead beyond the label
    // is 5 columns (`┌─ `, ` `, `┐`). A label that cannot fit falls back
    // to the plain frame rather than breaking the width contract.
    let top = match label {
        Some(l) if width >= l.width() + 5 => Line::from(vec![
            Span::styled("┌─ ", border),
            Span::styled(l.to_string(), border.add_modifier(Modifier::BOLD)),
            Span::styled(format!(" {}┐", "─".repeat(width - l.width() - 5)), border),
        ]),
        _ => Line::from(Span::styled(format!("┌{bar}┐"), border)),
    };
    out.push(top);

    for line in wrapped {
        let mut spans = vec![Span::styled("│ ", border)];
        let lw = line.width();
        spans.extend(line.spans);
        // saturating_sub keeps the pad at zero when a line overflows
        // `inner` (unwrapped markdown tables); the right border of such
        // rows is clipped by Paragraph instead of pushed off-screen.
        spans.push(Span::styled(" ".repeat(inner.saturating_sub(lw)), base));
        spans.push(Span::styled(" │", border));
        out.push(Line::from(spans));
    }

    out.push(Line::from(Span::styled(format!("└{bar}┘"), border)));
    out
}

/// Draw the background of a Text / base style as a rectangular box.
pub fn box_lines(text: Text<'_>, width: usize, base: Style) -> Vec<Line<'static>> {
    let inner = width.saturating_sub(2);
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
